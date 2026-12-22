//! Local Windows Named Pipe server (`\\.\pipe\CelestiaX1Core`) using full-duplex
//! Overlapped I/O (`FILE_FLAG_OVERLAPPED`) + NDJSON framing.
//! Rejects remote network clients via `PIPE_REJECT_REMOTE_CLIENTS`.

use celestia_protocol::ipc::{CoreToUi, UiToCore};
use celestia_protocol::PIPE_NAME;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tracing::{error, info, warn};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

const WRITE_TIMEOUT: Duration = Duration::from_millis(250);
const READ_CHECK_INTERVAL_MS: u32 = 100;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

struct PipeClient {
    handle: HANDLE,
    write_lock: Mutex<HANDLE>, // protects serialized writes + holds dedicated write event
    alive: AtomicBool,
}

unsafe impl Send for PipeClient {}
unsafe impl Sync for PipeClient {}

impl PipeClient {
    fn new(handle: HANDLE) -> Option<Arc<Self>> {
        let write_ev = unsafe { CreateEventW(None, true, false, PCWSTR::null()).ok()? };
        Some(Arc::new(Self {
            handle,
            write_lock: Mutex::new(write_ev),
            alive: AtomicBool::new(true),
        }))
    }

    fn write_all(&self, data: &[u8]) -> bool {
        let write_ev = self.write_lock.lock().unwrap();
        if !self.alive.load(Ordering::Relaxed) {
            return false;
        }
        let deadline = Instant::now() + WRITE_TIMEOUT;
        let mut offset = 0usize;
        while offset < data.len() {
            if Instant::now() >= deadline || !self.alive.load(Ordering::Relaxed) {
                self.disconnect();
                return false;
            }
            let mut ov = OVERLAPPED {
                hEvent: *write_ev,
                ..Default::default()
            };
            unsafe {
                if ResetEvent(*write_ev).is_err() {
                    self.disconnect();
                    return false;
                }
                let mut written = 0u32;
                let res = WriteFile(
                    self.handle,
                    Some(&data[offset..]),
                    Some(&mut written),
                    Some(&mut ov),
                );
                let ok = match res {
                    Ok(()) => true,
                    Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                        let remaining = deadline.saturating_duration_since(Instant::now());
                        if WaitForSingleObject(*write_ev, remaining.as_millis() as u32)
                            == WAIT_OBJECT_0
                        {
                            GetOverlappedResult(self.handle, &ov, &mut written, false).is_ok()
                        } else {
                            self.cancel_and_drain(&ov);
                            false
                        }
                    }
                    Err(_) => false,
                };
                if !ok || written == 0 {
                    self.disconnect();
                    return false;
                }
                offset += written as usize;
            }
        }
        true
    }

    fn disconnect(&self) {
        self.alive.store(false, Ordering::Relaxed);
        unsafe {
            let _ = CancelIoEx(self.handle, None);
        }
    }

    fn cancel_and_drain(&self, ov: &OVERLAPPED) {
        // Cancellation is asynchronous: keep OVERLAPPED and its buffer alive until completion.
        unsafe {
            let _ = CancelIoEx(self.handle, Some(ov));
            let mut transferred = 0;
            let _ = GetOverlappedResult(self.handle, ov, &mut transferred, true);
        }
    }

    fn read_commands(&self, running: &AtomicBool, tx: &Sender<UiToCore>) {
        let Ok(read_ev) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) }) else {
            self.disconnect();
            return;
        };
        let mut acc = Vec::<u8>::with_capacity(4096);
        let mut chunk = [0u8; 4096];

        'read: while running.load(Ordering::Relaxed) && self.alive.load(Ordering::Relaxed) {
            let mut ov = OVERLAPPED {
                hEvent: read_ev,
                ..Default::default()
            };
            let mut nread = 0u32;
            let ok = unsafe {
                if ResetEvent(read_ev).is_err() {
                    break;
                }
                match ReadFile(
                    self.handle,
                    Some(&mut chunk),
                    Some(&mut nread),
                    Some(&mut ov),
                ) {
                    Ok(()) => true,
                    Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => loop {
                        // Poll liveness too: disconnect may race just before ReadFile starts.
                        if !running.load(Ordering::Relaxed) || !self.alive.load(Ordering::Relaxed) {
                            self.cancel_and_drain(&ov);
                            break false;
                        }
                        match WaitForSingleObject(read_ev, READ_CHECK_INTERVAL_MS) {
                            WAIT_OBJECT_0 => {
                                break GetOverlappedResult(self.handle, &ov, &mut nread, false)
                                    .is_ok();
                            }
                            WAIT_TIMEOUT => continue,
                            _ => {
                                self.cancel_and_drain(&ov);
                                break false;
                            }
                        }
                    },
                    Err(_) => false,
                }
            };

            if !ok || nread == 0 {
                break;
            }

            acc.extend_from_slice(&chunk[..nread as usize]);
            while let Some(pos) = acc.iter().position(|&b| b == b'\n') {
                let line_bytes: Vec<u8> = acc.drain(..=pos).collect();
                let raw = String::from_utf8_lossy(&line_bytes).trim().to_string();
                if raw.is_empty() {
                    continue;
                }
                match serde_json::from_str::<UiToCore>(&raw) {
                    Ok(cmd) => {
                        if tx.send(cmd).is_err() {
                            break 'read;
                        }
                    }
                    Err(err) => warn!("Invalid IPC message from UI: {err}"),
                }
            }
        }

        self.disconnect();
        unsafe {
            let _ = CloseHandle(read_ev);
        }
        info!("IPC client disconnected");
    }
}

impl Drop for PipeClient {
    fn drop(&mut self) {
        let write_ev = *self.write_lock.lock().unwrap();
        unsafe {
            let _ = DisconnectNamedPipe(self.handle);
            let _ = CloseHandle(self.handle);
            let _ = CloseHandle(write_ev);
        }
    }
}

pub struct IpcHub {
    clients: Mutex<Vec<Arc<PipeClient>>>,
}

impl IpcHub {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            clients: Mutex::new(Vec::new()),
        })
    }

    pub fn broadcast(&self, msg: &CoreToUi) {
        let Ok(mut line) = serde_json::to_string(msg) else {
            return;
        };
        line.push('\n');
        self.broadcast_raw(&line);
    }

    pub fn broadcast_raw(&self, line_with_newline: &str) {
        let bytes = line_with_newline.as_bytes();
        let clients = self.clients.lock().unwrap().clone();
        // shortcut: fan-out spends one deadline per slow client; use bounded workers for many clients.
        for client in &clients {
            client.write_all(bytes);
        }
        self.clients
            .lock()
            .unwrap()
            .retain(|client| client.alive.load(Ordering::Relaxed));
    }

    fn read_client(&self, client: &PipeClient, running: &AtomicBool, tx: &Sender<UiToCore>) {
        client.read_commands(running, tx);
        self.clients
            .lock()
            .unwrap()
            .retain(|client| client.alive.load(Ordering::Relaxed));
    }

    pub fn start_accept_loop(self: &Arc<Self>, running: Arc<AtomicBool>, cmd_tx: Sender<UiToCore>) {
        let hub = Arc::clone(self);
        thread::spawn(move || {
            let pipe_name = to_wide(PIPE_NAME);
            info!(
                "IPC Named Pipe (Overlapped Duplex) listening on {}",
                PIPE_NAME
            );

            while running.load(Ordering::Relaxed) {
                let handle: HANDLE = unsafe {
                    CreateNamedPipeW(
                        PCWSTR(pipe_name.as_ptr()),
                        FILE_FLAGS_AND_ATTRIBUTES(PIPE_ACCESS_DUPLEX.0 | FILE_FLAG_OVERLAPPED.0),
                        PIPE_TYPE_BYTE
                            | PIPE_READMODE_BYTE
                            | PIPE_WAIT
                            | PIPE_REJECT_REMOTE_CLIENTS,
                        PIPE_UNLIMITED_INSTANCES,
                        64 * 1024,
                        64 * 1024,
                        0,
                        None,
                    )
                };

                if handle == INVALID_HANDLE_VALUE {
                    error!("CreateNamedPipeW failed; retrying in 500ms");
                    thread::sleep(std::time::Duration::from_millis(500));
                    continue;
                }

                let connect_ev = match unsafe { CreateEventW(None, true, false, PCWSTR::null()) } {
                    Ok(ev) => ev,
                    Err(_) => {
                        unsafe {
                            let _ = CloseHandle(handle);
                        }
                        continue;
                    }
                };

                let mut ov = OVERLAPPED {
                    hEvent: connect_ev,
                    ..Default::default()
                };

                let connected = unsafe {
                    match ConnectNamedPipe(handle, Some(&mut ov)) {
                        Ok(()) => true,
                        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => true,
                        Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                            let mut transferred = 0u32;
                            GetOverlappedResult(handle, &ov, &mut transferred, true).is_ok()
                        }
                        Err(_) => false,
                    }
                };
                unsafe {
                    let _ = CloseHandle(connect_ev);
                }

                if !connected || !running.load(Ordering::Relaxed) {
                    unsafe {
                        let _ = CloseHandle(handle);
                    }
                    if !running.load(Ordering::Relaxed) {
                        break;
                    }
                    continue;
                }

                info!("IPC client connected");
                let Some(client) = PipeClient::new(handle) else {
                    unsafe {
                        let _ = CloseHandle(handle);
                    }
                    continue;
                };

                {
                    let mut guard = hub.clients.lock().unwrap();
                    guard.push(Arc::clone(&client));
                }

                let _ = cmd_tx.send(UiToCore::RequestSnapshot);

                let tx = cmd_tx.clone();
                let reader_client = Arc::clone(&client);
                let run_flag = Arc::clone(&running);
                let reader_hub = Arc::clone(&hub);

                thread::spawn(move || {
                    reader_hub.read_client(&reader_client, &run_flag, &tx);
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle};
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;
    use std::sync::Barrier;
    use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
    use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_MODE, OPEN_EXISTING};

    fn pipe_pair() -> (Arc<PipeClient>, OwnedHandle) {
        static NEXT_PIPE: AtomicUsize = AtomicUsize::new(0);
        let name = to_wide(&format!(
            r"\\.\pipe\celestia-ipc-test-{}-{}",
            std::process::id(),
            NEXT_PIPE.fetch_add(1, Ordering::Relaxed)
        ));
        unsafe {
            let server = CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(PIPE_ACCESS_DUPLEX.0 | FILE_FLAG_OVERLAPPED.0),
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                4096,
                4096,
                0,
                None,
            );
            assert_ne!(server, INVALID_HANDLE_VALUE);
            let client = PipeClient::new(server).unwrap();
            let peer = CreateFileW(
                PCWSTR(name.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_MODE(0),
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED,
                None,
            )
            .unwrap();
            let peer = OwnedHandle::from_raw_handle(peer.0);
            assert_eq!(
                ConnectNamedPipe(server, None).unwrap_err().code(),
                ERROR_PIPE_CONNECTED.to_hresult()
            );
            (client, peer)
        }
    }

    fn read_exact(peer: &OwnedHandle, mut data: &mut [u8]) {
        unsafe {
            let event = CreateEventW(None, true, false, PCWSTR::null()).unwrap();
            let _event_owner = OwnedHandle::from_raw_handle(event.0);
            let handle = HANDLE(peer.as_raw_handle());
            while !data.is_empty() {
                ResetEvent(event).unwrap();
                let mut ov = OVERLAPPED {
                    hEvent: event,
                    ..Default::default()
                };
                let mut transferred = 0;
                match ReadFile(handle, Some(data), Some(&mut transferred), Some(&mut ov)) {
                    Ok(()) => {}
                    Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                        let result = WaitForSingleObject(event, 2000);
                        if result != WAIT_OBJECT_0 {
                            let _ = CancelIoEx(handle, Some(&ov));
                            let _ = GetOverlappedResult(handle, &ov, &mut transferred, true);
                            panic!("synthetic pipe read did not complete: {result:?}");
                        }
                        GetOverlappedResult(handle, &ov, &mut transferred, false).unwrap();
                    }
                    Err(e) => panic!("synthetic pipe read failed: {e}"),
                }
                assert_ne!(transferred, 0);
                data = &mut data[transferred as usize..];
            }
        }
    }

    #[test]
    fn nonreading_peer_times_out_and_releases_write_lock() {
        let (client, _peer) = pipe_pair();
        let data = vec![b'x'; 1024 * 1024];
        let started = Instant::now();
        assert!(!client.write_all(&data));
        assert!(started.elapsed() >= WRITE_TIMEOUT / 2);
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(!client.alive.load(Ordering::Relaxed));
        assert!(client.write_lock.try_lock().is_ok());
        let started = Instant::now();
        assert!(!client.write_all(b"not retried\n"));
        assert!(started.elapsed() < WRITE_TIMEOUT);
    }

    #[test]
    fn pending_write_keeps_guard_and_queued_writer_observes_failure() {
        let (client, peer) = pipe_pair();
        let (tx, rx) = mpsc::channel();
        let writer_client = Arc::clone(&client);
        let first_tx = tx.clone();
        let first = thread::spawn(move || {
            first_tx
                .send(writer_client.write_all(&vec![b'a'; 1024 * 1024]))
                .unwrap();
        });
        read_exact(&peer, &mut [0; 1]);
        assert!(client.write_lock.try_lock().is_err());
        let writer_client = Arc::clone(&client);
        let second = thread::spawn(move || {
            tx.send(writer_client.write_all(b"second\n")).unwrap();
        });
        assert!(!rx.recv_timeout(Duration::from_secs(2)).unwrap());
        assert!(!rx.recv_timeout(Duration::from_secs(2)).unwrap());
        first.join().unwrap();
        second.join().unwrap();
        assert!(client.write_lock.try_lock().is_ok());
    }

    #[test]
    fn concurrent_writers_preserve_complete_lines() {
        const WRITERS: usize = 4;
        const LINES: usize = 8;
        const LINE_LEN: usize = 16 * 1024;
        let (client, peer) = pipe_pair();
        let reader = thread::spawn(move || {
            let mut received = vec![0; WRITERS * LINES * LINE_LEN];
            read_exact(&peer, &mut received);
            received
        });
        let barrier = Arc::new(Barrier::new(WRITERS));
        let writers: Vec<_> = (0..WRITERS)
            .map(|writer| {
                let client = Arc::clone(&client);
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    let mut line = vec![b'a' + writer as u8; LINE_LEN];
                    line[LINE_LEN - 1] = b'\n';
                    barrier.wait();
                    for _ in 0..LINES {
                        assert!(client.write_all(&line));
                    }
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let received = reader.join().unwrap();
        let mut counts = [0; WRITERS];
        for line in received.chunks_exact(LINE_LEN) {
            assert_eq!(line[LINE_LEN - 1], b'\n');
            assert!(line[..LINE_LEN - 1].iter().all(|byte| *byte == line[0]));
            counts[(line[0] - b'a') as usize] += 1;
        }
        assert_eq!(counts, [LINES; WRITERS]);
    }

    #[test]
    fn slow_client_does_not_hold_hub_lock_or_remove_healthy_clients() {
        let (slow, slow_peer) = pipe_pair();
        let (healthy, healthy_peer) = pipe_pair();
        let (late, late_peer) = pipe_pair();
        let hub = IpcHub::new();
        hub.clients
            .lock()
            .unwrap()
            .extend([slow, Arc::clone(&healthy)]);
        let line = "x".repeat(1024 * 1024);
        let expected = line.clone();
        let healthy_reader = thread::spawn(move || {
            let mut received = vec![0; expected.len()];
            read_exact(&healthy_peer, &mut received);
            assert_eq!(received, expected.as_bytes());
            healthy_peer
        });
        let broadcast_hub = Arc::clone(&hub);
        let broadcast = thread::spawn(move || broadcast_hub.broadcast_raw(&line));
        read_exact(&slow_peer, &mut [0; 1]);
        hub.clients
            .try_lock()
            .expect("broadcast held client-list lock during pipe I/O")
            .push(Arc::clone(&late));
        broadcast.join().unwrap();
        let healthy_peer = healthy_reader.join().unwrap();
        {
            let clients = hub.clients.lock().unwrap();
            assert_eq!(clients.len(), 2);
            assert!(clients.iter().any(|client| Arc::ptr_eq(client, &healthy)));
            assert!(clients.iter().any(|client| Arc::ptr_eq(client, &late)));
        }
        hub.broadcast_raw("after\n");
        let mut received = [0; 6];
        read_exact(&healthy_peer, &mut received);
        assert_eq!(&received, b"after\n");
        read_exact(&late_peer, &mut received);
        assert_eq!(&received, b"after\n");
    }

    #[test]
    fn write_timeout_releases_reader_and_last_client_reference() {
        let (client, peer) = pipe_pair();
        let peer = PipeClient::new(HANDLE(peer.into_raw_handle())).unwrap();
        let weak = Arc::downgrade(&client);
        let hub = IpcHub::new();
        hub.clients.lock().unwrap().push(Arc::clone(&client));
        let reader_hub = Arc::clone(&hub);
        let (tx, rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            reader_hub.read_client(&client, &AtomicBool::new(true), &tx);
            done_tx.send(()).unwrap();
        });
        assert!(peer.write_all(b"{\"type\":\"request_snapshot\"}\n"));
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            UiToCore::RequestSnapshot
        ));
        hub.broadcast_raw(&"x".repeat(1024 * 1024));
        done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        reader.join().unwrap();
        assert!(hub.clients.lock().unwrap().is_empty());
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn reader_shutdown_drains_pending_read_and_prunes_client() {
        let (client, peer) = pipe_pair();
        let peer = PipeClient::new(HANDLE(peer.into_raw_handle())).unwrap();
        let hub = IpcHub::new();
        hub.clients.lock().unwrap().push(Arc::clone(&client));
        let running = Arc::new(AtomicBool::new(true));
        let reader_running = Arc::clone(&running);
        let reader_hub = Arc::clone(&hub);
        let (tx, rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            reader_hub.read_client(&client, &reader_running, &tx);
            done_tx.send(()).unwrap();
        });
        assert!(peer.write_all(b"{\"type\":\"request_snapshot\"}\n"));
        assert!(matches!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            UiToCore::RequestSnapshot
        ));
        running.store(false, Ordering::Relaxed);
        done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        reader.join().unwrap();
        assert!(hub.clients.lock().unwrap().is_empty());
    }

    #[test]
    fn broken_peer_is_pruned_without_waiting_for_another_broadcast() {
        let (client, peer) = pipe_pair();
        let weak = Arc::downgrade(&client);
        let hub = IpcHub::new();
        hub.clients.lock().unwrap().push(Arc::clone(&client));
        let reader_hub = Arc::clone(&hub);
        let (tx, _rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let reader = thread::spawn(move || {
            reader_hub.read_client(&client, &AtomicBool::new(true), &tx);
            done_tx.send(()).unwrap();
        });
        drop(peer);
        done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        reader.join().unwrap();
        assert!(hub.clients.lock().unwrap().is_empty());
        assert!(weak.upgrade().is_none());
        hub.broadcast_raw("still usable\n");
    }
}

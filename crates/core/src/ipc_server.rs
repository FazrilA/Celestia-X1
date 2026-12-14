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
use tracing::{error, info, warn};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent};
use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};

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
        if !self.alive.load(Ordering::Relaxed) {
            return false;
        }
        let write_ev = *self.write_lock.lock().unwrap();
        let mut offset = 0usize;
        while offset < data.len() {
            let mut ov = OVERLAPPED {
                hEvent: write_ev,
                ..Default::default()
            };
            unsafe {
                let _ = ResetEvent(write_ev);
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
                        GetOverlappedResult(self.handle, &ov, &mut written, true).is_ok()
                    }
                    Err(_) => false,
                };
                if !ok || written == 0 {
                    self.alive.store(false, Ordering::Relaxed);
                    return false;
                }
                offset += written as usize;
            }
        }
        true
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
        let mut guard = self.clients.lock().unwrap();
        guard.retain(|client| client.write_all(bytes));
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

                thread::spawn(move || {
                    let Ok(read_ev) = (unsafe { CreateEventW(None, true, false, PCWSTR::null()) })
                    else {
                        return;
                    };
                    let mut acc = Vec::<u8>::with_capacity(4096);
                    let mut chunk = [0u8; 4096];

                    while run_flag.load(Ordering::Relaxed)
                        && reader_client.alive.load(Ordering::Relaxed)
                    {
                        let mut ov = OVERLAPPED {
                            hEvent: read_ev,
                            ..Default::default()
                        };
                        let mut nread = 0u32;
                        let ok = unsafe {
                            let _ = ResetEvent(read_ev);
                            match ReadFile(
                                reader_client.handle,
                                Some(&mut chunk),
                                Some(&mut nread),
                                Some(&mut ov),
                            ) {
                                Ok(()) => true,
                                Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {
                                    GetOverlappedResult(reader_client.handle, &ov, &mut nread, true)
                                        .is_ok()
                                }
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
                                        break;
                                    }
                                }
                                Err(err) => warn!("Invalid IPC message from UI: {err}"),
                            }
                        }
                    }

                    reader_client.alive.store(false, Ordering::Relaxed);
                    unsafe {
                        let _ = CloseHandle(read_ev);
                    }
                    info!("IPC client disconnected");
                });
            }
        });
    }
}

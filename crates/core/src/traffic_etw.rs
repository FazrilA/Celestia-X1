//! Real-time transport counters. Only PID and byte count are read from each event.
use anyhow::{ensure, Result};
use celestia_protocol::ipc::UsageBytes;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::{
    fs::OpenOptionsExt,
    io::{AsRawHandle, FromRawHandle},
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::Pipes::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

type Counts = HashMap<(u32, i64), (i64, UsageBytes)>;
const WINDOWS_EPOCH: i64 = 11_644_473_600;

unsafe extern "system" fn count_event(raw: *mut EVENT_RECORD) {
    let Some(event) = raw.as_ref() else { return };
    let header = &event.EventHeader;
    if (header.ProviderId != TcpIpGuid && header.ProviderId != UdpIpGuid)
        || header.EventDescriptor.Version != 2
        || event.UserDataLength < 8
        || event.UserData.is_null()
    {
        return;
    }
    let down = match header.EventDescriptor.Opcode {
        10 | 26 => false,
        11 | 27 => true,
        _ => return,
    };
    let [pid, size] = event.UserData.cast::<[u32; 2]>().read_unaligned();
    if pid == 0 || size == 0 {
        return;
    }
    let Some(counts) = event.UserContext.cast::<Mutex<Counts>>().as_ref() else {
        return;
    };
    if let Ok(mut counts) = counts.lock() {
        let second = header.TimeStamp / 10_000_000 - WINDOWS_EPOCH;
        if counts.len() >= 16384 && !counts.contains_key(&(pid, second)) {
            return;
        }
        let (first, bytes) = counts
            .entry((pid, second))
            .or_insert((header.TimeStamp, UsageBytes::default()));
        *first = (*first).min(header.TimeStamp);
        let target = if down {
            &mut bytes.download
        } else {
            &mut bytes.upload
        };
        *target = target.saturating_add(u64::from(size));
    }
}

#[repr(C)]
struct Properties {
    header: EVENT_TRACE_PROPERTIES,
    names: [u16; 1024],
}

struct Trace {
    session: CONTROLTRACE_HANDLE,
    properties: Box<Properties>,
    counts: Arc<Mutex<Counts>>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Trace {
    fn start() -> Result<Self> {
        let session_id =
            session(std::process::id()).ok_or_else(|| anyhow::anyhow!("No session"))?;
        let suffix = if cfg!(test) { std::process::id() } else { 0 };
        let mut name: Vec<u16> = format!("Celestia-X1-Usage-{session_id}-{suffix}\0")
            .encode_utf16()
            .collect();
        let mut properties = Box::new(Properties {
            header: Default::default(),
            names: [0; 1024],
        });
        let p = &mut properties.header;
        p.Wnode.BufferSize = std::mem::size_of::<Properties>() as u32;
        p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        p.Wnode.ClientContext = 1;
        p.Wnode.Guid = windows::core::GUID::from_u128(
            0xf17beed1_176c_49ff_b99a_128400000000 ^ session_id as u128 ^ ((suffix as u128) << 32),
        );
        p.LoggerNameOffset = std::mem::size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
        p.EnableFlags = EVENT_TRACE_FLAG_NETWORK_TCPIP;
        p.FlushTimer = 1;
        let mut session = CONTROLTRACE_HANDLE::default();
        unsafe {
            let logger = PCWSTR(name.as_ptr());
            let status = StartTraceW(&mut session, logger, p);
            if status == windows::Win32::Foundation::ERROR_ALREADY_EXISTS {
                // The sole connected helper can reclaim its own logger after a crash.
                let mut old = Properties {
                    header: Default::default(),
                    names: [0; 1024],
                };
                old.header.Wnode.BufferSize = p.Wnode.BufferSize;
                ControlTraceW(
                    Default::default(),
                    logger,
                    &mut old.header,
                    EVENT_TRACE_CONTROL_QUERY,
                )
                .ok()?;
                ensure!(
                    old.header.Wnode.Guid == p.Wnode.Guid,
                    "Different trace owner"
                );
                ControlTraceW(
                    Default::default(),
                    logger,
                    &mut old.header,
                    EVENT_TRACE_CONTROL_STOP,
                )
                .ok()?;
                StartTraceW(&mut session, logger, p).ok()?;
            } else {
                status.ok()?;
            }
        }
        let mut trace = Self {
            session,
            properties,
            counts: Arc::default(),
            worker: None,
        };
        let counts = trace.counts.clone();
        let mut log = EVENT_TRACE_LOGFILEW {
            LoggerName: PWSTR(name.as_mut_ptr()),
            Context: Arc::as_ptr(&counts).cast_mut().cast(),
            ..Default::default()
        };
        log.Anonymous1.ProcessTraceMode =
            PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        log.Anonymous2.EventRecordCallback = Some(count_event);
        let handle = unsafe { OpenTraceW(&mut log) };
        ensure!(
            handle.Value != u64::MAX,
            "OpenTrace failed: {}",
            std::io::Error::last_os_error()
        );
        let worker = thread::Builder::new()
            .name("usage-etw".into())
            .spawn(move || {
                unsafe {
                    let _ = ProcessTrace(&[handle], None, None);
                    let _ = CloseTrace(handle);
                }
                drop((counts, name));
            });
        if worker.is_err() {
            unsafe {
                let _ = CloseTrace(handle);
            }
        }
        trace.worker = Some(worker?);
        Ok(trace)
    }
    fn drain(&self) -> Counts {
        std::mem::take(&mut *self.counts.lock().unwrap())
    }
    fn stop(&mut self) {
        if self.session.Value == 0 {
            return;
        }
        let result = unsafe {
            ControlTraceW(
                self.session,
                PCWSTR::null(),
                &mut self.properties.header,
                EVENT_TRACE_CONTROL_STOP,
            )
        };
        if result.is_ok() {
            self.session = Default::default();
        }
        if let Some(t) = self.worker.take() {
            for _ in 0..50 {
                if t.is_finished() {
                    let _ = t.join();
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
}
impl Drop for Trace {
    fn drop(&mut self) {
        self.stop()
    }
}

fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    unsafe { ProcessIdToSessionId(pid, &mut id).ok()? };
    Some(id)
}
fn pipe_name() -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    // Keep portable and installed helpers on separate pipes. Both peers still verify the EXE.
    let mut hash = DefaultHasher::new();
    std::env::current_exe()
        .unwrap_or_default()
        .as_os_str()
        .to_ascii_lowercase()
        .hash(&mut hash);
    if cfg!(test) {
        std::process::id().hash(&mut hash);
    }
    let suffix = hash.finish();
    format!(
        r"\\.\pipe\CelestiaX1Usage-{}-{suffix}",
        session(std::process::id()).unwrap_or_default()
    )
}
fn check_peer(file: &File, server: bool) -> Result<()> {
    let mut pid = 0;
    let h = HANDLE(file.as_raw_handle());
    unsafe {
        if server {
            GetNamedPipeServerProcessId(h, &mut pid)?
        } else {
            GetNamedPipeClientProcessId(h, &mut pid)?
        }
    }
    let own = session(std::process::id());
    ensure!(own.is_some() && session(pid) == own, "Mismatched session");
    let exe = std::env::current_exe()?;
    ensure!(
        crate::running_apps::process_info_for_pid(pid)
            .is_some_and(|(_, path)| path.eq_ignore_ascii_case(&exe.to_string_lossy())),
        "Mismatched helper"
    );
    Ok(())
}

// Resolve in Core, outside both the elevated callback and the keyboard hook.
fn identify(pid: u32) -> Option<(String, String, u64)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let _owner = std::os::windows::io::OwnedHandle::from_raw_handle(h.0);
        let (stem, path, created) = crate::running_apps::process_identity_for_pid(pid)?;

        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        if GetApplicationUserModelId(h, &mut len, PWSTR(buf.as_mut_ptr())).is_ok()
            && len > 1
            && len as usize <= buf.len()
        {
            let id = String::from_utf16_lossy(&buf[..len as usize - 1]);
            if id.contains('!') {
                return Some((id, stem, created));
            }
        }
        Some((path, stem, created))
    }
}

type Batch = Vec<(u32, i64, UsageBytes)>;
pub type Samples = Vec<(String, String, i64, UsageBytes)>;

fn matches_install(exe: &std::path::Path, raw: &[u8]) -> bool {
    #[derive(serde::Deserialize)]
    struct Install {
        install_dir: std::path::PathBuf,
        sandbox_mode: bool,
        helper_registered: bool,
    }
    serde_json::from_slice::<Install>(raw).is_ok_and(|install| {
        !install.sandbox_mode
            && install.helper_registered
            && install
                .install_dir
                .join("Celestia-X1.exe")
                .as_os_str()
                .eq_ignore_ascii_case(exe.as_os_str())
    })
}

pub fn installed_helper() -> bool {
    let manifest = celestia_protocol::state_dir()
        .join("backup")
        .join("install_manifest.json");
    let (Ok(exe), Ok(raw)) = (std::env::current_exe(), std::fs::read(manifest)) else {
        return false;
    };
    matches_install(&exe, &raw)
}

fn core_running() -> bool {
    use windows::Win32::System::Threading::{OpenEventW, SYNCHRONIZATION_ACCESS_RIGHTS};
    let name = crate::to_wide(celestia_protocol::SHUTDOWN_EVENT_NAME);
    unsafe {
        let Ok(event) = OpenEventW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x00100000),
            false,
            PCWSTR(name.as_ptr()),
        ) else {
            return false;
        };
        let _ = windows::Win32::Foundation::CloseHandle(event);
        true
    }
}

const SAMPLE: u8 = 0;
const STOP: u8 = 1;
const RESTART: u8 = 2;

fn serve(mut pipe: File) -> Result<bool> {
    check_peer(&pipe, true)?;
    let own = session(std::process::id());
    let mut trace = Trace::start()?;
    loop {
        let mut cmd = [0];
        pipe.read_exact(&mut cmd)?;
        ensure!(cmd[0] <= RESTART, "Unknown request");
        if cmd[0] != SAMPLE {
            trace.stop();
        } else {
            ensure!(
                trace.worker.as_ref().is_some_and(|t| !t.is_finished()),
                "ETW stopped"
            );
        }
        let rows: Batch = trace
            .drain()
            .into_iter()
            .filter(|((pid, _), _)| session(*pid) == own)
            .map(|((pid, _), (first, b))| (pid, first, b))
            .collect();
        let raw = serde_json::to_vec(&rows)?;
        pipe.write_all(&(raw.len() as u32).to_le_bytes())?;
        pipe.write_all(&raw)?;
        if cmd[0] != SAMPLE {
            return Ok(cmd[0] == RESTART);
        }
    }
}

pub fn helper(standalone: bool) {
    helper_loop(standalone, serve);
}

fn helper_loop(standalone: bool, mut serve: impl FnMut(File) -> Result<bool>) {
    let name = pipe_name();
    let mut reconnect_until = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        if let Ok(pipe) = OpenOptions::new()
            .write(true)
            .read(true)
            .security_qos_flags((SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION).0)
            .open(&name)
        {
            match serve(pipe) {
                Ok(false) => return,
                // The trace is already stopped. Give the new Core time to open its pipe.
                Ok(true) => reconnect_until = std::time::Instant::now() + Duration::from_secs(12),
                Err(err) => {
                    tracing::warn!(%err,"App counter disconnected");
                    if standalone || !core_running() {
                        return;
                    }
                    thread::sleep(Duration::from_secs(2));
                }
            }
        }
        if std::time::Instant::now() >= reconnect_until && (standalone || !core_running()) {
            return;
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn accept() -> Result<File> {
    let name: Vec<u16> = format!("{}\0", pipe_name()).encode_utf16().collect();
    unsafe {
        let handle = CreateNamedPipeW(
            PCWSTR(name.as_ptr()),
            PIPE_ACCESS_DUPLEX,
            PIPE_REJECT_REMOTE_CLIENTS | PIPE_TYPE_BYTE | PIPE_WAIT,
            1,
            4096,
            16384,
            0,
            None,
        );
        ensure!(handle != INVALID_HANDLE_VALUE, "Cannot create usage pipe");
        let pipe = File::from_raw_handle(handle.0);
        if let Err(e) = ConnectNamedPipe(handle, None) {
            if e.code() != ERROR_PIPE_CONNECTED.to_hresult() {
                return Err(e.into());
            }
        }
        check_peer(&pipe, false)?;
        Ok(pipe)
    }
}
fn poll(pipe: &mut File, command: u8) -> Result<Samples> {
    pipe.write_all(&[command])?;
    let mut len = [0; 4];
    pipe.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    ensure!(len <= 2 * 1024 * 1024, "Oversized usage batch");
    let mut raw = vec![0; len];
    pipe.read_exact(&mut raw)?;
    let batch: Batch = serde_json::from_slice(&raw)?;
    let mut identities = HashMap::new();
    let mut samples = Vec::new();
    let own = session(std::process::id());
    for (pid, stamp, b) in batch {
        let identity = identities.entry(pid).or_insert_with(|| {
            if own.is_none() || session(pid) != own {
                return None;
            }
            identify(pid)
        });
        if let Some((id, name, created)) = identity {
            if stamp >= *created as i64 {
                samples.push((
                    id.clone(),
                    name.clone(),
                    stamp / 10_000_000 - WINDOWS_EPOCH,
                    b,
                ));
            }
        }
    }
    Ok(samples)
}

pub struct Feed {
    pub rx: mpsc::Receiver<Option<Samples>>,
    stop: mpsc::Sender<u8>,
    pub gaming: Arc<AtomicBool>,
}
impl Feed {
    pub fn start() -> Self {
        let (tx, rx) = mpsc::sync_channel(64);
        let (stop, shutdown) = mpsc::channel();
        let gaming = Arc::new(AtomicBool::new(false));
        let slow = gaming.clone();
        thread::spawn(move || loop {
            if let Ok(mut pipe) = accept() {
                let mut command = SAMPLE;
                while let Ok(rows) = poll(&mut pipe, command) {
                    if tx.send(Some(rows)).is_err() || command != SAMPLE {
                        return;
                    }
                    let seconds = if slow.load(Ordering::Relaxed) { 15 } else { 3 };
                    command = match shutdown.recv_timeout(Duration::from_secs(seconds)) {
                        Ok(cmd) => cmd,
                        Err(mpsc::RecvTimeoutError::Timeout) => SAMPLE,
                        Err(mpsc::RecvTimeoutError::Disconnected) => STOP,
                    };
                }
                if command != SAMPLE {
                    return;
                }
            }
            if tx.send(None).is_err() || shutdown.recv_timeout(Duration::from_secs(1)).is_ok() {
                return;
            }
        });
        Self { rx, stop, gaming }
    }
    pub fn finish(&self, restart: bool) {
        let _ = self.stop.send(if restart { RESTART } else { STOP });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installed_helper_requires_successful_registration_and_matching_exe() {
        let exe = std::path::Path::new(r"E:\Apps\Celestia-X1\Celestia-X1.exe");
        for (sandbox, registered, expected) in [
            (false, true, true),
            (false, false, false),
            (true, true, false),
        ] {
            let raw = serde_json::to_vec(&serde_json::json!({
                "install_dir": exe.parent(), "sandbox_mode": sandbox, "helper_registered": registered
            })).unwrap();
            assert_eq!(matches_install(exe, &raw), expected);
            assert!(!matches_install(
                std::path::Path::new(r"E:\Dev\portable\Celestia-X1.exe"),
                &raw
            ));
        }
        assert!(!matches_install(exe, b"{}"));
    }
    #[test]
    fn ignores_unknown_events_and_counts_tcp_udp_in_both_directions() {
        let counts = Mutex::new(Counts::new());
        let mut event = EVENT_RECORD::default();
        let mut data = [std::process::id(), 512];
        event.UserData = data.as_mut_ptr().cast();
        event.UserDataLength = 8;
        event.UserContext = (&counts as *const Mutex<Counts>).cast_mut().cast();
        event.EventHeader.EventDescriptor.Version = 2;
        let time = (chrono::Local::now().timestamp() + WINDOWS_EPOCH) * 10_000_000;
        event.EventHeader.TimeStamp = time;
        for provider in [TcpIpGuid, UdpIpGuid, Default::default()] {
            event.EventHeader.ProviderId = provider;
            for opcode in [10, 11, 26, 27, 14, 16] {
                event.EventHeader.EventDescriptor.Opcode = opcode;
                unsafe {
                    count_event(&mut event);
                }
            }
        }
        let rows = counts.into_inner().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows.values().next().unwrap(),
            &(
                time,
                UsageBytes {
                    upload: 2048,
                    download: 2048
                }
            )
        );
    }
    #[test]
    fn helper_reconnects_on_restart_then_flushes_and_exits_on_stop() -> Result<()> {
        let pid = std::process::id();
        let (_, _, created) = identify(pid).unwrap();
        let counts = UsageBytes {
            download: 12,
            upload: 34,
        };
        let helper = thread::spawn(move || {
            let mut connections = 0;
            helper_loop(true, |mut client| {
                connections += 1;
                let restart = connections == 1;
                check_peer(&client, true)?;
                for stop in [SAMPLE, if restart { RESTART } else { STOP }] {
                    let mut cmd = [0];
                    client.read_exact(&mut cmd)?;
                    assert_eq!(cmd, [stop]);
                    let raw = serde_json::to_vec(&[
                        (pid, created as i64 - 1, counts),
                        (pid, created as i64, counts),
                    ])?;
                    client.write_all(&(raw.len() as u32).to_le_bytes())?;
                    client.write_all(&raw)?;
                }
                Ok(restart)
            });
            connections
        });
        for restart in [true, false] {
            let feed = Feed::start();
            for stop in [false, true] {
                if stop {
                    feed.finish(restart);
                }
                let rows = feed.rx.recv_timeout(Duration::from_secs(2))?.unwrap();
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].3, counts);
                assert_eq!(rows[0].2, created as i64 / 10_000_000 - WINDOWS_EPOCH);
            }
        }
        assert_eq!(helper.join().unwrap(), 2);
        Ok(())
    }

    #[test]
    #[ignore = "checks local identity access without logging app names"]
    fn probe_local_identities() -> Result<()> {
        use windows::Win32::System::Diagnostics::ToolHelp::*;
        let mut desktop = 0;
        let mut packaged = 0;
        let mut shell = 0;
        let own = session(std::process::id()).unwrap();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
            let _handle = std::os::windows::io::OwnedHandle::from_raw_handle(snap.0);
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            Process32FirstW(snap, &mut entry)?;
            loop {
                let pid = entry.th32ProcessID;
                if session(pid) == Some(own) {
                    if let Some((id, name, _)) = identify(pid) {
                        if name.eq_ignore_ascii_case("Celestia-X1") {
                            shell += 1;
                        }
                        if id.contains('!') && !id.contains('\\') {
                            packaged += 1;
                        } else {
                            desktop += 1;
                        }
                    }
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        eprintln!("Resolved identities only: {desktop} desktop processes, {packaged} packaged processes, {shell} shell processes");
        assert!(desktop > 0);
        Ok(())
    }
    #[test]
    #[ignore = "short local ETW counter probe, administrator consent required"]
    fn live_transport_counters() -> Result<()> {
        let worker = thread::spawn(accept);
        thread::sleep(Duration::from_millis(200));
        let client = OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_name())?;
        let helper = thread::spawn(move || serve(client));
        let mut pipe = worker.join().unwrap()?;
        poll(&mut pipe, SAMPLE)?;
        let pid = std::process::id();
        let server = std::net::UdpSocket::bind("127.0.0.1:0")?;
        let client = std::net::UdpSocket::bind("127.0.0.1:0")?;
        server.set_read_timeout(Some(Duration::from_secs(1)))?;
        for _ in 0..12 {
            client.send_to(&[0; 512], server.local_addr()?)?;
            server.recv(&mut [0; 512])?;
        }
        thread::sleep(Duration::from_secs(4));
        let rows = poll(&mut pipe, STOP)?;
        assert!(!helper.join().unwrap()?);
        let mut user = UsageBytes::default();
        let own = std::env::current_exe()?;
        for (id, _, _, bytes) in &rows {
            if id.eq_ignore_ascii_case(&own.to_string_lossy()) {
                crate::internet_usage::add_bytes(&mut user, *bytes);
            }
        }
        eprintln!("own UDP test: {user:?}, nonempty buckets: {}", rows.len());
        assert!(identify(pid).is_some());
        ensure!(
            user.upload >= 6144 && user.download >= 6144,
            "own loopback data not attributed"
        );
        Ok(())
    }
}

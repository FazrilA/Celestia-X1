//! Stops only this user's processes whose executable belongs to the selected installation.

use anyhow::{bail, Context, Result};
use celestia_protocol::{lease::RuntimeLease, runtime_lease_path, INSTANCE_MUTEX_NAME, PIPE_NAME};
use std::fs::{self, OpenOptions};
use std::io;
use std::os::windows::{
    ffi::{OsStrExt, OsStringExt},
    fs::{MetadataExt, OpenOptionsExt},
    io::{AsRawHandle, FromRawHandle, OwnedHandle},
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    BOOL, ERROR_ACCESS_DENIED, ERROR_IO_PENDING, ERROR_NO_MORE_FILES, ERROR_WMI_INSTANCE_NOT_FOUND,
    HANDLE, HWND, LPARAM, RECT, WAIT_OBJECT_0,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, SetWindowRgn, HRGN, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::Security::{
    GetLengthSid, GetTokenInformation, TokenElevation, TokenUser, TOKEN_ELEVATION, TOKEN_QUERY,
    TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, WriteFile, DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_FLAG_OVERLAPPED, FILE_GENERIC_WRITE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Diagnostics::Etw::{
    ControlTraceW, EVENT_TRACE_CONTROL_QUERY, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_PROPERTIES,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_SETSTATE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
    PostMessageW, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, SystemParametersInfoW,
    GWL_EXSTYLE, SPI_SETWORKAREA, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SW_SHOWNA, WM_CLOSE, WS_EX_LAYERED,
};

const IMAGES: [&str; 4] = [
    "Celestia-X1.exe",
    "celestia-core.exe",
    "celestia-ui.exe",
    "celestia-watchdog.exe",
];

pub(super) struct PreparationGuard {
    // Core treats an existing mutex as an active instance, including during Restart Shell.
    _instance: Option<OwnedHandle>,
    restore_desktop: bool,
}

impl PreparationGuard {
    pub(super) fn may_restore_desktop(&self) -> bool {
        self.restore_desktop
    }
}

struct Process {
    pid: u32,
    handle: OwnedHandle,
    can_terminate: bool,
    elevated: bool,
}

impl Process {
    fn raw(&self) -> HANDLE {
        HANDLE(self.handle.as_raw_handle())
    }

    fn running(&self) -> bool {
        unsafe { WaitForSingleObject(self.raw(), 0) != WAIT_OBJECT_0 }
    }

    fn terminate(&self) -> Result<()> {
        if !self.running() {
            return Ok(());
        }
        if !self.can_terminate {
            return Err(io::Error::from_raw_os_error(ERROR_ACCESS_DENIED.0 as i32)).with_context(
                || {
                    format!(
                        "Administrator approval is required to stop target process {}",
                        self.pid
                    )
                },
            );
        }
        unsafe { TerminateProcess(self.raw(), 0) }
            .with_context(|| format!("Could not stop target process {}", self.pid))?;
        if unsafe { WaitForSingleObject(self.raw(), 3000) } != WAIT_OBJECT_0 {
            bail!("Target process {} has not exited. No installation files were replaced. Try again after Windows finishes terminating it.", self.pid);
        }
        Ok(())
    }
}

fn wide(path: &std::ffi::OsStr) -> Vec<u16> {
    path.encode_wide().chain(Some(0)).collect()
}

fn owned(handle: HANDLE) -> OwnedHandle {
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

fn session(pid: u32) -> Result<u32> {
    let mut value = 0;
    unsafe { ProcessIdToSessionId(pid, &mut value)? };
    Ok(value)
}

fn user_info(process: HANDLE) -> Result<(Vec<u8>, bool)> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        let token = owned(token);
        let token = HANDLE(token.as_raw_handle());
        let mut length = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut length);
        let mut buffer = vec![0usize; (length as usize).div_ceil(std::mem::size_of::<usize>())];
        GetTokenInformation(
            token,
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            length,
            &mut length,
        )?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let sid = std::slice::from_raw_parts(
            user.User.Sid.0.cast::<u8>(),
            GetLengthSid(user.User.Sid) as usize,
        )
        .to_vec();
        let mut elevation = TOKEN_ELEVATION::default();
        GetTokenInformation(
            token,
            TokenElevation,
            Some(std::ptr::addr_of_mut!(elevation).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut length,
        )?;
        Ok((sid, elevation.TokenIsElevated != 0))
    }
}

fn image_path(handle: HANDLE) -> Result<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    let mut length = buffer.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )?
    };
    Ok(fs::canonicalize(PathBuf::from(
        std::ffi::OsString::from_wide(&buffer[..length as usize]),
    ))?)
}

fn target_image(path: &Path, target: &Path) -> bool {
    path.parent()
        .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(target.as_os_str()))
        && path.file_name().is_some_and(|name| {
            IMAGES
                .iter()
                .any(|image| name.eq_ignore_ascii_case(std::ffi::OsStr::new(image)))
        })
}

fn collect(target: &Path) -> Result<(Vec<Process>, bool)> {
    let own_session = session(std::process::id())?;
    let (own_sid, _) = user_info(unsafe { GetCurrentProcess() })?;
    let snapshot = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)? });
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut processes = Vec::new();
    let mut other_copy = false;
    unsafe { Process32FirstW(HANDLE(snapshot.as_raw_handle()), &mut entry)? };
    loop {
        let pid = entry.th32ProcessID;
        let end = entry
            .szExeFile
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
        if pid != std::process::id()
            && IMAGES.iter().any(|image| name.eq_ignore_ascii_case(image))
            && session(pid).ok() == Some(own_session)
        {
            let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
            let (handle, can_terminate) = unsafe {
                match OpenProcess(access | PROCESS_TERMINATE, false, pid) {
                    Ok(handle) => (Some(handle), true),
                    Err(_) => (OpenProcess(access, false, pid).ok(), false),
                }
            };
            if let Some(handle) = handle {
                let handle = owned(handle);
                let raw = HANDLE(handle.as_raw_handle());
                if let Ok(path) = image_path(raw) {
                    if target_image(&path, target) {
                        let (sid, elevated) = user_info(raw).with_context(|| format!("Cannot verify the owner of target process {pid}; administrator approval may be required"))?;
                        if sid == own_sid {
                            processes.push(Process {
                                pid,
                                handle,
                                can_terminate,
                                elevated,
                            });
                        } else {
                            other_copy = true;
                        }
                    } else {
                        other_copy = true;
                    }
                } else {
                    other_copy = true;
                }
            } else {
                other_copy = true;
            }
        }
        if let Err(error) = unsafe { Process32NextW(HANDLE(snapshot.as_raw_handle()), &mut entry) }
        {
            if error.code() != ERROR_NO_MORE_FILES.to_hresult() {
                return Err(error.into());
            }
            break;
        }
    }
    Ok((processes, other_copy))
}

fn request_shutdown(pipe_name: &str, targets: &[Process]) -> Result<Option<u32>> {
    let pipe = match OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(FILE_FLAG_OVERLAPPED.0)
        .security_qos_flags((SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION).0)
        .open(pipe_name)
    {
        Ok(pipe) => pipe,
        Err(_) => return Ok(None),
    };
    let raw = HANDLE(pipe.as_raw_handle());
    let mut server_pid = 0;
    unsafe { GetNamedPipeServerProcessId(raw, &mut server_pid)? };
    if !targets.iter().any(|p| p.pid == server_pid && p.running()) {
        return Ok(None);
    }
    crate::operation_log(format_args!(
        "Requesting normal shutdown of target Core (PID {server_pid})..."
    ));
    let event = owned(unsafe { CreateEventW(None, true, false, None)? });
    let mut overlapped = OVERLAPPED {
        hEvent: HANDLE(event.as_raw_handle()),
        ..Default::default()
    };
    let message = b"{\"type\":\"quit_shell\"}\n";
    let mut written = 0;
    let result = unsafe {
        WriteFile(
            raw,
            Some(message),
            Some(&mut written),
            Some(&mut overlapped),
        )
    };
    match result {
        Ok(()) => {}
        Err(error) if error.code() == ERROR_IO_PENDING.to_hresult() => unsafe {
            if WaitForSingleObject(overlapped.hEvent, 1000) == WAIT_OBJECT_0 {
                GetOverlappedResult(raw, &overlapped, &mut written, false)?;
            } else {
                let _ = CancelIoEx(raw, Some(&overlapped));
                let _ = GetOverlappedResult(raw, &overlapped, &mut written, true);
                bail!("Target Core did not accept the shutdown request in time");
            }
        },
        Err(error) => return Err(error.into()),
    }
    if written as usize != message.len() {
        bail!("Target Core received an incomplete shutdown request");
    }
    Ok(Some(server_pid))
}

unsafe extern "system" fn close_target_window(hwnd: HWND, data: LPARAM) -> BOOL {
    let targets = &*(data.0 as *const Vec<Process>);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if targets
        .iter()
        .any(|process| process.pid == pid && process.running())
    {
        let _ = PostMessageW(hwnd, WM_CLOSE, None, None);
    }
    true.into()
}

pub(super) fn permissions_denied(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<io::Error>()
            .is_some_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
            || cause
                .downcast_ref::<windows::core::Error>()
                .is_some_and(|e| e.code() == ERROR_ACCESS_DENIED.to_hresult())
    })
}

pub(super) fn prepare_target(install_dir: &Path) -> Result<PreparationGuard> {
    prepare(
        install_dir,
        PIPE_NAME,
        INSTANCE_MUTEX_NAME,
        Duration::from_secs(8),
        true,
    )
}

fn usage_trace_guid(session_id: u32) -> windows::core::GUID {
    windows::core::GUID::from_u128(0xf17beed1_176c_49ff_b99a_128400000000 ^ session_id as u128)
}

fn stop_usage_trace() -> Result<()> {
    let session_id = session(std::process::id())?;
    let name = wide(std::ffi::OsStr::new(&format!(
        "Celestia-X1-Usage-{session_id}-0"
    )));
    #[repr(C)]
    struct Properties {
        header: EVENT_TRACE_PROPERTIES,
        names: [u16; 1024],
    }
    let mut properties = Properties {
        header: Default::default(),
        names: [0; 1024],
    };
    properties.header.Wnode.BufferSize = std::mem::size_of::<Properties>() as u32;
    let status = unsafe {
        ControlTraceW(
            Default::default(),
            PCWSTR(name.as_ptr()),
            &mut properties.header,
            EVENT_TRACE_CONTROL_QUERY,
        )
    };
    if status == ERROR_WMI_INSTANCE_NOT_FOUND {
        return Ok(());
    }
    status
        .ok()
        .context("Cannot inspect target usage counters before stopping the helper")?;
    if properties.header.Wnode.Guid != usage_trace_guid(session_id) {
        bail!("The usage trace has a different owner. No helper was forcibly stopped.");
    }
    crate::operation_log(format_args!(
        "Stopping the target's remaining local usage counters..."
    ));
    unsafe {
        ControlTraceW(
            Default::default(),
            PCWSTR(name.as_ptr()),
            &mut properties.header,
            EVENT_TRACE_CONTROL_STOP,
        )
    }
    .ok()
    .context("Cannot stop target usage counters; administrator approval may be required")?;
    Ok(())
}

fn prepare(
    install_dir: &Path,
    pipe: &str,
    instance_name: &str,
    timeout: Duration,
    restore: bool,
) -> Result<PreparationGuard> {
    if !install_dir.exists() {
        return Ok(PreparationGuard {
            _instance: None,
            restore_desktop: false,
        });
    }
    let target =
        fs::canonicalize(install_dir).context("Cannot resolve selected installation directory")?;
    crate::operation_log(format_args!(
        "Detecting Celestia processes in {}...",
        install_dir.display()
    ));
    let (initial, other_copy) = collect(&target)?;
    let instance = if other_copy && instance_name == INSTANCE_MUTEX_NAME {
        None
    } else {
        let name = wide(std::ffi::OsStr::new(instance_name));
        Some(owned(unsafe {
            CreateMutexW(None, false, PCWSTR(name.as_ptr()))?
        }))
    };
    let current_lease = restore
        .then(|| RuntimeLease::read(&runtime_lease_path()).ok())
        .flatten();
    let owns_lease = current_lease
        .as_ref()
        .is_some_and(|lease| initial.iter().any(|p| p.pid == lease.owner_pid));
    let mut guard = PreparationGuard {
        _instance: instance,
        restore_desktop: !other_copy && (current_lease.is_none() || owns_lease),
    };
    let lease = current_lease.filter(|_| owns_lease && !other_copy);
    if !initial.is_empty() {
        crate::operation_log(format_args!("Found {} target process(es). Other installations and launched applications are excluded.", initial.len()));
        let core_pid = match request_shutdown(pipe, &initial) {
            Ok(pid) => pid,
            Err(error) => {
                crate::operation_log(format_args!(
                    "Normal shutdown request failed: {error:#}. Waiting before targeted cleanup."
                ));
                None
            }
        };
        if core_pid.is_none() {
            if let Err(error) = unsafe {
                EnumWindows(
                    Some(close_target_window),
                    LPARAM(&initial as *const _ as isize),
                )
            } {
                crate::operation_log(format_args!("Target window close request was unavailable ({error}); process cleanup will continue."));
            }
        }
        crate::operation_log(format_args!(
            "Waiting for target processes to exit and release files..."
        ));
        let deadline = Instant::now() + timeout;
        while initial.iter().any(Process::running) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        if let Some(pid) = core_pid {
            if let Some(core) = initial.iter().find(|p| p.pid == pid && p.running()) {
                crate::operation_log(format_args!(
                    "Stopping unresponsive target Core (PID {pid})..."
                ));
                core.terminate()?;
                // A live watchdog gets time to restore Explorer before orphan cleanup.
                std::thread::sleep(Duration::from_millis(350));
            }
        }
    }
    let mut usage_stopped = false;
    for _ in 0..3 {
        let (remaining, other_copy_now) = collect(&target)?;
        guard.restore_desktop &= !other_copy_now;
        if remaining.is_empty() {
            break;
        }
        if restore
            && !other_copy
            && !other_copy_now
            && !usage_stopped
            && remaining.iter().any(|process| process.elevated)
        {
            stop_usage_trace()?;
            usage_stopped = true;
        }
        for process in remaining {
            crate::operation_log(format_args!(
                "Stopping remaining target process (PID {})...",
                process.pid
            ));
            process.terminate()?;
        }
    }
    if !collect(&target)?.0.is_empty() {
        bail!("Celestia processes from the selected installation are still running. No files were replaced. Retry installation.");
    }
    if let Some(lease) = lease.filter(|_| guard.restore_desktop) {
        if RuntimeLease::read(&runtime_lease_path())
            .ok()
            .is_some_and(|current| {
                current.owner_pid == lease.owner_pid
                    && current.created_at_utc == lease.created_at_utc
            })
        {
            crate::operation_log(format_args!(
                "Restoring Explorer from the target's runtime lease..."
            ));
            restore_explorer(&lease)?;
        }
    }
    crate::operation_log(format_args!(
        "Checking that installation files can be replaced..."
    ));
    verify_replaceable(&target)?;
    crate::operation_log(format_args!("Target is ready for installation."));
    Ok(guard)
}

pub(super) fn verify_replaceable(target: &Path) -> Result<()> {
    if !target.exists() {
        return Ok(());
    }
    verify_replaceable_files(target, &fs::canonicalize(std::env::current_exe()?)?)
}

fn verify_replaceable_files(target: &Path, current: &Path) -> Result<()> {
    for entry in fs::read_dir(target)? {
        let path = entry?.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            bail!("Installation contains a linked file or directory: {}. Resolve the link before retrying.", path.display());
        }
        if metadata.is_dir() {
            verify_replaceable_files(&path, current)?;
        } else {
            if fs::canonicalize(&path)?
                .as_os_str()
                .eq_ignore_ascii_case(current.as_os_str())
            {
                continue;
            }
            let name = wide(path.as_os_str());
            let file = unsafe {
                CreateFileW(
                    PCWSTR(name.as_ptr()),
                    (FILE_GENERIC_WRITE | DELETE).0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_OPEN_REPARSE_POINT,
                    None,
                )
            };
            let _file = owned(file.with_context(|| format!("Cannot replace {}. The file is locked or access is denied. No installation files were changed. Close the application using it and retry, or approve administrator access if requested.", path.display()))?);
        }
    }
    Ok(())
}

unsafe extern "system" fn restore_tray(hwnd: HWND, data: LPARAM) -> BOOL {
    let mut class = [0u16; 64];
    let length = GetClassNameW(hwnd, &mut class);
    let name = String::from_utf16_lossy(&class[..length.max(0) as usize]);
    if name != "Shell_TrayWnd" && name != "Shell_SecondaryTrayWnd" {
        return true.into();
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return true.into();
    };
    let process = owned(process);
    if !image_path(HANDLE(process.as_raw_handle()))
        .ok()
        .and_then(|p| {
            p.file_name()
                .map(|n| n.eq_ignore_ascii_case(std::ffi::OsStr::new("explorer.exe")))
        })
        .unwrap_or(false)
    {
        return true.into();
    }
    if name == "Shell_TrayWnd" {
        let mut bar = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            lParam: data,
            ..Default::default()
        };
        SHAppBarMessage(ABM_SETSTATE, &mut bar);
    }
    let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if style & WS_EX_LAYERED.0 as isize != 0 {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !(WS_EX_LAYERED.0 as isize));
    }
    let _ = SetWindowRgn(hwnd, HRGN::default(), true);
    let mut rect = RECT::default();
    let mut monitor = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetWindowRect(hwnd, &mut rect).is_ok()
        && GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY),
            &mut monitor,
        )
        .as_bool()
        && rect.top >= monitor.rcMonitor.bottom
    {
        let _ = SetWindowPos(
            hwnd,
            None,
            monitor.rcMonitor.left,
            monitor.rcMonitor.bottom - (rect.bottom - rect.top).max(48),
            0,
            0,
            SWP_ASYNCWINDOWPOS | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let _ = ShowWindowAsync(hwnd, SW_SHOWNA);
    true.into()
}

fn restore_explorer(lease: &RuntimeLease) -> Result<()> {
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut work_area_result = Ok(());
        for edge in &lease.taskbar_edges {
            let [left, top, right, bottom, reserved] = *edge;
            let rect = RECT {
                left,
                top,
                right,
                bottom,
            };
            let mut monitor = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromRect(&rect, MONITOR_DEFAULTTOPRIMARY),
                &mut monitor,
            )
            .as_bool()
                && monitor.rcMonitor == rect
                && monitor.rcWork.bottom == bottom
                && reserved > monitor.rcWork.top
                && reserved < bottom
            {
                monitor.rcWork.bottom = reserved;
                if let Err(error) = SystemParametersInfoW(
                    SPI_SETWORKAREA,
                    0,
                    Some(std::ptr::addr_of_mut!(monitor.rcWork).cast()),
                    Default::default(),
                ) {
                    work_area_result = Err(error);
                }
            }
        }
        let result = EnumWindows(
            Some(restore_tray),
            LPARAM(lease.original_taskbar_appbar_state as isize),
        );
        if !old.is_invalid() {
            SetThreadDpiAwarenessContext(old);
        }
        result?;
        work_area_result.context("Could not restore the target's previous desktop work area")?;
    }
    fs::remove_file(runtime_lease_path())
        .context("Explorer was restored, but the runtime lease could not be removed")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use windows::Win32::Foundation::{
        GetLastError, ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE,
    };
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
    };

    struct Fixture {
        root: PathBuf,
        children: Vec<Child>,
    }

    impl Fixture {
        fn new(name: &str) -> Result<Self> {
            let root = std::env::temp_dir().join(format!(
                "celestia-process-test-{}-{}-{name}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_nanos()
            ));
            fs::create_dir_all(&root)?;
            Ok(Self {
                root,
                children: Vec::new(),
            })
        }

        fn start(&mut self, folder: &str, image: &str, mode: &str) -> Result<usize> {
            let directory = self.root.join(folder);
            fs::create_dir_all(&directory)?;
            let exe = directory.join(image);
            fs::copy(std::env::current_exe()?, &exe)?;
            let marker = self.root.join(format!("ready-{}", self.children.len()));
            let child = Command::new(&exe)
                .args([
                    "--exact",
                    "processes::tests::isolated_process_fixture",
                    "--nocapture",
                ])
                .env("CELESTIA_PROCESS_FIXTURE", mode)
                .env("CELESTIA_PROCESS_READY", &marker)
                .env("CELESTIA_PROCESS_PIPE", self.pipe())
                .creation_flags(0x0800_0000)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            self.children.push(child);
            let started = Instant::now();
            while !marker.exists() {
                if started.elapsed() > Duration::from_secs(10) {
                    bail!("Fixture did not start");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(self.children.len() - 1)
        }

        fn pipe(&self) -> String {
            format!(
                r"\\.\pipe\{}",
                self.root.file_name().unwrap().to_string_lossy()
            )
        }

        fn instance(&self) -> String {
            format!(
                r"Local\{}",
                self.root.file_name().unwrap().to_string_lossy()
            )
        }

        fn prepare(&self, folder: &str, timeout: Duration) -> Result<PreparationGuard> {
            prepare(
                &self.root.join(folder),
                &self.pipe(),
                &self.instance(),
                timeout,
                false,
            )
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            for child in &mut self.children {
                let _ = child.kill();
                let _ = child.wait();
            }
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn isolated_process_fixture() -> Result<()> {
        let Ok(mode) = std::env::var("CELESTIA_PROCESS_FIXTURE") else {
            return Ok(());
        };
        let marker = PathBuf::from(std::env::var("CELESTIA_PROCESS_READY")?);
        if mode == "self-preflight" {
            let current = std::env::current_exe()?;
            assert!(OpenOptions::new().write(true).open(&current).is_err());
            fs::write(marker, [])?;
            return verify_replaceable(current.parent().unwrap());
        }
        if mode == "graceful" {
            let name = wide(std::ffi::OsStr::new(&std::env::var(
                "CELESTIA_PROCESS_PIPE",
            )?));
            let raw = unsafe {
                CreateNamedPipeW(
                    PCWSTR(name.as_ptr()),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    4096,
                    4096,
                    0,
                    None,
                )
            };
            assert_ne!(raw, INVALID_HANDLE_VALUE);
            let file = unsafe { std::fs::File::from_raw_handle(raw.0) };
            fs::write(&marker, [])?;
            if let Err(error) = unsafe { ConnectNamedPipe(raw, None) } {
                assert_eq!(error.code(), ERROR_PIPE_CONNECTED.to_hresult());
            }
            let mut message = String::new();
            BufReader::new(file).read_line(&mut message)?;
            if message.is_empty() {
                std::thread::sleep(Duration::from_secs(60));
                return Ok(());
            }
            assert_eq!(message, "{\"type\":\"quit_shell\"}\n");
            fs::write(marker.with_extension("clean"), [])?;
            return Ok(());
        }
        if mode == "launch-app" {
            let app = marker.parent().unwrap().join("LaunchedMusicApp.exe");
            fs::copy(std::env::current_exe()?, &app)?;
            let _child = Command::new(app)
                .args(["--exact", "processes::tests::isolated_process_fixture"])
                .env("CELESTIA_PROCESS_FIXTURE", "sleep")
                .env("CELESTIA_PROCESS_READY", marker.with_extension("app"))
                .creation_flags(0x0800_0000)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            fs::write(&marker, _child.id().to_string())?;
            std::thread::sleep(Duration::from_secs(60));
            return Ok(());
        }
        fs::write(marker, [])?;
        std::thread::sleep(Duration::from_secs(60));
        Ok(())
    }

    #[test]
    fn preflight_skips_the_running_setup_in_its_own_directory() -> Result<()> {
        let mut fixture = Fixture::new("self-preflight")?;
        let child = fixture.start("selected", "celestia-setup.exe", "self-preflight")?;
        assert!(fixture.children[child].wait()?.success());
        Ok(())
    }

    #[test]
    fn normal_shutdown_is_sent_only_to_the_selected_installation() -> Result<()> {
        let mut fixture = Fixture::new("graceful")?;
        let child = fixture.start("selected", "Celestia-X1.exe", "graceful")?;
        let _guard = fixture.prepare("selected", Duration::from_secs(4))?;
        assert!(fixture.children[child].wait()?.success());
        assert!(fixture.root.join("ready-0.clean").exists());
        Ok(())
    }

    #[test]
    fn orphan_cleanup_preserves_other_copies_and_unrelated_apps() -> Result<()> {
        let mut fixture = Fixture::new("orphans")?;
        let shell = fixture.start("selected", "Celestia-X1.exe", "sleep")?;
        let watchdog = fixture.start("selected", "celestia-watchdog.exe", "sleep")?;
        let other = fixture.start("other-copy", "Celestia-X1.exe", "sleep")?;
        let app = fixture.start("selected", "MusicApp.exe", "sleep")?;
        // The unrelated running program is intentionally outside the update payload.
        let app_handle = fixture.children[app].as_raw_handle();
        let error = fixture
            .prepare("selected", Duration::from_millis(40))
            .err()
            .expect("Unrelated app still locks its own file");
        assert!(!permissions_denied(&error));
        assert!(fixture.children[shell].try_wait()?.is_some());
        assert!(fixture.children[watchdog].try_wait()?.is_some());
        assert!(fixture.children[other].try_wait()?.is_none());
        assert!(fixture.children[app].try_wait()?.is_none());
        assert_ne!(
            unsafe { WaitForSingleObject(HANDLE(app_handle), 0) },
            WAIT_OBJECT_0
        );
        Ok(())
    }

    #[test]
    fn normal_shutdown_never_signals_a_different_copy_pipe() -> Result<()> {
        let mut fixture = Fixture::new("different-pipe")?;
        let selected = fixture.start("selected", "Celestia-X1.exe", "sleep")?;
        let other = fixture.start("other-copy", "Celestia-X1.exe", "graceful")?;
        let _guard = fixture.prepare("selected", Duration::from_millis(40))?;
        assert!(!_guard.may_restore_desktop());
        assert!(fixture.children[selected].try_wait()?.is_some());
        assert!(fixture.children[other].try_wait()?.is_none());
        assert!(!fixture.root.join("ready-1.clean").exists());
        Ok(())
    }

    #[test]
    fn preparation_holds_instance_mutex_until_file_replacement_finishes() -> Result<()> {
        let mut fixture = Fixture::new("restart")?;
        fixture.start("selected", "Celestia-X1.exe", "sleep")?;
        // Test only the isolated mutex, never the user's live single-instance object.
        let guard = fixture.prepare("selected", Duration::from_millis(40))?;
        let name = wide(std::ffi::OsStr::new(&fixture.instance()));
        let reopened = owned(unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr()))? });
        assert_eq!(unsafe { GetLastError() }, ERROR_ALREADY_EXISTS);
        drop(reopened);
        drop(guard);
        let _fresh = owned(unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr()))? });
        assert_ne!(unsafe { GetLastError() }, ERROR_ALREADY_EXISTS);
        Ok(())
    }

    #[test]
    fn locked_or_readonly_files_abort_before_replacement() -> Result<()> {
        let fixture = Fixture::new("locked-file")?;
        let path = fixture.root.join("celestia_core.dll");
        fs::write(&path, b"original")?;
        let locked = OpenOptions::new().read(true).share_mode(0).open(&path)?;
        assert!(verify_replaceable(&fixture.root).is_err());
        drop(locked);
        let mut permissions = fs::metadata(&path)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions)?;
        let error = verify_replaceable(&fixture.root).unwrap_err();
        assert!(permissions_denied(&error));
        let mut permissions = fs::metadata(&path)?.permissions();
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions)?;
        verify_replaceable(&fixture.root)?;
        assert_eq!(fs::read(path)?, b"original");
        Ok(())
    }

    #[test]
    fn target_matching_requires_exact_installation_and_known_role() {
        let root = Path::new(r"E:\Apps\Celestia-X1");
        assert!(target_image(&root.join("Celestia-X1.exe"), root));
        assert!(!target_image(&root.join("MusicBee.exe"), root));
        assert!(!target_image(&root.join("celestia-setup.exe"), root));
        assert!(!target_image(
            Path::new(r"E:\Apps\Celestia-X1-copy\Celestia-X1.exe"),
            root
        ));
        assert!(!target_image(
            Path::new(r"E:\Apps\Celestia-X1\other\Celestia-X1.exe"),
            root
        ));
    }

    #[test]
    fn trace_identity_is_the_current_helper_guid_with_session_isolation() {
        assert_eq!(
            usage_trace_guid(1),
            windows::core::GUID::from_u128(0xf17beed1_176c_49ff_b99a_128400000001)
        );
        assert_ne!(usage_trace_guid(1), usage_trace_guid(2));
    }

    #[test]
    fn denied_termination_reports_permission_without_killing_the_process() -> Result<()> {
        let mut fixture = Fixture::new("denied")?;
        let child = fixture.start("selected", "Celestia-X1.exe", "sleep")?;
        let target = fs::canonicalize(fixture.root.join("selected"))?;
        let mut process = collect(&target)?.0.pop().expect("Target process");
        process.can_terminate = false;
        assert!(permissions_denied(&process.terminate().unwrap_err()));
        assert!(fixture.children[child].try_wait()?.is_none());
        Ok(())
    }

    #[test]
    fn an_application_launched_by_the_target_process_survives_cleanup() -> Result<()> {
        let mut fixture = Fixture::new("launched-app")?;
        fixture.start("selected", "Celestia-X1.exe", "launch-app")?;
        let pid: u32 = fs::read_to_string(fixture.root.join("ready-0"))?.parse()?;
        let app = owned(unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE,
                false,
                pid,
            )?
        });
        let expected = fs::canonicalize(fixture.root.join("LaunchedMusicApp.exe"))?;
        assert_eq!(image_path(HANDLE(app.as_raw_handle()))?, expected);
        struct AppCleanup(OwnedHandle);
        impl Drop for AppCleanup {
            fn drop(&mut self) {
                unsafe {
                    let _ = TerminateProcess(HANDLE(self.0.as_raw_handle()), 0);
                    let _ = WaitForSingleObject(HANDLE(self.0.as_raw_handle()), 3000);
                }
            }
        }
        let app = AppCleanup(app);
        let _guard = fixture.prepare("selected", Duration::from_millis(40))?;
        assert_ne!(
            unsafe { WaitForSingleObject(HANDLE(app.0.as_raw_handle()), 0) },
            WAIT_OBJECT_0
        );
        Ok(())
    }
}

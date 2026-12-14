//! Embedded Watchdog Mode for Single-Executable `Celestia-X1.exe --watchdog`.
//!
//! Runs in a dedicated child process (`Celestia-X1.exe --watchdog --watch-pid <PID> --lease <PATH>`)
//! loading ONLY `celestia_core.dll` (zero Qt DLLs, ~1.5 MB RAM).
//! If the parent Core process dies before signaling the release event, this watchdog immediately
//! reads `runtime-lease.json` and restores Windows Explorer's taskbar.

use celestia_protocol::lease::RuntimeLease;
use celestia_protocol::{
    runtime_lease_path, WATCHDOG_READY_EVENT_PREFIX, WATCHDOG_RELEASE_EVENT_PREFIX,
};
use std::env;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HANDLE, HWND, LPARAM, RECT, WAIT_OBJECT_0};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, SetWindowRgn, HRGN, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Threading::{
    OpenEventW, OpenProcess, SetEvent, WaitForMultipleObjects, EVENT_MODIFY_STATE, INFINITE,
    PROCESS_SYNCHRONIZE, SYNCHRONIZATION_ACCESS_RIGHTS,
};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_SETSTATE, ABS_ALWAYSONTOP, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, GWL_EXSTYLE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOWNA,
    WS_EX_LAYERED,
};

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

unsafe fn uncloak_hwnd(hwnd: HWND) {
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if (ex & (WS_EX_LAYERED.0 as isize)) != 0 {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
    }
    let _ = SetWindowRgn(hwnd, HRGN::default(), true);
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_ok() {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut mi).as_bool() && rc.top >= mi.rcMonitor.bottom {
            let h = (rc.bottom - rc.top).max(48);
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                mi.rcMonitor.left,
                mi.rcMonitor.bottom - h,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
    let _ = ShowWindow(hwnd, SW_SHOWNA);
}

unsafe extern "system" fn show_secondary_tray_proc(hwnd: HWND, _lparam: LPARAM) -> BOOL {
    let mut buf = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut buf);
    if len > 0 {
        let name = String::from_utf16_lossy(&buf[..len as usize]);
        if name == "Shell_SecondaryTrayWnd" {
            uncloak_hwnd(hwnd);
        }
    }
    BOOL(1)
}

fn restore_windows_taskbar(lease_path: &PathBuf) {
    let lease = RuntimeLease::read(lease_path).ok();
    let target_state = lease
        .as_ref()
        .map(|l| l.original_taskbar_appbar_state)
        .unwrap_or(ABS_ALWAYSONTOP);

    unsafe {
        let primary_class = to_wide("Shell_TrayWnd");
        if let Ok(primary_hwnd) = FindWindowW(PCWSTR(primary_class.as_ptr()), PCWSTR::null()) {
            if !primary_hwnd.0.is_null() {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: primary_hwnd,
                    lParam: LPARAM(target_state as isize),
                    ..Default::default()
                };
                SHAppBarMessage(ABM_SETSTATE, &mut abd);
                uncloak_hwnd(primary_hwnd);
            }
        }
        let _ = EnumWindows(Some(show_secondary_tray_proc), LPARAM(0));
    }

    let _ = std::fs::remove_file(lease_path);
}

pub fn run_watchdog_from_args() {
    let args: Vec<String> = env::args().collect();

    if args.iter().any(|a| a == "--restore-now") {
        restore_windows_taskbar(&runtime_lease_path());
        return;
    }

    let mut parent_pid: Option<u32> = None;
    let mut lease_path = runtime_lease_path();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--watch-pid" if i + 1 < args.len() => {
                parent_pid = args[i + 1].parse::<u32>().ok();
                i += 2;
            }
            "--lease" if i + 1 < args.len() => {
                lease_path = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            _ => i += 1,
        }
    }

    let Some(pid) = parent_pid else {
        restore_windows_taskbar(&lease_path);
        return;
    };

    unsafe {
        let Ok(parent_handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            restore_windows_taskbar(&lease_path);
            return;
        };

        let ready_name = to_wide(&format!("{WATCHDOG_READY_EVENT_PREFIX}{pid}"));
        let release_name = to_wide(&format!("{WATCHDOG_RELEASE_EVENT_PREFIX}{pid}"));

        let release_handle = OpenEventW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
            false,
            PCWSTR(release_name.as_ptr()),
        )
        .ok();

        if let Ok(ready_handle) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(ready_name.as_ptr()))
        {
            let _ = SetEvent(ready_handle);
            let _ = CloseHandle(ready_handle);
        }

        let should_restore = if let Some(rel) = release_handle {
            let handles: [HANDLE; 2] = [parent_handle, rel];
            let wait_res = WaitForMultipleObjects(&handles, false, INFINITE);
            let _ = CloseHandle(rel);
            wait_res == WAIT_OBJECT_0
        } else {
            let handles: [HANDLE; 1] = [parent_handle];
            let _ = WaitForMultipleObjects(&handles, false, INFINITE);
            true
        };

        let _ = CloseHandle(parent_handle);

        if should_restore {
            restore_windows_taskbar(&lease_path);
        }
    }
}

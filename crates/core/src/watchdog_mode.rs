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
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_GETTASKBARPOS, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE,
    APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWL_EXSTYLE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOWNA, WS_EX_LAYERED,
};

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn set_taskbar_state(state: u32) -> bool {
    let Some(hwnd) = crate::taskbar::find_explorer_primary_tray() else {
        return false;
    };
    unsafe {
        let mut data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            lParam: LPARAM(state as isize),
            ..Default::default()
        };
        // GETSTATE returns zero both for the normal state and an unavailable shell.
        if SHAppBarMessage(ABM_GETTASKBARPOS, &mut data) == 0 {
            return false;
        }
        // Windows 7+ no longer reports ABS_ALWAYSONTOP in GETSTATE.
        let target = state & ABS_AUTOHIDE;
        if SHAppBarMessage(ABM_GETSTATE, &mut data) as u32 & ABS_AUTOHIDE != target {
            SHAppBarMessage(ABM_SETSTATE, &mut data);
        }
        SHAppBarMessage(ABM_GETSTATE, &mut data) as u32 & ABS_AUTOHIDE == target
    }
}

fn keep_taskbar_autohide(
    original: u32,
    mut set_state: impl FnMut(u32) -> bool,
    wait: impl FnOnce() -> Option<bool>,
) -> Option<bool> {
    if !set_state(original | ABS_AUTOHIDE) {
        let _ = set_state(original);
        return None;
    }
    let crashed = wait();
    if set_state(original) {
        crashed
    } else {
        None
    }
}

unsafe fn await_release(parent: HANDLE, ready: HANDLE, release: HANDLE) -> Option<bool> {
    if SetEvent(ready).is_err() {
        return None;
    }
    let result = WaitForMultipleObjects(&[parent, release], false, INFINITE);
    if result == WAIT_OBJECT_0 {
        Some(true)
    } else if result.0 == WAIT_OBJECT_0.0 + 1 {
        Some(false)
    } else {
        None
    }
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

fn restore_windows_taskbar(lease_path: &PathBuf) -> bool {
    let lease = RuntimeLease::read(lease_path).ok();
    if let Some(lease) = &lease {
        crate::taskbar::recover_work_areas(lease);
    }
    let target_state = lease
        .as_ref()
        .map(|l| l.original_taskbar_appbar_state)
        .unwrap_or(ABS_ALWAYSONTOP);

    let restored = set_taskbar_state(target_state);
    unsafe {
        if let Some(primary_hwnd) = crate::taskbar::find_explorer_primary_tray() {
            uncloak_hwnd(primary_hwnd);
        }
        let _ = EnumWindows(Some(show_secondary_tray_proc), LPARAM(0));
    }

    if restored {
        let _ = std::fs::remove_file(lease_path);
    }
    restored
}

pub fn run_watchdog_from_args() -> bool {
    let args: Vec<String> = env::args().collect();

    if args.iter().any(|a| a == "--restore-now") {
        return restore_windows_taskbar(&runtime_lease_path());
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
        return restore_windows_taskbar(&lease_path);
    };

    let Ok(lease) = RuntimeLease::read(&lease_path) else {
        return false;
    };
    if lease.owner_pid != pid {
        return false;
    }

    unsafe {
        let Ok(parent_handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            return restore_windows_taskbar(&lease_path);
        };

        let ready_name = to_wide(&format!("{WATCHDOG_READY_EVENT_PREFIX}{pid}"));
        let release_name = to_wide(&format!("{WATCHDOG_RELEASE_EVENT_PREFIX}{pid}"));

        let Ok(release_handle) = OpenEventW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
            false,
            PCWSTR(release_name.as_ptr()),
        ) else {
            let _ = CloseHandle(parent_handle);
            return false;
        };
        let Ok(ready_handle) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(ready_name.as_ptr()))
        else {
            let _ = CloseHandle(release_handle);
            let _ = CloseHandle(parent_handle);
            return false;
        };

        // Explorer's AppBar reservation survives ShowWindow/SPI_SETWORKAREA alone.
        let should_restore = keep_taskbar_autohide(
            lease.original_taskbar_appbar_state,
            set_taskbar_state,
            || await_release(parent_handle, ready_handle, release_handle),
        );
        let _ = CloseHandle(ready_handle);
        let _ = CloseHandle(release_handle);
        let _ = CloseHandle(parent_handle);

        if should_restore != Some(false) {
            return restore_windows_taskbar(&lease_path);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn an_unavailable_explorer_cannot_report_success_for_original_state_zero() {
        crate::running_apps::tests::on_private_desktop(|| {
            assert!(!set_taskbar_state(0));
            assert!(!set_taskbar_state(ABS_AUTOHIDE));
        });
    }

    #[test]
    fn keeper_releases_the_native_reservation_before_ready_and_restores_all_original_flags() {
        for original in [
            0,
            ABS_ALWAYSONTOP,
            ABS_AUTOHIDE,
            ABS_ALWAYSONTOP | ABS_AUTOHIDE,
        ] {
            for crashed in [false, true] {
                let states = RefCell::new(Vec::new());
                let result = keep_taskbar_autohide(
                    original,
                    |state| {
                        states.borrow_mut().push(state);
                        true
                    },
                    || {
                        assert_eq!(*states.borrow(), [original | ABS_AUTOHIDE]);
                        Some(crashed)
                    },
                );
                assert_eq!(result, Some(crashed));
                assert_eq!(*states.borrow(), [original | ABS_AUTOHIDE, original]);
            }
        }
    }

    #[test]
    fn failed_autohide_cannot_arm_the_keeper_and_attempts_original_state_recovery() {
        let mut states = Vec::new();
        let result = keep_taskbar_autohide(
            ABS_ALWAYSONTOP,
            |state| {
                states.push(state);
                state == ABS_ALWAYSONTOP
            },
            || panic!("a failed taskbar transition must not signal ready"),
        );
        assert_eq!(result, None);
        assert_eq!(states, [ABS_ALWAYSONTOP | ABS_AUTOHIDE, ABS_ALWAYSONTOP]);
    }

    #[test]
    fn failed_original_state_recovery_is_not_reported_as_a_normal_release() {
        let mut states = Vec::new();
        let result = keep_taskbar_autohide(
            0,
            |state| {
                states.push(state);
                state == ABS_AUTOHIDE
            },
            || Some(false),
        );
        assert_eq!(result, None);
        assert_eq!(states, [ABS_AUTOHIDE, 0]);
    }

    #[test]
    fn keeper_recovers_original_state_when_readiness_or_wait_fails() {
        let mut states = Vec::new();
        assert_eq!(
            keep_taskbar_autohide(
                0,
                |state| {
                    states.push(state);
                    true
                },
                || None
            ),
            None
        );
        assert_eq!(states, [ABS_AUTOHIDE, 0]);
    }

    #[test]
    fn release_wait_distinguishes_exit_release_and_invalid_handles() {
        use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
        unsafe {
            let parent = CreateEventW(None, true, false, PCWSTR::null()).unwrap();
            let ready = CreateEventW(None, true, false, PCWSTR::null()).unwrap();
            let release = CreateEventW(None, true, false, PCWSTR::null()).unwrap();
            assert_eq!(await_release(parent, HANDLE::default(), release), None);
            SetEvent(parent).unwrap();
            assert_eq!(await_release(parent, ready, release), Some(true));
            assert_eq!(WaitForSingleObject(ready, 0), WAIT_OBJECT_0);
            ResetEvent(parent).unwrap();
            ResetEvent(ready).unwrap();
            SetEvent(release).unwrap();
            assert_eq!(await_release(parent, ready, release), Some(false));
            assert_eq!(WaitForSingleObject(ready, 0), WAIT_OBJECT_0);
            assert_eq!(await_release(HANDLE::default(), ready, release), None);
            for handle in [parent, ready, release] {
                CloseHandle(handle).unwrap();
            }
        }
    }
}

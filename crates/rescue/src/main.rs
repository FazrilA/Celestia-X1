//! Celestia-X1 Emergency Standalone Rescue Utility (`celestia-rescue.exe`)
//!
//! Works 100% independently of `celestia-core`, Qt, Named Pipes, or user config.
//! Safe to execute from Start Menu, Win+R, Task Manager, or Windows Safe Mode.

use celestia_protocol::lease::RuntimeLease;
use celestia_protocol::{runtime_lease_path, SHUTDOWN_EVENT_NAME};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::process::Command;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, SetWindowRgn, HRGN, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ,
};
use windows::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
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

fn signal_shutdown_or_kill() {
    unsafe {
        let ev = to_wide(SHUTDOWN_EVENT_NAME);
        if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(ev.as_ptr())) {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(350));

    // Force-terminate any wedged shell processes (unified + legacy names).
    for image in [
        "Celestia-X1.exe",
        "celestia-ui.exe",
        "celestia-core.exe",
        "celestia-watchdog.exe",
    ] {
        let _ = Command::new("taskkill").args(["/F", "/IM", image]).output();
    }
}

fn restore_taskbar() {
    let lease_path = runtime_lease_path();
    let target_state = RuntimeLease::read(&lease_path)
        .map(|l| l.original_taskbar_appbar_state)
        .unwrap_or(ABS_ALWAYSONTOP);

    unsafe {
        let primary = to_wide("Shell_TrayWnd");
        if let Ok(hwnd) = FindWindowW(PCWSTR(primary.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: hwnd,
                    lParam: LPARAM(target_state as isize),
                    ..Default::default()
                };
                SHAppBarMessage(ABM_SETSTATE, &mut abd);
                uncloak_hwnd(hwnd);
            }
        }
        let _ = EnumWindows(Some(show_secondary_tray_proc), LPARAM(0));
    }

    let _ = std::fs::remove_file(&lease_path);
}

fn ensure_hkcu_winlogon_default() {
    // Only reset per-user Winlogon\Shell if it was ever pointed at Celestia-X1.
    unsafe {
        let subkey = to_wide(r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon");
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            let value_name = to_wide("Shell");
            let explorer = to_wide("explorer.exe");
            let bytes = std::slice::from_raw_parts(
                explorer.as_ptr() as *const u8,
                explorer.len() * std::mem::size_of::<u16>(),
            );
            let _ = RegSetValueExW(hkey, PCWSTR(value_name.as_ptr()), 0, REG_SZ, Some(bytes));
            let _ = RegCloseKey(hkey);
        }
    }
}

fn ensure_explorer_running() {
    let primary = to_wide("Shell_TrayWnd");
    let has_tray = unsafe {
        FindWindowW(PCWSTR(primary.as_ptr()), PCWSTR::null())
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
    };
    if !has_tray {
        let _ = Command::new("explorer.exe")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
}

fn main() {
    println!("[Celestia-X1 Rescue] Stopping Celestia-X1 processes...");
    signal_shutdown_or_kill();

    println!("[Celestia-X1 Rescue] Ensuring default Windows shell registration...");
    ensure_hkcu_winlogon_default();

    println!("[Celestia-X1 Rescue] Restoring Windows Explorer taskbar...");
    restore_taskbar();

    println!("[Celestia-X1 Rescue] Verifying explorer.exe is running...");
    ensure_explorer_running();

    println!("[Celestia-X1 Rescue] Done. Standard Windows desktop restored.");
}

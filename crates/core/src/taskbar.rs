//! Lease-before-hide Windows Taskbar controller guarded by `celestia-watchdog.exe`.

use anyhow::{anyhow, Context, Result};
use celestia_protocol::lease::RuntimeLease;
use celestia_protocol::{
    runtime_lease_path, WATCHDOG_READY_EVENT_PREFIX, WATCHDOG_RELEASE_EVENT_PREFIX,
};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tracing::{info, warn};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, GetMonitorInfoW, MonitorFromWindow, SetWindowRgn, HRGN, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowExW, GetClassNameW, GetMessageW, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsWindowVisible, PostThreadMessageW, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, EVENT_OBJECT_SHOW, GWL_EXSTYLE, MSG, SWP_HIDEWINDOW,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOWNA, WINEVENT_OUTOFCONTEXT, WM_QUIT,
    WS_EX_LAYERED,
};

static TASKBAR_HIDE_ACTIVE: AtomicBool = AtomicBool::new(false);
static SAVED_SECONDARY_RECTS: Mutex<Vec<(isize, RECT)>> = Mutex::new(Vec::new());

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn is_explorer_hwnd(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    crate::running_apps::process_info_for_pid(pid)
        .map(|(stem, _)| stem.eq_ignore_ascii_case("explorer"))
        .unwrap_or(false)
}

/// Finds Explorer's REAL `Shell_TrayWnd`, skipping our own `SysTrayMonitor`'s `Shell_TrayWnd`!
fn find_explorer_primary_tray() -> Option<HWND> {
    unsafe {
        let cls = to_wide("Shell_TrayWnd");
        let mut cur = HWND::default();
        loop {
            match FindWindowExW(HWND::default(), cur, PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                Ok(found) if !found.0.is_null() => {
                    cur = found;
                    if is_explorer_hwnd(found) {
                        return Some(found);
                    }
                }
                _ => break,
            }
        }
        None
    }
}

fn is_taskbar_class(hwnd: HWND) -> bool {
    unsafe {
        let mut buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut buf);
        if len <= 0 {
            return false;
        }
        let name = String::from_utf16_lossy(&buf[..len as usize]);
        (name == "Shell_TrayWnd" || name == "Shell_SecondaryTrayWnd") && is_explorer_hwnd(hwnd)
    }
}

/// Immediately hide & push a Windows 11 taskbar window below its monitor bounds + empty HRGN
/// so Explorer cannot flash a visible or black XAML Island strip during `Win+Ctrl+Left/Right`.
unsafe fn cloak_taskbar_hwnd(hwnd: HWND) {
    if !IsWindowVisible(hwnd).as_bool() {
        return;
    }

    // Never leave WS_EX_LAYERED on Win11 XAML Island taskbars (causes solid black boxes)
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if (ex & (WS_EX_LAYERED.0 as isize)) != 0 {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
    }

    // Record original on-screen rect before parking off-screen
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_ok() {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            if rc.top < mi.rcMonitor.bottom {
                let mut saved = SAVED_SECONDARY_RECTS.lock().unwrap();
                let key = hwnd.0 as isize;
                if !saved.iter().any(|(k, _)| *k == key) {
                    saved.push((key, rc));
                }
                // Park 400px below monitor bottom edge so DWM slide snapshots never capture it
                let _ = SetWindowPos(
                    hwnd,
                    HWND::default(),
                    rc.left,
                    mi.rcMonitor.bottom + 400,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW,
                );
            }
        }
    }

    let empty_rgn = CreateRectRgn(0, 0, 0, 0);
    if !empty_rgn.0.is_null() {
        let _ = SetWindowRgn(hwnd, empty_rgn, true);
    }
    let _ = ShowWindow(hwnd, SW_HIDE);
}

/// Restore full window region, original position, and visibility.
unsafe fn uncloak_taskbar_hwnd(hwnd: HWND) {
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    if (ex & (WS_EX_LAYERED.0 as isize)) != 0 {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
    }
    let _ = SetWindowRgn(hwnd, HRGN::default(), true);

    let restored_rc = {
        let mut saved = SAVED_SECONDARY_RECTS.lock().unwrap();
        let key = hwnd.0 as isize;
        saved
            .iter()
            .position(|(k, _)| *k == key)
            .map(|idx| saved.remove(idx).1)
    };
    if let Some(rc) = restored_rc {
        let _ = SetWindowPos(
            hwnd,
            HWND::default(),
            rc.left,
            rc.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    let _ = ShowWindow(hwnd, SW_SHOWNA);
}

/// Listen only for shows. SetWindowRgn itself emits EVENT_OBJECT_LOCATIONCHANGE.
unsafe extern "system" fn taskbar_winevent_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    // OBJID_WINDOW == 0
    if id_object != 0 || hwnd.0.is_null() || !TASKBAR_HIDE_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    if is_taskbar_class(hwnd) {
        cloak_taskbar_hwnd(hwnd);
    }
}

fn secondary_trays() -> Vec<HWND> {
    let mut windows = Vec::new();
    let mut prev = HWND::default();
    let class = windows::core::w!("Shell_SecondaryTrayWnd");
    // Collect before changing visibility, since showing a tray can reorder HWNDs.
    while let Ok(hwnd) = unsafe { FindWindowExW(HWND::default(), prev, class, PCWSTR::null()) } {
        if hwnd.0.is_null() || hwnd == prev || windows.contains(&hwnd) {
            break;
        }
        if is_explorer_hwnd(hwnd) {
            windows.push(hwnd);
        }
        prev = hwnd;
    }
    windows
}

pub struct TaskbarGuard {
    watchdog_exe: PathBuf,
    lease_path: PathBuf,
    active: bool,
    original_state: u32,
    watchdog_child: Option<Child>,
    ready_event: Option<HANDLE>,
    release_event: Option<HANDLE>,
    hook_thread_id: Option<u32>,
}

// Handles are only mutated behind a Mutex in Core.
unsafe impl Send for TaskbarGuard {}

impl TaskbarGuard {
    pub fn new(watchdog_exe: PathBuf) -> Self {
        Self {
            watchdog_exe,
            lease_path: runtime_lease_path(),
            active: false,
            original_state: ABS_ALWAYSONTOP,
            watchdog_child: None,
            ready_event: None,
            release_event: None,
            hook_thread_id: None,
        }
    }

    fn start_winevent_guard(&mut self) {
        if self.hook_thread_id.is_some() {
            return;
        }
        let explorer_pid = find_explorer_primary_tray()
            .map(|hwnd| {
                let mut pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                }
                pid
            })
            .unwrap_or(0);
        if explorer_pid == 0 {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel::<u32>();
        std::thread::spawn(move || unsafe {
            let tid = windows::Win32::System::Threading::GetCurrentThreadId();
            // Scope hook to explorer.exe PID so scrolling/moving windows in other apps (Task Manager,
            // browsers, games) never wakes this hook thread.
            let hook = SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                None,
                Some(taskbar_winevent_proc),
                explorer_pid,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if hook.0.is_null() {
                return;
            }
            if tx.send(tid).is_ok() {
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let _ = UnhookWinEvent(hook);
        });
        if let Ok(tid) = rx.recv_timeout(std::time::Duration::from_millis(500)) {
            self.hook_thread_id = Some(tid);
        }
    }

    fn stop_winevent_guard(&mut self) {
        if let Some(tid) = self.hook_thread_id.take() {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.active
    }

    pub fn watchdog_running(&self) -> bool {
        self.watchdog_child.is_some()
    }

    /// Re-hide primary/secondary Explorer taskbars if Windows 11 re-shows them
    /// (commonly happens on Monitor 2 `Shell_SecondaryTrayWnd` during Virtual Desktop switches).
    pub fn enforce_hidden_if_active(&self) {
        if !self.active {
            return;
        }
        unsafe {
            for hwnd in find_explorer_primary_tray()
                .into_iter()
                .chain(secondary_trays())
            {
                cloak_taskbar_hwnd(hwnd);
            }
        }
    }

    /// Enable Soft-Replacement Mode:
    /// 1. Snapshot original taskbar state & write `runtime-lease.json` atomically.
    /// 2. Spawn independent `celestia-watchdog.exe` and wait until armed (`WatchdogReady`).
    /// 3. Only AFTER watchdog confirms armed state, hide `Shell_TrayWnd`.
    pub fn enable_soft_replacement(&mut self) -> Result<()> {
        if self.active {
            return Ok(());
        }
        if !self.watchdog_exe.exists() {
            return Err(anyhow!(
                "Refusing to hide Windows taskbar: watchdog binary missing at {}",
                self.watchdog_exe.display()
            ));
        }

        let pid = std::process::id();
        let (original_state, primary_visible) = query_taskbar_state();
        self.original_state = original_state;

        let lease = RuntimeLease::new(pid, original_state, primary_visible, true);
        lease
            .write_atomic(&self.lease_path)
            .context("failed to write runtime lease before hiding taskbar")?;

        let ready_name = to_wide(&format!("{WATCHDOG_READY_EVENT_PREFIX}{pid}"));
        let release_name = to_wide(&format!("{WATCHDOG_RELEASE_EVENT_PREFIX}{pid}"));

        let (ready_ev, release_ev) = unsafe {
            let ready = CreateEventW(None, true, false, PCWSTR(ready_name.as_ptr()))
                .context("CreateEventW(ready) failed")?;
            let release = CreateEventW(None, true, false, PCWSTR(release_name.as_ptr()))
                .context("CreateEventW(release) failed")?;
            (ready, release)
        };

        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = Command::new(&self.watchdog_exe);
        let is_unified = self
            .watchdog_exe
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| n.eq_ignore_ascii_case("Celestia-X1.exe"))
            .unwrap_or(false);
        if is_unified {
            cmd.arg("--watchdog");
        }
        let child = cmd
            .args([
                "--watch-pid",
                &pid.to_string(),
                "--lease",
                &self.lease_path.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .with_context(|| format!("failed to spawn watchdog {}", self.watchdog_exe.display()))?;

        // Invariant: wait up to 4000ms for watchdog armed signal before hiding anything.
        let armed = unsafe { WaitForSingleObject(ready_ev, 4000) == WAIT_OBJECT_0 };
        if !armed {
            warn!("Watchdog did not signal ready within 4s; aborting taskbar hide!");
            unsafe {
                let _ = SetEvent(release_ev);
                let _ = CloseHandle(ready_ev);
                let _ = CloseHandle(release_ev);
            }
            let _ = std::fs::remove_file(&self.lease_path);
            return Err(anyhow!(
                "Watchdog failed to arm in time; taskbar left visible"
            ));
        }

        self.ready_event = Some(ready_ev);
        self.release_event = Some(release_ev);
        self.watchdog_child = Some(child);

        TASKBAR_HIDE_ACTIVE.store(true, Ordering::SeqCst);
        self.start_winevent_guard();
        hide_windows_taskbar();
        self.active = true;
        info!(
            show_hook = self.hook_thread_id.is_some(),
            "Soft-Replacement active (watchdog armed)"
        );
        Ok(())
    }

    /// Gracefully restore Windows taskbar and disarm the watchdog.
    pub fn disable_soft_replacement(&mut self) {
        if !self.active && self.watchdog_child.is_none() {
            return;
        }

        TASKBAR_HIDE_ACTIVE.store(false, Ordering::SeqCst);
        self.stop_winevent_guard();

        if let Some(rel) = self.release_event.take() {
            unsafe {
                let _ = SetEvent(rel);
                let _ = CloseHandle(rel);
            }
        }
        if let Some(ready) = self.ready_event.take() {
            unsafe {
                let _ = CloseHandle(ready);
            }
        }
        if let Some(mut child) = self.watchdog_child.take() {
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(750);
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Ok(None) => {
                        warn!("Watchdog did not exit after release; terminating it before taskbar restore");
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    Err(err) => {
                        warn!(%err, "Could not observe watchdog exit; terminating it before taskbar restore");
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                }
            }
        }

        restore_windows_taskbar(self.original_state);
        let _ = std::fs::remove_file(&self.lease_path);
        self.active = false;
        info!("Soft-Replacement disabled (Windows taskbar restored)");
    }

    pub fn resolve_sibling_exe(name: &str) -> PathBuf {
        let mut p = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("."));
        p.set_file_name(name);
        if p.exists() {
            return p;
        }
        Path::new(name).to_path_buf()
    }
}

impl Drop for TaskbarGuard {
    fn drop(&mut self) {
        self.disable_soft_replacement();
    }
}

fn query_taskbar_state() -> (u32, bool) {
    unsafe {
        if let Some(hwnd) = find_explorer_primary_tray() {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                ..Default::default()
            };
            let state = SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32;
            let visible = IsWindowVisible(hwnd).as_bool();
            return (state, visible);
        }
    }
    (ABS_ALWAYSONTOP, true)
}

fn hide_windows_taskbar() {
    unsafe {
        if let Some(hwnd) = find_explorer_primary_tray() {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                lParam: LPARAM(ABS_AUTOHIDE as isize),
                ..Default::default()
            };
            SHAppBarMessage(ABM_SETSTATE, &mut abd);
            cloak_taskbar_hwnd(hwnd);
        }
        for hwnd in secondary_trays() {
            cloak_taskbar_hwnd(hwnd);
        }
    }
}

fn restore_windows_taskbar(original_state: u32) {
    unsafe {
        if let Some(hwnd) = find_explorer_primary_tray() {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: hwnd,
                lParam: LPARAM(original_state as isize),
                ..Default::default()
            };
            SHAppBarMessage(ABM_SETSTATE, &mut abd);
            uncloak_taskbar_hwnd(hwnd);
        }
        for hwnd in secondary_trays() {
            uncloak_taskbar_hwnd(hwnd);
        }
    }
}

#[test]
fn repeated_hide_does_not_generate_more_location_events() {
    use crate::running_apps::tests::{fixture, on_private_desktop, pump_messages};
    use std::sync::atomic::AtomicUsize;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyWindow, EVENT_OBJECT_LOCATIONCHANGE, WS_POPUP, WS_VISIBLE,
    };

    static EVENTS: AtomicUsize = AtomicUsize::new(0);
    unsafe extern "system" fn count(
        _: HWINEVENTHOOK,
        _: u32,
        _: HWND,
        object: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        if object == 0 {
            EVENTS.fetch_add(1, Ordering::Relaxed);
        }
    }
    on_private_desktop(|| unsafe {
        let hwnd = fixture(WS_POPUP | WS_VISIBLE, HWND::default());
        let hook = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(count),
            std::process::id(),
            GetCurrentThreadId(),
            WINEVENT_OUTOFCONTEXT,
        );
        assert!(!hook.0.is_null());
        cloak_taskbar_hwnd(hwnd);
        assert!(!IsWindowVisible(hwnd).as_bool());
        pump_messages();
        let initial = EVENTS.swap(0, Ordering::Relaxed);
        for _ in 0..100 {
            cloak_taskbar_hwnd(hwnd);
            pump_messages();
        }
        let repeats = EVENTS.load(Ordering::Relaxed);
        let _ = UnhookWinEvent(hook);
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        assert!(IsWindowVisible(hwnd).as_bool());
        cloak_taskbar_hwnd(hwnd);
        assert!(!IsWindowVisible(hwnd).as_bool());
        uncloak_taskbar_hwnd(hwnd);
        assert!(IsWindowVisible(hwnd).as_bool());
        DestroyWindow(hwnd).unwrap();
        assert!(initial > 0);
        assert_eq!(repeats, 0);
    });
}

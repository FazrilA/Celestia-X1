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
    CreateRectRgn, GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, SetWindowRgn, HRGN,
    MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, FindWindowExW, GetClassNameW, GetMessageW, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, PostThreadMessageW,
    SendMessageTimeoutW, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, SystemParametersInfoW,
    TranslateMessage, EVENT_OBJECT_SHOW, GWL_EXSTYLE, MONITORINFOF_PRIMARY, MSG, SMTO_ABORTIFHUNG,
    SMTO_BLOCK, SPI_SETWORKAREA, SWP_ASYNCWINDOWPOS, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNA, WINEVENT_OUTOFCONTEXT, WM_QUIT,
    WM_SETTINGCHANGE, WS_EX_LAYERED,
};

static TASKBAR_HIDE_ACTIVE: AtomicBool = AtomicBool::new(false);
static SAVED_SECONDARY_RECTS: Mutex<Vec<(isize, RECT)>> = Mutex::new(Vec::new());
static WORK_AREA_NOTIFICATIONS: Mutex<Vec<std::thread::JoinHandle<()>>> = Mutex::new(Vec::new());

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
pub(crate) fn find_explorer_primary_tray() -> Option<HWND> {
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

unsafe fn hide_taskbar_hwnd(hwnd: HWND) {
    if IsWindowVisible(hwnd).as_bool() {
        if SetWindowPos(
            hwnd,
            HWND::default(),
            0,
            0,
            0,
            0,
            SWP_ASYNCWINDOWPOS
                | SWP_HIDEWINDOW
                | SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOACTIVATE,
        )
        .is_err()
        {
            let _ = ShowWindowAsync(hwnd, SW_HIDE);
        }
    }
}

/// Only park a taskbar Explorer re-shows, e.g. during a virtual desktop switch.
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
                drop(saved);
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
                let empty_rgn = CreateRectRgn(0, 0, 0, 0);
                if !empty_rgn.0.is_null() && SetWindowRgn(hwnd, empty_rgn, false) == 0 {
                    let _ = windows::Win32::Graphics::Gdi::DeleteObject(empty_rgn);
                }
            }
        }
    }

    hide_taskbar_hwnd(hwnd);
}

/// Restore full window region, original position, and visibility.
unsafe fn uncloak_taskbar_hwnd(hwnd: HWND) {
    let restored_rc = {
        let mut saved = SAVED_SECONDARY_RECTS.lock().unwrap();
        let key = hwnd.0 as isize;
        saved
            .iter()
            .position(|(k, _)| *k == key)
            .map(|idx| saved.remove(idx).1)
    };
    let mut flags =
        SWP_ASYNCWINDOWPOS | SWP_SHOWWINDOW | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
    if restored_rc.is_some() {
        crate::lifecycle_mark("restore parked taskbar");
        let _ = SetWindowRgn(hwnd, HRGN::default(), IsWindowVisible(hwnd).as_bool());
    } else {
        if IsWindowVisible(hwnd).as_bool() {
            return;
        }
        flags |= SWP_NOMOVE;
    }
    let rc = restored_rc.unwrap_or_default();
    if SetWindowPos(hwnd, HWND::default(), rc.left, rc.top, 0, 0, flags).is_err() {
        let _ = ShowWindowAsync(hwnd, SW_SHOWNA);
    }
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
    if is_taskbar_class(hwnd) && TASKBAR_HIDE_ACTIVE.load(Ordering::Acquire) {
        // A show during AppBar negotiation is transient.
        hide_taskbar_hwnd(hwnd);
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

struct TaskbarStrip {
    edge: [i32; 5],
    attempts: u8,
    released: bool,
}

impl TaskbarStrip {
    fn release_target(&mut self, mi: &MONITORINFO, tray: RECT, bottom_bar: bool) -> Option<RECT> {
        let m = mi.rcMonitor;
        if self.edge[..4] != [m.left, m.top, m.right, m.bottom] {
            return None;
        }
        if mi.rcWork.bottom == m.bottom {
            if self.attempts != 0 {
                crate::lifecycle_mark("work area verified");
            }
            self.attempts = 0;
            return None;
        }
        // Explorer may restore the strip after ABM_SETPOS. Bound retries if another bar contests it.
        if self.attempts >= 3
            || (bottom_bar && mi.dwFlags & MONITORINFOF_PRIMARY != 0)
            || tray.top != self.edge[4]
            || tray.bottom != m.bottom
            || tray.left > mi.rcWork.left
            || tray.right < mi.rcWork.right
        {
            return None;
        }
        let work = adjusted_area(mi.rcWork, m, self.edge, false)?;
        self.attempts += 1;
        Some(work)
    }
}

pub struct TaskbarGuard {
    watchdog_exe: PathBuf,
    lease_path: PathBuf,
    active: bool,
    strips: Vec<TaskbarStrip>,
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
            strips: Vec::new(),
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

    pub(crate) fn stop_winevent_guard(&mut self) {
        TASKBAR_HIDE_ACTIVE.store(false, Ordering::SeqCst);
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
        physical_pixels(|| unsafe {
            for hwnd in find_explorer_primary_tray()
                .into_iter()
                .chain(secondary_trays())
            {
                cloak_taskbar_hwnd(hwnd);
            }
        });
    }

    pub fn refresh_hidden(&mut self, bottom_bar: bool, bar_ready: bool) {
        if !self.active {
            return;
        }
        physical_pixels(|| unsafe {
            for hwnd in find_explorer_primary_tray()
                .into_iter()
                .chain(secondary_trays())
            {
                if IsWindowVisible(hwnd).as_bool() {
                    hide_taskbar_hwnd(hwnd);
                    continue;
                }
                if !bar_ready || self.strips.is_empty() {
                    continue;
                }
                let Some((mi, tray)) = tray_geometry(hwnd) else {
                    continue;
                };
                for strip in &mut self.strips {
                    if let Some(work) = strip.release_target(&mi, tray, bottom_bar) {
                        strip.released |= set_work_area(work, false);
                    }
                }
            }
        });
    }

    /// Enable Soft-Replacement Mode:
    /// 1. Snapshot original taskbar state & write `runtime-lease.json` atomically.
    /// 2. Spawn independent `celestia-watchdog.exe` and wait until armed (`WatchdogReady`).
    /// 3. Only AFTER watchdog confirms armed state, hide `Shell_TrayWnd`.
    pub fn enable_soft_replacement(&mut self) -> Result<()> {
        if self.active {
            return Ok(());
        }
        if self.lease_path.exists() {
            return Err(anyhow!("A previous taskbar lease still needs recovery. Use Emergency Rescue before enabling Mode 2."));
        }
        if !self.watchdog_exe.exists() {
            return Err(anyhow!(
                "Refusing to hide Windows taskbar: watchdog binary missing at {}",
                self.watchdog_exe.display()
            ));
        }

        let pid = std::process::id();
        let (original_state, primary_visible) = query_taskbar_state();
        let mut lease = RuntimeLease::new(pid, original_state, primary_visible, true);
        if original_state & ABS_AUTOHIDE == 0 {
            lease.taskbar_edges = taskbar_edges();
        }
        lease
            .write_atomic(&self.lease_path)
            .context("failed to write runtime lease before hiding taskbar")?;

        let ready_name = to_wide(&format!("{WATCHDOG_READY_EVENT_PREFIX}{pid}"));
        let release_name = to_wide(&format!("{WATCHDOG_RELEASE_EVENT_PREFIX}{pid}"));

        let prepared = (|| -> Result<_> {
            unsafe {
                let ready = CreateEventW(None, true, false, PCWSTR(ready_name.as_ptr()))
                    .context("CreateEventW(ready) failed")?;
                let release = match CreateEventW(None, true, false, PCWSTR(release_name.as_ptr())) {
                    Ok(release) => release,
                    Err(err) => {
                        let _ = CloseHandle(ready);
                        return Err(err).context("CreateEventW(release) failed");
                    }
                };
                Ok((ready, release))
            }
        })();
        let (ready_ev, release_ev) = match prepared {
            Ok(events) => events,
            Err(err) => {
                let _ = std::fs::remove_file(&self.lease_path);
                return Err(err);
            }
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
        let spawned = cmd
            .args([
                "--watch-pid",
                &pid.to_string(),
                "--lease",
                &self.lease_path.to_string_lossy(),
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .with_context(|| format!("failed to spawn watchdog {}", self.watchdog_exe.display()));
        let child = match spawned {
            Ok(child) => child,
            Err(err) => {
                unsafe {
                    let _ = CloseHandle(ready_ev);
                    let _ = CloseHandle(release_ev);
                }
                let _ = std::fs::remove_file(&self.lease_path);
                return Err(err);
            }
        };

        self.ready_event = Some(ready_ev);
        self.release_event = Some(release_ev);
        self.watchdog_child = Some(child);

        // Invariant: wait up to 4000ms for watchdog armed signal before hiding anything.
        let armed = unsafe { WaitForSingleObject(ready_ev, 4000) == WAIT_OBJECT_0 };
        if !armed {
            warn!("Watchdog did not signal ready within 4s; aborting taskbar hide!");
            self.disable_soft_replacement()?;
            return Err(anyhow!(
                "Watchdog failed to arm in time; taskbar left visible"
            ));
        }

        crate::lifecycle_mark("watchdog armed");
        self.strips = lease
            .taskbar_edges
            .into_iter()
            .map(|edge| TaskbarStrip {
                edge,
                attempts: 0,
                released: false,
            })
            .collect();
        hide_windows_taskbar();
        TASKBAR_HIDE_ACTIVE.store(true, Ordering::SeqCst);
        self.start_winevent_guard();
        self.active = true;
        info!(
            show_hook = self.hook_thread_id.is_some(),
            "Soft-Replacement active (watchdog armed)"
        );
        Ok(())
    }

    /// Gracefully restore Windows taskbar and disarm the watchdog.
    pub fn disable_soft_replacement(&mut self) -> Result<()> {
        if !self.active && self.watchdog_child.is_none() {
            return Ok(());
        }

        self.stop_winevent_guard();
        for strip in self.strips.drain(..).filter(|s| s.released) {
            restore_work_area(strip.edge);
        }

        if let Some(rel) = self.release_event {
            unsafe {
                SetEvent(rel)
                    .context("Could not request watchdog release; recovery remains armed")?;
            }
        }
        let mut restored = true;
        if let Some(mut child) = self.watchdog_child.take() {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        restored = status.success();
                        break;
                    }
                    Ok(None) if std::time::Instant::now() < deadline => {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Ok(None) => {
                        warn!("Explorer has not finished restoring the taskbar; waiting for the keeper before releasing its lease");
                        restored = child.wait().is_ok_and(|status| status.success());
                        break;
                    }
                    Err(err) => {
                        warn!(%err, "Could not observe watchdog exit; waiting for taskbar restoration");
                        restored = child.wait().is_ok_and(|status| status.success());
                        break;
                    }
                }
            }
        }
        // A late-starting keeper must still be able to open the signaled release event.
        for event in [self.ready_event.take(), self.release_event.take()]
            .into_iter()
            .flatten()
        {
            unsafe {
                let _ = CloseHandle(event);
            }
        }

        crate::lifecycle_mark("watchdog released");
        restore_windows_taskbar();
        self.active = false;
        if !restored {
            return Err(anyhow!("The watchdog could not restore Windows taskbar settings. The recovery lease was kept for Emergency Rescue."));
        }
        let _ = std::fs::remove_file(&self.lease_path);
        info!("Soft-Replacement disabled (Windows taskbar restored)");
        Ok(())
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
        if let Err(err) = self.disable_soft_replacement() {
            warn!(%err, "Taskbar recovery is incomplete");
        }
    }
}

#[test]
fn late_watchdog_can_open_events_during_parent_shutdown() {
    use windows::Win32::System::Threading::{
        OpenEventW, EVENT_MODIFY_STATE, SYNCHRONIZATION_ACCESS_RIGHTS,
    };
    if let Ok(pid) = std::env::var("CELESTIA_TEST_LATE_KEEPER") {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let ready_name = to_wide(&format!("Local\\CelestiaLateReady{pid}"));
        let release_name = to_wide(&format!("Local\\CelestiaLateRelease{pid}"));
        unsafe {
            let ready = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(ready_name.as_ptr())).unwrap();
            let release = OpenEventW(
                SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
                false,
                PCWSTR(release_name.as_ptr()),
            )
            .unwrap();
            assert_eq!(WaitForSingleObject(release, 1000), WAIT_OBJECT_0);
            SetEvent(ready).unwrap();
            CloseHandle(ready).unwrap();
            CloseHandle(release).unwrap();
        }
        return;
    }
    crate::running_apps::tests::on_private_desktop(|| unsafe {
        use std::os::windows::process::CommandExt;
        let pid = std::process::id();
        let ready_name = to_wide(&format!("Local\\CelestiaLateReady{pid}"));
        let release_name = to_wide(&format!("Local\\CelestiaLateRelease{pid}"));
        let mut guard = TaskbarGuard::new(PathBuf::new());
        guard.lease_path = std::env::temp_dir().join(format!("unused-late-keeper-{pid}.json"));
        guard.ready_event =
            Some(CreateEventW(None, true, false, PCWSTR(ready_name.as_ptr())).unwrap());
        guard.release_event =
            Some(CreateEventW(None, true, false, PCWSTR(release_name.as_ptr())).unwrap());
        guard.watchdog_child = Some(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "taskbar::late_watchdog_can_open_events_during_parent_shutdown",
                ])
                .env("CELESTIA_TEST_LATE_KEEPER", pid.to_string())
                .creation_flags(0x0800_0000)
                .spawn()
                .unwrap(),
        );
        guard.disable_soft_replacement().unwrap();
        assert!(guard.ready_event.is_none());
        assert!(guard.release_event.is_none());
        assert!(guard.watchdog_child.is_none());
        assert!(!guard.lease_path.exists());
    });
}

#[test]
fn failed_release_signal_preserves_the_keeper_handle_for_retry() {
    use windows::Win32::System::Threading::{OpenEventW, SYNCHRONIZATION_ACCESS_RIGHTS};
    crate::running_apps::tests::on_private_desktop(|| unsafe {
        let name = to_wide(&format!("Local\\CelestiaReleaseTest{}", std::process::id()));
        let event = CreateEventW(None, true, false, PCWSTR(name.as_ptr())).unwrap();
        let read_only = OpenEventW(
            SYNCHRONIZATION_ACCESS_RIGHTS(0x0010_0000),
            false,
            PCWSTR(name.as_ptr()),
        )
        .unwrap();
        let mut guard = TaskbarGuard::new(PathBuf::new());
        guard.lease_path =
            std::env::temp_dir().join(format!("unused-release-{}.json", std::process::id()));
        guard.active = true;
        guard.release_event = Some(read_only);
        let result = guard.disable_soft_replacement();
        let tracked = guard.release_event.take();
        let active = guard.active;
        guard.active = false;
        CloseHandle(read_only).unwrap();
        CloseHandle(event).unwrap();
        assert!(result.is_err());
        assert_eq!(tracked, Some(read_only));
        assert!(active);
    });
}

#[test]
fn failed_watchdog_spawn_does_not_leave_a_lease_or_block_retry() {
    crate::running_apps::tests::on_private_desktop(|| {
        let dir =
            std::env::temp_dir().join(format!("celestia-watchdog-spawn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut guard = TaskbarGuard::new(dir.clone());
        guard.lease_path = dir.join("lease.json");
        for _ in 0..2 {
            let err = guard.enable_soft_replacement().unwrap_err();
            assert!(
                err.to_string().contains("failed to spawn watchdog"),
                "{err:#}"
            );
            assert!(!guard.lease_path.exists());
            assert!(guard.watchdog_child.is_none());
            assert!(guard.ready_event.is_none());
            assert!(guard.release_event.is_none());
        }
        std::fs::write(&guard.lease_path, b"keep original recovery state").unwrap();
        assert!(guard.enable_soft_replacement().is_err());
        assert_eq!(
            std::fs::read(&guard.lease_path).unwrap(),
            b"keep original recovery state"
        );
        std::fs::remove_file(&guard.lease_path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    });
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
    for hwnd in find_explorer_primary_tray()
        .into_iter()
        .chain(secondary_trays())
    {
        unsafe { hide_taskbar_hwnd(hwnd) };
    }
}

fn restore_windows_taskbar() {
    physical_pixels(|| unsafe {
        for hwnd in find_explorer_primary_tray()
            .into_iter()
            .chain(secondary_trays())
        {
            uncloak_taskbar_hwnd(hwnd);
        }
    });
}

fn physical_pixels<T>(read: impl FnOnce() -> T) -> T {
    use windows::Win32::UI::HiDpi::{
        SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    unsafe {
        let old = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let result = read();
        if !old.is_invalid() {
            SetThreadDpiAwarenessContext(old);
        }
        result
    }
}

fn tray_geometry(hwnd: HWND) -> Option<(MONITORINFO, RECT)> {
    let saved = SAVED_SECONDARY_RECTS
        .lock()
        .unwrap()
        .iter()
        .find(|(key, _)| *key == hwnd.0 as isize)
        .map(|(_, rect)| *rect);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let tray = if let Some(original) = saved {
            original
        } else {
            let mut rect = RECT::default();
            GetWindowRect(hwnd, &mut rect).ok()?;
            rect
        };
        GetMonitorInfoW(MonitorFromRect(&tray, MONITOR_DEFAULTTOPRIMARY), &mut mi)
            .as_bool()
            .then_some((mi, tray))
    }
}

fn taskbar_edges() -> Vec<[i32; 5]> {
    physical_pixels(|| {
        find_explorer_primary_tray()
            .into_iter()
            .chain(secondary_trays())
            .filter_map(|hwnd| {
                let (mi, tray) = tray_geometry(hwnd)?;
                let m = mi.rcMonitor;
                (tray.bottom == m.bottom
                    && tray.left <= mi.rcWork.left
                    && tray.right >= mi.rcWork.right
                    && tray.top == mi.rcWork.bottom
                    && tray.top < m.bottom)
                    .then_some([m.left, m.top, m.right, m.bottom, tray.top])
            })
            .collect()
    })
}

fn adjusted_area(mut work: RECT, monitor: RECT, edge: [i32; 5], restore: bool) -> Option<RECT> {
    let [left, top, right, bottom, reserved] = edge;
    if monitor
        != (RECT {
            left,
            top,
            right,
            bottom,
        })
        || reserved <= work.top
        || reserved >= bottom
    {
        return None;
    }
    let (from, to) = if restore {
        (bottom, reserved)
    } else {
        (reserved, bottom)
    };
    if work.bottom != from {
        return None;
    }
    work.bottom = to;
    Some(work)
}

fn restore_work_area(edge: [i32; 5]) {
    physical_pixels(|| unsafe {
        let [left, top, right, bottom, _] = edge;
        let monitor = RECT {
            left,
            top,
            right,
            bottom,
        };
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(MonitorFromRect(&monitor, MONITOR_DEFAULTTOPRIMARY), &mut mi).as_bool()
        {
            return;
        }
        if let Some(work) = adjusted_area(mi.rcWork, mi.rcMonitor, edge, true) {
            set_work_area(work, true);
        }
    })
}

fn notify_work_area() -> Result<std::thread::JoinHandle<()>> {
    unsafe extern "system" fn collect(
        hwnd: HWND,
        context: LPARAM,
    ) -> windows::Win32::Foundation::BOOL {
        (&mut *(context.0 as *mut Vec<isize>)).push(hwnd.0 as isize);
        true.into()
    }
    let mut windows = Vec::<isize>::new();
    unsafe {
        EnumWindows(Some(collect), LPARAM(&mut windows as *mut _ as isize))?;
    }
    send_work_area_notifications(windows)
}

fn send_work_area_notifications(windows: Vec<isize>) -> Result<std::thread::JoinHandle<()>> {
    // WM_SETTINGCHANGE requires a synchronous send, including for hidden observers.
    Ok(std::thread::Builder::new()
        .name("work-area-notify".into())
        .spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
            let mut failed = 0;
            for (index, window) in windows.iter().enumerate() {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                let timeout =
                    (remaining.as_millis() / (windows.len() - index) as u128).clamp(1, 100) as u32;
                unsafe {
                    if SendMessageTimeoutW(
                        HWND(*window as *mut _),
                        WM_SETTINGCHANGE,
                        WPARAM(SPI_SETWORKAREA.0 as usize),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG | SMTO_BLOCK,
                        timeout,
                        None,
                    )
                    .0 == 0
                    {
                        failed += 1;
                    }
                }
            }
            if failed != 0 {
                warn!(
                    failed,
                    "Some windows did not accept the bounded work-area notification"
                );
            }
        })?)
}

pub(crate) fn finish_work_area_notifications() {
    let workers = std::mem::take(&mut *WORK_AREA_NOTIFICATIONS.lock().unwrap());
    for worker in workers {
        if worker.join().is_err() {
            warn!("Work-area notification worker panicked");
        }
    }
}

fn set_work_area(mut work: RECT, restore: bool) -> bool {
    unsafe {
        if let Err(err) = SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            Some(std::ptr::addr_of_mut!(work).cast()),
            Default::default(),
        ) {
            warn!(%err, "Could not update temporary work area");
            return false;
        }
        match notify_work_area() {
            Ok(worker) => {
                let mut workers = WORK_AREA_NOTIFICATIONS.lock().unwrap();
                workers.retain(|pending| !pending.is_finished());
                workers.push(worker);
            }
            Err(err) => warn!(%err, "Could not notify applications of the temporary work area"),
        }
        crate::lifecycle_mark(if restore {
            "work area restored"
        } else {
            "work area released"
        });
        true
    }
}

pub(crate) fn recover_work_areas(lease: &RuntimeLease) {
    for edge in &lease.taskbar_edges {
        restore_work_area(*edge);
    }
    finish_work_area_notifications();
}

#[test]
fn mode_two_reclaims_only_the_hidden_tray_after_explorer_reflows() {
    for (left, bottom, inset, flags) in [(0, 1200, 52, MONITORINFOF_PRIMARY), (1920, 1080, 0, 0)] {
        let monitor = RECT {
            left,
            top: 0,
            right: left + 1920,
            bottom,
        };
        let tray = RECT {
            top: bottom - 48,
            ..monitor
        };
        let original = RECT {
            left: left + inset,
            bottom: tray.top,
            ..monitor
        };
        let full = RECT {
            left: left + inset,
            ..monitor
        };
        let mut mi = MONITORINFO {
            rcMonitor: monitor,
            rcWork: original,
            dwFlags: flags,
            ..Default::default()
        };
        let mut strip = TaskbarStrip {
            edge: [left, 0, monitor.right, bottom, tray.top],
            attempts: 0,
            released: false,
        };
        assert_eq!(
            strip.release_target(
                &mi,
                RECT {
                    top: tray.top - 1,
                    ..tray
                },
                false
            ),
            None
        );
        assert_eq!(
            strip.release_target(&mi, tray, true),
            (flags == 0).then_some(full)
        );
        assert_eq!(strip.release_target(&mi, tray, false), Some(full));
        mi.rcWork = full;
        assert_eq!(strip.release_target(&mi, tray, false), None);
        mi.rcWork = original;
        for _ in 0..3 {
            assert_eq!(strip.release_target(&mi, tray, false), Some(full));
        }
        assert_eq!(strip.release_target(&mi, tray, false), None);
        assert_eq!(
            adjusted_area(full, monitor, strip.edge, true),
            Some(original)
        );
    }
}

#[test]
fn work_area_only_changes_the_known_explorer_edge() {
    let monitor = RECT {
        left: -2560,
        top: -240,
        right: 0,
        bottom: 1200,
    };
    let edge = [-2560, -240, 0, 1200, 1128];
    let original = RECT {
        left: -2482,
        top: -192,
        right: -15,
        bottom: 1128,
    };
    let released = adjusted_area(original, monitor, edge, false).unwrap();
    assert_eq!(
        released,
        RECT {
            bottom: 1200,
            ..original
        }
    );
    assert_eq!(adjusted_area(released, monitor, edge, true), Some(original));
    assert_eq!(adjusted_area(released, monitor, edge, false), None);
    let other_bar = RECT {
        bottom: 1070,
        ..original
    };
    for restore in [false, true] {
        assert_eq!(adjusted_area(other_bar, monitor, edge, restore), None);
        assert_eq!(
            adjusted_area(original, RECT { left: 0, ..monitor }, edge, restore),
            None
        );
    }
}
#[test]
fn work_area_notification_reaches_hidden_and_snapped_observers_without_waiting() {
    use crate::running_apps::tests::{fixture, on_private_desktop, pump_messages};
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, DestroyWindow, GetWindowLongPtrW, GWLP_USERDATA, GWLP_WNDPROC, WS_POPUP,
        WS_VISIBLE,
    };
    unsafe extern "system" fn observer(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        if message == WM_SETTINGCHANGE && wparam.0 == SPI_SETWORKAREA.0 as usize {
            let received = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, received + 1);
        }
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
    on_private_desktop(|| unsafe {
        let hidden = fixture(WS_POPUP, HWND::default());
        let snapped = fixture(WS_POPUP | WS_VISIBLE, HWND::default());
        let mut subclassed = true;
        for window in [hidden, snapped] {
            subclassed &=
                SetWindowLongPtrW(window, GWLP_WNDPROC, observer as *const () as isize) != 0;
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        }
        let mut before = RECT::default();
        GetWindowRect(snapped, &mut before).unwrap();
        let start = std::time::Instant::now();
        let worker = notify_work_area().unwrap();
        let caller_elapsed = start.elapsed();
        while !worker.is_finished() && start.elapsed() < std::time::Duration::from_secs(2) {
            pump_messages();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        worker.join().unwrap();
        let hidden_received = GetWindowLongPtrW(hidden, GWLP_USERDATA);
        let snapped_received = GetWindowLongPtrW(snapped, GWLP_USERDATA);
        let busy: Vec<_> = (0..6).map(|_| fixture(WS_POPUP, HWND::default())).collect();
        #[link(name = "user32")]
        extern "system" {
            fn GetThreadDesktop(thread: u32) -> isize;
            fn SetThreadDesktop(desktop: isize) -> i32;
        }
        let desktop = GetThreadDesktop(windows::Win32::System::Threading::GetCurrentThreadId());
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel();
        let healthy_thread = std::thread::spawn(move || {
            assert_ne!(SetThreadDesktop(desktop), 0);
            let healthy = fixture(WS_POPUP, HWND::default());
            SetWindowLongPtrW(healthy, GWLP_WNDPROC, observer as *const () as isize);
            ready_tx.send(healthy.0 as isize).unwrap();
            while stop_rx.try_recv().is_err() {
                pump_messages();
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let received = GetWindowLongPtrW(healthy, GWLP_USERDATA);
            DestroyWindow(healthy).unwrap();
            received
        });
        let healthy = ready_rx.recv().unwrap();
        let receivers = busy
            .iter()
            .map(|hwnd| hwnd.0 as isize)
            .chain([healthy])
            .collect();
        let busy_start = std::time::Instant::now();
        send_work_area_notifications(receivers)
            .unwrap()
            .join()
            .unwrap();
        let busy_elapsed = busy_start.elapsed();
        stop_tx.send(()).unwrap();
        let healthy_received = healthy_thread.join().unwrap();
        pump_messages();
        let mut after = RECT::default();
        GetWindowRect(snapped, &mut after).unwrap();
        for window in busy {
            DestroyWindow(window).unwrap();
        }
        DestroyWindow(hidden).unwrap();
        DestroyWindow(snapped).unwrap();
        assert!(subclassed);
        assert_eq!(
            healthy_received, 1,
            "busy windows must not skip a later healthy observer"
        );
        assert_eq!(hidden_received, 1, "hidden work-area observer was skipped");
        assert_eq!(
            snapped_received, 1,
            "non-maximized work-area observer was skipped"
        );
        assert!(
            caller_elapsed < std::time::Duration::from_millis(100),
            "work-area notification waited for a busy receiver"
        );
        assert!(
            busy_elapsed < std::time::Duration::from_millis(750),
            "unresponsive windows must share one notification deadline"
        );
        assert_eq!(
            before, after,
            "notification must not reposition application windows"
        );
    });
}

#[test]
fn shutdown_finishes_pending_work_area_notifications() {
    let (tx, rx) = std::sync::mpsc::channel();
    WORK_AREA_NOTIFICATIONS
        .lock()
        .unwrap()
        .push(std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            tx.send(()).unwrap();
        }));
    finish_work_area_notifications();
    assert!(rx.try_recv().is_ok());
    assert!(WORK_AREA_NOTIFICATIONS.lock().unwrap().is_empty());
}

#[test]
fn lifecycle_does_not_wait_for_a_busy_taskbar_thread() {
    use crate::running_apps::tests::{fixture, on_private_desktop, pump_messages};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, WS_POPUP, WS_VISIBLE};
    on_private_desktop(|| unsafe {
        let hwnd = fixture(WS_POPUP | WS_VISIBLE, HWND::default());
        let raw = hwnd.0 as usize;
        for visible in [false, true] {
            let (tx, rx) = std::sync::mpsc::channel();
            let worker = std::thread::spawn(move || {
                let hwnd = HWND(raw as *mut _);
                if visible {
                    uncloak_taskbar_hwnd(hwnd);
                } else {
                    hide_taskbar_hwnd(hwnd);
                }
                tx.send(()).unwrap();
            });
            let result = rx.recv_timeout(std::time::Duration::from_secs(1));
            pump_messages();
            worker.join().unwrap();
            result.unwrap();
            assert_eq!(IsWindowVisible(hwnd).as_bool(), visible);
        }
        DestroyWindow(hwnd).unwrap();
    });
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
        let mut original = RECT::default();
        GetWindowRect(hwnd, &mut original).unwrap();
        hide_taskbar_hwnd(hwnd);
        assert!(!IsWindowVisible(hwnd).as_bool());
        uncloak_taskbar_hwnd(hwnd);
        assert!(IsWindowVisible(hwnd).as_bool());
        pump_messages();
        let lifecycle = EVENTS.swap(0, Ordering::Relaxed);
        hide_taskbar_hwnd(hwnd);
        pump_messages();
        EVENTS.store(0, Ordering::Relaxed);
        for _ in 0..100 {
            cloak_taskbar_hwnd(hwnd);
            pump_messages();
        }
        let repeats = EVENTS.load(Ordering::Relaxed);
        let _ = UnhookWinEvent(hook);
        let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(hwnd, SW_SHOWNA);
        assert!(IsWindowVisible(hwnd).as_bool());
        cloak_taskbar_hwnd(hwnd);
        assert!(!IsWindowVisible(hwnd).as_bool());
        let mut parked = RECT::default();
        GetWindowRect(hwnd, &mut parked).unwrap();
        assert_ne!(parked, original);
        let observed_tray = tray_geometry(hwnd).unwrap().1;
        uncloak_taskbar_hwnd(hwnd);
        assert!(IsWindowVisible(hwnd).as_bool());
        let mut restored = RECT::default();
        GetWindowRect(hwnd, &mut restored).unwrap();
        DestroyWindow(hwnd).unwrap();
        assert_eq!(restored, original);
        assert_eq!(
            observed_tray, original,
            "parked taskbar must retain its original work-area edge"
        );
        assert_eq!(lifecycle, 0, "ordinary hide/show must leave geometry alone");
        assert_eq!(repeats, 0);
    });
}

//! Stable taskbar enumeration and popup-aware native activation.

use celestia_protocol::ipc::RunningWindowItem;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::{GUID, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, FILETIME, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GetAncestor, GetClassNameW, GetForegroundWindow,
    GetLastActivePopup, GetMessageW, GetPropW, GetWindow, GetWindowLongW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW,
    SendMessageTimeoutW, SetForegroundWindow, ShowWindowAsync, TranslateMessage,
    EVENT_OBJECT_CLOAKED, EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GA_ROOTOWNER, GWL_EXSTYLE, GWL_STYLE,
    GW_OWNER, MSG, SC_RESTORE, SMTO_ABORTIFHUNG, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE, WM_SYSCOMMAND, WS_CHILD,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_WINDOWEDGE,
};

static WINDOWS_DIRTY: AtomicBool = AtomicBool::new(true);
static FS_CHECK_DIRTY: AtomicBool = AtomicBool::new(true);

fn is_system_task_manager(name: &str, path: &str, system_root: &str) -> bool {
    let expected = format!(
        r"{}\System32\Taskmgr.exe",
        system_root.trim_end_matches(['\\', '/'])
    );
    name.eq_ignore_ascii_case("Taskmgr") && path.eq_ignore_ascii_case(&expected)
}

unsafe extern "system" fn window_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    // OBJID_WINDOW == 0
    if id_object != 0 || id_child != 0 {
        return;
    }
    if event == EVENT_OBJECT_LOCATIONCHANGE {
        // Only react to foreground window rect changes (e.g. YouTube/VLC/F11 fullscreen toggle!)
        if !hwnd.0.is_null() && hwnd == GetForegroundWindow() {
            FS_CHECK_DIRTY.store(true, Ordering::Relaxed);
        }
        return;
    }
    // A control can report OBJID_WINDOW too. Destroyed HWNDs may already be invalid.
    if matches!(
        event,
        EVENT_OBJECT_CREATE | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_NAMECHANGE
    ) && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD.0 != 0
    {
        return;
    }
    WINDOWS_DIRTY.store(true, Ordering::Relaxed);
    if event != EVENT_OBJECT_NAMECHANGE {
        FS_CHECK_DIRTY.store(true, Ordering::Relaxed);
    }
}

/// Starts a lightweight out-of-context WinEventHook watcher (exact YASB event-driven pattern)
/// so `list_running_windows()` only runs when a window actually opens/closes/focuses/minimizes/renames,
/// AND fullscreen enter/exit (including browser video F11/YouTube) is detected within ~120ms!
pub fn start_window_event_watcher() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| unsafe {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let events = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ];
        let mut hooks = Vec::new();
        for (min_ev, max_ev) in events {
            let h = SetWinEventHook(min_ev, max_ev, None, Some(window_event_proc), 0, 0, flags);
            if !h.is_invalid() {
                hooks.push(h);
            }
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        for h in hooks {
            let _ = UnhookWinEvent(h);
        }
    });
}

pub fn take_windows_dirty() -> bool {
    WINDOWS_DIRTY.swap(false, Ordering::AcqRel)
}

pub fn take_fs_dirty() -> bool {
    FS_CHECK_DIRTY.swap(false, Ordering::AcqRel)
}

pub fn mark_windows_dirty() {
    WINDOWS_DIRTY.store(true, Ordering::Relaxed);
    FS_CHECK_DIRTY.store(true, Ordering::Relaxed);
}

const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
    pid: 5,
};

fn aumid_cache() -> &'static Mutex<HashMap<u64, (u32, u64, Option<String>)>> {
    static CACHE: OnceLock<Mutex<HashMap<u64, (u32, u64, Option<String>)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn pid_info_cache() -> &'static Mutex<HashMap<u32, (String, String, u64)>> {
    static CACHE: OnceLock<Mutex<HashMap<u32, (String, String, u64)>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn read_window_aumid(hwnd: HWND, pid: u32, process_created: u64) -> Option<String> {
    let key = hwnd.0 as usize as u64;
    if let Ok(g) = aumid_cache().lock() {
        if let Some((cached_pid, cached_created, cached_aumid)) = g.get(&key) {
            if *cached_pid == pid && *cached_created == process_created {
                return cached_aumid.clone();
            }
        }
    }
    let val = unsafe {
        (|| -> Option<String> {
            let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
            let pv = store.GetValue(&PKEY_APP_USER_MODEL_ID).ok()?;
            let pw = PropVariantToStringAlloc(&pv).ok()?;
            if pw.is_null() {
                return None;
            }
            let s = pw.to_string().ok().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(pw.0 as *const c_void));
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_ascii_lowercase())
            }
        })()
    };
    if let Ok(mut g) = aumid_cache().lock() {
        if g.len() > 256 {
            g.clear();
        }
        g.insert(key, (pid, process_created, val.clone()));
    }
    val
}

pub fn process_info_for_pid(pid: u32) -> Option<(String, String)> {
    process_identity_for_pid(pid).map(|(stem, path, _)| (stem, path))
}

fn process_identity_for_pid(pid: u32) -> Option<(String, String, u64)> {
    let info = unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user).is_err() {
            let _ = CloseHandle(handle);
            return None;
        }
        let created_at =
            (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        if let Ok(g) = pid_info_cache().lock() {
            if let Some((stem, path, cached_created)) = g.get(&pid) {
                if *cached_created == created_at {
                    let cached = (stem.clone(), path.clone(), *cached_created);
                    let _ = CloseHandle(handle);
                    return Some(cached);
                }
            }
        }
        let mut buf = [0u16; 32768];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let stem = full
            .rsplit('\\')
            .next()?
            .trim_end_matches(".exe")
            .trim_end_matches(".EXE")
            .to_string();
        Some((stem, full, created_at))
    };
    if let Some(ref pair) = info {
        if let Ok(mut g) = pid_info_cache().lock() {
            if g.len() > 256 {
                g.clear();
            }
            g.insert(pid, pair.clone());
        }
    }
    info
}

pub fn ordered_windows(items: &[RunningWindowItem], saved: &[String]) -> Vec<RunningWindowItem> {
    let mut result = items.to_vec();
    if !saved.is_empty() {
        let ranks: HashMap<_, _> = saved.iter().enumerate().map(|(i, key)| (key, i)).collect();
        result.sort_by_key(|w| ranks.get(&w.group_key).copied().unwrap_or(usize::MAX));
    }
    result
}

pub fn move_group(
    items: &[RunningWindowItem],
    saved: &[String],
    source: &str,
    target: &str,
) -> Option<Vec<String>> {
    let live = |key: &str| items.iter().any(|w| w.group_key == key);
    if source == target || !live(source) || !live(target) {
        return None;
    }
    // Keep closed groups in the sequence so a later relaunch restores their position.
    let mut seen = HashSet::new();
    let mut order: Vec<_> = saved
        .iter()
        .chain(items.iter().map(|w| &w.group_key))
        .filter(|key| !key.is_empty() && seen.insert(*key))
        .cloned()
        .collect();
    let from = order.iter().position(|k| k == source)?;
    let to = order.iter().position(|k| k == target)?;
    let key = order.remove(from);
    order.insert(to, key);
    Some(order)
}

const SETTINGS_PROPERTY: windows::core::PCWSTR = windows::core::w!("Celestia.X1.ShellSettings");

unsafe fn is_settings_window(hwnd: HWND) -> bool {
    GetPropW(hwnd, SETTINGS_PROPERTY).0 == hwnd.0
}

pub fn list_running_windows() -> Vec<RunningWindowItem> {
    struct Ctx {
        fg: HWND,
        fg_root: HWND,
        items: Vec<RunningWindowItem>,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }

        // EnumWindows returns top-level windows plus a few system WS_CHILD windows.
        if GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD.0 != 0 {
            return BOOL(1);
        }

        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }

        let is_appwindow = (ex & WS_EX_APPWINDOW.0) != 0;
        if (ex & WS_EX_NOACTIVATE.0) != 0 && !is_appwindow {
            return BOOL(1);
        }

        let has_owner = GetWindow(hwnd, GW_OWNER)
            .map(|o| !o.0.is_null())
            .unwrap_or(false);
        if has_owner && !is_appwindow {
            return BOOL(1);
        }

        // Skip cloaked windows (other Virtual Desktops or pre-launched ghost UWP apps)
        let mut cloaked: u32 = 0;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut c_void,
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return BOOL(1);
        }

        let mut title_buf = [0u16; 256];
        let tlen = GetWindowTextW(hwnd, &mut title_buf);
        if tlen <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&title_buf[..tlen as usize])
            .trim()
            .to_string();
        if title.is_empty() || title == "Program Manager" {
            return BOOL(1);
        }

        let mut cls_buf = [0u16; 96];
        let clen = GetClassNameW(hwnd, &mut cls_buf);
        if clen > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..clen as usize]);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
                    | "ForegroundStaging"
                    | "ApplicationManager_DesktopShellWindow"
                    | "XamlExplorerHostIslandWindow_WASDK"
            ) {
                return BOOL(1);
            }
            if cls == "ApplicationFrameWindow" && (ex & WS_EX_WINDOWEDGE.0) == 0 {
                return BOOL(1);
            }
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return BOOL(1);
        }
        let Some((stem, exe_path, process_created)) = process_identity_for_pid(pid) else {
            return BOOL(1);
        };
        let lower = stem.to_ascii_lowercase();
        let group_key = match lower.as_str() {
            "celestia-x1" | "celestia-ui" => {
                if !is_appwindow || ex & WS_EX_NOACTIVATE.0 != 0 || !is_settings_window(hwnd) {
                    return BOOL(1);
                }
                "celestia-x1.settings".to_owned()
            }
            "celestia-core"
            | "celestia-watchdog"
            | "celestia-rescue"
            | "shellexperiencehost"
            | "startmenuexperiencehost"
            | "searchhost"
            | "textinputhost"
            | "lockapp" => {
                return BOOL(1);
            }
            // Separate browser profiles by Windows AppUserModelID.
            _ => read_window_aumid(hwnd, pid, process_created)
                .unwrap_or_else(|| exe_path.to_ascii_lowercase()),
        };

        let minimized = IsIconic(hwnd).as_bool();
        let is_active = !minimized && (hwnd == ctx.fg || hwnd == ctx.fg_root);
        let mut verified_pid = 0u32;
        if !IsWindow(hwnd).as_bool()
            || GetWindowThreadProcessId(hwnd, Some(&mut verified_pid)) == 0
            || verified_pid != pid
        {
            return BOOL(1);
        }
        ctx.items.push(RunningWindowItem {
            hwnd: hwnd.0 as usize as u64,
            pid,
            process_created: process_created.to_string(),
            title,
            exe_name: stem,
            exe_path,
            group_key,
            active: is_active,
            minimized,
        });
        BOOL(1)
    }

    let fg = unsafe { GetForegroundWindow() };
    let fg_root = if !fg.0.is_null() {
        unsafe { GetAncestor(fg, GA_ROOTOWNER) }
    } else {
        HWND::default()
    };

    let mut ctx = Ctx {
        fg,
        fg_root,
        items: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx as isize));
    }

    // Stable icon order by HWND so clicking/focusing a bottom window never jumps scroll!
    static WINDOW_ORDER: OnceLock<Mutex<Vec<u64>>> = OnceLock::new();
    let order_lock = WINDOW_ORDER.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut order) = order_lock.lock() {
        let current_set: HashSet<u64> = ctx.items.iter().map(|i| i.hwnd).collect();
        order.retain(|h| current_set.contains(h));
        if let Ok(mut ac) = aumid_cache().lock() {
            ac.retain(|h, _| current_set.contains(h));
        }
        for item in &ctx.items {
            if !order.contains(&item.hwnd) {
                order.push(item.hwnd);
            }
        }
        let pos_map: HashMap<u64, usize> = order.iter().enumerate().map(|(i, &h)| (h, i)).collect();
        ctx.items
            .sort_by_key(|item| pos_map.get(&item.hwnd).copied().unwrap_or(usize::MAX));
    }

    ctx.items.truncate(32);
    ctx.items
}

unsafe fn task_manager_identity(hwnd: HWND) -> Option<(u32, u64)> {
    let mut class = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut class);
    if len <= 0 || &class[..len as usize] != windows::core::w!("TaskManagerWindow").as_wide() {
        return None;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let (name, path, created) = process_identity_for_pid(pid)?;
    is_system_task_manager(&name, &path, &std::env::var("SystemRoot").ok()?)
        .then_some((pid, created))
}

fn minimize_task_manager(raw: u64, identity: (u32, u64)) {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationWindowPattern, UIA_NativeWindowHandlePropertyId,
        UIA_ProcessIdPropertyId, UIA_WindowPatternId, WindowVisualState_Minimized,
    };

    // UIA can block on an external provider. Allow at most one outstanding request.
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let worker = std::thread::Builder::new().spawn(move || unsafe {
        let hwnd = HWND(raw as usize as *mut c_void);
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
            let result = (|| -> windows::core::Result<()> {
                let automation: IUIAutomation =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
                // Batch cross-process lookups for this click only. Recheck live ownership below.
                let cache = automation.CreateCacheRequest()?;
                cache.AddProperty(UIA_NativeWindowHandlePropertyId)?;
                cache.AddProperty(UIA_ProcessIdPropertyId)?;
                cache.AddPattern(UIA_WindowPatternId)?;
                let element = automation.ElementFromHandleBuildCache(hwnd, &cache)?;
                let pattern: IUIAutomationWindowPattern =
                    element.GetCachedPatternAs(UIA_WindowPatternId)?;
                if element.CachedNativeWindowHandle()? == hwnd
                    && element.CachedProcessId()? as u32 == identity.0
                    && pattern.CurrentCanMinimize()?.as_bool()
                    && task_manager_identity(hwnd) == Some(identity)
                    && !IsIconic(hwnd).as_bool()
                    && GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) == hwnd
                {
                    pattern.SetWindowVisualState(WindowVisualState_Minimized)?;
                }
                Ok(())
            })();
            CoUninitialize();
            if let Err(err) = result {
                tracing::warn!(%err, "Task Manager minimize unavailable");
            }
            mark_windows_dirty();
        }
        BUSY.store(false, Ordering::Release);
    });
    if let Err(err) = worker {
        BUSY.store(false, Ordering::Release);
        tracing::warn!(%err, "Could not start Task Manager minimize worker");
    }
}

/// Toggle the selected window, directing activation to its visible owned dialog.
pub fn activate_or_toggle_window(raw_hwnd: u64) {
    if raw_hwnd == 0 {
        return;
    }
    let root_hwnd = HWND(raw_hwnd as usize as *mut c_void);
    unsafe {
        if !IsWindow(root_hwnd).as_bool()
            || (!IsWindowVisible(root_hwnd).as_bool() && is_settings_window(root_hwnd))
        {
            return;
        }
        // An owned WS_EX_APPWINDOW may have its own taskbar entry. Don't pick a sibling.
        let popup = GetLastActivePopup(root_hwnd);
        let fg = GetForegroundWindow();
        let root_minimized = IsIconic(root_hwnd).as_bool();
        let has_popup = popup != root_hwnd && IsWindow(popup).as_bool();
        // Minimizing hides owned dialogs. Restore once before checking which reappeared.
        if root_minimized {
            if task_manager_identity(root_hwnd).is_some() {
                // Task Manager owns a single privileged window and can leave its HWND iconic
                // after SetForegroundWindow. Its second-instance activation path restores it
                // without stealing or changing the user's saved placement.
                if crate::launcher::shell_launch("taskmgr.exe", false).is_ok() {
                    return;
                }
            }
            if has_popup && !IsWindowVisible(popup).as_bool() {
                let sent = SendMessageTimeoutW(
                    root_hwnd,
                    WM_SYSCOMMAND,
                    WPARAM(SC_RESTORE as usize),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    120,
                    None,
                );
                // A higher-integrity owner may reject WM_SYSCOMMAND outright.
                let denied = sent.0 == 0
                    && std::io::Error::last_os_error().kind()
                        == std::io::ErrorKind::PermissionDenied;
                if !IsWindow(root_hwnd).as_bool() {
                    return;
                }
                if denied {
                    let _ = ShowWindowAsync(root_hwnd, SW_RESTORE);
                }
            } else {
                let _ = ShowWindowAsync(root_hwnd, SW_RESTORE);
            }
        }
        let target = if has_popup
            && IsWindowVisible(popup).as_bool()
            && GetAncestor(popup, GA_ROOTOWNER) == root_hwnd
        {
            popup
        } else {
            root_hwnd
        };

        let popup_minimized = target != root_hwnd && IsIconic(target).as_bool();

        // Only minimize if the window is genuinely foreground & NOT minimized
        if !root_minimized && !popup_minimized && (fg == target || fg == root_hwnd) {
            if !ShowWindowAsync(root_hwnd, SW_MINIMIZE).as_bool() {
                if let Some(identity) = task_manager_identity(root_hwnd) {
                    minimize_task_manager(raw_hwnd, identity);
                }
            }
            return;
        }

        // Restoring an already maximized popup would return it to normal size.
        if popup_minimized {
            let _ = ShowWindowAsync(target, SW_RESTORE);
        } else if !root_minimized && !IsWindowVisible(target).as_bool() {
            let _ = ShowWindowAsync(target, SW_SHOW);
        }
        // Keep Core's input queue independent of both external UI threads.
        if GetWindowThreadProcessId(target, None)
            == windows::Win32::System::Threading::GetCurrentThreadId()
        {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetActiveWindow(target);
        } else if GetForegroundWindow() != target && !SetForegroundWindow(target).as_bool() {
            tracing::debug!(raw_hwnd, "Foreground request declined");
        }
    }
}

pub fn close_window(
    raw_hwnd: u64,
    expected_pid: u32,
    expected_exe_path: &str,
    expected_process_created: &str,
) -> bool {
    let Ok(expected_process_created) = expected_process_created.parse::<u64>() else {
        return false;
    };
    if raw_hwnd == 0
        || expected_pid == 0
        || expected_exe_path.is_empty()
        || expected_process_created == 0
    {
        return false;
    }
    let hwnd = HWND(raw_hwnd as usize as *mut c_void);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        let mut observed_pid = 0u32;
        if GetWindowThreadProcessId(hwnd, Some(&mut observed_pid)) == 0
            || observed_pid != expected_pid
        {
            return false;
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, expected_pid) else {
            return false;
        };
        let mut buf = [0u16; 32768];
        let mut len = buf.len() as u32;
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let facts_read = GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user)
            .is_ok()
            && QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
        if !facts_read || len == 0 {
            let _ = CloseHandle(handle);
            return false;
        }
        let process_created =
            (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        let observed_path = String::from_utf16_lossy(&buf[..len as usize]);
        if !target_identity_matches(
            expected_pid,
            expected_process_created,
            expected_exe_path,
            observed_pid,
            process_created,
            &observed_path,
        ) {
            let _ = CloseHandle(handle);
            return false;
        }
        observed_pid = 0;
        if !IsWindow(hwnd).as_bool()
            || GetWindowThreadProcessId(hwnd, Some(&mut observed_pid)) == 0
            || observed_pid != expected_pid
        {
            let _ = CloseHandle(handle);
            return false;
        }
        let posted = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok();
        let _ = CloseHandle(handle);
        posted
    }
}

fn target_identity_matches(
    expected_pid: u32,
    expected_created: u64,
    expected_path: &str,
    observed_pid: u32,
    observed_created: u64,
    observed_path: &str,
) -> bool {
    expected_pid == observed_pid
        && expected_created == observed_created
        && expected_path.eq_ignore_ascii_case(observed_path)
}

#[cfg(test)]
mod tests {
    use super::{is_system_task_manager, target_identity_matches, window_event_proc};
    use windows::core::w;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow};
    use windows::Win32::UI::WindowsAndMessaging::*;

    // The workspace omits Win32_System_StationsAndDesktops. Never switch the input desktop.
    fn on_private_desktop(test: fn()) {
        #[link(name = "user32")]
        extern "system" {
            fn CreateDesktopW(
                name: *const u16,
                device: usize,
                mode: usize,
                flags: u32,
                access: u32,
                sa: usize,
            ) -> isize;
            fn GetThreadDesktop(thread: u32) -> isize;
            fn SetThreadDesktop(desktop: isize) -> i32;
            fn CloseDesktop(desktop: isize) -> i32;
        }
        unsafe {
            let tid = windows::Win32::System::Threading::GetCurrentThreadId();
            let previous = GetThreadDesktop(tid);
            assert_ne!(previous, 0);
            let name = format!("CelestiaTest-{}-{tid}\0", std::process::id());
            let name: Vec<_> = name.encode_utf16().collect();
            // DESKTOP_READOBJECTS | CREATEWINDOW | ENUMERATE | WRITEOBJECTS
            let desktop = CreateDesktopW(name.as_ptr(), 0, 0, 0, 0xc3, 0);
            assert_ne!(desktop, 0, "{}", std::io::Error::last_os_error());
            assert_ne!(SetThreadDesktop(desktop), 0);
            let result = std::panic::catch_unwind(test);
            let detached = SetThreadDesktop(previous);
            let closed = CloseDesktop(desktop);
            if let Err(error) = result {
                std::panic::resume_unwind(error);
            }
            assert_ne!(detached, 0);
            assert_ne!(closed, 0, "{}", std::io::Error::last_os_error());
        }
    }

    unsafe fn fixture(style: WINDOW_STYLE, owner: HWND) -> HWND {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            w!("Celestia fixture"),
            style,
            40,
            50,
            260,
            170,
            owner,
            None,
            None,
            None,
        )
        .unwrap()
    }

    unsafe fn pump_messages() {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }

    #[test]
    fn settings_marker_is_window_specific_and_stale_clicks_keep_it_hidden() {
        unsafe {
            let settings = fixture(WS_OVERLAPPEDWINDOW, HWND::default());
            let other = fixture(WS_OVERLAPPEDWINDOW, HWND::default());
            SetPropW(
                settings,
                super::SETTINGS_PROPERTY,
                windows::Win32::Foundation::HANDLE(settings.0),
            )
            .unwrap();
            assert!(super::is_settings_window(settings));
            assert!(!super::is_settings_window(other));
            super::activate_or_toggle_window(settings.0 as u64);
            pump_messages();
            assert!(!IsWindowVisible(settings).as_bool());
            RemovePropW(settings, super::SETTINGS_PROPERTY).unwrap();
            DestroyWindow(settings).unwrap();
            DestroyWindow(other).unwrap();
        }
    }

    #[test]
    fn restore_preserves_placement_and_activates_owned_popup() {
        on_private_desktop(|| unsafe {
            let hwnd = fixture(WS_OVERLAPPEDWINDOW, HWND::default());
            let _ = ShowWindow(hwnd, SW_SHOW);
            for maximize in [false, true] {
                if maximize {
                    let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                }
                assert_eq!(IsZoomed(hwnd).as_bool(), maximize);
                let mut wp = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                GetWindowPlacement(hwnd, &mut wp).unwrap();
                let bounds = wp.rcNormalPosition;
                let _ = ShowWindow(hwnd, SW_MINIMIZE);
                assert!(IsIconic(hwnd).as_bool());
                super::activate_or_toggle_window(hwnd.0 as u64);
                pump_messages();
                assert!(!IsIconic(hwnd).as_bool());
                assert_eq!(IsZoomed(hwnd).as_bool(), maximize);
                GetWindowPlacement(hwnd, &mut wp).unwrap();
                assert_eq!(wp.rcNormalPosition, bounds);
                assert_eq!(GetActiveWindow(), hwnd);
            }
            let popup = fixture(WS_POPUP | WS_CAPTION | WS_VISIBLE, hwnd);
            let _ = SetActiveWindow(popup);
            assert_eq!(GetLastActivePopup(hwnd), popup);
            let other = fixture(WS_OVERLAPPEDWINDOW | WS_VISIBLE, HWND::default());
            let _ = SetActiveWindow(other);
            let _ = ShowWindow(popup, SW_SHOWMINNOACTIVE);
            assert!(IsIconic(popup).as_bool());
            assert_eq!(GetLastActivePopup(hwnd), popup);
            super::activate_or_toggle_window(hwnd.0 as u64);
            pump_messages();
            assert!(IsZoomed(hwnd).as_bool());
            assert!(!IsIconic(popup).as_bool());
            assert_eq!(GetActiveWindow(), popup);
            let _ = SetActiveWindow(other);
            super::activate_or_toggle_window(hwnd.0 as u64);
            pump_messages();
            assert_eq!(GetActiveWindow(), popup);
            assert!(IsZoomed(hwnd).as_bool());
            assert!(!IsIconic(other).as_bool());
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
            assert!(IsIconic(hwnd).as_bool());
            assert!(!IsWindowVisible(popup).as_bool());
            super::activate_or_toggle_window(hwnd.0 as u64);
            pump_messages();
            assert!(IsZoomed(hwnd).as_bool());
            assert!(IsWindowVisible(popup).as_bool());
            assert_eq!(GetActiveWindow(), popup);
            let _ = SetActiveWindow(other);
            let _ = ShowWindow(popup, SW_HIDE);
            let _ = ShowWindow(hwnd, SW_MINIMIZE);
            super::activate_or_toggle_window(hwnd.0 as u64);
            pump_messages();
            assert!(!IsWindowVisible(popup).as_bool());
            assert!(IsZoomed(hwnd).as_bool());
            assert_eq!(GetActiveWindow(), hwnd);
            DestroyWindow(other).unwrap();
            DestroyWindow(hwnd).unwrap();
        });
    }

    #[test]
    fn child_controls_do_not_trigger_scans_but_window_changes_do() {
        unsafe {
            let root = fixture(WS_OVERLAPPEDWINDOW, HWND::default());
            let child = fixture(WS_CHILD, root);
            let notify =
                |hwnd, event| window_event_proc(Default::default(), event, hwnd, 0, 0, 0, 0);
            super::take_windows_dirty();
            super::take_fs_dirty();
            for event in [
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_HIDE,
                EVENT_OBJECT_NAMECHANGE,
            ] {
                notify(child, event);
                assert!(!super::take_windows_dirty());
                assert!(!super::take_fs_dirty());
                notify(root, event);
                assert!(super::take_windows_dirty());
                assert_eq!(super::take_fs_dirty(), event != EVENT_OBJECT_NAMECHANGE);
            }
            DestroyWindow(root).unwrap();
            notify(root, EVENT_OBJECT_DESTROY);
            assert!(super::take_windows_dirty());
            assert!(super::take_fs_dirty());
        }
    }

    #[test]
    fn checked_close_posts_only_to_the_selected_fixture_window() {
        let pid = std::process::id();
        let (_, path, created) = super::process_identity_for_pid(pid).unwrap();
        let created = created.to_string();
        unsafe {
            let first = fixture(WS_OVERLAPPED, HWND::default());
            let second = fixture(WS_OVERLAPPED, HWND::default());
            let hwnd = second.0 as usize as u64;
            let mut msg = MSG::default();
            assert!(!super::close_window(hwnd, pid, &path, "1"));
            assert!(!super::close_window(hwnd, pid, "wrong.exe", &created));
            assert!(!PeekMessageW(&mut msg, second, WM_CLOSE, WM_CLOSE, PM_REMOVE).as_bool());
            assert!(super::close_window(hwnd, pid, &path, &created));
            assert!(!PeekMessageW(&mut msg, first, WM_CLOSE, WM_CLOSE, PM_REMOVE).as_bool());
            assert!(PeekMessageW(&mut msg, second, WM_CLOSE, WM_CLOSE, PM_REMOVE).as_bool());
            DispatchMessageW(&msg);
            assert!(!IsWindow(second).as_bool());
            assert!(!super::close_window(hwnd, pid, &path, &created));
            DestroyWindow(first).unwrap();
        }
    }

    #[test]
    fn target_identity_requires_same_window_and_process_instance() {
        let expected = (41, 9001, r"C:\Apps\Editor.exe");
        assert!(target_identity_matches(
            expected.0,
            expected.1,
            expected.2,
            expected.0,
            expected.1,
            r"c:\apps\editor.exe",
        ));
        assert!(!target_identity_matches(
            expected.0, expected.1, expected.2, 42, expected.1, expected.2,
        ));
        assert!(!target_identity_matches(
            expected.0, expected.1, expected.2, expected.0, 9002, expected.2,
        ));
        assert!(!target_identity_matches(
            expected.0,
            expected.1,
            expected.2,
            expected.0,
            expected.1,
            r"C:\Apps\Different.exe",
        ));
    }

    #[test]
    fn group_order_survives_restart_and_window_churn() {
        use celestia_protocol::config::WidgetsConfig;
        let window = |hwnd, key: &str| super::RunningWindowItem {
            hwnd,
            pid: hwnd as u32,
            process_created: hwnd.to_string(),
            title: String::new(),
            exe_name: String::new(),
            exe_path: String::new(),
            group_key: key.into(),
            active: false,
            minimized: false,
        };
        let live = [window(1, "a"), window(2, "b"), window(3, "a")];
        let mut cfg: WidgetsConfig = toml::from_str("").unwrap();
        assert!(cfg.running_app_order.is_empty());
        cfg.running_app_order = super::move_group(&live, &[], "a", "b").unwrap();
        let cfg: WidgetsConfig = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        let saved = cfg.running_app_order;
        assert_eq!(saved, ["b", "a"]);
        let reopened = [
            window(7, "a"),
            window(8, "c"),
            window(9, "a"),
            window(10, "b"),
        ];
        let sorted = super::ordered_windows(&reopened, &saved);
        let handles: Vec<_> = sorted.iter().map(|w| w.hwnd).collect();
        assert_eq!(handles, [10, 7, 9, 8]);
        let remaining = &reopened[..3];
        assert!(super::move_group(remaining, &saved, "b", "c").is_none());
        assert_eq!(
            super::move_group(remaining, &saved, "c", "a").unwrap(),
            ["b", "c", "a"]
        );
    }

    #[test]
    fn task_manager_special_case_requires_system_image() {
        assert!(is_system_task_manager(
            "Taskmgr",
            r"C:\Windows\System32\Taskmgr.exe",
            r"C:\Windows",
        ));
        assert!(!is_system_task_manager(
            "Taskmgr",
            r"C:\Temp\Taskmgr.exe",
            r"C:\Windows",
        ));
        assert!(!is_system_task_manager(
            "Other",
            r"C:\Windows\System32\Taskmgr.exe",
            r"C:\Windows",
        ));
    }
}

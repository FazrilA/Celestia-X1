//! Stable taskbar enumeration and popup-aware native activation.

use celestia_protocol::ipc::RunningWindowItem;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Mutex, OnceLock};
use windows::core::{GUID, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, FILETIME, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DeregisterShellHookWindow, DestroyWindow, DispatchMessageW,
    EnumWindows, GetAncestor, GetClassNameW, GetForegroundWindow, GetLastActivePopup, GetMessageW,
    GetPropW, GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, PostMessageW, RegisterClassW, RegisterShellHookWindow,
    RegisterWindowMessageW, SendMessageTimeoutW, SetForegroundWindow, ShowWindowAsync,
    TranslateMessage, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GA_ROOTOWNER, GWL_EXSTYLE, GWL_STYLE,
    GW_OWNER, HSHELL_REDRAW, HSHELL_WINDOWACTIVATED, HSHELL_WINDOWCREATED, HSHELL_WINDOWDESTROYED,
    MSG, SC_MINIMIZE, SC_RESTORE, SMTO_ABORTIFHUNG, SW_MINIMIZE, SW_RESTORE, SW_SHOW,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE, WM_ENDSESSION, WM_SYSCOMMAND,
    WNDCLASSW, WS_CHILD, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_WINDOWEDGE,
    WS_POPUP,
};

static WINDOWS_DIRTY: AtomicBool = AtomicBool::new(true);
static FS_CHECK_DIRTY: AtomicBool = AtomicBool::new(true);
static SHELLHOOK_MSG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static SESSION_END: OnceLock<SyncSender<SyncSender<()>>> = OnceLock::new();

fn is_system_task_manager(name: &str, path: &str, system_root: &str) -> bool {
    let expected = format!(
        r"{}\System32\Taskmgr.exe",
        system_root.trim_end_matches(['\\', '/'])
    );
    name.eq_ignore_ascii_case("Taskmgr") && path.eq_ignore_ascii_case(&expected)
}

unsafe extern "system" fn window_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    // OBJID_WINDOW == 0
    if id_object != 0 || id_child != 0 {
        return;
    }
    WINDOWS_DIRTY.store(true, Ordering::Relaxed);
    FS_CHECK_DIRTY.store(true, Ordering::Relaxed);
}

unsafe extern "system" fn shell_hook_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ENDSESSION {
        if let Some(requests) = SESSION_END.get() {
            finish_windows_session(wparam, requests);
        }
        return LRESULT(0);
    }
    let sh_msg = SHELLHOOK_MSG.load(Ordering::Relaxed);
    if sh_msg != 0 && msg == sh_msg {
        // Mask HSHELL_HIGHBIT (0x8000) so HSHELL_RUDEAPPACTIVATED & HSHELL_FLASH match cleanly.
        let code = (wparam.0 as u32) & 0x7FFF;
        match code {
            HSHELL_WINDOWCREATED | HSHELL_WINDOWDESTROYED | HSHELL_WINDOWACTIVATED => {
                WINDOWS_DIRTY.store(true, Ordering::Relaxed);
                FS_CHECK_DIRTY.store(true, Ordering::Relaxed);
            }
            HSHELL_REDRAW => {
                WINDOWS_DIRTY.store(true, Ordering::Relaxed);
            }
            _ => {}
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn finish_windows_session(confirmed: WPARAM, requests: &SyncSender<SyncSender<()>>) {
    if confirmed.0 != 0 {
        let (saved, ack) = mpsc::sync_channel(1);
        if requests.try_send(saved).is_ok() {
            // Give Core time to save without holding up Windows shutdown indefinitely.
            let _ = ack.recv_timeout(std::time::Duration::from_millis(1500));
        }
    }
}

#[test]
fn confirmed_end_session_requests_a_final_save() {
    let (requests, pending) = mpsc::sync_channel(1);
    finish_windows_session(WPARAM(0), &requests);
    assert!(matches!(pending.try_recv(), Err(mpsc::TryRecvError::Empty)));
    std::thread::scope(|scope| {
        scope.spawn(|| finish_windows_session(WPARAM(1), &requests));
        let ack = pending
            .recv_timeout(std::time::Duration::from_secs(1))
            .unwrap();
        ack.send(()).unwrap();
    });
}

/// Starts a lightweight event-driven window watcher matching YASB's architecture:
/// - `RegisterShellHookWindow` tracks top-level window create/destroy/activate/title-redraw
///   with ZERO global accessibility hooks (avoids WinUI 3 / Task Manager UIA churn on scroll/tab/close).
/// - Narrow WinEvent hooks ONLY for foreground, minimize/restore, and UWP cloak/uncloak
///   (explicitly omitting `EVENT_OBJECT_CREATE/DESTROY/SHOW/HIDE/LOCATIONCHANGE/NAMECHANGE`).
pub fn start_window_event_watcher(session_end: SyncSender<SyncSender<()>>) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = SESSION_END.set(session_end);
    std::thread::Builder::new()
        .name("celestia-win-events".into())
        .spawn(|| unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let class_name = windows::core::w!("CelestiaX1ShellHookHost");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(shell_hook_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let shell_hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name,
                windows::core::w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                hinst,
                None,
            )
            .ok();
            let shell_registered = if let Some(hwnd) = shell_hwnd {
                let msg_id = RegisterWindowMessageW(windows::core::w!("SHELLHOOK"));
                SHELLHOOK_MSG.store(msg_id, Ordering::Relaxed);
                msg_id != 0 && RegisterShellHookWindow(hwnd).as_bool()
            } else {
                false
            };

            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            let events = [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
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
            if let Some(hwnd) = shell_hwnd {
                if shell_registered {
                    let _ = DeregisterShellHookWindow(hwnd);
                }
                let _ = DestroyWindow(hwnd);
            }
        })
        .ok();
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

pub(crate) fn process_identity_for_pid(pid: u32) -> Option<(String, String, u64)> {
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

pub fn ordered_windows<'a>(
    items: &'a [RunningWindowItem],
    saved: &[String],
) -> Cow<'a, [RunningWindowItem]> {
    if saved.is_empty() || items.len() < 2 {
        return Cow::Borrowed(items);
    }
    let ranks: HashMap<_, _> = saved.iter().enumerate().map(|(i, key)| (key, i)).collect();
    let rank = |w: &RunningWindowItem| ranks.get(&w.group_key).copied().unwrap_or(usize::MAX);
    if items.is_sorted_by_key(rank) {
        return Cow::Borrowed(items);
    }
    let mut result = items.to_vec();
    result.sort_by_key(rank);
    Cow::Owned(result)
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

pub fn start_window_scan_worker(
    scan: impl Fn() -> Vec<RunningWindowItem> + Send + 'static,
) -> std::io::Result<(SyncSender<()>, Receiver<Vec<RunningWindowItem>>)> {
    let (request_tx, request_rx) = mpsc::sync_channel(1);
    let (result_tx, result_rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("celestia-window-scan".into())
        .spawn(move || {
            use windows::Win32::System::Com::{
                CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED,
            };
            let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
            // Shell property stores can stall; never run them on the command loop or hold CoreState.
            while request_rx.recv().is_ok() {
                while request_rx.try_recv().is_ok() {}
                if result_tx.send(scan()).is_err() {
                    break;
                }
            }
            if initialized {
                unsafe { CoUninitialize() };
            }
        })?;
    Ok((request_tx, result_rx))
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
    use std::sync::mpsc;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, IUIAutomation, IUIAutomationWindowPattern, UIA_WindowPatternId,
        WindowVisualState_Minimized,
    };

    // Reuse one lazy UIA worker (spawned only on first elevated Task Manager minimize) so subsequent
    // clicks skip cold COM/UIA initialization, and run local Win32 guards BEFORE touching UIA.
    static WORKER: OnceLock<Mutex<Option<mpsc::SyncSender<(u64, (u32, u64))>>>> = OnceLock::new();
    let lock = WORKER.get_or_init(|| Mutex::new(None));
    let mut guard = match lock.lock() {
        Ok(g) => g,
        Err(_) => return,
    };
    if guard.is_none() {
        let (tx, rx) = mpsc::sync_channel::<(u64, (u32, u64))>(1);
        let spawned = std::thread::Builder::new()
            .name("celestia-uia-min".into())
            .spawn(move || unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                let automation: Option<IUIAutomation> =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok();
                while let Ok((hwnd_raw, id)) = rx.recv() {
                    let hwnd = HWND(hwnd_raw as usize as *mut c_void);
                    if task_manager_identity(hwnd) != Some(id)
                        || IsIconic(hwnd).as_bool()
                        || GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) != hwnd
                    {
                        continue;
                    }
                    if let Some(ref auto) = automation {
                        let result = (|| -> windows::core::Result<()> {
                            let element = auto.ElementFromHandle(hwnd)?;
                            let pattern: IUIAutomationWindowPattern =
                                element.GetCurrentPatternAs(UIA_WindowPatternId)?;
                            if pattern.CurrentCanMinimize()?.as_bool() {
                                pattern.SetWindowVisualState(WindowVisualState_Minimized)?;
                            }
                            Ok(())
                        })();
                        if let Err(err) = result {
                            tracing::warn!(%err, "Task Manager minimize unavailable");
                        }
                    }
                    mark_windows_dirty();
                }
                drop(automation);
                CoUninitialize();
            });
        if spawned.is_ok() {
            *guard = Some(tx);
        }
    }
    if let Some(ref tx) = *guard {
        let _ = tx.try_send((raw, identity));
    }
}

/// Toggle the selected window, directing activation to its visible owned dialog.
pub fn activate_or_toggle_window(raw_hwnd: u64) {
    activate_window_impl(raw_hwnd, true, unsafe { GetForegroundWindow() });
}

/// Activate the selected window without minimizing it when it is already foreground.
pub fn activate_window(raw_hwnd: u64) {
    activate_window_impl(raw_hwnd, false, unsafe { GetForegroundWindow() });
}

pub fn window_matches_identity(
    raw_hwnd: u64,
    expected_pid: u32,
    expected_process_created: &str,
) -> bool {
    let Ok(expected_created) = expected_process_created.parse::<u64>() else {
        return false;
    };
    if raw_hwnd == 0 || expected_pid == 0 || expected_created == 0 {
        return false;
    }
    let hwnd = HWND(raw_hwnd as usize as *mut c_void);
    unsafe {
        let mut observed_pid = 0;
        if !IsWindow(hwnd).as_bool()
            || GetWindowThreadProcessId(hwnd, Some(&mut observed_pid)) == 0
            || observed_pid != expected_pid
        {
            return false;
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, expected_pid) else {
            return false;
        };
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let matches = GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user)
            .is_ok()
            && ((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
                == expected_created;
        let _ = CloseHandle(handle);
        let mut final_pid = 0;
        matches
            && IsWindow(hwnd).as_bool()
            && GetWindowThreadProcessId(hwnd, Some(&mut final_pid)) != 0
            && final_pid == expected_pid
    }
}

fn activate_window_impl(raw_hwnd: u64, toggle: bool, fg: HWND) {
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
                // UIPI blocks ShowWindow/ShowWindowAsync into higher-integrity windows (e.g. an
                // elevated game launcher), while WM_SYSCOMMAND/SC_RESTORE crosses the boundary.
                let _ = SendMessageTimeoutW(
                    root_hwnd,
                    WM_SYSCOMMAND,
                    WPARAM(SC_RESTORE as usize),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    120,
                    None,
                );
                if IsIconic(root_hwnd).as_bool() {
                    let _ = ShowWindowAsync(root_hwnd, SW_RESTORE);
                }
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
        if toggle && !root_minimized && !popup_minimized && (fg == target || fg == root_hwnd) {
            // Use native minimization for frameless Qt windows, with a message fallback for elevation.
            if !ShowWindowAsync(root_hwnd, SW_MINIMIZE).as_bool()
                && PostMessageW(
                    root_hwnd,
                    WM_SYSCOMMAND,
                    WPARAM(SC_MINIMIZE as usize),
                    LPARAM(0),
                )
                .is_err()
            {
                if let Some(identity) = task_manager_identity(root_hwnd) {
                    minimize_task_manager(raw_hwnd, identity);
                }
            }
            return;
        }

        // Restoring an already maximized popup would return it to normal size.
        if popup_minimized {
            let _ = SendMessageTimeoutW(
                target,
                WM_SYSCOMMAND,
                WPARAM(SC_RESTORE as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                120,
                None,
            );
            if IsIconic(target).as_bool() {
                let _ = ShowWindowAsync(target, SW_RESTORE);
            }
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
pub(crate) mod tests {
    use super::{
        is_system_task_manager, shell_hook_wnd_proc, target_identity_matches, window_event_proc,
    };
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, SetActiveWindow};
    use windows::Win32::UI::WindowsAndMessaging::*;

    // The workspace omits Win32_System_StationsAndDesktops. Never switch the input desktop.
    pub(crate) fn on_private_desktop(test: fn()) {
        // Native activation can attach input queues; keep private-desktop lifetimes disjoint.
        static DESKTOP_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = DESKTOP_TEST.lock().unwrap();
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
        #[link(name = "imm32")]
        extern "system" {
            fn ImmDisableIME(thread: u32) -> i32;
        }
        unsafe {
            let previous =
                GetThreadDesktop(windows::Win32::System::Threading::GetCurrentThreadId());
            assert_ne!(previous, 0);
            assert_ne!(SetThreadDesktop(previous), 0);
            static NEXT_DESKTOP: std::sync::atomic::AtomicU64 =
                std::sync::atomic::AtomicU64::new(1);
            let id = NEXT_DESKTOP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // CreateDesktop also associates its caller; end that GUI thread before closing its handle.
            let (desktop, result) = std::thread::spawn(move || {
                let name = format!("CelestiaTest-{}-{id}\0", std::process::id());
                let name: Vec<_> = name.encode_utf16().collect();
                // DESKTOP_READOBJECTS | CREATEWINDOW | ENUMERATE | WRITEOBJECTS
                let desktop = CreateDesktopW(name.as_ptr(), 0, 0, 0, 0xc3, 0);
                assert_ne!(desktop, 0, "{}", std::io::Error::last_os_error());
                assert_ne!(SetThreadDesktop(desktop), 0);
                assert_ne!(ImmDisableIME(0), 0);
                let result = std::panic::catch_unwind(test);
                assert_ne!(
                    SetThreadDesktop(previous),
                    0,
                    "{}",
                    std::io::Error::last_os_error()
                );
                (desktop, result)
            })
            .join()
            .unwrap();
            assert_ne!(
                CloseDesktop(desktop),
                0,
                "{}",
                std::io::Error::last_os_error()
            );
            if let Err(error) = result {
                std::panic::resume_unwind(error);
            }
        }
    }

    pub(crate) unsafe fn fixture(style: WINDOW_STYLE, owner: HWND) -> HWND {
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

    pub(crate) unsafe fn pump_messages() {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }

    #[test]
    fn stalled_window_scan_does_not_block_requests_or_accumulate_work() {
        use std::time::Duration;
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (requests, results) = super::start_window_scan_worker(move || {
            entered_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            Vec::new()
        })
        .unwrap();
        requests.try_send(()).unwrap();
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        requests.try_send(()).unwrap();
        for _ in 0..100 {
            assert!(matches!(
                requests.try_send(()),
                Err(std::sync::mpsc::TrySendError::Full(()))
            ));
        }
        assert!(results.try_recv().is_err());
        release_tx.send(()).unwrap();
        results.recv_timeout(Duration::from_secs(2)).unwrap();
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        drop(requests);
        release_tx.send(()).unwrap();
        results.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(results.recv_timeout(Duration::from_secs(2)).is_err());
    }

    #[test]
    fn restoring_an_unpumped_window_returns_before_its_owner_resumes() {
        on_private_desktop(|| unsafe {
            use std::time::Duration;
            let window = fixture(WS_OVERLAPPEDWINDOW, HWND::default());
            let _ = ShowWindow(window, SW_SHOW);
            let _ = ShowWindow(window, SW_MINIMIZE);
            assert!(IsIconic(window).as_bool());
            let raw = window.0 as u64;
            let (done_tx, done_rx) = std::sync::mpsc::channel();
            let worker = std::thread::spawn(move || {
                super::activate_window_impl(raw, true, HWND::default());
                done_tx.send(()).unwrap();
            });
            // The owner deliberately does not pump messages until the core-side request returns.
            let bounded = done_rx.recv_timeout(Duration::from_secs(2));
            pump_messages();
            DestroyWindow(window).unwrap();
            worker.join().unwrap();
            bounded.unwrap();
        });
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
    fn visible_settings_toggle_minimizes_restores_and_activates_when_background() {
        on_private_desktop(|| unsafe {
            let settings = fixture(
                WS_POPUP | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU,
                HWND::default(),
            );
            let other = fixture(WS_OVERLAPPEDWINDOW | WS_VISIBLE, HWND::default());
            SetPropW(
                settings,
                super::SETTINGS_PROPERTY,
                windows::Win32::Foundation::HANDLE(settings.0),
            )
            .unwrap();
            let _ = ShowWindow(settings, SW_SHOW);
            for maximize in [false, true] {
                if maximize {
                    let _ = ShowWindow(settings, SW_MAXIMIZE);
                }
                let _ = SetActiveWindow(settings);
                assert_eq!(GetActiveWindow(), settings);
                let mut placement = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                GetWindowPlacement(settings, &mut placement).unwrap();
                let bounds = placement.rcNormalPosition;
                // A private desktop cannot become foreground. Supply its own active HWND instead.
                let raw = settings.0 as u64;
                let foreground = GetActiveWindow().0 as u64;
                // Core and Qt own different UI threads; the minimize must survive queued dispatch.
                std::thread::spawn(move || {
                    super::activate_window_impl(
                        raw,
                        true,
                        HWND(foreground as usize as *mut std::ffi::c_void),
                    );
                })
                .join()
                .unwrap();
                pump_messages();
                assert!(IsIconic(settings).as_bool());
                assert!(!IsIconic(other).as_bool());
                super::activate_window_impl(settings.0 as u64, true, GetActiveWindow());
                pump_messages();
                assert!(!IsIconic(settings).as_bool());
                assert!(IsWindowVisible(settings).as_bool());
                assert_eq!(GetActiveWindow(), settings);
                assert_eq!(IsZoomed(settings).as_bool(), maximize);
                GetWindowPlacement(settings, &mut placement).unwrap();
                assert_eq!(placement.rcNormalPosition, bounds);
                super::activate_window_impl(settings.0 as u64, false, GetActiveWindow());
                pump_messages();
                assert!(!IsIconic(settings).as_bool());
                let _ = SetActiveWindow(other);
                super::activate_window_impl(settings.0 as u64, true, GetActiveWindow());
                pump_messages();
                assert!(!IsIconic(settings).as_bool());
                assert_eq!(GetActiveWindow(), settings);
                assert!(!IsIconic(other).as_bool());
                assert_eq!(IsZoomed(settings).as_bool(), maximize);
            }
            RemovePropW(settings, super::SETTINGS_PROPERTY).unwrap();
            DestroyWindow(settings).unwrap();
            DestroyWindow(other).unwrap();
        });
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
            super::take_windows_dirty();
            super::take_fs_dirty();
            // Non-window object IDs (child controls / items) must be ignored.
            window_event_proc(
                Default::default(),
                EVENT_SYSTEM_FOREGROUND,
                root,
                -4,
                0,
                0,
                0,
            );
            assert!(!super::take_windows_dirty());
            assert!(!super::take_fs_dirty());
            // Top-level object (OBJID_WINDOW == 0, child == 0) marks dirty.
            window_event_proc(
                Default::default(),
                EVENT_SYSTEM_FOREGROUND,
                root,
                0,
                0,
                0,
                0,
            );
            assert!(super::take_windows_dirty());
            assert!(super::take_fs_dirty());
            // SHELLHOOK high-bit variants (HSHELL_FLASH / HSHELL_RUDEAPPACTIVATED) must also mark dirty.
            super::SHELLHOOK_MSG.store(WM_APP + 77, std::sync::atomic::Ordering::Relaxed);
            shell_hook_wnd_proc(
                root,
                WM_APP + 77,
                WPARAM((HSHELL_REDRAW | 0x8000) as usize),
                LPARAM(root.0 as isize),
            );
            assert!(super::take_windows_dirty());
            assert!(!super::take_fs_dirty());
            shell_hook_wnd_proc(
                root,
                WM_APP + 77,
                WPARAM((HSHELL_WINDOWACTIVATED | 0x8000) as usize),
                LPARAM(root.0 as isize),
            );
            assert!(super::take_windows_dirty());
            assert!(super::take_fs_dirty());
            DestroyWindow(root).unwrap();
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
        assert_eq!(
            super::ordered_windows(&reopened, &[]).as_ptr(),
            reopened.as_ptr()
        );
        assert_eq!(
            super::ordered_windows(&sorted, &saved).as_ptr(),
            sorted.as_ptr()
        );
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

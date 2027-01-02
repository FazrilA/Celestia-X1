//! Native Windows 11 Notification Center Listener & COM Toast Activator (Full YASB Parity in Rust!).
//!
//! Features:
//! - Reads ALL real Windows Action Center (`Win+N`) notifications via WinRT `UserNotificationListener`
//! - Extracts Toast XML via `ToastNotificationManager::History().GetHistoryWithId(aumid)` to recover:
//!   - `launch` deep-link arguments (e.g. Discord channel/DM target!)
//!   - `activationType` (`foreground` | `protocol` | `background`)
//!   - `hero` & inline images (e.g. Snipping Tool screenshot preview!)
//!   - `appLogoOverride` avatars (including `file://`, `ms-appx://`, `ms-appdata://`, and `wpnidm` web cache)
//! - Click activation invokes the app's out-of-process COM `INotificationActivationCallback::Activate`
//!   (the exact interface Windows Action Center calls to jump straight into Discord / Snipping Tool!),
//!   with safe protocol URI and `shell:AppsFolder\<aumid>` fallbacks!
//! - Supports individual dismiss (`RemoveNotification`) and Clear All synced with Windows Action Center.

use celestia_protocol::ipc::{NotificationActionItem, NotificationItem};
use chrono::{DateTime, Local, TimeZone, Utc};
use std::collections::HashMap;
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tracing::{info, warn};
use windows::core::{IUnknown, Interface, GUID, HRESULT, HSTRING, PCSTR, PCWSTR};
use windows::ApplicationModel::AppInfo;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::System::Com::{
    CLSIDFromString, CoCreateInstance, CoInitializeEx, CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CLASSES_ROOT,
    HKEY_CURRENT_USER, KEY_READ, REG_SZ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GetForegroundWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, ASFW_ANY,
};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{
    KnownNotificationBindings, NotificationKinds, ToastNotificationManager,
};

const WINRT_EPOCH_OFFSET_SECS: i64 = 11_644_473_600;
const WNF_SHEL_NOTIFICATION_TOTAL: u64 = 0x0D83_063E_A3B8_D035; // Win11 Action Center toast total
const WNF_SHEL_NOTIFICATIONS: u64 = 0x0D83_063E_A3BC_1035; // Win10 fallback

type WnfCallbackFn = unsafe extern "system" fn(
    u64,
    u32,
    *mut std::ffi::c_void,
    *mut std::ffi::c_void,
    *mut std::ffi::c_void,
    u32,
) -> i32;

type RtlSubscribeWnfFn = unsafe extern "system" fn(
    *mut *mut std::ffi::c_void,
    u64,
    u32,
    WnfCallbackFn,
    *mut std::ffi::c_void,
    *mut std::ffi::c_void,
    u32,
    u32,
) -> i32;

static WNF_NOTIF_TX: OnceLock<Mutex<Option<Sender<NotifCmd>>>> = OnceLock::new();

unsafe extern "system" fn wnf_notif_callback(
    _state_name: u64,
    _change_stamp: u32,
    _type_id: *mut std::ffi::c_void,
    _callback_ctx: *mut std::ffi::c_void,
    _buffer: *mut std::ffi::c_void,
    _length: u32,
) -> i32 {
    if let Some(lock) = WNF_NOTIF_TX.get() {
        if let Ok(guard) = lock.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(NotifCmd::Refresh);
            }
        }
    }
    0
}

fn try_subscribe_wnf_notifications(tx: Sender<NotifCmd>) -> bool {
    let lock = WNF_NOTIF_TX.get_or_init(|| Mutex::new(None));
    *lock.lock().unwrap() = Some(tx);

    unsafe {
        let ntdll_name = to_wide("ntdll.dll");
        let Ok(hmod) = GetModuleHandleW(PCWSTR(ntdll_name.as_ptr())) else {
            return false;
        };
        let proc_name = b"RtlSubscribeWnfStateChangeNotification\0";
        let Some(proc_addr) = GetProcAddress(hmod, PCSTR(proc_name.as_ptr())) else {
            return false;
        };
        let subscribe: RtlSubscribeWnfFn = std::mem::transmute(proc_addr);

        for state in [WNF_SHEL_NOTIFICATION_TOTAL, WNF_SHEL_NOTIFICATIONS] {
            let mut sub: *mut std::ffi::c_void = std::ptr::null_mut();
            let status = subscribe(
                &mut sub,
                state,
                0,
                wnf_notif_callback,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                0,
            );
            if status == 0 && !sub.is_null() {
                info!("Subscribed to kernel WNF notifications (state=0x{state:016X}, 0% idle CPU)");
                return true;
            }
        }
    }
    false
}

/// Minimal COM vtable for Windows `INotificationActivationCallback`
/// IID = {53E31837-6600-4A81-9395-75CFFE746F94}
const IID_INOTIFICATION_ACTIVATION_CALLBACK: GUID =
    GUID::from_u128(0x53E31837_6600_4A81_9395_75CFFE746F94);

#[repr(C)]
struct NotificationActivationCallbackVtbl {
    query_interface: unsafe extern "system" fn(
        *mut std::ffi::c_void,
        *const GUID,
        *mut *mut std::ffi::c_void,
    ) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32,
    release: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32,
    activate: unsafe extern "system" fn(
        *mut std::ffi::c_void,
        PCWSTR,
        PCWSTR,
        *const std::ffi::c_void,
        u32,
    ) -> HRESULT,
}

#[repr(C)]
struct NotificationUserInputData {
    key: PCWSTR,
    value: PCWSTR,
}

#[repr(C)]
struct NotificationActivationCallbackRaw {
    vtbl: *const NotificationActivationCallbackVtbl,
}

enum NotifCmd {
    Refresh,
    Dismiss(Vec<u64>),
    Activate(u64),
    Reply {
        id: u64,
        input_id: String,
        text: String,
        arguments: String,
    },
    Action {
        id: u64,
        arguments: String,
        activation_type: String,
    },
}

#[derive(Default)]
struct SharedNotifState {
    access_allowed: bool,
    items: Vec<NotificationItem>,
    // None while queued, then a deadline for Windows to confirm removal.
    pending: HashMap<u64, Option<Instant>>,
    /// Cheap change-detection signature: IDs of the last fully parsed Action Center list.
    last_ids: Vec<u64>,
    last_full_parse: Option<std::time::Instant>,
    artwork_retry_at: Option<Instant>,
    artwork_pending: Vec<u64>,
    artwork_attempt: usize,
}

impl SharedNotifState {
    fn reconcile(&mut self, now: Instant) -> bool {
        let before = self.pending.len();
        self.pending.retain(|id, deadline| match deadline {
            None => true,
            Some(end) => *end > now && self.last_ids.contains(id),
        });
        self.pending.len() != before
    }

    fn schedule_artwork_retry(&mut self, missing: &[u64], now: Instant) {
        if self.last_full_parse.is_none() {
            return;
        }
        self.artwork_pending.retain(|id| missing.contains(id));
        for &id in missing {
            if !self.last_ids.contains(&id) {
                self.artwork_pending.push(id);
                self.artwork_attempt = 0;
            }
        }
        if self.artwork_pending.is_empty() {
            self.artwork_retry_at = None;
        } else if self.artwork_retry_at.is_none() || self.artwork_attempt == 0 {
            let delays = [350, 1000, 2400];
            self.artwork_retry_at = delays
                .get(self.artwork_attempt)
                .map(|&ms| now + Duration::from_millis(ms));
            self.artwork_attempt += 1;
            if self.artwork_retry_at.is_none() {
                self.artwork_pending.clear();
            }
        }
    }
}

#[test]
fn artwork_retries_stop_on_success_or_before_popup_expires() {
    let now = Instant::now();
    let mut state = SharedNotifState::default();
    state.schedule_artwork_retry(&[1], now);
    assert!(state.artwork_retry_at.is_none());
    state.last_full_parse = Some(now);
    state.last_ids = vec![1];
    state.schedule_artwork_retry(&[1, 2], now);
    state.last_ids.push(2);
    for ms in [350, 1350, 3750] {
        let due = state.artwork_retry_at.take().unwrap();
        assert_eq!(due.duration_since(now), Duration::from_millis(ms));
        state.schedule_artwork_retry(&[1, 2], due);
    }
    assert!(state.artwork_retry_at.is_none());
    state.schedule_artwork_retry(&[1, 3], now);
    state.last_ids.push(3);
    assert!(state.artwork_retry_at.is_some());
    state.schedule_artwork_retry(&[1], now);
    assert!(state.artwork_retry_at.is_none());
}

#[test]
fn toast_artwork_cannot_borrow_another_message_with_the_same_title() {
    let mut history: Vec<_> = (0..30)
        .map(|i| ParsedToastXml {
            texts: vec!["Chat".into(), i.to_string()],
            logo_src: i.to_string(),
            ..Default::default()
        })
        .collect();
    assert!(pop_matching_toast(&mut history, &["Chat".into()]).is_none());
    assert!(pop_matching_toast(&mut history, &["Chat".into(), "missing".into()]).is_none());
    let msg = pop_matching_toast(&mut history, &["Chat".into(), "28".into()]).unwrap();
    assert_eq!(msg.logo_src, "28");
    assert_eq!(history.len(), 29);
}

#[test]
fn dismissal_survives_stale_reads_until_confirmed_or_expired() {
    let now = Instant::now();
    let mut state = SharedNotifState::default();
    state.pending.insert(1, None);
    state.pending.insert(2, Some(now + Duration::from_secs(2)));
    state.last_ids = vec![2, 3];
    assert!(!state.reconcile(now));
    state.last_ids = vec![3];
    assert!(state.reconcile(now));
    assert!(state.pending.contains_key(&1));
    state.pending.insert(3, Some(now));
    assert!(state.reconcile(now));
    assert!(!state.pending.contains_key(&3));
}

pub struct WindowsNotificationManager {
    tx: Sender<NotifCmd>,
    shared: Arc<Mutex<SharedNotifState>>,
}

impl WindowsNotificationManager {
    pub fn start(notify_dirty_tx: Sender<()>) -> Self {
        let (tx, rx) = mpsc::channel::<NotifCmd>();
        let shared = Arc::new(Mutex::new(SharedNotifState {
            access_allowed: true,
            ..Default::default()
        }));
        let shared_bg = Arc::clone(&shared);
        let wnf_tx = tx.clone();

        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let listener = match UserNotificationListener::Current() {
                Ok(l) => l,
                Err(e) => {
                    warn!("UserNotificationListener unavailable: {e}");
                    shared_bg.lock().unwrap().access_allowed = false;
                    return;
                }
            };

            let status = listener
                .RequestAccessAsync()
                .ok()
                .and_then(|op| op.get().ok())
                .unwrap_or(UserNotificationListenerAccessStatus::Unspecified);
            let allowed = status == UserNotificationListenerAccessStatus::Allowed;
            info!("Windows Notification Listener started (allowed={allowed})");

            {
                let mut g = shared_bg.lock().unwrap();
                g.access_allowed = allowed;
            }
            if allowed {
                refresh_into(&listener, &shared_bg, &notify_dirty_tx);
            } else {
                let _ = notify_dirty_tx.send(());
            }

            let wnf_active = try_subscribe_wnf_notifications(wnf_tx);
            // Event-driven via kernel WNF (15s safety fallback -> 0.00% idle CPU + <100ms instant popups!)
            // Falls back to 1200ms poll only on older Windows builds without WNF support.
            let poll_timeout = if wnf_active {
                Duration::from_secs(15)
            } else {
                Duration::from_millis(1200)
            };

            loop {
                let timeout = {
                    let g = shared_bg.lock().unwrap();
                    g.pending
                        .values()
                        .flatten()
                        .copied()
                        .chain(g.artwork_retry_at)
                        .min()
                        .map_or(poll_timeout, |end| {
                            end.saturating_duration_since(Instant::now())
                                .min(poll_timeout)
                        })
                };
                match rx.recv_timeout(timeout) {
                    Ok(cmd) => {
                        // Coalesce burst of WNF callbacks (e.g. multiple Discord messages) into one read
                        if matches!(cmd, NotifCmd::Refresh) {
                            std::thread::sleep(Duration::from_millis(75));
                        }
                        let mut cmds = vec![cmd];
                        while let Ok(more) = rx.try_recv() {
                            if matches!(more, NotifCmd::Refresh)
                                && cmds.iter().any(|c| matches!(c, NotifCmd::Refresh))
                            {
                                continue;
                            }
                            cmds.push(more);
                        }
                        for c in cmds {
                            handle_cmd(&listener, c, &shared_bg, &notify_dirty_tx);
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        refresh_into(&listener, &shared_bg, &notify_dirty_tx);
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                if shared_bg.lock().unwrap().reconcile(Instant::now()) {
                    let _ = notify_dirty_tx.send(());
                }
            }
        });

        Self { tx, shared }
    }

    pub fn snapshot(&self) -> (bool, Vec<NotificationItem>) {
        let g = self.shared.lock().unwrap();
        (
            g.access_allowed,
            g.items
                .iter()
                .filter(|n| !g.pending.contains_key(&n.id))
                .cloned()
                .collect(),
        )
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(NotifCmd::Refresh);
    }

    pub fn dismiss(&self, mut ids: Vec<u64>) -> bool {
        let mut g = self.shared.lock().unwrap();
        ids.retain(|id| !g.pending.contains_key(id));
        if !ids.is_empty() {
            if self.tx.send(NotifCmd::Dismiss(ids.clone())).is_err() {
                return false;
            }
            g.pending.extend(ids.into_iter().map(|id| (id, None)));
        }
        true
    }

    pub fn activate(&self, id: u64) {
        let _ = self.tx.send(NotifCmd::Activate(id));
    }

    pub fn reply(&self, id: u64, input_id: String, text: String, arguments: String) {
        let _ = self.tx.send(NotifCmd::Reply {
            id,
            input_id,
            text,
            arguments,
        });
    }

    pub fn invoke_action(&self, id: u64, arguments: String, activation_type: String) {
        let _ = self.tx.send(NotifCmd::Action {
            id,
            arguments,
            activation_type,
        });
    }
}

fn handle_cmd(
    listener: &UserNotificationListener,
    cmd: NotifCmd,
    shared: &Arc<Mutex<SharedNotifState>>,
    dirty_tx: &Sender<()>,
) {
    match cmd {
        NotifCmd::Refresh => refresh_into(listener, shared, dirty_tx),
        NotifCmd::Dismiss(ids) => {
            for id in ids {
                let removed =
                    u32::try_from(id).is_ok_and(|id| listener.RemoveNotification(id).is_ok());
                let mut g = shared.lock().unwrap();
                if removed {
                    g.pending
                        .insert(id, Some(Instant::now() + Duration::from_secs(2)));
                } else {
                    warn!("Windows rejected notification dismissal");
                    g.pending.remove(&id);
                    let _ = dirty_tx.send(());
                }
            }
            refresh_into(listener, shared, dirty_tx);
        }
        NotifCmd::Activate(id) => {
            let item_opt = {
                shared
                    .lock()
                    .unwrap()
                    .items
                    .iter()
                    .find(|n| n.id == id)
                    .cloned()
            };
            if let Some(item) = item_opt {
                let ok = activate_toast_with_inputs(
                    &item.aumid,
                    &item.launch,
                    &item.activation_type,
                    &[],
                    &item.app,
                    true,
                );
                let activated = ok || show_app_fallback(&item.aumid);
                if activated {
                    if let Ok(u32_id) = u32::try_from(id) {
                        let _ = listener.RemoveNotification(u32_id);
                    }
                }
                refresh_into(listener, shared, dirty_tx);
            }
        }
        NotifCmd::Reply {
            id,
            input_id,
            text,
            arguments,
        } => {
            let item_opt = {
                shared
                    .lock()
                    .unwrap()
                    .items
                    .iter()
                    .find(|n| n.id == id)
                    .cloned()
            };
            if let Some(item) = item_opt {
                let effective_input_id = if input_id.trim().is_empty() {
                    item.reply_input_id.clone()
                } else {
                    input_id
                };
                let effective_args = if arguments.trim().is_empty() {
                    if !item.reply_action_args.is_empty() {
                        item.reply_action_args.clone()
                    } else {
                        item.launch.clone()
                    }
                } else {
                    arguments
                };
                let inputs = [(effective_input_id.as_str(), text.as_str())];
                let ok = activate_toast_with_inputs(
                    &item.aumid,
                    &effective_args,
                    "background",
                    &inputs,
                    &item.app,
                    false,
                );
                let activated = if !ok {
                    // Fallback: bring app to foreground if COM activator was unavailable (e.g. UWP background-only task)
                    show_app_fallback(&item.aumid)
                } else {
                    true
                };
                if activated {
                    if let Ok(u32_id) = u32::try_from(id) {
                        let _ = listener.RemoveNotification(u32_id);
                    }
                }
                refresh_into(listener, shared, dirty_tx);
            }
        }
        NotifCmd::Action {
            id,
            arguments,
            activation_type,
        } => {
            let item_opt = {
                shared
                    .lock()
                    .unwrap()
                    .items
                    .iter()
                    .find(|n| n.id == id)
                    .cloned()
            };
            if let Some(item) = item_opt {
                let effective_args = if arguments.trim().is_empty() {
                    item.launch.clone()
                } else {
                    arguments
                };
                let effective_type = if activation_type.trim().is_empty() {
                    "background"
                } else {
                    activation_type.as_str()
                };
                let ok = activate_toast_with_inputs(
                    &item.aumid,
                    &effective_args,
                    effective_type,
                    &[],
                    &item.app,
                    false,
                );
                let activated = if !ok && effective_type != "background" {
                    show_app_fallback(&item.aumid)
                } else {
                    ok
                };
                if activated {
                    if let Ok(u32_id) = u32::try_from(id) {
                        let _ = listener.RemoveNotification(u32_id);
                    }
                }
                refresh_into(listener, shared, dirty_tx);
            }
        }
    }
}

fn refresh_into(
    listener: &UserNotificationListener,
    shared: &Arc<Mutex<SharedNotifState>>,
    dirty_tx: &Sender<()>,
) {
    let retry_artwork = {
        let mut g = shared.lock().unwrap();
        if g.artwork_retry_at.is_some_and(|at| at <= Instant::now()) {
            g.artwork_retry_at.take().is_some()
        } else {
            false
        }
    };
    let status = listener
        .GetAccessStatus()
        .unwrap_or(UserNotificationListenerAccessStatus::Denied);
    if status != UserNotificationListenerAccessStatus::Allowed {
        let mut g = shared.lock().unwrap();
        let changed = g.access_allowed || !g.items.is_empty();
        g.access_allowed = false;
        g.items.clear();
        g.artwork_retry_at = None;
        g.artwork_pending.clear();
        if changed {
            let _ = dirty_tx.send(());
        }
        return;
    }

    let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) else {
        return;
    };
    let Ok(list) = op.get() else {
        return;
    };

    let count = list.Size().unwrap_or(0);

    // FAST PATH: if the set of notification IDs is unchanged since the last full parse, skip the
    // expensive per-AUMID Toast XML history read + AppInfo + image resolution entirely.
    // (Full re-parse still forced every 8s so late-downloaded avatars/images get picked up.)
    let mut ids: Vec<u64> = Vec::with_capacity(count as usize);
    for i in 0..count {
        if let Ok(n) = list.GetAt(i) {
            ids.push(n.Id().unwrap_or(0) as u64);
        }
    }
    let retry_ids = {
        let g = shared.lock().unwrap();
        let fresh = g
            .last_full_parse
            .map(|t| t.elapsed() < Duration::from_secs(8))
            .unwrap_or(false);
        if g.access_allowed && fresh && g.last_ids == ids {
            if !retry_artwork {
                return;
            }
            g.artwork_pending.clone()
        } else {
            Vec::new()
        }
    };

    let mut raw_entries = Vec::with_capacity(count as usize);
    for i in 0..count {
        let Ok(n) = list.GetAt(i) else { continue };
        let id = n.Id().unwrap_or(0) as u64;
        if !retry_ids.is_empty() && !retry_ids.contains(&id) {
            continue;
        }
        let created_100ns = n.CreationTime().map(|dt| dt.UniversalTime).unwrap_or(0);

        let (aumid, app_name, pkg_family) = n
            .AppInfo()
            .map(|ai| {
                let id_s = ai
                    .AppUserModelId()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let disp = ai
                    .DisplayInfo()
                    .and_then(|d| d.DisplayName())
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let fam = ai
                    .PackageFamilyName()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                (id_s, disp, fam)
            })
            .unwrap_or_default();

        let mut texts = Vec::new();
        if let Ok(generic_key) = KnownNotificationBindings::ToastGeneric() {
            if let Ok(binding) = n
                .Notification()
                .and_then(|no| no.Visual())
                .and_then(|v| v.GetBinding(&generic_key))
            {
                if let Ok(elems) = binding.GetTextElements() {
                    let tcount = elems.Size().unwrap_or(0);
                    for ti in 0..tcount {
                        if let Ok(el) = elems.GetAt(ti) {
                            if let Ok(ts) = el.Text() {
                                let s = ts.to_string_lossy().trim().to_string();
                                if !s.is_empty() {
                                    texts.push(s);
                                }
                            }
                        }
                    }
                }
            }
        }
        raw_entries.push((id, created_100ns, aumid, app_name, pkg_family, texts));
    }

    // Newest first (matching Windows Action Center & YASB)
    raw_entries.sort_by(|a, b| b.1.cmp(&a.1));

    // Read Toast XML history per unique AUMID so we recover launch args + hero/inline/logo images!
    let mut xml_history: HashMap<String, Vec<ParsedToastXml>> = HashMap::new();
    for (_, _, aumid, _, _, _) in &raw_entries {
        if !aumid.is_empty() && !xml_history.contains_key(aumid) {
            xml_history.insert(aumid.clone(), read_toast_xml_history(aumid));
        }
    }

    let mut items = Vec::with_capacity(raw_entries.len());
    let mut web_images = HashMap::new();
    let mut missing_artwork = Vec::new();
    for (id, created_100ns, aumid, app_name, pkg_family, texts) in raw_entries {
        let parsed = xml_history
            .get_mut(&aumid)
            .and_then(|list| pop_matching_toast(list, &texts));

        let title = texts.first().cloned().unwrap_or_default();
        let body = if texts.len() > 1 {
            texts[1..].join("\n")
        } else {
            String::new()
        };
        let display_app = if !app_name.is_empty() {
            app_name
        } else if !aumid.is_empty() {
            friendly_aumid_name(&aumid)
        } else {
            "Windows".into()
        };

        let (
            launch,
            activation_type,
            logo_path,
            logo_circle,
            image_path,
            reply_input_id,
            reply_placeholder,
            reply_action_args,
            reply_action_label,
            actions,
        ) = if let Some(p) = parsed {
            let mut resolve =
                |src: &str| resolve_toast_image(src, &aumid, &pkg_family, &mut web_images);
            let logo = resolve(&p.logo_src);
            let hero = resolve(&p.hero_src);
            let inline = resolve(&p.inline_src);
            let img = if !hero.is_empty() { hero } else { inline };
            if (!p.logo_src.is_empty() && logo.is_empty())
                || ((!p.hero_src.is_empty() || !p.inline_src.is_empty()) && img.is_empty())
            {
                missing_artwork.push(id);
            }
            (
                p.launch,
                p.activation_type,
                logo,
                p.logo_circle,
                img,
                p.reply_input_id,
                p.reply_placeholder,
                p.reply_action_args,
                p.reply_action_label,
                p.actions,
            )
        } else {
            if !aumid.is_empty() {
                missing_artwork.push(id);
            }
            if !retry_ids.is_empty() {
                continue;
            }
            (
                String::new(),
                "foreground".into(),
                String::new(),
                false,
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                Vec::new(),
            )
        };

        items.push(NotificationItem {
            id,
            aumid,
            app: display_app,
            title: if title.is_empty() && body.is_empty() {
                "New notification".into()
            } else {
                title
            },
            body,
            time_hm: format_winrt_time_hm(created_100ns),
            launch,
            activation_type,
            logo_path,
            logo_circle,
            image_path,
            is_windows: true,
            reply_input_id,
            reply_placeholder,
            reply_action_args,
            reply_action_label,
            actions,
        });
    }

    let mut g = shared.lock().unwrap();
    g.schedule_artwork_retry(&missing_artwork, Instant::now());
    if !retry_ids.is_empty() {
        // Late XML can also supply reply actions. Never replace a resolved image with a cache miss.
        let mut changed = false;
        for mut item in items {
            if let Some(old) = g.items.iter_mut().find(|old| old.id == item.id) {
                if old.aumid != item.aumid
                    || old.title != item.title
                    || old.body != item.body
                    || old.time_hm != item.time_hm
                {
                    continue;
                }
                if item.logo_path.is_empty() {
                    item.logo_path.clone_from(&old.logo_path);
                    item.logo_circle = old.logo_circle;
                }
                if item.image_path.is_empty() {
                    item.image_path.clone_from(&old.image_path);
                }
                changed |= *old != item;
                *old = item;
            }
        }
        drop(g);
        if changed {
            let _ = dirty_tx.send(());
        }
        return;
    }
    let changed = !g.access_allowed || g.items != items;
    g.access_allowed = true;
    g.items = items;
    g.last_ids = ids;
    g.last_full_parse = Some(std::time::Instant::now());
    if changed {
        let _ = dirty_tx.send(());
    }
}

#[derive(Debug, Clone, Default)]
struct ParsedToastXml {
    launch: String,
    activation_type: String,
    texts: Vec<String>,
    logo_src: String,
    logo_circle: bool,
    hero_src: String,
    inline_src: String,
    reply_input_id: String,
    reply_placeholder: String,
    reply_action_args: String,
    reply_action_label: String,
    actions: Vec<NotificationActionItem>,
}

fn read_toast_xml_history(aumid: &str) -> Vec<ParsedToastXml> {
    let Ok(hist_mgr) = ToastNotificationManager::History() else {
        return Vec::new();
    };
    let Ok(list) = hist_mgr.GetHistoryWithId(&HSTRING::from(aumid)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let total = list.Size().unwrap_or(0);
    for i in 0..total {
        let Ok(toast) = list.GetAt(i) else { continue };
        let Ok(xml) = toast.Content().and_then(|c| c.GetXml()) else {
            continue;
        };
        let xml_str = xml.to_string_lossy();
        if !xml_str.is_empty() {
            out.push(parse_toast_xml(&xml_str));
        }
    }
    out
}

fn pop_matching_toast(list: &mut Vec<ParsedToastXml>, texts: &[String]) -> Option<ParsedToastXml> {
    if let Some(pos) = list.iter().position(|t| t.texts == texts) {
        return Some(list.remove(pos));
    }
    // Only tolerate a missing attribution line. A shared title can belong to a different chat.
    if texts.is_empty() {
        return None;
    }
    let mut matches = list.iter().enumerate().filter(|(_, t)| {
        !t.texts.is_empty() && (t.texts.starts_with(texts) || texts.starts_with(&t.texts))
    });
    let (pos, _) = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(list.remove(pos))
}

fn parse_toast_xml(xml: &str) -> ParsedToastXml {
    let mut res = ParsedToastXml {
        activation_type: "foreground".into(),
        ..Default::default()
    };

    // 1. Parse <toast ...> attributes
    if let Some(t_start) = xml.find("<toast") {
        if let Some(t_end) = xml[t_start..].find('>') {
            let tag = &xml[t_start..t_start + t_end];
            if let Some(v) = extract_xml_attr(tag, "launch") {
                res.launch = xml_unescape(&v);
            }
            if let Some(v) = extract_xml_attr(tag, "activationType") {
                res.activation_type = v.to_ascii_lowercase();
            }
        }
    }

    // 2. Parse <text ...>...</text> (skip attribution placement)
    let mut scan = xml;
    while let Some(pos) = scan.find("<text") {
        scan = &scan[pos + 5..];
        let Some(tag_end) = scan.find('>') else {
            break;
        };
        let attrs = &scan[..tag_end];
        if attrs.ends_with('/') {
            scan = &scan[tag_end + 1..];
            continue;
        }
        scan = &scan[tag_end + 1..];
        let Some(close) = scan.find("</text>") else {
            break;
        };
        let inner = xml_unescape(scan[..close].trim());
        scan = &scan[close + 7..];
        let is_attr = extract_xml_attr(attrs, "placement")
            .map(|p| p.eq_ignore_ascii_case("attribution"))
            .unwrap_or(false);
        if !is_attr && !inner.is_empty() {
            res.texts.push(inner);
        }
    }

    // 3. Parse <image .../> tags
    let mut iscan = xml;
    while let Some(pos) = iscan.find("<image") {
        iscan = &iscan[pos + 6..];
        let Some(tag_end) = iscan.find('>') else {
            break;
        };
        let attrs = &iscan[..tag_end];
        iscan = &iscan[tag_end + 1..];
        let Some(src) = extract_xml_attr(attrs, "src") else {
            continue;
        };
        let src = xml_unescape(src.trim());
        let placement = extract_xml_attr(attrs, "placement")
            .unwrap_or_default()
            .to_ascii_lowercase();
        if placement == "applogooverride" {
            if res.logo_src.is_empty() {
                res.logo_src = src;
                res.logo_circle = extract_xml_attr(attrs, "hint-crop")
                    .map(|c| c.eq_ignore_ascii_case("circle"))
                    .unwrap_or(false);
            }
        } else if placement == "hero" {
            if res.hero_src.is_empty() {
                res.hero_src = src;
            }
        } else if placement.is_empty() {
            if res.inline_src.is_empty() {
                res.inline_src = src;
            }
        }
    }

    // 4. Parse <input id="..." type="text" placeHolderContent="..." /> (Discord / Telegram / WhatsApp Quick Reply!)
    let mut inscan = xml;
    while let Some(pos) = inscan.find("<input") {
        inscan = &inscan[pos + 6..];
        let Some(tag_end) = inscan.find('>') else {
            break;
        };
        let attrs = &inscan[..tag_end];
        inscan = &inscan[tag_end + 1..];
        let ty = extract_xml_attr(attrs, "type")
            .unwrap_or_else(|| "text".into())
            .to_ascii_lowercase();
        if ty == "text" && res.reply_input_id.is_empty() {
            if let Some(id_val) = extract_xml_attr(attrs, "id") {
                res.reply_input_id = xml_unescape(id_val.trim());
                res.reply_placeholder = extract_xml_attr(attrs, "placeHolderContent")
                    .map(|s| xml_unescape(s.trim()))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "Send Message".into());
            }
        }
    }

    // 5. Parse <action content="..." arguments="..." activationType="..." hint-inputId="..." />
    let mut actscan = xml;
    while let Some(pos) = actscan.find("<action") {
        // Ensure it's <action ...> and not <actions>
        let after = &actscan[pos + 7..];
        if after.starts_with('s') {
            actscan = after;
            continue;
        }
        actscan = after;
        let Some(tag_end) = actscan.find('>') else {
            break;
        };
        let attrs = &actscan[..tag_end];
        actscan = &actscan[tag_end + 1..];
        // Skip context menu items (e.g. "Turn off notifications")
        if extract_xml_attr(attrs, "placement")
            .map(|p| p.eq_ignore_ascii_case("contextmenu"))
            .unwrap_or(false)
        {
            continue;
        }
        let content = extract_xml_attr(attrs, "content")
            .map(|s| xml_unescape(s.trim()))
            .unwrap_or_default();
        let arguments = extract_xml_attr(attrs, "arguments")
            .map(|s| xml_unescape(s.trim()))
            .unwrap_or_default();
        let act_type = extract_xml_attr(attrs, "activationType")
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "foreground".into());
        let hint_input = extract_xml_attr(attrs, "hint-inputId")
            .map(|s| xml_unescape(s.trim()))
            .unwrap_or_default();

        if !res.reply_input_id.is_empty() && hint_input == res.reply_input_id {
            res.reply_action_args = arguments;
            res.reply_action_label = if content.is_empty() {
                "Send".into()
            } else {
                content
            };
        } else if !content.is_empty() && res.actions.len() < 4 {
            res.actions.push(NotificationActionItem {
                label: content,
                arguments,
                activation_type: act_type,
            });
        }
    }
    if !res.reply_input_id.is_empty() && res.reply_action_label.is_empty() {
        res.reply_action_label = "Send".into();
    }

    res
}

fn extract_xml_attr(tag: &str, name: &str) -> Option<String> {
    let double_pat = format!("{name}=\"");
    if let Some(pos) = tag.find(&double_pat) {
        let rest = &tag[pos + double_pat.len()..];
        if let Some(end) = rest.find('"') {
            return Some(rest[..end].to_string());
        }
    }
    let single_pat = format!("{name}='");
    if let Some(pos) = tag.find(&single_pat) {
        let rest = &tag[pos + single_pat.len()..];
        if let Some(end) = rest.find('\'') {
            return Some(rest[..end].to_string());
        }
    }
    None
}

fn xml_unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn resolve_toast_image(
    src: &str,
    aumid: &str,
    pkg_family: &str,
    web_images: &mut HashMap<String, String>,
) -> String {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    let candidate: Option<PathBuf> = if lower.starts_with("file:///") {
        let raw_path = percent_decode(&trimmed[8..]).replace('/', "\\");
        Some(PathBuf::from(raw_path))
    } else if lower.starts_with("file://") {
        let rest = &trimmed[7..];
        if rest.starts_with('/') {
            Some(PathBuf::from(percent_decode(&rest[1..]).replace('/', "\\")))
        } else {
            None
        }
    } else if trimmed.len() >= 3
        && trimmed.as_bytes()[0].is_ascii_alphabetic()
        && trimmed.as_bytes()[1] == b':'
    {
        Some(PathBuf::from(trimmed))
    } else if lower.starts_with("ms-appx:///") || lower.starts_with("ms-appx://") {
        let rel = trimmed
            .split_once("://")
            .map(|(_, r)| r.trim_start_matches('/'))
            .unwrap_or("");
        get_package_install_dir(aumid).map(|root| root.join(percent_decode(rel)))
    } else if lower.starts_with("ms-appdata:///") && !pkg_family.is_empty() {
        let Some((kind, rel)) = trimmed["ms-appdata:///".len()..].split_once('/') else {
            return String::new();
        };
        let folder = match kind.to_ascii_lowercase().as_str() {
            "local" => "LocalState",
            "temp" => "TempState",
            "roaming" => "RoamingState",
            _ => return String::new(),
        };
        let rel = PathBuf::from(percent_decode(rel));
        if !rel
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            return String::new();
        }
        std::env::var_os("LOCALAPPDATA").map(|la| {
            PathBuf::from(la)
                .join("Packages")
                .join(pkg_family)
                .join(folder)
                .join(rel)
        })
    } else if lower.starts_with("http://") || lower.starts_with("https://") {
        return resolve_web_image(trimmed, web_images, lookup_wpnidm_cached_image);
    } else {
        None
    };

    if let Some(p) = candidate {
        if p.is_absolute() && p.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
            return p.to_string_lossy().to_string();
        }
    }
    String::new()
}

fn resolve_web_image(
    url: &str,
    cache: &mut HashMap<String, String>,
    lookup: impl FnOnce(&str) -> Option<String>,
) -> String {
    let valid = |path: &String| Path::new(path).is_absolute() && Path::new(path).is_file();
    if let Some(path) = cache.get(url).filter(|p| valid(p)) {
        return path.clone();
    }
    // Windows can finish downloading an image during the same notification refresh.
    let Some(path) = lookup(url).filter(valid) else {
        return String::new();
    };
    cache.insert(url.to_owned(), path.clone());
    path
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn get_package_install_dir(aumid: &str) -> Option<PathBuf> {
    if aumid.is_empty() {
        return None;
    }
    let info = AppInfo::GetFromAppUserModelId(&HSTRING::from(aumid)).ok()?;
    let path_str = info.Package().ok()?.InstalledPath().ok()?.to_string_lossy();
    if path_str.is_empty() {
        None
    } else {
        Some(PathBuf::from(path_str))
    }
}

fn lookup_wpnidm_cached_image(url: &str) -> Option<String> {
    let subkey = to_wide(r"Software\Microsoft\Windows\CurrentVersion\PushNotifications\wpnidm");
    let mut hroot = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hroot,
        )
        .is_err()
        {
            return None;
        }
        let mut idx = 0u32;
        let mut found = None;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let status = RegEnumKeyExW(
                hroot,
                idx,
                windows::core::PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                windows::core::PWSTR::null(),
                None,
                None,
            );
            if status.is_err() {
                break;
            }
            idx += 1;
            let mut hentry = HKEY::default();
            if RegOpenKeyExW(hroot, PCWSTR(name_buf.as_ptr()), 0, KEY_READ, &mut hentry).is_ok() {
                if let Some(u) = reg_read_sz(hentry, "Url") {
                    let clean_u = u.strip_prefix("wpnidm:").unwrap_or(&u);
                    if clean_u == url {
                        found = reg_read_sz(hentry, "LocalPath").filter(|path| {
                            let p = std::path::Path::new(path);
                            p.is_absolute()
                                && p.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
                        });
                    }
                }
                let _ = RegCloseKey(hentry);
            }
            if found.is_some() {
                break;
            }
        }
        let _ = RegCloseKey(hroot);
        found
    }
}

fn reg_read_sz(hkey: HKEY, val_name: &str) -> Option<String> {
    let vname = to_wide(val_name);
    let mut vtype = windows::Win32::System::Registry::REG_VALUE_TYPE::default();
    let mut size = 0u32;
    unsafe {
        if RegQueryValueExW(
            hkey,
            PCWSTR(vname.as_ptr()),
            None,
            Some(&mut vtype),
            None,
            Some(&mut size),
        )
        .is_err()
            || vtype != REG_SZ
            || size < 2
        {
            return None;
        }
        let mut buf = vec![0u16; (size as usize + 1) / 2];
        if RegQueryValueExW(
            hkey,
            PCWSTR(vname.as_ptr()),
            None,
            Some(&mut vtype),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
        .is_err()
        {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

fn normalize_app_identity(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_vscode_identity(app_name: &str, aumid: &str, exe_name: &str) -> bool {
    let app = normalize_app_identity(app_name);
    let id = normalize_app_identity(aumid);
    let exe = exe_name.to_ascii_lowercase();
    (app.contains("visualstudiocode") || id.contains("visualstudiocode"))
        && matches!(exe.as_str(), "code" | "code - insiders" | "code-insiders")
}

fn activate_existing_app_window(app_name: &str, aumid: &str) -> bool {
    struct Context {
        app_name: String,
        aumid: String,
        foreground: HWND,
        first: HWND,
        foreground_match: HWND,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Context);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut title = [0u16; 256];
        if GetWindowTextW(hwnd, &mut title) == 0 {
            return BOOL(1);
        }
        let mut pid = 0u32;
        if GetWindowThreadProcessId(hwnd, Some(&mut pid)) == 0 || pid == 0 {
            return BOOL(1);
        }
        let Some((exe_name, _, _)) = crate::running_apps::process_identity_for_pid(pid) else {
            return BOOL(1);
        };
        if !is_vscode_identity(&ctx.app_name, &ctx.aumid, &exe_name) {
            return BOOL(1);
        }
        if ctx.first.0.is_null() {
            ctx.first = hwnd;
        }
        if hwnd == ctx.foreground {
            ctx.foreground_match = hwnd;
            return BOOL(0);
        }
        BOOL(1)
    }

    let mut ctx = Context {
        app_name: app_name.to_string(),
        aumid: aumid.to_string(),
        foreground: unsafe { GetForegroundWindow() },
        first: HWND::default(),
        foreground_match: HWND::default(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_proc),
            LPARAM(&mut ctx as *mut Context as *mut c_void as isize),
        );
    }
    let target = if ctx.foreground_match.0.is_null() {
        ctx.first
    } else {
        ctx.foreground_match
    };
    if target.0.is_null() {
        return false;
    }
    crate::running_apps::activate_window(target.0 as usize as u64);
    true
}

fn activate_toast_with_inputs(
    aumid: &str,
    launch: &str,
    activation_type: &str,
    user_inputs: &[(&str, &str)],
    app_name: &str,
    prefer_existing_window: bool,
) -> bool {
    if prefer_existing_window && activate_existing_app_window(app_name, aumid) {
        return true;
    }

    if activation_type != "background" {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
    }

    if activation_type == "protocol"
        && !launch.is_empty()
        && !launch.to_ascii_lowercase().starts_with("file:")
    {
        return crate::launcher::shell_execute_in_explorer(launch, None, None, "open").is_ok();
    }

    // Out-of-process COM INotificationActivationCallback (used by Discord, Telegram, Snipping Tool, Electron, UWP!)
    if let Some(clsid) = find_toast_activator_clsid(aumid) {
        if invoke_com_toast_activator(clsid, aumid, launch, user_inputs) {
            return true;
        }
    }
    false
}

fn find_toast_activator_clsid(aumid: &str) -> Option<GUID> {
    if aumid.is_empty() {
        return None;
    }
    // 1. Check HKCR\AppUserModelId\<aumid>\CustomActivator (covers Discord, Telegram, Win32 apps)
    let subkey = to_wide(&format!("AppUserModelId\\{aumid}"));
    unsafe {
        let mut hk = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hk,
        )
        .is_ok()
        {
            let val = reg_read_sz(hk, "CustomActivator");
            let _ = RegCloseKey(hk);
            if let Some(guid_str) = val {
                if let Some(g) = parse_guid_string(&guid_str) {
                    return Some(g);
                }
            }
        }
    }

    // 2. Check packaged AppxManifest.xml ToastActivatorCLSID (Snipping Tool, WhatsApp, Store apps!)
    if let Some(folder) = get_package_install_dir(aumid) {
        let manifest_path = folder.join("AppxManifest.xml");
        if let Ok(xml) = std::fs::read_to_string(manifest_path) {
            if let Some(clsid_str) = extract_xml_attr(&xml, "ToastActivatorCLSID") {
                let braced = if clsid_str.starts_with('{') {
                    clsid_str
                } else {
                    format!("{{{clsid_str}}}")
                };
                if let Some(g) = parse_guid_string(&braced) {
                    return Some(g);
                }
            }
        }
    }
    None
}

fn parse_guid_string(s: &str) -> Option<GUID> {
    let trimmed = s.trim();
    let braced = if trimmed.starts_with('{') {
        trimmed.to_string()
    } else {
        format!("{{{trimmed}}}")
    };
    let w = to_wide(&braced);
    unsafe { CLSIDFromString(PCWSTR(w.as_ptr())).ok() }
}

fn invoke_com_toast_activator(
    clsid: GUID,
    aumid: &str,
    launch: &str,
    user_inputs: &[(&str, &str)],
) -> bool {
    unsafe {
        let Ok(unk) = CoCreateInstance::<_, IUnknown>(&clsid, None, CLSCTX_LOCAL_SERVER) else {
            return false;
        };
        let mut raw_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let qi_hr = (Interface::vtable(&unk).QueryInterface)(
            Interface::as_raw(&unk),
            &IID_INOTIFICATION_ACTIVATION_CALLBACK,
            &mut raw_ptr,
        );
        if qi_hr.is_err() || raw_ptr.is_null() {
            return false;
        }
        let cb = raw_ptr as *mut NotificationActivationCallbackRaw;
        let aumid_w = to_wide(aumid);
        let launch_w = to_wide(launch);
        let wide_pairs: Vec<(Vec<u16>, Vec<u16>)> = user_inputs
            .iter()
            .map(|(k, v)| (to_wide(k), to_wide(v)))
            .collect();
        let native_inputs: Vec<NotificationUserInputData> = wide_pairs
            .iter()
            .map(|(kw, vw)| NotificationUserInputData {
                key: PCWSTR(kw.as_ptr()),
                value: PCWSTR(vw.as_ptr()),
            })
            .collect();
        let data_ptr = if native_inputs.is_empty() {
            std::ptr::null()
        } else {
            native_inputs.as_ptr() as *const std::ffi::c_void
        };
        let hr = ((*(*cb).vtbl).activate)(
            raw_ptr,
            PCWSTR(aumid_w.as_ptr()),
            PCWSTR(launch_w.as_ptr()),
            data_ptr,
            native_inputs.len() as u32,
        );
        ((*(*cb).vtbl).release)(raw_ptr);
        hr.is_ok()
    }
}

fn show_app_fallback(aumid: &str) -> bool {
    if aumid.is_empty() {
        return false;
    }
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    let args = format!("shell:AppsFolder\\{aumid}");
    crate::launcher::shell_execute_in_explorer("explorer.exe", Some(&args), None, "open").is_ok()
}

fn format_winrt_time_hm(universal_100ns: i64) -> String {
    if universal_100ns <= WINRT_EPOCH_OFFSET_SECS * 10_000_000 {
        return Local::now().format("%H:%M").to_string();
    }
    let unix_secs = (universal_100ns / 10_000_000) - WINRT_EPOCH_OFFSET_SECS;
    if let Some(utc) = Utc.timestamp_opt(unix_secs, 0).single() {
        let local: DateTime<Local> = utc.with_timezone(&Local);
        return local.format("%H:%M").to_string();
    }
    Local::now().format("%H:%M").to_string()
}

fn friendly_aumid_name(aumid: &str) -> String {
    let lower = aumid.to_ascii_lowercase();
    if lower.contains("discord") {
        return "Discord".into();
    }

    if lower.contains("telegram") {
        return "Telegram".into();
    }
    if lower.contains("whatsapp") {
        return "WhatsApp".into();
    }
    if lower.contains("screensketch") || lower.contains("snipping") {
        return "Snipping Tool".into();
    }
    let base = aumid
        .split('!')
        .next()
        .unwrap_or(aumid)
        .rsplit('.')
        .next()
        .unwrap_or(aumid);
    let clean = base.split('_').next().unwrap_or(base).trim();
    if clean.is_empty() {
        "Windows".into()
    } else {
        clean.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::is_vscode_identity;

    #[test]
    fn web_images_retry_misses_and_reuse_only_existing_absolute_files() {
        let url = "https://example.invalid/icon";
        let exe = std::env::current_exe().unwrap();
        let mut cache = std::collections::HashMap::new();
        for result in [
            None,
            Some("relative.png".into()),
            Some(exe.join("missing").display().to_string()),
        ] {
            assert!(super::resolve_web_image(url, &mut cache, |_| result).is_empty());
            assert!(cache.is_empty());
        }
        let path = exe.display().to_string();
        assert_eq!(
            super::resolve_web_image(url, &mut cache, |_| Some(path.clone())),
            path
        );
        assert_eq!(
            super::resolve_toast_image(&format!(" {url} "), "", "", &mut cache),
            path
        );
    }

    #[test]
    fn vscode_notification_matches_only_vscode_processes() {
        assert!(is_vscode_identity(
            "Visual Studio Code",
            "Microsoft.VisualStudioCode",
            "Code"
        ));
        assert!(is_vscode_identity(
            "Visual Studio Code - Insiders",
            "",
            "Code - Insiders"
        ));
        assert!(!is_vscode_identity("Visual Studio Code", "", "CodeHelper"));
        assert!(!is_vscode_identity("Other App", "", "Code"));
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

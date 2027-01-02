//! Dynamic Win32 Global Hotkeys Manager + Optional Mode-2 Win-Key Takeover.
//!
//! Design:
//! - Uses official `RegisterHotKey` for standard shell shortcuts (Launcher, Controls, Notifications, Launchpad, Home).
//! - Live-configurable via Shell Settings -> Hotkeys with automatic conflict detection & fallback reporting.
//! - Optional `win_key_takeover_in_replacement` (ONLY when enabled AND Mode 2 SoftReplacement is active):
//!   installs a lightweight `WH_KEYBOARD_LL` hook strictly for Win+A / Win+N / Win+S / bare Win,
//!   automatically bypassed during fullscreen games when `disable_in_games` is enabled!

use celestia_protocol::config::HotkeysConfig;
use celestia_protocol::ipc::HotkeyStatusItem;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use tracing::{info, warn};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    LPARAM, LRESULT, WPARAM,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId, OpenProcessToken};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, SendInput, UnregisterHotKey, HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_RCONTROL, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, ASFW_ANY, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED,
    LLKHF_INJECTED, MSG, PM_NOREMOVE, SW_HIDE, WH_KEYBOARD_LL, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP,
    WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

const KEYHOOK_ACTION_PIPE: &str = r"\\.\pipe\CelestiaX1KeyHook";
const KEYHOOK_CONFIG_PIPE: &str = r"\\.\pipe\CelestiaX1KeyHookCfg";
const KEYHOOK_READY_ACTION: &str = "__keyhook_ready__";

struct HookRuntime {
    tx: Mutex<Option<Sender<String>>>,
    win_key_action: Mutex<String>,
    move_hotkeys: Mutex<Vec<(u32, u32, String)>>,
    fallback_key_down: AtomicU32,
    win_gesture: Mutex<WinGesture>,
    takeover_keys_down: AtomicU32,
    fallback_modifiers: AtomicU32,
    fallback_win_combo: AtomicBool,
    win_takeover_enabled: AtomicBool,
    disable_in_games: AtomicBool,
    fullscreen_game_active: AtomicBool,
}

impl HookRuntime {
    fn reset_keys(&self) {
        *self.win_gesture.lock().unwrap() = WinGesture::default();
        self.takeover_keys_down.store(0, Ordering::Relaxed);
        self.fallback_key_down.store(0, Ordering::Relaxed);
        self.fallback_modifiers.store(0, Ordering::Relaxed);
        self.fallback_win_combo.store(false, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct WinGesture {
    held: u8,
    tap: bool,
}

impl WinGesture {
    fn update(&mut self, win: u8, down: bool, eligible: bool) -> bool {
        if down {
            if win != 0 && self.held == 0 {
                self.tap = eligible;
            } else if win == 0 || self.held & win == 0 || !eligible {
                self.tap = false;
            }
            self.held |= win;
            return false;
        }
        if win == 0 || self.held & win == 0 {
            return false;
        }
        self.held &= !win;
        self.held == 0 && std::mem::take(&mut self.tap) && eligible
    }
}

static HOOK_RT: OnceLock<HookRuntime> = OnceLock::new();

fn hook_rt() -> &'static HookRuntime {
    HOOK_RT.get_or_init(|| HookRuntime {
        tx: Mutex::new(None),
        win_key_action: Mutex::new("home".into()),
        move_hotkeys: Mutex::new(Vec::new()),
        fallback_key_down: AtomicU32::new(0),
        win_gesture: Mutex::default(),
        takeover_keys_down: AtomicU32::new(0),
        fallback_modifiers: AtomicU32::new(0),
        fallback_win_combo: AtomicBool::new(false),
        win_takeover_enabled: AtomicBool::new(false),
        disable_in_games: AtomicBool::new(true),
        fullscreen_game_active: AtomicBool::new(false),
    })
}

static HELPER_ACTION_SERVER_STARTED: AtomicBool = AtomicBool::new(false);
static HELPER_CONFIG_SERVER_STARTED: AtomicBool = AtomicBool::new(false);
static HELPER_CONNECTED: AtomicBool = AtomicBool::new(false);
static HELPER_SPAWNED: AtomicBool = AtomicBool::new(false);
static HELPER_IS_HELPER: AtomicBool = AtomicBool::new(false);
static HELPER_CONFIG_TX: OnceLock<Mutex<Option<Sender<String>>>> = OnceLock::new();

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn is_process_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut core::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

fn helper_config_line() -> String {
    let rt = hook_rt();
    let action = rt.win_key_action.lock().unwrap().clone();
    let move_hotkeys = rt.move_hotkeys.lock().unwrap().clone();
    let mut line = serde_json::json!({
        "action": action,
        "enabled": rt.win_takeover_enabled.load(Ordering::Relaxed),
        "disable_in_games": rt.disable_in_games.load(Ordering::Relaxed),
        "fullscreen": rt.fullscreen_game_active.load(Ordering::Relaxed),
        "move_hotkeys": move_hotkeys,
    })
    .to_string();
    line.push('\n');
    line
}

fn send_helper_config() {
    let line = helper_config_line();
    let slot = HELPER_CONFIG_TX.get_or_init(|| Mutex::new(None));
    if let Some(tx) = slot.lock().unwrap().as_ref() {
        let _ = tx.send(line);
    }
}

fn write_helper_config(handle: HANDLE, line: &str) -> bool {
    let mut written = 0u32;
    unsafe {
        WriteFile(handle, Some(line.as_bytes()), Some(&mut written), None).is_ok()
            && written as usize == line.len()
    }
}

fn ensure_helper_servers(on_trigger: Sender<String>) {
    if !HELPER_ACTION_SERVER_STARTED.swap(true, Ordering::SeqCst) {
        thread::spawn(move || {
            let name = to_wide(KEYHOOK_ACTION_PIPE);
            loop {
                let handle = unsafe {
                    CreateNamedPipeW(
                        PCWSTR(name.as_ptr()),
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE
                            | PIPE_READMODE_BYTE
                            | PIPE_WAIT
                            | PIPE_REJECT_REMOTE_CLIENTS,
                        1,
                        4096,
                        4096,
                        0,
                        None,
                    )
                };
                if handle == INVALID_HANDLE_VALUE {
                    thread::sleep(Duration::from_millis(250));
                    continue;
                }
                let connected = unsafe {
                    match ConnectNamedPipe(handle, None) {
                        Ok(()) => true,
                        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => true,
                        Err(_) => false,
                    }
                };
                if !connected {
                    unsafe {
                        let _ = CloseHandle(handle);
                    }
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                HELPER_CONNECTED.store(false, Ordering::SeqCst);
                send_helper_config();
                let mut acc = Vec::new();
                let mut chunk = [0u8; 512];
                loop {
                    let mut nread = 0u32;
                    let ok =
                        unsafe { ReadFile(handle, Some(&mut chunk[..]), Some(&mut nread), None) };
                    if ok.is_err() || nread == 0 {
                        break;
                    }
                    acc.extend_from_slice(&chunk[..nread as usize]);
                    while let Some(pos) = acc.iter().position(|&b| b == b'\n') {
                        let line_bytes: Vec<u8> = acc.drain(..=pos).collect();
                        let action = String::from_utf8_lossy(&line_bytes).trim().to_string();
                        if !action.is_empty() {
                            if is_keyhook_ready_action(&action) {
                                HELPER_CONNECTED.store(true, Ordering::SeqCst);
                                info!("Elevated keyboard hook helper is configured and ready");
                                continue;
                            }
                            let _ = on_trigger.send(action);
                        }
                    }
                }
                HELPER_CONNECTED.store(false, Ordering::SeqCst);
                HELPER_SPAWNED.store(false, Ordering::SeqCst);
                unsafe {
                    let _ = DisconnectNamedPipe(handle);
                    let _ = CloseHandle(handle);
                }
            }
        });
    }

    if !HELPER_CONFIG_SERVER_STARTED.swap(true, Ordering::SeqCst) {
        let (cfg_tx, cfg_rx) = mpsc::channel::<String>();
        let slot = HELPER_CONFIG_TX.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap() = Some(cfg_tx);
        thread::spawn(move || {
            let name = to_wide(KEYHOOK_CONFIG_PIPE);
            loop {
                let handle = unsafe {
                    CreateNamedPipeW(
                        PCWSTR(name.as_ptr()),
                        PIPE_ACCESS_OUTBOUND,
                        PIPE_TYPE_BYTE
                            | PIPE_READMODE_BYTE
                            | PIPE_WAIT
                            | PIPE_REJECT_REMOTE_CLIENTS,
                        1,
                        4096,
                        4096,
                        0,
                        None,
                    )
                };
                if handle == INVALID_HANDLE_VALUE {
                    thread::sleep(Duration::from_millis(250));
                    continue;
                }
                let connected = unsafe {
                    match ConnectNamedPipe(handle, None) {
                        Ok(()) => true,
                        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => true,
                        Err(_) => false,
                    }
                };
                if !connected {
                    unsafe {
                        let _ = CloseHandle(handle);
                    }
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                let mut latest = helper_config_line();
                while let Ok(line) = cfg_rx.try_recv() {
                    latest = line;
                }
                let mut alive = write_helper_config(handle, &latest);
                while alive {
                    match cfg_rx.recv_timeout(Duration::from_millis(500)) {
                        Ok(line) => {
                            latest = line;
                            while let Ok(newer) = cfg_rx.try_recv() {
                                latest = newer;
                            }
                            alive = write_helper_config(handle, &latest);
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            alive = false;
                        }
                    }
                }
                unsafe {
                    let _ = DisconnectNamedPipe(handle);
                    let _ = CloseHandle(handle);
                }
            }
        });
    }
}

pub(crate) fn request_usage_helper() {
    // The takeover startup already requests the same task. Usage never invokes runas.
    if !HELPER_SPAWNED.load(Ordering::SeqCst) && !HELPER_CONNECTED.load(Ordering::SeqCst) {
        thread::spawn(|| {
            if !start_scheduled_keyhook() {
                warn!("Scheduled usage helper unavailable");
            }
        });
    }
}

fn start_scheduled_keyhook() -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let status = std::process::Command::new("schtasks.exe")
        .args(["/run", "/tn", celestia_protocol::KEYHOOK_TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    matches!(status, Ok(s) if s.success())
}

fn spawn_keyhook_helper() {
    if HELPER_SPAWNED.swap(true, Ordering::SeqCst) || HELPER_CONNECTED.load(Ordering::Relaxed) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        HELPER_SPAWNED.store(false, Ordering::SeqCst);
        return;
    };
    thread::spawn(move || {
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        // A helper may still be reconnecting after Restart Shell.
        for _ in 0..5 {
            if HELPER_CONNECTED.load(Ordering::SeqCst) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        if !HELPER_CONNECTED.load(Ordering::SeqCst) {
            if start_scheduled_keyhook() {
                for _ in 0..30 {
                    if HELPER_CONNECTED.load(Ordering::SeqCst) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(150));
                }
            }
        }
        if !HELPER_CONNECTED.load(Ordering::SeqCst) && crate::traffic_etw::installed_helper() {
            // A disabled or broken task should leave local shortcuts active without another UAC.
            HELPER_SPAWNED.store(false, Ordering::SeqCst);
            warn!("Registered helper unavailable, keeping local shortcuts");
        } else if !HELPER_CONNECTED.load(Ordering::SeqCst) {
            let file = to_wide(&exe.to_string_lossy());
            let params = to_wide("--keyhook");
            let mut info = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
                lpVerb: w!("runas"),
                lpFile: PCWSTR(file.as_ptr()),
                lpParameters: PCWSTR(params.as_ptr()),
                nShow: SW_HIDE.0,
                ..Default::default()
            };
            let result = unsafe { ShellExecuteExW(&mut info) };
            if let Err(e) = result {
                warn!("Elevated Win-key helper launch failed or was cancelled: {e}");
                HELPER_SPAWNED.store(false, Ordering::SeqCst);
            } else {
                thread::sleep(Duration::from_secs(5));
                if !HELPER_CONNECTED.load(Ordering::SeqCst) {
                    HELPER_SPAWNED.store(false, Ordering::SeqCst);
                }
            }
        }
        if com.is_ok() {
            unsafe { CoUninitialize() };
        }
    });
}

fn connect_keyhook_pipes() -> Option<(HANDLE, HANDLE)> {
    let action_name = to_wide(KEYHOOK_ACTION_PIPE);
    let config_name = to_wide(KEYHOOK_CONFIG_PIPE);
    let mut action_pipe: Option<HANDLE> = None;
    let mut config_pipe: Option<HANDLE> = None;
    for _ in 0..60 {
        if action_pipe.is_none() {
            if let Ok(h) = unsafe {
                CreateFileW(
                    PCWSTR(action_name.as_ptr()),
                    GENERIC_WRITE.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    HANDLE::default(),
                )
            } {
                action_pipe = Some(h);
            }
        }
        if config_pipe.is_none() {
            if let Ok(h) = unsafe {
                CreateFileW(
                    PCWSTR(config_name.as_ptr()),
                    GENERIC_READ.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    FILE_ATTRIBUTE_NORMAL,
                    HANDLE::default(),
                )
            } {
                config_pipe = Some(h);
            }
        }
        if action_pipe.is_some() && config_pipe.is_some() {
            break;
        }
        // Usage-only sessions have no keyboard server until takeover is enabled.
        thread::sleep(Duration::from_millis(500));
    }
    let (Some(action_pipe), Some(config_pipe)) = (action_pipe, config_pipe) else {
        unsafe {
            if let Some(h) = action_pipe {
                let _ = CloseHandle(h);
            }
            if let Some(h) = config_pipe {
                let _ = CloseHandle(h);
            }
        }
        return None;
    };
    Some((action_pipe, config_pipe))
}

fn run_elevated_keyhook_session(action_pipe: HANDLE, config_pipe: HANDLE) {
    let rt = hook_rt();
    rt.win_takeover_enabled.store(false, Ordering::SeqCst);
    rt.disable_in_games.store(true, Ordering::SeqCst);
    rt.fullscreen_game_active.store(false, Ordering::SeqCst);
    rt.move_hotkeys.lock().unwrap().clear();
    let (act_tx, act_rx) = mpsc::channel::<String>();
    *rt.tx.lock().unwrap() = Some(act_tx);

    let action_raw = action_pipe.0 as usize;
    thread::spawn(move || {
        while let Ok(action) = act_rx.recv() {
            let mut line = action;
            line.push('\n');
            let mut written = 0u32;
            let _ = unsafe {
                WriteFile(
                    HANDLE(action_raw as *mut _),
                    Some(line.as_bytes()),
                    Some(&mut written),
                    None,
                )
            };
        }
        unsafe {
            let _ = CloseHandle(HANDLE(action_raw as *mut _));
        }
    });

    let mut helper_ready = false;
    let mut acc = Vec::new();
    let mut chunk = [0u8; 512];
    'session: loop {
        let mut nread = 0u32;
        let ok = unsafe { ReadFile(config_pipe, Some(&mut chunk[..]), Some(&mut nread), None) };
        if ok.is_err() || nread == 0 {
            break;
        }
        acc.extend_from_slice(&chunk[..nread as usize]);
        while let Some(pos) = acc.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = acc.drain(..=pos).collect();
            let raw = String::from_utf8_lossy(&line_bytes);
            let Ok(v) = serde_json::from_str::<serde_json::Value>(raw.trim()) else {
                continue;
            };
            if v.get("quit").and_then(|x| x.as_bool()).unwrap_or(false) {
                break 'session;
            }
            if let Some(act) = v.get("action").and_then(|x| x.as_str()) {
                *rt.win_key_action.lock().unwrap() = act.to_string();
            }
            if let Some(b) = v.get("enabled").and_then(|x| x.as_bool()) {
                rt.win_takeover_enabled.store(b, Ordering::SeqCst);
            }
            if let Some(b) = v.get("disable_in_games").and_then(|x| x.as_bool()) {
                rt.disable_in_games.store(b, Ordering::SeqCst);
            }
            if let Some(b) = v.get("fullscreen").and_then(|x| x.as_bool()) {
                rt.fullscreen_game_active.store(b, Ordering::SeqCst);
            }
            if let Some(shortcuts) = v.get("move_hotkeys").and_then(|x| x.as_array()) {
                *rt.move_hotkeys.lock().unwrap() = shortcuts
                    .iter()
                    .filter_map(|shortcut| {
                        let shortcut = shortcut.as_array()?;
                        let modifiers = u32::try_from(shortcut.first()?.as_u64()?).ok()?;
                        let vk = u32::try_from(shortcut.get(1)?.as_u64()?).ok()?;
                        let action = shortcut.get(2)?.as_str()?;
                        move_window_target_index(action)?;
                        Some((modifiers, vk, action.to_owned()))
                    })
                    .collect();
            }
            if !helper_ready {
                if let Some(tx) = rt.tx.lock().unwrap().as_ref() {
                    let _ = tx.send(KEYHOOK_READY_ACTION.to_owned());
                    helper_ready = true;
                }
            }
        }
    }
    rt.win_takeover_enabled.store(false, Ordering::SeqCst);
    rt.move_hotkeys.lock().unwrap().clear();
    *rt.tx.lock().unwrap() = None;
}

pub fn run_elevated_keyhook() {
    HELPER_IS_HELPER.store(true, Ordering::SeqCst);
    loop {
        // The scheduled helper can outlive Core. Leave the input chain alone while disconnected.
        let Some((action_pipe, config_pipe)) = connect_keyhook_pipes() else {
            continue;
        };
        hook_rt().reset_keys();
        let (ready_tx, ready_rx) = mpsc::channel::<Option<u32>>();
        let hook_thread = thread::spawn(move || unsafe {
            let hook =
                match SetWindowsHookExW(WH_KEYBOARD_LL, Some(win_takeover_hook_proc), None, 0) {
                    Ok(hook) => hook,
                    Err(error) => {
                        warn!("Elevated keyboard hook installation failed: {error}");
                        let _ = ready_tx.send(None);
                        return;
                    }
                };
            let thread_id = GetCurrentThreadId();
            let mut message = MSG::default();
            let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
            let _ = ready_tx.send(Some(thread_id));
            while GetMessageW(&mut message, None, 0, 0).as_bool() {}
            let _ = UnhookWindowsHookEx(hook);
        });

        let retry = match ready_rx.recv() {
            Ok(Some(thread_id)) => {
                // Only acknowledge readiness after installing the hook and applying config.
                run_elevated_keyhook_session(action_pipe, config_pipe);
                unsafe {
                    let _ = PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
                }
                Duration::from_millis(400)
            }
            Ok(None) | Err(_) => unsafe {
                let _ = CloseHandle(action_pipe);
                Duration::from_secs(5)
            },
        };
        unsafe {
            let _ = CloseHandle(config_pipe);
        }
        let _ = hook_thread.join();
        thread::sleep(retry);
    }
}

/// Injects an unassigned mask key (`0xE8`, the exact technique Microsoft PowerToys uses)
/// right before letting `VK_LWIN` / `VK_RWIN` `WM_KEYUP` pass through to Windows.
/// Result: Windows Start Menu is cleanly suppressed AND the `Win` key is NEVER stuck held down!
unsafe fn inject_win_mask_key() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0xE8),
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0xE8),
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
}

pub struct HotkeyGuard {
    thread_id: Option<u32>,
    move_hook_active: bool,
    settings: Option<(HotkeysConfig, bool)>,
    statuses: Arc<Mutex<Vec<HotkeyStatusItem>>>,
    on_trigger: Sender<String>,
}

impl HotkeyGuard {
    pub fn start(
        cfg: HotkeysConfig,
        is_replacement_mode: bool,
        on_trigger: Sender<String>,
    ) -> Self {
        let statuses = Arc::new(Mutex::new(Vec::new()));
        let mut guard = Self {
            thread_id: None,
            move_hook_active: false,
            settings: None,
            statuses,
            on_trigger,
        };
        guard.reload(cfg, is_replacement_mode);
        guard
    }

    pub fn set_fullscreen_game(&self, active: bool) {
        if hook_rt()
            .fullscreen_game_active
            .swap(active, Ordering::Relaxed)
            != active
        {
            send_helper_config();
        }
    }

    pub fn statuses(&self) -> Vec<HotkeyStatusItem> {
        self.statuses.lock().unwrap().clone()
    }

    fn can_reuse_move_hook(&self, cfg: &HotkeysConfig) -> bool {
        self.move_hook_active
            && self
                .settings
                .as_ref()
                .is_some_and(|(applied, _)| applied == cfg)
    }

    fn takeover_status() -> HotkeyStatusItem {
        HotkeyStatusItem {
            action: "win_takeover".into(),
            shortcut: "Win / Win+A / Win+B / Win+N / Win+S".into(),
            active: true,
            note: "Active (Mode 2)".into(),
        }
    }

    fn update_settings(&mut self, cfg: &HotkeysConfig, enable_win_hook: bool) -> Option<bool> {
        if self
            .settings
            .as_ref()
            .is_some_and(|(applied, enabled)| applied == cfg && *enabled == enable_win_hook)
        {
            return None;
        }
        let already_enabled = self
            .settings
            .replace((cfg.clone(), enable_win_hook))
            .is_some_and(|(_, enabled)| enabled);
        Some(enable_win_hook && !already_enabled)
    }

    pub fn reload(&mut self, cfg: HotkeysConfig, is_replacement_mode: bool) {
        let enable_win_hook =
            cfg.enabled && cfg.win_key_takeover_in_replacement && is_replacement_mode;
        let reuse = self.can_reuse_move_hook(&cfg);
        let Some(request_helper) = self.update_settings(&cfg, enable_win_hook) else {
            return;
        };

        if !reuse {
            self.move_hook_active = false;
            if let Some(tid) = self.thread_id.take() {
                unsafe {
                    let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                }
                std::thread::sleep(std::time::Duration::from_millis(35));
            }
        }

        let rt = hook_rt();
        *rt.tx.lock().unwrap() = Some(self.on_trigger.clone());
        let target_action = match cfg.win_key_action.trim().to_ascii_lowercase().as_str() {
            "launchpad" => "launchpad_takeover",
            "launcher" => "launcher_takeover",
            _ => "home",
        };
        *rt.win_key_action.lock().unwrap() = target_action.to_string();
        rt.win_takeover_enabled
            .store(enable_win_hook, Ordering::SeqCst);
        rt.disable_in_games
            .store(cfg.disable_in_games, Ordering::SeqCst);
        rt.reset_keys();
        if !reuse {
            rt.move_hotkeys.lock().unwrap().clear();
        }

        // Only enabling takeover may ask for consent. A declined helper leaves the local hook active.
        if request_helper && !is_process_elevated() {
            ensure_helper_servers(self.on_trigger.clone());
            spawn_keyhook_helper();
        }
        send_helper_config();

        if reuse {
            let mut statuses = self.statuses.lock().unwrap();
            statuses.retain(|item| item.action != "win_takeover");
            if enable_win_hook {
                statuses.push(Self::takeover_status());
            }
            return;
        }

        if !cfg.enabled {
            *self.statuses.lock().unwrap() = vec![HotkeyStatusItem {
                action: "all".into(),
                shortcut: "Disabled".into(),
                active: false,
                note: "Global hotkeys disabled in Settings".into(),
            }];
            return;
        }

        let (tid_tx, tid_rx) = std::sync::mpsc::channel();
        let on_trigger = self.on_trigger.clone();
        let statuses_arc = Arc::clone(&self.statuses);

        std::thread::spawn(move || unsafe {
            let tid = GetCurrentThreadId();

            let specs = [
                ("launcher", 101, cfg.launcher.clone()),
                ("controls", 102, cfg.control_center.clone()),
                ("notifs", 103, cfg.notifications.clone()),
                ("tray", 106, cfg.tray.clone()),
                ("launchpad", 104, cfg.launchpad.clone()),
                ("home", 105, cfg.home_drawer.clone()),
                ("move_window_to_1", 110, cfg.move_window_to_1.clone()),
                ("move_window_to_2", 111, cfg.move_window_to_2.clone()),
                ("move_window_to_3", 112, cfg.move_window_to_3.clone()),
                ("move_window_to_4", 113, cfg.move_window_to_4.clone()),
                ("move_window_to_5", 114, cfg.move_window_to_5.clone()),
                ("move_window_to_6", 115, cfg.move_window_to_6.clone()),
                ("move_window_to_7", 116, cfg.move_window_to_7.clone()),
                ("move_window_to_8", 117, cfg.move_window_to_8.clone()),
                ("move_window_to_9", 118, cfg.move_window_to_9.clone()),
            ];

            let mut registered_ids = Vec::new();
            let mut results = Vec::new();
            let mut hook_move_hotkeys = Vec::new();

            for (action, id, shortcut_str) in specs {
                let trimmed = shortcut_str.trim();
                if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("none") {
                    results.push(HotkeyStatusItem {
                        action: action.into(),
                        shortcut: "None".into(),
                        active: false,
                        note: "Unassigned".into(),
                    });
                    continue;
                }
                let Some((mods, vk)) = parse_shortcut(trimmed) else {
                    results.push(HotkeyStatusItem {
                        action: action.into(),
                        shortcut: trimmed.into(),
                        active: false,
                        note: "Invalid shortcut format".into(),
                    });
                    continue;
                };
                if move_hotkey_uses_keyboard_hook(action, mods) {
                    hook_move_hotkeys.push((mods, vk, action.to_string()));
                    results.push(HotkeyStatusItem {
                        action: action.into(),
                        shortcut: trimmed.into(),
                        active: false,
                        note: "Keyboard hook pending".into(),
                    });
                    continue;
                }
                if RegisterHotKey(None, id, HOT_KEY_MODIFIERS(mods | MOD_NOREPEAT.0), vk).is_ok() {
                    info!("Global hotkey registered: {trimmed} -> {action}");
                    registered_ids.push((id, action.to_string()));
                    results.push(HotkeyStatusItem {
                        action: action.into(),
                        shortcut: trimmed.into(),
                        active: true,
                        note: "Active".into(),
                    });
                } else if action == "launcher"
                    && RegisterHotKey(
                        None,
                        id,
                        HOT_KEY_MODIFIERS(MOD_CONTROL.0 | MOD_SHIFT.0 | MOD_NOREPEAT.0),
                        VK_SPACE.0 as u32,
                    )
                    .is_ok()
                {
                    info!("Launcher fallback hotkey registered: Ctrl+Shift+Space");
                    registered_ids.push((id, action.to_string()));
                    results.push(HotkeyStatusItem {
                        action: action.into(),
                        shortcut: "Ctrl+Shift+Space".into(),
                        active: true,
                        note: format!("{trimmed} busy (fallback active)"),
                    });
                } else {
                    warn!("Global hotkey '{trimmed}' for '{action}' is occupied by Windows or another app");
                    results.push(HotkeyStatusItem {
                        action: action.into(),
                        shortcut: trimmed.into(),
                        active: false,
                        note: "Occupied / Reserved by Windows".into(),
                    });
                }
            }

            *hook_rt().move_hotkeys.lock().unwrap() = hook_move_hotkeys.clone();
            send_helper_config();
            // A low-level hook is needed for Win shortcuts reserved by Windows.
            let mut ll_hook: Option<HHOOK> = None;
            if enable_win_hook || !hook_move_hotkeys.is_empty() {
                match SetWindowsHookExW(WH_KEYBOARD_LL, Some(win_takeover_hook_proc), None, 0) {
                    Ok(h) => {
                        ll_hook = Some(h);
                        if enable_win_hook {
                            info!("Mode-2 Win-Key Takeover hook enabled (Win+A / Win+B / Win+N / Win+S / Win)");
                            results.push(Self::takeover_status());
                        }
                        for status in &mut results {
                            if hook_move_hotkeys
                                .iter()
                                .any(|(_, _, action)| action == &status.action)
                            {
                                status.active = true;
                                status.note = "Active (keyboard hook)".into();
                            }
                        }
                    }
                    Err(e) => {
                        warn!("Failed to install Win-Key Takeover hook: {e}");
                        for status in &mut results {
                            if hook_move_hotkeys
                                .iter()
                                .any(|(_, _, action)| action == &status.action)
                            {
                                status.note = "Unavailable (keyboard hook failed)".into();
                            }
                        }
                    }
                }
            }

            *statuses_arc.lock().unwrap() = results;
            let _ = tid_tx.send((tid, ll_hook.is_some() && !hook_move_hotkeys.is_empty()));

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_HOTKEY {
                    let hit_id = msg.wParam.0 as i32;
                    if let Some((_, act)) = registered_ids.iter().find(|(id, _)| *id == hit_id) {
                        let _ = AllowSetForegroundWindow(ASFW_ANY);
                        let _ = on_trigger.send(act.clone());
                    }
                }
            }

            if let Some(h) = ll_hook {
                let _ = UnhookWindowsHookEx(h);
            }
            for (id, _) in registered_ids {
                let _ = UnregisterHotKey(None, id);
            }
        });

        if let Ok((tid, active)) = tid_rx.recv_timeout(Duration::from_millis(500)) {
            self.thread_id = Some(tid);
            self.move_hook_active = active;
        }
    }
}

impl Drop for HotkeyGuard {
    fn drop(&mut self) {
        if let Some(tid) = self.thread_id.take() {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe extern "system" fn win_takeover_hook_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    if (kb.flags.0 & LLKHF_INJECTED.0) != 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let rt = hook_rt();
    let vk = kb.vkCode;
    let msg = wparam.0 as u32;
    let is_key_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_key_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    if !is_key_down && !is_key_up {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    let win = match vk {
        key if key == VK_LWIN.0 as u32 => 1,
        key if key == VK_RWIN.0 as u32 => 2,
        _ => 0,
    };
    update_hook_modifier_state(
        &rt.fallback_modifiers,
        normalize_hook_modifier(vk, kb.scanCode, kb.flags.0 & LLKHF_EXTENDED.0 != 0),
        is_key_down,
    );
    let modifiers = hook_modifier_mask(rt.fallback_modifiers.load(Ordering::Relaxed));
    let owns_hook =
        !HELPER_CONNECTED.load(Ordering::Relaxed) || HELPER_IS_HELPER.load(Ordering::Relaxed);
    let can_capture = owns_hook
        && !(rt.disable_in_games.load(Ordering::Relaxed)
            && rt.fullscreen_game_active.load(Ordering::Relaxed));
    let takeover = can_capture && rt.win_takeover_enabled.load(Ordering::Relaxed);
    let (tap, win_held) = {
        let mut gesture = rt.win_gesture.lock().unwrap();
        let tap = gesture.update(win, is_key_down, takeover && modifiers == 0);
        (tap, gesture.held != 0)
    };
    if win != 0 {
        if (is_key_up && !win_held && rt.fallback_win_combo.swap(false, Ordering::Relaxed)) || tap {
            inject_win_mask_key();
        }
        if tap {
            let action = rt.win_key_action.lock().unwrap().clone();
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            if let Some(tx) = rt.tx.lock().unwrap().as_ref() {
                let _ = tx.send(action);
            }
        }
        // Forward both Win events so the OS always releases the modifier.
        return CallNextHookEx(None, code, wparam, lparam);
    }
    if vk != 0 && rt.fallback_key_down.load(Ordering::Relaxed) == vk {
        if is_key_up {
            rt.fallback_key_down.store(0, Ordering::Relaxed);
        }
        return LRESULT(1);
    }
    if can_capture && win_held && is_key_down && rt.fallback_key_down.load(Ordering::Relaxed) == 0 {
        let modifiers = modifiers | MOD_WIN.0;
        let action = {
            let shortcuts = rt.move_hotkeys.lock().unwrap();
            move_hook_action(&shortcuts, modifiers, vk).map(str::to_owned)
        };
        if let Some(action) = action {
            info!(
                "Workspace move shortcut captured: action={action}, vk={vk:#x}, modifiers={modifiers:#x}, helper={}",
                HELPER_IS_HELPER.load(Ordering::Relaxed)
            );
            rt.fallback_key_down.store(vk, Ordering::Relaxed);
            rt.fallback_win_combo.store(true, Ordering::Relaxed);
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            if let Some(tx) = rt.tx.lock().unwrap().as_ref() {
                let _ = tx.send(action);
            }
            return LRESULT(1);
        }
    }
    let mapped = match vk {
        0x41 => Some((1, "controls")),
        0x42 => Some((2, "tray")),
        0x4E => Some((4, "notifs")),
        0x53 => Some((8, "launcher_takeover")),
        _ => None,
    };
    if let Some((bit, action)) = mapped {
        if is_key_up {
            if rt.takeover_keys_down.fetch_and(!bit, Ordering::Relaxed) & bit != 0 {
                return LRESULT(1);
            }
        } else if rt.takeover_keys_down.load(Ordering::Relaxed) & bit != 0 {
            return LRESULT(1);
        } else if takeover && win_held && modifiers == 0 {
            rt.takeover_keys_down.fetch_or(bit, Ordering::Relaxed);
            inject_win_mask_key();
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            if let Some(tx) = rt.tx.lock().unwrap().as_ref() {
                let _ = tx.send(action.to_owned());
            }
            return LRESULT(1);
        }
    }

    CallNextHookEx(None, code, wparam, lparam)
}

const HOOK_LCONTROL: u32 = 1 << 0;
const HOOK_RCONTROL: u32 = 1 << 1;
const HOOK_LSHIFT: u32 = 1 << 2;
const HOOK_RSHIFT: u32 = 1 << 3;
const HOOK_LMENU: u32 = 1 << 4;
const HOOK_RMENU: u32 = 1 << 5;

fn normalize_hook_modifier(vk: u32, scan_code: u32, extended: bool) -> u32 {
    match vk {
        key if key == VK_CONTROL.0 as u32 => {
            if extended {
                VK_RCONTROL.0 as u32
            } else {
                VK_LCONTROL.0 as u32
            }
        }
        key if key == VK_SHIFT.0 as u32 => {
            if scan_code == 0x36 {
                VK_RSHIFT.0 as u32
            } else {
                VK_LSHIFT.0 as u32
            }
        }
        key if key == VK_MENU.0 as u32 => {
            if extended {
                VK_RMENU.0 as u32
            } else {
                VK_LMENU.0 as u32
            }
        }
        _ => vk,
    }
}

fn update_hook_modifier_state(state: &AtomicU32, vk: u32, is_down: bool) {
    let bit = match vk {
        key if key == VK_LCONTROL.0 as u32 => HOOK_LCONTROL,
        key if key == VK_RCONTROL.0 as u32 => HOOK_RCONTROL,
        key if key == VK_LSHIFT.0 as u32 => HOOK_LSHIFT,
        key if key == VK_RSHIFT.0 as u32 => HOOK_RSHIFT,
        key if key == VK_LMENU.0 as u32 => HOOK_LMENU,
        key if key == VK_RMENU.0 as u32 => HOOK_RMENU,
        _ => 0,
    };
    if bit != 0 {
        if is_down {
            state.fetch_or(bit, Ordering::Relaxed);
        } else {
            state.fetch_and(!bit, Ordering::Relaxed);
        }
    }
}

fn hook_modifier_mask(state: u32) -> u32 {
    let mut modifiers = 0;
    if state & (HOOK_LCONTROL | HOOK_RCONTROL) != 0 {
        modifiers |= MOD_CONTROL.0;
    }
    if state & (HOOK_LSHIFT | HOOK_RSHIFT) != 0 {
        modifiers |= MOD_SHIFT.0;
    }
    if state & (HOOK_LMENU | HOOK_RMENU) != 0 {
        modifiers |= MOD_ALT.0;
    }
    modifiers
}

fn move_hook_action(hotkeys: &[(u32, u32, String)], modifiers: u32, vk: u32) -> Option<&str> {
    hotkeys
        .iter()
        .find(|(required_modifiers, key, _)| {
            *required_modifiers == modifiers
                && (*key == vk || (0x31..=0x39).contains(key) && vk == 0x60 + (*key - 0x30))
        })
        .map(|(_, _, action)| action.as_str())
}

fn move_hotkey_uses_keyboard_hook(action: &str, modifiers: u32) -> bool {
    action.starts_with("move_window_to_") && modifiers & MOD_WIN.0 != 0
}

fn is_keyhook_ready_action(action: &str) -> bool {
    action == KEYHOOK_READY_ACTION
}

fn parse_shortcut(spec: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut vk: Option<u32> = None;
    for part in spec.split('+') {
        let p = part.trim().to_ascii_lowercase();
        match p.as_str() {
            "alt" => mods |= MOD_ALT.0,
            "ctrl" | "control" => mods |= MOD_CONTROL.0,
            "shift" => mods |= MOD_SHIFT.0,
            "win" | "super" | "meta" => mods |= MOD_WIN.0,
            "space" => vk = Some(VK_SPACE.0 as u32),
            "left" => vk = Some(VK_LEFT.0 as u32),
            "right" => vk = Some(VK_RIGHT.0 as u32),
            "up" => vk = Some(VK_UP.0 as u32),
            "down" => vk = Some(VK_DOWN.0 as u32),
            "tab" => vk = Some(0x09),
            "enter" | "return" => vk = Some(0x0D),
            "esc" | "escape" => vk = Some(0x1B),
            s if s.len() == 1 => {
                let b = s.as_bytes()[0].to_ascii_uppercase();
                if b.is_ascii_alphanumeric() {
                    vk = Some(b as u32);
                }
            }
            s if s.starts_with('f') && s.len() <= 3 => {
                if let Ok(n) = s[1..].parse::<u32>() {
                    if (1..=12).contains(&n) {
                        vk = Some(0x6F + n);
                    }
                }
            }
            _ => {}
        }
    }
    if mods == 0 {
        return None;
    }
    vk.map(|k| (mods, k))
}

pub fn move_window_target_index(action: &str) -> Option<u32> {
    let index = action
        .strip_prefix("move_window_to_")?
        .parse::<u32>()
        .ok()?;
    (1..=9).contains(&index).then_some(index)
}

#[cfg(test)]
mod tests {
    use super::{
        hook_modifier_mask, is_keyhook_ready_action, move_hook_action,
        move_hotkey_uses_keyboard_hook, move_window_target_index, normalize_hook_modifier,
        parse_shortcut, update_hook_modifier_state, WinGesture,
    };
    use std::sync::atomic::AtomicU32;
    use std::sync::atomic::Ordering;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, VK_CONTROL, VK_LEFT, VK_MENU, VK_RCONTROL,
        VK_RIGHT, VK_RMENU, VK_SHIFT,
    };

    #[test]
    fn config_reload_only_requests_elevation_when_enabling_win_takeover() {
        let (on_trigger, _) = std::sync::mpsc::channel();
        let mut guard = super::HotkeyGuard {
            thread_id: None,
            move_hook_active: false,
            settings: None,
            statuses: Default::default(),
            on_trigger,
        };
        let mut cfg = super::HotkeysConfig::default();
        assert_eq!(guard.update_settings(&cfg, false), Some(false));
        assert!(!guard.can_reuse_move_hook(&cfg));
        guard.move_hook_active = true;
        assert!(guard.can_reuse_move_hook(&cfg));
        assert_eq!(guard.update_settings(&cfg, true), Some(true));
        assert_eq!(guard.update_settings(&cfg, true), None);
        cfg.launcher.push_str("+Alt");
        assert!(!guard.can_reuse_move_hook(&cfg));
        assert_eq!(guard.update_settings(&cfg, true), Some(false));
        assert_eq!(guard.update_settings(&cfg, false), Some(false));
        assert_eq!(guard.update_settings(&cfg, true), Some(true));
    }

    #[test]
    fn win_tap_cannot_leak_into_the_next_shortcut() {
        let mut win = WinGesture::default();
        assert!(!win.update(1, true, true));
        assert!(!win.update(1, false, false)); // Ownership or gaming policy changed.
        assert_eq!(win.held, 0);
        assert!(!win.update(1, false, true)); // An unmatched release is not a tap.
        assert!(!win.update(1, true, false));
        assert!(!win.update(1, true, true)); // Auto-repeat does not arm the takeover.
        assert!(!win.update(1, false, true));
        assert!(!win.update(1, true, true));
        assert!(win.update(1, false, true));
        assert!(!win.update(1, true, true));
        assert!(!win.update(0, true, true)); // Win+A consumes the gesture.
        assert!(!win.update(1, false, true));
    }

    #[test]
    fn win_gesture_tracks_both_keys_and_preexisting_modifiers() {
        let mut win = WinGesture::default();
        assert!(!win.update(1, true, true));
        assert!(!win.update(2, true, true));
        assert!(!win.update(1, false, true));
        assert_eq!(win.held, 2);
        assert!(!win.update(2, false, true));
        assert!(!win.update(2, true, false)); // Ctrl was already held.
        assert!(!win.update(2, false, true));
        assert!(!win.update(2, true, true));
        assert!(!win.update(2, true, true));
        assert!(win.update(2, false, true));
    }

    #[test]
    fn workspace_shortcuts_parse_modifiers_and_keys() {
        assert_eq!(
            parse_shortcut("Ctrl+Alt+Left"),
            Some((MOD_CONTROL.0 | MOD_ALT.0, VK_LEFT.0 as u32))
        );
        assert_eq!(
            parse_shortcut("Ctrl+Alt+Right"),
            Some((MOD_CONTROL.0 | MOD_ALT.0, VK_RIGHT.0 as u32))
        );
        assert_eq!(
            parse_shortcut("Ctrl+Alt+Shift+9"),
            Some((MOD_CONTROL.0 | MOD_ALT.0 | MOD_SHIFT.0, b'9' as u32))
        );
        assert_eq!(
            parse_shortcut("Win+Ctrl+Shift+2"),
            Some((MOD_WIN.0 | MOD_CONTROL.0 | MOD_SHIFT.0, b'2' as u32))
        );
        assert_eq!(
            parse_shortcut("Win+Ctrl+2"),
            Some((MOD_WIN.0 | MOD_CONTROL.0, b'2' as u32))
        );
    }

    #[test]
    fn move_window_hotkey_action_accepts_only_desktops_one_through_nine() {
        assert_eq!(move_window_target_index("move_window_to_1"), Some(1));
        assert_eq!(move_window_target_index("move_window_to_9"), Some(9));
        assert_eq!(move_window_target_index("move_window_to_0"), None);
        assert_eq!(move_window_target_index("move_window_to_10"), None);
        assert_eq!(move_window_target_index("move_window_to_x"), None);
    }

    #[test]
    fn keyboard_hook_matches_only_the_configured_modifier_set() {
        let hotkeys = [(
            MOD_WIN.0 | MOD_CONTROL.0,
            b'2' as u32,
            "move_window_to_2".into(),
        )];
        assert_eq!(
            move_hook_action(&hotkeys, MOD_WIN.0 | MOD_CONTROL.0, b'2' as u32),
            Some("move_window_to_2")
        );
        assert_eq!(
            move_hook_action(&hotkeys, MOD_WIN.0 | MOD_CONTROL.0, 0x62),
            Some("move_window_to_2")
        );
        assert_eq!(
            move_hook_action(
                &hotkeys,
                MOD_WIN.0 | MOD_CONTROL.0 | MOD_SHIFT.0,
                b'2' as u32
            ),
            None
        );
    }

    #[test]
    fn win_modifier_move_hotkeys_use_keyboard_hook() {
        assert!(move_hotkey_uses_keyboard_hook(
            "move_window_to_2",
            MOD_WIN.0 | MOD_CONTROL.0
        ));
        assert!(!move_hotkey_uses_keyboard_hook(
            "launcher",
            MOD_WIN.0 | MOD_CONTROL.0 | MOD_SHIFT.0
        ));
        assert!(!move_hotkey_uses_keyboard_hook(
            "move_window_to_2",
            MOD_CONTROL.0 | MOD_SHIFT.0
        ));
    }

    #[test]
    fn helper_ready_handshake_is_not_dispatched_as_a_hotkey() {
        assert!(is_keyhook_ready_action("__keyhook_ready__"));
        assert!(!is_keyhook_ready_action("move_window_to_2"));
    }

    #[test]
    fn keyboard_hook_tracks_modifier_events_without_async_key_state() {
        let state = AtomicU32::new(0);
        assert_eq!(
            normalize_hook_modifier(VK_CONTROL.0 as u32, 0x1d, true),
            VK_RCONTROL.0 as u32
        );
        assert_eq!(
            normalize_hook_modifier(VK_MENU.0 as u32, 0x38, true),
            VK_RMENU.0 as u32
        );
        update_hook_modifier_state(
            &state,
            normalize_hook_modifier(VK_CONTROL.0 as u32, 0x1d, false),
            true,
        );
        update_hook_modifier_state(
            &state,
            normalize_hook_modifier(VK_SHIFT.0 as u32, 0x36, false),
            true,
        );
        assert_eq!(
            hook_modifier_mask(state.load(Ordering::Relaxed)),
            MOD_CONTROL.0 | MOD_SHIFT.0
        );

        update_hook_modifier_state(
            &state,
            normalize_hook_modifier(VK_CONTROL.0 as u32, 0x1d, false),
            false,
        );
        assert_eq!(
            hook_modifier_mask(state.load(Ordering::Relaxed)),
            MOD_SHIFT.0
        );
    }
}

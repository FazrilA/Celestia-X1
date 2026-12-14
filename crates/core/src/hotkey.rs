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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use tracing::{info, warn};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, SendInput, UnregisterHotKey, HOT_KEY_MODIFIERS, INPUT,
    INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, MOD_WIN, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, ASFW_ANY, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL,
    WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

struct HookRuntime {
    tx: Mutex<Option<Sender<String>>>,
    win_key_action: Mutex<String>,
    win_takeover_enabled: AtomicBool,
    disable_in_games: AtomicBool,
    fullscreen_game_active: AtomicBool,
    win_down: AtomicBool,
    win_combo_used: AtomicBool,
}

static HOOK_RT: OnceLock<HookRuntime> = OnceLock::new();

fn hook_rt() -> &'static HookRuntime {
    HOOK_RT.get_or_init(|| HookRuntime {
        tx: Mutex::new(None),
        win_key_action: Mutex::new("home".into()),
        win_takeover_enabled: AtomicBool::new(false),
        disable_in_games: AtomicBool::new(true),
        fullscreen_game_active: AtomicBool::new(false),
        win_down: AtomicBool::new(false),
        win_combo_used: AtomicBool::new(false),
    })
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
            statuses,
            on_trigger,
        };
        guard.reload(cfg, is_replacement_mode);
        guard
    }

    pub fn set_fullscreen_game(&self, active: bool) {
        hook_rt()
            .fullscreen_game_active
            .store(active, Ordering::Relaxed);
    }

    pub fn statuses(&self) -> Vec<HotkeyStatusItem> {
        self.statuses.lock().unwrap().clone()
    }

    pub fn reload(&mut self, cfg: HotkeysConfig, is_replacement_mode: bool) {
        // Stop previous hotkey thread cleanly
        if let Some(tid) = self.thread_id.take() {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            std::thread::sleep(std::time::Duration::from_millis(35));
        }

        let rt = hook_rt();
        *rt.tx.lock().unwrap() = Some(self.on_trigger.clone());
        let target_action = match cfg.win_key_action.trim().to_ascii_lowercase().as_str() {
            "launchpad" => "launchpad_takeover",
            "launcher" => "launcher_takeover",
            _ => "home",
        };
        *rt.win_key_action.lock().unwrap() = target_action.to_string();
        let enable_win_hook =
            cfg.enabled && cfg.win_key_takeover_in_replacement && is_replacement_mode;
        rt.win_takeover_enabled
            .store(enable_win_hook, Ordering::SeqCst);
        rt.disable_in_games
            .store(cfg.disable_in_games, Ordering::SeqCst);
        rt.win_down.store(false, Ordering::SeqCst);
        rt.win_combo_used.store(false, Ordering::SeqCst);

        if !cfg.enabled {
            *self.statuses.lock().unwrap() = vec![HotkeyStatusItem {
                action: "all".into(),
                shortcut: "Disabled".into(),
                active: false,
                note: "Global hotkeys disabled in Settings".into(),
            }];
            return;
        }

        let (tid_tx, tid_rx) = std::sync::mpsc::channel::<u32>();
        let on_trigger = self.on_trigger.clone();
        let statuses_arc = Arc::clone(&self.statuses);

        std::thread::spawn(move || unsafe {
            let tid = GetCurrentThreadId();

            let specs: [(&str, i32, String); 6] = [
                ("launcher", 101, cfg.launcher.clone()),
                ("controls", 102, cfg.control_center.clone()),
                ("notifs", 103, cfg.notifications.clone()),
                ("tray", 106, cfg.tray.clone()),
                ("launchpad", 104, cfg.launchpad.clone()),
                ("home", 105, cfg.home_drawer.clone()),
            ];

            let mut registered_ids = Vec::new();
            let mut results = Vec::new();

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

            // Optional Mode-2 Win-Key Takeover hook (Win+A, Win+N, Win+S, bare Win)
            let mut ll_hook: Option<HHOOK> = None;
            if enable_win_hook {
                match SetWindowsHookExW(WH_KEYBOARD_LL, Some(win_takeover_hook_proc), None, 0) {
                    Ok(h) => {
                        ll_hook = Some(h);
                        info!("Mode-2 Win-Key Takeover hook enabled (Win+A / Win+B / Win+N / Win+S / Win)");
                        results.push(HotkeyStatusItem {
                            action: "win_takeover".into(),
                            shortcut: "Win / Win+A / Win+B / Win+N / Win+S".into(),
                            active: true,
                            note: "Active (Mode 2)".into(),
                        });
                    }
                    Err(e) => {
                        warn!("Failed to install Win-Key Takeover hook: {e}");
                    }
                }
            }

            *statuses_arc.lock().unwrap() = results;
            let _ = tid_tx.send(tid);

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

        self.thread_id = tid_rx
            .recv_timeout(std::time::Duration::from_millis(500))
            .ok();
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
    let rt = hook_rt();
    if !rt.win_takeover_enabled.load(Ordering::Relaxed) {
        return CallNextHookEx(None, code, wparam, lparam);
    }
    // Safe gaming policy: never intercept keys while in a fullscreen game if disable_in_games is ON!
    if rt.disable_in_games.load(Ordering::Relaxed)
        && rt.fullscreen_game_active.load(Ordering::Relaxed)
    {
        return CallNextHookEx(None, code, wparam, lparam);
    }

    let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
    // Ignore injected events (such as our own 0xE8 Start-Menu mask key!)
    if (kb.flags.0 & LLKHF_INJECTED.0) != 0 {
        return CallNextHookEx(None, code, wparam, lparam);
    }

    let vk = kb.vkCode;
    let msg = wparam.0 as u32;
    let is_win = vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32;

    if is_win {
        if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
            if !rt.win_down.swap(true, Ordering::SeqCst) {
                rt.win_combo_used.store(false, Ordering::SeqCst);
            }
        } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
            let was_down = rt.win_down.swap(false, Ordering::SeqCst);
            let combo = rt.win_combo_used.load(Ordering::SeqCst);
            if was_down && !combo {
                // Inject mask key BEFORE passing WM_KEYUP through so Start Menu never opens
                // AND Windows cleanly releases VK_LWIN/VK_RWIN (NEVER stuck down!).
                inject_win_mask_key();
                let action = rt.win_key_action.lock().unwrap().clone();
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                if let Some(tx) = rt.tx.lock().unwrap().as_ref() {
                    let _ = tx.send(action);
                }
            }
        }
        // ALWAYS forward Win keydown/keyup so Windows kernel modifier state stays 100% consistent!
        return CallNextHookEx(None, code, wparam, lparam);
    }

    let win_held = rt.win_down.load(Ordering::Relaxed)
        || (GetAsyncKeyState(VK_LWIN.0 as i32) as u16 & 0x8000) != 0
        || (GetAsyncKeyState(VK_RWIN.0 as i32) as u16 & 0x8000) != 0;

    if win_held && (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) {
        rt.win_combo_used.store(true, Ordering::SeqCst);
        // Never hijack combos when Shift / Ctrl / Alt are held!
        // Preserves Win+Shift+S (Snipping Tool), Win+Ctrl+D/Left/Right (Virtual Desktops), etc.
        let shift_held = (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
        let ctrl_held = (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
        let alt_held = (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
        if !shift_held && !ctrl_held && !alt_held {
            let mapped: Option<&str> = match vk {
                0x41 => Some("controls"),          // Win+A -> Control Center
                0x42 => Some("tray"),              // Win+B -> System Tray
                0x4E => Some("notifs"),            // Win+N -> Notification Center
                0x53 => Some("launcher_takeover"), // Win+S -> App Launcher
                _ => None,
            };
            if let Some(act) = mapped {
                // Inject mask key so releasing Win afterwards won't trigger Start Menu!
                inject_win_mask_key();
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                if let Some(tx) = rt.tx.lock().unwrap().as_ref() {
                    let _ = tx.send(act.to_string());
                }
                return LRESULT(1);
            }
        }
    }

    CallNextHookEx(None, code, wparam, lparam)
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

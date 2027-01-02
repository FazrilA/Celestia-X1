mod audio_viz;
mod autostart;
mod calendar_store;
mod config_watch;
mod connectivity;
mod control_center;
mod crypto;
mod disks;
mod everything;
mod hotkey;
mod http_client;
mod internet_usage;
mod ipc_server;
mod launcher;
mod launchpad;
mod lyrics;
mod media;
mod notifications;
mod perf_monitor;
mod running_apps;
mod state;
mod supervisor;
mod system_providers;
mod systray;
mod taskbar;
mod traffic_etw;
mod virtual_desktop;
mod wallpaper_theme;
mod wallpapers;
mod watchdog_mode;
mod weather;
mod widgets_manager;

use anyhow::{Context, Result};
use audio_viz::{list_all_running_audio_apps, AudioVisualizer};
use calendar_store::CalendarStore;
use celestia_protocol::config::{ShellConfig, ShellMode};
use celestia_protocol::ipc::{CoreToUi, LyricsProgress, UiToCore};
use celestia_protocol::{
    config_file_path, migrate_legacy_config_if_needed, APP_NAME, INSTANCE_MUTEX_NAME,
    SHUTDOWN_EVENT_NAME,
};
use config_watch::start_config_watcher;
use connectivity::ConnectivityManager;
use control_center::ControlCenter;
use crypto::CryptoManager;
use hotkey::HotkeyGuard;
use ipc_server::{encode_line, IpcHub};
use launcher::{is_file_search_query, AppIndexer};
use launchpad::LaunchpadManager;
use lyrics::LyricsManager;
use media::MediaController;
use notifications::WindowsNotificationManager;
use perf_monitor::PerfMonitor;
use running_apps::{activate_or_toggle_window, close_window};
use state::CoreState;
use std::borrow::Cow;
use std::env;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use supervisor::UiSupervisor;
use system_providers::SystemProviders;
use systray::SysTrayMonitor;
use taskbar::TaskbarGuard;
use tracing::{error, info, warn};
use virtual_desktop::VirtualDesktopController;
use wallpaper_theme::{WallpaperResult, WallpaperThemeEngine};
use wallpapers::WallpaperManager;
use weather::WeatherManager;
use widgets_manager::WidgetsManager;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, WaitForSingleObject};

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn cmp_ascii_lowercase(a: &str, b: &str) -> std::cmp::Ordering {
    a.bytes()
        .map(|c| c.to_ascii_lowercase())
        .cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
}

#[test]
fn ascii_sort_keeps_case_ties_and_non_ascii_order() {
    let labels = [
        "abc", "ABC", "ab", "App 10", "app 2", "\u{c9}", "\u{e9}", "",
    ];
    for a in labels {
        for b in labels {
            assert_eq!(
                cmp_ascii_lowercase(a, b),
                a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())
            );
        }
    }
}

struct SingleInstanceGuard(HANDLE);
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn acquire_single_instance() -> Result<SingleInstanceGuard> {
    let name = to_wide(INSTANCE_MUTEX_NAME);
    unsafe {
        let handle =
            CreateMutexW(None, true, PCWSTR(name.as_ptr())).context("CreateMutexW failed")?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            anyhow::bail!("Another instance of {APP_NAME} is already running.");
        }
        Ok(SingleInstanceGuard(handle))
    }
}

#[no_mangle]
pub extern "C" fn celestia_run_watchdog() -> i32 {
    if watchdog_mode::run_watchdog_from_args() {
        0
    } else {
        1
    }
}

#[no_mangle]
pub extern "C" fn celestia_run_keyhook() -> i32 {
    let standalone = env::args().any(|a| a == "--usage-only");
    if !standalone {
        std::thread::spawn(hotkey::run_elevated_keyhook);
    }
    traffic_etw::helper(standalone);
    0
}

#[no_mangle]
pub extern "C" fn celestia_run_core() -> i32 {
    match run_core_main() {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("Celestia-X1 core error: {err:#}");
            1
        }
    }
}

fn apply_scan<T: PartialEq>(current: &mut Vec<T>, next: Vec<T>) -> bool {
    if *current == next {
        return false;
    }
    *current = next;
    true
}

// Only the diagnostic build records lifecycle milestones. No polling or input capture.
fn lifecycle_mark(stage: &str) {
    use std::fmt::Write;
    use std::sync::OnceLock;
    use std::time::Instant;
    use windows::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
    if option_env!("CELESTIA_LIFECYCLE_TRACE").is_none() {
        return;
    }
    static START: OnceLock<Instant> = OnceLock::new();
    static LOG: Mutex<String> = Mutex::new(String::new());
    let elapsed = START.get_or_init(Instant::now).elapsed().as_millis();
    let mut log = LOG.lock().unwrap();
    if log.len() > 8192 && stage != "exit" {
        return;
    }
    let mut timing = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    let late = unsafe { DwmGetCompositionTimingInfo(None, &mut timing) }
        .ok()
        .map(|_| timing.cFramesLate);
    let _ = writeln!(log, "{elapsed} ms  {stage}  dwm_late={late:?}");
    if stage == "exit" {
        #[cfg(not(test))]
        let dir = celestia_protocol::state_dir();
        #[cfg(test)]
        let dir = env::temp_dir().join(format!("celestia-lifecycle-{}", std::process::id()));
        let path = dir.join("lifecycle-test.log");
        let _ = std::fs::create_dir_all(dir);
        let append = path.metadata().is_ok_and(|m| m.len() < 65536);
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(path)
        {
            let _ = std::io::Write::write_all(&mut file, log.as_bytes());
        }
    }
}

#[test]
fn lifecycle_trace_stays_local_and_bounded() {
    let dir = env::temp_dir().join(format!("celestia-lifecycle-{}", std::process::id()));
    let file = dir.join("lifecycle-test.log");
    lifecycle_mark("start");
    lifecycle_mark("exit");
    if option_env!("CELESTIA_LIFECYCLE_TRACE").is_none() {
        assert!(!file.exists());
        return;
    }
    let trace = std::fs::read_to_string(&file).unwrap();
    assert!(trace.contains("ms  start  dwm_late="));
    assert!(trace.contains("ms  exit  dwm_late="));
    std::fs::write(&file, [0; 65536]).unwrap();
    lifecycle_mark("exit");
    assert!(file.metadata().unwrap().len() < 65536);
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

fn run_core_main() -> Result<()> {
    lifecycle_mark("start");
    let default_log_level = if cfg!(debug_assertions) {
        "info"
    } else {
        "warn"
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(default_log_level)),
        )
        .init();

    let args: Vec<String> = env::args().collect();
    let no_ui = args.iter().any(|a| a == "--no-ui");
    let custom_ui_path = args
        .windows(2)
        .find(|w| w[0] == "--ui-path")
        .map(|w| PathBuf::from(&w[1]));

    let _instance_guard = acquire_single_instance()?;
    info!(
        "Starting {APP_NAME} Core Daemon (PID {})",
        std::process::id()
    );

    migrate_legacy_config_if_needed();
    let cfg_path = config_file_path();
    let (initial_cfg, initial_warn) = ShellConfig::load_or_create(&cfg_path)?;
    if let Some(ref w) = initial_warn {
        warn!("{w}");
    }
    info!("Loaded config from {}", cfg_path.display());

    // Initialize native Windows 11 providers (COM STA on core thread)
    let mut vd_ctrl = VirtualDesktopController::new();
    let mut sys_providers = SystemProviders::new();
    let mut wp_theme = WallpaperThemeEngine::new(&initial_cfg.theme);
    let mut app_indexer = AppIndexer::new();
    let mut app_refresh = None;
    let mut latest_app_query = String::new();
    let (launcher_results_tx, launcher_results_rx) = mpsc::channel();
    let file_search_tx = app_indexer.start_file_search_worker(launcher_results_tx);
    let mut media_ctrl = MediaController::new();
    let mut perf_mon = PerfMonitor::new();
    let mut controls = ControlCenter::new();
    let mut cal_store = CalendarStore::load();
    let (conn_tx, conn_rx) = mpsc::channel::<Option<(String, String)>>();
    let conn_mgr = ConnectivityManager::start(conn_tx);
    let (wprov_tx, wprov_rx) = mpsc::channel::<(String, String)>();
    let mut widgets_mgr = WidgetsManager::new(wprov_tx);
    let (async_dirty_tx, async_dirty_rx) = mpsc::channel::<()>();
    let weather_mgr = WeatherManager::start(
        initial_cfg.widgets.weather_location.clone(),
        async_dirty_tx.clone(),
    );
    let crypto_mgr = CryptoManager::start(
        initial_cfg.widgets.crypto_coins.clone(),
        initial_cfg.widgets.crypto_currency.clone(),
        async_dirty_tx.clone(),
    );
    let mut lyrics_mgr = LyricsManager::start(
        initial_cfg.widgets.lyrics.cache_enabled,
        initial_cfg.widgets.lyrics.whitelist.clone(),
        initial_cfg.widgets.lyrics.language_mode.clone(),
        initial_cfg.widgets.lyrics.karaoke_offset_ms,
        initial_cfg.widgets.lyrics.karaoke_max_line_ms,
        async_dirty_tx.clone(),
    );
    let (session_end_tx, session_end_rx) = mpsc::sync_channel(1);
    running_apps::start_window_event_watcher(session_end_tx);
    let (window_scan_tx, window_scan_rx) =
        running_apps::start_window_scan_worker(running_apps::list_running_windows)?;
    let _ = window_scan_tx.try_send(());
    let (disk_scan_tx, disk_scan_rx) = disks::start_disk_scan_worker(disks::list_disk_drives)?;
    let _ = disk_scan_tx.try_send(());
    let notif_mgr = WindowsNotificationManager::start(async_dirty_tx.clone());
    let mut launchpad_mgr = LaunchpadManager::load_or_import_yasb();
    let mut wallpaper_mgr = WallpaperManager::new(&initial_cfg.wallpaper);
    let audio_viz = AudioVisualizer::new(initial_cfg.drawers.visualizer_whitelist.clone());

    let state = Arc::new(Mutex::new(CoreState::new(
        initial_cfg.clone(),
        initial_warn,
        wp_theme.palette(),
        vd_ctrl.backend_name().to_string(),
    )));
    state.lock().unwrap().everything_available = app_indexer.everything_available();
    let initial_sys = sys_providers.sample_telemetry();
    let mut last_vol = initial_sys.volume_percent;
    let mut last_muted = initial_sys.muted;
    {
        let mut st = state.lock().unwrap();
        st.desktops = vd_ctrl.list_desktops();
        st.system = initial_sys;
        st.media = media_ctrl.sample();
        st.lyrics = lyrics_mgr.resolve(&st.media);
        st.perf = perf_mon.latest();
        st.controls = controls.sample_state(false, conn_mgr.latest());
        st.calendar_events = cal_store.list();
        st.weather = weather_mgr.latest();
        st.crypto = crypto_mgr.latest();
        st.traffic = perf_mon.latest_traffic();
        let (n_allowed, n_items) = notif_mgr.snapshot();
        st.notifications_access_allowed = n_allowed;
        st.notifications = n_items;
        st.launchpad_apps = launchpad_mgr.list();
        st.wallpapers = wallpaper_mgr.state();
        st.widgets_dir = widgets_mgr.widgets_dir_string();
        st.desktop_widgets = widgets_mgr.build_states(&st.config.widgets);
        if sys_providers.fullscreen_ready() {
            st.fullscreen_active = sys_providers.sample_window_modes(true).0;
        }
    }

    let running = Arc::new(AtomicBool::new(true));

    let shutdown_event = unsafe {
        let ev = to_wide(SHUTDOWN_EVENT_NAME);
        CreateEventW(None, true, false, PCWSTR(ev.as_ptr()))
            .context("CreateEventW(shutdown) failed")?
    };
    {
        let running_ev = Arc::clone(&running);
        let ev_raw = shutdown_event.0 as usize;
        std::thread::spawn(move || unsafe {
            let h = HANDLE(ev_raw as *mut _);
            if WaitForSingleObject(h, windows::Win32::System::Threading::INFINITE) == WAIT_OBJECT_0
            {
                info!("External shutdown event received");
                running_ev.store(false, Ordering::SeqCst);
            }
        });
    }

    // Unified Single-Executable: spawn `Celestia-X1.exe --watchdog` (falls back to sibling celestia-watchdog.exe)
    let current_exe_path = env::current_exe().ok();
    let watchdog_exe = current_exe_path
        .clone()
        .filter(|p| p.exists())
        .unwrap_or_else(|| TaskbarGuard::resolve_sibling_exe("celestia-watchdog.exe"));
    let mut taskbar_guard = TaskbarGuard::new(watchdog_exe);
    lifecycle_mark("providers ready");

    if initial_cfg.mode == ShellMode::SoftReplacement {
        if let Err(err) = taskbar_guard.enable_soft_replacement() {
            error!("Failed to enter SoftReplacement mode: {err}");
            state.lock().unwrap().set_mode(ShellMode::SafeCompanion);
        } else {
            let mut st = state.lock().unwrap();
            st.watchdog_active = taskbar_guard.watchdog_running();
            st.taskbar_hidden = taskbar_guard.is_hidden();
        }
    }

    // Let Explorer handle taskbar state directly before our Shell_TrayWnd proxy exists.
    lifecycle_mark("taskbar ready");
    let systray_mgr = SysTrayMonitor::start(async_dirty_tx.clone());
    let (cmd_tx, cmd_rx) = mpsc::channel::<UiToCore>();
    let (cfg_tx, cfg_rx) = mpsc::channel::<(ShellConfig, Option<String>)>();
    let (pal_tx, pal_rx) = mpsc::channel::<WallpaperResult>();
    let (hk_tx, hk_rx) = mpsc::channel::<String>();

    let mut hotkey_guard = HotkeyGuard::start(
        initial_cfg.hotkeys.clone(),
        state.lock().unwrap().config.mode == ShellMode::SoftReplacement,
        hk_tx,
    );
    state.lock().unwrap().hotkey_statuses = hotkey_guard.statuses();
    lifecycle_mark("local shortcuts ready");

    let trigger_palette_async =
        |engine: &mut WallpaperThemeEngine,
         theme_cfg: &celestia_protocol::config::ThemeConfig,
         force: bool,
         tx: &mpsc::Sender<WallpaperResult>| {
            if let Some((wp_path, cfg_clone)) = engine.check_needs_refresh(theme_cfg, force) {
                let tx_c = tx.clone();
                std::thread::spawn(move || {
                    let res = WallpaperThemeEngine::compute_palette_blocking(wp_path, cfg_clone);
                    let _ = tx_c.send(res);
                });
            }
        };

    trigger_palette_async(&mut wp_theme, &initial_cfg.theme, true, &pal_tx);

    let _cfg_watcher = start_config_watcher(cfg_path.clone(), cfg_tx)
        .map_err(|e| warn!("Config watcher disabled: {e}"))
        .ok();

    let ipc = IpcHub::new();
    // Keep readers connected until the UI has received the final shutdown message.
    let ipc_running = Arc::new(AtomicBool::new(true));
    ipc.start_accept_loop(Arc::clone(&ipc_running), cmd_tx.clone());

    let mut ui_supervisor = UiSupervisor::new(initial_cfg.low_memory_render_loop)?;
    let reserve_work_area = initial_cfg.bar.enabled && initial_cfg.bar.reserve_work_area;
    drop(initial_cfg);
    if !no_ui {
        let launch_result = if let Some(custom_ui) = custom_ui_path {
            ui_supervisor.spawn_ui(&custom_ui, &[])
        } else if let Some(ref self_exe) = current_exe_path {
            ui_supervisor.spawn_ui(self_exe, &["--ui"])
        } else {
            let ui_exe = TaskbarGuard::resolve_sibling_exe("celestia-ui.exe");
            ui_supervisor.spawn_ui(&ui_exe, &[])
        };
        if let Err(err) = launch_result {
            error!("UI launch error: {err}");
            if let Err(err) = taskbar_guard.disable_soft_replacement() {
                error!(%err, "Could not restore the taskbar after UI launch failed");
            }
            let mut st = state.lock().unwrap();
            st.set_mode(ShellMode::SafeCompanion);
            st.watchdog_active = false;
            st.taskbar_hidden = false;
            if let Err(save_err) = st.config.save_atomic(&cfg_path) {
                warn!("Failed to persist Safe Companion fallback: {save_err}");
            }
        }
    }

    let mut dashboard_open = false;
    lifecycle_mark("UI launch completed");
    // The first AppBar placement resets Explorer's work areas on every display.
    let mut awaiting_bar =
        (!no_ui && taskbar_guard.is_hidden() && reserve_work_area).then(std::time::Instant::now);
    let mut dashboard_tab: u32 = 0; // 0=Home, 1=Perf
    let mut popout_open = false;
    let mut popout_section = String::new();
    let mut last_fs_tick = std::time::Instant::now();
    let mut last_fast_tick = std::time::Instant::now();
    let mut last_media_lyrics_tick = std::time::Instant::now();
    let mut last_lyrics_content_tick = std::time::Instant::now();
    let mut last_window_tick = std::time::Instant::now();
    let mut last_fallback_win_sync = std::time::Instant::now();
    let mut last_tray_sync = std::time::Instant::now();
    let mut last_perf_tick = std::time::Instant::now();
    // Start independently of widget visibility, Settings and Win-key takeover.
    if traffic_etw::installed_helper() {
        perf_mon.usage.apps.start_local();
        hotkey::request_usage_helper();
    } else {
        perf_mon.usage.sync_apps(false);
    }
    let mut last_traffic_tick = last_perf_tick;
    let mut last_usage_update = last_perf_tick;
    let mut usage_days = 0;
    let mut usage_refresh = false;
    let mut last_usage = None;
    let mut last_slow_tick = std::time::Instant::now();
    let mut last_calendar_tick = std::time::Instant::now();
    let mut update_line = Vec::new();
    let mut last_sent_snap_json = Vec::new();
    let mut send_snapshot = |force: bool| {
        // Leave room for small changes without retaining a second full snapshot between ticks.
        let mut line = Vec::with_capacity(last_sent_snap_json.len() + 128);
        let encoded = {
            let st = state.lock().unwrap();
            let msg = CoreToUi::StateSnapshot {
                state: st.snapshot(),
            };
            encode_line(&mut line, &msg)
        };
        if encoded.is_ok() && (force || line != last_sent_snap_json) {
            ipc.broadcast_raw(&line);
            last_sent_snap_json = line;
        }
    };
    let mut gaming_mode_active = false;
    let mut restart_requested = false;

    // Seed real Windows HKCU\Run autostart status on boot
    state.lock().unwrap().autostart_enabled = autostart::is_enabled();

    let mut queued_cmd: Option<UiToCore> = None;
    let mut session_end_ack = None;

    'core: while running.load(Ordering::Relaxed) {
        if let Ok(ack) = session_end_rx.try_recv() {
            session_end_ack = Some(ack);
            break;
        }
        let mut dirty = false;
        let mut force_snapshot = false;
        let controls_visible = popout_open && popout_section == "controls";

        while let Ok(windows) = window_scan_rx.try_recv() {
            dirty |= apply_scan(&mut state.lock().unwrap().running_windows, windows);
        }

        while let Ok(drives) = disk_scan_rx.try_recv() {
            dirty |= apply_scan(&mut state.lock().unwrap().disks, drives);
            // The Tools tab also samples the foreground title, including unlisted windows.
            dirty |= dashboard_open && dashboard_tab == 2;
        }

        while let Ok((query, items)) = launcher_results_rx.try_recv() {
            ipc.broadcast(&CoreToUi::LauncherResults { query, items });
        }
        let refreshed =
            app_refresh
                .as_ref()
                .and_then(|rx: &mpsc::Receiver<_>| match rx.try_recv() {
                    Ok(result) => Some(result),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                        "Installed app refresh stopped unexpectedly. Please try again.".into(),
                    )),
                });
        if let Some(result) = refreshed {
            app_refresh = None;
            let error = match result {
                Ok(apps) => {
                    app_indexer.replace_apps(apps);
                    if !is_file_search_query(&latest_app_query) {
                        ipc.broadcast(&CoreToUi::LauncherResults {
                            query: latest_app_query.clone(),
                            items: app_indexer.search(&latest_app_query, 8),
                        });
                    }
                    String::new()
                }
                Err(error) => {
                    warn!("{error}");
                    error
                }
            };
            ipc.broadcast(&CoreToUi::AppIndexStatus {
                refreshing: false,
                error,
            });
        }

        // 0. Connectivity worker updates (Wi-Fi / Bluetooth)
        let mut connectivity_updated = false;
        for maybe_toast in conn_rx.try_iter() {
            connectivity_updated = true;
            if let Some((level, message)) = maybe_toast {
                ipc.broadcast(&CoreToUi::Toast { level, message });
            }
        }
        if connectivity_updated {
            state.lock().unwrap().controls =
                controls.sample_state(controls_visible, conn_mgr.latest());
            dirty = true;
        }

        // 0a2. Tier-2 Custom Widget out-of-process data provider results
        let mut widgets_updated = false;
        for (wid, payload) in wprov_rx.try_iter() {
            widgets_mgr.apply_provider_result(wid, payload);
            widgets_updated = true;
        }
        if widgets_updated {
            let mut st = state.lock().unwrap();
            st.desktop_widgets = widgets_mgr.build_states(&st.config.widgets);
            dirty = true;
        }

        // Workspace shortcuts stay native; other hotkeys reveal the shell before opening UI.
        while let Ok(action) = hk_rx.try_recv() {
            if let Some(index) = hotkey::move_window_target_index(&action) {
                let windows = running_apps::list_running_windows();
                if let Some(window) = windows.iter().find(|window| window.active) {
                    info!(
                        "Workspace move action received: target=desktop {index}, window='{}', hwnd={:#x}",
                        window.exe_name,
                        window.hwnd
                    );
                    if vd_ctrl.move_group_to_index(std::slice::from_ref(window), index) > 0 {
                        running_apps::mark_windows_dirty();
                        state.lock().unwrap().desktops = vd_ctrl.list_desktops();
                        dirty = true;
                    } else {
                        warn!(
                            "Workspace move action could not move active window '{}' (hwnd={:#x}) to desktop {index}",
                            window.exe_name,
                            window.hwnd
                        );
                        ipc.broadcast(&CoreToUi::Toast {
                            level: "warning".into(),
                            message: format!(
                                "Windows could not move the active window to desktop {index}."
                            ),
                        });
                    }
                } else {
                    warn!(
                        "Workspace move action for desktop {index} had no eligible foreground window"
                    );
                    ipc.broadcast(&CoreToUi::Toast {
                        level: "warning".into(),
                        message: "No eligible foreground window was found for this shortcut."
                            .into(),
                    });
                }
                continue;
            }
            sys_providers.trigger_shell_reveal(2800);
            let was_fs = {
                let mut st = state.lock().unwrap();
                let prev = st.fullscreen_active;
                st.fullscreen_active = false;
                st.gaming_mode_active = false;
                gaming_mode_active = false;
                prev
            };
            if was_fs {
                send_snapshot(true);
            }
            if action == "launcher" {
                ipc.broadcast(&CoreToUi::ToggleLauncher);
            }
            ipc.broadcast(&CoreToUi::TriggerShortcut { action });
        }

        // 0b. Stream on-demand WASAPI audio visualizer bars (only on Home tab when open)
        if let Some(bars) = audio_viz.take_spectrum() {
            let msg = CoreToUi::AudioSpectrum {
                bars: Cow::Borrowed(&bars),
            };
            if encode_line(&mut update_line, &msg).is_ok() {
                ipc.broadcast_raw(&update_line);
            }
        }

        // 0a3. Async Weather / Crypto / Lyrics background worker refreshes
        if async_dirty_rx.try_iter().last().is_some() {
            let (n_allowed, n_items) = notif_mgr.snapshot();
            let mut st = state.lock().unwrap();
            st.weather = weather_mgr.latest();
            st.crypto = crypto_mgr.latest();
            st.lyrics = lyrics_mgr.resolve(&st.media);
            st.tray_apps = systray_mgr.list_icons(&st.config.widgets.pinned_tray_apps);
            st.notifications_access_allowed = n_allowed;
            st.notifications = n_items;
            dirty = true;
        }

        // 0c. Apply asynchronously computed Material You tinted palette + smart clock anchor
        while let Ok(new_res) = pal_rx.try_recv() {
            let (cx, cy, on_light) = (
                new_res.smart_clock_x_norm,
                new_res.smart_clock_y_norm,
                new_res.smart_clock_on_light,
            );
            let pal = new_res.palette.clone();
            wp_theme.apply_computed_result(new_res);
            let mut st = state.lock().unwrap();
            st.palette = pal;
            st.smart_clock_x_norm = cx;
            st.smart_clock_y_norm = cy;
            st.smart_clock_on_light = on_light;
            dirty = true;
        }

        // 1. Handle hot-reloaded config changes (only re-apply mode or wallpaper theme if actually changed!)
        while let Ok((mut new_cfg, warn_msg)) = cfg_rx.try_recv() {
            let (prev_mode, prev_theme) = {
                let st = state.lock().unwrap();
                (st.config.mode, st.config.theme.clone())
            };
            let requested_mode = new_cfg.mode;
            if requested_mode != prev_mode {
                apply_mode(&mut taskbar_guard, &state, requested_mode, &ipc);
            }
            let effective_mode = state.lock().unwrap().config.mode;
            new_cfg.mode = effective_mode;
            hotkey_guard.reload(
                new_cfg.hotkeys.clone(),
                effective_mode == ShellMode::SoftReplacement,
            );
            if new_cfg.theme != prev_theme {
                trigger_palette_async(&mut wp_theme, &new_cfg.theme, true, &pal_tx);
            }
            audio_viz.update_whitelist(new_cfg.drawers.visualizer_whitelist.clone());
            lyrics_mgr.update_settings(
                new_cfg.widgets.lyrics.cache_enabled,
                new_cfg.widgets.lyrics.whitelist.clone(),
                new_cfg.widgets.lyrics.language_mode.clone(),
                new_cfg.widgets.lyrics.karaoke_offset_ms,
                new_cfg.widgets.lyrics.karaoke_max_line_ms,
            );
            let mut st = state.lock().unwrap();
            st.update_config(new_cfg, warn_msg);
            st.hotkey_statuses = hotkey_guard.statuses();
            st.lyrics = lyrics_mgr.resolve(&st.media);
            st.watchdog_active = taskbar_guard.watchdog_running();
            st.taskbar_hidden = taskbar_guard.is_hidden();
            dirty = true;
        }

        // 2. Handle commands from UI (coalesce rapid slider bursts)
        let mut pending_set_vol: Option<u32> = None;
        let mut pending_set_bright: Option<u32> = None;
        let mut pending_set_mic: Option<u32> = None;
        let report_error = |action: &str, err: anyhow::Error| {
            warn!("{action}: {err:#}");
            ipc.broadcast(&CoreToUi::Toast {
                level: "error".into(),
                message: format!("{action}: {err:#}"),
            });
        };
        while let Some(cmd) = queued_cmd.take().or_else(|| cmd_rx.try_recv().ok()) {
            match cmd {
                UiToCore::Hello { ui_pid } => {
                    lifecycle_mark("UI handshake");
                    info!("UI handshake received (UI PID {ui_pid})");
                    usage_days = 0;
                    force_snapshot = true;
                    dirty = true;
                    ipc.broadcast(&CoreToUi::AppIndexStatus {
                        refreshing: app_refresh.is_some(),
                        error: String::new(),
                    });
                }
                UiToCore::PinShellWindows { hwnds } => {
                    awaiting_bar = None;
                    lifecycle_mark("pin windows start");
                    let mut pinned_ok = 0usize;
                    for hwnd in &hwnds {
                        if vd_ctrl.pin_window_to_all_desktops(*hwnd) {
                            pinned_ok += 1;
                        }
                    }
                    lifecycle_mark("pin windows end");
                    info!(
                        "Pinned {}/{} shell windows across all Windows 11 Virtual Desktops",
                        pinned_ok,
                        hwnds.len()
                    );
                }
                UiToCore::RequestSnapshot => {
                    force_snapshot = true;
                    dirty = true;
                }
                UiToCore::SetAutostart { enabled } => {
                    match autostart::set_enabled(enabled) {
                        Ok(actual) => {
                            state.lock().unwrap().autostart_enabled = actual;
                            ipc.broadcast(&CoreToUi::Toast {
                                level: "info".into(),
                                message: if actual {
                                    "Start with Windows enabled".into()
                                } else {
                                    "Start with Windows disabled".into()
                                },
                            });
                        }
                        Err(err) => {
                            warn!("Failed to update Windows startup entry: {err}");
                            state.lock().unwrap().autostart_enabled = autostart::is_enabled();
                            ipc.broadcast(&CoreToUi::Toast {
                                level: "error".into(),
                                message: format!("Startup toggle failed: {err}"),
                            });
                        }
                    }
                    dirty = true;
                }
                UiToCore::SetGamingLowUsage { enabled } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.gaming_low_usage = enabled;
                        st.gaming_mode_active =
                            enabled && st.fullscreen_active && !dashboard_open && !popout_open;
                        gaming_mode_active = st.gaming_mode_active;
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist gaming_low_usage setting: {err}");
                    }
                    dirty = true;
                }
                UiToCore::SetLowMemoryRenderLoop { enabled } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.low_memory_render_loop = enabled;
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist low_memory_render_loop: {err}");
                    }
                    dirty = true;
                }
                UiToCore::SetTopDrawerHoverConfig {
                    hover_enabled,
                    disable_when_maximized,
                } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.drawers.top_hover_trigger = hover_enabled;
                        st.config.drawers.disable_hover_when_maximized = disable_when_maximized;
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist top drawer hover config: {err}");
                    }
                    dirty = true;
                }
                UiToCore::UpdatePresentationConfig { patch } => {
                    if let Some(fields) = patch.as_object() {
                        let mut st = state.lock().unwrap();
                        let mut value = serde_json::to_value(&st.config.presentation)?;
                        if let Some(current) = value.as_object_mut() {
                            for (key, val) in fields {
                                if current.contains_key(key) {
                                    current.insert(key.clone(), val.clone());
                                }
                            }
                        }
                        match serde_json::from_value::<celestia_protocol::config::PresentationConfig>(
                            value,
                        ) {
                            Ok(mut presentation) => {
                                presentation.normalize();
                                let previous =
                                    std::mem::replace(&mut st.config.presentation, presentation);
                                if let Err(err) = st.config.save_atomic(&cfg_path) {
                                    st.config.presentation = previous;
                                    drop(st);
                                    report_error("Could not save settings", err.into());
                                }
                                dirty = true;
                            }
                            Err(err) => warn!("Invalid presentation patch: {err}"),
                        }
                    }
                }
                UiToCore::SetFrameStyle { style } => {
                    let norm = match style.as_str() {
                        "top_left" => "top_left",
                        "bar_drawer_no_frame" => "bar_drawer_no_frame",
                        "left_only" => "left_only",
                        _ => "full",
                    };
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.border.frame_style = norm.to_string();
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist frame_style config: {err}");
                    }
                    dirty = true;
                }
                UiToCore::SetDrawerMediaStyle { style } => {
                    let norm = match style.as_str() {
                        "pixel" => "pixel",
                        "one_ui" => "one_ui",
                        "windows" => "windows",
                        "cover" => "cover",
                        _ => "default",
                    };
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.drawers.media_style = norm.to_string();
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist drawer media_style config: {err}");
                    }
                    dirty = true;
                }
                UiToCore::SetBarHoverPopout { enabled } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.drawers.bar_hover_popout = enabled;
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist bar_hover_popout config: {err}");
                    }
                    dirty = true;
                }
                UiToCore::SetTimeFormat12h { use_12h } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.widgets.time_format_12h = use_12h;
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist time_format_12h config: {err}");
                    }
                    dirty = true;
                }
                UiToCore::UpdateBarAppearance {
                    position,
                    drawer_edge,
                    width,
                    font_scale,
                    icon_scale,
                    clock_style,
                    widget_style,
                } => {
                    let pos = match position.as_str() {
                        "right" => celestia_protocol::config::BarPosition::Right,
                        "top" => celestia_protocol::config::BarPosition::Top,
                        "bottom" => celestia_protocol::config::BarPosition::Bottom,
                        _ => celestia_protocol::config::BarPosition::Left,
                    };
                    let d_edge = match drawer_edge.as_str() {
                        "top" | "bottom" | "left" | "right" => drawer_edge,
                        _ => "auto".into(),
                    };
                    let c_style = match clock_style.as_str() {
                        "pill" | "minimal" | "badge" | "inline" => clock_style,
                        _ => "stacked".into(),
                    };
                    let w_style = match widget_style.as_str() {
                        "outlined" | "minimal" | "capsule" => widget_style,
                        _ => "filled".into(),
                    };
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.bar.position = pos;
                        st.config.bar.drawer_edge = d_edge;
                        st.config.bar.width = width.clamp(40, 72);
                        st.config.bar.font_scale = font_scale.clamp(0.80, 1.40);
                        st.config.bar.icon_scale = icon_scale.clamp(0.80, 1.40);
                        st.config.bar.clock_style = c_style;
                        st.config.bar.widget_style = w_style;
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist bar appearance config: {err}");
                    }
                    dirty = true;
                }
                UiToCore::SetShellMode { mode } => {
                    apply_mode(&mut taskbar_guard, &state, mode, &ipc);
                    let effective_mode = state.lock().unwrap().config.mode;
                    hotkey_guard.reload(
                        state.lock().unwrap().config.hotkeys.clone(),
                        effective_mode == ShellMode::SoftReplacement,
                    );
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.hotkey_statuses = hotkey_guard.statuses();
                        st.watchdog_active = taskbar_guard.watchdog_running();
                        st.taskbar_hidden = taskbar_guard.is_hidden();
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist mode change: {err}");
                    }
                    dirty = true;
                }
                UiToCore::SetDarkMode { dark } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.theme.dark_mode = dark;
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist theme mode change: {err}");
                    }
                    trigger_palette_async(&mut wp_theme, &cfg_to_save.theme, true, &pal_tx);
                    dirty = true;
                }
                UiToCore::SetSurfaceOpacity { opacity } => {
                    let clamped = opacity.clamp(0.35, 1.0);
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.theme.surface_opacity = clamped;
                        st.config.clone()
                    };
                    if let Err(err) = cfg_to_save.save_atomic(&cfg_path) {
                        warn!("Failed to persist opacity change: {err}");
                    }
                    dirty = true;
                }
                UiToCore::SwitchDesktop { index } => {
                    let edge = state.lock().unwrap().config.bar.position;
                    let native = virtual_desktop::use_native_slide(edge, taskbar_guard.is_hidden());
                    vd_ctrl.switch_to_index(index, native);
                    taskbar_guard.enforce_hidden_if_active();
                    running_apps::mark_windows_dirty();
                    state.lock().unwrap().desktops = vd_ctrl.list_desktops();
                    dirty = true;
                }
                UiToCore::MoveRunningAppToDesktop { group_key, index } => {
                    let windows: Vec<_> = running_apps::list_running_windows()
                        .into_iter()
                        .filter(|window| !group_key.is_empty() && window.group_key == group_key)
                        .collect();
                    if !windows.is_empty() && vd_ctrl.move_group_to_index(&windows, index) > 0 {
                        running_apps::mark_windows_dirty();
                        state.lock().unwrap().desktops = vd_ctrl.list_desktops();
                        dirty = true;
                    } else {
                        ipc.broadcast(&CoreToUi::Toast {
                            level: "warning".into(),
                            message: "Windows could not move this app to that desktop.".into(),
                        });
                    }
                }
                UiToCore::CycleDesktop { delta } => {
                    let edge = state.lock().unwrap().config.bar.position;
                    let native = virtual_desktop::use_native_slide(edge, taskbar_guard.is_hidden());
                    vd_ctrl.cycle(delta, native);
                    taskbar_guard.enforce_hidden_if_active();
                    running_apps::mark_windows_dirty();
                    state.lock().unwrap().desktops = vd_ctrl.list_desktops();
                    dirty = true;
                }
                UiToCore::RenameDesktop { index, name } => {
                    if vd_ctrl.rename_desktop(index, &name) {
                        running_apps::mark_windows_dirty();
                        state.lock().unwrap().desktops = vd_ctrl.list_desktops();
                        dirty = true;
                    }
                }
                UiToCore::DeleteDesktop { index } => {
                    if vd_ctrl.delete_desktop(index) {
                        taskbar_guard.enforce_hidden_if_active();
                        running_apps::mark_windows_dirty();
                        state.lock().unwrap().desktops = vd_ctrl.list_desktops();
                        dirty = true;
                    }
                }
                UiToCore::SetVolume { percent } => {
                    pending_set_vol = Some(percent);
                }
                UiToCore::AdjustVolume { delta } => {
                    let (vol, muted) = sys_providers.adjust_volume(delta);
                    last_vol = vol;
                    last_muted = muted;
                    {
                        let mut st = state.lock().unwrap();
                        st.system.volume_percent = vol;
                        st.system.muted = muted;
                    }
                    if !controls.dnd_enabled() && !controls_visible {
                        ipc.broadcast(&CoreToUi::ShowOsd {
                            kind: "volume".into(),
                            value: last_vol,
                            muted: last_muted,
                            label: if last_muted {
                                "Muted".into()
                            } else {
                                format!("{last_vol}%")
                            },
                        });
                    }
                    dirty = true;
                }
                UiToCore::ToggleMute => {
                    let (vol, muted) = sys_providers.toggle_mute();
                    last_vol = vol;
                    last_muted = muted;
                    {
                        let mut st = state.lock().unwrap();
                        st.system.volume_percent = vol;
                        st.system.muted = muted;
                    }
                    if !controls.dnd_enabled() && !controls_visible {
                        ipc.broadcast(&CoreToUi::ShowOsd {
                            kind: "volume".into(),
                            value: last_vol,
                            muted: last_muted,
                            label: if last_muted {
                                "Muted".into()
                            } else {
                                format!("{last_vol}%")
                            },
                        });
                    }
                    dirty = true;
                }
                UiToCore::SetAppVolume { pid, percent } => {
                    controls.set_app_volume(pid, percent);
                    state.lock().unwrap().controls = controls.sample_state(true, conn_mgr.latest());
                    dirty = true;
                }
                UiToCore::ToggleAppMute { pid } => {
                    controls.toggle_app_mute(pid);
                    state.lock().unwrap().controls = controls.sample_state(true, conn_mgr.latest());
                    dirty = true;
                }
                UiToCore::SetBrightness { percent } => {
                    pending_set_bright = Some(percent);
                }
                UiToCore::ToggleDnd => {
                    let now_dnd = controls.toggle_dnd();
                    {
                        let mut st = state.lock().unwrap();
                        st.controls.dnd_enabled = now_dnd;
                        st.push_notification(
                            "Control Center",
                            if now_dnd {
                                "Do Not Disturb On"
                            } else {
                                "Do Not Disturb Off"
                            },
                            if now_dnd {
                                "OSD popups silenced."
                            } else {
                                "OSD popups restored."
                            },
                        );
                    }
                    dirty = true;
                }
                UiToCore::ToggleWifi => {
                    conn_mgr.toggle_wifi();
                }
                UiToCore::RefreshWifi => {
                    conn_mgr.scan_wifi();
                }
                UiToCore::ConnectWifi { ssid, manual, open } => {
                    conn_mgr.connect_wifi(ssid, manual, open);
                }
                UiToCore::DisconnectWifi => {
                    conn_mgr.disconnect_wifi();
                }
                UiToCore::ToggleBluetooth => {
                    conn_mgr.toggle_bluetooth();
                }
                UiToCore::RefreshBluetooth => {
                    conn_mgr.refresh_bluetooth();
                }
                UiToCore::ScanBluetooth => conn_mgr.scan_bluetooth(),
                UiToCore::PairBluetooth { address } => conn_mgr.pair_bluetooth(address),
                UiToCore::ConnectBluetooth { address, connect } => {
                    conn_mgr.toggle_bluetooth_device(address, connect);
                }
                UiToCore::ToggleHotspot => {
                    conn_mgr.toggle_hotspot();
                }
                UiToCore::ToggleNightLight => conn_mgr.toggle_night_light(),
                UiToCore::ActivateMagnifier => {
                    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
                    let mut path = [0u16; 260];
                    let len = unsafe { GetSystemDirectoryW(Some(&mut path)) } as usize;
                    if len == 0 || len >= path.len() {
                        report_error(
                            "Cannot locate Magnifier",
                            anyhow::anyhow!("Invalid system directory"),
                        );
                    } else {
                        let exe =
                            format!(r"{}\Magnify.exe", String::from_utf16_lossy(&path[..len]));
                        if let Err(err) = app_indexer.launch(&exe) {
                            report_error("Cannot launch Magnifier", err);
                        }
                    }
                }
                UiToCore::CyclePowerProfile => {
                    let next_prof = controls.cycle_power_profile();
                    state.lock().unwrap().controls.power_profile = next_prof;
                    dirty = true;
                }
                UiToCore::SetPowerPlan { guid } => {
                    if controls.set_power_plan(&guid) {
                        state.lock().unwrap().controls =
                            controls.sample_state(true, conn_mgr.latest());
                        dirty = true;
                    }
                }
                UiToCore::AddCalendarEvent {
                    date,
                    title,
                    time_hm,
                } => {
                    if let Some(ev) = cal_store.add(date, title, time_hm) {
                        let mut st = state.lock().unwrap();
                        st.calendar_events = cal_store.list();
                        let body = if ev.time_hm.is_empty() {
                            format!("{} — {}", ev.date, ev.title)
                        } else {
                            format!("{} {} — {}", ev.date, ev.time_hm, ev.title)
                        };
                        st.push_notification("Calendar", "Reminder Saved", &body);
                        dirty = true;
                    }
                }
                UiToCore::DeleteCalendarEvent { id } => {
                    if cal_store.delete(id) {
                        state.lock().unwrap().calendar_events = cal_store.list();
                        dirty = true;
                    }
                }
                UiToCore::TestReminderSound => {
                    let sound = state
                        .lock()
                        .unwrap()
                        .config
                        .presentation
                        .reminder_sound
                        .clone();
                    calendar_store::play_reminder_sound(&sound);
                }
                UiToCore::AddVisualizerWhitelist { app } => {
                    let cleaned = app
                        .trim()
                        .to_ascii_lowercase()
                        .trim_end_matches(".exe")
                        .to_string();
                    if !cleaned.is_empty() {
                        let cfg_to_save = {
                            let mut st = state.lock().unwrap();
                            if !st
                                .config
                                .drawers
                                .visualizer_whitelist
                                .iter()
                                .any(|x| x.eq_ignore_ascii_case(&cleaned))
                            {
                                st.config.drawers.visualizer_whitelist.push(cleaned);
                            }
                            audio_viz
                                .update_whitelist(st.config.drawers.visualizer_whitelist.clone());
                            st.config.clone()
                        };
                        let _ = cfg_to_save.save_atomic(&cfg_path);
                        dirty = true;
                    }
                }
                UiToCore::RemoveVisualizerWhitelist { app } => {
                    let target = app.trim().to_ascii_lowercase();
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config
                            .drawers
                            .visualizer_whitelist
                            .retain(|x| !x.eq_ignore_ascii_case(&target));
                        audio_viz.update_whitelist(st.config.drawers.visualizer_whitelist.clone());
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::AddLyricsWhitelist { app } => {
                    let cleaned = app.trim().to_ascii_lowercase();
                    if !cleaned.is_empty() {
                        let cfg_to_save = {
                            let mut st = state.lock().unwrap();
                            if !st
                                .config
                                .widgets
                                .lyrics
                                .whitelist
                                .iter()
                                .any(|x| x.eq_ignore_ascii_case(&cleaned))
                            {
                                st.config.widgets.lyrics.whitelist.push(cleaned);
                            }
                            st.config.clone()
                        };
                        lyrics_mgr.update_settings(
                            cfg_to_save.widgets.lyrics.cache_enabled,
                            cfg_to_save.widgets.lyrics.whitelist.clone(),
                            cfg_to_save.widgets.lyrics.language_mode.clone(),
                            cfg_to_save.widgets.lyrics.karaoke_offset_ms,
                            cfg_to_save.widgets.lyrics.karaoke_max_line_ms,
                        );
                        let _ = cfg_to_save.save_atomic(&cfg_path);
                        let media_now = { state.lock().unwrap().media.clone() };
                        state.lock().unwrap().lyrics = lyrics_mgr.resolve(&media_now);
                        dirty = true;
                    }
                }
                UiToCore::RemoveLyricsWhitelist { app } => {
                    let target = app.trim().to_ascii_lowercase();
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config
                            .widgets
                            .lyrics
                            .whitelist
                            .retain(|x| !x.eq_ignore_ascii_case(&target));
                        st.config.clone()
                    };
                    lyrics_mgr.update_settings(
                        cfg_to_save.widgets.lyrics.cache_enabled,
                        cfg_to_save.widgets.lyrics.whitelist.clone(),
                        cfg_to_save.widgets.lyrics.language_mode.clone(),
                        cfg_to_save.widgets.lyrics.karaoke_offset_ms,
                        cfg_to_save.widgets.lyrics.karaoke_max_line_ms,
                    );
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    let media_now = { state.lock().unwrap().media.clone() };
                    state.lock().unwrap().lyrics = lyrics_mgr.resolve(&media_now);
                    dirty = true;
                }
                UiToCore::SetWidgetsEditMode { enabled } => {
                    widgets_mgr.set_edit_mode(enabled);
                    state.lock().unwrap().widgets_edit_mode = enabled;
                    dirty = true;
                }
                UiToCore::SetWidgetEnabled { id, enabled } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        WidgetsManager::set_widget_enabled(&mut st.config.widgets, &id, enabled);
                        st.desktop_widgets = widgets_mgr.build_states(&st.config.widgets);
                        if id == "builtin:system" && enabled {
                            st.perf = perf_mon.sample();
                        }
                        st.config.clone()
                    };
                    widgets_mgr.poll_providers(&cfg_to_save.widgets);
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::MoveWidget { id, x, y } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        WidgetsManager::move_widget(&mut st.config.widgets, &id, x, y);
                        st.desktop_widgets = widgets_mgr.build_states(&st.config.widgets);
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::ResizeWidget { id, scale } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        WidgetsManager::resize_widget(&mut st.config.widgets, &id, scale);
                        st.desktop_widgets = widgets_mgr.build_states(&st.config.widgets);
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::ResetWidgetPositions => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        let def_items = celestia_protocol::config::WidgetsConfig::default().items;
                        st.config.widgets.items = def_items;
                        st.desktop_widgets = widgets_mgr.build_states(&st.config.widgets);
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::ReloadWidgets => {
                    widgets_mgr.reload_custom_widgets();
                    let wcfg = {
                        let mut st = state.lock().unwrap();
                        st.desktop_widgets = widgets_mgr.build_states(&st.config.widgets);
                        st.push_notification(
                            "Widgets",
                            "Custom Widgets Reloaded",
                            "Scanned %APPDATA%\\Celestia-X1\\widgets.",
                        );
                        st.config.widgets.clone()
                    };
                    widgets_mgr.poll_providers(&wcfg);
                    dirty = true;
                }
                UiToCore::OpenWidgetsDir => {
                    widgets_mgr.open_widgets_folder();
                }
                UiToCore::SetClockStyle { style } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.widgets.clock_style = style;
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::SetWidgetStyle { target, style } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        match target.as_str() {
                            "media" => st.config.widgets.media_widget_style = style,
                            "system" => st.config.widgets.system_widget_style = style,
                            "surface" => st.config.widgets.widget_surface_mode = style,
                            "clock" => st.config.widgets.clock_style = style,
                            _ => {}
                        }
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::SetClockAutoPlace { enabled } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.widgets.clock_auto_place = enabled;
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::UpdateClockAnimConfig {
                    smooth,
                    duration_ms,
                    easing,
                    sensitivity_px,
                } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.widgets.clock_smooth_auto_place = smooth;
                        st.config.widgets.clock_auto_place_duration_ms =
                            duration_ms.clamp(120, 1500);
                        st.config.widgets.clock_auto_place_easing = easing;
                        st.config.widgets.clock_auto_place_sensitivity_px =
                            sensitivity_px.clamp(4, 120);
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::MoveRunningApp {
                    group_key,
                    target_key,
                } => {
                    let st = state.lock().unwrap();
                    if let Some(order) = running_apps::move_group(
                        &st.running_windows,
                        &st.config.widgets.running_app_order,
                        &group_key,
                        &target_key,
                    ) {
                        let mut cfg = st.config.clone();
                        drop(st);
                        cfg.widgets.running_app_order = order;
                        match cfg.save_atomic(&cfg_path) {
                            Ok(()) => {
                                state.lock().unwrap().config.widgets.running_app_order =
                                    cfg.widgets.running_app_order;
                                dirty = true;
                            }
                            Err(err) => {
                                report_error("Could not save running app order", err.into())
                            }
                        }
                    }
                }
                UiToCore::ActivateWindow { hwnd } => {
                    activate_or_toggle_window(hwnd);
                    running_apps::mark_windows_dirty();
                }
                UiToCore::CloseWindow { hwnd } => {
                    // Legacy clients only identify a window from the last published list.
                    let target = state
                        .lock()
                        .unwrap()
                        .running_windows
                        .iter()
                        .find(|w| w.hwnd == hwnd)
                        .cloned();
                    if let Some(w) = target {
                        if close_window(hwnd, w.pid, &w.exe_path, &w.process_created) {
                            running_apps::mark_windows_dirty();
                        }
                    }
                }
                UiToCore::CloseWindowChecked {
                    hwnd,
                    pid,
                    exe_path,
                    process_created,
                } => {
                    if close_window(hwnd, pid, &exe_path, &process_created) {
                        running_apps::mark_windows_dirty();
                    }
                }
                UiToCore::ActivateTrayApp { hwnd, pid: _ } => {
                    activate_or_toggle_window(hwnd);
                    running_apps::mark_windows_dirty();
                }
                UiToCore::TrayIconAction { id, button } => {
                    systray_mgr.trigger_action(&id, &button);
                }
                UiToCore::TogglePinTrayApp { app_key } => {
                    let key = app_key.trim().to_ascii_lowercase();
                    if !key.is_empty() {
                        let cfg_to_save = {
                            let mut st = state.lock().unwrap();
                            let list = &mut st.config.widgets.pinned_tray_apps;
                            if let Some(pos) =
                                list.iter().position(|k| k.eq_ignore_ascii_case(&key))
                            {
                                list.remove(pos);
                            } else {
                                list.push(key);
                            }
                            st.tray_apps =
                                systray_mgr.list_icons(&st.config.widgets.pinned_tray_apps);
                            st.config.clone()
                        };
                        let _ = cfg_to_save.save_atomic(&cfg_path);
                        dirty = true;
                    }
                }
                UiToCore::MovePinnedTrayApp { app_key, delta } => {
                    let key = app_key.trim().to_ascii_lowercase();
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        let list = &mut st.config.widgets.pinned_tray_apps;
                        if let Some(pos) = list.iter().position(|k| k.eq_ignore_ascii_case(&key)) {
                            let target = (pos as i32 + delta)
                                .clamp(0, list.len().saturating_sub(1) as i32)
                                as usize;
                            if target != pos {
                                let item = list.remove(pos);
                                list.insert(target, item);
                            }
                        }
                        st.tray_apps = systray_mgr.list_icons(&st.config.widgets.pinned_tray_apps);
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::RefreshTrayIcons => {
                    systray_mgr.request_refresh();
                }
                UiToCore::RefreshWeather => {
                    let loc = state
                        .lock()
                        .unwrap()
                        .config
                        .widgets
                        .weather_location
                        .clone();
                    weather_mgr.refresh(loc);
                }
                UiToCore::SetWeatherLocation { location } => {
                    let cleaned = location.trim().to_string();
                    if !cleaned.is_empty() {
                        let cfg_to_save = {
                            let mut st = state.lock().unwrap();
                            st.config.widgets.weather_location = cleaned.clone();
                            st.config.clone()
                        };
                        let _ = cfg_to_save.save_atomic(&cfg_path);
                        weather_mgr.refresh(cleaned);
                        dirty = true;
                    }
                }
                UiToCore::CycleCryptoCoin { delta } => {
                    crypto_mgr.cycle_coin(delta);
                    state.lock().unwrap().crypto = crypto_mgr.latest();
                    dirty = true;
                }
                UiToCore::SelectCryptoCoin { index } => {
                    crypto_mgr.select_coin(index);
                    state.lock().unwrap().crypto = crypto_mgr.latest();
                    dirty = true;
                }
                UiToCore::ToggleCryptoCurrency => {
                    let next_cur = crypto_mgr.toggle_currency();
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.widgets.crypto_currency = next_cur;
                        st.crypto = crypto_mgr.latest();
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::RequestCryptoChart { coin_id, days } => {
                    crypto_mgr.request_chart(coin_id, days);
                }
                UiToCore::RefreshCrypto => {
                    crypto_mgr.refresh();
                }
                UiToCore::AddCryptoCoin { coin } => {
                    if let Some(resolved_id) = crypto::resolve_coin_id(&coin) {
                        let (cfg_to_save, new_coins) = {
                            let mut st = state.lock().unwrap();
                            if !st
                                .config
                                .widgets
                                .crypto_coins
                                .iter()
                                .any(|c| c.eq_ignore_ascii_case(&resolved_id))
                            {
                                st.config.widgets.crypto_coins.push(resolved_id.clone());
                            }
                            (st.config.clone(), st.config.widgets.crypto_coins.clone())
                        };
                        let _ = cfg_to_save.save_atomic(&cfg_path);
                        crypto_mgr.set_coins(new_coins);
                        dirty = true;
                    }
                }
                UiToCore::RemoveCryptoCoin { coin_id } => {
                    let (cfg_to_save, new_coins) = {
                        let mut st = state.lock().unwrap();
                        if st.config.widgets.crypto_coins.len() > 1 {
                            st.config
                                .widgets
                                .crypto_coins
                                .retain(|c| !c.eq_ignore_ascii_case(&coin_id));
                        }
                        (st.config.clone(), st.config.widgets.crypto_coins.clone())
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    crypto_mgr.set_coins(new_coins);
                    dirty = true;
                }
                UiToCore::SetWidgetVisibility { key, visible } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.widgets.visibility.set_for_bar_id(&key, visible);
                        st.config.widgets.normalize_bar_layout();
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::SetBarWidgetSection { id, section } => {
                    if matches!(section.as_str(), "top" | "center" | "bottom") {
                        let cfg_to_save = {
                            let mut st = state.lock().unwrap();
                            st.config.widgets.normalize_bar_layout();
                            if let Some(pos) =
                                st.config.widgets.bar_layout.iter().position(|s| s.id == id)
                            {
                                let mut slot = st.config.widgets.bar_layout.remove(pos);
                                slot.section = section;
                                st.config.widgets.bar_layout.push(slot);
                            }
                            st.config.clone()
                        };
                        let _ = cfg_to_save.save_atomic(&cfg_path);
                        dirty = true;
                    }
                }
                UiToCore::ReorderBarWidget { id, target } => {
                    let mut config = state.lock().unwrap().config.clone();
                    if config.widgets.reorder_bar_widget(&id, &target) {
                        match config.save_atomic(&cfg_path) {
                            Ok(_) => {
                                state.lock().unwrap().config.widgets.bar_layout =
                                    config.widgets.bar_layout;
                                dirty = true;
                            }
                            Err(err) => eprintln!("Failed to save bar layout: {err}"),
                        }
                    }
                }
                UiToCore::MoveBarWidget { id, delta } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.widgets.normalize_bar_layout();
                        if let Some(sec) = st
                            .config
                            .widgets
                            .bar_layout
                            .iter()
                            .find(|s| s.id == id)
                            .map(|s| s.section.clone())
                        {
                            let same_sec_indices: Vec<usize> = st
                                .config
                                .widgets
                                .bar_layout
                                .iter()
                                .enumerate()
                                .filter(|(_, s)| s.section == sec)
                                .map(|(i, _)| i)
                                .collect();
                            if let Some(rel_pos) = same_sec_indices
                                .iter()
                                .position(|&idx| st.config.widgets.bar_layout[idx].id == id)
                            {
                                let target_rel = (rel_pos as i32 + delta)
                                    .clamp(0, same_sec_indices.len().saturating_sub(1) as i32)
                                    as usize;
                                if target_rel != rel_pos {
                                    let idx_a = same_sec_indices[rel_pos];
                                    let idx_b = same_sec_indices[target_rel];
                                    st.config.widgets.bar_layout.swap(idx_a, idx_b);
                                }
                            }
                        }
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::ResetBarLayout => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.widgets.visibility = Default::default();
                        st.config.widgets.bar_layout =
                            celestia_protocol::config::default_bar_layout();
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::OpenDrivePath { letter } => {
                    disks::open_drive_in_explorer(&letter);
                }
                UiToCore::SetPrimaryDiskDrive { letter } => {
                    let clean = letter
                        .trim()
                        .chars()
                        .next()
                        .filter(|c| c.is_ascii_alphabetic())
                        .map(|c| c.to_ascii_uppercase().to_string())
                        .unwrap_or_else(|| "C".into());
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.widgets.disk_primary_drive = clean;
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::ResetTrafficSession => {
                    perf_mon.sample_traffic();
                    last_traffic_tick = std::time::Instant::now();
                    if let Err(err) = perf_mon.reset_traffic_session() {
                        warn!(%err, "Could not reset Network Traffic session");
                        ipc.broadcast(&CoreToUi::Toast {
                            level: "error".into(),
                            message: "Could not save the reset. Network Traffic totals were kept."
                                .into(),
                        });
                    }
                    state.lock().unwrap().traffic = perf_mon.latest_traffic();
                    dirty = true;
                }
                UiToCore::WatchInternetUsage { days } => {
                    usage_days = if matches!(days, 7 | 30 | 90) { days } else { 0 };
                    last_usage = None;
                    usage_refresh = usage_days != 0;
                }
                UiToCore::ClearUsageHistory { request_id } => {
                    let result = perf_mon.clear_usage_history();
                    if let Err(err) = &result {
                        warn!(%err, "Could not clear Internet Usage history");
                    } else {
                        last_usage = None;
                        usage_refresh = true;
                    }
                    ipc.broadcast(&CoreToUi::ClearUsageResult {
                        request_id,
                        success: result.is_ok(),
                    });
                }
                UiToCore::SelectLyricsSource {
                    track_key,
                    source_id,
                } => {
                    let media_now = { state.lock().unwrap().media.clone() };
                    if media_now.has_media && state.lock().unwrap().lyrics.track_key == track_key {
                        lyrics_mgr.select_source(&track_key, &source_id);
                    }
                    let lyrics_now = lyrics_mgr.resolve(&media_now);
                    state.lock().unwrap().lyrics = lyrics_now;
                    dirty = true;
                }
                UiToCore::RefreshLyrics => {
                    lyrics_mgr.force_refresh_current();
                }
                UiToCore::ClearLyricsCache => {
                    lyrics_mgr.clear_cache();
                    let media_now = { state.lock().unwrap().media.clone() };
                    state.lock().unwrap().lyrics = lyrics_mgr.resolve(&media_now);
                    dirty = true;
                }
                UiToCore::OpenManualLyricsDir => {
                    lyrics_mgr.open_manual_dir();
                }
                UiToCore::ImportManualLyrics { file_path } => {
                    match lyrics_mgr.import_manual_lrc(&file_path) {
                        Ok(_) => {
                            ipc.broadcast(&CoreToUi::Toast {
                                level: "info".into(),
                                message: "Manual .lrc imported & prioritized".into(),
                            });
                        }
                        Err(e) => {
                            ipc.broadcast(&CoreToUi::Toast {
                                level: "error".into(),
                                message: format!("Import .lrc gagal: {e}"),
                            });
                        }
                    }
                    let media_now = { state.lock().unwrap().media.clone() };
                    state.lock().unwrap().lyrics = lyrics_mgr.resolve(&media_now);
                    dirty = true;
                }
                UiToCore::DeleteManualLyrics => {
                    if lyrics_mgr.delete_manual_lrc() {
                        ipc.broadcast(&CoreToUi::Toast {
                            level: "info".into(),
                            message: "Manual .lrc dihapus".into(),
                        });
                    }
                    let media_now = { state.lock().unwrap().media.clone() };
                    state.lock().unwrap().lyrics = lyrics_mgr.resolve(&media_now);
                    dirty = true;
                }
                UiToCore::UpdateLyricsConfig { lyrics } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.widgets.lyrics = lyrics.clone();
                        st.config.clone()
                    };
                    lyrics_mgr.update_settings(
                        lyrics.cache_enabled,
                        lyrics.whitelist,
                        lyrics.language_mode,
                        lyrics.karaoke_offset_ms,
                        lyrics.karaoke_max_line_ms,
                    );
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    let media_now = { state.lock().unwrap().media.clone() };
                    state.lock().unwrap().lyrics = lyrics_mgr.resolve(&media_now);
                    dirty = true;
                }
                UiToCore::SetMicVolume { percent } => {
                    pending_set_mic = Some(percent);
                }
                UiToCore::ToggleMicMute => {
                    let (vol, muted) = controls.toggle_mic_mute();
                    {
                        let mut st = state.lock().unwrap();
                        st.controls.mic_volume_percent = vol;
                        st.controls.mic_muted = muted;
                    }
                    if !controls.dnd_enabled() && !controls_visible {
                        ipc.broadcast(&CoreToUi::ShowOsd {
                            kind: "mic".into(),
                            value: vol,
                            muted,
                            label: if muted {
                                "Muted".into()
                            } else {
                                format!("{vol}%")
                            },
                        });
                    }
                    dirty = true;
                }
                UiToCore::SetDefaultAudioDevice {
                    device_id,
                    is_input: _,
                } => {
                    controls.set_default_audio_device(&device_id);
                    sys_providers.invalidate_audio_endpoint();
                    let sys = sys_providers.sample_telemetry();
                    last_vol = sys.volume_percent;
                    last_muted = sys.muted;
                    {
                        let mut st = state.lock().unwrap();
                        st.system = sys;
                        st.controls = controls.sample_state(true, conn_mgr.latest());
                    }
                    dirty = true;
                }
                UiToCore::ClearNotifications => {
                    let mut st = state.lock().unwrap();
                    if notif_mgr.dismiss(st.notifications.iter().map(|n| n.id).collect()) {
                        st.clear_notifications();
                        dirty = true;
                    }
                }
                UiToCore::DismissNotification { id } => {
                    let mut st = state.lock().unwrap();
                    if st.notifications.iter().any(|n| n.id == id) && notif_mgr.dismiss(vec![id]) {
                        st.notifications.retain(|n| n.id != id);
                        dirty = true;
                    }
                }
                UiToCore::ActivateNotification { id } => {
                    notif_mgr.activate(id);
                }
                UiToCore::ReplyNotification {
                    id,
                    input_id,
                    text,
                    arguments,
                } => {
                    notif_mgr.reply(id, input_id, text, arguments);
                }
                UiToCore::ActionNotification {
                    id,
                    arguments,
                    activation_type,
                } => {
                    notif_mgr.invoke_action(id, arguments, activation_type);
                }
                UiToCore::RefreshNotifications => {
                    notif_mgr.refresh();
                }
                UiToCore::LaunchLaunchpadApp { path } => {
                    if let Err(err) = launchpad_mgr.launch_path(&path) {
                        report_error("Cannot launch shortcut", err);
                    }
                }
                UiToCore::AddLaunchpadApp {
                    title,
                    path,
                    icon,
                    group,
                } => {
                    if let Err(err) = launchpad_mgr.add_item(title, path, icon, group) {
                        report_error("Cannot add shortcut", err);
                        continue;
                    }
                    state.lock().unwrap().launchpad_apps = launchpad_mgr.list();
                    dirty = true;
                }
                UiToCore::UpdateLaunchpadApp {
                    id,
                    title,
                    path,
                    icon,
                    group,
                } => {
                    if let Err(err) = launchpad_mgr.update_item(id, title, path, icon, group) {
                        report_error("Cannot update shortcut", err);
                        continue;
                    }
                    state.lock().unwrap().launchpad_apps = launchpad_mgr.list();
                    dirty = true;
                }
                UiToCore::ImportYasbLaunchpad => {
                    let count = match launchpad_mgr.import_from_yasb() {
                        Ok(count) => count,
                        Err(err) => {
                            report_error("Cannot import shortcuts", err);
                            continue;
                        }
                    };
                    state.lock().unwrap().launchpad_apps = launchpad_mgr.list();
                    ipc.broadcast(&CoreToUi::Toast {
                        level: "info".into(),
                        message: if count > 0 {
                            format!("Imported {count} shortcuts from YASB Launchpad")
                        } else {
                            "No new shortcuts to import".into()
                        },
                    });
                    dirty = true;
                }
                UiToCore::MoveLaunchpadApp { ids } => {
                    if let Err(err) = launchpad_mgr.move_item(&ids) {
                        report_error("Cannot reorder shortcuts", err);
                        continue;
                    }
                    state.lock().unwrap().launchpad_apps = launchpad_mgr.list();
                    dirty = true;
                }
                UiToCore::RemoveLaunchpadApp { id } => {
                    if let Err(err) = launchpad_mgr.remove_item(id) {
                        report_error("Cannot remove shortcut", err);
                        continue;
                    }
                    state.lock().unwrap().launchpad_apps = launchpad_mgr.list();
                    dirty = true;
                }
                UiToCore::OpenLaunchpadDir => {
                    if let Err(err) = launchpad_mgr.open_dir() {
                        report_error("Cannot open Launchpad folder", err);
                    }
                }
                UiToCore::UpdateVisualizerConfig { visualizer } => {
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.visualizer = visualizer;
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::UpdateHotkeysConfig { hotkeys } => {
                    let (cfg_to_save, is_repl) = {
                        let mut st = state.lock().unwrap();
                        st.config.hotkeys = hotkeys.clone();
                        (
                            st.config.clone(),
                            st.config.mode == ShellMode::SoftReplacement,
                        )
                    };
                    hotkey_guard.reload(hotkeys, is_repl);
                    state.lock().unwrap().hotkey_statuses = hotkey_guard.statuses();
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::SetWallpaperFolder { folder } => {
                    wallpaper_mgr.set_folder(folder.clone());
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.wallpaper.folder = wallpaper_mgr.state().folder;
                        st.wallpapers = wallpaper_mgr.state();
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::SelectWallpaper { path } => {
                    if wallpaper_mgr.select(&path) {
                        let (cfg_to_save, theme_cfg) = {
                            let mut st = state.lock().unwrap();
                            st.config.wallpaper.current_path = path;
                            st.wallpapers = wallpaper_mgr.state();
                            (st.config.clone(), st.config.theme.clone())
                        };
                        let _ = cfg_to_save.save_atomic(&cfg_path);
                        trigger_palette_async(&mut wp_theme, &theme_cfg, true, &pal_tx);
                        dirty = true;
                    }
                }
                UiToCore::CycleWallpaper { delta } => {
                    if let Some(applied) = wallpaper_mgr.cycle(delta) {
                        let (cfg_to_save, theme_cfg) = {
                            let mut st = state.lock().unwrap();
                            st.config.wallpaper.current_path = applied;
                            st.wallpapers = wallpaper_mgr.state();
                            (st.config.clone(), st.config.theme.clone())
                        };
                        let _ = cfg_to_save.save_atomic(&cfg_path);
                        trigger_palette_async(&mut wp_theme, &theme_cfg, true, &pal_tx);
                        dirty = true;
                    }
                }
                UiToCore::RandomWallpaper => {
                    if let Some(applied) = wallpaper_mgr.random() {
                        let (cfg_to_save, theme_cfg) = {
                            let mut st = state.lock().unwrap();
                            st.config.wallpaper.current_path = applied;
                            st.wallpapers = wallpaper_mgr.state();
                            (st.config.clone(), st.config.theme.clone())
                        };
                        let _ = cfg_to_save.save_atomic(&cfg_path);
                        trigger_palette_async(&mut wp_theme, &theme_cfg, true, &pal_tx);
                        dirty = true;
                    }
                }
                UiToCore::UpdateWallpaperConfig { wallpaper } => {
                    if wallpaper.folder != wallpaper_mgr.state().folder {
                        wallpaper_mgr.set_folder(wallpaper.folder.clone());
                    }
                    let cfg_to_save = {
                        let mut st = state.lock().unwrap();
                        st.config.wallpaper = wallpaper;
                        st.wallpapers = wallpaper_mgr.state();
                        st.config.clone()
                    };
                    let _ = cfg_to_save.save_atomic(&cfg_path);
                    dirty = true;
                }
                UiToCore::RefreshWallpapers => {
                    wallpaper_mgr.rescan();
                    state.lock().unwrap().wallpapers = wallpaper_mgr.state();
                    dirty = true;
                }
                UiToCore::OpenSystemSettings { uri } => {
                    if let Err(err) = launcher::shell_launch(&uri, false) {
                        report_error("Cannot open system settings", err);
                    }
                }
                UiToCore::SearchApps { query } => {
                    latest_app_query = query.clone();
                    if is_file_search_query(&query) {
                        let _ = file_search_tx.send(query);
                    } else {
                        let items = app_indexer.search(&query, 8);
                        ipc.broadcast(&CoreToUi::LauncherResults { query, items });
                    }
                }
                UiToCore::RefreshApps => {
                    if app_refresh.is_some() {
                        ipc.broadcast(&CoreToUi::AppIndexStatus {
                            refreshing: true,
                            error: String::new(),
                        });
                        continue;
                    }
                    match AppIndexer::start_refresh() {
                        Ok(rx) => {
                            app_refresh = Some(rx);
                            ipc.broadcast(&CoreToUi::AppIndexStatus {
                                refreshing: true,
                                error: String::new(),
                            });
                        }
                        Err(err) => ipc.broadcast(&CoreToUi::AppIndexStatus {
                            refreshing: false,
                            error: format!("Could not start app refresh: {err}"),
                        }),
                    }
                }
                UiToCore::LaunchApp { path } => {
                    if let Err(err) = app_indexer.launch(&path) {
                        report_error("Cannot launch application", err);
                    }
                }
                UiToCore::LaunchAppAdmin { path } => {
                    if let Err(err) = app_indexer.launch_as_admin(&path) {
                        report_error("Cannot run as administrator", err);
                    }
                }
                UiToCore::OpenFileLocation { path } => {
                    if let Err(err) = app_indexer.open_file_location(&path) {
                        report_error("Cannot open file location", err);
                    }
                }
                UiToCore::CopyFilePath { path } => {
                    if let Err(err) = app_indexer.copy_file_path(&path) {
                        report_error("Cannot copy file path", err);
                    }
                }
                UiToCore::CopyFile { path } => {
                    if let Err(err) = app_indexer.copy_file(&path) {
                        report_error("Cannot copy file", err);
                    }
                }
                UiToCore::MediaAction { action } => {
                    media_ctrl.perform_action(&action);
                    let media_now = media_ctrl.sample();
                    let lyrics_now = lyrics_mgr.resolve(&media_now);
                    let mut st = state.lock().unwrap();
                    st.media = media_now;
                    st.lyrics = lyrics_now;
                    dirty = true;
                }
                UiToCore::MediaSeek { position_ms } => {
                    media_ctrl.seek(position_ms);
                    let media_now = media_ctrl.sample();
                    let lyrics_now = lyrics_mgr.resolve(&media_now);
                    let mut st = state.lock().unwrap();
                    st.media = media_now;
                    st.lyrics = lyrics_now;
                    dirty = true;
                }
                UiToCore::SetDashboardOpen { open } => {
                    dashboard_open = open;
                    audio_viz.set_enabled(dashboard_open && dashboard_tab == 0);
                    if dashboard_open {
                        let mut st = state.lock().unwrap();
                        if dashboard_tab == 0 {
                            st.running_audio_apps = list_all_running_audio_apps();
                        } else if dashboard_tab == 1 {
                            st.perf = perf_mon.sample();
                        }
                        dirty = true;
                    }
                }
                UiToCore::SetDashboardTab { tab } => {
                    dashboard_tab = tab;
                    audio_viz.set_enabled(dashboard_open && dashboard_tab == 0);
                    if dashboard_open {
                        let mut st = state.lock().unwrap();
                        if dashboard_tab == 0 {
                            st.running_audio_apps = list_all_running_audio_apps();
                        } else if dashboard_tab == 1 {
                            st.perf = perf_mon.sample();
                        }
                        dirty = true;
                    }
                }
                UiToCore::SetPopoutState { open, section } => {
                    popout_open = open;
                    popout_section = section.clone();
                    if popout_open && popout_section == "controls" {
                        conn_mgr.request_refresh();
                        state.lock().unwrap().controls =
                            controls.sample_state(true, conn_mgr.latest());
                        dirty = true;
                    } else if popout_open && popout_section == "tray" {
                        let mut st = state.lock().unwrap();
                        st.tray_apps = systray_mgr.list_icons(&st.config.widgets.pinned_tray_apps);
                        dirty = true;
                    } else if popout_open && popout_section == "crypto" {
                        let cur_crypto = crypto_mgr.latest();
                        if let Some(coin) = cur_crypto.coins.get(cur_crypto.selected_index) {
                            crypto_mgr.request_chart(coin.id.clone(), cur_crypto.chart_days);
                        }
                    } else if popout_open && popout_section == "disk" {
                        let _ = disk_scan_tx.try_send(());
                    } else if popout_open && popout_section == "notifs" {
                        notif_mgr.refresh();
                    } else if popout_open && popout_section == "wallpaper" {
                        wallpaper_mgr.rescan();
                        state.lock().unwrap().wallpapers = wallpaper_mgr.state();
                        dirty = true;
                    } else if popout_open && popout_section == "settings" {
                        audio_viz.set_enabled(true);
                    }
                    if !popout_open && !(dashboard_open && dashboard_tab == 0) {
                        audio_viz.set_enabled(false);
                    }
                }
                UiToCore::RefreshWallpaperTheme => {
                    let theme_cfg = state.lock().unwrap().config.theme.clone();
                    trigger_palette_async(&mut wp_theme, &theme_cfg, true, &pal_tx);
                }
                UiToCore::ReloadConfig => {
                    if let Ok((new_cfg, warn_msg)) = ShellConfig::load_or_create(&cfg_path) {
                        trigger_palette_async(&mut wp_theme, &new_cfg.theme, true, &pal_tx);
                        let previous_mode = state.lock().unwrap().config.mode;
                        if new_cfg.mode != previous_mode {
                            apply_mode(&mut taskbar_guard, &state, new_cfg.mode, &ipc);
                        }
                        let effective_mode = state.lock().unwrap().config.mode;
                        let mut new_cfg = new_cfg;
                        new_cfg.mode = effective_mode;
                        hotkey_guard.reload(
                            new_cfg.hotkeys.clone(),
                            effective_mode == ShellMode::SoftReplacement,
                        );
                        lyrics_mgr.update_settings(
                            new_cfg.widgets.lyrics.cache_enabled,
                            new_cfg.widgets.lyrics.whitelist.clone(),
                            new_cfg.widgets.lyrics.language_mode.clone(),
                            new_cfg.widgets.lyrics.karaoke_offset_ms,
                            new_cfg.widgets.lyrics.karaoke_max_line_ms,
                        );
                        let mut st = state.lock().unwrap();
                        st.update_config(new_cfg, warn_msg);
                        st.hotkey_statuses = hotkey_guard.statuses();
                        st.watchdog_active = taskbar_guard.watchdog_running();
                        st.taskbar_hidden = taskbar_guard.is_hidden();
                        st.lyrics = lyrics_mgr.resolve(&st.media);
                        st.push_notification(
                            "Config",
                            "Configuration Reloaded",
                            "config.toml applied live.",
                        );
                        dirty = true;
                    }
                }
                UiToCore::PowerAction { action } => {
                    if action == "restart" || action == "shutdown" {
                        perf_mon.sample_traffic();
                        perf_mon.flush_traffic();
                        if let Err(err) = taskbar_guard.disable_soft_replacement() {
                            error!(%err, "Taskbar recovery failed before the power action");
                        }
                        controls.execute_power_action(&action);
                        running.store(false, Ordering::SeqCst);
                    } else {
                        controls.execute_power_action(&action);
                    }
                }
                UiToCore::TriggerRescue => {
                    info!("User triggered emergency rescue from UI");
                    let rescue_exe = TaskbarGuard::resolve_sibling_exe("celestia-rescue.exe");
                    if rescue_exe.exists() {
                        let _ = Command::new(rescue_exe).spawn();
                    }
                    running.store(false, Ordering::SeqCst);
                }
                UiToCore::RestartShell => {
                    info!("Restart requested by UI");
                    restart_requested = true;
                    running.store(false, Ordering::SeqCst);
                }
                UiToCore::QuitShell => {
                    info!("Quit requested by UI");
                    running.store(false, Ordering::SeqCst);
                }
            }
            if !running.load(Ordering::Relaxed) {
                break 'core;
            }
        }

        // Apply coalesced slider values immediately (<1ms, zero OSD blinking while controls popout open)
        if let Some(percent) = pending_set_vol {
            let (vol, muted) = sys_providers.set_volume_percent(percent);
            last_vol = vol;
            last_muted = muted;
            {
                let mut st = state.lock().unwrap();
                st.system.volume_percent = vol;
                st.system.muted = muted;
            }
            if !controls.dnd_enabled() && !controls_visible {
                ipc.broadcast(&CoreToUi::ShowOsd {
                    kind: "volume".into(),
                    value: last_vol,
                    muted: last_muted,
                    label: if last_muted {
                        "Muted".into()
                    } else {
                        format!("{last_vol}%")
                    },
                });
            }
            dirty = true;
        }
        if let Some(percent) = pending_set_bright {
            let applied = controls.set_brightness(percent);
            state.lock().unwrap().controls.brightness_percent = applied;
            if !controls.dnd_enabled() && !controls_visible {
                ipc.broadcast(&CoreToUi::ShowOsd {
                    kind: "brightness".into(),
                    value: applied,
                    muted: false,
                    label: format!("{applied}%"),
                });
            }
            dirty = true;
        }
        if let Some(percent) = pending_set_mic {
            let (vol, muted) = controls.set_mic_volume(percent);
            let effective_muted = muted || vol == 0;
            {
                let mut st = state.lock().unwrap();
                st.controls.mic_volume_percent = vol;
                st.controls.mic_muted = muted;
            }
            if !controls.dnd_enabled() && !controls_visible {
                ipc.broadcast(&CoreToUi::ShowOsd {
                    kind: "mic".into(),
                    value: vol,
                    muted: effective_muted,
                    label: if effective_muted {
                        "Muted".into()
                    } else {
                        format!("{vol}%")
                    },
                });
            }
            dirty = true;
        }

        // 2b. Ultra-fast Event-Driven Fullscreen & D3D Game Check (~5us Win32 rect probe!):
        // Reacts within ~120ms on enter and <30ms on exit (even during Gaming Low-Usage Mode!)
        // so hiding/showing the bar on fullscreen YouTube/games feels completely instantaneous!
        let fs_event = running_apps::take_fs_dirty();
        let fs_poll_ms = if gaming_mode_active { 140 } else { 250 };
        if fs_event || last_fs_tick.elapsed() >= Duration::from_millis(fs_poll_ms) {
            last_fs_tick = std::time::Instant::now();
            let (raw_fs_active, max_active, exclusive) =
                sys_providers.sample_window_modes(!dashboard_open && !popout_open);
            // Only bypass Win-key takeover for true exclusive D3D games (NEVER fullscreen browser videos!)
            hotkey_guard.set_fullscreen_game(exclusive);
            systray_mgr.set_notification_context(raw_fs_active, controls.dnd_enabled());
            let mut st = state.lock().unwrap();
            let next_gaming =
                raw_fs_active && st.config.gaming_low_usage && !dashboard_open && !popout_open;
            gaming_mode_active = next_gaming;
            if st.fullscreen_active != raw_fs_active
                || st.maximized_active != max_active
                || st.gaming_mode_active != next_gaming
            {
                st.fullscreen_active = raw_fs_active;
                st.maximized_active = max_active;
                st.gaming_mode_active = next_gaming;
                dirty = true;
            }
        }

        // Media position and lyric progress stay responsive while playing; throttle when idle.
        let media_active_now = {
            let st = state.lock().unwrap();
            st.media.has_media && st.media.is_playing
        };
        let media_lyrics_interval_ms = if gaming_mode_active {
            if media_active_now {
                200
            } else {
                800
            }
        } else if media_active_now {
            100
        } else {
            450
        };
        if last_media_lyrics_tick.elapsed() >= Duration::from_millis(media_lyrics_interval_ms) {
            last_media_lyrics_tick = std::time::Instant::now();
            let media_info = media_ctrl.sample();
            let refresh_lyrics = {
                let st = state.lock().unwrap();
                last_lyrics_content_tick.elapsed() >= Duration::from_secs(1)
                    || st.media.has_media != media_info.has_media
                    || st.media.app_id != media_info.app_id
                    || st.media.app_name != media_info.app_name
                    || st.media.title != media_info.title
                    || st.media.artist != media_info.artist
                    || st.media.duration_ms != media_info.duration_ms
            };
            let lyrics_info = if refresh_lyrics {
                last_lyrics_content_tick = std::time::Instant::now();
                Some(lyrics_mgr.resolve(&media_info))
            } else {
                None
            };

            let send_update = {
                let mut st = state.lock().unwrap();
                let mut changed = st.media != media_info;
                if let Some(lyrics_info) = lyrics_info {
                    let old = &st.lyrics;
                    changed |= LyricsProgress::from(old) != LyricsProgress::from(&lyrics_info);
                    dirty |= old.has_lyrics != lyrics_info.has_lyrics
                        || old.source_id != lyrics_info.source_id
                        || old.source != lyrics_info.source
                        || old.origin != lyrics_info.origin
                        || old.has_manual_file != lyrics_info.has_manual_file
                        || old.manual_dir != lyrics_info.manual_dir
                        || old.cache_entries_count != lyrics_info.cache_entries_count
                        || old.status_note != lyrics_info.status_note
                        || old.available_sources != lyrics_info.available_sources
                        || old.lines != lyrics_info.lines;
                    st.lyrics = lyrics_info;
                } else if changed {
                    lyrics_mgr.update_progress(&media_info, &mut st.lyrics);
                }
                if changed {
                    st.media = media_info;
                    let msg = CoreToUi::MediaLyricsUpdate {
                        media: Cow::Borrowed(&st.media),
                        lyrics: LyricsProgress::from(&st.lyrics),
                    };
                    encode_line(&mut update_line, &msg).is_ok()
                } else {
                    false
                }
            };
            if send_update {
                ipc.broadcast_raw(&update_line);
            }
        }

        // 3. Adaptive system telemetry tick: 500ms normal, 1500ms in gaming mode.
        let fast_interval_ms = if gaming_mode_active { 1500 } else { 500 };
        if last_fast_tick.elapsed() >= Duration::from_millis(fast_interval_ms) {
            last_fast_tick = std::time::Instant::now();
            let bottom_reserved = {
                let st = state.lock().unwrap();
                let bar = &st.config.bar;
                bar.enabled
                    && bar.reserve_work_area
                    && bar.position == celestia_protocol::config::BarPosition::Bottom
            };
            if awaiting_bar.is_some_and(|start| start.elapsed() >= Duration::from_secs(4)) {
                awaiting_bar = None;
            }
            taskbar_guard.refresh_hidden(bottom_reserved, awaiting_bar.is_none());

            let sys = sys_providers.sample_telemetry();

            if sys.volume_percent != last_vol || sys.muted != last_muted {
                last_vol = sys.volume_percent;
                last_muted = sys.muted;
                if !controls.dnd_enabled() && !controls_visible {
                    ipc.broadcast(&CoreToUi::ShowOsd {
                        kind: "volume".into(),
                        value: last_vol,
                        muted: last_muted,
                        label: if last_muted {
                            "Muted".into()
                        } else {
                            format!("{last_vol}%")
                        },
                    });
                }
            }

            {
                let mut st = state.lock().unwrap();
                if st.system != sys {
                    st.system = sys;
                    dirty = true;
                }
                let (supported, percent) = controls.brightness_state();
                if (
                    st.controls.brightness_supported,
                    st.controls.brightness_percent,
                ) != (supported, percent)
                {
                    st.controls.brightness_supported = supported;
                    st.controls.brightness_percent = percent;
                    dirty = true;
                }
            }
        }

        // 3a. Event-Driven Window / Desktop / Tray Sync (YASB-style SetWinEventHook!):
        // Reacts within ~150ms when any window opens/closes/minimizes/focuses, and uses 0% CPU when idle
        // (with a 5s safety fallback for external virtual desktop changes).
        let win_min_gap_ms = if gaming_mode_active { 1500 } else { 150 };
        let win_fallback_secs = if gaming_mode_active { 10 } else { 5 };
        // Keep close/destroy events pending until the next eligible refresh.
        let win_event_fired = last_window_tick.elapsed() >= Duration::from_millis(win_min_gap_ms)
            && running_apps::take_windows_dirty();
        if win_event_fired {
            last_window_tick = std::time::Instant::now();
            let _ = window_scan_tx.try_send(());
        }
        if last_fallback_win_sync.elapsed() >= Duration::from_secs(win_fallback_secs) {
            last_fallback_win_sync = std::time::Instant::now();
            let desktops = vd_ctrl.list_desktops();
            let _ = window_scan_tx.try_send(());
            let tray_due = last_tray_sync.elapsed() >= Duration::from_secs(4);
            let mut st = state.lock().unwrap();
            dirty |= apply_scan(&mut st.desktops, desktops);
            if tray_due {
                last_tray_sync = std::time::Instant::now();
                let icons = systray_mgr.list_icons(&st.config.widgets.pinned_tray_apps);
                dirty |= apply_scan(&mut st.tray_apps, icons);
            }
        }

        let traffic_interval = if gaming_mode_active {
            60_000
        } else if (dashboard_open && dashboard_tab == 1)
            || widgets_mgr.is_system_widget_enabled(&state.lock().unwrap().config.widgets)
            || state.lock().unwrap().config.widgets.visibility.show_traffic
            || (popout_open && popout_section == "traffic")
        {
            1500
        } else {
            15_000
        };
        if last_traffic_tick.elapsed() >= Duration::from_millis(traffic_interval) {
            last_traffic_tick = std::time::Instant::now();
            let traffic = perf_mon.sample_traffic();
            perf_mon.usage.sync_apps(gaming_mode_active);
            let perf_visible = (dashboard_open && dashboard_tab == 1)
                || widgets_mgr.is_system_widget_enabled(&state.lock().unwrap().config.widgets);
            let traffic_visible = traffic_interval == 1500;
            if perf_visible || traffic_visible {
                let perf = if perf_visible {
                    perf_mon.sample()
                } else {
                    perf_mon.latest()
                };
                let encoded = {
                    let mut st = state.lock().unwrap();
                    if perf_visible {
                        st.perf = perf;
                    }
                    st.traffic = traffic;
                    encode_line(
                        &mut update_line,
                        &CoreToUi::PerfUpdate {
                            perf: Cow::Borrowed(&st.perf),
                            traffic: Cow::Borrowed(&st.traffic),
                        },
                    )
                };
                if encoded.is_ok() {
                    ipc.broadcast_raw(&update_line);
                }
            }
        }
        let usage_interval = if gaming_mode_active { 60 } else { 5 };
        if usage_days != 0
            && (usage_refresh || last_usage_update.elapsed() >= Duration::from_secs(usage_interval))
        {
            usage_refresh = false;
            last_usage_update = std::time::Instant::now();
            let buckets = perf_mon.usage.buckets(usage_days);
            let connection = internet_usage::default_connection();
            let storage_error = perf_mon.usage.storage_error;
            let apps = (last_usage.is_none() || perf_mon.usage.apps.changed)
                .then(|| perf_mon.usage.app_rows(usage_days));
            let app_status = perf_mon.usage.apps.status;
            let current = (buckets, connection, storage_error, app_status);
            if apps.is_some() || last_usage.as_ref() != Some(&current) {
                ipc.broadcast(&CoreToUi::InternetUsage {
                    days: usage_days,
                    buckets: current.0.clone(),
                    connection: current.1.clone(),
                    storage_error,
                    apps,
                    app_status: app_status.into(),
                });
                perf_mon.usage.apps.changed = false;
                last_usage = Some(current);
            }
        }
        if !gaming_mode_active
            && (dashboard_open || controls_visible)
            && last_perf_tick.elapsed() >= Duration::from_millis(1500)
        {
            last_perf_tick = std::time::Instant::now();
            if dashboard_open && dashboard_tab == 0 {
                let apps = list_all_running_audio_apps();
                dirty |= apply_scan(&mut state.lock().unwrap().running_audio_apps, apps);
            }
            if controls_visible {
                state.lock().unwrap().controls = controls.sample_state(true, conn_mgr.latest());
                dirty = true;
            }
        }

        // 3c. Scheduled Calendar Reminder check (runs every 3s even in gaming mode; O(N) in-memory check)
        if last_calendar_tick.elapsed() >= Duration::from_secs(3) {
            last_calendar_tick = std::time::Instant::now();
            let now_local = chrono::Local::now();
            let today_ymd = now_local.format("%Y-%m-%d").to_string();
            let now_hm = now_local.format("%H:%M").to_string();
            let due = cal_store.take_due_reminders(&today_ymd, &now_hm);
            if !due.is_empty() {
                let (dnd_on, sound) = {
                    let mut st = state.lock().unwrap();
                    st.calendar_events = cal_store.list();
                    for ev in &due {
                        st.push_notification(
                            "Calendar Reminder",
                            &ev.title,
                            &format!("{} • {}", ev.date, ev.time_hm),
                        );
                    }
                    (
                        st.controls.dnd_enabled,
                        st.config.presentation.reminder_sound.clone(),
                    )
                };
                if !dnd_on {
                    calendar_store::play_reminder_sound(&sound);
                }
                dirty = true;
            }
        }

        // 4. Slow 3s tick (auto-paused during Gaming Low-Usage Mode so games get 100% CPU/GPU)
        if !gaming_mode_active && last_slow_tick.elapsed() >= Duration::from_secs(3) {
            last_slow_tick = std::time::Instant::now();
            let wp_interval = state.lock().unwrap().config.wallpaper.auto_interval_mins;
            let rotated = wallpaper_mgr.tick_auto_rotate(wp_interval);
            let force_palette = rotated.is_some();
            if let Some(applied) = rotated {
                let cfg_to_save = {
                    let mut st = state.lock().unwrap();
                    st.config.wallpaper.current_path = applied;
                    st.wallpapers = wallpaper_mgr.state();
                    st.config.clone()
                };
                let _ = cfg_to_save.save_atomic(&cfg_path);
                dirty = true;
            }
            let st = state.lock().unwrap();
            trigger_palette_async(&mut wp_theme, &st.config.theme, force_palette, &pal_tx);
            widgets_mgr.poll_providers(&st.config.widgets);
            if st.config.widgets.visibility.show_disk {
                let _ = disk_scan_tx.try_send(());
            }
        }

        if dirty {
            send_snapshot(force_snapshot);
        }

        // Wait on IPC command channel with bounded timeout so UI clicks react in 0ms
        // while idle background wakeups stay minimal.
        let sleep_ms = if gaming_mode_active {
            90
        } else if media_active_now {
            40
        } else {
            75
        };
        queued_cmd = cmd_rx.recv_timeout(Duration::from_millis(sleep_ms)).ok();
    }

    info!("Shutting down {APP_NAME} cleanly...");
    lifecycle_mark(if restart_requested {
        "restart"
    } else {
        "shutdown"
    });
    drop(hotkey_guard);
    // Explorer may show the taskbar during ABM_REMOVE. Let it stay visible during Qt cleanup.
    taskbar_guard.stop_winevent_guard();
    // Retire the proxy before the UI releases its AppBar and Explorer restores the taskbar.
    drop(systray_mgr);
    lifecycle_mark("tray closed");
    ipc.broadcast(&CoreToUi::Shutdown);
    perf_mon.sample_traffic();
    perf_mon
        .usage
        .finish_apps(restart_requested && session_end_ack.is_none());
    perf_mon.flush_traffic();
    let ending_windows_session = session_end_ack.or_else(|| session_end_rx.try_recv().ok());
    lifecycle_mark("traffic saved");
    audio_viz.set_enabled(false);
    ui_supervisor.finish_shutdown();
    lifecycle_mark("UI stopped");
    ipc_running.store(false, Ordering::SeqCst);
    let taskbar_restored = taskbar_guard.disable_soft_replacement();
    taskbar::finish_work_area_notifications();
    unsafe {
        let _ = CloseHandle(shutdown_event);
    }
    if let Some(ack) = &ending_windows_session {
        let _ = ack.try_send(());
    }
    taskbar_restored?;
    lifecycle_mark("exit");
    drop(_instance_guard);
    if restart_requested && ending_windows_session.is_none() {
        if let Ok(exe_path) = env::current_exe() {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let forward_args: Vec<String> = env::args().skip(1).collect();
            let mut cmd = Command::new(&exe_path);
            cmd.args(&forward_args).creation_flags(CREATE_NO_WINDOW);
            if let Some(dir) = exe_path.parent() {
                cmd.current_dir(dir);
            }
            if let Err(err) = cmd.spawn() {
                error!("Failed to respawn {APP_NAME} during restart: {err}");
            } else {
                info!("Spawned fresh {APP_NAME} instance for clean restart.");
            }
        }
    }
    info!("{APP_NAME} exited safely.");
    Ok(())
}

fn apply_mode(
    taskbar_guard: &mut TaskbarGuard,
    state: &Arc<Mutex<CoreState>>,
    target_mode: ShellMode,
    ipc: &Arc<IpcHub>,
) {
    match target_mode {
        ShellMode::SafeCompanion => {
            let restored = taskbar_guard.disable_soft_replacement();
            let mut st = state.lock().unwrap();
            st.set_mode(ShellMode::SafeCompanion);
            ipc.broadcast(&CoreToUi::Toast {
                level: if restored.is_ok() { "info" } else { "error" }.into(),
                message: restored
                    .map(|_| "Mode 1 (Safe Companion): Taskbar Windows aktif".into())
                    .unwrap_or_else(|err| err.to_string()),
            });
        }
        ShellMode::SoftReplacement => match taskbar_guard.enable_soft_replacement() {
            Ok(()) => {
                let mut st = state.lock().unwrap();
                st.set_mode(ShellMode::SoftReplacement);
                ipc.broadcast(&CoreToUi::Toast {
                    level: "info".into(),
                    message: "Mode 2 (Soft Replacement): Watchdog aktif".into(),
                });
            }
            Err(err) => {
                error!("Cannot switch to SoftReplacement: {err}");
                state.lock().unwrap().set_mode(ShellMode::SafeCompanion);
                ipc.broadcast(&CoreToUi::Toast {
                    level: "error".into(),
                    message: format!("Gagal mengaktifkan Mode 2: {err}"),
                });
            }
        },
    }
}

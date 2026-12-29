use celestia_protocol::config::{ShellConfig, ShellMode};
use celestia_protocol::ipc::{
    CalendarEventItem, ControlCenterState, CryptoInfo, DesktopWidgetState, DiskDriveItem,
    HotkeyStatusItem, LaunchpadAppItem, LyricsInfo, MediaInfo, NotificationItem, PaletteTokens,
    PerfMetrics, RunningAudioApp, RunningWindowItem, ShellStateSnapshot, SystemTelemetry,
    TrafficInfo, TrayAppItem, VirtualDesktopItem, WallpaperState, WeatherInfo,
};
use chrono::Local;
use std::borrow::Cow;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};

pub struct CoreState {
    pub config: ShellConfig,
    pub config_warning: Option<String>,
    pub palette: PaletteTokens,
    pub system: SystemTelemetry,
    pub media: MediaInfo,
    pub lyrics: LyricsInfo,
    pub perf: PerfMetrics,
    pub controls: ControlCenterState,
    pub notifications: Vec<NotificationItem>,
    pub notifications_access_allowed: bool,
    pub launchpad_apps: Vec<LaunchpadAppItem>,
    pub hotkey_statuses: Vec<HotkeyStatusItem>,
    pub wallpapers: WallpaperState,
    pub next_notif_id: u64,
    pub calendar_events: Vec<CalendarEventItem>,
    pub running_audio_apps: Vec<RunningAudioApp>,
    pub running_windows: Vec<RunningWindowItem>,
    pub tray_apps: Vec<TrayAppItem>,
    pub weather: WeatherInfo,
    pub crypto: CryptoInfo,
    pub disks: Vec<DiskDriveItem>,
    pub traffic: TrafficInfo,
    pub smart_clock_x_norm: f32,
    pub smart_clock_y_norm: f32,
    pub smart_clock_on_light: bool,
    pub widgets_edit_mode: bool,
    pub widgets_dir: String,
    pub desktop_widgets: Vec<DesktopWidgetState>,
    pub desktops: Vec<VirtualDesktopItem>,
    pub virtual_desktop_backend: String,
    pub watchdog_active: bool,
    pub taskbar_hidden: bool,
    pub fullscreen_active: bool,
    pub maximized_active: bool,
    pub autostart_enabled: bool,
    pub gaming_mode_active: bool,
    pub everything_available: bool,
}

impl CoreState {
    pub fn new(
        config: ShellConfig,
        config_warning: Option<String>,
        palette: PaletteTokens,
        virtual_desktop_backend: String,
    ) -> Self {
        let st = Self {
            config,
            config_warning,
            palette,
            system: SystemTelemetry::default(),
            media: MediaInfo::default(),
            lyrics: LyricsInfo::default(),
            perf: PerfMetrics::default(),
            controls: ControlCenterState::default(),
            notifications: Vec::new(),
            notifications_access_allowed: true,
            launchpad_apps: Vec::new(),
            hotkey_statuses: Vec::new(),
            wallpapers: WallpaperState::default(),
            next_notif_id: 1,
            calendar_events: Vec::new(),
            running_audio_apps: Vec::new(),
            running_windows: Vec::new(),
            tray_apps: Vec::new(),
            weather: WeatherInfo::default(),
            crypto: CryptoInfo::default(),
            disks: Vec::new(),
            traffic: TrafficInfo::default(),
            smart_clock_x_norm: 0.72,
            smart_clock_y_norm: 0.12,
            smart_clock_on_light: false,
            widgets_edit_mode: false,
            widgets_dir: String::new(),
            desktop_widgets: Vec::new(),
            desktops: Vec::new(),
            virtual_desktop_backend,
            watchdog_active: false,
            taskbar_hidden: false,
            fullscreen_active: false,
            maximized_active: false,
            autostart_enabled: false,
            gaming_mode_active: false,
            everything_available: false,
        };
        st
    }

    pub fn push_notification(&mut self, app: &str, title: &str, body: &str) {
        let id = self.next_notif_id;
        self.next_notif_id += 1;
        let now = Local::now().format("%H:%M").to_string();
        self.notifications.insert(
            0,
            NotificationItem {
                id,
                aumid: String::new(),
                app: app.to_string(),
                title: title.to_string(),
                body: body.to_string(),
                time_hm: now,
                launch: String::new(),
                activation_type: "foreground".into(),
                logo_path: String::new(),
                logo_circle: false,
                image_path: String::new(),
                is_windows: false,
                reply_input_id: String::new(),
                reply_placeholder: String::new(),
                reply_action_args: String::new(),
                reply_action_label: String::new(),
                actions: Vec::new(),
            },
        );
        self.notifications.truncate(30);
    }

    pub fn clear_notifications(&mut self) {
        self.notifications.clear();
    }

    pub fn update_config(&mut self, config: ShellConfig, warning: Option<String>) {
        self.config = config;
        self.config_warning = warning;
    }

    pub fn set_mode(&mut self, mode: ShellMode) {
        self.config.mode = mode;
    }

    pub fn snapshot(&self) -> ShellStateSnapshot<'_> {
        let now = Local::now();
        ShellStateSnapshot {
            version: Cow::Borrowed(env!("CARGO_PKG_VERSION")),
            core_pid: std::process::id(),
            watchdog_active: self.watchdog_active,
            taskbar_hidden: self.taskbar_hidden,
            fullscreen_active: self.fullscreen_active,
            maximized_active: self.maximized_active,
            autostart_enabled: self.autostart_enabled,
            gaming_mode_active: self.gaming_mode_active,
            everything_available: self.everything_available,
            virtual_desktop_backend: Cow::Borrowed(&self.virtual_desktop_backend),
            time_hm: now.format("%H:%M").to_string(),
            // Clock seconds are ticked locally in celestia-ui (0 bytes/sec IPC!).
            // Keeping time_sec stable in Core snapshots prevents 28 KB/s idle JSON serialization.
            time_sec: String::new(),
            date_short: now.format("%a, %d %b").to_string(),
            date_full: now.format("%A, %d %B %Y").to_string(),
            active_window_title: foreground_window_title(),
            config_warning: self.config_warning.as_deref().map(Cow::Borrowed),
            config: Cow::Borrowed(&self.config),
            palette: Cow::Borrowed(&self.palette),
            system: Cow::Borrowed(&self.system),
            media: Cow::Borrowed(&self.media),
            lyrics: Cow::Borrowed(&self.lyrics),
            perf: Cow::Borrowed(&self.perf),
            controls: Cow::Borrowed(&self.controls),
            notifications: Cow::Borrowed(&self.notifications),
            notifications_access_allowed: self.notifications_access_allowed,
            launchpad_apps: Cow::Borrowed(&self.launchpad_apps),
            hotkey_statuses: Cow::Borrowed(&self.hotkey_statuses),
            wallpapers: Cow::Borrowed(&self.wallpapers),
            calendar_events: Cow::Borrowed(&self.calendar_events),
            running_audio_apps: Cow::Borrowed(&self.running_audio_apps),
            running_windows: crate::running_apps::ordered_windows(
                &self.running_windows,
                &self.config.widgets.running_app_order,
            ),
            tray_apps: Cow::Borrowed(&self.tray_apps),
            weather: Cow::Borrowed(&self.weather),
            crypto: Cow::Borrowed(&self.crypto),
            disks: Cow::Borrowed(&self.disks),
            traffic: Cow::Borrowed(&self.traffic),
            smart_clock_x_norm: self.smart_clock_x_norm,
            smart_clock_y_norm: self.smart_clock_y_norm,
            smart_clock_on_light: self.smart_clock_on_light,
            widgets_edit_mode: self.widgets_edit_mode,
            widgets_dir: Cow::Borrowed(&self.widgets_dir),
            desktop_widgets: Cow::Borrowed(&self.desktop_widgets),
            desktops: Cow::Borrowed(&self.desktops),
        }
    }
}

fn foreground_window_title() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return "Desktop".to_string();
        }
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len <= 0 {
            return "Desktop".to_string();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

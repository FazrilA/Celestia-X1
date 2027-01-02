use crate::config::{
    HotkeysConfig, LyricsConfig, ShellConfig, ShellMode, VisualizerConfig, WallpaperConfig,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaletteTokens {
    pub background: String,
    pub surface: String,
    pub surface_container: String,
    pub surface_container_high: String,
    pub primary: String,
    pub on_primary: String,
    pub secondary: String,
    pub on_surface: String,
    pub on_surface_variant: String,
    pub outline: String,
    pub error: String,
    pub source_label: String,
}

impl Default for PaletteTokens {
    fn default() -> Self {
        Self {
            background: "#111318".into(),
            surface: "#151821".into(),
            surface_container: "#202430".into(),
            surface_container_high: "#2C3242".into(),
            primary: "#4C72B8".into(),
            on_primary: "#FFFFFF".into(),
            secondary: "#BEC6DC".into(),
            on_surface: "#FFFFFF".into(),
            on_surface_variant: "#DCE2EE".into(),
            outline: "#4B5368".into(),
            error: "#FF8A85".into(),
            source_label: "Default".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VirtualDesktopItem {
    pub index: u32,
    pub name: String,
    pub active: bool,
    pub occupied: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemTelemetry {
    pub volume_percent: u32,
    pub muted: bool,
    pub battery_percent: u32,
    pub battery_charging: bool,
    pub has_battery: bool,
    pub network_connected: bool,
    pub network_label: String,
    #[serde(default)]
    pub network_type: String, // "ethernet" | "wifi" | "offline"
}

impl Default for SystemTelemetry {
    fn default() -> Self {
        Self {
            volume_percent: 50,
            muted: false,
            battery_percent: 100,
            battery_charging: true,
            has_battery: false,
            network_connected: true,
            network_label: "Online".into(),
            network_type: "ethernet".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MediaInfo {
    pub has_media: bool,
    pub title: String,
    pub artist: String,
    pub app_name: String,
    #[serde(default)]
    pub app_id: String,
    pub is_playing: bool,
    pub thumbnail_path: String,
    pub position_ms: u64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricWordItem {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_utf16: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_utf16: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLineItem {
    pub time_ms: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<LyricWordItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricSourceItem {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LyricsInfo {
    pub has_lyrics: bool,
    #[serde(default)]
    pub track_key: String,
    pub current_line: String,
    pub next_line: String,
    pub active_index: i32,
    pub line_progress: f32,
    pub line_start_ms: u64,
    pub line_end_ms: u64,
    pub source_id: String,
    pub source: String,
    pub origin: String, // "manual" | "cache" | "online" | ""
    pub has_manual_file: bool,
    pub manual_dir: String,
    pub cache_entries_count: u32,
    pub status_note: String,
    pub available_sources: Vec<LyricSourceItem>,
    pub lines: Arc<[LyricLineItem]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LyricsProgress<'a> {
    pub current_line: Cow<'a, str>,
    pub next_line: Cow<'a, str>,
    pub active_index: i32,
    pub line_progress: f32,
    pub line_start_ms: u64,
    pub line_end_ms: u64,
}

impl<'a> From<&'a LyricsInfo> for LyricsProgress<'a> {
    fn from(info: &'a LyricsInfo) -> Self {
        Self {
            current_line: Cow::Borrowed(&info.current_line),
            next_line: Cow::Borrowed(&info.next_line),
            active_index: info.active_index,
            line_progress: info.line_progress,
            line_start_ms: info.line_start_ms,
            line_end_ms: info.line_end_ms,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunningWindowItem {
    pub hwnd: u64,
    #[serde(default)]
    pub pid: u32,
    #[serde(default)]
    pub process_created: String,
    pub title: String,
    pub exe_name: String,
    pub exe_path: String,
    #[serde(default)]
    pub group_key: String,
    pub active: bool,
    pub minimized: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrayAppItem {
    pub id: String,
    pub app_key: String,
    pub pid: u32,
    pub hwnd: u64,
    pub uid: u32,
    pub name: String,
    pub tooltip: String,
    pub exe_path: String,
    pub icon_path: String,
    pub pinned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WeatherHourItem {
    pub time_hm: String,
    pub temp_c: i32,
    pub icon_kind: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WeatherInfo {
    pub available: bool,
    pub location: String,
    pub temp_c: i32,
    pub feels_like_c: i32,
    pub min_c: i32,
    pub max_c: i32,
    pub humidity: u32,
    pub wind_kmh: i32,
    pub condition: String,
    pub icon_kind: String, // "sunny" | "partly_cloudy" | "cloudy" | "rain" | "storm" | "fog" | "night"
    pub hourly: Vec<WeatherHourItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CryptoCoinItem {
    pub id: String,
    pub symbol: String,
    pub name: String,
    pub price_idr: f64,
    pub price_usd: f64,
    pub change_24h: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CryptoInfo {
    pub available: bool,
    pub currency: String, // "idr" | "usd"
    pub selected_index: usize,
    pub updated_hm: String,
    pub coins: Vec<CryptoCoinItem>,
    pub chart_coin_id: String,
    pub chart_days: u32,
    pub chart_points: Vec<f64>,
    #[serde(default)]
    pub chart_timestamps: Vec<i64>,
    #[serde(default)]
    pub chart_volumes: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskDriveItem {
    pub letter: String,
    pub label: String,
    pub total_gb: f32,
    pub used_gb: f32,
    pub free_gb: f32,
    pub used_percent: u32,
    pub removable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrafficInfo {
    #[serde(default)]
    pub available: bool,
    pub down_kbps: f32,
    pub up_kbps: f32,
    pub peak_down_kbps: f32,
    pub peak_up_kbps: f32,
    pub session_down_mb: f32,
    pub session_up_mb: f32,
    pub down_history: Vec<f32>,
    pub up_history: Vec<f32>,
}

impl Default for TrafficInfo {
    fn default() -> Self {
        Self {
            available: false,
            down_kbps: 0.0,
            up_kbps: 0.0,
            peak_down_kbps: 0.0,
            peak_up_kbps: 0.0,
            session_down_mb: 0.0,
            session_up_mb: 0.0,
            down_history: vec![0.0; 24],
            up_history: vec![0.0; 24],
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageBytes {
    pub download: u64,
    pub upload: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageBucket {
    pub start: String,
    pub end: String,
    pub bytes: Option<UsageBytes>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppUsage {
    pub name: String,
    pub icon: String,
    pub download: u64,
    pub upload: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageConnection {
    pub kind: String,
    pub name: String,
    pub adapter: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerfMetrics {
    pub cpu_percent: u32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub ram_percent: u32,
    pub net_down_kbps: f32,
    pub net_up_kbps: f32,
    pub cpu_history: Vec<f32>,
    pub ram_history: Vec<f32>,
}

impl Default for PerfMetrics {
    fn default() -> Self {
        Self {
            cpu_percent: 0,
            ram_used_gb: 0.0,
            ram_total_gb: 0.0,
            ram_percent: 0,
            net_down_kbps: 0.0,
            net_up_kbps: 0.0,
            cpu_history: vec![0.0; 24],
            ram_history: vec![0.0; 24],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioSessionItem {
    pub pid: u32,
    pub name: String,
    pub exe_path: String,
    pub volume_percent: u32,
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WifiNetworkItem {
    pub ssid: String,
    pub signal_percent: u32,
    pub secured: bool,
    pub connected: bool,
    pub has_profile: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BluetoothDeviceItem {
    pub address: String,
    pub name: String,
    pub connected: Option<bool>,
    pub remembered: bool,
    pub kind: String,
    #[serde(default)]
    pub battery_percent: Option<u8>,
    #[serde(default)]
    pub can_toggle: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioDeviceItem {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PowerPlanItem {
    pub guid: String,
    pub name: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalendarEventItem {
    pub id: u64,
    pub date: String, // "YYYY-MM-DD"
    pub title: String,
    pub time_hm: String, // optional e.g. "09:00" or ""
    #[serde(default)]
    pub notified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlCenterState {
    pub brightness_percent: u32,
    pub brightness_supported: bool,
    pub dnd_enabled: bool,
    pub sessions: Vec<AudioSessionItem>,
    pub wifi_enabled: bool,
    pub wifi_connected_ssid: String,
    pub wifi_networks: Vec<WifiNetworkItem>,
    #[serde(default)]
    pub wifi_status: String,
    #[serde(default)]
    pub wifi_busy: bool,
    pub bluetooth_enabled: bool,
    pub bluetooth_supported: bool,
    pub bluetooth_connected_name: String,
    pub bluetooth_devices: Vec<BluetoothDeviceItem>,
    pub bluetooth_busy: bool,
    pub bluetooth_message: String,
    pub hotspot_enabled: bool,
    pub hotspot_supported: bool,
    pub night_light_enabled: Option<bool>,
    pub power_profile: String,
    pub active_power_plan_name: String,
    pub power_plans: Vec<PowerPlanItem>,
    pub mic_volume_percent: u32,
    pub mic_muted: bool,
    pub has_mic: bool,
    pub output_devices: Vec<AudioDeviceItem>,
    pub input_devices: Vec<AudioDeviceItem>,
}

impl Default for ControlCenterState {
    fn default() -> Self {
        Self {
            brightness_percent: 75,
            brightness_supported: false,
            dnd_enabled: false,
            sessions: Vec::new(),
            wifi_enabled: true,
            wifi_connected_ssid: String::new(),
            wifi_networks: Vec::new(),
            wifi_status: String::new(),
            wifi_busy: false,
            bluetooth_enabled: false,
            bluetooth_supported: false,
            bluetooth_connected_name: String::new(),
            bluetooth_devices: Vec::new(),
            bluetooth_busy: false,
            bluetooth_message: String::new(),
            hotspot_enabled: false,
            hotspot_supported: false,
            night_light_enabled: None,
            power_profile: "balanced".into(),
            active_power_plan_name: "Balanced".into(),
            power_plans: Vec::new(),
            mic_volume_percent: 80,
            mic_muted: false,
            has_mic: false,
            output_devices: Vec::new(),
            input_devices: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationActionItem {
    pub label: String,
    pub arguments: String,
    pub activation_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationItem {
    pub id: u64,
    pub aumid: String,
    pub app: String,
    pub title: String,
    pub body: String,
    pub time_hm: String,
    pub launch: String,
    pub activation_type: String,
    pub logo_path: String,
    pub logo_circle: bool,
    pub image_path: String,
    pub is_windows: bool,
    #[serde(default)]
    pub reply_input_id: String,
    #[serde(default)]
    pub reply_placeholder: String,
    #[serde(default)]
    pub reply_action_args: String,
    #[serde(default)]
    pub reply_action_label: String,
    #[serde(default)]
    pub actions: Vec<NotificationActionItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchpadAppItem {
    pub id: u64,
    pub title: String,
    pub path: String,
    pub icon: String,
    pub group: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotkeyStatusItem {
    pub action: String,
    pub shortcut: String,
    pub active: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WallpaperState {
    pub folder: String,
    pub current_path: String,
    pub previous_path: String,
    pub items: Vec<String>,
    pub current_index: i32,
    pub transition_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppEntry {
    pub name: String,
    pub path: String,
    pub category: String,
    pub is_calc: bool,
    #[serde(default)]
    pub is_file: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunningAudioApp {
    pub pid: u32,
    pub exe_name: String,
    pub device_name: String,
    pub active: bool,
    pub peak: f32,
}

fn default_scale_one() -> f32 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopWidgetState {
    pub id: String,
    pub name: String,
    pub author: String,
    pub kind: String, // "builtin" | "custom_qml"
    pub enabled: bool,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default = "default_scale_one")]
    pub scale: f32,
    pub qml_path: String,
    pub has_provider: bool,
    pub data_json: String,
    pub reload_seq: u64,
}

/// Core borrows live data for serialization; deserialized snapshots own their data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShellStateSnapshot<'a> {
    pub version: Cow<'a, str>,
    pub core_pid: u32,
    pub watchdog_active: bool,
    pub taskbar_hidden: bool,
    pub fullscreen_active: bool,
    #[serde(default)]
    pub maximized_active: bool,
    #[serde(default)]
    pub autostart_enabled: bool,
    #[serde(default)]
    pub gaming_mode_active: bool,
    #[serde(default)]
    pub everything_available: bool,
    pub virtual_desktop_backend: Cow<'a, str>,
    pub time_hm: String,
    pub time_sec: String,
    pub date_short: String,
    pub date_full: String,
    pub active_window_title: String,
    pub config_warning: Option<Cow<'a, str>>,
    pub config: Cow<'a, ShellConfig>,
    pub palette: Cow<'a, PaletteTokens>,
    pub system: Cow<'a, SystemTelemetry>,
    pub media: Cow<'a, MediaInfo>,
    pub lyrics: Cow<'a, LyricsInfo>,
    pub perf: Cow<'a, PerfMetrics>,
    pub controls: Cow<'a, ControlCenterState>,
    pub notifications: Cow<'a, [NotificationItem]>,
    pub notifications_access_allowed: bool,
    pub launchpad_apps: Cow<'a, [LaunchpadAppItem]>,
    pub hotkey_statuses: Cow<'a, [HotkeyStatusItem]>,
    pub wallpapers: Cow<'a, WallpaperState>,
    pub calendar_events: Cow<'a, [CalendarEventItem]>,
    pub running_audio_apps: Cow<'a, [RunningAudioApp]>,
    pub running_windows: Cow<'a, [RunningWindowItem]>,
    pub tray_apps: Cow<'a, [TrayAppItem]>,
    pub weather: Cow<'a, WeatherInfo>,
    pub crypto: Cow<'a, CryptoInfo>,
    pub disks: Cow<'a, [DiskDriveItem]>,
    pub traffic: Cow<'a, TrafficInfo>,
    pub smart_clock_x_norm: f32,
    pub smart_clock_y_norm: f32,
    pub smart_clock_on_light: bool,
    pub widgets_edit_mode: bool,
    pub widgets_dir: Cow<'a, str>,
    pub desktop_widgets: Cow<'a, [DesktopWidgetState]>,
    pub desktops: Cow<'a, [VirtualDesktopItem]>,
}

/// Messages sent from `celestia-core` to `celestia-ui` (NDJSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CoreToUi<'a> {
    StateSnapshot {
        state: ShellStateSnapshot<'a>,
    },
    MediaLyricsUpdate {
        media: Cow<'a, MediaInfo>,
        lyrics: LyricsProgress<'a>,
    },
    PerfUpdate {
        perf: Cow<'a, PerfMetrics>,
        traffic: Cow<'a, TrafficInfo>,
    },
    InternetUsage {
        days: u16,
        buckets: Vec<UsageBucket>,
        connection: UsageConnection,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        apps: Option<Vec<AppUsage>>,
        #[serde(default)]
        app_status: String,
        storage_error: bool,
    },
    ClearUsageResult {
        request_id: u32,
        success: bool,
    },
    ToggleLauncher,
    TriggerShortcut {
        action: String,
    },
    LauncherResults {
        query: String,
        items: Vec<AppEntry>,
    },
    AppIndexStatus {
        refreshing: bool,
        error: String,
    },
    ShowOsd {
        kind: String,
        value: u32,
        muted: bool,
        label: String,
    },
    AudioSpectrum {
        bars: Cow<'a, [f32]>,
    },
    Toast {
        level: String,
        message: String,
    },
    Shutdown,
}

#[cfg(test)]
mod tests {
    use super::{CoreToUi, UiToCore};

    #[test]
    fn manual_app_refresh_command_and_status_use_expected_ipc_shapes() {
        let command = serde_json::json!({"type": "refresh_apps"});
        assert!(matches!(
            serde_json::from_value::<UiToCore>(command.clone()).unwrap(),
            UiToCore::RefreshApps
        ));
        assert_eq!(
            serde_json::to_value(UiToCore::RefreshApps).unwrap(),
            command
        );
        for (refreshing, error) in [(true, ""), (false, ""), (false, "Scan failed")] {
            let value = serde_json::json!({"type": "app_index_status", "refreshing": refreshing, "error": error});
            let status: CoreToUi = serde_json::from_value(value.clone()).unwrap();
            assert_eq!(serde_json::to_value(status).unwrap(), value);
        }
    }

    #[test]
    fn move_running_app_command_uses_the_expected_ipc_shape() {
        let command = UiToCore::MoveRunningAppToDesktop {
            group_key: "sample-app".into(),
            index: 2,
        };
        assert_eq!(
            serde_json::to_value(command).unwrap(),
            serde_json::json!({
                "type": "move_running_app_to_desktop",
                "group_key": "sample-app",
                "index": 2
            })
        );
    }
}

/// Commands sent from `celestia-ui` to `celestia-core` (NDJSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiToCore {
    UpdatePresentationConfig {
        patch: serde_json::Value,
    },
    Hello {
        ui_pid: u32,
    },
    PinShellWindows {
        hwnds: Vec<u64>,
    },
    RequestSnapshot,
    SetShellMode {
        mode: ShellMode,
    },
    SetAutostart {
        enabled: bool,
    },
    SetGamingLowUsage {
        enabled: bool,
    },
    SetLowMemoryRenderLoop {
        enabled: bool,
    },
    SetTopDrawerHoverConfig {
        hover_enabled: bool,
        disable_when_maximized: bool,
    },
    SetFrameStyle {
        style: String,
    },
    SetDrawerMediaStyle {
        style: String,
    },
    SetBarHoverPopout {
        enabled: bool,
    },
    SetTimeFormat12h {
        use_12h: bool,
    },
    UpdateBarAppearance {
        position: String,
        drawer_edge: String,
        width: u32,
        font_scale: f32,
        icon_scale: f32,
        clock_style: String,
        widget_style: String,
    },
    SetDarkMode {
        dark: bool,
    },
    SetSurfaceOpacity {
        opacity: f32,
    },
    SwitchDesktop {
        index: u32,
    },
    MoveRunningAppToDesktop {
        group_key: String,
        index: u32,
    },
    CycleDesktop {
        delta: i32,
    },
    RenameDesktop {
        index: u32,
        name: String,
    },
    DeleteDesktop {
        index: u32,
    },
    SetVolume {
        percent: u32,
    },
    AdjustVolume {
        delta: i32,
    },
    ToggleMute,
    SetAppVolume {
        pid: u32,
        percent: u32,
    },
    ToggleAppMute {
        pid: u32,
    },
    SetBrightness {
        percent: u32,
    },
    ToggleDnd,
    ToggleWifi,
    RefreshWifi,
    ConnectWifi {
        ssid: String,
        #[serde(default)]
        manual: bool,
        #[serde(default)]
        open: bool,
    },
    DisconnectWifi,
    ToggleBluetooth,
    RefreshBluetooth,
    ScanBluetooth,
    PairBluetooth {
        address: String,
    },
    ConnectBluetooth {
        address: String,
        #[serde(default)]
        connect: Option<bool>,
    },
    ToggleHotspot,
    ToggleNightLight,
    ActivateMagnifier,
    CyclePowerProfile,
    SetPowerPlan {
        guid: String,
    },
    SetMicVolume {
        percent: u32,
    },
    ToggleMicMute,
    SetDefaultAudioDevice {
        device_id: String,
        is_input: bool,
    },
    AddCalendarEvent {
        date: String,
        title: String,
        time_hm: String,
    },
    DeleteCalendarEvent {
        id: u64,
    },
    TestReminderSound,
    AddVisualizerWhitelist {
        app: String,
    },
    RemoveVisualizerWhitelist {
        app: String,
    },
    AddLyricsWhitelist {
        app: String,
    },
    RemoveLyricsWhitelist {
        app: String,
    },
    SetWidgetsEditMode {
        enabled: bool,
    },
    SetWidgetEnabled {
        id: String,
        enabled: bool,
    },
    MoveWidget {
        id: String,
        x: i32,
        y: i32,
    },
    ResizeWidget {
        id: String,
        scale: f32,
    },
    ResetWidgetPositions,
    ReloadWidgets,
    OpenWidgetsDir,
    SetClockStyle {
        style: String,
    },
    SetWidgetStyle {
        target: String,
        style: String,
    },
    SetClockAutoPlace {
        enabled: bool,
    },
    UpdateClockAnimConfig {
        smooth: bool,
        duration_ms: u32,
        easing: String,
        sensitivity_px: u32,
    },
    MoveRunningApp {
        group_key: String,
        target_key: String,
    },
    ActivateWindow {
        hwnd: u64,
    },
    CloseWindow {
        hwnd: u64,
    },
    CloseWindowChecked {
        hwnd: u64,
        pid: u32,
        exe_path: String,
        process_created: String,
    },
    ActivateTrayApp {
        hwnd: u64,
        pid: u32,
    },
    TrayIconAction {
        id: String,
        button: String,
    },
    TogglePinTrayApp {
        app_key: String,
    },
    MovePinnedTrayApp {
        app_key: String,
        delta: i32,
    },
    RefreshTrayIcons,
    RefreshWeather,
    SetWeatherLocation {
        location: String,
    },
    CycleCryptoCoin {
        delta: i32,
    },
    SelectCryptoCoin {
        index: usize,
    },
    ToggleCryptoCurrency,
    RequestCryptoChart {
        coin_id: String,
        days: u32,
    },
    RefreshCrypto,
    AddCryptoCoin {
        coin: String,
    },
    RemoveCryptoCoin {
        coin_id: String,
    },
    SetWidgetVisibility {
        key: String,
        visible: bool,
    },
    SetBarWidgetSection {
        id: String,
        section: String,
    },
    ReorderBarWidget {
        id: String,
        target: String,
    },
    MoveBarWidget {
        id: String,
        delta: i32,
    },
    ResetBarLayout,
    OpenDrivePath {
        letter: String,
    },
    SetPrimaryDiskDrive {
        letter: String,
    },
    ResetTrafficSession,
    WatchInternetUsage {
        days: u16,
    },
    ClearUsageHistory {
        request_id: u32,
    },
    SelectLyricsSource {
        #[serde(default)]
        track_key: String,
        source_id: String,
    },
    RefreshLyrics,
    ClearLyricsCache,
    OpenManualLyricsDir,
    ImportManualLyrics {
        file_path: String,
    },
    DeleteManualLyrics,
    UpdateLyricsConfig {
        lyrics: LyricsConfig,
    },
    ClearNotifications,
    DismissNotification {
        id: u64,
    },
    ActivateNotification {
        id: u64,
    },
    ReplyNotification {
        id: u64,
        input_id: String,
        text: String,
        arguments: String,
    },
    ActionNotification {
        id: u64,
        arguments: String,
        activation_type: String,
    },
    RefreshNotifications,
    LaunchLaunchpadApp {
        path: String,
    },
    AddLaunchpadApp {
        title: String,
        path: String,
        icon: String,
        group: String,
    },
    UpdateLaunchpadApp {
        id: u64,
        title: String,
        path: String,
        icon: String,
        group: String,
    },
    ImportYasbLaunchpad,
    MoveLaunchpadApp {
        // Visible shortcuts from the dragged item through the drop target, in drag direction.
        ids: Vec<u64>,
    },
    RemoveLaunchpadApp {
        id: u64,
    },
    OpenLaunchpadDir,
    UpdateVisualizerConfig {
        visualizer: VisualizerConfig,
    },
    UpdateHotkeysConfig {
        hotkeys: HotkeysConfig,
    },
    SetWallpaperFolder {
        folder: String,
    },
    SelectWallpaper {
        path: String,
    },
    CycleWallpaper {
        delta: i32,
    },
    RandomWallpaper,
    UpdateWallpaperConfig {
        wallpaper: WallpaperConfig,
    },
    RefreshWallpapers,
    OpenSystemSettings {
        uri: String,
    },
    SearchApps {
        query: String,
    },
    RefreshApps,
    LaunchApp {
        path: String,
    },
    LaunchAppAdmin {
        path: String,
    },
    OpenFileLocation {
        path: String,
    },
    CopyFilePath {
        path: String,
    },
    CopyFile {
        path: String,
    },
    MediaAction {
        action: String,
    },
    MediaSeek {
        position_ms: u64,
    },
    SetDashboardOpen {
        open: bool,
    },
    SetDashboardTab {
        tab: u32,
    },
    SetPopoutState {
        open: bool,
        section: String,
    },
    RefreshWallpaperTheme,
    ReloadConfig,
    PowerAction {
        action: String,
    },
    TriggerRescue,
    RestartShell,
    QuitShell,
}

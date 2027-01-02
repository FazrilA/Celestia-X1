use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellMode {
    /// Mode 1 (Default): Windows Explorer and its taskbar stay untouched.
    SafeCompanion,
    /// Mode 2: Windows Explorer stays alive, taskbar hidden under watchdog lease.
    SoftReplacement,
}

impl Default for ShellMode {
    fn default() -> Self {
        Self::SafeCompanion
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarPosition {
    Left,
    Right,
    Top,
    Bottom,
}

impl Default for BarPosition {
    fn default() -> Self {
        Self::Left
    }
}

fn default_drawer_edge() -> String {
    "auto".into()
}
fn default_scale_one() -> f32 {
    1.0
}
fn default_bar_clock_style() -> String {
    "stacked".into()
}
fn default_bar_widget_style() -> String {
    "filled".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BarConfig {
    pub enabled: bool,
    pub position: BarPosition,
    pub width: u32,
    pub reserve_work_area: bool,
    pub persistent: bool,
    /// Dashboard drawer anchor edge: "auto" | "top" | "bottom" | "left" | "right"
    #[serde(default = "default_drawer_edge")]
    pub drawer_edge: String,
    /// Bar widget text scale (0.80..1.40)
    #[serde(default = "default_scale_one")]
    pub font_scale: f32,
    /// Bar widget icon scale (0.80..1.40)
    #[serde(default = "default_scale_one")]
    pub icon_scale: f32,
    /// Bar clock style: "stacked" | "pill" | "minimal" | "badge" | "inline"
    #[serde(default = "default_bar_clock_style")]
    pub clock_style: String,
    /// Bar widget visual style: "filled" | "outlined" | "minimal" | "capsule"
    #[serde(default = "default_bar_widget_style")]
    pub widget_style: String,
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            position: BarPosition::Left,
            width: 52,
            reserve_work_area: true,
            persistent: true,
            drawer_edge: default_drawer_edge(),
            font_scale: 1.0,
            icon_scale: 1.0,
            clock_style: default_bar_clock_style(),
            widget_style: default_bar_widget_style(),
        }
    }
}

fn default_frame_style() -> String {
    "full".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BorderConfig {
    pub enabled: bool,
    pub thickness: u32,
    pub inner_radius: u32,
    /// "full" (default 4-sided frame) | "top_left" (bar + drawer connecting edges only) | "bar_drawer_no_frame" (bar + drawer hover, no frame edges) | "left_only" (bar only, disables drawer hover)
    #[serde(default = "default_frame_style")]
    pub frame_style: String,
}

impl Default for BorderConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            thickness: 8,
            inner_radius: 18,
            frame_style: default_frame_style(),
        }
    }
}

fn default_true_drawer() -> bool {
    true
}

fn default_drawer_media_style() -> String {
    "default".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawerConfig {
    pub top_dashboard_enabled: bool,
    pub top_hover_trigger: bool,
    #[serde(default = "default_true_drawer")]
    pub disable_hover_when_maximized: bool,
    pub hover_delay_ms: u32,
    /// "default" | "pixel" | "one_ui" | "windows" | "cover" (inspired by Mac Island & Dock)
    #[serde(default = "default_drawer_media_style")]
    pub media_style: String,
    /// Automatically open Left Bar widget side drawers on mouse hover (like Top Drawer hover)
    #[serde(default)]
    pub bar_hover_popout: bool,
    pub visualizer_whitelist: Vec<String>,
}

impl Default for DrawerConfig {
    fn default() -> Self {
        Self {
            top_dashboard_enabled: true,
            top_hover_trigger: true,
            disable_hover_when_maximized: true,
            hover_delay_ms: 140,
            media_style: default_drawer_media_style(),
            bar_hover_popout: false,
            visualizer_whitelist: vec![
                "ytm-rs".into(),
                "spotify".into(),
                "chrome".into(),
                "msedge".into(),
                "firefox".into(),
                "brave".into(),
                "zen".into(),
                "vlc".into(),
                "foobar2000".into(),
                "musicbee".into(),
                "applemusic".into(),
            ],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub follow_wallpaper: bool,
    pub dark_mode: bool,
    pub accent_hex: String,
    pub surface_opacity: f32,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            follow_wallpaper: true,
            dark_mode: true,
            accent_hex: "#A8C7FA".to_string(),
            surface_opacity: 0.92,
        }
    }
}

fn default_widget_scale() -> f32 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopWidgetLayout {
    pub id: String,
    pub enabled: bool,
    pub x: i32,
    pub y: i32,
    #[serde(default = "default_widget_scale")]
    pub scale: f32,
}

impl Default for DesktopWidgetLayout {
    fn default() -> Self {
        Self {
            id: String::new(),
            enabled: false,
            x: 88,
            y: 48,
            scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetVisibilityConfig {
    pub show_x1: bool,
    pub show_search: bool,
    pub show_launchpad: bool,
    pub show_wallpaper: bool,
    pub show_workspaces: bool,
    pub show_taskbar: bool,
    pub show_clock: bool,
    pub show_weather: bool,
    pub show_crypto: bool,
    pub show_disk: bool,
    pub show_traffic: bool,
    pub show_tray: bool,
    pub show_controls: bool,
    pub show_notifications: bool,
    pub show_power: bool,
    pub show_lyrics: bool,
}

impl WidgetVisibilityConfig {
    pub fn get_for_bar_id(&self, id: &str) -> bool {
        match id {
            "x1" => self.show_x1,
            "search" => self.show_search,
            "launchpad" => self.show_launchpad,
            "wallpaper" => self.show_wallpaper,
            "workspaces" => self.show_workspaces,
            "taskbar" => self.show_taskbar,
            "clock" => self.show_clock,
            "weather" => self.show_weather,
            "crypto" => self.show_crypto,
            "disk" => self.show_disk,
            "traffic" => self.show_traffic,
            "tray" => self.show_tray,
            "controls" => self.show_controls,
            "notifications" => self.show_notifications,
            "power" => self.show_power,
            _ => true,
        }
    }

    pub fn set_for_bar_id(&mut self, id: &str, visible: bool) {
        match id {
            "x1" | "show_x1" => self.show_x1 = visible,
            "search" | "show_search" => self.show_search = visible,
            "launchpad" | "show_launchpad" => self.show_launchpad = visible,
            "wallpaper" | "show_wallpaper" => self.show_wallpaper = visible,
            "workspaces" | "show_workspaces" => self.show_workspaces = visible,
            "taskbar" | "show_taskbar" => self.show_taskbar = visible,
            "clock" | "show_clock" => self.show_clock = visible,
            "weather" | "show_weather" => self.show_weather = visible,
            "crypto" | "show_crypto" => self.show_crypto = visible,
            "disk" | "show_disk" => self.show_disk = visible,
            "traffic" | "show_traffic" => self.show_traffic = visible,
            "tray" | "show_tray" => self.show_tray = visible,
            "controls" | "show_controls" => self.show_controls = visible,
            "notifications" | "show_notifications" => self.show_notifications = visible,
            "power" | "show_power" => self.show_power = visible,
            "lyrics" | "show_lyrics" => self.show_lyrics = visible,
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BarWidgetSlot {
    pub id: String,
    pub section: String, // "top" | "center" | "bottom"
    pub visible: bool,
}

impl Default for BarWidgetSlot {
    fn default() -> Self {
        Self {
            id: String::new(),
            section: "top".into(),
            visible: true,
        }
    }
}

pub fn default_bar_layout() -> Vec<BarWidgetSlot> {
    let entries = [
        ("x1", "top"),
        ("search", "top"),
        ("launchpad", "top"),
        ("wallpaper", "top"),
        ("workspaces", "top"),
        ("taskbar", "top"),
        ("clock", "center"),
        ("weather", "center"),
        ("crypto", "center"),
        ("disk", "center"),
        ("tray", "bottom"),
        ("traffic", "bottom"),
        ("controls", "bottom"),
        ("notifications", "bottom"),
        ("power", "bottom"),
    ];
    entries
        .into_iter()
        .map(|(id, section)| BarWidgetSlot {
            id: id.into(),
            section: section.into(),
            visible: true,
        })
        .collect()
}

impl Default for WidgetVisibilityConfig {
    fn default() -> Self {
        Self {
            show_x1: true,
            show_search: true,
            show_launchpad: true,
            show_wallpaper: true,
            show_workspaces: true,
            show_taskbar: true,
            show_clock: true,
            show_weather: true,
            show_crypto: true,
            show_disk: true,
            show_traffic: true,
            show_tray: true,
            show_controls: true,
            show_notifications: true,
            show_power: true,
            show_lyrics: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricsConfig {
    pub cache_enabled: bool,
    /// Only matching GSMTC app IDs/names may fetch or display lyrics; empty blocks all apps.
    pub whitelist: Vec<String>,
    pub layer_mode: String, // "always_on_top" | "normal" | "desktop"
    pub click_through: bool,
    pub hide_in_fullscreen: bool,
    pub language_mode: String, // "original" | "romanized" | "translation" | "original_translation"
    pub animation_style: String, // "scroll" | "fade" | "slide"
    pub animation_duration_ms: u32,
    pub karaoke_enabled: bool,
    pub karaoke_offset_ms: i32,
    pub karaoke_max_line_ms: u32,
    pub pill_font_size: u32,
    pub font_size: u32,
    pub active_font_size: u32,
    pub font_weight: u32,
    pub line_spacing: u32,
    pub text_opacity: f32,
    pub normal_color: String,
    pub active_color: String,
    pub karaoke_color: String,
    pub alignment: String, // "left" | "center" | "right"
    pub font_default: String,
    pub font_japanese: String,
    pub font_chinese: String,
    pub font_korean: String,
    pub font_cyrillic: String,
}

impl Default for LyricsConfig {
    fn default() -> Self {
        Self {
            cache_enabled: true,
            whitelist: vec![
                "ytm-rs".into(),
                "spotify".into(),
                "chrome".into(),
                "msedge".into(),
                "firefox".into(),
                "brave".into(),
                "zen".into(),
                "vlc".into(),
                "foobar2000".into(),
                "musicbee".into(),
                "applemusic".into(),
            ],
            layer_mode: "always_on_top".into(),
            click_through: false,
            hide_in_fullscreen: false,
            language_mode: "original".into(),
            animation_style: "scroll".into(),
            animation_duration_ms: 240,
            karaoke_enabled: true,
            karaoke_offset_ms: 0,
            karaoke_max_line_ms: 4000,
            pill_font_size: 14,
            font_size: 13,
            active_font_size: 16,
            font_weight: 600,
            line_spacing: 12,
            text_opacity: 0.72,
            normal_color: String::new(),
            active_color: String::new(),
            karaoke_color: String::new(),
            alignment: "left".into(),
            font_default: "Segoe UI".into(),
            font_japanese: "Resource Han Rounded J".into(),
            font_chinese: "Microsoft YaHei UI".into(),
            font_korean: "Malgun Gothic".into(),
            font_cyrillic: "Segoe UI".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetsConfig {
    pub snap_grid: u32,
    pub clock_style: String,
    /// Use 12-hour clock with AM/PM across Desktop Clock, Left Bar, and Clock Popout
    #[serde(default)]
    pub time_format_12h: bool, // "cookie" | "digital_modern" | "analog" | "card" | "material3_pill"
    pub media_widget_style: String, // "poster" | "material3" | "vinyl" | "card"
    pub system_widget_style: String, // "bars" | "gauges" | "material3" | "compact"
    pub widget_surface_mode: String, // "glass" | "solid_m3"
    pub clock_auto_place: bool,     // auto-reposition clock into cleanest wallpaper negative space
    pub clock_smooth_auto_place: bool,
    pub clock_auto_place_duration_ms: u32,
    pub clock_auto_place_easing: String, // "out_cubic" | "out_quint" | "in_out_cubic" | "out_back"
    pub clock_auto_place_sensitivity_px: u32,
    pub weather_location: String,
    pub disk_primary_drive: String,
    pub crypto_coins: Vec<String>,
    pub crypto_currency: String, // "idr" | "usd"
    pub pinned_tray_apps: Vec<String>,
    pub running_app_order: Vec<String>,
    pub lyrics: LyricsConfig,
    pub visibility: WidgetVisibilityConfig,
    #[serde(default = "default_bar_layout")]
    pub bar_layout: Vec<BarWidgetSlot>,
    pub items: Vec<DesktopWidgetLayout>,
}

#[cfg(test)]
#[test]
fn bar_drop_preserves_other_widgets() {
    let mut widgets = WidgetsConfig::default();
    let mut ids: Vec<_> = widgets.bar_layout.iter().map(|s| s.id.clone()).collect();
    let first = ids.first().unwrap().clone();
    let last = ids.last().unwrap().clone();
    let section = widgets.bar_layout.last().unwrap().section.clone();
    assert!(!widgets.reorder_bar_widget(&first, "unknown"));
    assert!(widgets.reorder_bar_widget(&first, &last));
    ids.rotate_left(1);
    assert_eq!(widgets.bar_layout.last().unwrap().section, section);
    assert!(widgets.bar_layout.iter().map(|s| &s.id).eq(ids.iter()));
}

#[cfg(test)]
#[test]
fn workspace_hotkey_defaults_migrate_older_defaults_and_keep_custom_shortcuts() {
    let hotkeys = HotkeysConfig::default();
    assert_eq!(hotkeys.move_window_to_2, "Win+Ctrl+2");
    assert_eq!(hotkeys.move_window_to_9, "Win+Ctrl+9");

    let mut legacy = toml::from_str::<HotkeysConfig>(
        "enabled = true\ndesktop_previous = 'Ctrl+Alt+Left'\ndesktop_next = 'Ctrl+Alt+Right'\nmove_window_to_2 = 'Ctrl+Alt+Shift+2'",
    )
    .unwrap();
    legacy.normalize_workspace_shortcuts();
    assert_eq!(legacy.move_window_to_2, hotkeys.move_window_to_2);
    assert_eq!(legacy.move_window_to_9, hotkeys.move_window_to_9);

    let mut previous_default = HotkeysConfig::default();
    previous_default.move_window_to_2 = "Win+Ctrl+Shift+2".into();
    previous_default.normalize_workspace_shortcuts();
    assert_eq!(previous_default.move_window_to_2, hotkeys.move_window_to_2);

    let mut customized = HotkeysConfig::default();
    customized.move_window_to_2 = "Alt+F2".into();
    customized.normalize_workspace_shortcuts();
    assert_eq!(customized.move_window_to_2, "Alt+F2");
}

impl WidgetsConfig {
    pub fn reorder_bar_widget(&mut self, id: &str, target: &str) -> bool {
        let mut rows = self.bar_layout.clone();
        // Match Settings' section order even when the persisted slots are interleaved.
        rows.sort_by_key(|slot| match slot.section.as_str() {
            "top" => 0,
            "center" => 1,
            _ => 2,
        });
        let (Some(from), Some(to)) = (
            rows.iter().position(|s| s.id == id),
            rows.iter().position(|s| s.id == target),
        ) else {
            return false;
        };
        if from == to {
            return false;
        }
        rows[from].section = rows[to].section.clone();
        let slot = rows.remove(from);
        rows.insert(to, slot);
        self.bar_layout = rows;
        true
    }

    /// Normalize bar_layout so every known bar widget appears exactly once,
    /// has a valid section ("top"|"center"|"bottom"), and stays synced with `visibility`.
    pub fn normalize_bar_layout(&mut self) {
        let defaults = default_bar_layout();
        let mut seen = std::collections::HashSet::new();
        let mut cleaned = Vec::with_capacity(defaults.len());

        for slot in &self.bar_layout {
            if !defaults.iter().any(|d| d.id == slot.id) || !seen.insert(slot.id.clone()) {
                continue;
            }
            let sec = match slot.section.as_str() {
                "top" | "center" | "bottom" => slot.section.clone(),
                _ => defaults
                    .iter()
                    .find(|d| d.id == slot.id)
                    .map(|d| d.section.clone())
                    .unwrap_or_else(|| "top".into()),
            };
            let visible = self.visibility.get_for_bar_id(&slot.id);
            cleaned.push(BarWidgetSlot {
                id: slot.id.clone(),
                section: sec,
                visible,
            });
        }

        for def in defaults {
            if seen.insert(def.id.clone()) {
                let visible = self.visibility.get_for_bar_id(&def.id);
                cleaned.push(BarWidgetSlot {
                    id: def.id,
                    section: def.section,
                    visible,
                });
            }
        }
        self.bar_layout = cleaned;
    }
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            snap_grid: 16,
            clock_style: "cookie".into(),
            time_format_12h: false,
            media_widget_style: "poster".into(),
            system_widget_style: "bars".into(),
            widget_surface_mode: "glass".into(),
            clock_auto_place: true,
            clock_smooth_auto_place: true,
            clock_auto_place_duration_ms: 480,
            clock_auto_place_easing: "out_cubic".into(),
            clock_auto_place_sensitivity_px: 24,
            weather_location: "auto".into(),
            disk_primary_drive: "C".into(),
            crypto_coins: vec![
                "bitcoin".into(),
                "litecoin".into(),
                "binancecoin".into(),
                "ripple".into(),
                "tether".into(),
            ],
            crypto_currency: "idr".into(),
            pinned_tray_apps: Vec::new(),
            running_app_order: Vec::new(),
            lyrics: LyricsConfig::default(),
            visibility: WidgetVisibilityConfig::default(),
            bar_layout: default_bar_layout(),
            items: vec![
                DesktopWidgetLayout {
                    id: "builtin:clock".into(),
                    enabled: true,
                    x: 88,
                    y: 48,
                    scale: 1.0,
                },
                DesktopWidgetLayout {
                    id: "builtin:system".into(),
                    enabled: false,
                    x: 88,
                    y: 236,
                    scale: 1.0,
                },
                DesktopWidgetLayout {
                    id: "builtin:media".into(),
                    enabled: false,
                    x: 88,
                    y: 400,
                    scale: 1.0,
                },
            ],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VisualizerConfig {
    pub style: String, // "classic" | "rounded" | "waveform" | "circular" | "minimal" | "gradient"
    pub bar_count: u32,
    pub max_height: u32,
    pub bar_width: u32,
    pub spacing: u32,
    pub corner_radius: u32,
    pub speed_ms: u32,
    pub sensitivity: f32,
    pub smoothing: f32,
    pub color_hex: String,
    pub secondary_color_hex: String,
    pub bg_opacity: f32,
}

impl Default for VisualizerConfig {
    fn default() -> Self {
        Self {
            style: "rounded".into(),
            bar_count: 20,
            max_height: 44,
            bar_width: 5,
            spacing: 3,
            corner_radius: 3,
            speed_ms: 48,
            sensitivity: 1.15,
            smoothing: 0.45,
            color_hex: String::new(),
            secondary_color_hex: String::new(),
            bg_opacity: 0.55,
        }
    }
}

fn default_win_key_action() -> String {
    "home".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeysConfig {
    pub enabled: bool,
    pub launcher: String,
    pub control_center: String,
    pub notifications: String,
    pub tray: String,
    pub launchpad: String,
    pub home_drawer: String,
    pub move_window_to_1: String,
    pub move_window_to_2: String,
    pub move_window_to_3: String,
    pub move_window_to_4: String,
    pub move_window_to_5: String,
    pub move_window_to_6: String,
    pub move_window_to_7: String,
    pub move_window_to_8: String,
    pub move_window_to_9: String,
    pub win_key_takeover_in_replacement: bool,
    #[serde(default = "default_win_key_action")]
    pub win_key_action: String, // "home" | "launchpad" | "launcher"
    pub disable_in_games: bool,
}

impl Default for HotkeysConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            launcher: "Alt+Space".into(),
            control_center: "Alt+A".into(),
            notifications: "Alt+N".into(),
            tray: "Alt+B".into(),
            launchpad: "Alt+L".into(),
            home_drawer: "Alt+D".into(),
            move_window_to_1: "Win+Ctrl+1".into(),
            move_window_to_2: "Win+Ctrl+2".into(),
            move_window_to_3: "Win+Ctrl+3".into(),
            move_window_to_4: "Win+Ctrl+4".into(),
            move_window_to_5: "Win+Ctrl+5".into(),
            move_window_to_6: "Win+Ctrl+6".into(),
            move_window_to_7: "Win+Ctrl+7".into(),
            move_window_to_8: "Win+Ctrl+8".into(),
            move_window_to_9: "Win+Ctrl+9".into(),
            win_key_takeover_in_replacement: false,
            win_key_action: "home".into(),
            disable_in_games: true,
        }
    }
}

impl HotkeysConfig {
    pub fn normalize_workspace_shortcuts(&mut self) {
        for (index, shortcut) in [
            &mut self.move_window_to_1,
            &mut self.move_window_to_2,
            &mut self.move_window_to_3,
            &mut self.move_window_to_4,
            &mut self.move_window_to_5,
            &mut self.move_window_to_6,
            &mut self.move_window_to_7,
            &mut self.move_window_to_8,
            &mut self.move_window_to_9,
        ]
        .into_iter()
        .enumerate()
        {
            let digit = char::from(b'1' + index as u8);
            if shortcut.as_str() == format!("Ctrl+Alt+Shift+{digit}")
                || shortcut.as_str() == format!("Win+Ctrl+Shift+{digit}")
            {
                *shortcut = format!("Win+Ctrl+{digit}");
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WallpaperConfig {
    pub folder: String,
    pub current_path: String,
    pub auto_interval_mins: u32,
    pub transition_style: String, // "crossfade" | "fade" | "slide" | "zoom" | "none"
    pub transition_duration_ms: u32,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        let default_dir = std::env::var("USERPROFILE")
            .map(|p| {
                let wp = std::path::PathBuf::from(&p)
                    .join("Pictures")
                    .join("Wallpaper");
                if wp.exists() {
                    wp.to_string_lossy().to_string()
                } else {
                    std::path::PathBuf::from(&p)
                        .join("Pictures")
                        .to_string_lossy()
                        .to_string()
                }
            })
            .unwrap_or_default();
        Self {
            folder: default_dir,
            current_path: String::new(),
            auto_interval_mins: 0,
            transition_style: "crossfade".into(),
            transition_duration_ms: 480,
        }
    }
}

fn default_true_cfg() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PresentationConfig {
    pub settings_header_font: String,
    pub settings_header_size: u32,
    pub settings_subheader_font: String,
    pub settings_subheader_size: u32,
    pub settings_body_font: String,
    pub settings_body_size: u32,
    pub notification_position: String,
    pub notification_style: String,
    pub notification_animation: String,
    pub notification_dismiss_animation: String,
    pub notification_avoid_drawers: bool,
    pub lyrics_position: String,
    #[serde(default)]
    pub lyrics_offsets: std::collections::BTreeMap<String, [u32; 2]>,
    pub lyrics_offset_x: u32,
    pub lyrics_offset_y: u32,
    pub lyrics_avoid_drawers: bool,
    pub reminder_sound: String,
    pub launcher_position: String,
    pub launchpad_mode: String,
    pub launchpad_position: String,
    pub launchpad_sort: std::collections::BTreeMap<String, String>,
    pub quick_controls_order: Vec<String>,
    pub quick_controls_hidden: Vec<String>,
    pub x1_media_source: String,
    pub x1_media_zoom: f64,
    pub x1_media_x: f64,
    pub x1_media_y: f64,
    pub focus_minutes: u32,
    pub media_title_animation: String,
    pub media_title_speed: u32,
    pub media_title_hold_ms: u32,
    pub bar_style: String,
    pub edge_rounding: bool,
    pub edge_radius: u32,
    pub rail_height: u32,
    pub island_radius: u32,
    pub group_padding: u32,
    pub islands: bool,
}

const QUICK_CONTROLS: [&str; 8] = [
    "wifi",
    "bluetooth",
    "hotspot",
    "power_mode",
    "dnd",
    "theme",
    "night_light",
    "magnifier",
];

impl Default for PresentationConfig {
    fn default() -> Self {
        Self {
            settings_header_font: String::new(),
            settings_header_size: 17,
            settings_subheader_font: String::new(),
            settings_subheader_size: 13,
            settings_body_font: String::new(),
            settings_body_size: 12,
            notification_position: "top_right".into(),
            notification_style: "attached".into(),
            notification_animation: "morph".into(),
            notification_dismiss_animation: "slide".into(),
            notification_avoid_drawers: true,
            lyrics_position: "top_left".into(),
            lyrics_offsets: Default::default(),
            lyrics_offset_x: 0,
            lyrics_offset_y: 0,
            lyrics_avoid_drawers: true,
            reminder_sound: "SystemNotification".into(),
            launcher_position: "bottom".into(),
            launchpad_mode: "standalone".into(),
            launchpad_position: "dashboard".into(),
            launchpad_sort: Default::default(),
            quick_controls_order: QUICK_CONTROLS.map(str::to_owned).into(),
            quick_controls_hidden: Vec::new(),
            x1_media_source: String::new(),
            x1_media_zoom: 1.0,
            x1_media_x: 0.0,
            x1_media_y: 0.0,
            focus_minutes: 25,
            media_title_animation: "scroll-hold".into(),
            media_title_speed: 35,
            media_title_hold_ms: 2500,
            bar_style: "solid".into(),
            edge_rounding: false,
            edge_radius: 14,
            rail_height: 0,
            island_radius: 16,
            group_padding: 8,
            islands: false,
        }
    }
}

impl PresentationConfig {
    pub fn normalize(&mut self) {
        self.focus_minutes = self.focus_minutes.clamp(1, 180);
        if self.x1_media_source.len() > 32_768
            || self.x1_media_source.chars().any(char::is_control)
            || (!self.x1_media_source.is_empty()
                && !self
                    .x1_media_source
                    .to_ascii_lowercase()
                    .starts_with("file://"))
        {
            self.x1_media_source.clear();
        }
        self.x1_media_zoom = if self.x1_media_zoom.is_finite() {
            self.x1_media_zoom.clamp(1.0, 3.0)
        } else {
            1.0
        };
        for position in [&mut self.x1_media_x, &mut self.x1_media_y] {
            *position = if position.is_finite() {
                position.clamp(-1.0, 1.0)
            } else {
                0.0
            };
        }
        self.launchpad_sort.retain(|group, mode| {
            !group.trim().is_empty()
                && !group.chars().any(char::is_control)
                && matches!(mode.as_str(), "az" | "za")
        });
        for ids in [
            &mut self.quick_controls_order,
            &mut self.quick_controls_hidden,
        ] {
            let mut seen = std::collections::HashSet::new();
            ids.retain(|id| QUICK_CONTROLS.contains(&id.as_str()) && seen.insert(id.clone()));
        }
        for id in QUICK_CONTROLS {
            if !self
                .quick_controls_order
                .iter()
                .any(|existing| existing == id)
            {
                self.quick_controls_order.push(id.to_owned());
            }
        }
        self.settings_header_size = self.settings_header_size.clamp(14, 26);
        self.settings_subheader_size = self.settings_subheader_size.clamp(11, 20);
        self.settings_body_size = self.settings_body_size.clamp(10, 16);
        for family in [
            &mut self.settings_header_font,
            &mut self.settings_subheader_font,
            &mut self.settings_body_font,
        ] {
            if family.chars().any(char::is_control) || family.chars().count() > 128 {
                family.clear();
            }
        }
        const POSITIONS: &[&str] = &[
            "top_left",
            "top_center",
            "top_right",
            "center_left",
            "center_right",
            "bottom_left",
            "bottom_center",
            "bottom_right",
        ];
        if !POSITIONS.contains(&self.notification_position.as_str()) {
            self.notification_position = "top_right".into();
        }
        if !matches!(self.notification_style.as_str(), "attached" | "floating") {
            self.notification_style = "attached".into();
        }
        if !POSITIONS.contains(&self.lyrics_position.as_str()) {
            self.lyrics_position = "top_left".into();
        }
        // Migrate legacy global offsets once into the active position's per-position slot.
        if (self.lyrics_offset_x > 0 || self.lyrics_offset_y > 0)
            && !self.lyrics_offsets.contains_key(&self.lyrics_position)
        {
            self.lyrics_offsets.insert(
                self.lyrics_position.clone(),
                [self.lyrics_offset_x.min(600), self.lyrics_offset_y.min(600)],
            );
            self.lyrics_offset_x = 0;
            self.lyrics_offset_y = 0;
        }
        self.lyrics_offset_x = self.lyrics_offset_x.min(600);
        self.lyrics_offset_y = self.lyrics_offset_y.min(600);
        self.lyrics_offsets.retain(|pos, pair| {
            if !POSITIONS.contains(&pos.as_str()) {
                return false;
            }
            pair[0] = pair[0].min(600);
            pair[1] = pair[1].min(600);
            pair[0] > 0 || pair[1] > 0
        });
        const SOUND_PRESETS: &[&str] = &[
            "SystemNotification",
            "SystemAsterisk",
            "SystemExclamation",
            "SystemHand",
            "SystemDefault",
            "Silent",
        ];
        let sound_trimmed = self.reminder_sound.trim();
        let valid_wav = (sound_trimmed.contains('\\') || sound_trimmed.contains('/'))
            && sound_trimmed.to_ascii_lowercase().ends_with(".wav")
            && sound_trimmed.len() <= 512
            && !sound_trimmed.chars().any(char::is_control);
        if SOUND_PRESETS.contains(&sound_trimmed) || valid_wav {
            self.reminder_sound = sound_trimmed.to_string();
        } else {
            self.reminder_sound = "SystemNotification".into();
        }
        if !["morph", "slide", "fade", "scale", "bounce"]
            .contains(&self.notification_animation.as_str())
        {
            self.notification_animation = "morph".into();
        }
        if !["slide", "fade", "scale", "off"]
            .contains(&self.notification_dismiss_animation.as_str())
        {
            self.notification_dismiss_animation = "slide".into();
        }
        if !["bottom", "dashboard", "widget"].contains(&self.launcher_position.as_str()) {
            self.launcher_position = "bottom".into();
        }
        if !["standalone", "drawer"].contains(&self.launchpad_mode.as_str()) {
            self.launchpad_mode = "standalone".into();
        }
        if !["dashboard", "widget"].contains(&self.launchpad_position.as_str()) {
            self.launchpad_position = "dashboard".into();
        }
        if ![
            "none",
            "left",
            "right",
            "bounce",
            "bounce-ease",
            "scroll-hold",
        ]
        .contains(&self.media_title_animation.as_str())
        {
            self.media_title_animation = "scroll-hold".into();
        }
        if !["solid", "adaptive"].contains(&self.bar_style.as_str()) {
            self.bar_style = "solid".into();
        }
        self.media_title_speed = self.media_title_speed.clamp(10, 150);
        self.media_title_hold_ms = self.media_title_hold_ms.clamp(250, 10000);
        self.edge_radius = self.edge_radius.min(36);
        self.rail_height = self.rail_height.min(24);
        self.island_radius = self.island_radius.min(36);
        self.group_padding = self.group_padding.min(20);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellConfig {
    pub mode: ShellMode,
    #[serde(default = "default_true_cfg")]
    pub gaming_low_usage: bool,
    /// Opt-in: run Qt Quick with the single-thread `basic` render loop (lower RAM/CPU, may reduce
    /// animation smoothness when many shell windows animate at once). Applied on next shell start.
    #[serde(default)]
    pub low_memory_render_loop: bool,
    pub bar: BarConfig,
    pub border: BorderConfig,
    pub drawers: DrawerConfig,
    pub theme: ThemeConfig,
    pub widgets: WidgetsConfig,
    pub visualizer: VisualizerConfig,
    pub hotkeys: HotkeysConfig,
    pub wallpaper: WallpaperConfig,
    pub presentation: PresentationConfig,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            mode: ShellMode::SafeCompanion,
            gaming_low_usage: true,
            low_memory_render_loop: false,
            bar: BarConfig::default(),
            border: BorderConfig::default(),
            drawers: DrawerConfig::default(),
            theme: ThemeConfig::default(),
            widgets: WidgetsConfig::default(),
            visualizer: VisualizerConfig::default(),
            hotkeys: HotkeysConfig::default(),
            wallpaper: WallpaperConfig::default(),
            presentation: PresentationConfig::default(),
        }
    }
}

impl ShellConfig {
    /// Load configuration or write a clean default config file on first launch.
    pub fn load_or_create(path: &Path) -> Result<(Self, Option<String>)> {
        if !path.exists() {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("failed to create config dir {}", parent.display()))?;
            }
            let default_cfg = Self::default();
            let raw = toml::to_string_pretty(&default_cfg)?;
            fs::write(path, raw)
                .with_context(|| format!("failed to write default config {}", path.display()))?;
            return Ok((default_cfg, None));
        }

        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read config {}", path.display()))?;
        match toml::from_str::<Self>(&raw) {
            Ok(mut cfg) => {
                cfg.widgets.normalize_bar_layout();
                cfg.presentation.normalize();
                cfg.hotkeys.normalize_workspace_shortcuts();
                Ok((cfg, None))
            }
            Err(err) => {
                // Quarantine strategy: never crash the shell on a user typo.
                Ok((
                    Self::default(),
                    Some(format!("Config parse error (using safe defaults): {err}")),
                ))
            }
        }
    }

    pub fn save_atomic(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("toml.tmp");
        let raw = toml::to_string_pretty(self)?;
        fs::write(&tmp, raw)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

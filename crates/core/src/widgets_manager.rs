//! Phase 4: Desktop Widgets & 2-Tier Plugin / Custom Widget Engine.
//!
//! - Built-in Widgets: `builtin:clock`, `builtin:system`, `builtin:media`
//! - Tier 1 Custom QML Widgets: Hot-reloadable folders in `%APPDATA%\Celestia-X1\widgets\<id>\`
//!   containing `manifest.toml` + `Widget.qml`.
//! - Tier 2 Out-of-Process Data Providers: Optional `command` + `interval_sec` in `manifest.toml`
//!   run safely in a background thread (`CREATE_NO_WINDOW`) feeding reactive JSON/text into `widgetData`.

use celestia_protocol::config::{DesktopWidgetLayout, WidgetsConfig};
use celestia_protocol::config_dir;
use celestia_protocol::ipc::DesktopWidgetState;
use serde::Deserialize;
use std::collections::HashMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{info, warn};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct CustomWidgetManifest {
    name: String,
    author: String,
    width: u32,
    height: u32,
    default_x: i32,
    default_y: i32,
    command: String,
    interval_sec: u64,
}

impl Default for CustomWidgetManifest {
    fn default() -> Self {
        Self {
            name: "Custom Widget".into(),
            author: "User".into(),
            width: 240,
            height: 112,
            default_x: 340,
            default_y: 48,
            command: String::new(),
            interval_sec: 15,
        }
    }
}

#[derive(Debug, Clone)]
struct CustomWidgetMeta {
    id: String,
    name: String,
    author: String,
    width: u32,
    height: u32,
    default_x: i32,
    default_y: i32,
    qml_path: String,
    command: String,
    interval_sec: u64,
}

pub struct WidgetsManager {
    widgets_dir: PathBuf,
    custom_defs: Vec<CustomWidgetMeta>,
    provider_data: Arc<Mutex<HashMap<String, String>>>,
    provider_last_run: HashMap<String, Instant>,
    provider_tx: Sender<(String, String)>,
    reload_seq: u64,
    edit_mode: bool,
}

impl WidgetsManager {
    pub fn new(provider_tx: Sender<(String, String)>) -> Self {
        let widgets_dir = config_dir().join("widgets");
        ensure_starter_widget(&widgets_dir);

        let mut mgr = Self {
            widgets_dir,
            custom_defs: Vec::new(),
            provider_data: Arc::new(Mutex::new(HashMap::new())),
            provider_last_run: HashMap::new(),
            provider_tx,
            reload_seq: 1,
            edit_mode: false,
        };
        mgr.scan_custom_widgets();
        mgr
    }

    pub fn widgets_dir_string(&self) -> String {
        self.widgets_dir.to_string_lossy().to_string()
    }

    pub fn set_edit_mode(&mut self, enabled: bool) {
        self.edit_mode = enabled;
    }

    pub fn reload_custom_widgets(&mut self) {
        self.reload_seq += 1;
        self.provider_last_run.clear();
        self.scan_custom_widgets();
        info!(
            "Reloaded {} custom widget(s) from {} (seq={})",
            self.custom_defs.len(),
            self.widgets_dir.display(),
            self.reload_seq
        );
    }

    pub fn apply_provider_result(&mut self, id: String, payload: String) {
        self.provider_data.lock().unwrap().insert(id, payload);
    }

    /// Triggers Tier 2 out-of-process providers for enabled custom widgets whose interval elapsed.
    pub fn poll_providers(&mut self, cfg: &WidgetsConfig) {
        for def in &self.custom_defs {
            if def.command.trim().is_empty() {
                continue;
            }
            let enabled = cfg
                .items
                .iter()
                .find(|i| i.id == def.id)
                .map(|i| i.enabled)
                .unwrap_or(false);
            if !enabled {
                continue;
            }
            let interval = Duration::from_secs(def.interval_sec.max(3));
            let should_run = self
                .provider_last_run
                .get(&def.id)
                .map(|last| last.elapsed() >= interval)
                .unwrap_or(true);
            if !should_run {
                continue;
            }
            self.provider_last_run
                .insert(def.id.clone(), Instant::now());

            let id = def.id.clone();
            let cmd = def.command.clone();
            let tx = self.provider_tx.clone();
            std::thread::spawn(move || {
                if let Some(output) = run_provider_command(&cmd) {
                    let _ = tx.send((id, output));
                }
            });
        }
    }

    pub fn build_states(&self, cfg: &WidgetsConfig) -> Vec<DesktopWidgetState> {
        let mut out = Vec::new();
        let data_map = self.provider_data.lock().unwrap();

        // 1. Built-in Desktop Widgets
        for (id, name, def_en, def_x, def_y, w, h) in [
            (
                "builtin:clock",
                "Desktop Clock",
                true,
                88,
                48,
                252u32,
                118u32,
            ),
            (
                "builtin:system",
                "System Monitor",
                false,
                88,
                184,
                252u32,
                148u32,
            ),
            (
                "builtin:media",
                "Now Playing Card",
                false,
                88,
                350,
                296u32,
                100u32,
            ),
        ] {
            let layout = cfg.items.iter().find(|i| i.id == id);
            out.push(DesktopWidgetState {
                id: id.into(),
                name: name.into(),
                author: "Celestia-X1".into(),
                kind: "builtin".into(),
                enabled: layout.map(|l| l.enabled).unwrap_or(def_en),
                x: layout.map(|l| l.x).unwrap_or(def_x),
                y: layout.map(|l| l.y).unwrap_or(def_y),
                width: w,
                height: h,
                scale: layout.map(|l| l.scale.clamp(0.70, 1.75)).unwrap_or(1.0),
                qml_path: String::new(),
                has_provider: false,
                data_json: String::new(),
                reload_seq: self.reload_seq,
            });
        }

        // 2. Discovered Tier 1 Custom QML Widgets (with optional Tier 2 data)
        for def in &self.custom_defs {
            let layout = cfg.items.iter().find(|i| i.id == def.id);
            out.push(DesktopWidgetState {
                id: def.id.clone(),
                name: def.name.clone(),
                author: def.author.clone(),
                kind: "custom_qml".into(),
                enabled: layout.map(|l| l.enabled).unwrap_or(false),
                x: layout.map(|l| l.x).unwrap_or(def.default_x),
                y: layout.map(|l| l.y).unwrap_or(def.default_y),
                width: def.width,
                height: def.height,
                scale: layout.map(|l| l.scale.clamp(0.70, 1.75)).unwrap_or(1.0),
                qml_path: def.qml_path.clone(),
                has_provider: !def.command.trim().is_empty(),
                data_json: data_map.get(&def.id).cloned().unwrap_or_default(),
                reload_seq: self.reload_seq,
            });
        }

        out
    }

    pub fn is_system_widget_enabled(&self, cfg: &WidgetsConfig) -> bool {
        cfg.items
            .iter()
            .find(|i| i.id == "builtin:system")
            .map(|i| i.enabled)
            .unwrap_or(false)
    }

    pub fn set_widget_enabled(cfg: &mut WidgetsConfig, id: &str, enabled: bool) {
        if let Some(item) = cfg.items.iter_mut().find(|i| i.id == id) {
            item.enabled = enabled;
        } else {
            cfg.items.push(DesktopWidgetLayout {
                id: id.to_string(),
                enabled,
                x: 360,
                y: 64,
                scale: 1.0,
            });
        }
    }

    pub fn move_widget(cfg: &mut WidgetsConfig, id: &str, x: i32, y: i32) {
        let grid = cfg.snap_grid.max(1) as i32;
        let sx = ((x + grid / 2) / grid) * grid;
        let sy = ((y + grid / 2) / grid) * grid;
        if let Some(item) = cfg.items.iter_mut().find(|i| i.id == id) {
            item.x = sx.max(56);
            item.y = sy.max(16);
        } else {
            cfg.items.push(DesktopWidgetLayout {
                id: id.to_string(),
                enabled: true,
                x: sx.max(56),
                y: sy.max(16),
                scale: 1.0,
            });
        }
    }

    pub fn resize_widget(cfg: &mut WidgetsConfig, id: &str, scale: f32) {
        let clamped = scale.clamp(0.70, 1.75);
        if let Some(item) = cfg.items.iter_mut().find(|i| i.id == id) {
            item.scale = clamped;
        } else {
            cfg.items.push(DesktopWidgetLayout {
                id: id.to_string(),
                enabled: true,
                x: 88,
                y: 48,
                scale: clamped,
            });
        }
    }

    pub fn open_widgets_folder(&self) {
        if let Err(err) = fs::create_dir_all(&self.widgets_dir)
            .map_err(anyhow::Error::from)
            .and_then(|()| {
                crate::launcher::shell_launch(&self.widgets_dir.to_string_lossy(), false)
            })
        {
            warn!(%err, "Cannot open the widgets folder");
        }
    }

    fn scan_custom_widgets(&mut self) {
        self.custom_defs.clear();
        let Ok(entries) = fs::read_dir(&self.widgets_dir) else {
            return;
        };

        for entry in entries.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let qml_file = dir.join("Widget.qml");
            if !qml_file.exists() {
                continue;
            }
            let folder_name = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("custom")
                .to_string();
            let id = format!("custom:{folder_name}");

            let manifest_path = dir.join("manifest.toml");
            let manifest: CustomWidgetManifest = fs::read_to_string(&manifest_path)
                .ok()
                .and_then(|raw| toml::from_str(&raw).ok())
                .unwrap_or_else(|| CustomWidgetManifest {
                    name: folder_name.clone(),
                    ..Default::default()
                });

            self.custom_defs.push(CustomWidgetMeta {
                id,
                name: manifest.name,
                author: manifest.author,
                width: manifest.width.clamp(120, 720),
                height: manifest.height.clamp(60, 520),
                default_x: manifest.default_x,
                default_y: manifest.default_y,
                qml_path: qml_file.to_string_lossy().to_string(),
                command: manifest.command,
                interval_sec: manifest.interval_sec,
            });
        }

        self.custom_defs.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
        });
    }
}

fn run_provider_command(cmd_str: &str) -> Option<String> {
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", cmd_str])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        warn!("Custom widget provider exited with {:?}", output.status);
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn ensure_starter_widget(widgets_dir: &Path) {
    let sample_dir = widgets_dir.join("hello-custom");
    if sample_dir.exists() {
        return;
    }
    if fs::create_dir_all(&sample_dir).is_err() {
        return;
    }

    let manifest = r#"# Celestia-X1 Tier-1 + Tier-2 Custom Widget Starter Template
name = "Uptime & Host (Sample)"
author = "Celestia-X1 SDK"
width = 252
height = 96
default_x = 368
default_y = 48

# Optional Tier-2 Out-of-Process Data Provider (JSON or plain text -> available as `widgetData` in Widget.qml!)
command = "$up = (Get-Date) - (Get-CimInstance Win32_OperatingSystem).LastBootUpTime; @{ host = $env:COMPUTERNAME; uptime = ('{0}h {1}m' -f [int]$up.TotalHours, $up.Minutes) } | ConvertTo-Json -Compress"
interval_sec = 30
"#;

    let qml = r#"import QtQuick
import QtQuick.Layouts
import CelestiaUI

// Sample Custom QML Widget (Hot-Reloadable!)
// Available context properties:
// - `Core.*`       : live Celestia-X1 telemetry (timeHm, cpuPercent, mediaTitle, volumePercent, ...)
// - `Theme.*`      : live Material You dynamic palette (surface, accent, textPrimary, textSecondary, ...)
// - `widgetData`   : parsed JSON object (or string) emitted by your optional `command` in manifest.toml
Item {
    anchors.fill: parent

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 14
        spacing: 4

        RowLayout {
            Layout.fillWidth: true
            spacing: 6
            FluentIcon { glyph: "\uE7F8"; size: 14; color: Theme.accent }
            Text {
                text: "CUSTOM WIDGET SDK"
                font.pixelSize: 10
                font.bold: true
                color: Theme.textSecondary
                Layout.fillWidth: true
            }
            Text {
                text: Core.timeHm
                font.pixelSize: 11
                font.bold: true
                color: Theme.accent
            }
        }

        Text {
            text: (widgetData && widgetData.host) ? widgetData.host : "Celestia-X1"
            font.pixelSize: 17
            font.bold: true
            color: Theme.textPrimary
        }

        Text {
            text: (widgetData && widgetData.uptime) ? ("System Uptime: " + widgetData.uptime) : "Edit Widget.qml & hit Reload!"
            font.pixelSize: 11
            color: Theme.textSecondary
        }
    }
}
"#;

    let _ = fs::write(sample_dir.join("manifest.toml"), manifest);
    let _ = fs::write(sample_dir.join("Widget.qml"), qml);
    info!(
        "Created starter custom widget template at {}",
        sample_dir.display()
    );
}

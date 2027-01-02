pub mod config;
pub mod ipc;
pub mod lease;

use std::path::PathBuf;

pub const APP_NAME: &str = "Celestia-X1";
pub const PIPE_NAME: &str = r"\\.\pipe\CelestiaX1Core";
pub const INSTANCE_MUTEX_NAME: &str = r"Local\CelestiaX1SingleInstance";
pub const SHUTDOWN_EVENT_NAME: &str = r"Local\CelestiaX1Shutdown";
pub const WATCHDOG_READY_EVENT_PREFIX: &str = r"Local\CelestiaX1WatchdogReady_";
pub const WATCHDOG_RELEASE_EVENT_PREFIX: &str = r"Local\CelestiaX1WatchdogRelease_";
pub const KEYHOOK_TASK_NAME: &str = r"\CelestiaX1KeyHook";

/// User configuration directory (`%USERPROFILE%\.config\Celestia-X1`, matching YASB).
pub fn config_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        PathBuf::from(profile).join(".config").join(APP_NAME)
    } else if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join(APP_NAME)
    } else {
        PathBuf::from(".").join(".celestia-config")
    }
}

/// Legacy Roaming config directory (`%APPDATA%\Celestia-X1`) used prior to `~/.config/Celestia-X1`.
pub fn legacy_roaming_config_dir() -> Option<PathBuf> {
    std::env::var("APPDATA")
        .ok()
        .map(|a| PathBuf::from(a).join(APP_NAME))
}

/// One-time non-destructive migration from `%APPDATA%\Celestia-X1` to `%USERPROFILE%\.config\Celestia-X1`.
pub fn migrate_legacy_config_if_needed() {
    let target = config_dir();
    if target.join("config.toml").exists() {
        return;
    }
    let Some(legacy) = legacy_roaming_config_dir() else {
        return;
    };
    if !legacy.exists() || legacy == target {
        return;
    }
    let _ = std::fs::create_dir_all(&target);
    fn copy_recursive(src: &std::path::Path, dst: &std::path::Path) {
        let Ok(entries) = std::fs::read_dir(src) else {
            return;
        };
        for ent in entries.flatten() {
            let sp = ent.path();
            let dp = dst.join(ent.file_name());
            if sp.is_dir() {
                let _ = std::fs::create_dir_all(&dp);
                copy_recursive(&sp, &dp);
            } else if !dp.exists() {
                let _ = std::fs::copy(&sp, &dp);
            }
        }
    }
    copy_recursive(&legacy, &target);
}

/// Ephemeral runtime state, leases, and logs (`%LOCALAPPDATA%\Celestia-X1`).
pub fn state_dir() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join(APP_NAME)
    } else {
        PathBuf::from(".").join(".celestia-state")
    }
}

pub fn config_file_path() -> PathBuf {
    config_dir().join("config.toml")
}

pub fn runtime_lease_path() -> PathBuf {
    state_dir().join("runtime-lease.json")
}

pub fn system_ledger_path() -> PathBuf {
    state_dir().join("system-ledger.json")
}

#[cfg(test)]
mod tests {
    use super::config::{BarPosition, ShellConfig, ShellMode};
    use super::ipc::{CoreToUi, RunningWindowItem, UiToCore};
    use super::lease::RuntimeLease;
    use std::fs;

    #[test]
    fn quick_control_commands() {
        for (command, name) in [
            (UiToCore::ToggleHotspot, "toggle_hotspot"),
            (UiToCore::ToggleNightLight, "toggle_night_light"),
            (UiToCore::ActivateMagnifier, "activate_magnifier"),
        ] {
            let wire = serde_json::json!({"type": name});
            assert_eq!(serde_json::to_value(command).unwrap(), wire);
            serde_json::from_value::<UiToCore>(wire).unwrap();
        }
    }

    #[test]
    fn config_quarantines_invalid_toml_safely() {
        let dir = std::env::temp_dir().join("celestia_x1_test_cfg");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("broken.toml");
        fs::write(&path, "mode = [invalid_syntax").unwrap();

        let (cfg, warn) = ShellConfig::load_or_create(&path).unwrap();
        assert_eq!(cfg.mode, ShellMode::SafeCompanion);
        assert_eq!(cfg.bar.position, BarPosition::Left);
        assert!(warn.is_some());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn runtime_lease_roundtrips_atomically() {
        let dir = std::env::temp_dir().join("celestia_x1_test_lease");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("runtime-lease.json");

        let lease = RuntimeLease::new(12345, 2, true, true);
        lease.write_atomic(&path).unwrap();
        let loaded = RuntimeLease::read(&path).unwrap();

        assert_eq!(loaded.owner_pid, 12345);
        assert_eq!(loaded.original_taskbar_appbar_state, 2);
        assert!(loaded.taskbar_was_hidden_by_shell);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_close_and_window_snapshot_remain_readable() {
        let close = r#"{"type":"close_window","hwnd":42}"#;
        assert!(matches!(
            serde_json::from_str::<UiToCore>(close).unwrap(),
            UiToCore::CloseWindow { hwnd: 42 }
        ));
        let item: RunningWindowItem = serde_json::from_str(
            r#"{"hwnd":42,"title":"A","exe_name":"A","exe_path":"A.exe","active":true,"minimized":false}"#,
        )
        .unwrap();
        assert_eq!(item.pid, 0);
        assert!(item.process_created.is_empty());
        assert!(
            serde_json::from_str::<UiToCore>(r#"{"type":"close_window_checked","hwnd":42}"#)
                .is_err()
        );
    }

    #[test]
    fn ipc_messages_serialize_to_single_line_ndjson() {
        let cmd = UiToCore::SetShellMode {
            mode: ShellMode::SoftReplacement,
        };
        let raw = serde_json::to_string(&cmd).unwrap();
        assert!(!raw.contains('\n'));
        let decoded: UiToCore = serde_json::from_str(&raw).unwrap();
        match decoded {
            UiToCore::SetShellMode { mode } => assert_eq!(mode, ShellMode::SoftReplacement),
            _ => panic!("unexpected variant"),
        }

        let close = UiToCore::CloseWindowChecked {
            hwnd: 0x1234,
            pid: 321,
            exe_path: r"C:\Apps\Editor.exe".into(),
            process_created: "134876543210987654".into(),
        };
        let raw = serde_json::to_string(&close).unwrap();
        let decoded: UiToCore = serde_json::from_str(&raw).unwrap();
        match decoded {
            UiToCore::CloseWindowChecked {
                hwnd,
                pid,
                exe_path,
                process_created,
            } => {
                assert_eq!(hwnd, 0x1234);
                assert_eq!(pid, 321);
                assert_eq!(exe_path, r"C:\Apps\Editor.exe");
                assert_eq!(process_created, "134876543210987654");
            }
            _ => panic!("unexpected variant"),
        }

        let toast = CoreToUi::Toast {
            level: "info".into(),
            message: "ok".into(),
        };
        assert!(serde_json::to_string(&toast).unwrap().contains("toast"));
    }

    #[test]
    fn lyric_word_timing_roundtrips_and_legacy_cache_remains_readable() {
        let legacy = serde_json::json!({"time_ms": 1000, "text": "A < B & C"});
        let line: super::ipc::LyricLineItem = serde_json::from_value(legacy.clone()).unwrap();
        assert!(line.words.is_empty());
        assert_eq!(line.end_ms, None);
        assert_eq!(serde_json::to_value(line).unwrap(), legacy);
        let timed = serde_json::json!({"time_ms": 1000, "end_ms": 2500, "text": "A < B & C",
            "words": [{"start_ms": 1200, "end_ms": 1800, "text": "A < B & C"}]});
        let line: super::ipc::LyricLineItem = serde_json::from_value(timed.clone()).unwrap();
        assert_eq!(line.words[0].start_ms, 1200);
        assert_eq!(line.words[0].end_ms, 1800);
        assert_eq!(line.words[0].start_utf16, None);
        assert_eq!(line.words[0].end_utf16, None);
        assert_eq!(serde_json::to_value(line).unwrap(), timed);
        let ranged = serde_json::json!({"time_ms": 1000, "text": "la la",
            "words": [{"start_ms": 5000, "end_ms": 6000, "text": "la", "start_utf16": 3, "end_utf16": 5}]});
        let line: super::ipc::LyricLineItem = serde_json::from_value(ranged.clone()).unwrap();
        assert_eq!(line.words[0].start_utf16, Some(3));
        assert_eq!(line.words[0].end_utf16, Some(5));
        assert_eq!(serde_json::to_value(line).unwrap(), ranged);
    }

    #[test]
    fn lyrics_whitelist_defaults_and_empty_list_survive_serialization() {
        let old: ShellConfig = toml::from_str("[widgets.lyrics]\ncache_enabled = false").unwrap();
        assert!(!old.widgets.lyrics.cache_enabled);
        assert!(old
            .widgets
            .lyrics
            .whitelist
            .iter()
            .any(|app| app == "spotify"));
        let cfg: ShellConfig = toml::from_str("[widgets.lyrics]\nwhitelist = []").unwrap();
        assert!(cfg.widgets.lyrics.whitelist.is_empty());
        let roundtrip: ShellConfig = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert!(roundtrip.widgets.lyrics.whitelist.is_empty());
        for name in ["add_lyrics_whitelist", "remove_lyrics_whitelist"] {
            let wire = serde_json::json!({"type": name, "app": "spotify.exe"});
            let decoded: UiToCore = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(serde_json::to_value(decoded).unwrap(), wire);
        }
        let mut legacy_media = serde_json::to_value(super::ipc::MediaInfo::default()).unwrap();
        legacy_media.as_object_mut().unwrap().remove("app_id");
        let media: super::ipc::MediaInfo = serde_json::from_value(legacy_media).unwrap();
        assert!(media.app_id.is_empty());
    }

    #[test]
    fn existing_config_accepts_new_presentation_defaults() {
        let cfg: ShellConfig =
            toml::from_str("mode = 'safe_companion'\n[bar]\nposition = 'bottom'\nwidth = 60\n")
                .unwrap();
        assert_eq!(cfg.bar.position, BarPosition::Bottom);
        assert_eq!(cfg.bar.width, 60);
        assert_eq!(cfg.presentation.notification_position, "top_right");
        assert_eq!(cfg.presentation.notification_style, "attached");
        assert_eq!(cfg.presentation.media_title_animation, "scroll-hold");
        assert_eq!(cfg.presentation.focus_minutes, 25);
        assert!(cfg.presentation.launchpad_sort.is_empty());
        assert!(cfg.presentation.x1_media_source.is_empty());
        assert_eq!(cfg.presentation.x1_media_zoom, 1.0);
        let restored: ShellConfig = toml::from_str(&toml::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(restored.presentation.media_title_hold_ms, 2500);
    }

    #[test]
    fn x1_media_crop_persists_and_normalizes() {
        let path = std::env::temp_dir().join(format!("cx1-x1-media-{}.toml", std::process::id()));
        let mut cfg = ShellConfig::default();
        cfg.presentation.x1_media_source = "file:///C:/Users/test/photo%20one.gif".into();
        cfg.presentation.x1_media_zoom = 2.25;
        cfg.presentation.x1_media_x = -0.5;
        cfg.presentation.x1_media_y = 0.75;
        cfg.save_atomic(&path).unwrap();

        let (loaded, warning) = ShellConfig::load_or_create(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(warning.is_none());
        assert_eq!(
            loaded.presentation.x1_media_source,
            "file:///C:/Users/test/photo%20one.gif"
        );
        assert_eq!(loaded.presentation.x1_media_zoom, 2.25);
        assert_eq!(loaded.presentation.x1_media_x, -0.5);
        assert_eq!(loaded.presentation.x1_media_y, 0.75);

        let mut presentation = loaded.presentation;
        presentation.x1_media_zoom = 8.0;
        presentation.x1_media_x = f64::NAN;
        presentation.x1_media_y = -2.0;
        presentation.normalize();
        assert_eq!(presentation.x1_media_zoom, 3.0);
        assert_eq!(presentation.x1_media_x, 0.0);
        assert_eq!(presentation.x1_media_y, -1.0);

        presentation.x1_media_source.push('\n');
        presentation.normalize();
        assert!(presentation.x1_media_source.is_empty());
        presentation.x1_media_source = "https://example.invalid/x1.gif".into();
        presentation.normalize();
        assert!(presentation.x1_media_source.is_empty());
        presentation.x1_media_source = format!("file:///{}", "a".repeat(32_768));
        presentation.normalize();
        assert!(presentation.x1_media_source.is_empty());
    }

    #[test]
    fn launchpad_groups_and_focus_survive_restart() {
        let mut cfg = ShellConfig::default();
        let path = std::env::temp_dir().join(format!("cx1-launchpad-{}.toml", std::process::id()));
        cfg.presentation.focus_minutes = 52;
        cfg.presentation.launchpad_sort = [
            ("All".into(), "az".into()),
            ("Work.Apps".into(), "za".into()),
            ("Other".into(), "unknown".into()),
        ]
        .into();
        cfg.save_atomic(&path).unwrap();
        let (loaded, warning) = ShellConfig::load_or_create(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(warning.is_none());
        let mut p = loaded.presentation;
        assert_eq!(p.focus_minutes, 52);
        assert_eq!(p.launchpad_sort.len(), 2);
        assert_eq!(p.launchpad_sort["All"], "az");
        assert_eq!(p.launchpad_sort["Work.Apps"], "za");
        for (minutes, expected) in [(0, 1), (181, 180)] {
            p.focus_minutes = minutes;
            p.normalize();
            assert_eq!(p.focus_minutes, expected);
        }
    }

    #[test]
    fn quick_control_layout_normalizes_and_survives_restart() {
        let mut cfg: ShellConfig = toml::from_str("[presentation]\nbar_style = 'solid'").unwrap();
        let default_order = cfg.presentation.quick_controls_order.clone();
        assert_eq!(default_order.len(), 8);
        assert!(cfg.presentation.quick_controls_hidden.is_empty());

        cfg.presentation.quick_controls_order = [
            "bluetooth",
            "wifi",
            "wifi",
            "unknown",
            "theme",
            "dnd",
            "hotspot",
            "power_mode",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        cfg.presentation.quick_controls_hidden = ["wifi", "wifi", "unknown"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        cfg.presentation.normalize();
        assert_eq!(
            cfg.presentation.quick_controls_order,
            [
                "bluetooth",
                "wifi",
                "theme",
                "dnd",
                "hotspot",
                "power_mode",
                "night_light",
                "magnifier"
            ]
            .map(str::to_owned)
        );
        assert_eq!(cfg.presentation.quick_controls_hidden, ["wifi"]);

        let path =
            std::env::temp_dir().join(format!("cx1-quick-controls-{}.toml", std::process::id()));
        cfg.save_atomic(&path).unwrap();
        let (loaded, warning) = ShellConfig::load_or_create(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(warning.is_none());
        assert_eq!(
            loaded.presentation.quick_controls_order,
            cfg.presentation.quick_controls_order
        );
        assert_eq!(loaded.presentation.quick_controls_hidden, ["wifi"]);
    }

    #[test]
    fn numeric_settings_survive_atomic_save() {
        let path = std::env::temp_dir().join(format!("cx1-steppers-{}.toml", std::process::id()));
        let mut cfg = ShellConfig::default();
        cfg.widgets.clock_auto_place_duration_ms = 1200;
        cfg.widgets.lyrics.karaoke_offset_ms = -2000;
        cfg.widgets.lyrics.line_spacing = 4;
        cfg.widgets.lyrics.click_through = true;
        cfg.widgets.lyrics.hide_in_fullscreen = true;
        cfg.presentation
            .lyrics_offsets
            .insert("top_center".into(), [0, 26]);
        cfg.presentation
            .lyrics_offsets
            .insert("bottom_left".into(), [120, 85]);
        cfg.presentation.reminder_sound = "SystemAsterisk".into();
        cfg.visualizer.bar_width = 12;
        cfg.visualizer.bg_opacity = 1.0;
        cfg.wallpaper.transition_duration_ms = 1040;
        cfg.save_atomic(&path).unwrap();
        let (loaded, warning) = ShellConfig::load_or_create(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(warning.is_none());
        assert_eq!(loaded.widgets.clock_auto_place_duration_ms, 1200);
        assert_eq!(loaded.widgets.lyrics.karaoke_offset_ms, -2000);
        assert_eq!(loaded.widgets.lyrics.line_spacing, 4);
        assert!(loaded.widgets.lyrics.click_through);
        assert!(loaded.widgets.lyrics.hide_in_fullscreen);
        assert_eq!(
            loaded.presentation.lyrics_offsets.get("top_center"),
            Some(&[0, 26])
        );
        assert_eq!(
            loaded.presentation.lyrics_offsets.get("bottom_left"),
            Some(&[120, 85])
        );
        assert_eq!(loaded.presentation.reminder_sound, "SystemAsterisk");
        assert_eq!(loaded.visualizer.bar_width, 12);
        assert_eq!(loaded.visualizer.bg_opacity, 1.0);
        assert_eq!(loaded.wallpaper.transition_duration_ms, 1040);
    }

    #[test]
    fn settings_text_roundtrip_and_bounds() {
        let mut cfg: ShellConfig =
            toml::from_str("[presentation]\nbar_style = 'adaptive'").unwrap();
        let p = &mut cfg.presentation;
        assert_eq!(p.settings_body_size, 12);
        p.settings_header_font = "Georgia".into();
        p.settings_subheader_font = "Tahoma".into();
        p.settings_body_font = "Segoe UI".into();
        p.settings_header_size = 30;
        p.settings_subheader_size = 10;
        p.settings_body_size = 15;
        p.normalize();
        let saved = toml::to_string(&cfg).unwrap();
        let p = toml::from_str::<ShellConfig>(&saved).unwrap().presentation;
        assert_eq!(p.settings_header_font, "Georgia");
        assert_eq!(p.settings_subheader_font, "Tahoma");
        assert_eq!(p.settings_body_font, "Segoe UI");
        assert_eq!(p.settings_header_size, 26);
        assert_eq!(p.settings_subheader_size, 11);
        assert_eq!(p.settings_body_size, 15);
        assert_eq!(p.bar_style, "adaptive");
    }

    #[test]
    fn presentation_rejects_invalid_choices_and_bounds() {
        let mut cfg = super::config::PresentationConfig::default();
        cfg.notification_position = "outside_screen".into();
        cfg.notification_style = "invalid".into();
        cfg.launchpad_mode = "unknown".into();
        cfg.media_title_speed = 0;
        cfg.media_title_hold_ms = u32::MAX;
        cfg.edge_radius = u32::MAX;
        cfg.lyrics_position = "top_center".into();
        cfg.lyrics_offset_x = 9999;
        cfg.lyrics_offset_y = 9999;
        cfg.lyrics_offsets.insert("invalid_pos".into(), [10, 20]);
        cfg.reminder_sound = "not_a_real_preset".into();
        cfg.normalize();
        assert_eq!(cfg.notification_position, "top_right");
        assert_eq!(cfg.notification_style, "attached");
        cfg.notification_style = "floating".into();
        cfg.normalize();
        assert_eq!(cfg.notification_style, "floating");
        assert_eq!(cfg.launchpad_mode, "standalone");
        assert_eq!(cfg.media_title_speed, 10);
        assert_eq!(cfg.media_title_hold_ms, 10000);
        assert_eq!(cfg.edge_radius, 36);
        assert_eq!(cfg.lyrics_offset_x, 0);
        assert_eq!(cfg.lyrics_offset_y, 0);
        assert_eq!(cfg.lyrics_offsets.get("top_center"), Some(&[600, 600]));
        assert!(!cfg.lyrics_offsets.contains_key("invalid_pos"));
        assert_eq!(cfg.reminder_sound, "SystemNotification");
        let patch: UiToCore = serde_json::from_str(r#"{"type":"update_presentation_config","patch":{"notification_position":"bottom_center"}}"#).unwrap();
        match patch {
            UiToCore::UpdatePresentationConfig { patch } => {
                assert_eq!(patch["notification_position"], "bottom_center")
            }
            _ => panic!("incorrect presentation command"),
        }
    }
}

//! Persistent Calendar Events & Reminders Store (`%USERPROFILE%\.config\Celestia-X1\calendar_events.json`)
//! with scheduled time notifications and configurable Win32 notification sound playback.

use celestia_protocol::config_dir;
use celestia_protocol::ipc::CalendarEventItem;
use std::ffi::{c_void, OsStr};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use tracing::warn;

#[link(name = "winmm")]
extern "system" {
    fn PlaySoundW(psz_sound: *const u16, hmod: *mut c_void, fdw_sound: u32) -> i32;
}

const SND_ASYNC: u32 = 0x0001;
const SND_NODEFAULT: u32 = 0x0002;
const SND_ALIAS: u32 = 0x0001_0000;
const SND_FILENAME: u32 = 0x0002_0000;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

/// Normalize optional `HH:MM` (24-hour) input into zero-padded `"HH:MM"`, or `""` when empty/invalid.
pub fn normalize_time_hm(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let Some((h_str, m_str)) = trimmed.split_once(':') else {
        return String::new();
    };
    let (Ok(h), Ok(m)) = (h_str.trim().parse::<u32>(), m_str.trim().parse::<u32>()) else {
        return String::new();
    };
    if h > 23 || m > 59 {
        return String::new();
    }
    format!("{h:02}:{m:02}")
}

/// Non-blocking Win32 reminder sound playback (built-in Windows sound alias or custom `.wav` file).
pub fn play_reminder_sound(sound_spec: &str) {
    let spec = sound_spec.trim();
    if spec.eq_ignore_ascii_case("silent") || spec.eq_ignore_ascii_case("off") {
        return;
    }
    let builtin = matches!(
        spec,
        "SystemNotification"
            | "SystemAsterisk"
            | "SystemExclamation"
            | "SystemHand"
            | "SystemDefault"
    );
    unsafe {
        if !spec.is_empty() && !builtin && Path::new(spec).is_file() {
            let wide = to_wide(spec);
            if PlaySoundW(
                wide.as_ptr(),
                std::ptr::null_mut(),
                SND_FILENAME | SND_ASYNC | SND_NODEFAULT,
            ) != 0
            {
                return;
            }
        }
        let alias = if builtin { spec } else { "SystemNotification" };
        let wide = to_wide(alias);
        let _ = PlaySoundW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

pub struct CalendarStore {
    path: PathBuf,
    events: Vec<CalendarEventItem>,
    next_id: u64,
}

impl CalendarStore {
    pub fn load() -> Self {
        let path = config_dir().join("calendar_events.json");
        let events: Vec<CalendarEventItem> = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        let next_id = events.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        Self {
            path,
            events,
            next_id,
        }
    }

    pub fn list(&self) -> Vec<CalendarEventItem> {
        self.events.clone()
    }

    pub fn add(
        &mut self,
        date: String,
        title: String,
        time_hm: String,
    ) -> Option<CalendarEventItem> {
        let trimmed = title.trim().to_string();
        if trimmed.is_empty() || date.trim().is_empty() {
            return None;
        }
        let item = CalendarEventItem {
            id: self.next_id,
            date: date.trim().to_string(),
            title: trimmed,
            time_hm: normalize_time_hm(&time_hm),
            notified: false,
        };
        self.next_id += 1;
        self.events.push(item.clone());
        self.events
            .sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.time_hm.cmp(&b.time_hm)));
        self.save();
        Some(item)
    }

    /// Return any timed reminders whose `date` and `time_hm` match `date_ymd` & `time_hm` and mark them notified.
    pub fn take_due_reminders(&mut self, date_ymd: &str, time_hm: &str) -> Vec<CalendarEventItem> {
        let mut due = Vec::new();
        for ev in &mut self.events {
            if !ev.notified
                && ev.date == date_ymd
                && !ev.time_hm.is_empty()
                && ev.time_hm == time_hm
            {
                ev.notified = true;
                due.push(ev.clone());
            }
        }
        if !due.is_empty() {
            self.save();
        }
        due
    }

    pub fn delete(&mut self, id: u64) -> bool {
        let before = self.events.len();
        self.events.retain(|e| e.id != id);
        if self.events.len() != before {
            self.save();
            true
        } else {
            false
        }
    }

    fn save(&self) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.events) {
            let tmp = self.path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                if let Err(err) = fs::rename(&tmp, &self.path) {
                    warn!("Failed to persist calendar_events.json: {err}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminder_time_normalizes_and_fires_once() {
        assert_eq!(normalize_time_hm("9:5"), "09:05");
        assert_eq!(normalize_time_hm("23:59"), "23:59");
        assert_eq!(normalize_time_hm("24:00"), "");
        assert_eq!(normalize_time_hm("abc"), "");

        let path = std::env::temp_dir().join(format!("cx1-cal-test-{}.json", std::process::id()));
        let mut store = CalendarStore {
            path: path.clone(),
            events: Vec::new(),
            next_id: 1,
        };
        let added = store
            .add("2026-12-17".into(), "Standup".into(), "9:30".into())
            .unwrap();
        assert_eq!(added.time_hm, "09:30");
        assert!(store.take_due_reminders("2026-12-17", "09:29").is_empty());
        let fired = store.take_due_reminders("2026-12-17", "09:30");
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].title, "Standup");
        // Must not fire a second time on the next tick in the same minute.
        assert!(store.take_due_reminders("2026-12-17", "09:30").is_empty());
        let _ = fs::remove_file(path);
    }
}

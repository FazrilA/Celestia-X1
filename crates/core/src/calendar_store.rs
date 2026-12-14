//! Persistent Calendar Events & Reminders Store (`%APPDATA%\Celestia-X1\calendar_events.json`).

use celestia_protocol::config_dir;
use celestia_protocol::ipc::CalendarEventItem;
use std::fs;
use std::path::PathBuf;
use tracing::warn;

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
            time_hm: time_hm.trim().to_string(),
        };
        self.next_id += 1;
        self.events.push(item.clone());
        self.events
            .sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.time_hm.cmp(&b.time_hm)));
        self.save();
        Some(item)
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

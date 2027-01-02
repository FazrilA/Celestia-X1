use anyhow::{Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// Ephemeral runtime lease written BEFORE mutating Windows taskbar visibility.
/// Read by `celestia-watchdog.exe` and `celestia-rescue.exe` on crash or recovery.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeLease {
    pub schema_version: u32,
    pub created_at_utc: String,
    pub owner_pid: u32,
    pub taskbar_was_hidden_by_shell: bool,
    /// Original SHAppBarMessage ABM_GETSTATE value (bit 0 = ABS_AUTOHIDE, bit 1 = ABS_ALWAYSONTOP).
    pub original_taskbar_appbar_state: u32,
    pub primary_tray_was_visible: bool,
    pub secondary_trays_were_visible: bool,
    /// Physical monitor bounds and the original bottom work-area edge, for crash recovery.
    #[serde(default)]
    pub taskbar_edges: Vec<[i32; 5]>,
}

impl RuntimeLease {
    pub fn new(
        owner_pid: u32,
        original_taskbar_appbar_state: u32,
        primary_tray_was_visible: bool,
        secondary_trays_were_visible: bool,
    ) -> Self {
        Self {
            schema_version: 1,
            created_at_utc: Utc::now().to_rfc3339(),
            owner_pid,
            taskbar_was_hidden_by_shell: true,
            original_taskbar_appbar_state,
            primary_tray_was_visible,
            secondary_trays_were_visible,
            taskbar_edges: Vec::new(),
        }
    }

    pub fn write_atomic(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create lease dir {}", parent.display()))?;
        }
        let tmp = path.with_extension("json.tmp");
        let payload = serde_json::to_string_pretty(self)?;
        fs::write(&tmp, payload)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn read(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read runtime lease {}", path.display()))?;
        Ok(serde_json::from_str(&raw)?)
    }
}

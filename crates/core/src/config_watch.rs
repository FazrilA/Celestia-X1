//! Hot-reload watcher for `%APPDATA%\Celestia-X1\config.toml`.

use anyhow::Result;
use celestia_protocol::config::ShellConfig;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use tracing::{info, warn};

pub fn start_config_watcher(
    config_path: PathBuf,
    on_reload: Sender<(ShellConfig, Option<String>)>,
) -> Result<RecommendedWatcher> {
    let watch_dir = config_path
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let target_name = config_path.file_name().map(|n| n.to_os_string());

    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if let Ok(event) = res {
            let matches = event
                .paths
                .iter()
                .any(|p| p.file_name().map(|n| n.to_os_string()) == target_name);
            if matches && (event.kind.is_modify() || event.kind.is_create()) {
                match ShellConfig::load_or_create(&config_path) {
                    Ok((cfg, warning)) => {
                        info!("Hot-reloaded config.toml");
                        let _ = on_reload.send((cfg, warning));
                    }
                    Err(err) => warn!("Config hot-reload error: {err}"),
                }
            }
        }
    })?;

    watcher.watch(&watch_dir, RecursiveMode::NonRecursive)?;
    info!("Watching config directory {}", watch_dir.display());
    Ok(watcher)
}

//! Native Windows Wallpaper Switcher (YASB-like experience + Smooth Transition coordination).
//!
//! - Scans the configured wallpaper folder for JPG/PNG/BMP/WEBP
//! - Applies wallpaper natively via `SystemParametersInfoW(SPI_SETDESKWALLPAPER)` (auto-converting WebP -> PNG)
//! - Tracks `previous_path`, `current_path`, and `transition_seq` so the Qt transition overlay animates
//!   smoothly (Crossfade / Fade / Slide / Zoom) with zero flickering
//! - Supports Next, Previous, Random, Direct Select, and Auto-Rotate Interval!

use celestia_protocol::config::WallpaperConfig;
use celestia_protocol::ipc::WallpaperState;
use celestia_protocol::state_dir;
use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::{info, warn};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETDESKWALLPAPER,
    SPI_SETDESKWALLPAPER,
};

pub struct WallpaperManager {
    folder: String,
    items: Vec<String>,
    current_path: String,
    previous_path: String,
    transition_seq: u64,
    last_rotate_at: Instant,
}

impl WallpaperManager {
    pub fn new(cfg: &WallpaperConfig) -> Self {
        let current_win = read_current_windows_wallpaper().unwrap_or_default();
        let current_path = if !current_win.is_empty() {
            current_win
        } else {
            cfg.current_path.clone()
        };
        let mut mgr = Self {
            folder: cfg.folder.clone(),
            items: Vec::new(),
            current_path,
            previous_path: String::new(),
            transition_seq: 0,
            last_rotate_at: Instant::now(),
        };
        mgr.rescan();
        mgr
    }

    pub fn rescan(&mut self) {
        self.items.clear();
        let dir = Path::new(&self.folder);
        if !dir.exists() || !dir.is_dir() {
            return;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for ent in entries.flatten() {
            let p = ent.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "bmp" | "webp") {
                self.items.push(p.to_string_lossy().to_string());
            }
        }
        self.items
            .sort_by(|a, b| a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase()));
    }

    pub fn set_folder(&mut self, folder: String) {
        self.folder = folder.trim().trim_matches('"').to_string();
        self.rescan();
    }

    pub fn state(&self) -> WallpaperState {
        let idx = self
            .items
            .iter()
            .position(|p| p.eq_ignore_ascii_case(&self.current_path))
            .map(|i| i as i32)
            .unwrap_or(-1);
        WallpaperState {
            folder: self.folder.clone(),
            current_path: self.current_path.clone(),
            previous_path: self.previous_path.clone(),
            items: self.items.clone(),
            current_index: idx,
            transition_seq: self.transition_seq,
        }
    }

    pub fn select(&mut self, path: &str) -> bool {
        let p = Path::new(path);
        if !p.is_file() {
            return false;
        }
        let prev = if !self.current_path.is_empty() {
            self.current_path.clone()
        } else {
            read_current_windows_wallpaper().unwrap_or_default()
        };

        // Apply Windows wallpaper on a tiny background delay (220ms) so Qt's GPU WallpaperTransitionWindow
        // covers the desktop with `previous_path` FIRST and plays a 100% flicker-free 60fps transition!
        self.previous_path = prev;
        self.current_path = path.to_string();
        self.transition_seq = self.transition_seq.wrapping_add(1);
        self.last_rotate_at = Instant::now();
        info!("Wallpaper transition queued -> {}", path);

        let src_path = p.to_path_buf();
        std::thread::spawn(move || {
            let apply_path = match src_path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("webp"))
            {
                Some(true) => match convert_webp_for_wallpaper(&src_path) {
                    Some(png) => png,
                    None => return,
                },
                _ => src_path,
            };
            std::thread::sleep(Duration::from_millis(240));
            if !apply_windows_wallpaper(&apply_path) {
                warn!(
                    "Failed to apply Windows wallpaper: {}",
                    apply_path.display()
                );
            }
        });
        true
    }

    pub fn cycle(&mut self, delta: i32) -> Option<String> {
        if self.items.is_empty() {
            self.rescan();
        }
        if self.items.is_empty() {
            return None;
        }
        let len = self.items.len() as i32;
        let cur = self
            .items
            .iter()
            .position(|p| p.eq_ignore_ascii_case(&self.current_path))
            .map(|i| i as i32)
            .unwrap_or(0);
        let next = (cur + delta).rem_euclid(len) as usize;
        let target = self.items[next].clone();
        if self.select(&target) {
            Some(target)
        } else {
            None
        }
    }

    pub fn random(&mut self) -> Option<String> {
        if self.items.is_empty() {
            self.rescan();
        }
        if self.items.is_empty() {
            return None;
        }
        if self.items.len() == 1 {
            let t = self.items[0].clone();
            return if self.select(&t) { Some(t) } else { None };
        }
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as usize ^ (d.as_secs() as usize * 31))
            .unwrap_or(17);
        let mut pick = seed % self.items.len();
        if self.items[pick].eq_ignore_ascii_case(&self.current_path) {
            pick = (pick + 1) % self.items.len();
        }
        let target = self.items[pick].clone();
        if self.select(&target) {
            Some(target)
        } else {
            None
        }
    }

    pub fn tick_auto_rotate(&mut self, interval_mins: u32) -> Option<String> {
        if interval_mins == 0 {
            return None;
        }
        let interval = Duration::from_secs(interval_mins as u64 * 60);
        if self.last_rotate_at.elapsed() >= interval {
            return self.cycle(1);
        }
        None
    }
}

fn read_current_windows_wallpaper() -> Option<String> {
    let mut buf = [0u16; 520];
    unsafe {
        if SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut _),
            windows::Win32::UI::WindowsAndMessaging::SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..len]);
            if !s.is_empty() {
                return Some(s);
            }
        }
    }
    None
}

fn convert_webp_for_wallpaper(src: &Path) -> Option<PathBuf> {
    let img = image::open(src).ok()?;
    let dir = state_dir();
    let _ = fs::create_dir_all(&dir);
    let out = dir.join("current_wallpaper.png");
    img.save_with_format(&out, image::ImageFormat::Png).ok()?;
    Some(out)
}

fn apply_windows_wallpaper(path: &Path) -> bool {
    let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .is_ok()
    }
}

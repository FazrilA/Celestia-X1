//! Native Windows Media Player integration via WinRT GSMTC
//! (`Windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager`).
//!
//! Album Art Reliability Fixes:
//! - Runs media calls on a dedicated COM MTA thread so the core STA never waits for WinRT
//! - Automatically retries up to 6 times when a newly started track hasn't downloaded cover art yet
//! - Converts WebP/BMP thumbnails to PNG via pure-Rust `image` crate (Qt on Windows lacks qwebp.dll!)
//! - Writes atomically (`.tmp` -> rename) with unique sequence number so Qt `Image` always reloads cleanly

use celestia_protocol::ipc::MediaInfo;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

static THUMB_SEQ: AtomicU64 = AtomicU64::new(1);

pub struct MediaController {
    tx: Sender<MediaCommand>,
    latest: Arc<Mutex<MediaInfo>>,
    sample_pending: Arc<AtomicBool>,
}

enum MediaCommand {
    Sample,
    Action(String),
    Seek(u64),
}

impl MediaController {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let latest = Arc::new(Mutex::new(MediaInfo::default()));
        let sample_pending = Arc::new(AtomicBool::new(false));
        let latest_bg = Arc::clone(&latest);
        let pending_bg = Arc::clone(&sample_pending);
        std::thread::spawn(move || {
            if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                return;
            }
            {
                let mut session = MediaSession::new();
                while let Ok(command) = rx.recv() {
                    match command {
                        MediaCommand::Sample => {
                            let media = session.sample();
                            *latest_bg.lock().unwrap() = media;
                            pending_bg.store(false, Ordering::Release);
                        }
                        MediaCommand::Action(action) => {
                            session.perform_action(&action);
                            let media = session.sample();
                            *latest_bg.lock().unwrap() = media;
                        }
                        MediaCommand::Seek(position_ms) => {
                            session.perform_seek(position_ms);
                            let media = session.sample();
                            *latest_bg.lock().unwrap() = media;
                        }
                    }
                }
            }
            unsafe { CoUninitialize() };
        });
        Self {
            tx,
            latest,
            sample_pending,
        }
    }

    pub fn sample(&mut self) -> MediaInfo {
        // Keep at most one sample queued even if a Windows media RPC stalls.
        if !self.sample_pending.swap(true, Ordering::AcqRel)
            && self.tx.send(MediaCommand::Sample).is_err()
        {
            self.sample_pending.store(false, Ordering::Release);
        }
        self.latest.lock().unwrap().clone()
    }

    pub fn perform_action(&mut self, action: &str) {
        if action == "play_pause" {
            let mut latest = self.latest.lock().unwrap();
            if latest.has_media {
                latest.is_playing = !latest.is_playing;
            }
        }
        let _ = self.tx.send(MediaCommand::Action(action.to_string()));
    }

    pub fn seek(&mut self, position_ms: u64) {
        let mut latest = self.latest.lock().unwrap();
        if !latest.has_media || latest.duration_ms == 0 {
            return;
        }
        latest.position_ms = position_ms.min(latest.duration_ms);
        let position_ms = latest.position_ms;
        drop(latest);
        let _ = self.tx.send(MediaCommand::Seek(position_ms));
    }
}

struct MediaSession {
    manager: Option<GlobalSystemMediaTransportControlsSessionManager>,
    last_mgr_reset: Instant,
    last_track_key: String,
    last_known_playing: bool,
    optimistic_play: Option<(bool, Instant)>,
    optimistic_seek: Option<(u64, Instant)>,
    last_raw_pos_ms: u64,
    last_timeline_pos_ms: u64,
    last_timeline_utc: i64,
    last_timeline_at: Instant,
    was_playing: bool,
    frozen_pos_ms: u64,
    awaiting_fresh_timeline: bool,
    retry_count: u8,
    last_retry_at: Instant,
    cached_app_raw: String,
    cached_title: String,
    cached_artist: String,
    cached_duration_ms: u64,
    cached_props_at: Instant,
    force_props_refresh: bool,
    thumb_tx: Sender<String>,
    thumb_cache: Arc<Mutex<(String, String)>>, // (track_key, file_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controller() -> (MediaController, mpsc::Receiver<MediaCommand>) {
        let (tx, rx) = mpsc::channel();
        (
            MediaController {
                tx,
                latest: Arc::new(Mutex::new(MediaInfo {
                    has_media: true,
                    title: "Cached track".into(),
                    ..MediaInfo::default()
                })),
                sample_pending: Arc::new(AtomicBool::new(false)),
            },
            rx,
        )
    }

    #[test]
    fn sampling_returns_cache_without_waiting_and_coalesces_requests() {
        let (mut media, rx) = controller();
        assert_eq!(media.sample().title, "Cached track");
        assert!(matches!(rx.try_recv(), Ok(MediaCommand::Sample)));
        assert_eq!(media.sample().title, "Cached track");
        assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
        media.sample_pending.store(false, Ordering::Release);
        media.sample();
        assert!(matches!(rx.try_recv(), Ok(MediaCommand::Sample)));
    }

    #[test]
    fn play_pause_queues_action_and_updates_cached_state_without_waiting() {
        let (mut media, rx) = controller();
        media.perform_action("play_pause");
        assert!(matches!(rx.try_recv(), Ok(MediaCommand::Action(a)) if a == "play_pause"));
        assert!(media.latest.lock().unwrap().is_playing);
        media.perform_action("play_pause");
        assert!(!media.latest.lock().unwrap().is_playing);
    }

    #[test]
    fn disconnected_worker_keeps_cache_and_clears_pending_sample() {
        let (mut media, rx) = controller();
        drop(rx);
        assert_eq!(media.sample().title, "Cached track");
        assert!(!media.sample_pending.load(Ordering::Acquire));
    }

    #[test]
    fn seek_queues_clamped_position() {
        let (mut media, rx) = controller();
        media.latest.lock().unwrap().duration_ms = 5_000;
        media.seek(7_000);
        assert_eq!(media.latest.lock().unwrap().position_ms, 5_000);
        assert!(matches!(rx.try_recv(), Ok(MediaCommand::Seek(5_000))));
    }

    #[test]
    fn seek_lock_hides_stale_timeline_until_confirmation_or_timeout() {
        assert_eq!(
            apply_seek_lock(20_000, 80_000, Duration::from_millis(500)),
            (80_000, false)
        );
        assert_eq!(
            apply_seek_lock(80_250, 80_000, Duration::from_millis(500)),
            (80_250, true)
        );
        assert_eq!(
            apply_seek_lock(20_000, 80_000, Duration::from_secs(3)),
            (20_000, true)
        );
    }
}

impl MediaSession {
    fn new() -> Self {
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()
            .and_then(|op| op.get().ok());
        let thumb_dir = std::env::temp_dir().join("Celestia-X1");
        let _ = std::fs::create_dir_all(&thumb_dir);

        let (thumb_tx, thumb_rx) = mpsc::channel::<String>();
        let thumb_cache = Arc::new(Mutex::new((String::new(), String::new())));
        let cache_bg = Arc::clone(&thumb_cache);

        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            while let Ok(mut target_key) = thumb_rx.recv() {
                while let Ok(newer) = thumb_rx.try_recv() {
                    target_key = newer;
                }
                if let Some(path) = fetch_current_thumbnail_mta(&thumb_dir, &target_key) {
                    let mut guard = cache_bg.lock().unwrap();
                    *guard = (target_key, path);
                }
            }
        });

        Self {
            manager,
            last_mgr_reset: Instant::now(),
            last_track_key: String::new(),
            last_known_playing: false,
            optimistic_play: None,
            optimistic_seek: None,
            last_raw_pos_ms: 0,
            last_timeline_pos_ms: 0,
            last_timeline_utc: 0,
            last_timeline_at: Instant::now(),
            was_playing: false,
            frozen_pos_ms: 0,
            awaiting_fresh_timeline: false,
            retry_count: 0,
            last_retry_at: Instant::now(),
            cached_app_raw: String::new(),
            cached_title: String::new(),
            cached_artist: String::new(),
            cached_duration_ms: 0,
            cached_props_at: Instant::now() - Duration::from_secs(10),
            force_props_refresh: true,
            thumb_tx,
            thumb_cache,
        }
    }

    fn ensure_manager(&mut self) -> Option<&GlobalSystemMediaTransportControlsSessionManager> {
        if self.manager.is_none() && self.last_mgr_reset.elapsed() >= Duration::from_secs(3) {
            self.last_mgr_reset = Instant::now();
            self.manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .ok()
                .and_then(|op| op.get().ok());
        }
        self.manager.as_ref()
    }

    fn sample(&mut self) -> MediaInfo {
        let Some(mgr) = self.ensure_manager() else {
            return MediaInfo::default();
        };
        let session = match mgr.GetCurrentSession() {
            Ok(s) => s,
            Err(_) => {
                // No active session returns Err routinely when idle; only drop the manager if
                // GetSessions() itself fails (broken WinRT proxy after Explorer restart).
                if mgr.GetSessions().is_err()
                    && self.last_mgr_reset.elapsed() >= Duration::from_secs(4)
                {
                    self.manager = None;
                }
                self.cached_app_raw.clear();
                self.cached_title.clear();
                self.cached_artist.clear();
                self.cached_duration_ms = 0;
                self.force_props_refresh = true;
                self.was_playing = false;
                return MediaInfo::default();
            }
        };

        let raw_playing = session
            .GetPlaybackInfo()
            .and_then(|pi| pi.PlaybackStatus())
            .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            .unwrap_or(false);

        // Apply instant optimistic Play/Pause state for 900ms while Windows GSMTC catches up!
        let is_playing = if let Some((expected, since)) = self.optimistic_play {
            if raw_playing == expected || since.elapsed() >= Duration::from_millis(900) {
                self.optimistic_play = None;
                raw_playing
            } else {
                expected
            }
        } else {
            raw_playing
        };
        self.last_known_playing = is_playing;

        let app_raw = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let app_name = friendly_media_app(&app_raw);

        // Extract GSMTC timeline (100ns ticks -> ms) + LastUpdatedTime FIRST (fast synchronous read).
        // WinRT GSMTC reports `Position` as of `LastUpdatedTime`, NOT as of "right now".
        let (mut raw_pos_ms, duration_ms, mut last_updated_utc) = session
            .GetTimelineProperties()
            .map(|tl| {
                let p = tl
                    .Position()
                    .map(|d| (d.Duration.max(0) / 10_000) as u64)
                    .unwrap_or(0);
                let e = tl
                    .EndTime()
                    .map(|d| (d.Duration.max(0) / 10_000) as u64)
                    .unwrap_or(0);
                let u = tl.LastUpdatedTime().map(|dt| dt.UniversalTime).unwrap_or(0);
                (p, e, u)
            })
            .unwrap_or((0, 0, 0));

        if let Some((target_ms, started_at)) = self.optimistic_seek {
            let (resolved_ms, release_lock) =
                apply_seek_lock(raw_pos_ms, target_ms, started_at.elapsed());
            if release_lock {
                self.optimistic_seek = None;
            } else {
                raw_pos_ms = resolved_ms;
                last_updated_utc = 0;
            }
        }

        // Cache expensive cross-process WinRT `TryGetMediaPropertiesAsync().get()` RPC!
        // Refresh immediately on track/app/state/duration/seek-back changes, otherwise every 2s (playing) or 5s (paused).
        let props_ttl = if is_playing {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(5)
        };
        let track_jumped_back = raw_pos_ms < self.last_raw_pos_ms && self.last_raw_pos_ms > 4_000;
        let need_props = self.force_props_refresh
            || app_raw != self.cached_app_raw
            || is_playing != self.was_playing
            || duration_ms != self.cached_duration_ms
            || (self.cached_title.is_empty() && self.cached_artist.is_empty())
            || track_jumped_back
            || self.cached_props_at.elapsed() >= props_ttl;

        if need_props {
            if let Ok(props) = session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
                self.cached_title = props
                    .Title()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                self.cached_artist = props
                    .Artist()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                self.cached_app_raw = app_raw.clone();
                self.cached_duration_ms = duration_ms;
                self.cached_props_at = Instant::now();
                self.force_props_refresh = false;
            } else if app_raw != self.cached_app_raw {
                return MediaInfo::default();
            }
        }

        let title = self.cached_title.clone();
        let artist = self.cached_artist.clone();

        if title.trim().is_empty() && artist.trim().is_empty() {
            return MediaInfo::default();
        }

        const WINRT_EPOCH_OFFSET_100NS: i64 = 116_444_736_000_000_000;
        let now_winrt_100ns: i64 = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| (d.as_nanos() / 100) as i64 + WINRT_EPOCH_OFFSET_100NS)
            .unwrap_or(0);
        let has_valid_utc = last_updated_utc > WINRT_EPOCH_OFFSET_100NS && now_winrt_100ns > 0;
        // The resumed playback anchor can differ from the last sample published by the player.
        let timeline_changed =
            raw_pos_ms != self.last_raw_pos_ms || last_updated_utc != self.last_timeline_utc;
        self.last_raw_pos_ms = raw_pos_ms;

        let track_key = format!("{app_name}|{title}|{artist}");
        if track_key != self.last_track_key {
            let same_stale_utc =
                self.last_timeline_utc != 0 && last_updated_utc == self.last_timeline_utc;
            self.last_track_key = track_key.clone();
            self.last_timeline_pos_ms = if same_stale_utc { 0 } else { raw_pos_ms };
            self.last_timeline_utc = last_updated_utc;
            self.last_timeline_at = Instant::now();
            self.frozen_pos_ms = self.last_timeline_pos_ms;
            self.awaiting_fresh_timeline = same_stale_utc;
            self.retry_count = 0;
            self.last_retry_at = Instant::now();
            let _ = self.thumb_tx.send(track_key.clone());
        } else if timeline_changed {
            self.last_timeline_pos_ms = raw_pos_ms;
            self.last_timeline_utc = last_updated_utc;
            self.last_timeline_at = Instant::now();
            self.frozen_pos_ms = raw_pos_ms;
            self.awaiting_fresh_timeline = false;
        } else if !self.was_playing && is_playing {
            // Resumed from Pause before player pushed a fresh LastUpdatedTime -> anchor smoothly to frozen_pos_ms!
            self.last_timeline_pos_ms = self.frozen_pos_ms;
            self.last_timeline_at = Instant::now();
            self.awaiting_fresh_timeline = true;
        }

        let position_ms = if is_playing {
            let raw_interp = if has_valid_utc && !self.awaiting_fresh_timeline {
                let age_ms = (now_winrt_100ns - last_updated_utc) / 10_000;
                if (-1000..7_200_000).contains(&age_ms) {
                    raw_pos_ms.saturating_add(age_ms.max(0) as u64)
                } else {
                    self.last_timeline_pos_ms
                        .saturating_add(self.last_timeline_at.elapsed().as_millis() as u64)
                }
            } else {
                self.last_timeline_pos_ms
                    .saturating_add(self.last_timeline_at.elapsed().as_millis() as u64)
            };
            let clamped = if duration_ms > 0 {
                raw_interp.min(duration_ms)
            } else {
                raw_interp
            };
            self.frozen_pos_ms = clamped;
            clamped
        } else {
            self.frozen_pos_ms
        };
        self.was_playing = is_playing;

        let thumbnail_path = {
            let guard = self.thumb_cache.lock().unwrap();
            if guard.0 == track_key {
                guard.1.clone()
            } else {
                String::new()
            }
        };

        if thumbnail_path.is_empty()
            && self.retry_count < 6
            && self.last_retry_at.elapsed() >= Duration::from_millis(1200)
        {
            self.retry_count += 1;
            self.last_retry_at = Instant::now();
            let _ = self.thumb_tx.send(track_key);
        }

        MediaInfo {
            has_media: true,
            title,
            artist,
            app_name,
            app_id: app_raw.clone(),
            is_playing,
            thumbnail_path,
            position_ms,
            duration_ms,
        }
    }

    fn perform_action(&mut self, action: &str) {
        self.force_props_refresh = true;
        if action == "play_pause" {
            // Flip icon immediately (0ms delay!) while GSMTC processes async toggle
            self.optimistic_play = Some((!self.last_known_playing, Instant::now()));
            self.last_known_playing = !self.last_known_playing;
        }
        let Some(mgr) = self.ensure_manager() else {
            return;
        };
        let Ok(session) = mgr.GetCurrentSession() else {
            self.manager = None;
            return;
        };
        match action {
            "play_pause" => {
                if let Ok(op) = session.TryTogglePlayPauseAsync() {
                    let _ = op.get();
                }
            }
            "next" => {
                if let Ok(op) = session.TrySkipNextAsync() {
                    let _ = op.get();
                }
            }
            "prev" => {
                if let Ok(op) = session.TrySkipPreviousAsync() {
                    let _ = op.get();
                }
            }
            _ => {}
        }
    }

    fn perform_seek(&mut self, position_ms: u64) {
        self.optimistic_seek = Some((position_ms, Instant::now()));
        let Some(mgr) = self.ensure_manager() else {
            return;
        };
        let Ok(session) = mgr.GetCurrentSession() else {
            self.manager = None;
            return;
        };
        let position_100ns = (position_ms.min(i64::MAX as u64 / 10_000) as i64) * 10_000;
        if let Ok(op) = session.TryChangePlaybackPositionAsync(position_100ns) {
            let _ = op.get();
        }
        self.last_timeline_pos_ms = position_ms;
        self.last_raw_pos_ms = position_ms;
        self.last_timeline_utc = 0;
        self.last_timeline_at = Instant::now();
        self.frozen_pos_ms = position_ms;
        self.awaiting_fresh_timeline = false;
    }
}

fn apply_seek_lock(raw_ms: u64, target_ms: u64, elapsed: Duration) -> (u64, bool) {
    if raw_ms.abs_diff(target_ms) <= 750 || elapsed >= Duration::from_secs(3) {
        (raw_ms, true)
    } else {
        (target_ms, false)
    }
}

fn fetch_current_thumbnail_mta(thumb_dir: &PathBuf, track_key: &str) -> Option<String> {
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()?
        .get()
        .ok()?;
    let session = mgr.GetCurrentSession().ok()?;
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 8 * 1024 * 1024 {
        return None;
    }

    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()?;
    if loaded == 0 {
        return None;
    }

    let mut bytes = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let _ = reader.Close();

    let mut hasher = DefaultHasher::new();
    track_key.hash(&mut hasher);
    let hash = hasher.finish();
    let seq = THUMB_SEQ.fetch_add(1, Ordering::Relaxed);

    let is_png = bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]);
    let is_jpg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);

    let (ext, final_bytes) = if is_png {
        ("png", bytes)
    } else if is_jpg {
        ("jpg", bytes)
    } else {
        // Convert WebP / BMP / other formats (very common on YouTube Music!) to PNG so Qt Image always loads it!
        let img = image::load_from_memory(&bytes).ok()?;
        let resized = img.thumbnail(160, 160);
        let mut cursor = std::io::Cursor::new(Vec::new());
        resized
            .write_to(&mut cursor, image::ImageFormat::Png)
            .ok()?;
        ("png", cursor.into_inner())
    };

    let out_path = thumb_dir.join(format!("thumb_{hash:016x}_{seq}.{ext}"));
    let tmp_path = thumb_dir.join(format!("thumb_{hash:016x}_{seq}.tmp"));
    std::fs::write(&tmp_path, &final_bytes).ok()?;
    std::fs::rename(&tmp_path, &out_path).ok()?;

    // Clean up older thumbnails so %TEMP%\Celestia-X1 stays tiny
    if let Ok(entries) = std::fs::read_dir(thumb_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p != out_path {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    if name.starts_with("thumb_") {
                        let _ = std::fs::remove_file(p);
                    }
                }
            }
        }
    }

    Some(out_path.to_string_lossy().to_string())
}

fn friendly_media_app(aumid: &str) -> String {
    let lower = aumid.to_ascii_lowercase();
    if lower.contains("spotify") {
        "Spotify".into()
    } else if lower.contains("chrome") {
        "Chrome".into()
    } else if lower.contains("msedge") || lower.contains("edge") {
        "Edge".into()
    } else if lower.contains("firefox") {
        "Firefox".into()
    } else if lower.contains("vlc") {
        "VLC".into()
    } else if lower.contains("brave") {
        "Brave".into()
    } else if lower.contains("discord") {
        "Discord".into()
    } else {
        let base = aumid
            .split('!')
            .last()
            .unwrap_or(aumid)
            .rsplit('\\')
            .next()
            .unwrap_or("Media");
        let stripped = base
            .strip_suffix(".exe")
            .or_else(|| base.strip_suffix(".EXE"))
            .unwrap_or(base);
        let candidate = stripped.split('.').last().unwrap_or(stripped).trim();
        if candidate.is_empty() {
            "Media".into()
        } else {
            let mut chars = candidate.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "Media".into(),
            }
        }
    }
}

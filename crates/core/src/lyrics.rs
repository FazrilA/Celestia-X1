//! Multi-Source Native Synced Lyrics Engine (Full YASB Parity in Rust!).
//!
//! Features:
//! - Priority #0: Manual `.lrc` files in `%APPDATA%\Celestia-X1\lyrics\manual\` (never overwritten!).
//! - 6 keyless non-NetEase, non-Kugou providers in quality order:
//!   1. `portato`       (Better Lyrics · QQ QRC word-synced, Original LyricType="1"!)
//!   2. `unison`        (Unison Community word/line synced)
//!   3. `lrclib`        (LRCLIB exact + strict title/artist search)
//!   4. `qqmusic`       (QQ Music LRC with Referer header + strict title/artist check)
//!   5. `binilyrics`    (BiniLyrics TTML with strict title/artist check + safe host allowlist)
//!   6. `better_lyrics` (Better Lyrics TTML syllable/line synced)
//! - Original-language priority: strips `x-transliteration`/`x-translation`/`x-bg` by default
//!   (with configurable `original`, `romanized`, `translation`, `original_translation` modes!).
//! - Clean HTML entity decoding (`&apos;`, `&#39;`, `&#x...;`, etc.), metadata stripping, validation.
//! - Human-readable disk cache (`Artist - Title [provider].lrc`) + corrupt-cache self-healing +
//!   negative caching (60 min) + HTTP 429/5xx exponential provider backoff.

use crate::audio_viz::running_audio_apps;
use crate::http_client::{http_get_detailed, url_encode, HttpFetchResult};
use celestia_protocol::config_dir;
use celestia_protocol::ipc::{
    LyricLineItem, LyricSourceItem, LyricWordItem, LyricsInfo, MediaInfo, RunningAudioApp,
};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::{info, warn};

const NEGATIVE_CACHE_SECS: u64 = 3600; // 60 minutes
const MISSING_LOG_FILE: &str = "missing_lyrics.txt";

static MISSING_FILE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone)]
struct SourceLyrics {
    id: String,
    label: String,
    origin: String, // "manual" | "cache" | "online"
    lines: Vec<LyricLineItem>,
}

#[derive(Debug, Clone, Default)]
struct CachedTrackLyrics {
    track_key: String,
    artist: String,
    title: String,
    active_source_id: String,
    preferred_source_id: String,
    has_manual_file: bool,
    status_note: String,
    sources: Vec<SourceLyrics>,
}

impl CachedTrackLyrics {
    fn update_active_source(&mut self) {
        self.active_source_id = self
            .sources
            .iter()
            .find(|source| source.id == self.preferred_source_id)
            .or_else(|| self.sources.first())
            .map(|source| source.id.clone())
            .unwrap_or_default();
    }
}

#[derive(Clone)]
struct FetchReq {
    generation: u64,
    track_key: String,
    preferred_source_id: String,
    artist: String,
    title: String,
    dur_sec: u64,
    cache_enabled: bool,
    language_mode: String,
    force_refresh: bool,
}

#[derive(Default)]
struct BackoffState {
    until: Option<Instant>,
    fails: u32,
}

pub struct LyricsManager {
    tx: Sender<FetchReq>,
    cache: Arc<Mutex<CachedTrackLyrics>>,
    generation: Arc<AtomicU64>,
    cache_dir: PathBuf,
    manual_dir: PathBuf,
    source_preferences: HashMap<String, String>,
    last_requested_key: String,
    last_artist: String,
    last_title: String,
    last_dur_sec: u64,
    last_app_id: String,
    last_app_name: String,
    cache_enabled: bool,
    whitelist: Vec<String>,
    language_mode: String,
    karaoke_offset_ms: i32,
    karaoke_max_line_ms: u32,
    cache_entries_count: u32,
    cache_count_updated_at: Instant,
}

impl LyricsManager {
    pub fn start(
        cache_enabled: bool,
        whitelist: Vec<String>,
        language_mode: String,
        karaoke_offset_ms: i32,
        karaoke_max_line_ms: u32,
        notify_tx: Sender<()>,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<FetchReq>();
        let cache = Arc::new(Mutex::new(CachedTrackLyrics::default()));
        let cache_bg = Arc::clone(&cache);
        let generation = Arc::new(AtomicU64::new(0));
        let generation_bg = Arc::clone(&generation);
        let cache_dir = config_dir().join("lyrics_cache");
        let manual_dir = config_dir().join("lyrics").join("manual");
        let source_preferences =
            read_source_preferences(&manual_dir.with_file_name("sources.json"));
        let _ = fs::create_dir_all(&cache_dir);
        let _ = fs::create_dir_all(&manual_dir);
        cleanup_legacy_miss_files(&cache_dir);

        let cdir_bg = cache_dir.clone();
        let mdir_bg = manual_dir.clone();
        let cache_entries_count = count_cache_files(&cache_dir);

        std::thread::spawn(move || {
            let backoff: Arc<Mutex<HashMap<String, BackoffState>>> =
                Arc::new(Mutex::new(HashMap::new()));

            while let Ok(mut req) = rx.recv() {
                // Coalesce rapid track skips so we only fetch the latest song
                while let Ok(newer) = rx.try_recv() {
                    req = newer;
                }
                if req.generation != generation_bg.load(Ordering::Acquire) {
                    continue;
                }

                let cache = Arc::clone(&cache_bg);
                let generation = Arc::clone(&generation_bg);
                let backoff = Arc::clone(&backoff);
                let notify_tx = notify_tx.clone();
                let cache_dir = cdir_bg.clone();
                let manual_dir = mdir_bg.clone();
                std::thread::spawn(move || {
                    fetch_all_sources(
                        &cache_dir,
                        &manual_dir,
                        &backoff,
                        &req,
                        &cache,
                        &generation,
                        &notify_tx,
                    );
                });
            }
        });

        Self {
            tx,
            cache,
            generation,
            cache_dir,
            manual_dir,
            source_preferences,
            last_requested_key: String::new(),
            last_artist: String::new(),
            last_title: String::new(),
            last_dur_sec: 0,
            last_app_id: String::new(),
            last_app_name: String::new(),
            cache_enabled,
            whitelist,
            language_mode,
            karaoke_offset_ms,
            karaoke_max_line_ms: karaoke_max_line_ms.clamp(1500, 12_000),
            cache_entries_count,
            cache_count_updated_at: Instant::now(),
        }
    }

    pub fn update_settings(
        &mut self,
        cache_enabled: bool,
        whitelist: Vec<String>,
        language_mode: String,
        karaoke_offset_ms: i32,
        karaoke_max_line_ms: u32,
    ) {
        let lang_changed = self.language_mode != language_mode;
        let whitelist_changed = self.whitelist != whitelist;
        self.cache_enabled = cache_enabled;
        self.whitelist = whitelist;
        self.language_mode = language_mode;
        self.karaoke_offset_ms = karaoke_offset_ms.clamp(-3000, 3000);
        self.karaoke_max_line_ms = karaoke_max_line_ms.clamp(1500, 12_000);
        if !self.last_requested_key.is_empty() && (lang_changed || whitelist_changed) {
            if !self.is_allowed_app(&self.last_app_id, &self.last_app_name) {
                self.clear_current();
            } else {
                self.force_refresh_current();
            }
        }
    }

    pub fn select_source(&mut self, track_key: &str, source_id: &str) {
        let mut g = self.cache.lock().unwrap();
        if track_key.is_empty()
            || track_key != self.last_requested_key
            || track_key != g.track_key
            || !g.sources.iter().any(|s| s.id == source_id)
        {
            return;
        }
        g.preferred_source_id = source_id.to_string();
        g.update_active_source();
        drop(g);
        self.source_preferences
            .insert(track_key.to_string(), source_id.to_string());
        if let Err(err) = save_source_preferences(
            &self.manual_dir.with_file_name("sources.json"),
            &self.source_preferences,
        ) {
            warn!(%err, "Cannot save preferred lyrics source");
        }
    }

    fn enqueue_fetch(&self, mut req: FetchReq) {
        req.preferred_source_id = self
            .source_preferences
            .get(&req.track_key)
            .cloned()
            .unwrap_or_default();
        req.generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self.tx.send(req);
    }

    pub fn force_refresh_current(&mut self) {
        if self.last_requested_key.is_empty()
            || !self.is_allowed_app(&self.last_app_id, &self.last_app_name)
        {
            return;
        }
        self.enqueue_fetch(FetchReq {
            generation: 0,
            track_key: self.last_requested_key.clone(),
            preferred_source_id: String::new(),
            artist: self.last_artist.clone(),
            title: self.last_title.clone(),
            dur_sec: self.last_dur_sec,
            cache_enabled: self.cache_enabled,
            language_mode: self.language_mode.clone(),
            force_refresh: true,
        });
    }

    fn clear_current(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.last_requested_key.clear();
        self.last_artist.clear();
        self.last_title.clear();
        self.last_dur_sec = 0;
        self.last_app_id.clear();
        self.last_app_name.clear();
        *self.cache.lock().unwrap() = CachedTrackLyrics::default();
    }

    pub fn clear_cache(&mut self) {
        if let Ok(entries) = fs::read_dir(&self.cache_dir) {
            for ent in entries.flatten() {
                let _ = fs::remove_file(ent.path());
            }
        }
        self.cache_entries_count = 0;
        self.cache_count_updated_at = Instant::now();
        info!("Cleared lyrics disk cache (manual .lrc files preserved)");
        self.force_refresh_current();
    }

    pub fn open_manual_dir(&self) {
        if let Err(err) = fs::create_dir_all(&self.manual_dir)
            .map_err(anyhow::Error::from)
            .and_then(|()| crate::launcher::shell_launch(&self.manual_dir.to_string_lossy(), false))
        {
            warn!(%err, "Cannot open the manual lyrics folder");
        }
    }

    pub fn import_manual_lrc(&mut self, source_file: &str) -> anyhow::Result<String> {
        let src = Path::new(source_file.trim().trim_matches('"'));
        if !src.exists() || !src.is_file() {
            anyhow::bail!("File .lrc tidak ditemukan");
        }
        let raw = fs::read_to_string(src)?;
        let raw_clean = raw.trim_start_matches('\u{feff}');
        let _ = fs::create_dir_all(&self.manual_dir);

        let stem = if !self.last_title.is_empty() {
            readable_filename(&self.last_artist, &self.last_title)
        } else {
            src.file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "manual_lyrics".into())
        };
        let dest = self.manual_dir.join(format!("{stem}.lrc"));

        let content = if !self.last_title.is_empty() {
            format!(
                "[ti:{}]\n[ar:{}]\n{}",
                self.last_title, self.last_artist, raw_clean
            )
        } else {
            raw_clean.to_string()
        };
        fs::write(&dest, content)?;
        self.force_refresh_current();
        Ok(dest.to_string_lossy().to_string())
    }

    pub fn delete_manual_lrc(&mut self) -> bool {
        if self.last_title.is_empty() {
            return false;
        }
        if let Some(p) = find_manual_lrc_file(&self.manual_dir, &self.last_artist, &self.last_title)
        {
            let ok = fs::remove_file(p).is_ok();
            self.force_refresh_current();
            return ok;
        }
        false
    }

    pub fn resolve(&mut self, media: &MediaInfo) -> LyricsInfo {
        if self.cache_count_updated_at.elapsed() >= Duration::from_secs(1) {
            self.cache_entries_count = count_cache_files(&self.cache_dir);
            self.cache_count_updated_at = Instant::now();
        }
        let cache_count = self.cache_entries_count;
        let manual_dir_str = self.manual_dir.to_string_lossy().to_string();

        // A player can drop its session or metadata on stop and restore the track on play.
        let track_available = media.has_media && !media.title.trim().is_empty();
        if !track_available || !self.is_allowed_app(&media.app_id, &media.app_name) {
            if track_available && !self.last_requested_key.is_empty() {
                self.clear_current();
            }
            return LyricsInfo {
                manual_dir: manual_dir_str,
                cache_entries_count: cache_count,
                ..LyricsInfo::default()
            };
        }

        let clean_title = strip_title_tags(&media.title);
        let clean_artist = clean_artist_name(&media.artist);
        let dur_sec_now = media.duration_ms / 1000;
        let track_key = format!(
            "{}|{}",
            normalize_key(&clean_artist),
            normalize_key(&clean_title)
        );
        let dur_arrived_late = track_key == self.last_requested_key
            && self.last_dur_sec == 0
            && dur_sec_now > 5
            && self.cache.lock().unwrap().sources.is_empty();

        self.last_app_id.clone_from(&media.app_id);
        self.last_app_name.clone_from(&media.app_name);
        if track_key != self.last_requested_key || dur_arrived_late {
            self.last_requested_key = track_key.clone();
            self.last_artist = clean_artist.clone();
            self.last_title = clean_title.clone();
            self.last_dur_sec = dur_sec_now;
            self.enqueue_fetch(FetchReq {
                generation: 0,
                track_key: track_key.clone(),
                preferred_source_id: String::new(),
                artist: clean_artist,
                title: clean_title,
                dur_sec: self.last_dur_sec,
                cache_enabled: self.cache_enabled,
                language_mode: self.language_mode.clone(),
                force_refresh: dur_arrived_late,
            });
        }

        let g = self.cache.lock().unwrap();
        if g.track_key != track_key {
            return LyricsInfo {
                manual_dir: manual_dir_str,
                cache_entries_count: cache_count,
                ..LyricsInfo::default()
            };
        }

        if g.sources.is_empty() {
            return LyricsInfo {
                has_manual_file: g.has_manual_file,
                manual_dir: manual_dir_str,
                cache_entries_count: cache_count,
                status_note: g.status_note.clone(),
                ..LyricsInfo::default()
            };
        }

        let active_src = g
            .sources
            .iter()
            .find(|s| s.id == g.active_source_id)
            .unwrap_or(&g.sources[0]);

        if active_src.lines.is_empty() {
            return LyricsInfo {
                has_manual_file: g.has_manual_file,
                manual_dir: manual_dir_str,
                cache_entries_count: cache_count,
                status_note: g.status_note.clone(),
                ..LyricsInfo::default()
            };
        }

        // Sync active lyric line directly to GSMTC playback position + user offset (0ms default, matching YASB!)
        let pos = (media.position_ms as i64 + self.karaoke_offset_ms as i64).max(0) as u64;
        let mut active_idx: Option<usize> = None;
        for (i, line) in active_src.lines.iter().enumerate() {
            if line.time_ms <= pos {
                active_idx = Some(i);
            } else {
                break;
            }
        }
        active_idx = active_idx.filter(|&i| active_src.lines[i].end_ms.is_none_or(|end| pos < end));
        let current_line = active_idx
            .map(|i| active_src.lines[i].text.clone())
            .unwrap_or_default();
        let next_line = active_src
            .lines
            .iter()
            .find(|line| line.time_ms > pos)
            .map(|l| l.text.clone())
            .unwrap_or_default();

        // The duration cap is a fallback only; never compress provider word timestamps.
        let (line_start_ms, line_end_ms, line_progress) = if let Some(i) = active_idx {
            let (start, end) = line_bounds(&active_src.lines, i, self.karaoke_max_line_ms as u64);
            let span = end.saturating_sub(start).max(1) as f32;
            let prog = ((pos.saturating_sub(start)) as f32 / span).clamp(0.0, 1.0);
            (start, end, prog)
        } else {
            (0, 0, 0.0)
        };

        let available_sources = g
            .sources
            .iter()
            .map(|s| LyricSourceItem {
                id: s.id.clone(),
                label: s.label.clone(),
            })
            .collect();

        LyricsInfo {
            has_lyrics: true,
            track_key,
            current_line,
            next_line,
            active_index: active_idx.map(|i| i as i32).unwrap_or(-1),
            line_progress,
            line_start_ms,
            line_end_ms,
            source_id: active_src.id.clone(),
            source: active_src.label.clone(),
            origin: active_src.origin.clone(),
            has_manual_file: g.has_manual_file,
            manual_dir: manual_dir_str,
            cache_entries_count: cache_count,
            status_note: g.status_note.clone(),
            available_sources,
            lines: active_src.lines.clone().into(),
        }
    }

    pub fn update_progress(&self, media: &MediaInfo, info: &mut LyricsInfo) {
        if !info.has_lyrics || info.lines.is_empty() {
            return;
        }

        let pos = (media.position_ms as i64 + self.karaoke_offset_ms as i64).max(0) as u64;
        let mut active_idx: Option<usize> = None;
        for (i, line) in info.lines.iter().enumerate() {
            if line.time_ms <= pos {
                active_idx = Some(i);
            } else {
                break;
            }
        }
        active_idx = active_idx.filter(|&i| info.lines[i].end_ms.is_none_or(|end| pos < end));
        info.current_line = active_idx
            .map(|i| info.lines[i].text.clone())
            .unwrap_or_default();
        info.next_line = info
            .lines
            .iter()
            .find(|line| line.time_ms > pos)
            .map(|line| line.text.clone())
            .unwrap_or_default();
        info.active_index = active_idx.map(|i| i as i32).unwrap_or(-1);
        if let Some(i) = active_idx {
            let (start, end) = line_bounds(&info.lines, i, self.karaoke_max_line_ms as u64);
            info.line_start_ms = start;
            info.line_end_ms = end;
            info.line_progress = ((pos.saturating_sub(start)) as f32
                / end.saturating_sub(start).max(1) as f32)
                .clamp(0.0, 1.0);
        } else {
            info.line_start_ms = 0;
            info.line_end_ms = 0;
            info.line_progress = 0.0;
        }
    }

    fn is_allowed_app(&self, app_id: &str, app_name: &str) -> bool {
        if self.whitelist.iter().any(|entry| {
            lyrics_pid_entry(entry).is_none() && matches_lyrics_whitelist(entry, app_id, app_name)
        }) {
            return true;
        }
        self.whitelist.iter().any(|entry| {
            lyrics_pid_entry(entry)
                .is_some_and(|(exe, _)| exe.is_empty() || matches_media_exe(exe, app_id, app_name))
        }) && matches_lyrics_pid(&self.whitelist, app_id, app_name, &running_audio_apps())
    }
}

fn lyrics_pid_entry(entry: &str) -> Option<(&str, u32)> {
    let (exe, pid) = entry.rsplit_once(':').unwrap_or(("", entry));
    Some((exe.trim(), pid.trim().parse().ok()?))
}

fn matches_media_exe(exe: &str, app_id: &str, app_name: &str) -> bool {
    let exe = exe.to_ascii_lowercase();
    let stem = exe.trim_end_matches(".exe");
    !stem.is_empty()
        && (app_name
            .trim()
            .to_ascii_lowercase()
            .trim_end_matches(".exe")
            == stem
            || app_id
                .split(['\\', '/', '.', '!'])
                .any(|part| part.eq_ignore_ascii_case(stem)))
}

fn matches_lyrics_pid(
    entries: &[String],
    app_id: &str,
    app_name: &str,
    apps: &[RunningAudioApp],
) -> bool {
    let mut matches = apps
        .iter()
        .filter(|app| matches_media_exe(&app.exe_name, app_id, app_name));
    let Some(app) = matches.next() else {
        return false;
    };
    // shortcut: GSMTC does not expose a PID, require one matching audio process until the session can be attributed directly.
    matches.next().is_none()
        && entries.iter().any(|entry| {
            lyrics_pid_entry(entry).is_some_and(|(exe, pid)| {
                let exe = exe.to_ascii_lowercase();
                pid == app.pid
                    && (exe.is_empty()
                        || exe.trim_end_matches(".exe") == app.exe_name.trim_end_matches(".exe"))
            })
        })
}

fn line_bounds(lines: &[LyricLineItem], index: usize, fallback_ms: u64) -> (u64, u64) {
    let line = &lines[index];
    let end = line
        .end_ms
        .or_else(|| line.words.iter().map(|word| word.end_ms).max())
        .or_else(|| lines.get(index + 1).map(|next| next.time_ms))
        .unwrap_or_else(|| line.time_ms.saturating_add(fallback_ms));
    (line.time_ms, end.max(line.time_ms.saturating_add(1)))
}

fn count_cache_files(cache_dir: &Path) -> u32 {
    fs::read_dir(cache_dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| {
                    e.path()
                        .extension()
                        .map(|x| x.eq_ignore_ascii_case("lrc"))
                        .unwrap_or(false)
                })
                .count() as u32
        })
        .unwrap_or(0)
}

fn clean_artist_name(artist: &str) -> String {
    let mut s = artist.trim().to_string();
    for suffix in [" - Topic", " - topic", " VEVO", " Official"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
        }
    }
    s
}

fn normalize_key(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn matches_lyrics_whitelist(entry: &str, app_id: &str, app_name: &str) -> bool {
    let entry = entry.trim().to_ascii_lowercase();
    let clean = entry.strip_suffix(".exe").unwrap_or(&entry);
    if clean.is_empty() {
        return false;
    }
    let app_id = app_id.to_ascii_lowercase();
    let app_name = app_name.trim().to_ascii_lowercase();
    let app_name = app_name.strip_suffix(".exe").unwrap_or(&app_name);
    app_id.contains(clean) || app_name.contains(clean)
}

fn strip_title_tags(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut depth_paren = 0usize;
    let mut depth_brack = 0usize;
    for ch in title.chars() {
        match ch {
            '(' | '（' => depth_paren += 1,
            ')' | '）' => depth_paren = depth_paren.saturating_sub(1),
            '[' | '【' => depth_brack += 1,
            ']' | '】' => depth_brack = depth_brack.saturating_sub(1),
            _ if depth_paren == 0 && depth_brack == 0 => out.push(ch),
            _ => {}
        }
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        title.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn readable_filename(artist: &str, title: &str) -> String {
    let sanitize = |s: &str| -> String {
        s.chars()
            .map(|c| {
                if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
                    || c.is_control()
                {
                    '_'
                } else {
                    c
                }
            })
            .collect::<String>()
            .trim()
            .trim_matches('.')
            .chars()
            .take(60)
            .collect()
    };
    let a = sanitize(artist);
    let t = sanitize(title);
    if a.is_empty() {
        if t.is_empty() {
            "untitled".into()
        } else {
            t
        }
    } else {
        format!("{a} - {t}")
    }
}

fn find_manual_lrc_file(manual_dir: &Path, artist: &str, title: &str) -> Option<PathBuf> {
    let target_title = normalize_key(&strip_title_tags(title));
    let target_artist = normalize_key(artist);
    let entries = fs::read_dir(manual_dir).ok()?;
    let mut loose_match: Option<PathBuf> = None;

    for ent in entries.flatten() {
        let p = ent.path();
        if !p
            .extension()
            .map(|e| e.eq_ignore_ascii_case("lrc"))
            .unwrap_or(false)
        {
            continue;
        }
        let mut ti = String::new();
        let mut ar = String::new();
        if let Ok(raw) = fs::read_to_string(&p) {
            for line in raw.trim_start_matches('\u{feff}').lines().take(30) {
                let l = line.trim();
                if l.len() > 5
                    && l.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("[ti:"))
                    && l.ends_with(']')
                    && ti.is_empty()
                {
                    ti = l[4..l.len() - 1].trim().to_string();
                } else if l.len() > 5
                    && l.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("[ar:"))
                    && l.ends_with(']')
                    && ar.is_empty()
                {
                    ar = l[4..l.len() - 1].trim().to_string();
                }
            }
        }
        if ti.is_empty() {
            let stem = p
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if let Some((a_part, t_part)) = stem.split_once(" - ") {
                if ar.is_empty() {
                    ar = a_part.trim().to_string();
                }
                ti = t_part.trim().to_string();
            } else {
                ti = stem.trim().to_string();
            }
        }
        let f_title = normalize_key(&strip_title_tags(&ti));
        let f_artist = normalize_key(&ar);
        if f_title == target_title {
            if !target_artist.is_empty() && f_artist == target_artist {
                return Some(p);
            }
            if f_artist.is_empty() && loose_match.is_none() {
                loose_match = Some(p);
            }
        }
    }
    loose_match
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Remove any old per-song `*.miss` files from earlier versions now replaced by `missing_lyrics.txt`.
fn cleanup_legacy_miss_files(cache_dir: &Path) {
    if let Ok(entries) = fs::read_dir(cache_dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.extension()
                .map(|e| e.eq_ignore_ascii_case("miss"))
                .unwrap_or(false)
            {
                let _ = fs::remove_file(p);
            }
        }
    }
}

fn missing_entry_key(provider: &str, artist: &str, title: &str) -> String {
    format!("{} | {} | {}", artist.trim(), title.trim(), provider.trim())
}

fn read_missing_map(cache_dir: &Path) -> HashMap<String, u64> {
    let path = cache_dir.join(MISSING_LOG_FILE);
    let Ok(raw) = fs::read_to_string(path) else {
        return HashMap::new();
    };
    let mut map = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // Format: "Artist | Title | provider | unix_ts"
        let parts: Vec<&str> = trimmed.rsplitn(2, " | ").collect();
        if parts.len() == 2 {
            if let Ok(ts) = parts[0].trim().parse::<u64>() {
                map.insert(parts[1].trim().to_string(), ts);
            }
        }
    }
    map
}

fn write_missing_map(cache_dir: &Path, map: &HashMap<String, u64>) {
    let path = cache_dir.join(MISSING_LOG_FILE);
    let mut lines: Vec<(&String, &u64)> = map.iter().collect();
    lines.sort_by(|a, b| a.0.cmp(b.0));
    let mut out =
        String::from("# Celestia-X1 Missing Lyrics Log (Artist | Title | Provider | Timestamp)\n");
    for (k, ts) in lines {
        out.push_str(&format!("{k} | {ts}\n"));
    }
    let tmp = cache_dir.join("missing_lyrics.txt.tmp");
    if fs::write(&tmp, out).is_ok() {
        let _ = fs::rename(&tmp, &path);
    }
}

fn is_recent_miss(cache_dir: &Path, provider: &str, artist: &str, title: &str) -> bool {
    let _guard = MISSING_FILE_LOCK.lock().unwrap();
    let map = read_missing_map(cache_dir);
    let key = missing_entry_key(provider, artist, title);
    let Some(&ts) = map.get(&key) else {
        return false;
    };
    now_unix_secs().saturating_sub(ts) < NEGATIVE_CACHE_SECS
}

fn mark_miss(cache_dir: &Path, provider: &str, artist: &str, title: &str) {
    let _guard = MISSING_FILE_LOCK.lock().unwrap();
    let mut map = read_missing_map(cache_dir);
    let now = now_unix_secs();
    // Prune very old entries (> 7 days) so missing_lyrics.txt stays tidy
    map.retain(|_, &mut ts| now.saturating_sub(ts) < 7 * 86400);
    map.insert(missing_entry_key(provider, artist, title), now);
    write_missing_map(cache_dir, &map);
}

fn clear_miss(cache_dir: &Path, provider: &str, artist: &str, title: &str) {
    let _guard = MISSING_FILE_LOCK.lock().unwrap();
    let mut map = read_missing_map(cache_dir);
    if map
        .remove(&missing_entry_key(provider, artist, title))
        .is_some()
    {
        write_missing_map(cache_dir, &map);
    }
}

fn read_source_preferences(path: &Path) -> HashMap<String, String> {
    match fs::read(path) {
        Ok(raw) => serde_json::from_slice(&raw).unwrap_or_else(|err| {
            warn!(%err, "Cannot read preferred lyrics sources");
            HashMap::new()
        }),
        Err(err) => {
            if err.kind() != std::io::ErrorKind::NotFound {
                warn!(%err, "Cannot read preferred lyrics sources");
            }
            HashMap::new()
        }
    }
}

fn save_source_preferences(
    path: &Path,
    preferences: &HashMap<String, String>,
) -> anyhow::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec(preferences)?)?;
    fs::rename(tmp, path)?;
    Ok(())
}

fn fetch_all_sources(
    cache_dir: &Path,
    manual_dir: &Path,
    backoff: &Arc<Mutex<HashMap<String, BackoffState>>>,
    req: &FetchReq,
    shared_cache: &Arc<Mutex<CachedTrackLyrics>>,
    generation: &Arc<AtomicU64>,
    notify_tx: &Sender<()>,
) {
    if generation.load(Ordering::Acquire) != req.generation {
        return;
    }

    let previous = {
        let current = shared_cache.lock().unwrap();
        if current.track_key == req.track_key {
            current.clone()
        } else {
            CachedTrackLyrics::default()
        }
    };
    let mut sources = previous.sources.clone();
    sources.retain(|source| source.id != "manual");
    let mut has_manual_file = false;
    let mut status_note = String::new();

    // 0. Manual `.lrc` ALWAYS takes top priority and is never overwritten!
    if let Some(manual_path) = find_manual_lrc_file(manual_dir, &req.artist, &req.title) {
        has_manual_file = true;
        if let Ok(raw) = fs::read_to_string(&manual_path) {
            let lines = parse_lrc(raw.trim_start_matches('\u{feff}'));
            if !lines.is_empty() {
                info!("Loaded manual lyrics from {}", manual_path.display());
                sources.insert(
                    0,
                    SourceLyrics {
                        id: "manual".into(),
                        label: "Manual .lrc".into(),
                        origin: "manual".into(),
                        lines,
                    },
                );
            } else {
                status_note = "Manual .lrc file has no valid [mm:ss] timestamps".into();
            }
        }
    }

    sources.sort_by_key(|source| source_priority(&source.id));
    let mut initial = CachedTrackLyrics {
        track_key: req.track_key.clone(),
        artist: req.artist.clone(),
        title: req.title.clone(),
        active_source_id: String::new(),
        preferred_source_id: req.preferred_source_id.clone(),
        has_manual_file,
        status_note,
        sources,
    };
    {
        let mut current = shared_cache.lock().unwrap();
        if generation.load(Ordering::Acquire) != req.generation {
            return;
        }
        if current.track_key == req.track_key && !current.preferred_source_id.is_empty() {
            initial
                .preferred_source_id
                .clone_from(&current.preferred_source_id);
        }
        initial.update_active_source();
        *current = initial;
        let _ = notify_tx.send(());
    }

    let readable_stem = readable_filename(&req.artist, &req.title);
    let providers: [(&str, &str); 7] = [
        ("portato", "Better Lyrics · Portato"),
        ("unison", "Unison Community"),
        ("lrclib", "LRCLIB"),
        ("qqmusic", "QQ Music"),
        ("binilyrics", "BiniLyrics"),
        ("better_lyrics", "Better Lyrics · TTML"),
        ("legato", "Better Lyrics · Legato"),
    ];

    // Fan out all 7 keyless providers in parallel (including Legato; no NetEase)
    let mut handles = Vec::new();
    for (pid, label) in providers {
        let cdir = cache_dir.to_path_buf();
        let rstem_c = readable_stem.clone();
        let art = req.artist.clone();
        let tit = req.title.clone();
        let dur = req.dur_sec;
        let cache_on = req.cache_enabled;
        let force = req.force_refresh;
        let lang_mode = req.language_mode.clone();
        let backoff_c = Arc::clone(backoff);
        let cache_c = Arc::clone(shared_cache);
        let generation_c = Arc::clone(generation);
        let notify_c = notify_tx.clone();
        let track_key = req.track_key.clone();
        let req_generation = req.generation;
        let pid_s = pid.to_string();
        let lbl_s = label.to_string();

        handles.push(std::thread::spawn(move || {
            let result = (|| -> Option<SourceLyrics> {
                let rich = matches!(
                    pid_s.as_str(),
                    "portato" | "unison" | "binilyrics" | "better_lyrics"
                );
                let path_for = |lang: &str, timed: bool| {
                    let suffix = if lang == "original" {
                        String::new()
                    } else {
                        format!("_{lang}")
                    };
                    let version = if timed { "_timed_v1" } else { "" };
                    cdir.join(format!("{rstem_c} [{pid_s}{suffix}{version}].lrc"))
                };
                let cache_file = path_for(&lang_mode, rich);
                if force {
                    clear_miss(&cdir, &pid_s, &art, &tit);
                }

                // Publish usable lyrics before a refresh, even if duration arrived late offline.
                if cache_on {
                    let mut candidates = vec![cache_file.clone()];
                    if rich {
                        candidates.push(path_for(&lang_mode, false));
                    }
                    if lang_mode != "original" {
                        if rich {
                            candidates.push(path_for("original", true));
                        }
                        candidates.push(path_for("original", false));
                    }
                    for path in candidates {
                        let Ok(raw) = fs::read_to_string(&path) else {
                            continue;
                        };
                        let lines = parse_lrc(&raw);
                        if !validate_lyrics_lines(&lines) {
                            continue;
                        }
                        publish_source(
                            &cache_c,
                            &generation_c,
                            req_generation,
                            &track_key,
                            SourceLyrics {
                                id: pid_s.clone(),
                                label: lbl_s.clone(),
                                origin: "cache".into(),
                                lines,
                            },
                            &notify_c,
                        );
                        if !force && path == cache_file {
                            return None;
                        }
                        break;
                    }
                    if !force && is_recent_miss(&cdir, &pid_s, &art, &tit) {
                        return None;
                    }
                }

                if generation_c.load(Ordering::Acquire) != req_generation {
                    return None;
                }

                // 2. Check provider backoff (HTTP 429 / 5xx temporary pause)
                {
                    let g = backoff_c.lock().unwrap();
                    if let Some(bs) = g.get(&pid_s) {
                        if let Some(until) = bs.until {
                            if Instant::now() < until {
                                return None;
                            }
                        }
                    }
                }

                // 3. Query online provider
                let res = match pid_s.as_str() {
                    "portato" => fetch_portato(&art, &tit, dur),
                    "unison" => fetch_unison(&art, &tit, dur, &lang_mode),
                    "lrclib" => fetch_lrclib(&art, &tit, dur),
                    "qqmusic" => fetch_qqmusic(&art, &tit, dur),
                    "binilyrics" => fetch_binilyrics(&art, &tit, &lang_mode),
                    "better_lyrics" => fetch_better_lyrics_ttml(&art, &tit, dur, &lang_mode),
                    "legato" => fetch_legato(&art, &tit, dur),
                    _ => ProviderFetch::Miss,
                };
                if generation_c.load(Ordering::Acquire) != req_generation {
                    return None;
                }

                match res {
                    ProviderFetch::Found(raw_lrc) => {
                        backoff_c.lock().unwrap().remove(&pid_s);
                        let lines = parse_lrc(&raw_lrc);
                        if validate_lyrics_lines(&lines) {
                            if cache_on {
                                let with_meta = if raw_lrc.contains("[ti:") {
                                    raw_lrc.clone()
                                } else {
                                    format!("[ti:{tit}]\n[ar:{art}]\n{raw_lrc}")
                                };
                                let tmp = cache_file.with_extension(format!(
                                    "{}.{}.tmp",
                                    std::process::id(),
                                    req_generation
                                ));
                                if let Err(err) = fs::write(&tmp, with_meta)
                                    .and_then(|_| fs::rename(&tmp, &cache_file))
                                {
                                    let _ = fs::remove_file(tmp);
                                    warn!(%err, "Cannot update lyrics cache");
                                }
                                clear_miss(&cdir, &pid_s, &art, &tit);
                            }
                            Some(SourceLyrics {
                                id: pid_s.clone(),
                                label: lbl_s.clone(),
                                origin: "online".into(),
                                lines,
                            })
                        } else {
                            if cache_on {
                                mark_miss(&cdir, &pid_s, &art, &tit);
                            }
                            None
                        }
                    }
                    ProviderFetch::Miss => {
                        backoff_c.lock().unwrap().remove(&pid_s);
                        if cache_on {
                            mark_miss(&cdir, &pid_s, &art, &tit);
                        }
                        None
                    }
                    ProviderFetch::TemporaryFailure => {
                        let mut g = backoff_c.lock().unwrap();
                        let bs = g.entry(pid_s.clone()).or_default();
                        bs.fails = (bs.fails + 1).min(5);
                        let delay_secs = (45u64 * (1u64 << (bs.fails - 1))).min(900);
                        bs.until = Some(Instant::now() + Duration::from_secs(delay_secs));
                        warn!(
                            "Lyrics provider '{}' temporary failure; backing off {}s",
                            pid_s, delay_secs
                        );
                        None
                    }
                }
            })();

            if let Some(source) = result {
                publish_source(
                    &cache_c,
                    &generation_c,
                    req_generation,
                    &track_key,
                    source,
                    &notify_c,
                );
            }
        }));
    }

    for h in handles {
        let _ = h.join();
    }
}

fn source_priority(id: &str) -> usize {
    match id {
        "manual" => 0,
        "portato" => 1,
        "unison" => 2,
        "lrclib" => 3,
        "qqmusic" => 4,
        "binilyrics" => 5,
        "better_lyrics" => 6,
        "legato" => 7,
        _ => usize::MAX,
    }
}

fn publish_source(
    cache: &Arc<Mutex<CachedTrackLyrics>>,
    generation: &Arc<AtomicU64>,
    req_generation: u64,
    track_key: &str,
    source: SourceLyrics,
    notify_tx: &Sender<()>,
) {
    if generation.load(Ordering::Acquire) != req_generation {
        return;
    }
    let mut current = cache.lock().unwrap();
    if current.track_key != track_key || generation.load(Ordering::Acquire) != req_generation {
        return;
    }

    let source_id = source.id.clone();
    if let Some(existing) = current
        .sources
        .iter_mut()
        .find(|existing| existing.id == source_id)
    {
        *existing = source;
    } else {
        current.sources.push(source);
    }
    current
        .sources
        .sort_by_key(|item| source_priority(&item.id));
    current.update_active_source();
    let source_count = current.sources.len();
    let artist = current.artist.clone();
    let title = current.title.clone();
    let source_ids = current
        .sources
        .iter()
        .map(|item| format!("{}({})", item.id, item.origin))
        .collect::<Vec<_>>();
    drop(current);

    info!(
        "Lyrics ready for '{} - {}' from {} source(s): {:?}",
        artist, title, source_count, source_ids
    );
    let _ = notify_tx.send(());
}

enum ProviderFetch {
    Found(String),
    Miss,
    TemporaryFailure,
}

fn fetch_legato(artist: &str, title: &str, dur_sec: u64) -> ProviderFetch {
    let url = format!(
        "https://api.betterlyrics.org/kugou/getLyrics?s={}&a={}&d={}",
        url_encode(title),
        url_encode(artist),
        dur_sec
    );
    match http_get_detailed(&url, "", 4800) {
        HttpFetchResult::TemporaryError => ProviderFetch::TemporaryFailure,
        HttpFetchResult::NotFound => ProviderFetch::Miss,
        HttpFetchResult::Ok(raw) => {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return ProviderFetch::Miss;
            };
            let Some(payload) = val
                .get("lyrics")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            else {
                return ProviderFetch::Miss;
            };
            ProviderFetch::Found(payload.to_string())
        }
    }
}

fn fetch_portato(artist: &str, title: &str, dur_sec: u64) -> ProviderFetch {
    let url = format!(
        "https://api.betterlyrics.org/qq/getLyrics?s={}&a={}&d={}",
        url_encode(title),
        url_encode(artist),
        dur_sec
    );
    match http_get_detailed(&url, "", 4800) {
        HttpFetchResult::TemporaryError => ProviderFetch::TemporaryFailure,
        HttpFetchResult::NotFound => ProviderFetch::Miss,
        HttpFetchResult::Ok(raw) => {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return ProviderFetch::Miss;
            };
            let Some(payload) = val.get("lyrics").and_then(|v| v.as_str()) else {
                return ProviderFetch::Miss;
            };
            match qrc_to_lrc(payload, title, artist) {
                Some(lrc) => ProviderFetch::Found(lrc),
                None => ProviderFetch::Miss,
            }
        }
    }
}

fn fetch_unison(artist: &str, title: &str, dur_sec: u64, lang_mode: &str) -> ProviderFetch {
    let url = format!(
        "https://unison.betterlyrics.org/lyrics?song={}&artist={}&duration={}",
        url_encode(title),
        url_encode(artist),
        dur_sec
    );
    match http_get_detailed(&url, "", 4800) {
        HttpFetchResult::TemporaryError => ProviderFetch::TemporaryFailure,
        HttpFetchResult::NotFound => ProviderFetch::Miss,
        HttpFetchResult::Ok(raw) => {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return ProviderFetch::Miss;
            };
            if val.get("success").and_then(|v| v.as_bool()) != Some(true) {
                return ProviderFetch::Miss;
            }
            let Some(data) = val.get("data") else {
                return ProviderFetch::Miss;
            };
            let fmt = data
                .get("format")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let Some(body) = data.get("lyrics").and_then(|v| v.as_str()) else {
                return ProviderFetch::Miss;
            };
            if fmt == "lrc" {
                ProviderFetch::Found(body.to_string())
            } else if fmt == "ttml" {
                match ttml_to_lrc(body, lang_mode) {
                    Some(lrc) => ProviderFetch::Found(lrc),
                    None => ProviderFetch::Miss,
                }
            } else {
                ProviderFetch::Miss
            }
        }
    }
}

fn fetch_lrclib(artist: &str, title: &str, dur_sec: u64) -> ProviderFetch {
    let exact_url = if dur_sec > 0 {
        format!(
            "https://lrclib.net/api/get?artist_name={}&track_name={}&duration={}",
            url_encode(artist),
            url_encode(title),
            dur_sec
        )
    } else {
        format!(
            "https://lrclib.net/api/get?artist_name={}&track_name={}",
            url_encode(artist),
            url_encode(title)
        )
    };
    match http_get_detailed(&exact_url, "", 4800) {
        HttpFetchResult::TemporaryError => return ProviderFetch::TemporaryFailure,
        HttpFetchResult::Ok(raw) => {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(s) = val
                    .get("syncedLyrics")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                {
                    return ProviderFetch::Found(s.to_string());
                }
            }
        }
        HttpFetchResult::NotFound => {}
    }

    // Strict fuzzy search fallback: verify title, artist, AND closest duration (avoids TV-Size vs Full mismatch!)
    let q = if artist.trim().is_empty() {
        title.to_string()
    } else {
        format!("{artist} {title}")
    };
    let search_url = format!("https://lrclib.net/api/search?q={}", url_encode(&q));
    match http_get_detailed(&search_url, "", 4800) {
        HttpFetchResult::TemporaryError => ProviderFetch::TemporaryFailure,
        HttpFetchResult::NotFound => ProviderFetch::Miss,
        HttpFetchResult::Ok(raw) => {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return ProviderFetch::Miss;
            };
            let Some(arr) = val.as_array() else {
                return ProviderFetch::Miss;
            };
            let title_key = normalize_key(&strip_title_tags(title));
            let artist_key = normalize_key(artist);

            let mut best: Option<(u64, String)> = None;
            for item in arr {
                let Some(synced) = item
                    .get("syncedLyrics")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                else {
                    continue;
                };
                let e_title = normalize_key(&strip_title_tags(
                    item.get("trackName").and_then(|v| v.as_str()).unwrap_or(""),
                ));
                let e_artist = normalize_key(
                    item.get("artistName")
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                );
                let title_ok = !title_key.is_empty()
                    && (e_title.contains(&title_key) || title_key.contains(&e_title));
                let artist_ok = artist_key.is_empty()
                    || e_artist.contains(&artist_key)
                    || artist_key.contains(&e_artist);
                if !(title_ok && artist_ok) {
                    continue;
                }
                let item_dur = item
                    .get("duration")
                    .and_then(|v| v.as_f64())
                    .map(|d| d.round().max(0.0) as u64)
                    .unwrap_or(0);
                let diff = if dur_sec > 0 && item_dur > 0 {
                    dur_sec.abs_diff(item_dur)
                } else {
                    15
                };
                // Reject huge duration mismatch (>25s off, e.g. TV-Size vs Full Version)
                if dur_sec > 0 && item_dur > 0 && diff > 25 {
                    continue;
                }
                if best.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) {
                    best = Some((diff, synced.to_string()));
                }
            }
            match best {
                Some((_, s)) => ProviderFetch::Found(s),
                None => ProviderFetch::Miss,
            }
        }
    }
}

fn fetch_qqmusic(artist: &str, title: &str, dur_sec: u64) -> ProviderFetch {
    let q = if artist.trim().is_empty() {
        title.to_string()
    } else {
        format!("{title} {artist}")
    };
    let search_url = format!(
        "https://c.y.qq.com/soso/fcgi-bin/client_search_cp?w={}&format=json",
        url_encode(&q)
    );
    let song_mid = match http_get_detailed(&search_url, "Referer: https://y.qq.com/", 4800) {
        HttpFetchResult::TemporaryError => return ProviderFetch::TemporaryFailure,
        HttpFetchResult::NotFound => return ProviderFetch::Miss,
        HttpFetchResult::Ok(raw) => {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return ProviderFetch::Miss;
            };
            let Some(list) = val.pointer("/data/song/list").and_then(|v| v.as_array()) else {
                return ProviderFetch::Miss;
            };
            let title_key = normalize_key(&strip_title_tags(title));
            let mut best_mid: Option<(u64, String)> = None;
            for song in list.iter().take(6) {
                let sname = normalize_key(&strip_title_tags(
                    song.get("songname").and_then(|v| v.as_str()).unwrap_or(""),
                ));
                if !title_key.is_empty()
                    && (sname.contains(&title_key) || title_key.contains(&sname))
                {
                    if let Some(mid) = song.get("songmid").and_then(|v| v.as_str()) {
                        let s_dur = song.get("interval").and_then(|v| v.as_u64()).unwrap_or(0);
                        let diff = if dur_sec > 0 && s_dur > 0 {
                            dur_sec.abs_diff(s_dur)
                        } else {
                            15
                        };
                        if dur_sec > 0 && s_dur > 0 && diff > 25 {
                            continue;
                        }
                        if best_mid.as_ref().map(|(bd, _)| diff < *bd).unwrap_or(true) {
                            best_mid = Some((diff, mid.to_string()));
                        }
                    }
                }
            }
            match best_mid {
                Some((_, m)) => m,
                None => return ProviderFetch::Miss,
            }
        }
    };

    let lyr_url = format!(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={}&format=json&nobase64=1",
        url_encode(&song_mid)
    );
    match http_get_detailed(&lyr_url, "Referer: https://y.qq.com/", 4800) {
        HttpFetchResult::TemporaryError => ProviderFetch::TemporaryFailure,
        HttpFetchResult::NotFound => ProviderFetch::Miss,
        HttpFetchResult::Ok(raw) => {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return ProviderFetch::Miss;
            };
            match val
                .get("lyric")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
            {
                Some(l) => ProviderFetch::Found(l.to_string()),
                None => ProviderFetch::Miss,
            }
        }
    }
}

fn fetch_binilyrics(artist: &str, title: &str, lang_mode: &str) -> ProviderFetch {
    let q = if artist.trim().is_empty() {
        title.to_string()
    } else {
        format!("{title} {artist}")
    };
    let url = format!(
        "https://lyrics-api.binimum.org/getLyrics?q={}",
        url_encode(&q)
    );
    let lyrics_url = match http_get_detailed(&url, "", 4800) {
        HttpFetchResult::TemporaryError => return ProviderFetch::TemporaryFailure,
        HttpFetchResult::NotFound => return ProviderFetch::Miss,
        HttpFetchResult::Ok(raw) => {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return ProviderFetch::Miss;
            };
            let Some(entries) = val.get("results").and_then(|v| v.as_array()) else {
                return ProviderFetch::Miss;
            };
            let title_key = normalize_key(&strip_title_tags(title));
            let artist_key = normalize_key(artist);
            let mut best_url: Option<String> = None;

            for entry in entries {
                let timing = entry
                    .get("timing_type")
                    .and_then(|v| v.as_str())
                    .unwrap_or("none");
                if timing == "none" {
                    continue;
                }
                let e_title = normalize_key(&strip_title_tags(
                    entry
                        .get("track_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                ));
                let e_artist = normalize_key(
                    entry
                        .get("artist_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or(""),
                );
                if !(e_title.contains(&title_key) || title_key.contains(&e_title)) {
                    continue;
                }
                if !artist_key.is_empty()
                    && !(e_artist.contains(&artist_key) || artist_key.contains(&e_artist))
                {
                    continue;
                }
                let Some(lurl) = entry.get("lyricsUrl").and_then(|v| v.as_str()) else {
                    continue;
                };
                // Safe host allowlist matching YASB
                if !(lurl.starts_with("https://lrc.red/")
                    || lurl.starts_with("https://www.lrc.red/")
                    || lurl.starts_with("https://lyrics-storage.binimum.org/"))
                {
                    continue;
                }
                best_url = Some(lurl.to_string());
                if timing == "word" {
                    break;
                }
            }
            match best_url {
                Some(u) => u,
                None => return ProviderFetch::Miss,
            }
        }
    };

    match http_get_detailed(&lyrics_url, "", 4800) {
        HttpFetchResult::TemporaryError => ProviderFetch::TemporaryFailure,
        HttpFetchResult::NotFound => ProviderFetch::Miss,
        HttpFetchResult::Ok(ttml) => match ttml_to_lrc(&ttml, lang_mode) {
            Some(lrc) => ProviderFetch::Found(lrc),
            None => ProviderFetch::Miss,
        },
    }
}

fn fetch_better_lyrics_ttml(
    artist: &str,
    title: &str,
    dur_sec: u64,
    lang_mode: &str,
) -> ProviderFetch {
    let url = format!(
        "https://api.betterlyrics.org/getLyrics?s={}&a={}&d={}",
        url_encode(title),
        url_encode(artist),
        dur_sec
    );
    match http_get_detailed(&url, "", 4800) {
        HttpFetchResult::TemporaryError => ProviderFetch::TemporaryFailure,
        HttpFetchResult::NotFound => ProviderFetch::Miss,
        HttpFetchResult::Ok(raw) => {
            let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return ProviderFetch::Miss;
            };
            let Some(ttml) = val.get("ttml").and_then(|v| v.as_str()) else {
                return ProviderFetch::Miss;
            };
            match ttml_to_lrc(ttml, lang_mode) {
                Some(lrc) => ProviderFetch::Found(lrc),
                None => ProviderFetch::Miss,
            }
        }
    }
}

/// Converts QQ Music QRC word-synced XML/payload into clean LRC, selecting ONLY the
/// original-language block (`LyricType="1"`) and stripping metadata lines!
fn qrc_to_lrc(payload: &str, title: &str, artist: &str) -> Option<String> {
    let content = extract_qrc_original_content(payload).unwrap_or_else(|| payload.to_string());
    let decoded = html_unescape(&content);

    let title_key = normalize_key(&strip_title_tags(title));
    let artist_key = normalize_key(artist);

    let mut out = String::new();
    for raw_line in decoded.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || is_lrc_id_tag(trimmed) {
            continue;
        }
        // QRC line format: `[start_ms,dur_ms]word(w_start,w_dur)word2(w_start,w_dur)...`
        if !trimmed.starts_with('[') {
            continue;
        }
        let Some(end_b) = trimmed.find(']') else {
            continue;
        };
        let header = &trimmed[1..end_b];
        let Some((start_s, dur_s)) = header.split_once(',') else {
            continue;
        };
        let Ok(start_ms) = start_s.trim().parse::<u64>() else {
            continue;
        };
        let body = &trimmed[end_b + 1..];
        let enhanced = qrc_inline_words(body);
        let (clean_text, _, _) = parse_inline_words(&enhanced, true);
        if clean_text.is_empty() {
            continue;
        }
        // Skip first-line "Title - Artist" QRC metadata header
        if start_ms == 0
            && !title_key.is_empty()
            && !artist_key.is_empty()
            && normalize_key(&clean_text) == format!("{title_key} - {artist_key}")
        {
            continue;
        }
        out.push_str(&format!("[{}][words:paired]", format_lrc_stamp(start_ms)));
        if let Some(end) = dur_s
            .trim()
            .parse::<u64>()
            .ok()
            .and_then(|dur| start_ms.checked_add(dur))
            .filter(|end| *end > start_ms)
        {
            out.push_str(&format!("[end:{end}]"));
        }
        out.push_str(&enhanced);
        out.push('\n');
    }

    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn extract_qrc_original_content(payload: &str) -> Option<String> {
    // Look for `<Lyric_1 ... LyricType="1" ... LyricContent="...">`
    let mut rest = payload;
    let mut fallback: Option<String> = None;
    while let Some(pos) = rest.find("<Lyric_") {
        rest = &rest[pos + 7..];
        let Some(tag_end) = xml_tag_end(rest) else {
            break;
        };
        let tag_body = &rest[..tag_end];
        rest = &rest[tag_end + 1..];

        let is_orig = xml_attr(tag_body, "LyricType") == Some("1") || tag_body.starts_with("1 ");
        if let Some(content) = xml_attr(tag_body, "LyricContent") {
            if is_orig {
                return Some(content.to_string());
            }
            if fallback.is_none() {
                fallback = Some(content.to_string());
            }
        }
    }
    fallback
}

fn format_lrc_stamp(ms: u64) -> String {
    format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

fn lrc_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn qrc_inline_words(body: &str) -> String {
    let mut out = String::new();
    let mut cursor = 0;
    let mut scan = 0;
    while let Some(open) = body[scan..].find('(').map(|i| scan + i) {
        let timing = body[open + 1..].find(')').and_then(|close| {
            let (start, duration) = body[open + 1..open + close + 1].split_once(',')?;
            let start = start.parse::<u64>().ok()?;
            let end = start.checked_add(duration.parse::<u64>().ok()?)?;
            Some((start, end, open + close + 2))
        });
        if let Some((start, end, after)) = timing {
            out.push_str(&format!(
                "<{}>{}<{}>",
                format_lrc_stamp(start),
                lrc_escape(&body[cursor..open]),
                format_lrc_stamp(end)
            ));
            cursor = after;
            scan = after;
        } else {
            scan = open + 1;
        }
    }
    out.push_str(&lrc_escape(&body[cursor..]));
    out
}

/// Role-aware TTML `<p begin="...">...</p>` -> LRC parser!
/// Respects `language_mode`:
/// - `"original"` (default): strips `x-transliteration`, `x-translation`, `x-bg` -> pure original script!
/// - `"romanized"`: prefers `x-transliteration` spans if available.
/// - `"translation"`: prefers `x-translation` spans if available.
/// - `"original_translation"`: joins original + translation cleanly.
fn ttml_to_lrc(ttml: &str, language_mode: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = ttml;
    let mut line_start = None;
    let mut line_end = None;
    let mut streams: [Vec<(String, Option<(u64, u64)>)>; 3] = Default::default();
    let mut spans: Vec<(usize, Option<(u64, u64)>)> = Vec::new();
    while let Some(open) = rest.find('<') {
        if line_start.is_some() {
            let (role, timing) = spans.last().copied().unwrap_or((0, None));
            if role < 3 {
                let stream = &mut streams[role];
                let mut text = String::new();
                let mut space = stream.last().is_some_and(|(text, _)| text.ends_with(' '));
                for ch in html_unescape(&rest[..open]).chars() {
                    let is_space = matches!(ch, ' ' | '\r' | '\n' | '\t');
                    if !is_space || !space {
                        text.push(if is_space { ' ' } else { ch });
                    }
                    space = is_space;
                }
                if !text.is_empty() {
                    if let Some((previous, _)) = stream.last_mut().filter(|(_, t)| *t == timing) {
                        previous.push_str(&text);
                    } else {
                        stream.push((text, timing));
                    }
                }
            }
        }
        rest = &rest[open + 1..];
        let Some(close) = xml_tag_end(rest) else {
            break;
        };
        let tag = &rest[..close];
        rest = &rest[close + 1..];
        let closing = tag.starts_with('/');
        let name = tag
            .trim_start_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches('/')
            .rsplit(':')
            .next()
            .unwrap_or("");
        match (name, closing) {
            ("p", false) => {
                line_start = xml_attr(tag, "begin").and_then(parse_ttml_clock_ms);
                line_end = xml_attr(tag, "end")
                    .and_then(parse_ttml_clock_ms)
                    .or_else(|| {
                        line_start?.checked_add(xml_attr(tag, "dur").and_then(parse_ttml_clock_ms)?)
                    });
                streams = Default::default();
                spans.clear();
            }
            ("span", false) if line_start.is_some() && !tag.ends_with('/') => {
                let (parent_role, inherited) = spans.last().copied().unwrap_or((0, None));
                let role = if parent_role == 3 {
                    3
                } else {
                    match xml_attr(tag, "role") {
                        Some("x-transliteration") => 1,
                        Some("x-translation") => 2,
                        Some("x-bg") => 3,
                        _ => parent_role,
                    }
                };
                let start = xml_attr(tag, "begin").and_then(parse_ttml_clock_ms);
                let timing = if let Some(start) = start {
                    let end = xml_attr(tag, "end")
                        .and_then(parse_ttml_clock_ms)
                        .or_else(|| {
                            start.checked_add(xml_attr(tag, "dur").and_then(parse_ttml_clock_ms)?)
                        })
                        .or_else(|| inherited.map(|(_, end)| end))
                        .or(line_end)
                        .filter(|end| *end >= start)
                        .unwrap_or(start);
                    Some((start, end))
                } else {
                    inherited
                };
                spans.push((role, timing));
            }
            ("span", true) => {
                spans.pop();
            }
            ("br", false) if line_start.is_some() => {
                let role = spans.last().map_or(0, |span| span.0);
                if role < 3 {
                    streams[role].push((" ".into(), None));
                }
            }
            ("p", true) => {
                let Some(start) = line_start.take() else {
                    continue;
                };
                let enhanced: Vec<String> = streams
                    .iter()
                    .map(|runs| {
                        runs.iter()
                            .map(|(text, timing)| match timing {
                                Some((start, end)) => format!(
                                    "<{}>{}<{}>",
                                    format_lrc_stamp(*start),
                                    lrc_escape(text),
                                    format_lrc_stamp(*end)
                                ),
                                None => lrc_escape(text),
                            })
                            .collect::<String>()
                    })
                    .collect();
                let plain: Vec<String> = enhanced
                    .iter()
                    .map(|line| parse_inline_words(line, true).0)
                    .collect();
                let line = match language_mode {
                    "romanized" if !plain[1].is_empty() => enhanced[1].clone(),
                    "translation" if !plain[2].is_empty() => enhanced[2].clone(),
                    "original_translation" if !plain[0].is_empty() && !plain[2].is_empty() => {
                        // Independent language tracks fall back to line sync, never guessed word times.
                        lrc_escape(&format!("{}  ({})", plain[0], plain[2]))
                    }
                    _ => enhanced[0].clone(),
                };
                if parse_inline_words(&line, true).0.is_empty() {
                    continue;
                }
                out.push_str(&format!("[{}][words:paired]", format_lrc_stamp(start)));
                if let Some(end) = line_end.filter(|end| *end > start) {
                    out.push_str(&format!("[end:{end}]"));
                }
                out.push_str(&line);
                out.push('\n');
            }
            _ => {}
        }
    }
    (!out.is_empty()).then_some(out)
}

fn xml_tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (index, ch) in tag.char_indices() {
        match (quote, ch) {
            (None, '\'' | '"') => quote = Some(ch),
            (Some(q), c) if q == c => quote = None,
            (None, '>') => return Some(index),
            _ => {}
        }
    }
    None
}

fn xml_attr<'a>(tag: &'a str, attribute: &str) -> Option<&'a str> {
    let mut rest = tag;
    while let Some(equal) = rest.find('=') {
        let name = rest[..equal]
            .split_whitespace()
            .last()?
            .rsplit(':')
            .next()?;
        rest = rest[equal + 1..].trim_start();
        let quote = rest.chars().next().filter(|ch| matches!(ch, '\'' | '"'))?;
        rest = &rest[1..];
        let end = rest.find(quote)?;
        if name == attribute {
            return Some(&rest[..end]);
        }
        rest = &rest[end + 1..];
    }
    None
}

fn parse_ttml_clock_ms(s: &str) -> Option<u64> {
    let s = s.trim();
    if let Some(ms) = s.strip_suffix("ms") {
        let ms = ms.parse::<f64>().ok()?;
        return (ms.is_finite() && ms >= 0.0 && ms < u64::MAX as f64).then_some(ms.round() as u64);
    }
    let t = s.trim_end_matches('s');
    let parts: Vec<&str> = t.split(':').collect();
    if parts
        .iter()
        .any(|part| part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
    {
        return None;
    }
    let secs_f: f64 = match parts.len() {
        1 => parts[0].parse().ok()?,
        2 => parts[0].parse::<f64>().ok()? * 60.0 + parts[1].parse::<f64>().ok()?,
        3 => {
            parts[0].parse::<f64>().ok()? * 3600.0
                + parts[1].parse::<f64>().ok()? * 60.0
                + parts[2].parse::<f64>().ok()?
        }
        _ => return None,
    };
    (secs_f.is_finite() && secs_f >= 0.0 && secs_f * 1000.0 < u64::MAX as f64)
        .then_some((secs_f * 1000.0).round() as u64)
}

/// XML named entities, NBSP, and decimal/hex numeric character references.
fn html_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        if let Some(semi) = rest.find(';').filter(|&idx| idx <= 12) {
            let ent = &rest[1..semi];
            let decoded_ch: Option<char> = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{00a0}'),
                _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                    u32::from_str_radix(&ent[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if ent.starts_with('#') => ent[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded_ch {
                out.push(ch);
                rest = &rest[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn is_lrc_id_tag(line: &str) -> bool {
    let l = line.trim();
    if !l.starts_with('[') {
        return false;
    }
    let prefix = l.get(1..4).unwrap_or("").to_ascii_lowercase();
    matches!(
        prefix.as_str(),
        "ti:" | "ar:" | "al:" | "by:" | "re:" | "ve:" | "off" | "len"
    )
}

fn parse_lrc_stamp(stamp: &str) -> Option<u64> {
    let (minutes, seconds) = stamp.split_once(':')?;
    if minutes.is_empty() || !minutes.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (seconds, fraction) = seconds.split_once('.').unwrap_or((seconds, ""));
    if seconds.is_empty()
        || !seconds.bytes().all(|b| b.is_ascii_digit())
        || fraction.len() > 3
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let seconds = seconds.parse::<u64>().ok()?;
    if seconds >= 60 {
        return None;
    }
    let millis = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<u64>().ok()? * 10u64.pow(3 - fraction.len() as u32)
    };
    minutes
        .parse::<u64>()
        .ok()?
        .checked_mul(60_000)?
        .checked_add(seconds * 1000)?
        .checked_add(millis)
}

fn parse_inline_words(raw: &str, paired: bool) -> (String, Vec<LyricWordItem>, Option<u64>) {
    let mut text = String::new();
    let mut markers = Vec::new();
    let mut rest = raw;
    while let Some(open) = rest.find('<') {
        text.push_str(&html_unescape(&rest[..open]));
        rest = &rest[open..];
        if let Some(close) = rest.find('>') {
            if let Some(ms) = parse_lrc_stamp(&rest[1..close]) {
                markers.push((ms, text.len()));
                rest = &rest[close + 1..];
                continue;
            }
        }
        // Only a numeric enhanced-LRC timestamp is markup, never a lyric's literal <...>.
        text.push('<');
        rest = &rest[1..];
    }
    text.push_str(&html_unescape(rest));
    let leading_bytes = text.len() - text.trim_start().len();
    let make_word = |start_ms, end_ms, from: usize, to: usize| {
        let raw_word = &text[from..to];
        let word = raw_word.trim();
        if word.is_empty() || end_ms < start_ms {
            return None;
        }
        let start_byte = from + raw_word.len() - raw_word.trim_start().len();
        let start_utf16 =
            u32::try_from(text[leading_bytes..start_byte].encode_utf16().count()).ok()?;
        let end_utf16 =
            start_utf16.checked_add(u32::try_from(word.encode_utf16().count()).ok()?)?;
        Some(LyricWordItem {
            start_ms,
            end_ms,
            text: word.to_string(),
            start_utf16: Some(start_utf16),
            end_utf16: Some(end_utf16),
        })
    };
    let mut words: Vec<LyricWordItem> = markers
        .windows(2)
        .enumerate()
        .filter_map(|(index, pair)| {
            // QRC/TTML cache pairs distinguish untimed text from an actual timed word in a gap.
            if paired && index % 2 != 0 {
                return None;
            }
            make_word(pair[0].0, pair[1].0, pair[0].1, pair[1].1)
        })
        .collect();
    let end_ms = markers
        .last()
        .filter(|(_, offset)| text[*offset..].trim().is_empty())
        .map(|(ms, _)| *ms)
        // A start-only cue cannot end its line just before that cue can be displayed.
        .filter(|end| {
            !words
                .last()
                .is_some_and(|word| word.start_ms == *end && word.end_ms == *end)
        });
    if let Some((start, offset)) = markers.last().filter(|_| !paired) {
        if let Some(word) = make_word(*start, *start, *offset, text.len()) {
            // A final start-only enhanced-LRC word is an instant cue, not a guessed duration.
            words.push(word);
        }
    }
    (text.trim().to_string(), words, end_ms)
}

fn parse_lrc(raw: &str) -> Vec<LyricLineItem> {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let mut trimmed = line.trim().trim_start_matches('\u{feff}');
        if is_lrc_id_tag(trimmed) {
            continue;
        }
        let mut stamps = Vec::new();
        let mut explicit_end = None;
        let mut paired_words = false;
        while trimmed.starts_with('[') {
            let Some(close_idx) = trimmed.find(']') else {
                break;
            };
            let stamp = &trimmed[1..close_idx];
            if let Some(ms) = parse_lrc_stamp(stamp) {
                stamps.push(ms);
            } else if !stamps.is_empty() && stamp == "words:paired" {
                paired_words = true;
            } else if !stamps.is_empty() && stamp.starts_with("end:") {
                explicit_end = stamp[4..].parse::<u64>().ok();
                if explicit_end.is_none() {
                    break;
                }
            } else {
                break;
            }
            trimmed = &trimmed[close_idx + 1..];
        }
        if stamps.is_empty() {
            continue;
        }
        let (text, words, terminal_end) = parse_inline_words(trimmed, paired_words);
        let original_start = stamps[0];
        for time_ms in stamps {
            let shift = |ms: u64| {
                if time_ms >= original_start {
                    ms.saturating_add(time_ms - original_start)
                } else {
                    ms.saturating_sub(original_start - time_ms)
                }
            };
            lines.push(LyricLineItem {
                time_ms,
                text: text.clone(),
                words: words
                    .iter()
                    .map(|word| LyricWordItem {
                        start_ms: shift(word.start_ms),
                        end_ms: shift(word.end_ms),
                        text: word.text.clone(),
                        start_utf16: word.start_utf16,
                        end_utf16: word.end_utf16,
                    })
                    .collect(),
                end_ms: explicit_end
                    .or(terminal_end)
                    .map(shift)
                    .filter(|end| *end > time_ms),
            });
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    let mut normalized: Vec<LyricLineItem> = Vec::with_capacity(lines.len());
    for line in lines {
        if let Some(previous) = normalized.last() {
            // Only real line ends establish silence, never progress fallbacks or word gaps.
            if let Some(end) = previous
                .end_ms
                .filter(|end| !previous.text.is_empty() && *end < line.time_ms)
            {
                normalized.push(LyricLineItem {
                    time_ms: end,
                    end_ms: Some(line.time_ms),
                    text: String::new(),
                    words: Vec::new(),
                });
            }
        }
        normalized.push(line);
    }
    normalized
}

fn validate_lyrics_lines(lines: &[LyricLineItem]) -> bool {
    if lines.len() < 2 {
        return false;
    }
    // Reject corrupted/binary payloads containing excessive replacement characters
    let mut total_chars = 0usize;
    let mut bad_chars = 0usize;
    for l in lines.iter().take(20) {
        for ch in l.text.chars() {
            total_chars += 1;
            if ch == '\u{FFFD}' || (ch.is_control() && !ch.is_whitespace()) {
                bad_chars += 1;
            }
        }
    }
    total_chars > 0 && bad_chars * 10 < total_chars
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_preserves_unicode_and_literal_symbols_and_only_consumes_real_timestamps() {
        let text =
            "[Chorus] <b> <3 & e\u{301} \u{1f469}\u{200d}\u{1f680} \u{266a} \u{304b}\u{3099}";
        let lines = parse_lrc(&format!(
            "[00:01.007]{text}\n[00:02.000]A &amp; B &lt;3 &nbsp; &#x1F3B5;\n[00:03.000]"
        ));
        assert_eq!(lines[0].text, text);
        assert_eq!(lines[0].time_ms, 1007);
        assert!(lines[0].words.is_empty());
        assert_eq!(lines[1].text, "A & B <3 \u{a0} \u{1f3b5}");
        assert!(lines[2].text.is_empty());
        assert!(
            parse_lrc("[00:NaN]bad\n[00:-1]bad\n[00:60]bad\n[99999999999999999999:01]bad")
                .is_empty()
        );
    }

    #[test]
    fn enhanced_lrc_keeps_word_gaps_precision_and_repeated_line_offsets() {
        let lines = parse_lrc("[00:01.000][00:10.000]<00:01.123>e\u{301} &lt;3 <00:01.456><00:02.100>\u{1f469}\u{200d}\u{1f680}<00:03.789>");
        assert_eq!(lines[0].text, "e\u{301} <3 \u{1f469}\u{200d}\u{1f680}");
        assert_eq!(lines[0].words.len(), 2);
        assert_eq!(
            (lines[0].words[0].start_ms, lines[0].words[0].end_ms),
            (1123, 1456)
        );
        assert_eq!(
            (lines[0].words[1].start_ms, lines[0].words[1].end_ms),
            (2100, 3789)
        );
        assert_eq!(lines[0].end_ms, Some(3789));
        assert_eq!(lines.len(), 3);
        assert_eq!((lines[1].time_ms, lines[1].end_ms), (3789, Some(10000)));
        assert!(lines[1].text.is_empty());
        assert!(lines[1].words.is_empty());
        assert_eq!(lines[2].end_ms, Some(12789));
        assert_eq!(lines[2].words[0].start_ms, 10123);
        let start_only = parse_lrc("[00:01]<00:01>first <00:02>last\n[00:05]next");
        assert_eq!(start_only[0].words[1].text, "last");
        assert_eq!(
            (
                start_only[0].words[1].start_ms,
                start_only[0].words[1].end_ms
            ),
            (2000, 2000)
        );
    }

    #[test]
    fn lrc_normalizes_sorted_real_gaps_and_preserves_explicit_blank_cues() {
        let lines = parse_lrc(
            "[00:10][end:11000]next\n[00:01][end:2000]first\n[00:02]\n[00:03]\n[00:05][end:6000]middle",
        );
        assert_eq!(
            lines.iter().map(|line| line.time_ms).collect::<Vec<_>>(),
            vec![1000, 2000, 3000, 5000, 6000, 10000]
        );
        for index in [1, 2, 4] {
            assert!(lines[index].text.is_empty());
            assert!(lines[index].words.is_empty());
        }
        assert_eq!(lines[1].end_ms, None);
        assert_eq!(lines[2].end_ms, None);
        assert_eq!(lines[4].end_ms, Some(10000));
    }

    #[test]
    fn lrc_does_not_invent_silence_from_fallbacks_overlaps_or_word_gaps() {
        for raw in [
            "[00:01]first\n[01:00]next",
            "[00:01][end:5000]first\n[00:05]next",
            "[00:01][end:6000]first\n[00:05]next",
            "[00:01][end:2000]first\n[00:01]same start",
            "[00:01][end:10000]<00:01>first<00:02> <00:08>held<00:10>\n[00:10]next",
            "[00:01]<00:01>first <00:02>last\n[01:00]next",
        ] {
            let lines = parse_lrc(raw);
            assert_eq!(lines.len(), 2, "{raw}");
            assert!(lines.iter().all(|line| !line.text.is_empty()), "{raw}");
        }
    }

    #[test]
    fn qrc_retains_absolute_word_durations_and_literal_parentheses() {
        let raw = "<Lyric_2 LyricType='2' LyricContent='[1000,2000]roman(1000,200)'/><Lyric_1 LyricType='1' LyricContent='[1000,9000]e\u{301} &amp; (hey)(1123,333) \u{1f469}\u{200d}\u{1f680} &lt;3(6000,2500)'/>";
        let converted = qrc_to_lrc(raw, "song", "artist").unwrap();
        let lines = parse_lrc(&converted);
        assert_eq!(
            lines[0].text,
            "e\u{301} & (hey) \u{1f469}\u{200d}\u{1f680} <3"
        );
        assert_eq!(lines[0].end_ms, Some(10000));
        assert_eq!(lines[0].words.len(), 2);
        assert_eq!(
            (lines[0].words[0].start_ms, lines[0].words[0].end_ms),
            (1123, 1456)
        );
        assert_eq!(
            (lines[0].words[1].start_ms, lines[0].words[1].end_ms),
            (6000, 8500)
        );
        assert_eq!(line_bounds(&lines, 0, 4000), (1000, 10000));
        assert_eq!(parse_lrc(&converted), lines); // The on-disk enhanced-LRC form loses no timing.
    }

    #[test]
    fn ttml_preserves_nested_timing_roles_spaces_and_entities() {
        let raw = r#"<tt:tt xmlns:tt='http://www.w3.org/ns/ttml'><tt:body><tt:p begin='1s' end='12s'>
            &lt;3 <tt:span begin='1.123s' end='1.456s'>e&#x301;</tt:span> middle <tt:span begin='6s' dur='2500ms'><tt:span>&#x1F469;&#x200D;&#x1F680;</tt:span> &amp; you</tt:span>
            <tt:span ttm:role='x-bg'><tt:span begin='2s' end='3s'>background</tt:span></tt:span><tt:span ttm:role='x-transliteration'>roma</tt:span><tt:span ttm:role='x-translation'>translated</tt:span>
            </tt:p></tt:body></tt:tt>"#;
        let lines = parse_lrc(&ttml_to_lrc(raw, "original").unwrap());
        assert_eq!(
            lines[0].text,
            "<3 e\u{301} middle \u{1f469}\u{200d}\u{1f680} & you"
        );
        assert_eq!(lines[0].end_ms, Some(12000));
        assert_eq!(lines[0].words.len(), 2);
        assert_eq!(lines[0].words[0].text, "e\u{301}");
        assert_eq!(
            (lines[0].words[1].start_ms, lines[0].words[1].end_ms),
            (6000, 8500)
        );
        let romanized = parse_lrc(&ttml_to_lrc(raw, "romanized").unwrap());
        assert_eq!(romanized[0].text, "roma");
        assert!(romanized[0].words.is_empty());
        assert_eq!(
            parse_lrc(&ttml_to_lrc(raw, "translation").unwrap())[0].text,
            "translated"
        );
        let combined = parse_lrc(&ttml_to_lrc(raw, "original_translation").unwrap());
        assert!(combined[0].text.ends_with("(translated)"));
        assert!(combined[0].words.is_empty());
        assert_eq!(parse_ttml_clock_ms("NaN"), None);
        assert_eq!(parse_ttml_clock_ms("-1:61"), None);
    }

    #[test]
    fn ttml_word_ranges_survive_cache_and_protocol_with_repeated_unicode_prefixes() {
        for (prefix, word, start, end) in [
            ("la ", "la", 3, 5),
            (
                "\u{1f469}\u{200d}\u{1f680} & e\u{301} la ",
                "e\u{301} la",
                14,
                19,
            ),
        ] {
            let raw = format!(
                "<p begin='1s' end='9s'>  {}<span begin='5s' end='6s'>{word}</span>  </p>",
                lrc_escape(prefix)
            );
            let cached_raw = ttml_to_lrc(&raw, "original").unwrap();
            let lines = parse_lrc(&cached_raw);
            assert_eq!(lines[0].text, format!("{prefix}{word}"));
            assert_eq!(lines[0].words.len(), 1);
            let timed = &lines[0].words[0];
            assert_eq!(
                (timed.start_utf16, timed.end_utf16),
                (Some(start), Some(end))
            );
            assert_eq!((timed.start_ms, timed.end_ms), (5000, 6000));
            let utf16: Vec<u16> = lines[0].text.encode_utf16().collect();
            assert_eq!(
                String::from_utf16(&utf16[start as usize..end as usize]).unwrap(),
                word
            );
            let restored: Vec<LyricLineItem> =
                serde_json::from_str(&serde_json::to_string(&lines).unwrap()).unwrap();
            assert_eq!(restored, lines);
        }
    }

    #[test]
    fn ttml_begin_only_words_keep_real_start_and_inherited_end_or_instant_cue() {
        for (raw, expected_end, line_end) in [
            ("<p begin='1s' end='9s'><span begin='5s'>late</span></p>", 9000, Some(9000)),
            ("<p begin='1s'><span begin='5s'>late</span></p>", 5000, None),
            ("<p begin='1s' end='9s'><span begin='2s' end='7s'><span begin='5s'>late</span></span></p>", 7000, Some(9000)),
        ] {
            let cached_raw = ttml_to_lrc(raw, "original").unwrap();
            let lines = parse_lrc(&cached_raw);
            assert_eq!(lines[0].text, "late");
            assert_eq!(lines[0].words.len(), 1);
            assert_eq!(lines[0].end_ms, line_end);
            let word = &lines[0].words[0];
            assert_eq!((word.start_ms, word.end_ms), (5000, expected_end));
            assert_eq!((word.start_utf16, word.end_utf16), (Some(0), Some(4)));
            let restored: Vec<LyricLineItem> = serde_json::from_str(&serde_json::to_string(&lines).unwrap()).unwrap();
            assert_eq!(restored, lines);
        }
    }

    #[test]
    fn legacy_rich_caches_remain_available_without_network_and_timed_cache_supersedes_them() {
        let directory = std::env::temp_dir().join(format!(
            "celestia-lyrics-legacy-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let legacy = "[00:01]legacy first\n[00:05]legacy second";
        for provider in ["portato", "unison", "binilyrics", "better_lyrics"] {
            fs::write(
                directory.join(format!("artist - song [{provider}].lrc")),
                legacy,
            )
            .unwrap();
        }
        // Every provider is paused before calling the real cache-loading path: no network is used.
        let backoff = Arc::new(Mutex::new(
            [
                "portato",
                "unison",
                "lrclib",
                "qqmusic",
                "binilyrics",
                "better_lyrics",
                "legato",
            ]
            .into_iter()
            .map(|id| {
                (
                    id.to_string(),
                    BackoffState {
                        until: Some(Instant::now() + Duration::from_secs(3600)),
                        fails: 0,
                    },
                )
            })
            .collect(),
        ));
        let req = FetchReq {
            generation: 1,
            track_key: "artist|song".into(),
            preferred_source_id: String::new(),
            artist: "artist".into(),
            title: "song".into(),
            dur_sec: 120,
            cache_enabled: true,
            language_mode: "original".into(),
            force_refresh: false,
        };
        let cache = Arc::new(Mutex::new(CachedTrackLyrics::default()));
        let generation = Arc::new(AtomicU64::new(1));
        let (notify, _updates) = mpsc::channel();
        fetch_all_sources(
            &directory,
            &directory.join("manual"),
            &backoff,
            &req,
            &cache,
            &generation,
            &notify,
        );
        let cached = cache.lock().unwrap().clone();
        assert_eq!(cached.sources.len(), 4);
        for source in &cached.sources {
            assert_eq!(source.origin, "cache");
            assert_eq!(source.lines[0].text, "legacy first");
            assert!(source.lines.iter().all(|line| line.words.is_empty()));
            assert_eq!(
                fs::read_to_string(directory.join(format!("artist - song [{}].lrc", source.id)))
                    .unwrap(),
                legacy
            );
        }
        let fresh = ttml_to_lrc("<p begin='1s' end='9s'>la <span begin='5s'>la</span></p><p begin='10s' end='12s'>next</p>", "original").unwrap();
        fs::write(
            directory.join("artist - song [portato_timed_v1].lrc"),
            fresh,
        )
        .unwrap();
        fetch_all_sources(
            &directory,
            &directory.join("manual"),
            &backoff,
            &req,
            &cache,
            &generation,
            &notify,
        );
        let upgraded = cache.lock().unwrap().clone();
        assert_eq!(upgraded.sources.len(), 4);
        assert_eq!(upgraded.sources[0].id, "portato");
        assert_eq!(upgraded.sources[0].lines[0].text, "la la");
        assert_eq!(upgraded.sources[0].lines[0].words[0].start_utf16, Some(3));

        // A new MusicBee session may report the duration after the first fetch starts.
        let plain = directory.join("artist - song [lrclib].lrc");
        fs::write(&plain, legacy).unwrap();
        let (mut mgr, requests) = manager_without_worker();
        mgr.whitelist = celestia_protocol::config::LyricsConfig::default().whitelist;
        mgr.source_preferences
            .insert(req.track_key.clone(), "lrclib".into());
        let mut media = MediaInfo {
            has_media: true,
            is_playing: true,
            app_id: "MusicBee.exe".into(),
            artist: "artist".into(),
            title: "song".into(),
            ..MediaInfo::default()
        };
        mgr.resolve(&media);
        assert_eq!(requests.try_recv().unwrap().track_key, req.track_key);
        media.duration_ms = 120_000;
        mgr.resolve(&media);
        let refresh = requests.try_recv().unwrap();
        assert!(refresh.force_refresh);
        fetch_all_sources(
            &directory,
            &directory.join("manual"),
            &backoff,
            &refresh,
            &mgr.cache,
            &mgr.generation,
            &notify,
        );
        assert_eq!(mgr.resolve(&media).source_id, "lrclib");
        assert_eq!(fs::read_to_string(&plain).unwrap(), legacy);
        assert_eq!(mgr.cache.lock().unwrap().sources[0].lines[0].text, "la la");
        let translated = FetchReq {
            language_mode: "translation".into(),
            ..req
        };
        *cache.lock().unwrap() = CachedTrackLyrics::default();
        fetch_all_sources(
            &directory,
            &directory.join("manual"),
            &backoff,
            &translated,
            &cache,
            &generation,
            &notify,
        );
        assert_eq!(cache.lock().unwrap().sources.len(), 5);
        assert!(backoff
            .lock()
            .unwrap()
            .values()
            .all(|state| state.fails == 0));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn manual_metadata_scan_does_not_slice_through_a_unicode_lyric() {
        let directory = std::env::temp_dir().join(format!(
            "celestia-lyrics-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let file = directory.join("unrelated-name.lrc");
        fs::write(
            &file,
            "\u{00e9}\u{1f469}\u{200d}\u{1f680}\n[ti:song]\n[ar:artist]\n[00:01]line",
        )
        .unwrap();
        let result = find_manual_lrc_file(&directory, "artist", "song");
        fs::remove_file(&file).unwrap();
        fs::remove_dir(&directory).unwrap();
        assert_eq!(result, Some(file));
    }

    #[test]
    fn resolve_respects_real_ends_gaps_seeks_and_offset_without_compressing_words() {
        let (mut mgr, requests) = manager_without_worker();
        let mut media = MediaInfo {
            has_media: true,
            is_playing: true,
            title: "song".into(),
            artist: "artist".into(),
            app_id: "spotify.exe".into(),
            position_ms: 2500,
            ..MediaInfo::default()
        };
        mgr.resolve(&media);
        let request = requests.try_recv().unwrap();
        *mgr.cache.lock().unwrap() = CachedTrackLyrics {
            track_key: request.track_key,
            sources: vec![SourceLyrics {
                lines: parse_lrc("[00:01.000][end:12000]<00:01.000>first<00:01.500> <00:09.000>held<00:12.000>\n[00:20.000][end:21000]second"),
                ..source("portato")
            }],
            ..CachedTrackLyrics::default()
        };
        let first = mgr.resolve(&media);
        assert_eq!(
            (first.active_index, first.line_start_ms, first.line_end_ms),
            (0, 1000, 12000)
        );
        assert_eq!(first.lines[0].words[1].start_ms, 9000);
        for position in [12000, 13000, 19999] {
            media.position_ms = position;
            let gap = mgr.resolve(&media);
            assert!(gap.has_lyrics);
            assert_eq!(
                (gap.active_index, gap.line_start_ms, gap.line_end_ms),
                (1, 12000, 20000)
            );
            assert!(gap.current_line.is_empty());
            assert_eq!(gap.next_line, "second");
            assert!((gap.line_progress - (position - 12000) as f32 / 8000.0).abs() < 0.0001);
        }
        for (position, index, text) in [
            (20000, 2, "second"),
            (21000, -1, ""),
            (15000, 1, ""),
            (11999, 0, "first held"),
        ] {
            media.position_ms = position;
            let resolved = mgr.resolve(&media);
            assert_eq!(
                (resolved.active_index, resolved.current_line.as_str()),
                (index, text)
            );
        }
        media.position_ms = 1100;
        assert_eq!(mgr.resolve(&media).active_index, 0);
        media.position_ms = 500;
        assert_eq!(mgr.resolve(&media).active_index, -1);
        mgr.karaoke_offset_ms = 1000;
        assert_eq!(mgr.resolve(&media).active_index, 0);
        media.position_ms = 11000;
        assert_eq!(mgr.resolve(&media).active_index, 1);
        media.position_ms = 19000;
        assert_eq!(mgr.resolve(&media).active_index, 2);
        let plain = parse_lrc("[00:01]line\n[00:15]next");
        assert_eq!(plain.len(), 2);
        assert_eq!(line_bounds(&plain, 0, 4000), (1000, 15000));
        assert_eq!(line_bounds(&plain, 1, 4000), (15000, 19000));
        mgr.cache.lock().unwrap().sources[0].lines = plain;
        media.position_ms = 30000;
        assert_eq!(mgr.resolve(&media).current_line, "next");
    }

    #[test]
    fn resolve_selects_explicit_blank_cues_at_boundaries_and_after_seeks() {
        let (mut mgr, requests) = manager_without_worker();
        let mut media = MediaInfo {
            has_media: true,
            title: "song".into(),
            artist: "artist".into(),
            app_id: "spotify.exe".into(),
            ..MediaInfo::default()
        };
        mgr.resolve(&media);
        *mgr.cache.lock().unwrap() = CachedTrackLyrics {
            track_key: requests.try_recv().unwrap().track_key,
            sources: vec![SourceLyrics {
                lines: parse_lrc("[00:01]first\n[00:02]\n[00:05]next"),
                ..source("manual")
            }],
            ..CachedTrackLyrics::default()
        };
        for (position, index, text) in [
            (1999, 0, "first"),
            (2000, 1, ""),
            (4999, 1, ""),
            (5000, 2, "next"),
            (3000, 1, ""),
            (1000, 0, "first"),
        ] {
            media.position_ms = position;
            let resolved = mgr.resolve(&media);
            assert!(resolved.has_lyrics);
            assert_eq!(resolved.lines.len(), 3);
            assert_eq!(
                (resolved.active_index, resolved.current_line.as_str()),
                (index, text)
            );
            if index == 1 {
                assert_eq!((resolved.line_start_ms, resolved.line_end_ms), (2000, 5000));
            }
        }
    }

    #[test]
    fn lyrics_whitelist_matches_media_app_id_or_name_case_insensitively() {
        assert!(matches_lyrics_whitelist(
            "spotify.exe",
            "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify",
            "Spotify"
        ));
        assert!(matches_lyrics_whitelist("foobar", "", "Foobar2000"));
        assert!(!matches_lyrics_whitelist("vlc", "Spotify", "Spotify"));
        assert!(!matches_lyrics_whitelist("  ", "Spotify", "Spotify"));
        assert!(!matches_lyrics_whitelist(".exe", "Spotify", "Spotify"));
        assert!(!matches_lyrics_whitelist("spotify", "", ""));
        assert!(!matches_lyrics_whitelist("foobar2000", "", "foo"));
    }

    #[test]
    fn lyrics_pid_requires_the_only_matching_audio_process() {
        let spotify = |pid| RunningAudioApp {
            pid,
            exe_name: "spotify".into(),
            device_name: String::new(),
            active: true,
            peak: 0.0,
        };
        let allowed = |entry: &str, apps: &[RunningAudioApp]| {
            matches_lyrics_pid(
                &[entry.into()],
                "SpotifyAB.SpotifyMusic_id!Spotify",
                "Spotify",
                apps,
            )
        };
        assert!(allowed("Spotify.exe:12", &[spotify(12)]));
        assert!(allowed("12", &[spotify(12)]));
        assert!(!allowed("spotify:12", &[spotify(13)]));
        assert!(!allowed("spotify:12", &[]));
        assert!(!allowed("spotify:12", &[spotify(12), spotify(13)]));
        assert!(!allowed("spot:12", &[spotify(12)]));
        assert!(!allowed("other:12", &[spotify(12)]));
    }

    fn manager_without_worker() -> (LyricsManager, mpsc::Receiver<FetchReq>) {
        let (tx, rx) = mpsc::channel();
        (
            LyricsManager {
                tx,
                cache: Arc::new(Mutex::new(CachedTrackLyrics::default())),
                generation: Arc::new(AtomicU64::new(0)),
                cache_dir: PathBuf::new(),
                manual_dir: PathBuf::new(),
                source_preferences: HashMap::new(),
                last_requested_key: String::new(),
                last_artist: String::new(),
                last_title: String::new(),
                last_dur_sec: 0,
                last_app_id: String::new(),
                last_app_name: String::new(),
                cache_enabled: true,
                whitelist: vec!["spotify".into(), "vlc".into()],
                language_mode: "original".into(),
                karaoke_offset_ms: 0,
                karaoke_max_line_ms: 4000,
                cache_entries_count: 0,
                cache_count_updated_at: Instant::now(),
            },
            rx,
        )
    }

    #[test]
    fn same_track_reuses_lyrics_after_media_session_disappears() {
        let (mut mgr, requests) = manager_without_worker();
        let mut media = MediaInfo {
            has_media: true,
            is_playing: true,
            title: "song".into(),
            app_id: "spotify.exe".into(),
            ..MediaInfo::default()
        };
        mgr.resolve(&media);
        let request = requests.try_recv().unwrap();
        *mgr.cache.lock().unwrap() = CachedTrackLyrics {
            track_key: request.track_key,
            sources: vec![source("lrclib")],
            ..CachedTrackLyrics::default()
        };
        assert!(mgr.resolve(&media).has_lyrics);
        assert!(!mgr.resolve(&MediaInfo::default()).has_lyrics);
        let title = std::mem::take(&mut media.title);
        assert!(!mgr.resolve(&media).has_lyrics);
        media.title = title;
        assert!(mgr.resolve(&media).has_lyrics);
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn whitelist_blocks_fetch_display_refresh_and_stale_results() {
        let (mut mgr, requests) = manager_without_worker();
        let mut media = MediaInfo {
            has_media: true,
            title: "song".into(),
            artist: "artist".into(),
            app_id: "spotify.exe".into(),
            ..MediaInfo::default()
        };
        mgr.resolve(&media);
        let request = requests.try_recv().unwrap();
        *mgr.cache.lock().unwrap() = CachedTrackLyrics {
            track_key: request.track_key.clone(),
            sources: vec![source("lrclib")],
            ..CachedTrackLyrics::default()
        };
        assert!(mgr.resolve(&media).has_lyrics);

        media.app_id = "unlisted.exe".into();
        assert!(!mgr.resolve(&media).has_lyrics);
        mgr.force_refresh_current();
        assert!(requests.try_recv().is_err());
        assert!(mgr.generation.load(Ordering::Acquire) > request.generation);
        let (notify, updates) = mpsc::channel();
        publish_source(
            &mgr.cache,
            &mgr.generation,
            request.generation,
            &request.track_key,
            source("portato"),
            &notify,
        );
        assert!(mgr.cache.lock().unwrap().sources.is_empty());
        assert!(updates.try_recv().is_err());

        mgr.whitelist.clear();
        media.app_id = "spotify.exe".into();
        assert!(!mgr.resolve(&media).has_lyrics);
        assert!(requests.try_recv().is_err());
    }

    #[test]
    fn same_track_source_change_updates_whitelist_identity() {
        let (mut mgr, requests) = manager_without_worker();
        let mut media = MediaInfo {
            has_media: true,
            title: "song".into(),
            artist: "artist".into(),
            app_id: "spotify.exe".into(),
            ..MediaInfo::default()
        };
        mgr.resolve(&media);
        let request = requests.try_recv().unwrap();
        media.app_id = "vlc.exe".into();
        media.app_name = "VLC".into();
        mgr.resolve(&media);
        assert_eq!(mgr.last_app_id, "vlc.exe");
        assert_eq!(mgr.last_app_name, "VLC");
        assert!(requests.try_recv().is_err());

        mgr.update_settings(true, vec!["spotify".into()], "original".into(), 0, 4000);
        assert!(mgr.last_requested_key.is_empty());
        assert!(mgr.cache.lock().unwrap().sources.is_empty());
        assert!(mgr.generation.load(Ordering::Acquire) > request.generation);
        mgr.force_refresh_current();
        assert!(requests.try_recv().is_err());
        assert!(!mgr.resolve(&media).has_lyrics);

        mgr.update_settings(true, vec!["vlc".into()], "original".into(), 0, 4000);
        mgr.resolve(&media);
        assert!(requests.try_recv().is_ok());
    }

    fn source(id: &str) -> SourceLyrics {
        SourceLyrics {
            id: id.into(),
            label: id.into(),
            origin: "cache".into(),
            lines: vec![LyricLineItem {
                time_ms: 0,
                text: "line".into(),
                words: Vec::new(),
                end_ms: None,
            }],
        }
    }

    #[test]
    fn sources_are_published_as_each_provider_finishes() {
        let cache = Arc::new(Mutex::new(CachedTrackLyrics {
            track_key: "artist|song".into(),
            artist: "artist".into(),
            title: "song".into(),
            ..CachedTrackLyrics::default()
        }));
        let generation = Arc::new(AtomicU64::new(1));
        let (notify_tx, notify_rx) = mpsc::channel();

        publish_source(
            &cache,
            &generation,
            1,
            "artist|song",
            source("unison"),
            &notify_tx,
        );
        assert_eq!(cache.lock().unwrap().sources.len(), 1);
        assert!(notify_rx.try_recv().is_ok());

        publish_source(
            &cache,
            &generation,
            1,
            "artist|song",
            source("portato"),
            &notify_tx,
        );
        let current = cache.lock().unwrap();
        assert_eq!(current.sources[0].id, "portato");
        assert_eq!(current.sources[1].id, "unison");
        assert_eq!(current.active_source_id, "portato");
        assert!(notify_rx.try_recv().is_ok());
    }

    #[test]
    fn stale_track_results_are_discarded() {
        let cache = Arc::new(Mutex::new(CachedTrackLyrics {
            track_key: "current|song".into(),
            ..CachedTrackLyrics::default()
        }));
        let generation = Arc::new(AtomicU64::new(2));
        let (notify_tx, notify_rx) = mpsc::channel();

        publish_source(
            &cache,
            &generation,
            1,
            "old|song",
            source("lrclib"),
            &notify_tx,
        );

        assert!(cache.lock().unwrap().sources.is_empty());
        assert!(notify_rx.try_recv().is_err());
    }

    #[test]
    fn incremental_results_preserve_an_explicit_source_selection() {
        let cache = Arc::new(Mutex::new(CachedTrackLyrics {
            track_key: "artist|song".into(),
            active_source_id: "unison".into(),
            preferred_source_id: "unison".into(),
            sources: vec![source("unison")],
            ..CachedTrackLyrics::default()
        }));
        let generation = Arc::new(AtomicU64::new(4));
        let (notify_tx, _notify_rx) = mpsc::channel();

        publish_source(
            &cache,
            &generation,
            4,
            "artist|song",
            source("portato"),
            &notify_tx,
        );

        let current = cache.lock().unwrap();
        assert_eq!(current.active_source_id, "unison");
        assert_eq!(current.preferred_source_id, "unison");
    }

    #[test]
    fn remembers_explicit_sources_per_track_and_uses_them_when_available() {
        let dir =
            std::env::temp_dir().join(format!("celestia-lyrics-sources-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sources.json");
        let (mut mgr, requests) = manager_without_worker();
        mgr.manual_dir = dir.join("manual");
        mgr.cache_enabled = false;
        let mut media = MediaInfo {
            has_media: true,
            title: "First".into(),
            artist: "Artist".into(),
            app_id: "spotify.exe".into(),
            ..MediaInfo::default()
        };
        for (title, id) in [("First", "unison"), ("Second", "lrclib")] {
            media.title = title.into();
            mgr.resolve(&media);
            let req = requests.try_recv().unwrap();
            *mgr.cache.lock().unwrap() = CachedTrackLyrics {
                track_key: req.track_key.clone(),
                sources: vec![source("portato"), source(id)],
                ..CachedTrackLyrics::default()
            };
            mgr.select_source(&req.track_key, id);
            mgr.select_source(&req.track_key, "unavailable");
            mgr.select_source("old|track", "portato");
            assert_eq!(mgr.resolve(&media).source_id, id);
        }
        let (mut reopened, requests) = manager_without_worker();
        reopened.source_preferences = read_source_preferences(&path);
        assert_eq!(reopened.source_preferences.len(), 2);
        for (title, id) in [("First", "unison"), ("Second", "lrclib")] {
            media.title = title.into();
            reopened.resolve(&media);
            let req = requests.try_recv().unwrap();
            assert_eq!(req.preferred_source_id, id);
            *reopened.cache.lock().unwrap() = CachedTrackLyrics {
                track_key: req.track_key.clone(),
                preferred_source_id: req.preferred_source_id,
                ..CachedTrackLyrics::default()
            };
            let (notify, _updates) = mpsc::channel();
            for (arrived, expected) in [("portato", "portato"), (id, id)] {
                publish_source(
                    &reopened.cache,
                    &reopened.generation,
                    req.generation,
                    &req.track_key,
                    source(arrived),
                    &notify,
                );
                assert_eq!(reopened.resolve(&media).source_id, expected);
            }
        }
        assert_eq!(read_source_preferences(&path), reopened.source_preferences);
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}

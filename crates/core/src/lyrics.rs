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

use crate::http_client::{http_get_detailed, url_encode, HttpFetchResult};
use celestia_protocol::config_dir;
use celestia_protocol::ipc::{LyricLineItem, LyricSourceItem, LyricsInfo, MediaInfo};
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
    raw_lrc: String,
    lines: Vec<LyricLineItem>,
}

#[derive(Debug, Clone, Default)]
struct CachedTrackLyrics {
    track_key: String,
    artist: String,
    title: String,
    active_source_id: String,
    source_manually_selected: bool,
    has_manual_file: bool,
    status_note: String,
    sources: Vec<SourceLyrics>,
}

#[derive(Clone)]
struct FetchReq {
    generation: u64,
    track_key: String,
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
    last_requested_key: String,
    last_artist: String,
    last_title: String,
    last_dur_sec: u64,
    cache_enabled: bool,
    language_mode: String,
    karaoke_offset_ms: i32,
    karaoke_max_line_ms: u32,
    cache_entries_count: u32,
    cache_count_updated_at: Instant,
}

impl LyricsManager {
    pub fn start(
        cache_enabled: bool,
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
            last_requested_key: String::new(),
            last_artist: String::new(),
            last_title: String::new(),
            last_dur_sec: 0,
            cache_enabled,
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
        language_mode: String,
        karaoke_offset_ms: i32,
        karaoke_max_line_ms: u32,
    ) {
        let lang_changed = self.language_mode != language_mode;
        self.cache_enabled = cache_enabled;
        self.language_mode = language_mode;
        self.karaoke_offset_ms = karaoke_offset_ms.clamp(-3000, 3000);
        self.karaoke_max_line_ms = karaoke_max_line_ms.clamp(1500, 12_000);
        if lang_changed && !self.last_requested_key.is_empty() {
            self.force_refresh_current();
        }
    }

    pub fn select_source(&self, source_id: &str) {
        let mut g = self.cache.lock().unwrap();
        if g.sources.iter().any(|s| s.id == source_id) {
            g.active_source_id = source_id.to_string();
            g.source_manually_selected = true;
        }
    }

    fn enqueue_fetch(&self, mut req: FetchReq) {
        req.generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self.tx.send(req);
    }

    pub fn force_refresh_current(&mut self) {
        if self.last_requested_key.is_empty() {
            return;
        }
        self.enqueue_fetch(FetchReq {
            generation: 0,
            track_key: self.last_requested_key.clone(),
            artist: self.last_artist.clone(),
            title: self.last_title.clone(),
            dur_sec: self.last_dur_sec,
            cache_enabled: self.cache_enabled,
            language_mode: self.language_mode.clone(),
            force_refresh: true,
        });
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
        let _ = fs::create_dir_all(&self.manual_dir);
        let _ = std::process::Command::new("explorer.exe")
            .arg(&self.manual_dir)
            .spawn();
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

        if !media.has_media || media.title.trim().is_empty() {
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

        if track_key != self.last_requested_key || dur_arrived_late {
            self.last_requested_key = track_key.clone();
            self.last_artist = clean_artist.clone();
            self.last_title = clean_title.clone();
            self.last_dur_sec = dur_sec_now;
            self.enqueue_fetch(FetchReq {
                generation: 0,
                track_key: track_key.clone(),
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

        let idx = active_idx.unwrap_or(0);
        let current_line = active_src.lines[idx].text.clone();
        let next_line = active_src
            .lines
            .get(idx + 1)
            .map(|l| l.text.clone())
            .unwrap_or_default();

        // Smooth karaoke timing bounded by karaoke_max_line_ms (4000ms default, matching YASB!)
        let max_line_ms = (self.karaoke_max_line_ms as u64).clamp(1500, 12_000);
        let (line_start_ms, line_end_ms, line_progress) = if let Some(i) = active_idx {
            let start = active_src.lines[i].time_ms;
            let raw_end = active_src
                .lines
                .get(i + 1)
                .map(|l| l.time_ms)
                .unwrap_or_else(|| start.saturating_add(max_line_ms));
            let end = raw_end
                .min(start.saturating_add(max_line_ms))
                .max(start.saturating_add(600));
            let span = end.saturating_sub(start).max(600) as f32;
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
            lines: active_src.lines.clone(),
        }
    }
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
                    && l[..4].eq_ignore_ascii_case("[ti:")
                    && l.ends_with(']')
                    && ti.is_empty()
                {
                    ti = l[4..l.len() - 1].trim().to_string();
                } else if l.len() > 5
                    && l[..4].eq_ignore_ascii_case("[ar:")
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
            let decoded = html_unescape(raw.trim_start_matches('\u{feff}'));
            let lines = parse_lrc(&decoded);
            if !lines.is_empty() {
                info!("Loaded manual lyrics from {}", manual_path.display());
                sources.insert(
                    0,
                    SourceLyrics {
                        id: "manual".into(),
                        label: "Manual .lrc".into(),
                        origin: "manual".into(),
                        raw_lrc: decoded,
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
        active_source_id: previous.active_source_id.clone(),
        source_manually_selected: previous.source_manually_selected,
        has_manual_file,
        status_note,
        sources,
    };
    if !initial
        .sources
        .iter()
        .any(|source| source.id == initial.active_source_id)
    {
        initial.source_manually_selected = false;
    }
    if !initial.source_manually_selected {
        initial.active_source_id = initial
            .sources
            .first()
            .map(|source| source.id.clone())
            .unwrap_or_default();
    }

    {
        let mut current = shared_cache.lock().unwrap();
        if generation.load(Ordering::Acquire) == req.generation {
            *current = initial;
            let _ = notify_tx.send(());
        }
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
                // Human-readable YASB-style cache filename: "Artist - Title [provider].lrc"
                let cache_name = if lang_mode == "original" {
                    format!("{rstem_c} [{pid_s}].lrc")
                } else {
                    format!("{rstem_c} [{pid_s}_{lang_mode}].lrc")
                };
                let cache_file = cdir.join(cache_name);

                if force {
                    clear_miss(&cdir, &pid_s, &art, &tit);
                    let _ = fs::remove_file(&cache_file);
                }

                // 1. Check persistent local cache first
                if cache_on && !force {
                    if let Ok(cached_raw) = fs::read_to_string(&cache_file) {
                        let lines = parse_lrc(&cached_raw);
                        if validate_lyrics_lines(&lines) {
                            return Some(SourceLyrics {
                                id: pid_s.clone(),
                                label: lbl_s.clone(),
                                origin: "cache".into(),
                                raw_lrc: cached_raw,
                                lines,
                            });
                        } else {
                            let _ = fs::remove_file(&cache_file);
                        }
                    }
                    if is_recent_miss(&cdir, &pid_s, &art, &tit) {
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
                        let decoded = html_unescape(&raw_lrc);
                        let lines = parse_lrc(&decoded);
                        if validate_lyrics_lines(&lines) {
                            if cache_on {
                                let with_meta = if decoded.contains("[ti:") {
                                    decoded.clone()
                                } else {
                                    format!("[ti:{tit}]\n[ar:{art}]\n{decoded}")
                                };
                                let _ = fs::write(&cache_file, &with_meta);
                                clear_miss(&cdir, &pid_s, &art, &tit);
                            }
                            Some(SourceLyrics {
                                id: pid_s.clone(),
                                label: lbl_s.clone(),
                                origin: "online".into(),
                                raw_lrc: decoded,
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
    if !current.source_manually_selected
        || !current
            .sources
            .iter()
            .any(|item| item.id == current.active_source_id)
    {
        current.active_source_id = current.sources[0].id.clone();
        current.source_manually_selected = false;
    }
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
        HttpFetchResult::TemporaryError(_) => ProviderFetch::TemporaryFailure,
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
        HttpFetchResult::TemporaryError(_) => ProviderFetch::TemporaryFailure,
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
        HttpFetchResult::TemporaryError(_) => ProviderFetch::TemporaryFailure,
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
        HttpFetchResult::TemporaryError(_) => return ProviderFetch::TemporaryFailure,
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
        HttpFetchResult::TemporaryError(_) => ProviderFetch::TemporaryFailure,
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
        HttpFetchResult::TemporaryError(_) => return ProviderFetch::TemporaryFailure,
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
        HttpFetchResult::TemporaryError(_) => ProviderFetch::TemporaryFailure,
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
        HttpFetchResult::TemporaryError(_) => return ProviderFetch::TemporaryFailure,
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
        HttpFetchResult::TemporaryError(_) => ProviderFetch::TemporaryFailure,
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
        HttpFetchResult::TemporaryError(_) => ProviderFetch::TemporaryFailure,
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
    for (line_idx, raw_line) in decoded.lines().enumerate() {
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
        let Some((start_s, _dur_s)) = header.split_once(',') else {
            continue;
        };
        let Ok(start_ms) = start_s.trim().parse::<u64>() else {
            continue;
        };
        let body = &trimmed[end_b + 1..];
        let clean_text = strip_qrc_word_timings(body);
        if clean_text.is_empty() {
            continue;
        }
        // Skip first-line "Title - Artist" QRC metadata header
        if line_idx == 0 {
            let norm = normalize_key(&clean_text);
            if (!title_key.is_empty() && norm.contains(&title_key))
                || (!artist_key.is_empty() && norm.contains(&artist_key))
            {
                continue;
            }
        }
        let mins = start_ms / 60_000;
        let secs = (start_ms % 60_000) / 1000;
        let cs = (start_ms % 1000) / 10;
        out.push_str(&format!(
            "[{:02}:{:02}.{:02}]{}\n",
            mins, secs, cs, clean_text
        ));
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
        let Some(tag_end) = rest.find("/>").or_else(|| rest.find('>')) else {
            break;
        };
        let tag_body = &rest[..tag_end];
        rest = &rest[tag_end + 1..];

        let is_orig = tag_body.contains("LyricType=\"1\"") || tag_body.starts_with("1 ");
        if let Some(c_pos) = tag_body.find("LyricContent=\"") {
            let c_rest = &tag_body[c_pos + 14..];
            if let Some(c_end) = c_rest.find('"') {
                let content = c_rest[..c_end].to_string();
                if is_orig {
                    return Some(content);
                }
                if fallback.is_none() {
                    fallback = Some(content);
                }
            }
        }
    }
    fallback
}

fn strip_qrc_word_timings(s: &str) -> String {
    // Strip `(1234,567)` word timing tokens while preserving all original text & spaces
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            if let Some(close_rel) = s[i + 1..].find(')') {
                let inside = &s[i + 1..i + 1 + close_rel];
                if inside.contains(',')
                    && inside
                        .bytes()
                        .all(|b| b.is_ascii_digit() || b == b',' || b == b'-')
                {
                    i += close_rel + 2;
                    continue;
                }
            }
        }
        if let Some(ch) = s[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out.trim().to_string()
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

    while let Some(p_idx) = rest.find("<p ") {
        rest = &rest[p_idx + 3..];
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        let attrs = &rest[..tag_end];
        rest = &rest[tag_end + 1..];
        let Some(close_idx) = rest.find("</p>") else {
            break;
        };
        let inner = &rest[..close_idx];
        rest = &rest[close_idx + 4..];

        let Some(b_pos) = attrs.find("begin=\"") else {
            continue;
        };
        let b_rest = &attrs[b_pos + 7..];
        let Some(b_end) = b_rest.find('"') else {
            continue;
        };
        let Some(ms) = parse_ttml_clock_ms(&b_rest[..b_end]) else {
            continue;
        };

        let mut orig_parts = Vec::new();
        let mut roma_parts = Vec::new();
        let mut trans_parts = Vec::new();

        let mut scan = inner;
        let mut found_spans = false;
        while let Some(s_pos) = scan.find("<span") {
            let before = strip_xml_tags(&scan[..s_pos]);
            if !before.is_empty()
                && !orig_parts.is_empty()
                && before.chars().all(|c| c.is_whitespace())
            {
                orig_parts.push(before);
            }
            scan = &scan[s_pos + 5..];
            let Some(s_end) = scan.find('>') else {
                break;
            };
            let s_attrs = &scan[..s_end];
            scan = &scan[s_end + 1..];
            let Some(sc_end) = scan.find("</span>") else {
                break;
            };
            let s_body = html_unescape(&strip_xml_tags(&scan[..sc_end]));
            scan = &scan[sc_end + 7..];
            found_spans = true;

            if s_body.is_empty() {
                continue;
            }
            if s_attrs.contains("x-transliteration") {
                roma_parts.push(s_body);
            } else if s_attrs.contains("x-translation") {
                trans_parts.push(s_body);
            } else if s_attrs.contains("x-bg") {
                continue;
            } else {
                orig_parts.push(s_body);
            }
        }

        let orig_text = if found_spans && !orig_parts.is_empty() {
            orig_parts.join("").trim().to_string()
        } else {
            html_unescape(&strip_xml_tags(inner))
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        };
        let roma_text = roma_parts.join(" ").trim().to_string();
        let trans_text = trans_parts.join(" ").trim().to_string();

        let final_line = match language_mode {
            "romanized" if !roma_text.is_empty() => roma_text,
            "translation" if !trans_text.is_empty() => trans_text,
            "original_translation" if !trans_text.is_empty() && !orig_text.is_empty() => {
                format!("{orig_text}  ({trans_text})")
            }
            _ => orig_text,
        };

        if final_line.trim().is_empty() {
            continue;
        }
        let mins = ms / 60_000;
        let secs = (ms % 60_000) / 1000;
        let cs = (ms % 1000) / 10;
        out.push_str(&format!(
            "[{:02}:{:02}.{:02}]{}\n",
            mins,
            secs,
            cs,
            final_line.trim()
        ));
    }

    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn parse_ttml_clock_ms(s: &str) -> Option<u64> {
    let t = s.trim().trim_end_matches('s');
    let parts: Vec<&str> = t.split(':').collect();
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
    Some((secs_f.max(0.0) * 1000.0).round() as u64)
}

fn strip_xml_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Complete HTML/XML entity decoder (named + decimal `&#NNN;` + hex `&#xHHH;`).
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
                "nbsp" => Some(' '),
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

fn strip_inline_stamps(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_angle = false;
    for ch in text.chars() {
        match ch {
            '<' => in_angle = true,
            '>' => in_angle = false,
            _ if !in_angle => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn parse_lrc(raw: &str) -> Vec<LyricLineItem> {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let mut trimmed = line.trim().trim_start_matches('\u{feff}');
        if is_lrc_id_tag(trimmed) {
            continue;
        }
        let mut stamps = Vec::new();
        while trimmed.starts_with('[') {
            let Some(close_idx) = trimmed.find(']') else {
                break;
            };
            let stamp = &trimmed[1..close_idx];
            trimmed = &trimmed[close_idx + 1..];
            if let Some((min_s, sec_s)) = stamp.split_once(':') {
                if let (Ok(mins), Ok(secs)) = (min_s.parse::<u64>(), sec_s.parse::<f64>()) {
                    stamps.push(mins * 60_000 + (secs * 1000.0).round() as u64);
                }
            }
        }
        if stamps.is_empty() {
            continue;
        }
        let text = strip_inline_stamps(trimmed);
        if text.is_empty() {
            continue;
        }
        for time_ms in stamps {
            lines.push(LyricLineItem {
                time_ms,
                text: text.clone(),
            });
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    lines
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

    fn source(id: &str) -> SourceLyrics {
        SourceLyrics {
            id: id.into(),
            label: id.into(),
            origin: "cache".into(),
            raw_lrc: "[00:00.00]line".into(),
            lines: vec![LyricLineItem {
                time_ms: 0,
                text: "line".into(),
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
            source_manually_selected: true,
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
        assert!(current.source_manually_selected);
    }
}

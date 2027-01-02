use anyhow::{Context, Result};
use celestia_protocol::ipc::{UsageBucket, UsageBytes, UsageConnection};
use chrono::{Days, Months, NaiveDate};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Networking::Connectivity::NetworkInformation;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfEntry2, GetIpForwardTable2, GetIpInterfaceEntry, MIB_IF_ROW2,
    MIB_IPFORWARD_TABLE2, MIB_IPINTERFACE_ROW,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
};
use windows::Win32::UI::Shell::FOLDERID_LocalAppData;

type DailyUsage = BTreeMap<NaiveDate, UsageBytes>;

#[path = "app_usage.rs"]
mod apps;
use celestia_protocol::ipc::AppUsage;
use rusqlite::{params, Connection};
use std::time::Duration;

pub struct UsageHistory {
    path: Option<PathBuf>,
    db_path: PathBuf,
    db: Option<Connection>,
    daily: DailyUsage,
    dirty: bool,
    pub storage_error: bool,
    last_flush: Instant,
    today: NaiveDate,
    pub apps: apps::Sync,
}

fn open_history(
    db_path: &Path,
    path: &Path,
    today: NaiveDate,
    clear: bool,
) -> Result<(Connection, DailyUsage, i64)> {
    fs::create_dir_all(db_path.parent().context("Missing usage directory")?)?;
    let old = path.with_extension("db");
    let legacy_db = old != db_path && old.try_exists()?;
    let mut db = Connection::open(db_path)?;
    db.busy_timeout(Duration::from_millis(100))?;
    db.pragma_update(None, "secure_delete", true)?;
    let tx = db.transaction()?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    anyhow::ensure!(
        matches!(version, 0 | 1),
        "Unsupported Internet Usage schema"
    );
    let cutoff = (today - Months::new(3)).to_string();
    if version == 0 {
        tx.execute_batch("CREATE TABLE daily(day TEXT PRIMARY KEY, download INTEGER NOT NULL, upload INTEGER NOT NULL);
            CREATE TABLE apps(day TEXT NOT NULL, id TEXT NOT NULL, name TEXT NOT NULL,
                download INTEGER NOT NULL, upload INTEGER NOT NULL, PRIMARY KEY(day,id)) WITHOUT ROWID;
            CREATE TABLE history(start INTEGER NOT NULL);
            INSERT INTO history VALUES(unixepoch()+1);
            PRAGMA user_version=1;")?;
        if !clear && legacy_db {
            tx.execute(
                "ATTACH DATABASE ? AS previous",
                [old.to_str().context("Invalid database path")?],
            )?;
            let schema: i64 = tx.query_row("PRAGMA previous.user_version", [], |r| r.get(0))?;
            anyhow::ensure!(schema == 1, "Unsupported previous usage database");
            tx.execute_batch(
                "INSERT INTO main.daily SELECT day,download,upload FROM previous.daily;
                INSERT INTO main.apps SELECT day,id,name,download,upload FROM previous.apps;
                DELETE FROM main.history;
                INSERT INTO main.history SELECT start FROM previous.history;",
            )?;
            let count: i64 = tx.query_row("SELECT count(*) FROM main.history", [], |r| r.get(0))?;
            anyhow::ensure!(count == 1, "Invalid previous usage watermark");
        } else if !clear {
            for (day, bytes) in load_json::<DailyUsage>(Some(path))? {
                tx.execute(
                    "INSERT INTO daily VALUES(?,?,?)",
                    params![day.to_string(), bytes.download, bytes.upload],
                )?;
            }
        }
    }
    if clear {
        // Never report a successful clear with an old JSON copy still on disk.
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
        if legacy_db {
            fs::remove_file(&old)?;
        }
        // Skip the partial hour because Windows can return delayed, coarsely bucketed usage.
        tx.execute_batch(
            "DELETE FROM daily; DELETE FROM apps;
            UPDATE history SET start=(unixepoch()/3600+1)*3600;",
        )?;
    } else {
        tx.execute("DELETE FROM daily WHERE day < ?", [&cutoff])?;
        tx.execute("DELETE FROM apps WHERE day < ?", [&cutoff])?;
    }
    let since = tx.query_row("SELECT start FROM history", [], |r| r.get(0))?;
    let mut daily = DailyUsage::new();
    {
        let mut stmt = tx.prepare("SELECT day,download,upload FROM daily")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            daily.insert(
                row.get::<_, String>(0)?.parse()?,
                UsageBytes {
                    download: row.get(1)?,
                    upload: row.get(2)?,
                },
            );
        }
    }
    tx.commit()?;
    if version == 0 && legacy_db && !clear {
        db.execute_batch("DETACH DATABASE previous")?;
        if let Err(err) = fs::remove_file(&old) {
            tracing::warn!(%err,"Could not remove migrated database");
        }
    }
    if version == 0 && !legacy_db && !clear && path.exists() {
        if let Err(err) = fs::remove_file(path) {
            tracing::warn!(%err, "Migrated usage history but could not remove legacy file");
        }
    }
    Ok((db, daily, since))
}

impl UsageHistory {
    pub fn new() -> Self {
        let path = crate::launcher::known_folder(&FOLDERID_LocalAppData).map(|p| {
            p.join(celestia_protocol::APP_NAME)
                .join("internet-usage.json")
        });
        let db_path = celestia_protocol::config_dir()
            .join("Internet Usage DB")
            .join("internet-usage.db");
        Self::load_at(path, db_path, chrono::Local::now().date_naive())
    }

    #[cfg(test)]
    pub(crate) fn load(path: Option<PathBuf>, today: NaiveDate) -> Self {
        let db_path = path
            .as_ref()
            .map(|p| p.with_extension("db"))
            .unwrap_or_default();
        Self::load_at(path, db_path, today)
    }
    fn load_at(path: Option<PathBuf>, db_path: PathBuf, today: NaiveDate) -> Self {
        let loaded = path
            .as_deref()
            .context("No local storage")
            .and_then(|p| open_history(&db_path, p, today, false));
        let (db, daily, since) = match loaded {
            Ok((db, daily, since)) => (Some(db), daily, since),
            Err(err) => {
                tracing::warn!(%err, "Could not read Internet Usage history");
                (None, DailyUsage::new(), 0)
            }
        };
        Self {
            path,
            db_path,
            storage_error: db.is_none(),
            db,
            daily,
            dirty: false,
            last_flush: Instant::now(),
            today,
            apps: apps::Sync::new(since),
        }
    }

    pub fn session_path(&self) -> Option<PathBuf> {
        self.path.as_ref().map(|p| p.with_extension("session.json"))
    }

    pub fn advance(&mut self, today: NaiveDate) {
        if self.today != today {
            self.flush();
            self.today = today;
            self.daily.retain(|day, _| *day >= today - Months::new(3));
            self.dirty = true;
            self.apps.changed = true;
            self.flush();
        } else if self.dirty && self.last_flush.elapsed().as_secs() >= 60 {
            self.flush();
        }
    }

    pub fn record(&mut self, today: NaiveDate, bytes: UsageBytes) {
        // shortcut: a delta crossing midnight goes to its end date, split when timestamped counters exist.
        self.advance(today);
        let new_day = !self.daily.contains_key(&today);
        add_bytes(self.daily.entry(today).or_default(), bytes);
        self.dirty |= new_day || bytes != UsageBytes::default();
    }

    fn persist(&mut self) -> Result<()> {
        let db = self.db.as_mut().context("Usage database unavailable")?;
        let tx = db.transaction()?;
        let cutoff = (self.today - Months::new(3)).to_string();
        tx.execute("DELETE FROM daily WHERE day < ?", [&cutoff])?;
        tx.execute("DELETE FROM apps WHERE day < ?", [&cutoff])?;
        {
            let mut upsert = tx.prepare("INSERT INTO daily VALUES(?,?,?) ON CONFLICT(day) DO UPDATE SET
                download=excluded.download, upload=excluded.upload WHERE download!=excluded.download OR upload!=excluded.upload")?;
            for (day, bytes) in &self.daily {
                if *day == self.today || self.storage_error {
                    upsert.execute(params![day.to_string(), bytes.download, bytes.upload])?;
                }
            }
        }
        self.apps.persist(&tx, self.today)?;
        tx.commit()?;
        self.apps.committed();
        Ok(())
    }

    pub fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        self.last_flush = Instant::now();
        if self.db.is_none() {
            return;
        }
        if let Err(err) = self.persist() {
            self.storage_error = true;
            tracing::warn!(%err,"Could not save Internet Usage history");
        } else {
            self.dirty = false;
            self.storage_error = false;
        }
    }

    pub fn clear(&mut self) -> Result<()> {
        let path = self
            .path
            .as_deref()
            .context("Internet Usage storage is unavailable")?;
        let cutoff = chrono::Local::now().timestamp() + 1;
        let (db, daily, since) = open_history(&self.db_path, path, self.today, true)?;
        self.db = Some(db);
        self.daily = daily;
        // Drop the old receiver so even a late Windows result cannot undo a clear.
        self.apps.cleared(since, cutoff);
        self.dirty = false;
        self.storage_error = false;
        self.last_flush = Instant::now();
        Ok(())
    }

    pub fn finish_apps(&mut self, restart: bool) {
        self.dirty |= self.apps.drain(self.today, Some(restart));
    }

    pub fn sync_apps(&mut self, gaming: bool) {
        self.dirty |= self.apps.drain(self.today, None);
        if let Some(db) = self.db.as_mut() {
            if let Err(err) = self.apps.update(db, self.today, gaming) {
                self.apps.status = "storage_error";
                tracing::warn!(%err,"Could not store app usage");
            }
        } else {
            self.apps.status = "storage_error";
        }
    }

    pub fn app_rows(&mut self, days: u16) -> Vec<AppUsage> {
        let Some(db) = &self.db else {
            return Vec::new();
        };
        let start = match days {
            7 | 30 => self.today - Days::new(u64::from(days) - 1),
            90 => self.today - Months::new(3),
            _ => return Vec::new(),
        };
        match self.apps.read(db, start, self.today) {
            Ok(rows) => rows,
            Err(err) => {
                tracing::warn!(%err,"Could not load app usage");
                self.apps.status = "storage_error";
                Vec::new()
            }
        }
    }

    pub fn buckets(&self, days: u16) -> Vec<UsageBucket> {
        let tomorrow = self.today + Days::new(1);
        let boundaries: Vec<_> = match days {
            7 | 30 => (0..=days)
                .rev()
                .map(|i| tomorrow - Days::new(i.into()))
                .collect(),
            90 => (1..=3)
                .rev()
                .map(|m| self.today - Months::new(m))
                .chain(std::iter::once(tomorrow))
                .collect(),
            _ => return Vec::new(),
        };
        boundaries
            .windows(2)
            .map(|interval| {
                let [start, end] = [interval[0], interval[1]];
                let bytes = self
                    .daily
                    .range(start..end)
                    .map(|(_, bytes)| *bytes)
                    .reduce(|mut a, b| {
                        add_bytes(&mut a, b);
                        a
                    });
                UsageBucket {
                    start: start.to_string(),
                    end: (end - Days::new(1)).to_string(),
                    bytes,
                }
            })
            .collect()
    }
}

pub fn add_bytes(total: &mut UsageBytes, delta: UsageBytes) {
    total.download = total.download.saturating_add(delta.download);
    total.upload = total.upload.saturating_add(delta.upload);
}

pub fn load_json<T: serde::de::DeserializeOwned + Default>(path: Option<&Path>) -> Result<T> {
    match fs::read(path.context("LocalAppData is unavailable")?) {
        Ok(raw) => Ok(serde_json::from_slice(&raw)?),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(err) => Err(err.into()),
    }
}

pub fn save(path: &Path, data: &impl serde::Serialize) -> Result<()> {
    fs::create_dir_all(path.parent().context("Missing Internet Usage directory")?)?;
    let tmp = path.with_extension("json.tmp");
    let mut file = File::create(&tmp)?;
    serde_json::to_writer(&mut file, data)?;
    file.sync_all()?;
    drop(file);
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    unsafe {
        MoveFileExW(
            PCWSTR(wide(&tmp).as_ptr()),
            PCWSTR(wide(path).as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )?
    };
    Ok(())
}

#[cfg(test)]
pub(crate) struct TestHistoryPath(pub PathBuf);

#[cfg(test)]
impl TestHistoryPath {
    pub fn new(name: &str) -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        Self(std::env::temp_dir().join(format!(
            "cx1-usage-{name}-{}-{nonce}.json",
            std::process::id()
        )))
    }
}

#[cfg(test)]
impl Drop for TestHistoryPath {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_file(self.0.with_extension("db"));
        let _ = fs::remove_file(self.0.with_extension("json.tmp"));
        let _ = fs::remove_file(self.0.with_extension("session.json"));
        let _ = fs::remove_file(self.0.with_extension("session.json.tmp"));
    }
}

pub fn default_connection() -> UsageConnection {
    let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
    let mut best = BTreeMap::<u16, (u32, MIB_IF_ROW2)>::new();
    let profile = NetworkInformation::GetInternetConnectionProfile().ok();
    let profile_id = profile
        .as_ref()
        .and_then(|p| p.NetworkAdapter().ok())
        .and_then(|a| a.NetworkAdapterId().ok());
    unsafe {
        if GetIpForwardTable2(AF_UNSPEC, &mut table).is_err() || table.is_null() {
            return UsageConnection {
                kind: "unknown".into(),
                ..Default::default()
            };
        }
        let rows =
            std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        for route in rows
            .iter()
            .filter(|r| r.DestinationPrefix.PrefixLength == 0 && !r.Loopback.as_bool())
        {
            let mut adapter = MIB_IF_ROW2 {
                InterfaceLuid: route.InterfaceLuid,
                ..Default::default()
            };
            if GetIfEntry2(&mut adapter).is_err() || adapter.OperStatus != IfOperStatusUp {
                continue;
            }
            let mut ip = MIB_IPINTERFACE_ROW {
                Family: route.DestinationPrefix.Prefix.si_family,
                InterfaceLuid: route.InterfaceLuid,
                ..Default::default()
            };
            if GetIpInterfaceEntry(&mut ip).is_err()
                || !ip.Connected.as_bool()
                || ip.DisableDefaultRoutes.as_bool()
            {
                continue;
            }
            let cost = route.Metric.saturating_add(ip.Metric);
            if best.get(&ip.Family.0).is_none_or(|(current, old)| {
                (
                    cost,
                    profile_id != Some(adapter.InterfaceGuid),
                    adapter.InterfaceIndex,
                ) < (
                    *current,
                    profile_id != Some(old.InterfaceGuid),
                    old.InterfaceIndex,
                )
            }) {
                best.insert(ip.Family.0, (cost, adapter));
            }
        }
        FreeMibTable(table.cast());
    }
    // IPv4 and IPv6 can pick different adapters. Use the Windows internet profile to choose between them.
    let Some((_, adapter)) = best
        .into_values()
        .min_by_key(|(cost, adapter)| (profile_id != Some(adapter.InterfaceGuid), *cost))
    else {
        return UsageConnection {
            kind: "offline".into(),
            ..Default::default()
        };
    };
    let wide = |value: &[u16]| {
        String::from_utf16_lossy(
            &value[..value.iter().position(|c| *c == 0).unwrap_or(value.len())],
        )
    };
    let kind = match adapter.Type {
        71 => "wifi",
        6 => "ethernet",
        _ => "other",
    };
    let profile = profile
        .filter(|_| profile_id == Some(adapter.InterfaceGuid))
        .or_else(|| {
            NetworkInformation::GetConnectionProfiles()
                .ok()?
                .into_iter()
                .find(|p| {
                    p.NetworkAdapter().and_then(|a| a.NetworkAdapterId()).ok()
                        == Some(adapter.InterfaceGuid)
                })
        });
    let name = profile
        .and_then(|p| {
            p.WlanConnectionProfileDetails()
                .and_then(|w| w.GetConnectedSsid())
                .or_else(|_| p.ProfileName())
                .ok()
        })
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| wide(&adapter.Alias));
    UsageConnection {
        kind: kind.into(),
        name,
        adapter: wide(&adapter.Description),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn relocate_sqlite_once_preserves_apps_cutoff_and_session() {
        let old = TestHistoryPath::new("old");
        let dest = TestHistoryPath::new("new");
        let day = date("2026-12-31");
        let bytes = UsageBytes {
            download: 12,
            upload: 3,
        };
        let mut h = UsageHistory::load(Some(old.0.clone()), day);
        h.record(day, bytes);
        h.flush();
        h.db.as_ref().unwrap().execute_batch("INSERT INTO apps VALUES('2026-12-31','player.exe','Player',7,2);UPDATE history SET start=12345;").unwrap();
        let session = h.session_path();
        drop(h);
        save(&old.0, &BTreeMap::from([(day, UsageBytes::default())])).unwrap();
        let load = || UsageHistory::load_at(Some(old.0.clone()), dest.0.with_extension("db"), day);
        let mut moved = load();
        assert_eq!(moved.session_path(), session);
        assert_eq!(moved.buckets(7)[6].bytes, Some(bytes));
        assert_eq!(moved.app_rows(7)[0].download, 7);
        assert_eq!(
            moved
                .db
                .as_ref()
                .unwrap()
                .query_row("SELECT start FROM history", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            12345
        );
        assert!(!old.0.with_extension("db").exists());
        moved.clear().unwrap();
        fs::write(old.0.with_extension("db"), b"not a db").unwrap();
        save(&old.0, &BTreeMap::from([(day, bytes)])).unwrap();
        let again = load();
        assert!(!again.storage_error);
        assert!(again.daily.is_empty());
    }
    #[test]
    fn damaged_legacy_database_does_not_fall_back_to_json() {
        let old = TestHistoryPath::new("damaged");
        let dest = TestHistoryPath::new("unused");
        fs::write(old.0.with_extension("db"), b"damaged").unwrap();
        let h = UsageHistory::load_at(
            Some(old.0.clone()),
            dest.0.with_extension("db"),
            date("2026-12-31"),
        );
        assert!(h.storage_error);
        assert_eq!(fs::read(old.0.with_extension("db")).unwrap(), b"damaged");
    }
    #[test]
    fn ranges_include_today_and_agree_on_totals() {
        let today = date("2026-12-30");
        let mut usage = UsageHistory::load(None, today);
        let bytes = UsageBytes {
            download: 101,
            upload: 27,
        };
        usage.daily.insert(date("2026-12-01"), bytes);
        usage
            .daily
            .insert(date("2026-12-24"), UsageBytes::default());
        usage.daily.insert(today, bytes);
        let week = usage.buckets(7);
        assert_eq!(week.len(), 7);
        assert_eq!(week[0].start, "2026-12-24");
        assert_eq!(week[0].bytes, Some(UsageBytes::default()));
        assert_eq!(week[1].bytes, None);
        assert_eq!(week[6].bytes, Some(bytes));
        let month = usage.buckets(30);
        assert_eq!(month.len(), 30);
        assert_eq!(month[0].start, "2026-12-01");
        assert_eq!(month[29].end, "2026-12-30");
        let quarter = usage.buckets(90);
        assert_eq!(
            quarter
                .iter()
                .map(|b| (b.start.as_str(), b.end.as_str()))
                .collect::<Vec<_>>(),
            [
                ("2026-09-30", "2026-10-29"),
                ("2026-10-30", "2026-11-29"),
                ("2026-11-30", "2026-12-30")
            ]
        );
        let total = |buckets: Vec<UsageBucket>| {
            buckets.into_iter().filter_map(|b| b.bytes).fold(
                UsageBytes::default(),
                |mut total, bytes| {
                    add_bytes(&mut total, bytes);
                    total
                },
            )
        };
        assert_eq!(
            total(month),
            UsageBytes {
                download: 202,
                upload: 54
            }
        );
        assert_eq!(
            total(quarter),
            UsageBytes {
                download: 202,
                upload: 54
            }
        );
    }

    #[test]
    fn retention_prunes_and_persists_only_expired_days() {
        let file = TestHistoryPath::new("retention");
        let path = file.0.clone();
        let bytes = UsageBytes {
            download: 1,
            upload: 2,
        };
        save(
            &path,
            &BTreeMap::from([(date("2026-09-29"), bytes), (date("2026-09-30"), bytes)]),
        )
        .unwrap();
        let usage = UsageHistory::load(Some(path.clone()), date("2026-12-30"));
        assert_eq!(usage.daily, BTreeMap::from([(date("2026-09-30"), bytes)]));
        assert!(!path.exists());
        let reopened = UsageHistory::load(Some(path), date("2026-12-30"));
        assert_eq!(reopened.daily, usage.daily);
        let leap = TestHistoryPath::new("leap");
        let mut usage = UsageHistory::load(Some(leap.0.clone()), date("2024-02-28"));
        usage.record(date("2024-02-28"), bytes);
        usage.record(date("2024-02-29"), bytes);
        usage.advance(date("2024-05-31"));
        let reopened = UsageHistory::load(Some(leap.0.clone()), date("2024-05-31"));
        assert_eq!(
            reopened.daily,
            BTreeMap::from([(date("2024-02-29"), bytes)])
        );
    }

    #[test]
    fn load_failure_preserves_file_and_failed_clear_preserves_pending_usage() {
        let file = TestHistoryPath::new("clear-error");
        let path = file.0.clone();
        let today = date("2026-12-30");
        fs::write(&path, b"damaged data").unwrap();
        let mut usage = UsageHistory::load(Some(path.clone()), today);
        let bytes = UsageBytes {
            download: 5,
            upload: 3,
        };
        usage.record(today, bytes);
        usage.flush();
        assert!(usage.storage_error);
        assert_eq!(fs::read(&path).unwrap(), b"damaged data");
        let lock = Connection::open(path.with_extension("db")).unwrap();
        lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert!(usage.clear().is_err());
        assert_eq!(usage.buckets(7)[6].bytes, Some(bytes));
        lock.execute_batch("ROLLBACK").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"damaged data");
        usage.clear().unwrap();
        let reopened = UsageHistory::load(Some(path), today);
        assert!(!reopened.storage_error);
        assert!(reopened.daily.is_empty());
    }
}

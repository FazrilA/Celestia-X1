use super::{add_bytes, AppUsage, UsageBytes};
use crate::traffic_etw::{Feed, Samples};
use anyhow::Result;
use chrono::{Days, Local, NaiveDate, TimeZone};
use rusqlite::{params, Connection};
use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Foundation::{AsyncStatus, DateTime};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Win32::NetworkManagement::IpHelper::{
    ConvertInterfaceGuidToLuid, GetIfEntry2, MIB_IF_ROW2,
};
use windows::Win32::System::Services::*;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

type Rows = BTreeMap<(NaiveDate, String), (String, UsageBytes)>;
type Reply = Result<Rows, &'static str>;

pub struct Sync {
    since: i64,
    cutoff: i64,
    deltas: Rows,
    feed: Option<Feed>,
    local_connected: bool,
    next: Instant,
    pending: Option<Receiver<Reply>>,
    pub status: &'static str,
    pub changed: bool,
}

impl Sync {
    pub fn new(since: i64) -> Self {
        Self {
            since,
            cutoff: 0,
            deltas: Rows::new(),
            feed: None,
            local_connected: false,
            next: Instant::now(),
            pending: None,
            status: "waiting",
            changed: true,
        }
    }

    pub fn cleared(&mut self, since: i64, cutoff: i64) {
        let feed = self.feed.take();
        let connected = self.local_connected;
        let status = self.status;
        *self = Self::new(since);
        self.cutoff = cutoff;
        if feed.is_some() {
            self.feed = feed;
            self.local_connected = connected;
            self.status = status;
        }
    }

    fn receive(&mut self, samples: Samples, today: NaiveDate) {
        self.pending = None;
        self.local_connected = true;
        self.status = "etw";
        for (id, name, s, bytes) in samples {
            if s < self.cutoff {
                continue;
            }
            let Some(time) = Local.timestamp_opt(s, 0).single() else {
                continue;
            };
            let day = time.date_naive();
            if day > today || day < today - chrono::Months::new(3) {
                continue;
            }
            add(&mut self.deltas, day, &id, &name, bytes);
            self.changed = true;
        }
    }

    pub fn start_local(&mut self) {
        self.feed = Some(Feed::start());
        self.next = Instant::now() + Duration::from_secs(6);
    }

    pub fn drain(&mut self, today: NaiveDate, finish: Option<bool>) -> bool {
        let Some(feed) = self.feed.take() else {
            return false;
        };
        if let Some(restart) = finish {
            feed.finish(restart);
        }
        let deadline = Instant::now() + Duration::from_millis(650);
        loop {
            let event = if finish.is_some() && self.status == "etw" {
                feed.rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .ok()
            } else {
                feed.rx.try_recv().ok()
            };
            match event {
                Some(Some(samples)) => self.receive(samples, today),
                Some(None) => self.status = "etw_failed",
                None => break,
            }
        }
        if finish.is_none() {
            self.feed = Some(feed);
        }
        !self.deltas.is_empty()
    }

    pub fn persist(&self, db: &Connection, today: NaiveDate) -> Result<()> {
        if self.deltas.is_empty() {
            return Ok(());
        }
        let mut stmt=db.prepare("INSERT INTO apps VALUES(?,?,?,?,?) ON CONFLICT(day,id) DO UPDATE SET
            name=excluded.name,download=apps.download+excluded.download,upload=apps.upload+excluded.upload")?;
        for ((day, id), (name, bytes)) in &self.deltas {
            if *day >= today - chrono::Months::new(3) {
                stmt.execute(params![
                    day.to_string(),
                    id,
                    name,
                    bytes.download,
                    bytes.upload
                ])?;
            }
        }
        // A Windows snapshot must never replace or repeat a day covered by ETW.
        if let Some(((day, _), _)) = self.deltas.last_key_value() {
            let next = (*day + Days::new(1)).and_time(chrono::NaiveTime::MIN);
            let end = Local
                .from_local_datetime(&next)
                .earliest()
                .map(|t| t.timestamp())
                .unwrap_or_else(|| next.and_utc().timestamp() + 86400);
            db.execute("UPDATE history SET start=max(start,?)", [end])?;
        }
        Ok(())
    }
    pub fn committed(&mut self) {
        self.deltas.clear();
    }

    pub fn update(&mut self, db: &mut Connection, today: NaiveDate, gaming: bool) -> Result<()> {
        if let Some(feed) = &self.feed {
            if self.status == "waiting" && Instant::now() >= self.next {
                self.status = "etw_failed";
            }
            feed.gaming
                .store(gaming, std::sync::atomic::Ordering::Relaxed);
            // Allow Windows attribution if the installed helper never started. Once ETW has
            // connected, a cumulative Windows snapshot could overwrite its pending bytes.
            if !self.local_connected
                && (self.pending.is_some() || matches!(self.status, "etw_failed" | "ready"))
            {
                self.update_windows(db, today, gaming)?;
            }
            return Ok(());
        }
        self.update_windows(db, today, gaming)?;
        if matches!(
            self.status,
            "dps_stopped" | "timeout" | "denied" | "unavailable"
        ) {
            self.feed = Some(Feed::start());
        }
        Ok(())
    }

    fn update_windows(
        &mut self,
        db: &mut Connection,
        today: NaiveDate,
        gaming: bool,
    ) -> Result<()> {
        if let Some(rx) = &self.pending {
            let reply = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return Ok(()),
                Err(TryRecvError::Disconnected) => Err("unavailable"),
            };
            self.pending = None;
            match reply {
                Ok(rows) => {
                    self.status = if rows.is_empty() {
                        "unavailable"
                    } else {
                        "ready"
                    };
                    self.changed |= store(db, rows, today)?;
                }
                Err(reason) => self.status = reason,
            }
        }
        if gaming || Instant::now() < self.next {
            return Ok(());
        }
        let now = Local::now().timestamp();
        self.next = Instant::now() + Duration::from_secs(60);
        // Avoid repeatedly activating SRUM on machines where DPS is stopped.
        if matches!(dps_running(), Ok(false)) {
            self.status = "dps_stopped";
            return Ok(());
        }
        if now <= self.since {
            // Resume an ETW day without letting a Windows snapshot overlap it.
            self.status = if self.since > now + 1 {
                "unavailable"
            } else {
                "waiting"
            };
            return Ok(());
        }
        self.next = Instant::now() + Duration::from_secs(900);
        let since = self.since;
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("app-usage".into())
            .spawn(move || {
                let _ = tx.send(query(today, since, now));
            })?;
        self.pending = Some(rx);
        Ok(())
    }
}

fn dps_running() -> windows::core::Result<bool> {
    unsafe {
        let manager = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT)?;
        let service = OpenServiceW(manager, w!("DPS"), SERVICE_QUERY_STATUS);
        let _ = CloseServiceHandle(manager);
        let service = service?;
        let mut status = SERVICE_STATUS::default();
        let result = QueryServiceStatus(service, &mut status);
        let _ = CloseServiceHandle(service);
        result?;
        Ok(status.dwCurrentState == SERVICE_RUNNING)
    }
}

fn add(rows: &mut Rows, day: NaiveDate, id: &str, name: &str, bytes: UsageBytes) {
    let id = id.trim();
    if id.is_empty()
        || id.chars().all(|c| c.is_ascii_digit())
        || id.contains("://")
        || bytes == UsageBytes::default()
    {
        return;
    }
    let key = if id.contains('!') && !id.contains('\\') {
        id.to_owned()
    } else {
        id.to_lowercase()
    };
    let (_, total) = rows.entry((day, key)).or_insert_with(|| {
        let fallback = id.rsplit(['\\', '!']).next().unwrap_or(id);
        (
            if name.trim().is_empty() {
                fallback
            } else {
                name
            }
            .to_owned(),
            UsageBytes::default(),
        )
    });
    add_bytes(total, bytes);
}

fn icon(id: &str) -> String {
    if id.as_bytes().get(1..3) == Some(b":\\")
        && id.ends_with(".exe")
        && id.as_bytes()[0].is_ascii_alphabetic()
    {
        id.to_owned()
    } else if id.contains('!') && !id.contains(['\\', '/', ':']) {
        format!("shell:AppsFolder\\{id}")
    } else {
        String::new()
    }
}

fn query(today: NaiveDate, since: i64, now: i64) -> Reply {
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).map_err(|_| "unavailable")?;
    }
    let result = query_profiles(today, since, now);
    unsafe { RoUninitialize() };
    result.map_err(|e| match e.code().0 as u32 {
        0x80070005 => "denied",
        0x800705B4 => "timeout",
        _ => "unavailable",
    })
}

fn query_profiles(today: NaiveDate, since: i64, now: i64) -> windows::core::Result<Rows> {
    let time = |s| DateTime {
        UniversalTime: (s + 11_644_473_600i64) * 10_000_000,
    };
    let mut rows = Rows::new();
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut physical = false;
    for profile in NetworkInformation::GetConnectionProfiles()? {
        let Ok(guid) = profile.NetworkAdapter().and_then(|a| a.NetworkAdapterId()) else {
            continue;
        };
        let mut row = MIB_IF_ROW2::default();
        unsafe {
            if ConvertInterfaceGuidToLuid(&guid, &mut row.InterfaceLuid).is_err()
                || GetIfEntry2(&mut row).is_err()
            {
                continue;
            }
        }
        if !crate::perf_monitor::physical_adapter(&row) {
            continue;
        }
        physical = true;
        // Re-read yesterday for Windows' delayed counters, including closed apps.
        for day in [today, today - Days::new(1)] {
            let midnight = |d: NaiveDate| {
                Local
                    .from_local_datetime(&d.and_time(chrono::NaiveTime::MIN))
                    .earliest()
                    .map(|t| t.timestamp())
            };
            let (Some(start), Some(end)) = (midnight(day), midnight(day + Days::new(1))) else {
                continue;
            };
            let (start, end) = (start.max(since), end.min(now));
            if start >= end {
                continue;
            }
            let op = profile.GetAttributedNetworkUsageAsync(
                time(start),
                time(end),
                Default::default(),
            )?;
            while op.Status()? == AsyncStatus::Started {
                if Instant::now() >= deadline {
                    let _ = op.Cancel();
                    return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
                        0x800705B4u32 as i32,
                    )));
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            for item in op.GetResults()? {
                add(
                    &mut rows,
                    day,
                    &item.AttributionId()?.to_string(),
                    &item.AttributionName().unwrap_or_default().to_string(),
                    UsageBytes {
                        download: item.BytesReceived()?,
                        upload: item.BytesSent()?,
                    },
                );
            }
        }
    }
    if !physical {
        return Err(windows::core::Error::from_hresult(windows::core::HRESULT(
            0x800704CFu32 as i32,
        )));
    }
    Ok(rows)
}

pub(super) fn store(db: &mut Connection, rows: Rows, today: NaiveDate) -> Result<bool> {
    let tx = db.transaction()?;
    let mut changed = false;
    {
        // Windows returns cumulative snapshots. A repeated refresh is never an increment.
        let mut stmt = tx.prepare(
            "INSERT INTO apps VALUES(?,?,?,?,?) ON CONFLICT(day,id) DO UPDATE SET
            name=excluded.name,download=excluded.download,upload=excluded.upload
            WHERE download!=excluded.download OR upload!=excluded.upload OR name!=excluded.name",
        )?;
        for ((day, id), (name, bytes)) in rows {
            if day >= today - chrono::Months::new(3) && day <= today {
                changed |= stmt.execute(params![
                    day.to_string(),
                    id,
                    name,
                    bytes.download,
                    bytes.upload
                ])? != 0;
            }
        }
    }
    tx.commit()?;
    Ok(changed)
}

impl Sync {
    pub fn read(
        &self,
        db: &Connection,
        start: NaiveDate,
        today: NaiveDate,
    ) -> Result<Vec<AppUsage>> {
        let mut stmt=db.prepare("SELECT id,name,SUM(download),SUM(upload),MAX(day) FROM apps WHERE day BETWEEN ? AND ? GROUP BY id")?;
        let mut rows = stmt.query(params![start.to_string(), today.to_string()])?;
        let mut merged = BTreeMap::new();
        while let Some(row) = rows.next()? {
            merged.insert(
                row.get::<_, String>(0)?,
                (
                    row.get::<_, String>(1)?,
                    UsageBytes {
                        download: row.get(2)?,
                        upload: row.get(3)?,
                    },
                ),
            );
        }
        for ((day, id), (name, bytes)) in &self.deltas {
            if *day >= start && *day <= today {
                let entry = merged
                    .entry(id.clone())
                    .or_insert_with(|| (name.clone(), UsageBytes::default()));
                add_bytes(&mut entry.1, *bytes);
            }
        }
        let mut result: Vec<_> = merged
            .into_iter()
            .map(|(id, (name, b))| AppUsage {
                icon: icon(&id),
                name,
                download: b.download,
                upload: b.upload,
            })
            .collect();
        result.sort_by_key(|r| std::cmp::Reverse(r.download.saturating_add(r.upload)));
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{save, TestHistoryPath, UsageHistory};
    use super::*;

    #[test]
    fn transport_deltas_survive_retry_rollover_and_clear_without_replay() {
        let file = TestHistoryPath::new("etw");
        let day = Local::now().date_naive();
        let yesterday = day - Days::new(1);
        let noon = |date: NaiveDate| {
            date.and_hms_opt(12, 0, 0)
                .unwrap()
                .and_local_timezone(Local)
                .unwrap()
                .timestamp()
        };
        let load = || UsageHistory::load(Some(file.0.clone()), day);
        let mut h = load();
        let delta = UsageBytes {
            download: 150,
            upload: 17,
        };
        let sample = |s| (r"C:\Player.exe".to_owned(), "Player".to_owned(), s, delta);
        h.apps.receive(
            vec![
                sample(noon(yesterday)),
                sample(noon(day)),
                sample(noon(day) + 1),
            ],
            day,
        );
        h.record(day, UsageBytes::default());
        assert_eq!(h.app_rows(7)[0].download, 450);
        assert_eq!(h.app_rows(7)[0].download, 450);
        assert_eq!(h.buckets(7)[6].bytes, Some(UsageBytes::default()));
        let lock = Connection::open(file.0.with_extension("db")).unwrap();
        lock.execute_batch("BEGIN IMMEDIATE").unwrap();
        h.flush();
        assert!(h.storage_error);
        lock.execute_batch("ROLLBACK").unwrap();
        h.flush();
        h.flush();
        let mut h = load();
        assert_eq!(h.app_rows(7)[0].upload, 51);
        assert!(h.apps.since > noon(day));
        h.apps.receive(vec![sample(noon(day))], day);
        h.record(day, delta);
        h.flush();
        assert_eq!(load().app_rows(7)[0].upload, 68);
        h.apps.receive(vec![sample(noon(day))], day);
        h.clear().unwrap();
        let cutoff = h.apps.cutoff;
        let next = Local.timestamp_opt(cutoff, 0).unwrap().date_naive();
        h.advance(next);
        h.apps.receive(vec![sample(cutoff - 1)], next);
        assert!(h.app_rows(7).is_empty());
        h.apps.receive(vec![sample(cutoff)], next);
        h.record(next, UsageBytes::default());
        h.flush();
        let mut again = UsageHistory::load(Some(file.0.clone()), next);
        assert_eq!(again.app_rows(7)[0].download, 150);
        again.advance(next + chrono::Months::new(3) + Days::new(4));
        assert!(again.app_rows(90).is_empty());
    }
    #[test]
    fn daily_windows_snapshots_merge_processes_without_adding_to_totals() {
        let file = TestHistoryPath::new("apps");
        let day = NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let load = || UsageHistory::load(Some(file.0.clone()), day);
        let bytes = UsageBytes {
            download: 4_294_967_299,
            upload: 4,
        };
        let legacy = BTreeMap::from([(day, bytes)]);
        save(&file.0, &legacy).unwrap();
        let mut h = load();
        assert!(h.app_rows(90).is_empty());
        let mut rows = Rows::new();
        add(&mut rows, day, r"C:\Apps\Browser.exe", "Browser", bytes);
        add(&mut rows, day, r"c:\apps\browser.exe", "Browser", bytes);
        add(&mut rows, day, "Music_123!App", "Music", bytes);
        add(&mut rows, day, "1234", "PID", bytes);
        add(
            &mut rows,
            day - Days::new(7),
            "Music_123!App",
            "Music",
            bytes,
        );
        add(
            &mut rows,
            day - Days::new(30),
            "Music_123!App",
            "Music",
            bytes,
        );
        let db = h.db.as_mut().unwrap();
        assert!(store(db, rows.clone(), day).unwrap());
        assert!(!store(db, rows.clone(), day).unwrap());
        let week = h.app_rows(7);
        assert_eq!(week.len(), 2);
        assert_eq!(week[0].name, "Browser");
        assert_eq!(week[0].download, 2 * bytes.download);
        assert_eq!(week[0].upload, 8);
        assert_eq!(week[1].icon, r"shell:AppsFolder\Music_123!App");
        assert_eq!(h.app_rows(30)[1].upload, 8);
        assert_eq!(h.app_rows(90)[0].upload, 12);
        assert_eq!(h.daily, legacy);
        save(&file.0, &legacy).unwrap();
        let mut again = load();
        assert_eq!(again.daily, legacy);
        assert_eq!(again.app_rows(7), week);
        let (tx, rx) = mpsc::channel();
        again.apps.pending = Some(rx);
        again.record(day, bytes);
        again.clear().unwrap();
        assert!(tx.send(Ok(rows)).is_err());
        again.flush();
        let cutoff = again.apps.since;
        assert!(cutoff > Local::now().timestamp());
        save(&file.0, &legacy).unwrap();
        let mut empty = load();
        assert_eq!(empty.apps.since, cutoff);
        assert!(empty.app_rows(90).is_empty());
        assert!(empty.daily.is_empty());
    }

    #[test]
    fn expired_apps_pruned_even_when_settings_hidden() {
        let file = TestHistoryPath::new("prune-apps");
        let day = NaiveDate::from_ymd_opt(2026, 9, 30).unwrap();
        let mut h = UsageHistory::load(Some(file.0.clone()), day);
        let bytes = UsageBytes {
            download: 23,
            upload: 4,
        };
        let mut rows = Rows::new();
        for d in [day, day - Days::new(1)] {
            add(&mut rows, d, "Package!App", "Player", bytes);
        }
        let (tx, rx) = mpsc::channel();
        h.apps.pending = Some(rx);
        tx.send(Ok(rows)).unwrap();
        h.sync_apps(true);
        assert_eq!(h.app_rows(7)[0].upload, 8);
        h.advance(NaiveDate::from_ymd_opt(2026, 12, 30).unwrap());
        assert_eq!(h.app_rows(90)[0].upload, 4);
        let count: i32 =
            h.db.unwrap()
                .query_row("SELECT count(*) FROM apps", [], |r| r.get(0))
                .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    #[ignore = "requires local Windows Diagnostic Policy Service to be stopped"]
    fn stopped_dps_skips_windows_requests_and_keeps_total() {
        assert!(!dps_running().unwrap());
        let file = TestHistoryPath::new("stopped-dps");
        let day = Local::now().date_naive();
        let mut h = UsageHistory::load(Some(file.0.clone()), day);
        h.apps.since = 0;
        h.apps.start_local();
        h.apps.next = Instant::now();
        h.sync_apps(false);
        assert!(h.apps.pending.is_none());
        assert_eq!(h.apps.status, "dps_stopped");
        let bytes = UsageBytes {
            download: 42,
            upload: 11,
        };
        h.record(day, bytes);
        h.flush();
        assert_eq!(
            UsageHistory::load(Some(file.0.clone()), day).buckets(7)[6].bytes,
            Some(bytes)
        );
    }

    #[test]
    #[ignore = "reads local Windows counters without printing app identities"]
    fn probe_windows_attribution() {
        let now = Local::now();
        let data = query(now.date_naive(), now.timestamp() - 86_400, now.timestamp())
            .expect("Windows attribution");
        let exe = data.keys().filter(|(_, id)| id.ends_with(".exe")).count();
        let packaged = data.keys().filter(|(_, id)| id.contains('!')).count();
        eprintln!(
            "{} rows, {exe} executables, {packaged} packaged",
            data.len()
        );
        assert!(!data.is_empty());
    }
}

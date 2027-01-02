//! Shared Windows counters for live performance, traffic and daily usage.

use crate::internet_usage::{add_bytes, load_json, save, UsageHistory};
use anyhow::Context;
use celestia_protocol::ipc::{PerfMetrics, TrafficInfo, UsageBytes};
use std::collections::{HashMap, VecDeque};
use std::time::Instant;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;

const HISTORY_LEN: usize = 24;
type AdapterOctets = HashMap<u64, (bool, UsageBytes)>;

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct TrafficSession {
    bytes: UsageBytes,
    peak_down_kbps: f32,
    peak_up_kbps: f32,
}

impl TrafficSession {
    fn update_totals(&self, traffic: &mut TrafficInfo) {
        let mb = |bytes: u64| (bytes as f64 * 10.0 / 1048576.0).round() as f32 / 10.0;
        traffic.session_down_mb = mb(self.bytes.download);
        traffic.session_up_mb = mb(self.bytes.upload);
        traffic.peak_down_kbps = self.peak_down_kbps;
        traffic.peak_up_kbps = self.peak_up_kbps;
    }
}

pub struct PerfMonitor {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    prev_net: AdapterOctets,
    prev_net_time: u64,
    history_baseline: Option<AdapterOctets>,
    pub usage: UsageHistory,
    session: TrafficSession,
    session_dirty: bool,
    session_load_failed: bool,
    last_session_save: Instant,
    down_hist: VecDeque<f32>,
    up_hist: VecDeque<f32>,
    cpu_hist: VecDeque<f32>,
    ram_hist: VecDeque<f32>,
    latest: PerfMetrics,
    latest_traffic: TrafficInfo,
}

impl PerfMonitor {
    pub fn new() -> Self {
        let mut mon = Self::with_usage(
            UsageHistory::new(),
            read_network_octets().unwrap_or_default(),
        );
        mon.sample();
        mon
    }

    fn with_usage(usage: UsageHistory, prev_net: AdapterOctets) -> Self {
        let (idle, kernel, user) = read_cpu_times();
        let loaded = load_json::<TrafficSession>(usage.session_path().as_deref());
        if let Err(err) = &loaded {
            tracing::warn!(%err, "Could not read Network Traffic session");
        }
        let session_load_failed = loaded.is_err();
        let session = loaded.unwrap_or_default();
        let mut latest_traffic = TrafficInfo::default();
        session.update_totals(&mut latest_traffic);
        Self {
            prev_idle: idle,
            prev_kernel: kernel,
            prev_user: user,
            prev_net,
            prev_net_time: unsafe { GetTickCount64() },
            history_baseline: None,
            usage,
            session,
            session_dirty: false,
            session_load_failed,
            last_session_save: Instant::now(),
            down_hist: VecDeque::from(vec![0.0; HISTORY_LEN]),
            up_hist: VecDeque::from(vec![0.0; HISTORY_LEN]),
            cpu_hist: VecDeque::from(vec![0.05; HISTORY_LEN]),
            ram_hist: VecDeque::from(vec![0.05; HISTORY_LEN]),
            latest: PerfMetrics::default(),
            latest_traffic,
        }
    }

    pub fn latest(&self) -> PerfMetrics {
        self.latest.clone()
    }

    pub fn latest_traffic(&self) -> TrafficInfo {
        self.latest_traffic.clone()
    }

    fn save_session(&self, session: &TrafficSession) -> anyhow::Result<()> {
        let path = self
            .usage
            .session_path()
            .context("Network Traffic storage unavailable")?;
        save(&path, session)
    }

    pub fn flush_traffic(&mut self) {
        self.usage.flush();
        if self.session_dirty && !self.session_load_failed {
            self.last_session_save = Instant::now();
            match self.save_session(&self.session) {
                Ok(()) => self.session_dirty = false,
                Err(err) => tracing::warn!(%err, "Could not save Network Traffic session"),
            }
        }
    }

    pub fn reset_traffic_session(&mut self) -> anyhow::Result<()> {
        let empty = TrafficSession::default();
        self.save_session(&empty)?;
        self.session = empty;
        self.session_load_failed = false;
        self.session_dirty = false;
        self.last_session_save = Instant::now();
        self.down_hist = VecDeque::from(vec![0.0; HISTORY_LEN]);
        self.up_hist = VecDeque::from(vec![0.0; HISTORY_LEN]);
        self.latest_traffic = TrafficInfo::default();
        Ok(())
    }

    pub fn clear_usage_history(&mut self) -> anyhow::Result<()> {
        self.clear_usage_at(read_network_octets().unwrap_or_default())
    }

    fn clear_usage_at(&mut self, counters: AdapterOctets) -> anyhow::Result<()> {
        self.usage.clear()?;
        self.history_baseline = Some(counters);
        Ok(())
    }

    pub fn sample_traffic(&mut self) -> TrafficInfo {
        let today = chrono::Local::now().date_naive();
        self.usage.advance(today);
        let Some(counters) = read_network_octets() else {
            self.latest_traffic.available = false;
            return self.latest_traffic.clone();
        };
        let now = unsafe { GetTickCount64() };
        let elapsed = now.saturating_sub(self.prev_net_time) as f64 / 1000.0;
        let delta = self.record_traffic(today, counters);
        self.prev_net_time = now;
        let rate =
            |bytes| ((bytes as f64 / 1024.0 / elapsed.max(0.001)) * 10.0).round() as f32 / 10.0;
        let down_kbps = rate(delta.download);
        let up_kbps = rate(delta.upload);

        self.session.peak_down_kbps = self.session.peak_down_kbps.max(down_kbps);
        self.session.peak_up_kbps = self.session.peak_up_kbps.max(up_kbps);
        if self.session_dirty && self.last_session_save.elapsed().as_secs() >= 60 {
            self.flush_traffic();
        }

        if self.down_hist.len() >= HISTORY_LEN {
            self.down_hist.pop_front();
        }
        self.down_hist.push_back(down_kbps);

        if self.up_hist.len() >= HISTORY_LEN {
            self.up_hist.pop_front();
        }
        self.up_hist.push_back(up_kbps);

        self.session.update_totals(&mut self.latest_traffic);
        self.latest_traffic.available = true;
        self.latest_traffic.down_kbps = down_kbps;
        self.latest_traffic.up_kbps = up_kbps;
        self.latest_traffic.down_history = self.down_hist.iter().copied().collect();
        self.latest_traffic.up_history = self.up_hist.iter().copied().collect();
        self.latest_traffic.clone()
    }

    fn record_traffic(&mut self, today: chrono::NaiveDate, counters: AdapterOctets) -> UsageBytes {
        let delta = network_delta(&self.prev_net, &counters);
        let usage = self
            .history_baseline
            .take()
            .map_or(delta, |baseline| network_delta(&baseline, &counters));
        self.usage.record(today, usage);
        self.prev_net = counters;
        add_bytes(&mut self.session.bytes, delta);
        self.session_dirty |= delta != UsageBytes::default();
        delta
    }

    pub fn sample(&mut self) -> PerfMetrics {
        // 1. CPU %
        let (idle, kernel, user) = read_cpu_times();
        let d_idle = idle.saturating_sub(self.prev_idle);
        let d_kernel = kernel.saturating_sub(self.prev_kernel);
        let d_user = user.saturating_sub(self.prev_user);
        let total = d_kernel.saturating_add(d_user);
        let cpu_pct = if total > 0 {
            let busy = total.saturating_sub(d_idle);
            ((busy as f64 / total as f64) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u32
        } else {
            self.latest.cpu_percent
        };
        self.prev_idle = idle;
        self.prev_kernel = kernel;
        self.prev_user = user;

        // 2. RAM GB & %
        let (ram_used_gb, ram_total_gb, ram_pct) = read_memory();

        let traffic = &self.latest_traffic;

        // Push sparkline history
        if self.cpu_hist.len() >= HISTORY_LEN {
            self.cpu_hist.pop_front();
        }
        self.cpu_hist
            .push_back((cpu_pct as f32 / 100.0).clamp(0.04, 1.0));

        if self.ram_hist.len() >= HISTORY_LEN {
            self.ram_hist.pop_front();
        }
        self.ram_hist
            .push_back((ram_pct as f32 / 100.0).clamp(0.04, 1.0));

        self.latest = PerfMetrics {
            cpu_percent: cpu_pct,
            ram_used_gb,
            ram_total_gb,
            ram_percent: ram_pct,
            net_down_kbps: traffic.down_kbps,
            net_up_kbps: traffic.up_kbps,
            cpu_history: self.cpu_hist.iter().copied().collect(),
            ram_history: self.ram_hist.iter().copied().collect(),
        };
        self.latest.clone()
    }
}

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_cpu_times() -> (u64, u64, u64) {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            return (ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user));
        }
    }
    (0, 0, 0)
}

fn read_memory() -> (f32, f32, u32) {
    let mut ms = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe {
        if GlobalMemoryStatusEx(&mut ms).is_ok() {
            let total = ms.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
            let avail = ms.ullAvailPhys as f64 / (1024.0 * 1024.0 * 1024.0);
            let used = (total - avail).max(0.0);
            return (
                ((used * 10.0).round() / 10.0) as f32,
                ((total * 10.0).round() / 10.0) as f32,
                ms.dwMemoryLoad.min(100),
            );
        }
    }
    (0.0, 0.0, 0)
}

fn network_delta(previous: &AdapterOctets, counters: &AdapterOctets) -> UsageBytes {
    let mut total = UsageBytes::default();
    for (id, (active, current)) in counters {
        if let Some((was_active, old)) = previous.get(id) {
            if !active && !was_active {
                continue;
            }
            add_bytes(
                &mut total,
                UsageBytes {
                    download: current.download.saturating_sub(old.download),
                    upload: current.upload.saturating_sub(old.upload),
                },
            );
        }
    }
    total
}

pub(crate) fn physical_adapter(row: &MIB_IF_ROW2) -> bool {
    !matches!(row.Type, 24 | 131) && row.InterfaceAndOperStatusFlags._bitfield & 0x01 != 0
}

fn read_network_octets() -> Option<AdapterOctets> {
    let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let mut counters = AdapterOctets::new();
    unsafe {
        if GetIfTable2(&mut table_ptr).is_ok() && !table_ptr.is_null() {
            let count = (*table_ptr).NumEntries as usize;
            let rows: &[MIB_IF_ROW2] =
                std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
            for row in rows {
                if !physical_adapter(row) {
                    // Not a hardware interface -> skip duplicate virtual counters
                    continue;
                }
                // Read the final counters when an adapter goes down between samples.
                counters.insert(
                    row.InterfaceLuid.Value,
                    (
                        row.OperStatus == IfOperStatusUp,
                        UsageBytes {
                            download: row.InOctets,
                            upload: row.OutOctets,
                        },
                    ),
                );
            }
            FreeMibTable(table_ptr as *const _);
            return Some(counters);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(download: u64, upload: u64) -> UsageBytes {
        UsageBytes { download, upload }
    }

    #[test]
    fn physical_adapter_deltas_survive_churn_and_direction_resets() {
        let previous = HashMap::from([
            (1, (true, bytes(80, 100))),
            (2, (true, bytes(500, 20))),
            (4, (false, bytes(2, 3))),
            (5, (false, bytes(400, 500))),
            (6, (true, bytes(90, 90))),
        ]);
        let next = HashMap::from([
            (1, (true, bytes(3, 150))),
            (2, (false, bytes(600, 1))),
            (3, (true, bytes(1_000, 2_000))),
            (4, (false, bytes(30, 50))),
            (5, (true, bytes(450, 510))),
        ]);
        assert_eq!(network_delta(&previous, &next), bytes(150, 60));
        let later = HashMap::from([
            (1, (true, bytes(3_000_000_003, 155))),
            (3, (true, bytes(1_500, 2_010))),
            (6, (true, bytes(100, 100))),
        ]);
        assert_eq!(network_delta(&next, &later), bytes(3_000_000_500, 15));
        assert_eq!(network_delta(&later, &later), bytes(0, 0));
    }

    #[test]
    fn restart_restores_exact_session_totals_and_peaks_but_not_old_rates() {
        let file = crate::internet_usage::TestHistoryPath::new("session");
        let today = "2026-12-31".parse().unwrap();
        let counters = |down, up| HashMap::from([(1, (true, bytes(down, up)))]);
        let open = |baseline| {
            PerfMonitor::with_usage(UsageHistory::load(Some(file.0.clone()), today), baseline)
        };
        let mut first = open(counters(10, 20));
        first.record_traffic(today, counters(1048587, 2097174));
        first.session.peak_down_kbps = 71.5;
        first.session.peak_up_kbps = 8.5;
        first.flush_traffic();
        let mut next = open(counters(9_000_000, 9_000_000));
        let tr = next.latest_traffic();
        assert_eq!((tr.session_down_mb, tr.session_up_mb), (1.0, 2.0));
        assert_eq!((tr.peak_down_kbps, tr.peak_up_kbps), (71.5, 8.5));
        assert_eq!((tr.down_kbps, tr.up_kbps), (0.0, 0.0));
        next.record_traffic(today, counters(9_000_003, 9_000_004));
        assert_eq!(next.session.bytes, bytes(1048580, 2097158));
        next.clear_usage_at(counters(9_000_003, 9_000_004)).unwrap();
        next.flush_traffic();
        let mut after_clear = open(counters(0, 0));
        assert_eq!(after_clear.session.bytes, next.session.bytes);
        assert_eq!(after_clear.usage.buckets(7)[6].bytes, None);
        after_clear.reset_traffic_session().unwrap();
        let reset = open(counters(1, 1));
        assert_eq!(reset.session.bytes, bytes(0, 0));
        assert_eq!(reset.latest_traffic().peak_down_kbps, 0.0);
    }

    #[test]
    fn failed_reset_keeps_pending_and_saved_session() {
        let file = crate::internet_usage::TestHistoryPath::new("reset-error");
        let today = "2026-12-31".parse().unwrap();
        let load = || UsageHistory::load(Some(file.0.clone()), today);
        let counters = |n| HashMap::from([(1, (true, bytes(n, n)))]);
        let mut perf = PerfMonitor::with_usage(load(), counters(1));
        perf.record_traffic(today, counters(10));
        perf.flush_traffic();
        perf.record_traffic(today, counters(20));
        let obstruction = file.0.with_extension("session.json.tmp");
        std::fs::create_dir(&obstruction).unwrap();
        assert!(perf.reset_traffic_session().is_err());
        std::fs::remove_dir(obstruction).unwrap();
        assert_eq!(perf.session.bytes, bytes(19, 19));
        assert_eq!(
            PerfMonitor::with_usage(load(), counters(20)).session.bytes,
            bytes(9, 9)
        );
        perf.flush_traffic();
        assert_eq!(
            PerfMonitor::with_usage(load(), counters(20)).session.bytes,
            bytes(19, 19)
        );
    }

    #[test]
    fn clear_and_session_reset_keep_independent_baselines() {
        let file = crate::internet_usage::TestHistoryPath::new("baseline");
        let today = "2026-12-30".parse().unwrap();
        let load = || UsageHistory::load(Some(file.0.clone()), today);
        let counters = |value| HashMap::from([(1, (true, bytes(value, value)))]);
        let mut perf = PerfMonitor::with_usage(load(), counters(100));
        perf.record_traffic(today, counters(130));
        perf.usage.flush();
        assert_eq!(load().buckets(7)[6].bytes, Some(bytes(30, 30)));
        let db = rusqlite::Connection::open(file.0.with_extension("db")).unwrap();
        db.execute(
            "INSERT INTO apps VALUES('2026-12-30','player.exe','Player',20,10)",
            [],
        )
        .unwrap();
        perf.reset_traffic_session().unwrap();
        assert_eq!(load().app_rows(7)[0].download, 20);
        assert_eq!(perf.usage.buckets(7)[6].bytes, Some(bytes(30, 30)));
        perf.record_traffic(today, counters(150));
        assert_eq!(perf.session.bytes.download, 20);
        perf.latest_traffic.down_kbps = 12.5;
        perf.clear_usage_at(counters(155)).unwrap();
        assert!(load().app_rows(7).is_empty());
        assert_eq!(perf.latest_traffic.down_kbps, 12.5);
        assert_eq!(perf.session.bytes.download, 20);
        assert_eq!(perf.usage.buckets(7)[6].bytes, None);
        perf.usage.flush();
        assert_eq!(load().buckets(7)[6].bytes, None);
        perf.record_traffic(today, counters(160));
        assert_eq!(perf.session.bytes.download, 30);
        assert_eq!(perf.usage.buckets(7)[6].bytes, Some(bytes(5, 5)));
        perf.usage.flush();
        assert_eq!(load().buckets(7)[6].bytes, Some(bytes(5, 5)));
    }
}

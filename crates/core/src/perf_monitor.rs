//! On-Demand Native Windows Performance Monitor (CPU %, RAM GB/%, Network KB/s + 24-pt history).
//! Only samples when the user opens the Performance tab (0% CPU idle when closed).

use celestia_protocol::ipc::{PerfMetrics, TrafficInfo};
use std::time::Instant;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

fn record(history: &mut [f32], value: f32) {
    history.rotate_left(1);
    *history.last_mut().unwrap() = value;
}

#[test]
fn rolling_history_reuses_the_protocol_buffer_in_chronological_order() {
    let mut perf = PerfMetrics::default();
    let ptr = perf.cpu_history.as_ptr();
    for i in 0..50 {
        record(&mut perf.cpu_history, i as f32);
    }
    assert_eq!(perf.cpu_history.as_ptr(), ptr);
    assert_eq!(
        perf.cpu_history,
        (26..50).map(|n| n as f32).collect::<Vec<_>>()
    );
}

pub struct PerfMonitor {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    prev_net_in: u64,
    prev_net_out: u64,
    prev_net_time: Instant,
    session_down_bytes: u64,
    session_up_bytes: u64,
    latest: PerfMetrics,
    latest_traffic: TrafficInfo,
}

impl PerfMonitor {
    pub fn new() -> Self {
        let (idle, kernel, user) = read_cpu_times();
        let (net_in, net_out) = read_network_octets();
        let mut mon = Self {
            prev_idle: idle,
            prev_kernel: kernel,
            prev_user: user,
            prev_net_in: net_in,
            prev_net_out: net_out,
            prev_net_time: Instant::now(),
            session_down_bytes: 0,
            session_up_bytes: 0,
            latest: PerfMetrics::default(),
            latest_traffic: TrafficInfo::default(),
        };
        mon.latest.cpu_history.fill(0.05);
        mon.latest.ram_history.fill(0.05);
        mon.sample();
        mon
    }

    pub fn latest(&self) -> PerfMetrics {
        self.latest.clone()
    }

    pub fn latest_traffic(&self) -> TrafficInfo {
        self.latest_traffic.clone()
    }

    pub fn reset_traffic_session(&mut self) {
        self.session_down_bytes = 0;
        self.session_up_bytes = 0;
        self.latest_traffic = TrafficInfo::default();
    }

    /// Fast (<0.2ms) network traffic sampler for the Left Bar Traffic widget & Popout.
    pub fn sample_traffic(&mut self) -> TrafficInfo {
        self.update_traffic();
        self.latest_traffic()
    }

    fn update_traffic(&mut self) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.prev_net_time).as_secs_f64();
        if elapsed < 0.25 {
            return;
        }
        let (net_in, net_out) = read_network_octets();
        let d_in = net_in.saturating_sub(self.prev_net_in);
        let d_out = net_out.saturating_sub(self.prev_net_out);
        self.prev_net_in = net_in;
        self.prev_net_out = net_out;
        self.prev_net_time = now;

        // Guard against interface reset spikes (> 2 GB in 1 sec)
        let d_in_safe = if d_in > 2_000_000_000 { 0 } else { d_in };
        let d_out_safe = if d_out > 2_000_000_000 { 0 } else { d_out };

        self.session_down_bytes = self.session_down_bytes.saturating_add(d_in_safe);
        self.session_up_bytes = self.session_up_bytes.saturating_add(d_out_safe);

        let down_kbps = ((d_in_safe as f64 / 1024.0 / elapsed) * 10.0).round() as f32 / 10.0;
        let up_kbps = ((d_out_safe as f64 / 1024.0 / elapsed) * 10.0).round() as f32 / 10.0;

        let traffic = &mut self.latest_traffic;
        traffic.down_kbps = down_kbps;
        traffic.up_kbps = up_kbps;
        traffic.peak_down_kbps = traffic.peak_down_kbps.max(down_kbps);
        traffic.peak_up_kbps = traffic.peak_up_kbps.max(up_kbps);
        traffic.session_down_mb =
            ((self.session_down_bytes as f64 / (1024.0 * 1024.0)) * 10.0).round() as f32 / 10.0;
        traffic.session_up_mb =
            ((self.session_up_bytes as f64 / (1024.0 * 1024.0)) * 10.0).round() as f32 / 10.0;
        record(&mut traffic.down_history, down_kbps);
        record(&mut traffic.up_history, up_kbps);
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

        // 3. Network Down / Up KB/s (reuses shared traffic sampler without double-counting!)
        self.update_traffic();
        self.latest.cpu_percent = cpu_pct;
        self.latest.ram_used_gb = ram_used_gb;
        self.latest.ram_total_gb = ram_total_gb;
        self.latest.ram_percent = ram_pct;
        self.latest.net_down_kbps = self.latest_traffic.down_kbps;
        self.latest.net_up_kbps = self.latest_traffic.up_kbps;
        record(
            &mut self.latest.cpu_history,
            (cpu_pct as f32 / 100.0).clamp(0.04, 1.0),
        );
        record(
            &mut self.latest.ram_history,
            (ram_pct as f32 / 100.0).clamp(0.04, 1.0),
        );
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

fn read_network_octets() -> (u64, u64) {
    let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let mut total_in = 0u64;
    let mut total_out = 0u64;
    unsafe {
        if GetIfTable2(&mut table_ptr).is_ok() && !table_ptr.is_null() {
            let count = (*table_ptr).NumEntries as usize;
            let rows: &[MIB_IF_ROW2] =
                std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
            for row in rows {
                // Skip loopback (24) and virtual/tunnel adapters that aren't operational
                if row.Type == 24 || row.OperStatus != IfOperStatusUp {
                    continue;
                }
                if row.InterfaceAndOperStatusFlags._bitfield & 0x01 == 0 {
                    // Not a hardware interface -> skip duplicate virtual counters
                    continue;
                }
                total_in = total_in.saturating_add(row.InOctets);
                total_out = total_out.saturating_add(row.OutOctets);
            }
            FreeMibTable(table_ptr as *const _);
        }
    }
    (total_in, total_out)
}

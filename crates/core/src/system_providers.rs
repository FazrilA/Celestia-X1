//! Native Windows System Providers:
//! - WASAPI Master Audio Volume & Mute (`IMMDeviceEnumerator` + `IAudioEndpointVolume`)
//! - Battery Status (`GetSystemPowerStatus`)
//! - Network Connectivity (`INetworkListManager`)
//! - Fullscreen Quiet Mode Detection (`SHQueryUserNotificationState` + foreground rect check)

use celestia_protocol::ipc::SystemTelemetry;
use std::cell::OnceCell;
use std::ptr::null;
use std::time::{Duration, Instant};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::NetworkListManager::{INetworkListManager, NetworkListManager};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, IsZoomed, GWL_STYLE, WS_CAPTION, WS_THICKFRAME,
};

const FULLSCREEN_DEBOUNCE: Duration = Duration::from_millis(120);

pub struct SystemProviders {
    net_mgr: Option<INetworkListManager>,
    audio_ep: std::cell::RefCell<Option<(IAudioEndpointVolume, std::time::Instant)>>,
    cached_slow_net_bat:
        std::cell::RefCell<(std::time::Instant, bool, u32, bool, bool, String, String)>,
    fullscreen_since: Option<std::time::Instant>,
    win_key_reveal_until: Option<std::time::Instant>,
    started_at: std::time::Instant,
}

unsafe impl Send for SystemProviders {}

impl SystemProviders {
    pub fn new() -> Self {
        let net_mgr = unsafe {
            CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL).ok()
        };
        let ep = get_default_audio_endpoint().map(|e| (e, std::time::Instant::now()));
        let stale = std::time::Instant::now() - std::time::Duration::from_secs(10);
        Self {
            net_mgr,
            audio_ep: std::cell::RefCell::new(ep),
            cached_slow_net_bat: std::cell::RefCell::new((
                stale,
                false,
                100,
                true,
                true,
                "Online".into(),
                "ethernet".into(),
            )),
            fullscreen_since: None,
            win_key_reveal_until: None,
            started_at: std::time::Instant::now(),
        }
    }

    fn read_cached_master_audio(&self) -> (u32, bool) {
        let mut slot = self.audio_ep.borrow_mut();
        // Reuse cached IAudioEndpointVolume (avoids CoCreateInstance 2x/sec!); refresh every 12s or on error
        let needs_refresh = slot
            .as_ref()
            .map(|(_, at)| at.elapsed() >= std::time::Duration::from_secs(12))
            .unwrap_or(true);
        if needs_refresh {
            *slot = get_default_audio_endpoint().map(|e| (e, std::time::Instant::now()));
        }
        if let Some((ref ep, _)) = *slot {
            let res = unsafe {
                ep.GetMasterVolumeLevelScalar().ok().map(|scalar| {
                    let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    ((scalar * 100.0).round().clamp(0.0, 100.0) as u32, muted)
                })
            };
            if let Some(v) = res {
                return v;
            }
            // Stale endpoint (e.g. headphones unplugged) -> reacquire once
            *slot = get_default_audio_endpoint().map(|e| (e, std::time::Instant::now()));
            if let Some((ref ep2, _)) = *slot {
                if let Some(v) = unsafe {
                    ep2.GetMasterVolumeLevelScalar().ok().map(|scalar| {
                        let muted = ep2.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        ((scalar * 100.0).round().clamp(0.0, 100.0) as u32, muted)
                    })
                } {
                    return v;
                }
            }
        }
        (50, false)
    }

    pub fn invalidate_audio_endpoint(&self) {
        *self.audio_ep.borrow_mut() = None;
    }

    pub fn sample_telemetry(&self) -> SystemTelemetry {
        let (volume_percent, muted) = self.read_cached_master_audio();
        let (
            has_battery,
            battery_percent,
            battery_charging,
            network_connected,
            network_label,
            network_type,
        ) = {
            let mut c = self.cached_slow_net_bat.borrow_mut();
            if c.0.elapsed() >= std::time::Duration::from_secs(3) {
                let (hb, bp, bc) = read_battery();
                let (nc, nl) = self.read_network();
                let nt = if !nc {
                    "offline".to_string()
                } else if detect_active_connection_kind() == (false, true) {
                    "wifi".to_string()
                } else {
                    "ethernet".to_string()
                };
                *c = (std::time::Instant::now(), hb, bp, bc, nc, nl, nt);
            }
            (c.1, c.2, c.3, c.4, c.5.clone(), c.6.clone())
        };

        SystemTelemetry {
            volume_percent,
            muted,
            battery_percent,
            battery_charging,
            has_battery,
            network_connected,
            network_label,
            network_type,
        }
    }

    pub fn set_volume_percent(&self, percent: u32) -> (u32, bool) {
        let clamped_pct = percent.min(100);
        let scalar = (clamped_pct as f32) / 100.0;
        let mut muted = false;
        self.invalidate_audio_endpoint();
        if let Some(ep) = get_default_audio_endpoint() {
            unsafe {
                let _ = ep.SetMasterVolumeLevelScalar(scalar, null());
                if clamped_pct > 0 {
                    let _ = ep.SetMute(false, null());
                    muted = false;
                } else {
                    muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                }
            }
        }
        (clamped_pct, muted)
    }

    pub fn adjust_volume(&self, delta: i32) -> (u32, bool) {
        let (cur, _) = read_master_audio().unwrap_or((50, false));
        let next = ((cur as i32) + delta).clamp(0, 100) as u32;
        self.set_volume_percent(next)
    }

    pub fn toggle_mute(&self) -> (u32, bool) {
        if let Some(ep) = get_default_audio_endpoint() {
            unsafe {
                let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                let next_muted = !muted;
                let _ = ep.SetMute(next_muted, null());
                let vol = ep
                    .GetMasterVolumeLevelScalar()
                    .map(|s| (s * 100.0).round().clamp(0.0, 100.0) as u32)
                    .unwrap_or(50);
                return (vol, next_muted);
            }
        }
        (50, false)
    }

    /// Immediately un-hides the shell bar (e.g. when a global hotkey or Win-Key takeover fires
    /// while watching a fullscreen video or playing a game) for `duration_ms`.
    pub fn trigger_shell_reveal(&mut self, duration_ms: u64) {
        self.win_key_reveal_until =
            Some(std::time::Instant::now() + std::time::Duration::from_millis(duration_ms));
        self.fullscreen_since = None;
    }

    pub fn fullscreen_ready(&self) -> bool {
        self.started_at.elapsed() >= Duration::from_secs(3)
    }

    /// Sample fullscreen, maximized and exclusive D3D against a single foreground window.
    pub fn sample_window_modes(&mut self, check_fullscreen: bool) -> (bool, bool, bool) {
        let window = ForegroundWindow::current();
        let revealing = self
            .win_key_reveal_until
            .is_some_and(|until| Instant::now() < until);
        let exclusive = !revealing
            && unsafe {
                matches!(
                    SHQueryUserNotificationState(),
                    Ok(QUNS_RUNNING_D3D_FULL_SCREEN)
                )
            };
        // An open dashboard/popout suppresses fullscreen without resetting the debounce.
        let fullscreen = check_fullscreen && {
            let raw = !revealing
                && self.fullscreen_ready()
                && window
                    .as_ref()
                    .is_some_and(|w| w.is_fullscreen(exclusive, self.fullscreen_since));
            if raw {
                self.fullscreen_since
                    .get_or_insert_with(Instant::now)
                    .elapsed()
                    >= FULLSCREEN_DEBOUNCE
            } else {
                self.fullscreen_since = None;
                false
            }
        };
        let maximized = fullscreen || window.as_ref().is_some_and(ForegroundWindow::is_maximized);
        (fullscreen, maximized, exclusive)
    }

    fn read_network(&self) -> (bool, String) {
        if let Some(ref mgr) = self.net_mgr {
            unsafe {
                let connected = mgr
                    .IsConnectedToInternet()
                    .map(|b| b.as_bool())
                    .unwrap_or(false);
                if connected {
                    return (true, "Connected".into());
                }
                let local = mgr.IsConnected().map(|b| b.as_bool()).unwrap_or(false);
                if local {
                    return (false, "No Internet".into());
                }
                return (false, "Offline".into());
            }
        }
        (true, "Online".into())
    }
}

struct ForegroundWindow {
    hwnd: HWND,
    exe: String,
    class: String,
    bounds: OnceCell<Option<(RECT, MONITORINFO)>>,
}

impl ForegroundWindow {
    fn current() -> Option<Self> {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.0.is_null() || !IsWindowVisible(fg).as_bool() {
                return None;
            }
            let mut cloaked: u32 = 0;
            if DwmGetWindowAttribute(
                fg,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut _,
                std::mem::size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
            {
                return None;
            }
            let mut cls = [0u16; 96];
            let len = GetClassNameW(fg, &mut cls);
            Some(Self {
                hwnd: fg,
                exe: foreground_process_exe_lower(fg).unwrap_or_default(),
                class: String::from_utf16_lossy(&cls[..len as usize]),
                bounds: OnceCell::new(),
            })
        }
    }

    fn bounds(&self) -> Option<&(RECT, MONITORINFO)> {
        self.bounds
            .get_or_init(|| unsafe {
                let mut win_rc = RECT::default();
                GetWindowRect(self.hwnd, &mut win_rc).ok()?;
                let mon = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                GetMonitorInfoW(mon, &mut mi)
                    .as_bool()
                    .then_some((win_rc, mi))
            })
            .as_ref()
    }

    fn is_shell(&self) -> bool {
        matches!(
            self.exe.as_str(),
            "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
                | "searchhost.exe"
                | "shellhost.exe"
                | "textinputhost.exe"
                | "celestia-x1.exe"
                | "celestia-ui.exe"
                | "celestia-core.exe"
        ) || self.class.starts_with("Qt")
            || matches!(
                self.class.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
                    | "XamlExplorerHostIslandWindow"
                    | "MultitaskingViewFrame"
                    | "TaskSwitcherWnd"
            )
    }

    fn allows_fullscreen(&self) -> bool {
        !self.is_shell()
            && !matches!(
                self.exe.as_str(),
                "explorer.exe" | "screenclippinghost.exe" | "snippingtool.exe" | "lockapp.exe"
            )
            && !matches!(
                self.class.as_str(),
                "ApplicationFrameWindow" | "ForegroundStaging" | "TaskManagerWindow" | "#32770"
            )
    }

    fn is_fullscreen(&self, exclusive: bool, since: Option<Instant>) -> bool {
        if unsafe { IsIconic(self.hwnd).as_bool() } {
            return false;
        }
        if is_game_bar_process(&self.exe) {
            return since.is_some_and(|at| at.elapsed() >= FULLSCREEN_DEBOUNCE);
        }
        if !self.allows_fullscreen() {
            return false;
        }
        if exclusive {
            return true;
        }
        let style = unsafe { GetWindowLongW(self.hwnd, GWL_STYLE) } as u32;
        if style & WS_CAPTION.0 == WS_CAPTION.0 || style & WS_THICKFRAME.0 != 0 {
            return false;
        }
        self.bounds().is_some_and(|(win_rc, mi)| {
            win_rc.left <= mi.rcMonitor.left
                && win_rc.top <= mi.rcMonitor.top
                && win_rc.right >= mi.rcMonitor.right
                && win_rc.bottom >= mi.rcMonitor.bottom
        })
    }

    fn is_maximized(&self) -> bool {
        if self.is_shell() {
            return false;
        }
        if unsafe { IsZoomed(self.hwnd).as_bool() } {
            return true;
        }
        self.bounds().is_some_and(|(win_rc, mi)| {
            let work_w = (mi.rcWork.right - mi.rcWork.left).max(1);
            let work_h = (mi.rcWork.bottom - mi.rcWork.top).max(1);
            let win_w = win_rc.right - win_rc.left;
            let win_h = win_rc.bottom - win_rc.top;
            win_w >= (work_w * 94 / 100) && win_h >= (work_h * 94 / 100)
        })
    }
}

fn get_default_audio_endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()
    }
}

fn read_master_audio() -> Option<(u32, bool)> {
    let ep = get_default_audio_endpoint()?;
    unsafe {
        let scalar = ep.GetMasterVolumeLevelScalar().ok()?;
        let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        Some(((scalar * 100.0).round().clamp(0.0, 100.0) as u32, muted))
    }
}

fn foreground_process_exe_lower(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || len == 0 {
            return None;
        }
        let name = buf[..len as usize].rsplit(|&c| c == b'\\' as u16).next()?;
        let mut exe = String::from_utf16_lossy(name);
        exe.make_ascii_lowercase();
        Some(exe)
    }
}

fn is_game_bar_process(exe: &str) -> bool {
    matches!(exe, "gamebar.exe" | "gamebarftserver.exe" | "gamepanel.exe")
}

#[cfg(test)]
mod tests {
    use super::{is_game_bar_process, ForegroundWindow};

    #[test]
    fn foreground_exclusions_distinguish_maximized_from_fullscreen() {
        for (exe, class, shell, fullscreen) in [
            ("celestia-x1.exe", "", true, false),
            ("app.exe", "Qt6QWindowIcon", true, false),
            ("explorer.exe", "Shell_TrayWnd", true, false),
            ("explorer.exe", "CabinetWClass", false, false),
            ("app.exe", "ApplicationFrameWindow", false, false),
            ("app.exe", "#32770", false, false),
            ("browser.exe", "Chrome_WidgetWin_1", false, true),
        ] {
            let window = ForegroundWindow {
                hwnd: Default::default(),
                exe: exe.into(),
                class: class.into(),
                bounds: Default::default(),
            };
            assert_eq!(window.is_shell(), shell, "{exe}: {class}");
            assert_eq!(window.allows_fullscreen(), fullscreen, "{exe}: {class}");
        }
    }

    #[test]
    fn recognizes_xbox_game_bar_processes_only() {
        assert!(is_game_bar_process("gamebar.exe"));
        assert!(is_game_bar_process("gamebarftserver.exe"));
        assert!(is_game_bar_process("gamepanel.exe"));
        assert!(!is_game_bar_process("game.exe"));
    }
}

fn detect_active_connection_kind() -> (bool, bool) {
    // Returns (has_ethernet, has_wifi) among active hardware network adapters
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return (false, false);
        }
        let count = (*table).NumEntries as usize;
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), count);
        let mut has_eth = false;
        let mut has_wifi = false;
        for row in rows {
            if row.OperStatus != IfOperStatusUp || !matches!(row.Type, 6 | 71) {
                continue;
            }
            // Bit 0 of InterfaceAndOperStatusFlags = HardwareInterface
            if (row.InterfaceAndOperStatusFlags._bitfield & 0x01) == 0 {
                continue;
            }
            let desc_end = row
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(row.Description.len());
            let mut desc = String::from_utf16_lossy(&row.Description[..desc_end]);
            desc.make_ascii_lowercase();
            if desc.contains("virtual")
                || desc.contains("vmware")
                || desc.contains("vbox")
                || desc.contains("hyper-v")
                || desc.contains("wsl")
                || desc.contains("tap-")
                || desc.contains("wintun")
                || desc.contains("tailscale")
                || desc.contains("zerotier")
                || desc.contains("bluetooth")
                || desc.contains("loopback")
            {
                continue;
            }
            if row.Type == 6 {
                // IF_TYPE_ETHERNET_CSMACD
                has_eth = true;
            } else if row.Type == 71 {
                // IF_TYPE_IEEE80211
                has_wifi = true;
            }
        }
        FreeMibTable(table as *const _);
        (has_eth, has_wifi)
    }
}

fn read_battery() -> (bool, u32, bool) {
    let mut sps = SYSTEM_POWER_STATUS::default();
    unsafe {
        if GetSystemPowerStatus(&mut sps).is_ok() {
            // The no-battery bit is also set in the unknown status (0xff).
            let has_battery = sps.BatteryFlag & 0x80 == 0 && sps.BatteryLifePercent <= 100;
            let pct = if sps.BatteryLifePercent <= 100 {
                sps.BatteryLifePercent as u32
            } else {
                100
            };
            let charging = sps.ACLineStatus == 1;
            return (has_battery, pct, charging);
        }
    }
    (false, 100, true)
}

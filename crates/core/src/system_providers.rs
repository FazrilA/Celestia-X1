//! Native Windows System Providers:
//! - WASAPI Master Audio Volume & Mute (`IMMDeviceEnumerator` + `IAudioEndpointVolume`)
//! - Battery Status (`GetSystemPowerStatus`)
//! - Network Connectivity (`INetworkListManager`)
//! - Fullscreen Quiet Mode Detection (`SHQueryUserNotificationState` + foreground rect check)

use celestia_protocol::ipc::SystemTelemetry;
use std::ptr::null;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, RECT};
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
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LWIN, VK_RWIN};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, IsZoomed, GWL_STYLE, WS_CAPTION, WS_THICKFRAME,
};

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
                let (has_eth, has_wifi) = detect_active_connection_kind();
                let nt = if !nc {
                    "offline".to_string()
                } else if has_eth {
                    "ethernet".to_string()
                } else if has_wifi {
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

    /// True ONLY for genuine exclusive Direct3D fullscreen games (`QUNS_RUNNING_D3D_FULL_SCREEN`),
    /// NOT browser/YouTube/VLC fullscreen videos! Used by `disable_in_games` so fullscreen videos
    /// always keep Win-key takeover working reliably.
    pub fn is_exclusive_d3d_game(&self) -> bool {
        if let Some(until) = self.win_key_reveal_until {
            if std::time::Instant::now() < until {
                return false;
            }
        }
        unsafe {
            matches!(
                SHQueryUserNotificationState(),
                Ok(QUNS_RUNNING_D3D_FULL_SCREEN)
            )
        }
    }

    pub fn is_fullscreen_active(&mut self) -> bool {
        // 3-second startup grace window prevents brief flicker while shell windows settle & pin
        if self.started_at.elapsed() < std::time::Duration::from_secs(3) {
            self.fullscreen_since = None;
            return false;
        }
        // If user taps the Windows key inside a fullscreen game, reveal Celestia-X1 bar
        // immediately (stays revealed while Start Menu / Celestia-X1 shell is active!).
        unsafe {
            let lwin = (GetAsyncKeyState(VK_LWIN.0 as i32) as u16) & 0x8001 != 0;
            let rwin = (GetAsyncKeyState(VK_RWIN.0 as i32) as u16) & 0x8001 != 0;
            if lwin || rwin {
                self.win_key_reveal_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_millis(2200));
                self.fullscreen_since = None;
                return false;
            }
        }
        if let Some(until) = self.win_key_reveal_until {
            if std::time::Instant::now() < until {
                self.fullscreen_since = None;
                return false;
            } else {
                self.win_key_reveal_until = None;
            }
        }

        // Fast ~120ms debounce on enter (down from 1,500ms!) and 0ms instant restore on exit!
        if self.probe_fullscreen_raw() {
            let since = *self
                .fullscreen_since
                .get_or_insert_with(std::time::Instant::now);
            since.elapsed() >= std::time::Duration::from_millis(120)
        } else {
            self.fullscreen_since = None;
            false
        }
    }

    fn probe_fullscreen_raw(&self) -> bool {
        unsafe {
            // Check foreground window FIRST! Even if a D3D fullscreen game is behind Start Menu
            // (after pressing Win key), Windows Start Menu / Search / Celestia-X1 being foreground
            // MUST immediately reveal the Celestia-X1 shell bar!
            let fg = GetForegroundWindow();
            if fg.0.is_null() {
                return false;
            }

            // Invisible or DWM-cloaked windows (e.g., hidden Snipping Tool / ScreenClippingHost
            // overlay lingering as foreground right after taking a screenshot!) are NEVER fullscreen!
            if !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
                return false;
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
                return false;
            }

            if let Some(exe_lower) = foreground_process_exe_lower(fg) {
                if matches!(
                    exe_lower.as_str(),
                    "explorer.exe"
                        | "shellexperiencehost.exe"
                        | "startmenuexperiencehost.exe"
                        | "searchhost.exe"
                        | "shellhost.exe"
                        | "screenclippinghost.exe"
                        | "snippingtool.exe"
                        | "textinputhost.exe"
                        | "lockapp.exe"
                        | "celestia-x1.exe"
                        | "celestia-ui.exe"
                        | "celestia-core.exe"
                ) {
                    return false;
                }
            }

            let mut cls = [0u16; 96];
            let len = GetClassNameW(fg, &mut cls);
            if len > 0 {
                let name = String::from_utf16_lossy(&cls[..len as usize]);
                if matches!(
                    name.as_str(),
                    "Progman"
                        | "WorkerW"
                        | "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "Windows.UI.Core.CoreWindow"
                        | "ApplicationFrameWindow"
                        | "XamlExplorerHostIslandWindow"
                        | "MultitaskingViewFrame"
                        | "ForegroundStaging"
                        | "TaskSwitcherWnd"
                        | "TaskManagerWindow"
                        | "#32770"
                ) || name.starts_with("Qt")
                {
                    return false;
                }
            }

            // Now check OS-level D3D exclusive fullscreen (only when a game is actually foreground!)
            if let Ok(state) = SHQueryUserNotificationState() {
                if state == QUNS_RUNNING_D3D_FULL_SCREEN {
                    return true;
                }
            }

            // Normal maximized apps keep WS_CAPTION / WS_THICKFRAME; true borderless fullscreen removes caption.
            let style = GetWindowLongW(fg, GWL_STYLE) as u32;
            let has_caption = (style & WS_CAPTION.0) == WS_CAPTION.0;
            let has_thickframe = (style & WS_THICKFRAME.0) != 0;
            if has_caption || has_thickframe {
                return false;
            }

            let mut win_rc = RECT::default();
            if GetWindowRect(fg, &mut win_rc).is_err() {
                return false;
            }

            let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(mon, &mut mi).as_bool() {
                return false;
            }

            win_rc.left <= mi.rcMonitor.left
                && win_rc.top <= mi.rcMonitor.top
                && win_rc.right >= mi.rcMonitor.right
                && win_rc.bottom >= mi.rcMonitor.bottom
        }
    }

    /// Returns true if the active foreground application is Maximized (`IsZoomed`) or fills the
    /// monitor's top edge / full work area (excluding Windows Desktop & Celestia-X1 itself).
    /// Used to block accidental Top Drawer hover triggers while working in maximized apps/browsers.
    pub fn is_maximized_active(&self) -> bool {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.0.is_null() || !IsWindowVisible(fg).as_bool() {
                return false;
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
                return false;
            }

            if let Some(exe_lower) = foreground_process_exe_lower(fg) {
                if matches!(
                    exe_lower.as_str(),
                    "shellexperiencehost.exe"
                        | "startmenuexperiencehost.exe"
                        | "searchhost.exe"
                        | "shellhost.exe"
                        | "textinputhost.exe"
                        | "celestia-x1.exe"
                        | "celestia-ui.exe"
                        | "celestia-core.exe"
                ) {
                    return false;
                }
            }

            let mut cls = [0u16; 96];
            let len = GetClassNameW(fg, &mut cls);
            if len > 0 {
                let name = String::from_utf16_lossy(&cls[..len as usize]);
                if matches!(
                    name.as_str(),
                    "Progman"
                        | "WorkerW"
                        | "Shell_TrayWnd"
                        | "Shell_SecondaryTrayWnd"
                        | "Windows.UI.Core.CoreWindow"
                        | "XamlExplorerHostIslandWindow"
                        | "MultitaskingViewFrame"
                        | "TaskSwitcherWnd"
                ) || name.starts_with("Qt")
                {
                    return false;
                }
            }

            if IsZoomed(fg).as_bool() {
                return true;
            }

            let mut win_rc = RECT::default();
            if GetWindowRect(fg, &mut win_rc).is_err() {
                return false;
            }
            let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(mon, &mut mi).as_bool() {
                return false;
            }
            let work_w = (mi.rcWork.right - mi.rcWork.left).max(1);
            let work_h = (mi.rcWork.bottom - mi.rcWork.top).max(1);
            let win_w = win_rc.right - win_rc.left;
            let win_h = win_rc.bottom - win_rc.top;
            win_w >= (work_w * 94 / 100) && win_h >= (work_h * 94 / 100)
        }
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

fn foreground_process_exe_lower(hwnd: windows::Win32::Foundation::HWND) -> Option<String> {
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
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        full.rsplit('\\').next().map(|s| s.to_ascii_lowercase())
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
            if row.OperStatus != IfOperStatusUp {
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
            let desc = String::from_utf16_lossy(&row.Description[..desc_end]).to_ascii_lowercase();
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

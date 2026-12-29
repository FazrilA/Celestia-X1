//! Native Windows 11 Control Center Providers:
//! - WASAPI Per-App Audio Mixer (`IAudioSessionManager2` + `ISimpleAudioVolume`)
//! - Ultra-fast Zero-PowerShell Screen Brightness Worker:
//!   - Persistent native COM WMI (`ROOT\WMI` -> `WmiMonitorBrightnessMethods::WmiSetBrightness`)
//!     for internal laptop panels (~2ms latency, latest-value coalescing, zero UI blinking!)
//!   - Native Win32 DDC/CI (`dxva2`) fallback on background thread for external monitors
//! - Native Windows Power Actions (`LockWorkStation`, `SetSuspendState`, `shutdown /r`, `shutdown /s`)
//! - Native Windows Settings Deep-Links (`ms-settings:...`)

use crate::connectivity::ConnectivitySnapshot;
use celestia_protocol::ipc::{
    AudioDeviceItem, AudioSessionItem, ControlCenterState, PowerPlanItem,
};
use std::collections::HashMap;
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::ptr::null;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use tracing::{info, warn};
use windows::core::{s, w, IUnknown, Interface, BSTR, GUID, HRESULT, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, LocalFree, HLOCAL, POINT};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, EDataFlow, ERole,
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoTaskMemFree, CLSCTX_ALL,
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE, STGM_READ,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Power::{
    PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme,
    SetSuspendState, ACCESS_SCHEME,
};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;

// Windows 11 Native Power Mode Overlay GUIDs (Settings -> System -> Power & Battery -> Power Mode)
const OVERLAY_POWER_SAVER: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const OVERLAY_BALANCED: GUID = GUID::from_u128(0x00000000_0000_0000_0000_000000000000);
const OVERLAY_PERFORMANCE: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

// Standard Windows IPolicyConfig COM CLSID/IID for switching default Audio Output / Input devices
const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

struct BrightnessWorker {
    current: Arc<AtomicU32>,
    pending: Arc<(Mutex<Option<u32>>, Condvar)>,
}

impl BrightnessWorker {
    fn start() -> Self {
        let current = Arc::new(AtomicU32::new(u32::MAX));
        let pending = Arc::new((Mutex::new(None::<u32>), Condvar::new()));

        let cur_bg = Arc::clone(&current);
        let pend_bg = Arc::clone(&pending);

        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }

            let (lock, cvar) = &*pend_bg;
            let mut wmi = None;
            while Arc::strong_count(&pend_bg) > 1 {
                if wmi.is_none() {
                    wmi = WmiBrightnessSession::connect();
                }
                let mut level = wmi
                    .as_ref()
                    .and_then(WmiBrightnessSession::read_current_brightness);
                if level.is_none() {
                    wmi = None;
                    level = read_ddc_brightness();
                }
                let mut guard = lock.lock().unwrap();
                // A drag during the hardware probe takes priority over its stale reading.
                if guard.is_none() {
                    cur_bg.store(level.unwrap_or(u32::MAX), Ordering::Relaxed);
                }
                loop {
                    let (mut pending, _) = cvar
                        .wait_timeout_while(guard, std::time::Duration::from_secs(30), |p| {
                            p.is_none()
                        })
                        .unwrap();
                    let Some(target) = pending.take() else { break };
                    drop(pending);
                    if !wmi.as_ref().is_some_and(|s| s.set_brightness(target))
                        && !set_ddc_brightness(target)
                    {
                        break;
                    }
                    guard = lock.lock().unwrap();
                }
            }
        });

        Self { current, pending }
    }

    fn current(&self) -> Option<u32> {
        let level = self.current.load(Ordering::Relaxed);
        (level <= 100).then_some(level)
    }

    fn set_async(&self, percent: u32) -> u32 {
        let clamped = percent.min(100);
        let (lock, cvar) = &*self.pending;
        let mut guard = lock.lock().unwrap();
        if self.current().is_none() {
            return 0;
        }
        self.current.store(clamped, Ordering::Relaxed);
        *guard = Some(clamped);
        cvar.notify_one();
        clamped
    }
}

struct WmiBrightnessSession {
    services: IWbemServices,
    relpath: BSTR,
    in_params_proto: IWbemClassObject,
}

impl WmiBrightnessSession {
    fn connect() -> Option<Self> {
        unsafe {
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let services = locator
                .ConnectServer(
                    &BSTR::from(r"ROOT\WMI"),
                    &BSTR::new(),
                    &BSTR::new(),
                    &BSTR::new(),
                    0,
                    &BSTR::new(),
                    None,
                )
                .ok()?;

            let _ = CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );

            // Find the monitor's WmiMonitorBrightnessMethods instance path
            let enumerator = services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active = TRUE"),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .ok()?;

            let mut objs: [Option<IWbemClassObject>; 1] = [None];
            let mut returned = 0u32;
            let _ = enumerator.Next(WBEM_INFINITE, &mut objs, &mut returned);
            let instance = objs[0].take()?;

            let mut relpath_var = VARIANT::default();
            instance
                .Get(w!("__RELPATH"), 0, &mut relpath_var, None, None)
                .ok()?;
            let relpath = BSTR::try_from(&relpath_var).ok()?;

            // Fetch method parameter prototype once so every ExecMethod call takes ~2ms
            let mut class_obj: Option<IWbemClassObject> = None;
            services
                .GetObject(
                    &BSTR::from("WmiMonitorBrightnessMethods"),
                    Default::default(),
                    None,
                    Some(&mut class_obj),
                    None,
                )
                .ok()?;
            let class_obj = class_obj?;

            let mut in_sig: Option<IWbemClassObject> = None;
            class_obj
                .GetMethod(w!("WmiSetBrightness"), 0, &mut in_sig, std::ptr::null_mut())
                .ok()?;
            let in_params_proto = in_sig?.SpawnInstance(0).ok()?;

            Some(Self {
                services,
                relpath,
                in_params_proto,
            })
        }
    }

    fn read_current_brightness(&self) -> Option<u32> {
        unsafe {
            let enumerator = self
                .services
                .ExecQuery(
                    &BSTR::from("WQL"),
                    &BSTR::from(
                        "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active = TRUE",
                    ),
                    WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                    None,
                )
                .ok()?;

            let mut objs: [Option<IWbemClassObject>; 1] = [None];
            let mut returned = 0u32;
            let _ = enumerator.Next(WBEM_INFINITE, &mut objs, &mut returned);
            let instance = objs[0].take()?;

            let mut val = VARIANT::default();
            instance
                .Get(w!("CurrentBrightness"), 0, &mut val, None, None)
                .ok()?;
            u32::try_from(&val)
                .ok()
                .or_else(|| val.to_string().trim().parse().ok())
                .filter(|n| *n <= 100)
        }
    }

    fn set_brightness(&self, percent: u32) -> bool {
        unsafe {
            // WMI CIM_UINT32 maps to VT_I4 (i32), and CIM_UINT8 maps to VT_UI1 (u8) or VT_I4!
            let timeout_var = VARIANT::from(0i32);
            let bright_var = VARIANT::from(percent.min(100) as u8);
            if let Err(e) = self.in_params_proto.Put(w!("Timeout"), 0, &timeout_var, 0) {
                warn!("WMI Put(Timeout) failed: {e}");
                return false;
            }
            if let Err(e) = self
                .in_params_proto
                .Put(w!("Brightness"), 0, &bright_var, 0)
            {
                // Fallback to VT_I4 if provider prefers I4
                let bright_i4 = VARIANT::from(percent.min(100) as i32);
                if let Err(e2) = self.in_params_proto.Put(w!("Brightness"), 0, &bright_i4, 0) {
                    warn!("WMI Put(Brightness) failed: {e} / {e2}");
                    return false;
                }
            }

            match self.services.ExecMethod(
                &self.relpath,
                &BSTR::from("WmiSetBrightness"),
                Default::default(),
                None,
                &self.in_params_proto,
                None,
                None,
            ) {
                Ok(()) => true,
                Err(e) => {
                    warn!("WMI ExecMethod(WmiSetBrightness) failed: {e}");
                    false
                }
            }
        }
    }
}

pub struct ControlCenter {
    brightness: BrightnessWorker,
    dnd_enabled: bool,
}

impl ControlCenter {
    pub fn new() -> Self {
        Self {
            brightness: BrightnessWorker::start(),
            dnd_enabled: false,
        }
    }

    pub fn dnd_enabled(&self) -> bool {
        self.dnd_enabled
    }

    pub fn toggle_dnd(&mut self) -> bool {
        self.dnd_enabled = !self.dnd_enabled;
        self.dnd_enabled
    }

    pub fn brightness_state(&self) -> (bool, u32) {
        let level = self.brightness.current();
        (level.is_some(), level.unwrap_or(0))
    }

    pub fn sample_state(
        &self,
        include_details: bool,
        conn: ConnectivitySnapshot,
    ) -> ControlCenterState {
        let enumerator = std::cell::OnceCell::new();
        let audio = || {
            // A failed COM activation must not suppress the remaining probes.
            if enumerator.get().is_none() {
                let _ = enumerator.set(audio_enumerator()?);
            }
            enumerator.get()
        };
        let details = || if include_details { audio() } else { None };
        let sessions = details().map(enumerate_audio_sessions).unwrap_or_default();
        let (has_mic, mic_volume_percent, mic_muted) = read_mic_audio(audio());
        let devices = |flow| {
            details()
                .map(|e| enumerate_audio_devices(e, flow))
                .unwrap_or_default()
        };
        let output_devices = devices(eRender);
        let input_devices = devices(eCapture);
        let power_profile = read_power_profile();
        let power_plans = if include_details {
            enumerate_power_plans()
        } else {
            Vec::new()
        };
        let active_power_plan_name = power_plans
            .iter()
            .find(|p| p.active)
            .map(|p| p.name.clone())
            .unwrap_or_else(read_active_power_plan_name);

        let (brightness_supported, brightness_percent) = self.brightness_state();
        ControlCenterState {
            brightness_percent,
            brightness_supported,
            dnd_enabled: self.dnd_enabled,
            sessions,
            wifi_enabled: conn.wifi_enabled,
            wifi_connected_ssid: conn.wifi_connected_ssid,
            wifi_networks: conn.wifi_networks,
            wifi_status: conn.wifi_status,
            wifi_busy: conn.wifi_busy,
            bluetooth_enabled: conn.bluetooth_enabled,
            bluetooth_supported: conn.bluetooth_supported,
            bluetooth_connected_name: conn.bluetooth_connected_name,
            bluetooth_devices: conn.bluetooth_devices,
            bluetooth_busy: conn.bluetooth_busy,
            bluetooth_message: conn.bluetooth_message,
            hotspot_enabled: conn.hotspot_enabled,
            hotspot_supported: conn.hotspot_supported,
            night_light_enabled: conn.night_light_enabled,
            power_profile,
            active_power_plan_name,
            power_plans,
            mic_volume_percent,
            mic_muted,
            has_mic,
            output_devices,
            input_devices,
        }
    }

    pub fn set_power_plan(&self, guid_str: &str) -> bool {
        let Some(guid) = parse_guid_str(guid_str) else {
            return false;
        };
        unsafe {
            let err = PowerSetActiveScheme(None, Some(&guid));
            if err.0 == 0 {
                info!("Switched powercfg plan -> {guid_str}");
                true
            } else {
                warn!("PowerSetActiveScheme({guid_str}) failed: {err:?}");
                false
            }
        }
    }

    pub fn cycle_power_profile(&self) -> String {
        let cur = read_power_profile();
        let (next_name, next_guid) = match cur.as_str() {
            "power_saver" => ("balanced", OVERLAY_BALANCED),
            "balanced" => ("performance", OVERLAY_PERFORMANCE),
            _ => ("power_saver", OVERLAY_POWER_SAVER),
        };
        if set_power_overlay_scheme(&next_guid) {
            info!("Power profile switched -> {next_name}");
            next_name.to_string()
        } else {
            warn!("PowerSetActiveOverlayScheme unavailable; profile unchanged");
            cur
        }
    }

    pub fn set_mic_volume(&self, percent: u32) -> (u32, bool) {
        let clamped_pct = percent.min(100);
        let scalar = (clamped_pct as f32) / 100.0;
        let mut muted = false;
        if let Some(ep) = audio_enumerator()
            .as_ref()
            .and_then(get_default_mic_endpoint)
        {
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

    pub fn toggle_mic_mute(&self) -> (u32, bool) {
        if let Some(ep) = audio_enumerator()
            .as_ref()
            .and_then(get_default_mic_endpoint)
        {
            unsafe {
                let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                let next_muted = !muted;
                let _ = ep.SetMute(next_muted, null());
                let vol = ep
                    .GetMasterVolumeLevelScalar()
                    .map(|s| (s * 100.0).round().clamp(0.0, 100.0) as u32)
                    .unwrap_or(80);
                return (vol, next_muted);
            }
        }
        (80, false)
    }

    pub fn set_default_audio_device(&self, device_id: &str) -> bool {
        set_default_audio_endpoint_native(device_id)
    }

    pub fn set_app_volume(&self, target_pid: u32, percent: u32) {
        let scalar = (percent.min(100) as f32) / 100.0;
        for_each_session_for_pid(target_pid, |vol| unsafe {
            let _ = vol.SetMasterVolume(scalar, null());
            if percent > 0 {
                let _ = vol.SetMute(false, null());
            }
        });
    }

    pub fn toggle_app_mute(&self, target_pid: u32) {
        for_each_session_for_pid(target_pid, |vol| unsafe {
            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let _ = vol.SetMute(!muted, null());
        });
    }

    /// Non-blocking (<0.01ms): dispatches target brightness to persistent native WMI/DDC worker.
    pub fn set_brightness(&mut self, percent: u32) -> u32 {
        self.brightness.set_async(percent)
    }

    pub fn open_settings_uri(&self, uri: &str) {
        let trimmed = uri.trim();
        let verb = to_wide("open");
        let resolved = if trimmed.eq_ignore_ascii_case("taskmgr")
            || trimmed.eq_ignore_ascii_case("taskmgr.exe")
        {
            std::path::PathBuf::from(
                std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
            )
            .join("System32")
            .join("Taskmgr.exe")
            .to_string_lossy()
            .into_owned()
        } else {
            trimmed.to_string()
        };
        let target = to_wide(&resolved);
        unsafe {
            let _ = ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
        }
    }

    /// Native Windows Power Menu actions: "lock", "sleep", "restart", "shutdown".
    pub fn execute_power_action(&self, action: &str) {
        match action {
            "lock" => {
                info!("Power Menu: Locking Windows workstation");
                unsafe {
                    let _ = LockWorkStation();
                }
            }
            "sleep" => {
                info!("Power Menu: Putting system to Sleep");
                std::thread::spawn(|| unsafe {
                    let _ = SetSuspendState(false, false, false);
                });
            }
            "restart" => {
                info!("Power Menu: Restarting Windows");
                let _ = Command::new("shutdown.exe")
                    .args(["/r", "/t", "0"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn();
            }
            "shutdown" => {
                info!("Power Menu: Shutting down Windows");
                let _ = Command::new("shutdown.exe")
                    .args(["/s", "/t", "0"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .spawn();
            }
            other => {
                warn!("Unknown power action: {other}");
            }
        }
    }
}

fn audio_enumerator() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
}

fn enumerate_audio_sessions(enumerator: &IMMDeviceEnumerator) -> Vec<AudioSessionItem> {
    let mut by_pid: HashMap<u32, AudioSessionItem> = HashMap::new();
    unsafe {
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return Vec::new();
        };
        let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return Vec::new();
        };
        let Ok(session_enum) = mgr.GetSessionEnumerator() else {
            return Vec::new();
        };
        let count = session_enum.GetCount().unwrap_or(0);

        for i in 0..count {
            let Ok(ctrl) = session_enum.GetSession(i) else {
                continue;
            };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let pid = ctrl2.GetProcessId().unwrap_or(0);
            if pid == 0 || by_pid.contains_key(&pid) {
                continue;
            }
            let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                continue;
            };
            let level = vol
                .GetMasterVolume()
                .map(|v| (v * 100.0).round().clamp(0.0, 100.0) as u32)
                .unwrap_or(100);
            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let (name, exe_path) = friendly_process_info(pid);

            by_pid.insert(
                pid,
                AudioSessionItem {
                    pid,
                    name,
                    exe_path,
                    volume_percent: level,
                    muted,
                },
            );
        }
    }

    let mut list: Vec<AudioSessionItem> = by_pid.into_values().collect();
    list.sort_by(|a, b| crate::cmp_ascii_lowercase(&a.name, &b.name));
    list.truncate(6);
    list
}

fn for_each_session_for_pid<F: Fn(&ISimpleAudioVolume)>(target_pid: u32, f: F) {
    unsafe {
        let Some(enumerator) = audio_enumerator() else {
            return;
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return;
        };
        let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            return;
        };
        let Ok(session_enum) = mgr.GetSessionEnumerator() else {
            return;
        };
        let count = session_enum.GetCount().unwrap_or(0);

        for i in 0..count {
            let Ok(ctrl) = session_enum.GetSession(i) else {
                continue;
            };
            let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                continue;
            };
            if ctrl2.GetProcessId().unwrap_or(0) != target_pid {
                continue;
            }
            if let Ok(vol) = ctrl.cast::<ISimpleAudioVolume>() {
                f(&vol);
            }
        }
    }
}

fn friendly_process_info(pid: u32) -> (String, String) {
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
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
            if ok && len > 0 {
                let full = String::from_utf16_lossy(&buf[..len as usize]);
                if let Some(stem) = full
                    .rsplit('\\')
                    .next()
                    .map(|s| s.trim_end_matches(".exe").trim_end_matches(".EXE"))
                {
                    let mut chars = stem.chars();
                    if let Some(first) = chars.next() {
                        return (format!("{}{}", first.to_uppercase(), chars.as_str()), full);
                    }
                }
                return (format!("App #{pid}"), full);
            }
        }
    }
    (format!("App #{pid}"), String::new())
}

fn read_ddc_brightness() -> Option<u32> {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(mon, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut pms = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(mon, &mut pms).is_err() {
            return None;
        }
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        let ok =
            GetMonitorBrightness(pms[0].hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b) != 0;
        let _ = DestroyPhysicalMonitors(&pms);
        if ok && max_b > min_b && (min_b..=max_b).contains(&cur_b) {
            Some(((cur_b - min_b) as u64 * 100 / (max_b - min_b) as u64) as u32)
        } else {
            None
        }
    }
}

fn set_ddc_brightness(percent: u32) -> bool {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(mon, &mut count).is_err() || count == 0 {
            return false;
        }
        let mut pms = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(mon, &mut pms).is_err() {
            return false;
        }
        let mut min_b = 0u32;
        let mut cur_b = 0u32;
        let mut max_b = 0u32;
        let mut ok = false;
        if GetMonitorBrightness(pms[0].hPhysicalMonitor, &mut min_b, &mut cur_b, &mut max_b) != 0
            && max_b > min_b
        {
            let target = min_b + (percent.min(100) as u64 * (max_b - min_b) as u64 / 100) as u32;
            ok = SetMonitorBrightness(pms[0].hPhysicalMonitor, target) != 0;
        }
        let _ = DestroyPhysicalMonitors(&pms);
        ok
    }
}

// =============================================================================
// Native Windows 11 Power Profile Overlay (`powrprof.dll`)
// =============================================================================

type PowerGetOverlayFn = unsafe extern "system" fn(*mut GUID) -> u32;
type PowerSetOverlayFn = unsafe extern "system" fn(*const GUID) -> u32;

fn read_power_profile() -> String {
    unsafe {
        // PowerGetActiveScheme already imports powrprof; don't add a DLL reference per sample.
        let Ok(hmod) = GetModuleHandleW(w!("powrprof.dll")) else {
            return "balanced".into();
        };
        if let Some(proc_addr) = GetProcAddress(hmod, s!("PowerGetEffectiveOverlayScheme")) {
            let func: PowerGetOverlayFn = std::mem::transmute(proc_addr);
            let mut guid = GUID::zeroed();
            if func(&mut guid) == 0 {
                if guid == OVERLAY_POWER_SAVER {
                    return "power_saver".into();
                } else if guid == OVERLAY_PERFORMANCE {
                    return "performance".into();
                } else {
                    return "balanced".into();
                }
            }
        }
    }
    "balanced".into()
}

fn set_power_overlay_scheme(guid: &GUID) -> bool {
    unsafe {
        let Ok(hmod) = GetModuleHandleW(w!("powrprof.dll")) else {
            return false;
        };
        if let Some(proc_addr) = GetProcAddress(hmod, s!("PowerSetActiveOverlayScheme")) {
            let func: PowerSetOverlayFn = std::mem::transmute(proc_addr);
            return func(guid as *const GUID) == 0;
        }
    }
    false
}

fn format_guid_str(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

fn parse_guid_str(s: &str) -> Option<GUID> {
    let hex: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    let val = u128::from_str_radix(&hex, 16).ok()?;
    Some(GUID::from_u128(val))
}

fn read_friendly_power_plan_name(guid: &GUID) -> String {
    unsafe {
        let mut size = 0u32;
        let _ = PowerReadFriendlyName(None, Some(guid), None, None, None, &mut size);
        if size == 0 {
            return format_guid_str(guid);
        }
        let mut buf = vec![0u8; size as usize];
        if PowerReadFriendlyName(
            None,
            Some(guid),
            None,
            None,
            Some(buf.as_mut_ptr()),
            &mut size,
        )
        .0 == 0
        {
            let words: Vec<u16> = buf
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let end = words.iter().position(|&c| c == 0).unwrap_or(words.len());
            let name = String::from_utf16_lossy(&words[..end]).trim().to_string();
            if !name.is_empty() {
                return name;
            }
        }
    }
    format_guid_str(guid)
}

fn read_active_power_plan_name() -> String {
    unsafe {
        let mut active_ptr: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut active_ptr).0 == 0 && !active_ptr.is_null() {
            let guid = *active_ptr;
            let _ = LocalFree(HLOCAL(active_ptr as *mut c_void));
            return read_friendly_power_plan_name(&guid);
        }
    }
    "Balanced".into()
}

fn enumerate_power_plans() -> Vec<PowerPlanItem> {
    let mut plans = Vec::new();
    unsafe {
        let mut active_guid: Option<GUID> = None;
        let mut active_ptr: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut active_ptr).0 == 0 && !active_ptr.is_null() {
            active_guid = Some(*active_ptr);
            let _ = LocalFree(HLOCAL(active_ptr as *mut c_void));
        }

        let mut index = 0u32;
        loop {
            let mut guid = GUID::zeroed();
            let mut size = std::mem::size_of::<GUID>() as u32;
            let res = PowerEnumerate(
                None,
                None,
                None,
                ACCESS_SCHEME,
                index,
                Some(&mut guid as *mut GUID as *mut u8),
                &mut size,
            );
            if res.0 != 0 {
                break;
            }
            let name = read_friendly_power_plan_name(&guid);
            let active = active_guid.map(|ag| ag == guid).unwrap_or(false);
            plans.push(PowerPlanItem {
                guid: format_guid_str(&guid),
                name,
                active,
            });
            index += 1;
            if index > 32 {
                break;
            }
        }
    }
    plans.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| crate::cmp_ascii_lowercase(&a.name, &b.name))
    });
    plans
}

// =============================================================================
// Native WASAPI Microphone & Output/Input Audio Device Switcher (`IPolicyConfig`)
// =============================================================================

fn get_default_mic_endpoint(enumerator: &IMMDeviceEnumerator) -> Option<IAudioEndpointVolume> {
    unsafe {
        let device = enumerator
            .GetDefaultAudioEndpoint(eCapture, eConsole)
            .or_else(|_| enumerator.GetDefaultAudioEndpoint(eCapture, eCommunications))
            .ok()?;
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .ok()
    }
}

fn read_mic_audio(enumerator: Option<&IMMDeviceEnumerator>) -> (bool, u32, bool) {
    let Some(ep) = enumerator.and_then(get_default_mic_endpoint) else {
        return (false, 0, true);
    };
    unsafe {
        let scalar = ep.GetMasterVolumeLevelScalar().unwrap_or(0.8);
        let muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        (
            true,
            (scalar * 100.0).round().clamp(0.0, 100.0) as u32,
            muted,
        )
    }
}

fn enumerate_audio_devices(
    enumerator: &IMMDeviceEnumerator,
    flow: EDataFlow,
) -> Vec<AudioDeviceItem> {
    let mut out = Vec::new();
    unsafe {
        let default_id = enumerator
            .GetDefaultAudioEndpoint(flow, eConsole)
            .ok()
            .and_then(|d| {
                let raw = d.GetId().ok()?;
                let s = raw.to_string().ok();
                CoTaskMemFree(Some(raw.0 as *const c_void));
                s
            })
            .unwrap_or_default();

        let Ok(collection) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
            return out;
        };
        let count = collection.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(dev) = collection.Item(i) else {
                continue;
            };
            let Ok(raw_id) = dev.GetId() else {
                continue;
            };
            let id = raw_id.to_string().unwrap_or_default();
            CoTaskMemFree(Some(raw_id.0 as *const c_void));
            if id.is_empty() {
                continue;
            }

            let name = dev
                .OpenPropertyStore(STGM_READ)
                .ok()
                .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName).ok())
                .map(|pv| pv.to_string())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Audio Device".into());

            let is_default = id.eq_ignore_ascii_case(&default_id);
            out.push(AudioDeviceItem {
                id,
                name,
                is_default,
            });
        }
    }
    out.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| crate::cmp_ascii_lowercase(&a.name, &b.name))
    });
    out
}

fn set_default_audio_endpoint_native(device_id: &str) -> bool {
    let wide_id = to_wide(device_id);
    unsafe {
        let Ok(unk) =
            CoCreateInstance::<_, IUnknown>(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
        else {
            warn!("CPolicyConfigClient unavailable");
            return false;
        };
        let mut policy_ptr: *mut c_void = std::ptr::null_mut();
        let hr = (unk.vtable().QueryInterface)(unk.as_raw(), &IID_IPOLICY_CONFIG, &mut policy_ptr);
        if hr.is_err() || policy_ptr.is_null() {
            warn!("IPolicyConfig QI failed: {hr:?}");
            return false;
        }

        // IPolicyConfig::SetDefaultEndpoint(PCWSTR wszDeviceId, ERole eRole) is vtable slot 13
        type SetDefaultEndpointFn =
            unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT;
        type ReleaseFn = unsafe extern "system" fn(*mut c_void) -> u32;

        let vtbl = *(policy_ptr as *const *const usize);
        let set_default: SetDefaultEndpointFn = std::mem::transmute(*vtbl.add(13));
        let release: ReleaseFn = std::mem::transmute(*vtbl.add(2));

        let mut ok = false;
        for role in [eConsole, eMultimedia, eCommunications] {
            if set_default(policy_ptr, PCWSTR(wide_id.as_ptr()), role).is_ok() {
                ok = true;
            }
        }
        release(policy_ptr);
        ok
    }
}

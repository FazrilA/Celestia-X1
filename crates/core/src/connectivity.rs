//! Native Windows 11 Wi-Fi & Bluetooth Connectivity Backend (100% async worker thread).
//!
//! - Radio On/Off Toggle: WinRT `Windows::Devices::Radios::Radio` (works without admin!)
//! - Wi-Fi Scan / List / Connect / Disconnect: Win32 `wlanapi` (`WlanEnumInterfaces`,
//!   `WlanGetAvailableNetworkList`, `WlanConnect`, `WlanDisconnect`, `WlanScan`)
//! - Bluetooth Classic, paired BLE, cached PnP battery and one-shot audio connections.

use celestia_protocol::ipc::{BluetoothDeviceItem, WifiNetworkItem};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{info, warn};
use windows::core::{GUID, PCWSTR};
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Networking::Connectivity::NetworkInformation;
use windows::Networking::NetworkOperators::{
    NetworkOperatorTetheringManager, TetheringOperationStatus, TetheringOperationalState,
};
use windows::Win32::Devices::Bluetooth::{
    BluetoothFindDeviceClose, BluetoothFindFirstDevice, BluetoothFindNextDevice,
    BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS,
};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDevicePropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT,
    HDEVINFO, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_ContainerId;
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_ContainerId, DEVPROPKEY, DEVPROPTYPE, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_GUID,
};
use windows::Win32::Foundation::{BOOL, HANDLE};
use windows::Win32::Media::Audio::{
    eAll, IDeviceTopology, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    DEVICE_STATE_UNPLUGGED,
};
use windows::Win32::Media::KernelStreaming::{
    IKsControl, KSPROPSETID_BtAudio, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0,
    KSPROPERTY_ONESHOT_DISCONNECT, KSPROPERTY_ONESHOT_RECONNECT, KSPROPERTY_TYPE_BASICSUPPORT,
    KSPROPERTY_TYPE_GET,
};
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_infrastructure, wlan_connection_mode_discovery_unsecure,
    wlan_connection_mode_profile, WlanCloseHandle, WlanConnect, WlanDisconnect, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanScan, DOT11_SSID,
    WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_CONNECTED, WLAN_AVAILABLE_NETWORK_HAS_PROFILE,
    WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_MANUAL_HIDDEN_PROFILES, WLAN_AVAILABLE_NETWORK_LIST,
    WLAN_CONNECTION_HIDDEN_NETWORK, WLAN_CONNECTION_PARAMETERS, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    StructuredStorage::PropVariantToGUID, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
};

const BT_BATTERY_PROPERTY_KEY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};

#[derive(Debug, Clone)]
pub struct ConnectivitySnapshot {
    pub wifi_enabled: bool,
    pub wifi_connected_ssid: String,
    pub wifi_networks: Vec<WifiNetworkItem>,
    pub wifi_status: String,
    pub wifi_busy: bool,
    pub bluetooth_enabled: bool,
    pub bluetooth_supported: bool,
    pub bluetooth_connected_name: String,
    pub bluetooth_devices: Vec<BluetoothDeviceItem>,
    pub bluetooth_busy: bool,
    bluetooth_scanning: bool,
    pub bluetooth_message: String,
    pub hotspot_enabled: bool,
    pub hotspot_supported: bool,
    pub night_light_enabled: Option<bool>,
}

impl Default for ConnectivitySnapshot {
    fn default() -> Self {
        Self {
            wifi_enabled: true,
            wifi_connected_ssid: String::new(),
            wifi_networks: Vec::new(),
            wifi_status: String::new(),
            wifi_busy: false,
            bluetooth_enabled: false,
            bluetooth_supported: false,
            bluetooth_connected_name: String::new(),
            bluetooth_devices: Vec::new(),
            bluetooth_busy: false,
            bluetooth_scanning: false,
            bluetooth_message: String::new(),
            hotspot_enabled: false,
            hotspot_supported: false,
            night_light_enabled: None,
        }
    }
}

enum ConnCmd {
    RefreshAll,
    RefreshBluetooth,
    ToggleWifi,
    ScanWifi,
    ConnectWifi(String, bool, bool),
    DisconnectWifi,
    ToggleBluetooth,
    BluetoothFinished(bool, String, Option<Vec<BluetoothDeviceItem>>),
    ToggleHotspot,
    ToggleNightLight,
}

pub struct ConnectivityManager {
    tx: Sender<ConnCmd>,
    snapshot: Arc<Mutex<ConnectivitySnapshot>>,
    dirty_tx: Sender<Option<(String, String)>>,
}

impl ConnectivityManager {
    /// Starts the background connectivity worker thread.
    /// `dirty_tx` receives `Some((level, msg))` for optional toast feedback or `None` for silent state refresh.
    pub fn start(dirty_tx: Sender<Option<(String, String)>>) -> Self {
        let (tx, rx) = mpsc::channel::<ConnCmd>();
        let snapshot = Arc::new(Mutex::new(ConnectivitySnapshot::default()));
        let snap_bg = Arc::clone(&snapshot);
        let notify_bg = dirty_tx.clone();

        std::thread::spawn(move || {
            let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
            let mut bluetooth = BluetoothCache::default();

            // Initial non-blocking populate
            refresh_into(&snap_bg, &mut bluetooth);
            let _ = notify_bg.send(None);

            let mut pending: Option<WifiAttempt> = None;
            loop {
                let cmd = if let Some(attempt) = &mut pending {
                    let wait = attempt.next_poll.saturating_duration_since(Instant::now());
                    let received = if wait.is_zero() {
                        Err(mpsc::RecvTimeoutError::Timeout)
                    } else {
                        rx.recv_timeout(wait)
                    };
                    match received {
                        Ok(cmd) => cmd,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            let result = enumerate_wifi_networks();
                            let mut state = snap_bg.lock().unwrap();
                            let outcome = match result {
                                Ok((ssid, networks)) => {
                                    state.wifi_connected_ssid = ssid;
                                    state.wifi_networks = networks;
                                    attempt.outcome(&state, Instant::now())
                                }
                                Err(e) => Some(e),
                            };
                            if let Some(message) = outcome {
                                state.wifi_status = message;
                                state.wifi_busy = false;
                                pending = None;
                            } else {
                                attempt.next_poll = Instant::now() + Duration::from_millis(750);
                            }
                            drop(state);
                            let _ = notify_bg.send(None);
                            continue;
                        }
                    }
                } else if let Ok(cmd) = rx.recv() {
                    cmd
                } else {
                    break;
                };
                match cmd {
                    ConnCmd::RefreshAll => {
                        refresh_into(&snap_bg, &mut bluetooth);
                        let _ = notify_bg.send(None);
                    }
                    ConnCmd::RefreshBluetooth => {
                        if bluetooth.recent() {
                            continue;
                        }
                        let (_, supported, on) = query_radio_states();
                        refresh_bluetooth(&snap_bg, &mut bluetooth, supported, on);
                        let _ = notify_bg.send(None);
                    }
                    ConnCmd::ToggleWifi => {
                        pending = None;
                        {
                            let mut state = snap_bg.lock().unwrap();
                            state.wifi_busy = false;
                            state.wifi_status.clear();
                        }
                        let res = toggle_radio_kind(RadioKind::WiFi);
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        refresh_into(&snap_bg, &mut bluetooth);
                        match res {
                            Ok(now_on) => {
                                let msg = if now_on {
                                    "Wi-Fi dinyalakan".to_string()
                                } else {
                                    "Wi-Fi dimatikan".to_string()
                                };
                                let _ = notify_bg.send(Some(("info".into(), msg)));
                            }
                            Err(e) => {
                                warn!("Wi-Fi toggle error: {e}");
                                let _ = notify_bg.send(Some(("warning".into(), e)));
                            }
                        }
                    }
                    ConnCmd::ScanWifi => {
                        if pending.is_some() {
                            continue;
                        }
                        let result = with_wifi(|handle, guid| unsafe {
                            wlan_result(WlanScan(handle, guid, None, None, None))
                        });
                        let mut state = snap_bg.lock().unwrap();
                        match result {
                            Ok(()) => {
                                pending = Some(WifiAttempt::new(WifiAction::Scan, 4));
                                state.wifi_status = "Scanning networks...".into();
                                state.wifi_busy = true;
                            }
                            Err(e) => state.wifi_status = e,
                        }
                        drop(state);
                        let _ = notify_bg.send(None);
                    }
                    ConnCmd::ConnectWifi(..) | ConnCmd::DisconnectWifi => {
                        if pending.is_some() {
                            continue;
                        }
                        let result = if let ConnCmd::ConnectWifi(ssid, manual, open) = cmd {
                            connect_wlan_ssid(&ssid, manual, open)
                        } else {
                            with_wifi(|handle, guid| unsafe {
                                wlan_result(WlanDisconnect(handle, guid, None))?;
                                Ok((
                                    WifiAttempt::new(WifiAction::Disconnect, 10),
                                    "Disconnecting...".into(),
                                ))
                            })
                        };
                        let mut state = snap_bg.lock().unwrap();
                        match result {
                            Ok((attempt, message)) => {
                                pending = Some(attempt);
                                state.wifi_status = message;
                            }
                            Err(e) => {
                                pending = None;
                                state.wifi_status = e;
                            }
                        }
                        state.wifi_busy = pending.is_some();
                        drop(state);
                        let _ = notify_bg.send(None);
                    }
                    ConnCmd::ToggleBluetooth => {
                        let res = toggle_radio_kind(RadioKind::Bluetooth);
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        bluetooth.last_scan = None;
                        refresh_into(&snap_bg, &mut bluetooth);
                        match res {
                            Ok(now_on) => {
                                let msg = if now_on {
                                    "Bluetooth dinyalakan".to_string()
                                } else {
                                    "Bluetooth dimatikan".to_string()
                                };
                                let _ = notify_bg.send(Some(("info".into(), msg)));
                            }
                            Err(e) => {
                                warn!("Bluetooth toggle error: {e}");
                                let _ = notify_bg.send(Some(("warning".into(), e)));
                            }
                        }
                    }
                    ConnCmd::BluetoothFinished(scan, message, nearby) => {
                        if let Some(devices) = nearby {
                            bluetooth.nearby = Some((Instant::now(), devices));
                        }
                        bluetooth.last_scan = None;
                        let (_, supported, on) = query_radio_states();
                        refresh_bluetooth(&snap_bg, &mut bluetooth, supported, on);
                        let mut state = snap_bg.lock().unwrap();
                        state.finish_bluetooth(scan, if on { message } else { String::new() });
                        drop(state);
                        let _ = notify_bg.send(None);
                    }
                    ConnCmd::ToggleNightLight => {
                        let mut expected = None;
                        let result = NIGHT_LIGHT.update_state(|state| {
                            if state.is_usable() {
                                let active = !state.is_active();
                                expected = Some(active);
                                state.set_active(active);
                            }
                        });
                        let actual = query_night_light();
                        snap_bg.lock().unwrap().night_light_enabled = actual;
                        let toast = match result {
                            Ok(true) if actual == expected => None,
                            Ok(_) => Some((
                                "warning".into(),
                                "Night Light unavailable or unchanged".into(),
                            )),
                            Err(e) => Some(("warning".into(), format!("Night Light: {e}"))),
                        };
                        let _ = notify_bg.send(toast);
                    }
                    ConnCmd::ToggleHotspot => {
                        let res = toggle_hotspot_native();
                        std::thread::sleep(std::time::Duration::from_millis(350));
                        refresh_into(&snap_bg, &mut bluetooth);
                        match res {
                            Ok(now_on) => {
                                let msg = if now_on {
                                    "Mobile Hotspot dinyalakan".to_string()
                                } else {
                                    "Mobile Hotspot dimatikan".to_string()
                                };
                                let _ = notify_bg.send(Some(("info".into(), msg)));
                            }
                            Err(msg) => {
                                warn!("Hotspot toggle error: {msg}");
                                let _ = notify_bg.send(Some(("warning".into(), msg)));
                            }
                        }
                    }
                }
            }
            if initialized {
                unsafe { CoUninitialize() };
            }
        });

        Self {
            tx,
            snapshot,
            dirty_tx,
        }
    }

    pub fn latest(&self) -> ConnectivitySnapshot {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn request_refresh(&self) {
        let _ = self.tx.send(ConnCmd::RefreshAll);
    }

    pub fn refresh_bluetooth(&self) {
        let _ = self.tx.send(ConnCmd::RefreshBluetooth);
    }

    pub fn toggle_wifi(&self) {
        let _ = self.tx.send(ConnCmd::ToggleWifi);
    }

    pub fn scan_wifi(&self) {
        let _ = self.tx.send(ConnCmd::ScanWifi);
    }

    pub fn connect_wifi(&self, ssid: String, manual: bool, open: bool) {
        let _ = self.tx.send(ConnCmd::ConnectWifi(ssid, manual, open));
    }

    pub fn disconnect_wifi(&self) {
        let _ = self.tx.send(ConnCmd::DisconnectWifi);
    }

    pub fn toggle_bluetooth(&self) {
        let _ = self.tx.send(ConnCmd::ToggleBluetooth);
    }

    pub fn toggle_bluetooth_device(&self, address: String, connect: Option<bool>) {
        let snapshot = self.snapshot.clone();
        self.bluetooth_job(false, "Updating Bluetooth audio...", move || {
            let result = set_audio_connection(&snapshot, &address, connect);
            (result.unwrap_or_else(|e| e), None)
        });
    }

    pub fn scan_bluetooth(&self) {
        self.bluetooth_job(true, SCAN_PROGRESS, || {
            let mut nearby = Vec::new();
            let mut failed = false;
            for le in [false, true] {
                if discover_bluetooth(le, &mut nearby).is_err() {
                    failed = true;
                }
            }
            let message = if failed {
                "Discovery incomplete. Retry or open Bluetooth settings."
            } else {
                "Scan complete"
            };
            (message.into(), Some(nearby))
        });
    }

    pub fn pair_bluetooth(&self, address: String) {
        let snapshot = self.snapshot.clone();
        self.bluetooth_job(false, "Pairing... Check Windows for a prompt.", move || {
            let selected = snapshot
                .lock()
                .unwrap()
                .bluetooth_devices
                .iter()
                .any(|d| !d.remembered && d.connected == Some(false) && d.address == address);
            let paired = selected && pair_nearby(&address).unwrap_or(false);
            let message = if paired {
                "Device paired"
            } else {
                "Pairing failed or cancelled. Refresh or use Bluetooth settings."
            };
            (message.into(), None)
        });
    }

    // Pairing can wait for a Windows prompt. Keep the shared connectivity loop responsive.
    fn bluetooth_job(
        &self,
        scan: bool,
        progress: &str,
        job: impl FnOnce() -> (String, Option<Vec<BluetoothDeviceItem>>) + Send + 'static,
    ) {
        let mut state = self.snapshot.lock().unwrap();
        if !state.begin_bluetooth(scan, progress) {
            return;
        }
        drop(state);
        let _ = self.dirty_tx.send(None);
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
            let (message, devices) = if initialized {
                let result = job();
                unsafe { CoUninitialize() };
                result
            } else {
                ("Bluetooth service unavailable".into(), None)
            };
            let _ = tx.send(ConnCmd::BluetoothFinished(scan, message, devices));
        });
    }

    pub fn toggle_hotspot(&self) {
        let _ = self.tx.send(ConnCmd::ToggleHotspot);
    }

    pub fn toggle_night_light(&self) {
        let _ = self.tx.send(ConnCmd::ToggleNightLight);
    }

    #[allow(dead_code)]
    pub fn notify_dirty(&self) {
        let _ = self.dirty_tx.send(None);
    }
}

fn refresh_into(target: &Arc<Mutex<ConnectivitySnapshot>>, bluetooth: &mut BluetoothCache) {
    let (wifi_radio_on, bt_supported, bt_radio_on) = query_radio_states();
    let wifi = enumerate_wifi_networks();
    refresh_bluetooth(target, bluetooth, bt_supported, bt_radio_on);
    let (hotspot_supported, hotspot_enabled) = query_hotspot_state();
    let night_light_enabled = query_night_light();

    let mut guard = target.lock().unwrap();
    guard.wifi_enabled = wifi_radio_on.unwrap_or(wifi.is_ok());
    match wifi {
        Ok((ssid, networks)) if guard.wifi_enabled => {
            if !guard.wifi_busy && guard.wifi_connected_ssid != ssid {
                guard.wifi_status.clear();
            }
            guard.wifi_connected_ssid = ssid;
            guard.wifi_networks = networks;
        }
        result => {
            guard.wifi_connected_ssid.clear();
            guard.wifi_networks.clear();
            if let Err(message) = result {
                guard.wifi_status = message;
            }
        }
    }
    guard.hotspot_supported = hotspot_supported;
    guard.hotspot_enabled = hotspot_enabled;
    guard.night_light_enabled = night_light_enabled;
}

#[derive(Default)]
struct BluetoothCache {
    nearby: Option<(Instant, Vec<BluetoothDeviceItem>)>,
    last_scan: Option<Instant>,
    battery_time: Option<Instant>,
    connected: HashSet<String>,
    batteries: HashMap<String, Option<u8>>,
}

impl BluetoothCache {
    fn recent(&self) -> bool {
        self.last_scan
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
    }
}

fn refresh_bluetooth(
    target: &Mutex<ConnectivitySnapshot>,
    cache: &mut BluetoothCache,
    supported: bool,
    on: bool,
) {
    if cache.recent() {
        let state = target.lock().unwrap();
        if (state.bluetooth_supported, state.bluetooth_enabled) == (supported, on) {
            return;
        }
    }
    let devices = if supported && on {
        enumerate_bluetooth_devices(cache)
    } else {
        *cache = BluetoothCache::default();
        Vec::new()
    };
    cache.last_scan = Some(Instant::now());
    let mut state = target.lock().unwrap();
    state.bluetooth_supported = supported;
    state.bluetooth_enabled = on;
    if !on {
        state.bluetooth_message.clear();
    }
    state.bluetooth_connected_name = devices
        .iter()
        .find(|d| d.connected == Some(true))
        .map(|d| d.name.clone())
        .unwrap_or_default();
    state.bluetooth_devices = devices;
}

static NIGHT_LIGHT: std::sync::LazyLock<win_nightlight_lib::Nightlight> =
    std::sync::LazyLock::new(win_nightlight_lib::Nightlight::new);

fn query_night_light() -> Option<bool> {
    let state = NIGHT_LIGHT.read_state().ok()?;
    state.is_usable().then(|| state.is_active())
}

fn query_hotspot_state() -> (bool, bool) {
    let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() else {
        return (false, false);
    };
    let Ok(mgr) = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile) else {
        return (false, false);
    };
    let is_on = mgr
        .TetheringOperationalState()
        .map(|st| st == TetheringOperationalState::On)
        .unwrap_or(false);
    (true, is_on)
}

fn toggle_hotspot_native() -> Result<bool, String> {
    let profile = NetworkInformation::GetInternetConnectionProfile()
        .map_err(|_| "Tidak ada koneksi internet aktif untuk Hotspot".to_string())?;
    let mgr = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)
        .map_err(|e| format!("Hotspot tidak didukung di adapter ini: {e}"))?;
    let state = mgr.TetheringOperationalState().map_err(|e| e.to_string())?;
    let result = if state == TetheringOperationalState::On {
        mgr.StopTetheringAsync()
    } else if state == TetheringOperationalState::Off {
        mgr.StartTetheringAsync()
    } else {
        return Err("Hotspot belum siap".into());
    }
    .and_then(|operation| operation.get())
    .map_err(|e| format!("Hotspot: {e}"))?;
    let status = result.Status().map_err(|e| e.to_string())?;
    if status != TetheringOperationStatus::Success {
        let detail = result.AdditionalErrorMessage().unwrap_or_default();
        return Err(format!("Hotspot ({}): {detail}", status.0));
    }
    Ok(state == TetheringOperationalState::Off)
}

fn query_radio_states() -> (Option<bool>, bool, bool) {
    let mut wifi_on: Option<bool> = None;
    let mut bt_supported = false;
    let mut bt_on = false;

    if let Ok(op) = Radio::GetRadiosAsync() {
        if let Ok(radios) = op.get() {
            let count = radios.Size().unwrap_or(0);
            for i in 0..count {
                if let Ok(r) = radios.GetAt(i) {
                    let kind = r.Kind().ok();
                    let state = r.State().ok();
                    if kind == Some(RadioKind::WiFi) {
                        wifi_on = Some(state == Some(RadioState::On));
                    } else if kind == Some(RadioKind::Bluetooth) {
                        bt_supported = true;
                        bt_on = state == Some(RadioState::On);
                    }
                }
            }
        }
    }
    (wifi_on, bt_supported, bt_on)
}

fn toggle_radio_kind(target_kind: RadioKind) -> Result<bool, String> {
    let op = Radio::GetRadiosAsync().map_err(|e| format!("Radio API tidak tersedia: {e}"))?;
    let radios = op
        .get()
        .map_err(|e| format!("Gagal membaca daftar radio: {e}"))?;
    let count = radios.Size().unwrap_or(0);
    for i in 0..count {
        if let Ok(r) = radios.GetAt(i) {
            if r.Kind().ok() == Some(target_kind) {
                let is_on = r.State().ok() == Some(RadioState::On);
                let next_state = if is_on {
                    RadioState::Off
                } else {
                    RadioState::On
                };
                let set_op = r
                    .SetStateAsync(next_state)
                    .map_err(|e| format!("Gagal mengubah status radio: {e}"))?;
                let _ = set_op.get();
                info!("Toggled radio {:?} -> {:?}", target_kind, next_state);
                return Ok(!is_on);
            }
        }
    }
    Err("Adapter radio tidak ditemukan di perangkat ini".into())
}

enum WifiAction {
    Scan,
    Connect(String, bool),
    Disconnect,
}

struct WifiAttempt {
    action: WifiAction,
    deadline: Instant,
    next_poll: Instant,
}

impl WifiAttempt {
    fn new(action: WifiAction, seconds: u64) -> Self {
        Self {
            action,
            deadline: Instant::now() + Duration::from_secs(seconds),
            next_poll: Instant::now() + Duration::from_millis(750),
        }
    }

    fn outcome(&self, state: &ConnectivitySnapshot, now: Instant) -> Option<String> {
        match &self.action {
            WifiAction::Scan if now >= self.deadline => Some(String::new()),
            WifiAction::Connect(ssid, open)
                if state
                    .wifi_networks
                    .iter()
                    .any(|n| n.connected && n.ssid == *ssid && n.secured != *open) =>
            {
                Some(format!("Connected to {ssid}"))
            }
            WifiAction::Disconnect if state.wifi_connected_ssid.is_empty() => {
                Some("Disconnected".into())
            }
            _ if now >= self.deadline => Some("Timed out. Check Wi-Fi settings or retry.".into()),
            _ => None,
        }
    }
}

fn wlan_result(code: u32) -> Result<(), String> {
    match code {
        0 => Ok(()),
        5 => Err("Wi-Fi access denied. Check Windows location permissions.".into()),
        _ => Err(format!("Wi-Fi request failed (Windows error {code}).")),
    }
}

fn with_wifi<T>(run: impl FnOnce(HANDLE, &GUID) -> Result<T, String>) -> Result<T, String> {
    unsafe {
        let mut negotiated = 0u32;
        let mut handle = HANDLE::default();
        wlan_result(WlanOpenHandle(2, None, &mut negotiated, &mut handle))?;

        let mut iface_list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let result =
            wlan_result(WlanEnumInterfaces(handle, None, &mut iface_list_ptr)).and_then(|_| {
                let list = iface_list_ptr.as_ref().ok_or("No Wi-Fi adapter found.")?;
                let guid = (list.dwNumberOfItems > 0).then(|| list.InterfaceInfo[0].InterfaceGuid);
                WlanFreeMemory(iface_list_ptr.cast());
                run(handle, &guid.ok_or("No Wi-Fi adapter found.")?)
            });
        let _ = WlanCloseHandle(handle, None);
        result
    }
}

fn wifi_networks(
    handle: HANDLE,
    guid: &GUID,
    flags: u32,
) -> Result<Vec<WLAN_AVAILABLE_NETWORK>, String> {
    unsafe {
        let mut ptr: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        wlan_result(WlanGetAvailableNetworkList(
            handle, guid, flags, None, &mut ptr,
        ))?;
        let list = ptr.as_ref().ok_or("Could not read Wi-Fi networks.")?;
        let rows = std::slice::from_raw_parts(list.Network.as_ptr(), list.dwNumberOfItems as usize)
            .to_vec();
        WlanFreeMemory(ptr.cast());
        Ok(rows)
    }
}

fn network_ssid(net: &WLAN_AVAILABLE_NETWORK) -> Option<&str> {
    let bytes = net
        .dot11Ssid
        .ucSSID
        .get(..net.dot11Ssid.uSSIDLength as usize)?;
    std::str::from_utf8(bytes)
        .ok()
        .filter(|s| !s.is_empty() && !s.contains('\0'))
}

fn enumerate_wifi_networks() -> Result<(String, Vec<WifiNetworkItem>), String> {
    with_wifi(|handle, guid| {
        let mut connected_ssid = String::new();
        let mut by_ssid: HashMap<(String, bool), WifiNetworkItem> = HashMap::new();
        for net in wifi_networks(handle, guid, 0)? {
            let Some(name) = network_ssid(&net) else {
                continue;
            };
            let ssid = name.to_owned();
            let connected = net.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0;
            let has_profile = net.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0;
            let secured = net.bSecurityEnabled.as_bool();
            let signal = net.wlanSignalQuality.min(100);
            if connected {
                connected_ssid = ssid.clone();
            }
            let row = by_ssid
                .entry((ssid.clone(), secured))
                .or_insert(WifiNetworkItem {
                    ssid,
                    signal_percent: signal,
                    secured,
                    connected,
                    has_profile,
                });
            row.connected |= connected;
            row.has_profile |= has_profile;
            row.signal_percent = row.signal_percent.max(signal);
        }

        let mut list: Vec<WifiNetworkItem> = by_ssid.into_values().collect();
        list.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| b.has_profile.cmp(&a.has_profile))
                .then_with(|| b.signal_percent.cmp(&a.signal_percent))
                .then_with(|| crate::cmp_ascii_lowercase(&a.ssid, &b.ssid))
        });
        Ok((connected_ssid, list))
    })
}

#[derive(Debug, PartialEq)]
enum WifiRoute<'a> {
    Saved(&'a [u16]),
    Open,
}

fn wifi_route<'a>(
    networks: &'a [WLAN_AVAILABLE_NETWORK],
    ssid: &str,
    manual: bool,
    open: bool,
) -> Result<WifiRoute<'a>, String> {
    let mut found = false;
    for net in networks.iter().filter(|n| network_ssid(n) == Some(ssid)) {
        if net.bSecurityEnabled.as_bool() == open {
            continue;
        }
        found = true;
        if net.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0 {
            return Err("Already connected.".into());
        }
        if net.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0
            && net.strProfileName[0] != 0
            && net.strProfileName.contains(&0)
        {
            return Ok(WifiRoute::Saved(&net.strProfileName));
        }
    }
    if !found && (!manual || networks.iter().any(|n| network_ssid(n) == Some(ssid))) {
        return Err("Network unavailable or security changed. Refresh and try again.".into());
    }
    if open {
        Ok(WifiRoute::Open)
    } else {
        Err("No saved profile. Enter the Wi-Fi password and retry.".into())
    }
}

fn connect_wlan_ssid(
    ssid: &str,
    manual: bool,
    open: bool,
) -> Result<(WifiAttempt, String), String> {
    validate_wifi_ssid(ssid)?;
    with_wifi(|handle, guid| unsafe {
        let flags = if manual {
            WLAN_AVAILABLE_NETWORK_INCLUDE_ALL_MANUAL_HIDDEN_PROFILES
        } else {
            0
        };
        let networks = wifi_networks(handle, guid, flags)?;
        let mut name = DOT11_SSID::default();
        let mut params = WLAN_CONNECTION_PARAMETERS {
            dot11BssType: dot11_BSS_type_infrastructure,
            ..Default::default()
        };
        let action = WifiAction::Connect(ssid.into(), open);
        match wifi_route(&networks, ssid, manual, open)? {
            WifiRoute::Saved(profile) => {
                params.wlanConnectionMode = wlan_connection_mode_profile;
                params.strProfile = PCWSTR(profile.as_ptr());
            }
            WifiRoute::Open => {
                name.uSSIDLength = ssid.len() as u32;
                name.ucSSID[..ssid.len()].copy_from_slice(ssid.as_bytes());
                params.wlanConnectionMode = wlan_connection_mode_discovery_unsecure;
                params.pDot11Ssid = &mut name;
                if manual {
                    params.dwFlags = WLAN_CONNECTION_HIDDEN_NETWORK;
                }
            }
        }
        wlan_result(WlanConnect(handle, guid, &params, None))?;
        Ok((
            WifiAttempt::new(action, 25),
            format!("Connecting to {ssid}..."),
        ))
    })
}

fn validate_wifi_ssid(ssid: &str) -> Result<(), String> {
    if ssid.trim().is_empty() || ssid.len() > 32 || ssid.contains('\0') {
        return Err("Enter a network name of 1 to 32 UTF-8 bytes.".into());
    }
    Ok(())
}

fn format_bt_address(raw: u64) -> String {
    format!(
        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
        (raw >> 40) & 0xFF,
        (raw >> 32) & 0xFF,
        (raw >> 24) & 0xFF,
        (raw >> 16) & 0xFF,
        (raw >> 8) & 0xFF,
        raw & 0xFF
    )
}

fn classify_bt_device(cod: u32) -> &'static str {
    let major = (cod >> 8) & 0x1F;
    match major {
        0x04 => "audio",
        0x02 => "phone",
        0x05 => {
            let peripheral_type = (cod >> 6) & 0x03;
            let minor = (cod >> 2) & 0x0F;
            match (peripheral_type, minor) {
                (_, 1 | 2) => "gamepad",
                (1, _) => "keyboard",
                (2, _) => "mouse",
                _ => "device",
            }
        }
        _ => "device",
    }
}

fn classify_ble_appearance(appearance: u16) -> &'static str {
    match appearance {
        0x0040 => "phone",
        0x03C1 => "keyboard",
        0x03C2 => "mouse",
        0x03C3 | 0x03C4 => "gamepad",
        _ => "device",
    }
}

fn merge_bluetooth_device(devices: &mut Vec<BluetoothDeviceItem>, incoming: BluetoothDeviceItem) {
    if let Some(existing) = devices
        .iter_mut()
        .find(|device| device.address == incoming.address)
    {
        existing.connected = existing.connected.max(incoming.connected);
        existing.remembered |= incoming.remembered;
        existing.can_toggle |= incoming.can_toggle;
        if existing.kind == "device" && incoming.kind != "device" {
            existing.kind = incoming.kind;
        }
    } else {
        devices.push(incoming);
    }
}

fn bluetooth_address_from_pnp_id(instance_id: &str) -> Option<String> {
    let upper = instance_id.to_ascii_uppercase();
    for prefix in ["BTHENUM\\DEV_", "BTHLE\\DEV_"] {
        let Some(rest) = upper.strip_prefix(prefix) else {
            continue;
        };
        let address = rest.split(['\\', '&']).next()?;
        if address.len() == 12 && address.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(format_bt_address(u64::from_str_radix(address, 16).ok()?));
        }
    }
    None
}

fn cached_bt_battery_percent(
    device_info_set: HDEVINFO,
    device_info: &SP_DEVINFO_DATA,
) -> Option<u8> {
    unsafe {
        let mut property_type = DEVPROPTYPE::default();
        let mut value = [0u8; 1];
        SetupDiGetDevicePropertyW(
            device_info_set,
            device_info,
            &BT_BATTERY_PROPERTY_KEY,
            &mut property_type,
            Some(&mut value),
            None,
            0,
        )
        .ok()?;
        if property_type != DEVPROP_TYPE_BYTE {
            return None;
        }
        (value[0] <= 100).then_some(value[0])
    }
}

fn record_bt_battery_percent(
    values: &mut HashMap<String, Option<u8>>,
    address: String,
    percent: u8,
) {
    use std::collections::hash_map::Entry;
    match values.entry(address) {
        Entry::Vacant(entry) => {
            entry.insert(Some(percent));
        }
        Entry::Occupied(mut entry) if entry.get().is_some_and(|old| old != percent) => {
            entry.insert(None);
        }
        Entry::Occupied(_) => {}
    }
}

fn bluetooth_containers(
    devices: &[BluetoothDeviceItem],
    mut battery_cache: Option<&mut BluetoothCache>,
) -> HashMap<GUID, String> {
    if devices.is_empty() {
        return HashMap::new();
    }
    let mut containers = HashMap::new();
    let mut service_values = Vec::new();
    let read_services = battery_cache
        .as_ref()
        .is_some_and(|c| !c.connected.is_empty());
    let ble_services = windows::core::w!("BTHLEDEVICE");
    for bus in [
        windows::core::w!("BTHENUM"),
        windows::core::w!("BTHLE"),
        ble_services,
    ] {
        if bus == ble_services && !read_services {
            continue;
        }
        let Ok(device_info_set) =
            (unsafe { SetupDiGetClassDevsW(None, bus, None, DIGCF_ALLCLASSES | DIGCF_PRESENT) })
        else {
            continue;
        };
        let mut index = 0u32;
        loop {
            let mut device_info = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if unsafe { SetupDiEnumDeviceInfo(device_info_set, index, &mut device_info) }.is_err() {
                break;
            }
            index = index.saturating_add(1);

            let mut instance_id = [0u16; 512];
            if unsafe {
                SetupDiGetDeviceInstanceIdW(
                    device_info_set,
                    &device_info,
                    Some(&mut instance_id),
                    None,
                )
            }
            .is_err()
            {
                continue;
            }
            let end = instance_id
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(instance_id.len());
            let instance_id = String::from_utf16_lossy(&instance_id[..end]);
            let address = bluetooth_address_from_pnp_id(&instance_id);
            if let Some(addr) = &address {
                if !devices.iter().any(|d| d.address == *addr) {
                    continue;
                }
                if let Some(cache) = battery_cache
                    .as_deref_mut()
                    .filter(|c| c.connected.contains(addr))
                {
                    if let Some(percent) = cached_bt_battery_percent(device_info_set, &device_info)
                    {
                        record_bt_battery_percent(&mut cache.batteries, addr.clone(), percent);
                    }
                }
            } else if !read_services {
                continue;
            }
            let mut bytes = [0u8; 16];
            let mut ty = DEVPROPTYPE::default();
            if unsafe {
                SetupDiGetDevicePropertyW(
                    device_info_set,
                    &device_info,
                    &DEVPKEY_Device_ContainerId,
                    &mut ty,
                    Some(&mut bytes),
                    None,
                    0,
                )
            }
            .is_ok()
                && ty == DEVPROP_TYPE_GUID
            {
                let container = unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<GUID>()) };
                if container != GUID::zeroed()
                    && container != GUID::from_u128(0x00000000_0000_0000_ffff_ffffffffffff)
                {
                    let Some(address) = address else {
                        // Some drivers publish the battery only on a child service node.
                        service_values.push((container, device_info));
                        continue;
                    };
                    containers
                        .entry(container)
                        .and_modify(|old: &mut String| {
                            if *old != address {
                                old.clear();
                            }
                        })
                        .or_insert(address);
                }
            }
        }
        for (container, service) in service_values.drain(..) {
            let Some(address) = containers.get(&container) else {
                continue;
            };
            let Some(cache) = battery_cache
                .as_deref_mut()
                .filter(|c| c.connected.contains(address))
            else {
                continue;
            };
            if let Some(percent) = cached_bt_battery_percent(device_info_set, &service) {
                record_bt_battery_percent(&mut cache.batteries, address.clone(), percent);
            }
        }
        let _ = unsafe { SetupDiDestroyDeviceInfoList(device_info_set) };
    }
    containers.retain(|_, address| !address.is_empty());
    containers
}

fn enumerate_paired_ble_devices() -> Vec<BluetoothDeviceItem> {
    let Ok(selector) = BluetoothLEDevice::GetDeviceSelectorFromPairingState(true) else {
        return Vec::new();
    };
    let Ok(devices) = DeviceInformation::FindAllAsyncAqsFilter(&selector).and_then(|op| op.get())
    else {
        return Vec::new();
    };
    let Ok(count) = devices.Size() else {
        return Vec::new();
    };

    let mut paired = Vec::new();
    for index in 0..count {
        let Ok(info) = devices.GetAt(index) else {
            continue;
        };
        let (Ok(id), Ok(info_name)) = (info.Id(), info.Name()) else {
            continue;
        };
        let Ok(device) = BluetoothLEDevice::FromIdAsync(&id).and_then(|op| op.get()) else {
            continue;
        };
        let address = device.BluetoothAddress().unwrap_or_default();
        let name = if info_name.is_empty() {
            device
                .Name()
                .map(|name| name.to_string_lossy())
                .unwrap_or_default()
        } else {
            info_name.to_string_lossy()
        };
        let entry = if address == 0 || name.trim().is_empty() {
            None
        } else {
            Some(BluetoothDeviceItem {
                address: format_bt_address(address),
                name: name.trim().to_string(),
                connected: device
                    .ConnectionStatus()
                    .ok()
                    .map(|state| state == BluetoothConnectionStatus::Connected),
                remembered: true,
                kind: device
                    .Appearance()
                    .ok()
                    .and_then(|appearance| appearance.RawValue().ok())
                    .map(classify_ble_appearance)
                    .unwrap_or("device")
                    .to_string(),
                battery_percent: None,
                can_toggle: false,
            })
        };
        let _ = device.Close();
        if let Some(entry) = entry {
            merge_bluetooth_device(&mut paired, entry);
        }
    }
    paired
}

fn classic_devices() -> Vec<BluetoothDeviceItem> {
    let mut devices = Vec::new();
    unsafe {
        let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
            fReturnAuthenticated: BOOL(1),
            fReturnRemembered: BOOL(1),
            fReturnUnknown: BOOL(0),
            fReturnConnected: BOOL(1),
            fIssueInquiry: BOOL(0),
            cTimeoutMultiplier: 1,
            hRadio: HANDLE::default(),
        };
        let mut info = BLUETOOTH_DEVICE_INFO {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };

        let Ok(hfind) = BluetoothFindFirstDevice(&params, &mut info) else {
            return devices;
        };

        loop {
            let end = info
                .szName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szName.len());
            let name = String::from_utf16_lossy(&info.szName[..end])
                .trim()
                .to_string();
            let raw_addr = info.Address.Anonymous.ullLong;
            let address = format_bt_address(raw_addr);
            if !name.is_empty() && raw_addr != 0 {
                merge_bluetooth_device(
                    &mut devices,
                    BluetoothDeviceItem {
                        address,
                        name,
                        connected: Some(info.fConnected.as_bool()),
                        remembered: info.fRemembered.as_bool() || info.fAuthenticated.as_bool(),
                        kind: classify_bt_device(info.ulClassofDevice).to_string(),
                        battery_percent: None,
                        can_toggle: false,
                    },
                );
            }

            info = BLUETOOTH_DEVICE_INFO {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                ..Default::default()
            };
            if BluetoothFindNextDevice(hfind, &mut info).is_err() {
                break;
            }
        }

        let _ = BluetoothFindDeviceClose(hfind);
    }
    devices
}

fn discover_bluetooth(
    le: bool,
    nearby: &mut Vec<BluetoothDeviceItem>,
) -> windows::core::Result<()> {
    use windows::core::{Interface, HSTRING};
    use windows::Foundation::{Collections::IIterable, IPropertyValue};
    let selector = if le {
        BluetoothLEDevice::GetDeviceSelectorFromPairingState(false)?
    } else {
        windows::Devices::Bluetooth::BluetoothDevice::GetDeviceSelectorFromPairingState(false)?
    };
    let key = HSTRING::from("System.Devices.Aep.DeviceAddress");
    let props = IIterable::<HSTRING>::try_from(vec![key.clone()])?;
    let found = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &selector,
        &props,
        windows::Devices::Enumeration::DeviceInformationKind::AssociationEndpoint,
    )?
    .get()?;
    for info in found {
        let Ok(pairing) = info.Pairing() else {
            continue;
        };
        if !pairing.CanPair().unwrap_or(false) || pairing.IsPaired().unwrap_or(true) {
            continue;
        }
        let Ok(value) = info
            .Properties()
            .and_then(|p| p.Lookup(&key))
            .and_then(|v| v.cast::<IPropertyValue>())
            .and_then(|v| v.GetString())
        else {
            continue;
        };
        let hex = value.to_string_lossy().replace([':', '-'], "");
        let Ok(raw) = u64::from_str_radix(&hex, 16) else {
            continue;
        };
        if raw == 0 || hex.len() != 12 {
            continue;
        }
        let address = format_bt_address(raw);
        let name = info.Name().unwrap_or_default().to_string_lossy();
        merge_bluetooth_device(
            nearby,
            BluetoothDeviceItem {
                name: if name.trim().is_empty() {
                    address.clone()
                } else {
                    name
                },
                address,
                remembered: false,
                connected: Some(false),
                kind: "device".into(),
                battery_percent: None,
                can_toggle: false,
            },
        );
    }
    Ok(())
}

fn pair_nearby(address: &str) -> windows::core::Result<bool> {
    use windows::Devices::Enumeration::DevicePairingResultStatus;
    let Ok(raw) = u64::from_str_radix(&address.replace(':', ""), 16) else {
        return Ok(false);
    };
    for selector in [
        windows::Devices::Bluetooth::BluetoothDevice::GetDeviceSelectorFromBluetoothAddress(raw),
        BluetoothLEDevice::GetDeviceSelectorFromBluetoothAddress(raw),
    ] {
        let Ok(found) = selector
            .and_then(|s| DeviceInformation::FindAllAsyncAqsFilter(&s))
            .and_then(|op| op.get())
        else {
            continue;
        };
        for info in found {
            let pairing = info.Pairing()?;
            if pairing.IsPaired()? {
                return Ok(true);
            }
            if pairing.CanPair()? {
                let status = pairing.PairAsync()?.get()?.Status()?;
                return Ok(status == DevicePairingResultStatus::Paired
                    || status == DevicePairingResultStatus::AlreadyPaired);
            }
        }
    }
    Ok(false)
}

fn merge_ble_inventory(devices: &mut Vec<BluetoothDeviceItem>, ble: Vec<BluetoothDeviceItem>) {
    for mut device in ble {
        // A companion BLE link can stay connected after the Classic audio link closes.
        if let Some(audio) = devices
            .iter()
            .find(|d| d.address == device.address && d.kind == "audio")
        {
            device.connected = audio.connected;
        }
        merge_bluetooth_device(devices, device);
    }
}

fn enumerate_bluetooth_devices(cache: &mut BluetoothCache) -> Vec<BluetoothDeviceItem> {
    let mut devices = classic_devices();
    let classic_count = devices.len();
    merge_ble_inventory(&mut devices, enumerate_paired_ble_devices());
    let connected: HashSet<String> = devices
        .iter()
        .filter(|device| device.connected == Some(true))
        .map(|device| device.address.clone())
        .collect();
    let refresh = connected != cache.connected
        || cache
            .battery_time
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(60));
    if refresh {
        cache.connected = connected;
        cache.batteries.clear();
        cache.battery_time = Some(Instant::now());
    }
    // BLE-only inventories need SetupAPI only to refresh connected devices' batteries.
    let audio = if classic_count > 0 {
        let containers = bluetooth_containers(&devices, refresh.then_some(&mut *cache));
        audio_filters(&containers)
    } else {
        if refresh && !cache.connected.is_empty() {
            bluetooth_containers(&devices, Some(cache));
        }
        Vec::new()
    };
    for (index, device) in devices.iter_mut().enumerate() {
        device.battery_percent = cache.batteries.get(&device.address).copied().flatten();
        device.can_toggle = index < classic_count
            && device.connected.is_some_and(|connected| {
                audio.iter().any(|(addr, control)| {
                    *addr == device.address && audio_request(control, !connected, true)
                })
            });
        if device.can_toggle {
            device.kind = "audio".into();
        }
    }
    if let Some((time, nearby)) = &mut cache.nearby {
        nearby.retain(|item| {
            time.elapsed() < Duration::from_secs(60)
                && !devices.iter().any(|d| d.address == item.address)
        });
        devices.extend(nearby.iter().cloned());
    }
    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| crate::cmp_ascii_lowercase(&a.name, &b.name))
    });
    devices
}

fn audio_filters(containers: &HashMap<GUID, String>) -> Vec<(String, IKsControl)> {
    let mut filters = Vec::new();
    if containers.is_empty() {
        return filters;
    }
    unsafe {
        let Ok(mm) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return filters;
        };
        let states = windows::Win32::Media::Audio::DEVICE_STATE(
            DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0,
        );
        let Ok(endpoints) = mm.EnumAudioEndpoints(eAll, states) else {
            return filters;
        };
        let mut seen = HashSet::new();
        for i in 0..endpoints.GetCount().unwrap_or(0) {
            let Ok(endpoint) = endpoints.Item(i) else {
                continue;
            };
            let Ok(container) = endpoint
                .OpenPropertyStore(STGM_READ)
                .and_then(|props| props.GetValue(&PKEY_Device_ContainerId))
                .and_then(|v| PropVariantToGUID(&v))
            else {
                continue;
            };
            let Some(address) = containers.get(&container) else {
                continue;
            };
            let Ok(id) = endpoint
                .Activate::<IDeviceTopology>(CLSCTX_ALL, None)
                .and_then(|t| t.GetConnector(0))
                .and_then(|c| c.GetDeviceIdConnectedTo())
            else {
                continue;
            };
            let key = id.to_string();
            CoTaskMemFree(Some(id.0.cast()));
            let Ok(key) = key else {
                continue;
            };
            if !seen.insert(key.clone()) {
                continue;
            }
            if let Ok(control) = mm
                .GetDevice(&windows::core::HSTRING::from(key))
                .and_then(|d| d.Activate::<IKsControl>(CLSCTX_ALL, None))
            {
                filters.push((address.clone(), control));
            }
        }
    }
    filters
}

// A GET on a one-shot property changes the connection. Inventory must only query support.
fn audio_request(control: &IKsControl, connect: bool, probe: bool) -> bool {
    let action = if connect {
        KSPROPERTY_ONESHOT_RECONNECT
    } else {
        KSPROPERTY_ONESHOT_DISCONNECT
    };
    let property = KSIDENTIFIER {
        Anonymous: KSIDENTIFIER_0 {
            Anonymous: KSIDENTIFIER_0_0 {
                Set: KSPROPSETID_BtAudio,
                Id: action.0 as u32,
                Flags: if probe {
                    KSPROPERTY_TYPE_BASICSUPPORT
                } else {
                    KSPROPERTY_TYPE_GET
                },
            },
        },
    };
    let size = std::mem::size_of_val(&property) as u32;
    let mut returned = 0;
    unsafe {
        if probe {
            let mut access = 0u32;
            control
                .KsProperty(
                    &property,
                    size,
                    (&mut access as *mut u32).cast(),
                    4,
                    &mut returned,
                )
                .is_ok()
                && returned >= 4
                && access & KSPROPERTY_TYPE_GET != 0
        } else {
            control
                .KsProperty(&property, size, std::ptr::null_mut(), 0, &mut returned)
                .is_ok()
        }
    }
}

fn set_audio_connection(
    snapshot: &Mutex<ConnectivitySnapshot>,
    address: &str,
    connect: Option<bool>,
) -> Result<String, String> {
    let devices = snapshot.lock().unwrap().bluetooth_devices.clone();
    let device = devices
        .iter()
        .find(|d| d.can_toggle && d.address == address)
        .ok_or("Bluetooth audio device unavailable. Refresh and retry.")?;
    let connected = device.connected.ok_or("Bluetooth status unavailable")?;
    let connect = connect.unwrap_or(!connected);
    if connect == connected {
        return Ok(if connect {
            "Already connected"
        } else {
            "Already disconnected"
        }
        .into());
    }
    let current = classic_devices();
    let selected = current
        .iter()
        .find(|d| d.address == address)
        .ok_or("Bluetooth audio device unavailable. Refresh and retry.")?;
    if selected.connected == Some(connect) {
        return Ok(if connect {
            "Already connected"
        } else {
            "Already disconnected"
        }
        .into());
    }
    let mut accepted = false;
    for (addr, control) in audio_filters(&bluetooth_containers(&current, None)) {
        if addr == address && audio_request(&control, connect, true) {
            accepted |= audio_request(&control, connect, false);
        }
    }
    if !accepted {
        return Err("Windows rejected the audio request. Try Bluetooth settings.".into());
    }
    for _ in 0..16 {
        std::thread::sleep(Duration::from_millis(500));
        let observed = classic_devices();
        let Some(device) = observed.iter().find(|d| d.address == address) else {
            return Err("Bluetooth device disappeared. Refresh and retry.".into());
        };
        if device.connected == Some(connect) {
            let action = if connect { "Connected" } else { "Disconnected" };
            return Ok(format!("{action}: {}", device.name));
        }
    }
    Err("Windows did not confirm the audio change. Retry or open Bluetooth settings.".into())
}

const SCAN_PROGRESS: &str = "Searching for nearby devices...";

impl ConnectivitySnapshot {
    fn begin_bluetooth(&mut self, scan: bool, progress: &str) -> bool {
        if !self.bluetooth_enabled || self.bluetooth_busy || (scan && self.bluetooth_scanning) {
            return false;
        }
        self.bluetooth_scanning |= scan;
        self.bluetooth_busy = !scan;
        self.bluetooth_message = progress.into();
        true
    }

    fn finish_bluetooth(&mut self, scan: bool, message: String) {
        if scan {
            self.bluetooth_scanning = false;
            // A late discovery must not overwrite a device action or its result.
            if self.bluetooth_message != SCAN_PROGRESS {
                return;
            }
        } else {
            self.bluetooth_busy = false;
        }
        self.bluetooth_message = message;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_allows_one_device_action_and_preserves_feedback() {
        let mut state = ConnectivitySnapshot {
            bluetooth_enabled: true,
            ..Default::default()
        };
        assert!(state.begin_bluetooth(true, SCAN_PROGRESS));
        assert!(!state.bluetooth_busy);
        assert!(!state.begin_bluetooth(true, SCAN_PROGRESS));
        assert!(state.begin_bluetooth(false, "Pairing"));
        assert!(!state.begin_bluetooth(false, "Disconnect"));
        state.finish_bluetooth(true, "Found".into());
        assert!(state.bluetooth_busy);
        assert_eq!(state.bluetooth_message, "Pairing");
        state.finish_bluetooth(false, "Paired".into());
        assert!(state.begin_bluetooth(false, "Disconnect"));
    }

    #[test]
    fn wifi_manual_requires_explicit_open_and_valid_ssid() {
        for invalid in ["", "   ", "a\0b", &"\u{e9}".repeat(17)] {
            assert!(validate_wifi_ssid(invalid).is_err());
        }
        assert!(validate_wifi_ssid(&"\u{e9}".repeat(16)).is_ok());
        assert!(wifi_route(&[], "absent", false, true).is_err());
        assert_eq!(wifi_route(&[], "hidden", true, true), Ok(WifiRoute::Open));
        assert!(wifi_route(&[], "hidden", true, false).is_err());
    }

    #[test]
    fn wifi_matches_exact_ssid_and_security_before_using_profile() {
        let mut net = WLAN_AVAILABLE_NETWORK::default();
        net.dot11Ssid.ucSSID[..3].copy_from_slice(b" x ");
        net.dot11Ssid.uSSIDLength = 3;
        assert_eq!(wifi_route(&[net], " x ", false, true), Ok(WifiRoute::Open));
        net.bSecurityEnabled = BOOL(1);
        assert!(wifi_route(&[net], "x", false, false).is_err());
        assert!(wifi_route(&[net], " x ", true, true).is_err());
        assert!(wifi_route(&[net], " x ", false, false).is_err());
        net.dwFlags = WLAN_AVAILABLE_NETWORK_HAS_PROFILE;
        net.strProfileName[0] = 65;
        assert_eq!(
            wifi_route(&[net], " x ", false, false),
            Ok(WifiRoute::Saved(&net.strProfileName))
        );
        net.dwFlags |= WLAN_AVAILABLE_NETWORK_CONNECTED;
        assert!(wifi_route(&[net], " x ", false, false).is_err());
    }

    #[test]
    fn wifi_waits_for_confirmed_network_and_times_out() {
        let attempt = WifiAttempt::new(WifiAction::Connect("home".into(), false), 25);
        let mut state = ConnectivitySnapshot::default();
        state.wifi_networks.push(WifiNetworkItem {
            ssid: "home".into(),
            connected: true,
            secured: false,
            has_profile: false,
            signal_percent: 90,
        });
        assert_eq!(attempt.outcome(&state, Instant::now()), None);
        assert!(attempt
            .outcome(&state, attempt.deadline)
            .unwrap()
            .contains("Timed out"));
        state.wifi_networks[0].secured = true;
        assert_eq!(
            attempt.outcome(&state, Instant::now()),
            Some("Connected to home".into())
        );
    }

    #[test]
    fn bluetooth_pnp_ids_resolve_only_explicit_device_addresses() {
        assert_eq!(
            bluetooth_address_from_pnp_id(r"USB\BTHLE\DEV_A1B2C3D4E5F6"),
            None
        );
        assert_eq!(
            bluetooth_address_from_pnp_id(r"BTHLE\DEV_A1B2C3D4E5F60"),
            None
        );
        assert_eq!(
            bluetooth_address_from_pnp_id(r"BTHLE\DEV_A1B2C3D4E5F6\7&abc"),
            Some("A1:B2:C3:D4:E5:F6".into())
        );
        assert_eq!(
            bluetooth_address_from_pnp_id(r"BTHENUM\DEV_001122AABBCC&VID_1234"),
            Some("00:11:22:AA:BB:CC".into())
        );
        assert_eq!(
            bluetooth_address_from_pnp_id(r"BTHLE\{device-guid}\7"),
            None
        );
        assert_eq!(
            bluetooth_address_from_pnp_id(r"USB\VID_104E&PID_A319"),
            None
        );
    }

    #[test]
    fn bluetooth_classification_uses_class_bits() {
        let peripheral = 0x05 << 8;
        assert_eq!(classify_bt_device(0x04 << 8), "audio");
        assert_eq!(classify_bt_device(0x02 << 8), "phone");
        assert_eq!(classify_bt_device(peripheral | (0x01 << 6)), "keyboard");
        assert_eq!(classify_bt_device(peripheral | (0x02 << 6)), "mouse");
        assert_eq!(classify_bt_device(peripheral | (0x02 << 2)), "gamepad");
        assert_eq!(classify_ble_appearance(0x03C4), "gamepad");
        assert_eq!(classify_ble_appearance(0xFFFF), "device");
    }

    #[test]
    fn bluetooth_audio_disconnect_survives_connected_ble_companion() {
        let mut devices = vec![BluetoothDeviceItem {
            address: "00:11:22:33:44:55".into(),
            name: "Headphones".into(),
            connected: Some(false),
            remembered: true,
            kind: "audio".into(),
            battery_percent: None,
            can_toggle: false,
        }];
        let mut companion = devices[0].clone();
        companion.connected = Some(true);
        companion.kind = "device".into();
        merge_ble_inventory(&mut devices, vec![companion]);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].connected, Some(false));
        assert!(devices[0].remembered);
    }

    #[test]
    fn bluetooth_merge_only_promotes_observed_flags() {
        let mut devices = vec![BluetoothDeviceItem {
            address: "00:11:22:33:44:55".into(),
            name: "Device".into(),
            connected: None,
            remembered: false,
            kind: "device".into(),
            battery_percent: None,
            can_toggle: true,
        }];
        merge_bluetooth_device(
            &mut devices,
            BluetoothDeviceItem {
                address: "00:11:22:33:44:55".into(),
                name: "Device".into(),
                connected: Some(true),
                remembered: true,
                kind: "keyboard".into(),
                battery_percent: None,
                can_toggle: false,
            },
        );
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].connected, Some(true));
        assert!(devices[0].remembered);
        assert!(devices[0].can_toggle);
        assert_eq!(devices[0].kind, "keyboard");
    }

    #[test]
    fn conflicting_cached_battery_values_are_not_guessed() {
        let mut values = HashMap::new();
        record_bt_battery_percent(&mut values, "00:11:22:33:44:55".into(), 71);
        assert_eq!(values["00:11:22:33:44:55"], Some(71));
        record_bt_battery_percent(&mut values, "00:11:22:33:44:55".into(), 71);
        assert_eq!(values["00:11:22:33:44:55"], Some(71));
        record_bt_battery_percent(&mut values, "00:11:22:33:44:55".into(), 70);
        assert_eq!(values["00:11:22:33:44:55"], None);
        record_bt_battery_percent(&mut values, "00:11:22:33:44:55".into(), 71);
        assert_eq!(values["00:11:22:33:44:55"], None);
    }

    #[test]
    #[ignore = "read-only host Bluetooth inventory smoke test"]
    fn bluetooth_inventory_read_only_hardware_smoke() {
        let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
        let devices = enumerate_bluetooth_devices(&mut BluetoothCache::default());
        eprintln!(
            "inventory={} connected={} batteries={} audio actions={}",
            devices.len(),
            devices.iter().filter(|d| d.connected == Some(true)).count(),
            devices
                .iter()
                .filter(|d| d.battery_percent.is_some())
                .count(),
            devices.iter().filter(|d| d.can_toggle).count()
        );
        assert!(devices.iter().all(|device| {
            device.battery_percent.is_none_or(|percent| percent <= 100)
                && (!device.can_toggle || !device.address.is_empty())
        }));
        if initialized {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

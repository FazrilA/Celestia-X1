//! On-Demand Per-PID Process-Loopback & Multi-Endpoint WASAPI Audio Visualizer (zero recording!).
//!
//! - Uses Windows 11 native **Process Loopback** (`VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK` +
//!   `PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE`) to capture audio **EXCLUSIVELY from
//!   the whitelisted music app's PID** — 100% isolated from Discord voice / system sounds AND
//!   unaffected by low Windows Master Volume!
//! - Automatic Gain Control (AGC) normalizes quiet/loud songs so bars always dance vividly.
//! - Falls back gracefully to multi-endpoint WASAPI loopback if Process Loopback is unavailable.

use celestia_protocol::ipc::RunningAudioApp;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tracing::{info, warn};
use windows::core::{Interface, GUID, HRESULT, PCWSTR, PROPVARIANT, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eRender, ActivateAudioInterfaceAsync, AudioSessionStateActive,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IAudioCaptureClient, IAudioClient, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, DEVICE_STATE_ACTIVE,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX, WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{
    CreateEventW, OpenProcess, QueryFullProcessImageNameW, SetEvent, WaitForSingleObject,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

const BAR_COUNT: usize = 20;
const WINDOW_SIZE: usize = 512;
type Spectrum = [f32; BAR_COUNT];

pub struct AudioVisualizer {
    // Each worker owns its stop flag so disable/re-enable can never leave two loops running.
    worker_stop: Mutex<Option<Arc<AtomicBool>>>,
    whitelist: Arc<Mutex<Arc<[String]>>>,
    // The IPC loop only needs the latest frame, even when a pipe writer stalls.
    latest: Arc<Mutex<Option<Spectrum>>>,
}

impl AudioVisualizer {
    pub fn new(initial_whitelist: Vec<String>) -> Self {
        Self {
            worker_stop: Mutex::new(None),
            whitelist: Arc::new(Mutex::new(normalize_whitelist(initial_whitelist))),
            latest: Arc::default(),
        }
    }

    pub fn update_whitelist(&self, list: Vec<String>) {
        *self.whitelist.lock().unwrap() = normalize_whitelist(list);
    }

    pub fn take_spectrum(&self) -> Option<Spectrum> {
        self.latest.lock().unwrap().take()
    }

    pub fn set_enabled(&self, enabled: bool) {
        let mut slot = self.worker_stop.lock().unwrap();
        if enabled {
            if slot.is_none() {
                let stop = Arc::new(AtomicBool::new(false));
                *slot = Some(Arc::clone(&stop));
                let wl = Arc::clone(&self.whitelist);
                let latest = Arc::clone(&self.latest);
                thread::spawn(move || run_whitelisted_visualizer(stop, wl, latest));
            }
        } else if let Some(stop) = slot.take() {
            stop.store(true, Ordering::Release);
        }
    }
}

impl Drop for AudioVisualizer {
    fn drop(&mut self) {
        if let Ok(mut slot) = self.worker_stop.lock() {
            if let Some(stop) = slot.take() {
                stop.store(true, Ordering::Release);
            }
        }
    }
}

/// Enumerates all running audio sessions across ALL active render endpoints
/// (Headphones, FxSound, Speakers, etc.) excluding Celestia-X1 itself.
pub fn list_all_running_audio_apps() -> Vec<RunningAudioApp> {
    let mut list = running_audio_apps();
    list.truncate(16);
    list
}

pub(crate) fn running_audio_apps() -> Vec<RunningAudioApp> {
    let self_pid = std::process::id();
    let mut by_pid: HashMap<u32, RunningAudioApp> = HashMap::new();
    unsafe {
        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return Vec::new();
        };
        let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
            return Vec::new();
        };
        let dev_count = collection.GetCount().unwrap_or(0);

        for d in 0..dev_count {
            let Ok(dev) = collection.Item(d) else {
                continue;
            };
            let device_name = dev
                .OpenPropertyStore(STGM_READ)
                .ok()
                .and_then(|st| st.GetValue(&PKEY_Device_FriendlyName).ok())
                .map(|pv| pv.to_string())
                .unwrap_or_else(|| "Audio Output".into());

            let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(sess_enum) = mgr.GetSessionEnumerator() else {
                continue;
            };
            let sess_count = sess_enum.GetCount().unwrap_or(0);

            for s in 0..sess_count {
                let Ok(ctrl) = sess_enum.GetSession(s) else {
                    continue;
                };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let pid = ctrl2.GetProcessId().unwrap_or(0);
                if pid == 0 || pid == self_pid {
                    continue;
                }
                let Some(exe_name) = process_stem_lower(pid) else {
                    continue;
                };
                if exe_name == "celestia-core" || exe_name == "celestia-ui" {
                    continue;
                }
                let active = ctrl.GetState().ok() == Some(AudioSessionStateActive);
                let peak = ctrl
                    .cast::<IAudioMeterInformation>()
                    .ok()
                    .and_then(|m| m.GetPeakValue().ok())
                    .unwrap_or(0.0);

                by_pid
                    .entry(pid)
                    .and_modify(|existing| {
                        if active {
                            existing.active = true;
                        }
                        if peak > existing.peak {
                            existing.peak = peak;
                            existing.device_name = device_name.clone();
                        }
                    })
                    .or_insert_with(|| RunningAudioApp {
                        pid,
                        exe_name,
                        device_name: device_name.clone(),
                        active,
                        peak,
                    });
            }
        }
    }

    let mut list: Vec<RunningAudioApp> = by_pid.into_values().collect();
    list.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| {
                b.peak
                    .partial_cmp(&a.peak)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.exe_name.cmp(&b.exe_name))
    });
    list
}

fn normalize_whitelist(mut list: Vec<String>) -> Arc<[String]> {
    for entry in &mut list {
        entry.make_ascii_lowercase();
    }
    list.into()
}

fn matches_whitelist_entry(entry: &str, exe_lower: &str, pid: u32) -> bool {
    let e = entry.trim();
    if e.is_empty() {
        return false;
    }
    if let Some((name_part, pid_part)) = e.split_once(':') {
        if let Ok(target_pid) = pid_part.trim().parse::<u32>() {
            let name_clean = name_part.trim().trim_end_matches(".exe");
            return pid == target_pid
                && (name_clean.is_empty()
                    || exe_lower.contains(name_clean)
                    || name_clean.contains(exe_lower));
        }
    }
    if let Ok(target_pid) = e.parse::<u32>() {
        return pid == target_pid;
    }
    let clean = e.trim_end_matches(".exe");
    exe_lower.contains(clean) || clean.contains(exe_lower)
}

#[cfg(test)]
mod whitelist_tests {
    use super::matches_whitelist_entry;

    #[test]
    fn matches_process_name_or_pid_scoped_name() {
        assert!(matches_whitelist_entry("spotify", "spotify", 12));
        assert!(matches_whitelist_entry("spotify.exe", "spotify", 12));
        assert!(matches_whitelist_entry("spotify:12", "spotify", 12));
        assert!(!matches_whitelist_entry("spotify:13", "spotify", 12));
    }
}

// =============================================================================
// Minimal COM Completion Handler for Win11 Process Loopback (`ActivateAudioInterfaceAsync`)
// =============================================================================

const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
const IID_IAGILE_OBJECT: GUID = GUID::from_u128(0x94ea2b94_e9cc_49e0_c0ff_ee64ca8f5b90);
const IID_ACTIVATE_COMPLETION: GUID = GUID::from_u128(0x41d949ab_9862_444a_80f6_c261334da5eb);

#[repr(C)]
struct CompletionHandlerVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    activate_completed: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct RawCompletionHandler {
    vtbl: *const CompletionHandlerVtbl,
    refs: AtomicU32,
    done_event: HANDLE,
}

static COMPLETION_VTBL: CompletionHandlerVtbl = CompletionHandlerVtbl {
    query_interface: ch_qi,
    add_ref: ch_add_ref,
    release: ch_release,
    activate_completed: ch_completed,
};

unsafe extern "system" fn ch_qi(
    this: *mut c_void,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() || riid.is_null() {
        return HRESULT(0x80004003u32 as i32); // E_POINTER
    }
    let iid = *riid;
    if iid == IID_IUNKNOWN || iid == IID_IAGILE_OBJECT || iid == IID_ACTIVATE_COMPLETION {
        *ppv = this;
        ch_add_ref(this);
        HRESULT(0)
    } else {
        *ppv = std::ptr::null_mut();
        HRESULT(0x80004002u32 as i32) // E_NOINTERFACE
    }
}

unsafe extern "system" fn ch_add_ref(this: *mut c_void) -> u32 {
    let obj = &*(this as *const RawCompletionHandler);
    obj.refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn ch_release(this: *mut c_void) -> u32 {
    let obj = &*(this as *const RawCompletionHandler);
    let prev = obj.refs.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        std::sync::atomic::fence(Ordering::Acquire);
        drop(Box::from_raw(this as *mut RawCompletionHandler));
        0
    } else {
        prev - 1
    }
}

unsafe extern "system" fn ch_completed(this: *mut c_void, _op: *mut c_void) -> HRESULT {
    let obj = &*(this as *const RawCompletionHandler);
    let _ = SetEvent(obj.done_event);
    HRESULT(0)
}

struct ActiveCapture {
    target_key: String, // "pid:<pid>" or "dev:<device_id>"
    audio_client: IAudioClient,
    capture: IAudioCaptureClient,
    coefficients: [f32; BAR_COUNT],
    channels: usize,
    bits: u16,
    is_float: bool,
}

impl Drop for ActiveCapture {
    fn drop(&mut self) {
        unsafe {
            let _ = self.audio_client.Stop();
        }
    }
}

/// Opens a Windows 11 Process-Specific Loopback stream capturing ONLY audio from `target_pid`
/// (and its child processes, e.g. Electron/WebView2 audio subprocesses) — 100% isolated from Discord!
fn open_process_loopback(target_pid: u32) -> Option<ActiveCapture> {
    unsafe {
        let done_event = CreateEventW(None, true, false, PCWSTR::null()).ok()?;
        let raw_handler = Box::into_raw(Box::new(RawCompletionHandler {
            vtbl: &COMPLETION_VTBL,
            refs: AtomicU32::new(1),
            done_event,
        }));
        let handler: IActivateAudioInterfaceCompletionHandler =
            IActivateAudioInterfaceCompletionHandler::from_raw(raw_handler as *mut c_void);

        let mut act_params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: target_pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };

        #[repr(C)]
        struct RawBlobPropVariant {
            vt: u16,
            r1: u16,
            r2: u16,
            r3: u16,
            cb_size: u32,
            pad: u32,
            data: *mut u8,
        }
        let raw_pv = RawBlobPropVariant {
            vt: 65, // VT_BLOB
            r1: 0,
            r2: 0,
            r3: 0,
            cb_size: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
            pad: 0,
            data: &mut act_params as *mut _ as *mut u8,
        };
        // ManuallyDrop prevents Drop::drop(PROPVARIANT) from calling PropVariantClear on stack memory!
        let pv: std::mem::ManuallyDrop<PROPVARIANT> =
            std::mem::ManuallyDrop::new(std::mem::transmute_copy(&raw_pv));

        let op_res: Result<IActivateAudioInterfaceAsyncOperation, _> = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*pv),
            &handler,
        );

        let Ok(op) = op_res else {
            let _ = CloseHandle(done_event);
            return None;
        };

        let waited = WaitForSingleObject(done_event, 1500);
        let _ = CloseHandle(done_event);
        if waited != WAIT_OBJECT_0 {
            return None;
        }

        let mut activate_hr = HRESULT(0);
        let mut activated_unk = None;
        if op
            .GetActivateResult(&mut activate_hr, &mut activated_unk)
            .is_err()
            || activate_hr.is_err()
        {
            return None;
        }
        let audio_client: IAudioClient = activated_unk?.cast().ok()?;

        // Process Loopback requires explicit PCM format (48kHz, stereo, 16-bit PCM)
        let fmt = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: 48000,
            nAvgBytesPerSec: 48000 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };

        let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;

        if let Err(err) =
            audio_client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &fmt, None)
        {
            warn!("Process Loopback init failed for PID {target_pid}: {err:?}");
            return None;
        }

        let capture = audio_client.GetService::<IAudioCaptureClient>().ok()?;
        audio_client.Start().ok()?;
        info!("Visualizer locked onto isolated Win11 Process Loopback (PID {target_pid})");

        Some(ActiveCapture {
            target_key: format!("pid:{target_pid}"),
            audio_client,
            capture,
            coefficients: goertzel_coefficients(fmt.nSamplesPerSec as f32),
            channels: 2,
            bits: 16,
            is_float: false,
        })
    }
}

fn open_endpoint_loopback(device: &IMMDevice, device_id: String) -> Option<ActiveCapture> {
    unsafe {
        let audio_client = device.Activate::<IAudioClient>(CLSCTX_ALL, None).ok()?;
        let fmt_ptr = audio_client.GetMixFormat().ok()?;
        let fmt: WAVEFORMATEX = *fmt_ptr;
        let sample_rate = fmt.nSamplesPerSec.max(8000) as f32;
        let channels = fmt.nChannels.max(1) as usize;
        let bits = fmt.wBitsPerSample;

        let init_res = audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            1_000_000,
            0,
            fmt_ptr,
            None,
        );
        CoTaskMemFree(Some(fmt_ptr as *const _));
        if init_res.is_err() {
            return None;
        }
        let capture = audio_client.GetService::<IAudioCaptureClient>().ok()?;
        audio_client.Start().ok()?;
        Some(ActiveCapture {
            target_key: format!("dev:{device_id}"),
            audio_client,
            capture,
            coefficients: goertzel_coefficients(sample_rate),
            channels,
            bits,
            is_float: bits == 32,
        })
    }
}

struct WhitelistTarget {
    pid: u32,
    exe_name: String,
    device: IMMDevice,
    device_id: String,
    score: f32,
}

fn find_best_whitelisted_target(
    enumerator: &IMMDeviceEnumerator,
    whitelist: &[String],
) -> Option<WhitelistTarget> {
    if whitelist.is_empty() {
        return None;
    }
    let self_pid = std::process::id();

    unsafe {
        let collection = enumerator
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
            .ok()?;
        let dev_count = collection.GetCount().unwrap_or(0);
        let mut best: Option<WhitelistTarget> = None;

        for d in 0..dev_count {
            let Ok(dev) = collection.Item(d) else {
                continue;
            };
            let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(sess_enum) = mgr.GetSessionEnumerator() else {
                continue;
            };
            let sess_count = sess_enum.GetCount().unwrap_or(0);

            for s in 0..sess_count {
                let Ok(ctrl) = sess_enum.GetSession(s) else {
                    continue;
                };
                let is_active_state = ctrl.GetState().ok() == Some(AudioSessionStateActive);
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let pid = ctrl2.GetProcessId().unwrap_or(0);
                if pid == 0 || pid == self_pid {
                    continue;
                }
                let Some(proc_lower) = process_stem_lower(pid) else {
                    continue;
                };
                if !whitelist
                    .iter()
                    .any(|w| matches_whitelist_entry(w, &proc_lower, pid))
                {
                    continue;
                }

                let peak = ctrl
                    .cast::<IAudioMeterInformation>()
                    .ok()
                    .and_then(|m| m.GetPeakValue().ok())
                    .unwrap_or(0.0);

                let score = if peak > 0.0005 {
                    peak + 1.0
                } else if is_active_state {
                    0.1
                } else {
                    0.0
                };

                if score > 0.0 {
                    let is_better = best.as_ref().map(|b| score > b.score).unwrap_or(true);
                    if is_better {
                        let dev_id = dev
                            .GetId()
                            .ok()
                            .map(|raw| {
                                let s = raw.to_string().unwrap_or_default();
                                CoTaskMemFree(Some(raw.0 as *const _));
                                s
                            })
                            .unwrap_or_default();
                        best = Some(WhitelistTarget {
                            pid,
                            exe_name: proc_lower,
                            device: dev.clone(),
                            device_id: dev_id,
                            score,
                        });
                    }
                }
            }
        }
        best
    }
}

fn process_stem_lower(pid: u32) -> Option<String> {
    unsafe {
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
        let stem = full.rsplit('\\').next()?.to_ascii_lowercase();
        Some(stem.trim_end_matches(".exe").to_string())
    }
}

fn goertzel_coefficients(sample_rate: f32) -> [f32; BAR_COUNT] {
    std::array::from_fn(|b| {
        let t = b as f32 / (BAR_COUNT - 1) as f32;
        let freq = 55.0 * (10000.0f32 / 55.0).powf(t);
        2.0 * (2.0 * PI * freq / sample_rate).cos()
    })
}

fn hann_window() -> [f32; WINDOW_SIZE] {
    std::array::from_fn(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (WINDOW_SIZE as f32 - 1.0)).cos()))
}

fn goertzel_magnitudes(
    ring: &[f32; WINDOW_SIZE],
    write_idx: usize,
    window: &[f32; WINDOW_SIZE],
    coefficients: &[f32; BAR_COUNT],
) -> [f32; BAR_COUNT] {
    let mut s1 = [0.0f32; BAR_COUNT];
    let mut s2 = [0.0f32; BAR_COUNT];
    // All bands use the same chronological, windowed sample.
    for (i, &weight) in window.iter().enumerate() {
        let sample = ring[(write_idx + i) % WINDOW_SIZE] * weight;
        for b in 0..BAR_COUNT {
            let s0 = sample + coefficients[b] * s1[b] - s2[b];
            s2[b] = s1[b];
            s1[b] = s0;
        }
    }
    std::array::from_fn(|b| {
        let power = (s1[b] * s1[b] + s2[b] * s2[b] - coefficients[b] * s1[b] * s2[b]).max(0.0);
        let boost = 1.0 + (b as f32 / BAR_COUNT as f32) * 1.4;
        (power.sqrt() / (WINDOW_SIZE as f32 * 0.25)) * boost
    })
}

fn run_whitelisted_visualizer(
    stop: Arc<AtomicBool>,
    whitelist: Arc<Mutex<Arc<[String]>>>,
    latest: Arc<Mutex<Option<Spectrum>>>,
) {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        struct ComGuard;
        impl Drop for ComGuard {
            fn drop(&mut self) {
                unsafe {
                    CoUninitialize();
                }
            }
        }
        let _com = ComGuard;

        let Ok(enumerator) =
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return;
        };

        let window = hann_window();
        let mut ring = [0.0f32; WINDOW_SIZE];
        let mut write_idx = 0usize;
        let mut smooth_bars = [0.04f32; BAR_COUNT];
        let mut agc_peak = 0.06f32;

        let mut active_cap: Option<ActiveCapture> = None;
        let mut last_scan = Instant::now() - Duration::from_secs(2);
        let mut whitelisted_active = false;

        while !stop.load(Ordering::Relaxed) {
            if last_scan.elapsed() >= Duration::from_millis(220) {
                last_scan = Instant::now();
                let wl_copy = Arc::clone(&whitelist.lock().unwrap());
                if let Some(target) = find_best_whitelisted_target(&enumerator, &wl_copy) {
                    whitelisted_active = true;
                    let wanted_pid_key = format!("pid:{}", target.pid);
                    let wanted_dev_key = format!("dev:{}", target.device_id);
                    let already_attached = active_cap
                        .as_ref()
                        .map(|c| c.target_key == wanted_pid_key || c.target_key == wanted_dev_key)
                        .unwrap_or(false);

                    if !already_attached {
                        // Prefer 100% isolated Win11 Process Loopback (immune to Discord bleed!)
                        let cap = open_process_loopback(target.pid).or_else(|| {
                            info!(
                                "Falling back to endpoint loopback for '{}' (PID {})",
                                target.exe_name, target.pid
                            );
                            open_endpoint_loopback(&target.device, target.device_id)
                        });
                        active_cap = cap;
                        ring.fill(0.0);
                        write_idx = 0;
                        agc_peak = 0.06;
                    }
                } else {
                    whitelisted_active = false;
                }
            }

            let mut raw_mags = [0.0f32; BAR_COUNT];
            if let Some(ref cap) = active_cap {
                let mut frame_energy = 0.0f32;
                let channels = cap.channels;
                let bits = cap.bits;
                let is_float = cap.is_float;

                loop {
                    let pkt = cap.capture.GetNextPacketSize().unwrap_or(0);
                    if pkt == 0 {
                        break;
                    }
                    let mut data_ptr: *mut u8 = std::ptr::null_mut();
                    let mut frames: u32 = 0;
                    let mut flags: u32 = 0;
                    if cap
                        .capture
                        .GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None)
                        .is_err()
                    {
                        break;
                    }

                    let is_silent = (flags & 0x2) != 0;
                    if !is_silent && !data_ptr.is_null() && frames > 0 && whitelisted_active {
                        if is_float && bits == 32 {
                            let floats = std::slice::from_raw_parts(
                                data_ptr as *const f32,
                                (frames as usize) * channels,
                            );
                            for f in 0..(frames as usize) {
                                let mut mono = 0.0f32;
                                for c in 0..channels {
                                    mono += floats[f * channels + c];
                                }
                                let s = mono / channels as f32;
                                frame_energy = frame_energy.max(s.abs());
                                ring[write_idx] = s;
                                write_idx = (write_idx + 1) % ring.len();
                            }
                        } else if bits == 16 {
                            let ints = std::slice::from_raw_parts(
                                data_ptr as *const i16,
                                (frames as usize) * channels,
                            );
                            for f in 0..(frames as usize) {
                                let mut mono = 0.0f32;
                                for c in 0..channels {
                                    mono += ints[f * channels + c] as f32 / 32768.0;
                                }
                                let s = mono / channels as f32;
                                frame_energy = frame_energy.max(s.abs());
                                ring[write_idx] = s;
                                write_idx = (write_idx + 1) % ring.len();
                            }
                        }
                    }
                    let _ = cap.capture.ReleaseBuffer(frames);
                }

                if frame_energy > 0.0006 {
                    raw_mags = goertzel_magnitudes(&ring, write_idx, &window, &cap.coefficients);
                }
            }

            // Smooth AGC envelope (fast attack, gentle decay)
            let max_raw = raw_mags.iter().copied().fold(0.0f32, f32::max);
            if max_raw > agc_peak {
                agc_peak = agc_peak + (max_raw - agc_peak) * 0.35;
            } else {
                agc_peak = (agc_peak * 0.985).max(0.018);
            }

            for b in 0..BAR_COUNT {
                let target = if max_raw > 0.0005 {
                    let norm = raw_mags[b] / agc_peak.max(0.018);
                    (norm.powf(0.78) * 0.92).clamp(0.06, 1.0)
                } else {
                    0.04
                };
                let alpha = if target > smooth_bars[b] { 0.62 } else { 0.24 };
                smooth_bars[b] = smooth_bars[b] + (target - smooth_bars[b]) * alpha;
            }

            *latest.lock().unwrap() = Some(smooth_bars);
            thread::sleep(Duration::from_millis(33));
        }

        drop(active_cap);
        info!("Whitelisted audio visualizer stopped");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectrum_only_delivers_the_most_recent_frame_once() {
        let viz = AudioVisualizer::new(Vec::new());
        assert!(viz.take_spectrum().is_none());
        for frame in [0.1, 0.5, 0.9] {
            *viz.latest.lock().unwrap() = Some([frame; BAR_COUNT]);
        }
        assert_eq!(viz.take_spectrum(), Some([0.9; BAR_COUNT]));
        assert!(viz.take_spectrum().is_none());
    }

    #[test]
    fn audio_whitelist_keeps_name_and_pid_matches_across_replacement() {
        let viz = AudioVisualizer::new(vec![" Player.EXE:42 ".into(), " 123 ".into()]);
        let previous = Arc::clone(&viz.whitelist.lock().unwrap());
        viz.update_whitelist(vec![" GAME.exe ".into()]);
        assert!(matches_whitelist_entry(&previous[0], "player", 42));
        assert!(!matches_whitelist_entry(&previous[0], "player", 41));
        assert!(matches_whitelist_entry(&previous[1], "test", 123));
        assert!(matches_whitelist_entry(
            &viz.whitelist.lock().unwrap()[0],
            "game",
            1
        ));
    }

    #[test]
    fn shared_window_matches_per_band_goertzel_across_ring_wrap_and_sample_rates() {
        let ring = std::array::from_fn(|i| ((i * 31 % 101) as f32 - 50.0) / 100.0);
        let window = hann_window();
        for (rate, write_idx) in [(48000.0, 0), (44100.0, 137), (96000.0, WINDOW_SIZE - 1)] {
            let coefficients = goertzel_coefficients(rate);
            let mags = goertzel_magnitudes(&ring, write_idx, &window, &coefficients);
            for (b, &mag) in mags.iter().enumerate() {
                let t = b as f32 / (BAR_COUNT - 1) as f32;
                let freq = 55.0 * (10000.0f32 / 55.0).powf(t);
                let coeff = 2.0 * (2.0 * PI * freq / rate).cos();
                let (mut s1, mut s2) = (0.0f32, 0.0f32);
                for i in 0..ring.len() {
                    let win = 0.5 * (1.0 - (2.0 * PI * i as f32 / (ring.len() as f32 - 1.0)).cos());
                    let sample = ring[(write_idx + i) % ring.len()] * win;
                    (s1, s2) = (sample + coeff * s1 - s2, s1);
                }
                let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
                let boost = 1.0 + (b as f32 / BAR_COUNT as f32) * 1.4;
                let expected = (power.sqrt() / (ring.len() as f32 * 0.25)) * boost;
                assert_eq!(mag, expected, "rate={rate}, band={b}");
            }
        }
    }
}

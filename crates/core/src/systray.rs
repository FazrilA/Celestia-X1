//! Native Windows Notification Area (System Tray) Interceptor.
//!
//! Features:
//! - True `Shell_TrayWnd` `WM_COPYDATA` interceptor forwarding every message cleanly to `explorer.exe`.
//! - Extracts the **LIVE dynamic `HICON`** (`nid.h_icon`) via GDI (`GetIconInfo` + `GetDIBits`)
//!   into crisp RGBA PNG files so Discord's green speaking / red muted icon, elevated tray apps,
//!   and custom dynamic tray icons match Windows 11 & YASB 100% live!
//! - Filters out Windows built-in Volume / Network / Battery / Explorer privacy-mic indicators
//!   (avoiding the confusing "File Explorer" folder entry!).
//! - Relays tray callbacks using the application's registered notification icon version.

use crate::running_apps::process_info_for_pid;
use celestia_protocol::ipc::TrayAppItem;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::ffi::{c_void, OsStr};
use std::fs;
use std::hash::{Hash, Hasher};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use tracing::{info, warn};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_SELECT, NIS_HIDDEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowExW, GetCursorPos,
    GetIconInfo, GetMessageW, GetWindowThreadProcessId, IsWindow, KillTimer, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SendMessageTimeoutW, SendMessageW,
    SendNotifyMessageW, SetPropW, SetTimer, SetWindowPos, TranslateMessage, HICON, HWND_BROADCAST,
    HWND_TOPMOST, ICONINFO, MSG, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    WM_ACTIVATEAPP, WM_CLOSE, WM_COMMAND, WM_COPYDATA, WM_DESTROY, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_TIMER, WM_USER, WNDCLASSW, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const NIN_CONTEXTMENU_MSG: u32 = 0x007B; // WM_CONTEXTMENU
/// Undocumented Shell_TrayWnd query message sent by `shell32!SHQueryUserNotificationState()`.
/// Explorer returns `QUNS_BUSY (2)` as a false-positive whenever Celestia's full-monitor
/// click-through `ScreenFrameWindow` is visible — which causes Discord (Electron) to suppress
/// its Windows toast notifications completely!
const WM_QUERY_USER_NOTIFICATION_STATE: u32 = WM_USER + 239; // 0x04EF

static REAL_FULLSCREEN_ACTIVE: AtomicBool = AtomicBool::new(false);
static CELESTIA_DND_ACTIVE: AtomicBool = AtomicBool::new(false);

// Windows built-in tray GUIDs that Celestia-X1 already handles natively in Status Cluster:
const BUILTIN_GUID_VOLUME: &str = "7820ae73-23e3-4229-82c1-e41cb67d5b9c";
const BUILTIN_GUID_NETWORK: &str = "7820ae74-23e3-4229-82c1-e41cb67d5b9c";
const BUILTIN_GUID_BATTERY: &str = "7820ae75-23e3-4229-82c1-e41cb67d5b9c";
const BUILTIN_GUID_MIC: &str = "7820ae77-23e3-4229-82c1-e41cb67d5b9c";
const BUILTIN_GUID_LOCATION: &str = "7820ae78-23e3-4229-82c1-e41cb67d5b9c";

#[repr(C)]
struct CopyDataStruct {
    dw_data: usize,
    cb_data: u32,
    lp_data: *const c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct RawGuid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

impl RawGuid {
    fn to_uuid_string(&self) -> String {
        format!(
            "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            self.data1,
            self.data2,
            self.data3,
            self.data4[0],
            self.data4[1],
            self.data4[2],
            self.data4[3],
            self.data4[4],
            self.data4[5],
            self.data4[6],
            self.data4[7],
        )
    }

    fn is_zero(&self) -> bool {
        self.data1 == 0 && self.data2 == 0 && self.data3 == 0 && self.data4 == [0; 8]
    }
}

/// Exact 32-bit wire layout Windows uses inside `WM_COPYDATA` (`dwData == 1`) even on x64!
#[repr(C)]
#[derive(Copy, Clone)]
struct NotifyIconData32 {
    cb_size: u32,
    hwnd: u32,
    uid: u32,
    u_flags: u32,
    u_callback_message: u32,
    h_icon: u32,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_timeout_or_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: RawGuid,
    h_balloon_icon: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct ShellTrayData {
    magic_number: u32,
    message_type: u32,
    icon_data: NotifyIconData32,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct WinNotifyIconIdentifier {
    magic_number: u32,
    message: u32,
    callback_size: u32,
    padding: u32,
    window_handle: u32,
    uid: u32,
    guid_item: RawGuid,
}

#[derive(Debug, Clone)]
struct TrackedTrayIcon {
    id: String,
    app_key: String,
    hwnd: u64,
    uid: u32,
    pid: u32,
    callback_msg: u32,
    version: u32,
    hidden: bool,
    tooltip: String,
    name: String,
    exe_path: String,
    icon_path: String,
    icon_seq: u64,
}

struct SharedTrayState {
    icons: HashMap<String, TrackedTrayIcon>,
    icon_dir: PathBuf,
    real_explorer_tray: isize,
    monitor_hwnd: isize,
    wm_taskbar_created: u32,
    notify_tx: Sender<()>,
}

static GLOBAL_TRAY: OnceLock<Arc<Mutex<SharedTrayState>>> = OnceLock::new();

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn wide_buf_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

fn pack_i32(low: i32, high: i32) -> isize {
    (((low as u32) & 0xFFFF) | (((high as u32) & 0xFFFF) << 16)) as i32 as isize
}

fn right_click_events(version: u32) -> &'static [u32] {
    if version >= 4 {
        &[NIN_CONTEXTMENU_MSG]
    } else {
        &[WM_RBUTTONDOWN, WM_RBUTTONUP]
    }
}

/// Converts a live Windows `HICON` (e.g. Discord's dynamic green/muted voice icon!) into a
/// clean 32-bit RGBA PNG on disk so QML renders the exact live icon with zero flicker!
pub(crate) unsafe fn save_hicon_to_png(hicon: HICON, out_path: &std::path::Path) -> bool {
    if hicon.0.is_null() {
        return false;
    }
    let mut ii = ICONINFO::default();
    if GetIconInfo(hicon, &mut ii).is_err() {
        return false;
    }

    save_icon_bitmaps(ii.hbmColor, ii.hbmMask, out_path)
}

/// Takes ownership of both GDI bitmaps, including on conversion failure.
pub(crate) unsafe fn save_icon_bitmaps(
    color: HBITMAP,
    mask: HBITMAP,
    out_path: &std::path::Path,
) -> bool {
    let bmp_handle = if !color.0.is_null() { color } else { mask };
    if bmp_handle.0.is_null() {
        return false;
    }

    let mut bm = BITMAP::default();
    let got_bm = GetObjectW(
        bmp_handle,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bm as *mut BITMAP as *mut c_void),
    ) != 0;

    let mut ok = false;
    if got_bm && bm.bmWidth > 0 && bm.bmHeight > 0 {
        let w = bm.bmWidth as u32;
        let h = if color.0.is_null() {
            (bm.bmHeight / 2).max(1) as u32
        } else {
            bm.bmHeight as u32
        };

        let hdc = CreateCompatibleDC(None);
        if !hdc.0.is_null() {
            let mut bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bgra = vec![0u8; (w * h * 4) as usize];
            let lines = GetDIBits(
                hdc,
                bmp_handle,
                0,
                h,
                Some(bgra.as_mut_ptr() as *mut c_void),
                &mut bi,
                DIB_RGB_COLORS,
            );

            if lines == h as i32 {
                // Check if alpha channel is all zero (legacy XOR+AND mask icon)
                let any_alpha = bgra.chunks_exact(4).any(|px| px[3] != 0);
                let mut mask_bits = Vec::new();
                if !any_alpha && !mask.0.is_null() {
                    mask_bits = vec![0u8; (w * h * 4) as usize];
                    let _ = GetDIBits(
                        hdc,
                        mask,
                        0,
                        h,
                        Some(mask_bits.as_mut_ptr() as *mut c_void),
                        &mut bi,
                        DIB_RGB_COLORS,
                    );
                }

                // Convert BGRA -> RGBA
                let mut rgba = vec![0u8; (w * h * 4) as usize];
                for i in 0..(w * h) as usize {
                    let b = bgra[i * 4];
                    let g = bgra[i * 4 + 1];
                    let r = bgra[i * 4 + 2];
                    let a = if any_alpha {
                        bgra[i * 4 + 3]
                    } else if !mask_bits.is_empty() {
                        if mask_bits[i * 4] == 0 {
                            255
                        } else {
                            0
                        }
                    } else {
                        255
                    };
                    rgba[i * 4] = r;
                    rgba[i * 4 + 1] = g;
                    rgba[i * 4 + 2] = b;
                    rgba[i * 4 + 3] = a;
                }

                if let Some(img) = image::RgbaImage::from_raw(w, h, rgba) {
                    let tmp = out_path.with_extension("tmp.png");
                    if img.save(&tmp).is_ok() {
                        ok = fs::rename(&tmp, out_path).is_ok();
                        if !ok {
                            let _ = fs::remove_file(&tmp);
                        }
                    }
                }
            }
            let _ = DeleteDC(hdc);
        }
    }

    if !color.0.is_null() {
        let _ = DeleteObject(color);
    }
    if !mask.0.is_null() {
        let _ = DeleteObject(mask);
    }
    ok
}

fn find_real_explorer_tray(ignore_hwnd: HWND) -> HWND {
    unsafe {
        let cls = to_wide("Shell_TrayWnd");
        let mut cur = HWND::default();
        loop {
            match FindWindowExW(HWND::default(), cur, PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                Ok(found) if !found.0.is_null() => {
                    cur = found;
                    if found == ignore_hwnd {
                        continue;
                    }
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(found, Some(&mut pid));
                    if let Some((stem, _)) = process_info_for_pid(pid) {
                        if stem.eq_ignore_ascii_case("explorer") {
                            return found;
                        }
                    }
                }
                _ => break,
            }
        }
        HWND::default()
    }
}

fn forward_to_explorer(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(shared) = GLOBAL_TRAY.get() else {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    let mut real = {
        let g = shared.lock().unwrap();
        HWND(g.real_explorer_tray as *mut c_void)
    };
    unsafe {
        if real.0.is_null() || !IsWindow(real).as_bool() {
            real = find_real_explorer_tray(hwnd);
            shared.lock().unwrap().real_explorer_tray = real.0 as isize;
        }
        if !real.0.is_null() {
            if msg == WM_USER + 372 {
                let _ = PostMessageW(real, msg, wparam, lparam);
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            return SendMessageW(real, msg, wparam, lparam);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn handle_tray_copydata(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if lparam.0 == 0 {
            return LRESULT(0);
        }
        let cds = &*(lparam.0 as *const CopyDataStruct);
        if cds.cb_data == 0 || cds.lp_data.is_null() {
            return LRESULT(0);
        }

        if cds.dw_data == 1 && (cds.cb_data as usize) >= std::mem::size_of::<ShellTrayData>() {
            let tray_data = &*(cds.lp_data as *const ShellTrayData);
            let nid = tray_data.icon_data;
            let icon_hwnd = HWND(nid.hwnd as usize as *mut c_void);
            let has_guid = (nid.u_flags & NIF_GUID.0) != 0 && !nid.guid_item.is_zero();
            let guid_str = if has_guid {
                Some(nid.guid_item.to_uuid_string())
            } else {
                None
            };

            let key = if let Some(ref g) = guid_str {
                format!("guid:{g}")
            } else {
                format!("hwnd:{}:{}", nid.hwnd, nid.uid)
            };

            let is_builtin = guid_str.as_deref().map_or(false, |g| {
                matches!(
                    g,
                    BUILTIN_GUID_VOLUME
                        | BUILTIN_GUID_NETWORK
                        | BUILTIN_GUID_BATTERY
                        | BUILTIN_GUID_MIC
                        | BUILTIN_GUID_LOCATION
                )
            });

            let mtype = tray_data.message_type;
            let mut changed = false;
            if !is_builtin {
                if let Some(shared) = GLOBAL_TRAY.get() {
                    if mtype == NIM_DELETE.0 {
                        let mut g = shared.lock().unwrap();
                        if let Some(old) = g.icons.remove(&key) {
                            if !old.icon_path.is_empty() {
                                let _ = fs::remove_file(&old.icon_path);
                            }
                            changed = true;
                        }
                    } else if mtype == NIM_ADD.0
                        || mtype == NIM_MODIFY.0
                        || mtype == NIM_SETVERSION.0
                    {
                        if !icon_hwnd.0.is_null() && IsWindow(icon_hwnd).as_bool() {
                            let mut pid = 0u32;
                            GetWindowThreadProcessId(icon_hwnd, Some(&mut pid));
                            let proc_info = if pid != 0 {
                                process_info_for_pid(pid)
                            } else {
                                None
                            };
                            let (stem, exe_path) =
                                proc_info.unwrap_or_else(|| ("TrayApp".to_string(), String::new()));
                            let lower_stem = stem.to_ascii_lowercase();

                            // Skip Celestia-X1 itself AND Windows Explorer's internal mic/privacy status icon
                            // (which otherwise shows up under `explorer.exe` with the active mic app's title!)
                            if !matches!(
                                lower_stem.as_str(),
                                "celestia-core"
                                    | "celestia-ui"
                                    | "celestia-watchdog"
                                    | "celestia-rescue"
                                    | "explorer"
                            ) {
                                let (icon_dir, next_seq, old_icon_path) = {
                                    let g = shared.lock().unwrap();
                                    let existing = g.icons.get(&key);
                                    (
                                        g.icon_dir.clone(),
                                        existing.map(|e| e.icon_seq + 1).unwrap_or(1),
                                        existing.map(|e| e.icon_path.clone()).unwrap_or_default(),
                                    )
                                };

                                // Extract the REAL live HICON from NOTIFYICONDATA (Discord voice status, elevated apps, etc.!)
                                let new_icon_path =
                                    if (nid.u_flags & NIF_ICON.0) != 0 && nid.h_icon != 0 {
                                        let mut hasher = DefaultHasher::new();
                                        key.hash(&mut hasher);
                                        let p = icon_dir.join(format!(
                                            "tray_{:016x}_{}.png",
                                            hasher.finish(),
                                            next_seq
                                        ));
                                        if save_hicon_to_png(
                                            HICON(nid.h_icon as usize as *mut c_void),
                                            &p,
                                        ) {
                                            if !old_icon_path.is_empty() {
                                                let _ = fs::remove_file(&old_icon_path);
                                            }
                                            Some(p.to_string_lossy().to_string())
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    };

                                let mut g = shared.lock().unwrap();
                                let entry = g.icons.entry(key.clone()).or_insert_with(|| {
                                    let mut chars = stem.chars();
                                    let nice = match chars.next() {
                                        Some(first) => {
                                            format!("{}{}", first.to_uppercase(), chars.as_str())
                                        }
                                        None => stem.clone(),
                                    };
                                    TrackedTrayIcon {
                                        id: key.clone(),
                                        app_key: lower_stem.clone(),
                                        hwnd: icon_hwnd.0 as usize as u64,
                                        uid: nid.uid,
                                        pid,
                                        callback_msg: 0,
                                        version: 0,
                                        hidden: false,
                                        tooltip: String::new(),
                                        name: nice,
                                        exe_path: exe_path.clone(),
                                        icon_path: String::new(),
                                        icon_seq: 0,
                                    }
                                });

                                entry.hwnd = icon_hwnd.0 as usize as u64;
                                entry.uid = nid.uid;
                                if pid != 0 {
                                    entry.pid = pid;
                                }
                                if !exe_path.is_empty() {
                                    entry.exe_path = exe_path;
                                }
                                if let Some(ip) = new_icon_path {
                                    entry.icon_path = ip;
                                    entry.icon_seq = next_seq;
                                }
                                if (nid.u_flags & NIF_MESSAGE.0) != 0 && nid.u_callback_message != 0
                                {
                                    entry.callback_msg = nid.u_callback_message;
                                }
                                if mtype == NIM_SETVERSION.0 {
                                    entry.version = nid.u_timeout_or_version;
                                } else if mtype == NIM_ADD.0 {
                                    entry.version = 0;
                                }
                                if (nid.u_flags & NIF_TIP.0) != 0 {
                                    let tip = wide_buf_to_string(&nid.sz_tip);
                                    if !tip.is_empty() {
                                        entry.tooltip = tip;
                                    }
                                }
                                if (nid.u_flags & NIF_STATE.0) != 0
                                    && (nid.dw_state_mask & NIS_HIDDEN.0) != 0
                                {
                                    entry.hidden = (nid.dw_state & NIS_HIDDEN.0) != 0;
                                }
                                changed = true;
                            }
                        }
                    }

                    if changed {
                        let tx = shared.lock().unwrap().notify_tx.clone();
                        let _ = tx.send(());
                    }
                }
            }

            let explorer = forward_to_explorer(hwnd, msg, wparam, lparam);
            // Explorer can reject a duplicate ADD during TaskbarCreated. The app must still
            // see our successful ADD so it sends SETVERSION and uses matching callback arguments.
            return if changed && (mtype == NIM_ADD.0 || mtype == NIM_SETVERSION.0) {
                LRESULT(1)
            } else {
                explorer
            };
        } else if cds.dw_data == 3
            && (cds.cb_data as usize) >= std::mem::size_of::<WinNotifyIconIdentifier>()
        {
            let ident = &*(cds.lp_data as *const WinNotifyIconIdentifier);
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            return match ident.message {
                1 => LRESULT(pack_i32(pt.x, pt.y + 1)),
                2 => LRESULT(pack_i32(pt.x + 1, pt.y - 1)),
                _ => LRESULT(0),
            };
        }

        forward_to_explorer(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Some(shared) = GLOBAL_TRAY.get() {
                shared.lock().unwrap().monitor_hwnd = 0;
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_TIMER => {
            let tid = wparam.0;
            // Only repair the order if tray clients would actually find another listener first.
            let first = FindWindowExW(
                HWND::default(),
                HWND::default(),
                windows::core::w!("Shell_TrayWnd"),
                PCWSTR::null(),
            );
            if first.ok() != Some(hwnd) {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
            // Staged one-shot startup discovery timers (fixes empty tray right after Celestia boot!):
            //   Timer 2 (450ms)  : initial TaskbarCreated after GetMessageW pump & Z-order are ready
            //   Timer 3 (1800ms) : auto-retry if still empty (e.g. TaskbarGuard settled or slow apps)
            //   Timer 4 (4500ms) : late boot auto-retry if still empty (cold Windows login startup)
            if tid == 2 || tid == 3 || tid == 4 {
                let _ = KillTimer(hwnd, tid);
                if let Some(shared) = GLOBAL_TRAY.get() {
                    let (wm_tc, is_empty) = {
                        let g = shared.lock().unwrap();
                        (g.wm_taskbar_created, g.icons.is_empty())
                    };
                    if wm_tc != 0 && (tid == 2 || is_empty) {
                        let _ = SendNotifyMessageW(HWND_BROADCAST, wm_tc, WPARAM(0), LPARAM(0));
                    }
                }
            }
            LRESULT(0)
        }
        WM_COPYDATA => handle_tray_copydata(hwnd, msg, wparam, lparam),
        _ => {
            if let Some(shared) = GLOBAL_TRAY.get() {
                let wm_tc = shared.lock().unwrap().wm_taskbar_created;
                if msg == wm_tc && wm_tc != 0 {
                    let prop = to_wide("TaskbandHWND");
                    let _ = SetPropW(
                        hwnd,
                        PCWSTR(prop.as_ptr()),
                        windows::Win32::Foundation::HANDLE(hwnd.0),
                    );
                    return LRESULT(0);
                }
            }
            if msg == WM_QUERY_USER_NOTIFICATION_STATE {
                let exp = forward_to_explorer(hwnd, msg, wparam, lparam).0;
                // Preserve authentic OS states: 1=NOT_PRESENT, 3=D3D_FULLSCREEN, 4=PRESENTATION, 5=ACCEPTS, 6=QUIET_TIME.
                // Only override false-positive QUNS_BUSY (2) or 0 caused by our full-monitor click-through ScreenFrameWindow!
                if exp == 2 || exp == 0 {
                    if CELESTIA_DND_ACTIVE.load(Ordering::Relaxed) {
                        return LRESULT(6); // QUNS_QUIET_TIME
                    }
                    if REAL_FULLSCREEN_ACTIVE.load(Ordering::Relaxed) {
                        return LRESULT(2); // QUNS_BUSY (real borderless fullscreen game/video)
                    }
                    return LRESULT(5); // QUNS_ACCEPTS_NOTIFICATIONS -> Discord/Slack/Steam fire toasts normally!
                }
                return LRESULT(exp);
            }
            if msg == WM_ACTIVATEAPP || msg == WM_COMMAND || msg >= WM_USER {
                forward_to_explorer(hwnd, msg, wparam, lparam)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
    }
}

pub struct SysTrayMonitor {
    shared: Arc<Mutex<SharedTrayState>>,
}

impl SysTrayMonitor {
    pub fn start(notify_tx: Sender<()>) -> Self {
        let wm_tc = unsafe {
            let w = to_wide("TaskbarCreated");
            RegisterWindowMessageW(PCWSTR(w.as_ptr()))
        };

        let icon_dir = std::env::temp_dir().join("celestia_tray_icons");
        let _ = fs::remove_dir_all(&icon_dir);
        let _ = fs::create_dir_all(&icon_dir);

        let shared = Arc::new(Mutex::new(SharedTrayState {
            icons: HashMap::new(),
            icon_dir,
            real_explorer_tray: 0,
            monitor_hwnd: 0,
            wm_taskbar_created: wm_tc,
            notify_tx,
        }));
        let _ = GLOBAL_TRAY.set(Arc::clone(&shared));

        let shared_bg = Arc::clone(&shared);
        std::thread::spawn(move || unsafe {
            let hinst = GetModuleHandleW(PCWSTR::null()).unwrap_or_default();
            let cls_name = to_wide("Shell_TrayWnd");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(cls_name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                PCWSTR(cls_name.as_ptr()),
                PCWSTR(cls_name.as_ptr()),
                WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                0,
                0,
                HWND::default(),
                None,
                hinst,
                None,
            ) else {
                warn!("SysTrayMonitor failed to create Shell_TrayWnd listener");
                return;
            };

            if hwnd.0.is_null() {
                warn!("SysTrayMonitor returned null HWND");
                return;
            }

            {
                let mut g = shared_bg.lock().unwrap();
                g.monitor_hwnd = hwnd.0 as isize;
                g.real_explorer_tray = find_real_explorer_tray(hwnd).0 as isize;
            }

            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            // Keep proxy Shell_TrayWnd above Explorer reliably (500ms) + staged startup icon discovery!
            let _ = SetTimer(hwnd, 1, 500, None);
            let _ = SetTimer(hwnd, 2, 450, None);
            let _ = SetTimer(hwnd, 3, 1800, None);
            let _ = SetTimer(hwnd, 4, 4500, None);
            info!("Native Windows System Tray Monitor active (live HICON extraction + auto-discovery)");

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

        Self { shared }
    }

    pub fn set_notification_context(&self, real_fullscreen: bool, dnd: bool) {
        REAL_FULLSCREEN_ACTIVE.store(real_fullscreen, Ordering::Relaxed);
        CELESTIA_DND_ACTIVE.store(dnd, Ordering::Relaxed);
    }

    pub fn request_refresh(&self) {
        let (wm_tc, monitor_raw) = {
            let g = self.shared.lock().unwrap();
            (g.wm_taskbar_created, g.monitor_hwnd)
        };
        if wm_tc != 0 {
            unsafe {
                if monitor_raw != 0 {
                    let h = HWND(monitor_raw as usize as *mut c_void);
                    let _ = SetWindowPos(
                        h,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
                let _ = SendNotifyMessageW(HWND_BROADCAST, wm_tc, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn list_icons(&self, pinned_apps: &[String]) -> Vec<TrayAppItem> {
        let mut g = self.shared.lock().unwrap();

        g.icons.retain(|_, icon| {
            let h = HWND(icon.hwnd as usize as *mut c_void);
            !h.0.is_null() && unsafe { IsWindow(h).as_bool() }
        });

        let mut pinned_order: HashMap<String, usize> = HashMap::new();
        for (idx, k) in pinned_apps.iter().enumerate() {
            pinned_order.insert(k.to_ascii_lowercase(), idx);
        }

        let mut out: Vec<TrayAppItem> = g
            .icons
            .values()
            .filter(|i| !i.hidden)
            .map(|i| {
                let is_pinned = pinned_order.contains_key(&i.app_key);
                let display = if !i.tooltip.is_empty() {
                    i.tooltip
                        .lines()
                        .next()
                        .unwrap_or(&i.name)
                        .trim()
                        .to_string()
                } else {
                    i.name.clone()
                };
                TrayAppItem {
                    id: i.id.clone(),
                    app_key: i.app_key.clone(),
                    pid: i.pid,
                    hwnd: i.hwnd,
                    uid: i.uid,
                    name: if display.is_empty() {
                        i.name.clone()
                    } else {
                        display
                    },
                    tooltip: if i.tooltip.is_empty() {
                        i.name.clone()
                    } else {
                        i.tooltip.clone()
                    },
                    exe_path: i.exe_path.clone(),
                    icon_path: i.icon_path.clone(),
                    pinned: is_pinned,
                }
            })
            .collect();

        out.sort_by(|a, b| {
            let pa = pinned_order.get(&a.app_key).copied();
            let pb = pinned_order.get(&b.app_key).copied();
            match (pa, pb) {
                (Some(ia), Some(ib)) => ia.cmp(&ib),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => a
                    .name
                    .to_ascii_lowercase()
                    .cmp(&b.name.to_ascii_lowercase()),
            }
        });
        out
    }

    pub fn trigger_action(&self, icon_id: &str, button: &str) {
        let icon = {
            let g = self.shared.lock().unwrap();
            g.icons.get(icon_id).cloned()
        };
        let Some(icon) = icon else {
            return;
        };
        let target = HWND(icon.hwnd as usize as *mut c_void);
        unsafe {
            let mut pid = 0;
            if target.0.is_null()
                || GetWindowThreadProcessId(target, Some(&mut pid)) == 0
                || pid != icon.pid
            {
                return;
            }

            if icon.callback_msg == 0 {
                crate::running_apps::activate_or_toggle_window(icon.hwnd);
                return;
            }

            let send_cb = |mouse_msg: u32| {
                let (wparam, lparam) = if icon.version >= 4 {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    (
                        WPARAM(pack_i32(pt.x, pt.y) as usize),
                        LPARAM(pack_i32(mouse_msg as i32, icon.uid as i32)),
                    )
                } else {
                    (WPARAM(icon.uid as usize), LPARAM(mouse_msg as isize))
                };
                let _ = SendNotifyMessageW(target, icon.callback_msg, wparam, lparam);
            };

            match button {
                "right" => {
                    for &event in right_click_events(icon.version) {
                        send_cb(event);
                    }
                }
                "double" => {
                    send_cb(WM_LBUTTONDBLCLK);
                }
                "middle" => {
                    send_cb(WM_MBUTTONDOWN);
                    send_cb(WM_MBUTTONUP);
                }
                _ => {
                    send_cb(WM_LBUTTONDOWN);
                    send_cb(WM_LBUTTONUP);
                    if icon.version >= 3 {
                        send_cb(NIN_SELECT);
                    }
                }
            }
        }
    }
}

impl Drop for SysTrayMonitor {
    fn drop(&mut self) {
        let raw = self.shared.lock().unwrap().monitor_hwnd;
        if raw != 0 {
            unsafe {
                let hwnd = HWND(raw as *mut c_void);
                let mut pid = 0;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == std::process::id() {
                    let _ = SendMessageTimeoutW(
                        hwnd,
                        WM_CLOSE,
                        WPARAM(0),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG,
                        100,
                        None,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_retires_its_window_before_returning() {
        use crate::running_apps::tests::{fixture, on_private_desktop};
        on_private_desktop(|| unsafe {
            let hwnd = fixture(WS_POPUP, HWND::default());
            let monitor = SysTrayMonitor {
                shared: Arc::new(Mutex::new(SharedTrayState {
                    icons: HashMap::new(),
                    icon_dir: PathBuf::new(),
                    real_explorer_tray: 0,
                    monitor_hwnd: hwnd.0 as isize,
                    wm_taskbar_created: 0,
                    notify_tx: std::sync::mpsc::channel().0,
                })),
            };
            drop(monitor);
            assert!(!IsWindow(hwnd).as_bool());
        });
    }

    #[test]
    fn right_click_uses_one_menu_gesture_for_each_tray_version() {
        for version in [0, 3] {
            assert_eq!(right_click_events(version), [WM_RBUTTONDOWN, WM_RBUTTONUP]);
        }
        assert_eq!(right_click_events(4), [NIN_CONTEXTMENU_MSG]);
    }
}

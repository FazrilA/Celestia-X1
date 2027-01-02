//! Native Windows 11 Virtual Desktops Adapter (23H2 Build 22631+ & 24H2 Build 26100+).
//!
//! Uses `IVirtualDesktopManagerInternal` via `IServiceProvider` for real desktop
//! enumeration & switching, plus documented `IVirtualDesktopManager::GetWindowDesktopId`
//! to determine occupied desktops, with a graceful keyboard fallback (`Win+Ctrl+Left/Right`)
//! if a future Windows Update alters internal COM GUIDs.

use celestia_protocol::config::BarPosition;
use celestia_protocol::ipc::{RunningWindowItem, VirtualDesktopItem};
use std::collections::HashSet;
use std::ffi::c_void;
use tracing::{info, warn};
use windows::core::{IUnknown, Interface, GUID, HRESULT, HSTRING};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IServiceProvider, CLSCTX_ALL, CLSCTX_LOCAL_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_CONTROL, VK_LEFT, VK_LWIN, VK_RIGHT,
};
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongW, IsWindowVisible, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
};

const CLSID_IMMERSIVE_SHELL: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
const CLSID_VIRTUAL_DESKTOP_MANAGER_INTERNAL: GUID =
    GUID::from_u128(0xc5e0cdca_7b6e_41b2_9fc4_d93975cc467b);
const CLSID_VIRTUAL_DESKTOP_PINNED_APPS: GUID =
    GUID::from_u128(0xb5a399e7_1c87_46b8_88e9_fc5747b171bd);

// Verified IIDs for Windows 11 23H2 (22631.3085+) & 24H2 (26100+)
const IID_IVIRTUAL_DESKTOP_23H2: GUID = GUID::from_u128(0x3f07f4be_b107_441a_af0f_39d82529072c);
const IID_IVIRTUAL_DESKTOP_MANAGER_INTERNAL_23H2: GUID =
    GUID::from_u128(0x53f5ca0b_158f_4124_900c_057158060b27);
const IID_IAPPLICATION_VIEW_COLLECTION: GUID =
    GUID::from_u128(0x1841c6d7_4f9d_42c0_af41_8747538f10e5);
const IID_IVIRTUAL_DESKTOP_PINNED_APPS: GUID =
    GUID::from_u128(0x4ce81583_1e4c_4632_a621_07a53543148f);

#[repr(C)]
struct IApplicationViewCollectionVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_views: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_views_by_zorder: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_views_by_aumid:
        unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> HRESULT,
    get_view_for_hwnd: unsafe extern "system" fn(*mut c_void, HWND, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IApplicationViewCollectionRaw {
    vtbl: *const IApplicationViewCollectionVtbl,
}

#[repr(C)]
struct IVirtualDesktopPinnedAppsVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    is_app_id_pinned: unsafe extern "system" fn(*mut c_void, *const u16, *mut i32) -> HRESULT,
    pin_app_id: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    unpin_app_id: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    is_view_pinned: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i32) -> HRESULT,
    pin_view: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
    unpin_view: unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IVirtualDesktopPinnedAppsRaw {
    vtbl: *const IVirtualDesktopPinnedAppsVtbl,
}

// Raw COM vtable bindings (first 7 methods are identical on Win11 23H2 & 24H2)
#[repr(C)]
struct IVirtualDesktopVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    is_view_visible: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i32) -> HRESULT,
    get_id: unsafe extern "system" fn(*mut c_void, *mut GUID) -> HRESULT,
    get_name: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
}

#[repr(C)]
struct IVirtualDesktopRaw {
    vtbl: *const IVirtualDesktopVtbl,
}

#[repr(C)]
struct IVirtualDesktopManagerInternalVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT,
    move_view_to_desktop:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> HRESULT,
    can_view_move_desktops:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i32) -> HRESULT,
    get_current_desktop:
        unsafe extern "system" fn(*mut c_void, *mut *mut IVirtualDesktopRaw) -> HRESULT,
    get_desktops: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    get_adjacent_desktop: unsafe extern "system" fn(
        *mut c_void,
        *mut IVirtualDesktopRaw,
        i32,
        *mut *mut IVirtualDesktopRaw,
    ) -> HRESULT,
    switch_desktop: unsafe extern "system" fn(*mut c_void, *mut IVirtualDesktopRaw) -> HRESULT,
}

#[repr(C)]
struct IVirtualDesktopManagerInternalRaw {
    vtbl: *const IVirtualDesktopManagerInternalVtbl,
}

struct DesktopEntry {
    id: GUID,
    name: String,
    ptr: *mut IVirtualDesktopRaw,
}

// Windows' horizontal animation composites a taskbar strip even when Explorer's tray is hidden.
pub fn use_native_slide(edge: BarPosition, taskbar_hidden: bool) -> bool {
    !taskbar_hidden && matches!(edge, BarPosition::Top | BarPosition::Bottom)
}

#[test]
fn only_horizontal_companion_uses_native_slide() {
    use BarPosition::*;
    for edge in [Left, Right, Top, Bottom] {
        assert!(!use_native_slide(edge, true));
        assert_eq!(use_native_slide(edge, false), matches!(edge, Top | Bottom));
    }
}

pub struct VirtualDesktopController {
    internal: Option<*mut IVirtualDesktopManagerInternalRaw>,
    view_collection: Option<*mut IApplicationViewCollectionRaw>,
    pinned_apps: Option<*mut IVirtualDesktopPinnedAppsRaw>,
    public_mgr: Option<IVirtualDesktopManager>,
    os_build: u32,
    backend_label: String,
    fallback_index: u32,
}

// Used exclusively on the core main loop thread (COM STA).
unsafe impl Send for VirtualDesktopController {}

impl VirtualDesktopController {
    pub fn new() -> Self {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }

        let os_build = query_windows_build_number();
        let public_mgr = unsafe {
            CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_ALL)
                .ok()
        };

        let (internal, view_collection, pinned_apps) = Self::acquire_com_services();
        let backend_label = if internal.is_some() {
            info!(
                "Native Windows 11 Virtual Desktop COM adapter initialized (build={}, pin_support={})",
                os_build,
                view_collection.is_some() && pinned_apps.is_some()
            );
            "Win11 Native COM".to_string()
        } else {
            warn!("Virtual Desktop internal COM unavailable; using safe keyboard fallback");
            "Fallback (Win+Ctrl)".to_string()
        };

        Self {
            internal,
            view_collection,
            pinned_apps,
            public_mgr,
            os_build,
            backend_label,
            fallback_index: 1,
        }
    }

    fn acquire_com_services() -> (
        Option<*mut IVirtualDesktopManagerInternalRaw>,
        Option<*mut IApplicationViewCollectionRaw>,
        Option<*mut IVirtualDesktopPinnedAppsRaw>,
    ) {
        unsafe {
            let Ok(shell) = CoCreateInstance::<_, IServiceProvider>(
                &CLSID_IMMERSIVE_SHELL,
                None,
                CLSCTX_LOCAL_SERVER,
            ) else {
                return (None, None, None);
            };

            let internal = shell
                .QueryService::<IUnknown>(&CLSID_VIRTUAL_DESKTOP_MANAGER_INTERNAL)
                .ok()
                .and_then(|unk| {
                    let mut out_ptr: *mut c_void = std::ptr::null_mut();
                    let hr = (unk.vtable().QueryInterface)(
                        unk.as_raw(),
                        &IID_IVIRTUAL_DESKTOP_MANAGER_INTERNAL_23H2,
                        &mut out_ptr,
                    );
                    if hr.is_ok() && !out_ptr.is_null() {
                        Some(out_ptr as *mut IVirtualDesktopManagerInternalRaw)
                    } else {
                        None
                    }
                });

            let view_col = shell
                .QueryService::<IUnknown>(&IID_IAPPLICATION_VIEW_COLLECTION)
                .ok()
                .and_then(|unk| {
                    let mut out_ptr: *mut c_void = std::ptr::null_mut();
                    let hr = (unk.vtable().QueryInterface)(
                        unk.as_raw(),
                        &IID_IAPPLICATION_VIEW_COLLECTION,
                        &mut out_ptr,
                    );
                    if hr.is_ok() && !out_ptr.is_null() {
                        Some(out_ptr as *mut IApplicationViewCollectionRaw)
                    } else {
                        None
                    }
                });

            let pinned = shell
                .QueryService::<IUnknown>(&CLSID_VIRTUAL_DESKTOP_PINNED_APPS)
                .ok()
                .and_then(|unk| {
                    let mut out_ptr: *mut c_void = std::ptr::null_mut();
                    let hr = (unk.vtable().QueryInterface)(
                        unk.as_raw(),
                        &IID_IVIRTUAL_DESKTOP_PINNED_APPS,
                        &mut out_ptr,
                    );
                    if hr.is_ok() && !out_ptr.is_null() {
                        Some(out_ptr as *mut IVirtualDesktopPinnedAppsRaw)
                    } else {
                        None
                    }
                });

            (internal, view_col, pinned)
        }
    }

    /// Pin an HWND across ALL Windows 11 Virtual Desktops so shell surfaces never
    /// disappear when switching desktops or pressing Win+Ctrl+D.
    pub fn pin_window_to_all_desktops(&self, raw_hwnd: u64) -> bool {
        let (Some(vc), Some(pa)) = (self.view_collection, self.pinned_apps) else {
            return false;
        };
        if raw_hwnd == 0 {
            return false;
        }
        let hwnd = HWND(raw_hwnd as *mut c_void);
        unsafe {
            let mut view_ptr: *mut c_void = std::ptr::null_mut();
            let hr = ((*(*vc).vtbl).get_view_for_hwnd)(vc as *mut c_void, hwnd, &mut view_ptr);
            if hr.is_err() || view_ptr.is_null() {
                return false;
            }
            let pin_hr = ((*(*pa).vtbl).pin_view)(pa as *mut c_void, view_ptr);
            // Release IApplicationView (IUnknown::Release is vtable slot 2)
            let vtbl = *(view_ptr as *const *const unsafe extern "system" fn(*mut c_void) -> u32);
            let release_fn = *vtbl.add(2);
            release_fn(view_ptr);
            pin_hr.is_ok()
        }
    }

    pub fn backend_name(&self) -> &str {
        &self.backend_label
    }

    pub fn list_desktops(&self) -> Vec<VirtualDesktopItem> {
        let Some(mgr) = self.internal else {
            return vec![VirtualDesktopItem {
                index: self.fallback_index,
                name: format!("Desktop {}", self.fallback_index),
                active: true,
                occupied: true,
            }];
        };

        let occupied_guids = self.collect_occupied_desktop_ids();

        unsafe {
            let mut current_ptr: *mut IVirtualDesktopRaw = std::ptr::null_mut();
            let current_id =
                if ((*(*mgr).vtbl).get_current_desktop)(mgr as *mut c_void, &mut current_ptr)
                    .is_ok()
                    && !current_ptr.is_null()
                {
                    let mut id = GUID::zeroed();
                    let _ = ((*(*current_ptr).vtbl).get_id)(current_ptr as *mut c_void, &mut id);
                    ((*(*current_ptr).vtbl).release)(current_ptr as *mut c_void);
                    Some(id)
                } else {
                    None
                };

            let entries = Self::enumerate_raw(mgr);
            let mut result = Vec::with_capacity(entries.len());
            for (idx, entry) in entries.into_iter().enumerate() {
                let num = (idx + 1) as u32;
                let active = current_id.map(|cid| cid == entry.id).unwrap_or(idx == 0);
                let occupied = active || occupied_guids.contains(&entry.id);
                let name = if entry.name.trim().is_empty() {
                    format!("Desktop {num}")
                } else {
                    entry.name
                };
                ((*(*entry.ptr).vtbl).release)(entry.ptr as *mut c_void);
                result.push(VirtualDesktopItem {
                    index: num,
                    name,
                    active,
                    occupied,
                });
            }

            if result.is_empty() {
                result.push(VirtualDesktopItem {
                    index: 1,
                    name: "Desktop 1".into(),
                    active: true,
                    occupied: true,
                });
            }
            result
        }
    }

    pub fn switch_to_index(&mut self, index_1based: u32, native_slide: bool) {
        if index_1based == 0 {
            return;
        }
        let Some(mgr) = self.internal else {
            let delta = (index_1based as i32) - (self.fallback_index as i32);
            self.cycle(delta, native_slide);
            return;
        };

        unsafe {
            let entries = Self::enumerate_raw(mgr);
            let target_idx = (index_1based - 1) as usize;
            if let Some(target) = entries.get(target_idx) {
                let animated = native_slide && {
                    // SwitchDesktopWithAnimation on Win11 23H2 / 24H2.
                    let slot = if self.os_build >= 26100 { 22 } else { 21 };
                    let vtbl = *(mgr as *const *const unsafe extern "system" fn(
                        *mut c_void,
                        *mut IVirtualDesktopRaw,
                    )
                        -> HRESULT);
                    (*vtbl.add(slot))(mgr as *mut c_void, target.ptr).is_ok()
                };
                if !animated {
                    let _ = ((*(*mgr).vtbl).switch_desktop)(mgr as *mut c_void, target.ptr);
                }
            }
            for entry in entries {
                ((*(*entry.ptr).vtbl).release)(entry.ptr as *mut c_void);
            }
        }
    }

    pub fn move_group_to_index(&self, windows: &[RunningWindowItem], index_1based: u32) -> usize {
        let Some(mgr) = self.internal else {
            return 0;
        };
        if index_1based == 0 {
            return 0;
        }
        let target_idx = (index_1based - 1) as usize;
        unsafe {
            let entries = Self::enumerate_raw(mgr);
            let Some(target) = entries.get(target_idx) else {
                for entry in entries {
                    ((*(*entry.ptr).vtbl).release)(entry.ptr as *mut c_void);
                }
                return 0;
            };
            let mut moved = 0;
            for window in windows {
                if !crate::running_apps::window_matches_identity(
                    window.hwnd,
                    window.pid,
                    &window.process_created,
                ) {
                    continue;
                }
                let hwnd = HWND(window.hwnd as usize as *mut c_void);
                let current_desktop = self
                    .public_mgr
                    .as_ref()
                    .and_then(|public_mgr| public_mgr.GetWindowDesktopId(hwnd).ok());
                if current_desktop == Some(target.id) {
                    continue;
                }

                let public_result = self.public_mgr.as_ref().map(|public_mgr| {
                    public_mgr
                        .MoveWindowToDesktop(hwnd, &target.id)
                        .map_err(|error| error.code())
                });
                let reached_target = || {
                    self.public_mgr
                        .as_ref()
                        .and_then(|public_mgr| public_mgr.GetWindowDesktopId(hwnd).ok())
                        == Some(target.id)
                };
                if public_result.as_ref().is_some_and(Result::is_ok) && reached_target() {
                    moved += 1;
                    continue;
                }

                let internal_result = self.view_collection.map(|view_collection| {
                    let mut view_ptr: *mut c_void = std::ptr::null_mut();
                    let view_hr = ((*(*view_collection).vtbl).get_view_for_hwnd)(
                        view_collection as *mut c_void,
                        hwnd,
                        &mut view_ptr,
                    );
                    if view_hr.is_err() || view_ptr.is_null() {
                        return Err(if view_hr.is_err() {
                            view_hr
                        } else {
                            HRESULT(0x80004005u32 as i32)
                        });
                    }
                    let view = IUnknown::from_raw(view_ptr);
                    ((*(*mgr).vtbl).move_view_to_desktop)(
                        mgr as *mut c_void,
                        view.as_raw(),
                        target.ptr as *mut c_void,
                    )
                    .ok()
                    .map_err(|error| error.code())
                });

                if reached_target()
                    || (self.public_mgr.is_none()
                        && internal_result.as_ref().is_some_and(Result::is_ok))
                {
                    moved += 1;
                } else {
                    let observed_desktop = self
                        .public_mgr
                        .as_ref()
                        .and_then(|public_mgr| public_mgr.GetWindowDesktopId(hwnd).ok());
                    warn!(
                        "Could not confirm moving window '{}' (hwnd={:#x}) to virtual desktop index={} target={:?} observed={:?} public_hr={:?} internal_hr={:?}",
                        window.exe_name,
                        window.hwnd,
                        index_1based,
                        target.id,
                        observed_desktop,
                        public_result,
                        internal_result
                    );
                }
            }
            for entry in entries {
                ((*(*entry.ptr).vtbl).release)(entry.ptr as *mut c_void);
            }
            moved
        }
    }

    pub fn rename_desktop(&mut self, index_1based: u32, new_name: &str) -> bool {
        if index_1based == 0 {
            return false;
        }
        let Some(mgr) = self.internal else {
            return false;
        };
        let target_idx = (index_1based - 1) as usize;
        unsafe {
            let entries = Self::enumerate_raw(mgr);
            let mut ok = false;
            if let Some(target) = entries.get(target_idx) {
                // IVirtualDesktopManagerInternal::SetDesktopName(IVirtualDesktop*, HSTRING)
                // Slot 15 on Win11 23H2 (< 26100), slot 16 on Win11 24H2 (>= 26100).
                let rename_slot = if self.os_build >= 26100 {
                    16usize
                } else {
                    15usize
                };
                let hname = HSTRING::from(new_name.trim());
                let vtbl_raw = *(mgr as *const *const unsafe extern "system" fn(
                    *mut c_void,
                    *mut IVirtualDesktopRaw,
                    *mut c_void,
                )
                    -> HRESULT);
                let set_name_fn = *vtbl_raw.add(rename_slot);
                let hstr_raw: *mut c_void = std::mem::transmute_copy(&hname);
                let hr = set_name_fn(mgr as *mut c_void, target.ptr, hstr_raw);
                ok = hr.is_ok();
                if !ok {
                    warn!("SetDesktopName failed (slot={rename_slot}, hr={hr:?})");
                }
            }
            for entry in entries {
                ((*(*entry.ptr).vtbl).release)(entry.ptr as *mut c_void);
            }
            ok
        }
    }

    pub fn delete_desktop(&mut self, index_1based: u32) -> bool {
        if index_1based == 0 {
            return false;
        }
        let Some(mgr) = self.internal else {
            return false;
        };
        let target_idx = (index_1based - 1) as usize;
        unsafe {
            let entries = Self::enumerate_raw(mgr);
            let mut ok = false;
            // Never delete the last remaining desktop
            if entries.len() > 1 && target_idx < entries.len() {
                let fallback_idx = if target_idx > 0 { target_idx - 1 } else { 1 };
                // IVirtualDesktopManagerInternal::RemoveDesktop(IVirtualDesktop*, IVirtualDesktop* fallback)
                // Slot 12 on Win11 23H2 (< 26100), slot 13 on Win11 24H2 (>= 26100).
                let remove_slot = if self.os_build >= 26100 {
                    13usize
                } else {
                    12usize
                };
                let vtbl_raw = *(mgr as *const *const unsafe extern "system" fn(
                    *mut c_void,
                    *mut IVirtualDesktopRaw,
                    *mut IVirtualDesktopRaw,
                )
                    -> HRESULT);
                let remove_fn = *vtbl_raw.add(remove_slot);
                let hr = remove_fn(
                    mgr as *mut c_void,
                    entries[target_idx].ptr,
                    entries[fallback_idx].ptr,
                );
                ok = hr.is_ok();
                if !ok {
                    warn!("RemoveDesktop failed (slot={remove_slot}, hr={hr:?})");
                }
            }
            for entry in entries {
                ((*(*entry.ptr).vtbl).release)(entry.ptr as *mut c_void);
            }
            ok
        }
    }

    pub fn cycle(&mut self, delta: i32, native_slide: bool) {
        if delta == 0 {
            return;
        }
        if self.internal.is_some() {
            let list = self.list_desktops();
            if list.len() <= 1 {
                return;
            }
            let cur = list.iter().position(|d| d.active).unwrap_or(0) as i32;
            let len = list.len() as i32;
            let target = (cur + delta).clamp(0, len - 1);
            if target == cur {
                return;
            }
            self.switch_to_index((target + 1) as u32, native_slide);
        } else {
            send_win_ctrl_arrow(delta > 0);
            if delta > 0 {
                self.fallback_index = self.fallback_index.saturating_add(1);
            } else if self.fallback_index > 1 {
                self.fallback_index -= 1;
            }
        }
    }

    unsafe fn enumerate_raw(mgr: *mut IVirtualDesktopManagerInternalRaw) -> Vec<DesktopEntry> {
        let mut arr_ptr: *mut c_void = std::ptr::null_mut();
        if ((*(*mgr).vtbl).get_desktops)(mgr as *mut c_void, &mut arr_ptr).is_err()
            || arr_ptr.is_null()
        {
            return Vec::new();
        }
        let arr = IObjectArray::from_raw(arr_ptr);
        let count = arr.GetCount().unwrap_or(0);
        let mut out = Vec::with_capacity(count as usize);

        for i in 0..count {
            let unk: Result<IUnknown, _> = arr.GetAt(i);
            if let Ok(item) = unk {
                let mut vd_ptr: *mut c_void = std::ptr::null_mut();
                let hr = (item.vtable().QueryInterface)(
                    item.as_raw(),
                    &IID_IVIRTUAL_DESKTOP_23H2,
                    &mut vd_ptr,
                );
                if hr.is_ok() && !vd_ptr.is_null() {
                    let vd = vd_ptr as *mut IVirtualDesktopRaw;
                    let mut id = GUID::zeroed();
                    let _ = ((*(*vd).vtbl).get_id)(vd_ptr, &mut id);

                    let mut hstr_raw: *mut c_void = std::ptr::null_mut();
                    let name = if ((*(*vd).vtbl).get_name)(vd_ptr, &mut hstr_raw).is_ok()
                        && !hstr_raw.is_null()
                    {
                        let hstr: HSTRING = std::mem::transmute(hstr_raw);
                        hstr.to_string_lossy()
                    } else {
                        String::new()
                    };

                    out.push(DesktopEntry { id, name, ptr: vd });
                }
            }
        }
        out
    }

    fn collect_occupied_desktop_ids(&self) -> HashSet<GUID> {
        let mut set = HashSet::new();
        let Some(ref mgr) = self.public_mgr else {
            return set;
        };

        struct Ctx<'a> {
            mgr: &'a IVirtualDesktopManager,
            set: &'a mut HashSet<GUID>,
        }

        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut Ctx);
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TOOLWINDOW.0) != 0 {
                return BOOL(1);
            }
            // Note: windows on OTHER virtual desktops are cloaked by DWM (DWM_CLOAKED_SHELL = 2),
            // so we allow cloaked-by-shell windows to count toward their desktop's occupied state!
            let mut cloaked: u32 = 0;
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut c_void,
                std::mem::size_of::<u32>() as u32,
            );
            if cloaked == 1 {
                // Cloaked by app itself (hidden UWP frame) -> skip
                return BOOL(1);
            }

            if let Ok(id) = ctx.mgr.GetWindowDesktopId(hwnd) {
                if id != GUID::zeroed() {
                    ctx.set.insert(id);
                }
            }
            BOOL(1)
        }

        let mut ctx = Ctx { mgr, set: &mut set };
        unsafe {
            let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut Ctx as isize));
        }
        set
    }
}

impl Drop for VirtualDesktopController {
    fn drop(&mut self) {
        if let Some(mgr) = self.internal.take() {
            unsafe {
                ((*(*mgr).vtbl).release)(mgr as *mut c_void);
            }
        }
        if let Some(vc) = self.view_collection.take() {
            unsafe {
                ((*(*vc).vtbl).release)(vc as *mut c_void);
            }
        }
        if let Some(pa) = self.pinned_apps.take() {
            unsafe {
                ((*(*pa).vtbl).release)(pa as *mut c_void);
            }
        }
    }
}

fn query_windows_build_number() -> u32 {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;

    let subkey: Vec<u16> = OsStr::new(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let valname: Vec<u16> = OsStr::new("CurrentBuildNumber")
        .encode_wide()
        .chain(Some(0))
        .collect();

    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            let mut buf = [0u16; 32];
            let mut bytes = (buf.len() * std::mem::size_of::<u16>()) as u32;
            let mut reg_type = REG_SZ;
            let ok = RegQueryValueExW(
                hkey,
                PCWSTR(valname.as_ptr()),
                None,
                Some(&mut reg_type),
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut bytes),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            if ok {
                let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let s = String::from_utf16_lossy(&buf[..end]);
                if let Ok(num) = s.trim().parse::<u32>() {
                    return num;
                }
            }
        }
    }
    22631
}

fn send_win_ctrl_arrow(right: bool) {
    let arrow = if right { VK_RIGHT } else { VK_LEFT };
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                ..Default::default()
            },
        },
    };
    let inputs = [
        key(VK_LWIN, false),
        key(VK_CONTROL, false),
        key(arrow, false),
        key(arrow, true),
        key(VK_CONTROL, true),
        key(VK_LWIN, true),
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

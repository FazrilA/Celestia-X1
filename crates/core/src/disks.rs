//! Native Windows Logical Disk & Volume Space Provider (`GetLogicalDrives`, `GetDiskFreeSpaceExW`, `GetVolumeInformationW`).
//! Zero subprocesses, < 0.5ms per scan.

use celestia_protocol::ipc::DiskDriveItem;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;

pub fn list_disk_drives() -> Vec<DiskDriveItem> {
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Vec::new();
    }

    let mut out = Vec::new();
    for bit in 0..26u32 {
        if (mask & (1u32 << bit)) == 0 {
            continue;
        }
        let letter_ch = (b'A' + bit as u8) as char;
        let root_str = format!("{letter_ch}:\\");
        let root_w: Vec<u16> = OsStr::new(&root_str).encode_wide().chain(Some(0)).collect();

        let dtype = unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) };
        if dtype != DRIVE_FIXED && dtype != DRIVE_REMOVABLE {
            continue;
        }

        let mut free_avail: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total_bytes),
                Some(&mut total_free),
            )
            .is_ok()
        };
        if !ok || total_bytes == 0 {
            continue;
        }

        let mut vol_buf = [0u16; 128];
        let label = unsafe {
            if GetVolumeInformationW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut vol_buf),
                None,
                None,
                None,
                None,
            )
            .is_ok()
            {
                let len = vol_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(vol_buf.len());
                String::from_utf16_lossy(&vol_buf[..len]).trim().to_string()
            } else {
                String::new()
            }
        };

        let gb_div = 1024.0 * 1024.0 * 1024.0;
        let total_gb = (total_bytes as f64 / gb_div) as f32;
        let free_gb = (total_free as f64 / gb_div) as f32;
        let used_bytes = total_bytes.saturating_sub(total_free);
        let used_gb = (used_bytes as f64 / gb_div) as f32;
        let used_percent = ((used_bytes as f64 / total_bytes as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u32;

        out.push(DiskDriveItem {
            letter: letter_ch.to_string(),
            label,
            total_gb: (total_gb * 10.0).round() / 10.0,
            used_gb: (used_gb * 10.0).round() / 10.0,
            free_gb: (free_gb * 10.0).round() / 10.0,
            used_percent,
            removable: dtype == DRIVE_REMOVABLE,
        });
    }
    out
}

pub fn open_drive_in_explorer(letter: &str) {
    let ch = letter
        .trim()
        .chars()
        .next()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .unwrap_or('C');
    let path = format!("{ch}:\\");
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}

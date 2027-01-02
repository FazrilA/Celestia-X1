//! Native Windows Logical Disk & Volume Space Provider (`GetLogicalDrives`, `GetDiskFreeSpaceExW`, `GetVolumeInformationW`).

use celestia_protocol::ipc::DiskDriveItem;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::mpsc::{self, Receiver, SyncSender};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;

pub fn start_disk_scan_worker(
    scan: impl Fn() -> Vec<DiskDriveItem> + Send + 'static,
) -> std::io::Result<(SyncSender<()>, Receiver<Vec<DiskDriveItem>>)> {
    let (request_tx, request_rx) = mpsc::sync_channel(1);
    let (result_tx, result_rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("celestia-disk-scan".into())
        .spawn(move || {
            // Storage drivers can stall; keep disk I/O off the core loop and outside CoreState.
            while request_rx.recv().is_ok() {
                while request_rx.try_recv().is_ok() {}
                if result_tx.send(scan()).is_err() {
                    break;
                }
            }
        })?;
    Ok((request_tx, result_rx))
}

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
    if let Err(err) = crate::launcher::shell_launch(&path, false) {
        tracing::warn!(%err, "Cannot open drive in Explorer");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn stalled_disk_scan_keeps_requests_nonblocking_and_coalesces_refreshes() {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (requests, results) = start_disk_scan_worker(move || {
            entered_tx.send(std::thread::current().id()).unwrap();
            release_rx.recv().unwrap()
        })
        .unwrap();
        requests.try_send(()).unwrap();
        let worker = entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_ne!(worker, std::thread::current().id());
        requests.try_send(()).unwrap();
        for _ in 0..100 {
            assert!(matches!(
                requests.try_send(()),
                Err(mpsc::TrySendError::Full(()))
            ));
        }
        assert!(results.try_recv().is_err());
        release_tx
            .send(vec![DiskDriveItem {
                letter: "X".into(),
                label: "Fake snapshot".into(),
                total_gb: 100.0,
                used_gb: 25.0,
                free_gb: 75.0,
                used_percent: 25,
                removable: false,
            }])
            .unwrap();
        let snapshot = results.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.len(), 1);
        assert_eq!(snapshot[0].label, "Fake snapshot");
        assert_eq!(snapshot[0].used_percent, 25);
        let mut drives = Vec::new();
        assert!(crate::apply_scan(&mut drives, snapshot.clone()));
        assert!(!crate::apply_scan(&mut drives, snapshot.clone()));
        drives[0].label.clear();
        assert!(crate::apply_scan(&mut drives, snapshot));
        assert_eq!(drives[0].label, "Fake snapshot");
        assert_eq!(
            entered_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            worker
        );
        drop(requests);
        release_tx.send(Vec::new()).unwrap();
        let empty = results.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(crate::apply_scan(&mut drives, empty));
        assert!(drives.is_empty());
        assert!(matches!(
            results.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }

    #[test]
    fn unread_disk_snapshots_apply_backpressure_only_to_the_worker() {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let (requests, results) = start_disk_scan_worker(move || {
            entered_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            Vec::new()
        })
        .unwrap();
        for _ in 0..2 {
            requests.try_send(()).unwrap();
            entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            release_tx.send(()).unwrap();
        }
        requests.try_send(()).unwrap();
        assert!(matches!(
            requests.try_send(()),
            Err(mpsc::TrySendError::Full(()))
        ));
        assert!(matches!(
            entered_rx.recv_timeout(Duration::from_millis(50)),
            Err(mpsc::RecvTimeoutError::Timeout)
        ));
        results.recv_timeout(Duration::from_secs(2)).unwrap();
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        drop(requests);
        release_tx.send(()).unwrap();
        for _ in 0..2 {
            results.recv_timeout(Duration::from_secs(2)).unwrap();
        }
        assert!(matches!(
            results.recv_timeout(Duration::from_secs(2)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
    }
}

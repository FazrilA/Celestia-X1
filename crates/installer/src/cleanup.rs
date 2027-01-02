//! Remove the running uninstaller only after its window and process have exited.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows::core::{w, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, BOOL, BOOLEAN, FILETIME, HANDLE, HLOCAL, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    CreateDirectoryW, FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
    BY_HANDLE_FILE_INFORMATION, FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
    WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE,
};

const ELEVATED_SCRATCH_SECURITY: PCWSTR =
    w!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;OW)S:(ML;OICI;NW;;;HI)");

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fingerprint {
    volume: u32,
    index: u64,
    length: u64,
    modified: u64,
}

#[derive(Serialize, Deserialize)]
struct Plan {
    original: PathBuf,
    fingerprint: Fingerprint,
    parent_pid: u32,
    parent_created: u64,
    #[serde(default)]
    operation_owner: Option<ProcessOwner>,
}

#[derive(Serialize, Deserialize)]
struct ProcessOwner {
    pid: u32,
    created: u64,
}

fn time(value: FILETIME) -> u64 {
    (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
}

fn fingerprint(file: &File) -> Result<Fingerprint> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe {
        GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info)?;
    }
    Ok(Fingerprint {
        volume: info.dwVolumeSerialNumber,
        index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        length: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        modified: time(info.ftLastWriteTime),
    })
}

fn created(process: HANDLE) -> Result<u64> {
    let (mut birth, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe { GetProcessTimes(process, &mut birth, &mut exit, &mut kernel, &mut user)? };
    Ok(time(birth))
}

fn verify_image(process: HANDLE, original: &Path) -> Result<()> {
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        )?
    };
    let image = PathBuf::from(String::from_utf16_lossy(&path[..len as usize])).canonicalize()?;
    if image != original {
        bail!("Cleanup parent identity changed");
    }
    Ok(())
}

fn operation_owner(
    args: impl Iterator<Item = String>,
    original: &Path,
) -> Result<Option<ProcessOwner>> {
    let mut args = args;
    let Some(_) = args.find(|arg| arg == "--operation-owner") else {
        return Ok(None);
    };
    let pid = args
        .next()
        .context("Missing cleanup operation owner")?
        .parse()
        .context("Invalid cleanup operation owner")?;
    let process = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            pid,
        )?
    };
    let result = (|| {
        verify_image(process, original)?;
        Ok(Some(ProcessOwner {
            pid,
            created: created(process)?,
        }))
    })();
    unsafe {
        let _ = CloseHandle(process);
    }
    result
}

fn create_scratch(path: &Path) -> Result<()> {
    if !crate::is_elevated() {
        return fs::create_dir(path).context("Could not create cleanup directory");
    }
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            ELEVATED_SCRATCH_SECURITY,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: BOOL(0),
        };
        let path = crate::to_wide(&path.to_string_lossy());
        let result = CreateDirectoryW(PCWSTR(path.as_ptr()), Some(&attributes));
        let _ = LocalFree(HLOCAL(descriptor.0));
        result.context("Could not create a protected elevated cleanup directory")
    }
}

pub(super) fn schedule(install_dir: &Path) -> Result<()> {
    let original = std::env::current_exe()?.canonicalize()?;
    let target = install_dir.canonicalize()?;
    if original.parent() != Some(target.as_path())
        || !original.file_name().is_some_and(|name| {
            name.to_string_lossy()
                .eq_ignore_ascii_case("celestia-setup.exe")
        })
    {
        bail!("Deferred cleanup is restricted to the current installed celestia-setup.exe");
    }
    let plan = Plan {
        fingerprint: fingerprint(&File::open(&original)?)?,
        operation_owner: operation_owner(std::env::args(), &original)?,
        original,
        parent_pid: std::process::id(),
        parent_created: created(unsafe { GetCurrentProcess() })?,
    };
    let scratch = std::env::temp_dir().join(format!(
        "Celestia-X1-uninstall-cleanup-{}-{}",
        plan.parent_pid,
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    create_scratch(&scratch)?;
    let result = (|| -> Result<()> {
        let helper = scratch.join("celestia-setup-cleanup.exe");
        let mut output = File::options().write(true).create_new(true).open(&helper)?;
        std::io::copy(&mut File::open(&plan.original)?, &mut output)?;
        drop(output);
        let mut helper_lock = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ.0)
            .open(&helper)?;
        let mut copied = Vec::new();
        helper_lock.read_to_end(&mut copied)?;
        if copied != fs::read(&plan.original)? {
            bail!("Cleanup helper changed before launch");
        }
        crate::hidden_command(&helper)
            .args([
                "--cleanup-after-exit",
                &plan.parent_pid.to_string(),
                "--cleanup-exe",
            ])
            .arg(&plan.original)
            // A writable Temp file must not supply deletion authority to an elevated helper.
            .env("CELESTIA_SETUP_CLEANUP_PLAN", serde_json::to_string(&plan)?)
            .current_dir(&scratch)
            .spawn()
            .context("Could not start deferred uninstaller cleanup")?;
        drop(helper_lock);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(scratch.join("celestia-setup-cleanup.exe"));
        let _ = fs::remove_dir(&scratch);
    }
    result?;
    crate::operation_log(format_args!(
        "Final setup removal is scheduled after this window closes. Cleanup diagnostics: {}",
        scratch.join("cleanup-result.log").display()
    ));
    Ok(())
}

fn delete_unchanged(original: &Path, expected: &Fingerprint) -> Result<()> {
    let file = match OpenOptions::new()
        .access_mode(0x0001_0000 | FILE_READ_ATTRIBUTES.0) // DELETE | FILE_READ_ATTRIBUTES
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(original)
    {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context("Could not open the original setup for cleanup"),
    };
    if fingerprint(&file)? != *expected {
        bail!("Setup changed after uninstall. The replacement was preserved.");
    }
    let disposition = FILE_DISPOSITION_INFO {
        DeleteFile: BOOLEAN(1),
    };
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            &disposition as *const _ as *const core::ffi::c_void,
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )?;
    }
    Ok(())
}

fn wait_for_exit(pid: u32, expected_created: u64, original: &Path) -> Result<()> {
    match unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            pid,
        )
    } {
        Ok(process) => {
            let result = (|| -> Result<()> {
                if created(process)? != expected_created {
                    return Ok(());
                }
                verify_image(process, original)?;
                if unsafe { WaitForSingleObject(process, u32::MAX) } != WAIT_OBJECT_0 {
                    bail!("Could not wait for the original uninstaller to exit");
                }
                Ok(())
            })();
            unsafe {
                let _ = CloseHandle(process);
            }
            result?;
        }
        Err(error) if error.code() == HRESULT::from_win32(87) => {}
        Err(error) => return Err(error).context("Could not verify the uninstalling process"),
    }
    Ok(())
}

fn finish(plan: &Plan, pid: u32, original: &Path) -> Result<()> {
    if pid != plan.parent_pid || original != plan.original {
        bail!("Cleanup arguments do not match the scheduled uninstall");
    }
    wait_for_exit(pid, plan.parent_created, &plan.original)?;
    if let Some(owner) = &plan.operation_owner {
        wait_for_exit(owner.pid, owner.created, &plan.original)?;
    }
    delete_unchanged(&plan.original, &plan.fingerprint)?;
    if let Some(parent) = plan.original.parent() {
        if let Err(error) = fs::remove_dir(parent) {
            if error.kind() != std::io::ErrorKind::DirectoryNotEmpty
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return Err(error).context("Could not remove the empty installation directory");
            }
        }
    }
    Ok(())
}

pub(super) fn run(pid: u32, original: &Path) -> Result<()> {
    let helper = std::env::current_exe()?;
    let scratch = helper
        .parent()
        .context("Missing cleanup helper directory")?;
    let result = (|| -> Result<()> {
        let plan: Plan = serde_json::from_str(
            &std::env::var("CELESTIA_SETUP_CLEANUP_PLAN")
                .context("Missing installer cleanup plan")?,
        )?;
        finish(&plan, pid, original)
    })();
    let diagnostic = match &result {
        Ok(()) => "Deferred setup cleanup completed.".to_owned(),
        Err(error) => {
            format!("Deferred setup cleanup failed. The remaining files were preserved.\n{error:#}")
        }
    };
    let _ = fs::write(scratch.join("cleanup-result.log"), diagnostic);
    // shortcut: the running helper remains in Temp, allow Windows/user temp cleanup to remove it later.
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevated_cleanup_security_descriptor_is_valid() {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                ELEVATED_SCRATCH_SECURITY,
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .unwrap();
            assert!(!descriptor.is_invalid());
            let _ = LocalFree(HLOCAL(descriptor.0));
        }
    }

    #[test]
    fn cleanup_scratch_is_new_and_cannot_reuse_a_preexisting_directory() {
        let scratch = std::env::temp_dir().join(format!(
            "cx1-cleanup-scratch-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        create_scratch(&scratch).unwrap();
        assert!(scratch.is_dir());
        assert!(create_scratch(&scratch).is_err());
        fs::remove_dir(scratch).unwrap();
    }

    #[test]
    fn cleanup_parent_fixture() {
        if let Ok(marker) = std::env::var("CELESTIA_INSTALLER_CLEANUP_FIXTURE") {
            fs::write(marker, b"ready").unwrap();
            let delay = std::env::var("CELESTIA_INSTALLER_CLEANUP_DELAY_MS")
                .ok()
                .and_then(|delay| delay.parse().ok())
                .unwrap_or(750);
            std::thread::sleep(std::time::Duration::from_millis(delay));
        }
    }

    #[test]
    fn deferred_cleanup_waits_for_worker_and_controlling_gui() {
        let scratch = std::env::temp_dir().join(format!(
            "cx1-cleanup-two-process-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&scratch).unwrap();
        let executable = scratch.join("celestia-setup.exe");
        fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
        let start = |name: &str, delay: &str| {
            let marker = scratch.join(name);
            let mut child = crate::hidden_command(&executable)
                .args(["--exact", "cleanup::tests::cleanup_parent_fixture"])
                .env("CELESTIA_INSTALLER_CLEANUP_FIXTURE", &marker)
                .env("CELESTIA_INSTALLER_CLEANUP_DELAY_MS", delay)
                .spawn()
                .unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !marker.exists() && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if !marker.exists() {
                let _ = child.kill();
                panic!("Cleanup holder fixture did not become ready");
            }
            child
        };
        let mut owner = start("owner-ready", "1500");
        let mut worker = start("worker-ready", "250");
        let plan = Plan {
            original: executable.canonicalize().unwrap(),
            fingerprint: fingerprint(&File::open(&executable).unwrap()).unwrap(),
            parent_pid: worker.id(),
            parent_created: created(HANDLE(worker.as_raw_handle())).unwrap(),
            operation_owner: Some(ProcessOwner {
                pid: owner.id(),
                created: created(HANDLE(owner.as_raw_handle())).unwrap(),
            }),
        };
        finish(&plan, worker.id(), &plan.original).unwrap();
        assert!(worker.try_wait().unwrap().is_some());
        assert!(owner.try_wait().unwrap().is_some());
        assert!(!executable.exists());
        fs::remove_file(scratch.join("owner-ready")).unwrap();
        fs::remove_file(scratch.join("worker-ready")).unwrap();
        fs::remove_dir(scratch).unwrap();
    }

    #[test]
    fn controlling_owner_requires_matching_image_and_process_instance() {
        let image = std::env::current_exe().unwrap().canonicalize().unwrap();
        let args = || {
            [
                "--operation-owner".to_owned(),
                std::process::id().to_string(),
            ]
            .into_iter()
        };
        let owner = operation_owner(args(), &image).unwrap().unwrap();
        assert_eq!(owner.pid, std::process::id());
        assert_eq!(
            owner.created,
            created(unsafe { GetCurrentProcess() }).unwrap()
        );
        assert!(operation_owner(args(), &image.with_file_name("other.exe")).is_err());
        assert!(
            operation_owner(["--operation-owner".into(), "0".into()].into_iter(), &image).is_err()
        );
        assert!(operation_owner(["--operation-owner".into()].into_iter(), &image).is_err());
        assert!(operation_owner(std::iter::empty(), &image)
            .unwrap()
            .is_none());
        wait_for_exit(owner.pid, owner.created + 1, &image).unwrap();
    }

    #[test]
    fn deferred_cleanup_waits_for_verified_process_exit() {
        let scratch = std::env::temp_dir().join(format!(
            "cx1-cleanup-wait-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&scratch).unwrap();
        let executable = scratch.join("celestia-setup.exe");
        let marker = scratch.join("ready.txt");
        fs::copy(std::env::current_exe().unwrap(), &executable).unwrap();
        let mut child = crate::hidden_command(&executable)
            .args([
                "--exact",
                "cleanup::tests::cleanup_parent_fixture",
                "--nocapture",
            ])
            .env("CELESTIA_INSTALLER_CLEANUP_FIXTURE", &marker)
            .spawn()
            .unwrap();
        let start = std::time::Instant::now();
        while !marker.exists() && start.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if !marker.exists() {
            let _ = child.kill();
            panic!("Cleanup parent fixture did not become ready");
        }
        assert!(child.try_wait().unwrap().is_none());
        let plan = Plan {
            original: executable.canonicalize().unwrap(),
            fingerprint: fingerprint(&File::open(&executable).unwrap()).unwrap(),
            parent_pid: child.id(),
            parent_created: created(HANDLE(child.as_raw_handle())).unwrap(),
            operation_owner: None,
        };
        finish(&plan, child.id(), &plan.original).unwrap();
        assert!(child.try_wait().unwrap().is_some());
        assert!(!executable.exists());
        assert!(marker.exists());
        fs::remove_file(marker).unwrap();
        fs::remove_dir(scratch).unwrap();
    }

    #[test]
    fn cleanup_rejects_changed_arguments_before_waiting_or_deleting() {
        let scratch = std::env::temp_dir().join(format!(
            "cx1-cleanup-identity-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&scratch).unwrap();
        let original = scratch.join("celestia-setup.exe");
        fs::write(&original, b"preserve").unwrap();
        let mut plan = Plan {
            fingerprint: fingerprint(&File::open(&original).unwrap()).unwrap(),
            original,
            parent_pid: std::process::id(),
            parent_created: created(unsafe { GetCurrentProcess() }).unwrap(),
            operation_owner: None,
        };
        assert!(finish(&plan, plan.parent_pid + 1, &plan.original).is_err());
        assert!(finish(&plan, plan.parent_pid, &scratch.join("other.exe")).is_err());
        plan.parent_pid = 0;
        plan.parent_created = 0;
        plan.operation_owner = Some(ProcessOwner {
            pid: std::process::id(),
            created: created(unsafe { GetCurrentProcess() }).unwrap(),
        });
        assert!(finish(&plan, 0, &plan.original).is_err());
        assert!(plan.original.exists());
        fs::remove_file(plan.original).unwrap();
        fs::remove_dir(scratch).unwrap();
    }

    #[test]
    fn deferred_cleanup_preserves_replacements_and_unrelated_files() {
        let scratch = std::env::temp_dir().join(format!(
            "cx1-cleanup-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&scratch).unwrap();
        let original = scratch.join("celestia-setup.exe");
        let unrelated = scratch.join("keep.txt");
        fs::write(&original, b"old").unwrap();
        fs::write(&unrelated, b"user file").unwrap();
        let old = fingerprint(&File::open(&original).unwrap()).unwrap();
        fs::write(&original, b"replacement").unwrap();
        assert!(delete_unchanged(&original, &old).is_err());
        assert_eq!(fs::read(&original).unwrap(), b"replacement");
        let new = fingerprint(&File::open(&original).unwrap()).unwrap();
        delete_unchanged(&original, &new).unwrap();
        assert!(!original.exists());
        assert!(unrelated.exists());
        fs::remove_file(unrelated).unwrap();
        fs::remove_dir(scratch).unwrap();
    }
}

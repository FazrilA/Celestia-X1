#![cfg_attr(not(test), windows_subsystem = "windows")]

//! Celestia-X1 Transactional Reversible Installer & 3-Way Clean Uninstaller (`celestia-setup.exe`)
//!
//! Design principles:
//! 1. Per-user installation with elevation when the on-demand helper or target cleanup requires it.
//! 2. Original Windows state snapshot (`install_manifest.json`) saved BEFORE making any change.
//! 3. Automatic transactional rollback if any step fails mid-installation.
//! 4. 3-Way Clean Uninstaller:
//!    - Mode 1 (`app-only`): Stops shell, restores Windows Explorer taskbar & registry, removes binaries/shortcuts, KEEPS user config (`~/.config/Celestia-X1`).
//!    - Mode 2 (`full`): Everything in Mode 1 + removes user config, lyrics cache, and backup folder.
//!    - Mode 3 (`rescue-only`): Restores Windows Explorer & taskbar immediately without removing files.
//! 5. Never overwrites registry values modified by the user after installation (3-way diff against manifest).
//! 6. Supports `--sandbox <dir>` for isolated automated dry-run verification without touching live registry/Start Menu!

use anyhow::{bail, Context, Result};
use celestia_protocol::{
    config_dir as default_user_config_dir, runtime_lease_path, KEYHOOK_TASK_NAME,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, LPARAM, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::TaskScheduler::{
    IExecAction2, ITaskService, TaskScheduler, TASK_ACTION_EXEC, TASK_CREATE_OR_UPDATE,
    TASK_INSTANCES_IGNORE_NEW, TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_HIGHEST,
};
use windows::Win32::System::Threading::WaitForSingleObject;
use windows::Win32::UI::Shell::{
    IShellLinkW, SHAppBarMessage, ShellExecuteExW, ShellLink, ABM_GETSTATE, ABM_SETSTATE,
    ABS_ALWAYSONTOP, APPBARDATA, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SW_HIDE};

mod cleanup;
mod elevated_log;
mod gui;
mod operation_log;
mod processes;
mod protected_operation;
use operation_log::{operation_log, with_operation_log, OperationEvent};

macro_rules! installer_log {
    ($($arg:tt)*) => { crate::operation_log(format_args!($($arg)*)) };
}

fn hidden_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0);
    command
}

struct SetupOperation(windows::Win32::Foundation::HANDLE);
impl SetupOperation {
    fn acquire(sandbox: bool) -> Result<Option<Self>> {
        if sandbox {
            return Ok(None);
        }
        let name = if cfg!(test) {
            format!("Local\\CelestiaX1SetupOperationTest-{}", std::process::id())
        } else {
            "Local\\CelestiaX1SetupOperation".into()
        };
        let mutex = unsafe {
            windows::Win32::System::Threading::CreateMutexW(
                None,
                false,
                PCWSTR(to_wide(&name).as_ptr()),
            )?
        };
        let wait = unsafe { WaitForSingleObject(mutex, 0) };
        if wait != windows::Win32::Foundation::WAIT_OBJECT_0
            && wait != windows::Win32::Foundation::WAIT_ABANDONED
        {
            unsafe {
                let _ = CloseHandle(mutex);
            }
            bail!("Another Celestia-X1 installation or uninstall is in progress. Wait for it to finish, then try again.");
        }
        Ok(Some(Self(mutex)))
    }
}
impl Drop for SetupOperation {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::System::Threading::ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

const APP_VERSION: &str = "0.5.0";
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "CelestiaX1";
const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CelestiaX1";
const WINLOGON_SUBKEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const UNINSTALL_VALUES: [&str; 8] = [
    "DisplayName",
    "DisplayVersion",
    "Publisher",
    "InstallLocation",
    "DisplayIcon",
    "UninstallString",
    "NoModify",
    "NoRepair",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InstallManifest {
    version: String,
    installed_at_utc: String,
    install_dir: String,
    config_dir: String,
    start_menu_dir: String,
    sandbox_mode: bool,
    #[serde(default)]
    helper_registered: bool,
    original_taskbar_state: u32,
    previous_run_value: Option<String>,
    written_run_value: Option<String>,
    previous_winlogon_shell: Option<String>,
    created_shortcuts: Vec<String>,
    installed_entries: Vec<String>,
}

struct RollbackState {
    sandbox: bool,
    created_files: Vec<PathBuf>,
    created_dirs: Vec<PathBuf>,
    created_shortcuts: Vec<PathBuf>,
    wrote_run_value: bool,
    previous_run_value: Option<String>,
    wrote_uninstall_key: bool,
    overwritten_files: Vec<(PathBuf, PathBuf)>,
    backup_dir: PathBuf,
    previous_uninstall: Vec<(&'static str, Option<(REG_VALUE_TYPE, Vec<u8>)>)>,
}

impl RollbackState {
    fn new(sandbox: bool, prev_run: Option<String>) -> Self {
        Self {
            sandbox,
            created_files: Vec::new(),
            created_dirs: Vec::new(),
            created_shortcuts: Vec::new(),
            wrote_run_value: false,
            previous_run_value: prev_run,
            wrote_uninstall_key: false,
            overwritten_files: Vec::new(),
            backup_dir: std::env::temp_dir().join(format!(
                "cx1-rollback-{}-{}",
                std::process::id(),
                Utc::now().timestamp_nanos_opt().unwrap_or_default()
            )),
            previous_uninstall: Vec::new(),
        }
    }

    fn track_file(&mut self, path: &Path) -> Result<()> {
        if path.exists() {
            if fs::symlink_metadata(path)?.file_type().is_symlink() {
                bail!(
                    "Refusing to replace linked installation file {}",
                    path.display()
                );
            }
            fs::create_dir_all(&self.backup_dir)?;
            let backup = self
                .backup_dir
                .join(self.overwritten_files.len().to_string());
            fs::copy(path, &backup).with_context(|| {
                format!("Cannot back up {} before replacing it", path.display())
            })?;
            self.overwritten_files.push((path.to_path_buf(), backup));
        } else {
            self.created_files.push(path.to_path_buf());
        }
        Ok(())
    }

    fn discard_backup(&self) {
        if self.backup_dir.exists() {
            if let Err(error) = fs::remove_dir_all(&self.backup_dir) {
                installer_log!(
                    "Warning: temporary rollback backup retained at {} ({error})",
                    self.backup_dir.display()
                );
            }
        }
    }

    fn rollback(&self) -> Result<()> {
        installer_log!("[Rollback] Installation interrupted or failed — reverting all changes...");
        let mut failures = Vec::new();
        for sc in self.created_shortcuts.iter().rev() {
            if let Err(error) = fs::remove_file(sc) {
                if error.kind() != io::ErrorKind::NotFound {
                    failures.push(format!("{} ({error})", sc.display()));
                }
            }
        }
        for f in self.created_files.iter().rev() {
            if let Err(error) = fs::remove_file(f) {
                if error.kind() != io::ErrorKind::NotFound {
                    failures.push(format!("{} ({error})", f.display()));
                }
            }
        }
        for (target, backup) in self.overwritten_files.iter().rev() {
            if let Err(error) = fs::copy(backup, target) {
                failures.push(format!("{} ({error})", target.display()));
            }
        }
        for d in self.created_dirs.iter().rev() {
            let _ = fs::remove_dir(d);
        }
        if !self.sandbox {
            if self.wrote_run_value {
                if let Some(ref old_val) = self.previous_run_value {
                    if let Err(error) = reg_set_sz(RUN_SUBKEY, RUN_VALUE_NAME, old_val) {
                        failures.push(error.to_string());
                    }
                } else {
                    if let Err(error) = reg_delete_value(RUN_SUBKEY, RUN_VALUE_NAME) {
                        failures.push(error.to_string());
                    }
                }
            }
            if self.wrote_uninstall_key {
                for (name, previous) in &self.previous_uninstall {
                    let result = if let Some((kind, data)) = previous {
                        reg_set_raw(UNINSTALL_SUBKEY, name, *kind, data)
                    } else {
                        reg_delete_value(UNINSTALL_SUBKEY, name)
                    };
                    if let Err(error) = result {
                        failures.push(error.to_string());
                    }
                }
            }
        }
        if !failures.is_empty() {
            bail!(
                "Rollback incomplete. Backup retained at {}. {}",
                self.backup_dir.display(),
                failures.join("; ")
            );
        }
        self.discard_backup();
        installer_log!("[Rollback] Previous files and Windows state restored.");
        Ok(())
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn reg_get_sz(subkey: &str, value_name: &str) -> Option<String> {
    unsafe {
        let sk = to_wide(subkey);
        let vn = to_wide(value_name);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sk.as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut vtype = REG_VALUE_TYPE(0);
        let mut byte_len: u32 = 0;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(vn.as_ptr()),
            None,
            Some(&mut vtype),
            None,
            Some(&mut byte_len),
        )
        .is_ok();
        if !ok || byte_len == 0 {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (byte_len as usize + 1) / 2];
        let ok2 = RegQueryValueExW(
            hkey,
            PCWSTR(vn.as_ptr()),
            None,
            Some(&mut vtype),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok2 {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

fn reg_set_sz(subkey: &str, value_name: &str, data: &str) -> Result<()> {
    unsafe {
        let sk = to_wide(subkey);
        let vn = to_wide(value_name);
        let val = to_wide(data);
        let mut hkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sk.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .context("RegCreateKeyExW failed")?;

        let bytes = std::slice::from_raw_parts(
            val.as_ptr() as *const u8,
            val.len() * std::mem::size_of::<u16>(),
        );
        let res = RegSetValueExW(hkey, PCWSTR(vn.as_ptr()), 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(hkey);
        res.ok().context("RegSetValueExW(REG_SZ) failed")
    }
}

fn reg_set_dword(subkey: &str, value_name: &str, data: u32) -> Result<()> {
    unsafe {
        let sk = to_wide(subkey);
        let vn = to_wide(value_name);
        let mut hkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sk.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .context("RegCreateKeyExW failed")?;

        let bytes = data.to_le_bytes();
        let res = RegSetValueExW(hkey, PCWSTR(vn.as_ptr()), 0, REG_DWORD, Some(&bytes));
        let _ = RegCloseKey(hkey);
        res.ok().context("RegSetValueExW(REG_DWORD) failed")
    }
}

fn reg_get_raw(subkey: &str, name: &str) -> Result<Option<(REG_VALUE_TYPE, Vec<u8>)>> {
    unsafe {
        let mut key = HKEY::default();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(to_wide(subkey).as_ptr()),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        );
        if status == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        status.ok()?;
        let result = (|| -> Result<_> {
            let mut kind = REG_VALUE_TYPE(0);
            let mut len = 0;
            let name = to_wide(name);
            let status = RegQueryValueExW(
                key,
                PCWSTR(name.as_ptr()),
                None,
                Some(&mut kind),
                None,
                Some(&mut len),
            );
            if status == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            status.ok()?;
            let mut bytes = vec![0; len as usize];
            RegQueryValueExW(
                key,
                PCWSTR(name.as_ptr()),
                None,
                Some(&mut kind),
                Some(bytes.as_mut_ptr()),
                Some(&mut len),
            )
            .ok()?;
            bytes.truncate(len as usize);
            Ok(Some((kind, bytes)))
        })();
        let _ = RegCloseKey(key);
        result
    }
}

fn reg_set_raw(subkey: &str, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) -> Result<()> {
    unsafe {
        let mut key = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(to_wide(subkey).as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .ok()?;
        let status = RegSetValueExW(key, PCWSTR(to_wide(name).as_ptr()), 0, kind, Some(bytes));
        let _ = RegCloseKey(key);
        status.ok()?;
        Ok(())
    }
}

fn reg_delete_value(subkey: &str, value_name: &str) -> Result<()> {
    unsafe {
        let sk = to_wide(subkey);
        let vn = to_wide(value_name);
        let mut hkey = HKEY::default();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sk.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if status == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        status.ok()?;
        let result = RegDeleteValueW(hkey, PCWSTR(vn.as_ptr()));
        let _ = RegCloseKey(hkey);
        if result != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
            result.ok()?;
        }
        Ok(())
    }
}

fn reg_delete_tree(subkey: &str) -> Result<()> {
    unsafe {
        let sk = to_wide(subkey);
        let result = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()));
        if result != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
            result.ok()?;
        }
        Ok(())
    }
}

fn query_taskbar_state() -> u32 {
    unsafe {
        let primary = to_wide("Shell_TrayWnd");
        if let Ok(hwnd) = FindWindowW(PCWSTR(primary.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: hwnd,
                    ..Default::default()
                };
                return SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32;
            }
        }
    }
    ABS_ALWAYSONTOP
}

fn shell_path_wide(path: &Path) -> Vec<u16> {
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    // Shell COM rejects the verbatim prefixes returned by filesystem canonicalization.
    if let Some(std::path::Component::Prefix(prefix)) = path.components().next() {
        match prefix.kind() {
            std::path::Prefix::VerbatimDisk(_) => {
                wide.drain(..4);
            }
            std::path::Prefix::VerbatimUNC(..) => {
                wide.splice(..8, r"\\".encode_utf16());
            }
            _ => {}
        }
    }
    wide.push(0);
    wide
}

fn shell_path_text(path: &Path) -> String {
    let wide = shell_path_wide(path);
    String::from_utf16_lossy(&wide[..wide.len() - 1])
}

fn create_shortcut(
    lnk_path: &Path,
    target_exe: &Path,
    args: &str,
    work_dir: &Path,
    description: &str,
) -> Result<()> {
    if let Some(parent) = lnk_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let result = (|| unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .context("CoCreateInstance(ShellLink) failed")?;
        let target_w = shell_path_wide(target_exe);
        let args_w = to_wide(args);
        let dir_w = shell_path_wide(work_dir);
        let desc_w = to_wide(description);
        link.SetPath(PCWSTR(target_w.as_ptr()))?;
        if !args.is_empty() {
            link.SetArguments(PCWSTR(args_w.as_ptr()))?;
        }
        link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()))?;
        link.SetDescription(PCWSTR(desc_w.as_ptr()))?;
        link.SetIconLocation(PCWSTR(target_w.as_ptr()), 0)?;

        let pf: IPersistFile = link.cast()?;
        let out_w = shell_path_wide(lnk_path);
        pf.Save(PCWSTR(out_w.as_ptr()), true)?;
        Ok(())
    })();
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
    result
}

fn register_keyhook_task(exe: &Path) -> Result<()> {
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let result = (|| -> Result<()> {
        let service: ITaskService =
            unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }?;
        unsafe {
            service.Connect(
                &Default::default(),
                &Default::default(),
                &Default::default(),
                &Default::default(),
            )?
        };
        let root = unsafe { service.GetFolder(&windows::core::BSTR::from("\\"))? };
        let definition = unsafe { service.NewTask(0)? };
        unsafe {
            let principal = definition.Principal()?;
            principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
            principal.SetRunLevel(TASK_RUNLEVEL_HIGHEST)?;
            let settings = definition.Settings()?;
            settings.SetHidden(VARIANT_TRUE)?;
            settings.SetAllowDemandStart(VARIANT_TRUE)?;
            settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
            settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;
            settings.SetExecutionTimeLimit(&windows::core::BSTR::from("PT0S"))?;
            settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)?;
            // Core starts the helper on demand. No privileged process at logon without the shell.
            let action = definition.Actions()?.Create(TASK_ACTION_EXEC)?;
            let exec: IExecAction2 = action.cast()?;
            exec.SetPath(&windows::core::BSTR::from(shell_path_text(exe)))?;
            exec.SetArguments(&windows::core::BSTR::from("--keyhook"))?;
            if let Some(dir) = exe.parent() {
                exec.SetWorkingDirectory(&windows::core::BSTR::from(shell_path_text(dir)))?;
            }
            let mut xml = windows::core::BSTR::new();
            definition.XmlText(&mut xml)?;
            root.RegisterTask(
                &windows::core::BSTR::from(KEYHOOK_TASK_NAME),
                &xml,
                TASK_CREATE_OR_UPDATE.0,
                &Default::default(),
                &Default::default(),
                TASK_LOGON_INTERACTIVE_TOKEN,
                &Default::default(),
            )?;
        }
        Ok(())
    })();
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
    result
}

fn delete_keyhook_task() -> bool {
    let result = match delete_keyhook_task_direct() {
        Err(_) if !is_elevated() => run_installer_elevated("--delete-keyhook-task"),
        result => result,
    };
    if let Err(error) = result {
        installer_log!("Warning: could not remove the keyboard and usage helper task ({error:#}).");
        false
    } else {
        true
    }
}

fn delete_keyhook_task_direct() -> Result<()> {
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let result = (|| -> Result<()> {
        let service: ITaskService =
            unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }?;
        unsafe {
            service.Connect(
                &Default::default(),
                &Default::default(),
                &Default::default(),
                &Default::default(),
            )?;
            let root = service.GetFolder(&windows::core::BSTR::from("\\"))?;
            match root.DeleteTask(&windows::core::BSTR::from(KEYHOOK_TASK_NAME), 0) {
                Ok(()) => Ok(()),
                Err(error) if error.code().0 as u32 == 0x80070002 => Ok(()),
                Err(error) => Err(error.into()),
            }
        }
    })();
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
    result
}

fn run_installer_elevated(args: &str) -> Result<()> {
    let Ok(exe) = std::env::current_exe() else {
        bail!("cannot resolve current installer path");
    };
    let mut log = elevated_log::ElevatedLog::new()?;
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let file = shell_path_wide(&exe);
    let params = to_wide(&format!("{args} --log-pipe \"{}\"", log.name()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let result = unsafe { ShellExecuteExW(&mut info) };
    if com.is_ok() {
        unsafe { CoUninitialize() };
    }
    match result {
        Ok(()) => {
            if !info.hProcess.is_invalid() {
                unsafe {
                    let result = log.wait(info.hProcess, 30_000);
                    if result.is_err() {
                        // Closing the private channel tells the helper to exit before a retry.
                        drop(log);
                        if WaitForSingleObject(info.hProcess, 3000)
                            != windows::Win32::Foundation::WAIT_OBJECT_0
                        {
                            let _ = windows::Win32::System::Threading::TerminateProcess(
                                info.hProcess,
                                1,
                            );
                            if WaitForSingleObject(info.hProcess, 3000)
                                != windows::Win32::Foundation::WAIT_OBJECT_0
                            {
                                let _ = CloseHandle(info.hProcess);
                                return result.map(|_| ()).context("The elevated helper could not be confirmed stopped. Its operation is incomplete. Do not retry until this helper finishes.");
                            }
                        }
                    }
                    let _ = CloseHandle(info.hProcess);
                    let code = result?;
                    if code == 0 {
                        return Ok(());
                    }
                    let message =
                        windows::core::Error::from_hresult(windows::core::HRESULT(code as i32));
                    bail!("Elevated installer failed with code 0x{code:08X} ({message}). No success was reported.");
                }
            }
            bail!("missing elevated installer process handle")
        }
        Err(err) => Err(err.into()),
    }
}

fn is_elevated() -> bool {
    use windows::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = windows::Win32::Foundation::HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut core::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(token);
        ok && elevation.TokenIsElevated != 0
    }
}

fn ensure_keyhook_task(exe: &Path) -> bool {
    let result = if is_elevated() {
        register_keyhook_task(exe)
    } else {
        run_installer_elevated(&format!("--register-keyhook-task \"{}\"", exe.display()))
    };
    match result {
        Ok(()) => {
            installer_log!("  Keyboard and usage helper registered.");
            true
        }
        Err(err) => {
            installer_log!(
                "  Note: helper not registered ({err}). Automatic local counters are unavailable."
            );
            false
        }
    }
}

fn program_files_dir() -> PathBuf {
    std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
}

fn default_install_dir() -> PathBuf {
    program_files_dir().join("Celestia-X1")
}

fn preferred_install_dir(sandbox_root: Option<&Path>) -> PathBuf {
    fs::read(backup_manifest_path(sandbox_root))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<InstallManifest>(&bytes).ok())
        .filter(|manifest| {
            manifest.sandbox_mode == sandbox_root.is_some()
                && validate_manifest_paths(manifest, sandbox_root).is_ok()
        })
        .map(|manifest| PathBuf::from(manifest.install_dir))
        .unwrap_or_else(|| {
            sandbox_root
                .map(|root| root.join("InstalledApp"))
                .unwrap_or_else(default_install_dir)
        })
}

fn backup_manifest_path(sandbox_root: Option<&Path>) -> PathBuf {
    if let Some(sb) = sandbox_root {
        return sb.join("backup").join("install_manifest.json");
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local)
            .join("Celestia-X1")
            .join("backup")
            .join("install_manifest.json")
    } else {
        PathBuf::from("install_manifest.json")
    }
}

fn start_menu_programs_dir(sandbox_root: Option<&Path>) -> PathBuf {
    if let Some(sb) = sandbox_root {
        return sb.join("StartMenu").join("Celestia-X1");
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Celestia-X1")
    } else {
        PathBuf::from("StartMenu").join("Celestia-X1")
    }
}

fn uninstall_gui_args(sandbox_root: Option<&Path>) -> Result<String> {
    Ok(if let Some(root) = sandbox_root {
        // Keep relative sandboxes absolute and avoid a quoted trailing backslash.
        format!(
            "--gui --uninstall --sandbox \"{}\"",
            std::path::absolute(root)?.join(".").display()
        )
    } else {
        "--gui --uninstall".into()
    })
}

fn copy_dir_recursive_tracked(
    src: &Path,
    dst: &Path,
    rb: &mut RollbackState,
    installed_entries: &mut Vec<String>,
) -> Result<()> {
    if !dst.exists() {
        fs::create_dir_all(dst)?;
        rb.created_dirs.push(dst.to_path_buf());
    }
    if fs::symlink_metadata(dst)?.file_type().is_symlink() {
        bail!("Refusing linked installation directory {}", dst.display());
    }
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let s_path = entry.path();
        if entry.file_type()?.is_symlink() {
            bail!("Bundle contains a linked entry {}", s_path.display());
        }
        let file_name = entry.file_name();
        let d_path = dst.join(&file_name);
        if s_path.is_dir() {
            copy_dir_recursive_tracked(&s_path, &d_path, rb, installed_entries)?;
        } else {
            if s_path != d_path {
                rb.track_file(&d_path)?;
                fs::copy(&s_path, &d_path).with_context(|| {
                    format!(
                        "Failed copying {} -> {}",
                        s_path.display(),
                        d_path.display()
                    )
                })?;
            }
            installed_entries.push(d_path.to_string_lossy().to_string());
        }
    }
    Ok(())
}

fn prepare_installation(install_dir: &Path) -> Result<processes::PreparationGuard> {
    match processes::prepare_target(install_dir) {
        Ok(guard) => Ok(guard),
        Err(error) if processes::permissions_denied(&error) && !is_elevated() => {
            installer_log!("Target Celestia processes need administrator approval to exit.");
            run_installer_elevated(&format!(
                "--prepare-target \"{}\"",
                std::path::absolute(install_dir)?.join(".").display()
            ))?;
            processes::prepare_target(install_dir)
        }
        Err(error) => Err(error),
    }
}

fn canonical_destination(path: &Path) -> Result<PathBuf> {
    let mut existing = std::path::absolute(path)?;
    let mut suffix = Vec::new();
    while !existing.try_exists()? {
        suffix.push(
            existing
                .file_name()
                .context("Installation drive is unavailable")?
                .to_os_string(),
        );
        if !existing.pop() {
            bail!("Installation drive is unavailable");
        }
    }
    let mut canonical = existing.canonicalize()?;
    for part in suffix.into_iter().rev() {
        canonical.push(part);
    }
    Ok(canonical)
}

fn restore_taskbar_state(state_val: u32) {
    unsafe {
        let primary = to_wide("Shell_TrayWnd");
        if let Ok(hwnd) = FindWindowW(PCWSTR(primary.as_ptr()), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: hwnd,
                    lParam: LPARAM(state_val as isize),
                    ..Default::default()
                };
                SHAppBarMessage(ABM_SETSTATE, &mut abd);
            }
        }
    }
    let _ = fs::remove_file(runtime_lease_path());
}

fn run_install(
    source_dir: &Path,
    target_dir: &Path,
    autostart: bool,
    create_shortcuts: bool,
    sandbox_root: Option<&Path>,
    simulate_failure: bool,
) -> Result<()> {
    let source_dir = std::path::absolute(source_dir)?;
    let target_dir = std::path::absolute(target_dir)?;
    let (source_dir, target_dir) = (source_dir.as_path(), target_dir.as_path());
    let sandbox = sandbox_root.is_some();
    if !source_dir.join("Celestia-X1.exe").exists()
        || !source_dir.join("celestia_core.dll").exists()
        || !source_dir.join("celestia_ui.dll").exists()
    {
        bail!(
            "Source bundle '{}' is missing Celestia-X1.exe, celestia_core.dll, or celestia_ui.dll. Choose a complete bundle or download Setup again.",
            source_dir.display()
        );
    }
    let canonical_source = source_dir.canonicalize()?;
    let absolute_target = canonical_destination(target_dir)?;
    if let Some(root) = sandbox_root {
        let root = canonical_destination(root)?;
        if absolute_target == root || !absolute_target.starts_with(root) {
            bail!("Sandbox installation target must be inside its sandbox directory. No files were changed.");
        }
    }
    if canonical_source != absolute_target
        && (absolute_target.starts_with(&canonical_source)
            || canonical_source.starts_with(&absolute_target))
    {
        bail!("Source bundle and installation directory must not contain each other");
    }
    if canonical_source != absolute_target
        && std::env::current_exe()
            .ok()
            .and_then(|path| path.canonicalize().ok())
            .is_some_and(|path| path.parent() == Some(absolute_target.as_path()))
    {
        bail!("To replace this running Setup executable, run Setup from the downloaded package outside the installation folder. No files were replaced.");
    }
    let (source_dir, target_dir) = (canonical_source.as_path(), absolute_target.as_path());

    if !sandbox && protected_operation::needs_elevation(target_dir)? {
        let source = shell_path_text(&source_dir.join("."));
        let target = shell_path_text(&target_dir.join("."));
        installer_log!(
            "Administrator approval is required to install or update files in Program Files."
        );
        return protected_operation::run(&format!(
            "--cli install --source \"{source}\" --dir \"{target}\"{}{}{}",
            if autostart { " --autostart" } else { "" },
            if create_shortcuts {
                ""
            } else {
                " --no-shortcuts"
            },
            if simulate_failure {
                " --simulate-failure"
            } else {
                ""
            },
        ));
    }
    let _operation = SetupOperation::acquire(sandbox)?;

    installer_log!("=== Celestia-X1 Reversible Installer v{APP_VERSION} ===");
    installer_log!("  Source : {}", shell_path_text(source_dir));
    installer_log!("  Target : {}", shell_path_text(target_dir));
    installer_log!(
        "  AutoStart : {autostart} | Shortcuts : {create_shortcuts} | Sandbox : {sandbox}"
    );

    let _preparation = if !sandbox {
        Some(prepare_installation(target_dir)?)
    } else {
        None
    };
    if sandbox {
        processes::verify_replaceable(target_dir)?;
    }

    // 1. Capture original Windows state snapshot BEFORE touching anything
    let manifest_path = backup_manifest_path(sandbox_root);
    let previous_manifest: Option<InstallManifest> = fs::read(&manifest_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|m: &InstallManifest| {
            Path::new(&m.install_dir)
                .canonicalize()
                .is_ok_and(|previous| previous == absolute_target)
                && m.sandbox_mode == sandbox
        });
    let current_run = if sandbox {
        None
    } else {
        reg_get_sz(RUN_SUBKEY, RUN_VALUE_NAME)
    };
    let prev_run = previous_manifest
        .as_ref()
        .map(|m| m.previous_run_value.clone())
        .unwrap_or_else(|| current_run.clone());
    let prev_winlogon = if sandbox {
        None
    } else {
        reg_get_sz(WINLOGON_SUBKEY, "Shell")
    };
    let orig_tb_state = if sandbox {
        ABS_ALWAYSONTOP
    } else {
        query_taskbar_state()
    };
    let config_dir = if let Some(sb) = sandbox_root {
        sb.join("UserConfig").join("Celestia-X1")
    } else {
        default_user_config_dir()
    };
    let sm_dir = start_menu_programs_dir(sandbox_root);
    let mut rb = RollbackState::new(sandbox, current_run);
    let mut installed_entries = Vec::new();
    let mut created_shortcuts = Vec::new();

    let result: Result<()> = (|| {
        // 2. Copy release bundle into target_dir
        installer_log!("[1/4] Staging Celestia-X1 binaries & Qt runtime...");
        copy_dir_recursive_tracked(source_dir, target_dir, &mut rb, &mut installed_entries)?;

        if simulate_failure {
            bail!("Simulated mid-install failure to verify transactional rollback");
        }

        // 3. Create Start Menu shortcuts (Main Shell + Emergency Rescue + Uninstaller)
        if create_shortcuts {
            installer_log!("[2/4] Creating Start Menu shortcuts...");
            if !sm_dir.exists() {
                fs::create_dir_all(&sm_dir)?;
                rb.created_dirs.push(sm_dir.clone());
            }

            let main_lnk = sm_dir.join("Celestia-X1.lnk");
            rb.track_file(&main_lnk)?;
            create_shortcut(
                &main_lnk,
                &target_dir.join("Celestia-X1.exe"),
                "",
                target_dir,
                "Launch Celestia-X1 Desktop Shell",
            )?;
            rb.created_shortcuts.push(main_lnk.clone());
            created_shortcuts.push(main_lnk.to_string_lossy().to_string());

            let rescue_lnk = sm_dir.join("Celestia-X1 Emergency Rescue.lnk");
            rb.track_file(&rescue_lnk)?;
            create_shortcut(
                &rescue_lnk,
                &target_dir.join("celestia-rescue.exe"),
                "",
                target_dir,
                "Instantly restore default Windows Explorer & Taskbar",
            )?;
            rb.created_shortcuts.push(rescue_lnk.clone());
            created_shortcuts.push(rescue_lnk.to_string_lossy().to_string());

            let uninst_lnk = sm_dir.join("Uninstall Celestia-X1.lnk");
            rb.track_file(&uninst_lnk)?;
            create_shortcut(
                &uninst_lnk,
                &target_dir.join("celestia-setup.exe"),
                &uninstall_gui_args(sandbox_root)?,
                target_dir,
                "Cleanly uninstall Celestia-X1 and restore Windows settings",
            )?;
            rb.created_shortcuts.push(uninst_lnk.clone());
            created_shortcuts.push(uninst_lnk.to_string_lossy().to_string());
        } else {
            installer_log!("[2/4] Skipping Start Menu shortcuts (--no-shortcuts).");
        }

        // 4. Register Auto-Start (optional) & Windows Installed Apps entry (per-user HKCU)
        let mut written_run_value = None;
        if !sandbox {
            installer_log!("[3/4] Registering per-user Windows Installed Apps entry...");
            rb.previous_uninstall = UNINSTALL_VALUES
                .into_iter()
                .map(|name| Ok((name, reg_get_raw(UNINSTALL_SUBKEY, name)?)))
                .collect::<Result<_>>()?;
            rb.wrote_uninstall_key = true;
            let core_exe = shell_path_text(&target_dir.join("Celestia-X1.exe"));
            let setup_exe = shell_path_text(&target_dir.join("celestia-setup.exe"));
            if autostart {
                let run_cmd = format!("\"{core_exe}\"");
                reg_set_sz(RUN_SUBKEY, RUN_VALUE_NAME, &run_cmd)?;
                rb.wrote_run_value = true;
                written_run_value = Some(run_cmd);
            } else if previous_manifest
                .as_ref()
                .and_then(|m| m.written_run_value.as_ref())
                .is_some_and(|written| rb.previous_run_value.as_ref() == Some(written))
            {
                reg_delete_value(RUN_SUBKEY, RUN_VALUE_NAME)?;
                rb.wrote_run_value = true;
            }

            reg_set_sz(UNINSTALL_SUBKEY, "DisplayName", "Celestia-X1 Desktop Shell")?;
            reg_set_sz(UNINSTALL_SUBKEY, "DisplayVersion", APP_VERSION)?;
            reg_set_sz(UNINSTALL_SUBKEY, "Publisher", "Celestia-X1")?;
            reg_set_sz(
                UNINSTALL_SUBKEY,
                "InstallLocation",
                &shell_path_text(target_dir),
            )?;
            reg_set_sz(UNINSTALL_SUBKEY, "DisplayIcon", &core_exe)?;
            reg_set_sz(
                UNINSTALL_SUBKEY,
                "UninstallString",
                &format!("\"{setup_exe}\" --gui --uninstall"),
            )?;
            reg_set_dword(UNINSTALL_SUBKEY, "NoModify", 1)?;
            reg_set_dword(UNINSTALL_SUBKEY, "NoRepair", 0)?;
            rb.wrote_uninstall_key = true;
        } else {
            installer_log!("[3/4] Sandbox mode: skipping live HKCU registry writes.");
        }

        // 5. Persist reversible backup manifest atomically
        installer_log!("[4/4] Saving original state backup manifest...");
        if let Some(parent) = manifest_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut manifest = InstallManifest {
            version: APP_VERSION.to_string(),
            installed_at_utc: Utc::now().to_rfc3339(),
            install_dir: target_dir.to_string_lossy().to_string(),
            config_dir: config_dir.to_string_lossy().to_string(),
            start_menu_dir: sm_dir.to_string_lossy().to_string(),
            sandbox_mode: sandbox,
            helper_registered: false,
            original_taskbar_state: previous_manifest
                .as_ref()
                .map(|m| m.original_taskbar_state)
                .unwrap_or(orig_tb_state),
            previous_run_value: prev_run,
            written_run_value,
            previous_winlogon_shell: previous_manifest
                .as_ref()
                .map(|m| m.previous_winlogon_shell.clone())
                .unwrap_or(prev_winlogon),
            created_shortcuts,
            installed_entries,
        };
        let json = serde_json::to_string_pretty(&manifest)?;
        rb.track_file(&manifest_path)?;
        let tmp = manifest_path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &manifest_path)?;
        // Register the optional helper after the last mandatory step so rollback never retargets it.
        if !sandbox {
            installer_log!("Registering the on-demand keyboard and local usage helper...");
            manifest.helper_registered = ensure_keyhook_task(&target_dir.join("Celestia-X1.exe"));
            if manifest.helper_registered {
                let metadata = (|| -> Result<()> {
                    fs::write(&tmp, serde_json::to_vec_pretty(&manifest)?)?;
                    fs::rename(&tmp, &manifest_path)?;
                    Ok(())
                })();
                if let Err(error) = metadata {
                    installer_log!("Warning: helper is registered, but its manifest status could not be updated ({error:#}).");
                }
            }
        }
        Ok(())
    })();

    if let Err(err) = result {
        if let Err(rollback) = rb.rollback() {
            installer_log!("{rollback:#}");
            return Err(err.context(rollback.to_string()));
        }
        return Err(err);
    }
    rb.discard_backup();

    installer_log!(
        "\nInstallation complete! Backup manifest saved at: {}",
        manifest_path.display()
    );
    installer_log!(
        "Emergency Rescue is available anytime via Start Menu -> Celestia-X1 Emergency Rescue."
    );
    Ok(())
}

fn run_uninstall(mode: &str, sandbox_root: Option<&Path>) -> Result<()> {
    if !matches!(mode, "app-only" | "full" | "rescue-only") {
        bail!("Unknown uninstall mode: {mode}");
    }
    let manifest_path = backup_manifest_path(sandbox_root);
    let manifest_bytes = fs::read(&manifest_path).ok();
    let manifest: Option<InstallManifest> = manifest_bytes
        .as_deref()
        .and_then(|bytes| serde_json::from_slice(bytes).ok());

    // A missing sandbox manifest must never fall back to live installation paths.
    if sandbox_root.is_some() && !manifest.as_ref().map(|m| m.sandbox_mode).unwrap_or(false) {
        bail!("Sandbox uninstall requires a valid sandbox installation manifest");
    }

    let sandbox =
        sandbox_root.is_some() || manifest.as_ref().map(|m| m.sandbox_mode).unwrap_or(false);
    if manifest.is_none() && mode != "rescue-only" {
        bail!("The installation manifest is missing or unreadable. Re-run Setup from the downloaded package to repair the installation before uninstalling. No files were removed.");
    }
    if let Some(manifest) = &manifest {
        validate_manifest_paths(manifest, sandbox_root)?;
    }
    let install_dir = manifest
        .as_ref()
        .map(|m| PathBuf::from(&m.install_dir))
        .unwrap_or_else(default_install_dir);
    if !sandbox && protected_operation::needs_elevation(&install_dir)? {
        installer_log!("Administrator approval is required to remove files from Program Files.");
        return protected_operation::run(&format!("--cli uninstall --mode {mode}"));
    }
    let _operation = SetupOperation::acquire(sandbox)?;
    if fs::read(&manifest_path).ok() != manifest_bytes {
        bail!("The installation changed while preparing uninstall. No files were removed. Try again after the other operation finishes.");
    }
    let config_dir = manifest
        .as_ref()
        .map(|m| PathBuf::from(&m.config_dir))
        .unwrap_or_else(default_user_config_dir);
    let sm_dir = manifest
        .as_ref()
        .map(|m| PathBuf::from(&m.start_menu_dir))
        .unwrap_or_else(|| start_menu_programs_dir(sandbox_root));

    installer_log!("=== Celestia-X1 3-Way Clean Uninstaller (mode: {mode}) ===");

    // Step 1: Always stop running shell & restore Windows Explorer taskbar first!
    let _preparation = if !sandbox {
        Some(prepare_installation(&install_dir)?)
    } else {
        None
    };
    if !sandbox {
        installer_log!("[1/4] Stopping Celestia-X1 & restoring Windows Explorer taskbar...");
        let orig_tb = manifest
            .as_ref()
            .map(|m| m.original_taskbar_state)
            .unwrap_or(ABS_ALWAYSONTOP);
        if _preparation
            .as_ref()
            .is_some_and(|guard| guard.may_restore_desktop())
        {
            restore_taskbar_state(orig_tb);
        }
    }

    if mode == "rescue-only" {
        if sandbox {
            installer_log!("Sandbox rescue completed without changing the Windows desktop. Installed files were preserved.");
        } else if _preparation
            .as_ref()
            .is_some_and(|guard| guard.may_restore_desktop())
        {
            installer_log!("Windows Explorer & Taskbar restored. Installed files were preserved.");
        } else {
            installer_log!("Desktop restoration was skipped because another Celestia copy owns the desktop. Installed files were preserved.");
        }
        return Ok(());
    }

    // Step 2: 3-Way Registry Restoration (never clobber user-modified values!)
    if !sandbox {
        installer_log!("[2/4] Performing 3-way registry restoration...");
        if let Some(ref m) = manifest {
            if let Some(ref expected_run) = m.written_run_value {
                let current_run = reg_get_sz(RUN_SUBKEY, RUN_VALUE_NAME);
                if current_run.as_deref() == Some(expected_run.as_str()) {
                    if let Some(ref old_val) = m.previous_run_value {
                        let _ = reg_set_sz(RUN_SUBKEY, RUN_VALUE_NAME, old_val);
                    } else {
                        let _ = reg_delete_value(RUN_SUBKEY, RUN_VALUE_NAME);
                    }
                } else {
                    installer_log!(
                        "  Note: HKCU\\Run\\CelestiaX1 was modified externally — preserved safely."
                    );
                }
            }
            // Restore Winlogon\Shell only if it was ever changed to Celestia
            if let Some(cur_shell) = reg_get_sz(WINLOGON_SUBKEY, "Shell") {
                if cur_shell.to_ascii_lowercase().contains("celestia") {
                    if let Some(ref old_shell) = m.previous_winlogon_shell {
                        let _ = reg_set_sz(WINLOGON_SUBKEY, "Shell", old_shell);
                    } else {
                        let _ = reg_set_sz(WINLOGON_SUBKEY, "Shell", "explorer.exe");
                    }
                }
            }
        } else {
            let _ = reg_delete_value(RUN_SUBKEY, RUN_VALUE_NAME);
        }
        let _ = reg_delete_tree(UNINSTALL_SUBKEY);
        delete_keyhook_task();
    } else {
        installer_log!("[2/4] Sandbox mode: skipping live registry restoration.");
    }

    // Step 3: Remove Start Menu shortcuts & installed binaries
    installer_log!("[3/4] Removing Start Menu shortcuts & installed application files...");
    if let Some(manifest) = &manifest {
        for shortcut in &manifest.created_shortcuts {
            remove_installed_file(Path::new(shortcut))?;
        }
    }
    if sm_dir.exists() {
        remove_empty_directory(&sm_dir)?;
    }

    let current_exe = std::env::current_exe()
        .ok()
        .and_then(|path| path.canonicalize().ok());
    let mut self_inside_install = false;
    if let Some(ref ce) = current_exe {
        if ce.starts_with(canonical_destination(&install_dir)?) {
            self_inside_install = true;
        }
    }

    if install_dir.exists() {
        if let Some(ref m) = manifest {
            for f in &m.installed_entries {
                let p = PathBuf::from(f);
                if current_exe
                    .as_ref()
                    .is_some_and(|c| p.canonicalize().is_ok_and(|path| c == &path))
                {
                    continue;
                }
                remove_installed_file(&p)?;
            }
        }
        if let Some(manifest) = &manifest {
            let mut directories = std::collections::BTreeSet::new();
            for entry in &manifest.installed_entries {
                let mut parent = Path::new(entry).parent();
                while let Some(path) =
                    parent.filter(|path| path.starts_with(&install_dir) && *path != install_dir)
                {
                    directories.insert(path.to_path_buf());
                    parent = path.parent();
                }
            }
            for directory in directories.iter().rev() {
                remove_empty_directory(directory)?;
            }
        }
        if !self_inside_install {
            remove_empty_directory(&install_dir)?;
        }
    }

    if self_inside_install && !sandbox {
        cleanup::schedule(&install_dir)?;
    }

    // Step 4: Handle user config based on selected mode (App-Only vs Full Clean)
    if mode == "full" {
        installer_log!("[4/4] Full Clean mode: removing user config & backup manifest...");
        if config_dir.exists() {
            fs::remove_dir_all(&config_dir)
                .context("Could not remove user configuration. Uninstall is incomplete.")?;
        }
        if let Some(parent) = manifest_path.parent() {
            fs::remove_dir_all(parent)
                .context("Could not remove installation backup. Uninstall is incomplete.")?;
        }
    } else {
        installer_log!(
            "[4/4] App-Only mode: user configuration preserved at {}",
            config_dir.display()
        );
        remove_installed_file(&manifest_path)?;
    }

    // If uninstaller was executed from inside install_dir, schedule clean self-deletion after exit
    if self_inside_install && !sandbox {
        installer_log!("Installed files removed. The final setup executable will be removed after this window closes.");
    }

    installer_log!("\nUninstall complete. User data was preserved unless Full Clean was selected.");
    Ok(())
}

fn remove_installed_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("Cannot remove {}. Uninstall is incomplete. Resolve the lock or permissions and try again.", path.display())),
    }
}

fn validate_manifest_paths(manifest: &InstallManifest, sandbox_root: Option<&Path>) -> Result<()> {
    let target = canonical_destination(Path::new(&manifest.install_dir))?;
    let menu = canonical_destination(Path::new(&manifest.start_menu_dir))?;
    for (entries, parent) in [
        (&manifest.installed_entries, &target),
        (&manifest.created_shortcuts, &menu),
    ] {
        for path in entries {
            let path = canonical_destination(Path::new(path))?;
            if path == *parent || !path.starts_with(parent) {
                bail!("Installation manifest refers to a file outside its installation directory. No files were removed.");
            }
        }
    }
    if let Some(root) = sandbox_root {
        let root = canonical_destination(root)?;
        for path in [
            &target,
            &menu,
            &canonical_destination(Path::new(&manifest.config_dir))?,
        ] {
            if path == &root || !path.starts_with(&root) {
                bail!("Sandbox manifest refers outside its sandbox. No files were removed.");
            }
        }
    } else if canonical_destination(Path::new(&manifest.config_dir))?
        != canonical_destination(&default_user_config_dir())?
    {
        bail!("Installation manifest has an unexpected user configuration location. No files were removed.");
    }
    Ok(())
}

fn remove_empty_directory(path: &Path) -> Result<()> {
    match fs::remove_dir(path) {
        Ok(()) => Ok(()),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::DirectoryNotEmpty
            ) =>
        {
            Ok(())
        }
        Err(error) => {
            Err(error).with_context(|| format!("Cannot remove empty directory {}", path.display()))
        }
    }
}

fn prompt_line(prompt: &str) -> String {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut s = String::new();
    let _ = io::stdin().read_line(&mut s);
    s.trim().to_string()
}

fn interactive_uninstall(sandbox_root: Option<&Path>) -> Result<()> {
    installer_log!("====================================================");
    installer_log!("   Celestia-X1 — 3-Way Clean Uninstaller & Rescue   ");
    installer_log!("====================================================");
    installer_log!("  [1] Uninstall App Only (Keep config.toml, Launchpad, & Lyrics Cache)");
    installer_log!("  [2] Full Clean Uninstall (Remove App + All User Config & Cache)");
    installer_log!("  [3] Emergency Rescue Only (Restore Windows Explorer & Taskbar, keep files)");
    installer_log!("  [0] Cancel");
    let choice = prompt_line("\nSelect option [1/2/3/0]: ");
    match choice.as_str() {
        "1" => run_uninstall("app-only", sandbox_root),
        "2" => run_uninstall("full", sandbox_root),
        "3" => run_uninstall("rescue-only", sandbox_root),
        _ => {
            installer_log!("Cancelled.");
            Ok(())
        }
    }
}

fn has_caller_console() -> bool {
    unsafe {
        let mut list = [0u32; 2];
        windows::Win32::System::Console::GetConsoleProcessList(&mut list) > 0
    }
}

fn use_gui(
    mode: &str,
    no_args: bool,
    explicit_gui: bool,
    explicit_cli: bool,
    has_uninstall_mode: bool,
    caller_console: bool,
) -> bool {
    !explicit_cli
        && (explicit_gui
            || no_args
            || (mode == "uninstall" && !has_uninstall_mode && !caller_console))
}

fn attach_caller_console() {
    use windows::Win32::System::Console::{
        AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
        STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    unsafe {
        let handles = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
            .map(|id| (id, GetStdHandle(id).ok().filter(|h| !h.is_invalid())));
        // Attaching never allocates a new console. Keep the caller's redirected pipes.
        if AttachConsole(ATTACH_PARENT_PROCESS).is_ok() {
            for (id, handle) in handles {
                if let Some(handle) = handle {
                    let _ = SetStdHandle(id, handle);
                }
            }
        }
    }
}

fn main() -> std::process::ExitCode {
    attach_caller_console();
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            if operation_log::has_elevated_pipe() {
                operation_log(format_args!("[Error] {error:#}"));
            }
            let args: Vec<_> = std::env::args().skip(1).collect();
            if args.is_empty()
                || (args.iter().any(|arg| arg == "--gui") && !args.iter().any(|arg| arg == "--cli"))
            {
                let message = to_wide(&format!("Setup could not start.\n\n{error:#}"));
                unsafe {
                    windows::Win32::UI::WindowsAndMessaging::MessageBoxW(
                        None,
                        PCWSTR(message.as_ptr()),
                        w!("Celestia-X1 Setup"),
                        windows::Win32::UI::WindowsAndMessaging::MB_OK
                            | windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
                    );
                }
            }
            let _ = writeln!(io::stderr(), "Error: {error:#}");
            // Preserve the Windows failure code for the elevated parent's diagnostic log.
            if let Some(windows_error) = error
                .chain()
                .find_map(|cause| cause.downcast_ref::<windows::core::Error>())
            {
                std::process::exit(windows_error.code().0);
            }
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let operation_owner_pid =
        if let Some(index) = args.iter().position(|arg| arg == "--operation-owner") {
            let pid = args
                .get(index + 1)
                .context("--operation-owner requires a process ID")?
                .parse()
                .context("Invalid operation owner process ID")?;
            if !is_elevated() {
                bail!("The protected installation worker requires administrator approval");
            }
            args.drain(index..index + 2);
            Some(pid)
        } else {
            None
        };
    if let Some(index) = args.iter().position(|arg| arg == "--log-pipe") {
        let pipe = args
            .get(index + 1)
            .context("--log-pipe requires a value")?
            .clone();
        if let Some(pid) = operation_owner_pid {
            operation_log::connect_transaction_pipe(&pipe, pid)?;
        } else {
            operation_log::connect_elevated_pipe(&pipe)?;
        }
        args.drain(index..index + 2);
    }
    let _operation_owner = operation_owner_pid
        .map(protected_operation::validate_owner)
        .transpose()?;
    if args
        .first()
        .is_some_and(|arg| arg == "--cleanup-after-exit")
    {
        if args.len() != 4 || args[2] != "--cleanup-exe" {
            bail!("Invalid cleanup arguments");
        }
        return cleanup::run(
            args[1].parse().context("Invalid setup process ID")?,
            Path::new(&args[3]),
        );
    }
    let mut mode = "interactive";
    let mut source_dir: Option<PathBuf> = None;
    let mut target_dir: Option<PathBuf> = None;
    let mut sandbox_root: Option<PathBuf> = None;
    let mut autostart = false;
    let mut create_shortcuts = true;
    let mut uninstall_mode: Option<String> = None;
    let mut simulate_failure = false;
    let mut register_task_exe: Option<PathBuf> = None;
    let mut prepare_target: Option<PathBuf> = None;
    let mut explicit_gui = false;
    let mut explicit_cli = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--gui" => explicit_gui = true,
            "--cli" => explicit_cli = true,
            "--register-keyhook-task" if i + 1 < args.len() => {
                i += 1;
                register_task_exe = Some(PathBuf::from(&args[i]));
                mode = "register-keyhook-task";
            }
            "--delete-keyhook-task" => mode = "delete-keyhook-task",
            "--prepare-target" if i + 1 < args.len() => {
                i += 1;
                prepare_target = Some(PathBuf::from(&args[i]));
                mode = "prepare-target";
            }
            "install" | "--install" => mode = "install",
            "uninstall" | "--uninstall" => mode = "uninstall",
            "--source" if i + 1 < args.len() => {
                i += 1;
                source_dir = Some(PathBuf::from(&args[i]));
            }
            "--dir" if i + 1 < args.len() => {
                i += 1;
                target_dir = Some(PathBuf::from(&args[i]));
            }
            "--sandbox" if i + 1 < args.len() => {
                i += 1;
                sandbox_root = Some(PathBuf::from(&args[i]));
            }
            "--mode" if i + 1 < args.len() => {
                i += 1;
                uninstall_mode = Some(args[i].clone());
            }
            "--autostart" => autostart = true,
            "--no-shortcuts" => create_shortcuts = false,
            "--simulate-failure" => simulate_failure = true,
            "--register-keyhook-task"
            | "--prepare-target"
            | "--source"
            | "--dir"
            | "--sandbox"
            | "--mode" => {
                bail!("{} requires a value", args[i]);
            }
            _ => {}
        }
        i += 1;
    }

    if explicit_gui && explicit_cli {
        bail!("Choose either --gui or --cli");
    }
    if use_gui(
        mode,
        args.is_empty(),
        explicit_gui,
        explicit_cli,
        uninstall_mode.is_some(),
        has_caller_console(),
    ) {
        if !matches!(mode, "interactive" | "uninstall")
            || uninstall_mode.is_some()
            || source_dir.is_some()
            || target_dir.is_some()
            || autostart
            || !create_shortcuts
            || simulate_failure
        {
            bail!("GUI accepts only --gui, --uninstall and --sandbox <dir>; use --cli for other options");
        }
        return gui::run_gui(sandbox_root.as_deref(), mode == "uninstall");
    }

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    // Support both flat dist/ layout and clean shareable layout (celestia-setup.exe beside bundle/)
    let default_src = if exe_dir.join("bundle").join("Celestia-X1.exe").exists() {
        exe_dir.join("bundle")
    } else {
        exe_dir.clone()
    };

    match mode {
        "prepare-target" => {
            let target = prepare_target.context("Missing target installation directory")?;
            let _guard = processes::prepare_target(&target)?;
            Ok(())
        }
        "register-keyhook-task" => {
            let exe = register_task_exe
                .or_else(|| {
                    exe_dir
                        .join("Celestia-X1.exe")
                        .exists()
                        .then(|| exe_dir.join("Celestia-X1.exe"))
                })
                .context("missing Celestia-X1.exe path for --register-keyhook-task")?;
            match register_keyhook_task(&exe) {
                Ok(()) => Ok(()),
                Err(_) if !is_elevated() => run_installer_elevated(&format!(
                    "--register-keyhook-task \"{}\"",
                    exe.display()
                )),
                Err(err) => Err(err),
            }
        }
        "delete-keyhook-task" => match delete_keyhook_task_direct() {
            Err(_) if !is_elevated() => run_installer_elevated("--delete-keyhook-task"),
            result => result,
        },
        "install" => {
            let src = source_dir.unwrap_or(default_src);
            let dst = target_dir.unwrap_or_else(|| preferred_install_dir(sandbox_root.as_deref()));
            run_install(
                &src,
                &dst,
                autostart,
                create_shortcuts,
                sandbox_root.as_deref(),
                simulate_failure,
            )
        }
        "uninstall" => {
            if let Some(m) = uninstall_mode {
                run_uninstall(&m, sandbox_root.as_deref())
            } else {
                interactive_uninstall(sandbox_root.as_deref())
            }
        }
        _ => {
            installer_log!("====================================================");
            installer_log!("      Celestia-X1 Reversible Setup v{APP_VERSION}      ");
            installer_log!("====================================================");
            installer_log!("  [1] Install Celestia-X1 (with Start Menu shortcuts)");
            installer_log!("  [2] Install Celestia-X1 (with Start Menu + Auto-Start at login)");
            installer_log!("  [3] Uninstall / Emergency Rescue");
            installer_log!("  [0] Exit");
            let c = prompt_line("\nSelect option [1/2/3/0]: ");
            match c.as_str() {
                "1" | "2" => {
                    let def = preferred_install_dir(sandbox_root.as_deref());
                    installer_log!("\nDefault install folder: {}", shell_path_text(&def));
                    installer_log!("(Press Enter for default, type a custom path, or type 'browse' to pick a folder)");
                    let custom = prompt_line("Install directory: ");
                    let dst = if custom.eq_ignore_ascii_case("browse") {
                        pick_folder_via_dialog(&def).unwrap_or(def)
                    } else if custom.is_empty() {
                        def
                    } else {
                        PathBuf::from(custom.trim_matches('"'))
                    };
                    let res = run_install(
                        &default_src,
                        &dst,
                        c == "2",
                        true,
                        sandbox_root.as_deref(),
                        false,
                    );
                    if res.is_ok() && sandbox_root.is_none() {
                        let launch = prompt_line("\nLaunch Celestia-X1 now? [Y/n]: ");
                        if launch.is_empty() || launch.eq_ignore_ascii_case("y") {
                            let core_exe = dst.join("Celestia-X1.exe");
                            if core_exe.exists() {
                                let _ = hidden_command(&core_exe).current_dir(&dst).spawn();
                                installer_log!("Celestia-X1 launched!");
                            }
                        }
                    }
                    res
                }
                "3" => interactive_uninstall(sandbox_root.as_deref()),
                _ => Ok(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_install_defaults_to_windows_program_files() {
        assert_eq!(
            default_install_dir(),
            program_files_dir().join("Celestia-X1")
        );
        assert!(default_install_dir().is_absolute());
        assert_ne!(default_install_dir(), PathBuf::from(r"E:\Apps\Celestia-X1"));
    }

    struct Sandbox(PathBuf);
    impl Sandbox {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "cx1-installer-test-{}-{}",
                std::process::id(),
                Utc::now().timestamp_nanos_opt().unwrap()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn source(&self, version: &str) -> PathBuf {
            let source = self.0.join("bundle");
            fs::create_dir_all(source.join("plugins")).unwrap();
            for file in [
                "Celestia-X1.exe",
                "celestia_core.dll",
                "celestia_ui.dll",
                "celestia-setup.exe",
                "celestia-rescue.exe",
                "plugins/runtime.dll",
            ] {
                fs::write(source.join(file), version).unwrap();
            }
            source
        }
    }
    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn shell_paths_strip_filesystem_prefixes_without_changing_unicode() {
        for (input, expected) in [
            (r"C:\Celestia Ω\Setup.exe", r"C:\Celestia Ω\Setup.exe"),
            (r"\\?\C:\Celestia Ω\Setup.exe", r"C:\Celestia Ω\Setup.exe"),
            (
                r"\\?\UNC\server\share\Setup.exe",
                r"\\server\share\Setup.exe",
            ),
        ] {
            assert_eq!(shell_path_wide(Path::new(input)), to_wide(expected));
            assert_eq!(shell_path_text(Path::new(input)), expected);
        }
    }

    #[test]
    fn legacy_manifest_missing_files_and_shortcuts_can_be_uninstalled() {
        let sandbox = Sandbox::new();
        let source = sandbox.source("original");
        let target = sandbox.0.join("InstalledApp");
        run_install(&source, &target, false, true, Some(&sandbox.0), false).unwrap();
        let manifest_path = backup_manifest_path(Some(&sandbox.0));
        let mut manifest: InstallManifest =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        for path in std::iter::once(&mut manifest.install_dir)
            .chain(std::iter::once(&mut manifest.config_dir))
            .chain(std::iter::once(&mut manifest.start_menu_dir))
            .chain(manifest.installed_entries.iter_mut())
            .chain(manifest.created_shortcuts.iter_mut())
        {
            let wide = shell_path_wide(Path::new(path));
            *path = String::from_utf16(&wide[..wide.len() - 1]).unwrap();
        }
        fs::remove_file(target.join("celestia_ui.dll")).unwrap();
        fs::remove_file(&manifest.created_shortcuts[0]).unwrap();
        fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        run_uninstall("app-only", Some(&sandbox.0)).unwrap();
        assert!(!target.join("Celestia-X1.exe").exists());
        assert!(!manifest_path.exists());
    }

    #[test]
    fn sandbox_install_update_keep_config_and_real_logs() {
        let sandbox = Sandbox::new();
        let source = sandbox.source("v1");
        assert_eq!(
            preferred_install_dir(Some(&sandbox.0)),
            sandbox.0.join("InstalledApp")
        );
        let target = sandbox.0.join("Custom InstalledApp");
        let (sender, events) = std::sync::mpsc::channel();
        with_operation_log(sender, || {
            run_install(&source, &target, true, true, Some(&sandbox.0), false)
        })
        .unwrap();
        let log = events
            .try_iter()
            .map(|e| e.message)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(log.contains("Staging Celestia-X1") && log.contains("Installation complete!"));
        assert!(!log.contains(r"\\?\"));
        assert_eq!(
            preferred_install_dir(Some(&sandbox.0)),
            target.canonicalize().unwrap()
        );
        let manifest_path = backup_manifest_path(Some(&sandbox.0));
        let manifest: InstallManifest =
            serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        fs::create_dir_all(&manifest.config_dir).unwrap();
        let config = Path::new(&manifest.config_dir).join("config.toml");
        fs::write(&config, "private settings").unwrap();
        let unrelated = target.join("keep-me.txt");
        fs::write(&unrelated, "user file").unwrap();
        sandbox.source("v2");
        run_install(&source, &target, false, true, Some(&sandbox.0), false).unwrap();
        assert_eq!(fs::read(target.join("celestia_core.dll")).unwrap(), b"v2");
        run_uninstall("app-only", Some(&sandbox.0)).unwrap();
        assert_eq!(fs::read(config).unwrap(), b"private settings");
        assert_eq!(fs::read(unrelated).unwrap(), b"user file");
        assert!(!target.join("Celestia-X1.exe").exists());
        assert!(!manifest_path.exists());
        assert_eq!(
            preferred_install_dir(Some(&sandbox.0)),
            sandbox.0.join("InstalledApp")
        );
    }

    #[test]
    fn failed_update_restores_old_files_manifest_and_config() {
        let sandbox = Sandbox::new();
        let source = sandbox.source("original");
        let target = sandbox.0.join("InstalledApp");
        run_install(&source, &target, false, true, Some(&sandbox.0), false).unwrap();
        let manifest = backup_manifest_path(Some(&sandbox.0));
        let previous = fs::read(&manifest).unwrap();
        sandbox.source("replacement");
        fs::write(source.join("new-file.dll"), "new").unwrap();
        let (sender, events) = std::sync::mpsc::channel();
        let error = with_operation_log(sender, || {
            run_install(&source, &target, false, true, Some(&sandbox.0), true)
        })
        .unwrap_err();
        assert!(error.to_string().contains("Simulated"));
        assert_eq!(
            fs::read(target.join("celestia_core.dll")).unwrap(),
            b"original"
        );
        assert_eq!(fs::read(&manifest).unwrap(), previous);
        assert!(!target.join("new-file.dll").exists());
        assert!(events.try_iter().any(|e| e.message.contains("[Rollback]")));
    }

    #[test]
    fn fresh_failure_and_locked_update_leave_target_unchanged() {
        use std::os::windows::fs::OpenOptionsExt;
        let sandbox = Sandbox::new();
        let source = sandbox.source("original");
        let target = sandbox.0.join("InstalledApp");
        assert!(run_install(&source, &target, false, false, Some(&sandbox.0), true).is_err());
        assert!(!target.exists());
        run_install(&source, &target, false, false, Some(&sandbox.0), false).unwrap();
        sandbox.source("new");
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(target.join("celestia_ui.dll"))
            .unwrap();
        let error =
            run_install(&source, &target, false, false, Some(&sandbox.0), false).unwrap_err();
        assert!(format!("{error:#}").contains("Cannot replace"));
        assert_eq!(
            fs::read(target.join("celestia_core.dll")).unwrap(),
            b"original"
        );
        drop(lock);
    }

    #[test]
    fn sandbox_manifest_cannot_delete_outside_its_root() {
        let sandbox = Sandbox::new();
        let source = sandbox.source("original");
        let target = sandbox.0.join("InstalledApp");
        run_install(&source, &target, false, false, Some(&sandbox.0), false).unwrap();
        let path = backup_manifest_path(Some(&sandbox.0));
        let mut manifest: InstallManifest =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest
            .installed_entries
            .push(source.join("Celestia-X1.exe").display().to_string());
        fs::write(&path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(run_uninstall("app-only", Some(&sandbox.0)).is_err());
        assert!(target.join("Celestia-X1.exe").exists() && source.join("Celestia-X1.exe").exists());
    }

    #[test]
    fn case_variants_cannot_bypass_bundle_containment_or_break_in_place_install() {
        let sandbox = Sandbox::new();
        let source = sandbox.source("original");
        let alias = PathBuf::from(source.to_string_lossy().to_uppercase());
        let error = run_install(
            &source,
            &alias.join("nested"),
            false,
            false,
            Some(&sandbox.0),
            false,
        )
        .unwrap_err();
        assert!(error.to_string().contains("must not contain"));
        assert!(!source.join("nested").exists());
        run_install(&source, &alias, false, false, Some(&sandbox.0), false).unwrap();
        let manifest: InstallManifest =
            serde_json::from_slice(&fs::read(backup_manifest_path(Some(&sandbox.0))).unwrap())
                .unwrap();
        assert_eq!(manifest.installed_entries.len(), 6);
        assert_eq!(
            fs::read(source.join("celestia_core.dll")).unwrap(),
            b"original"
        );
    }

    #[test]
    fn duplicate_setup_operations_are_rejected_until_owner_finishes() {
        let operation = SetupOperation::acquire(false).unwrap();
        assert!(
            std::thread::spawn(|| SetupOperation::acquire(false).is_err())
                .join()
                .unwrap()
        );
        drop(operation);
        assert!(
            std::thread::spawn(|| SetupOperation::acquire(false).is_ok())
                .join()
                .unwrap()
        );
    }

    #[test]
    fn gui_routing_preserves_cli_and_shortcuts() {
        // mode, no args, GUI flag, CLI flag, uninstall mode, caller console, GUI result
        for (mode, empty, gui, cli, selected_mode, console, expected) in [
            ("interactive", true, false, false, false, false, true),
            ("interactive", true, false, false, false, true, true),
            ("interactive", false, false, true, false, true, false),
            ("interactive", false, true, false, false, true, true),
            ("install", false, false, false, false, false, false),
            ("install", false, false, false, false, true, false),
            ("uninstall", false, false, false, false, false, true),
            ("uninstall", false, false, false, false, true, false),
            ("uninstall", false, true, false, false, true, true),
            ("uninstall", false, false, true, false, false, false),
            ("uninstall", false, false, false, true, false, false),
            (
                "register-keyhook-task",
                false,
                false,
                false,
                false,
                false,
                false,
            ),
            (
                "delete-keyhook-task",
                false,
                false,
                false,
                false,
                false,
                false,
            ),
        ] {
            assert_eq!(
                use_gui(mode, empty, gui, cli, selected_mode, console),
                expected,
                "mode={mode}, empty={empty}, gui={gui}, cli={cli}, selected={selected_mode}, console={console}"
            );
        }
    }

    #[test]
    fn invalid_uninstall_mode_is_rejected_without_side_effects() {
        let error = run_uninstall("invalid", None).unwrap_err();
        assert!(error.to_string().contains("Unknown uninstall mode"));
    }

    #[test]
    fn uninstall_shortcut_keeps_sandbox_when_working_directory_changes() {
        assert_eq!(uninstall_gui_args(None).unwrap(), "--gui --uninstall");
        let sandbox = std::path::Path::new("sandbox with spaces");
        assert_eq!(
            uninstall_gui_args(Some(sandbox)).unwrap(),
            format!(
                "--gui --uninstall --sandbox \"{}\"",
                std::env::current_dir()
                    .unwrap()
                    .join(sandbox)
                    .join(".")
                    .display()
            )
        );
    }

    #[test]
    fn missing_sandbox_manifest_never_uses_live_paths() {
        let root = std::env::temp_dir().join(format!(
            "celestia-missing-sandbox-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        assert!(!root.exists());
        for mode in ["app-only", "full", "rescue-only"] {
            let error = run_uninstall(mode, Some(&root)).unwrap_err();
            assert!(error
                .to_string()
                .contains("valid sandbox installation manifest"));
        }
        assert!(!root.exists());
    }
}

fn pick_folder_via_dialog(default_dir: &Path) -> Option<PathBuf> {
    // Open native Windows FolderBrowserDialog via hidden PowerShell STA one-liner
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$d = New-Object System.Windows.Forms.FolderBrowserDialog
$d.Description = 'Choose install folder for Celestia-X1 (a Celestia-X1 subfolder will be created if needed)'
$d.ShowNewFolderButton = $true
if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $d.SelectedPath }
"#;
    let out = hidden_command("powershell.exe")
        .args(["-NoProfile", "-STA", "-Command", script])
        .output()
        .ok()?;
    let picked = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if picked.is_empty() {
        return Some(default_dir.to_path_buf());
    }
    let p = PathBuf::from(&picked);
    if p.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("Celestia-X1"))
        .unwrap_or(false)
    {
        Some(p)
    } else {
        Some(p.join("Celestia-X1"))
    }
}

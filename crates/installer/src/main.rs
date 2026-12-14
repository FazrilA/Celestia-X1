//! Celestia-X1 Transactional Reversible Installer & 3-Way Clean Uninstaller (`celestia-setup.exe`)
//!
//! Design principles:
//! 1. 100% per-user (`HKCU`) reversible installation — ZERO permanent Windows system file edits, ZERO UAC required.
//! 2. Original Windows state snapshot (`install_manifest.json`) saved BEFORE making any change.
//! 3. Automatic transactional rollback if any step fails mid-installation.
//! 4. 3-Way Clean Uninstaller:
//!    - Mode 1 (`app-only`): Stops shell, restores Windows Explorer taskbar & registry, removes binaries/shortcuts, KEEPS user config (`~/.config/Celestia-X1`).
//!    - Mode 2 (`full`): Everything in Mode 1 + removes user config, lyrics cache, and backup folder.
//!    - Mode 3 (`rescue-only`): Restores Windows Explorer & taskbar immediately without removing files.
//! 5. Never overwrites registry values modified by the user after installation (3-way diff against manifest).
//! 6. Supports `--sandbox <dir>` for isolated automated dry-run verification without touching live registry/Start Menu!

use anyhow::{bail, Context, Result};
use celestia_protocol::{config_dir as default_user_config_dir, runtime_lease_path};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::LPARAM;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_DWORD,
    REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::UI::Shell::{
    IShellLinkW, SHAppBarMessage, ShellLink, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP,
    APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

const APP_VERSION: &str = "0.5.0";
const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "CelestiaX1";
const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CelestiaX1";
const WINLOGON_SUBKEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InstallManifest {
    version: String,
    installed_at_utc: String,
    install_dir: String,
    config_dir: String,
    start_menu_dir: String,
    sandbox_mode: bool,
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
        }
    }

    fn rollback(&self) {
        eprintln!("[Rollback] Installation interrupted or failed — reverting all changes...");
        for sc in self.created_shortcuts.iter().rev() {
            let _ = fs::remove_file(sc);
        }
        for f in self.created_files.iter().rev() {
            let _ = fs::remove_file(f);
        }
        for d in self.created_dirs.iter().rev() {
            let _ = fs::remove_dir(d);
        }
        if !self.sandbox {
            if self.wrote_run_value {
                if let Some(ref old_val) = self.previous_run_value {
                    let _ = reg_set_sz(RUN_SUBKEY, RUN_VALUE_NAME, old_val);
                } else {
                    let _ = reg_delete_value(RUN_SUBKEY, RUN_VALUE_NAME);
                }
            }
            if self.wrote_uninstall_key {
                let _ = reg_delete_tree(UNINSTALL_SUBKEY);
            }
        }
        eprintln!("[Rollback] Original Windows state cleanly restored.");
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

fn reg_delete_value(subkey: &str, value_name: &str) -> Result<()> {
    unsafe {
        let sk = to_wide(subkey);
        let vn = to_wide(value_name);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sk.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(hkey, PCWSTR(vn.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
        Ok(())
    }
}

fn reg_delete_tree(subkey: &str) -> Result<()> {
    unsafe {
        let sk = to_wide(subkey);
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(sk.as_ptr()));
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
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .context("CoCreateInstance(ShellLink) failed")?;
        let target_w = to_wide(&target_exe.to_string_lossy());
        let args_w = to_wide(args);
        let dir_w = to_wide(&work_dir.to_string_lossy());
        let desc_w = to_wide(description);
        link.SetPath(PCWSTR(target_w.as_ptr()))?;
        if !args.is_empty() {
            link.SetArguments(PCWSTR(args_w.as_ptr()))?;
        }
        link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()))?;
        link.SetDescription(PCWSTR(desc_w.as_ptr()))?;
        link.SetIconLocation(PCWSTR(target_w.as_ptr()), 0)?;

        let pf: IPersistFile = link.cast()?;
        let out_w = to_wide(&lnk_path.to_string_lossy());
        pf.Save(PCWSTR(out_w.as_ptr()), true)?;
        CoUninitialize();
    }
    Ok(())
}

fn default_install_dir() -> PathBuf {
    // Prefer E:\Apps\Celestia-X1 when E:\ exists (keeps C:\ clean!), otherwise %LOCALAPPDATA%\Celestia-X1
    if Path::new(r"E:\").exists() {
        PathBuf::from(r"E:\Apps\Celestia-X1")
    } else if let Ok(local) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Celestia-X1")
    } else {
        PathBuf::from(r"C:\Celestia-X1")
    }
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
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let s_path = entry.path();
        let file_name = entry.file_name();
        let d_path = dst.join(&file_name);
        if s_path.is_dir() {
            copy_dir_recursive_tracked(&s_path, &d_path, rb, installed_entries)?;
        } else {
            fs::copy(&s_path, &d_path).with_context(|| {
                format!(
                    "Failed copying {} -> {}",
                    s_path.display(),
                    d_path.display()
                )
            })?;
            rb.created_files.push(d_path.clone());
            installed_entries.push(d_path.to_string_lossy().to_string());
        }
    }
    Ok(())
}

fn stop_running_shell(install_dir: &Path) {
    // Prefer running celestia-rescue.exe if present so taskbar & Explorer are restored cleanly
    let rescue = install_dir.join("celestia-rescue.exe");
    if rescue.exists() {
        let _ = Command::new(&rescue).output();
        std::thread::sleep(std::time::Duration::from_millis(350));
        return;
    }
    for img in [
        "Celestia-X1.exe",
        "celestia-ui.exe",
        "celestia-core.exe",
        "celestia-watchdog.exe",
    ] {
        let _ = Command::new("taskkill").args(["/F", "/IM", img]).output();
    }
    std::thread::sleep(std::time::Duration::from_millis(350));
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
    let sandbox = sandbox_root.is_some();
    if !source_dir.join("Celestia-X1.exe").exists()
        || !source_dir.join("celestia_core.dll").exists()
        || !source_dir.join("celestia_ui.dll").exists()
    {
        bail!(
            "Source bundle '{}' is missing Celestia-X1.exe, celestia_core.dll, or celestia_ui.dll. Run scripts/build.ps1 -Release first.",
            source_dir.display()
        );
    }

    println!("=== Celestia-X1 Reversible Installer v{APP_VERSION} ===");
    println!("  Source : {}", source_dir.display());
    println!("  Target : {}", target_dir.display());
    println!("  AutoStart : {autostart} | Shortcuts : {create_shortcuts} | Sandbox : {sandbox}");

    if !sandbox {
        stop_running_shell(target_dir);
    }

    // 1. Capture original Windows state snapshot BEFORE touching anything
    let prev_run = if sandbox {
        None
    } else {
        reg_get_sz(RUN_SUBKEY, RUN_VALUE_NAME)
    };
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
    let manifest_path = backup_manifest_path(sandbox_root);

    let mut rb = RollbackState::new(sandbox, prev_run.clone());
    let mut installed_entries = Vec::new();
    let mut created_shortcuts = Vec::new();

    let result: Result<()> = (|| {
        // 2. Copy release bundle into target_dir
        println!("[1/4] Staging Celestia-X1 binaries & Qt runtime...");
        if source_dir.canonicalize().ok() != target_dir.canonicalize().ok() {
            copy_dir_recursive_tracked(source_dir, target_dir, &mut rb, &mut installed_entries)?;
        }

        if simulate_failure {
            bail!("Simulated mid-install failure to verify transactional rollback");
        }

        // 3. Create Start Menu shortcuts (Main Shell + Emergency Rescue + Uninstaller)
        if create_shortcuts {
            println!("[2/4] Creating Start Menu shortcuts...");
            fs::create_dir_all(&sm_dir)?;
            rb.created_dirs.push(sm_dir.clone());

            let main_lnk = sm_dir.join("Celestia-X1.lnk");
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
            create_shortcut(
                &uninst_lnk,
                &target_dir.join("celestia-setup.exe"),
                "--uninstall",
                target_dir,
                "Cleanly uninstall Celestia-X1 and restore Windows settings",
            )?;
            rb.created_shortcuts.push(uninst_lnk.clone());
            created_shortcuts.push(uninst_lnk.to_string_lossy().to_string());
        } else {
            println!("[2/4] Skipping Start Menu shortcuts (--no-shortcuts).");
        }

        // 4. Register Auto-Start (optional) & Windows Installed Apps entry (per-user HKCU)
        let mut written_run_value = None;
        if !sandbox {
            println!("[3/4] Registering per-user Windows Installed Apps entry...");
            let core_exe = target_dir.join("Celestia-X1.exe");
            let setup_exe = target_dir.join("celestia-setup.exe");
            if autostart {
                let run_cmd = format!("\"{}\"", core_exe.display());
                reg_set_sz(RUN_SUBKEY, RUN_VALUE_NAME, &run_cmd)?;
                rb.wrote_run_value = true;
                written_run_value = Some(run_cmd);
            }

            reg_set_sz(UNINSTALL_SUBKEY, "DisplayName", "Celestia-X1 Desktop Shell")?;
            reg_set_sz(UNINSTALL_SUBKEY, "DisplayVersion", APP_VERSION)?;
            reg_set_sz(UNINSTALL_SUBKEY, "Publisher", "Celestia-X1")?;
            reg_set_sz(
                UNINSTALL_SUBKEY,
                "InstallLocation",
                &target_dir.to_string_lossy(),
            )?;
            reg_set_sz(UNINSTALL_SUBKEY, "DisplayIcon", &core_exe.to_string_lossy())?;
            reg_set_sz(
                UNINSTALL_SUBKEY,
                "UninstallString",
                &format!("\"{}\" --uninstall", setup_exe.display()),
            )?;
            reg_set_dword(UNINSTALL_SUBKEY, "NoModify", 1)?;
            reg_set_dword(UNINSTALL_SUBKEY, "NoRepair", 0)?;
            rb.wrote_uninstall_key = true;
        } else {
            println!("[3/4] Sandbox mode: skipping live HKCU registry writes.");
        }

        // 5. Persist reversible backup manifest atomically
        println!("[4/4] Saving original state backup manifest...");
        if let Some(parent) = manifest_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let manifest = InstallManifest {
            version: APP_VERSION.to_string(),
            installed_at_utc: Utc::now().to_rfc3339(),
            install_dir: target_dir.to_string_lossy().to_string(),
            config_dir: config_dir.to_string_lossy().to_string(),
            start_menu_dir: sm_dir.to_string_lossy().to_string(),
            sandbox_mode: sandbox,
            original_taskbar_state: orig_tb_state,
            previous_run_value: prev_run,
            written_run_value,
            previous_winlogon_shell: prev_winlogon,
            created_shortcuts,
            installed_entries,
        };
        let json = serde_json::to_string_pretty(&manifest)?;
        let tmp = manifest_path.with_extension("json.tmp");
        fs::write(&tmp, json)?;
        fs::rename(&tmp, &manifest_path)?;
        Ok(())
    })();

    if let Err(err) = result {
        rb.rollback();
        return Err(err);
    }

    println!(
        "\nInstallation complete! Backup manifest saved at: {}",
        manifest_path.display()
    );
    println!(
        "Emergency Rescue is available anytime via Start Menu -> Celestia-X1 Emergency Rescue."
    );
    Ok(())
}

fn run_uninstall(mode: &str, sandbox_root: Option<&Path>) -> Result<()> {
    let manifest_path = backup_manifest_path(sandbox_root);
    let manifest: Option<InstallManifest> = fs::read_to_string(&manifest_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());

    let sandbox =
        sandbox_root.is_some() || manifest.as_ref().map(|m| m.sandbox_mode).unwrap_or(false);
    let install_dir = manifest
        .as_ref()
        .map(|m| PathBuf::from(&m.install_dir))
        .unwrap_or_else(default_install_dir);
    let config_dir = manifest
        .as_ref()
        .map(|m| PathBuf::from(&m.config_dir))
        .unwrap_or_else(default_user_config_dir);
    let sm_dir = manifest
        .as_ref()
        .map(|m| PathBuf::from(&m.start_menu_dir))
        .unwrap_or_else(|| start_menu_programs_dir(sandbox_root));

    println!("=== Celestia-X1 3-Way Clean Uninstaller (mode: {mode}) ===");

    // Step 1: Always stop running shell & restore Windows Explorer taskbar first!
    if !sandbox {
        println!("[1/4] Stopping Celestia-X1 & restoring Windows Explorer taskbar...");
        stop_running_shell(&install_dir);
        let orig_tb = manifest
            .as_ref()
            .map(|m| m.original_taskbar_state)
            .unwrap_or(ABS_ALWAYSONTOP);
        restore_taskbar_state(orig_tb);
    }

    if mode == "rescue-only" {
        println!("Windows Explorer & Taskbar restored. Installed files were preserved.");
        return Ok(());
    }

    // Step 2: 3-Way Registry Restoration (never clobber user-modified values!)
    if !sandbox {
        println!("[2/4] Performing 3-way registry restoration...");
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
                    println!(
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
    } else {
        println!("[2/4] Sandbox mode: skipping live registry restoration.");
    }

    // Step 3: Remove Start Menu shortcuts & installed binaries
    println!("[3/4] Removing Start Menu shortcuts & installed application files...");
    if sm_dir.exists() {
        let _ = fs::remove_dir_all(&sm_dir);
    }

    let current_exe = std::env::current_exe().ok();
    let mut self_inside_install = false;
    if let Some(ref ce) = current_exe {
        if ce.starts_with(&install_dir) {
            self_inside_install = true;
        }
    }

    if install_dir.exists() {
        if let Some(ref m) = manifest {
            for f in &m.installed_entries {
                let p = PathBuf::from(f);
                if current_exe.as_ref().map(|c| c == &p).unwrap_or(false) {
                    continue;
                }
                let _ = fs::remove_file(&p);
            }
        }
        if !self_inside_install {
            let _ = fs::remove_dir_all(&install_dir);
        }
    }

    // Step 4: Handle user config based on selected mode (App-Only vs Full Clean)
    if mode == "full" {
        println!("[4/4] Full Clean mode: removing user config & backup manifest...");
        if config_dir.exists() {
            let _ = fs::remove_dir_all(&config_dir);
        }
        if let Some(parent) = manifest_path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    } else {
        println!(
            "[4/4] App-Only mode: user configuration preserved at {}",
            config_dir.display()
        );
        let _ = fs::remove_file(&manifest_path);
    }

    // If uninstaller was executed from inside install_dir, schedule clean self-deletion after exit
    if self_inside_install && !sandbox {
        let dir_str = install_dir.to_string_lossy().to_string();
        let _ = Command::new("cmd.exe")
            .args([
                "/C",
                &format!("ping 127.0.0.1 -n 2 >nul & rmdir /S /Q \"{}\"", dir_str),
            ])
            .spawn();
    }

    println!("\nUninstall complete! Standard Windows desktop restored cleanly.");
    Ok(())
}

fn prompt_line(prompt: &str) -> String {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut s = String::new();
    let _ = io::stdin().read_line(&mut s);
    s.trim().to_string()
}

fn interactive_uninstall(sandbox_root: Option<&Path>) -> Result<()> {
    println!("====================================================");
    println!("   Celestia-X1 — 3-Way Clean Uninstaller & Rescue   ");
    println!("====================================================");
    println!("  [1] Uninstall App Only (Keep config.toml, Launchpad, & Lyrics Cache)");
    println!("  [2] Full Clean Uninstall (Remove App + All User Config & Cache)");
    println!("  [3] Emergency Rescue Only (Restore Windows Explorer & Taskbar, keep files)");
    println!("  [0] Cancel");
    let choice = prompt_line("\nSelect option [1/2/3/0]: ");
    match choice.as_str() {
        "1" => run_uninstall("app-only", sandbox_root),
        "2" => run_uninstall("full", sandbox_root),
        "3" => run_uninstall("rescue-only", sandbox_root),
        _ => {
            println!("Cancelled.");
            Ok(())
        }
    }
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = "interactive";
    let mut source_dir: Option<PathBuf> = None;
    let mut target_dir: Option<PathBuf> = None;
    let mut sandbox_root: Option<PathBuf> = None;
    let mut autostart = false;
    let mut create_shortcuts = true;
    let mut uninstall_mode: Option<String> = None;
    let mut simulate_failure = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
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
            _ => {}
        }
        i += 1;
    }

    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."));
    // Support both flat dist/ layout and clean shareable layout (celestia-setup.exe beside bundle/)
    let default_src = if exe_dir.join("bundle").join("Celestia-X1.exe").exists() {
        exe_dir.join("bundle")
    } else {
        exe_dir
    };

    match mode {
        "install" => {
            let src = source_dir.unwrap_or(default_src);
            let dst = target_dir.unwrap_or_else(|| {
                if let Some(ref sb) = sandbox_root {
                    sb.join("InstalledApp")
                } else {
                    default_install_dir()
                }
            });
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
            println!("====================================================");
            println!("      Celestia-X1 Reversible Setup v{APP_VERSION}      ");
            println!("====================================================");
            println!("  [1] Install Celestia-X1 (with Start Menu shortcuts)");
            println!("  [2] Install Celestia-X1 (with Start Menu + Auto-Start at login)");
            println!("  [3] Uninstall / Emergency Rescue");
            println!("  [0] Exit");
            let c = prompt_line("\nSelect option [1/2/3/0]: ");
            match c.as_str() {
                "1" | "2" => {
                    let def = default_install_dir();
                    println!("\nDefault install folder: {}", def.display());
                    println!("(Press Enter for default, type a custom path, or type 'browse' to pick a folder)");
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
                    if res.is_ok() {
                        let launch = prompt_line("\nLaunch Celestia-X1 now? [Y/n]: ");
                        if launch.is_empty() || launch.eq_ignore_ascii_case("y") {
                            let core_exe = dst.join("Celestia-X1.exe");
                            if core_exe.exists() {
                                let _ = Command::new(&core_exe).current_dir(&dst).spawn();
                                println!("Celestia-X1 launched!");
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

fn pick_folder_via_dialog(default_dir: &Path) -> Option<PathBuf> {
    // Open native Windows FolderBrowserDialog via hidden PowerShell STA one-liner
    let script = r#"
Add-Type -AssemblyName System.Windows.Forms
$d = New-Object System.Windows.Forms.FolderBrowserDialog
$d.Description = 'Choose install folder for Celestia-X1 (a Celestia-X1 subfolder will be created if needed)'
$d.ShowNewFolderButton = $true
if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { Write-Output $d.SelectedPath }
"#;
    let out = Command::new("powershell.exe")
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

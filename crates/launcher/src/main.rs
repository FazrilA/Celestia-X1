#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Unified Single-Executable Launcher (`Celestia-X1.exe`)
//!
//! Dispatches all 3 Celestia-X1 sub-processes under one executable image so Windows 11 Task Manager
//! groups them cleanly under a single expandable `> Celestia-X1 (3)` entry, with zero wasted Qt RAM
//! in the Core or Watchdog processes:
//!   - `Celestia-X1.exe`             -> loads `celestia_core.dll` -> `celestia_run_core()`
//!   - `Celestia-X1.exe --watchdog`  -> loads `celestia_core.dll` -> `celestia_run_watchdog()`
//!   - `Celestia-X1.exe --ui`        -> loads `celestia_ui.dll`   -> `celestia_run_ui(argc, argv)`

use std::env;
use std::ffi::{CString, OsStr};
use std::os::raw::{c_char, c_int};
use std::os::windows::ffi::OsStrExt;
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

fn to_wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

fn main() {
    // A shell started by Electron tooling must still launch desktop Electron apps in GUI mode.
    env::remove_var("ELECTRON_RUN_AS_NODE");
    let args: Vec<String> = env::args().collect();
    let is_ui = args.iter().any(|a| a == "--ui");
    let is_watchdog = args.iter().any(|a| a == "--watchdog");
    let is_keyhook = args.iter().any(|a| a == "--keyhook");

    let Some(exe_dir) = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
    else {
        std::process::exit(if is_ui { 11 } else { 21 });
    };
    // Scope dependency lookup to this load. SetDllDirectoryW also affects child processes.
    let search = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;

    if is_ui {
        let dll_path = exe_dir.join("celestia_ui.dll");
        let dll_w = to_wide(dll_path.as_os_str());
        unsafe {
            let Ok(hmod) = LoadLibraryExW(PCWSTR(dll_w.as_ptr()), None, search) else {
                std::process::exit(11);
            };
            let Some(proc_fn) = GetProcAddress(hmod, PCSTR(b"celestia_run_ui\0".as_ptr())) else {
                std::process::exit(12);
            };
            let run_ui: extern "C" fn(c_int, *mut *mut c_char) -> c_int =
                std::mem::transmute(proc_fn);
            let c_args: Vec<CString> = args
                .iter()
                .map(|s| CString::new(s.as_str()).unwrap_or_else(|_| CString::new("").unwrap()))
                .collect();
            let mut ptrs: Vec<*mut c_char> =
                c_args.iter().map(|s| s.as_ptr() as *mut c_char).collect();
            let code = run_ui(ptrs.len() as c_int, ptrs.as_mut_ptr());
            std::process::exit(code);
        }
    }

    // Core or Watchdog -> load pure-Rust `celestia_core.dll` (zero Qt DLLs!)
    let dll_path = exe_dir.join("celestia_core.dll");
    let dll_w = to_wide(dll_path.as_os_str());
    let sym: &[u8] = if is_watchdog {
        b"celestia_run_watchdog\0"
    } else if is_keyhook {
        b"celestia_run_keyhook\0"
    } else {
        b"celestia_run_core\0"
    };

    unsafe {
        let Ok(hmod) = LoadLibraryExW(PCWSTR(dll_w.as_ptr()), None, search) else {
            std::process::exit(21);
        };
        let Some(proc_fn) = GetProcAddress(hmod, PCSTR(sym.as_ptr())) else {
            std::process::exit(22);
        };
        let entry: extern "C" fn() -> c_int = std::mem::transmute(proc_fn);
        let code = entry();
        std::process::exit(code);
    }
}

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::FreeLibrary;
use windows::Win32::Foundation::{BOOL, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
};

const EVERYTHING_REQUEST_FILE_NAME: u32 = 0x00000001;
const EVERYTHING_REQUEST_PATH: u32 = 0x00000002;
const EVERYTHING_REQUEST_FULL_PATH_AND_FILE_NAME: u32 = 0x00000004;
const EVERYTHING_REQUEST_SIZE: u32 = 0x00000010;
const EVERYTHING_SORT_NAME_ASCENDING: u32 = 1;

#[derive(Debug, Clone)]
pub struct EverythingResult {
    pub name: String,
    pub path: String,
    pub is_folder: bool,
}

pub struct EverythingBackend {
    module: Option<HMODULE>,
}

// The backend is moved to one dedicated search thread and is never shared across threads.
unsafe impl Send for EverythingBackend {}

impl Drop for EverythingBackend {
    fn drop(&mut self) {
        if let Some(module) = self.module.take() {
            unsafe {
                let _ = FreeLibrary(module);
            }
        }
    }
}

impl EverythingBackend {
    pub fn new() -> Self {
        let Some(install_dir) = find_install_dir() else {
            return Self { module: None };
        };
        let Some(dll_path) = find_dll(&install_dir) else {
            return Self { module: None };
        };
        let wide = to_wide(dll_path.to_string_lossy().as_ref());
        let module = unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())).ok() };
        Self { module }
    }

    pub fn available(&self) -> bool {
        self.module.is_some()
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<EverythingResult> {
        let Some(module) = self.module else {
            return Vec::new();
        };
        if query.trim().is_empty() || limit == 0 {
            return Vec::new();
        }

        type SetSearch = unsafe extern "system" fn(PCWSTR);
        type SetMax = unsafe extern "system" fn(u32);
        type SetOffset = unsafe extern "system" fn(u32);
        type SetRequestFlags = unsafe extern "system" fn(u32);
        type SetSort = unsafe extern "system" fn(u32);
        type Query = unsafe extern "system" fn(BOOL) -> BOOL;
        type GetNumResults = unsafe extern "system" fn() -> u32;
        type GetResultFullPathName = unsafe extern "system" fn(u32, *mut u16, u32) -> u32;
        type IsFolderResult = unsafe extern "system" fn(u32) -> BOOL;
        type Reset = unsafe extern "system" fn();

        unsafe {
            let Some(set_search) = proc::<SetSearch>(module, b"Everything_SetSearchW\0") else {
                return Vec::new();
            };
            let Some(set_max) = proc::<SetMax>(module, b"Everything_SetMax\0") else {
                return Vec::new();
            };
            let Some(set_offset) = proc::<SetOffset>(module, b"Everything_SetOffset\0") else {
                return Vec::new();
            };
            let Some(set_flags) = proc::<SetRequestFlags>(module, b"Everything_SetRequestFlags\0")
            else {
                return Vec::new();
            };
            let Some(set_sort) = proc::<SetSort>(module, b"Everything_SetSort\0") else {
                return Vec::new();
            };
            let Some(query_fn) = proc::<Query>(module, b"Everything_QueryW\0") else {
                return Vec::new();
            };
            let Some(get_count) = proc::<GetNumResults>(module, b"Everything_GetNumResults\0")
            else {
                return Vec::new();
            };
            let Some(get_path) =
                proc::<GetResultFullPathName>(module, b"Everything_GetResultFullPathNameW\0")
            else {
                return Vec::new();
            };
            let Some(is_folder) = proc::<IsFolderResult>(module, b"Everything_IsFolderResult\0")
            else {
                return Vec::new();
            };
            let Some(reset) = proc::<Reset>(module, b"Everything_Reset\0") else {
                return Vec::new();
            };

            let search = to_wide(query);
            set_search(PCWSTR(search.as_ptr()));
            set_max(limit.min(u32::MAX as usize) as u32);
            set_offset(0);
            set_flags(
                EVERYTHING_REQUEST_FILE_NAME
                    | EVERYTHING_REQUEST_PATH
                    | EVERYTHING_REQUEST_FULL_PATH_AND_FILE_NAME
                    | EVERYTHING_REQUEST_SIZE,
            );
            set_sort(EVERYTHING_SORT_NAME_ASCENDING);

            if !query_fn(BOOL(1)).as_bool() {
                reset();
                return Vec::new();
            }

            let count = get_count().min(limit.min(u32::MAX as usize) as u32);
            let mut results = Vec::with_capacity(count as usize);
            for index in 0..count {
                let mut buf = [0u16; 520];
                let length = get_path(index, buf.as_mut_ptr(), buf.len() as u32);
                if length == 0 {
                    continue;
                }
                let path = String::from_utf16_lossy(&buf[..length.min(buf.len() as u32) as usize]);
                let path = path.trim_end_matches('\0').to_string();
                if path.is_empty() {
                    continue;
                }
                let name = Path::new(&path)
                    .file_name()
                    .map(|value| value.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone());
                results.push(EverythingResult {
                    name,
                    path,
                    is_folder: is_folder(index).as_bool(),
                });
            }
            reset();
            results
        }
    }
}

unsafe fn proc<T>(module: HMODULE, name: &[u8]) -> Option<T> {
    let address = GetProcAddress(module, PCSTR(name.as_ptr()))?;
    let address = address as usize;
    Some(std::mem::transmute_copy(&address))
}

fn find_install_dir() -> Option<PathBuf> {
    for key in [
        r"SOFTWARE\voidtools\Everything",
        r"SOFTWARE\WOW6432Node\voidtools\Everything",
    ] {
        let key = to_wide(key);
        let mut hkey = HKEY::default();
        unsafe {
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(key.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_ok()
            {
                let dir = reg_read_sz(hkey, "InstallFolder");
                let _ = RegCloseKey(hkey);
                if let Some(dir) = dir {
                    return Some(PathBuf::from(dir));
                }
            }
        }
    }

    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from)?;
    let dir = program_files.join("Everything");
    dir.is_dir().then_some(dir)
}

fn find_dll(install_dir: &Path) -> Option<PathBuf> {
    let candidates = [
        install_dir.join("Everything64.dll"),
        install_dir.join("Everything.dll"),
        PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_default())
            .join(r"YASB\lib\Everything64.dll"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}

fn reg_read_sz(hkey: HKEY, value_name: &str) -> Option<String> {
    let name = to_wide(value_name);
    let mut value_type = REG_SZ;
    let mut size = 0u32;
    unsafe {
        if RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut size),
        )
        .is_err()
            || value_type != REG_SZ
            || size < 2
        {
            return None;
        }
        let mut buf = vec![0u16; (size as usize + 1) / 2];
        if RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
        .is_err()
        {
            return None;
        }
        let len = buf.iter().position(|&ch| ch == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

fn to_wide(value: &str) -> Vec<u16> {
    OsStr::new(value).encode_wide().chain(Some(0)).collect()
}

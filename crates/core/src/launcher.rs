//! Native Windows Application Indexer, Fuzzy Search, Inline Calculator, and Shell Launcher.

use crate::everything::EverythingBackend;
use anyhow::{ensure, Context, Result};
use celestia_protocol::ipc::AppEntry;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use tracing::{info, warn};
use windows::core::{w, Interface, BSTR, GUID, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Foundation::GlobalFree;
use windows::Win32::Foundation::{HANDLE, HWND, POINT};
use windows::Win32::Storage::FileSystem::SearchPathW;
use windows::Win32::System::Com::{
    CoAllowSetForegroundWindow, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    IDispatch, IPersistFile, IServiceProvider, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER,
    COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::PropertiesSystem::{PSGetPropertyKeyFromName, PROPERTYKEY};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, DoEnvironmentSubstW, FOLDERID_AppsFolder, FOLDERID_CommonPrograms,
    FOLDERID_CommonStartMenu, FOLDERID_Programs, FOLDERID_StartMenu, IEnumShellItems,
    IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellItem, IShellItem2, IShellLinkW,
    IShellWindows, SHGetKnownFolderItem, SHGetKnownFolderPath, SHOpenFolderAndSelectItems,
    SHParseDisplayName, SID_STopLevelBrowser, ShellLink, ShellWindows, KF_FLAG_DEFAULT,
    SIGDN_NORMALDISPLAY, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub(crate) fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let folder = OsString::from_wide(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Some(folder.into())
    }
}

pub struct AppIndexer {
    shortcuts: Vec<AppEntry>,
    builtins: Vec<AppEntry>,
    launch_counts: HashMap<String, u32>,
    everything_available: bool,
    everything: Option<EverythingBackend>,
}

pub struct InstalledApps {
    shortcuts: Vec<AppEntry>,
    builtins: Vec<AppEntry>,
}

impl AppIndexer {
    pub fn new() -> Self {
        let packaged = packaged_apps().unwrap_or_else(|err| {
            warn!("Cannot enumerate packaged launcher apps: {err:#}");
            Vec::new()
        });
        Self::from_roots(Self::roots(), packaged)
    }

    fn roots() -> Vec<PathBuf> {
        // Programs can be redirected independently. Visit it first so its children
        // keep their usual categories when we also scan the Start Menu root.
        let mut roots = Vec::new();
        for (menu, programs, env) in [
            (FOLDERID_StartMenu, FOLDERID_Programs, "APPDATA"),
            (
                FOLDERID_CommonStartMenu,
                FOLDERID_CommonPrograms,
                "PROGRAMDATA",
            ),
        ] {
            let root = known_folder(&menu).or_else(|| {
                std::env::var_os(env)
                    .map(|p| PathBuf::from(p).join(r"Microsoft\Windows\Start Menu"))
            });
            roots.extend(
                known_folder(&programs).or_else(|| root.as_ref().map(|p| p.join("Programs"))),
            );
            roots.extend(root);
        }
        roots
    }

    fn from_roots(roots: Vec<PathBuf>, packaged: Vec<AppEntry>) -> Self {
        let apps = Self::read_roots(roots, packaged);
        let everything = EverythingBackend::new();
        let everything_available = everything.available();
        Self {
            shortcuts: apps.shortcuts,
            builtins: apps.builtins,
            launch_counts: HashMap::new(),
            everything_available,
            everything: Some(everything),
        }
    }

    fn read_roots(roots: Vec<PathBuf>, packaged: Vec<AppEntry>) -> InstalledApps {
        let mut shortcuts = Vec::new();
        let mut visited = HashSet::new();
        for root in roots {
            scan_dir(&root, &root, &mut visited, &mut shortcuts);
        }
        let mut targets: HashSet<_> = shortcuts
            .iter()
            .map(|app| app.path.to_lowercase())
            .collect();
        shortcuts.extend(
            packaged
                .into_iter()
                .filter(|app| targets.insert(app.path.to_lowercase())),
        );
        shortcuts.sort_by_cached_key(|app| (app.name.to_lowercase(), app.path.clone()));
        info!(
            "App Launcher indexed {} Start Menu shortcuts and packaged apps",
            shortcuts.len()
        );

        // Keep fallback commands searchable without mixing them into the shortcut list.
        let mut builtins = Vec::new();
        for (name, cmd, cat) in [
            ("Terminal", "wt.exe", "System"),
            ("PowerShell", "powershell.exe", "System"),
            ("Task Manager", "taskmgr.exe", "System"),
            ("Windows Settings", "ms-settings:", "System"),
            ("File Explorer", "explorer.exe", "System"),
            ("Notepad", "notepad.exe", "Accessories"),
            ("Calculator", "calc.exe", "Accessories"),
        ] {
            if shortcuts
                .iter()
                .any(|app| app.name.eq_ignore_ascii_case(name))
            {
                continue;
            }
            builtins.push(AppEntry {
                name: name.to_string(),
                path: cmd.to_string(),
                category: cat.to_string(),
                is_calc: false,
                is_file: false,
                created: None,
                modified: None,
                file_size: None,
            });
        }

        InstalledApps {
            shortcuts,
            builtins,
        }
    }

    pub fn start_refresh() -> std::io::Result<mpsc::Receiver<Result<InstalledApps, String>>> {
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("celestia-app-refresh".into())
            .spawn(move || {
                let result = (|| -> Result<InstalledApps> {
                    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
                    // Shell inventory enumeration can stall, so it stays off the input loop.
                    let result = packaged_apps().map(|apps| Self::read_roots(Self::roots(), apps));
                    unsafe { CoUninitialize() };
                    result
                })();
                let _ = tx.send(
                    result.map_err(|err| format!("Could not refresh installed apps: {err:#}")),
                );
            })?;
        Ok(rx)
    }

    pub fn replace_apps(&mut self, apps: InstalledApps) {
        self.shortcuts = apps.shortcuts;
        self.builtins = apps.builtins;
    }

    pub fn everything_available(&self) -> bool {
        self.everything_available
    }

    pub fn start_file_search_worker(
        &mut self,
        results_tx: Sender<(String, Vec<AppEntry>)>,
    ) -> Sender<String> {
        let backend = self.everything.take();
        let (query_tx, query_rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            while let Ok(mut query) = query_rx.recv() {
                while let Ok(newer) = query_rx.try_recv() {
                    query = newer;
                }
                let items = file_query(&query)
                    .map(|query| search_file_results(backend.as_ref(), query, 8))
                    .unwrap_or_default();
                if results_tx.send((query, items)).is_err() {
                    break;
                }
            }
        });
        query_tx
    }

    pub fn search(&self, raw_query: &str, match_limit: usize) -> Vec<AppEntry> {
        let q = raw_query.trim();
        if let Some(file_query) = file_query(raw_query) {
            return search_file_results(self.everything.as_ref(), file_query, match_limit);
        }
        if q.is_empty() {
            return self.shortcuts.clone();
        }
        let mut results = Vec::new();

        // 1. Inline calculator (supports `= 2+2` or direct math like `125 * 4`)
        if let Some(calc_val) = eval_quick_math(q) {
            results.push(AppEntry {
                name: format!("= {calc_val}"),
                path: format!("calc-result:{calc_val}"),
                category: "Calculator".into(),
                is_calc: true,
                is_file: false,
                created: None,
                modified: None,
                file_size: None,
            });
        }

        let ql = q.to_ascii_lowercase();
        let mut scored: Vec<(i32, &AppEntry)> = Vec::new();
        let mut normalized = String::new();

        for app in self.shortcuts.iter().chain(&self.builtins) {
            normalized.clone_from(&app.name);
            normalized.make_ascii_lowercase();
            let score = if normalized == ql {
                1000
            } else if normalized.starts_with(&ql) {
                750 - normalized.len() as i32
            } else if normalized.contains(&ql) {
                500 - normalized.len() as i32
            } else if let Some(fuzzy) = fuzzy_subsequence_score(&normalized, &ql) {
                250 + fuzzy
            } else {
                normalized.clone_from(&app.category);
                normalized.make_ascii_lowercase();
                if !normalized.contains(&ql) {
                    continue;
                }
                120
            };
            let freq_bonus = (self.launch_counts.get(&app.path).copied().unwrap_or(0) as i32) * 15;
            scored.push((score + freq_bonus, app));
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        results.extend(
            scored
                .into_iter()
                .take(match_limit.saturating_sub(results.len()))
                .map(|(_, a)| a.clone()),
        );
        results
    }

    pub fn launch(&mut self, path: &str) -> Result<()> {
        self.launch_counted(path, false)
    }

    pub fn launch_as_admin(&mut self, path: &str) -> Result<()> {
        self.launch_counted(path, true)
    }

    fn launch_counted(&mut self, path: &str, admin: bool) -> Result<()> {
        if !path.trim().starts_with("calc-result:") {
            shell_launch(path, admin)?;
            *self.launch_counts.entry(path.to_string()).or_default() += 1;
        }
        Ok(())
    }

    pub fn open_file_location(&self, path: &str) -> Result<()> {
        let (file, _) = launch_target(path)?;
        let resolved = resolve_target_path(&file);
        ensure!(Path::new(&resolved).exists(), "No local file to select");
        let wide = to_wide(&resolved);
        unsafe {
            let mut item = std::ptr::null_mut();
            SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut item, 0, None)?;
            let result = SHOpenFolderAndSelectItems(item, None, 0);
            CoTaskMemFree(Some(item.cast()));
            result?;
        }
        Ok(())
    }

    pub fn copy_file_path(&self, path: &str) -> Result<()> {
        ensure!(
            !path.is_empty() && !path.contains(['\0', '\r', '\n']),
            "Invalid file path"
        );
        copy_clipboard_text(path)
    }

    pub fn copy_file(&self, path: &str) -> Result<()> {
        ensure!(
            !path.is_empty() && !path.contains(['\0', '\r', '\n']) && Path::new(path).is_file(),
            "File no longer exists"
        );
        copy_file_to_clipboard(path)
    }
}

fn search_file_results(
    backend: Option<&EverythingBackend>,
    query: &str,
    limit: usize,
) -> Vec<AppEntry> {
    let Some(backend) = backend.filter(|backend| backend.available()) else {
        return Vec::new();
    };
    backend
        .search(query, limit)
        .into_iter()
        .map(|item| {
            let (created, modified, file_size) = file_details(&item.path, item.is_folder);
            AppEntry {
                name: item.name,
                path: item.path,
                category: if item.is_folder { "Folder" } else { "File" }.into(),
                is_calc: false,
                is_file: !item.is_folder,
                created,
                modified,
                file_size,
            }
        })
        .collect()
}

fn file_details(path: &str, is_folder: bool) -> (Option<String>, Option<String>, Option<u64>) {
    let Ok(metadata) = fs::metadata(path) else {
        return (None, None, None);
    };
    let format_time = |time| {
        chrono::DateTime::<chrono::Local>::from(time)
            .format("%Y-%m-%d %H:%M")
            .to_string()
    };
    (
        metadata.created().ok().map(format_time),
        metadata.modified().ok().map(format_time),
        (!is_folder).then_some(metadata.len()),
    )
}

pub fn is_file_search_query(raw_query: &str) -> bool {
    file_query(raw_query).is_some()
}

#[repr(C)]
struct DropFiles {
    p_files: u32,
    point: POINT,
    f_nc: i32,
    f_wide: i32,
}

fn copy_clipboard_text(text: &str) -> Result<()> {
    let mut bytes: Vec<u16> = text.encode_utf16().collect();
    bytes.push(0);
    let data = unsafe {
        std::slice::from_raw_parts(
            bytes.as_ptr().cast::<u8>(),
            bytes.len() * std::mem::size_of::<u16>(),
        )
    };
    set_clipboard_data(CF_UNICODETEXT.0 as u32, data)
}

fn copy_file_to_clipboard(path: &str) -> Result<()> {
    let header = DropFiles {
        p_files: std::mem::size_of::<DropFiles>() as u32,
        point: POINT::default(),
        f_nc: 0,
        f_wide: 1,
    };
    let mut bytes = Vec::with_capacity(std::mem::size_of::<DropFiles>() + path.len() * 2 + 4);
    bytes.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            (&header as *const DropFiles).cast::<u8>(),
            std::mem::size_of::<DropFiles>(),
        )
    });
    let mut wide = path.encode_utf16().collect::<Vec<u16>>();
    wide.push(0);
    wide.push(0);
    bytes.extend_from_slice(unsafe {
        std::slice::from_raw_parts(
            wide.as_ptr().cast::<u8>(),
            wide.len() * std::mem::size_of::<u16>(),
        )
    });
    set_clipboard_data(CF_HDROP.0 as u32, &bytes)
}

fn set_clipboard_data(format: u32, data: &[u8]) -> Result<()> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len())?;
        let ptr = GlobalLock(memory);
        if ptr.is_null() {
            let _ = GlobalFree(memory);
            anyhow::bail!("Cannot lock clipboard memory");
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.cast::<u8>(), data.len());
        // GlobalUnlock returns FALSE when the lock count reaches zero, even on success.
        let _ = GlobalUnlock(memory);
        if let Err(err) = OpenClipboard(HWND::default()) {
            let _ = GlobalFree(memory);
            return Err(err.into());
        }
        let result = (|| {
            EmptyClipboard()?;
            SetClipboardData(format, HANDLE(memory.0))?;
            Ok(())
        })();
        let _ = CloseClipboard();
        if result.is_err() {
            let _ = GlobalFree(memory);
        }
        result
    }
}

pub(crate) fn launch_target(raw: &str) -> Result<(String, Option<&str>)> {
    let raw = raw.trim();
    ensure!(
        !raw.is_empty() && !raw.contains(['\0', '\r', '\n']),
        "Invalid launch target"
    );
    let (file, args) = if let Some(quoted) = raw.strip_prefix('"') {
        let (file, tail) = quoted
            .split_once('"')
            .context("Missing closing quote in target")?;
        ensure!(
            !file.trim().is_empty() && (tail.is_empty() || tail.starts_with([' ', '\t'])),
            "Invalid quoted target"
        );
        (file, tail)
    } else {
        // An actual file such as `Editor.exe copy.lnk` always wins over a command prefix.
        let command = raw.split_once([' ', '\t']).filter(|(name, tail)| {
            let path = Path::new(name);
            (!name.contains(':') || path.is_absolute())
                && name.to_ascii_lowercase().ends_with(".exe")
                && !raw.starts_with(r"\\")
                && (tail.contains(['"', ':']) || matches!(Path::new(raw).try_exists(), Ok(false)))
        });
        command.unwrap_or((raw, ""))
    };
    let args = args.trim_start();
    ensure!(
        !file.contains('"'),
        "Quote the executable path separately from its arguments"
    );
    if file.eq_ignore_ascii_case("explorer.exe") {
        let arg = args
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(args);
        let lower = arg.to_ascii_lowercase();
        let prefix = r"shell:appsfolder\";
        if lower.starts_with(r"shell:appsfolder\steam://") {
            return Ok((arg[prefix.len()..].to_owned(), None));
        }
        if lower.starts_with("steam://") {
            return Ok((arg.to_owned(), None));
        }
    }
    let file = if file.eq_ignore_ascii_case("taskmgr") || file.eq_ignore_ascii_case("taskmgr.exe") {
        r"%SystemRoot%\System32\Taskmgr.exe"
    } else {
        file
    };
    let file = if file.contains('%') && (file.starts_with('%') || Path::new(file).is_absolute()) {
        let mut buf = to_wide(file);
        ensure!(buf.len() <= 32768, "Launch target too long");
        buf.resize(32768, 0);
        ensure!(
            unsafe { DoEnvironmentSubstW(&mut buf) } >> 16 != 0,
            "Cannot expand target path"
        );
        let len = buf
            .iter()
            .position(|&c| c == 0)
            .context("Invalid expanded path")?;
        let expanded = String::from_utf16(&buf[..len])?;
        ensure!(
            !expanded.trim().is_empty() && !expanded.contains(['"', '\r', '\n']),
            "Invalid expanded target"
        );
        expanded
    } else {
        file.to_owned()
    };
    Ok((file, (!args.is_empty()).then_some(args)))
}

pub(crate) fn shell_launch(raw: &str, admin: bool) -> Result<()> {
    let (file, args) = launch_target(raw)?;
    // Leave links intact so Windows applies their arguments, Start In, show state and activation.
    let path = Path::new(&file);
    let directory = if path.is_absolute() && file.to_ascii_lowercase().ends_with(".exe") {
        path.parent().and_then(Path::to_str)
    } else {
        None
    };
    shell_execute_in_explorer(&file, args, directory, if admin { "runas" } else { "" })
}

pub(crate) fn shell_execute_in_explorer(
    file: &str,
    args: Option<&str>,
    directory: Option<&str>,
    verb: &str,
) -> Result<()> {
    ensure!(
        !file.contains(['\0', '\r', '\n']),
        "Invalid Explorer launch target"
    );
    // The desktop's automation object executes inside Explorer, outside Celestia's process tree.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)
            .context("Cannot connect to Explorer's ShellWindows service")?;
        let desktop = windows
            .FindWindowSW(
                &VARIANT::default(),
                &VARIANT::default(),
                SWC_DESKTOP,
                &mut 0,
                SWFO_NEEDDISPATCH,
            )
            .context("Cannot find the Explorer desktop")?;
        let browser: IShellBrowser = desktop
            .cast::<IServiceProvider>()?
            .QueryService(&SID_STopLevelBrowser)
            .context("Cannot access the Explorer desktop browser")?;
        let folder: IShellFolderViewDual = browser
            .QueryActiveShellView()?
            .GetItemObject::<IDispatch>(SVGIO_BACKGROUND)?
            .cast()?;
        let shell: IShellDispatch2 = folder.Application()?.cast()?;
        let _ = CoAllowSetForegroundWindow(&shell, None);
        shell
            .ShellExecute(
                &BSTR::from(file),
                &VARIANT::from(args.unwrap_or_default()),
                &VARIANT::from(directory.unwrap_or_default()),
                &VARIANT::from(verb),
                &VARIANT::from(SW_SHOWNORMAL.0),
            )
            .context("Explorer could not execute the launch target")?;
    }
    Ok(())
}

pub(crate) fn resolve_target_path(path: &str) -> String {
    // 1. If it's a .lnk shortcut, resolve its actual target .exe via COM IShellLinkW
    if path.to_ascii_lowercase().ends_with(".lnk") {
        unsafe {
            if let Ok(link) =
                CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
            {
                if let Ok(pf) = link.cast::<IPersistFile>() {
                    let wide = to_wide(path);
                    if pf.Load(PCWSTR(wide.as_ptr()), STGM_READ).is_ok() {
                        let mut buf = [0u16; 520];
                        if link.GetPath(&mut buf, std::ptr::null_mut(), 0).is_ok() {
                            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                            let target = String::from_utf16_lossy(&buf[..end]).trim().to_string();
                            if !target.is_empty() && Path::new(&target).exists() {
                                return target;
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. If it's a bare executable like "taskmgr.exe" or "notepad.exe", resolve via SearchPathW
    if !path.contains('\\') && !path.contains('/') {
        let wide = to_wide(path);
        let ext = to_wide(".exe");
        let mut buf = [0u16; 520];
        unsafe {
            let len = SearchPathW(
                PCWSTR::null(),
                PCWSTR(wide.as_ptr()),
                PCWSTR(ext.as_ptr()),
                Some(&mut buf),
                None,
            );
            if len > 0 && (len as usize) < buf.len() {
                return String::from_utf16_lossy(&buf[..len as usize]);
            }
        }
    }

    path.to_string()
}

fn packaged_apps() -> Result<Vec<AppEntry>> {
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        // Use the Shell's visible application inventory, not package directories or manifests.
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut family_key = PROPERTYKEY::default();
        let mut id_key = PROPERTYKEY::default();
        PSGetPropertyKeyFromName(w!("System.AppUserModel.PackageFamilyName"), &mut family_key)?;
        PSGetPropertyKeyFromName(w!("System.AppUserModel.ID"), &mut id_key)?;
        let read_string = |value: windows::core::Result<PWSTR>| {
            let value = value.ok()?;
            if value.is_null() {
                return None;
            }
            let result = value.to_string().ok();
            CoTaskMemFree(Some(value.0.cast()));
            result
        };
        let mut apps = Vec::new();
        loop {
            let mut next = [None];
            items.Next(&mut next, None)?;
            let Some(item) = next[0].take() else {
                break;
            };
            let Ok(item) = item.cast::<IShellItem2>() else {
                continue;
            };
            let Some(family) = read_string(item.GetString(&family_key)) else {
                continue;
            };
            if let (Some(name), Some(id)) = (
                read_string(item.GetDisplayName(SIGDN_NORMALDISPLAY)),
                read_string(item.GetString(&id_key)),
            ) {
                apps.extend(packaged_app(&name, &id, &family));
            }
        }
        Ok(apps)
    }
}

fn packaged_app(name: &str, id: &str, family: &str) -> Option<AppEntry> {
    let (package, app) = id.split_once('!')?;
    if name.trim().is_empty()
        || family.is_empty()
        || !package.eq_ignore_ascii_case(family)
        || app.is_empty()
        || id.contains(['\\', '/', ':', '"', '\0', '\r', '\n'])
    {
        return None;
    }
    Some(AppEntry {
        name: name.trim().into(),
        path: format!(r"shell:AppsFolder\{id}"),
        category: "Application".into(),
        is_calc: false,
        is_file: false,
        created: None,
        modified: None,
        file_size: None,
    })
}

fn scan_dir(root: &Path, dir: &Path, visited: &mut HashSet<String>, out: &mut Vec<AppEntry>) {
    if !visited.insert(dir.to_string_lossy().to_lowercase()) {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            scan_dir(root, &path, visited, out);
            continue;
        }
        let Some(ext) = path.extension().and_then(OsStr::to_str) else {
            continue;
        };
        if !kind.is_file() || !(ext.eq_ignore_ascii_case("lnk") || ext.eq_ignore_ascii_case("url"))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(OsStr::to_str) else {
            continue;
        };
        let category = dir
            .strip_prefix(root)
            .ok()
            .and_then(|rel| rel.components().next())
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .unwrap_or_else(|| "Application".into());
        out.push(AppEntry {
            name: stem.to_string(),
            path: path.to_string_lossy().into_owned(),
            category,
            is_calc: false,
            is_file: false,
            created: None,
            modified: None,
            file_size: None,
        });
    }
}

fn fuzzy_subsequence_score(haystack: &str, needle: &str) -> Option<i32> {
    let mut hi = haystack.chars();
    let mut matched_bonus = 0i32;
    for nc in needle.chars() {
        let mut found = false;
        let mut skips = 0i32;
        for hc in hi.by_ref() {
            if hc == nc {
                found = true;
                break;
            }
            skips += 1;
        }
        if !found {
            return None;
        }
        matched_bonus += (10 - skips.min(9)).max(1);
    }
    Some(matched_bonus)
}

/// Safe recursive-descent arithmetic evaluator (`+`, `-`, `*`, `/`, `(`, `)`) for quick launcher math.
fn eval_quick_math(raw: &str) -> Option<String> {
    let expr = raw.trim().strip_prefix('=').unwrap_or(raw).trim();
    if expr.is_empty() {
        return None;
    }
    let has_op = expr.chars().any(|c| matches!(c, '+' | '-' | '*' | '/'));
    let has_digit = expr.chars().any(|c| c.is_ascii_digit());
    if !has_op || !has_digit {
        return None;
    }
    if !expr
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '*' | '/' | '(' | ')' | '.' | ' '))
    {
        return None;
    }

    let bytes = expr.as_bytes();
    let mut pos = 0usize;
    let val = parse_expr(bytes, &mut pos)?;
    skip_ws(bytes, &mut pos);
    if pos != bytes.len() || !val.is_finite() {
        return None;
    }

    if (val - val.round()).abs() < 1e-9 {
        Some(format!("{}", val.round() as i64))
    } else {
        Some(
            format!("{val:.4}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string(),
        )
    }
}

fn skip_ws(b: &[u8], p: &mut usize) {
    while *p < b.len() && b[*p] == b' ' {
        *p += 1;
    }
}

fn parse_expr(b: &[u8], p: &mut usize) -> Option<f64> {
    let mut lhs = parse_term(b, p)?;
    loop {
        skip_ws(b, p);
        if *p >= b.len() {
            break;
        }
        match b[*p] {
            b'+' => {
                *p += 1;
                lhs += parse_term(b, p)?;
            }
            b'-' => {
                *p += 1;
                lhs -= parse_term(b, p)?;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_term(b: &[u8], p: &mut usize) -> Option<f64> {
    let mut lhs = parse_factor(b, p)?;
    loop {
        skip_ws(b, p);
        if *p >= b.len() {
            break;
        }
        match b[*p] {
            b'*' => {
                *p += 1;
                lhs *= parse_factor(b, p)?;
            }
            b'/' => {
                *p += 1;
                let rhs = parse_factor(b, p)?;
                if rhs.abs() < 1e-12 {
                    return None;
                }
                lhs /= rhs;
            }
            _ => break,
        }
    }
    Some(lhs)
}

fn parse_factor(b: &[u8], p: &mut usize) -> Option<f64> {
    skip_ws(b, p);
    if *p >= b.len() {
        return None;
    }
    if b[*p] == b'-' {
        *p += 1;
        return Some(-parse_factor(b, p)?);
    }
    if b[*p] == b'(' {
        *p += 1;
        let v = parse_expr(b, p)?;
        skip_ws(b, p);
        if *p < b.len() && b[*p] == b')' {
            *p += 1;
            return Some(v);
        }
        return None;
    }
    let start = *p;
    while *p < b.len() && (b[*p].is_ascii_digit() || b[*p] == b'.') {
        *p += 1;
    }
    if *p == start {
        return None;
    }
    std::str::from_utf8(&b[start..*p]).ok()?.parse::<f64>().ok()
}

fn file_query(raw_query: &str) -> Option<&str> {
    let tail = raw_query.strip_prefix('/')?;
    if !tail.chars().next()?.is_whitespace() {
        return None;
    }
    let query = tail.trim_start().trim();
    (!query.is_empty()).then_some(query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_shell_targets_and_argument_boundaries() {
        for target in [
            r"C:\Program Files\My App\app.exe",
            r"C:\Start Menu\My App.lnk",
            r"C:\Start Menu\A & B.url",
            r"shell:AppsFolder\Vendor.App_123!App",
            "ms-settings:network-status",
            "https://example.org/a.exe?q=%20&b=two",
            "wt.exe",
        ] {
            assert_eq!(launch_target(target).unwrap(), (target.into(), None));
        }
        assert_eq!(
            launch_target(r#""C:\Program Files\App.exe" --open "a & b"  """#).unwrap(),
            (
                r"C:\Program Files\App.exe".into(),
                Some(r#"--open "a & b"  """#)
            )
        );
        assert_eq!(
            launch_target(r#"wt.exe -d "C:\My Folder""#).unwrap(),
            ("wt.exe".into(), Some(r#"-d "C:\My Folder""#))
        );
        assert_eq!(
            launch_target(r"explorer.exe shell:AppsFolder\Vendor!App").unwrap(),
            ("explorer.exe".into(), Some(r"shell:AppsFolder\Vendor!App"))
        );
        assert_eq!(
            launch_target(r#"Explorer.EXE "shell:AppsFolder\steam://rungameid/730""#).unwrap(),
            ("steam://rungameid/730".into(), None)
        );
        let expected =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\Taskmgr.exe");
        for raw in [
            "taskmgr",
            "TASKMGR.EXE",
            r"%SystemRoot%\System32\Taskmgr.exe",
        ] {
            assert_eq!(Path::new(&launch_target(raw).unwrap().0), expected);
        }
    }

    #[test]
    fn file_details_include_timestamps_and_file_size() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "celestia-file-details-{}-{nonce}.tmp",
            std::process::id()
        ));
        fs::write(&path, b"details").unwrap();

        let (created, modified, size) = file_details(path.to_str().unwrap(), false);
        let _ = fs::remove_file(path);

        assert!(created.is_some() && modified.is_some());
        assert_eq!(size, Some(7));
    }

    #[test]
    fn invalid_and_calculator_targets_do_not_count() {
        let mut index = AppIndexer::from_roots(vec![], vec![]);
        for input in [" ", "a\0b", "\"missing", "\"\"", "\"app.exe\"oops"] {
            assert!(index.launch(input).is_err());
            assert!(index.launch_as_admin(input).is_err());
        }
        index.launch("calc-result:5").unwrap();
        index.launch_as_admin("calc-result:5").unwrap();
        let missing = std::env::temp_dir()
            .join(format!("celestia-missing-{}", std::process::id()))
            .join("missing.exe");
        assert!(!missing.exists());
        assert!(index.launch(missing.to_str().unwrap()).is_err());
        assert!(index.launch_counts.is_empty());
    }

    #[test]
    fn blank_search_lists_every_shortcut_once_across_both_menus() {
        let base = std::env::temp_dir().join(format!("celestia-launcher-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let ambiguous = base.join("Editor.exe copy.lnk");
        fs::write(&ambiguous, []).unwrap();
        let raw = ambiguous.to_str().unwrap();
        assert_eq!(launch_target(raw).unwrap(), (raw.into(), None));
        let user = base.join("user");
        let shared = base.join("shared");
        let nested = shared.join(r"Programs\Vendor\Tools");
        fs::create_dir_all(&nested).unwrap();
        fs::create_dir_all(user.join("Programs")).unwrap();
        let mut paths = vec![
            user.join("Quick Help.LNK"),
            user.join(r"Programs\Editor.lnk"),
            nested.join("Editor.lnk"),
            shared.join("Zebra.Url"),
        ];
        paths.extend((0..20).map(|i| nested.join(format!("App {i:02}.lnk"))));
        for path in &paths {
            fs::write(path, []).unwrap();
        }
        fs::write(nested.join("desktop.ini"), []).unwrap();
        let mut index = AppIndexer::from_roots(
            vec![user.join("Programs"), user, shared.join("Programs"), shared],
            vec![],
        );
        fs::remove_dir_all(base).unwrap();
        let editor = paths[1].to_string_lossy().into_owned();
        index.launch_counts.insert(editor.clone(), 1);

        for query in ["", "  \t"] {
            let items = index.search(query, 8);
            assert_eq!(items.len(), paths.len());
            assert_eq!(items.first().unwrap().name, "App 00");
            assert_eq!(items.last().unwrap().name, "Zebra");
            assert!(paths
                .iter()
                .all(|p| items.iter().any(|a| Path::new(&a.path) == p)));
        }
        assert_eq!(index.search("App", 8).len(), 8);
        assert_eq!(index.search("Editor", 8)[0].path, editor);
        assert_eq!(index.search("Editor", 8)[1].category, "Vendor");
        assert!(index
            .search("vEnDoR", 8)
            .iter()
            .any(|entry| entry.category == "Vendor"));
        assert_eq!(index.search("qhlp", 8)[0].name, "Quick Help");
        assert_eq!(index.search("zebra", 8)[0].path, paths[3].to_string_lossy());
    }

    #[test]
    fn packaged_inventory_merges_by_identity_without_hiding_desktop_apps() {
        let base =
            std::env::temp_dir().join(format!("celestia-launcher-packaged-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let desktop = base.join("Microsoft Store.lnk");
        fs::write(&desktop, []).unwrap();
        let store = packaged_app(
            "Microsoft Store",
            "Microsoft.WindowsStore_8wekyb3d8bbwe!App",
            "Microsoft.WindowsStore_8wekyb3d8bbwe",
        )
        .unwrap();
        let mut duplicate = store.clone();
        duplicate.path.make_ascii_uppercase();
        let other = packaged_app(
            "Microsoft Store",
            "Vendor.Store_123!App",
            "Vendor.Store_123",
        )
        .unwrap();
        let calculator = packaged_app(
            "Calculator",
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe",
        )
        .unwrap();
        let index = AppIndexer::from_roots(
            vec![base.clone()],
            vec![store.clone(), duplicate, other.clone(), calculator],
        );
        fs::remove_dir_all(base).unwrap();

        let all = index.search("", 1);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].name, "Calculator");
        let stores = index.search("Microsoft Store", 8);
        assert_eq!(stores.len(), 3);
        for path in [desktop.to_string_lossy().as_ref(), &store.path, &other.path] {
            assert!(stores.iter().any(|app| app.path == path));
        }
        assert_eq!(index.search("calculator", 8).len(), 1);
        assert!(!index.builtins.iter().any(|app| app.name == "Calculator"));
        assert!(!store.is_calc && !store.is_file);
        assert_eq!(
            launch_target(&store.path).unwrap(),
            (
                r"shell:AppsFolder\Microsoft.WindowsStore_8wekyb3d8bbwe!App".into(),
                None
            )
        );
    }

    #[test]
    fn manual_refresh_replaces_inventory_without_resetting_ranking_or_file_worker() {
        let base =
            std::env::temp_dir().join(format!("celestia-launcher-refresh-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let removed = base.join("Removed.lnk");
        let retained = base.join("Editor.lnk");
        fs::write(&removed, []).unwrap();
        fs::write(&retained, []).unwrap();
        let mut index = AppIndexer::from_roots(vec![base.clone()], vec![]);
        let editor = retained.to_string_lossy().into_owned();
        index.launch_counts.insert(editor.clone(), 9);
        index.everything = None; // The file-search worker owns the backend after startup.
        let available = index.everything_available;
        let added = base.join("New Editor.lnk");
        fs::remove_file(&removed).unwrap();
        fs::write(&added, []).unwrap();
        let calculator =
            packaged_app("Calculator", "Vendor.Calc_123!App", "Vendor.Calc_123").unwrap();
        for _ in 0..2 {
            let apps = AppIndexer::read_roots(vec![base.clone()], vec![calculator.clone()]);
            index.replace_apps(apps);
            let all = index.search("", 8);
            assert_eq!(all.len(), 3);
            assert!(all.iter().any(|app| Path::new(&app.path) == added));
            assert!(!all.iter().any(|app| Path::new(&app.path) == removed));
            assert_eq!(index.search("Editor", 8)[0].path, editor);
            assert_eq!(index.launch_counts[&editor], 9);
            assert!(index.everything.is_none());
            assert_eq!(index.everything_available, available);
            assert!(!index.builtins.iter().any(|app| app.name == "Calculator"));
        }
        index.replace_apps(AppIndexer::read_roots(vec![base.clone()], vec![]));
        assert!(index.builtins.iter().any(|app| app.name == "Calculator"));
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn packaged_inventory_requires_launch_identity_not_a_package_name_denylist() {
        for (name, id, family) in [
            ("", "Vendor_123!App", "Vendor_123"),
            ("Framework", "", "Vendor.Framework_123"),
            ("Resource package", "Vendor_123!", "Vendor_123"),
            ("Desktop app", "Desktop.App", ""),
            ("Helper", "Vendor_123!App", ""),
            ("Stale registration", "Other_123!App", "Vendor_123"),
            ("Malformed target", "Vendor_123!App\\helper", "Vendor_123"),
            ("Malformed target", "Vendor_123!App\0", "Vendor_123"),
        ] {
            assert!(packaged_app(name, id, family).is_none(), "{name}");
        }
        // Visible system packages and packaged desktop apps are legitimate launch targets too.
        for id in [
            "Microsoft.WindowsStore_8wekyb3d8bbwe!App",
            "MicrosoftWindows.Client.CBS_cw5n1h2txyewy!WindowsBackup",
            "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel",
            "Vendor.Desktop_123!Main",
            "Vendor.Desktop_123!Secondary",
        ] {
            let family = id.split_once('!').unwrap().0;
            let app = packaged_app("Launchable app", id, family).unwrap();
            assert_eq!(app.path, format!(r"shell:AppsFolder\{id}"));
            assert_eq!(launch_target(&app.path).unwrap(), (app.path.clone(), None));
        }
    }

    #[test]
    #[ignore = "reads this user's registered AppsFolder inventory; never launches apps"]
    fn packaged_inventory_read_only_smoke() {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };

        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap() };
        let result = packaged_apps();
        unsafe { CoUninitialize() };
        let apps = result.unwrap();
        assert!(
            !apps.is_empty(),
            "No registered packaged applications found"
        );
        let store = apps.iter().find(|app| {
            app.path
                .eq_ignore_ascii_case(r"shell:AppsFolder\Microsoft.WindowsStore_8wekyb3d8bbwe!App")
        });
        eprintln!(
            "Read-only AppsFolder inventory: {} packaged apps; Microsoft Store present: {}",
            apps.len(),
            store.is_some()
        );
        for app in &apps {
            assert_eq!(launch_target(&app.path).unwrap(), (app.path.clone(), None));
        }
        let index = AppIndexer::from_roots(vec![], apps.clone());
        for app in apps {
            assert!(index
                .search("", 8)
                .iter()
                .any(|entry| entry.path == app.path));
            assert!(index
                .search(&app.name, usize::MAX)
                .iter()
                .any(|entry| entry.path == app.path));
        }
    }

    #[test]
    fn fallback_commands_and_calculator_remain_searchable() {
        let index = AppIndexer::from_roots(vec![], vec![]);
        assert!(index.search("", 8).is_empty());
        assert_eq!(index.search("notepad", 8)[0].path, "notepad.exe");
        let result = index.search("= 2 + 3", 8);
        assert!(result[0].is_calc);
        assert_eq!(result[0].path, "calc-result:5");
    }

    #[test]
    fn file_search_requires_slash_and_whitespace() {
        assert_eq!(file_query("/ report"), Some("report"));
        assert_eq!(file_query("/\treport"), Some("report"));
        assert_eq!(file_query("/   report"), Some("report"));
        assert_eq!(file_query("/report"), None);
        assert_eq!(file_query("/ "), None);
    }
}

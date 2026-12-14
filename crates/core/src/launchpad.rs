//! Celestia owns apps.json and the generated PNGs. YASB is a metadata import only.
use anyhow::{ensure, Context, Result};
use celestia_protocol::{config_dir, ipc::LaunchpadAppItem};
use serde::Deserialize;
use std::collections::{hash_map::DefaultHasher, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use tracing::warn;
use windows::core::HSTRING;
use windows::Win32::Foundation::SIZE;
use windows::Win32::UI::Shell::{
    FOLDERID_CommonPrograms, FOLDERID_Programs, IShellItemImageFactory,
    SHCreateItemFromParsingName, SHGetFileInfoW, SHGetStockIconInfo, SHFILEINFOW,
    SHGFI_ICONLOCATION, SHGSI_ICON, SHSTOCKICONINFO, SIID_APPLICATION, SIID_INTERNET,
    SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, PrivateExtractIconsW, HICON};

#[derive(Deserialize)]
struct Entry {
    title: String,
    path: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    id: Option<u64>,
}

pub struct LaunchpadManager {
    dir: PathBuf,
    items: Vec<LaunchpadAppItem>,
    load_failed: bool,
}

fn yasb_asset(path: &str) -> bool {
    Path::new(path)
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("yasb"))
}

fn managed_icon(dir: &Path, icon: &str) -> Option<&'static str> {
    let path = Path::new(icon);
    if path.parent() != Some(dir) {
        return None;
    }
    let stem = path.file_name()?.to_str()?.strip_suffix(".png")?;
    if let Some((name, key)) = stem.rsplit_once("_cx1_") {
        return (!name.is_empty() && key.len() == 20 && key.bytes().all(|b| b.is_ascii_digit()))
            .then_some("auto");
    }
    let (kind, key) = stem.split_once('-')?;
    if key.len() != 16 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match kind {
        "auto" => Some("auto"),
        "custom" => Some("custom"),
        _ => None,
    }
}

fn valid_png(path: &Path) -> bool {
    image::image_dimensions(path).is_ok_and(|(w, h)| w > 0 && h > 0 && w <= 4096 && h <= 4096)
        && image::open(path).is_ok()
}

unsafe fn save_resource(file: &str, index: i32, dest: &Path) -> bool {
    let mut name = [0u16; 260];
    let wide = HSTRING::from(file);
    if wide.len() >= name.len() || yasb_asset(file) {
        return false;
    }
    name[..wide.len()].copy_from_slice(wide.as_wide());
    let mut icons = [HICON::default()];
    PrivateExtractIconsW(&name, index, 256, 256, Some(&mut icons), None, 0);
    if icons[0].0.is_null() {
        return false;
    }
    let saved = crate::systray::save_hicon_to_png(icons[0], dest);
    let _ = DestroyIcon(icons[0]);
    saved
}

unsafe fn save_app_icon(source: &str, dest: &Path) -> bool {
    let lower = source.to_ascii_lowercase();
    let link = lower.ends_with(".lnk") || lower.ends_with(".url");
    let mut info = SHFILEINFOW::default();
    // Query the shortcut's icon resource and index without rendering its overlay.
    if link
        && SHGetFileInfoW(
            &HSTRING::from(source),
            Default::default(),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICONLOCATION,
        ) != 0
    {
        let len = info.szDisplayName.iter().position(|&v| v == 0).unwrap_or(0);
        let file = String::from_utf16_lossy(&info.szDisplayName[..len]);
        if !file.is_empty() && save_resource(&file, info.iIcon, dest) {
            return true;
        }
    }
    let target = crate::launcher::resolve_target_path(source);
    if (link && target == source) || yasb_asset(&target) {
        return false;
    }
    let lower = target.to_ascii_lowercase();
    if (lower.ends_with(".exe") || lower.ends_with(".ico")) && save_resource(&target, 0, dest) {
        return true;
    }
    let Ok(factory): windows::core::Result<IShellItemImageFactory> =
        SHCreateItemFromParsingName(&HSTRING::from(target), None)
    else {
        return false;
    };
    let Ok(bitmap) = factory.GetImage(SIZE { cx: 256, cy: 256 }, SIIGBF_ICONONLY) else {
        return false;
    };
    crate::systray::save_icon_bitmaps(bitmap, Default::default(), dest)
}

fn icon_for(dir: &Path, title: &str, target: &str, icon: &str) -> Result<String> {
    let previous = managed_icon(dir, icon);
    if previous == Some("custom") && valid_png(Path::new(icon)) {
        return Ok(icon.into());
    }
    let custom = !icon.is_empty() && previous.is_none() && !yasb_asset(icon);
    let mut source = if custom {
        icon.to_owned()
    } else {
        let (file, args) = crate::launcher::launch_target(target)?;
        let arg = args.unwrap_or_default().trim_matches('"');
        if file.eq_ignore_ascii_case("explorer.exe")
            && arg.to_ascii_lowercase().starts_with(r"shell:appsfolder\")
        {
            arg.to_owned()
        } else {
            file
        }
    };
    ensure!(
        !yasb_asset(&source) && !source.contains('\0'),
        "Invalid icon source"
    );
    // A link can move between the common and per-user Start menus. Only use the match for artwork.
    if !custom
        && (source
            .to_ascii_lowercase()
            .starts_with(r"shell:appsfolder\steam://")
            || source.starts_with("steam://")
            || (source.to_ascii_lowercase().ends_with(".lnk") && !Path::new(&source).exists()))
        && !title.contains(['/', '\\', ':', '\0'])
    {
        for folder in [FOLDERID_Programs, FOLDERID_CommonPrograms] {
            if let Some(root) = crate::launcher::known_folder(&folder) {
                let candidate = root.join(format!("{title}.lnk"));
                if candidate.is_file() {
                    source = candidate.to_string_lossy().into_owned();
                    break;
                }
            }
        }
    }
    let path = Path::new(&source);
    let internet = source.contains("://");
    let stamp = if internet {
        None
    } else {
        fs::metadata(path).and_then(|m| m.modified()).ok()
    };
    let mut hash = DefaultHasher::new();
    (source.to_ascii_lowercase(), stamp).hash(&mut hash);
    let dest = if custom {
        dir.join(format!("custom-{:016x}.png", hash.finish()))
    } else {
        let name: String = title
            .chars()
            .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
            .take(48)
            .collect();
        let name = if name.trim().is_empty() {
            "App"
        } else {
            name.trim()
        };
        dir.join(format!("{name}_cx1_{:020}.png", hash.finish()))
    };
    if !valid_png(&dest) {
        fs::create_dir_all(dir)?;
        if stamp.is_none()
            && previous == Some("auto")
            && path.is_absolute()
            && valid_png(Path::new(icon))
        {
            // Keep the last known artwork when a removable drive or shortcut is missing.
            let tmp = dest.with_extension("tmp.png");
            fs::copy(icon, &tmp)?;
            fs::rename(tmp, &dest)?;
        } else if custom && !source.to_ascii_lowercase().ends_with(".ico") {
            let img = image::open(path)?.thumbnail(256, 256);
            let tmp = dest.with_extension("tmp.png");
            img.save(&tmp)?;
            fs::rename(tmp, &dest)?;
        } else if internet || !unsafe { save_app_icon(&source, &dest) } {
            unsafe {
                ensure!(!custom, "Invalid custom icon");
                let mut stock = SHSTOCKICONINFO {
                    cbSize: std::mem::size_of::<SHSTOCKICONINFO>() as u32,
                    ..Default::default()
                };
                SHGetStockIconInfo(
                    if internet {
                        SIID_INTERNET
                    } else {
                        SIID_APPLICATION
                    },
                    SHGSI_ICON,
                    &mut stock,
                )?;
                let saved = crate::systray::save_hicon_to_png(stock.hIcon, &dest);
                let _ = DestroyIcon(stock.hIcon);
                ensure!(saved, "Could not write shortcut PNG");
            }
        }
    }
    Ok(dest.to_string_lossy().into_owned())
}

impl LaunchpadManager {
    pub fn load_or_import_yasb() -> Self {
        let mut mgr = Self {
            dir: config_dir().join("launchpad"),
            items: vec![],
            load_failed: false,
        };
        let file = mgr.dir.join("apps.json");
        if file.exists() {
            if let Err(err) = mgr.load_from_file() {
                warn!("Launchpad load failed: {err}");
                mgr.load_failed = true;
            }
        } else if let Err(err) = mgr.import_from_yasb() {
            tracing::debug!("No initial Launchpad import: {err}");
        }
        mgr
    }

    pub fn list(&self) -> Vec<LaunchpadAppItem> {
        self.items.clone()
    }

    fn load_from_file(&mut self) -> Result<()> {
        let entries: Vec<Entry> = serde_json::from_slice(&fs::read(self.dir.join("apps.json"))?)?;
        let mut used = HashSet::new();
        let mut changed = false;
        let mut next = 1;
        for e in entries {
            let id =
                e.id.filter(|&id| id > 0 && id < 1 << 53 && used.insert(id))
                    .unwrap_or_else(|| {
                        changed = true;
                        while !used.insert(next) {
                            next += 1;
                        }
                        next
                    });
            self.items.push(LaunchpadAppItem {
                id,
                title: e.title,
                path: e.path,
                icon: e.icon.unwrap_or_default(),
                group: e.group.unwrap_or_default(),
            });
        }
        let mut items = self.list();
        for item in &mut items {
            let icon = self.prepare_icon(&item.title, &item.path, &item.icon);
            changed |= item.icon != icon;
            item.icon = icon;
        }
        if changed {
            if let Err(err) = self.commit(items.clone()) {
                self.items = items;
                return Err(err);
            }
        }
        Ok(())
    }

    fn prepare_icon(&self, title: &str, target: &str, icon: &str) -> String {
        let dir = self.dir.join("icons");
        match icon_for(&dir, title, target, icon) {
            Ok(path) => path,
            Err(_) if !icon.is_empty() && !yasb_asset(icon) => {
                if managed_icon(&dir, icon).is_some() && valid_png(Path::new(icon)) {
                    return icon.into();
                }
                icon_for(&dir, title, target, "").unwrap_or_default()
            }
            Err(_) => String::new(),
        }
    }

    fn commit(&mut self, items: Vec<LaunchpadAppItem>) -> Result<()> {
        ensure!(
            !self.load_failed,
            "Existing apps.json could not be loaded. Check the file before editing."
        );
        fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("apps.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&items)?)?;
        fs::rename(tmp, self.dir.join("apps.json"))?;
        let icons = self.dir.join("icons");
        let retained: HashSet<_> = items.iter().map(|i| i.icon.to_lowercase()).collect();
        for old in &self.items {
            if managed_icon(&icons, &old.icon).is_some()
                && !retained.contains(&old.icon.to_lowercase())
            {
                let _ = fs::remove_file(&old.icon);
            }
        }
        self.items = items;
        Ok(())
    }

    pub fn import_from_yasb(&mut self) -> Result<usize> {
        let profile = std::env::var_os("USERPROFILE").context("No user profile")?;
        let file = PathBuf::from(profile).join(".config/yasb/launchpad/apps.json");
        let entries: Vec<Entry> = serde_json::from_slice(&fs::read(file)?)?;
        let mut items = self.list();
        for e in entries {
            let group = e.group.unwrap_or_default();
            if items
                .iter()
                .any(|i| i.path == e.path && i.title == e.title && i.group == group)
            {
                continue;
            }
            let icon = self.prepare_icon(&e.title, &e.path, "");
            items.push(LaunchpadAppItem {
                id: next_id(&items),
                title: e.title,
                path: e.path,
                group,
                icon,
            });
        }
        let added = items.len() - self.items.len();
        if added > 0 {
            self.commit(items)?;
        }
        Ok(added)
    }

    pub fn add_item(
        &mut self,
        title: String,
        path: String,
        icon: String,
        group: String,
    ) -> Result<()> {
        self.update_item(0, title, path, icon, group)
    }

    pub fn update_item(
        &mut self,
        id: u64,
        title: String,
        path: String,
        icon: String,
        group: String,
    ) -> Result<()> {
        ensure!(
            !title.trim().is_empty() && !path.trim().is_empty(),
            "Missing shortcut name or target"
        );
        let mut items = self.list();
        let mut icon = icon.trim();
        if id != 0 {
            let old = items
                .iter()
                .find(|i| i.id == id)
                .context("Unknown shortcut")?;
            if old.path != path.trim()
                && old.icon == icon
                && managed_icon(&self.dir.join("icons"), icon) == Some("auto")
            {
                icon = "";
            }
        }
        let mut item = LaunchpadAppItem {
            id,
            title: title.trim().into(),
            path: path.trim().into(),
            group: group.trim().into(),
            icon: self.prepare_icon(title.trim(), path.trim(), icon),
        };
        if id == 0 {
            item.id = next_id(&items);
            items.push(item);
        } else {
            *items
                .iter_mut()
                .find(|i| i.id == id)
                .context("Unknown shortcut")? = item;
        }
        self.commit(items)
    }

    pub fn move_item(&mut self, ids: &[u64]) -> Result<()> {
        ensure!((2..=self.items.len()).contains(&ids.len()), "Invalid move");
        let positions: std::collections::HashMap<_, _> = self
            .items
            .iter()
            .enumerate()
            .map(|(index, app)| (app.id, index))
            .collect();
        let slots = ids
            .iter()
            .map(|id| positions.get(id).copied().context("Unknown shortcut"))
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            slots.windows(2).all(|w| w[0] < w[1]) || slots.windows(2).all(|w| w[0] > w[1]),
            "Shortcut order has changed"
        );
        // Rotate only the visible slots, leaving search and group exclusions in place.
        let mut items = self.list();
        for pair in slots.windows(2) {
            items.swap(pair[0], pair[1]);
        }
        self.commit(items)
    }

    pub fn remove_item(&mut self, id: u64) -> Result<()> {
        let mut items = self.list();
        items.retain(|it| it.id != id);
        self.commit(items)
    }

    pub fn open_dir(&self) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        fs::read_dir(&self.dir).context("Cannot access Launchpad folder")?;
        crate::launcher::shell_launch(self.dir.to_str().context("Invalid folder path")?, false)
    }

    pub fn launch_path(&self, raw_path: &str) -> anyhow::Result<()> {
        crate::launcher::shell_launch(raw_path, false)
    }
}

fn next_id(items: &[LaunchpadAppItem]) -> u64 {
    let mut id = chrono::Utc::now().timestamp_millis() as u64;
    while items.iter().any(|i| i.id == id) {
        id += 1;
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtered_move_preserves_records_and_rejects_invalid_moves() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("cx1-move-{}", next_id(&[])));
        fs::create_dir(&dir)?;
        let mut mgr = LaunchpadManager {
            dir: dir.clone(),
            items: (1..=4)
                .map(|id| LaunchpadAppItem {
                    id,
                    title: format!("App {id}"),
                    path: format!("app.exe --item={id}"),
                    icon: format!("{id}.png"),
                    group: if id == 2 { "Hidden" } else { "Work" }.into(),
                })
                .collect(),
            load_failed: false,
        };
        let original = serde_json::to_value(mgr.list())?;
        mgr.move_item(&[1, 3, 4])?;
        let file = dir.join("apps.json");
        let saved: serde_json::Value = serde_json::from_slice(&fs::read(&file)?)?;
        assert_eq!(
            saved,
            serde_json::json!([original[2], original[1], original[3], original[0]])
        );
        for bad in [&[1, 1][..], &[3, 9], &[1, 3, 4], &[]] {
            assert!(mgr.move_item(bad).is_err());
        }
        fs::create_dir(dir.join("apps.json.tmp"))?;
        assert!(mgr.move_item(&[1, 4, 3]).is_err());
        assert_eq!(serde_json::to_value(mgr.list())?, saved);
        fs::remove_dir(dir.join("apps.json.tmp"))?;
        mgr.move_item(&[1, 4, 3])?;
        assert_eq!(serde_json::to_value(mgr.list())?, original);
        mgr.dir = file;
        assert!(mgr.open_dir().is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn shortcut_uses_unbadged_resource_and_replaces_legacy_png() -> Result<()> {
        use windows::core::Interface;
        use windows::Win32::System::Com::*;
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
        let dir = std::env::temp_dir().join(format!("cx1-resource-{}", std::process::id()));
        let icons = dir.join("icons");
        fs::create_dir_all(&icons)?;
        let link_path = dir.join("Test.lnk");
        let exe = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("explorer.exe");
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(exe.as_os_str()))?;
            link.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0)?;
            link.cast::<IPersistFile>()?
                .Save(&HSTRING::from(link_path.as_os_str()), true)?;
        }
        let old = icons.join("auto-0123456789abcdef.png");
        image::RgbaImage::new(32, 32).save(&old)?;
        let entry = serde_json::json!([{"id":1,"title":"Test:/App?","path":link_path,"icon":old}]);
        fs::write(dir.join("apps.json"), entry.to_string())?;
        let mut mgr = LaunchpadManager {
            dir: dir.clone(),
            items: vec![],
            load_failed: false,
        };
        mgr.load_from_file()?;
        let new = Path::new(&mgr.items[0].icon);
        assert!(new
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("TestApp_cx1_"));
        assert!(!old.exists());
        assert_eq!(image::image_dimensions(new)?, (256, 256));
        let expected = dir.join("expected.png");
        unsafe {
            assert!(save_resource(exe.to_str().unwrap(), 0, &expected));
            CoUninitialize();
        }
        let actual = image::open(new)?.to_rgba8();
        let expected = image::open(expected)?.to_rgba8();
        assert!(actual
            .pixels()
            .zip(expected.pixels())
            .all(|(a, b)| a == b || (a[3] == 0 && b[3] == 0)));
        fs::remove_file(&link_path)?;
        mgr.load_from_file()?;
        assert_eq!(image::open(&mgr.items[0].icon)?.to_rgba8(), actual);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn owned_icons_migrate_repair_and_cleanup() -> Result<()> {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        let dir =
            std::env::temp_dir().join(format!("cx1-icons-{}-{}", std::process::id(), next_id(&[])));
        fs::create_dir(&dir)?;
        let target = std::env::current_exe()?.to_string_lossy().into_owned();
        let old = serde_json::json!([{"id":7,"title":"Sample","path":target,"icon":"X:/YaSb/Launchpad/missing.png"}]);
        fs::write(dir.join("apps.json"), old.to_string())?;
        let mut mgr = LaunchpadManager {
            dir: dir.clone(),
            items: vec![],
            load_failed: false,
        };
        mgr.load_from_file()?;
        let icon = PathBuf::from(&mgr.items[0].icon);
        assert!(icon.starts_with(dir.join("icons")) && valid_png(&icon));
        assert!(!fs::read_to_string(dir.join("apps.json"))?
            .to_lowercase()
            .contains("yasb"));
        let modified = fs::metadata(&icon)?.modified()?;
        mgr.add_item(
            "Sample".into(),
            target.clone(),
            String::new(),
            "Work".into(),
        )?;
        assert_eq!(mgr.items[0].icon, mgr.items[1].icon);
        assert_eq!(fs::metadata(&icon)?.modified()?, modified);
        fs::write(&icon, b"bad png")?;
        mgr.items.clear();
        mgr.load_from_file()?;
        assert!(valid_png(&icon));
        mgr.remove_item(7)?;
        assert!(icon.exists());
        let id = mgr.items[0].id;
        mgr.update_item(
            id,
            "Web".into(),
            "https://example.invalid/".into(),
            mgr.items[0].icon.clone(),
            String::new(),
        )?;
        assert!(!icon.exists());
        let web = PathBuf::from(&mgr.items[0].icon);
        assert!(valid_png(&web));
        let custom = dir.join("sample.png");
        image::RgbaImage::new(8, 8).save(&custom)?;
        mgr.update_item(
            id,
            "Custom".into(),
            target,
            custom.to_string_lossy().into_owned(),
            String::new(),
        )?;
        let owned = PathBuf::from(&mgr.items[0].icon);
        assert!(valid_png(&owned) && !web.exists() && owned != custom);
        fs::create_dir(dir.join("apps.json.tmp"))?;
        assert!(mgr.remove_item(id).is_err());
        assert!(owned.exists() && mgr.items.len() == 1);
        fs::remove_dir(dir.join("apps.json.tmp"))?;
        mgr.remove_item(id)?;
        assert!(custom.exists() && !owned.exists());
        fs::remove_dir_all(dir)?;
        unsafe {
            CoUninitialize();
        }
        Ok(())
    }
}

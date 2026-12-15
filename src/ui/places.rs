use crate::win32::fs::{get_drives, get_known_folders, KnownFolders};

pub const THIS_PC: &str = "This PC";
pub const HOME: &str = "Home";
pub const GALLERY: &str = "Gallery";
pub const RECYCLE_BIN: &str = "Recycle Bin";
pub const NETWORK: &str = "Network";
pub const LINUX: &str = "Linux";
/// The shell folders behind the two places above.
pub const NETWORK_SHELL: &str = "shell:::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}";
pub const LINUX_SHELL: &str = r"\\wsl.localhost";

/// Whether WSL has a Linux distribution installed (per-user Lxss registrations).
pub fn has_linux() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, RegQueryInfoKeyW, HKEY, HKEY_CURRENT_USER, KEY_READ};
    let key = crate::win32::fs::to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Lxss");
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), 0, KEY_READ, &mut h).is_err() {
            return false;
        }
        let mut subkeys = 0u32;
        let ok = RegQueryInfoKeyW(h, windows::core::PWSTR::null(), None, None, Some(&mut subkeys), None, None, None, None, None, None, None).is_ok();
        let _ = RegCloseKey(h);
        ok && subkeys > 0
    }
}

pub struct Places {
    pub known: KnownFolders,
    pub drives: Vec<Drive>,
    pub quick_access: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct Drive {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub total: u64,
    pub free: u64,
    pub system: bool,
    pub file_system: String,
}

impl Places {
    /// Same data with a fresh Quick access list (window activation, like `syncQuickAccess`).
    pub fn with_quick_access(&self, quick_access: Vec<(String, String)>) -> Places {
        Places { known: self.known.clone(), drives: self.drives.clone(), quick_access }
    }

    /// For a new window: Quick access from the cache when there is one (refreshed live on activation).
    pub fn load() -> Places {
        Self::load_with(true)
    }

    /// With the live Quick access list (after it changed).
    pub fn load_fresh() -> Places {
        Self::load_with(false)
    }

    fn load_with(cached: bool) -> Places {
        let known = get_known_folders();
        crate::win32::instance::trace("  known-folders");
        let cache = if cached { super::prefs::qa_cache() } else { None };
        let mut quick_access: Vec<(String, String)> = match cache {
            Some(items) => items,
            None => {
                let live: Vec<(String, String)> = crate::win32::context_menu::get_quick_access_items().into_iter().map(|q| (q.label, q.path)).collect();
                super::prefs::save_qa_cache(&live);
                live
            }
        };
        if quick_access.is_empty() {
            for (label, path) in [("Desktop", &known.desktop), ("Downloads", &known.downloads), ("Documents", &known.documents), ("Pictures", &known.pictures), ("Music", &known.music), ("Videos", &known.videos)] {
                if !path.is_empty() {
                    quick_access.push((label.to_string(), path.clone()));
                }
            }
            quick_access.push((RECYCLE_BIN.to_string(), RECYCLE_BIN.to_string()));
        }
        let quick_access = super::prefs::apply_qa_order(quick_access);
        crate::win32::instance::trace("  quick-access");
        let places = Places {
            known,
            drives: get_drives()
                .into_iter()
                .map(|d| Drive { path: d.path, name: d.display_name, kind: d.drive_type, total: d.total_bytes, free: d.free_bytes, system: d.is_system_drive, file_system: d.file_system })
                .collect(),
            quick_access,
        };
        crate::win32::instance::trace("  drives");
        places
    }

    fn known_folder(&self, path: &str) -> Option<&'static str> {
        let k = &self.known;
        [
            ("desktop", &k.desktop),
            ("downloads", &k.downloads),
            ("documents", &k.documents),
            ("pictures", &k.pictures),
            ("music", &k.music),
            ("videos", &k.videos),
        ]
        .into_iter()
        .find(|(_, p)| !p.is_empty() && p.eq_ignore_ascii_case(path))
        .map(|(key, _)| key)
    }

    pub fn is_real(path: &str) -> bool {
        !Self::is_virtual(path) && !path.is_empty()
    }

    pub fn is_virtual(path: &str) -> bool {
        matches!(path, THIS_PC | HOME | GALLERY | RECYCLE_BIN | NETWORK | LINUX)
    }

    pub fn title(&self, path: &str) -> String {
        if Self::is_virtual(path) {
            return path.to_string();
        }
        if let Some(d) = self.drives.iter().find(|d| d.path.eq_ignore_ascii_case(path)) {
            return d.name.clone();
        }
        let trimmed = path.trim_end_matches(['\\', '/']);
        trimmed.rsplit(['\\', '/']).next().filter(|s| !s.is_empty()).unwrap_or(path).to_string()
    }

    pub fn tab_title(&self, path: &str) -> String {
        if Self::is_virtual(path) {
            return path.to_string();
        }
        let b = path.as_bytes();
        if (b.len() == 2 || (b.len() == 3 && b[2] == b'\\')) && b[0].is_ascii_alphabetic() && b[1] == b':' {
            return if b.len() == 2 { format!("{path}\\") } else { path.to_string() };
        }
        self.title(path)
    }

    pub fn icon_key(&self, path: &str) -> String {
        match path {
            THIS_PC => "__thispc".to_string(),
            HOME => "__home".to_string(),
            GALLERY => "__gallery".to_string(),
            RECYCLE_BIN => if crate::win32::recycle_bin::is_empty() { "__recycle_empty" } else { "__recycle_full" }.to_string(),
            NETWORK => "__network".to_string(),
            LINUX => "__linux".to_string(),
            _ => match self.known_folder(path) {
                Some(key) => format!("__{key}"),
                None => path.to_string(),
            },
        }
    }

    pub fn window_title(&self, path: &str) -> String {
        if Self::is_virtual(path) {
            return format!("{path} - File Rexplorer");
        }
        let names = [("desktop", "Desktop"), ("downloads", "Downloads"), ("documents", "Documents"), ("pictures", "Pictures"), ("music", "Music"), ("videos", "Videos")];
        if let Some(key) = self.known_folder(path) {
            if let Some((_, name)) = names.iter().find(|(k, _)| *k == key) {
                return format!("{name} - File Rexplorer");
            }
        }
        format!("{path} - File Rexplorer")
    }
}

impl Places {
    pub fn normalize(&self, path: &str) -> String {
        let p = path.trim();
        if p.eq_ignore_ascii_case("recycle bin") || p.to_uppercase().contains("645FF040-5081-101B-9F08-00AA002F954E") {
            return RECYCLE_BIN.to_string();
        }
        for v in [THIS_PC, HOME, GALLERY] {
            if p.eq_ignore_ascii_case(v) {
                return v.to_string();
            }
        }
        if p.len() == 2 && p.ends_with(':') {
            return format!("{p}\\");
        }
        if p.len() > 3 {
            return p.trim_end_matches(['\\', '/']).to_string();
        }
        p.to_string()
    }

    pub fn crumbs(&self, path: &str) -> Vec<(String, String)> {
        if Self::is_virtual(path) {
            return vec![(path.to_string(), path.to_string())];
        }
        let cleaned = path.trim_end_matches(['\\', '/']);
        let lc = cleaned.to_lowercase();
        let k = &self.known;
        for (label, base) in [("Desktop", &k.desktop), ("Downloads", &k.downloads), ("Documents", &k.documents), ("Pictures", &k.pictures), ("Music", &k.music), ("Videos", &k.videos)] {
            if base.is_empty() {
                continue;
            }
            let base_clean = base.trim_end_matches(['\\', '/']);
            let base_lc = base_clean.to_lowercase();
            if lc == base_lc {
                return vec![(label.to_string(), base_clean.to_string())];
            }
            if lc.starts_with(&format!("{base_lc}\\")) {
                let mut out = vec![(label.to_string(), base_clean.to_string())];
                let mut acc = base_clean.to_string();
                for part in cleaned[base_clean.len() + 1..].split('\\').filter(|s| !s.is_empty()) {
                    acc = format!("{acc}\\{part}");
                    out.push((part.to_string(), acc.clone()));
                }
                return out;
            }
        }
        let mut out = Vec::new();
        let mut acc = String::new();
        for (i, part) in cleaned.split('\\').filter(|s| !s.is_empty()).enumerate() {
            if i == 0 {
                acc = format!("{part}\\");
                let label = self.drives.iter().find(|d| d.path.eq_ignore_ascii_case(&acc)).map(|d| d.name.clone()).unwrap_or_else(|| part.to_string());
                out.push((label, acc.clone()));
            } else {
                acc = if acc.ends_with('\\') { format!("{acc}{part}") } else { format!("{acc}\\{part}") };
                out.push((part.to_string(), acc.clone()));
            }
        }
        out
    }
}

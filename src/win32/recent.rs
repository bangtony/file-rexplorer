//! Recent files for Home (Windows keeps them as shortcuts in `%APPDATA%\Microsoft\Windows\Recent`).

use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};

use super::fs::to_wide_null;

#[derive(Clone)]
pub struct RecentItem {
    pub name: String,
    pub path: String,
    /// When it was last opened (the shortcut's time), ms since the Unix epoch.
    pub opened: i64,
}

/// The newest `limit` recent files that still exist (folders are left out, like Home's Recent).
pub fn recent_files(limit: usize) -> Vec<RecentItem> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Vec::new() };
    let dir = std::path::Path::new(&appdata).join(r"Microsoft\Windows\Recent");
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut links: Vec<(i64, std::path::PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| {
            let t = e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
            Some((t, e.path()))
        })
        .collect();
    links.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(link): windows::core::Result<IShellLinkW> = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return out };
        let Ok(file) = link.cast::<IPersistFile>() else { return out };
        for (t, lnk) in links.into_iter().take(limit * 4) {
            let w = to_wide_null(&lnk.to_string_lossy());
            if file.Load(PCWSTR(w.as_ptr()), STGM_READ).is_err() {
                continue;
            }
            let mut buf = [0u16; 1024];
            if link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).is_err() {
                continue;
            }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
            let target = String::from_utf16_lossy(&buf[..len]);
            let target = expand(&target);
            let p = std::path::Path::new(&target);
            if target.is_empty() || !p.is_file() || !seen.insert(target.to_lowercase()) {
                continue;
            }
            out.push(RecentItem { name: p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), path: target, opened: t });
            if out.len() >= limit {
                break;
            }
        }
    }
    out
}

/// `%USERPROFILE%\x` -> `C:\Users\me\x`.
fn expand(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        match after.find('%') {
            Some(b) => {
                let name = &after[..b];
                out.push_str(&std::env::var(name).unwrap_or_else(|_| format!("%{name}%")));
                rest = &after[b + 1..];
            }
            None => {
                out.push_str(&rest[a..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// `own` (files opened in File Rexplorer) and Windows' Recent together, newest first, files
/// that still exist only.
pub fn merged(own: Vec<(String, i64)>, limit: usize) -> Vec<RecentItem> {
    let mut all: Vec<RecentItem> = own
        .into_iter()
        .filter(|(p, _)| std::path::Path::new(p).is_file())
        .map(|(p, t)| RecentItem { name: std::path::Path::new(&p).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), path: p, opened: t })
        .collect();
    all.extend(recent_files(limit));
    all.sort_by(|a, b| b.opened.cmp(&a.opened));
    let mut seen = std::collections::HashSet::new();
    all.retain(|i| seen.insert(i.path.to_lowercase()));
    all.truncate(limit);
    all
}

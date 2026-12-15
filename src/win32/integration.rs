//! Windows integration under `HKCU\Software\Classes` (per user, fully reversible):
//! - File Rexplorer as the default file manager: the default verb of folders and drives, and
//!   Win+E (`::{52205fd8-...}` opennewwindow).
//! - File Rexplorer's Open / Save / Select Folder dialogs: `rexplorer_dialogs.dll` registered
//!   as the in-process server of the system FileOpenDialog / FileSaveDialog classes. COM reads
//!   per-user classes first for normal (non-elevated) processes; the DLL wraps the real dialog
//!   from comdlg32.dll and falls back to it whenever ours cannot be shown.
//! Test instances (`FILE_REXPLORER_INSTANCE`) never touch these keys.

use windows::core::PCWSTR;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
    REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};

use super::fs::to_wide_null;

const CLASSES: &str = r"Software\Classes";
const VERB: &str = "FileRexplorer";
/// Marker value on keys we created, so turning a feature off removes only our own keys.
const MARKER: &str = "FileRexplorer";
const WIN_E: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow";
const OPEN_DIALOG: &str = r"CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}";
const SAVE_DIALOG: &str = r"CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}";
pub const DIALOG_DLL: &str = "rexplorer_dialogs.dll";

fn is_test_instance() -> bool {
    !super::instance::instance_suffix().is_empty()
}

fn full(path: &str) -> Vec<u16> {
    to_wide_null(&format!(r"{CLASSES}\{path}"))
}

fn get(path: &str, name: Option<&str>) -> Option<String> {
    let key = full(path);
    let name_w = name.map(to_wide_null);
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            name_w.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr())),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

fn set(path: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let key = full(path);
    let mut hkey = HKEY::default();
    unsafe {
        let status = RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut hkey, None);
        if status != ERROR_SUCCESS {
            return Err(format!("Registry error {}", status.0));
        }
        let name_w = name.map(to_wide_null);
        let data = to_wide_null(value);
        let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
        let status = RegSetValueExW(hkey, name_w.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr())), 0, REG_SZ, Some(bytes));
        let _ = RegCloseKey(hkey);
        if status != ERROR_SUCCESS {
            return Err(format!("Registry error {}", status.0));
        }
    }
    Ok(())
}

fn delete_value(path: &str, name: Option<&str>) {
    let key = full(path);
    let mut hkey = HKEY::default();
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut hkey, None) == ERROR_SUCCESS {
            let name_w = name.map(to_wide_null);
            let _ = RegDeleteValueW(hkey, name_w.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr())));
            let _ = RegCloseKey(hkey);
        }
    }
}

/// Deletes a key we created (it carries our marker); leaves anything else alone.
fn delete_ours(path: &str) {
    if get(path, Some(MARKER)).is_none() {
        return;
    }
    let key = full(path);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()));
    }
}

/// The installed File Rexplorer (`%LOCALAPPDATA%\Programs\File Rexplorer`) when there is one,
/// else this exe: registrations made from a build in `target\release` still point to the
/// installed copy, which builds never move aside.
pub fn installed_exe() -> std::path::PathBuf {
    let installed = std::env::var("LOCALAPPDATA").ok().map(|d| std::path::Path::new(&d).join(r"Programs\File Rexplorer\file-rexplorer.exe"));
    match installed {
        Some(p) if p.is_file() => p,
        _ => std::env::current_exe().unwrap_or_default(),
    }
}

fn exe_path() -> String {
    installed_exe().to_string_lossy().to_string()
}

fn notify_associations() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

/// Whether folders, drives and Win+E open in this File Rexplorer.
pub fn default_manager_enabled() -> bool {
    let command = format!("\"{}\" \"%1\"", exe_path());
    ["Directory", "Drive"].iter().all(|c| get(&format!(r"{c}\shell"), None).as_deref() == Some(VERB) && get(&format!(r"{c}\shell\{VERB}\command"), None).as_deref() == Some(command.as_str()))
}

pub fn set_default_manager(on: bool) -> Result<(), String> {
    if is_test_instance() {
        return Ok(());
    }
    let exe = exe_path();
    for class in ["Directory", "Drive"] {
        let shell = format!(r"{class}\shell");
        let verb = format!(r"{shell}\{VERB}");
        // Apps that open a folder with an explicit "open" / "explore" verb get Folder's verbs
        // (explorer.exe) unless Directory / Drive have their own, which win over Folder's.
        let explicit = [format!(r"{shell}\open"), format!(r"{shell}\explore")];
        if on {
            set(&verb, None, "Open in File Rexplorer")?;
            set(&verb, Some(MARKER), "1")?;
            set(&format!(r"{verb}\command"), None, &format!("\"{exe}\" \"%1\""))?;
            set(&shell, None, VERB)?;
            for key in &explicit {
                set(key, Some(MARKER), "1")?;
                set(&format!(r"{key}\command"), None, &format!("\"{exe}\" \"%1\""))?;
                set(&format!(r"{key}\command"), Some("DelegateExecute"), "")?;
            }
        } else {
            if get(&shell, None).as_deref() == Some(VERB) {
                delete_value(&shell, None);
            }
            delete_ours(&verb);
            for key in &explicit {
                delete_ours(key);
            }
        }
    }
    if on {
        // Win+E (and "File Explorer" shortcuts that use the same verb).
        set(WIN_E, Some(MARKER), "1")?;
        set(&format!(r"{WIN_E}\command"), None, &format!("\"{exe}\""))?;
        set(&format!(r"{WIN_E}\command"), Some("DelegateExecute"), "")?;
    } else {
        delete_ours(WIN_E);
    }
    notify_associations();
    Ok(())
}

/// rexplorer_dialogs.dll, built by build.rs and carried inside the exe.
static DIALOG_DLL_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rexplorer_dialogs.dll"));

/// Writes the embedded dialogs DLL next to `exe` unless the same one is there already. A DLL that
/// other apps still have loaded can't be overwritten but can be renamed: it is moved aside to
/// `.oldN` (removed on a later start, see `update::cleanup_old`).
pub fn ensure_dialog_dll(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    let dll = exe.parent()?.join(DIALOG_DLL);
    if std::fs::read(&dll).is_ok_and(|b| b == DIALOG_DLL_BYTES) {
        return Some(dll);
    }
    if dll.exists() {
        let old = (1..).map(|n| dll.with_file_name(format!("{DIALOG_DLL}.old{n}"))).find(|p| !p.exists())?;
        std::fs::rename(&dll, &old).ok()?;
    }
    std::fs::write(&dll, DIALOG_DLL_BYTES).ok()?;
    Some(dll)
}

/// On start: keep the DLL next to this exe (and the installed one) current, so Open / Save
/// dialogs of other apps use the matching File Rexplorer after an update.
pub fn sync_dialog_dll() {
    std::thread::spawn(|| {
        if let Ok(exe) = std::env::current_exe() {
            let _ = ensure_dialog_dll(&exe);
        }
        // Test instances leave the installed copy alone.
        if is_test_instance() {
            return;
        }
        let installed = installed_exe();
        if std::env::current_exe().ok().as_deref() != Some(installed.as_path()) && installed.is_file() {
            let _ = ensure_dialog_dll(&installed);
        }
    });
}

fn dialog_dll_path() -> Option<String> {
    let exe = installed_exe();
    let dll = exe.parent()?.join(DIALOG_DLL);
    if !dll.is_file() {
        ensure_dialog_dll(&exe)?;
    }
    dll.is_file().then(|| dll.to_string_lossy().to_string())
}

/// Whether Open / Save / Select Folder dialogs of other apps use File Rexplorer.
pub fn dialogs_enabled() -> bool {
    let Some(dll) = dialog_dll_path() else { return false };
    [OPEN_DIALOG, SAVE_DIALOG].iter().all(|c| get(&format!(r"{c}\InprocServer32"), None).is_some_and(|v| v.eq_ignore_ascii_case(&dll)))
}

pub fn set_dialogs(on: bool) -> Result<(), String> {
    if is_test_instance() {
        return Ok(());
    }
    for class in [OPEN_DIALOG, SAVE_DIALOG] {
        if on {
            let dll = dialog_dll_path().ok_or_else(|| format!("{DIALOG_DLL} is missing next to File Rexplorer"))?;
            set(class, Some(MARKER), "1")?;
            let server = format!(r"{class}\InprocServer32");
            set(&server, None, &dll)?;
            set(&server, Some("ThreadingModel"), "Apartment")?;
        } else {
            delete_ours(class);
        }
    }
    Ok(())
}

//! System-wide folder handler, so apps running as administrator open folders in File Rexplorer too.
//!
//! Elevated processes ignore `HKCU\Software\Classes` (Windows reads only the machine classes for
//! them), so the per-user default file manager registration in `integration.rs` does not reach
//! them. Here `HKLM\Software\Classes` Directory / Drive get the same verbs (default, open,
//! explore). They point to a relay copy of this exe in `%ProgramFiles%\File Rexplorer`, which
//! only administrators can change — an elevated app never runs the user-writable exe from
//! `%LOCALAPPDATA%`. The relay hands the folder to the user's File Rexplorer *unelevated* (to the
//! running one via `WM_COPYDATA`, else started through Explorer's shell, which runs it with the
//! user's normal token) and exits. If neither works it falls back to Windows Explorer.
//! Changing it needs administrator rights: `request` runs `--machine-integration on|off` elevated.

use std::path::{Path, PathBuf};

use windows::core::{Interface, BSTR, PCWSTR, VARIANT};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IDispatch, IServiceProvider, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegGetValueW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{
    IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, SHChangeNotify, ShellExecuteExW, ShellWindows, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::fs::to_wide_null;

const CLASSES: &str = r"Software\Classes";
const APP_KEY: &str = r"Software\File Rexplorer";
const VERB: &str = "FileRexplorer";
const MARKER: &str = "FileRexplorer";
/// The `shell` key's default verb before we set ours (restored when turned off).
const PREV: &str = "FileRexplorerPrev";

fn get(path: &str, name: Option<&str>) -> Option<String> {
    let key = to_wide_null(path);
    let name_w = name.map(to_wide_null);
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let status = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), name_w.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr())), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size))
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

fn set(path: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let key = to_wide_null(path);
    let mut hkey = HKEY::default();
    unsafe {
        let status = RegCreateKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut hkey, None);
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
    let key = to_wide_null(path);
    let mut hkey = HKEY::default();
    unsafe {
        if RegCreateKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()), 0, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut hkey, None) == ERROR_SUCCESS {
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
    let key = to_wide_null(path);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()));
    }
}

pub fn relay_dir() -> PathBuf {
    let pf = std::env::var("ProgramW6432").or_else(|_| std::env::var("ProgramFiles")).unwrap_or_else(|_| r"C:\Program Files".into());
    Path::new(&pf).join("File Rexplorer")
}

pub fn relay_exe() -> PathBuf {
    relay_dir().join("file-rexplorer.exe")
}

/// Whether this process is the relay copy in Program Files.
pub fn is_relay() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    exe.parent().is_some_and(|d| d.to_string_lossy().eq_ignore_ascii_case(&relay_dir().to_string_lossy()))
}

fn command() -> String {
    format!("\"{}\" \"%1\"", relay_exe().to_string_lossy())
}

/// Whether apps running as administrator open folders in File Rexplorer.
pub fn enabled() -> bool {
    relay_exe().is_file()
        && ["Directory", "Drive"].iter().all(|c| {
            get(&format!(r"{CLASSES}\{c}\shell"), None).as_deref() == Some(VERB) && get(&format!(r"{CLASSES}\{c}\shell\{VERB}\command"), None).as_deref() == Some(command().as_str())
        })
}

/// Turns it on or off from a normal process: runs this exe elevated (UAC prompt) and waits.
pub fn request(on: bool) -> Result<(), String> {
    if !super::instance::instance_suffix().is_empty() {
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let file = to_wide_null(&exe.to_string_lossy());
    let params = to_wide_null(&format!("--machine-integration {}", if on { "on" } else { "off" }));
    let verb = to_wide_null("runas");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|_| "Administrator permission was not given".to_string())?;
        if info.hProcess.is_invalid() {
            return Err("Could not start the elevated helper".into());
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        if code != 0 {
            return Err(format!("The elevated helper failed (code {code})"));
        }
    }
    Ok(())
}

/// `--machine-integration on|off` (elevated): copies the relay, writes / removes the HKLM keys.
pub fn apply(on: bool) -> Result<(), String> {
    let user_exe = super::integration::installed_exe();
    let r = apply_inner(on, &user_exe);
    log(&format!("apply {on}: {r:?}; explore -> {}; open -> {}", resolve("explore"), resolve("open")));
    r
}

/// Appends a line to `%TEMP%ile-rexplorer-relay.log` (what the relay did, for diagnostics).
fn log(line: &str) {
    use std::io::Write;
    let path = std::env::temp_dir().join("file-rexplorer-relay.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{t} pid {} elevated={}: {line}", std::process::id(), elevated());
    }
}

fn elevated() -> bool {
    use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = windows::Win32::Foundation::HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0u32;
        let ok = GetTokenInformation(token, TokenElevation, Some(&mut e as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut n).is_ok();
        let _ = CloseHandle(token);
        ok && e.TokenIsElevated != 0
    }
}

/// The command Windows runs for `verb` on a real folder, as this process sees the associations.
fn resolve(verb: &str) -> String {
    use windows::Win32::UI::Shell::{IQueryAssociations, IShellItem, SHCreateItemFromParsingName, ASSOCF_NONE, ASSOCSTR_COMMAND, BHID_AssociationArray};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dir = to_wide_null(&relay_dir().parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default());
        let r: windows::core::Result<String> = (|| {
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(dir.as_ptr()), None)?;
            let qa: IQueryAssociations = item.BindToHandler(None, &BHID_AssociationArray)?;
            let verb_w = to_wide_null(verb);
            let mut buf = vec![0u16; 1024];
            let mut n = buf.len() as u32;
            qa.GetString(ASSOCF_NONE, ASSOCSTR_COMMAND, PCWSTR(verb_w.as_ptr()), windows::core::PWSTR(buf.as_mut_ptr()), &mut n)?;
            Ok(String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)]))
        })();
        r.unwrap_or_else(|e| format!("error {}", e.message()))
    }
}

fn apply_inner(on: bool, user_exe: &Path) -> Result<(), String> {
    let user_exe = user_exe.to_path_buf();
    if on {
        let dir = relay_dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let relay = relay_exe();
        // A running relay keeps its file: move it aside, it is deleted next time.
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                if e.file_name().to_string_lossy().contains(".old") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        if relay.exists() && !relay.as_path().eq(user_exe.as_path()) {
            let old = dir.join(format!("file-rexplorer.exe.old{}", std::process::id()));
            let _ = std::fs::rename(&relay, &old);
        }
        std::fs::copy(&user_exe, &relay).map_err(|e| format!("{}: {e}", relay.display()))?;
        set(APP_KEY, Some("UserExe"), &user_exe.to_string_lossy())?;
        for class in ["Directory", "Drive"] {
            let shell = format!(r"{CLASSES}\{class}\shell");
            let verb = format!(r"{shell}\{VERB}");
            set(&verb, None, "Open in File Rexplorer")?;
            set(&verb, Some(MARKER), "1")?;
            set(&format!(r"{verb}\command"), None, &command())?;
            // Apps that ask for "open" / "explore" (e.g. Electron's shell.openPath) get these.
            for v in ["open", "explore"] {
                let key = format!(r"{shell}\{v}");
                if get(&key, None).is_some() && get(&key, Some(MARKER)).is_none() {
                    continue; // someone else's key: leave it
                }
                set(&key, Some(MARKER), "1")?;
                set(&format!(r"{key}\command"), None, &command())?;
                set(&format!(r"{key}\command"), Some("DelegateExecute"), "")?;
            }
            let current = get(&shell, None).unwrap_or_default();
            if current != VERB {
                set(&shell, Some(PREV), &current)?;
            }
            set(&shell, None, VERB)?;
        }
    } else {
        for class in ["Directory", "Drive"] {
            let shell = format!(r"{CLASSES}\{class}\shell");
            if get(&shell, None).as_deref() == Some(VERB) {
                match get(&shell, Some(PREV)) {
                    Some(prev) if !prev.is_empty() => set(&shell, None, &prev)?,
                    _ => delete_value(&shell, None),
                }
            }
            delete_value(&shell, Some(PREV));
            for v in [VERB, "open", "explore"] {
                delete_ours(&format!(r"{shell}\{v}"));
            }
        }
        let key = to_wide_null(APP_KEY);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr()));
        }
        // The relay may be running right now: then it is removed on the next "on" / by hand.
        let _ = std::fs::remove_file(relay_exe());
        if let Ok(rd) = std::fs::read_dir(relay_dir()) {
            for e in rd.flatten() {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let _ = std::fs::remove_dir(relay_dir());
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

/// The user's File Rexplorer (as registered when this was turned on).
fn user_exe() -> Option<PathBuf> {
    let p = get(APP_KEY, Some("UserExe")).map(PathBuf::from).filter(|p| p.is_file());
    p.or_else(|| {
        let p = PathBuf::from(std::env::var("LOCALAPPDATA").ok()?).join(r"Programs\File Rexplorer\file-rexplorer.exe");
        p.is_file().then_some(p)
    })
}

/// Starts `exe args` through Explorer's own shell, i.e. with the user's normal (unelevated) token.
fn shell_execute_unelevated(exe: &Path, args: &str) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let loc = VARIANT::from(0i32); // CSIDL_DESKTOP
        let empty = VARIANT::default();
        let mut hwnd = 0i32;
        let disp: IDispatch = windows.FindWindowSW(&loc, &empty, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
        let sp: IServiceProvider = disp.cast()?;
        let browser: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser)?;
        let view = browser.QueryActiveShellView()?;
        let bg: IDispatch = view.GetItemObject(SVGIO_BACKGROUND)?;
        let folder_view: IShellFolderViewDual = bg.cast()?;
        let shell: IShellDispatch2 = folder_view.Application()?.cast()?;
        shell.ShellExecute(&BSTR::from(exe.to_string_lossy().as_ref()), &VARIANT::from(args), &VARIANT::from(""), &VARIANT::from("open"), &VARIANT::from(1i32))
    }
}

/// The relay's whole job: hand `path` to the user's File Rexplorer, unelevated.
/// `forward` sends it to a running File Rexplorer (true when it took it).
pub fn relay(path: Option<String>, forward: impl Fn(&Option<String>) -> bool) {
    log(&format!("relay {path:?} args {:?}", std::env::args().skip(1).collect::<Vec<_>>()));
    if forward(&path) {
        log("forwarded to the running File Rexplorer");
        return;
    }
    // A trailing backslash ("C:\") would escape the closing quote: double it.
    let args = path.as_deref().map(|p| if p.ends_with('\\') { format!("\"{p}\\\"") } else { format!("\"{p}\"") }).unwrap_or_default();
    if let Some(exe) = user_exe() {
        match shell_execute_unelevated(&exe, &args) {
            Ok(()) => {
                log(&format!("started {} unelevated", exe.display()));
                return;
            }
            Err(e) => log(&format!("shell launch failed: {}", e.message())),
        }
    }
    log("falling back to explorer.exe");
    // Last resort: Windows Explorer, so the folder still opens.
    let _ = std::process::Command::new(r"C:\Windows\explorer.exe").arg(path.unwrap_or_default()).spawn();
}

use std::cell::RefCell;
use std::process::Command;
use std::sync::{
    atomic::{AtomicBool, AtomicIsize, Ordering},
    Arc,
};
use std::time::Duration;
use windows::core::{Interface, PCSTR, PCWSTR};
use windows::Win32::Foundation::{COLORREF, ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW,
    ReleaseDC, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, IDataObject,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Ole::{
    OleInitialize, OleUninitialize, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CLASSES_ROOT,
    HKEY_CURRENT_USER, KEY_READ, REG_BINARY, REG_EXPAND_SZ, REG_MULTI_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET, STRRET_CSTR, STRRET_OFFSET, STRRET_WSTR};
use windows::Win32::UI::Shell::{
    CLSID_DragDropHelper, IContextMenu, IContextMenu2, IContextMenu3, IDragSourceHelper,
    IDragSourceHelper2, IEnumIDList, IShellFolder, IShellItemImageFactory, SHBindToObject,
    SHBindToParent, SHCreateItemFromParsingName, SHDoDragDrop, SHLoadIndirectString,
    SHParseDisplayName, CMF_ASYNCVERBSTATE, CMF_CANRENAME, CMF_EXPLORE, CMF_EXTENDEDVERBS, CMF_ITEMMENU, CMF_NORMAL,
    CMINVOKECOMMANDINFOEX, CMIC_MASK_PTINVOKE, DSH_ALLOWDROPDESCRIPTIONTEXT, GCS_VERBW,
    SEE_MASK_UNICODE, SHCONTF_FOLDERS, SHCONTF_NONFOLDERS, SHDRAGIMAGE, SHGDN_FORPARSING,
    SHGDN_NORMAL, SIIGBF_BIGGERSIZEOK, DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW,
    GetCursorPos, GetWindowRect, PeekMessageW, RegisterClassW, SetWindowPos,
    ShowWindow, ShowWindowAsync, TrackPopupMenuEx, TranslateMessage, UpdateLayeredWindow,
    HWND_TOPMOST, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOREDRAW, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNORMAL, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    ULW_ALPHA, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::fs::to_wide_null;

#[derive(Debug, Clone)]
pub struct ShellNewItem {
    pub kind: String,
    pub ext: String,
    pub label: String,
}

pub fn get_shell_new_items() -> Vec<ShellNewItem> {
    let mut items = vec![
        ShellNewItem {
            kind: "folder".to_string(),
            ext: String::new(),
            label: "Folder".to_string(),
        },
        ShellNewItem {
            kind: "shortcut".to_string(),
            ext: "lnk".to_string(),
            label: "Shortcut".to_string(),
        },
    ];

    let mut exts: Vec<String> = Vec::new();
    unsafe {
        let subkey = to_wide_null(
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\Discardable\PostSetup\ShellNew",
        );
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        ) == ERROR_SUCCESS
        {
            let val_w = to_wide_null("Classes");
            let mut reg_type = REG_VALUE_TYPE::default();
            let mut size = 0u32;
            if RegQueryValueExW(
                hkey,
                PCWSTR(val_w.as_ptr()),
                None,
                Some(&mut reg_type),
                None,
                Some(&mut size),
            ) == ERROR_SUCCESS
                && reg_type == REG_MULTI_SZ
                && size > 2
            {
                let mut buf = vec![0u16; (size as usize + 1) / 2];
                if RegQueryValueExW(
                    hkey,
                    PCWSTR(val_w.as_ptr()),
                    None,
                    Some(&mut reg_type),
                    Some(buf.as_mut_ptr() as *mut u8),
                    Some(&mut size),
                ) == ERROR_SUCCESS
                {
                    for part in buf.split(|&c| c == 0) {
                        if part.is_empty() {
                            continue;
                        }
                        let s = String::from_utf16_lossy(part);
                        if let Some(ext) = s.strip_prefix('.') {
                            let low = ext.to_ascii_lowercase();
                            if low != "lnk" && low != "library-ms" && !exts.contains(&low) {
                                exts.push(low);
                            }
                        }
                    }
                }
            }
            let _ = RegCloseKey(hkey);
        }
    }

    if !exts.iter().any(|e| e == "txt") {
        if let Some(pos) = exts.iter().position(|e| e == "zip") {
            exts.insert(pos, "txt".to_string());
        } else {
            exts.push("txt".to_string());
        }
    }

    for ext in exts {
        let label = super::fs::get_file_type_name(&ext, false);
        items.push(ShellNewItem {
            kind: "file".to_string(),
            ext,
            label,
        });
    }

    items
}

fn read_shell_new_binary_data(ext: &str) -> Option<Vec<u8>> {
    let reg_path = format!(r".{}\ShellNew", ext);
    let path_w = to_wide_null(&reg_path);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CLASSES_ROOT,
            PCWSTR(path_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return None;
        }
        let val_w = to_wide_null("Data");
        let mut reg_type = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut reg_type),
            None,
            Some(&mut size),
        );
        let data = if ok == ERROR_SUCCESS && reg_type == REG_BINARY && size > 0 {
            let mut buf = vec![0u8; size as usize];
            if RegQueryValueExW(
                hkey,
                PCWSTR(val_w.as_ptr()),
                None,
                Some(&mut reg_type),
                Some(buf.as_mut_ptr()),
                Some(&mut size),
            ) == ERROR_SUCCESS
            {
                Some(buf)
            } else {
                None
            }
        } else {
            None
        };
        let _ = RegCloseKey(hkey);
        data
    }
}

pub fn create_shell_new_item(
    parent_dir: &str,
    kind: &str,
    ext: &str,
    label: &str,
) -> Result<String, String> {
    if kind == "folder" {
        return super::shell::create_folder(parent_dir, "New folder");
    }
    if kind == "shortcut" {
        let target = format!("{}\\New Shortcut.lnk", parent_dir.trim_end_matches('\\'));
        Command::new("rundll32.exe")
            .args(["appwiz.cpl,NewLinkHere", &target])
            .spawn()
            .map_err(|e| format!("Failed to open Shortcut wizard: {}", e))?;
        return Ok(String::new());
    }

    let default_name = format!("New {}.{}", label, ext);
    let created = super::shell::create_file(parent_dir, &default_name)?;

    if let Some(bytes) = read_shell_new_binary_data(ext) {
        let _ = std::fs::write(&created, bytes);
    } else if ext.eq_ignore_ascii_case("zip") {
        let empty_zip: [u8; 22] = [
            0x50, 0x4B, 0x05, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let _ = std::fs::write(&created, empty_zip);
    }

    Ok(created)
}

#[derive(Debug, Clone)]
pub struct ShellMenuItem {
    pub label: String,
    pub icon: Option<String>,
    pub command: String,
}

fn reg_read_string(hkey: HKEY, value_name: Option<&str>) -> Option<String> {
    let name_w = value_name.map(to_wide_null);
    let name_ptr = match &name_w {
        Some(v) => PCWSTR(v.as_ptr()),
        None => PCWSTR::null(),
    };

    let mut reg_type = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let status = unsafe {
        RegQueryValueExW(hkey, name_ptr, None, Some(&mut reg_type), None, Some(&mut size))
    };
    if status != ERROR_SUCCESS || size == 0 {
        return None;
    }
    if reg_type != REG_SZ && reg_type != REG_EXPAND_SZ {
        return None;
    }

    let mut buf = vec![0u16; (size as usize + 1) / 2];
    let status2 = unsafe {
        RegQueryValueExW(
            hkey,
            name_ptr,
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
    };
    if status2 != ERROR_SUCCESS {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let raw = String::from_utf16_lossy(&buf[..len]);
    if reg_type == REG_EXPAND_SZ {
        Some(expand_env_vars(&raw))
    } else {
        Some(raw)
    }
}

fn reg_value_exists(hkey: HKEY, value_name: &str) -> bool {
    let name_w = to_wide_null(value_name);
    let mut size = 0u32;
    let status = unsafe {
        RegQueryValueExW(hkey, PCWSTR(name_w.as_ptr()), None, None, None, Some(&mut size))
    };
    status == ERROR_SUCCESS
}

fn expand_env_vars(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            let mut var = String::new();
            let mut closed = false;
            for nc in chars.by_ref() {
                if nc == '%' {
                    closed = true;
                    break;
                }
                var.push(nc);
            }
            if closed && !var.is_empty() {
                if let Ok(val) = std::env::var(&var) {
                    out.push_str(&val);
                } else {
                    out.push('%');
                    out.push_str(&var);
                    out.push('%');
                }
            } else {
                out.push('%');
                out.push_str(&var);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn resolve_mui_string(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('@') {
        let src_w = to_wide_null(trimmed);
        let mut out_buf = [0u16; 512];
        if unsafe { SHLoadIndirectString(PCWSTR(src_w.as_ptr()), &mut out_buf, None) }.is_ok() {
            let len = out_buf.iter().position(|&c| c == 0).unwrap_or(out_buf.len());
            let resolved = String::from_utf16_lossy(&out_buf[..len]);
            if !resolved.is_empty() {
                return clean_mnemonic(&resolved);
            }
        }
    }
    clean_mnemonic(trimmed)
}

fn clean_mnemonic(s: &str) -> String {
    s.replace("&&", "\0").replace('&', "").replace('\0', "&")
}

fn read_shell_subkeys(reg_path: &str, include_extended: bool) -> Vec<ShellMenuItem> {
    let mut items = Vec::new();
    let path_w = to_wide_null(reg_path);
    let mut root_key = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CLASSES_ROOT, PCWSTR(path_w.as_ptr()), 0, KEY_READ, &mut root_key) }
        != ERROR_SUCCESS
    {
        return items;
    }

    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 256];
        let mut name_len = name_buf.len() as u32;
        let st = unsafe {
            RegEnumKeyExW(
                root_key,
                idx,
                windows::core::PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                windows::core::PWSTR::null(),
                None,
                None,
            )
        };
        if st != ERROR_SUCCESS {
            break;
        }
        idx += 1;

        let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let sub_w = to_wide_null(&sub_name);
        let mut sub_key = HKEY::default();
        if unsafe { RegOpenKeyExW(root_key, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut sub_key) }
            != ERROR_SUCCESS
        {
            continue;
        }

        let is_disabled = reg_value_exists(sub_key, "LegacyDisable")
            || reg_value_exists(sub_key, "ProgrammaticAccessOnly")
            || (!include_extended && reg_value_exists(sub_key, "Extended"));

        if !is_disabled {
            let cmd_w = to_wide_null("command");
            let mut cmd_key = HKEY::default();
            let command = if unsafe {
                RegOpenKeyExW(sub_key, PCWSTR(cmd_w.as_ptr()), 0, KEY_READ, &mut cmd_key)
            } == ERROR_SUCCESS
            {
                let c = reg_read_string(cmd_key, None);
                unsafe {
                    let _ = RegCloseKey(cmd_key);
                }
                c
            } else {
                None
            };

            if let Some(cmd_str) = command {
                if !cmd_str.trim().is_empty() {
                    let raw_label = reg_read_string(sub_key, Some("MUIVerb"))
                        .or_else(|| reg_read_string(sub_key, None))
                        .unwrap_or_else(|| sub_name.clone());
                    let label = resolve_mui_string(&raw_label);
                    let icon = reg_read_string(sub_key, Some("Icon"))
                        .map(|s| expand_env_vars(s.trim().trim_matches('"')));

                    items.push(ShellMenuItem {
                        label,
                        icon,
                        command: cmd_str,
                    });
                }
            }
        }

        unsafe {
            let _ = RegCloseKey(sub_key);
        }
    }

    unsafe {
        let _ = RegCloseKey(root_key);
    }

    items
}

pub fn get_shell_menu_items(kind: &str, shift_held: bool) -> Vec<ShellMenuItem> {
    match kind {
        "background" => read_shell_subkeys(r"Directory\Background\shell", shift_held),
        "folder" => read_shell_subkeys(r"Directory\shell", shift_held),
        "file" => read_shell_subkeys(r"*\shell", shift_held),
        _ => Vec::new(),
    }
}

pub fn run_shell_menu_command(command_template: &str, target_path: &str) -> Result<(), String> {
    let cleaned_path = target_path.trim_end_matches('\\');
    let expanded = expand_env_vars(command_template)
        .replace("%V", cleaned_path)
        .replace("%v", cleaned_path)
        .replace("%W", cleaned_path)
        .replace("%w", cleaned_path)
        .replace("%1", cleaned_path)
        .replace("%L", cleaned_path)
        .replace("%l", cleaned_path);

    let trimmed = expanded.trim();
    let (exe, rest) = if let Some(after_quote) = trimmed.strip_prefix('"') {
        if let Some(end_q) = after_quote.find('"') {
            (&after_quote[..end_q], after_quote[end_q + 1..].trim())
        } else {
            (trimmed, "")
        }
    } else if let Some(sp) = trimmed.find(' ') {
        (&trimmed[..sp], trimmed[sp + 1..].trim())
    } else {
        (trimmed, "")
    };

    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new(exe);
    if !rest.is_empty() {
        cmd.raw_arg(rest);
    }
    if std::path::Path::new(target_path).is_dir() {
        cmd.current_dir(target_path);
    }
    cmd.spawn()
        .map_err(|e| format!("Failed to run '{}': {}", exe, e))?;
    Ok(())
}

use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, HMENU};

struct MenuState {
    cm: IContextMenu,
    cm2: Option<IContextMenu2>,
    cm3: Option<IContextMenu3>,
    hmenu: HMENU,
    pidls: Vec<*mut ITEMIDLIST>,
    paths: Vec<String>,
    from_recycle_bin: bool,
    main_hwnd: HWND,
    pt: POINT,
}

struct BuildReq {
    main: isize,
    paths: Vec<String>,
    shift: bool,
    qa: bool,
    bin: bool,
    pt: POINT,
    out: Result<isize, String>,
}

struct MsgReq {
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    lres: LRESULT,
    handled: bool,
}

struct FinishReq {
    cmd: u32,
    out: String,
}

const WM_MENU_BUILD: u32 = 0x8000 + 0x51;
const WM_MENU_MSG: u32 = 0x8000 + 0x52;
const WM_MENU_FINISH: u32 = 0x8000 + 0x53;

thread_local! {
    /// Lives on the shell-menu thread: the menu currently shown.
    static MENU_STATE: RefCell<Option<MenuState>> = const { RefCell::new(None) };
    /// On the UI thread while a menu is tracked: where to forward menu messages.
    static MENU_WORKER_FOR_SUBCLASS: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

static MENU_WORKER: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

unsafe extern "system" fn menu_worker_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MENU_BUILD => {
            let r = &mut *(lparam.0 as *mut BuildReq);
            r.out = build_menu(HWND(r.main as *mut std::ffi::c_void), &r.paths, r.shift, r.qa, r.bin, r.pt).map(|h| h.0 as isize);
            LRESULT(0)
        }
        WM_MENU_MSG => {
            let r = &mut *(lparam.0 as *mut MsgReq);
            MENU_STATE.with(|m| {
                let m = m.borrow();
                let Some(st) = m.as_ref() else { return };
                if let Some(cm3) = &st.cm3 {
                    let mut lres = LRESULT(0);
                    if cm3.HandleMenuMsg2(r.msg, r.wparam, r.lparam, Some(&mut lres)).is_ok() {
                        r.lres = lres;
                        r.handled = true;
                        return;
                    }
                }
                if r.msg != WM_MENUCHAR {
                    if let Some(cm2) = &st.cm2 {
                        if cm2.HandleMenuMsg(r.msg, r.wparam, r.lparam).is_ok() {
                            r.lres = LRESULT(0);
                            r.handled = true;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MENU_FINISH => {
            let r = &mut *(lparam.0 as *mut FinishReq);
            r.out = finish_menu(r.cmd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// The shell-menu thread (STA with a message-only window). Started lazily on the first right-click
/// so third-party Shell extension DLLs are never loaded until actually needed.
fn menu_worker() -> HWND {
    use std::sync::atomic::Ordering;
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !STARTED.swap(true, Ordering::SeqCst) {
        let _ = std::thread::Builder::new().name("shell-menu".into()).spawn(move || unsafe {
            // Full OLE (like the UI thread): packaged / IExplorerCommand verbs (Terminal, WinRAR 7,
            // ChatGPT…) are not offered on a thread with plain COM.
            let _ = OleInitialize(None);
            let class = to_wide_null("FileRexplorerShellMenuWorker");
            let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
            let wc = windows::Win32::UI::WindowsAndMessaging::WNDCLASSW {
                lpfnWndProc: Some(menu_worker_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            };
            windows::Win32::UI::WindowsAndMessaging::RegisterClassW(&wc);
            let hwnd = windows::Win32::UI::WindowsAndMessaging::CreateWindowExW(
                Default::default(),
                PCWSTR(class.as_ptr()),
                PCWSTR::null(),
                Default::default(),
                0,
                0,
                0,
                0,
                windows::Win32::UI::WindowsAndMessaging::HWND_MESSAGE,
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            MENU_WORKER.store(hwnd.0 as isize, Ordering::SeqCst);
            let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
            while windows::Win32::UI::WindowsAndMessaging::GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            OleUninitialize();
        });
    }
    for _ in 0..400 {
        let h = MENU_WORKER.load(Ordering::SeqCst);
        if h != 0 {
            return HWND(h as *mut std::ffi::c_void);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    HWND::default()
}

const MENU_SUBCLASS_ID: usize = 0x5245_434D;

/// Owner-drawn items and lazy submenus (WinRAR, Send to…) are answered by the handlers, which live
/// on the shell-menu thread.
unsafe extern "system" fn menu_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        let worker = MENU_WORKER_FOR_SUBCLASS.with(|w| w.get());
        if worker != 0 {
            let mut r = MsgReq { msg, wparam, lparam, lres: LRESULT(0), handled: false };
            SendMessageW(HWND(worker as *mut std::ffi::c_void), WM_MENU_MSG, WPARAM(0), LPARAM(&mut r as *mut MsgReq as isize));
            if r.handled {
                return r.lres;
            }
        }
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

const QUICK_ACCESS_SHELL_PATH: &str = "shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}";
const RECYCLE_BIN_PARSING: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";
const THIS_PC_SHELL_PATH: &str = "shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
const RECYCLE_BIN_SHELL_PATH: &str = "shell:::{645FF040-5081-101B-9F08-00AA002F954E}";

#[derive(Debug, Clone)]
pub struct QuickAccessItem {
    pub label: String,
    pub path: String,
}

pub(crate) unsafe fn strret_to_string(sr: &STRRET, child_pidl: *const ITEMIDLIST) -> String {
    match sr.uType {
        t if t == STRRET_WSTR.0 as u32 => {
            let pw = sr.Anonymous.pOleStr;
            if pw.is_null() {
                return String::new();
            }
            let s = pw.to_string().unwrap_or_default();
            CoTaskMemFree(Some(pw.0 as *const _));
            s
        }
        t if t == STRRET_CSTR.0 as u32 => {
            let bytes = &sr.Anonymous.cStr;
            let len = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            String::from_utf8_lossy(&bytes[..len]).to_string()
        }
        t if t == STRRET_OFFSET.0 as u32 => {
            if child_pidl.is_null() {
                return String::new();
            }
            let ptr = (child_pidl as *const u8).add(sr.Anonymous.uOffset as usize);
            let mut len = 0usize;
            while *ptr.add(len) != 0 && len < 512 {
                len += 1;
            }
            String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).to_string()
        }
        _ => String::new(),
    }
}

pub fn get_quick_access_items() -> Vec<QuickAccessItem> {
    let mut items = Vec::new();
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wide = to_wide_null(QUICK_ACCESS_SHELL_PATH);
        let mut qa_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut qa_pidl, 0, None).is_ok()
            && !qa_pidl.is_null()
        {
            if let Ok(qa_folder) = SHBindToObject::<Option<&IShellFolder>, Option<&IBindCtx>, IShellFolder>(
                None,
                qa_pidl as *const ITEMIDLIST,
                None,
            ) {
                let mut enum_id: Option<IEnumIDList> = None;
                let flags = (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0) as u32;
                if qa_folder.EnumObjects(HWND::default(), flags, &mut enum_id).is_ok() {
                    if let Some(enumerator) = enum_id {
                        loop {
                            let mut batch = [std::ptr::null_mut::<ITEMIDLIST>()];
                            let mut fetched = 0u32;
                            if enumerator.Next(&mut batch, Some(&mut fetched)).is_err() || fetched == 0 {
                                break;
                            }
                            let child = batch[0];
                            if child.is_null() {
                                continue;
                            }
                            let mut sr_name = STRRET::default();
                            let label = if qa_folder
                                .GetDisplayNameOf(child as *const ITEMIDLIST, SHGDN_NORMAL, &mut sr_name)
                                .is_ok()
                            {
                                strret_to_string(&sr_name, child as *const ITEMIDLIST)
                            } else {
                                String::new()
                            };
                            let mut sr_path = STRRET::default();
                            let raw_path = if qa_folder
                                .GetDisplayNameOf(child as *const ITEMIDLIST, SHGDN_FORPARSING, &mut sr_path)
                                .is_ok()
                            {
                                strret_to_string(&sr_path, child as *const ITEMIDLIST)
                            } else {
                                String::new()
                            };
                            CoTaskMemFree(Some(child as *const _));

                            if raw_path.is_empty() {
                                continue;
                            }
                            let path_lc = raw_path.to_ascii_lowercase();
                            if path_lc.contains("645ff040-5081-101b-9f08-00aa002f954e") {
                                items.push(QuickAccessItem {
                                    label: if label.is_empty() { "Recycle Bin".to_string() } else { label },
                                    path: "Recycle Bin".to_string(),
                                });
                            } else if !raw_path.starts_with("::{") {
                                items.push(QuickAccessItem {
                                    label: if label.is_empty() { raw_path.clone() } else { label },
                                    path: raw_path,
                                });
                            }
                        }
                    }
                }
            }
            CoTaskMemFree(Some(qa_pidl as *const _));
        }
        if hr.is_ok() {
            CoUninitialize();
        }
    }
    items
}

/// Shows a real Shell context menu. Building it (where shell32 flips the cursor to "busy") and
/// invoking the chosen verb happen on the shell-menu thread, so the window under the mouse never
/// shows a wait cursor; this thread only tracks the finished menu.
pub fn show_native_context_menu(
    raw_main_hwnd: isize,
    paths: &[String],
    shift_held: bool,
    from_quick_access: bool,
    from_recycle_bin: bool,
) -> Result<String, String> {
    if paths.is_empty() {
        return Ok("cancelled".to_string());
    }
    unsafe {
        let main_hwnd = HWND(raw_main_hwnd as *mut std::ffi::c_void);
        let worker = menu_worker();
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mut req = BuildReq { main: raw_main_hwnd, paths: paths.to_vec(), shift: shift_held, qa: from_quick_access, bin: from_recycle_bin, pt, out: Err("Shell menu thread unavailable".into()) };
        SendMessageW(worker, WM_MENU_BUILD, WPARAM(0), LPARAM(&mut req as *mut BuildReq as isize));
        let hmenu = HMENU(req.out? as *mut std::ffi::c_void);

        MENU_WORKER_FOR_SUBCLASS.with(|w| w.set(worker.0 as isize));
        let subclassed = SetWindowSubclass(main_hwnd, Some(menu_subclass_proc), MENU_SUBCLASS_ID, 0).as_bool();
        let cmd_id = TrackPopupMenuEx(hmenu, (TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN).0, pt.x, pt.y, main_hwnd, None).0 as u32;
        if subclassed {
            let _ = RemoveWindowSubclass(main_hwnd, Some(menu_subclass_proc), MENU_SUBCLASS_ID);
        }

        let mut fin = FinishReq { cmd: cmd_id, out: String::new() };
        SendMessageW(worker, WM_MENU_FINISH, WPARAM(0), LPARAM(&mut fin as *mut FinishReq as isize));
        Ok(fin.out)
    }
}

fn normalize_shell_parse_path(p: &str) -> &str {
    match p {
        "This PC" => THIS_PC_SHELL_PATH,
        "Recycle Bin" => RECYCLE_BIN_SHELL_PATH,
        other => other,
    }
}

unsafe fn find_quick_access_child(target_path: &str) -> Option<(IShellFolder, *mut ITEMIDLIST)> {
    let want_lc = if target_path == "Recycle Bin" {
        RECYCLE_BIN_PARSING.to_ascii_lowercase()
    } else {
        target_path.trim_end_matches(['\\', '/']).to_ascii_lowercase()
    };

    let wide = to_wide_null(QUICK_ACCESS_SHELL_PATH);
    let mut qa_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut qa_pidl, 0, None).is_err() || qa_pidl.is_null() {
        return None;
    }
    let qa_folder = SHBindToObject::<Option<&IShellFolder>, Option<&IBindCtx>, IShellFolder>(
        None,
        qa_pidl as *const ITEMIDLIST,
        None,
    )
    .ok();
    CoTaskMemFree(Some(qa_pidl as *const _));
    let qa_folder = qa_folder?;

    let mut enum_id: Option<IEnumIDList> = None;
    let flags = (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0) as u32;
    if qa_folder.EnumObjects(HWND::default(), flags, &mut enum_id).is_err() {
        return None;
    }
    let enumerator = enum_id?;

    loop {
        let mut batch = [std::ptr::null_mut::<ITEMIDLIST>()];
        let mut fetched = 0u32;
        if enumerator.Next(&mut batch, Some(&mut fetched)).is_err() || fetched == 0 {
            break;
        }
        let child = batch[0];
        if child.is_null() {
            continue;
        }
        let mut sr = STRRET::default();
        let matched = if qa_folder.GetDisplayNameOf(child as *const ITEMIDLIST, SHGDN_FORPARSING, &mut sr).is_ok() {
            let p = strret_to_string(&sr, child as *const ITEMIDLIST);
            let p_lc = p.trim_end_matches(['\\', '/']).to_ascii_lowercase();
            p_lc == want_lc || (target_path == "Recycle Bin" && p_lc.contains("645ff040-5081-101b-9f08-00aa002f954e"))
        } else {
            false
        };
        if matched {
            return Some((qa_folder, child));
        }
        CoTaskMemFree(Some(child as *const _));
    }
    None
}

/// Runs on the shell-menu thread: bind the items, build the Shell menu, keep its state for `finish_menu`.
unsafe fn build_menu(
    main_hwnd: HWND,
    paths: &[String],
    shift_held: bool,
    from_quick_access: bool,
    from_recycle_bin: bool,
    pt: POINT,
) -> Result<HMENU, String> {
    let mut full_pidls: Vec<*mut ITEMIDLIST> = Vec::with_capacity(paths.len());
    let mut child_pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
    let mut parent_folder: Option<IShellFolder> = None;

    if from_quick_access && paths.len() == 1 {
        if let Some((qa_folder, child_pidl)) = find_quick_access_child(&paths[0]) {
            parent_folder = Some(qa_folder);
            full_pidls.push(child_pidl);
            child_pidls.push(child_pidl as *const ITEMIDLIST);
        }
    }

    if from_recycle_bin {
        let Some((rb_folder, children)) = super::recycle_bin::bind_items(paths) else {
            return Err("Items not found in Recycle Bin".to_string());
        };
        parent_folder = Some(rb_folder);
        for c in children {
            full_pidls.push(c);
            child_pidls.push(c as *const ITEMIDLIST);
        }
    }

    if parent_folder.is_none() {
        for p in paths {
            let parsed = normalize_shell_parse_path(p);
            let wide = to_wide_null(parsed);
            let mut pidl = std::ptr::null_mut();
            if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None).is_err() || pidl.is_null() {
                continue;
            }
            let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
            match SHBindToParent::<IShellFolder>(pidl, Some(&mut child)) {
                Ok(folder) => {
                    if parent_folder.is_none() {
                        parent_folder = Some(folder);
                    }
                    full_pidls.push(pidl);
                    child_pidls.push(child as *const ITEMIDLIST);
                }
                Err(_) => {
                    CoTaskMemFree(Some(pidl as *const _));
                }
            }
        }
    }

    let cleanup_pidls = |pidls: Vec<*mut ITEMIDLIST>| {
        for p in pidls {
            CoTaskMemFree(Some(p as *const _));
        }
    };

    let Some(folder) = parent_folder else {
        cleanup_pidls(full_pidls);
        return Err("Could not bind shell folder".to_string());
    };
    if child_pidls.is_empty() {
        cleanup_pidls(full_pidls);
        return Err("No valid items".to_string());
    }

    let owner = HWND(MENU_WORKER.load(std::sync::atomic::Ordering::SeqCst) as *mut std::ffi::c_void);
    let _ = main_hwnd;
    let cm_res: Result<IContextMenu, _> = folder.GetUIObjectOf(owner, &child_pidls, None);
    let cm = match cm_res {
        Ok(c) => c,
        Err(e) => {
            cleanup_pidls(full_pidls);
            return Err(format!("GetUIObjectOf failed: {}", e));
        }
    };

    let cm2: Option<IContextMenu2> = cm.cast().ok();
    let cm3: Option<IContextMenu3> = cm.cast().ok();

    let hmenu = match CreatePopupMenu() {
        Ok(m) => m,
        Err(e) => {
            cleanup_pidls(full_pidls);
            return Err(format!("CreatePopupMenu failed: {}", e));
        }
    };

    // As File Explorer does: item menu + async verb state, so packaged / out-of-process verbs
    // (IExplorerCommand) don't block the menu while their server starts.
    let mut flags = CMF_NORMAL | CMF_EXPLORE | CMF_CANRENAME | CMF_ITEMMENU | CMF_ASYNCVERBSTATE;
    if shift_held {
        flags |= CMF_EXTENDEDVERBS;
    }

    if let Err(e) = cm.QueryContextMenu(hmenu, 0, 1, 0x7FFF, flags) {
        let _ = DestroyMenu(hmenu);
        cleanup_pidls(full_pidls);
        return Err(format!("QueryContextMenu failed: {}", e));
    }

    MENU_STATE.with(|m| {
        *m.borrow_mut() = Some(MenuState { cm, cm2, cm3, hmenu, pidls: full_pidls, paths: paths.to_vec(), from_recycle_bin, main_hwnd, pt });
    });
    Ok(hmenu)
}

/// Runs on the shell-menu thread after the menu closed: resolve the verb and invoke it.
unsafe fn finish_menu(cmd_id: u32) -> String {
    let Some(MenuState { cm, hmenu, pidls: full_pidls, paths, from_recycle_bin, main_hwnd, pt, .. }) = MENU_STATE.with(|m| m.borrow_mut().take()) else {
        return "cancelled".to_string();
    };
    let paths = &paths[..];
    let outcome = if cmd_id == 0 {
        "cancelled".to_string()
    } else {
        let offset = (cmd_id - 1) as usize;
        let mut verb_buf = [0u16; 128];
        let verb = if cm
            .GetCommandString(
                offset,
                GCS_VERBW,
                None,
                windows::core::PSTR(verb_buf.as_mut_ptr() as *mut u8),
                verb_buf.len() as u32,
            )
            .is_ok()
        {
            let len = verb_buf.iter().position(|&c| c == 0).unwrap_or(verb_buf.len());
            String::from_utf16_lossy(&verb_buf[..len]).to_ascii_lowercase()
        } else {
            String::new()
        };

        let single_is_dir = paths.len() == 1
            && (paths[0] == "This PC" || std::path::Path::new(&paths[0]).is_dir());

        if from_recycle_bin {
            let cmi = CMINVOKECOMMANDINFOEX {
                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
                hwnd: main_hwnd,
                lpVerb: PCSTR(offset as *const u8),
                lpVerbW: PCWSTR(offset as *const u16),
                nShow: SW_SHOWNORMAL.0,
                ptInvoke: pt,
                ..Default::default()
            };
            let _ = cm.InvokeCommand(&cmi as *const _ as *const _);
            "invoked".to_string()
        } else if verb == "rename" && paths.len() == 1 && paths[0] != "This PC" && paths[0] != "Recycle Bin" {
            "rename".to_string()
        } else if verb == "properties" {
            "properties".to_string()
        } else if verb == "open" && single_is_dir {
            "open".to_string()
        } else if verb == "opennewtab" && single_is_dir {
            "open_new_tab".to_string()
        } else if (verb == "opennewwindow" || verb == "opennewprocess") && single_is_dir {
            "open_new_window".to_string()
        } else {
            let cmi = CMINVOKECOMMANDINFOEX {
                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
                hwnd: main_hwnd,
                lpVerb: PCSTR(offset as *const u8),
                lpVerbW: PCWSTR(offset as *const u16),
                nShow: SW_SHOWNORMAL.0,
                ptInvoke: pt,
                ..Default::default()
            };
            let _ = cm.InvokeCommand(&cmi as *const _ as *const _);
            if verb == "pintohome" || verb == "unpinfromhome" {
                "quick_access_changed".to_string()
            } else {
                "invoked".to_string()
            }
        }
    };

    let _ = DestroyMenu(hmenu);
    for p in full_pidls {
        CoTaskMemFree(Some(p as *const _));
    }
    outcome
}

pub fn start_native_ole_drag(raw_hwnd: isize, paths: &[String]) -> Result<String, String> {
    if paths.is_empty() {
        return Ok("none".to_string());
    }

    unsafe {
        let hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
        let hr = OleInitialize(None);
        let res = start_native_ole_drag_inner(hwnd, paths);
        if hr.is_ok() {
            OleUninitialize();
        }
        res
    }
}

unsafe fn build_drag_card_bitmap(first_path: &str, for_layered: bool) -> Option<HBITMAP> {
    const CARD: i32 = 96;
    const INNER: i32 = 80;
    const COLOR_KEY_BGRA: [u8; 4] = [0xFF, 0x00, 0xFF, 0x00];
    const TRANSPARENT_BGRA: [u8; 4] = [0x00, 0x00, 0x00, 0x00];

    let wide = to_wide_null(first_path);
    let factory: IShellItemImageFactory =
        SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
    let thumb_bmp = factory
        .GetImage(SIZE { cx: INNER, cy: INNER }, SIIGBF_BIGGERSIZEOK)
        .ok()?;

    let mut bmp_info = BITMAP::default();
    let got = GetObjectW(
        thumb_bmp,
        std::mem::size_of::<BITMAP>() as i32,
        Some(&mut bmp_info as *mut _ as *mut _),
    );
    if got == 0 || bmp_info.bmWidth <= 0 || bmp_info.bmHeight <= 0 {
        let _ = DeleteObject(thumb_bmp);
        return None;
    }

    let sw = bmp_info.bmWidth as usize;
    let sh = bmp_info.bmHeight as usize;
    let mut src_bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: sw as i32,
            biHeight: -(sh as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut src_pixels = vec![0u8; sw * sh * 4];
    let hdc = GetDC(None);
    let lines = GetDIBits(
        hdc,
        thumb_bmp,
        0,
        sh as u32,
        Some(src_pixels.as_mut_ptr() as *mut _),
        &mut src_bi,
        DIB_RGB_COLORS,
    );
    let _ = DeleteObject(thumb_bmp);
    if lines == 0 {
        ReleaseDC(None, hdc);
        return None;
    }

    let dst_bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: CARD,
            biHeight: CARD,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let dst_bmp = match CreateDIBSection(hdc, &dst_bi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) {
        Ok(b) => b,
        Err(_) => {
            ReleaseDC(None, hdc);
            return None;
        }
    };
    ReleaseDC(None, hdc);

    if bits_ptr.is_null() {
        let _ = DeleteObject(dst_bmp);
        return None;
    }

    let dst = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (CARD * CARD * 4) as usize);
    let card_u = CARD as usize;
    let outside = if for_layered { TRANSPARENT_BGRA } else { COLOR_KEY_BGRA };

    let r = 6.0f32;
    let c_max = (CARD - 1) as f32;
    for y in 0..card_u {
        let row = card_u - 1 - y;
        for x in 0..card_u {
            let fx = x as f32;
            let fy = y as f32;
            let dx = if fx < r { r - fx } else if fx > c_max - r { fx - (c_max - r) } else { 0.0 };
            let dy = if fy < r { r - fy } else if fy > c_max - r { fy - (c_max - r) } else { 0.0 };
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (row * card_u + x) * 4;
            if dist > r {
                dst[idx..idx + 4].copy_from_slice(&outside);
            } else if for_layered && dist > r - 1.0 {
                let alpha = ((r - dist).clamp(0.0, 1.0) * 235.0) as u8;
                dst[idx] = alpha;
                dst[idx + 1] = alpha;
                dst[idx + 2] = alpha;
                dst[idx + 3] = alpha;
            } else {
                let is_edge = x == 0 || y == 0 || x == card_u - 1 || y == card_u - 1;
                let v = if is_edge { 225 } else { 255 };
                dst[idx] = v;
                dst[idx + 1] = v;
                dst[idx + 2] = v;
                dst[idx + 3] = 255;
            }
        }
    }

    let has_alpha = src_pixels.chunks_exact(4).any(|p| p[3] != 0);
    let is_premul = has_alpha
        && src_pixels
            .chunks_exact(4)
            .all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);

    let scale = (INNER as f32 / sw.max(sh) as f32).min(1.0);
    let dw = ((sw as f32 * scale).round() as usize).clamp(1, INNER as usize);
    let dh = ((sh as f32 * scale).round() as usize).clamp(1, INNER as usize);
    let ox = (card_u - dw) / 2;
    let oy = (card_u - dh) / 2;

    for y in 0..dh {
        let sy = (y * sh / dh).min(sh - 1);
        let dst_row = card_u - 1 - (oy + y);
        for x in 0..dw {
            let sx = (x * sw / dw).min(sw - 1);
            let s_idx = (sy * sw + sx) * 4;
            let b = src_pixels[s_idx] as u32;
            let g = src_pixels[s_idx + 1] as u32;
            let r_ch = src_pixels[s_idx + 2] as u32;
            let a = if has_alpha { src_pixels[s_idx + 3] as u32 } else { 255 };
            if a == 0 {
                continue;
            }
            let d_idx = (dst_row * card_u + (ox + x)) * 4;
            let inv = 255 - a;
            if is_premul {
                dst[d_idx] = (b + inv).min(255) as u8;
                dst[d_idx + 1] = (g + inv).min(255) as u8;
                dst[d_idx + 2] = (r_ch + inv).min(255) as u8;
            } else {
                dst[d_idx] = ((b * a + 255 * inv) / 255) as u8;
                dst[d_idx + 1] = ((g * a + 255 * inv) / 255) as u8;
                dst[d_idx + 2] = ((r_ch * a + 255 * inv) / 255) as u8;
            }
            dst[d_idx + 3] = 255;
        }
    }

    Some(dst_bmp)
}

struct NativeDragOverlayHandle {
    stop: Arc<AtomicBool>,
    overlay_hwnd: Arc<AtomicIsize>,
    thread: Option<std::thread::JoinHandle<()>>,
}

unsafe extern "system" fn drag_overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn create_native_drag_overlay(main_hwnd: HWND, first_path: &str) -> Option<NativeDragOverlayHandle> {
    let hbmp = build_drag_card_bitmap(first_path, true)?;
    let hbmp_raw = hbmp.0 as isize;
    let mut main_rc = RECT::default();
    let _ = GetWindowRect(main_hwnd, &mut main_rc);

    let stop = Arc::new(AtomicBool::new(false));
    let overlay_hwnd_atom = Arc::new(AtomicIsize::new(0));
    let stop_c = Arc::clone(&stop);
    let hwnd_c = Arc::clone(&overlay_hwnd_atom);

    let thread = std::thread::spawn(move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let hbmp = HBITMAP(hbmp_raw as *mut std::ffi::c_void);
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class_name = to_wide_null("FileRexplorerDragCardOverlayVSync");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(drag_overlay_wndproc),
            hInstance: hinst.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);

        let overlay_hwnd = match CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(class_name.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            pt.x - 48,
            pt.y - 48,
            96,
            96,
            None,
            None,
            hinst,
            None,
        ) {
            Ok(h) => h,
            Err(_) => {
                let _ = DeleteObject(hbmp);
                return;
            }
        };

        hwnd_c.store(overlay_hwnd.0 as isize, Ordering::Release);

        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let old_obj = SelectObject(mem_dc, hbmp);
        let sz = SIZE { cx: 96, cy: 96 };
        let src_pt = POINT { x: 0, y: 0 };
        let dst_pt = POINT { x: pt.x - 48, y: pt.y - 48 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 235,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            overlay_hwnd,
            screen_dc,
            Some(&dst_pt),
            Some(&sz),
            mem_dc,
            Some(&src_pt),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(mem_dc, old_obj);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
        let _ = DeleteObject(hbmp);

        let mut prev_x = pt.x;
        let mut prev_y = pt.y;
        let mut prev_inside =
            pt.x >= main_rc.left && pt.x <= main_rc.right && pt.y >= main_rc.top && pt.y <= main_rc.bottom;

        if prev_inside {
            let _ = SetWindowPos(
                overlay_hwnd,
                HWND_TOPMOST,
                pt.x - 48,
                pt.y - 48,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOREDRAW,
            );
        }

        let mut msg = MSG::default();
        while !stop_c.load(Ordering::Acquire) {
            if DwmFlush().is_err() {
                std::thread::sleep(Duration::from_millis(4));
            }
            if stop_c.load(Ordering::Acquire) {
                break;
            }

            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if GetCursorPos(&mut pt).is_ok() {
                let inside = pt.x >= main_rc.left
                    && pt.x <= main_rc.right
                    && pt.y >= main_rc.top
                    && pt.y <= main_rc.bottom;

                if inside != prev_inside || (inside && (pt.x != prev_x || pt.y != prev_y)) {
                    if inside && prev_inside {
                        let _ = SetWindowPos(
                            overlay_hwnd,
                            HWND::default(),
                            pt.x - 48,
                            pt.y - 48,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
                        );
                    } else if inside {
                        let _ = SetWindowPos(
                            overlay_hwnd,
                            HWND_TOPMOST,
                            pt.x - 48,
                            pt.y - 48,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOREDRAW,
                        );
                    } else {
                        let _ = ShowWindow(overlay_hwnd, SW_HIDE);
                    }
                    prev_x = pt.x;
                    prev_y = pt.y;
                    prev_inside = inside;
                }
            }
        }

        hwnd_c.store(0, Ordering::Release);
        let _ = DestroyWindow(overlay_hwnd);
    });

    Some(NativeDragOverlayHandle {
        stop,
        overlay_hwnd: overlay_hwnd_atom,
        thread: Some(thread),
    })
}

unsafe fn destroy_native_drag_overlay(overlay: Option<NativeDragOverlayHandle>) {
    if let Some(mut handle) = overlay {
        handle.stop.store(true, Ordering::Release);
        let raw_h = handle.overlay_hwnd.load(Ordering::Acquire);
        if raw_h != 0 {
            let _ = ShowWindowAsync(HWND(raw_h as *mut std::ffi::c_void), SW_HIDE);
        }
        if let Some(t) = handle.thread.take() {
            let _ = t.join();
        }
    }
}

unsafe fn attach_shell_drag_image(data_obj: &IDataObject, first_path: &str) {
    if let Ok(helper) = CoCreateInstance::<_, IDragSourceHelper>(
        &CLSID_DragDropHelper,
        None,
        CLSCTX_INPROC_SERVER,
    ) {
        if let Ok(helper2) = helper.cast::<IDragSourceHelper2>() {
            let _ = helper2.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32);
        }

        if let Some(hbmp) = build_drag_card_bitmap(first_path, false) {
            let shdi = SHDRAGIMAGE {
                sizeDragImage: SIZE { cx: 96, cy: 96 },
                ptOffset: POINT { x: 48, y: 48 },
                hbmpDragImage: hbmp,
                crColorKey: COLORREF(0x00FF00FF),
            };
            if helper.InitializeFromBitmap(&shdi, data_obj).is_err() {
                let _ = DeleteObject(hbmp);
            }
        }
    }
}

unsafe fn start_native_ole_drag_inner(hwnd: HWND, paths: &[String]) -> Result<String, String> {
    let mut full_pidls: Vec<*mut ITEMIDLIST> = Vec::with_capacity(paths.len());
    let mut child_pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
    let mut parent_folder: Option<IShellFolder> = None;

    for p in paths {
        let wide = to_wide_null(p);
        let mut pidl = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None).is_err() || pidl.is_null() {
            continue;
        }
        let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
        match SHBindToParent::<IShellFolder>(pidl, Some(&mut child)) {
            Ok(folder) => {
                if parent_folder.is_none() {
                    parent_folder = Some(folder);
                }
                full_pidls.push(pidl);
                child_pidls.push(child as *const ITEMIDLIST);
            }
            Err(_) => {
                CoTaskMemFree(Some(pidl as *const _));
            }
        }
    }

    let cleanup = |pidls: Vec<*mut ITEMIDLIST>| {
        for p in pidls {
            CoTaskMemFree(Some(p as *const _));
        }
    };

    let Some(folder) = parent_folder else {
        cleanup(full_pidls);
        return Err("Could not bind shell folder for drag".to_string());
    };
    if child_pidls.is_empty() {
        cleanup(full_pidls);
        return Ok("none".to_string());
    }

    let data_obj: IDataObject = match folder.GetUIObjectOf(hwnd, &child_pidls, None) {
        Ok(d) => d,
        Err(e) => {
            cleanup(full_pidls);
            return Err(format!("GetUIObjectOf(IDataObject) failed: {}", e));
        }
    };

    attach_shell_drag_image(&data_obj, &paths[0]);

    let overlay = create_native_drag_overlay(hwnd, &paths[0]);

    let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    let effect = SHDoDragDrop(hwnd, &data_obj, None, allowed).unwrap_or(DROPEFFECT(0));

    destroy_native_drag_overlay(overlay);
    cleanup(full_pidls);

    let outcome = if (effect.0 & DROPEFFECT_MOVE.0) != 0 {
        "moved"
    } else if (effect.0 & DROPEFFECT_COPY.0) != 0 {
        "copied"
    } else if (effect.0 & DROPEFFECT_LINK.0) != 0 {
        "linked"
    } else {
        "none"
    };
    Ok(outcome.to_string())
}

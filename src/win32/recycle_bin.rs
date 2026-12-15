use windows::core::{PCSTR, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::Common::{ITEMIDLIST, STRRET};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::Shell::{
    IContextMenu, IEnumIDList, IShellFolder, IShellItem2, SHBindToObject, SHCreateItemWithParent,
    SHEmptyRecycleBinW, SHParseDisplayName, CMF_NORMAL, CMINVOKECOMMANDINFOEX, SEE_MASK_UNICODE,
    SHCONTF_FOLDERS, SHCONTF_NONFOLDERS, SHGDN_FORPARSING, SHGDN_NORMAL,
};
use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, SW_SHOWNORMAL};

use super::context_menu::strret_to_string;
use super::fs::{filetime_to_unix_ms, get_file_type_name, to_wide_null};

const RECYCLE_BIN_SHELL_PATH: &str = "shell:::{645FF040-5081-101B-9F08-00AA002F954E}";

const FMTID_DISPLACED: windows::core::GUID =
    windows::core::GUID::from_u128(0x9b174b33_40ff_11d2_a27e_00c04fc30871);
const FMTID_STORAGE: windows::core::GUID =
    windows::core::GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac);
const PKEY_DELETED_FROM: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_DISPLACED, pid: 2 };
const PKEY_DATE_DELETED: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_DISPLACED, pid: 3 };
const PKEY_SIZE: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_STORAGE, pid: 12 };
const PKEY_ITEM_TYPE_TEXT: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_STORAGE, pid: 4 };
const PKEY_DATE_MODIFIED: PROPERTYKEY = PROPERTYKEY { fmtid: FMTID_STORAGE, pid: 14 };

#[derive(Debug, Clone)]
pub struct RecycleEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: i64,
    pub created: i64,
    pub deleted: i64,
    pub original_location: String,
    pub extension: String,
    pub file_type: String,
}

struct ComGuard(bool);

impl ComGuard {
    fn new() -> Self {
        unsafe { ComGuard(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok()) }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

unsafe fn bind_recycle_bin() -> Option<IShellFolder> {
    let wide = to_wide_null(RECYCLE_BIN_SHELL_PATH);
    let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
    if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None).is_err() || pidl.is_null() {
        return None;
    }
    let folder = SHBindToObject::<Option<&IShellFolder>, Option<&IBindCtx>, IShellFolder>(
        None,
        pidl as *const ITEMIDLIST,
        None,
    )
    .ok();
    CoTaskMemFree(Some(pidl as *const _));
    folder
}

unsafe fn for_each_child(folder: &IShellFolder, mut f: impl FnMut(*mut ITEMIDLIST) -> bool) {
    let mut enum_id: Option<IEnumIDList> = None;
    let flags = (SHCONTF_FOLDERS.0 | SHCONTF_NONFOLDERS.0) as u32;
    if folder.EnumObjects(HWND::default(), flags, &mut enum_id).is_err() {
        return;
    }
    let Some(enumerator) = enum_id else { return };
    loop {
        let mut batch = [std::ptr::null_mut::<ITEMIDLIST>()];
        let mut fetched = 0u32;
        if enumerator.Next(&mut batch, Some(&mut fetched)).is_err() || fetched == 0 {
            break;
        }
        if batch[0].is_null() {
            continue;
        }
        if !f(batch[0]) {
            CoTaskMemFree(Some(batch[0] as *const _));
        }
    }
}

unsafe fn display_name(folder: &IShellFolder, child: *mut ITEMIDLIST, flags: windows::Win32::UI::Shell::SHGDNF) -> String {
    let mut sr = STRRET::default();
    if folder.GetDisplayNameOf(child as *const ITEMIDLIST, flags, &mut sr).is_ok() {
        strret_to_string(&sr, child as *const ITEMIDLIST)
    } else {
        String::new()
    }
}

pub fn list_items() -> Vec<RecycleEntry> {
    let _com = ComGuard::new();
    let mut out = Vec::new();
    unsafe {
        let Some(folder) = bind_recycle_bin() else { return out };
        for_each_child(&folder, |child| {
            let path = display_name(&folder, child, SHGDN_FORPARSING);
            if path.is_empty() {
                return false;
            }
            let is_dir = std::path::Path::new(&path).is_dir();
            let extension = if is_dir {
                String::new()
            } else {
                std::path::Path::new(&path)
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default()
            };
            let raw_name = display_name(&folder, child, SHGDN_NORMAL);
            let mut name = raw_name
                .rsplit(['\\', '/'])
                .next()
                .filter(|n| !n.is_empty())
                .unwrap_or(&raw_name)
                .to_string();
            if !extension.is_empty() && !name.to_ascii_lowercase().ends_with(&format!(".{}", extension)) {
                name = format!("{}.{}", name, extension);
            }

            let mut entry = RecycleEntry {
                name,
                path,
                is_dir,
                size: 0,
                modified: 0,
                created: 0,
                deleted: 0,
                original_location: String::new(),
                extension: extension.clone(),
                file_type: String::new(),
            };

            if let Ok(item) = SHCreateItemWithParent::<_, IShellItem2>(None, &folder, child as *const ITEMIDLIST) {
                let get_str = |key: &PROPERTYKEY| -> String {
                    match item.GetString(key) {
                        Ok(pw) if !pw.is_null() => {
                            let s = pw.to_string().unwrap_or_default();
                            CoTaskMemFree(Some(pw.0 as *const _));
                            s
                        }
                        _ => String::new(),
                    }
                };
                entry.original_location = get_str(&PKEY_DELETED_FROM);
                entry.file_type = get_str(&PKEY_ITEM_TYPE_TEXT);
                if let Ok(ft) = item.GetFileTime(&PKEY_DATE_DELETED) {
                    entry.deleted = filetime_to_unix_ms(ft);
                }
                if let Ok(ft) = item.GetFileTime(&PKEY_DATE_MODIFIED) {
                    entry.modified = filetime_to_unix_ms(ft);
                }
                if let Ok(sz) = item.GetUInt64(&PKEY_SIZE) {
                    entry.size = sz;
                }
            }
            if entry.file_type.is_empty() {
                entry.file_type = get_file_type_name(&extension, is_dir);
            }
            out.push(entry);
            false
        });
    }
    out
}

unsafe fn find_children(folder: &IShellFolder, wanted: &[String]) -> Vec<*mut ITEMIDLIST> {
    let wanted_lc: Vec<String> = wanted.iter().map(|w| w.to_ascii_lowercase()).collect();
    let mut found = Vec::new();
    for_each_child(folder, |child| {
        let p = display_name(folder, child, SHGDN_FORPARSING).to_ascii_lowercase();
        if wanted_lc.contains(&p) {
            found.push(child);
            true
        } else {
            false
        }
    });
    found
}

pub fn bind_items(paths: &[String]) -> Option<(IShellFolder, Vec<*mut ITEMIDLIST>)> {
    unsafe {
        let folder = bind_recycle_bin()?;
        let children = find_children(&folder, paths);
        if children.is_empty() {
            None
        } else {
            Some((folder, children))
        }
    }
}

pub fn invoke_verb(raw_hwnd: isize, paths: &[String], verb: &str) -> Result<(), String> {
    let _com = ComGuard::new();
    unsafe {
        let hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
        let (folder, children) = bind_items(paths).ok_or_else(|| "Items not found in Recycle Bin".to_string())?;
        let child_refs: Vec<*const ITEMIDLIST> = children.iter().map(|c| *c as *const ITEMIDLIST).collect();
        let result = (|| -> Result<(), String> {
            let cm: IContextMenu = folder
                .GetUIObjectOf(hwnd, &child_refs, None)
                .map_err(|e| format!("GetUIObjectOf failed: {}", e))?;
            let hmenu = CreatePopupMenu().map_err(|e| format!("CreatePopupMenu failed: {}", e))?;
            let _ = cm.QueryContextMenu(hmenu, 0, 1, 0x7FFF, CMF_NORMAL);
            let verb_a: Vec<u8> = verb.bytes().chain(std::iter::once(0)).collect();
            let verb_w = to_wide_null(verb);
            let cmi = CMINVOKECOMMANDINFOEX {
                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                fMask: SEE_MASK_UNICODE,
                hwnd,
                lpVerb: PCSTR(verb_a.as_ptr()),
                lpVerbW: PCWSTR(verb_w.as_ptr()),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            let res = cm.InvokeCommand(&cmi as *const _ as *const _);
            let _ = DestroyMenu(hmenu);
            res.map_err(|e| format!("{} failed: {}", verb, e))
        })();
        for c in children {
            CoTaskMemFree(Some(c as *const _));
        }
        result
    }
}

pub fn restore_all(raw_hwnd: isize) -> Result<(), String> {
    let paths: Vec<String> = list_items().into_iter().map(|e| e.path).collect();
    if paths.is_empty() {
        return Ok(());
    }
    invoke_verb(raw_hwnd, &paths, "undelete")
}

pub fn empty(raw_hwnd: isize) -> Result<(), String> {
    let _com = ComGuard::new();
    unsafe {
        let hwnd = HWND(raw_hwnd as *mut std::ffi::c_void);
        match SHEmptyRecycleBinW(hwnd, PCWSTR::null(), 0) {
            Ok(()) => Ok(()),
            Err(e) if e.code().0 as u32 == 0x8000_FFFF || e.code().0 as u32 == 0x8007_04C7 => Ok(()),
            Err(e) => Err(format!("Empty Recycle Bin failed: {}", e)),
        }
    }
}

/// Lists a shell namespace folder by parsing name (`shell:::{…}` or a UNC path like `\\host`),
/// for places plain directory listing can't read: Network, a computer's shares, WSL distros.
pub fn list_shell_folder(parsing: &str) -> Result<Vec<super::fs::FileEntry>, String> {
    let _com = ComGuard::new();
    let mut out = Vec::new();
    unsafe {
        let wide = to_wide_null(parsing);
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None).is_err() || pidl.is_null() {
            return Err(format!("{parsing} is not available"));
        }
        let folder = SHBindToObject::<Option<&IShellFolder>, Option<&IBindCtx>, IShellFolder>(None, pidl as *const ITEMIDLIST, None).ok();
        CoTaskMemFree(Some(pidl as *const _));
        let Some(folder) = folder else { return Err(format!("{parsing} is not available")) };
        for_each_child(&folder, |child| {
            let path = display_name(&folder, child, SHGDN_FORPARSING);
            let name = display_name(&folder, child, SHGDN_NORMAL);
            if !path.is_empty() {
                let rest = path.trim_start_matches('\\');
                let file_type = if path.starts_with("\\\\") && !rest.contains('\\') {
                    "Computer"
                } else if path.starts_with("\\\\") && rest.matches('\\').count() == 1 {
                    "Network share"
                } else {
                    "File folder"
                };
                out.push(super::fs::FileEntry { name, path, is_dir: true, is_symlink: false, size: 0, modified: 0, created: 0, extension: String::new(), file_type: file_type.to_string() });
            }
            true
        });
    }
    out.sort_by_key(|e| e.name.to_lowercase());
    Ok(out)
}

static EMPTY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

/// Whether the Recycle Bin (all drives) is empty, as last checked (assumed empty before the first check).
pub fn is_empty() -> bool {
    EMPTY.load(std::sync::atomic::Ordering::Relaxed) != 0
}

/// Checks again (blocking: call off the UI thread); true when it changed.
pub fn check_empty() -> bool {
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    let empty = unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_ok_and(|_| info.i64NumItems == 0);
    EMPTY.swap(empty as u8, std::sync::atomic::Ordering::Relaxed) != empty as u8
}

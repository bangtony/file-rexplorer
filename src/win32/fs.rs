use parking_lot::RwLock;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FindClose, FindFirstFileExW, FindNextFileW, GetDiskFreeSpaceExW, GetDriveTypeW,
    GetLogicalDrives, GetVolumeInformationW, FindExInfoBasic, FindExSearchNameMatch,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, FIND_FIRST_EX_LARGE_FETCH,
    WIN32_FIND_DATAW,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile,
    FOLDERID_Videos, SHGetFileInfoW, SHGetKnownFolderPath, KF_FLAG_DEFAULT,
    SHFILEINFOW, SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES,
};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

#[derive(Debug, Clone)]
pub struct DriveInfo {
    pub path: String,
    pub display_name: String,
    pub drive_type: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub is_system_drive: bool,
}

#[derive(Debug, Clone)]
pub struct KnownFolders {
    pub home: String,
    pub desktop: String,
    pub downloads: String,
    pub documents: String,
    pub pictures: String,
    pub music: String,
    pub videos: String,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified: i64,
    pub created: i64,
    pub extension: String,
    pub file_type: String,
}

#[derive(Debug, Clone)]
pub struct SubDirEntry {
    pub name: String,
    pub path: String,
}

pub fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub fn filetime_to_unix_ms(ft: FILETIME) -> i64 {
    let ticks = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    if ticks < 116_444_736_000_000_000 {
        return 0;
    }
    ((ticks - 116_444_736_000_000_000) / 10_000) as i64
}

fn wide_buf_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn type_name_cache() -> &'static RwLock<HashMap<String, String>> {
    static CACHE: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();
    CACHE.get_or_init(|| RwLock::new(HashMap::with_capacity(256)))
}

pub fn get_file_type_name(ext: &str, is_dir: bool) -> String {
    if is_dir {
        return "File folder".to_string();
    }
    let key = if ext.is_empty() {
        String::new()
    } else {
        format!(".{}", ext.to_ascii_lowercase())
    };
    if let Some(cached) = type_name_cache().read().get(&key) {
        return cached.clone();
    }

    let lookup = if key.is_empty() { "file" } else { key.as_str() };
    let wide = to_wide_null(lookup);
    let mut shfi = SHFILEINFOW::default();
    let res = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0x80),
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_TYPENAME | SHGFI_USEFILEATTRIBUTES,
        )
    };

    let name = if res != 0 {
        let s = wide_buf_to_string(&shfi.szTypeName);
        if s.is_empty() {
            "File".to_string()
        } else {
            s
        }
    } else if ext.is_empty() {
        "File".to_string()
    } else {
        format!("{} File", ext.to_ascii_uppercase())
    };

    type_name_cache().write().insert(key, name.clone());
    name
}

fn get_known_folder(id: &windows::core::GUID) -> String {
    unsafe {
        match SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, HANDLE::default()) {
            Ok(pwstr) => {
                let s = pwstr.to_string().unwrap_or_default();
                CoTaskMemFree(Some(pwstr.0 as *const _));
                s
            }
            Err(_) => String::new(),
        }
    }
}

pub fn get_known_folders() -> KnownFolders {
    KnownFolders {
        home: get_known_folder(&FOLDERID_Profile),
        desktop: get_known_folder(&FOLDERID_Desktop),
        downloads: get_known_folder(&FOLDERID_Downloads),
        documents: get_known_folder(&FOLDERID_Documents),
        pictures: get_known_folder(&FOLDERID_Pictures),
        music: get_known_folder(&FOLDERID_Music),
        videos: get_known_folder(&FOLDERID_Videos),
    }
}

pub fn get_drives() -> Vec<DriveInfo> {
    let sys_drive = std::env::var("SystemDrive")
        .unwrap_or_else(|_| "C:".to_string())
        .to_ascii_uppercase();
    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();

    for i in 0..26u8 {
        if (mask & (1 << i)) == 0 {
            continue;
        }
        let letter_char = (b'A' + i) as char;
        let letter = format!("{}:", letter_char);
        let root = format!("{}\\", letter);
        let root_w = to_wide_null(&root);

        let dtype = unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) };
        let drive_type = match dtype {
            DRIVE_REMOVABLE => "Removable Disk",
            DRIVE_FIXED => "Local Disk",
            DRIVE_REMOTE => "Network Drive",
            DRIVE_CDROM => "CD-ROM Drive",
            DRIVE_RAMDISK => "RAM Disk",
            _ => "Drive",
        }
        .to_string();

        let mut vol_name = [0u16; 261];
        let mut fs_name = [0u16; 64];
        let mut serial = 0u32;
        let mut max_comp = 0u32;
        let mut flags = 0u32;

        let vol_ok = unsafe {
            GetVolumeInformationW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut vol_name),
                Some(&mut serial),
                Some(&mut max_comp),
                Some(&mut flags),
                Some(&mut fs_name),
            )
            .is_ok()
        };

        let label = if vol_ok {
            wide_buf_to_string(&vol_name)
        } else {
            String::new()
        };
        let file_system = if vol_ok {
            wide_buf_to_string(&fs_name)
        } else {
            String::new()
        };

        let mut free_avail = 0u64;
        let mut total_bytes = 0u64;
        let mut total_free = 0u64;
        let _ = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total_bytes),
                Some(&mut total_free),
            )
        };

        let effective_label = if label.is_empty() {
            drive_type.clone()
        } else {
            label.clone()
        };
        let display_name = format!("{} ({})", effective_label, letter);

        drives.push(DriveInfo {
            is_system_drive: letter.eq_ignore_ascii_case(&sys_drive),
            path: root,
            display_name,
            drive_type,
            file_system,
            total_bytes,
            free_bytes: free_avail,
        });
    }

    drives
}

fn read_explorer_dword(value_name: &str) -> Option<u32> {
    let subkey = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
    let name = to_wide_null(value_name);
    let mut val = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    (status == windows::Win32::Foundation::ERROR_SUCCESS).then_some(val)
}

pub fn windows_show_hidden() -> bool {
    read_explorer_dword("Hidden") == Some(1)
}

fn windows_show_super_hidden() -> bool {
    read_explorer_dword("ShowSuperHidden") == Some(1)
}

#[inline]
fn is_entry_visible(attrs: u32, show_hidden: bool, show_super_hidden: bool) -> bool {
    let is_hidden = (attrs & FILE_ATTRIBUTE_HIDDEN.0) != 0;
    if !is_hidden {
        // System-only folders (e.g. AppData\Local, Fonts, custom-icon folders) are always visible in Windows Explorer.
        return true;
    }
    let is_system = (attrs & FILE_ATTRIBUTE_SYSTEM.0) != 0;
    if is_system {
        show_hidden && show_super_hidden
    } else {
        show_hidden
    }
}

pub fn list_directory_fast(dir_path: &str, show_hidden: bool) -> Result<Vec<FileEntry>, String> {
    let trimmed = dir_path.trim_end_matches(['\\', '/']);
    let search_pattern = if trimmed.ends_with(':') {
        format!("{}\\*", trimmed)
    } else {
        format!("{}\\*", trimmed)
    };
    let pattern_w = to_wide_null(&search_pattern);

    let mut data = WIN32_FIND_DATAW::default();
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern_w.as_ptr()),
            FindExInfoBasic,
            &mut data as *mut _ as *mut _,
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    }
    .map_err(|e| format!("Cannot open '{}': {}", dir_path, e))?;

    let mut entries = Vec::with_capacity(128);
    let base_prefix = if trimmed.ends_with(':') {
        format!("{}\\", trimmed)
    } else {
        format!("{}\\", trimmed)
    };

    let show_super_hidden = show_hidden && windows_show_super_hidden();

    loop {
        let name = wide_buf_to_string(&data.cFileName);
        if name != "." && name != ".." {
            let attrs = data.dwFileAttributes;

            if is_entry_visible(attrs, show_hidden, show_super_hidden) {
                let is_dir = (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                let is_symlink = (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
                let size = if is_dir {
                    0
                } else {
                    ((data.nFileSizeHigh as u64) << 32) | (data.nFileSizeLow as u64)
                };
                let modified = filetime_to_unix_ms(data.ftLastWriteTime);
                let created = filetime_to_unix_ms(data.ftCreationTime);

                let extension = if is_dir {
                    String::new()
                } else {
                    Path::new(&name)
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.to_ascii_lowercase())
                        .unwrap_or_default()
                };

                let file_type = get_file_type_name(&extension, is_dir);
                let mut full_path = String::with_capacity(base_prefix.len() + name.len());
                full_path.push_str(&base_prefix);
                full_path.push_str(&name);

                entries.push(FileEntry {
                    name,
                    path: full_path,
                    is_dir,
                    is_symlink,
                    size,
                    modified,
                    created,
                    extension,
                    file_type,
                });
            }
        }

        if unsafe { FindNextFileW(handle, &mut data) }.is_err() {
            break;
        }
    }

    let _ = unsafe { FindClose(handle) };
    Ok(entries)
}

pub fn list_subdirectories(dir_path: &str, show_hidden: bool) -> Result<Vec<SubDirEntry>, String> {
    let trimmed = dir_path.trim_end_matches(['\\', '/']);
    let search_pattern = format!("{}\\*", trimmed);
    let pattern_w = to_wide_null(&search_pattern);

    let mut data = WIN32_FIND_DATAW::default();
    let handle = unsafe {
        FindFirstFileExW(
            PCWSTR(pattern_w.as_ptr()),
            FindExInfoBasic,
            &mut data as *mut _ as *mut _,
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    }
    .map_err(|e| format!("Cannot open '{}': {}", dir_path, e))?;

    let mut dirs = Vec::with_capacity(32);
    let base_prefix = format!("{}\\", trimmed);

    let show_super_hidden = show_hidden && windows_show_super_hidden();

    loop {
        let attrs = data.dwFileAttributes;
        if (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0 && is_entry_visible(attrs, show_hidden, show_super_hidden) {
            let name = wide_buf_to_string(&data.cFileName);
            if name != "." && name != ".." {
                let mut full_path = String::with_capacity(base_prefix.len() + name.len());
                full_path.push_str(&base_prefix);
                full_path.push_str(&name);
                dirs.push(SubDirEntry { name, path: full_path });
            }
        }
        if unsafe { FindNextFileW(handle, &mut data) }.is_err() {
            break;
        }
    }

    let _ = unsafe { FindClose(handle) };
    dirs.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    Ok(dirs)
}

pub fn list_gallery_items() -> Vec<FileEntry> {
    let kf = get_known_folders();
    if kf.pictures.is_empty() {
        return Vec::new();
    }
    let image_exts = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "ico", "svg", "avif"];
    let mut results = Vec::new();
    let mut stack = vec![kf.pictures];

    while let Some(dir) = stack.pop() {
        if results.len() >= 300 {
            break;
        }
        if let Ok(entries) = list_directory_fast(&dir, false) {
            for entry in entries {
                if entry.is_dir {
                    stack.push(entry.path);
                } else if image_exts.contains(&entry.extension.as_str()) {
                    results.push(entry);
                    if results.len() >= 300 {
                        break;
                    }
                }
            }
        }
    }

    results.sort_by(|a, b| b.modified.cmp(&a.modified));
    results
}

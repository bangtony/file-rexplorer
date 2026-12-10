use parking_lot::Mutex;
use std::sync::OnceLock;
use windows::core::{Interface, GUID, PCWSTR, PROPVARIANT};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection, ITEMIDLIST};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
    SHGetFileInfoW, SHParseDisplayName, ShellLink, SHFILEINFOW, SHGFI_ICONLOCATION, SHGFI_PIDL,
};

use super::context_menu::QuickAccessItem;
use super::fs::{get_known_folders, to_wide_null, KnownFolders};

const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9),
    pid: 2,
};

const IMAGERES_DLL: &str = r"C:\Windows\System32\imageres.dll";

fn last_jumplist_sig() -> &'static Mutex<String> {
    static SIG: OnceLock<Mutex<String>> = OnceLock::new();
    SIG.get_or_init(|| Mutex::new(String::new()))
}

fn utf16_z_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn resolve_icon_location(path: &str, kf: &KnownFolders) -> (String, i32) {
    let lc = path.trim_end_matches(['\\', '/']).to_ascii_lowercase();
    let eq = |k: &str| !k.is_empty() && k.trim_end_matches(['\\', '/']).to_ascii_lowercase() == lc;

    if eq(&kf.desktop) {
        return (IMAGERES_DLL.to_string(), -183);
    }
    if eq(&kf.downloads) {
        return (IMAGERES_DLL.to_string(), -184);
    }
    if eq(&kf.documents) {
        return (IMAGERES_DLL.to_string(), -112);
    }
    if eq(&kf.pictures) {
        return (IMAGERES_DLL.to_string(), -113);
    }
    if eq(&kf.music) {
        return (IMAGERES_DLL.to_string(), -108);
    }
    if eq(&kf.videos) {
        return (IMAGERES_DLL.to_string(), -189);
    }
    if path.eq_ignore_ascii_case("This PC") {
        return (IMAGERES_DLL.to_string(), -109);
    }

    unsafe {
        let mut sfi = SHFILEINFOW::default();
        if path.eq_ignore_ascii_case("Recycle Bin") {
            let wide = to_wide_null("shell:::{645FF040-5081-101B-9F08-00AA002F954E}");
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            if SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None).is_ok()
                && !pidl.is_null()
            {
                let res = SHGetFileInfoW(
                    PCWSTR(pidl as *const u16),
                    FILE_FLAGS_AND_ATTRIBUTES(0),
                    Some(&mut sfi),
                    std::mem::size_of::<SHFILEINFOW>() as u32,
                    SHGFI_ICONLOCATION | SHGFI_PIDL,
                );
                CoTaskMemFree(Some(pidl as *const _));
                if res != 0 {
                    let loc = utf16_z_to_string(&sfi.szDisplayName);
                    if !loc.is_empty() {
                        return (loc, sfi.iIcon);
                    }
                }
            }
            return (IMAGERES_DLL.to_string(), -54);
        }

        let wide = to_wide_null(path);
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICONLOCATION,
        );
        if res != 0 {
            let loc = utf16_z_to_string(&sfi.szDisplayName);
            if !loc.is_empty() {
                return (loc, sfi.iIcon);
            }
        }
    }

    (IMAGERES_DLL.to_string(), -3)
}

fn fallback_quick_access(kf: &KnownFolders) -> Vec<QuickAccessItem> {
    let mut out = Vec::new();
    let pairs = [
        ("Desktop", kf.desktop.as_str()),
        ("Downloads", kf.downloads.as_str()),
        ("Documents", kf.documents.as_str()),
        ("Pictures", kf.pictures.as_str()),
        ("Music", kf.music.as_str()),
        ("Videos", kf.videos.as_str()),
        ("Recycle Bin", "Recycle Bin"),
    ];
    for (label, path) in pairs {
        if !path.is_empty() {
            out.push(QuickAccessItem {
                label: label.to_string(),
                path: path.to_string(),
            });
        }
    }
    out
}

pub fn sync_taskbar_jumplist_async(items: Vec<QuickAccessItem>) {
    std::thread::spawn(move || {
        update_taskbar_jumplist(&items);
    });
}

pub fn update_taskbar_jumplist(raw_items: &[QuickAccessItem]) {
    let kf = get_known_folders();
    let items: Vec<QuickAccessItem> = if raw_items.is_empty() {
        fallback_quick_access(&kf)
    } else {
        raw_items.to_vec()
    };

    let sig: String = items
        .iter()
        .map(|i| format!("{}={}|", i.label, i.path))
        .collect();
    {
        let mut guard = last_jumplist_sig().lock();
        if *guard == sig {
            return;
        }
        *guard = sig;
    }

    let exe_path = match std::env::current_exe() {
        Ok(p) => p.to_string_lossy().to_string(),
        Err(_) => return,
    };

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        if let Ok(cdl) =
            CoCreateInstance::<_, ICustomDestinationList>(&DestinationList, None, CLSCTX_INPROC_SERVER)
        {
            let mut min_slots = 0u32;
            if cdl.BeginList::<IObjectArray>(&mut min_slots).is_ok() {
                if let Ok(collection) = CoCreateInstance::<_, IObjectCollection>(
                    &EnumerableObjectCollection,
                    None,
                    CLSCTX_INPROC_SERVER,
                ) {
                    let exe_w = to_wide_null(&exe_path);
                    for item in items.iter().take(12) {
                        let Ok(link) = CoCreateInstance::<_, IShellLinkW>(
                            &ShellLink,
                            None,
                            CLSCTX_INPROC_SERVER,
                        ) else {
                            continue;
                        };

                        let _ = link.SetPath(PCWSTR(exe_w.as_ptr()));
                        let safe_arg = item.path.replace('"', "");
                        let args_w = to_wide_null(&format!("--open \"{}\"", safe_arg));
                        let _ = link.SetArguments(PCWSTR(args_w.as_ptr()));

                        let desc_w = to_wide_null(&item.label);
                        let _ = link.SetDescription(PCWSTR(desc_w.as_ptr()));

                        let (icon_dll, icon_idx) = resolve_icon_location(&item.path, &kf);
                        let icon_w = to_wide_null(&icon_dll);
                        let _ = link.SetIconLocation(PCWSTR(icon_w.as_ptr()), icon_idx);

                        if let Ok(prop_store) = link.cast::<IPropertyStore>() {
                            let pv = PROPVARIANT::from(item.label.as_str());
                            let _ = prop_store.SetValue(&PKEY_TITLE, &pv);
                            let _ = prop_store.Commit();
                        }

                        let _ = collection.AddObject(&link);
                    }

                    if let Ok(obj_array) = collection.cast::<IObjectArray>() {
                        let cat_w = to_wide_null("Pinned");
                        let added = cdl.AppendCategory(PCWSTR(cat_w.as_ptr()), &obj_array).is_ok()
                            || cdl.AddUserTasks(&obj_array).is_ok();
                        if added {
                            let _ = cdl.CommitList();
                        } else {
                            let _ = cdl.AbortList();
                        }
                    } else {
                        let _ = cdl.AbortList();
                    }
                } else {
                    let _ = cdl.AbortList();
                }
            }
        }

        if hr.is_ok() {
            CoUninitialize();
        }
    }
}

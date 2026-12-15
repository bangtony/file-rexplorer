use std::ffi::c_void;
use std::path::Path;
use std::process::Command;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GHND};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::Shell::{
    DragQueryFileW, IQueryInfo, IShellFolder, IShellItem2, SHBindToParent,
    SHCreateItemFromParsingName, SHFileOperationW, SHObjectProperties,
    SHParseDisplayName, ShellExecuteExW, DROPFILES, FOF_ALLOWUNDO,
    FOF_NOCONFIRMATION, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, HDROP,
    QITIPF_DEFAULT, SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW,
    SHFILEOPSTRUCTW, SHOP_FILEPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::fs::to_wide_null;

const CF_HDROP_ID: u32 = 15;
const DROPEFFECT_COPY: u32 = 1;
const DROPEFFECT_MOVE: u32 = 2;

pub fn get_shell_info_tip(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let parse_target = if path == "Recycle Bin" {
        "shell:::{645FF040-5081-101B-9F08-00AA002F954E}"
    } else {
        path
    };
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let res = (|| -> Option<String> {
            let wide = to_wide_null(parse_target);
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None).ok()?;
            if pidl.is_null() {
                return None;
            }
            let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
            let bound = SHBindToParent::<IShellFolder>(pidl, Some(&mut child));
            let tip_opt = if let Ok(parent) = bound {
                let child_arr = [child as *const ITEMIDLIST];
                if let Ok(qi) = parent.GetUIObjectOf::<_, IQueryInfo>(HWND::default(), &child_arr, None) {
                    if let Ok(pwstr) = qi.GetInfoTip(QITIPF_DEFAULT) {
                        if !pwstr.is_null() {
                            let s = pwstr.to_string().ok();
                            CoTaskMemFree(Some(pwstr.0 as *const _));
                            s
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            CoTaskMemFree(Some(pidl as *const _));
            tip_opt.and_then(|raw| {
                let normalized = raw.replace("\r\n", "\n").trim().to_string();
                if normalized.is_empty() { None } else { Some(normalized) }
            })
        })();
        if hr.is_ok() {
            CoUninitialize();
        }
        res
    }
}

pub fn get_file_shell_details(path: &str) -> Vec<(String, String)> {
    const PKEY_IMAGE_WIDTH: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x6444048f_4c8b_11d1_8b70_080036b11a03),
        pid: 3,
    };
    const PKEY_IMAGE_HEIGHT: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x6444048f_4c8b_11d1_8b70_080036b11a03),
        pid: 4,
    };
    const PKEY_MEDIA_DURATION: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440490_4c8b_11d1_8b70_080036b11a03),
        pid: 3,
    };
    const PKEY_AUDIO_BITRATE: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440490_4c8b_11d1_8b70_080036b11a03),
        pid: 4,
    };
    const PKEY_VIDEO_WIDTH: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03),
        pid: 3,
    };
    const PKEY_VIDEO_HEIGHT: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03),
        pid: 4,
    };
    const PKEY_VIDEO_FPS: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03),
        pid: 6,
    };
    const PKEY_VIDEO_DATARATE: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03),
        pid: 8,
    };
    const PKEY_VIDEO_TOTALBITRATE: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x64440491_4c8b_11d1_8b70_080036b11a03),
        pid: 43,
    };
    const PKEY_FILE_DESC: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x0cef7d53_fa64_11d1_a203_0000f81fedee),
        pid: 3,
    };
    const PKEY_FILE_VER: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x0cef7d53_fa64_11d1_a203_0000f81fedee),
        pid: 4,
    };
    const PKEY_COMPANY: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xd5cdd502_2e9c_101b_9397_08002b2cf9ae),
        pid: 15,
    };

    let mut out: Vec<(String, String)> = Vec::new();
    if path.is_empty() {
        return out;
    }

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wide = to_wide_null(path);
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem2>(PCWSTR(wide.as_ptr()), None) {
            let get_str = |key: &PROPERTYKEY| -> Option<String> {
                let pw = item.GetString(key).ok()?;
                if pw.is_null() {
                    return None;
                }
                let s = pw.to_string().ok();
                CoTaskMemFree(Some(pw.0 as *const _));
                s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
            };

            if let (Ok(w), Ok(h)) = (item.GetUInt32(&PKEY_IMAGE_WIDTH), item.GetUInt32(&PKEY_IMAGE_HEIGHT)) {
                if w > 0 && h > 0 {
                    out.push(("Dimensions".to_string(), format!("{} x {}", w, h)));
                }
            }

            if let Ok(dur_100ns) = item.GetUInt64(&PKEY_MEDIA_DURATION) {
                if dur_100ns > 0 {
                    let secs = (dur_100ns + 5_000_000) / 10_000_000;
                    let h = secs / 3600;
                    let m = (secs % 3600) / 60;
                    let s = secs % 60;
                    out.push(("Length".to_string(), format!("{:02}:{:02}:{:02}", h, m, s)));
                }
            }

            let mut is_video = false;
            if let Ok(vw) = item.GetUInt32(&PKEY_VIDEO_WIDTH) {
                if vw > 0 {
                    is_video = true;
                    out.push(("Frame width".to_string(), vw.to_string()));
                }
            }
            if let Ok(vh) = item.GetUInt32(&PKEY_VIDEO_HEIGHT) {
                if vh > 0 {
                    is_video = true;
                    out.push(("Frame height".to_string(), vh.to_string()));
                }
            }
            if let Ok(fps_milli) = item.GetUInt32(&PKEY_VIDEO_FPS) {
                if fps_milli > 0 {
                    let fps = fps_milli as f64 / 1000.0;
                    out.push(("Frame rate".to_string(), format!("{:.2} frames/second", fps)));
                }
            }
            if let Ok(dr) = item.GetUInt32(&PKEY_VIDEO_DATARATE) {
                if dr > 0 {
                    out.push(("Data rate".to_string(), format!("{}kbps", (dr + 500) / 1000)));
                }
            }
            if let Ok(tb) = item.GetUInt32(&PKEY_VIDEO_TOTALBITRATE) {
                if tb > 0 {
                    out.push(("Total bitrate".to_string(), format!("{}kbps", (tb + 500) / 1000)));
                }
            }

            if !is_video {
                if let Ok(ab) = item.GetUInt32(&PKEY_AUDIO_BITRATE) {
                    if ab > 0 {
                        out.push(("Bit rate".to_string(), format!("{}kbps", (ab + 500) / 1000)));
                    }
                }
            }

            if let Some(desc) = get_str(&PKEY_FILE_DESC) {
                out.push(("File description".to_string(), desc));
            }
            if let Some(ver) = get_str(&PKEY_FILE_VER) {
                out.push(("File version".to_string(), ver));
            }
            if let Some(comp) = get_str(&PKEY_COMPANY) {
                out.push(("Company".to_string(), comp));
            }
        }
        if hr.is_ok() {
            CoUninitialize();
        }
    }
    out
}

/// Opens a file / folder with its default program, on a thread of its own.
///
/// Never on the UI thread: handlers such as Store apps (Photos for .webp, …) are activated
/// through COM and pump window messages while `ShellExecute` runs, which re-enters GPUI in the
/// middle of the click that started it and ends the process. The thread has its own STA and
/// waits for the launch to finish (`SEE_MASK_NOASYNC`); failures show Windows' own UI (e.g.
/// "How do you want to open this file?").
pub fn open_path(path: &str) -> Result<(), String> {
    if !path.starts_with("shell:") && !path.starts_with("::") && !Path::new(path).exists() {
        return Err(format!("'{path}' was not found"));
    }
    let name = file_name_of(path);
    let path = path.to_string();
    std::thread::Builder::new()
        .name("shell-open".into())
        .spawn(move || unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let verb = to_wide_null("open");
            let target = to_wide_null(&path);
            let dir = Path::new(&path).parent().map(|d| to_wide_null(&d.to_string_lossy()));
            let mut sei = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: windows::Win32::UI::Shell::SEE_MASK_NOASYNC,
                lpVerb: PCWSTR(verb.as_ptr()),
                lpFile: PCWSTR(target.as_ptr()),
                lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            let _ = ShellExecuteExW(&mut sei);
            if com {
                windows::Win32::System::Com::CoUninitialize();
            }
        })
        .map(|_| ())
        .map_err(|e| format!("Failed to open '{name}': {e}"))
}

fn file_name_of(path: &str) -> String {
    Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string())
}

pub fn open_properties(raw_hwnd: isize, path: &str) -> Result<(), String> {
    let hwnd = HWND(raw_hwnd as *mut c_void);
    let target = to_wide_null(path);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if SHObjectProperties(hwnd, SHOP_FILEPATH, PCWSTR(target.as_ptr()), PCWSTR::null()).as_bool() {
            return Ok(());
        }
        let verb = to_wide_null("properties");
        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_INVOKEIDLIST,
            hwnd,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(target.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        ShellExecuteExW(&mut sei).map_err(|e| format!("Properties failed: {}", e))
    }
}

pub fn open_in_terminal(dir: &str) -> Result<(), String> {
    if Command::new("wt.exe").args(["-d", dir]).spawn().is_ok() {
        return Ok(());
    }
    Command::new("powershell.exe")
        .args(["-NoExit", "-Command", &format!("Set-Location -LiteralPath '{}'", dir.replace('\'', "''"))])
        .spawn()
        .map_err(|e| format!("Failed to open terminal: {}", e))?;
    Ok(())
}

fn build_double_null_wide(paths: &[String]) -> Vec<u16> {
    let mut buf = Vec::new();
    for p in paths {
        buf.extend(p.encode_utf16());
        buf.push(0);
    }
    buf.push(0);
    buf
}

pub fn delete_paths(paths: &[String], permanent: bool) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let from_buf = build_double_null_wide(paths);
    let mut flags = (FOF_NOCONFIRMATION | FOF_SILENT).0 as u16;
    if !permanent {
        // Items too big for the Recycle Bin (or on drives without one): ask before deleting
        // them for good, like Explorer, instead of doing it silently.
        flags |= (FOF_ALLOWUNDO.0 | FOF_WANTNUKEWARNING.0) as u16;
    }

    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from_buf.as_ptr()),
        fFlags: flags,
        ..Default::default()
    };

    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 {
        Err(format!("Delete failed with Win32 code {}", code))
    } else {
        Ok(())
    }
}

pub fn clipboard_set_files(paths: &[String], is_cut: bool) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    let wide_paths = build_double_null_wide(paths);
    let header_size = std::mem::size_of::<DROPFILES>();
    let total_bytes = header_size + wide_paths.len() * 2;

    unsafe {
        OpenClipboard(HWND::default()).map_err(|e| format!("OpenClipboard failed: {}", e))?;
        let _ = EmptyClipboard();

        let hmem = GlobalAlloc(GHND, total_bytes).map_err(|e| {
            let _ = CloseClipboard();
            format!("GlobalAlloc failed: {}", e)
        })?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return Err("GlobalLock failed".to_string());
        }

        let df = ptr as *mut DROPFILES;
        (*df).pFiles = header_size as u32;
        (*df).fWide = true.into();
        std::ptr::copy_nonoverlapping(
            wide_paths.as_ptr() as *const u8,
            ptr.add(header_size),
            wide_paths.len() * 2,
        );
        let _ = GlobalUnlock(hmem);

        let _ = SetClipboardData(CF_HDROP_ID, HANDLE(hmem.0));

        let fmt_name = to_wide_null("Preferred DropEffect");
        let fmt_id = RegisterClipboardFormatW(PCWSTR(fmt_name.as_ptr()));
        if fmt_id != 0 {
            if let Ok(heffect) = GlobalAlloc(GHND, 4) {
                let eptr = GlobalLock(heffect) as *mut u32;
                if !eptr.is_null() {
                    *eptr = if is_cut { DROPEFFECT_MOVE } else { DROPEFFECT_COPY };
                    let _ = GlobalUnlock(heffect);
                    let _ = SetClipboardData(fmt_id, HANDLE(heffect.0));
                }
            }
        }

        let _ = CloseClipboard();
    }
    Ok(())
}

pub fn clipboard_get_files() -> Result<(Vec<String>, bool), String> {
    unsafe {
        OpenClipboard(HWND::default()).map_err(|e| format!("OpenClipboard failed: {}", e))?;
        let mut paths = Vec::new();
        let mut is_cut = false;

        if let Ok(handle) = GetClipboardData(CF_HDROP_ID) {
            if !handle.is_invalid() {
                let hdrop = HDROP(handle.0);
                let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
                for i in 0..count {
                    let len = DragQueryFileW(hdrop, i, None) as usize;
                    if len > 0 {
                        let mut buf = vec![0u16; len + 1];
                        DragQueryFileW(hdrop, i, Some(&mut buf));
                        if let Some(pos) = buf.iter().position(|&c| c == 0) {
                            paths.push(String::from_utf16_lossy(&buf[..pos]));
                        }
                    }
                }
            }
        }

        let fmt_name = to_wide_null("Preferred DropEffect");
        let fmt_id = RegisterClipboardFormatW(PCWSTR(fmt_name.as_ptr()));
        if fmt_id != 0 {
            if let Ok(handle) = GetClipboardData(fmt_id) {
                if !handle.is_invalid() {
                    let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
                    let ptr = GlobalLock(hmem) as *const u32;
                    if !ptr.is_null() {
                        let effect = *ptr;
                        is_cut = (effect & DROPEFFECT_MOVE) != 0;
                        let _ = GlobalUnlock(hmem);
                    }
                }
            }
        }

        let _ = CloseClipboard();
        Ok((paths, is_cut))
    }
}

pub fn create_folder(parent_dir: &str, name: &str) -> Result<String, String> {
    let mut candidate = Path::new(parent_dir).join(name);
    let mut idx = 2u32;
    while candidate.exists() {
        candidate = Path::new(parent_dir).join(format!("{} ({})", name, idx));
        idx += 1;
    }
    std::fs::create_dir(&candidate).map_err(|e| format!("Failed to create folder: {}", e))?;
    Ok(candidate.to_string_lossy().to_string())
}

pub fn create_file(parent_dir: &str, name: &str) -> Result<String, String> {
    let base_path = Path::new(parent_dir).join(name);
    let stem = base_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("New File");
    let ext = base_path.extension().and_then(|e| e.to_str());

    let mut candidate = base_path.clone();
    let mut idx = 2u32;
    while candidate.exists() {
        let next_name = match ext {
            Some(e) => format!("{} ({}).{}", stem, idx, e),
            None => format!("{} ({})", stem, idx),
        };
        candidate = Path::new(parent_dir).join(next_name);
        idx += 1;
    }

    std::fs::File::create(&candidate).map_err(|e| format!("Failed to create file: {}", e))?;
    Ok(candidate.to_string_lossy().to_string())
}

pub fn rename_path(old_path: &str, new_name: &str) -> Result<String, String> {
    let old = Path::new(old_path);
    let parent = old
        .parent()
        .ok_or_else(|| "Cannot rename root path".to_string())?;
    let new_path = parent.join(new_name);
    if new_path == old {
        return Ok(old_path.to_string());
    }
    std::fs::rename(old, &new_path).map_err(|e| format!("Rename failed: {}", e))?;
    Ok(new_path.to_string_lossy().to_string())
}

pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let wide = to_wide_null(text);
    let bytes = wide.len() * 2;
    unsafe {
        OpenClipboard(HWND::default()).map_err(|e| format!("OpenClipboard failed: {}", e))?;
        let _ = EmptyClipboard();
        let hmem = GlobalAlloc(GHND, bytes).map_err(|e| {
            let _ = CloseClipboard();
            format!("GlobalAlloc failed: {}", e)
        })?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr, bytes);
            let _ = GlobalUnlock(hmem);
            let _ = SetClipboardData(13, HANDLE(hmem.0));
        }
        let _ = CloseClipboard();
    }
    Ok(())
}

//! Test harness: loads rexplorer_dialogs.dll directly (no registration), creates a dialog
//! through its class factory and shows it. Usage: dialog_test <dll> <open|save|folder|multi> <folder>
use std::ffi::c_void;

use windows::core::{Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, IClassFactory, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{IFileDialog, IFileOpenDialog, SHCreateItemFromParsingName, FOS_ALLOWMULTISELECT, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
use windows::Win32::Foundation::HWND;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (dll, mode, folder) = (&args[1], args[2].as_str(), &args[3]);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let module = LoadLibraryW(PCWSTR(w(dll).as_ptr())).expect("load dll");
        let proc = GetProcAddress(module, windows::core::s!("DllGetClassObject")).expect("export");
        type Get = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
        let get: Get = std::mem::transmute(proc);
        let clsid = if mode == "save" { GUID::from_u128(0xc0b4e2f3_ba21_4773_8dba_335ec946eb8b) } else { GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7) };
        let mut raw = std::ptr::null_mut();
        get(&clsid, &IClassFactory::IID, &mut raw).ok().expect("factory");
        let factory = IClassFactory::from_raw(raw);
        let dialog: IFileDialog = factory.CreateInstance(None).expect("instance");
        let (n1, s1, n2, s2) = (w("Text files"), w("*.txt"), w("All files"), w("*.*"));
        let specs = [COMDLG_FILTERSPEC { pszName: PCWSTR(n1.as_ptr()), pszSpec: PCWSTR(s1.as_ptr()) }, COMDLG_FILTERSPEC { pszName: PCWSTR(n2.as_ptr()), pszSpec: PCWSTR(s2.as_ptr()) }];
        if mode != "folder" {
            dialog.SetFileTypes(&specs).expect("types");
        }
        let opts = dialog.GetOptions().expect("options");
        let extra = match mode {
            "folder" => FOS_PICKFOLDERS.0,
            "multi" => FOS_ALLOWMULTISELECT.0,
            _ => 0,
        };
        dialog.SetOptions(windows::Win32::UI::Shell::FILEOPENDIALOGOPTIONS(opts.0 | extra)).expect("set options");
        let item = SHCreateItemFromParsingName::<_, _, windows::Win32::UI::Shell::IShellItem>(PCWSTR(w(folder).as_ptr()), None).expect("folder item");
        dialog.SetFolder(&item).expect("folder");
        dialog.SetDefaultExtension(PCWSTR(w("txt").as_ptr())).expect("ext");
        let r = dialog.Show(HWND::default());
        println!("show: {:?}", r.as_ref().map_err(|e| e.code()));
        if r.is_ok() {
            if mode == "multi" {
                let open: IFileOpenDialog = dialog.cast().expect("open");
                let items = open.GetResults().expect("results");
                for i in 0..items.GetCount().unwrap_or(0) {
                    let it = items.GetItemAt(i).unwrap();
                    let p = it.GetDisplayName(SIGDN_FILESYSPATH).unwrap();
                    println!("result: {}", p.to_string().unwrap());
                    CoTaskMemFree(Some(p.0 as *const c_void));
                }
            } else {
                let res = dialog.GetResult().expect("result");
                let p = res.GetDisplayName(SIGDN_FILESYSPATH).unwrap();
                println!("result: {}", p.to_string().unwrap());
                CoTaskMemFree(Some(p.0 as *const c_void));
            }
            println!("type index: {:?}", dialog.GetFileTypeIndex());
            let name = dialog.GetFileName().unwrap();
            println!("file name: {}", name.to_string().unwrap());
        }
    }
}

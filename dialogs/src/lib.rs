//! rexplorer_dialogs.dll — File Rexplorer as other apps' Open / Save / Select Folder dialog.
//!
//! Registered (by File Rexplorer's Options, per user) as the in-process server of the system
//! FileOpenDialog / FileSaveDialog classes. Every dialog object wraps the real one from
//! comdlg32.dll, created directly through its class factory (no registry lookup, so no
//! recursion), and forwards everything to it. Only `Show` differs: it starts
//! `file-rexplorer.exe --pick <request>` next to this DLL, keeps the owner window disabled like a
//! modal dialog while pumping messages, and then answers `GetResult(s)`, `GetFileName`,
//! `GetFolder` and `GetFileTypeIndex` from the choice. The real dialog is shown instead when the
//! app adds custom controls (they only exist in the real dialog), when
//! `FILE_REXPLORER_NATIVE_DIALOGS` is set, or when File Rexplorer cannot be started.

#![allow(non_snake_case)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::Path;

use windows::core::{implement, w, Interface, Result, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, CloseHandle, E_UNEXPECTED, HINSTANCE, HMODULE, HWND, S_FALSE, WAIT_OBJECT_0};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled};
use windows::Win32::System::Com::{CoTaskMemAlloc, CoTaskMemFree, IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl};
use windows::Win32::System::Threading::{CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION, STARTUPINFOW};
use windows::Win32::UI::Shell::Common::{COMDLG_FILTERSPEC, ITEMIDLIST};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyDescriptionList, IPropertyStore};
use windows::Win32::UI::Shell::{
    IFileDialog, IFileDialog2, IFileDialog2_Impl, IFileDialogCustomize, IFileDialogCustomize_Impl, IFileDialogEvents, IFileDialog_Impl,
    IFileOpenDialog, IFileOpenDialog_Impl, IFileOperationProgressSink, IFileSaveDialog, IFileSaveDialog_Impl, IModalWindow_Impl, IShellItem,
    IShellItemArray, IShellItemFilter, ILFree, SHCreateItemFromIDList, SHCreateItemFromParsingName, SHSimpleIDListFromPath, SHCreateShellItemArrayFromIDLists, SHParseDisplayName, CDCONTROLSTATEF, FDAP,
    FILEOPENDIALOGOPTIONS, FOS_ALLOWMULTISELECT, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DispatchMessageW, IsWindow, MsgWaitForMultipleObjects, PeekMessageW, SetForegroundWindow,
    TranslateMessage, MSG, PM_REMOVE, QS_ALLINPUT,
};

const CLSID_OPEN: GUID = GUID::from_u128(0xdc1c5a9c_e88a_4dde_a5a1_60f82a20aef7);
const CLSID_SAVE: GUID = GUID::from_u128(0xc0b4e2f3_ba21_4773_8dba_335ec946eb8b);
/// HRESULT_FROM_WIN32(ERROR_CANCELLED): what `Show` returns when the user cancels.
const CANCELLED: HRESULT = HRESULT(0x800704C7u32 as i32);

static mut MODULE: HMODULE = HMODULE(std::ptr::null_mut());

#[no_mangle]
extern "system" fn DllMain(dll: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
    if reason == 1 {
        unsafe { MODULE = HMODULE(dll.0) };
    }
    BOOL(1)
}

#[no_mangle]
extern "system" fn DllGetClassObject(clsid: *const GUID, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    unsafe {
        if out.is_null() || clsid.is_null() {
            return E_UNEXPECTED;
        }
        *out = std::ptr::null_mut();
        let save = match *clsid {
            CLSID_OPEN => false,
            CLSID_SAVE => true,
            _ => return CLASS_E_CLASSNOTAVAILABLE,
        };
        let factory: IClassFactory = Factory { save }.into();
        factory.query(iid, out)
    }
}

/// Never unloaded once a host has used it (dialog objects may outlive their factory).
#[no_mangle]
extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[implement(IClassFactory)]
struct Factory {
    save: bool,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Option<&windows::core::IUnknown>, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let core = Core::new(self.save)?;
        let unknown: windows::core::IUnknown = if self.save { SaveDialog { core }.into() } else { OpenDialog { core }.into() };
        unsafe { unknown.query(iid, out).ok() }
    }
    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// The real system dialog from comdlg32.dll.
fn system_dialog(save: bool) -> Result<IFileDialog> {
    type GetClassObject = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
    unsafe {
        let module = LoadLibraryW(w!("comdlg32.dll"))?;
        let proc = GetProcAddress(module, windows::core::s!("DllGetClassObject")).ok_or_else(|| windows::core::Error::from(E_UNEXPECTED))?;
        let get: GetClassObject = std::mem::transmute(proc);
        let clsid = if save { CLSID_SAVE } else { CLSID_OPEN };
        let mut factory: *mut c_void = std::ptr::null_mut();
        get(&clsid, &IClassFactory::IID, &mut factory).ok()?;
        let factory = IClassFactory::from_raw(factory);
        factory.CreateInstance::<Option<&windows::core::IUnknown>, IFileDialog>(None)
    }
}

#[derive(Default)]
struct State {
    filters: Vec<(String, String)>,
    filter_index: u32,
    title: String,
    file_name: String,
    folder: Option<String>,
    default_folder: Option<String>,
    default_ext: String,
    ok_label: String,
    options: u32,
    customized: bool,
    /// The choice made in File Rexplorer: paths and 1-based file type index.
    result: Option<(Vec<String>, u32)>,
}

struct Core {
    save: bool,
    inner: IFileDialog,
    state: RefCell<State>,
}

fn wide(s: &PCWSTR) -> String {
    if s.is_null() {
        String::new()
    } else {
        unsafe { s.to_string().unwrap_or_default() }
    }
}

fn item_path(item: Option<&IShellItem>) -> Option<String> {
    let item = item?;
    unsafe {
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s
    }
}

fn shell_item(path: &str) -> Result<IShellItem> {
    let w: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
    unsafe {
        if let Ok(item) = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None) {
            return Ok(item);
        }
        // A file still to be saved does not exist yet: a simple ID list names it anyway, like
        // the system dialog's result.
        let pidl = SHSimpleIDListFromPath(PCWSTR(w.as_ptr()));
        if pidl.is_null() {
            return Err(E_UNEXPECTED.into());
        }
        let item = SHCreateItemFromIDList(pidl);
        ILFree(Some(pidl));
        item
    }
}

fn shell_items(paths: &[String]) -> Result<IShellItemArray> {
    let mut pidls: Vec<*mut ITEMIDLIST> = Vec::new();
    for p in paths {
        let w: Vec<u16> = p.encode_utf16().chain(Some(0)).collect();
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if unsafe { SHParseDisplayName(PCWSTR(w.as_ptr()), None, &mut pidl, 0, None) }.is_ok() && !pidl.is_null() {
            pidls.push(pidl);
        }
    }
    let consts: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const ITEMIDLIST).collect();
    let array = unsafe { SHCreateShellItemArrayFromIDLists(&consts) };
    for p in pidls {
        unsafe { ILFree(Some(p)) };
    }
    array
}

fn co_string(s: &str) -> Result<PWSTR> {
    let w: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let mem = CoTaskMemAlloc(w.len() * 2) as *mut u16;
        if mem.is_null() {
            return Err(E_UNEXPECTED.into());
        }
        std::ptr::copy_nonoverlapping(w.as_ptr(), mem, w.len());
        Ok(PWSTR(mem))
    }
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `file-rexplorer.exe` next to this DLL.
fn exe_path() -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let n = unsafe { GetModuleFileNameW(MODULE, &mut buf) } as usize;
    if n == 0 {
        return None;
    }
    let dll = String::from_utf16_lossy(&buf[..n]);
    let exe = Path::new(&dll).parent()?.join("file-rexplorer.exe");
    exe.is_file().then(|| exe.to_string_lossy().to_string())
}

enum Outcome {
    Picked(Vec<String>, u32),
    Cancelled,
    /// File Rexplorer could not be started: show the real dialog.
    Unavailable,
}

impl Core {
    fn new(save: bool) -> Result<Core> {
        Ok(Core { save, inner: system_dialog(save)?, state: RefCell::new(State { filter_index: 1, ..Default::default() }) })
    }

    fn inner2(&self) -> Result<IFileDialog2> {
        self.inner.cast()
    }

    fn customize(&self) -> Result<IFileDialogCustomize> {
        self.state.borrow_mut().customized = true;
        self.inner.cast()
    }

    fn request(&self, owner: HWND, result: &str) -> String {
        let st = self.state.borrow();
        let mode = if st.options & FOS_PICKFOLDERS.0 != 0 {
            "folder"
        } else if self.save {
            "save"
        } else {
            "open"
        };
        // The app's folder; else the folder of an absolute file name; else File Rexplorer's start page.
        let folder = st
            .folder
            .clone()
            .or_else(|| st.default_folder.clone())
            .or_else(|| Path::new(&st.file_name).parent().filter(|p| p.is_absolute()).map(|p| p.to_string_lossy().to_string()))
            .unwrap_or_default();
        let name = Path::new(&st.file_name).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let filters: Vec<String> = st.filters.iter().map(|(n, s)| format!("[{},{}]", json_str(n), json_str(s))).collect();
        format!(
            "{{\"mode\":\"{mode}\",\"multi\":{},\"title\":{},\"folder\":{},\"name\":{},\"filters\":[{}],\"filter\":{},\"ext\":{},\"ok_label\":{},\"result\":{},\"owner\":{}}}",
            st.options & FOS_ALLOWMULTISELECT.0 != 0,
            json_str(&st.title),
            json_str(&folder),
            json_str(&name),
            filters.join(","),
            st.filter_index.saturating_sub(1),
            json_str(&st.default_ext),
            json_str(&st.ok_label),
            json_str(result),
            owner.0 as isize,
        )
    }

    /// Runs File Rexplorer as the dialog, modal to `owner`.
    fn pick(&self, owner: HWND) -> Outcome {
        let Some(exe) = exe_path() else { return Outcome::Unavailable };
        let stamp = format!("{}_{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        let dir = std::env::temp_dir();
        let req_path = dir.join(format!("rexplorer_pick_{stamp}.json")).to_string_lossy().to_string();
        let res_path = dir.join(format!("rexplorer_pick_{stamp}.txt")).to_string_lossy().to_string();
        if std::fs::write(&req_path, self.request(owner, &res_path)).is_err() {
            return Outcome::Unavailable;
        }
        let mut cmd: Vec<u16> = format!("\"{exe}\" --pick \"{req_path}\"").encode_utf16().chain(Some(0)).collect();
        let si = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut pi = PROCESS_INFORMATION::default();
        let started = unsafe { CreateProcessW(None, PWSTR(cmd.as_mut_ptr()), None, None, false, Default::default(), None, None, &si, &mut pi) }.is_ok();
        if !started {
            let _ = std::fs::remove_file(&req_path);
            return Outcome::Unavailable;
        }
        unsafe {
            let _ = AllowSetForegroundWindow(pi.dwProcessId);
            // Modal like the real dialog: the owner takes no input until the choice is made.
            let disable = !owner.0.is_null() && IsWindow(owner).as_bool() && IsWindowEnabled(owner).as_bool();
            if disable {
                let _ = EnableWindow(owner, false);
            }
            loop {
                let wait = MsgWaitForMultipleObjects(Some(&[pi.hProcess]), false, u32::MAX, QS_ALLINPUT);
                if wait == WAIT_OBJECT_0 {
                    break;
                }
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if disable {
                let _ = EnableWindow(owner, true);
                let _ = SetForegroundWindow(owner);
            }
            let mut code = 0u32;
            let _ = GetExitCodeProcess(pi.hProcess, &mut code);
            let _ = CloseHandle(pi.hProcess);
            let _ = CloseHandle(pi.hThread);
        }
        let _ = std::fs::remove_file(&req_path);
        let text = std::fs::read_to_string(&res_path).unwrap_or_default();
        let _ = std::fs::remove_file(&res_path);
        let mut lines = text.lines();
        if lines.next() != Some("ok") {
            return Outcome::Cancelled;
        }
        let index = lines.next().and_then(|l| l.trim().parse().ok()).unwrap_or(1);
        let paths: Vec<String> = lines.map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect();
        if paths.is_empty() {
            Outcome::Cancelled
        } else {
            Outcome::Picked(paths, index)
        }
    }

    fn show(&self, owner: HWND) -> Result<()> {
        let native = self.state.borrow().customized || std::env::var_os("FILE_REXPLORER_NATIVE_DIALOGS").is_some();
        if native {
            return unsafe { self.inner.Show(owner) };
        }
        self.state.borrow_mut().result = None;
        match self.pick(owner) {
            Outcome::Picked(paths, index) => {
                self.state.borrow_mut().result = Some((paths, index));
                Ok(())
            }
            Outcome::Cancelled => Err(CANCELLED.into()),
            Outcome::Unavailable => unsafe { self.inner.Show(owner) },
        }
    }

    fn first(&self) -> Option<String> {
        self.state.borrow().result.as_ref().and_then(|(p, _)| p.first().cloned())
    }
}

#[implement(IFileOpenDialog, IFileDialog2, IFileDialogCustomize, IObjectWithSite)]
struct OpenDialog {
    core: Core,
}

#[implement(IFileSaveDialog, IFileDialog2, IFileDialogCustomize, IObjectWithSite)]
struct SaveDialog {
    core: Core,
}

/// Everything both dialogs share: forwarding to the real dialog, with `Show` and the results
/// answered from File Rexplorer.
macro_rules! shared_impls {
    ($impl:ident) => {
        impl IModalWindow_Impl for $impl {
            fn Show(&self, owner: HWND) -> Result<()> {
                self.core.show(owner)
            }
        }

        impl IFileDialog_Impl for $impl {
            fn SetFileTypes(&self, count: u32, specs: *const COMDLG_FILTERSPEC) -> Result<()> {
                if !specs.is_null() {
                    let list = unsafe { std::slice::from_raw_parts(specs, count as usize) };
                    self.core.state.borrow_mut().filters = list.iter().map(|f| (wide(&f.pszName), wide(&f.pszSpec))).collect();
                }
                unsafe { self.core.inner.SetFileTypes(std::slice::from_raw_parts(specs, if specs.is_null() { 0 } else { count as usize })) }
            }
            fn SetFileTypeIndex(&self, index: u32) -> Result<()> {
                self.core.state.borrow_mut().filter_index = index.max(1);
                unsafe { self.core.inner.SetFileTypeIndex(index) }
            }
            fn GetFileTypeIndex(&self) -> Result<u32> {
                if let Some((_, i)) = self.core.state.borrow().result.as_ref() {
                    return Ok(*i);
                }
                unsafe { self.core.inner.GetFileTypeIndex() }
            }
            fn Advise(&self, events: Option<&IFileDialogEvents>) -> Result<u32> {
                unsafe { self.core.inner.Advise(events) }
            }
            fn Unadvise(&self, cookie: u32) -> Result<()> {
                unsafe { self.core.inner.Unadvise(cookie) }
            }
            fn SetOptions(&self, fos: FILEOPENDIALOGOPTIONS) -> Result<()> {
                self.core.state.borrow_mut().options = fos.0;
                unsafe { self.core.inner.SetOptions(fos) }
            }
            fn GetOptions(&self) -> Result<FILEOPENDIALOGOPTIONS> {
                unsafe { self.core.inner.GetOptions() }
            }
            fn SetDefaultFolder(&self, item: Option<&IShellItem>) -> Result<()> {
                self.core.state.borrow_mut().default_folder = item_path(item);
                unsafe { self.core.inner.SetDefaultFolder(item) }
            }
            fn SetFolder(&self, item: Option<&IShellItem>) -> Result<()> {
                self.core.state.borrow_mut().folder = item_path(item);
                unsafe { self.core.inner.SetFolder(item) }
            }
            fn GetFolder(&self) -> Result<IShellItem> {
                if let Some(first) = self.core.first() {
                    let folder = if Path::new(&first).is_dir() && self.core.state.borrow().options & FOS_PICKFOLDERS.0 != 0 {
                        first
                    } else {
                        Path::new(&first).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or(first)
                    };
                    return shell_item(&folder);
                }
                unsafe { self.core.inner.GetFolder() }
            }
            fn GetCurrentSelection(&self) -> Result<IShellItem> {
                if let Some(first) = self.core.first() {
                    return shell_item(&first);
                }
                unsafe { self.core.inner.GetCurrentSelection() }
            }
            fn SetFileName(&self, name: &PCWSTR) -> Result<()> {
                self.core.state.borrow_mut().file_name = wide(name);
                unsafe { self.core.inner.SetFileName(*name) }
            }
            fn GetFileName(&self) -> Result<PWSTR> {
                if let Some(first) = self.core.first() {
                    let name = Path::new(&first).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(first);
                    return co_string(&name);
                }
                unsafe { self.core.inner.GetFileName() }
            }
            fn SetTitle(&self, title: &PCWSTR) -> Result<()> {
                self.core.state.borrow_mut().title = wide(title);
                unsafe { self.core.inner.SetTitle(*title) }
            }
            fn SetOkButtonLabel(&self, text: &PCWSTR) -> Result<()> {
                self.core.state.borrow_mut().ok_label = wide(text);
                unsafe { self.core.inner.SetOkButtonLabel(*text) }
            }
            fn SetFileNameLabel(&self, label: &PCWSTR) -> Result<()> {
                unsafe { self.core.inner.SetFileNameLabel(*label) }
            }
            fn GetResult(&self) -> Result<IShellItem> {
                if let Some(first) = self.core.first() {
                    return shell_item(&first);
                }
                unsafe { self.core.inner.GetResult() }
            }
            fn AddPlace(&self, item: Option<&IShellItem>, fdap: FDAP) -> Result<()> {
                unsafe { self.core.inner.AddPlace(item, fdap) }
            }
            fn SetDefaultExtension(&self, ext: &PCWSTR) -> Result<()> {
                self.core.state.borrow_mut().default_ext = wide(ext);
                unsafe { self.core.inner.SetDefaultExtension(*ext) }
            }
            fn Close(&self, hr: HRESULT) -> Result<()> {
                unsafe { self.core.inner.Close(hr) }
            }
            fn SetClientGuid(&self, guid: *const GUID) -> Result<()> {
                if guid.is_null() {
                    return Ok(());
                }
                unsafe { self.core.inner.SetClientGuid(guid) }
            }
            fn ClearClientData(&self) -> Result<()> {
                unsafe { self.core.inner.ClearClientData() }
            }
            fn SetFilter(&self, filter: Option<&IShellItemFilter>) -> Result<()> {
                unsafe { self.core.inner.SetFilter(filter) }
            }
        }

        impl IFileDialog2_Impl for $impl {
            fn SetCancelButtonLabel(&self, label: &PCWSTR) -> Result<()> {
                unsafe { self.core.inner2()?.SetCancelButtonLabel(*label) }
            }
            fn SetNavigationRoot(&self, item: Option<&IShellItem>) -> Result<()> {
                unsafe { self.core.inner2()?.SetNavigationRoot(item) }
            }
        }

        // Custom controls only exist in the real dialog: once an app adds one, `Show` uses it.
        impl IFileDialogCustomize_Impl for $impl {
            fn EnableOpenDropDown(&self, id: u32) -> Result<()> {
                unsafe { self.core.customize()?.EnableOpenDropDown(id) }
            }
            fn AddMenu(&self, id: u32, label: &PCWSTR) -> Result<()> {
                unsafe { self.core.customize()?.AddMenu(id, *label) }
            }
            fn AddPushButton(&self, id: u32, label: &PCWSTR) -> Result<()> {
                unsafe { self.core.customize()?.AddPushButton(id, *label) }
            }
            fn AddComboBox(&self, id: u32) -> Result<()> {
                unsafe { self.core.customize()?.AddComboBox(id) }
            }
            fn AddRadioButtonList(&self, id: u32) -> Result<()> {
                unsafe { self.core.customize()?.AddRadioButtonList(id) }
            }
            fn AddCheckButton(&self, id: u32, label: &PCWSTR, checked: BOOL) -> Result<()> {
                unsafe { self.core.customize()?.AddCheckButton(id, *label, checked) }
            }
            fn AddEditBox(&self, id: u32, text: &PCWSTR) -> Result<()> {
                unsafe { self.core.customize()?.AddEditBox(id, *text) }
            }
            fn AddSeparator(&self, id: u32) -> Result<()> {
                unsafe { self.core.customize()?.AddSeparator(id) }
            }
            fn AddText(&self, id: u32, text: &PCWSTR) -> Result<()> {
                unsafe { self.core.customize()?.AddText(id, *text) }
            }
            fn SetControlLabel(&self, id: u32, label: &PCWSTR) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.SetControlLabel(id, *label) }
            }
            fn GetControlState(&self, id: u32) -> Result<CDCONTROLSTATEF> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.GetControlState(id) }
            }
            fn SetControlState(&self, id: u32, state: CDCONTROLSTATEF) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.SetControlState(id, state) }
            }
            fn GetEditBoxText(&self, id: u32) -> Result<*mut u16> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.GetEditBoxText(id) }
            }
            fn SetEditBoxText(&self, id: u32, text: &PCWSTR) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.SetEditBoxText(id, *text) }
            }
            fn GetCheckButtonState(&self, id: u32) -> Result<BOOL> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.GetCheckButtonState(id) }
            }
            fn SetCheckButtonState(&self, id: u32, checked: BOOL) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.SetCheckButtonState(id, checked) }
            }
            fn AddControlItem(&self, id: u32, item: u32, label: &PCWSTR) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.AddControlItem(id, item, *label) }
            }
            fn RemoveControlItem(&self, id: u32, item: u32) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.RemoveControlItem(id, item) }
            }
            fn RemoveAllControlItems(&self, id: u32) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.RemoveAllControlItems(id) }
            }
            fn GetControlItemState(&self, id: u32, item: u32) -> Result<CDCONTROLSTATEF> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.GetControlItemState(id, item) }
            }
            fn SetControlItemState(&self, id: u32, item: u32, state: CDCONTROLSTATEF) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.SetControlItemState(id, item, state) }
            }
            fn GetSelectedControlItem(&self, id: u32) -> Result<u32> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.GetSelectedControlItem(id) }
            }
            fn SetSelectedControlItem(&self, id: u32, item: u32) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.SetSelectedControlItem(id, item) }
            }
            fn StartVisualGroup(&self, id: u32, label: &PCWSTR) -> Result<()> {
                unsafe { self.core.customize()?.StartVisualGroup(id, *label) }
            }
            fn EndVisualGroup(&self) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.EndVisualGroup() }
            }
            fn MakeProminent(&self, id: u32) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.MakeProminent(id) }
            }
            fn SetControlItemText(&self, id: u32, item: u32, label: &PCWSTR) -> Result<()> {
                unsafe { self.core.inner.cast::<IFileDialogCustomize>()?.SetControlItemText(id, item, *label) }
            }
        }

        impl IObjectWithSite_Impl for $impl {
            fn SetSite(&self, site: Option<&windows::core::IUnknown>) -> Result<()> {
                unsafe { self.core.inner.cast::<IObjectWithSite>()?.SetSite(site) }
            }
            fn GetSite(&self, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
                let site: IObjectWithSite = self.core.inner.cast()?;
                unsafe { (Interface::vtable(&site).GetSite)(Interface::as_raw(&site), iid, out).ok() }
            }
        }
    };
}

shared_impls!(OpenDialog_Impl);
shared_impls!(SaveDialog_Impl);

impl IFileOpenDialog_Impl for OpenDialog_Impl {
    fn GetResults(&self) -> Result<IShellItemArray> {
        if let Some((paths, _)) = self.core.state.borrow().result.as_ref() {
            return shell_items(paths);
        }
        unsafe { self.core.inner.cast::<IFileOpenDialog>()?.GetResults() }
    }
    fn GetSelectedItems(&self) -> Result<IShellItemArray> {
        if let Some((paths, _)) = self.core.state.borrow().result.as_ref() {
            return shell_items(paths);
        }
        unsafe { self.core.inner.cast::<IFileOpenDialog>()?.GetSelectedItems() }
    }
}

impl IFileSaveDialog_Impl for SaveDialog_Impl {
    fn SetSaveAsItem(&self, item: Option<&IShellItem>) -> Result<()> {
        if let Some(path) = item_path(item) {
            let mut st = self.core.state.borrow_mut();
            st.folder = Path::new(&path).parent().map(|p| p.to_string_lossy().to_string());
            st.file_name = path;
        }
        unsafe { self.core.inner.cast::<IFileSaveDialog>()?.SetSaveAsItem(item) }
    }
    fn SetProperties(&self, store: Option<&IPropertyStore>) -> Result<()> {
        unsafe { self.core.inner.cast::<IFileSaveDialog>()?.SetProperties(store) }
    }
    fn SetCollectedProperties(&self, list: Option<&IPropertyDescriptionList>, append_default: BOOL) -> Result<()> {
        unsafe { self.core.inner.cast::<IFileSaveDialog>()?.SetCollectedProperties(list, append_default) }
    }
    fn GetProperties(&self) -> Result<IPropertyStore> {
        unsafe { self.core.inner.cast::<IFileSaveDialog>()?.GetProperties() }
    }
    fn ApplyProperties(&self, item: Option<&IShellItem>, store: Option<&IPropertyStore>, hwnd: HWND, sink: Option<&IFileOperationProgressSink>) -> Result<()> {
        unsafe { self.core.inner.cast::<IFileSaveDialog>()?.ApplyProperties(item, store, hwnd, sink) }
    }
}

mod anim;
mod assets;
mod cmdbar;
mod details;
mod dialog;
mod explorer;
mod icon;
mod icon_data;
mod icons;
mod interact;
mod menu;
mod model;
mod pane;
mod picker;
mod places;
mod prefs;
mod dashboard;
mod sidebar;
mod status;
mod text_input;
mod theme;
mod titlebar;
mod update;
mod toolbar;
mod transfer;

use std::cell::RefCell;
use std::rc::Rc;

use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt;
use gpui::{px, size, App, AppContext, Bounds, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, FindWindowExW, RegisterClassExW,
    SendMessageTimeoutW, ASFW_ANY, HWND_MESSAGE, MSGFLT_ALLOW, SMTO_ABORTIFHUNG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA,
    WNDCLASSEXW,
};

use crate::win32::fs::to_wide_null;
use explorer::Explorer;
use places::{Places, HOME, THIS_PC};

thread_local! {
    static OPEN_REQUESTS: RefCell<Option<UnboundedSender<Option<String>>>> = const { RefCell::new(None) };
}

pub fn start_page() -> String {
    match prefs::raw("startPage").as_deref().map(|s| s.trim_matches('"')) {
        Some(HOME) => HOME.to_string(),
        _ => THIS_PC.to_string(),
    }
}

thread_local! {
    /// The item the next window selects once its folder has loaded ("/select,<path>").
    static NEXT_SELECT: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub(crate) fn take_next_select() -> Option<String> {
    NEXT_SELECT.with(|s| s.borrow_mut().take())
}

/// A folder, a virtual place, or a file / `/select,<path>` (explorer.exe syntax, used by
/// "Open file location" in other apps): opens the parent folder with the item selected.
fn initial_path(arg: Option<String>) -> String {
    let Some(p) = arg else { return start_page() };
    let mut text = p.trim().to_string();
    let mut select = false;
    loop {
        let lower = text.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("/select,").map(|r| text[text.len() - r.len()..].to_string()) {
            text = rest;
            select = true;
        } else if let Some(rest) = ["/n,", "/e,", "/root,"].iter().find_map(|pre| lower.strip_prefix(pre).map(|r| text[text.len() - r.len()..].to_string())) {
            text = rest;
        } else {
            break;
        }
    }
    let trimmed = text.trim().trim_matches('"').trim_end_matches(['\\', '/']).to_string();
    let trimmed = if trimmed.len() == 2 && trimmed.ends_with(':') { format!("{trimmed}\\") } else { trimmed };
    let path = std::path::Path::new(&trimmed);
    if Places::is_virtual(&trimmed) || (path.is_dir() && !select) {
        return trimmed;
    }
    if path.exists() {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            NEXT_SELECT.with(|s| *s.borrow_mut() = Some(trimmed.clone()));
            return parent.to_string_lossy().to_string();
        }
    }
    if path.is_dir() {
        trimmed
    } else {
        start_page()
    }
}

fn host_class() -> Vec<u16> {
    to_wide_null(&format!("FileRexplorerHost{}", crate::win32::instance::instance_suffix()))
}

fn forward_to_running(path: &Option<String>) -> bool {
    let class = host_class();
    unsafe {
        let Ok(host) = FindWindowExW(HWND_MESSAGE, None, PCWSTR(class.as_ptr()), None) else { return false };
        if host.0.is_null() {
            return false;
        }
        let wide: Vec<u16> = path.as_deref().unwrap_or("").encode_utf16().collect();
        let data = COPYDATASTRUCT { dwData: 1, cbData: (wide.len() * 2) as u32, lpData: wide.as_ptr() as *mut _ };
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let mut result = 0usize;
        SendMessageTimeoutW(host, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut result)).0 != 0 && result == 1
    }
}

unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA {
        let data = &*(lparam.0 as *const COPYDATASTRUCT);
        let text = if data.cbData == 0 || data.lpData.is_null() {
            String::new()
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(data.lpData as *const u16, data.cbData as usize / 2))
        };
        let request = if text.is_empty() { None } else { Some(text) };
        OPEN_REQUESTS.with(|tx| {
            if let Some(tx) = tx.borrow().as_ref() {
                let _ = tx.unbounded_send(request);
            }
        });
        return LRESULT(1);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn create_host() {
    let class = host_class();
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(host_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        if let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), PCWSTR(class.as_ptr()), None, WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, hinstance, None) {
            // Allow WM_COPYDATA across elevation boundaries (e.g. elevated Win+R <-> normal Explorer).
            let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        }
    }
}

/// Taskbar Jump List mirrors Quick access. Test instances (`FILE_REXPLORER_INSTANCE`) leave the real one alone.
pub(crate) fn sync_jumplist(items: Vec<crate::win32::context_menu::QuickAccessItem>) {
    if crate::win32::instance::instance_suffix().is_empty() {
        crate::win32::jumplist::sync_taskbar_jumplist_async(items);
    }
}

fn hwnd_of(window: &Window) -> isize {
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// The first window's places (known folders, drives, Quick access — ~25 ms of shell calls),
/// loaded on a worker thread while GPUI starts up.
static PRELOADED_PLACES: std::sync::Mutex<Option<std::thread::JoinHandle<Places>>> = std::sync::Mutex::new(None);

fn preload_places() {
    if let Ok(handle) = std::thread::Builder::new().name("places".into()).spawn(Places::load) {
        if let Ok(mut slot) = PRELOADED_PLACES.lock() {
            *slot = Some(handle);
        }
    }
}

fn take_places() -> Places {
    let preloaded = PRELOADED_PLACES.lock().ok().and_then(|mut slot| slot.take());
    preloaded.and_then(|h| h.join().ok()).unwrap_or_else(Places::load)
}

pub fn open_window(cx: &mut App, path: String) {
    let places = Rc::new(take_places());
    crate::win32::instance::trace("places");
    let bounds = Bounds::centered(None, size(px(1220.), px(760.)), cx);
    let maximized = prefs::raw("windowMaximized").as_deref() == Some("1");
    let options = WindowOptions {
        window_bounds: Some(if maximized { WindowBounds::Maximized(bounds) } else { WindowBounds::Windowed(bounds) }),
        titlebar: Some(TitlebarOptions { title: Some("File Rexplorer".into()), appears_transparent: true, traffic_light_position: None }),
        window_min_size: Some(size(px(780.), px(480.))),
        window_background: WindowBackgroundAppearance::Opaque,
        focus: true,
        show: true,
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        crate::win32::instance::trace("window-created");
        let hwnd = hwnd_of(window);
        crate::win32::mica::apply_win11_effects(hwnd, !theme::is_light());
        let view = cx.new(|cx| Explorer::new(path, places, hwnd, window, cx));
        crate::win32::instance::trace("explorer-new");
        view
    })
    .detach();
    cx.activate(true);
}

/// `--pick <request.json>`: run as an Open / Save / Select Folder dialog for another app.
fn pick_request() -> Option<picker::PickRequest> {
    let args: Vec<String> = std::env::args().collect();
    let i = args.iter().position(|a| a == "--pick")?;
    picker::PickRequest::load(args.get(i + 1)?)
}

/// The dialog runs in a process of its own (no forwarding to a running File Rexplorer, no host
/// window), owned by the asking app's window, and exits once a choice is made or it is closed.
fn run_picker(req: picker::PickRequest) {
    gpui_platform::application().with_assets(assets::Assets).run(move |cx: &mut App| {
        theme::set_light(theme::resolve(prefs::raw("theme").as_deref()));
        cx.set_text_rendering_mode(gpui::TextRenderingMode::PlatformDefault);
        text_input::bind_keys(cx);
        explorer::bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let title = if !req.title.is_empty() {
            req.title.clone()
        } else {
            match req.mode {
                picker::PickMode::Open => "Open".to_string(),
                picker::PickMode::Save => "Save As".to_string(),
                picker::PickMode::Folder => "Select Folder".to_string(),
            }
        };
        let folder = req.folder.trim_end_matches('\\').to_string();
        let path = if std::path::Path::new(&req.folder).is_dir() { if folder.len() == 2 { format!("{folder}\\") } else { folder } } else { start_page() };
        let places = Rc::new(Places::load());
        let bounds = Bounds::centered(None, size(px(1000.), px(640.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some(title.into()), appears_transparent: true, traffic_light_position: None }),
            window_min_size: Some(size(px(780.), px(480.))),
            window_background: WindowBackgroundAppearance::Opaque,
            focus: true,
            show: true,
            ..Default::default()
        };
        let owner = req.owner;
        cx.open_window(options, move |window, cx| {
            let hwnd = hwnd_of(window);
            crate::win32::mica::apply_win11_effects(hwnd, !theme::is_light());
            if owner != 0 {
                // Owned by the asking app's window: stays above it, minimizes with it.
                unsafe {
                    windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(HWND(hwnd as *mut _), windows::Win32::UI::WindowsAndMessaging::GWLP_HWNDPARENT, owner);
                }
            }
            // Closed with X / Alt+F4: give the (still disabled) owner back its activation before
            // this window goes away, or Windows activates some other window and the app falls behind.
            window.on_window_should_close(cx, move |_, _| {
                picker::release_owner(owner);
                true
            });
            cx.new(|cx| {
                let mut e = Explorer::new(path, places, hwnd, window, cx);
                e.init_picker(req, window, cx);
                e
            })
        })
        .detach();
        cx.activate(true);
    });
}

pub fn run() {
    if let Some(req) = pick_request() {
        return run_picker(req);
    }
    // `--default-manager on|off`: same as Options → Default file manager, without a window.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--default-manager") {
        let on = args.get(i + 1).map(|v| v == "on").unwrap_or(true);
        let ok = crate::win32::integration::set_default_manager(on).is_ok();
        std::process::exit(if ok { 0 } else { 1 });
    }
    // `--machine-integration on|off` (run elevated): folders opened by apps running as
    // administrator go to File Rexplorer (see `win32::machine`).
    if let Some(i) = args.iter().position(|a| a == "--machine-integration") {
        let on = args.get(i + 1).map(|v| v == "on").unwrap_or(true);
        let ok = crate::win32::machine::apply(on).is_ok();
        std::process::exit(if ok { 0 } else { 1 });
    }
    // Restarted by an update: let the old process finish exiting first, so this one doesn't
    // forward its path to it.
    crate::win32::update::wait_for_previous();
    let arg = crate::win32::instance::extract_cli_open_path();
    // The Program Files relay (started by an elevated app): hand the folder to the user's
    // File Rexplorer, unelevated, and exit.
    if crate::win32::machine::is_relay() {
        crate::win32::machine::relay(arg, forward_to_running);
        return;
    }
    if forward_to_running(&arg) {
        return;
    }
    // The Open / Save dialogs DLL travels inside the exe: keep the copy next to it current.
    crate::win32::integration::sync_dialog_dll();
    crate::win32::instance::trace("forward-checked");
    preload_places();
    gpui_platform::application().with_assets(assets::Assets).run(move |cx: &mut App| {
        crate::win32::instance::trace("gpui-ready");
        theme::set_light(theme::resolve(prefs::raw("theme").as_deref()));
        // File Explorer's nav pane, file list and status bar (DirectUI) use ClearType like the system
        // setting; GPUI's platform default follows it, so most text matches native sharpness.
        cx.set_text_rendering_mode(gpui::TextRenderingMode::PlatformDefault);
        text_input::bind_keys(cx);
        explorer::bind_keys(cx);
        let (tx, mut rx) = unbounded::<Option<String>>();
        OPEN_REQUESTS.with(|slot| *slot.borrow_mut() = Some(tx));
        create_host();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            while let Some(request) = rx.next().await {
                let _ = cx.update(|cx| open_window(cx, initial_path(request)));
            }
        })
        .detach();
        update::init(cx);
        open_window(cx, initial_path(arg));
        update::startup(cx);
    });
}

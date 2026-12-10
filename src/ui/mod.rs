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
mod places;
mod prefs;
mod dashboard;
mod sidebar;
mod status;
mod text_input;
mod theme;
mod titlebar;
mod toolbar;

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
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, FindWindowExW, RegisterClassExW, SendMessageTimeoutW,
    ASFW_ANY, HWND_MESSAGE, SMTO_ABORTIFHUNG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WNDCLASSEXW,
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

fn initial_path(arg: Option<String>) -> String {
    let Some(p) = arg else { return start_page() };
    let trimmed = p.trim().trim_matches('"').to_string();
    if Places::is_virtual(&trimmed) || std::path::Path::new(&trimmed).is_dir() {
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
        SendMessageTimeoutW(host, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 3000, Some(&mut result)).0 != 0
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
        let _ = CreateWindowExW(WINDOW_EX_STYLE(0), PCWSTR(class.as_ptr()), None, WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, hinstance, None);
    }
}

/// Warm the Shell context menus for a folder, a file and a drive (see `prewarm_context_menus`).
fn prewarm_shell_menus() {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    let drive = windir.get(..3).unwrap_or(r"C:\").to_string();
    crate::win32::context_menu::prewarm_context_menus(vec![windir.clone(), format!(r"{windir}\win.ini"), format!(r"{windir}\explorer.exe"), drive]);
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

pub fn open_window(cx: &mut App, path: String) {
    let places = Rc::new(Places::load());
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
        let hwnd = hwnd_of(window);
        crate::win32::mica::apply_win11_effects(hwnd, !theme::is_light());
        cx.new(|cx| Explorer::new(path, places, hwnd, window, cx))
    })
    .detach();
    cx.activate(true);
}

pub fn run() {
    let arg = crate::win32::instance::extract_cli_open_path();
    if forward_to_running(&arg) {
        return;
    }
    gpui_platform::application().with_assets(assets::Assets).run(move |cx: &mut App| {
        theme::set_light(theme::resolve(prefs::raw("theme").as_deref()));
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
        open_window(cx, initial_path(arg));
        prewarm_shell_menus();
    });
}

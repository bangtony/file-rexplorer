//! File Rexplorer as an Open / Save / Select Folder dialog (`--pick <request.json>`), started by
//! `rexplorer_dialogs.dll` in place of the system file dialog. The window is a normal Explorer
//! window with a picker bar at the bottom (name box, file type filter, OK / Cancel); the choice
//! is written to the request's result file and the process exits:
//!   line 1 `ok`, line 2 the 1-based file type index, then one path per line.
//! Closing the window without a choice leaves no result file (= Cancel).

use std::cell::RefCell;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, Focusable, MouseButton, SharedString, Window};
use serde_json::Value;

use super::dialog::dialog_button;
use super::explorer::Explorer;
use super::model::Entry;
use super::places::Places;
use super::text_input::{InputEvent, TextInput};
use super::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PickMode {
    Open,
    Save,
    Folder,
}

#[derive(Clone)]
pub struct PickRequest {
    pub mode: PickMode,
    pub multi: bool,
    pub title: String,
    pub folder: String,
    pub name: String,
    /// (display name, patterns like `*.txt;*.md`)
    pub filters: Vec<(String, String)>,
    pub filter: usize,
    pub ext: String,
    pub ok_label: String,
    pub result: String,
    pub owner: isize,
}

impl PickRequest {
    pub fn load(path: &str) -> Option<PickRequest> {
        let text = std::fs::read_to_string(path).ok()?;
        let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let mode = match v.get("mode").and_then(|x| x.as_str()) {
            Some("save") => PickMode::Save,
            Some("folder") => PickMode::Folder,
            _ => PickMode::Open,
        };
        let filters = v
            .get("filters")
            .and_then(|f| f.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        let p = p.as_array()?;
                        Some((p.first()?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string()))
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(PickRequest {
            mode,
            multi: v.get("multi").and_then(|x| x.as_bool()).unwrap_or(false),
            title: s("title"),
            folder: s("folder"),
            name: s("name"),
            filters,
            filter: v.get("filter").and_then(|x| x.as_u64()).unwrap_or(0) as usize,
            ext: s("ext").trim_start_matches('.').to_string(),
            ok_label: s("ok_label"),
            result: s("result"),
            owner: v.get("owner").and_then(|x| x.as_i64()).unwrap_or(0) as isize,
        })
    }
}

pub struct Picker {
    pub req: PickRequest,
    name: Entity<TextInput>,
    filter: usize,
    last_selection: Vec<String>,
}

/// What the file list shows while picking: the patterns of the chosen file type, or folders only.
struct ListFilter {
    patterns: Vec<String>,
    folders_only: bool,
}

thread_local! {
    static LIST_FILTER: RefCell<Option<ListFilter>> = const { RefCell::new(None) };
    static ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// This process is a picker (no Jump List or window state writes; view settings are saved).
pub fn active() -> bool {
    ACTIVE.with(|a| a.get())
}

fn glob(pattern: &str, name: &str) -> bool {
    fn go(p: &[char], n: &[char]) -> bool {
        match p.first() {
            None => n.is_empty(),
            Some('*') => (0..=n.len()).any(|i| go(&p[1..], &n[i..])),
            Some('?') => !n.is_empty() && go(&p[1..], &n[1..]),
            Some(c) => n.first().is_some_and(|x| x.eq_ignore_ascii_case(c)) && go(&p[1..], &n[1..]),
        }
    }
    let p: Vec<char> = pattern.chars().collect();
    let n: Vec<char> = name.chars().collect();
    // Like the system dialog, `*.*` also matches names without a dot.
    pattern == "*.*" || go(&p, &n)
}

/// Whether an entry is shown in the picker's file list (always true outside a picker).
pub fn visible(e: &Entry) -> bool {
    LIST_FILTER.with(|f| match f.borrow().as_ref() {
        None => true,
        Some(f) if f.folders_only => e.is_dir,
        Some(f) => e.is_dir || f.patterns.is_empty() || f.patterns.iter().any(|p| glob(p, &e.name)),
    })
}

fn patterns(spec: &str) -> Vec<String> {
    spec.split(';').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect()
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// `"a.txt" "b.txt"` (several picked files) or a single name.
fn split_names(text: &str) -> Vec<String> {
    let t = text.trim();
    if !t.starts_with('"') {
        return if t.is_empty() { Vec::new() } else { vec![t.to_string()] };
    }
    t.split('"').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

fn ask_overwrite(owner: isize, name: &str) -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONWARNING, MB_YESNO};
    let text = crate::win32::fs::to_wide_null(&format!("{name} already exists.\nDo you want to replace it?"));
    let title = crate::win32::fs::to_wide_null("Confirm Save As");
    unsafe { MessageBoxW(HWND(owner as *mut _), PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_YESNO | MB_ICONWARNING) == IDYES }
}

impl Explorer {
    pub(super) fn init_picker(&mut self, req: PickRequest, window: &mut Window, cx: &mut Context<Self>) {
        ACTIVE.with(|a| a.set(true));
        let accent = gpui::Hsla::from(self.accent);
        let name = cx.new(|cx| TextInput::new("", theme::c(0x9a9a9a).into(), accent, cx));
        name.update(cx, |t, cx| t.set_text(req.name.clone(), false, cx));
        cx.subscribe_in(&name, window, |this, _, event: &InputEvent, _window, cx| match event {
            InputEvent::Submit => this.picker_accept(cx),
            InputEvent::Cancel => this.picker_cancel(cx),
            InputEvent::Changed => cx.notify(),
        })
        .detach();
        // Like the system dialog, typing goes to the name box right away.
        let focus = name.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        let filter = req.filter.min(req.filters.len().saturating_sub(1));
        self.picker = Some(Picker { req, name, filter, last_selection: Vec::new() });
        self.apply_picker_filter(cx);
    }

    fn apply_picker_filter(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.picker.as_ref() else { return };
        let list = ListFilter {
            patterns: p.req.filters.get(p.filter).map(|f| patterns(&f.1)).unwrap_or_default(),
            folders_only: p.req.mode == PickMode::Folder,
        };
        LIST_FILTER.with(|f| *f.borrow_mut() = Some(list));
        self.resort(cx);
    }

    /// Picking: a file opened from the list (double click / Enter) is the choice.
    pub(super) fn picker_open_file(&mut self, path: &str, cx: &mut Context<Self>) -> bool {
        let Some(p) = self.picker.as_ref() else { return false };
        if p.req.mode == PickMode::Folder {
            return true;
        }
        let name = file_name(path);
        p.name.update(cx, |t, cx| t.set_text(name, false, cx));
        self.picker_accept(cx);
        true
    }

    /// Keeps the name box in step with the selection, like the system dialog.
    pub(super) fn picker_sync_selection(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.picker.as_ref() else { return };
        let folder = p.req.mode == PickMode::Folder;
        let tab = self.tab();
        let mut picked: Vec<String> = tab.entries.iter().filter(|e| tab.selected.contains(&e.path) && e.is_dir == folder).map(|e| e.name.clone()).collect();
        if picked == p.last_selection {
            return;
        }
        let name = p.name.clone();
        if let Some(p) = self.picker.as_mut() {
            p.last_selection = picked.clone();
        }
        if picked.is_empty() {
            return;
        }
        let multi = self.picker.as_ref().is_some_and(|p| p.req.multi);
        let text = if picked.len() > 1 && multi {
            picked.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(" ")
        } else {
            picked.swap_remove(0)
        };
        name.update(cx, |t, cx| t.set_text(text, false, cx));
    }

    fn picker_finish(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let Some(p) = self.picker.as_ref() else { return };
        let mut out = format!("ok\n{}\n", p.filter + 1);
        for path in &paths {
            out.push_str(path);
            out.push('\n');
        }
        if !p.req.result.is_empty() {
            let _ = std::fs::write(&p.req.result, out);
        }
        release_owner(p.req.owner);
        cx.quit();
    }

    pub(super) fn picker_cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.picker.as_ref() {
            release_owner(p.req.owner);
        }
        cx.quit();
    }

    pub(super) fn picker_accept(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.picker.as_ref() else { return };
        let (mode, multi, owner) = (p.req.mode, p.req.multi, self.hwnd);
        let text = p.name.read(cx).text().to_string();
        let dir = self.tab().path.clone();
        let real_dir = Places::is_real(&dir) && std::path::Path::new(&dir).is_dir();
        let resolve = |name: &str| -> String {
            let n = name.trim().trim_matches('"');
            let path = std::path::Path::new(n);
            if path.is_absolute() || !real_dir {
                n.to_string()
            } else {
                std::path::Path::new(&dir).join(n).to_string_lossy().to_string()
            }
        };
        let names = split_names(&text);
        match mode {
            PickMode::Folder => {
                let tab = self.tab();
                let selected: Vec<String> = tab.entries.iter().filter(|e| e.is_dir && tab.selected.contains(&e.path)).map(|e| e.path.clone()).collect();
                // Like the system dialog: a typed (or selected) folder name is the choice.
                if let Some(name) = names.first() {
                    let path = resolve(name);
                    if std::path::Path::new(&path).is_dir() {
                        return self.picker_finish(vec![path], cx);
                    }
                }
                if let [one] = selected.as_slice() {
                    return self.picker_finish(vec![one.clone()], cx);
                }
                if real_dir {
                    return self.picker_finish(vec![dir], cx);
                }
                self.show_toast("Choose a folder", cx);
            }
            PickMode::Open => {
                if names.is_empty() {
                    return;
                }
                if names.len() == 1 {
                    let path = resolve(&names[0]);
                    if std::path::Path::new(&path).is_dir() {
                        self.picker_clear_name(cx);
                        self.navigate(path, cx);
                        return;
                    }
                }
                let ext = self.picker.as_ref().map(|p| p.req.ext.clone()).unwrap_or_default();
                let mut paths = Vec::new();
                for name in names.iter().take(if multi { usize::MAX } else { 1 }) {
                    let mut path = resolve(name);
                    if !std::path::Path::new(&path).is_file() && !ext.is_empty() && std::path::Path::new(&format!("{path}.{ext}")).is_file() {
                        path = format!("{path}.{ext}");
                    }
                    if !std::path::Path::new(&path).is_file() {
                        self.show_toast(format!("{} was not found", file_name(&path)), cx);
                        return;
                    }
                    paths.push(path);
                }
                self.picker_finish(paths, cx);
            }
            PickMode::Save => {
                let Some(name) = names.first() else { return };
                let mut path = resolve(name);
                if std::path::Path::new(&path).is_dir() {
                    self.picker_clear_name(cx);
                    self.navigate(path, cx);
                    return;
                }
                if std::path::Path::new(&path).extension().is_none() {
                    // The chosen file type's first extension, else the app's default one.
                    let from_filter = self
                        .picker
                        .as_ref()
                        .and_then(|p| p.req.filters.get(p.filter))
                        .and_then(|f| patterns(&f.1).into_iter().find_map(|p| p.strip_prefix("*.").filter(|e| !e.contains(['*', '?'])).map(str::to_string)));
                    let ext = from_filter.or_else(|| self.picker.as_ref().map(|p| p.req.ext.clone()).filter(|e| !e.is_empty()));
                    if let Some(ext) = ext {
                        path = format!("{path}.{ext}");
                    }
                }
                if std::path::Path::new(&path).exists() && !ask_overwrite(owner, &file_name(&path)) {
                    return;
                }
                self.picker_finish(vec![path], cx);
            }
        }
    }

    fn picker_clear_name(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.picker.as_ref() {
            p.name.update(cx, |t, cx| t.set_text("", false, cx));
        }
    }

    fn picker_filter_menu(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.picker.as_ref() else { return };
        let entries = p
            .req
            .filters
            .iter()
            .enumerate()
            .map(|(i, (label, spec))| {
                let text = if label.contains('(') { label.clone() } else { format!("{label} ({spec})") };
                super::menu::item(text, move |this, _, cx| {
                    if let Some(p) = this.picker.as_mut() {
                        p.filter = i;
                    }
                    this.apply_picker_filter(cx);
                })
                .check(i == p.filter)
                .entry()
            })
            .collect();
        let bounds = self.bounds.borrow().get("pick-filter").copied();
        let origin = bounds.map(|b| gpui::point(b.left(), b.bottom() + px(2.))).unwrap_or_default();
        self.open_menu(super::menu::MenuStyle::Plain, entries, origin, Some("pick-filter"), cx);
    }

    /// The bottom bar of the picker: name box, file type, OK / Cancel.
    pub(super) fn render_picker_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.picker_sync_selection(cx);
        let p = self.picker.as_ref()?;
        let accent = self.accent_light;
        let mode = p.req.mode;
        let label = match mode {
            PickMode::Folder => "Folder:",
            _ => "File name:",
        };
        let ok: SharedString = if !p.req.ok_label.is_empty() {
            p.req.ok_label.replace('&', "").into()
        } else {
            match mode {
                PickMode::Open => "Open".into(),
                PickMode::Save => "Save".into(),
                PickMode::Folder => "Select Folder".into(),
            }
        };
        let field = |child: AnyElement| {
            div()
                .flex()
                .items_center()
                .h(px(30.))
                .px(px(9.))
                .rounded(px(4.))
                .border_1()
                .border_color(theme::c(0x404040))
                .bg(theme::pick(0x2d2d2d, 0xffffff))
                .child(child)
        };
        let name_box = field(div().flex_1().min_w_0().child(p.name.clone()).into_any_element()).flex_1().min_w_0();
        let filter = (mode != PickMode::Folder && !p.req.filters.is_empty()).then(|| {
            let (label, spec) = p.req.filters.get(p.filter).cloned().unwrap_or_default();
            let text = if label.contains('(') || spec.is_empty() { label } else { format!("{label} ({spec})") };
            div()
                .id("pick-filter")
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .w(px(240.))
                .h(px(30.))
                .px(px(10.))
                .rounded(px(4.))
                .border_1()
                .border_color(theme::c(0x404040))
                .bg(theme::c(0x373737))
                .hover(|s| s.bg(theme::c(0x3c3c3c)))
                .cursor_pointer()
                .child(super::menu::tracker(&self.bounds, "pick-filter"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|this, _, _, cx| this.picker_filter_menu(cx)))
                .child(div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(text))
                .child(gpui::svg().path(super::assets::COMBO_CHEVRON).size(px(12.)).flex_none().text_color(theme::c(0xcfcfcf)))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(10.))
                .px(px(16.))
                .pt(px(12.))
                .pb(px(14.))
                .bg(theme::c(0x202020))
                .border_t_1()
                .border_color(theme::c(0x2b2b2b))
                .text_size(px(12.))
                .text_color(theme::c(0xffffff))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(div().w(px(70.)).flex_none().flex().justify_end().child(label))
                        .child(name_box)
                        .when_some(filter, |el, f| el.child(f)),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(dialog_button("pick-ok", ok, Some(accent), true).on_click(cx.listener(|this, _, _, cx| this.picker_accept(cx))))
                        .child(dialog_button("pick-cancel", "Cancel", None, true).on_click(cx.listener(|this, _, _, cx| this.picker_cancel(cx)))),
                )
                .into_any_element(),
        )
    }
}

/// Like a real modal dialog: give the owner back its input and activation *before* our window
/// goes away. Otherwise Windows activates some other app while the owner is still disabled and
/// the owner (a browser, say) drops behind it as if minimized.
/// Re-enables the asking app's window and makes it the active one again, before the picker
/// window closes (every way of closing it: Open / Save, Cancel, Esc, X, Alt+F4).
pub(super) fn release_owner(owner: isize) {
    if owner == 0 {
        return;
    }
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, GetWindowThreadProcessId, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE};
    let owner = HWND(owner as *mut _);
    unsafe {
        // The asking app may bring itself forward too (its DLL side does after we exit).
        let mut pid = 0u32;
        GetWindowThreadProcessId(owner, Some(&mut pid));
        if pid != 0 {
            let _ = AllowSetForegroundWindow(pid);
        }
        let _ = EnableWindow(owner, true);
        if IsIconic(owner).as_bool() {
            let _ = ShowWindow(owner, SW_RESTORE);
        }
        let _ = SetForegroundWindow(owner);
    }
}

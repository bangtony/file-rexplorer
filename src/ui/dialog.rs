use std::time::Duration;

use gpui::{div, prelude::*, px, Animation, AnimationExt, AnyElement, Context, Entity, Focusable, MouseButton, Window};

use super::theme;
use super::anim;
use super::explorer::Explorer;
use super::icon_data as ic;
use super::model::{known_prop_label, ColId, BIN_BUILTIN_COLUMNS, BUILTIN_COLUMNS};
use super::text_input::{InputEvent, TextInput};

pub struct ChooseItem {
    pub col: ColId,
    pub label: String,
    pub checked: bool,
    pub width: f32,
}

const DIALOG_CLOSE_MS: u64 = 150;

pub enum Dialog {
    ChooseDetails { items: Vec<ChooseItem>, sel: usize, width: Entity<TextInput> },
    /// `fm` / `dlg`: default file manager and Open/Save dialogs (chosen), `fm0` / `dlg0`: as
    /// registered when the dialog opened.
    Options { pending: String, theme: String, anims: bool, fm: bool, dlg: bool, fm0: bool, dlg0: bool },
    /// "Update available" prompt (its state lives in the `update::Updater` global).
    Update,
    /// Copy / move conflict question (its state lives in `Explorer::transfer`).
    Transfer,
    /// Shift+Delete: "Are you sure you want to permanently delete…?"
    ConfirmDelete { paths: Vec<String> },
}

const START_PAGES: [&str; 2] = [super::places::HOME, super::places::THIS_PC];
const THEMES: [&str; 3] = ["Use system setting", "Dark", "Light"];

/// Entrance animations of folder contents (rows, cards, drives) on navigation. On by default.
pub fn folder_animations() -> bool {
    super::prefs::bool("folderAnimations", true)
}

fn current_theme() -> String {
    match super::prefs::raw("theme").as_deref() {
        Some("light") => "Light".into(),
        Some("dark") => "Dark".into(),
        _ => "Use system setting".into(),
    }
}

pub fn dialog_button(id: &'static str, label: impl Into<gpui::SharedString>, accent: Option<gpui::Rgba>, enabled: bool) -> gpui::Stateful<gpui::Div> {
    let label: gpui::SharedString = label.into();
    let el = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(80.))
        .h(px(32.))
        .px(px(12.))
        .rounded(px(4.))
        .border_1()
        .text_size(px(14.))
        .child(label);
    let el = if enabled { el.cursor_pointer() } else { el };
    match (accent, enabled) {
        (Some(a), _) => el.bg(a).border_color(a).text_color(theme::c(0x000000)).hover(move |s| s.opacity(0.9)).active(|s| s.opacity(0.8).text_color(theme::c(0x1f1f1f))),
        (None, true) => el.bg(theme::c(0x373737)).border_color(theme::c(0x404040)).text_color(theme::c(0xffffff)).hover(|s| s.bg(theme::c(0x3c3c3c))).active(|s| s.bg(theme::pick(0x333333, 0xf5f5f5)).text_color(theme::c(0xcfcfcf))),
        (None, false) => el.bg(theme::pick(0x333333, 0xf5f5f5)).border_color(theme::c(0x3a3a3a)).text_color(theme::c(0x787878)),
    }
}

impl Explorer {
    pub(super) fn open_choose_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.prop_columns.is_none() {
            self.prop_columns = Some(crate::win32::columns::list_columns());
        }
        let mut items: Vec<ChooseItem> = Vec::new();
        let push = |col: ColId, label: String, checked: bool, width: f32, items: &mut Vec<ChooseItem>| {
            if !items.iter().any(|i| i.col == col) {
                items.push(ChooseItem { col, label, checked, width });
            }
        };
        for c in self.columns.clone() {
            let label = self.column_title(&c);
            let w = self.col_width(&c);
            push(c, label, true, w, &mut items);
        }
        let builtin: &[ColId] = if self.tab().path == super::places::RECYCLE_BIN { &BIN_BUILTIN_COLUMNS } else { &BUILTIN_COLUMNS };
        let mut rest: Vec<(ColId, String, f32)> = builtin.iter().map(|c| (c.clone(), self.column_title(c), self.col_width(c))).collect();
        for p in self.prop_columns.clone().unwrap_or_default() {
            if matches!(p.key.as_str(), "System.ItemNameDisplay" | "System.DateModified" | "System.ItemTypeText" | "System.Size" | "System.DateCreated" | "System.Recycle.DeletedFrom" | "System.Recycle.DateDeleted") {
                continue;
            }
            self.col_labels.entry(p.key.clone()).or_insert_with(|| known_prop_label(&p.key).map(str::to_string).unwrap_or(p.label.clone()));
            let col = ColId::Prop(p.key.clone());
            let w = self.col_widths.get(&col).copied().unwrap_or(p.width as f32);
            rest.push((col, self.col_labels[&p.key].clone(), w));
        }
        rest.sort_by_key(|(_, l, _)| l.to_lowercase());
        for (c, l, w) in rest {
            push(c, l, false, w, &mut items);
        }
        let width = cx.new(|cx| TextInput::new("", theme::c(0x9a9a9a).into(), self.accent.into(), cx));
        let w0 = items.first().map(|i| i.width).unwrap_or(0.);
        width.update(cx, |t, cx| t.set_text(format!("{}", w0.round()), false, cx));
        cx.subscribe_in(&width, window, |this, input, event: &InputEvent, window, cx| match event {
            InputEvent::Changed => {
                let text = input.read(cx).text().to_string();
                if let (Some(Dialog::ChooseDetails { items, sel, .. }), Ok(v)) = (this.dialog.as_mut(), text.trim().parse::<f32>()) {
                    if let Some(it) = items.get_mut(*sel) {
                        it.width = v;
                    }
                }
            }
            InputEvent::Submit => this.commit_choose_details(window, cx),
            InputEvent::Cancel => this.close_dialog(window, cx),
        })
        .detach();
        self.close_menu(cx);
        self.dialog_closing = None;
        self.dialog = Some(Dialog::ChooseDetails { items, sel: 0, width });
        self.dialog_generation += 1;
        window.focus(&self.dialog_focus, cx);
        cx.notify();
    }

    pub(super) fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.begin_dialog_close(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Moves the open dialog to `dialog_closing`, where it fades out (like a WinUI ContentDialog).
    pub(super) fn begin_dialog_close(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else { return };
        self.dialog_closing = Some(dialog);
        self.dialog_generation += 1;
        let generation = self.dialog_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(DIALOG_CLOSE_MS)).await;
            let _ = this.update(cx, |this, cx| {
                if this.dialog_generation == generation && this.dialog_closing.is_some() {
                    this.dialog_closing = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn commit_choose_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::ChooseDetails { items, .. }) = self.dialog.as_ref() else { return };
        let items: Vec<(ColId, bool, f32)> = items.iter().map(|i| (i.col.clone(), i.checked, i.width)).collect();
        self.begin_dialog_close(cx);
        let order: Vec<ColId> = items.iter().filter(|i| i.1).map(|i| i.0.clone()).collect();
        for (col, checked, width) in &items {
            if *checked {
                self.col_widths.insert(col.clone(), width.round().clamp(30., 1000.));
            }
        }
        self.columns = order;
        if !self.sort_candidates().contains(&self.tabs[self.active].sort) {
            let tab = self.tab_mut();
            tab.sort = ColId::Name;
            tab.asc = true;
        }
        self.ensure_props_all(cx);
        self.resort(cx);
        window.focus(&self.focus, cx);
    }

    fn choose_select(&mut self, index: usize, toggle: bool, cx: &mut Context<Self>) {
        let Some(Dialog::ChooseDetails { items, sel, width }) = self.dialog.as_mut() else { return };
        if index >= items.len() {
            return;
        }
        *sel = index;
        if toggle && items[index].col != ColId::Name {
            items[index].checked = !items[index].checked;
        }
        let w = items[index].width;
        let width = width.clone();
        width.update(cx, |t, cx| t.set_text(format!("{}", w.round()), false, cx));
        cx.notify();
    }

    fn choose_move(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(Dialog::ChooseDetails { items, sel, .. }) = self.dialog.as_mut() else { return };
        let to = *sel as isize + delta;
        if to < 0 || to as usize >= items.len() {
            return;
        }
        items.swap(*sel, to as usize);
        *sel = to as usize;
        cx.notify();
    }

    fn choose_set(&mut self, checked: bool, cx: &mut Context<Self>) {
        let Some(Dialog::ChooseDetails { items, sel, .. }) = self.dialog.as_mut() else { return };
        if let Some(it) = items.get_mut(*sel) {
            if it.col != ColId::Name {
                it.checked = checked;
            }
        }
        cx.notify();
    }

    pub(super) fn open_options_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.is_some() {
            return;
        }
        self.close_menu(cx);
        self.hide_tip(cx);
        let fm0 = crate::win32::integration::default_manager_enabled();
        let dlg0 = crate::win32::integration::dialogs_enabled();
        self.dialog_closing = None;
        self.dialog = Some(Dialog::Options { pending: super::start_page(), theme: current_theme(), anims: folder_animations(), fm: fm0, dlg: dlg0, fm0, dlg0 });
        self.dialog_generation += 1;
        window.focus(&self.dialog_focus, cx);
        cx.notify();
    }

    fn apply_options(&mut self, cx: &mut Context<Self>) {
        let mut error = None;
        if let Some(Dialog::Options { pending, theme, anims, fm, dlg, fm0, dlg0 }) = self.dialog.as_mut() {
            if *anims != folder_animations() {
                super::prefs::set_json("folderAnimations", &serde_json::Value::Bool(*anims));
            }
            if *fm != *fm0 {
                match crate::win32::integration::set_default_manager(*fm) {
                    Ok(()) => *fm0 = *fm,
                    Err(e) => error = Some(e),
                }
                // Apps running as administrator only see machine-wide associations: those need
                // an administrator prompt (on its own thread, the window keeps working).
                let on = *fm;
                if crate::win32::machine::enabled() != on {
                    std::thread::spawn(move || {
                        let _ = crate::win32::machine::request(on);
                    });
                }
            }
            if *dlg != *dlg0 {
                match crate::win32::integration::set_dialogs(*dlg) {
                    Ok(()) => *dlg0 = *dlg,
                    Err(e) => error = Some(e),
                }
            }
            let (pending, theme) = (pending.clone(), theme.clone());
            let (pending, theme) = (&pending, &theme);
            if START_PAGES.contains(&pending.as_str()) {
                super::prefs::set_raw("startPage", pending.clone());
            }
            let setting = match theme.as_str() {
                "Light" => "light",
                "Dark" => "dark",
                _ => "system",
            };
            super::prefs::set_raw("theme", setting.to_string());
            // Same registry key in every window; all windows of this process repaint right away.
            let light = theme::resolve(Some(setting));
            if light != theme::is_light() {
                theme::set_light(light);
                cx.refresh_windows();
            }
        }
        if let Some(e) = error {
            self.show_toast(e, cx);
        }
        cx.notify();
    }

    fn options_combo_menu(&mut self, which: &'static str, cx: &mut Context<Self>) {
        let Some(Dialog::Options { pending, theme, .. }) = self.dialog.as_ref() else { return };
        let (choices, current): (&[&str], String) = if which == "opt-theme" { (&THEMES, theme.clone()) } else { (&START_PAGES, pending.clone()) };
        let entries = choices
            .iter()
            .map(|value| {
                let checked = current == *value;
                let value = value.to_string();
                super::menu::item(value.clone(), move |this, _, cx| {
                    if let Some(Dialog::Options { pending, theme, .. }) = this.dialog.as_mut() {
                        if which == "opt-theme" {
                            *theme = value.clone();
                        } else {
                            *pending = value.clone();
                        }
                    }
                    cx.notify();
                })
                .check(checked)
                .entry()
            })
            .collect();
        let bounds = self.bounds.borrow().get(which).copied();
        let origin = bounds.map(|b| gpui::point(b.left(), b.bottom() + px(2.))).unwrap_or_default();
        self.open_menu(super::menu::MenuStyle::Plain, entries, origin, Some(which), cx);
    }

    fn options_combo(&mut self, which: &'static str, value: String, cx: &mut Context<Self>) -> AnyElement {
        let combo_open = self.menu.as_ref().and_then(|m| m.anchor.as_deref()) == Some(which);
        div()
            .id(which)
            .cursor_pointer()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(10.))
            .min_w(px(128.))
            .h(px(32.))
            .px(px(11.))
            .rounded(px(4.))
            .border_1()
            .border_color(theme::c(0x404040))
            .bg(if combo_open { theme::pick(0x333333, 0xf5f5f5) } else { theme::c(0x373737) })
            .hover(|s| s.bg(theme::c(0x3c3c3c)))
            .active(|s| s.bg(theme::pick(0x333333, 0xf5f5f5)).text_color(theme::c(0xcfcfcf)))
            .child(super::menu::tracker(&self.bounds, which))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                let reopen = this.menu.as_ref().and_then(|m| m.anchor.as_deref()) != Some(which);
                this.close_menu(cx);
                if reopen {
                    this.options_combo_menu(which, cx);
                }
            }))
            .child(value)
            .child(gpui::svg().path(super::assets::COMBO_CHEVRON).size(px(12.)).flex_none().text_color(theme::c(0xcfcfcf)))
            .into_any_element()
    }

    /// Windows 11 toggle switch ("On"/"Off" label, 40×20 pill).
    fn options_toggle(&mut self, id: &'static str, on: bool, cx: &mut Context<Self>) -> AnyElement {
        let accent = self.accent_light;
        let pill = div()
            .relative()
            .flex_none()
            .w(px(40.))
            .h(px(20.))
            .rounded(px(10.))
            .border_1()
            .when(on, |el| el.bg(accent).border_color(accent))
            .when(!on, |el| el.bg(theme::pick(0x272727, 0xf6f6f6)).border_color(theme::c(0xcfcfcf)))
            .child(
                div()
                    .absolute()
                    .top(px(4.))
                    .left(px(if on { 23. } else { 4. }))
                    .size(px(10.))
                    .rounded(px(5.))
                    .bg(if on { theme::c(0x000000) } else { theme::c(0xcfcfcf) }),
            );
        div()
            .id(id)
            .cursor_pointer()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.close_menu(cx);
                if let Some(Dialog::Options { anims, fm, dlg, .. }) = this.dialog.as_mut() {
                    let flag = match id {
                        "opt-default-fm" => fm,
                        "opt-dialogs" => dlg,
                        _ => anims,
                    };
                    *flag = !*flag;
                }
                cx.notify();
            }))
            .child(div().text_size(px(14.)).child(if on { "On" } else { "Off" }))
            .child(pill)
            .into_any_element()
    }

    fn options_card(label: impl Into<gpui::SharedString>, desc: impl Into<gpui::SharedString>, combo: AnyElement) -> impl IntoElement {
        let (label, desc): (gpui::SharedString, gpui::SharedString) = (label.into(), desc.into());
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .min_h(px(66.))
            .pt(px(12.))
            .pb(px(12.))
            .pr(px(14.))
            .pl(px(16.))
            .bg(theme::pick(0x323232, 0xfbfbfb))
            .border_1()
            .border_color(theme::c(0x262626))
            .rounded(px(6.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(div().line_height(px(20.)).child(label))
                    .child(div().text_size(px(12.)).line_height(px(16.)).text_color(theme::c(0xcfcfcf)).child(desc)),
            )
            .child(combo)
    }

    pub(super) fn dialog_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if matches!(self.dialog, Some(Dialog::Transfer)) {
            return self.transfer_key(key, cx);
        }
        if matches!(self.dialog, Some(Dialog::ConfirmDelete { .. })) {
            match key {
                "escape" => self.close_dialog(window, cx),
                "enter" => self.confirm_delete_yes(window, cx),
                _ => return false,
            }
            return true;
        }
        if matches!(self.dialog, Some(Dialog::Update)) {
            match key {
                "escape" => self.update_later(window, cx),
                "enter" => super::update::install(cx),
                _ => return false,
            }
            return true;
        }
        if matches!(self.dialog, Some(Dialog::Options { .. })) {
            match key {
                "escape" if self.menu.is_some() => self.close_menu(cx),
                "escape" => self.close_dialog(window, cx),
                "enter" if self.menu.is_none() => {
                    self.apply_options(cx);
                    self.close_dialog(window, cx);
                }
                _ => return false,
            }
            return true;
        }
        let Some(Dialog::ChooseDetails { items, sel, .. }) = self.dialog.as_ref() else { return false };
        let (n, s) = (items.len(), *sel);
        match key {
            "escape" => self.close_dialog(window, cx),
            "enter" => self.commit_choose_details(window, cx),
            "down" => self.choose_select((s + 1).min(n.saturating_sub(1)), false, cx),
            "up" => self.choose_select(s.saturating_sub(1), false, cx),
            "home" => self.choose_select(0, false, cx),
            "end" => self.choose_select(n.saturating_sub(1), false, cx),
            "space" => self.choose_select(s, true, cx),
            _ => return false,
        }
        true
    }

    fn render_choose_details(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(Dialog::ChooseDetails { items, sel, width }) = self.dialog.as_ref() else { return div().into_any_element() };
        let sel = *sel;
        let accent = self.accent_light;
        let rows: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(i, it)| {
                let locked = it.col == ColId::Name;
                div()
                    .id(("cd-row", i))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .h(px(24.))
                    .px(px(8.))
                    .whitespace_nowrap()
                    .when(i == sel, |el| el.bg(theme::c(0x3d3d3d)))
                    .when(i != sel, |el| el.hover(|s| s.bg(theme::c(0x2d2d2d))))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.choose_select(i, false, cx);
                    }))
                    .child(
                        div()
                            .id(("cd-check", i))
                            .cursor_pointer()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(16.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(if it.checked { accent } else { theme::c(0x9a9a9a) })
                            .when(it.checked, |el| el.bg(accent).child(ic::MENU_CHECK.render_wh(11., 9., theme::c(0x000000).into(), theme::c(0x000000).into())))
                            .when(locked, |el| el.opacity(0.55))
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.choose_select(i, true, cx);
                            })),
                    )
                    .child(div().overflow_hidden().text_ellipsis().child(it.label.clone()))
                    .into_any_element()
            })
            .collect();
        let cur = items.get(sel);
        let can_up = sel > 0;
        let can_down = sel + 1 < items.len();
        let can_show = cur.is_some_and(|c| !c.checked);
        let can_hide = cur.is_some_and(|c| c.checked && c.col != ColId::Name);
        let side = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .w(px(104.))
            .flex_none()
            .child(dialog_button("cd-up", "Move Up", None, can_up).w_full().min_w_0().when(can_up, |el| el.on_click(cx.listener(|this, _, _, cx| this.choose_move(-1, cx)))))
            .child(dialog_button("cd-down", "Move Down", None, can_down).w_full().min_w_0().when(can_down, |el| el.on_click(cx.listener(|this, _, _, cx| this.choose_move(1, cx)))))
            .child(dialog_button("cd-show", "Show", None, can_show).w_full().min_w_0().when(can_show, |el| el.on_click(cx.listener(|this, _, _, cx| this.choose_set(true, cx)))))
            .child(dialog_button("cd-hide", "Hide", None, can_hide).w_full().min_w_0().when(can_hide, |el| el.on_click(cx.listener(|this, _, _, cx| this.choose_set(false, cx)))));
        let width_focus = width.read(cx).focus_handle(cx);
        let width_entity = width.clone();
        let body = div()
            .flex()
            .flex_col()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(22.))
            .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(28.)).mb(px(18.)).child("Choose Details"))
            .child(div().mb(px(14.)).text_color(theme::c(0xe4e4e4)).child("Select the details you want to display for the items in this folder."))
            .child(div().mb(px(6.)).child("Details:"))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(div().id("cd-list").flex().flex_col().flex_1().h(px(300.)).py(px(2.)).bg(theme::pick(0x202020, 0xffffff)).border_1().border_color(theme::c(0x3a3a3a)).rounded(px(4.)).overflow_y_scroll().children(rows))
                    .child(side),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .mt(px(16.))
                    .child("Width of selected column (in pixels):")
                    .child(
                        div()
                            .id("cd-width")
                            .relative()
                            .flex()
                            .items_center()
                            .w(px(72.))
                            .h(px(32.))
                            .px(px(10.))
                            .bg(theme::pick(0x2d2d2d, 0xffffff))
                            .border_1()
                            .border_color(theme::c(0x3a3a3a))
                            .rounded(px(4.))
                            .overflow_hidden()
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                cx.stop_propagation();
                                window.focus(&width_focus, cx);
                            })
                            .child(width_entity)
                            .child(div().absolute().left_0().right_0().bottom_0().h(px(1.)).bg(theme::c(0x8a8a8a))),
                    ),
            );
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .p(px(24.))
            .bg(theme::c(0x202020))
            .border_t_1()
            .border_color(theme::c(0x1c1c1c))
            .child(dialog_button("cd-ok", "OK", Some(accent), true).on_click(cx.listener(|this, _, window, cx| this.commit_choose_details(window, cx))))
            .child(dialog_button("cd-cancel", "Cancel", None, true).on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))));
        div()
            .id("choose-details")
            .flex()
            .flex_col()
            .w(px(440.))
            .bg(theme::pick(0x2b2b2b, 0xffffff))
            .border_1()
            .border_color(theme::c(0x3a3a3a))
            .rounded(px(8.))
            .overflow_hidden()
            .text_size(px(14.))
            .text_color(theme::c(0xffffff))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(body)
            .child(footer)
            .into_any_element()
    }

    fn render_options(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(Dialog::Options { pending, theme: theme_choice, anims, fm, dlg, fm0, dlg0 }) = self.dialog.as_ref() else { return div().into_any_element() };
        let (pending, theme_choice, anims, fm, dlg, fm0, dlg0) = (pending.clone(), theme_choice.clone(), *anims, *fm, *dlg, *fm0, *dlg0);
        let saved = super::start_page();
        let accent = self.accent_light;
        let start_combo = self.options_combo("opt-start-page", pending.clone(), cx);
        let theme_combo = self.options_combo("opt-theme", theme_choice.clone(), cx);
        let anims_toggle = self.options_toggle("opt-anims", anims, cx);
        let fm_toggle = self.options_toggle("opt-default-fm", fm, cx);
        let dlg_toggle = self.options_toggle("opt-dialogs", dlg, cx);
        let (update_desc, update_control) = self.update_card(cx);
        let body = div()
            .id("options-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(22.))
            .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(28.)).mb(px(18.)).child("Options"))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).mb(px(8.)).child("General"))
            .child(Self::options_card("Open File Rexplorer to", "Page shown in new windows and tabs", start_combo))
            .child(div().h(px(4.)))
            .child(Self::options_card("App theme", "Dark, light, or follow Windows", theme_combo))
            .child(div().h(px(4.)))
            .child(Self::options_card("Folder animations", "Files and folders appear with an animation", anims_toggle))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).mt(px(18.)).mb(px(8.)).child("Windows"))
            .child(Self::options_card("Default file manager", "Folders, drives and Win+E open here", fm_toggle))
            .child(div().h(px(4.)))
            .child(Self::options_card("Open and Save dialogs", "Other apps pick files and folders here", dlg_toggle))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).mt(px(18.)).mb(px(8.)).child("Updates"))
            .child(Self::options_card("File Rexplorer updates", update_desc, update_control));
        let can_apply = pending != saved || theme_choice != current_theme() || anims != folder_animations() || fm != fm0 || dlg != dlg0;
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .p(px(24.))
            .bg(theme::c(0x202020))
            .border_t_1()
            .border_color(theme::c(0x1c1c1c))
            .child(div().text_size(px(12.)).text_color(theme::c(0xa0a0a0)).child(format!("Version {}", crate::win32::update::current_version())))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(dialog_button("opt-ok", "OK", Some(accent), true).on_click(cx.listener(|this, _, window, cx| {
                        this.apply_options(cx);
                        this.close_dialog(window, cx);
                    })))
                    .child(dialog_button("opt-cancel", "Cancel", None, true).on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))))
                    .child(dialog_button("opt-apply", "Apply", None, can_apply).when(can_apply, |el| el.on_click(cx.listener(|this, _, _, cx| this.apply_options(cx))))),
            );
        div()
            .id("options-dialog")
            .flex()
            .flex_col()
            .w(px(460.))
            .max_h(gpui::relative(0.94))
            .bg(theme::pick(0x2b2b2b, 0xffffff))
            .border_1()
            .border_color(theme::c(0x3a3a3a))
            .rounded(px(8.))
            .overflow_hidden()
            .text_size(px(14.))
            .text_color(theme::c(0xffffff))
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.close_menu(cx);
            }))
            .child(body)
            .child(footer)
            .into_any_element()
    }

    /// Shows the "Update available" prompt here, unless this window already has a dialog open.
    pub(super) fn open_update_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dialog.is_some() || super::picker::active() {
            return false;
        }
        self.close_menu(cx);
        self.hide_tip(cx);
        self.dialog_closing = None;
        self.dialog = Some(Dialog::Update);
        self.dialog_generation += 1;
        window.focus(&self.dialog_focus, cx);
        cx.notify();
        true
    }

    fn update_later(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if super::update::busy(&super::update::state(cx)) {
            return;
        }
        super::update::snooze(super::update::LATER_MS);
        self.close_dialog(window, cx);
    }

    /// WinUI ProgressBar: 1 px track with a 3 px rounded accent fill, `width` px wide.
    pub(super) fn progress_bar(&self, pct: u32, width: Option<f32>) -> gpui::Div {
        let accent = self.accent_light;
        let k = pct.min(100) as f32 / 100.0;
        let bar = div().relative().h(px(3.)).flex().items_center();
        let bar = match width {
            Some(w) => bar.w(px(w)).flex_none(),
            None => bar.w_full(),
        };
        bar.child(div().w_full().h(px(1.)).bg(theme::c(0x8a8a8a)))
            .child(div().absolute().top_0().left_0().h(px(3.)).w(gpui::relative(k)).rounded(px(1.5)).bg(accent))
    }

    /// Compact progress for the Options card: bar + percentage.
    fn update_progress(&self, pct: u32) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .child(self.progress_bar(pct, Some(120.)))
            .child(div().w(px(34.)).text_size(px(13.)).text_color(theme::c(0xcfcfcf)).child(format!("{pct}%")))
            .into_any_element()
    }

    /// Options → Updates: status text and its control (Check for updates / Install / progress).
    fn update_card(&mut self, cx: &mut Context<Self>) -> (String, AnyElement) {
        use super::update::State;
        let accent = self.accent_light;
        let check = |label: &'static str, enabled: bool, cx: &mut Context<Self>| {
            dialog_button("opt-update", label, None, enabled)
                .flex_none()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .when(enabled, |el| el.on_click(cx.listener(|_, _, _, cx| super::update::check(cx, true))))
                .into_any_element()
        };
        match super::update::state(cx) {
            State::Idle => ("Get the latest version from GitHub".into(), check("Check for updates", true, cx)),
            State::Checking => ("Checking for updates…".into(), check("Check for updates", false, cx)),
            State::UpToDate => ("You're up to date".into(), check("Check for updates", true, cx)),
            State::Failed(e) => (e, check("Check for updates", true, cx)),
            State::Available(r) => (
                format!("Version {} is available", r.version),
                dialog_button("opt-update", "Install", Some(accent), true)
                    .flex_none()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|_, _, _, cx| super::update::install(cx)))
                    .into_any_element(),
            ),
            State::Downloading { version, pct } => (format!("Downloading version {version}…"), self.update_progress(pct)),
            State::Installing { version } => (format!("Installing version {version}, File Rexplorer will restart"), self.update_progress(100)),
        }
    }

    fn render_update(&mut self, cx: &mut Context<Self>) -> AnyElement {
        use super::update::State;
        let accent = self.accent_light;
        let state = super::update::state(cx);
        let current = crate::win32::update::current_version();
        let panel = div()
            .id("update-dialog")
            .flex()
            .flex_col()
            .w(px(460.))
            .bg(theme::pick(0x2b2b2b, 0xffffff))
            .border_1()
            .border_color(theme::c(0x3a3a3a))
            .rounded(px(8.))
            .overflow_hidden()
            .text_size(px(14.))
            .text_color(theme::c(0xffffff))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let title = |t: &'static str| div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(28.)).child(t);
        // While it downloads / installs: no buttons, just what is happening and how far it got.
        if let State::Downloading { .. } | State::Installing { .. } = &state {
            let (line, pct) = match &state {
                State::Downloading { version, pct } if *pct == 0 => (format!("Connecting to download {version}…"), 0),
                State::Downloading { version, pct } => (format!("Downloading version {version}"), *pct),
                State::Installing { version } => (format!("Installing version {version}"), 100),
                _ => unreachable!(),
            };
            return panel
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .px(px(24.))
                        .pt(px(24.))
                        .pb(px(28.))
                        .child(title("Updating File Rexplorer"))
                        .child(
                            div()
                                .mt(px(16.))
                                .flex()
                                .justify_between()
                                .items_center()
                                .line_height(px(20.))
                                .child(line)
                                .child(div().text_color(theme::c(0xcfcfcf)).child(format!("{pct}%"))),
                        )
                        .child(div().mt(px(10.)).child(self.progress_bar(pct, None)))
                        .child(div().mt(px(14.)).text_size(px(12.)).line_height(px(16.)).text_color(theme::c(0xa0a0a0)).child("File Rexplorer will close and open again when the update is installed.")),
                )
                .into_any_element();
        }
        let text = match &state {
            State::Available(r) => format!("File Rexplorer {} is available. You have {current}. Install it now? File Rexplorer will close, update and open again.", r.version),
            State::Failed(e) => format!("The update could not be installed. {e}"),
            _ => "File Rexplorer is up to date.".into(),
        };
        let can_install = matches!(state, State::Available(_));
        let body = div()
            .flex()
            .flex_col()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(24.))
            .child(title(if matches!(state, State::Failed(_)) { "Update failed" } else { "Update available" }).mb(px(12.)))
            .child(div().line_height(px(20.)).child(text));
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .p(px(24.))
            .bg(theme::c(0x202020))
            .border_t_1()
            .border_color(theme::c(0x1c1c1c))
            .when(can_install, |el| el.child(dialog_button("upd-install", "Install", Some(accent), true).on_click(cx.listener(|_, _, _, cx| super::update::install(cx)))))
            .child(dialog_button("upd-later", "Later", None, true).on_click(cx.listener(|this, _, window, cx| this.update_later(window, cx))))
            .child(dialog_button("upd-cancel", "Cancel", None, true).on_click(cx.listener(|this, _, window, cx| {
                super::update::snooze(super::update::CANCEL_MS);
                this.close_dialog(window, cx);
            })));
        panel.child(body).child(footer).into_any_element()
    }

    pub(super) fn render_dialog(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.dialog.is_none() {
            // Fade-out: draw the closed dialog once more, with a cover that takes all input.
            self.dialog = self.dialog_closing.take();
            let panel = match self.dialog.as_ref()? {
                Dialog::ChooseDetails { .. } => self.render_choose_details(cx),
                Dialog::Options { .. } => self.render_options(cx),
                Dialog::Update => self.render_update(cx),
                Dialog::Transfer => self.render_transfer_dialog(cx),
                Dialog::ConfirmDelete { .. } => self.render_confirm_delete(cx),
            };
            self.dialog_closing = self.dialog.take();
            return Some(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(theme::ca(0x0000004d))
                    .child(panel)
                    .child(div().id("dialog-closing-cover").absolute().top_0().left_0().size_full().occlude())
                    .with_animation(
                        ("dialog-close", self.dialog_generation),
                        Animation::new(Duration::from_millis(DIALOG_CLOSE_MS)).with_easing(anim::css_bezier(0.4, 0.0, 1.0, 1.0)),
                        |el, t| el.opacity(1. - t),
                    )
                    .into_any_element(),
            );
        }
        let panel = match self.dialog.as_ref()? {
            Dialog::ChooseDetails { .. } => self.render_choose_details(cx),
            Dialog::Options { .. } => self.render_options(cx),
            Dialog::Update => self.render_update(cx),
            Dialog::Transfer => self.render_transfer_dialog(cx),
            Dialog::ConfirmDelete { .. } => self.render_confirm_delete(cx),
        };
        let generation = self.dialog_generation;
        Some(
            div()
                .id("dialog-overlay")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::ca(0x0000004d))
                .occlude()
                .key_context("Dialog")
                .track_focus(&self.dialog_focus)
                .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| {
                    let text_focused = matches!(&this.dialog, Some(Dialog::ChooseDetails { width, .. }) if width.read(cx).focus_handle(cx).is_focused(window));
                    if !text_focused && this.dialog_key(e.keystroke.key.as_str(), window, cx) {
                        cx.stop_propagation();
                    }
                }))
                .child(panel)
                .with_animation(("dialog-anim", generation), Animation::new(Duration::from_millis(200)).with_easing(anim::fluent_decelerate()), |el, t| el.opacity(t))
                .into_any_element(),
        )
    }
}

impl Explorer {
    pub(super) fn confirm_permanent_delete(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        self.close_menu(cx);
        self.hide_tip(cx);
        self.dialog_closing = None;
        self.dialog = Some(Dialog::ConfirmDelete { paths });
        self.dialog_generation += 1;
        self.focus_dialog = true;
        cx.notify();
    }

    fn confirm_delete_yes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::ConfirmDelete { paths }) = self.dialog.as_ref() else { return };
        let paths = paths.clone();
        self.close_dialog(window, cx);
        let task = cx.background_executor().spawn(async move { crate::win32::shell::delete_paths(&paths, true) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = result {
                    this.show_toast(e, cx);
                }
                this.tab_mut().selected.clear();
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn render_confirm_delete(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(Dialog::ConfirmDelete { paths }) = self.dialog.as_ref() else { return div().into_any_element() };
        let accent = self.accent_light;
        let n = paths.len();
        let first = paths.first().cloned().unwrap_or_default();
        let is_dir = std::path::Path::new(&first).is_dir();
        let (title, text) = if n == 1 {
            (if is_dir { "Delete Folder" } else { "Delete File" }, format!("Are you sure you want to permanently delete this {}?", if is_dir { "folder" } else { "file" }))
        } else {
            ("Delete Multiple Items", format!("Are you sure you want to permanently delete these {n} items?"))
        };
        let name = std::path::Path::new(&first).file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let icon = (n == 1).then(|| super::icons::shell_image(cx, &first, is_dir, super::icons::Kind::Large)).flatten();
        let panel = div()
            .id("confirm-delete")
            .flex()
            .flex_col()
            .w(px(460.))
            .bg(theme::pick(0x2b2b2b, 0xffffff))
            .border_1()
            .border_color(theme::c(0x3a3a3a))
            .rounded(px(8.))
            .overflow_hidden()
            .text_size(px(14.))
            .text_color(theme::c(0xffffff))
            .font_family(theme::FONT_WINUI)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let body = div()
            .flex()
            .flex_col()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(20.))
            .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(28.)).child(title))
            .child(div().mt(px(12.)).line_height(px(20.)).child(text))
            .child(div().mt(px(4.)).line_height(px(20.)).text_color(theme::c(0xcfcfcf)).child("This can't be undone."))
            .when(n == 1, |el| {
                el.child(
                    div()
                        .mt(px(16.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .p(px(12.))
                        .rounded(px(8.))
                        .bg(theme::c(0x323232))
                        .border_1()
                        .border_color(theme::c(0x3a3a3a))
                        .child(match icon {
                            Some(image) => gpui::img(image).size(px(32.)).flex_none().into_any_element(),
                            None => div().flex_none().size(px(32.)).into_any_element(),
                        })
                        .child(div().flex_1().min_w_0().font_weight(gpui::FontWeight::SEMIBOLD).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name)),
                )
            });
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .p(px(24.))
            .bg(theme::c(0x202020))
            .border_t_1()
            .border_color(theme::c(0x1c1c1c))
            .child(dialog_button("del-yes", "Yes", Some(accent), true).on_click(cx.listener(|this, _, window, cx| this.confirm_delete_yes(window, cx))))
            .child(dialog_button("del-no", "No", None, true).on_click(cx.listener(|this, _, window, cx| this.close_dialog(window, cx))));
        panel.child(body).child(footer).into_any_element()
    }
}

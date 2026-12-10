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

pub enum Dialog {
    ChooseDetails { items: Vec<ChooseItem>, sel: usize, width: Entity<TextInput> },
    Options { pending: String, theme: String, anims: bool },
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

pub fn dialog_button(id: &'static str, label: &'static str, accent: Option<gpui::Rgba>, enabled: bool) -> gpui::Stateful<gpui::Div> {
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
        self.dialog = Some(Dialog::ChooseDetails { items, sel: 0, width });
        self.dialog_generation += 1;
        window.focus(&self.dialog_focus, cx);
        cx.notify();
    }

    pub(super) fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn commit_choose_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::ChooseDetails { items, .. }) = self.dialog.take() else { return };
        let order: Vec<ColId> = items.iter().filter(|i| i.checked).map(|i| i.col.clone()).collect();
        for it in &items {
            if it.checked {
                self.col_widths.insert(it.col.clone(), it.width.round().clamp(30., 1000.));
            }
        }
        self.columns = order;
        if !self.columns.contains(&self.tabs[self.active].sort) {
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
        self.dialog = Some(Dialog::Options { pending: super::start_page(), theme: current_theme(), anims: folder_animations() });
        self.dialog_generation += 1;
        window.focus(&self.dialog_focus, cx);
        cx.notify();
    }

    fn apply_options(&mut self, cx: &mut Context<Self>) {
        if let Some(Dialog::Options { pending, theme, anims }) = self.dialog.as_ref() {
            if *anims != folder_animations() {
                super::prefs::set_json("folderAnimations", &serde_json::Value::Bool(*anims));
            }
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
    fn options_toggle(&mut self, on: bool, cx: &mut Context<Self>) -> AnyElement {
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
            .id("opt-anims")
            .cursor_pointer()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.close_menu(cx);
                if let Some(Dialog::Options { anims, .. }) = this.dialog.as_mut() {
                    *anims = !*anims;
                }
                cx.notify();
            }))
            .child(div().text_size(px(14.)).child(if on { "On" } else { "Off" }))
            .child(pill)
            .into_any_element()
    }

    fn options_card(label: &'static str, desc: &'static str, combo: AnyElement) -> impl IntoElement {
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
                    .child(div().line_height(px(20.)).child(label))
                    .child(div().text_size(px(12.)).line_height(px(16.)).text_color(theme::c(0xcfcfcf)).child(desc)),
            )
            .child(combo)
    }

    pub(super) fn dialog_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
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
        let Some(Dialog::Options { pending, theme: theme_choice, anims }) = self.dialog.as_ref() else { return div().into_any_element() };
        let (pending, theme_choice, anims) = (pending.clone(), theme_choice.clone(), *anims);
        let saved = super::start_page();
        let accent = self.accent_light;
        let start_combo = self.options_combo("opt-start-page", pending.clone(), cx);
        let theme_combo = self.options_combo("opt-theme", theme_choice.clone(), cx);
        let anims_toggle = self.options_toggle(anims, cx);
        let body = div()
            .flex()
            .flex_col()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(22.))
            .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(28.)).mb(px(18.)).child("Options"))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).mb(px(8.)).child("General"))
            .child(Self::options_card("Open File Rexplorer to", "Page shown in new windows and tabs", start_combo))
            .child(div().h(px(4.)))
            .child(Self::options_card("App theme", "Dark, light, or follow Windows", theme_combo))
            .child(div().h(px(4.)))
            .child(Self::options_card("Folder animations", "Files and folders appear with an animation", anims_toggle));
        let can_apply = pending != saved || theme_choice != current_theme() || anims != folder_animations();
        let footer = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .p(px(24.))
            .bg(theme::c(0x202020))
            .border_t_1()
            .border_color(theme::c(0x1c1c1c))
            .child(div())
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

    pub(super) fn render_dialog(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = match self.dialog.as_ref()? {
            Dialog::ChooseDetails { .. } => self.render_choose_details(cx),
            Dialog::Options { .. } => self.render_options(cx),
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

use gpui::{div, point, prelude::*, px, AnimationExt, AnyElement, Context, Hsla, MouseDownEvent, Pixels, Point, SharedString, Window};

use super::theme;
use super::explorer::{Explorer, PaneMode};
use super::icon::Icon;
use super::icon_data as ic;
use super::menu::{self, tracker, Entry, MenuStyle};
use super::model::{ColId, Filter, ViewMode};
use super::places::{Places, GALLERY, HOME, RECYCLE_BIN, THIS_PC};

fn view_icon(view: ViewMode) -> &'static Icon {
    match view {
        ViewMode::XLarge | ViewMode::Large => &ic::VIEW_BTN_XLARGE,
        ViewMode::Medium => &ic::VIEW_BTN_MEDIUM,
        ViewMode::Small => &ic::VIEW_BTN_SMALL,
        ViewMode::Tiles => &ic::VIEW_BTN_TILES,
        ViewMode::Content => &ic::VIEW_BTN_CONTENT,
        ViewMode::List | ViewMode::Details => &ic::VIEW_BTN_DETAILS,
    }
}

impl Explorer {
    pub(super) fn is_real_dir(&self) -> bool {
        !Places::is_virtual(&self.tab().path)
    }

    fn cmd_button(
        &mut self,
        id: &'static str,
        icon: &'static Icon,
        icon_size: f32,
        label: Option<&'static str>,
        chevron: bool,
        enabled: bool,
        active: bool,
        on_click: impl Fn(&mut Explorer, &mut Window, &mut Context<Explorer>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let menu_open = self.menu.as_ref().and_then(|m| m.anchor.as_deref()) == Some(id);
        // Windows 11 File Explorer command bar: Fluent icon colours, 12 px labels, disabled = 35 % opacity.
        let light = theme::is_light();
        let base: Hsla = gpui::rgb(match (light, enabled) {
            (false, true) => 0xe0dfdf,
            (false, false) => 0x5f5f5f,
            (true, true) => 0x1f1f1f,
            (true, false) => 0xb6b6b6,
        })
        .into();
        let label_color: Hsla = gpui::rgb(match (light, enabled) {
            (false, true) => 0xffffff,
            (false, false) => 0x696969,
            (true, true) => 0x1a1a1a,
            (true, false) => 0xb2b2b2,
        })
        .into();
        // Coloured glyph parts follow the Windows accent (AccentLight2 on dark, AccentDark1 on
        // light, like the selection); disabled ones are that accent faded into the bar (~33 %).
        let fg = self.accent_light;
        let accent: Hsla = if enabled {
            fg.into()
        } else {
            let bg = gpui::Rgba::from(theme::pick(0x191919, 0xf9f9f9));
            let mix = |a: f32, b: f32| b + (a - b) * 0.33;
            gpui::Rgba { r: mix(fg.r, bg.r), g: mix(fg.g, bg.g), b: mix(fg.b, bg.b), a: 1. }.into()
        };
        let mut el = div()
            .id(id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(9.))
            .h(px(36.))
            .rounded(px(4.))
            .text_size(px(12.))
            .text_color(label_color)
            .child(tracker(&self.bounds, id))
            .child(icon.render(icon_size, base, accent));
        // Icons drawn in a 20 px box carry ~2 px of inner margin: take it off the padding and gap
        // so glyph-to-edge and glyph-to-label distances match File Explorer (10 / 9 px).
        let inset = ((icon_size - 17.) / 2.).max(0.);
        el = if label.is_some() { el.pl(px(10. - inset)).pr(px(9.)).gap(px(8. - inset)) } else { el.w(px(40.)) };
        if let Some(label) = label {
            el = el.child(div().relative().top(px(1.)).whitespace_nowrap().child(label));
        }
        if chevron {
            let chev: Hsla = { let mut c = base; c.a *= 0.78; c };
            el = el.child(div().ml(px(inset - 3.)).child(ic::CMD_CHEVRON.render(9., chev, chev)));
        }
        if enabled {
            el = el
                .cursor_pointer()
                .when(active || menu_open, |el| el.bg(theme::c(0x353535)))
                .hover(|s| s.bg(theme::c(0x2a2a2a)))
                .active(|s| s.bg(theme::c(0x353535)))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| on_click(this, window, cx)));
        }
        el.into_any_element()
    }

    fn sep() -> AnyElement {
        // 6 px each side with the 8 px button spacing (native: …|6|sep|6|…).
        div().w(px(1.)).h(px(28.)).mx(px(-2.)).bg(theme::c(0x2b2b2b)).flex_none().into_any_element()
    }

    pub(super) fn render_command_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab();
        let path = tab.path.clone();
        let real = self.is_real_dir();
        let in_bin = path == RECYCLE_BIN;
        let has_sel = !tab.selected.is_empty();
        let single = tab.selected.len() == 1;
        let can_modify = has_sel && path != THIS_PC && path != HOME && !in_bin;
        let view = tab.view;
        let bin_empty = tab.entries.is_empty();
        let details_open = self.pane == Some(PaneMode::Details);
        let view_ic: &'static Icon = view_icon(if matches!(path.as_str(), HOME | THIS_PC) && self.tab().search.is_none() { if view == ViewMode::Content { ViewMode::Content } else { ViewMode::Tiles } } else { view });
        let left = vec![
            self.cmd_button("cmd-new", &ic::CMD_NEW, 16., Some("New"), true, real, false, |this, _, cx| this.open_new_menu(cx), cx),
            Self::sep(),
            self.cmd_button("cmd-cut", &ic::CMD_CUT, 16., None, false, can_modify, false, |this, _, cx| this.copy_or_cut(true, cx), cx),
            self.cmd_button("cmd-copy", &ic::CMD_COPY, 16., None, false, can_modify, false, |this, _, cx| this.copy_or_cut(false, cx), cx),
            self.cmd_button("cmd-paste", &ic::CMD_PASTE, 16., None, false, real && self.clipboard_has_files, false, |this, _, cx| this.paste(cx), cx),
            self.cmd_button("cmd-rename", &ic::CMD_RENAME, 16., None, false, single && can_modify, false, |this, window, cx| this.start_rename(window, cx), cx),
            self.cmd_button("cmd-copy-path", &ic::CMD_COPY_PATH, 16., None, false, has_sel, false, |this, _, cx| this.copy_path(cx), cx),
            self.cmd_button("cmd-delete", &ic::CMD_DELETE, 16., None, false, can_modify || (in_bin && has_sel), false, |this, _, cx| this.delete_selection(false, cx), cx),
            Self::sep(),
            self.cmd_button("cmd-sort", &ic::CMD_SORT, 16., Some("Sort"), true, path != HOME, false, |this, window, cx| this.open_sort_menu(window, cx), cx),
            self.cmd_button("cmd-view", view_ic, if view_ic.name == "view_btn_tiles" { 16. } else { 20. }, Some("View"), true, true, false, |this, _, cx| this.open_view_menu(cx), cx),
        ];
        let mut group = div().flex().items_center().gap(px(8.)).children(left);
        if path != THIS_PC {
            group = group.child(self.cmd_button("cmd-filter", &ic::CMD_FILTER, 20., Some("Filter"), true, true, false, |this, _, cx| this.open_filter_menu(cx), cx));
        }
        if in_bin {
            let empty = bin_empty;
            let restore_label = if has_sel { "Restore the selected items" } else { "Restore all items" };
            let wide = self.viewport_w > 1380.0;
            group = group
                .child(Self::sep())
                .child(self.cmd_button("cmd-empty-bin", &ic::CMD_EMPTY_BIN, 20., wide.then_some("Empty Recycle Bin"), false, !empty, false, |this, _, cx| this.empty_bin(cx), cx))
                .child(self.cmd_button("cmd-restore", &ic::CMD_RESTORE, 20., wide.then_some(restore_label), false, !empty, false, |this, _, cx| this.restore_from_bin(cx), cx));
        }
        group = group.child(Self::sep()).child(div().ml(px(-2.)).child(self.cmd_button("cmd-more", &ic::CMD_MORE, 16., None, false, true, false, |this, _, cx| this.open_more_menu(cx), cx)));
        div()
            .font_family(theme::FONT_WINUI)
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(55.))
            .pl(px(11.))
            .pr(px(16.))
            .bg(theme::c(0x191919))
            .border_b_1()
            .border_color(theme::c(0x3a3a3a))
            .child(group)
            .child(self.cmd_button("cmd-details", &ic::CMD_DETAILS, 16., Some("Details"), false, true, details_open, |this, _, cx| this.toggle_pane(PaneMode::Details, cx), cx))
    }

    pub(super) fn toggle_pane(&mut self, mode: PaneMode, cx: &mut Context<Self>) {
        let was_open = self.pane.is_some();
        if self.pane == Some(mode) {
            self.pane_closing = self.pane.take();
            self.pane_generation += 1;
            self.pane_slide_at = Some(std::time::Instant::now());
            let generation = self.pane_generation;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(170)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.pane_generation == generation {
                        this.pane_closing = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        } else {
            self.pane = Some(mode);
            self.pane_closing = None;
            if !was_open {
                self.pane_generation += 1;
                self.pane_slide_at = Some(std::time::Instant::now());
            }
        }
        cx.notify();
    }

    pub(super) fn new_menu_entries(&mut self) -> Vec<Entry> {
        if self.shell_new.is_empty() {
            self.shell_new = crate::win32::context_menu::get_shell_new_items();
        }
        let items: Vec<(String, String, String)> = if self.shell_new.is_empty() {
            vec![("folder".into(), String::new(), "Folder".into()), ("shortcut".into(), "lnk".into(), "Shortcut".into()), ("file".into(), "txt".into(), "Text Document".into())]
        } else {
            self.shell_new.iter().map(|i| (i.kind.clone(), i.ext.clone(), i.label.clone())).collect()
        };
        items
            .into_iter()
            .map(|(kind, ext, label)| {
                let mut it = menu::item(label.clone(), {
                    let (kind, ext, label) = (kind.clone(), ext.clone(), label.clone());
                    move |this, window, cx| this.create_new(&kind, &ext, &label, window, cx)
                });
                it = match kind.as_str() {
                    "folder" => it.shell_icon("__folder", true),
                    "shortcut" => it.icon(&ic::MENU_SHORTCUT_FULL),
                    _ => it.shell_icon(format!("file.{ext}"), false),
                };
                it.entry()
            })
            .collect()
    }

    fn open_new_menu(&mut self, cx: &mut Context<Self>) {
        let entries = self.new_menu_entries();
        self.open_menu_below(MenuStyle::Plain, entries, "cmd-new", cx);
    }

    pub(super) fn create_new(&mut self, kind: &str, ext: &str, label: &str, window: &mut Window, cx: &mut Context<Self>) {
        let dir = self.tab().path.clone();
        if !self.is_real_dir() {
            return;
        }
        match crate::win32::context_menu::create_shell_new_item(&dir, kind, ext, label) {
            Ok(created) => {
                self.pending_rename = Some(created.clone());
                let tab = self.tab_mut();
                tab.selected.clear();
                tab.selected.insert(created);
                self.refresh(cx);
                let _ = window;
            }
            Err(e) => self.show_toast(e, cx),
        }
    }

    /// File Explorer's sort/group candidates: the folder's columns in order, then the standard
    /// extra properties (Date created, Authors, Categories, Tags, Title) not already shown.
    pub(super) fn sort_candidates(&self) -> Vec<ColId> {
        let mut v = self.columns.clone();
        for c in super::model::quick_columns(self.tab().path == RECYCLE_BIN) {
            if !v.contains(&c) {
                v.push(c);
            }
        }
        v
    }

    fn sort_item(&self, c: &ColId) -> Entry {
        let c2 = c.clone();
        menu::item(self.column_title(c), move |this, _, cx| {
            this.tab_mut().sort = c2.clone();
            this.ensure_props_all(cx);
            this.resort(cx);
        })
        .radio(self.tab().sort == *c)
        .entry()
    }

    /// Like File Explorer: the first three columns, "More" with the rest, then the direction.
    pub(super) fn sort_entries_menu(&self) -> Vec<Entry> {
        let tab = self.tab();
        let cands = self.sort_candidates();
        let mut v: Vec<Entry> = cands.iter().take(3).map(|c| self.sort_item(c)).collect();
        if cands.len() > 3 {
            v.push(menu::submenu("More", cands[3..].iter().map(|c| self.sort_item(c)).collect()).entry());
        }
        v.push(Entry::Sep);
        v.push(menu::item("Ascending", |this, _, cx| {
            this.tab_mut().asc = true;
            this.resort(cx);
        })
        .radio(tab.asc)
        .entry());
        v.push(menu::item("Descending", |this, _, cx| {
            this.tab_mut().asc = false;
            this.resort(cx);
        })
        .radio(!tab.asc)
        .entry());
        v
    }

    /// Every candidate property, then "(None)" last, like File Explorer.
    pub(super) fn group_entries_menu(&self) -> Vec<Entry> {
        let tab = self.tab();
        let mut v: Vec<Entry> = Vec::new();
        for c in self.sort_candidates() {
            let c2 = c.clone();
            v.push(menu::item(self.column_title(&c), move |this, _, cx| {
                let tab = this.tab_mut();
                tab.group_by = Some(c2.clone());
                tab.collapsed.clear();
                this.ensure_props_all(cx);
                this.resort(cx);
            })
            .radio(tab.group_by.as_ref() == Some(&c))
            .entry());
        }
        v.push(menu::item("(None)", |this, _, cx| {
            this.tab_mut().group_by = None;
            this.resort(cx);
        })
        .radio(tab.group_by.is_none())
        .entry());
        v
    }

    fn open_sort_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut entries = self.sort_entries_menu();
        entries.push(Entry::Sep);
        entries.push(menu::submenu("Group by", self.group_entries_menu()).entry());
        // File Explorer centers the flyout under the button: its width is the widest row
        // (8 + 14 dot + 16 + label [+ 14 + chevron] + 12) plus padding and border.
        let width = entries
            .iter()
            .filter_map(|e| match e {
                Entry::Item(it) => Some(self.measure_text(window, &it.label, 13.) + if it.submenu.is_some() { 21. } else { 0. }),
                Entry::Sep => None,
            })
            .fold(0f32, f32::max)
            + 8. + 14. + 16. + 12. + 10.;
        let b = self.bounds.borrow().get("cmd-sort").copied();
        let origin = b.map(|b| point(b.center().x - px(width / 2.), b.bottom() + px(11.))).unwrap_or_default();
        self.open_menu(MenuStyle::Sort, entries, origin, Some("cmd-sort"), cx);
    }

    pub(super) fn set_view(&mut self, view: ViewMode, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        tab.view = view;
        tab.layout.clear();
        tab.list.reset(0);
        cx.notify();
    }

    fn open_view_menu(&mut self, cx: &mut Context<Self>) {
        let view = self.tab().view;
        let special = matches!(self.tab().path.as_str(), HOME | THIS_PC);
        let modes: Vec<(&str, ViewMode, &'static Icon)> = if special {
            vec![("Tiles", ViewMode::Tiles, &ic::MENU_TILES), ("Content", ViewMode::Content, &ic::MENU_CONTENT)]
        } else {
            vec![
                ("Extra large icons", ViewMode::XLarge, &ic::MENU_XLARGE),
                ("Large icons", ViewMode::Large, &ic::MENU_LARGE),
                ("Medium icons", ViewMode::Medium, &ic::MENU_MEDIUM),
                ("Small icons", ViewMode::Small, &ic::MENU_SMALL),
                ("List", ViewMode::List, &ic::MENU_LIST),
                ("Details", ViewMode::Details, &ic::MENU_DETAILS),
                ("Tiles", ViewMode::Tiles, &ic::MENU_TILES),
                ("Content", ViewMode::Content, &ic::MENU_CONTENT),
            ]
        };
        let mut entries: Vec<Entry> = modes
            .into_iter()
            .map(|(label, mode, icon)| {
                let on = if special && mode == ViewMode::Tiles { view != ViewMode::Content } else { view == mode };
                menu::item(label, move |this, _, cx| this.set_view(mode, cx)).radio(on).icon(icon).entry()
            })
            .collect();
        entries.push(Entry::Sep);
        entries.push(menu::item("Details pane", |this, _, cx| this.toggle_pane(PaneMode::Details, cx)).radio(self.pane == Some(PaneMode::Details)).icon(&ic::MENU_DETAILS_PANE).entry());
        entries.push(menu::item("Preview pane", |this, _, cx| this.toggle_pane(PaneMode::Preview, cx)).radio(self.pane == Some(PaneMode::Preview)).icon(&ic::MENU_PREVIEW_PANE).entry());
        entries.push(Entry::Sep);
        entries.push(
            menu::submenu(
                "Show",
                vec![
                    menu::item("Navigation pane", |this, _, cx| {
                        this.show_nav = !this.show_nav;
                        cx.notify();
                    })
                    .check(self.show_nav)
                    .icon(&ic::MENU_NAV_PANE)
                    .entry(),
                    menu::item("Compact view", |this, _, cx| {
                        this.compact = !this.compact;
                        let tab = this.tab_mut();
                        tab.list.reset(tab.layout.len());
                        cx.notify();
                    })
                    .check(self.compact)
                    .icon(&ic::MENU_COMPACT_VIEW)
                    .entry(),
                    menu::item("Item check boxes", |this, _, cx| {
                        this.show_checkboxes = !this.show_checkboxes;
                        cx.notify();
                    })
                    .check(self.show_checkboxes)
                    .icon(&ic::MENU_ITEM_CHECKBOXES)
                    .entry(),
                    menu::item("File name extensions", |this, _, cx| {
                        this.show_extensions = !this.show_extensions;
                        cx.notify();
                    })
                    .check(self.show_extensions)
                    .icon(&ic::MENU_FILE_EXTENSIONS)
                    .entry(),
                    menu::item("Hidden items", |this, _, cx| {
                        this.show_hidden = !this.show_hidden;
                        this.tree.clear();
                        this.refresh(cx);
                    })
                    .check(self.show_hidden)
                    .icon(&ic::MENU_HIDDEN_ITEMS)
                    .entry(),
                ],
            )
            .entry(),
        );
        self.open_menu_below(MenuStyle::Command, entries, "cmd-view", cx);
    }

    fn open_filter_menu(&mut self, cx: &mut Context<Self>) {
        let current = self.tab().filter;
        let entries = [
            ("All File Types", Filter::All),
            ("Word", Filter::Word),
            ("Excel", Filter::Excel),
            ("PowerPoint", Filter::PowerPoint),
            ("Images", Filter::Images),
            ("Videos", Filter::Videos),
            ("PDF", Filter::Pdf),
        ]
        .into_iter()
        .map(|(label, f)| {
            menu::item(label, move |this, _, cx| {
                this.tab_mut().filter = f;
                this.resort(cx);
            })
            .radio(current == f)
            .entry()
        })
        .collect();
        self.open_menu_below(MenuStyle::Command, entries, "cmd-filter", cx);
    }

    fn open_more_menu(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab();
        let props_target = if tab.selected.len() == 1 { tab.selected.iter().next().cloned() } else if self.is_real_dir() { Some(tab.path.clone()) } else { None };
        let entries = vec![
            menu::item("Undo", |this, _, cx| this.undo(cx)).icon(&ic::MENU_UNDO).disabled(!self.can_undo()).entry(),
            Entry::Sep,
            menu::item("Select all", |this, _, cx| {
                let tab = this.tab_mut();
                tab.selected = tab.entries.iter().map(|e| e.path.clone()).collect();
                cx.notify();
            })
            .icon(&ic::MENU_SELECT_ALL)
            .entry(),
            menu::item("Select none", |this, _, cx| {
                this.tab_mut().selected.clear();
                cx.notify();
            })
            .icon(&ic::MENU_SELECT_NONE)
            .entry(),
            menu::item("Invert selection", |this, _, cx| {
                let tab = this.tab_mut();
                tab.selected = tab.entries.iter().filter(|e| !tab.selected.contains(&e.path)).map(|e| e.path.clone()).collect();
                cx.notify();
            })
            .icon(&ic::MENU_INVERT_SEL)
            .entry(),
            Entry::Sep,
            menu::item("Properties", move |this, _, _| {
                if let Some(p) = &props_target {
                    let _ = crate::win32::shell::open_properties(this.hwnd, p);
                }
            })
            .icon(&ic::MENU_PROPERTIES)
            .disabled(tab.selected.len() != 1 && !self.is_real_dir())
            .entry(),
            menu::item("Options", |this, window, cx| this.open_options(window, cx)).icon(&ic::MENU_OPTIONS).entry(),
        ];
        self.open_menu_below(MenuStyle::Command, entries, "cmd-more", cx);
    }

    pub(super) fn copy_or_cut(&mut self, cut: bool, cx: &mut Context<Self>) {
        let paths: Vec<String> = self.selected_paths();
        if paths.is_empty() {
            return;
        }
        if crate::win32::shell::clipboard_set_files(&paths, cut).is_ok() {
            self.clipboard_has_files = true;
            self.cut_paths = if cut { paths.into_iter().collect() } else { Default::default() };
            cx.notify();
        }
    }

    pub(super) fn paste(&mut self, cx: &mut Context<Self>) {
        if !self.is_real_dir() {
            return;
        }
        let dir = self.tab().path.clone();
        self.cut_paths.clear();
        let task = cx.background_executor().spawn(async move { crate::win32::shell::paste_from_clipboard(&dir) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = result {
                    this.show_toast(e, cx);
                }
                this.refresh_clipboard_state();
                this.refresh(cx);
            });
        })
        .detach();
    }

    pub(super) fn copy_path(&mut self, cx: &mut Context<Self>) {
        let text = self.selected_paths().iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join("\n");
        if text.is_empty() {
            return;
        }
        let _ = crate::win32::shell::copy_text_to_clipboard(&text);
        self.show_toast("Path copied to clipboard".to_string(), cx);
    }

    pub(super) fn delete_selection(&mut self, permanent: bool, cx: &mut Context<Self>) {
        let paths = self.selected_paths();
        if paths.is_empty() {
            return;
        }
        if self.tab().path == RECYCLE_BIN {
            let hwnd = self.hwnd;
            self.run_modal(cx, move || crate::win32::recycle_bin::invoke_verb(hwnd, &paths, "delete"));
            return;
        }
        let task = cx.background_executor().spawn(async move { crate::win32::shell::delete_paths(&paths, permanent) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(e) = result {
                    this.show_toast(e, cx);
                }
                this.refresh(cx);
            });
        })
        .detach();
    }

    fn empty_bin(&mut self, cx: &mut Context<Self>) {
        let hwnd = self.hwnd;
        self.run_modal(cx, move || crate::win32::recycle_bin::empty(hwnd));
    }

    fn restore_from_bin(&mut self, cx: &mut Context<Self>) {
        let paths = self.selected_paths();
        let hwnd = self.hwnd;
        self.run_modal(cx, move || {
            if paths.is_empty() {
                crate::win32::recycle_bin::restore_all(hwnd)
            } else {
                crate::win32::recycle_bin::invoke_verb(hwnd, &paths, "undelete")
            }
        });
    }

    /// Shell calls that may show a modal dialog run outside any GPUI borrow (see `native_menu`), then refresh.
    fn run_modal(&mut self, cx: &mut Context<Self>, f: impl FnOnce() -> Result<(), String> + 'static) {
        self.hide_tip(cx);
        cx.spawn(async move |this, cx| {
            let result = f();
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

    pub(super) fn selected_paths(&self) -> Vec<String> {
        let tab = self.tab();
        tab.entries.iter().filter(|e| tab.selected.contains(&e.path)).map(|e| e.path.clone()).collect()
    }

    pub(super) fn refresh_clipboard_state(&mut self) {
        self.clipboard_has_files = crate::win32::shell::clipboard_get_files().map(|(p, _)| !p.is_empty()).unwrap_or(false);
    }

    pub(super) fn crumb_dropdown(&mut self, parent: String, active_child: Option<String>, key: String, cx: &mut Context<Self>) {
        let k = &self.places.known;
        let mut entries: Vec<(String, String)> = Vec::new();
        if parent == "__root" {
            let profile = std::path::Path::new(&k.documents).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            let user = std::path::Path::new(&profile).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            entries.push((HOME.into(), HOME.into()));
            entries.push((GALLERY.into(), GALLERY.into()));
            for (label, path) in [("Desktop", &k.desktop), ("Documents", &k.documents), ("Downloads", &k.downloads), ("Music", &k.music), ("Pictures", &k.pictures), ("Videos", &k.videos)] {
                if !path.is_empty() {
                    entries.push((label.into(), path.clone()));
                }
            }
            if !profile.is_empty() && !user.is_empty() {
                entries.push((user, profile));
            }
            entries.push((THIS_PC.into(), THIS_PC.into()));
            for d in &self.places.drives {
                entries.push((d.name.clone(), d.path.clone()));
            }
            entries.push((RECYCLE_BIN.into(), RECYCLE_BIN.into()));
        } else if parent == THIS_PC {
            entries = self.places.drives.iter().map(|d| (d.name.clone(), d.path.clone())).collect();
        } else if parent == HOME {
            for (label, path) in [("Desktop", &k.desktop), ("Downloads", &k.downloads), ("Documents", &k.documents), ("Pictures", &k.pictures), ("Music", &k.music), ("Videos", &k.videos)] {
                if !path.is_empty() {
                    entries.push((label.into(), path.clone()));
                }
            }
        } else if !Places::is_virtual(&parent) {
            entries = crate::win32::fs::list_subdirectories(&parent, self.show_hidden).unwrap_or_default().into_iter().map(|d| (d.name, d.path)).collect();
        }
        if entries.is_empty() {
            return;
        }
        let active = active_child.map(|a| a.to_lowercase());
        let items = entries
            .into_iter()
            .map(|(label, path)| {
                let bold = active.as_deref() == Some(path.to_lowercase().as_str());
                menu::item(label, move |this, _, cx| this.navigate(path.clone(), cx)).bold(bold).entry()
            })
            .collect();
        self.open_menu_below(MenuStyle::Crumb, items, &key, cx);
    }

    pub(super) fn background_menu(&mut self, position: Point<Pixels>, _window: &mut Window, cx: &mut Context<Self>) {
        let real = self.is_real_dir();
        let path = self.tab().path.clone();
        let classic_view: Vec<Entry> = [
            ("Extra large icons", ViewMode::XLarge),
            ("Large icons", ViewMode::Large),
            ("Medium icons", ViewMode::Medium),
            ("Small icons", ViewMode::Small),
            ("List", ViewMode::List),
            ("Details", ViewMode::Details),
            ("Tiles", ViewMode::Tiles),
        ]
        .into_iter()
        .map(|(l, m)| menu::item(l, move |this, _, cx| this.set_view(m, cx)).radio(self.tab().view == m).entry())
        .collect();
        let mut items = vec![
            menu::submenu("View", classic_view).entry(),
            menu::submenu("Sort by", self.sort_entries_menu()).entry(),
            menu::submenu("Group by", self.group_entries_menu()).entry(),
            menu::item("Refresh", |this, _, cx| this.refresh(cx)).entry(),
            Entry::Sep,
        ];
        if path == RECYCLE_BIN {
            let has = !self.tab().entries.is_empty();
            items.push(menu::item("Empty Recycle Bin", |this, _, cx| this.empty_bin(cx)).disabled(!has).entry());
            items.push(menu::item("Restore all items", |this, _, cx| this.restore_from_bin(cx)).disabled(!has).entry());
            items.push(Entry::Sep);
            items.push(menu::item("Properties", |this, _, _| {
                let _ = crate::win32::shell::open_properties(this.hwnd, "shell:::{645FF040-5081-101B-9F08-00AA002F954E}");
            }).entry());
            self.open_menu(MenuStyle::Classic, items, position, None, cx);
            return;
        }
        let p1 = path.clone();
        items.push(menu::item("Customize this folder...", move |this, _, _| {
            let _ = crate::win32::shell::open_properties(this.hwnd, &p1);
        }).disabled(!real).entry());
        items.push(Entry::Sep);
        items.push(menu::item("Paste", |this, _, cx| this.paste(cx)).disabled(!real || !self.clipboard_has_files).entry());
        if self.can_undo() {
            items.push(menu::item("Undo Rename", |this, _, cx| this.undo(cx)).shortcut("Ctrl+Z").entry());
        }
        if real {
            let p2 = path.clone();
            items.push(menu::item("Open in Terminal", move |_, _, _| {
                let _ = crate::win32::shell::open_in_terminal(&p2);
            }).shell_icon("__terminal", false).entry());
            for si in crate::win32::context_menu::get_shell_menu_items("background", false) {
                let (command, target) = (si.command.clone(), path.clone());
                let mut it = menu::item(si.label.clone(), move |this, _, cx| {
                    if let Err(e) = crate::win32::context_menu::run_shell_menu_command(&command, &target) {
                        this.show_toast(e, cx);
                    }
                });
                if let Some(spec) = &si.icon {
                    it = it.shell_icon(format!("__spec:{spec}"), false);
                }
                items.push(it.entry());
            }
        }
        items.push(Entry::Sep);
        let p3 = path.clone();
        items.push(menu::submenu("Give access to", vec![
            menu::item("Remove access", |_, _, _| {}).disabled(true).entry(),
            menu::item("Specific people...", move |this, _, _| {
                let _ = crate::win32::shell::open_properties(this.hwnd, &p3);
            }).entry(),
        ]).disabled(!real).entry());
        items.push(Entry::Sep);
        let new_entries = self.new_menu_entries();
        items.push(menu::submenu("New", new_entries).disabled(!real).entry());
        items.push(Entry::Sep);
        let p4 = path.clone();
        items.push(menu::item("Properties", move |this, _, _| {
            let _ = crate::win32::shell::open_properties(this.hwnd, &p4);
        }).disabled(!real).entry());
        self.open_menu(MenuStyle::Classic, items, position, None, cx);
    }

    pub(super) fn row_context_menu(&mut self, ix: usize, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.tab().entries.get(ix).map(|e| e.path.clone()) else { return };
        if !self.tab().selected.contains(&path) {
            let tab = self.tab_mut();
            tab.selected.clear();
            tab.selected.insert(path.clone());
            tab.anchor = Some(ix);
            tab.cursor = Some(ix);
        }
        self.close_menu(cx);
        cx.notify();
        let paths = if self.tab().path == THIS_PC { vec![path.clone()] } else { self.selected_paths() };
        let in_bin = self.tab().path == RECYCLE_BIN;
        let from_qa = self.tab().path == HOME && self.tab().search.is_none();
        self.native_menu(paths, path, e.modifiers.shift, from_qa, in_bin, window, cx);
    }

    /// The Shell menu is modal (`TrackPopupMenuEx` pumps messages), so it must run outside any
    /// GPUI borrow: otherwise a timer firing while the menu is open re-enters the app and panics.
    pub(super) fn native_menu(&mut self, paths: Vec<String>, target: String, shift: bool, from_qa: bool, in_bin: bool, window: &mut Window, cx: &mut Context<Self>) {
        let hwnd = self.hwnd;
        self.hide_tip(cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = crate::win32::context_menu::show_native_context_menu(hwnd, &paths, shift, from_qa, in_bin);
            let _ = this.update_in(cx, |this, window, cx| this.apply_menu_outcome(outcome, target, window, cx));
        })
        .detach();
    }

    fn apply_menu_outcome(&mut self, outcome: Result<String, String>, target: String, window: &mut Window, cx: &mut Context<Self>) {
        let hwnd = self.hwnd;
        match outcome.as_deref() {
            Ok("open") => self.navigate(target, cx),
            Ok("open_new_tab") => self.new_tab(target, cx),
            Ok("open_new_window") => super::open_window(cx, target),
            Ok("rename") => self.start_rename(window, cx),
            Ok("properties") => {
                let _ = crate::win32::shell::open_properties(hwnd, &target);
            }
            Ok("quick_access_changed") => {
                self.places = std::rc::Rc::new(Places::load_fresh());
                super::sync_jumplist(crate::win32::context_menu::get_quick_access_items());
                self.refresh(cx);
            }
            Ok("invoked") => self.refresh(cx),
            Err(e) => self.show_toast(e, cx),
            _ => {}
        }
    }

    pub(super) fn show_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.toast_generation += 1;
        let generation = self.toast_generation;
        self.toast = Some(text.into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(2600)).await;
            let _ = this.update(cx, |this, cx| {
                if this.toast_generation == generation {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn render_toast(&self) -> Option<AnyElement> {
        let text = self.toast.clone()?;
        Some(
            div()
                .absolute()
                .bottom(px(36.))
                .right(px(16.))
                .px(px(14.))
                .py(px(8.))
                .rounded(px(6.))
                .bg(theme::c(0x2a2a2a))
                .border_1()
                .border_color(theme::c(0x454545))
                .text_size(px(12.))
                .text_color(theme::c(0xffffff))
                .child(text)
                .with_animation(
                    ("toast", self.toast_generation),
                    gpui::Animation::new(std::time::Duration::from_millis(210)).with_easing(super::anim::fluent_out()),
                    |el, t| el.opacity(t).mb(px(-14. * (1. - t))),
                )
                .into_any_element(),
        )
    }

    pub(super) fn open_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_options_dialog(window, cx);
    }
}


use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;

use std::time::Duration;

use gpui::{Animation, AnimationExt};
use gpui::{
    deferred, div, img, list, ExternalPaths, point, prelude::*, px, svg, AnyElement, Context, CursorStyle, MouseButton, MouseDownEvent,
    ObjectFit, SharedString, Window,
};

use super::theme;
use super::assets;
use super::explorer::Explorer;
use super::icons::{shell_image, small_icon, Kind};
use super::menu::{self, tracker, Entry as MenuEntry, MenuStyle};
use super::model::{column_text, format_bytes, format_date, group_label, known_prop_label, quick_columns, ColId, Entry, VItem, ViewMode};

impl Explorer {
    pub(super) fn display_name(&self, e: &Entry) -> String {
        // Like Explorer: shortcut types are registered with NeverShowExt, so their extension never shows.
        let never_show = matches!(e.extension.as_str(), "lnk" | "url" | "pif" | "scf" | "shb" | "xnk");
        if e.is_dir || (self.show_extensions && !never_show) || e.extension.is_empty() {
            return e.name.clone();
        }
        match e.name.rfind('.') {
            Some(dot) if dot > 0 => e.name[..dot].to_string(),
            _ => e.name.clone(),
        }
    }

    pub(super) fn col_width(&self, c: &ColId) -> f32 {
        self.col_widths.get(c).copied().unwrap_or_else(|| c.default_width())
    }

    pub(super) fn column_title(&self, c: &ColId) -> String {
        match c {
            ColId::Name => "Name".into(),
            ColId::Modified => "Date modified".into(),
            ColId::Type => if self.tab().path == super::places::RECYCLE_BIN { "Item type".into() } else { "Type".into() },
            ColId::Size => "Size".into(),
            ColId::Created => "Date created".into(),
            ColId::Origin => "Original Location".into(),
            ColId::Deleted => "Date Deleted".into(),
            ColId::Prop(key) => self
                .col_labels
                .get(key)
                .cloned()
                .or_else(|| known_prop_label(key).map(str::to_string))
                .unwrap_or_else(|| key.trim_start_matches("System.").to_string()),
        }
    }

    pub(super) fn cols_total(&self) -> f32 {
        self.columns.iter().map(|c| self.col_width(c)).sum()
    }

    pub(super) fn resort(&mut self, cx: &mut Context<Self>) {
        let props = std::mem::take(&mut self.props);
        let tab = self.tab_mut();
        tab.refilter(&props);
        self.props = props;
        self.layout_key = None;
        self.relayout();
        cx.notify();
    }

    pub(super) fn sort_by(&mut self, col: ColId, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        if tab.sort == col {
            tab.asc = !tab.asc;
        } else {
            tab.sort = col;
            tab.asc = true;
        }
        self.ensure_props_all(cx);
        self.resort(cx);
    }

    pub(super) fn relayout(&mut self) {
        let width = self.viewport_width();
        let tab = &self.tabs[self.active];
        let eff = tab.eff_view();
        let cols = if eff == ViewMode::Details || eff == ViewMode::Content {
            1
        } else {
            let (min, gap) = eff.grid_min();
            (((width + gap) / (min + gap)).floor() as usize).max(1)
        };
        let key = (tab.id, tab.generation, tab.entries.len(), eff, tab.group_by.clone(), tab.collapsed.len(), cols);
        if self.layout_key.as_ref() == Some(&key) {
            return;
        }
        self.layout_key = Some(key);
        let mut layout = Vec::new();
        if eff == ViewMode::Details {
            if let Some(col) = tab.group_by.clone() {
                let mut current: Option<String> = None;
                for (i, e) in tab.entries.iter().enumerate() {
                    let label = group_label(&col, e, &self.props);
                    if current.as_deref() != Some(label.as_str()) {
                        layout.push(VItem::Group(label.clone()));
                        current = Some(label);
                    }
                    if !tab.collapsed.contains(current.as_deref().unwrap_or_default()) {
                        layout.push(VItem::Row(i));
                    }
                }
            } else {
                layout = (0..tab.entries.len()).map(VItem::Row).collect();
            }
        } else {
            let n = tab.entries.len();
            let mut i = 0;
            while i < n {
                let end = (i + cols).min(n);
                layout.push(VItem::Cards(i, end));
                i = end;
            }
        }
        let tab = &mut self.tabs[self.active];
        if tab.layout != layout {
            let old = tab.layout.len();
            if old == 0 || layout.is_empty() || tab.layout.first() != layout.first() && old != layout.len() {
                tab.list.reset(layout.len());
            } else {
                tab.list.splice(0..old, layout.len());
            }
            tab.layout = layout;
            self.layout_epoch += 1;
        }
    }

    /// Gives every not-yet-rendered list item its known height, so the scrollbar and scroll range
    /// cover the whole folder from the first frame instead of growing while scrolling (GPUI's list
    /// counts unrendered items as 0 px). Runs after the list's prepaint, since a width change
    /// there drops the hints; it only rebuilds the hints when something changed.
    fn list_hint_canvas(&self) -> impl IntoElement {
        let tab = self.tab();
        let state = tab.list.clone();
        let cards = matches!(tab.layout.first(), Some(VItem::Cards(..)));
        let row_h = self.row_height();
        let seen = self.list_hint.clone();
        let (tab_id, epoch) = (tab.id, self.layout_epoch);
        gpui::canvas(
            move |bounds, window, _| {
                let n = state.item_count();
                if n == 0 {
                    return;
                }
                let h = if cards {
                    // Card rows: the height of a rendered row (the first one lacks the top gap).
                    let ix = state.logical_scroll_top().item_ix.max(1).min(n - 1);
                    match state.bounds_for_item(ix) {
                        Some(b) => f32::from(b.size.height),
                        None => return,
                    }
                } else {
                    row_h
                };
                let key = (tab_id, epoch, f32::from(bounds.size.width).round() as i32, n, h.round() as i32);
                if seen.get() == Some(key) {
                    return;
                }
                seen.set(Some(key));
                state.clone().with_uniform_item_height(px(h));
                window.refresh();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    pub(super) fn viewport_width(&self) -> f32 {
        self.bounds.borrow().get("viewport").map(|b| f32::from(b.size.width) - 28.0).unwrap_or(800.0).max(100.0)
    }

    pub(super) fn ensure_props_all(&mut self, cx: &mut Context<Self>) {
        let paths: Vec<String> = self.tab().all_entries.iter().map(|e| e.path.clone()).collect();
        self.ensure_props(paths, cx);
    }

    pub(super) fn ensure_props(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let keys: Vec<String> = self.columns.iter().cloned().chain(self.tab().sort_and_group()).filter_map(|c| if let ColId::Prop(k) = c { Some(k) } else { None }).collect();
        if keys.is_empty() {
            return;
        }
        let missing: Vec<String> = paths.into_iter().filter(|p| !self.props_pending.contains(p) && keys.iter().any(|k| !self.props.get(p).is_some_and(|m| m.contains_key(k)))).collect();
        if missing.is_empty() {
            return;
        }
        for p in &missing {
            self.props_pending.insert(p.clone());
        }
        let task = cx.background_executor().spawn(async move { crate::win32::columns::get_values(&missing, &keys) });
        cx.spawn(async move |this, cx| {
            let values = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.props.len() > 512 {
                    this.props.clear();
                }
                for (path, map) in values {
                    this.props_pending.remove(&path);
                    this.props.entry(path).or_default().extend(map);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn header_menu(&mut self, clicked: Option<ColId>, position: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let mut quick = quick_columns(self.tab().path == super::places::RECYCLE_BIN);
        for c in &self.columns {
            if !quick.contains(c) {
                quick.push(c.clone());
            }
        }
        let mut entries = vec![
            menu::item("Size Column to Fit", {
                let c = clicked.clone();
                move |this, _, cx| {
                    if let Some(c) = &c {
                        this.fit_column(c, cx);
                    }
                }
            })
            .disabled(clicked.is_none())
            .entry(),
            menu::item("Size All Columns to Fit", |this, _, cx| this.fit_all_columns(cx)).entry(),
            MenuEntry::Sep,
        ];
        for c in quick {
            let shown = self.columns.contains(&c);
            let title = self.column_title(&c);
            let id = c.clone();
            entries.push(menu::item(title, move |this, _, cx| this.toggle_column(&id, cx)).check(shown).disabled(c == ColId::Name).entry());
        }
        entries.push(MenuEntry::Sep);
        entries.push(menu::item("More...", |this, window, cx| this.open_choose_details(window, cx)).entry());
        self.open_menu(MenuStyle::Classic, entries, position, None, cx);
    }

    pub(super) fn toggle_column(&mut self, c: &ColId, cx: &mut Context<Self>) {
        if *c == ColId::Name {
            return;
        }
        if let Some(i) = self.columns.iter().position(|x| x == c) {
            self.columns.remove(i);
            let tab = self.tab_mut();
            if tab.sort == *c {
                tab.sort = ColId::Name;
                tab.asc = true;
            }
            if tab.group_by.as_ref() == Some(c) {
                tab.group_by = None;
            }
        } else {
            self.columns.push(c.clone());
            self.ensure_props_all(cx);
        }
        self.resort(cx);
    }

    fn fit_width(&self, c: &ColId, char_px: f32, extra: f32, max: f32) -> f32 {
        let mut longest = self.column_title(c).chars().count().max(10);
        for e in self.tab().entries.iter().take(300) {
            let text = if *c == ColId::Name { self.display_name(e) } else { column_text(c, e, &self.props) };
            longest = longest.max(text.chars().count());
        }
        (longest as f32 * char_px + extra).clamp(c.min_width(), max).round()
    }

    fn fit_column(&mut self, c: &ColId, cx: &mut Context<Self>) {
        let w = self.fit_width(c, 7.2, if *c == ColId::Name { 56. } else { 36. }, 680.);
        self.col_widths.insert(c.clone(), w);
        cx.notify();
    }

    pub(super) fn fit_all_columns(&mut self, cx: &mut Context<Self>) {
        if self.tab().eff_view() != ViewMode::Details {
            return;
        }
        for c in self.columns.clone() {
            let w = self.fit_width(&c, 7.4, if c == ColId::Name { 56. } else { 26. }, 620.);
            self.col_widths.insert(c, w);
        }
        cx.notify();
    }

    fn column_filter_menu(&mut self, col: ColId, cx: &mut Context<Self>) {
        let mut values: Vec<String> = self.tab().all_entries.iter().map(|e| group_label(&col, e, &self.props)).collect::<HashSet<_>>().into_iter().collect();
        values.sort_by_key(|v| v.to_lowercase());
        let current = self.tab().col_filter.clone();
        let mut entries = vec![
            menu::item("All (clear filter)", |this, _, cx| {
                this.tab_mut().col_filter = None;
                this.resort(cx);
            })
            .radio(current.as_ref().is_none_or(|(c, _)| *c != col))
            .entry(),
            MenuEntry::Sep,
        ];
        for v in values.into_iter().take(24) {
            let on = current.as_ref().is_some_and(|(c, val)| *c == col && *val == v);
            let (c2, v2) = (col.clone(), v.clone());
            entries.push(menu::item(v, move |this, _, cx| {
                this.tab_mut().col_filter = Some((c2.clone(), v2.clone()));
                this.resort(cx);
            })
            .radio(on)
            .entry());
        }
        let key = format!("col-filter-{}", col.id());
        let b = self.bounds.borrow().get(&key).copied();
        if let Some(b) = b {
            self.open_menu(MenuStyle::Plain, entries, point(b.left() - px(120.), b.bottom() + px(4.)), Some(&key), cx);
        }
    }

    fn render_header(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let (sort, asc, filtered) = (self.tab().sort.clone(), self.tab().asc, self.tab().col_filter.as_ref().map(|(c, _)| c.clone()));
        let columns = self.columns.clone();
        let mut cells: Vec<AnyElement> = Vec::new();
        for (i, col) in columns.into_iter().enumerate() {
            let w = self.col_width(&col);
            let title: SharedString = self.column_title(&col).into();
            let is_filtered = filtered.as_ref() == Some(&col);
            let (c_sort, c_menu, c_filter, c_resize) = (col.clone(), col.clone(), col.clone(), col.clone());
            let filter_key = format!("col-filter-{}", col.id());
            let group = SharedString::from(format!("col-hdr-{i}"));
            let cell = div()
                    .id(("col", i))
                    .group(group.clone())
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .w(px(w))
                    .h_full()
                    .pl(px(8.))
                    .pr(px(2.))
                    .text_color(theme::c(0xcccccc))
                    .hover(|s| s.bg(theme::c(0x292929)).text_color(theme::c(0xffffff)))
.child(tracker(&self.bounds, format!("hdr-{}", col.id())))
                    .on_mouse_down(MouseButton::Left, cx.listener({
                        let c = col.clone();
                        move |this, e: &MouseDownEvent, _, _| {
                            this.suppress_header_click = false;
                            this.col_move = Some(super::interact::ColMove { col: c.clone(), start_x: f32::from(e.position.x), active: false, target: 0, shifts: Default::default(), gen: 0, snap: Vec::new() });
                        }
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if std::mem::take(&mut this.suppress_header_click) {
                            return;
                        }
                        this.sort_by(c_sort.clone(), cx);
                    }))
                    .when(self.col_move.as_ref().is_some_and(|m| m.active && m.col == col), |el| el.opacity(0.))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.header_menu(Some(c_menu.clone()), e.position, cx);
                    }))
                    .when(sort == col, |el| {
                        el.child(
                            div()
                                .absolute()
                                .top(px(2.))
                                .left_0()
                                .right_0()
                                .flex()
                                .justify_center()
                                .child(svg().path(if asc { assets::HDR_CHEV_UP } else { assets::HDR_CHEV_DOWN }).w(px(8.)).h(px(5.)).text_color(theme::c(0xa0a0a0))),
                        )
                    })
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(title))
                    .child(
                        div()
                            .id(("col-filter", i))
                            .group(SharedString::from(format!("colf-{i}")))
                            .cursor_pointer()
                            .relative()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .w(px(20.))
                            .h_full()
                            .border_l_1()
                            .text_size(px(12.))
                            .text_color(if is_filtered { self.accent_light } else { theme::c(0xa0a0a0) })
                            .when(is_filtered, |el| el.border_color(theme::ca(0xffffff17)))
                            .when(!is_filtered, |el| el.opacity(0.).border_color(theme::ca(0x00000000)).group_hover(group.clone(), |s| s.opacity(1.).border_color(theme::ca(0xffffff17))))
                            .hover(|s| s.bg(theme::ca(0xffffff1a)).text_color(theme::c(0xf3f3f3)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.column_filter_menu(c_filter.clone(), cx);
                            }))
                            .child(tracker(&self.bounds, filter_key))
                            .child(
                                svg()
                                    .path(assets::HDR_CHEV_DOWN)
                                    .w(px(8.))
                                    .h(px(5.))
                                    .text_color(if is_filtered { self.accent_light } else { theme::c(0xa0a0a0) })
                                    .group_hover(SharedString::from(format!("colf-{i}")), |s| s.text_color(theme::c(0xf3f3f3))),
                            ),
                    )
                    .child(div().absolute().right_0().top(px(5.)).bottom(px(5.)).w(px(1.)).bg(theme::ca(0xffffff24)))
                    .child(
                        div()
                            .id(("col-resize", i))
                            .absolute()
                            .top_0()
                            .right(px(-4.))
                            .w(px(8.))
                            .h_full()
                            .cursor(CursorStyle::ResizeLeftRight)
                            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let w = this.col_width(&c_resize);
                                this.col_drag = Some((c_resize.clone(), f32::from(e.position.x), w));
                            })),
                    )
                    .into_any_element();
            cells.push(self.col_shifted(cell, &col, &format!("h{i}"), true));
        }
        div()
            .id("details-header")
            .flex()
            .flex_none()
            .h(px(28.))
            .pl(px(10.))
            .pr(px(18.))
            .overflow_hidden()
            .text_size(px(12.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.header_menu(None, e.position, cx);
            }))
            .children(cells)
    }

    fn checkbox(&self, selected: bool) -> impl IntoElement {
        let accent = self.accent_light;
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(15.))
            .mr(px(4.))
            .rounded(px(3.))
            .border_1()
            .border_color(if selected { accent } else { theme::c(0x8a8a8a) })
            .when(selected, |el| el.bg(accent).child(super::icon_data::MENU_CHECK.render_wh(9., 8., theme::c(0x111111).into(), theme::c(0x111111).into())))
    }

    fn render_group(&mut self, label: String, first: bool, cx: &mut Context<Self>) -> AnyElement {
        let collapsed = self.tab().collapsed.contains(&label);
        let key = label.clone();
        div()
            .pt(px(if first { 0. } else { 6. }))
            .child(
                div()
                    .id(SharedString::from(format!("group-{label}")))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(28.))
                    .w(px(self.cols_total()))
                    .pt(px(2.))
                    .pr(px(6.))
                    .pl(px(2.))
                    .text_size(px(14.5))
                    .text_color(theme::c(0xffffff))
                    .bg(theme::c(0x191919))
                    .hover(|s| s.bg(theme::c(0x252525)).rounded(px(2.)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggled_chevron(format!("grp:{key}"));
                        let tab = this.tab_mut();
                        if !tab.collapsed.remove(&key) {
                            tab.collapsed.insert(key.clone());
                        }
                        this.relayout();
                        cx.notify();
                    }))
                    .child(
                        div().flex().flex_none().items_center().justify_center().size(px(14.)).mt(px(2.)).child(
                            {
                                let (from, to) = if collapsed { (0., -FRAC_PI_2) } else { (-FRAC_PI_2, 0.) };
                                let seq = self.chevron_anim(&format!("grp:{label}"));
                                super::anim::turn(
                                    svg().path(assets::GROUP_CHEVRON).w(px(11.)).h(px(7.)).text_color(theme::c(0xa1a1a1)),
                                    SharedString::from(format!("grp-chev-{}-{label}", seq.unwrap_or(0))),
                                    seq.is_some(),
                                    from,
                                    to,
                                    160,
                                )
                            },
                        ),
                    )
                    .child(label),
            )
            .into_any_element()
    }

    pub(super) fn row_events<E: InteractiveElement + StatefulInteractiveElement + Styled>(&self, el: E, ix: usize, cx: &mut Context<Self>) -> E {
        let entry = self.tab().entries.get(ix).cloned();
        let drop_dir = entry.as_ref().filter(|e| e.is_dir).map(|e| e.path.clone());
        let (drop_bg, drop_border) = self.drop_target_style();
        let el = match drop_dir {
            Some(dest) => el
                .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(drop_bg).border_1().border_color(drop_border))
                .on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                    cx.stop_propagation();
                    this.drop_paths(paths, dest.clone(), cx);
                })),
            None => el,
        };
        el.on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
            if *hovered {
                this.schedule_tip(ix, window, cx);
            } else {
                this.hide_tip(cx);
            }
        }))
        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.hide_tip(cx);
            if this.rename.as_ref().is_some_and(|r| this.tab().entries.get(ix).is_some_and(|en| en.path == r.path)) {
                return;
            }
            this.click_row(ix, e, window, cx);
            if e.click_count < 2 {
                this.begin_drag_pending(ix, e.position);
            }
        }))
        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
            cx.stop_propagation();
            this.row_context_menu(ix, e, window, cx);
        }))
        .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            if let Some(e) = this.tab().entries.get(ix).cloned() {
                if e.is_dir {
                    let active = this.active;
                    this.new_tab(e.path, cx);
                    this.active = active;
                    cx.notify();
                }
            }
        }))
    }

    fn render_row(&mut self, ix: usize, in_group: bool, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.tab();
        let e = tab.entries[ix].clone();
        let selected = tab.selected.contains(&e.path);
        let cut = self.cut_paths.contains(&e.path);
        let h = self.row_height();
        let total = self.cols_total();
        let indent = if in_group { 14. } else { 4. };
        let name: SharedString = self.display_name(&e).into();
        let icon = small_icon(cx, &e.path, e.is_dir);
        let columns = self.columns.clone();
        let last = columns.len() - 1;
        let mut row = div()
            .id(("row", ix))
            .flex()
            .flex_none()
            .items_center()
            .h(px(h))
            .w(px(total - indent - 5.))
            .ml(px(indent))
            .text_size(px(12.))
            .when(cut, |el| el.opacity(0.48));
        row = if selected { row.bg(theme::c(0x5a5a5a)).hover(|s| s.bg(theme::pick(0x707070, 0xcce8ff))) } else { row.bg(theme::c(0x191919)).hover(|s| s.bg(theme::c(0x333333))) };
        row = self.row_events(row, ix, cx);
        for (ci, col) in columns.iter().enumerate() {
            let mut w = self.col_width(col);
            if ci == 0 {
                w -= indent;
            }
            if ci == last {
                w -= 5.;
            }
            let cell = if *col == ColId::Name {
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .w(px(w))
                        .pl(px(4.))
                        .pr(px(10.))
                        .when(self.show_checkboxes, |el| el.child(self.checkbox(selected)))
                        .child(match icon.clone() {
                            Some(image) => img(image).size(px(16.)).flex_none().into_any_element(),
                            None => div().size(px(16.)).flex_none().into_any_element(),
                        })
                        .child(match self.is_renaming(&e.path).then(|| self.render_rename_box(false)).flatten() {
                            Some(b) => b,
                            None => div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(theme::c(0xffffff)).child(name.clone()).into_any_element(),
                        })
                        .into_any_element()
            } else {
                let text = column_text(col, &e, &self.props);
                let right = *col == ColId::Size;
                    div()
                        .flex()
                        .flex_none()
                        .when(right, |el| el.justify_end().pl(px(8.)).pr(px(6.)))
                        .when(!right, |el| el.px(px(8.)))
                        .w(px(w))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_color(theme::c(0xd2d2d2))
                        .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text))
                        .into_any_element()
            };
            row = row.child(self.col_shifted(cell, col, &format!("r{ix}-{ci}"), false));
        }
        row.into_any_element()
    }

    fn card_visual(&mut self, e: &Entry, view: ViewMode, cx: &mut Context<Self>) -> AnyElement {
        let (tw, th) = view.thumb_box();
        if e.is_image() {
            return img(std::path::PathBuf::from(&e.path)).w(px(tw)).h(px(th)).object_fit(ObjectFit::Cover).rounded(px(3.)).bg(theme::ca(0x00000059)).into_any_element();
        }
        if e.is_video() {
            let px_size = match view {
                ViewMode::XLarge => 256,
                ViewMode::Large => 160,
                _ => 112,
            };
            let thumb = shell_image(cx, &e.path, false, Kind::Thumb(px_size));
            let badge = small_icon(cx, &e.path, false);
            let badge_size = match view {
                ViewMode::XLarge => 28.,
                ViewMode::Large => 22.,
                _ => 18.,
            };
            return div()
                .relative()
                .w(px(tw))
                .h(px(th))
                .child(match thumb {
                    Some(t) => img(t).size_full().object_fit(ObjectFit::Cover).rounded(px(3.)).bg(theme::c(0x0d0d0d)).border_1().border_color(theme::ca(0xffffff24)).into_any_element(),
                    None => div().size_full().rounded(px(3.)).bg(theme::c(0x0d0d0d)).into_any_element(),
                })
                .when_some(badge, |el, b| el.child(img(b).absolute().right(px(-3.)).bottom(px(-3.)).size(px(badge_size))))
                .into_any_element();
        }
        let kind = if view == ViewMode::XLarge { Kind::Jumbo } else { Kind::Large };
        match shell_image(cx, &e.path, e.is_dir, kind) {
            Some(image) => img(image).w(px(tw)).h(px(th)).object_fit(ObjectFit::Contain).into_any_element(),
            None => div().w(px(tw)).h(px(th)).into_any_element(),
        }
    }

    fn render_card(&mut self, ix: usize, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.tab();
        let view = tab.eff_view();
        let e = tab.entries[ix].clone();
        let selected = tab.selected.contains(&e.path);
        let cut = self.cut_paths.contains(&e.path);
        let name: SharedString = self.display_name(&e).into();
        let checkbox = self.show_checkboxes;
        let mut card = div().id(("card", ix)).relative().flex().flex_none().border_1().when(cut, |el| el.opacity(0.48));
        card = if view == ViewMode::Content {
            card.w_full().max_w(px(820.)).rounded(px(3.))
        } else {
            card.w(px(width)).rounded(px(4.))
        };
        card = if selected {
            card.bg(theme::c(0x444444)).border_color(theme::ca(0xffffff24))
        } else {
            card.border_color(theme::ca(0x00000000)).hover(|s| s.bg(theme::pick(0x2a2a2a, 0xe5f3ff)))
        };
        if view == ViewMode::Content && !selected {
            card = card.child(div().absolute().left_0().right_0().bottom(px(-1.)).h(px(1.)).bg(theme::ca(0xffffff0d)));
        }
        card = self.row_events(card, ix, cx);
        let card = match view {
            ViewMode::XLarge | ViewMode::Large | ViewMode::Medium => card
                .flex_col()
                .items_center()
                .gap(px(6.))
                .px(px(6.))
                .py(px(8.))
                .when(checkbox, |el| el.child(div().absolute().top(px(6.)).left(px(6.)).child(self.checkbox(selected))))
                .child(self.card_visual(&e, view, cx))
                .child(match self.is_renaming(&e.path).then(|| self.render_rename_box(true)).flatten() {
                    // Keep the card's size; the box is drawn on top and may grow over the next row.
                    Some(b) => div()
                        .relative()
                        .w_full()
                        .child(div().w_full().text_center().text_size(px(12.)).line_height(gpui::relative(1.3)).line_clamp(2).overflow_hidden().text_color(theme::ca(0x00000000)).child(name))
                        .child(deferred(
                            // Spans the card's full outer width right under the icon; the selected card
                            // shows 1 px below it, as in File Explorer.
                            div().absolute().top(px(-4.)).left(px(-7.)).right(px(-7.)).pb(px(1.)).rounded_b(px(4.)).bg(theme::c(0x444444)).child(b),
                        ).with_priority(1))
                        .into_any_element(),
                    None => div().w_full().text_center().text_size(px(12.)).line_height(gpui::relative(1.3)).line_clamp(2).overflow_hidden().child(name).into_any_element(),
                }),
            ViewMode::Tiles => {
                let icon = shell_image(cx, &e.path, e.is_dir, Kind::Large);
                let sub = if e.is_dir { e.file_type.clone() } else { format!("{} • {}", e.file_type, format_bytes(e.size)) };
                card.items_center()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(6.))
                    .when(checkbox, |el| el.child(self.checkbox(selected)))
                    .child(match icon {
                        Some(i) => img(i).size(px(40.)).flex_none().object_fit(ObjectFit::Contain).into_any_element(),
                        None => div().size(px(40.)).flex_none().into_any_element(),
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(div().text_size(px(12.)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                            .child(div().text_size(px(11.)).text_color(theme::c(0xa0a0a0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(sub)),
                    )
            }
            ViewMode::Small | ViewMode::List => {
                let icon = small_icon(cx, &e.path, e.is_dir);
                card.items_center()
                    .gap(px(8.))
                    .h(px(28.))
                    .px(px(8.))
                    .py(px(4.))
                    .when(checkbox, |el| el.child(self.checkbox(selected)))
                    .child(match icon {
                        Some(i) => img(i).size(px(16.)).flex_none().into_any_element(),
                        None => div().size(px(16.)).flex_none().into_any_element(),
                    })
                    .child(div().flex_1().min_w_0().text_size(px(12.)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
            }
            ViewMode::Content | ViewMode::Details => {
                let icon = shell_image(cx, &e.path, e.is_dir, Kind::Large);
                card.h(px(52.))
                    .items_center()
                    .justify_between()
                    .gap(px(14.))
                    .px(px(12.))
                    .py(px(6.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .min_w_0()
                            .flex_1()
                            .when(checkbox, |el| el.child(self.checkbox(selected)))
                            .child(match icon {
                                Some(i) => img(i).size(px(32.)).flex_none().object_fit(ObjectFit::Contain).into_any_element(),
                                None => div().size(px(32.)).flex_none().into_any_element(),
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .min_w_0()
                                    .gap(px(1.))
                                    .child(div().text_size(px(12.5)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                                    .child(div().text_size(px(11.5)).text_color(theme::c(0x9e9e9e)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(e.file_type.clone())),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .w(px(230.))
                            .gap(px(1.))
                            .text_size(px(11.5))
                            .text_color(theme::c(0xa8a8a8))
                            .child(format!("Date modified: {}", format_date(e.modified)))
                            .when(!e.is_dir, |el| el.child(format!("Size: {}", format_bytes(e.size)))),
                    )
            }
        };
        card.into_any_element()
    }

    fn render_vitem(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let el = self.render_vitem_inner(ix, cx);
        let Some((kind, seq)) = self.tab().nav_anim else { return el };
        // Options → Folder animations turns these off in folders only; Home and This PC always animate.
        let dashboard = matches!(self.tab().path.as_str(), super::places::HOME | super::places::THIS_PC);
        if !dashboard && !super::dialog::folder_animations() {
            return el;
        }
        let first = self.anim_first;
        if ix < first {
            return el;
        }
        let id = SharedString::from(format!("vi-{seq}-{ix}"));
        match self.tab().layout.get(ix) {
            Some(VItem::Cards(start, _)) if *start < 90 => super::anim::card_enter(el, id, kind, *start, 24),
            Some(VItem::Cards(..)) => el,
            _ => super::anim::row_enter(el, id, kind, ix - first),
        }
    }

    fn render_vitem_inner(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(item) = self.tab().layout.get(ix).cloned() else { return div().into_any_element() };
        let grouped = self.tab().group_by.is_some();
        match item {
            VItem::Group(label) => self.render_group(label, ix == 0, cx),
            VItem::Row(i) => self.render_row(i, grouped, cx),
            VItem::Cards(start, end) => {
                let view = self.tab().eff_view();
                if view == ViewMode::Content {
                    return div().px(px(6.)).when(ix == 0, |el| el.pt(px(2.))).child(self.render_card(start, 0., cx)).into_any_element();
                }
                let (min, gap) = view.grid_min();
                let width = self.viewport_width();
                let cols = (((width + gap) / (min + gap)).floor() as usize).max(1);
                let card_w = ((width - gap * (cols as f32 - 1.)) / cols as f32).floor();
                let cards: Vec<AnyElement> = (start..end).map(|i| self.render_card(i, card_w, cx)).collect();
                div().flex().items_start().gap(px(gap)).when(ix > 0, |el| el.pt(px(gap))).children(cards).into_any_element()
            }
        }
    }

    pub(super) fn scrollbar_metrics(&self) -> Option<(f32, f32)> {
        let state = &self.tab().list;
        let view = f32::from(state.viewport_bounds().size.height);
        let max = f32::from(state.max_offset_for_scrollbar().y);
        if max <= 0.5 || view <= 0.0 {
            return None;
        }
        let content = view + max;
        let track = (view + self.sb_hdr - 4.0 - 32.0).max(1.0);
        let height = (track * view / content).max(28.0).min(track);
        let offset = -f32::from(state.scroll_px_offset_for_scrollbar().y);
        let top = 18.0 + (track - height) * (offset / max).clamp(0.0, 1.0);
        Some((top, height))
    }

    /// 0 → 1 while the bar becomes "active" (hovered or dragged), animated like the 0.1.0 CSS transitions.
    fn sb_level(&self, dragging: bool) -> (f32, f32, u64) {
        let on = self.sb_hover || dragging;
        let to = if on { 1.0 } else { 0.0 };
        (1.0 - to, to, self.sb_fade)
    }

    fn render_scrollbar(&mut self, top: f32, height: f32, dragging: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (from, to, seq) = self.sb_level(dragging);
        let animate = seq > 0;
        let track = div()
            .id("vp-scrollbar")
            .absolute()
            .top(px(-self.sb_hdr))
            .bottom_0()
            .right(px(-self.pane_slide_offset()))
            .w(px(17.))
            .child(tracker(&self.bounds, "vp-scrollbar"))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if this.sb_hover != *hovered {
                    this.sb_hover = *hovered;
                    this.sb_fade += 1;
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                // Click on the track jumps there (0.1.0: ratio of the track height).
                cx.stop_propagation();
                let Some(b) = this.bounds.borrow().get("vp-scrollbar").copied() else { return };
                let top = f32::from(b.top()) + 18.0;
                let height = (f32::from(b.size.height) - 36.0).max(1.0);
                let y = f32::from(e.position.y);
                if y < top || y > top + height {
                    return;
                }
                let state = this.tab().list.clone();
                let max = f32::from(state.max_offset_for_scrollbar().y);
                let next = ((y - top) / height).clamp(0.0, 1.0) * max;
                state.set_offset_from_scrollbar(point(px(0.), px(-next)));
                // Keep the button down and move: the thumb follows (a drag that starts here).
                this.thumb_drag = Some((y, next));
                cx.notify();
            }))
            .child(self.scroll_arrow(true, from, to, seq, cx))
            .child(self.scroll_arrow(false, from, to, seq, cx));
        let thumb = div()
            .id("vp-thumb")
            .absolute()
            .top(px(top))
            .h(px(height))
            .rounded(px(3.))
            .bg(if theme::is_light() { gpui::rgb(if dragging { 0x707070 } else if to > 0.5 { 0x868686 } else { 0x8a8a8a }) } else { gpui::rgb(if dragging { 0xb5b5b5 } else if to > 0.5 { 0x959595 } else { 0x8e8e8e }) })
            .hover(|s| s.bg(theme::c(0xb5b5b5)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let offset = -f32::from(this.tab().list.scroll_px_offset_for_scrollbar().y);
                this.thumb_drag = Some((f32::from(e.position.y), offset));
                cx.notify();
            }));
        let ease = super::anim::css_bezier(0.25, 0.1, 0.25, 1.0);
        let thumb = if animate {
            let e2 = ease.clone();
            thumb
                .with_animation(("sb-thumb", seq as usize), Animation::new(Duration::from_millis(120)), move |el, t| {
                    let k = from + (to - from) * e2(t);
                    el.w(px(2. + 4. * k)).right(px(7. - 2. * k))
                })
                .into_any_element()
        } else {
            thumb.w(px(2. + 4. * to)).right(px(7. - 2. * to)).into_any_element()
        };
        let track = track.child(thumb);
        if animate {
            track
                .with_animation(("sb-track", seq as usize), Animation::new(Duration::from_millis(140)), move |el, t| {
                    let k = from + (to - from) * ease(t);
                    el.bg({ let mut c = theme::ca(0x171717ff); c.a *= k; c })
                })
                .into_any_element()
        } else {
            track.when(to > 0.5, |el| el.bg(theme::ca(0x171717ff))).into_any_element()
        }
    }

    /// `win-sb-btn`: native 8×6 rounded triangle (#959595), fading in/out with the bar;
    /// press scrolls 48 px, held repeats every 32 ms.
    fn scroll_arrow(&mut self, up: bool, from: f32, to: f32, seq: u64, cx: &mut Context<Self>) -> AnyElement {
        let icon = if up { assets::SB_UP } else { assets::SB_DOWN };
        let group = if up { "vp-sb-up-g" } else { "vp-sb-down-g" };
        let el = div()
            .id(if up { "vp-sb-up" } else { "vp-sb-down" })
            .absolute()
            .left_0()
            .flex()
            .justify_center()
            .w(px(17.))
            // The 8 px arrow sits on the thumb's axis (x 5..13, like the 6 px thumb at 6..12).
            .pl(px(1.))
            .h(px(17.))
            .group(group)
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.arrow_seq += 1;
                let seq = this.arrow_seq;
                this.arrow_hold = Some(seq);
                let delta = if up { -48.0 } else { 48.0 };
                this.tab().list.scroll_by(px(delta));
                cx.notify();
                cx.spawn(async move |this, cx| loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(32)).await;
                    let held = this
                        .update(cx, |this, cx| {
                            if this.arrow_hold != Some(seq) {
                                return false;
                            }
                            this.tab().list.scroll_by(px(delta));
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    if !held {
                        break;
                    }
                })
                .detach();
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                if !*hovered {
                    this.arrow_hold = None;
                }
            }))
            .child(svg().path(icon).w(px(8.)).h(px(6.)).text_color(theme::c(0x959595)).group_hover(group, |s| s.text_color(theme::c(0xd0d0d0))));
        let el = if up { el.top_0().items_start().pt(px(6.)) } else { el.bottom_0().items_end().pb(px(6.)) };
        if seq > 0 {
            el.with_animation((if up { "sb-up-fade" } else { "sb-down-fade" }, seq as usize), Animation::new(Duration::from_millis(120)), move |el, t| {
                el.opacity(from + (to - from) * t)
            })
            .into_any_element()
        } else {
            el.opacity(to).into_any_element()
        }
    }

    pub(super) fn drag_thumb(&mut self, y: f32, cx: &mut Context<Self>) {
        let Some((start_y, start_offset)) = self.thumb_drag else { return };
        let state = self.tab().list.clone();
        let view = f32::from(state.viewport_bounds().size.height);
        let max = f32::from(state.max_offset_for_scrollbar().y);
        let track = (view + self.sb_hdr - 4.0 - 32.0).max(1.0);
        let content = view + max;
        let height = (track * view / content).max(28.0).min(track);
        let ratio = if track > height { max / (track - height) } else { 0.0 };
        let next = (start_offset + (y - start_y) * ratio).clamp(0.0, max);
        state.set_offset_from_scrollbar(point(px(0.), px(-next)));
        cx.notify();
    }

    pub(super) fn render_details(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.relayout();
        let tab = self.tab();
        let empty = tab.entries.is_empty();
        let view = tab.eff_view();
        let message = if tab.loading && empty {
            Some("Loading…".to_string())
        } else if empty {
            Some(tab.error.clone().unwrap_or_else(|| if tab.search.is_some() { "No items match your search.".to_string() } else { "This folder is empty.".to_string() }))
        } else {
            None
        };
        let state = tab.list.clone();
        let count = tab.layout.len();
        self.anim_first = state.logical_scroll_top().item_ix;
        let mut pane = div()
            .id("content-pane")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .bg(theme::c(0x191919))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, window, cx| {
                this.hide_tip(cx);
                if !e.modifiers.control {
                    this.clear_selection(window, cx);
                } else {
                    window.focus(&this.focus, cx);
                }
                this.start_marquee(e.position, e.modifiers.control);
            }))
            .on_scroll(cx.listener(|this, e: &gpui::ScrollEvent, _, cx| {
                this.hide_tip(cx);
                if e.modifiers.control {
                    cx.stop_propagation();
                    let dy = f32::from(e.delta.pixel_delta(px(20.)).y);
                    this.ctrl_wheel(dy > 0., cx);
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| this.background_menu(e.position, window, cx)));
        if self.tab().search.is_none() && matches!(self.tab().path.as_str(), super::places::HOME | super::places::THIS_PC) {
            return pane.child(self.render_dashboard(cx));
        }
        if view == ViewMode::Details && !empty {
            pane = pane.child(self.render_header(cx));
        }
        if let Some(message) = message {
            return pane.child(div().flex().flex_col().items_center().pt(px(56.)).px(px(20.)).text_size(px(13.)).text_color(theme::c(0xa0a0a0)).child(message));
        }
        let has_prop_cols = self.columns.iter().any(|c| matches!(c, ColId::Prop(_)))
            || self.tab().sort_and_group().into_iter().any(|c| matches!(c, ColId::Prop(_)));
        if has_prop_cols {
            let visible: Vec<String> = {
                let range = state.logical_scroll_top().item_ix;
                let tab = self.tab();
                tab.layout
                    .iter()
                    .skip(range)
                    .take(80)
                    .flat_map(|v| match v {
                        VItem::Row(i) => vec![*i],
                        VItem::Cards(a, b) => (*a..*b).collect(),
                        VItem::Group(_) => vec![],
                    })
                    .filter_map(|i| tab.entries.get(i).map(|e| e.path.clone()))
                    .collect()
            };
            self.ensure_props(visible, cx);
        }
        // Like Explorer, the bar runs the full height, alongside the column header too.
        self.sb_hdr = if view == ViewMode::Details { 28.0 } else { 0.0 };
        let thumb = self.scrollbar_metrics();
        let dragging = self.thumb_drag.is_some();
        let _ = count;
        let current = self.tab().path.clone();
        let accent = self.drop_target_style().1;
        let droppable = !super::places::Places::is_virtual(&current);
        pane.child(
            div()
                .id("viewport")
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .when(droppable, |el| {
                    el.drag_over::<ExternalPaths>(move |s, _, _, _| s.border_2().border_color(accent)).on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                        this.drop_paths(paths, current.clone(), cx);
                    }))
                })
                .child(tracker(&self.bounds, "viewport"))
                .child(
                    list(state, cx.processor(|this, ix: usize, _window, cx| this.render_vitem(ix, cx)))
                        .flex_1()
                        .pt(px(4.))
                        .pb(px(8.))
                        .pl(px(10.))
                        .pr(px(18.)),
                )
                .child(self.list_hint_canvas())
                .when_some(thumb, |el, (top, height)| el.child(self.render_scrollbar(top, height, dragging, cx))),
        )
    }
}

use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use gpui::{
    div, img, prelude::*, Animation, AnimationExt, ExternalPaths, Window, px, svg, AnyElement, Context, CursorStyle, MouseButton, MouseDownEvent, SharedString,
};

use super::theme;
use super::assets;
use super::explorer::Explorer;
use super::icons::small_icon;
use super::places::{Places, GALLERY, HOME, RECYCLE_BIN, THIS_PC};

const LIBRARIES: &str = "::libraries";
const LIBRARIES_ICON: &str = "__libraries";

pub struct NavRow {
    label: String,
    path: String,
    icon: String,
    depth: usize,
    expandable: bool,
    pinned: bool,
    parent: String,
}

/// Drag-to-reorder of a pinned Quick access row (like column headers): the row lifts and follows
/// the pointer, the rows it passes slide over by one row height.
pub struct NavMove {
    pub path: String,
    pub from: usize,
    pub start_y: f32,
    pub active: bool,
    pub target: usize,
    /// Each pinned row's vertical offset (animated from, to) and the slide generation.
    pub shifts: std::collections::HashMap<String, (f32, f32)>,
    pub gen: u64,
}

const NAV_ROW_H: f32 = 24.;

pub enum NavItem {
    Row(NavRow),
    Divider,
}

impl Explorer {
    fn icon_for(&self, path: &str) -> String {
        let normalized = self.places.normalize(path);
        match normalized.as_str() {
            RECYCLE_BIN => self.places.icon_key(RECYCLE_BIN),
            THIS_PC | HOME | GALLERY => self.places.icon_key(&normalized),
            _ => self.places.icon_key(&normalized),
        }
    }

    fn tree_children(&mut self, parent: &str) -> Vec<(String, String)> {
        if let Some(kids) = self.tree.get(parent) {
            return kids.clone();
        }
        let kids: Vec<(String, String)> = crate::win32::fs::list_subdirectories(parent, self.show_hidden)
            .unwrap_or_default()
            .into_iter()
            .map(|d| (d.name, d.path))
            .collect();
        if self.tree.len() >= 64 {
            self.tree.clear();
        }
        self.tree.insert(parent.to_string(), kids.clone());
        kids
    }

    fn push_tree(&mut self, items: &mut Vec<NavItem>, parent: &str, depth: usize) {
        for (name, path) in self.tree_children(parent) {
            let expanded = self.expanded.contains(&path);
            items.push(NavItem::Row(NavRow { label: name, icon: path.clone(), path: path.clone(), depth, expandable: true, pinned: false, parent: parent.to_string() }));
            if expanded {
                self.push_tree(items, &path, depth + 1);
            }
        }
    }

    fn nav_items(&mut self) -> Vec<NavItem> {
        let mut items = vec![
            NavItem::Row(NavRow { label: HOME.into(), path: HOME.into(), icon: "__home".into(), depth: 0, expandable: false, pinned: false, parent: String::new() }),
            NavItem::Row(NavRow { label: GALLERY.into(), path: GALLERY.into(), icon: "__gallery".into(), depth: 0, expandable: false, pinned: false, parent: String::new() }),
            NavItem::Divider,
        ];
        for (label, path) in self.places.quick_access.clone() {
            let icon = self.icon_for(&path);
            items.push(NavItem::Row(NavRow { label, path: self.places.normalize(&path), icon, depth: 0, expandable: false, pinned: true, parent: String::new() }));
        }
        items.push(NavItem::Divider);
        self.expand_to_current();
        if self.nav_show_all {
            // "Show all folders": everything hangs off a Desktop root, like File Explorer.
            let desktop = self.places.known.desktop.clone();
            let home = self.places.known.home.clone();
            items.push(NavItem::Row(NavRow { label: "Desktop".into(), path: desktop.clone(), icon: "__desktop".into(), depth: 0, expandable: true, pinned: false, parent: String::new() }));
            if self.expanded.contains(&desktop) {
                if !home.is_empty() {
                    let label = home.rsplit('\\').next().unwrap_or(&home).to_string();
                    items.push(NavItem::Row(NavRow { label, path: home.clone(), icon: home.clone(), depth: 1, expandable: true, pinned: false, parent: desktop.clone() }));
                    if self.expanded.contains(&home) {
                        self.push_tree(&mut items, &home, 2);
                    }
                }
                self.push_this_pc(&mut items, 1, &desktop);
                if self.nav_show_libraries {
                    self.push_libraries(&mut items, 1, &desktop);
                }
                items.push(NavItem::Row(NavRow { label: RECYCLE_BIN.into(), path: RECYCLE_BIN.into(), icon: self.places.icon_key(RECYCLE_BIN), depth: 1, expandable: false, pinned: false, parent: desktop.clone() }));
                self.push_tree(&mut items, &desktop, 1);
            }
            return items;
        }
        self.push_this_pc(&mut items, 0, "");
        let pc_open = self.expanded.contains(THIS_PC);
        let drives: Vec<(String, String, bool)> = self.places.drives.iter().map(|d| (d.name.clone(), d.path.clone(), d.system)).collect();
        for (name, path, system) in &drives {
            if !system {
                items.push(NavItem::Row(NavRow { label: name.clone(), path: path.clone(), icon: path.clone(), depth: 0, expandable: true, pinned: false, parent: String::new() }));
                if self.expanded.contains(path) && !pc_open {
                    self.push_tree(&mut items, path, 1);
                }
            }
        }
        if self.nav_show_libraries {
            self.push_libraries(&mut items, 0, "");
        }
        // Like Explorer: Network, and Linux when WSL has a distribution.
        items.push(NavItem::Row(NavRow { label: super::places::NETWORK.into(), path: super::places::NETWORK.into(), icon: "__network".into(), depth: 0, expandable: false, pinned: false, parent: String::new() }));
        if self.has_linux {
            items.push(NavItem::Row(NavRow { label: super::places::LINUX.into(), path: super::places::LINUX.into(), icon: "__linux".into(), depth: 0, expandable: false, pinned: false, parent: String::new() }));
        }
        items
    }

    fn push_this_pc(&mut self, items: &mut Vec<NavItem>, depth: usize, parent: &str) {
        items.push(NavItem::Row(NavRow { label: THIS_PC.into(), path: THIS_PC.into(), icon: "__thispc".into(), depth, expandable: true, pinned: false, parent: parent.to_string() }));
        if !self.expanded.contains(THIS_PC) {
            return;
        }
        let drives: Vec<(String, String)> = self.places.drives.iter().map(|d| (d.name.clone(), d.path.clone())).collect();
        for (name, path) in drives {
            items.push(NavItem::Row(NavRow { label: name, path: path.clone(), icon: path.clone(), depth: depth + 1, expandable: true, pinned: false, parent: THIS_PC.to_string() }));
            if self.expanded.contains(&path) {
                self.push_tree(items, &path, depth + 2);
            }
        }
    }

    /// Libraries from `%APPDATA%\Microsoft\Windows\Libraries`, each opening its main folder.
    fn library_items(&mut self) -> Vec<(String, String)> {
        if let Some(found) = self.tree.get(LIBRARIES) {
            return found.clone();
        }
        let k = &self.places.known;
        let mut out = Vec::new();
        let dir = std::env::var("APPDATA").map(|a| std::path::PathBuf::from(a).join("Microsoft\\Windows\\Libraries")).ok();
        let mut names: Vec<String> = dir
            .and_then(|d| std::fs::read_dir(d).ok())
            .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".library-ms").map(str::to_string)).collect())
            .unwrap_or_default();
        names.sort_by_key(|n| n.to_lowercase());
        for name in names {
            let path = match name.as_str() {
                "Documents" => k.documents.clone(),
                "Music" => k.music.clone(),
                "Pictures" => k.pictures.clone(),
                "Videos" => k.videos.clone(),
                "Camera Roll" | "Saved Pictures" => format!("{}\\{}", k.pictures, name),
                _ => String::new(),
            };
            if !path.is_empty() && std::path::Path::new(&path).is_dir() {
                out.push((name, path));
            }
        }
        self.tree.insert(LIBRARIES.to_string(), out.clone());
        out
    }

    fn push_libraries(&mut self, items: &mut Vec<NavItem>, depth: usize, parent: &str) {
        items.push(NavItem::Row(NavRow { label: "Libraries".into(), path: LIBRARIES.into(), icon: LIBRARIES_ICON.into(), depth, expandable: true, pinned: false, parent: parent.to_string() }));
        if !self.expanded.contains(LIBRARIES) {
            return;
        }
        for (name, path) in self.library_items() {
            let icon = self.icon_for(&path);
            items.push(NavItem::Row(NavRow { label: name, path: path.clone(), icon, depth: depth + 1, expandable: true, pinned: false, parent: LIBRARIES.to_string() }));
            if self.expanded.contains(&path) {
                self.push_tree(items, &path, depth + 2);
            }
        }
    }

    /// "Expand to current folder": open every tree node above the current folder, once per location.
    fn expand_to_current(&mut self) {
        let cur = self.tab().path.clone();
        if !self.nav_expand_current || self.nav_expanded_for == cur {
            return;
        }
        self.nav_expanded_for = cur.clone();
        if !Places::is_real(&cur) {
            return;
        }
        self.nav_reveal = true;
        let mut chain = Vec::new();
        let mut p = cur.trim_end_matches('\\').to_string();
        while let Some(i) = p.rfind('\\') {
            p.truncate(i);
            chain.push(if p.len() == 2 { format!("{p}\\") } else { p.clone() });
            if p.len() <= 2 {
                break;
            }
        }
        let under = |base: &str| !base.is_empty() && cur.to_lowercase().starts_with(&format!("{}\\", base.to_lowercase()));
        let known = self.places.known.clone();
        if self.nav_show_all {
            self.expanded.insert(known.desktop.clone());
            let base = if under(&known.desktop) {
                known.desktop.clone()
            } else if under(&known.home) {
                self.expanded.insert(known.home.clone());
                known.home.clone()
            } else {
                self.expanded.insert(THIS_PC.to_string());
                String::new()
            };
            for c in chain {
                if base.is_empty() || c.to_lowercase().starts_with(&base.to_lowercase()) {
                    self.expanded.insert(c);
                }
            }
            return;
        }
        let root = chain.last().cloned().unwrap_or_else(|| cur.clone());
        if self.places.drives.iter().any(|d| d.system && d.path.eq_ignore_ascii_case(&root)) {
            self.expanded.insert(THIS_PC.to_string());
        }
        self.expanded.extend(chain);
    }

    fn sidebar_background_menu(&mut self, position: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let items = vec![
            super::menu::item("Show libraries", |this, _, cx| {
                this.nav_show_libraries = !this.nav_show_libraries;
                cx.notify();
            })
            .check(self.nav_show_libraries)
            .entry(),
            super::menu::item("Show all folders", |this, _, cx| {
                this.nav_show_all = !this.nav_show_all;
                this.nav_expanded_for.clear();
                cx.notify();
            })
            .check(self.nav_show_all)
            .entry(),
            super::menu::item("Expand to current folder", |this, _, cx| {
                this.nav_expand_current = !this.nav_expand_current;
                this.nav_expanded_for.clear();
                cx.notify();
            })
            .check(self.nav_expand_current)
            .entry(),
        ];
        self.open_menu(super::menu::MenuStyle::Classic, items, position, None, cx);
    }

    fn toggle_tree(&mut self, path: String, cx: &mut Context<Self>) {
        if !self.expanded.remove(&path) {
            self.expanded.insert(path.clone());
            // `tree-enter`: the new children fade in from 6 px above, 10 ms apart.
            self.tree_seq += 1;
            let seq = self.tree_seq;
            self.tree_anim = Some((path, seq));
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(700)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.tree_anim.as_ref().is_some_and(|t| t.1 == seq) {
                        this.tree_anim = None;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    fn render_nav_row(&mut self, index: usize, row: NavRow, current: &str, cx: &mut Context<Self>) -> AnyElement {
        let active = current.eq_ignore_ascii_case(&row.path);
        let expanded = self.expanded.contains(&row.path);
        let icon = small_icon(cx, &row.icon, true);
        let pin = if row.pinned { small_icon(cx, "__pin", false) } else { None };
        let path = row.path.clone();
        let middle_path = row.path.clone();
        let toggle_path = row.path.clone();
        let label: SharedString = row.label.into();
        let mut chevron = div()
            .id(("nav-chevron", index))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(14.))
            .rounded(px(3.));
        if row.expandable {
            let (from, to) = if expanded { (0., FRAC_PI_2) } else { (FRAC_PI_2, 0.) };
            let key = format!("nav:{}", row.path);
            let toggled = self.chevron_anim(&key);
            chevron = chevron
                .cursor_pointer()
                .hover(|s| s.bg(theme::ca(0xffffff14)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggled_chevron(format!("nav:{}", toggle_path));
                    this.toggle_tree(toggle_path.clone(), cx);
                }))
                .child(super::anim::turn(
                    svg().path(assets::TREE_CHEVRON).size(px(9.)).text_color(theme::pick(0xd9d9d9, 0x5f5f5f)),
                    SharedString::from(format!("{key}-{}", toggled.unwrap_or(0))),
                    toggled.is_some(),
                    from,
                    to,
                    180,
                ));
        }
        let mut el = div()
            .id(("nav", index))
            .flex()
            .flex_none()
            .items_center()
            .h(px(24.))
            .mx(px(2.))
            .rounded(px(4.))
            .pl(px(6. + row.depth as f32 * 14.))
            .pr(px(0.))
            .text_color(theme::c(0xffffff))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if std::mem::take(&mut this.suppress_nav_click) {
                    return;
                }
                if path == LIBRARIES {
                    this.toggle_tree(path.clone(), cx);
                } else {
                    this.navigate(path.clone(), cx);
                }
            }))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                let active = this.active;
                this.new_tab(middle_path.clone(), cx);
                this.active = active;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, cx.listener({
                let path = row.path.clone();
                let pinned = row.pinned;
                move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.sidebar_menu(path.clone(), pinned, e, window, cx);
                }
            }));
        if Places::is_real(&row.path) || row.path == RECYCLE_BIN {
            let dest = row.path.clone();
            let (bg, border) = self.drop_target_style();
            el = el.drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(bg).border_1().border_color(border)).on_drop(cx.listener(move |this, paths: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                this.drop_paths(paths, dest.clone(), cx);
            }));
        }
        if row.pinned {
            let drag_path = row.path.clone();
            let moving = self.nav_move.as_ref().is_some_and(|m| m.active && m.path == row.path);
            el = el
                .relative()
                .child(super::menu::tracker(&self.bounds, format!("qa-{}", row.path)))
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, _| {
                    this.suppress_nav_click = false;
                    if let Some(from) = this.places.quick_access.iter().position(|(_, p)| this.places.normalize(p) == drag_path) {
                        this.nav_move = Some(NavMove { path: drag_path.clone(), from, start_y: f32::from(e.position.y), active: false, target: from, shifts: Default::default(), gen: 0 });
                    }
                }))
                .when(moving, |el| el.opacity(0.));
        }
        el = if active { el.bg(theme::c(0x525252)) } else { el.bg(theme::c(0x191919)).hover(|s| s.bg(theme::c(0x2d2d2d))) };
        // Native nav pane: chevron, 6 px, 16 px icon, 5 px, label; pins sit at the right edge.
        el.child(chevron)
            .child(match icon {
                Some(image) => img(image).size(px(16.)).flex_none().ml(px(4.)).into_any_element(),
                None => div().size(px(16.)).flex_none().ml(px(4.)).into_any_element(),
            })
            .child(div().flex_1().min_w_0().ml(px(5.)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.)).child(label))
            .when_some(pin, |el, pin| el.child(img(pin).size(px(16.)).flex_none()))
            .into_any_element()
    }

    pub(super) fn render_sidebar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.tab().path.clone();
        let items = self.nav_items();
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut tree_rank = 0usize;
        for (i, item) in items.into_iter().enumerate() {
            match item {
                NavItem::Divider => rows.push(div().h(px(1.)).ml(px(10.)).mr(px(9.)).mt(px(12.)).mb(px(11.)).bg(theme::pick(0x383838, 0xe5e5e5)).into_any_element()),
                NavItem::Row(row) => {
                    if self.nav_reveal && current.eq_ignore_ascii_case(&row.path) {
                        self.nav_reveal = false;
                        self.nav_scroll.scroll_to_item(rows.len());
                    }
                    let anim = self.tree_anim.clone().filter(|(p, _)| *p == row.parent);
                    let shift = if row.pinned { self.nav_move.as_ref().filter(|m| m.active).and_then(|m| m.shifts.get(&row.path).map(|s| (*s, m.gen))) } else { None };
                    let key = row.path.clone();
                    let el = self.render_nav_row(i, row, &current, cx);
                    let el = match shift {
                        Some(((from, to), gen)) if from != to => {
                            let ease = super::anim::fluent_out();
                            div()
                                .relative()
                                .flex_none()
                                .child(el)
                                .with_animation(SharedString::from(format!("ns-{key}-{gen}")), Animation::new(Duration::from_millis(180)), move |el, t| el.top(px(from + (to - from) * ease(t))))
                                .into_any_element()
                        }
                        Some(((_, to), _)) => div().relative().flex_none().top(px(to)).child(el).into_any_element(),
                        None => el,
                    };
                    rows.push(match anim {
                        Some((_, seq)) => {
                            let stagger = tree_rank;
                            tree_rank += 1;
                            let delay = stagger.min(12) as f32 * 10.0;
                            let ease = super::anim::fluent_out();
                            div()
                                .relative()
                                .child(el)
                                .with_animation(SharedString::from(format!("tree-{seq}-{i}")), Animation::new(Duration::from_millis(175 + delay as u64)), move |el, t| {
                                    let local = ((t * (175.0 + delay) - delay) / 175.0).clamp(0.0, 1.0);
                                    let e = ease(local);
                                    el.opacity(e).top(px(-6.0 * (1.0 - e)))
                                })
                                .into_any_element()
                        }
                        None => el,
                    });
                }
            }
        }
        let edge = self.sidebar_w;
        div()
            .relative()
            .flex()
            .flex_none()
            // File Explorer's soft pane edge: a darker column and two dim ones around the 1 px line.
            .child(
                div()
                    .id("sidebar")
                    .flex()
                    .flex_col()
                    .w(px(self.sidebar_w))
                    .h_full()
                    .pt(px(4.))
                    .pb(px(12.))
                    .bg(theme::c(0x191919))
                    .border_r_1()
                    .border_color(theme::c(0x2b2b2b))
                    .overflow_y_scroll()
                    .track_scroll(&self.nav_scroll)
                    .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.sidebar_background_menu(e.position, cx);
                    }))
                    .children(rows),
            )
            .child(
                div()
                    .id("splitter")
                    .w(px(3.))
                    .h_full()
                    .ml(px(-2.))
                    .cursor(CursorStyle::ResizeLeftRight)
                    .hover(|s| s.bg(theme::ca(0x60cdff61)))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.splitter_drag = Some((f32::from(e.position.x), this.sidebar_w));
                    })),
            )
            // File Explorer's soft pane edge (drawn over the pane): a darker column and two dim ones around the 1 px line.
            .child(div().absolute().top_0().bottom_0().left(px(edge - 3.)).w(px(1.)).bg(theme::pick(0x131313, 0xf0f0f0)))
            .child(div().absolute().top_0().bottom_0().left(px(edge - 2.)).w(px(1.)).bg(theme::pick(0x202020, 0xf5f5f5)))
            .child(div().absolute().top_0().bottom_0().left(px(edge)).w(px(1.)).bg(theme::pick(0x202020, 0xf5f5f5)))
    }
}

impl Explorer {
    pub(super) fn nav_move_update(&mut self, y: f32, cx: &mut Context<Self>) {
        let n = self.places.quick_access.len();
        let Some(mv) = self.nav_move.as_mut() else { return };
        let dy = y - mv.start_y;
        if !mv.active && dy.abs() < 5. {
            return;
        }
        let first = !mv.active;
        mv.active = true;
        let target = (mv.from as f32 + (dy / NAV_ROW_H).round()).clamp(0., n.saturating_sub(1) as f32) as usize;
        if first || target != mv.target {
            let from = mv.from;
            mv.target = target;
            mv.gen += 1;
            let mut shifts = std::collections::HashMap::new();
            for (i, (_, p)) in self.places.quick_access.iter().enumerate() {
                let to = if target > from && i > from && i <= target {
                    -NAV_ROW_H
                } else if target < from && i >= target && i < from {
                    NAV_ROW_H
                } else {
                    0.
                };
                let key = self.places.normalize(p);
                let prev = mv.shifts.get(&key).map(|s| s.1).unwrap_or(0.);
                shifts.insert(key, (prev, to));
            }
            mv.shifts = shifts;
        }
        cx.notify();
    }

    pub(super) fn nav_move_finish(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mv) = self.nav_move.take() else { return false };
        if !mv.active {
            return false;
        }
        if mv.target != mv.from && mv.from < self.places.quick_access.len() {
            let mut list = self.places.quick_access.clone();
            let item = list.remove(mv.from);
            list.insert(mv.target.min(list.len()), item);
            super::prefs::save_qa_order(&list);
            self.places = std::rc::Rc::new(self.places.with_quick_access(list));
            if self.tab().path == HOME && self.tab().search.is_none() {
                self.refresh(cx);
            }
        }
        cx.notify();
        true
    }

    /// The lifted row: follows the pointer vertically, kept within the pinned block.
    pub(super) fn render_nav_move(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mv = self.nav_move.as_ref().filter(|m| m.active)?;
        let b = self.bounds.borrow().get(&format!("qa-{}", mv.path)).copied()?;
        let (label, raw) = self.places.quick_access.get(mv.from)?.clone();
        let n = self.places.quick_access.len();
        let dy = (f32::from(window.mouse_position().y) - mv.start_y).clamp(-(mv.from as f32) * NAV_ROW_H, (n - 1 - mv.from) as f32 * NAV_ROW_H);
        // Tracked bounds slide with the row's own offset; undo it to get the row's original place.
        let own = mv.shifts.get(&mv.path).map(|s| s.1).unwrap_or(0.);
        let icon = small_icon(cx, &self.icon_for(&raw), true);
        let pin = small_icon(cx, "__pin", false);
        Some(
            div()
                .absolute()
                .left(b.left())
                .top(b.top() - px(own) + px(dy))
                .w(b.size.width)
                .h(b.size.height)
                .flex()
                .items_center()
                .rounded(px(4.))
                .pl(px(6.))
                .bg(theme::c(0x3d3d3d))
                .shadow_md()
                .text_color(theme::c(0xffffff))
                .child(div().size(px(14.)).flex_none())
                .child(match icon {
                    Some(image) => img(image).size(px(16.)).flex_none().ml(px(4.)).into_any_element(),
                    None => div().size(px(16.)).flex_none().ml(px(4.)).into_any_element(),
                })
                .child(div().flex_1().min_w_0().ml(px(5.)).overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(12.)).child(label))
                .when_some(pin, |el, pin| el.child(img(pin).size(px(16.)).flex_none()))
                .into_any_element(),
        )
    }

    fn sidebar_menu(&mut self, path: String, pinned: bool, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if path == LIBRARIES {
            let target = "::{031E4825-7B94-4DC3-B131-E946B44C8DD5}".to_string();
            self.native_menu(vec![target], path, e.modifiers.shift, false, false, window, cx);
            return;
        }
        if path == HOME || path == GALLERY {
            let (p1, p2) = (path.clone(), path.clone());
            let items = vec![
                super::menu::item("Open in new tab", move |this, _, cx| this.new_tab(p1.clone(), cx)).entry(),
                super::menu::item("Open in new window", move |_, _, cx| super::open_window(cx, p2.clone())).entry(),
            ];
            self.open_menu(super::menu::MenuStyle::Classic, items, e.position, None, cx);
            return;
        }
        let target = if path == THIS_PC { "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}".to_string() } else if path == RECYCLE_BIN { "::{645FF040-5081-101B-9F08-00AA002F954E}".to_string() } else { path.clone() };
        self.native_menu(vec![target], path, e.modifiers.shift, pinned, false, window, cx);
    }
}

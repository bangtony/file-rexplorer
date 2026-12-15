use gpui::{div, img, prelude::*, px, svg, AnyElement, Context, MouseButton, MouseDownEvent, SharedString, Window, WindowControlArea};

use std::time::Duration;

use gpui::{Animation, AnimationExt};

use super::anim;
use super::assets;
use super::explorer::Explorer;
use super::icons::small_icon;
use super::theme;

/// Inverted bottom corner of the active tab. Like the 0.1.0 radial-gradient, the cut-out is transparent,
/// so a hovered neighbour tab shows through instead of a titlebar-coloured notch.
fn flare(left: bool) -> impl IntoElement {
    let f = px(theme::FLARE);
    let shape = svg().path(if left { assets::TAB_FLARE_L } else { assets::TAB_FLARE_R }).size(f).text_color(theme::tab_active_bg());
    let corner = div().absolute().bottom_0().size(f).child(shape);
    if left { corner.left(-f) } else { corner.right(-f) }
}

fn window_button(id: &'static str, icon: &'static str, area: WindowControlArea, close: bool) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        // Native caption buttons: 45 + 45 + 46 px (the close glyph sits 1 px right of centre).
        .w(px(if close { 46. } else { 45. }))
        .h(px(32.))
        .pb(px(3.))
        .when(close, |el| el.pl(px(1.)))
        .window_control_area(area)
        .hover(move |s| if close { s.bg(theme::close_hover()) } else { s.bg(theme::subtle_hover()) })
        .child(svg().path(icon).size(px(10.)).text_color(theme::white()))
}

impl Explorer {
    fn render_tab(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let tab = &self.tabs[index];
        let id = tab.id;
        let active = index == self.active;
        let title: SharedString = match &tab.search {
            Some(q) => format!("Search: {q}").into(),
            None => self.places.tab_title(&tab.path).into(),
        };
        let key = self.places.icon_key(&tab.path);
        let icon = small_icon(cx, &key, true);

        // The tab itself (background, inverted corners, open/close animation) clips nothing, so
        // the corners show from the first frame; its content row clips and keeps its padding.
        let mut el = div()
            .id(("tab", id))
            .relative()
            .flex()
            .h(px(theme::TAB_H))
            .w(px(theme::TAB_W))
            .min_w(px(theme::TAB_MIN_W))
            .flex_shrink(1.)
            .rounded_t(px(8.))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                this.switch_tab(id, cx);
                this.tab_drag = Some((id, e.position, false, false));
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.switch_tab(id, cx);
                this.open_tab_menu(id, e.position, cx);
            }))
            .child(super::menu::tracker(&self.bounds, format!("tab:{id}")))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _: &MouseDownEvent, window, cx| this.close_tab(id, window, cx)))
            .on_drag_move::<gpui::ExternalPaths>(cx.listener(move |this, e: &gpui::DragMoveEvent<gpui::ExternalPaths>, _, cx| {
                if !e.bounds.contains(&e.event.position) || this.tabs.get(this.active).is_some_and(|t| t.id == id) {
                    if this.tab_drop_timer.is_some_and(|(t, _)| t == id) && !e.bounds.contains(&e.event.position) {
                        this.tab_drop_timer = None;
                    }
                    return;
                }
                if this.tab_drop_timer.is_some_and(|(t, _)| t == id) {
                    return;
                }
                let generation = this.tab_drop_timer.map(|(_, g)| g + 1).unwrap_or(1);
                this.tab_drop_timer = Some((id, generation));
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(420)).await;
                    let _ = this.update(cx, |this, cx| {
                        if this.tab_drop_timer == Some((id, generation)) {
                            this.tab_drop_timer = None;
                            this.switch_tab(id, cx);
                        }
                    });
                })
                .detach();
            }));
        if active {
            el = el.bg(theme::tab_active_bg()).text_color(theme::white()).child(flare(true)).child(flare(false));
        } else {
            el = el.text_color(theme::tab_text()).hover(|s| s.bg(theme::tab_hover_bg()).text_color(theme::tab_text_hover()));
        }
        let content = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(10.))
            .pl(px(9.))
            .pr(px(9.))
            .overflow_hidden()
            .child(match icon {
            Some(image) => img(image).size(px(16.)).flex_none().into_any_element(),
            None => div().size(px(16.)).flex_none().into_any_element(),
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .id(("tab-close", id))
                .cursor_pointer()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(24.))
                .h(px(22.))
                .mb(px(2.))
                .rounded(px(4.))
                .hover(|s| s.bg(theme::subtle_hover()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, window, cx| this.close_tab(id, window, cx)))
                .child(svg().path(assets::TAB_CLOSE).size(px(11.)).text_color(theme::c(0xefefef))),
        );
        let el = el.child(content);
        if self.closing_tabs.contains(&id) {
            // win11-tab-close: 140 ms cubic-bezier(0.4, 0, 1, 1), shrink + fade + drop 5 px.
            let ease = anim::css_bezier(0.4, 0.0, 1.0, 1.0);
            return el
                .with_animation(("tab-close", id), Animation::new(Duration::from_millis(140)), move |el, t| {
                    let k = 1.0 - ease(t);
                    el.opacity(k).max_w(px(theme::TAB_W * k)).min_w(px(theme::TAB_MIN_W * k)).mt(px(10. * (1. - k)))
                })
                .into_any_element();
        }
        if let Some((_, seq)) = self.tab_enter.filter(|t| t.0 == id) {
            // win11-tab-open: 210 ms fluent-out, grow from 0 and rise 7 px.
            let ease = anim::fluent_out();
            return el
                .with_animation(("tab-open", seq as usize), Animation::new(Duration::from_millis(210)), move |el, t| {
                    let k = ease(t);
                    el.opacity(k).max_w(px(theme::TAB_W * k)).min_w(px(theme::TAB_MIN_W * k)).mb(px(-7. * (1. - k)))
                })
                .into_any_element();
        }
        el.into_any_element()
    }

    pub(super) fn render_titlebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs: Vec<AnyElement> = (0..self.tabs.len()).map(|i| self.render_tab(i, cx)).collect();
        let maximized = window.is_maximized();
        div()
            .font_family(theme::FONT_WINUI)
            .flex()
            .flex_none()
            .items_end()
            .h(px(theme::TITLEBAR_H))
            .pl(px(8.))
            .bg(theme::titlebar_bg())
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(2.))
                    .h_full()
                    .min_w_0()
                    .px(px(theme::FLARE))
                    .ml(px(-theme::FLARE))
                    .overflow_hidden()
                    .children(tabs)
                    .child(
                        div()
                            .id("new-tab")
                            .cursor_pointer()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .w(px(32.))
                            .h(px(28.))
                            .mb(px(2.))
                            .ml(px(5.))
                            .rounded(px(4.))
                            .hover(|s| s.bg(theme::subtle_hover()))
                            .on_click(cx.listener(|this, _, _, cx| this.new_tab(super::start_page(), cx)))
                            .child(svg().path(assets::TAB_ADD).size(px(11.)).text_color(theme::chrome_text())),
                    ),
            )
            .child(div().flex_1().h_full().min_w(px(32.)).window_control_area(WindowControlArea::Drag))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .self_start()
                    .h(px(32.))
                    .child(window_button("win-min", assets::WIN_MIN, WindowControlArea::Min, false))
                    .child(window_button("win-max", if maximized { assets::WIN_RESTORE } else { assets::WIN_MAX }, WindowControlArea::Max, false))
                    .child(window_button("win-close", assets::WIN_CLOSE, WindowControlArea::Close, true)),
            )
    }
}

impl Explorer {
    /// Reorders tabs while one is dragged along the strip; far below / above it, the tab will
    /// be torn off into a new window on release (like Explorer).
    pub(super) fn tab_drag_move(&mut self, e: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((id, start, mut active, _)) = self.tab_drag else { return };
        if !e.dragging() {
            self.tab_drag = None;
            return;
        }
        let dx = f32::from(e.position.x - start.x);
        let dy = f32::from(e.position.y - start.y);
        if !active && dx.abs() < 8. && dy.abs() < 8. {
            return;
        }
        active = true;
        let y = f32::from(e.position.y);
        let outside = (y < -24. || y > theme::TITLEBAR_H + 48.) && self.tabs.len() > 1;
        self.tab_drag = Some((id, start, active, outside));
        if !outside {
            let x = e.position.x;
            let bounds = self.bounds.borrow();
            let target = self.tabs.iter().position(|t| bounds.get(&format!("tab:{}", t.id)).is_some_and(|b| x >= b.origin.x && x < b.origin.x + b.size.width));
            drop(bounds);
            if let (Some(to), Some(from)) = (target, self.tabs.iter().position(|t| t.id == id)) {
                if to != from {
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    self.active = to;
                }
            }
        }
        cx.notify();
    }

    pub(super) fn move_tab_to_new_window(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() < 2 {
            return;
        }
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else { return };
        let path = tab.path.clone();
        cx.defer(move |cx| super::open_window(cx, path));
        self.close_tab(id, window, cx);
    }

    /// Right-click on a tab: Explorer's tab menu.
    fn open_tab_menu(&mut self, id: usize, position: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        use super::menu::{self, Entry, MenuStyle};
        let many = self.tabs.len() > 1;
        let right = self.tabs.iter().position(|t| t.id == id).is_some_and(|i| i + 1 < self.tabs.len());
        let entries = vec![
            menu::item("New tab", |this, _, cx| this.new_tab(super::start_page(), cx)).shortcut("Ctrl+T").entry(),
            menu::item("Duplicate tab", move |this, _, cx| {
                if let Some(path) = this.tabs.iter().find(|t| t.id == id).map(|t| t.path.clone()) {
                    this.switch_tab(id, cx);
                    this.new_tab(path, cx);
                }
            })
            .entry(),
            menu::item("Move tab to new window", move |this, window, cx| this.move_tab_to_new_window(id, window, cx)).disabled(!many).entry(),
            Entry::Sep,
            menu::item("Close tab", move |this, window, cx| this.close_tab(id, window, cx)).shortcut("Ctrl+W").entry(),
            menu::item("Close other tabs", move |this, window, cx| {
                let others: Vec<usize> = this.tabs.iter().map(|t| t.id).filter(|t| *t != id).collect();
                for t in others {
                    this.close_tab(t, window, cx);
                }
            })
            .disabled(!many)
            .entry(),
            menu::item("Close tabs to the right", move |this, window, cx| {
                let Some(i) = this.tabs.iter().position(|t| t.id == id) else { return };
                let right: Vec<usize> = this.tabs[i + 1..].iter().map(|t| t.id).collect();
                for t in right {
                    this.close_tab(t, window, cx);
                }
            })
            .disabled(!right)
            .entry(),
        ];
        self.open_menu(MenuStyle::Plain, entries, position, None, cx);
    }
}

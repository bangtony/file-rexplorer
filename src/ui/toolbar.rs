use gpui::{deferred, img, AnimationExt, div, prelude::*, px, svg, AnyElement, Context, Focusable, MouseButton, MouseDownEvent, SharedString, Window};

use super::assets;
use super::explorer::Explorer;
use super::model::parent_of;
use super::places::{GALLERY, HOME, THIS_PC};
use super::theme;

fn nav_button(id: &'static str, icon: &'static str, enabled: bool) -> gpui::Stateful<gpui::Div> {
    let el = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(36.))
        .h(px(32.))
        .rounded(px(4.))
        .child(svg().path(icon).size(px(16.)).text_color(if enabled { theme::c(0xf4f4f4) } else { theme::c(0x787878) }));
    if enabled { el.cursor_pointer().hover(|s| s.bg(theme::ca(0xffffff0f))).active(|s| s.bg(theme::ca(0xffffff0a))) } else { el }
}

impl Explorer {
    fn refresh_button(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let icon = svg().path(assets::NAV_REFRESH).size(px(16.)).text_color(theme::c(0xf4f4f4));
        let icon = if self.spin_seq > 0 {
            let ease = super::anim::fluent_out();
            gpui::AnimationExt::with_animation(icon, ("refresh-spin", self.spin_seq), gpui::Animation::new(std::time::Duration::from_millis(420)), move |el, t| {
                el.with_transformation(gpui::Transformation::rotate(gpui::radians(ease(t) * std::f32::consts::TAU)))
            })
            .into_any_element()
        } else {
            icon.into_any_element()
        };
        div()
            .id("btn-refresh")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(36.))
            .h(px(32.))
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|s| s.bg(theme::ca(0xffffff0f)))
            .active(|s| s.bg(theme::ca(0xffffff0a)))
            .on_click(cx.listener(|this, _, _, cx| this.user_refresh(cx)))
            .child(icon)
            .into_any_element()
    }

    fn crumb_sep(&mut self, key: String, parent: String, active_child: Option<String>, cx: &mut Context<Self>) -> AnyElement {
        let open = self.menu.as_ref().and_then(|m| m.anchor.as_deref()) == Some(key.as_str());
        let k2 = key.clone();
        div()
            .id(gpui::SharedString::from(key.clone()))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(22.))
            .h(px(26.))
            .mx(px(1.))
            .rounded(px(4.))
            .cursor_pointer()
            .when(open, |el| el.bg(theme::ca(0xffffff17)))
            .hover(|s| s.bg(theme::ca(0xffffff17)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.crumb_dropdown(parent.clone(), active_child.clone(), k2.clone(), cx);
            }))
            .child(super::menu::tracker(&self.bounds, key))
            .child(
                svg()
                    .path(assets::CRUMB_CHEVRON)
                    .w(px(8.))
                    .h(px(11.))
                    .text_color(if open { theme::c(0xffffff) } else { theme::c(0xdcdcdc) })
                    .with_transformation(gpui::Transformation::rotate(gpui::radians(if open { std::f32::consts::FRAC_PI_2 } else { 0. }))),
            )
            .into_any_element()
    }

    fn render_breadcrumbs(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let path = self.tab().path.clone();
        let crumbs = self.places.crumbs(&path);
        let mut row = div().flex().flex_1().min_w_0().h_full().items_center().overflow_hidden().whitespace_nowrap();
        let first = crumbs.first().map(|c| c.1.clone()).or(Some(path.clone()));
        row = row.child(self.crumb_sep("crumb-sep-root".into(), "__root".into(), first, cx));
        let paths: Vec<String> = crumbs.iter().map(|c| c.1.clone()).collect();
        for (i, (label, target)) in crumbs.into_iter().enumerate() {
            let label: SharedString = label.into();
            row = row
                .child(
                    div()
                        .id(("crumb", i))
                        .cursor_pointer()
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(px(26.))
                        .pl(px(9.))
                        .pr(px(11.))
                        .rounded(px(3.))
                        .text_size(px(14.))
                        .text_color(theme::c(0xf6f6f6))
                        .hover(|s| s.bg(theme::ca(0xffffff14)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .when(super::places::Places::is_real(&target), |el| {
                            let dest = target.clone();
                            let (bg, border) = self.drop_target_style();
                            el.drag_over::<gpui::ExternalPaths>(move |s, _, _, _| s.bg(bg).border_1().border_color(border)).on_drop(cx.listener(move |this, paths: &gpui::ExternalPaths, _, cx| {
                                cx.stop_propagation();
                                this.drop_paths(paths, dest.clone(), cx);
                            }))
                        })
                        .on_click(cx.listener(move |this, _, _, cx| this.navigate(target.clone(), cx)))
                        .child(label),
                )
                .child(self.crumb_sep(format!("crumb-sep-{i}"), paths[i].clone(), paths.get(i + 1).cloned(), cx));
        }
        row.into_any_element()
    }

    fn render_address(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.address_editing {
            if let Some(e) = self.underlines.get_mut("address").filter(|e| e.0) {
                e.0 = false;
                e.1 += 1;
            }
        }
        if self.address_editing {
            let has_text = !self.address.read(cx).text().is_empty();
            return div()
                .relative()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(4.))
                .h(px(32.))
                .pl(px(12.))
                .pr(px(8.))
                .bg(theme::c(0x1f1f1f))
                .border_1()
                .border_color(theme::c(0x3e3e3e))
                .rounded(px(4.))
                .overflow_hidden()
                .text_size(px(14.))
                .text_color(theme::c(0xf6f6f6))
                .child(self.address.clone())
                .when(has_text, |el| {
                    el.child(
                        div()
                            .id("address-clear")
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(24.))
                            .rounded(px(4.))
                            .hover(|s| s.bg(theme::ca(0xffffff14)))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                window.prevent_default();
                                this.address.update(cx, |a, cx| a.set_text("", false, cx));
                            }))
                            .child(svg().path(assets::CLEAR).size(px(9.)).text_color(theme::c(0xc8c8c8))),
                    )
                })
                .child(self.focus_underline_anim("address", true))
                .when_some(self.render_address_suggestions(cx), |el, list| el.child(list))
                .into_any_element();
        }
        let path = self.tab().path.clone();
        let icon = match path.as_str() {
            HOME => assets::ADDR_HOME,
            GALLERY => assets::ADDR_GALLERY,
            _ => assets::ADDR_MONITOR,
        };
        let closing_line = self.focus_underline_anim("address", false);
        div()
            .id("address")
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(7.))
            .h(px(32.))
            .pl(px(9.))
            .pr(px(8.))
            .bg(theme::c(0x383838))
            .border_1()
            .border_color(if theme::is_light() { theme::pick(0, 0xe5e5e5) } else { theme::ca(0x00000000) })
            .rounded(px(4.))
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.prevent_default();
                this.begin_address_edit(window, cx);
            }))
            .child(
                div()
                    .id("address-icon")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(24.))
                    .rounded(px(3.))
                    .hover(|s| s.bg(theme::ca(0xffffff14)))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| this.navigate(THIS_PC.to_string(), cx)))
                    .child(svg().path(icon).size(px(16.)).text_color(theme::c(0xe4e4e4))),
            )
            .child(self.render_breadcrumbs(cx))
            // Last: an absolute child still takes part in `gap`, and first it pushed the icon 4 px.
            .child(closing_line)
            .into_any_element()
    }

    fn render_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let title = self.places.title(&self.tab().path);
        self.search.update(cx, |s, cx| s.set_placeholder(format!("Search {title}"), cx));
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let search_focus = self.search.read(cx).focus_handle(cx);
        let has_text = !self.search.read(cx).text().trim().is_empty();
        div()
            .id("search")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .w(px(264.))
            .h(px(32.))
            .pl(px(if focused { 6. } else { 13. }))
            .pr(px(if has_text { 72. } else { 36. }))
            .bg(if focused { theme::c(0x1f1f1f) } else { theme::c(0x383838) })
            .border_1()
            .border_color(if focused { theme::c(0x3e3e3e) } else if theme::is_light() { theme::pick(0, 0xe5e5e5) } else { theme::ca(0x00000000) })
            .rounded(px(4.))
            .overflow_hidden()
            .text_size(px(14.))
            .text_color(theme::c(0xf6f6f6))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.prevent_default();
                window.focus(&search_focus, cx);
            })
            .child(self.search.clone())
            .when(has_text, |el| {
                el.child(
                    div()
                        .id("search-clear")
                        .absolute()
                        .right(px(38.))
                        .top(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(30.))
                        .h(px(22.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::ca(0xffffff12)))
                        .active(|s| s.bg(theme::ca(0xffffff0a)))
                        .on_mouse_down(MouseButton::Left, |_, window, cx| {
                            cx.stop_propagation();
                            window.prevent_default();
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.clear_search(cx)))
                        .child(svg().path(assets::SEARCH_CLEAR).size(px(10.)).text_color(theme::c(0xc8c8c8))),
                )
            })
            .child(div().absolute().right(px(11.)).top(px(7.)).child(svg().path(assets::SEARCH).size(px(16.)).text_color(theme::c(0xf0f0f0))))
            .child(self.focus_underline_anim("search", focused))
            .into_any_element()
    }

    /// `.search-bar-wrap::after`: 2 px accent line growing from the centre over 180 ms on focus, shrinking on blur.
    fn focus_underline_anim(&mut self, key: &'static str, focused: bool) -> AnyElement {
        let entry = self.underlines.entry(key).or_insert((false, 0));
        if focused != entry.0 {
            entry.0 = focused;
            entry.1 += 1;
        }
        let seq = entry.1;
        let color = self.accent_light;
        let to = if focused { 1.0f32 } else { 0.0 };
        let line = div().absolute().bottom_0().h(px(2.)).bg(color);
        if seq == 0 {
            return if focused { line.left_0().right_0().into_any_element() } else { div().into_any_element() };
        }
        let ease = super::anim::fluent_out();
        line.with_animation((key, seq as usize), gpui::Animation::new(std::time::Duration::from_millis(180)), move |el, t| {
            let k = (1.0 - to) + (to - (1.0 - to)) * ease(t);
            let side = gpui::relative((1.0 - k) / 2.0);
            el.left(side).right(side)
        })
        .into_any_element()
    }

    pub(super) fn render_toolbar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab();
        let (back, forward) = (tab.can_go_back(), tab.can_go_forward());
        let up = parent_of(&tab.path, &self.places).is_some();
        div()
            .font_family(theme::FONT_WINUI)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(47.))
            .pl(px(9.))
            .pr(px(10.))
            .bg(theme::toolbar_bg())
            .border_b_1()
            .border_color(theme::c(0x3a3a3a))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .mr(px(3.))
                    .child(nav_button("btn-back", assets::NAV_BACK, back).on_click(cx.listener(|this, _, _, cx| this.go_back(cx))))
                    .child(nav_button("btn-forward", assets::NAV_FORWARD, forward).on_click(cx.listener(|this, _, _, cx| this.go_forward(cx))))
                    .child(nav_button("btn-up", assets::NAV_UP, up).on_click(cx.listener(|this, _, _, cx| this.go_up(cx))))
                    .child(self.refresh_button(cx)),
            )
            .child(self.render_address(cx))
            .child(self.render_search(window, cx))
    }
}

impl Explorer {
    pub(super) fn clear_address_suggestions(&mut self) {
        self.addr_suggest.clear();
        self.addr_sel = None;
        self.addr_suggest_gen += 1;
    }

    /// Like Explorer's address bar: typing "C:\Us" suggests the folders in C:\ that start with "Us".
    pub(super) fn update_address_suggestions(&mut self, cx: &mut Context<Self>) {
        self.addr_suggest_gen += 1;
        let generation = self.addr_suggest_gen;
        let text = self.address.read(cx).text().to_string();
        let text = text.trim_start_matches('"').to_string();
        let show_hidden = self.show_hidden;
        let Some(cut) = text.rfind('\\') else {
            self.addr_suggest.clear();
            self.addr_sel = None;
            return;
        };
        let (dir, prefix) = (text[..=cut].to_string(), text[cut + 1..].to_lowercase());
        let task = cx.background_executor().spawn(async move {
            let mut out: Vec<String> = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let Ok(meta) = e.metadata() else { continue };
                    if !meta.is_dir() {
                        continue;
                    }
                    use std::os::windows::fs::MetadataExt;
                    if !show_hidden && meta.file_attributes() & 0x2 != 0 {
                        continue;
                    }
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.to_lowercase().starts_with(&prefix) {
                        out.push(format!("{dir}{name}"));
                    }
                    if out.len() >= 400 {
                        break;
                    }
                }
            }
            out.sort_by_key(|a| a.to_lowercase());
            out
        });
        cx.spawn(async move |this, cx| {
            let list = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.addr_suggest_gen == generation && this.address_editing {
                    // Nothing to suggest when the only match is what is typed already.
                    let typed = this.address.read(cx).text().to_lowercase();
                    this.addr_suggest = if list.len() == 1 && list[0].to_lowercase() == typed { Vec::new() } else { list };
                    this.addr_sel = None;
                    this.addr_scroll.set_offset(gpui::point(px(0.), px(0.)));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Up / Down pick a suggestion (shown in the box), Tab completes it.
    pub(super) fn address_suggest_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let n = self.addr_suggest.len();
        if n == 0 {
            return false;
        }
        let sel = match (key, self.addr_sel) {
            ("down", None) => 0,
            ("down", Some(i)) => (i + 1) % n,
            ("up", None) => n - 1,
            ("up", Some(i)) => (i + n - 1) % n,
            // Tab: the first press highlights the first suggestion, the next opens the highlighted one.
            ("tab", None) => 0,
            ("tab", Some(i)) => {
                let path = self.addr_suggest[i].clone();
                self.address_editing = false;
                self.clear_address_suggestions();
                self.focus_main = true;
                self.navigate(path, cx);
                return true;
            }
            _ => return false,
        };
        self.addr_sel = Some(sel);
        self.addr_scroll.scroll_to_item(sel);
        let path = self.addr_suggest[sel].clone();
        self.address.update(cx, |a, cx| a.set_text(path, false, cx));
        cx.notify();
        true
    }

    fn render_address_suggestions(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.addr_suggest.is_empty() {
            return None;
        }
        let accent = self.accent_light;
        let rows: Vec<AnyElement> = self
            .addr_suggest
            .clone()
            .into_iter()
            .enumerate()
            .map(|(i, path)| {
                let selected = self.addr_sel == Some(i);
                let icon = super::icons::small_icon(cx, &path, true);
                let p = path.clone();
                div()
                    .id(("addr-sug", i))
                    .relative()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .h(px(32.))
                    .mx(px(4.))
                    .px(px(10.))
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(selected, |el| el.bg(theme::ca(0xffffff0f)))
                    .hover(|s| s.bg(theme::ca(0xffffff0f)))
                    .when(selected, |el| el.child(div().absolute().left(px(0.)).top(px(9.)).w(px(3.)).h(px(14.)).rounded(px(1.5)).bg(accent)))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        this.address_editing = false;
                        this.clear_address_suggestions();
                        window.focus(&this.focus, cx);
                        this.navigate(p.clone(), cx);
                    }))
                    .child(match icon {
                        Some(i) => img(i).size(px(16.)).flex_none().into_any_element(),
                        None => div().size(px(16.)).flex_none().into_any_element(),
                    })
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_size(px(14.)).child(path))
                    .into_any_element()
            })
            .collect();
        // At most 12 rows, and never past the bottom of the window; more scroll (WinUI scrollbar).
        let content = rows.len() as f32 * 32. + 8.;
        let visible = content.min(12. * 32. + 8.).min((self.viewport_h - 84. - 12.).max(32. * 3. + 8.));
        let scrollable = content > visible + 0.5;
        let thumb = if scrollable { (visible * visible / content).max(24.) } else { 0. };
        self.addr_scroll_metrics = (content, visible, thumb);
        let off = (-f32::from(self.addr_scroll.offset().y)).clamp(0., (content - visible).max(0.));
        let thumb_y = if scrollable { off / (content - visible) * (visible - thumb) } else { 0. };
        let dragging = self.addr_thumb_drag.is_some();
        let list = div()
            .id("addr-suggestions")
            .relative()
            .w(px(520.))
            .h(px(visible))
            .rounded(px(8.))
            .bg(theme::pick(0x2c2c2c, 0xf9f9f9))
            .border_1()
            .border_color(theme::c(0x454545))
            .shadow_lg()
            .text_color(theme::c(0xffffff))
            .overflow_hidden()
            .occlude()
            .child(div().id("addr-sug-list").size_full().py(px(4.)).flex().flex_col().overflow_y_scroll().track_scroll(&self.addr_scroll).children(rows))
            .when(scrollable, |el| {
                el.child(
                    div()
                        .id("addr-sug-thumb")
                        .absolute()
                        .top(px(thumb_y + 2.))
                        .right(px(2.))
                        .w(px(if dragging { 6. } else { 4. }))
                        .h(px(thumb - 4.))
                        .rounded(px(3.))
                        .bg(theme::c(0x9a9a9a))
                        .hover(|s| s.w(px(6.)).bg(theme::c(0xb0b0b0)))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.prevent_default();
                            let off = -f32::from(this.addr_scroll.offset().y);
                            this.addr_thumb_drag = Some((f32::from(e.position.y), off));
                            cx.notify();
                        })),
                )
            });
        // Always right under the box (its height already fits the window), drawn above everything.
        Some(deferred(div().absolute().top(px(34.)).left(px(-1.)).child(list)).with_priority(1).into_any_element())
    }
}

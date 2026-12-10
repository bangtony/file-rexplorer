use std::f32::consts::FRAC_PI_2;
use std::time::Duration;

use gpui::{
    div, img, prelude::*, px, relative, rgb, svg, Animation, AnimationExt, AnyElement, Context, MouseButton, MouseDownEvent, SharedString,
};

use super::theme;
use super::anim;
use super::assets;
use super::explorer::Explorer;
use super::icons::{shell_image, small_icon, Kind};
use super::menu::{self, tracker, MenuStyle};
use super::model::format_bytes;
use super::places::HOME;

fn card_anim(el: impl IntoElement + 'static, id: SharedString, anim: Option<(anim::NavAnim, u64)>, index: usize, max_stagger: usize) -> AnyElement {
    match anim {
        Some((kind, _)) => anim::card_enter(el.into_any_element(), id, kind, index, max_stagger),
        None => el.into_any_element(),
    }
}

/// Section chevron; `toggled` = the seq when the user just flipped it (rotates over 180 ms).
fn chevron(collapsed: bool, color: u32, key: &str, toggled: Option<u64>) -> impl IntoElement {
    let (from, to) = if collapsed { (0., -FRAC_PI_2) } else { (-FRAC_PI_2, 0.) };
    div().flex().flex_none().items_center().justify_center().size(px(14.)).child(anim::turn(
        svg().path(assets::GROUP_CHEVRON).w(px(11.)).h(px(7.)).text_color(rgb(color)),
        SharedString::from(format!("{key}-{}", toggled.unwrap_or(0))),
        toggled.is_some(),
        from,
        to,
        180,
    ))
}

/// The 7×5 chevron of the This PC section header (File Explorer size).
fn small_chevron(collapsed: bool, color: u32, key: &str, toggled: Option<u64>) -> impl IntoElement {
    let (from, to) = if collapsed { (0., -FRAC_PI_2) } else { (-FRAC_PI_2, 0.) };
    div().flex().flex_none().items_center().justify_center().w(px(8.)).h(px(8.)).child(anim::turn(
        svg().path(assets::GROUP_CHEVRON).w(px(8.)).h(px(5.)).text_color(theme::c(color)),
        SharedString::from(format!("{key}-{}", toggled.unwrap_or(0))),
        toggled.is_some(),
        from,
        to,
        180,
    ))
}

impl Explorer {
    pub(super) fn render_dashboard(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let home = self.tab().path == HOME;
        let body = if home { self.render_home(cx) } else { self.render_this_pc(cx) };
        // The size tracker sits outside the scroll area: inside, it made the content taller than
        // the view, so a page that fits could still be scrolled a few pixels.
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(tracker(&self.bounds, "dashboard"))
            .child(
                div()
                    .id("dashboard")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pt(px(4.))
                    .pr(px(18.))
                    .pb(px(8.))
                    .pl(px(10.))
                    .child(body),
            )
            .into_any_element()
    }

    fn render_this_pc(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let collapsed = self.drives_collapsed;
        let header = div()
            .id("drives-header")
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(7.))
            .mt(px(3.))
            .mb(px(1.))
            .ml(px(-4.))
            .text_size(px(15.))
            .line_height(px(22.))
            .text_color(theme::c(0xffffff))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggled_chevron("dash:drives".into());
                this.drives_collapsed = !this.drives_collapsed;
                cx.notify();
            }))
            .child(div().mt(px(2.)).child(small_chevron(collapsed, 0xa1a1a1, "dash-drives", self.chevron_anim("dash:drives"))))
            .child("Devices and drives");
        let mut root = div().flex().flex_col().child(header);
        if collapsed {
            return root.into_any_element();
        }
        let anim = self.tab().nav_anim;
        let seq = anim.map(|a| a.1).unwrap_or(0);
        let mut cards = Vec::new();
        for ix in 0..self.tab().entries.len() {
            let e = self.tab().entries[ix].clone();
            let Some(d) = self.places.drives.iter().find(|d| d.path == e.path) else { continue };
            let selected = self.tab().selected.contains(&d.path);
            let pct = if d.total > 0 { ((d.total - d.free.min(d.total)) as f64 / d.total as f64 * 100.0) as f32 } else { 0.0 };
            let low = pct >= 90.0;
            let icon = shell_image(cx, &d.path, true, Kind::Jumbo);
            let sub = format!("{} free of {}", format_bytes(d.free), format_bytes(d.total));
            let fill = div().h_full().bg(rgb(if low { 0xda2626 } else { 0x26a0da }));
            let fill = if anim.is_some() {
                let ease = anim::fluent_out();
                fill.with_animation(SharedString::from(format!("bar-{seq}-{ix}")), Animation::new(Duration::from_millis(720)), move |el, t| {
                    let local = ((t * 720.0 - 40.0) / 680.0).clamp(0.0, 1.0);
                    el.w(relative(pct / 100.0 * ease(local)))
                })
                .into_any_element()
            } else {
                fill.w(relative(pct / 100.0)).into_any_element()
            };
            let mut card = div()
                .id(("drive", ix))
                .flex()
                .items_center()
                .gap(px(4.))
                .w(px(252.))
                .h(px(60.))
                .px(px(6.))
                .py(px(4.))
                .rounded(px(2.))
                .border_1();
            card = if selected { card.bg(theme::c(0x444444)).border_color(theme::ca(0xffffff24)) } else { card.border_color(theme::ca(0x00000000)).hover(|s| s.bg(theme::pick(0x2a2a2a, 0xe5f3ff))) };
            card = self.row_events(card, ix, cx);
            let card = card
                .child(match icon {
                    Some(image) => img(image).size(px(48.)).flex_none().into_any_element(),
                    None => div().size(px(48.)).flex_none().into_any_element(),
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .w(px(189.))
                        .flex_none()
                        .min_w_0()
                        .child(div().relative().left(px(1.)).top(px(-1.)).text_size(px(12.)).line_height(px(15.)).text_color(theme::c(0xffffff)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(d.name.clone()))
                        .child(div().w(px(189.)).h(px(13.)).mt(px(1.)).mb(px(2.)).bg(theme::c(0xe6e6e6)).border_1().border_color(theme::c(0xbcbcbc)).overflow_hidden().child(fill))
                        .child(div().relative().left(px(1.)).top(px(-1.)).text_size(px(12.)).line_height(px(15.)).text_color(theme::c(0xdedede)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(sub)),
                );
            cards.push(card_anim(card, SharedString::from(format!("drive-in-{seq}-{ix}")), anim, ix, 8));
        }
        root = root.child(div().flex().flex_wrap().gap_y(px(4.)).gap_x(px(2.)).pl(px(1.)).mb(px(18.)).children(cards));
        root.into_any_element()
    }

    fn home_header(&self, id: &'static str, label: &'static str, collapsed: bool, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id(id)
            .cursor_pointer()
            .flex()
            .items_center()
            .gap(px(12.))
            .mt(px(8.))
            .mb(px(10.))
            .ml(px(10.))
            .text_size(px(12.))
            .line_height(px(16.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(theme::c(0xffffff))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggled_chevron(format!("dash:{id}"));
                if id == "qa-header" {
                    this.qa_collapsed = !this.qa_collapsed;
                } else {
                    this.fav_collapsed = !this.fav_collapsed;
                }
                cx.notify();
            }))
            .child(chevron(collapsed, 0xcccccc, id, self.chevron_anim(&format!("dash:{id}"))))
            .child(label)
    }

    /// Width of one card in a `repeat(auto-fill, minmax(230px, 255px))` grid with a 24 px column gap.
    fn qa_card_width(&self) -> f32 {
        let width = self.bounds.borrow().get("dashboard").map(|b| f32::from(b.size.width)).unwrap_or(1000.0);
        let avail = (width - 28.0 - 52.0).max(230.0);
        let n = ((avail + 24.0) / (255.0 + 24.0)).ceil().max(1.0);
        let n = if (avail - 24.0 * (n - 1.0)) / n < 230.0 { (n - 1.0).max(1.0) } else { n };
        ((avail - 24.0 * (n - 1.0)) / n).min(255.0)
    }

    fn render_home(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let card_w = self.qa_card_width();
        let anim = self.tab().nav_anim;
        let seq = anim.map(|a| a.1).unwrap_or(0);
        let mut root = div().flex().flex_col().child(self.home_header("qa-header", "Quick access", self.qa_collapsed, cx));
        if !self.qa_collapsed {
            let pin = small_icon(cx, "__pin", false);
            let mut cards = Vec::new();
            for ix in 0..self.tab().entries.len() {
                let e = self.tab().entries[ix].clone();
                let selected = self.tab().selected.contains(&e.path);
                let key = self.places.icon_key(&e.path);
                let icon = shell_image(cx, &key, true, Kind::Jumbo);
                let mut card = div()
                    .id(("qa", ix))
                    .flex()
                    .items_start()
                    .gap(px(14.))
                    .w(px(card_w))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(3.))
                    .border_1();
                card = if selected { card.bg(theme::c(0x444444)).border_color(theme::c(0x5c5c5c)) } else { card.bg(theme::c(0x191919)).border_color(theme::ca(0x00000000)).hover(|s| s.bg(theme::pick(0x2a2a2a, 0xe5f3ff))) };
                card = self.row_events(card, ix, cx);
                let card = card
                    .child(match icon {
                        Some(image) => img(image).size(px(44.)).flex_none().into_any_element(),
                        None => div().size(px(44.)).flex_none().into_any_element(),
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .min_w_0()
                            .pt(px(1.))
                            .child(div().text_size(px(12.)).line_height(px(16.)).text_color(theme::c(0xffffff)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(e.name.clone()))
                            .child(div().text_size(px(12.)).line_height(px(16.)).text_color(theme::c(0xb4b4b4)).child("Stored locally"))
                            .child(match pin.clone() {
                                Some(image) => img(image).size(px(16.)).mt(px(2.)).ml(px(-2.)).into_any_element(),
                                None => div().size(px(16.)).mt(px(2.)).into_any_element(),
                            }),
                    );
                cards.push(card_anim(card, SharedString::from(format!("qa-in-{seq}-{ix}")), anim, ix, 12));
            }
            root = root.child(div().flex().flex_wrap().gap_y(px(4.)).gap_x(px(24.)).pl(px(52.)).mb(px(18.)).children(cards));
        }
        let fav_header = self.home_header("fav-header", "Favorites", self.fav_collapsed, cx);
        root = root.child(if self.qa_collapsed { fav_header.into_any_element() } else { div().mt(px(-8.)).child(fav_header).into_any_element() });
        if !self.fav_collapsed {
            if self.favorites.is_empty() {
                root = root.child(div().pl(px(36.)).text_size(px(12.)).text_color(theme::c(0x9e9e9e)).child("After you've favorited some files, we'll show them here."));
            } else {
                let mut cards = Vec::new();
                for (i, fav) in self.favorites.clone().into_iter().enumerate() {
                    let icon = shell_image(cx, &fav.path, fav.is_dir, Kind::Jumbo);
                    let open_fav = fav.clone();
                    let menu_fav = fav.clone();
                    let card = div()
                        .id(("fav", i))
                        .flex()
                        .items_start()
                        .gap(px(14.))
                        .w(px(card_w))
                        .px(px(8.))
                        .py(px(6.))
                        .rounded(px(3.))
                        .border_1()
                        .border_color(theme::ca(0x00000000))
                        .bg(theme::c(0x191919))
                        .hover(|s| s.bg(theme::pick(0x2a2a2a, 0xe5f3ff)))
                        .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if e.click_count >= 2 {
                                this.open_favorite(&open_fav, cx);
                            }
                        }))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let f1 = menu_fav.clone();
                            let path = menu_fav.path.clone();
                            let entries = vec![
                                menu::item("Open", move |this, _, cx| this.open_favorite(&f1, cx)).entry(),
                                menu::item("Remove from Favorites", move |this, _, cx| {
                                    super::prefs::remove_favorite(&path);
                                    this.favorites = super::prefs::favorites();
                                    cx.notify();
                                })
                                .entry(),
                            ];
                            this.open_menu(MenuStyle::Classic, entries, e.position, None, cx);
                        }))
                        .child(match icon {
                            Some(image) => img(image).size(px(44.)).flex_none().into_any_element(),
                            None => div().size(px(44.)).flex_none().into_any_element(),
                        })
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .min_w_0()
                                .pt(px(1.))
                                .child(div().text_size(px(12.)).line_height(px(16.)).text_color(theme::c(0xffffff)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(fav.name.clone()))
                                .child(div().text_size(px(12.)).line_height(px(16.)).text_color(theme::c(0xb4b4b4)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(fav.path.clone())),
                        );
                    cards.push(card.into_any_element());
                }
                root = root.child(div().flex().flex_wrap().gap_y(px(4.)).gap_x(px(24.)).pl(px(52.)).mb(px(18.)).children(cards));
            }
        }
        root.into_any_element()
    }

    fn open_favorite(&mut self, fav: &super::prefs::Favorite, cx: &mut Context<Self>) {
        if fav.is_dir {
            self.navigate(fav.path.clone(), cx);
        } else if let Err(e) = crate::win32::shell::open_path(&fav.path) {
            self.show_toast(e, cx);
        }
    }
}

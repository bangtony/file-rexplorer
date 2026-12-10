use gpui::{div, img, prelude::*, px, Context};

use super::theme;
use super::assets;
use super::explorer::Explorer;
use super::model::{format_bytes, ViewMode};

fn view_button(id: &'static str, icon: &'static str, active: bool) -> gpui::Stateful<gpui::Div> {
    let image = assets::svg_image(icon);
    let el = div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .w(px(22.))
        .h(px(22.))
        .border_1()
        .child(img(image).size(px(16.)).relative().top(px(-1.)));
    if active {
        // Native: #666 fill, #838383 1 px frame (dark); light grey pressed look in light mode.
        el.bg(theme::pick(0x666666, 0xd9d9d9)).border_color(theme::pick(0x838383, 0xa0a0a0))
    } else {
        el.border_color(theme::ca(0x00000000)).hover(|s| s.bg(theme::ca(0xffffff1a)).border_color(theme::ca(0xffffff47)))
    }
}

impl Explorer {
    pub(super) fn render_status(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab();
        let home = tab.path == super::places::HOME && tab.search.is_none();
        // Like File Explorer, a button is highlighted only when it is the current view
        // (This PC / Home use Tiles, so neither is).
        let details = tab.view == ViewMode::Details && !matches!(tab.path.as_str(), super::places::THIS_PC | super::places::HOME);
        let icons = tab.eff_view() == ViewMode::Large && !matches!(tab.path.as_str(), super::places::THIS_PC | super::places::HOME);
        let count = tab.entries.len() + if tab.path == super::places::HOME && tab.search.is_none() { self.favorites.len() } else { 0 };
        let mut left = div()
            .relative()
            .top(px(-1.))
            .flex()
            .items_center()
            .gap(px(9.))
            .child(format!("{count} {}", if count == 1 { "item" } else { "items" }))
            .child(div().ml(px(1.)).w(px(1.)).h(px(11.)).bg(theme::pick(0xf7f7f7, 0x6e6e6e)).flex_none());
        if !tab.selected.is_empty() {
            let n = tab.selected.len();
            let mut bytes = 0u64;
            let mut has_files = false;
            for e in &tab.entries {
                if !e.is_dir && tab.selected.contains(&e.path) {
                    bytes += e.size;
                    has_files = true;
                }
            }
            let size = if has_files { format!(" ({})", format_bytes(bytes)) } else { String::new() };
            left = left.child(format!("{n} {} selected{size}", if n == 1 { "item" } else { "items" }));
        }
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(23.))
            .pl(px(14.))
            .pr(px(4.))
            .bg(theme::c(0x1c1c1c))
            .text_size(px(12.))
            .text_color(theme::c(0xe8e8e8))
            .child(left)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(0.))
                    .self_start()
                    .when(!home, |el| {
                        el.child(view_button("quick-view-details", if theme::is_light() { assets::STATUS_DETAILS_LIGHT } else { assets::STATUS_DETAILS }, details).on_click(cx.listener(|this, _, _, cx| this.set_view(ViewMode::Details, cx))))
                            .child(view_button("quick-view-icons", if theme::is_light() { assets::STATUS_ICONS_LIGHT } else { assets::STATUS_ICONS }, icons).on_click(cx.listener(|this, _, _, cx| this.set_view(ViewMode::Large, cx))))
                    }),
            )
    }
}

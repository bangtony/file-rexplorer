use std::time::Duration;

use gpui::{div, img, prelude::*, px, Animation, AnimationExt, AnyElement, Context, ObjectFit, SharedString, Window};

use super::theme;
use super::anim;
use super::explorer::{Explorer, PaneMode};
use super::icon::{Icon, Layer, Paint};
use super::icons::{shell_image, small_icon, Kind};
use super::model::{format_bytes, format_date, Entry, TEXT_EXTS};
use super::places::{HOME, THIS_PC};

const PANE_W: f32 = 298.0;

static INFO_ICON: Icon = Icon {
    name: "dp_info",
    layers: &[Layer { paint: Paint::Base, svg: r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill-rule="evenodd" d="M8 1a7 7 0 1 1 0 14A7 7 0 0 1 8 1zM7.3 7h1.4v4.6H7.3zM8 4.05a.85.85 0 1 1 0 1.7.85.85 0 0 1 0-1.7z" fill="#fff"/></svg>"## }],
};
static SHARE_ICON: Icon = Icon {
    name: "dp_share",
    layers: &[
        Layer { paint: Paint::Base, svg: r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18"><path d="M12 10.5v2.8a1.3 1.3 0 0 1-1.3 1.3H4.8a1.3 1.3 0 0 1-1.3-1.3V6.8a1.3 1.3 0 0 1 1.3-1.3h3" fill="none" stroke="#fff" stroke-width="1.15" stroke-linecap="round"/></svg>"## },
        Layer { paint: Paint::Accent, svg: r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18"><path d="M8.8 9.2c1.2-2.2 3-3.2 5.4-3.2M11.6 3.5l2.7 2.5-2.7 2.5" fill="none" stroke="#fff" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/></svg>"## },
    ],
};
static WRENCH_ICON: Icon = Icon {
    name: "dp_wrench",
    layers: &[Layer { paint: Paint::Base, svg: r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18"><path d="M13.8 6.8a3.6 3.6 0 0 1-4.9 3.3L4.7 14.3a1.3 1.3 0 0 1-1.8-1.8l4.2-4.2a3.6 3.6 0 0 1 4.6-4.7L9.9 5.4l1.5 1.5 1.8-1.8c.4.5.6 1.1.6 1.7z" fill="none" stroke="#fff" stroke-width="1.15" stroke-linejoin="round"/></svg>"## }],
};

pub fn pane_icon_asset(path: &str) -> Option<&'static [u8]> {
    let rest = path.strip_prefix("icon/")?;
    let (name, index) = rest.trim_end_matches(".svg").rsplit_once('-')?;
    let index: usize = index.parse().ok()?;
    [&INFO_ICON, &SHARE_ICON, &WRENCH_ICON].iter().find(|i| i.name == name).and_then(|i| i.layers.get(index)).map(|l| l.svg.as_bytes())
}

impl Explorer {
    fn dp_button(&self, id: &'static str, icon: &'static Icon, size: f32, label: &'static str) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .cursor_pointer()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(30.))
            .px(px(14.))
            .bg(theme::c(0x272727))
            .border_1()
            .border_color(theme::c(0x353535))
            .rounded(px(4.))
            .text_size(px(12.5))
            .text_color(theme::c(0xf3f3f3))
            .hover(|s| s.bg(theme::c(0x303030)).border_color(theme::c(0x424242)))
            .active(|s| s.bg(theme::c(0x222222)))
            .child(icon.render(size, theme::c(0xf3f3f3).into(), self.accent_light.into()))
            .child(label)
    }

    fn kv_rows(rows: Vec<(String, String)>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(rows.into_iter().filter(|(_, v)| !v.trim().is_empty()).map(|(k, v)| {
                div()
                    .flex()
                    .justify_between()
                    .gap(px(14.))
                    .text_size(px(12.5))
                    .child(div().flex_none().whitespace_nowrap().text_color(theme::c(0xc8c8c8)).child(k))
                    .child(div().min_w_0().text_right().text_color(theme::c(0xf0f0f0)).child(v))
            }))
            .into_any_element()
    }

    fn hero(content: AnyElement, generation: usize) -> AnyElement {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w_full()
            .h(px(220.))
            .bg(theme::c(0x222222))
            .overflow_hidden()
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(content)
                    .with_animation(("dp-hero", generation), Animation::new(Duration::from_millis(210)).with_easing(anim::fluent_out()), |el, t| el.opacity(t)),
            )
            .into_any_element()
    }

    fn body(content: gpui::Div, generation: usize) -> AnyElement {
        content
            .pt(px(22.))
            .px(px(20.))
            .pb(px(24.))
            .with_animation(("dp-body", generation), Animation::new(Duration::from_millis(195)).with_easing(anim::fluent_decelerate()), |el, t| el.opacity(t).mt(px(9. * (1. - t))))
            .into_any_element()
    }

    fn details_content(&mut self, generation: usize, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.tab();
        let path = tab.path.clone();
        if tab.selected.len() != 1 {
            let count = if path == THIS_PC { self.places.drives.len() } else { tab.entries.len() };
            let title = if tab.selected.len() > 1 { format!("{} items selected", tab.selected.len()) } else { format!("{} ({} {})", self.places.title(&path), count, if count == 1 { "item" } else { "items" }) };
            let key = self.places.icon_key(&path);
            let hero = if key.starts_with("__") { shell_image(cx, &key, true, Kind::Jumbo) } else { shell_image(cx, &path, true, Kind::Thumb(256)) };
            return div()
                .child(Self::hero(hero.map(|h| img(h).size(px(96.)).object_fit(ObjectFit::Contain).into_any_element()).unwrap_or_else(|| div().into_any_element()), generation))
                .child(Self::body(
                    div()
                        .child(div().text_size(px(16.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(22.)).child(title))
                        .child(
                            div()
                                .mt(px(14.))
                                .px(px(16.))
                                .py(px(14.))
                                .bg(theme::c(0x1c1c1c))
                                .border_1()
                                .border_color(theme::c(0x2e2e2e))
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .text_color(theme::c(0xf0f0f0))
                                .child(div().flex_none().child(INFO_ICON.render(16., theme::c(0xc8c8c8).into(), theme::c(0xc8c8c8).into())))
                                .child(div().flex_1().min_w_0().child("Select a single file to get more information and share your cloud content.")),
                        ),
                    generation,
                ))
                .into_any_element();
        }
        let sel = tab.selected.iter().next().cloned().unwrap_or_default();
        if let Some(d) = self.places.drives.iter().find(|d| d.path == sel).filter(|_| path == THIS_PC || path == HOME) {
            let (name, kind, total, free, dpath) = (d.name.clone(), d.kind.clone(), d.total, d.free, d.path.clone());
            let fs = if d.file_system.is_empty() { "Unknown".to_string() } else { d.file_system.clone() };
            let hero = shell_image(cx, &dpath, true, Kind::Jumbo);
            return div()
                .child(Self::hero(hero.map(|h| img(h).size(px(96.)).into_any_element()).unwrap_or_else(|| div().into_any_element()), generation))
                .child(Self::body(
                    div()
                        .child(div().text_size(px(16.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(22.)).child(name))
                        .child(div().mt(px(14.)).mb(px(12.)).text_size(px(13.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Details"))
                        .child(Self::kv_rows(vec![
                            ("Type".into(), kind),
                            ("File system".into(), fs),
                            ("Used space".into(), format_bytes(total.saturating_sub(free))),
                            ("Free space".into(), format_bytes(free)),
                            ("Capacity".into(), format_bytes(total)),
                        ]))
                        .child(div().mt(px(18.)).child(self.dp_button("dp-props", &WRENCH_ICON, 15., "Properties").on_click(cx.listener(move |this, _, _, _| {
                            let _ = crate::win32::shell::open_properties(this.hwnd, &dpath);
                        })))),
                    generation,
                ))
                .into_any_element();
        }
        let Some(e) = tab.entries.iter().find(|e| e.path == sel).cloned() else { return div().into_any_element() };
        let visual = e.is_image() || e.is_video();
        let hero = if e.is_image() {
            img(std::path::PathBuf::from(&e.path)).size_full().object_fit(ObjectFit::Contain).into_any_element()
        } else {
            let kind = if e.is_video() { Kind::Thumb(384) } else if e.is_dir { Kind::Thumb(256) } else { Kind::Jumbo };
            let image = shell_image(cx, &e.path, e.is_dir, kind);
            match image {
                Some(i) if e.is_video() => img(i).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                Some(i) => img(i).size(px(96.)).object_fit(ObjectFit::Contain).into_any_element(),
                None => div().into_any_element(),
            }
        };
        let name: SharedString = e.name.clone().into();
        let title = if visual {
            let icon = shell_image(cx, &e.path, false, Kind::Large);
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .when_some(icon, |el, i| el.child(img(i).size(px(32.)).flex_none()))
                .child(div().text_size(px(16.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(22.)).child(name.clone()))
                .into_any_element()
        } else {
            div().text_size(px(16.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(22.)).child(name.clone()).into_any_element()
        };
        let parent = std::path::Path::new(&e.path).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let mut rows: Vec<(String, String)> = vec![("Type".into(), e.file_type.clone())];
        if !e.is_dir {
            rows.push(("Size".into(), format_bytes(e.size)));
        }
        rows.push(("File location".into(), parent));
        rows.push(("Date modified".into(), format_date(e.modified)));
        if !e.is_dir {
            if let Some(extra) = self.pane_extra.get(&e.path) {
                rows.extend(extra.iter().cloned());
            } else {
                self.request_pane_extra(e.path.clone(), cx);
            }
        }
        let (share_path, props_path) = (e.path.clone(), e.path.clone());
        let share_name = e.name.clone();
        div()
            .child(Self::hero(hero, generation))
            .child(Self::body(
                div()
                    .child(title)
                    .when(!e.is_dir, |el| {
                        el.child(div().mt(px(14.)).child(self.dp_button("dp-share", &SHARE_ICON, 16., "Share").on_click(cx.listener(move |this, _, _, cx| {
                            if crate::win32::shell::clipboard_set_files(&[share_path.clone()], false).is_ok() {
                                this.show_toast(format!("Copied {share_name} to share"), cx);
                            }
                        }))))
                    })
                    .child(div().mt(px(if e.is_dir { 14. } else { 22. })).mb(px(12.)).text_size(px(13.)).font_weight(gpui::FontWeight::SEMIBOLD).child("Details"))
                    .child(Self::kv_rows(rows))
                    .child(div().mt(px(18.)).child(self.dp_button("dp-props", &WRENCH_ICON, 15., "Properties").on_click(cx.listener(move |this, _, _, _| {
                        let _ = crate::win32::shell::open_properties(this.hwnd, &props_path);
                    })))),
                generation,
            ))
            .into_any_element()
    }

    fn request_pane_extra(&mut self, path: String, cx: &mut Context<Self>) {
        if !self.pane_extra_pending.insert(path.clone()) {
            return;
        }
        let p = path.clone();
        let task = cx.background_executor().spawn(async move { crate::win32::shell::get_file_shell_details(&p) });
        cx.spawn(async move |this, cx| {
            let extra = task.await;
            let _ = this.update(cx, |this, cx| {
                this.pane_extra_pending.remove(&path);
                if this.pane_extra.len() >= 32 {
                    this.pane_extra.clear();
                }
                this.pane_extra.insert(path, extra);
                cx.notify();
            });
        })
        .detach();
    }

    fn preview_empty(&self, icon: Option<gpui::AnyElement>, text: &str, generation: usize) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .p(px(24.))
            .text_size(px(12.5))
            .text_color(theme::c(0x9e9e9e))
            .when_some(icon, |el, i| el.child(div().opacity(0.9).child(i)))
            .child(text.to_string())
            .with_animation(("pv-empty", generation), Animation::new(Duration::from_millis(195)).with_easing(anim::fluent_decelerate()), |el, t| el.opacity(t))
            .into_any_element()
    }

    fn preview_content(&mut self, generation: usize, cx: &mut Context<Self>) -> AnyElement {
        let tab = self.tab();
        if tab.selected.len() != 1 {
            let text = if tab.selected.len() > 1 { "Select a single file to preview." } else { "Select a file to preview." };
            return self.preview_empty(None, text, generation);
        }
        let sel = tab.selected.iter().next().cloned().unwrap_or_default();
        let entry: Option<Entry> = tab.entries.iter().find(|e| e.path == sel).cloned();
        let Some(e) = entry.filter(|e| !e.is_dir) else {
            let icon = shell_image(cx, &sel, true, Kind::Jumbo).map(|i| img(i).size(px(64.)).into_any_element());
            return self.preview_empty(icon, "No preview available.", generation);
        };
        let header_icon = small_icon(cx, &e.path, false);
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .pb(px(8.))
            .border_b_1()
            .border_color(theme::c(0x323232))
            .text_size(px(13.))
            .font_weight(gpui::FontWeight::MEDIUM)
            .when_some(header_icon, |el, i| el.child(img(i).size(px(18.)).flex_none()))
            .child(div().overflow_hidden().text_ellipsis().whitespace_nowrap().child(e.name.clone()));
        let stage = |content: AnyElement| {
            div().flex().flex_1().min_h_0().items_center().justify_center().overflow_hidden().bg(theme::c(0x1c1c1c)).rounded(px(6.)).p(px(10.)).child(content)
        };
        let body: AnyElement = if e.is_image() {
            stage(img(std::path::PathBuf::from(&e.path)).max_w_full().max_h_full().size_full().object_fit(ObjectFit::Contain).rounded(px(4.)).into_any_element()).into_any_element()
        } else if e.is_video() {
            let thumb = shell_image(cx, &e.path, false, Kind::Thumb(512));
            stage(thumb.map(|t| img(t).size_full().object_fit(ObjectFit::Contain).rounded(px(4.)).into_any_element()).unwrap_or_else(|| div().into_any_element())).into_any_element()
        } else if TEXT_EXTS.contains(&e.extension.as_str()) {
            let text = match self.preview_text.get(&e.path) {
                Some(Some(t)) => t.clone(),
                Some(None) => "No preview available.".to_string(),
                None => {
                    self.request_preview_text(e.path.clone(), cx);
                    "Loading preview…".to_string()
                }
            };
            div()
                .id("pv-text")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .bg(theme::c(0x1c1c1c))
                .rounded(px(6.))
                .p(px(10.))
                .font_family("Cascadia Mono")
                .text_size(px(11.5))
                .line_height(gpui::relative(1.45))
                .text_color(theme::c(0xe4e4e4))
                .child(text)
                .into_any_element()
        } else {
            let icon = shell_image(cx, &e.path, false, Kind::Jumbo).map(|i| img(i).size(px(64.)).into_any_element());
            self.preview_empty(icon, "No preview available.", generation)
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .p(px(14.))
            .gap(px(10.))
            .child(header)
            .child(body)
            .with_animation(("pv-wrap", generation), Animation::new(Duration::from_millis(195)).with_easing(anim::fluent_decelerate()), |el, t| el.opacity(t))
            .into_any_element()
    }

    fn request_preview_text(&mut self, path: String, cx: &mut Context<Self>) {
        let p = path.clone();
        self.preview_text.insert(path.clone(), Some("Loading preview…".to_string()));
        let task = cx.background_executor().spawn(async move {
            use std::io::Read;
            let mut f = std::fs::File::open(&p).ok()?;
            let mut buf = vec![0u8; 24 * 1024];
            let n = f.read(&mut buf).ok()?;
            buf.truncate(n);
            if buf.contains(&0) {
                return None;
            }
            Some(String::from_utf8_lossy(&buf).into_owned())
        });
        cx.spawn(async move |this, cx| {
            let text = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.preview_text.len() >= 16 {
                    this.preview_text.clear();
                }
                this.preview_text.insert(path, text);
                cx.notify();
            });
        })
        .detach();
    }

    /// How far the pane's left edge currently is from its open place (its slide animation), so
    /// the list scrollbar can ride along with it instead of jumping.
    pub(super) fn pane_slide_offset(&self) -> f32 {
        let Some(at) = self.pane_slide_at else { return 0.0 };
        let closing = self.pane.is_none();
        if closing && self.pane_closing.is_none() {
            return 0.0;
        }
        let ms = at.elapsed().as_secs_f32() * 1000.0;
        if closing {
            let t = (ms / 170.0).clamp(0.0, 1.0);
            PANE_W * anim::css_bezier(0.4, 0.0, 1.0, 1.0)(t)
        } else {
            let t = (ms / 260.0).clamp(0.0, 1.0);
            PANE_W * (1.0 - anim::fluent_decelerate()(t))
        }
    }

    pub(super) fn render_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let closing = self.pane.is_none();
        let mode = self.pane.or(self.pane_closing)?;
        // The slide is computed here (not `with_animation`): a new animation id on close would
        // reset the state of the content's own entrance animations and replay them (a flash).
        if self.pane_slide_at.is_none() {
            self.pane_slide_at = Some(std::time::Instant::now());
        }
        let offset = self.pane_slide_offset();
        let duration = if closing { 170 } else { 260 };
        if self.pane_slide_at.is_some_and(|at| at.elapsed().as_millis() < duration) {
            window.request_animation_frame();
        }
        let key = format!("{:?}|{}|{}|{:?}", mode, self.tab().id, self.tab().path, {
            let mut v: Vec<&String> = self.tab().selected.iter().collect();
            v.sort();
            v
        });
        if key != self.pane_key {
            self.pane_key = key;
            self.pane_morph += 1;
        }
        let morph = self.pane_morph;
        let content = match mode {
            PaneMode::Details => self.details_content(morph, cx),
            PaneMode::Preview => self.preview_content(morph, cx),
        };
        Some(
            div()
                .flex_none()
                .w(px(PANE_W))
                .h_full()
                .overflow_hidden()
                .child(
                    div()
                        .id("details-pane")
                        .relative()
                        .w(px(PANE_W))
                        .h_full()
                        .bg(theme::c(0x191919))
                        .border_l_1()
                        .border_color(theme::c(0x2b2b2b))
                        .overflow_y_scroll()
                        .text_color(theme::c(0xffffff))
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(content)
                        .left(px(offset)),
                )
                .into_any_element(),
        )
    }
}

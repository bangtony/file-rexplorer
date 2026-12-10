use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    anchored, canvas, deferred, div, img, point, prelude::*, px, rgb, Animation, AnimationExt, AnyElement, Bounds, Context,
    Hsla, MouseButton, MouseDownEvent, Pixels, Point, RenderImage, SharedString, Window,
};

use super::theme;
use super::anim;
use super::explorer::Explorer;
use super::icon::Icon;
use super::icon_data;

pub type Action = Rc<dyn Fn(&mut Explorer, &mut Window, &mut Context<Explorer>)>;
pub type BoundsMap = Rc<RefCell<HashMap<String, Bounds<Pixels>>>>;

#[derive(Clone, Copy, PartialEq)]
pub enum MenuStyle {
    Plain,
    Command,
    Classic,
    Crumb,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mark {
    None,
    Radio(bool),
    Check(bool),
}

#[derive(Clone)]
pub enum MenuIcon {
    None,
    Svg(&'static Icon),
    Image(Arc<RenderImage>),
    Shell(String, bool),
}

#[derive(Clone)]
pub struct MenuItem {
    pub label: SharedString,
    pub icon: MenuIcon,
    pub mark: Mark,
    pub shortcut: Option<SharedString>,
    pub disabled: bool,
    pub bold: bool,
    pub action: Option<Action>,
    pub submenu: Option<Vec<Entry>>,
}

#[derive(Clone)]
pub enum Entry {
    Item(MenuItem),
    Sep,
}

pub fn item(label: impl Into<SharedString>, action: impl Fn(&mut Explorer, &mut Window, &mut Context<Explorer>) + 'static) -> MenuItem {
    MenuItem { label: label.into(), icon: MenuIcon::None, mark: Mark::None, shortcut: None, disabled: false, bold: false, action: Some(Rc::new(action)), submenu: None }
}

pub fn submenu(label: impl Into<SharedString>, entries: Vec<Entry>) -> MenuItem {
    MenuItem { label: label.into(), icon: MenuIcon::None, mark: Mark::None, shortcut: None, disabled: false, bold: false, action: None, submenu: Some(entries) }
}

impl MenuItem {
    pub fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = MenuIcon::Svg(icon);
        self
    }
    pub fn shell_icon(mut self, path: impl Into<String>, is_dir: bool) -> Self {
        self.icon = MenuIcon::Shell(path.into(), is_dir);
        self
    }
    pub fn radio(mut self, on: bool) -> Self {
        self.mark = Mark::Radio(on);
        self
    }
    pub fn check(mut self, on: bool) -> Self {
        self.mark = Mark::Check(on);
        self
    }
    pub fn shortcut(mut self, s: impl Into<SharedString>) -> Self {
        self.shortcut = Some(s.into());
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn bold(mut self, b: bool) -> Self {
        self.bold = b;
        self
    }
    pub fn entry(self) -> Entry {
        Entry::Item(self)
    }
}

pub struct OpenMenu {
    pub style: MenuStyle,
    pub entries: Vec<Entry>,
    pub origin: Point<Pixels>,
    pub anchor: Option<String>,
    pub sub: Option<usize>,
    pub generation: usize,
}

struct Metrics {
    min_w: f32,
    pad_x: f32,
    pad_y: f32,
    item_h: f32,
    gap: f32,
    font: f32,
    bg: u32,
    border: u32,
    radius: f32,
    hover: u32,
    disabled: u32,
}

fn metrics(style: MenuStyle) -> Metrics {
    let mut m = metrics_dark(style);
    if theme::is_light() {
        // Windows 11 light flyout / context menu.
        m.bg = 0xf9f9f9;
        m.border = 0xe5e5e5;
        m.hover = if style == MenuStyle::Classic { 0xe5e5e5 } else { 0xf0f0f0 };
        m.disabled = 0xa0a0a0;
    }
    m
}

fn metrics_dark(style: MenuStyle) -> Metrics {
    match style {
        MenuStyle::Plain => Metrics { min_w: 232., pad_x: 5., pad_y: 5., item_h: 32., gap: 2., font: 12.5, bg: 0x2b2b2b, border: 0x424242, radius: 8., hover: 0x3b3b3b, disabled: 0x636363 },
        MenuStyle::Crumb => Metrics { min_w: 112., pad_x: 5., pad_y: 5., item_h: 34., gap: 2., font: 13.5, bg: 0x2b2b2b, border: 0x424242, radius: 8., hover: 0x3b3b3b, disabled: 0x636363 },
        MenuStyle::Command => Metrics { min_w: 184., pad_x: 4., pad_y: 4., item_h: 34., gap: 2., font: 14., bg: 0x2c2c2c, border: 0x3f3f3f, radius: 8., hover: 0x3b3b3b, disabled: 0x707070 },
        MenuStyle::Classic => Metrics { min_w: 240., pad_x: 0., pad_y: 5., item_h: 22., gap: 0., font: 12., bg: 0x2b2b2b, border: 0x3e3e3e, radius: 6., hover: 0x414141, disabled: 0x787878 },
    }
}

pub fn tracker(map: &BoundsMap, key: impl Into<String>) -> impl IntoElement {
    let map = map.clone();
    let key = key.into();
    canvas(move |bounds, _, _| { map.borrow_mut().insert(key, bounds); }, |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

impl Explorer {
    pub(super) fn open_menu(&mut self, style: MenuStyle, entries: Vec<Entry>, origin: Point<Pixels>, anchor: Option<&str>, cx: &mut Context<Self>) {
        if let (Some(a), Some(open)) = (anchor, &self.menu) {
            if open.anchor.as_deref() == Some(a) {
                self.close_menu(cx);
                return;
            }
        }
        self.menu_generation += 1;
        self.menu = Some(OpenMenu { style, entries, origin, anchor: anchor.map(str::to_string), sub: None, generation: self.menu_generation });
        cx.notify();
    }

    pub(super) fn open_menu_below(&mut self, style: MenuStyle, entries: Vec<Entry>, anchor: &str, cx: &mut Context<Self>) {
        let bounds = self.bounds.borrow().get(anchor).copied();
        let origin = bounds.map(|b| point(b.left(), b.bottom() + px(4.))).unwrap_or_default();
        self.open_menu(style, entries, origin, Some(anchor), cx);
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
            cx.notify();
        }
    }

    fn menu_contains(&self, position: Point<Pixels>) -> bool {
        let map = self.bounds.borrow();
        let inside = |key: &str| map.get(key).is_some_and(|b| b.contains(&position));
        inside("menu-root") || inside("menu-sub") || self.menu.as_ref().and_then(|m| m.anchor.as_deref()).is_some_and(inside)
    }

    fn render_menu_item(&mut self, style: MenuStyle, it: &MenuItem, index: usize, sub_level: bool, has_marks: bool, has_icons: bool, accent: Hsla, cx: &mut Context<Self>) -> AnyElement {
        let m = metrics(style);
        let base: Hsla = if it.disabled { gpui::rgb(m.disabled).into() } else { theme::c(0xffffff).into() };
        let resolved = match &it.icon {
            MenuIcon::Shell(path, is_dir) => super::icons::small_icon(cx, path, *is_dir).map(MenuIcon::Image).unwrap_or(MenuIcon::None),
            other => other.clone(),
        };
        let open_sub = !sub_level && self.menu.as_ref().is_some_and(|o| o.sub == Some(index)) && it.submenu.is_some();
        let mut left = div().flex().items_center().min_w_0().gap(px(match style {
            MenuStyle::Command => 10.,
            MenuStyle::Classic => 10.,
            _ => 12.,
        }));
        match style {
            MenuStyle::Command => {
                if has_marks {
                    let mark = match it.mark {
                        Mark::Radio(true) => div().size(px(4.5)).rounded_full().bg(theme::c(0xdcdcdc)).into_any_element(),
                        Mark::Check(true) => icon_data::MENU_CHECK.render_wh(11., 9., theme::c(0xe4e4e4).into(), accent),
                        _ => div().into_any_element(),
                    };
                    left = left.child(div().flex().flex_none().items_center().justify_center().size(px(16.)).child(mark));
                }
                if has_icons {
                    let icon_color: Hsla = theme::c(if it.disabled { 0x707070 } else { 0xf0f0f0 }).into();
                    let acc = if it.disabled { theme::c(0x707070).into() } else { accent };
                    let icon = match &resolved {
                        MenuIcon::Svg(icon) => icon.render(16., icon_color, acc),
                        MenuIcon::Image(image) => img(image.clone()).size(px(16.)).into_any_element(),
                        _ => div().into_any_element(),
                    };
                    left = left.child(div().flex().flex_none().items_center().justify_center().size(px(18.)).child(icon));
                }
            }
            MenuStyle::Crumb => {}
            MenuStyle::Plain | MenuStyle::Classic => {
                let size = if style == MenuStyle::Classic { 16. } else { 18. };
                let gutter = match (&resolved, it.mark) {
                    (MenuIcon::Image(image), _) => img(image.clone()).size(px(16.)).into_any_element(),
                    (MenuIcon::Svg(icon), _) => icon.render(16., base, accent),
                    (_, Mark::Check(true)) => icon_data::MENU_CHECK.render_wh(11., 9., base, accent),
                    (_, Mark::Radio(true)) => div().text_size(px(if style == MenuStyle::Classic { 9. } else { 11. })).child("●").into_any_element(),
                    _ => div().into_any_element(),
                };
                left = left.child(div().flex().flex_none().items_center().justify_center().size(px(size)).child(gutter));
            }
        }
        left = left.child(div().whitespace_nowrap().when(it.bold, |d| d.font_weight(gpui::FontWeight::SEMIBOLD)).child(it.label.clone()));
        let right: Option<AnyElement> = if it.submenu.is_some() {
            let color: Hsla = match style {
                MenuStyle::Classic => self.accent_light.into(),
                MenuStyle::Command => theme::c(0xc8c8c8).into(),
                _ => theme::c(0xa8a8a8).into(),
            };
            Some(icon_data::MENU_ARROW.render_wh(7., 10., color, color))
        } else {
            it.shortcut.clone().map(|s| div().flex_none().text_size(px(11.5)).text_color(theme::c(0xa0a0a0)).child(s).into_any_element())
        };
        let mut row = div()
            .id(if sub_level { ("menu-sub-item", index) } else { ("menu-item", index) })
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(match style {
                MenuStyle::Command => 18.,
                MenuStyle::Classic => 10.,
                MenuStyle::Crumb => 0.,
                MenuStyle::Plain => 14.,
            }))
            .h(px(m.item_h))
            .rounded(px(if style == MenuStyle::Classic { 3. } else { 4. }))
            .text_size(px(m.font))
            .text_color(if style == MenuStyle::Crumb { theme::c(0xf4f4f4).into() } else { base });
        row = match style {
            MenuStyle::Classic => row.mx(px(3.)).pl(px(7.)).pr(px(8.)),
            MenuStyle::Crumb => row.px(px(14.)),
            _ => row.pl(px(10.)).pr(px(12.)),
        };
        if it.bold && style == MenuStyle::Crumb {
            row = row.text_color(theme::c(0xffffff));
        }
        if open_sub {
            row = row.bg(rgb(m.hover));
        }
        if !it.disabled {
            row = row.hover(move |s| s.bg(rgb(m.hover)));
        }
        if !sub_level {
            let has_sub = it.submenu.is_some() && !it.disabled;
            row = row.on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if !*hovered {
                    return;
                }
                if let Some(menu) = this.menu.as_mut() {
                    let next = if has_sub { Some(index) } else { None };
                    if menu.sub != next {
                        menu.sub = next;
                        cx.notify();
                    }
                }
            }));
        }
        if let (Some(action), false) = (it.action.clone(), it.disabled) {
            row = row.on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.close_menu(cx);
                action(this, window, cx);
            }));
        }
        row = row.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if !sub_level && it.submenu.is_some() {
            row = row.child(tracker(&self.bounds, format!("menu-item-{index}")));
        }
        row.child(left).when_some(right, |r, el| r.child(el)).into_any_element()
    }

    fn render_menu_panel(&mut self, style: MenuStyle, entries: &[Entry], sub_level: bool, generation: usize, cx: &mut Context<Self>) -> AnyElement {
        let m = metrics(style);
        let accent: Hsla = self.accent_light.into();
        let has_marks = entries.iter().any(|e| matches!(e, Entry::Item(i) if i.mark != Mark::None));
        let has_icons = entries.iter().any(|e| matches!(e, Entry::Item(i) if !matches!(i.icon, MenuIcon::None)));
        let mut panel = div()
            .id(if sub_level { "menu-sub" } else { "menu-root" })
            .relative()
            .flex()
            .flex_col()
            .gap(px(m.gap))
            .min_w(px(if sub_level { match style { MenuStyle::Classic => 196., MenuStyle::Command => 184., _ => 205. } } else { m.min_w }))
            .px(px(m.pad_x))
            .py(px(m.pad_y))
            .bg(rgb(m.bg))
            .border_1()
            .border_color(rgb(m.border))
            .rounded(px(m.radius))
            .font_family(super::theme::FONT)
            .occlude()
            .child(tracker(&self.bounds, if sub_level { "menu-sub" } else { "menu-root" }))
            .on_mouse_down_out(cx.listener(|this, e: &MouseDownEvent, _, cx| {
                if !this.menu_contains(e.position) {
                    this.close_menu(cx);
                }
            }));
        if style == MenuStyle::Crumb {
            panel = panel.max_w(px(300.)).max_h(px(360.)).overflow_y_scroll();
        }
        for (i, entry) in entries.iter().enumerate() {
            panel = match entry {
                Entry::Sep => panel.child(match style {
                    MenuStyle::Command => div().h(px(1.)).my(px(4.)).mx(px(-4.)).bg(theme::c(0x3e3e3e)),
                    MenuStyle::Classic => div().h(px(1.)).my(px(3.)).mx(px(6.)).bg(theme::c(0x3e3e3e)),
                    _ => div().h(px(1.)).my(px(4.)).mx(px(6.)).bg(theme::c(0x3e3e3e)),
                }),
                Entry::Item(it) => panel.child(self.render_menu_item(style, it, i, sub_level, has_marks, has_icons, accent, cx)),
            };
        }
        let (dx, dy) = if sub_level { (-8., 0.) } else { (0., -10.) };
        let easing = anim::fluent_decelerate();
        let duration = if sub_level { 140 } else { 165 };
        panel
            .with_animation(
                (if sub_level { "menu-sub-anim" } else { "menu-anim" }, generation),
                Animation::new(Duration::from_millis(duration)).with_easing(easing),
                move |el, t| el.opacity(t).mt(px(dy * (1. - t))).ml(px(dx * (1. - t))),
            )
            .into_any_element()
    }

    pub(super) fn render_menus(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let style = menu.style;
        let origin = menu.origin;
        let generation = menu.generation;
        let entries = menu.entries.clone();
        let sub = menu.sub.and_then(|i| match entries.get(i) {
            Some(Entry::Item(it)) => it.submenu.clone().map(|s| (i, s)),
            _ => None,
        });
        let root = self.render_menu_panel(style, &entries, false, generation, cx);
        let mut layer = div().child(deferred(anchored().position(origin).snap_to_window_with_margin(px(8.)).child(root)).with_priority(2));
        if let Some((i, sub_entries)) = sub {
            let item_bounds = self.bounds.borrow().get(&format!("menu-item-{i}")).copied();
            let root_bounds = self.bounds.borrow().get("menu-root").copied();
            if let (Some(ib), Some(rb)) = (item_bounds, root_bounds) {
                let sub_origin = point(rb.right() - px(2.), ib.top() - px(5.));
                let panel = self.render_menu_panel(style, &sub_entries, true, generation * 1000 + i, cx);
                layer = layer.child(deferred(anchored().position(sub_origin).snap_to_window_with_margin(px(6.)).child(panel)).with_priority(3));
            }
        }
        Some(layer.into_any_element())
    }
}

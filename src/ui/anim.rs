use std::time::Duration;

use gpui::{div, prelude::*, px, Animation, AnimationExt, AnyElement, SharedString};

pub fn css_bezier(x1: f32, y1: f32, x2: f32, y2: f32) -> impl Fn(f32) -> f32 + Clone {
    move |t: f32| {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        let bx = |s: f32| 3.0 * x1 * s * (1.0 - s).powi(2) + 3.0 * x2 * s * s * (1.0 - s) + s.powi(3);
        let by = |s: f32| 3.0 * y1 * s * (1.0 - s).powi(2) + 3.0 * y2 * s * s * (1.0 - s) + s.powi(3);
        let dx = |s: f32| 3.0 * x1 * (1.0 - s).powi(2) + 6.0 * (x2 - x1) * s * (1.0 - s) + 3.0 * (1.0 - x2) * s * s;
        let mut s = t;
        for _ in 0..8 {
            let err = bx(s) - t;
            let d = dx(s);
            if err.abs() < 1e-5 || d.abs() < 1e-6 {
                break;
            }
            s = (s - err / d).clamp(0.0, 1.0);
        }
        by(s)
    }
}

pub fn fluent_decelerate() -> impl Fn(f32) -> f32 + Clone {
    css_bezier(0.1, 0.9, 0.2, 1.0)
}

pub fn fluent_out() -> impl Fn(f32) -> f32 + Clone {
    css_bezier(0.16, 1.0, 0.3, 1.0)
}

/// How the content of a tab appeared (the `pendingNavAnim` of 0.1.0).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NavAnim {
    In,
    Back,
    Up,
    Tab,
}

/// `row-anim-*` keyframes: (duration ms, stagger ms, start offset px, fluent-out easing?)
fn row_params(kind: NavAnim) -> (u64, u64, f32, bool) {
    match kind {
        NavAnim::In => (200, 6, 12.0, false),
        NavAnim::Back => (190, 5, -10.0, false),
        NavAnim::Up => (185, 5, -10.0, false),
        NavAnim::Tab => (160, 5, 7.0, true),
    }
}

/// `card-enter` / `card-enter-back` keyframes.
fn card_params(kind: NavAnim) -> (u64, u64, f32, bool) {
    if kind == NavAnim::Back { (195, 5, -12.0, false) } else { (210, 7, 14.0, true) }
}

fn enter(el: AnyElement, id: SharedString, (dur, step, from, out): (u64, u64, f32, bool), stagger: usize) -> AnyElement {
    let delay = stagger as u64 * step;
    let total = (dur + delay) as f32;
    let easing = if out { css_bezier(0.16, 1.0, 0.3, 1.0) } else { css_bezier(0.1, 0.9, 0.2, 1.0) };
    div()
        .relative()
        .child(el)
        .with_animation(id, Animation::new(Duration::from_millis(dur + delay)), move |el, t| {
            let local = ((t * total - delay as f32) / dur as f32).clamp(0.0, 1.0);
            let e = easing(local);
            el.opacity(e).top(px(from * (1.0 - e)))
        })
        .into_any_element()
}

/// Chevron rotation with a CSS-like `transition: transform` when it was the one just toggled.
pub fn turn(svg: gpui::Svg, id: SharedString, toggled: bool, from: f32, to: f32, ms: u64) -> AnyElement {
    if !toggled {
        return svg.with_transformation(gpui::Transformation::rotate(gpui::radians(to))).into_any_element();
    }
    let ease = css_bezier(0.16, 1.0, 0.3, 1.0);
    svg.with_animation(id, Animation::new(Duration::from_millis(ms)), move |el, t| {
        el.with_transformation(gpui::Transformation::rotate(gpui::radians(from + (to - from) * ease(t))))
    })
    .into_any_element()
}

pub fn row_enter(el: AnyElement, id: SharedString, kind: NavAnim, stagger: usize) -> AnyElement {
    enter(el, id, row_params(kind), stagger.min(28))
}

pub fn card_enter(el: AnyElement, id: SharedString, kind: NavAnim, stagger: usize, max: usize) -> AnyElement {
    enter(el, id, card_params(kind), stagger.min(max))
}

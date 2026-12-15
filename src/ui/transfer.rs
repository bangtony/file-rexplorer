//! Copy / move with Explorer's logic and WinUI-style UI: the "Replace or Skip Files" dialog,
//! "Let me decide for each file" (keep copied / existing / both) and a progress panel
//! ("N% complete", Name, Time remaining, Items remaining, Pause / Cancel). The work runs in
//! `win32::transfer` on its own thread; the panel is not modal, so the window stays usable.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt;
use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};

use super::dialog::{dialog_button, Dialog};
use super::explorer::Explorer;
use super::icon_data as ic;
use super::model::format_date;
use super::theme;
use crate::win32::transfer::{Choice, Conflict, Control, Event, Progress};

#[derive(PartialEq)]
pub enum Ask {
    No,
    Summary,
    Each,
    /// File In Use / File Access Denied: Try Again, Skip, Cancel.
    InUse { name: String, path: String, app: Option<String>, denied: bool },
}

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Copy,
    Move,
    /// To the Recycle Bin.
    Delete,
}

pub struct Transfer {
    generation: usize,
    pub is_move: bool,
    pub deleting: bool,
    /// File In Use: "Do this for all current items".
    pub in_use_all: bool,
    pub count: usize,
    pub from: String,
    pub to: String,
    dest: String,
    pub progress: Progress,
    pub ctrl: Arc<Control>,
    choice_tx: std::sync::mpsc::Sender<Choice>,
    pub conflicts: Vec<Conflict>,
    pub ask: Ask,
    /// "Let me decide": per conflict (keep copied, keep existing).
    pub keep: Vec<(bool, bool)>,
    pub skip_same: bool,
    /// The progress panel is visible (after a short delay, like Explorer).
    pub shown: bool,
    pub details: bool,
    started: Instant,
    paused_for: Duration,
    paused_at: Option<Instant>,
}

const SHOW_AFTER_MS: u64 = 600;

pub fn human_size(b: u64) -> String {
    const U: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    if b < 1024 {
        return format!("{b} bytes");
    }
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024. && i < U.len() - 1 {
        v /= 1024.;
        i += 1;
    }
    if v >= 100. {
        format!("{v:.0} {}", U[i])
    } else if v >= 10. {
        format!("{v:.1} {}", U[i])
    } else {
        format!("{v:.2} {}", U[i])
    }
}

fn eta(secs: f64) -> String {
    let s = secs.ceil() as u64;
    match s {
        0..=4 => "A few seconds".into(),
        5..=59 => format!("About {s} seconds"),
        60..=119 => "About 1 minute".into(),
        120..=3599 => format!("About {} minutes", s / 60),
        _ => format!("About {} hours {} minutes", s / 3600, s % 3600 / 60),
    }
}

fn parent_title(explorer: &Explorer, path: &str) -> String {
    let parent = std::path::Path::new(path).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    explorer.places.title(&parent)
}

impl Explorer {
    /// Copies or moves `paths` into `dest` (queued behind a running transfer of this window).
    pub(super) fn start_transfer(&mut self, paths: Vec<String>, dest: String, is_move: bool, cx: &mut Context<Self>) {
        self.start_operation(paths, dest, if is_move { Mode::Move } else { Mode::Copy }, cx);
    }

    /// Moves `paths` to the Recycle Bin with the same progress panel (and Undo).
    pub(super) fn start_delete(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        self.start_operation(paths, String::new(), Mode::Delete, cx);
    }

    fn start_operation(&mut self, paths: Vec<String>, dest: String, mode: Mode, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        if self.transfer.is_some() {
            self.transfer_queue.push_back((paths, dest, mode));
            return;
        }
        let is_move = mode == Mode::Move;
        self.transfer_generation += 1;
        let generation = self.transfer_generation;
        let ctrl = Arc::new(Control::default());
        let (tx, mut rx) = futures::channel::mpsc::unbounded();
        let (choice_tx, choice_rx) = std::sync::mpsc::channel();
        let from = parent_title(self, &paths[0]);
        let to = if mode == Mode::Delete { "Recycle Bin".to_string() } else { self.places.title(&dest) };
        self.transfer = Some(Transfer {
            generation,
            is_move,
            deleting: mode == Mode::Delete,
            in_use_all: false,
            count: paths.len(),
            from,
            to,
            dest: dest.clone(),
            progress: Progress::default(),
            ctrl: ctrl.clone(),
            choice_tx,
            conflicts: Vec::new(),
            ask: Ask::No,
            keep: Vec::new(),
            skip_same: false,
            shown: false,
            details: true,
            started: Instant::now(),
            paused_for: Duration::ZERO,
            paused_at: None,
        });
        std::thread::Builder::new()
            .name("transfer".into())
            .spawn(move || match mode {
                Mode::Delete => crate::win32::transfer::delete(paths, tx, ctrl),
                _ => crate::win32::transfer::run(paths, dest, is_move, tx, choice_rx, ctrl),
            })
            .ok();
        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.next().await {
                let done = matches!(event, Event::Done(_));
                if this.update(cx, |this, cx| this.transfer_event(generation, event, cx)).is_err() || done {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(SHOW_AFTER_MS)).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(t) = this.transfer.as_mut().filter(|t| t.generation == generation) {
                    t.shown = true;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn transfer_event(&mut self, generation: usize, event: Event, cx: &mut Context<Self>) {
        if self.transfer.as_ref().is_none_or(|t| t.generation != generation) {
            return;
        }
        match event {
            Event::Progress(p) => {
                if let Some(t) = self.transfer.as_mut() {
                    t.progress = p;
                }
            }
            Event::Conflicts(list) => {
                if let Some(t) = self.transfer.as_mut() {
                    t.keep = vec![(false, false); list.len()];
                    t.conflicts = list;
                    t.ask = Ask::Summary;
                }
                self.close_menu(cx);
                self.hide_tip(cx);
                self.dialog_closing = None;
                self.dialog = Some(Dialog::Transfer);
                self.dialog_generation += 1;
                self.focus_dialog = true;
            }
            Event::InUse { name, path, app, denied } => {
                if let Some(t) = self.transfer.as_mut() {
                    t.ask = Ask::InUse { name, path, app, denied };
                }
                self.close_menu(cx);
                self.hide_tip(cx);
                self.dialog_closing = None;
                self.dialog = Some(Dialog::Transfer);
                self.dialog_generation += 1;
                self.focus_dialog = true;
            }
            Event::Done(s) => {
                let t = self.transfer.take().expect("transfer");
                if matches!(self.dialog, Some(Dialog::Transfer)) {
                    self.dialog = None;
                }
                let u = s.undo.clone();
                if t.deleting {
                    if !u.deleted.is_empty() {
                        self.push_undo(super::interact::Undo::Delete { paths: u.deleted });
                    }
                } else if t.is_move {
                    if !u.moves.is_empty() {
                        self.push_undo(super::interact::Undo::Move { moves: u.moves, dirs: u.dirs });
                    }
                } else if !u.files.is_empty() || !u.dirs.is_empty() {
                    self.push_undo(super::interact::Undo::Copy { files: u.files, dirs: u.dirs });
                }
                let noun = |n: usize| if n == 1 { "item" } else { "items" };
                let verb = if t.deleting { "Moved" } else if t.is_move { "Moved" } else { "Copied" };
                let what = if t.deleting { "delete" } else if t.is_move { "move" } else { "copy" };
                if s.failed > 0 {
                    let e = s.first_error.unwrap_or_default();
                    self.show_toast(format!("Couldn't {what} {} {}. {e}", s.failed, noun(s.failed)), cx);
                } else if s.cancelled {
                    if s.done > 0 {
                        self.show_toast(if t.deleting { "Deleting cancelled" } else if t.is_move { "Moving cancelled" } else { "Copying cancelled" }, cx);
                    }
                } else if s.done == 0 && s.skipped > 0 {
                    self.show_toast(format!("Skipped {} {}", s.skipped, noun(s.skipped)), cx);
                } else if s.done > 0 {
                    self.show_toast(format!("{verb} {} {} to {}", t.count, noun(t.count), t.to), cx);
                }
                // Like Explorer: what was pasted / dropped into the open folder is selected.
                let here = self.tab().path.trim_end_matches('\\').eq_ignore_ascii_case(t.dest.trim_end_matches('\\'));
                if here && !s.placed.is_empty() {
                    self.pending_select = s.placed;
                } else {
                    self.tab_mut().selected.clear();
                }
                self.refresh(cx);
                if let Some((paths, dest, mode)) = self.transfer_queue.pop_front() {
                    self.start_operation(paths, dest, mode, cx);
                }
            }
        }
        cx.notify();
    }

    fn transfer_answer(&mut self, choice: Choice, cx: &mut Context<Self>) {
        let Some(t) = self.transfer.as_mut() else { return };
        if matches!(choice, Choice::Cancel) {
            t.ctrl.cancel.store(true, Ordering::Relaxed);
        }
        let _ = t.choice_tx.send(choice);
        t.ask = Ask::No;
        // The time spent asking does not count for the time remaining.
        t.started = Instant::now();
        self.begin_transfer_dialog_close(cx);
    }

    fn begin_transfer_dialog_close(&mut self, cx: &mut Context<Self>) {
        if matches!(self.dialog, Some(Dialog::Transfer)) {
            self.begin_dialog_close(cx);
            self.focus_main = true;
        }
        cx.notify();
    }

    pub(super) fn transfer_cancel(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.transfer.as_mut() else { return };
        if t.ask != Ask::No {
            self.transfer_answer(Choice::Cancel, cx);
            return;
        }
        t.ctrl.cancel.store(true, Ordering::Relaxed);
        t.ctrl.paused.store(false, Ordering::Relaxed);
        cx.notify();
    }

    fn transfer_pause(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.transfer.as_mut() else { return };
        let paused = !t.ctrl.paused.load(Ordering::Relaxed);
        t.ctrl.paused.store(paused, Ordering::Relaxed);
        if paused {
            t.paused_at = Some(Instant::now());
        } else if let Some(at) = t.paused_at.take() {
            t.paused_for += at.elapsed();
        }
        cx.notify();
    }

    /// Keys while a conflict question is open.
    pub(super) fn transfer_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(t) = self.transfer.as_ref() else { return false };
        match (key, &t.ask) {
            ("escape", Ask::Each) => {
                if let Some(t) = self.transfer.as_mut() {
                    t.ask = Ask::Summary;
                }
                cx.notify();
            }
            ("escape", _) => self.transfer_answer(Choice::Cancel, cx),
            ("enter", Ask::Each) => self.transfer_continue(cx),
            ("enter", Ask::InUse { .. }) => self.transfer_answer(Choice::Retry, cx),
            _ => return false,
        }
        true
    }

    fn transfer_continue(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.transfer.as_ref() else { return };
        let keep: Vec<(bool, bool)> = t.conflicts.iter().zip(&t.keep).map(|(c, k)| if t.skip_same && c.same() { (false, true) } else { *k }).collect();
        if keep.iter().any(|k| !k.0 && !k.1) {
            return;
        }
        self.transfer_answer(Choice::Each(keep), cx);
    }

    fn verb_line(t: &Transfer) -> String {
        let noun = if t.count == 1 { "item" } else { "items" };
        if t.deleting {
            return format!("Deleting {} {noun} from {}", t.count, t.from);
        }
        format!("{} {} {noun} from {} to {}", if t.is_move { "Moving" } else { "Copying" }, t.count, t.from, t.to)
    }

    /// The conflict dialog (as `Dialog::Transfer`).
    pub(super) fn render_transfer_dialog(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let Some(t) = self.transfer.as_ref() else {
            return div().into_any_element();
        };
        if t.ask == Ask::Each {
            return self.render_transfer_each(cx);
        }
        if matches!(t.ask, Ask::InUse { .. }) {
            return self.render_in_use(cx);
        }
        let n = t.conflicts.len();
        let accent = self.accent_light;
        let option = |id: &'static str, icon: &'static super::icon::Icon, label: &'static str| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(14.))
                .h(px(56.))
                .px(px(14.))
                .rounded(px(4.))
                .cursor_pointer()
                .bg(theme::c(0x323232))
                .border_1()
                .border_color(theme::c(0x3a3a3a))
                .hover(|s| s.bg(theme::c(0x3a3a3a)))
                .active(|s| s.bg(theme::c(0x2c2c2c)))
                .child(div().flex_none().size(px(24.)).flex().items_center().justify_center().child(icon.render(22., accent.into(), accent.into())))
                .child(div().text_size(px(14.)).line_height(px(20.)).child(label))
        };
        let body = div()
            .flex()
            .flex_col()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(20.))
            .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(28.)).child("Replace or Skip Files"))
            .child(div().mt(px(8.)).line_height(px(20.)).text_color(theme::c(0xcfcfcf)).child(Self::verb_line(t)))
            .child(div().mt(px(12.)).mb(px(16.)).line_height(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).child(if n == 1 {
                "The destination already has a file with the same name".to_string()
            } else {
                format!("The destination has {n} files with the same names")
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(option("tr-replace", &ic::MENU_CHECK, if n == 1 { "Replace the file in the destination" } else { "Replace the files in the destination" }).on_click(cx.listener(|this, _, _, cx| this.transfer_answer(Choice::Replace, cx))))
                    .child(option("tr-skip", &ic::CMD_RESTORE, if n == 1 { "Skip this file" } else { "Skip these files" }).on_click(cx.listener(|this, _, _, cx| this.transfer_answer(Choice::Skip, cx))))
                    .child(option("tr-each", &ic::MENU_DETAILS, if n == 1 { "Compare info for both files" } else { "Let me decide for each file" }).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(t) = this.transfer.as_mut() {
                            t.ask = Ask::Each;
                        }
                        cx.notify();
                    }))),
            );
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .p(px(24.))
            .bg(theme::c(0x202020))
            .border_t_1()
            .border_color(theme::c(0x1c1c1c))
            .child(dialog_button("tr-cancel", "Cancel", None, true).on_click(cx.listener(|this, _, _, cx| this.transfer_answer(Choice::Cancel, cx))));
        Self::dialog_panel("transfer-dialog", 480.).child(body).child(footer).into_any_element()
    }

    fn dialog_panel(id: &'static str, w: f32) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .flex_col()
            .w(px(w))
            .bg(theme::pick(0x2b2b2b, 0xffffff))
            .border_1()
            .border_color(theme::c(0x3a3a3a))
            .rounded(px(8.))
            .overflow_hidden()
            .text_size(px(14.))
            .text_color(theme::c(0xffffff))
            .font_family(theme::FONT_WINUI)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    fn check_box(&self, id: (&'static str, usize), checked: bool, partial: bool) -> gpui::Stateful<gpui::Div> {
        let accent = self.accent_light;
        let on = checked || partial;
        div()
            .id(id)
            .cursor_pointer()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(18.))
            .rounded(px(4.))
            .border_1()
            .border_color(if on { accent } else { theme::c(0x9a9a9a) })
            .when(on, |el| el.bg(accent))
            .when(!on, |el| el.hover(|s| s.bg(theme::c(0x3a3a3a))))
            .when(checked, |el| el.child(ic::MENU_CHECK.render_wh(11., 9., theme::c(0x000000).into(), theme::c(0x000000).into())))
            .when(partial && !checked, |el| el.child(div().w(px(8.)).h(px(1.5)).bg(theme::c(0x000000))))
    }

    /// "Let me decide for each file": which version of each file to keep.
    fn render_transfer_each(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.transfer.as_ref().expect("transfer");
        let accent = self.accent_light;
        let n = t.conflicts.len();
        let same = t.conflicts.iter().filter(|c| c.same()).count();
        let skip_same = t.skip_same;
        let effective: Vec<(bool, bool)> = t.conflicts.iter().zip(&t.keep).map(|(c, k)| if skip_same && c.same() { (false, true) } else { *k }).collect();
        let all_src = effective.iter().all(|k| k.0);
        let any_src = effective.iter().any(|k| k.0);
        let all_dst = effective.iter().all(|k| k.1);
        let any_dst = effective.iter().any(|k| k.1);
        let ready = effective.iter().all(|k| k.0 || k.1);
        let tint = |a: f32| {
            let mut h: gpui::Hsla = accent.into();
            h.a = a;
            h
        };
        // One version of a file: a selectable tile (click anywhere on it), accent when kept.
        let side = |this: &Self, id: &'static str, i: usize, checked: bool, size: u64, time: i64, newer: bool, larger: bool, locked: bool, src: bool, caption: String, cx: &mut Context<Self>| {
            let badge = |label: &'static str| {
                div()
                    .flex_none()
                    .px(px(6.))
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .rounded(px(9.))
                    .bg(tint(0.22))
                    .text_size(px(11.))
                    .text_color(accent)
                    .child(label)
            };
            div()
                .id((id, i))
                .flex()
                .flex_1()
                .min_w_0()
                .gap(px(10.))
                .p(px(10.))
                .rounded(px(6.))
                .border_1()
                .border_color(if checked { tint(0.75) } else { theme::c(0x3a3a3a).into() })
                .bg(if checked { tint(0.10) } else { theme::c(0x2b2b2b).into() })
                .when(locked, |el| el.opacity(0.55))
                .when(!locked, |el| {
                    el.cursor_pointer().hover(|s| s.border_color(theme::c(0x5a5a5a))).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(t) = this.transfer.as_mut() {
                            let k = &mut t.keep[i];
                            if src {
                                k.0 = !k.0;
                            } else {
                                k.1 = !k.1;
                            }
                        }
                        cx.notify();
                    }))
                })
                .child(this.check_box((id, i + 100_000), checked, false))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(div().text_size(px(12.)).line_height(px(16.)).text_color(theme::c(0xa0a0a0)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(caption))
                        .child(div().text_size(px(13.)).line_height(px(18.)).child(format_date(time)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(theme::c(0xcfcfcf))
                                .child(human_size(size))
                                .when(newer, |el| el.child(badge("Newer")))
                                .when(larger, |el| el.child(badge("Larger"))),
                        ),
                )
        };
        let (from, to) = (t.from.clone(), t.to.clone());
        let paths: Vec<String> = t.conflicts.iter().map(|c| c.path.clone()).collect();
        let icons: Vec<_> = paths.iter().map(|p| super::icons::shell_image(cx, p, false, super::icons::Kind::Large)).collect();
        let t = self.transfer.as_ref().expect("transfer");
        let rows: Vec<AnyElement> = t
            .conflicts
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let (ks, kd) = effective[i];
                let locked = skip_same && c.same();
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(10.))
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(theme::c(0x323232))
                    .border_1()
                    .border_color(theme::c(0x3a3a3a))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(match icons.get(i).cloned().flatten() {
                                Some(image) => gpui::img(image).size(px(24.)).flex_none().into_any_element(),
                                None => div().flex_none().size(px(24.)).into_any_element(),
                            })
                            .child(div().flex_1().min_w_0().text_size(px(14.)).line_height(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).overflow_hidden().text_ellipsis().whitespace_nowrap().child(c.name.clone()))
                            .when(locked, |el| el.child(div().flex_none().text_size(px(12.)).text_color(theme::c(0xa0a0a0)).child("Same date and size"))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(side(self, "tr-src", i, ks, c.src_size, c.src_time, c.src_time > c.dst_time + 2000, c.src_size > c.dst_size, locked, true, format!("From {from}"), cx))
                            .child(side(self, "tr-dst", i, kd, c.dst_size, c.dst_time, c.dst_time > c.src_time + 2000, c.dst_size > c.src_size, locked, false, format!("Already in {to}"), cx)),
                    )
                    .into_any_element()
            })
            .collect();
        let header = |this: &Self, id: &'static str, label: String, all: bool, any: bool, src: bool, cx: &mut Context<Self>| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .pl(px(11.))
                .gap(px(10.))
                .items_center()
                .child(this.check_box((id, 0), all, any).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(t) = this.transfer.as_mut() {
                        for k in t.keep.iter_mut() {
                            if src {
                                k.0 = !all;
                            } else {
                                k.1 = !all;
                            }
                        }
                    }
                    cx.notify();
                })))
                .child(div().text_size(px(14.)).line_height(px(20.)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(label))
        };
        let body = div()
            .flex()
            .flex_col()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(16.))
            .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(28.)).child(if n == 1 { "1 File Conflict".to_string() } else { format!("{n} File Conflicts") }))
            .child(div().mt(px(8.)).line_height(px(20.)).child("Which files do you want to keep?"))
            .child(div().mt(px(4.)).text_size(px(12.)).line_height(px(16.)).text_color(theme::c(0xa0a0a0)).child("If you select both versions, the copied file will have a number added to its name."))
            .child(
                div()
                    .mt(px(16.))
                    .pb(px(10.))
                    .px(px(13.))
                    .flex()
                    .gap(px(8.))
                    .child(header(self, "tr-all-src", format!("Files from {}", t.from), all_src, any_src && !all_src, true, cx))
                    .child(header(self, "tr-all-dst", format!("Files already in {}", t.to), all_dst, any_dst && !all_dst, false, cx)),
            )
            .child(div().id("tr-list").flex().flex_col().gap(px(8.)).max_h(px(340.)).overflow_y_scroll().children(rows))
            .when(same > 0, |el| {
                el.child(
                    div()
                        .mt(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(self.check_box(("tr-same", 0), skip_same, false).on_click(cx.listener(|this, _, _, cx| {
                            if let Some(t) = this.transfer.as_mut() {
                                t.skip_same = !t.skip_same;
                            }
                            cx.notify();
                        })))
                        .child(div().line_height(px(20.)).child(if same == 1 { "Skip 1 file with the same date and size".to_string() } else { format!("Skip {same} files with the same date and size") })),
                )
            });
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .p(px(24.))
            .bg(theme::c(0x202020))
            .border_t_1()
            .border_color(theme::c(0x1c1c1c))
            .child(dialog_button("tr-continue", "Continue", Some(accent), ready).when(ready, |el| el.on_click(cx.listener(|this, _, _, cx| this.transfer_continue(cx)))).when(!ready, |el| el.opacity(0.6)))
            .child(dialog_button("tr-cancel", "Cancel", None, true).on_click(cx.listener(|this, _, _, cx| this.transfer_answer(Choice::Cancel, cx))));
        Self::dialog_panel("transfer-each", 600.).child(body).child(footer).into_any_element()
    }

    /// Progress panel (bottom right, not modal) while a transfer runs.
    pub(super) fn render_transfer_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = self.transfer.as_ref()?;
        if !t.shown || t.ask != Ask::No {
            return None;
        }
        let p = &t.progress;
        let pct = p.pct();
        let paused = t.ctrl.paused.load(Ordering::Relaxed);
        let cancelling = t.ctrl.cancel.load(Ordering::Relaxed);
        let title = if cancelling {
            "Cancelling…".to_string()
        } else if paused {
            format!("Paused — {pct}% complete")
        } else {
            format!("{pct}% complete")
        };
        let active = t.started.elapsed().saturating_sub(t.paused_for + t.paused_at.map(|a| a.elapsed()).unwrap_or_default());
        let left_bytes = p.total_bytes.saturating_sub(p.done_bytes);
        let remaining = if paused {
            "Paused".to_string()
        } else if p.rate > 0. && active.as_secs_f64() >= 1.5 {
            eta(left_bytes as f64 / p.rate)
        } else {
            "Calculating…".to_string()
        };
        let left_items = p.total_items.saturating_sub(p.done_items);
        let row = |label: &'static str, value: String| {
            div()
                .flex()
                .gap(px(8.))
                .line_height(px(20.))
                .child(div().w(px(112.)).flex_none().text_color(theme::c(0xa0a0a0)).child(label))
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(value))
        };
        let details = t.details;
        let deleting = t.deleting;
        let panel = div()
            .id("transfer-panel")
            .absolute()
            .bottom(px(36.))
            .right(px(16.))
            .w(px(400.))
            .flex()
            .flex_col()
            .p(px(16.))
            .gap(px(10.))
            .rounded(px(8.))
            .bg(theme::pick(0x2c2c2c, 0xf9f9f9))
            .border_1()
            .border_color(theme::c(0x454545))
            .shadow_lg()
            .text_size(px(14.))
            .text_color(theme::c(0xffffff))
            .font_family(theme::FONT_WINUI)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(16.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(22.)).child(title))
                    .child(
                        div()
                            .id("tr-details")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(28.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::c(0x3a3a3a)))
                            .child(div().font_family("Segoe Fluent Icons").text_size(px(12.)).child(if details { "\u{E70E}" } else { "\u{E70D}" }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(t) = this.transfer.as_mut() {
                                    t.details = !t.details;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .child(div().text_size(px(12.)).line_height(px(16.)).text_color(theme::c(0xcfcfcf)).overflow_hidden().text_ellipsis().whitespace_nowrap().child(Self::verb_line(t)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_1().child(self.progress_bar(pct, None)))
                    .when(p.rate > 0. && !paused, |el| el.child(div().flex_none().text_size(px(12.)).text_color(theme::c(0xcfcfcf)).child(format!("{}/s", human_size(p.rate as u64))))),
            )
            .when(details, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .text_size(px(12.))
                        .child(row("Name:", p.name.clone()))
                        .when(!deleting, |el| el.child(row("Time remaining:", remaining)))
                        .child(row("Items remaining:", if deleting { left_items.to_string() } else { format!("{left_items} ({})", human_size(left_bytes)) })),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(dialog_button("tr-pause", if paused { "Resume" } else { "Pause" }, None, !cancelling).when(!cancelling, |el| el.on_click(cx.listener(|this, _, _, cx| this.transfer_pause(cx)))))
                    .child(dialog_button("tr-stop", "Cancel", None, !cancelling).when(!cancelling, |el| el.on_click(cx.listener(|this, _, _, cx| this.transfer_cancel(cx))))),
            );
        Some(panel.into_any_element())
    }
}

impl Explorer {
    /// File In Use / File Access Denied (Explorer's wording), WinUI style.
    fn render_in_use(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = self.transfer.as_ref().expect("transfer");
        let Ask::InUse { name, path, app, denied } = &t.ask else { return div().into_any_element() };
        let accent = self.accent_light;
        let (title, text) = if *denied {
            ("File Access Denied", "You need permission to perform this action.".to_string())
        } else {
            (
                "File In Use",
                match app {
                    Some(app) => format!("The action can't be completed because the file is open in {app}."),
                    None => "The action can't be completed because the file is open in another program.".to_string(),
                },
            )
        };
        let hint = if *denied { "Try again, or skip this file." } else { "Close the file and try again." };
        let icon = super::icons::shell_image(cx, path, false, super::icons::Kind::Large);
        let all = t.in_use_all;
        let t = self.transfer.as_ref().expect("transfer");
        let body = div()
            .flex()
            .flex_col()
            .px(px(24.))
            .pt(px(24.))
            .pb(px(20.))
            .child(div().text_size(px(20.)).font_weight(gpui::FontWeight::SEMIBOLD).line_height(px(28.)).child(title))
            .child(div().mt(px(8.)).line_height(px(20.)).text_color(theme::c(0xcfcfcf)).child(Self::verb_line(t)))
            .child(div().mt(px(12.)).line_height(px(20.)).child(text))
            .child(div().mt(px(4.)).line_height(px(20.)).text_color(theme::c(0xcfcfcf)).child(hint))
            .child(
                div()
                    .mt(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .p(px(12.))
                    .rounded(px(8.))
                    .bg(theme::c(0x323232))
                    .border_1()
                    .border_color(theme::c(0x3a3a3a))
                    .child(match icon {
                        Some(image) => gpui::img(image).size(px(32.)).flex_none().into_any_element(),
                        None => div().flex_none().size(px(32.)).into_any_element(),
                    })
                    .child(div().flex_1().min_w_0().font_weight(gpui::FontWeight::SEMIBOLD).overflow_hidden().text_ellipsis().whitespace_nowrap().child(name.clone())),
            )
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(self.check_box(("tr-inuse-all", 0), all, false).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(t) = this.transfer.as_mut() {
                            t.in_use_all = !t.in_use_all;
                        }
                        cx.notify();
                    })))
                    .child(div().line_height(px(20.)).child("Do this for all current items")),
            );
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.))
            .p(px(24.))
            .bg(theme::c(0x202020))
            .border_t_1()
            .border_color(theme::c(0x1c1c1c))
            .child(dialog_button("tr-retry", "Try Again", Some(accent), true).on_click(cx.listener(|this, _, _, cx| this.transfer_answer(Choice::Retry, cx))))
            .child(dialog_button("tr-skipfile", "Skip", None, true).on_click(cx.listener(|this, _, _, cx| {
                let all = this.transfer.as_ref().is_some_and(|t| t.in_use_all);
                this.transfer_answer(Choice::SkipFile { all }, cx)
            })))
            .child(dialog_button("tr-cancel", "Cancel", None, true).on_click(cx.listener(|this, _, _, cx| this.transfer_answer(Choice::Cancel, cx))));
        Self::dialog_panel("transfer-in-use", 480.).child(body).child(footer).into_any_element()
    }
}

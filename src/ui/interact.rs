use std::time::{Duration, Instant};

use gpui::{
    div, point, prelude::*, px, Animation, AnimationExt, AnyElement, Bounds, Context, Entity, ExternalPaths, Focusable, Hsla,
    KeyDownEvent, MouseMoveEvent, Pixels, Point, SharedString, TextRun, Window,
};

use super::theme;
use super::anim;
use super::explorer::Explorer;
use super::model::{ColId, VItem, ViewMode};
use super::places::{Places, RECYCLE_BIN, THIS_PC};
use super::text_input::{InputEvent, TextInput};

pub struct Rename {
    pub path: String,
    pub input: Entity<TextInput>,
    pub width: f32,
}

/// What Ctrl+Z reverses (like Explorer: renames, copies, moves, deletes and new items).
pub enum Undo {
    Rename { old_path: String, new_path: String, old_name: String },
    /// Files / folders a copy created: moved to the Recycle Bin on undo.
    Copy { files: Vec<String>, dirs: Vec<String> },
    /// (from, to) of moved items, and the folders the move created.
    Move { moves: Vec<(String, String)>, dirs: Vec<String> },
    /// Items moved to the Recycle Bin: restored on undo.
    Delete { paths: Vec<String> },
    /// A new folder / file: moved to the Recycle Bin on undo.
    New { path: String },
}

pub enum Redo {
    Rename { old_path: String, new_path: String, new_name: String },
    Move { moves: Vec<(String, String)>, dirs: Vec<String> },
    Delete { paths: Vec<String> },
}

/// Moves `from` -> `to` (any volume), creating the destination folder.
fn move_path(from: &str, to: &str) -> Result<(), String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_COPY_ALLOWED, MOVE_FILE_FLAGS};
    if let Some(parent) = std::path::Path::new(to).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let f = crate::win32::fs::to_wide_null(from);
    let t = crate::win32::fs::to_wide_null(to);
    unsafe { MoveFileExW(PCWSTR(f.as_ptr()), PCWSTR(t.as_ptr()), MOVE_FILE_FLAGS(MOVEFILE_COPY_ALLOWED.0)) }.map_err(|e| format!("{}: {}", file_name(from), e.message()))
}

/// The outermost of `paths` (an item inside another listed folder is dropped).
fn outermost(paths: Vec<String>) -> Vec<String> {
    let lower: Vec<String> = paths.iter().map(|p| p.to_lowercase()).collect();
    paths.iter().enumerate().filter(|(i, _)| !lower.iter().enumerate().any(|(j, q)| j != *i && lower[*i].starts_with(&format!("{q}\\")))).map(|(_, p)| p.clone()).collect()
}

/// Restores items deleted from `paths` (their newest copies in the Recycle Bin).
fn restore_deleted(hwnd: isize, paths: &[String]) -> Result<usize, String> {
    let want: std::collections::HashSet<String> = paths.iter().map(|p| p.to_lowercase()).collect();
    let mut best: std::collections::HashMap<String, (i64, String)> = Default::default();
    for e in crate::win32::recycle_bin::list_items() {
        let original = std::path::Path::new(&e.original_location).join(&e.name).to_string_lossy().to_lowercase();
        if want.contains(&original) && best.get(&original).is_none_or(|b| e.deleted > b.0) {
            best.insert(original, (e.deleted, e.path.clone()));
        }
    }
    let items: Vec<String> = best.into_values().map(|(_, p)| p).collect();
    if items.is_empty() {
        return Err("The deleted items are no longer in the Recycle Bin".into());
    }
    crate::win32::recycle_bin::invoke_verb(hwnd, &items, "undelete")?;
    Ok(items.len())
}

pub struct Marquee {
    pub start: Point<Pixels>,
    pub current: Point<Pixels>,
    pub active: bool,
    pub base: std::collections::HashSet<String>,
}

pub struct ColMove {
    pub col: ColId,
    pub start_x: f32,
    pub active: bool,
    pub target: usize,
    /// Live reorder preview: each column's horizontal offset (animated from, to) and the
    /// generation of the current slide animation.
    pub shifts: std::collections::HashMap<ColId, (f32, f32)>,
    pub gen: u64,
    /// Header bounds (left, width) taken when the drag starts, before any column slides.
    pub snap: Vec<(f32, f32)>,
}

pub struct Tip {
    pub text: SharedString,
    pub position: Point<Pixels>,
    pub generation: usize,
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

fn same_drive(a: &str, b: &str) -> bool {
    let root = |p: &str| p.chars().take(2).collect::<String>().to_lowercase();
    root(a) == root(b)
}

impl Explorer {
    pub(super) fn measure_text(&self, window: &mut Window, text: &str, size: f32) -> f32 {
        let style = window.text_style();
        let run = TextRun { len: text.len(), font: style.font(), color: style.color, background_color: None, underline: None, strikethrough: None };
        f32::from(window.text_system().shape_line(SharedString::from(text.to_string()), px(size), &[run], None).width)
    }

    pub(super) fn start_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.tab();
        if tab.selected.len() != 1 || tab.path == RECYCLE_BIN || tab.path == THIS_PC || Places::is_virtual(&tab.path) {
            return;
        }
        let Some(path) = tab.selected.iter().next().cloned() else { return };
        let Some(ix) = tab.entries.iter().position(|e| e.path == path) else { return };
        let entry = tab.entries[ix].clone();
        let wrap = matches!(tab.eff_view(), ViewMode::XLarge | ViewMode::Large | ViewMode::Medium);
        self.close_menu(cx);
        let accent = Hsla::from(theme::c(0x0078d7));
        let input = cx.new(|cx| TextInput::new("", theme::c(0x9a9a9a).into(), accent, cx));
        let name = entry.name.clone();
        let dot = if entry.is_dir { None } else { name.rfind('.').filter(|d| *d > 0) };
        input.update(cx, |t, cx| {
            t.wrap = wrap;
            t.set_text(name.clone(), false, cx);
            t.select_range(0..dot.unwrap_or(name.len()), cx);
        });
        cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Submit => this.commit_rename(true, window, cx),
            InputEvent::Cancel => this.cancel_rename(window, cx),
            InputEvent::Changed => {
                let text = this.rename.as_ref().map(|r| r.input.read(cx).text().to_string()).unwrap_or_default();
                let needed = this.measure_text(window, &text, 12.) + 30.;
                if let Some(r) = this.rename.as_mut() {
                    if needed > r.width {
                        r.width = needed;
                    }
                }
                cx.notify();
            }
        })
        .detach();
        let focus = input.read(cx).focus_handle(cx);
        cx.on_blur(&focus, window, |this, window, cx| this.commit_rename(false, window, cx)).detach();
        let width = (self.measure_text(window, &name, 12.) + 30.).max(64.);
        self.rename = Some(Rename { path, input, width });
        window.focus(&focus, cx);
        self.reveal(ix);
        cx.notify();
    }

    fn cancel_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rename.take().is_some() {
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    fn commit_rename(&mut self, from_enter: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else { return };
        let next = rename.input.read(cx).text().trim().to_string();
        let old_name = file_name(&rename.path);
        if from_enter {
            window.focus(&self.focus, cx);
        }
        cx.notify();
        if next.is_empty() || next == old_name {
            return;
        }
        match crate::win32::shell::rename_path(&rename.path, &next) {
            Ok(new_path) => {
                self.push_undo(Undo::Rename { old_path: rename.path.clone(), new_path: new_path.clone(), old_name });
                let tab = self.tab_mut();
                let clicked_other = !from_enter && !tab.selected.is_empty() && !tab.selected.contains(&rename.path);
                let clicked_bg = !from_enter && tab.selected.is_empty();
                if !clicked_other && !clicked_bg {
                    tab.selected.clear();
                    tab.selected.insert(new_path);
                }
                self.refresh(cx);
            }
            Err(e) => self.show_toast(e, cx),
        }
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// A new undoable action (clears Redo, like Explorer). Keeps the last 50.
    pub(super) fn push_undo(&mut self, undo: Undo) {
        self.undo_stack.push(undo);
        if self.undo_stack.len() > 50 {
            self.undo_stack.remove(0);
        }
        self.redo_stack = None;
    }

    /// "Undo Rename", "Undo Copy"… for menus.
    pub(super) fn undo_label(&self) -> &'static str {
        match self.undo_stack.last() {
            Some(Undo::Rename { .. }) => "Undo Rename",
            Some(Undo::Copy { .. }) => "Undo Copy",
            Some(Undo::Move { .. }) => "Undo Move",
            Some(Undo::Delete { .. }) => "Undo Delete",
            Some(Undo::New { .. }) => "Undo New",
            None => "Undo",
        }
    }

    /// Runs `f` off the UI thread, then shows its message (or error) and refreshes.
    fn run_undo(&mut self, redo: Option<Redo>, f: impl FnOnce() -> Result<String, String> + Send + 'static, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move { f() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(msg) => {
                        this.redo_stack = redo;
                        this.show_toast(msg, cx);
                    }
                    Err(e) => this.show_toast(e, cx),
                }
                this.tab_mut().selected.clear();
                this.refresh(cx);
            });
        })
        .detach();
    }

    pub(super) fn undo(&mut self, cx: &mut Context<Self>) {
        let Some(undo) = self.undo_stack.pop() else { return };
        let hwnd = self.hwnd;
        match undo {
            Undo::Rename { old_path, new_path, old_name } => match crate::win32::shell::rename_path(&new_path, &old_name) {
                Ok(_) => {
                    self.redo_stack = Some(Redo::Rename { old_path, new_path: new_path.clone(), new_name: file_name(&new_path) });
                    self.refresh(cx);
                    self.show_toast("Undid rename", cx);
                }
                Err(e) => self.show_toast(e, cx),
            },
            Undo::Copy { files, dirs } => {
                let mut all = dirs;
                all.extend(files);
                let items: Vec<String> = outermost(all).into_iter().filter(|p| std::path::Path::new(p).exists()).collect();
                self.run_undo(None, move || {
                    crate::win32::shell::delete_paths(&items, false)?;
                    Ok(format!("Undid copy ({} {} moved to Recycle Bin)", items.len(), if items.len() == 1 { "item" } else { "items" }))
                }, cx);
            }
            Undo::Move { moves, dirs } => {
                let redo = Redo::Move { moves: moves.clone(), dirs: dirs.clone() };
                self.run_undo(Some(redo), move || {
                    let mut failed = None;
                    for (from, to) in moves.iter().rev() {
                        if let Err(e) = move_path(to, from) {
                            failed.get_or_insert(e);
                        }
                    }
                    for d in dirs.iter().rev() {
                        let _ = std::fs::remove_dir(d);
                    }
                    match failed {
                        Some(e) => Err(format!("Couldn't undo the whole move. {e}")),
                        None => Ok("Undid move".to_string()),
                    }
                }, cx);
            }
            Undo::Delete { paths } => {
                let redo = Redo::Delete { paths: paths.clone() };
                self.run_undo(Some(redo), move || {
                    let n = restore_deleted(hwnd, &paths)?;
                    Ok(format!("Restored {n} {}", if n == 1 { "item" } else { "items" }))
                }, cx);
            }
            Undo::New { path } => {
                self.run_undo(None, move || {
                    crate::win32::shell::delete_paths(&[path], false)?;
                    Ok("Undid new item".to_string())
                }, cx);
            }
        }
    }

    pub(super) fn redo(&mut self, cx: &mut Context<Self>) {
        let Some(redo) = self.redo_stack.take() else { return };
        match redo {
            Redo::Rename { old_path, new_path, new_name } => match crate::win32::shell::rename_path(&old_path, &new_name) {
                Ok(_) => {
                    self.undo_stack.push(Undo::Rename { old_name: file_name(&old_path), old_path, new_path });
                    self.refresh(cx);
                    self.show_toast("Redid rename", cx);
                }
                Err(e) => self.show_toast(e, cx),
            },
            Redo::Move { moves, dirs } => {
                self.undo_stack.push(Undo::Move { moves: moves.clone(), dirs: dirs.clone() });
                self.run_undo(None, move || {
                    for (from, to) in &moves {
                        move_path(from, to)?;
                    }
                    Ok("Redid move".to_string())
                }, cx);
            }
            Redo::Delete { paths } => self.start_delete(paths, cx),
        }
    }

    pub(super) fn render_rename_box(&self, centered: bool) -> Option<AnyElement> {
        let rename = self.rename.as_ref()?;
        if centered {
            // Icon views: File Explorer's multi-line box, the name wrapped and centered under the icon.
            return Some(
                div()
                    .relative()
                    .w_full()
                    .px(px(4.))
                    .py(px(1.))
                    .bg(theme::pick(0x212121, 0xffffff))
                    .border_1()
                    .border_color(theme::c(0xffffff))
                    .text_size(px(12.))
                    .line_height(px(15.))
                    .text_color(theme::c(0xffffff))
                    .child(rename.input.clone())
                    .into_any_element(),
            );
        }
        let el = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(20.))
            .px(px(3.))
            .bg(theme::c(0x191919))
            .border_1()
            .border_color(theme::c(0xffffff))
            .text_size(px(12.))
            .text_color(theme::c(0xffffff))
            .overflow_hidden()
            .child(div().absolute().inset_0().border_1().border_color(theme::c(0x000000)))
            .child(rename.input.clone());
        Some(if centered { el.relative().w_full().into_any_element() } else { el.relative().ml(px(-4.)).w(px(rename.width)).max_w_full().into_any_element() })
    }

    pub(super) fn is_renaming(&self, path: &str) -> bool {
        self.rename.as_ref().is_some_and(|r| r.path == path)
    }

    pub(super) fn begin_drag_pending(&mut self, ix: usize, position: Point<Pixels>) {
        let tab = self.tab();
        let Some(path) = tab.entries.get(ix).map(|e| e.path.clone()) else { return };
        let paths = if tab.selected.contains(&path) { self.selected_paths() } else { vec![path] };
        self.drag_pending = Some((position, paths));
    }

    pub(super) fn drag_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((start, _)) = &self.drag_pending else { return };
        if !e.dragging() {
            self.drag_pending = None;
            return;
        }
        let d = e.position - *start;
        if (f32::from(d.x).powi(2) + f32::from(d.y).powi(2)).sqrt() < 6. {
            return;
        }
        let Some((_, paths)) = self.drag_pending.take() else { return };
        if self.tab().path == RECYCLE_BIN || paths.is_empty() {
            return;
        }
        let hwnd = self.hwnd;
        self.hide_tip(cx);
        cx.spawn(async move |this, cx| {
            let outcome = crate::win32::context_menu::start_native_ole_drag(hwnd, &paths);
            let _ = this.update(cx, |this, cx| match outcome.as_deref() {
                Ok("moved") | Ok("copied") | Ok("linked") => {
                    this.tab_mut().selected.clear();
                    this.refresh(cx);
                }
                Err(e) => this.show_toast(e.to_string(), cx),
                _ => {}
            });
        })
        .detach();
    }

    pub(super) fn can_drop_into(paths: &[String], dest: &str) -> bool {
        if dest.is_empty() || (Places::is_virtual(dest) && dest != RECYCLE_BIN) {
            return false;
        }
        let d = dest.trim_end_matches('\\').to_lowercase();
        let is_move = paths.first().is_some_and(|p| same_drive(p, dest));
        paths.iter().all(|p| {
            let p = p.trim_end_matches('\\').to_lowercase();
            let parent = std::path::Path::new(&p).parent().map(|x| x.to_string_lossy().trim_end_matches('\\').to_string()).unwrap_or_default();
            p != d && !d.starts_with(&format!("{p}\\")) && !(is_move && parent == d)
        })
    }

    pub(super) fn drop_paths(&mut self, paths: &ExternalPaths, dest: String, cx: &mut Context<Self>) {
        let paths: Vec<String> = paths.paths().iter().map(|p| p.to_string_lossy().to_string()).collect();
        if paths.is_empty() || !Self::can_drop_into(&paths, &dest) {
            return;
        }
        if dest != RECYCLE_BIN {
            // Like Explorer: same drive = move, other drive = copy. Files an archiver (WinRAR,
            // 7-Zip…) extracted to its temp folder for the drag are copied.
            let temp = std::env::temp_dir().to_string_lossy().trim_end_matches('\\').to_lowercase();
            let from_temp = paths[0].to_lowercase().starts_with(&format!("{temp}\\"));
            let is_move = same_drive(&paths[0], &dest) && !from_temp;
            self.start_transfer(paths, dest, is_move, cx);
            return;
        }
        self.start_delete(paths, cx);
    }

    pub(super) fn drop_target_style(&self) -> (Hsla, Hsla) {
        let mut bg: Hsla = self.accent.into();
        bg.a = 0.22;
        let mut border: Hsla = self.accent.into();
        border.a = 0.85;
        (bg, border)
    }

    pub(super) fn start_marquee(&mut self, position: Point<Pixels>, additive: bool) {
        let base = if additive { self.tab().selected.clone() } else { Default::default() };
        self.marquee = Some(Marquee { start: position, current: position, active: false, base });
    }

    pub(super) fn marquee_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(m) = self.marquee.as_mut() else { return };
        if !e.dragging() {
            self.marquee = None;
            cx.notify();
            return;
        }
        m.current = e.position;
        let d = m.current - m.start;
        if !m.active && f32::from(d.x).abs() < 4. && f32::from(d.y).abs() < 4. {
            return;
        }
        m.active = true;
        self.tip = None;
        let Some(rect) = self.marquee_rect() else { return };
        let mut hits = self.marquee.as_ref().map(|m| m.base.clone()).unwrap_or_default();
        let cols_total = self.cols_total();
        let tab = self.tab();
        let width = self.viewport_width();
        for (li, item) in tab.layout.iter().enumerate() {
            let Some(b) = tab.list.bounds_for_item(li) else { continue };
            let overlaps = |r: Bounds<Pixels>| !(r.right() < rect.left() || r.left() > rect.right() || r.bottom() < rect.top() || r.top() > rect.bottom());
            match item {
                VItem::Row(i) => {
                    // Only the row's visible content (the columns) counts, not the empty space to its right.
                    let r = Bounds::new(b.origin, gpui::size(px(cols_total.min(f32::from(b.size.width))), b.size.height));
                    if overlaps(r) {
                        hits.insert(tab.entries[*i].path.clone());
                    }
                }
                VItem::Cards(a, z) => {
                    let (min, gap) = tab.eff_view().grid_min();
                    let cols = if tab.eff_view() == ViewMode::Content { 1 } else { (((width + gap) / (min + gap)).floor() as usize).max(1) };
                    let card_w = if tab.eff_view() == ViewMode::Content { f32::from(b.size.width) } else { (width - gap * (cols as f32 - 1.)) / cols as f32 };
                    for (k, i) in (*a..*z).enumerate() {
                        let x = b.left() + px(k as f32 * (card_w + gap));
                        let r = Bounds::new(point(x, b.top()), gpui::size(px(card_w), b.size.height));
                        if overlaps(r) {
                            hits.insert(tab.entries[i].path.clone());
                        }
                    }
                }
                VItem::Group(_) => {}
            }
        }
        self.tab_mut().selected = hits;
        cx.notify();
    }

    pub(super) fn marquee_rect(&self) -> Option<Bounds<Pixels>> {
        let m = self.marquee.as_ref().filter(|m| m.active)?;
        let vp = self.bounds.borrow().get("viewport").copied()?;
        let clamp = |p: Point<Pixels>| point(p.x.clamp(vp.left(), vp.right()), p.y.clamp(vp.top(), vp.bottom()));
        let (a, b) = (clamp(m.start), clamp(m.current));
        Some(Bounds::from_corners(point(a.x.min(b.x), a.y.min(b.y)), point(a.x.max(b.x), a.y.max(b.y))))
    }

    pub(super) fn render_marquee(&self) -> Option<AnyElement> {
        let r = self.marquee_rect()?;
        let mut border: Hsla = self.accent.into();
        border.a = 0.92;
        let mut bg: Hsla = self.accent.into();
        bg.a = 0.22;
        Some(div().absolute().left(r.left()).top(r.top()).w(r.size.width).h(r.size.height).border_1().border_color(border).bg(bg).into_any_element())
    }

    pub(super) fn schedule_tip(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.tip = None;
        self.tip_generation += 1;
        if self.marquee.as_ref().is_some_and(|m| m.active) || self.rename.is_some() {
            return;
        }
        let Some(entry) = self.tab().entries.get(ix).cloned() else { return };
        let generation = self.tip_generation;
        let position = window.mouse_position();
        let scheduled = Instant::now();
        let cached = self.tip_cache.get(&entry.path).cloned();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(180)).await;
            let still = this.update(cx, |this, _| this.tip_generation == generation).unwrap_or(false);
            if !still {
                return;
            }
            let path = entry.path.clone();
            let text = match cached {
                Some(t) => Some(t),
                None => cx.background_executor().spawn(async move { crate::win32::shell::get_shell_info_tip(&path) }).await,
            };
            let text = text.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| {
                let mut lines = Vec::new();
                if !entry.file_type.is_empty() {
                    lines.push(format!("Type: {}", entry.file_type));
                }
                if !entry.is_dir {
                    lines.push(format!("Size: {}", super::model::format_bytes(entry.size)));
                }
                if entry.modified > 0 {
                    lines.push(format!("Date modified: {}", super::model::format_date(entry.modified)));
                }
                lines.join("\n")
            });
            let elapsed = scheduled.elapsed();
            let target = Duration::from_millis(440);
            if elapsed < target {
                cx.background_executor().timer(target - elapsed).await;
            }
            let _ = this.update(cx, |this, cx| {
                if this.tip_generation != generation || text.is_empty() {
                    return;
                }
                this.tip_cache.insert(entry.path.clone(), text.clone());
                if this.tip_cache.len() > 64 {
                    this.tip_cache.clear();
                }
                this.tip = Some(Tip { text: text.replace("\r\n", "\n").into(), position, generation });
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn hide_tip(&mut self, cx: &mut Context<Self>) {
        self.tip_generation += 1;
        if self.tip.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn render_tip(&self, window: &Window) -> Option<AnyElement> {
        let tip = self.tip.as_ref()?;
        let size = window.viewport_size();
        let lines: Vec<String> = tip.text.lines().map(str::to_string).collect();
        let est_w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * 6.4 + 14.;
        let est_h = lines.len() as f32 * 15. + 10.;
        let left = (f32::from(tip.position.x) + 12.).min(f32::from(size.width) - est_w.min(440.) - 8.).max(6.);
        let top = (f32::from(tip.position.y) + 20.).min(f32::from(size.height) - est_h - 8.).max(6.);
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .max_w(px(440.))
                .px(px(6.))
                .py(px(4.))
                .bg(theme::pick(0x2b2b2b, 0xf9f9f9))
                .border_1()
                .border_color(theme::c(0x767676))
                .text_size(px(12.))
                .line_height(px(15.))
                .text_color(theme::c(0xffffff))
                .children(lines.into_iter().map(|l| div().child(l)))
                .with_animation(("infotip", tip.generation), Animation::new(Duration::from_millis(180)).with_easing(anim::fluent_out()), |el, t| el.opacity(t))
                .into_any_element(),
        )
    }

    pub(super) fn col_move_update(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some(mv) = self.col_move.as_mut() else { return };
        if !mv.active && (x - mv.start_x).abs() < 5. {
            return;
        }
        mv.active = true;
        if mv.snap.is_empty() {
            let map = self.bounds.borrow();
            let snap: Vec<(f32, f32)> = self
                .columns
                .iter()
                .map(|c| map.get(&format!("hdr-{}", c.id())).map(|b| (f32::from(b.left()), f32::from(b.size.width))).unwrap_or((0., 0.)))
                .collect();
            drop(map);
            if let Some(mv) = self.col_move.as_mut() {
                mv.snap = snap;
            }
        }
        let snap = self.col_move.as_ref().map(|m| m.snap.clone()).unwrap_or_default();
        let mut target = self.columns.len();
        for (i, (left, w)) in snap.iter().enumerate() {
            if x < left + w / 2. {
                target = i;
                break;
            }
        }
        let first = !self.col_move.as_ref().is_some_and(|m| !m.shifts.is_empty());
        let changed = first || self.col_move.as_ref().is_some_and(|m| m.target != target);
        if changed {
            let from = self.col_move.as_ref().and_then(|m| self.columns.iter().position(|c| *c == m.col));
            let new = from.map(|f| self.col_shifts(f, target)).unwrap_or_default();
            if let Some(mv) = self.col_move.as_mut() {
                mv.target = target;
                mv.gen += 1;
                mv.shifts = new.into_iter().map(|(c, to)| {
                    let prev = mv.shifts.get(&c).map(|s| s.1).unwrap_or(0.);
                    (c, (prev, to))
                }).collect();
            }
        }
        cx.notify();
    }

    /// Offsets that show the columns in their dropped order while the header is dragged: the
    /// columns between the old and new place slide over by the dragged column's width.
    fn col_shifts(&self, from: usize, target: usize) -> std::collections::HashMap<ColId, f32> {
        let to = if target > from { target - 1 } else { target }.min(self.columns.len() - 1);
        let wd = self.col_width(&self.columns[from]);
        self.columns
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let s = if i == from {
                    if to > from {
                        (from + 1..=to).map(|j| self.col_width(&self.columns[j])).sum()
                    } else {
                        -(to..from).map(|j| self.col_width(&self.columns[j])).sum::<f32>()
                    }
                } else if to > from && i > from && i <= to {
                    -wd
                } else if to < from && i >= to && i < from {
                    wd
                } else {
                    0.
                };
                (c.clone(), s)
            })
            .collect()
    }

    /// Wraps a header or row cell so it slides to its preview place during a column drag.
    pub(super) fn col_shifted(&self, el: AnyElement, col: &ColId, key: &str, full_h: bool) -> AnyElement {
        let Some(mv) = self.col_move.as_ref().filter(|m| m.active && !m.shifts.is_empty()) else { return el };
        let (from, to) = mv.shifts.get(col).copied().unwrap_or((0., 0.));
        let w = div().relative().flex_none().when(full_h, |d| d.h_full()).child(el);
        if from == to {
            return w.left(px(to)).into_any_element();
        }
        let ease = anim::fluent_out();
        w.with_animation(SharedString::from(format!("cs-{key}-{}", mv.gen)), Animation::new(Duration::from_millis(180)), move |el, t| {
            el.left(px(from + (to - from) * ease(t)))
        })
        .into_any_element()
    }

    pub(super) fn col_move_finish(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mv) = self.col_move.take() else { return false };
        if !mv.active {
            return mv.active;
        }
        if let Some(from) = self.columns.iter().position(|c| *c == mv.col) {
            let col = self.columns.remove(from);
            let to = if mv.target > from { mv.target - 1 } else { mv.target };
            self.columns.insert(to.min(self.columns.len()), col);
        }
        self.relayout();
        cx.notify();
        true
    }

    /// File Explorer's header drag image: the dragged header as a solid gray block that keeps the
    /// grab offset and slides horizontally over the other headers (no insertion marker).
    pub(super) fn render_col_move(&self, window: &Window) -> Option<AnyElement> {
        let mv = self.col_move.as_ref().filter(|m| m.active)?;
        let hdr = self.bounds.borrow().get(&format!("hdr-{}", mv.col.id())).copied()?;
        // Original place of the dragged header (its tracked bounds slide with the preview).
        let i = self.columns.iter().position(|c| *c == mv.col)?;
        let (left, _) = mv.snap.get(i).copied()?;
        let hdr = Bounds::new(point(px(left), hdr.top()), hdr.size);
        let dx = window.mouse_position().x - px(mv.start_x);
        let title = self.column_title(&mv.col);
        Some(
            div()
                .absolute()
                .left(hdr.left() + dx)
                .top(hdr.top())
                .w(hdr.size.width)
                .h(hdr.size.height)
                .flex()
                .items_center()
                .pl(px(7.))
                .bg(theme::pick(0x838383, 0xb9b9b9))
                .text_size(px(12.))
                .text_color(theme::pick(0xffffff, 0x000000))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(title)
                .into_any_element(),
        )
    }

    pub(super) fn handle_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.address_editing && self.address_suggest_key(e.keystroke.key.as_str(), cx) {
            cx.stop_propagation();
            return;
        }
        if self.input_focused(window, cx) || self.dialog.is_some() || self.rename.is_some() {
            return;
        }
        let ks = &e.keystroke;
        let m = ks.modifiers;
        let key = ks.key.as_str();
        if m.alt {
            return;
        }
        let tab = self.tab();
        let n = tab.entries.len();
        let nav = matches!(key, "up" | "down" | "left" | "right" | "home" | "end" | "pageup" | "pagedown");
        if nav && !m.control || nav && m.control && !matches!(key, "pageup" | "pagedown") {
            if n == 0 {
                return;
            }
            let cur = tab.cursor.or_else(|| tab.entries.iter().position(|x| tab.selected.contains(&x.path)));
            let width = self.viewport_width();
            let cols = match tab.eff_view() {
                ViewMode::Details | ViewMode::Content => 1,
                v => {
                    let (min, gap) = v.grid_min();
                    (((width + gap) / (min + gap)).floor() as usize).max(1)
                }
            };
            let view_h = f32::from(tab.list.viewport_bounds().size.height).max(400.);
            let page = ((view_h / self.row_height()).floor() as usize).saturating_sub(1).max(1) * cols;
            let next: isize = match (key, cur) {
                ("home", _) => 0,
                ("end", _) => n as isize - 1,
                ("down", None) | ("right", None) | ("left", None) | ("pagedown", None) | ("pageup", None) => 0,
                ("up", None) => n as isize - 1,
                ("down", Some(c)) => (c + cols) as isize,
                ("up", Some(c)) => c as isize - cols as isize,
                ("right", Some(c)) => c as isize + if cols > 1 { 1 } else { 0 },
                ("left", Some(c)) => c as isize - if cols > 1 { 1 } else { 0 },
                ("pagedown", Some(c)) => (c + page) as isize,
                ("pageup", Some(c)) => c as isize - page as isize,
                _ => return,
            };
            if cols == 1 && matches!(key, "left" | "right") {
                return;
            }
            self.move_keyboard_cursor(next.clamp(0, n as isize - 1) as usize, m.shift, m.control, cx);
            cx.stop_propagation();
            return;
        }
        if key == "space" && !m.alt {
            if n == 0 {
                return;
            }
            let tab = self.tab_mut();
            let idx = tab.cursor.filter(|c| *c < n).unwrap_or(0);
            let p = tab.entries[idx].path.clone();
            if m.control {
                if !tab.selected.remove(&p) {
                    tab.selected.insert(p);
                }
            } else {
                tab.selected.insert(p);
            }
            tab.cursor = Some(idx);
            tab.anchor = Some(idx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if m.control || m.platform {
            return;
        }
        let ch = ks.key_char.clone().filter(|c| c.chars().count() == 1).or_else(|| Some(ks.key.clone()).filter(|k| k.chars().count() == 1));
        let Some(ch) = ch.filter(|c| c != " ") else { return };
        let latin = Some(ks.key.clone()).filter(|k| k.chars().count() == 1 && k.is_ascii()).unwrap_or_else(|| ch.clone());
        if n == 0 {
            return;
        }
        let ch = ch.to_lowercase();
        let latin = latin.to_lowercase();
        let expired = self.type_jump.1.elapsed() >= Duration::from_millis(850);
        if expired {
            self.type_jump.0.clear();
            self.type_jump_latin.clear();
        }
        let repeat = !expired && self.type_jump.0.chars().count() == 1 && self.type_jump.0 == ch;
        if repeat {
            self.type_jump.0 = ch;
            self.type_jump_latin = latin;
        } else {
            self.type_jump.0.push_str(&ch);
            self.type_jump_latin.push_str(&latin);
        }
        self.type_jump.1 = Instant::now();
        let tab = self.tab();
        let start = if repeat { tab.cursor.map(|c| c + 1).unwrap_or(0) } else { 0 };
        let find = |buf: &str| (0..n).map(|o| (start + o) % n).find(|i| tab.entries[*i].name.to_lowercase().starts_with(buf));
        let found = find(&self.type_jump.0).or_else(|| find(&self.type_jump_latin));
        if let Some(i) = found {
            self.move_keyboard_cursor(i, false, false, cx);
        }
        cx.stop_propagation();
    }

    pub(super) fn move_keyboard_cursor(&mut self, index: usize, shift: bool, ctrl: bool, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        if tab.entries.is_empty() {
            return;
        }
        let i = index.min(tab.entries.len() - 1);
        tab.cursor = Some(i);
        if shift {
            let anchor = tab.anchor.filter(|a| *a < tab.entries.len()).unwrap_or(i);
            tab.anchor = Some(anchor);
            let (lo, hi) = if anchor <= i { (anchor, i) } else { (i, anchor) };
            if !ctrl {
                tab.selected.clear();
            }
            for e in &tab.entries[lo..=hi] {
                tab.selected.insert(e.path.clone());
            }
        } else if !ctrl {
            tab.selected.clear();
            tab.selected.insert(tab.entries[i].path.clone());
            tab.anchor = Some(i);
        }
        self.reveal(i);
        cx.notify();
    }

    pub(super) fn ctrl_wheel(&mut self, up: bool, cx: &mut Context<Self>) {
        const ORDER: [ViewMode; 8] = [ViewMode::XLarge, ViewMode::Large, ViewMode::Medium, ViewMode::Small, ViewMode::List, ViewMode::Details, ViewMode::Tiles, ViewMode::Content];
        if self.last_ctrl_wheel.elapsed() < Duration::from_millis(110) {
            return;
        }
        self.last_ctrl_wheel = Instant::now();
        let path = self.tab().path.clone();
        if path == THIS_PC || path == super::places::HOME {
            return;
        }
        let cur = ORDER.iter().position(|v| *v == self.tab().view).unwrap_or(5);
        let next = if up { cur.saturating_sub(1) } else { (cur + 1).min(ORDER.len() - 1) };
        if next != cur {
            self.set_view(ORDER[next], cx);
        }
    }
}

//! Copy / move engine with the same logic as Windows Explorer: folders with the same name merge,
//! files with the same name are conflicts the user resolves (replace, skip, or decide for each
//! file: keep the copied one, the existing one or both — "name (2)"), a copy into the source
//! folder itself becomes "name - Copy". Files go through `CopyFileExW` / `MoveFileWithProgressW`
//! with a progress routine, so the operation can report bytes, pause and cancel. Runs on its own
//! thread; the UI gets `Event`s and answers a conflict question with a `Choice`.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{CopyFileExW, MoveFileWithProgressW, SetFileAttributesW, FILE_ATTRIBUTE_NORMAL, LPPROGRESS_ROUTINE_CALLBACK_REASON, MOVEFILE_COPY_ALLOWED, MOVEFILE_REPLACE_EXISTING, MOVE_FILE_FLAGS};

use super::fs::to_wide_null;

const PROGRESS_CONTINUE: u32 = 0;
const PROGRESS_CANCEL: u32 = 1;

/// A file that already exists in the destination.
#[derive(Clone)]
pub struct Conflict {
    pub name: String,
    /// The file already in the destination (for its shell icon).
    pub path: String,
    pub src_size: u64,
    pub dst_size: u64,
    /// Last write times, ms since the Unix epoch (0 = unknown).
    pub src_time: i64,
    pub dst_time: i64,
}

impl Conflict {
    pub fn same(&self) -> bool {
        self.src_size == self.dst_size && (self.src_time - self.dst_time).abs() < 2000
    }
}

pub enum Choice {
    Replace,
    Skip,
    /// Per conflict (in `Event::Conflicts` order): keep the copied file, keep the existing one.
    Each(Vec<(bool, bool)>),
    Cancel,
    /// File In Use: try the file again.
    Retry,
    /// File In Use: skip this file (`all`: and every other file in use, without asking).
    SkipFile { all: bool },
}

#[derive(Clone, Default)]
pub struct Progress {
    pub name: String,
    pub done_bytes: u64,
    pub total_bytes: u64,
    pub done_items: usize,
    pub total_items: usize,
    /// Bytes per second (smoothed), 0 until known.
    pub rate: f64,
}

impl Progress {
    pub fn pct(&self) -> u32 {
        let k = if self.total_bytes >= 64 * 1024 {
            self.done_bytes as f64 / self.total_bytes as f64
        } else if self.total_items > 0 {
            self.done_items as f64 / self.total_items as f64
        } else {
            0.
        };
        (k * 100.).floor().clamp(0., 100.) as u32
    }
}

#[derive(Default)]
pub struct Summary {
    pub done: usize,
    pub skipped: usize,
    pub failed: usize,
    pub first_error: Option<String>,
    pub cancelled: bool,
    /// The top-level items now in the destination (selected there afterwards, like Explorer).
    pub placed: Vec<String>,
    /// What Undo (Ctrl+Z) reverses.
    pub undo: UndoRecord,
}

/// What an operation changed, so Undo can reverse it.
#[derive(Default, Clone)]
pub struct UndoRecord {
    /// Files a copy created (not the ones it replaced).
    pub files: Vec<String>,
    /// Folders the operation created (merging into an existing folder creates none).
    pub dirs: Vec<String>,
    /// (from, to) of moved files / folders.
    pub moves: Vec<(String, String)>,
    /// Items moved to the Recycle Bin.
    pub deleted: Vec<String>,
}

pub enum Event {
    Conflicts(Vec<Conflict>),
    /// A file can't be read / replaced: `app` is the program that has it open (when known),
    /// `denied`: access denied rather than in use.
    InUse { name: String, path: String, app: Option<String>, denied: bool },
    Progress(Progress),
    Done(Summary),
}

#[derive(Default)]
pub struct Control {
    pub paused: AtomicBool,
    pub cancel: AtomicBool,
}

enum Op {
    /// Create the folder (merging into an existing one is a no-op).
    MkDir(PathBuf, bool),
    /// One file; `conflict`: index into the conflict list.
    File { src: PathBuf, dst: PathBuf, size: u64, conflict: Option<usize>, top: bool },
    /// Same-volume move of a whole file / folder whose name is free in the destination.
    Rename { src: PathBuf, dst: PathBuf, top: bool },
    /// After a merged move: the source folder, removed if it is empty now.
    RemoveDir(PathBuf),
}

fn ms(t: std::io::Result<std::time::SystemTime>) -> i64 {
    t.ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn volume(p: &Path) -> String {
    p.to_string_lossy().chars().take(2).collect::<String>().to_lowercase()
}

/// `name (2)`, `name (3)`… — the first free name in `dir`.
pub fn unique_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let p = Path::new(name);
    let (stem, ext) = match (is_dir, p.extension()) {
        (false, Some(e)) => (p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), format!(".{}", e.to_string_lossy())),
        _ => (name.to_string(), String::new()),
    };
    (2..).map(|i| dir.join(format!("{stem} ({i}){ext}"))).find(|c| !c.exists()).unwrap()
}

/// `name - Copy`, `name - Copy (2)`… for a copy into the source folder itself.
fn copy_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let p = Path::new(name);
    let (stem, ext) = match (is_dir, p.extension()) {
        (false, Some(e)) => (p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), format!(".{}", e.to_string_lossy())),
        _ => (name.to_string(), String::new()),
    };
    let first = dir.join(format!("{stem} - Copy{ext}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|i| dir.join(format!("{stem} - Copy ({i}){ext}"))).find(|c| !c.exists()).unwrap()
}

struct Planner<'a> {
    ops: Vec<Op>,
    conflicts: Vec<Conflict>,
    is_move: bool,
    same_vol: bool,
    ctrl: &'a Control,
    /// The next op pushed is a top-level item's.
    top: bool,
}

impl Planner<'_> {
    fn item(&mut self, src: &Path, dst: PathBuf) {
        if self.ctrl.cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(meta) = std::fs::symlink_metadata(src) else { return };
        let dst_meta = std::fs::symlink_metadata(&dst).ok();
        let name = dst.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let parent = dst.parent().map(Path::to_path_buf).unwrap_or_default();
        if meta.is_dir() {
            let dst = match &dst_meta {
                Some(m) if !m.is_dir() => unique_name(&parent, &name, true),
                _ => dst,
            };
            let exists = dst_meta.as_ref().is_some_and(|m| m.is_dir());
            if self.is_move && self.same_vol && !exists {
                let top = std::mem::take(&mut self.top);
                self.ops.push(Op::Rename { src: src.to_path_buf(), dst, top });
                return;
            }
            let top = std::mem::take(&mut self.top);
            self.ops.push(Op::MkDir(dst.clone(), top));
            if let Ok(rd) = std::fs::read_dir(src) {
                for e in rd.flatten() {
                    self.item(&e.path(), dst.join(e.file_name()));
                }
            }
            if self.is_move {
                self.ops.push(Op::RemoveDir(src.to_path_buf()));
            }
            return;
        }
        match dst_meta {
            Some(m) if m.is_dir() => {
                let dst = unique_name(&parent, &name, false);
                self.push_file(src, dst, meta.len(), None);
            }
            Some(m) => {
                self.conflicts.push(Conflict { name, path: dst.to_string_lossy().to_string(), src_size: meta.len(), dst_size: m.len(), src_time: ms(meta.modified()), dst_time: ms(m.modified()) });
                let i = self.conflicts.len() - 1;
                self.push_file(src, dst, meta.len(), Some(i));
            }
            None if self.is_move && self.same_vol => {
                let top = std::mem::take(&mut self.top);
                self.ops.push(Op::Rename { src: src.to_path_buf(), dst, top })
            }
            None => self.push_file(src, dst, meta.len(), None),
        }
    }

    fn push_file(&mut self, src: &Path, dst: PathBuf, size: u64, conflict: Option<usize>) {
        let top = std::mem::take(&mut self.top);
        self.ops.push(Op::File { src: src.to_path_buf(), dst, size, conflict, top });
    }
}

struct Run<'a> {
    ctrl: &'a Control,
    events: &'a UnboundedSender<Event>,
    progress: Progress,
    /// Bytes of the files finished so far (the current file's bytes come from the callback).
    base_bytes: u64,
    last_sent: Instant,
    rate_at: (Instant, u64),
}

impl Run<'_> {
    fn send(&mut self, force: bool) {
        let now = Instant::now();
        if !force && now.duration_since(self.last_sent) < Duration::from_millis(100) {
            return;
        }
        self.last_sent = now;
        let dt = now.duration_since(self.rate_at.0).as_secs_f64();
        if dt >= 0.5 {
            let r = (self.progress.done_bytes.saturating_sub(self.rate_at.1)) as f64 / dt;
            self.progress.rate = if self.progress.rate == 0. { r } else { self.progress.rate * 0.7 + r * 0.3 };
            self.rate_at = (now, self.progress.done_bytes);
        }
        let _ = self.events.unbounded_send(Event::Progress(self.progress.clone()));
    }

    /// Waits while paused; false when cancelled.
    fn gate(&mut self) -> bool {
        while self.ctrl.paused.load(Ordering::Relaxed) && !self.ctrl.cancel.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            // The rate restarts after a pause.
            self.rate_at = (Instant::now(), self.progress.done_bytes);
        }
        !self.ctrl.cancel.load(Ordering::Relaxed)
    }
}

unsafe extern "system" fn on_progress(_total: i64, transferred: i64, _ss: i64, _st: i64, _n: u32, _r: LPPROGRESS_ROUTINE_CALLBACK_REASON, _h1: HANDLE, _h2: HANDLE, data: *const c_void) -> u32 {
    let run = &mut *(data as *mut Run);
    run.progress.done_bytes = run.base_bytes + transferred.max(0) as u64;
    run.send(false);
    if run.gate() {
        PROGRESS_CONTINUE
    } else {
        PROGRESS_CANCEL
    }
}

fn clear_readonly(p: &Path) {
    if std::fs::metadata(p).is_ok_and(|m| m.permissions().readonly()) {
        let w = to_wide_null(&p.to_string_lossy());
        unsafe {
            let _ = SetFileAttributesW(PCWSTR(w.as_ptr()), FILE_ATTRIBUTE_NORMAL);
        }
    }
}

/// Runs a copy (`is_move` false) or move of `paths` into `dest_dir`. Blocks; call on a thread.
pub fn run(paths: Vec<String>, dest_dir: String, is_move: bool, events: UnboundedSender<Event>, choices: Receiver<Choice>, ctrl: Arc<Control>) {
    let dest = PathBuf::from(&dest_dir);
    let mut planner = Planner { ops: Vec::new(), conflicts: Vec::new(), is_move, same_vol: false, ctrl: &ctrl, top: false };
    for p in &paths {
        let src = PathBuf::from(p);
        let Some(name) = src.file_name().map(|n| n.to_string_lossy().to_string()) else { continue };
        let is_dir = src.is_dir();
        let same_parent = src.parent().is_some_and(|d| d.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(dest_dir.trim_end_matches('\\')));
        if same_parent && is_move {
            continue;
        }
        planner.same_vol = volume(&src) == volume(&dest);
        let dst = if same_parent { copy_name(&dest, &name, is_dir) } else { dest.join(&name) };
        planner.top = true;
        planner.item(&src, dst);
    }
    let Planner { mut ops, conflicts, .. } = planner;
    let mut summary = Summary::default();

    if !conflicts.is_empty() && !ctrl.cancel.load(Ordering::Relaxed) {
        let _ = events.unbounded_send(Event::Conflicts(conflicts.clone()));
        let choice = choices.recv().unwrap_or(Choice::Cancel);
        let keep: Vec<(bool, bool)> = match choice {
            Choice::Replace => vec![(true, false); conflicts.len()],
            Choice::Skip => vec![(false, true); conflicts.len()],
            Choice::Each(v) => v,
            Choice::Cancel | Choice::Retry | Choice::SkipFile { .. } => {
                summary.cancelled = true;
                let _ = events.unbounded_send(Event::Done(summary));
                return;
            }
        };
        ops.retain_mut(|op| {
            let Op::File { dst, conflict: Some(i), .. } = op else { return true };
            match keep.get(*i).copied().unwrap_or((false, true)) {
                (true, true) => {
                    let parent = dst.parent().map(Path::to_path_buf).unwrap_or_default();
                    let name = dst.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    *dst = unique_name(&parent, &name, false);
                    true
                }
                (true, false) => true,
                _ => {
                    summary.skipped += 1;
                    false
                }
            }
        });
    }

    let total_bytes = ops.iter().map(|o| if let Op::File { size, .. } = o { *size } else { 0 }).sum();
    let total_items = ops.iter().filter(|o| matches!(o, Op::File { .. } | Op::Rename { .. })).count();
    let now = Instant::now();
    let mut run = Run {
        ctrl: &ctrl,
        events: &events,
        progress: Progress { total_bytes, total_items, ..Default::default() },
        base_bytes: 0,
        last_sent: now - Duration::from_secs(1),
        rate_at: (now, 0),
    };
    let fail = |s: &mut Summary, what: &Path, e: String| {
        s.failed += 1;
        if s.first_error.is_none() {
            s.first_error = Some(format!("{}: {e}", what.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
        }
    };
    let mut skip_in_use = false;
    for op in &ops {
        if !run.gate() {
            summary.cancelled = true;
            break;
        }
        match op {
            Op::MkDir(d, top) => {
                if !d.is_dir() {
                    match std::fs::create_dir_all(d) {
                        Ok(()) => summary.undo.dirs.push(d.to_string_lossy().to_string()),
                        Err(e) => fail(&mut summary, d, e.to_string()),
                    }
                }
                if *top && d.is_dir() {
                    summary.placed.push(d.to_string_lossy().to_string());
                }
            }
            Op::RemoveDir(d) => {
                let _ = std::fs::remove_dir(d);
            }
            Op::Rename { src, dst, top } => {
                run.progress.name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                run.send(false);
                match std::fs::rename(src, dst) {
                    Ok(()) => {
                        summary.done += 1;
                        summary.undo.moves.push((src.to_string_lossy().to_string(), dst.to_string_lossy().to_string()));
                        if *top {
                            summary.placed.push(dst.to_string_lossy().to_string());
                        }
                    }
                    Err(e) => fail(&mut summary, src, e.to_string()),
                }
                run.progress.done_items += 1;
            }
            Op::File { src, dst, size, conflict, top } => {
                run.progress.name = src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                run.send(false);
                let replacing = dst.exists();
                if conflict.is_some() && replacing {
                    clear_readonly(dst);
                }
                let s = to_wide_null(&src.to_string_lossy());
                let d = to_wide_null(&dst.to_string_lossy());
                let mut stop = false;
                loop {
                    run.progress.done_bytes = run.base_bytes;
                    let data = &mut run as *mut Run as *const c_void;
                    let r = unsafe {
                        if is_move {
                            MoveFileWithProgressW(PCWSTR(s.as_ptr()), PCWSTR(d.as_ptr()), Some(on_progress), Some(data), MOVE_FILE_FLAGS(MOVEFILE_COPY_ALLOWED.0 | MOVEFILE_REPLACE_EXISTING.0))
                        } else {
                            CopyFileExW(PCWSTR(s.as_ptr()), PCWSTR(d.as_ptr()), Some(on_progress), Some(data), None, 0)
                        }
                    };
                    match r {
                        Ok(()) => {
                            summary.done += 1;
                            if *top {
                                summary.placed.push(dst.to_string_lossy().to_string());
                            }
                            if is_move {
                                summary.undo.moves.push((src.to_string_lossy().to_string(), dst.to_string_lossy().to_string()));
                            } else if !replacing {
                                summary.undo.files.push(dst.to_string_lossy().to_string());
                            }
                        }
                        Err(_) if ctrl.cancel.load(Ordering::Relaxed) => {
                            summary.cancelled = true;
                            stop = true;
                        }
                        Err(e) => {
                            let code = (e.code().0 as u32) & 0xFFFF;
                            // In use (sharing / lock violation) or access denied: ask, like Explorer.
                            if matches!(code, 5 | 32 | 33) {
                                if skip_in_use {
                                    summary.skipped += 1;
                                    break;
                                }
                                // The locked one is the destination when replacing, else the source.
                                let locked = if replacing && locking_app(dst).is_some() { dst } else { src };
                                let name = locked.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                                let _ = events.unbounded_send(Event::InUse { name, path: locked.to_string_lossy().to_string(), app: locking_app(locked), denied: code == 5 });
                                match choices.recv().unwrap_or(Choice::Cancel) {
                                    Choice::Retry => continue,
                                    Choice::SkipFile { all } => {
                                        skip_in_use |= all;
                                        summary.skipped += 1;
                                    }
                                    _ => {
                                        ctrl.cancel.store(true, Ordering::Relaxed);
                                        summary.cancelled = true;
                                        stop = true;
                                    }
                                }
                            } else {
                                fail(&mut summary, src, e.message().to_string());
                            }
                        }
                    }
                    break;
                }
                if stop {
                    break;
                }
                run.base_bytes += size;
                run.progress.done_bytes = run.base_bytes;
                run.progress.done_items += 1;
            }
        }
    }
    run.send(true);
    let _ = events.unbounded_send(Event::Done(summary));
}

/// The program that has `path` open (Restart Manager), for the File In Use dialog.
pub fn locking_app(path: &Path) -> Option<String> {
    use windows::core::PWSTR;
    use windows::Win32::System::RestartManager::{RmEndSession, RmGetList, RmRegisterResources, RmStartSession, CCH_RM_SESSION_KEY, RM_PROCESS_INFO};
    unsafe {
        let mut session = 0u32;
        let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
        if RmStartSession(&mut session, 0, PWSTR(key.as_mut_ptr())).0 != 0 {
            return None;
        }
        let file = to_wide_null(&path.to_string_lossy());
        let files = [PCWSTR(file.as_ptr())];
        let mut result = None;
        if RmRegisterResources(session, Some(&files), None, None).0 == 0 {
            let mut needed = 0u32;
            let mut count = 8u32;
            let mut info = vec![RM_PROCESS_INFO::default(); 8];
            let mut reasons = 0u32;
            if RmGetList(session, &mut needed, &mut count, Some(info.as_mut_ptr()), &mut reasons).0 == 0 && count > 0 {
                let name = &info[0].strAppName;
                let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
                let app = String::from_utf16_lossy(&name[..len]);
                if !app.is_empty() {
                    result = Some(app);
                }
            }
        }
        let _ = RmEndSession(session);
        result
    }
}

/// Moves `paths` to the Recycle Bin in small batches, reporting progress; can be cancelled
/// between batches (each batch is one shell operation).
pub fn delete(paths: Vec<String>, events: UnboundedSender<Event>, ctrl: Arc<Control>) {
    let mut summary = Summary::default();
    let mut progress = Progress { total_items: paths.len(), ..Default::default() };
    for chunk in paths.chunks(24) {
        while ctrl.paused.load(Ordering::Relaxed) && !ctrl.cancel.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        if ctrl.cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            break;
        }
        progress.name = chunk[0].rsplit('\\').next().unwrap_or_default().to_string();
        let _ = events.unbounded_send(Event::Progress(progress.clone()));
        match super::shell::delete_paths(chunk, false) {
            Ok(()) => {
                // Items the shell could not delete stay where they were.
                for p in chunk {
                    if Path::new(p).exists() {
                        summary.failed += 1;
                    } else {
                        summary.done += 1;
                        summary.undo.deleted.push(p.clone());
                    }
                }
            }
            Err(e) => {
                summary.failed += chunk.len();
                summary.first_error.get_or_insert(e);
            }
        }
        progress.done_items += chunk.len();
    }
    let _ = events.unbounded_send(Event::Progress(progress));
    let _ = events.unbounded_send(Event::Done(summary));
}

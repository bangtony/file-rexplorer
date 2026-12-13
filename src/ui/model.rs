use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use gpui::{px, ListAlignment, ListState};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::Shell::StrCmpLogicalW;

use super::places::{Places, RECYCLE_BIN, THIS_PC};
use crate::win32::columns::PropertyValue;
use crate::win32::fs::{to_wide_null, FileEntry};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ColId {
    Name,
    Modified,
    Type,
    Size,
    Created,
    Origin,
    Deleted,
    Prop(String),
}

pub const DEFAULT_COLUMNS: [ColId; 4] = [ColId::Name, ColId::Modified, ColId::Type, ColId::Size];
pub const BUILTIN_COLUMNS: [ColId; 5] = [ColId::Name, ColId::Modified, ColId::Type, ColId::Size, ColId::Created];

pub const BIN_DEFAULT_COLUMNS: [ColId; 6] = [ColId::Name, ColId::Origin, ColId::Deleted, ColId::Size, ColId::Type, ColId::Modified];
pub const BIN_BUILTIN_COLUMNS: [ColId; 7] = [ColId::Name, ColId::Origin, ColId::Deleted, ColId::Size, ColId::Type, ColId::Modified, ColId::Created];

pub fn quick_columns(bin: bool) -> Vec<ColId> {
    if bin {
        return vec![ColId::Name, ColId::Origin, ColId::Deleted, ColId::Size, ColId::Type, ColId::Modified];
    }
    let mut v = BUILTIN_COLUMNS.to_vec();
    for key in ["System.Author", "System.Category", "System.Keywords", "System.Title"] {
        v.push(ColId::Prop(key.to_string()));
    }
    v
}

pub fn known_prop_label(key: &str) -> Option<&'static str> {
    match key {
        "System.Author" => Some("Authors"),
        "System.Category" => Some("Categories"),
        "System.Keywords" => Some("Tags"),
        "System.Title" => Some("Title"),
        _ => None,
    }
}

impl ColId {
    pub fn default_width(&self) -> f32 {
        match self {
            ColId::Name => 268.0,
            ColId::Modified | ColId::Created | ColId::Deleted => 144.0,
            ColId::Origin => 232.0,
            ColId::Type => 120.0,
            ColId::Size => 80.0,
            ColId::Prop(_) => 150.0,
        }
    }

    pub fn min_width(&self) -> f32 {
        match self {
            ColId::Name => 120.0,
            ColId::Size => 60.0,
            ColId::Origin => 90.0,
            ColId::Prop(_) => 50.0,
            _ => 70.0,
        }
    }

    pub fn id(&self) -> String {
        match self {
            ColId::Name => "name".into(),
            ColId::Modified => "modified".into(),
            ColId::Type => "type".into(),
            ColId::Size => "size".into(),
            ColId::Created => "created".into(),
            ColId::Origin => "origin".into(),
            ColId::Deleted => "deleted".into(),
            ColId::Prop(k) => format!("prop:{k}"),
        }
    }

    pub fn from_id(id: &str) -> Option<ColId> {
        Some(match id {
            "name" => ColId::Name,
            "modified" => ColId::Modified,
            "type" => ColId::Type,
            "size" => ColId::Size,
            "created" => ColId::Created,
            "origin" => ColId::Origin,
            "deleted" => ColId::Deleted,
            _ => ColId::Prop(id.strip_prefix("prop:")?.to_string()),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewMode {
    XLarge,
    Large,
    Medium,
    Small,
    List,
    Details,
    Tiles,
    Content,
}

impl ViewMode {
    pub fn id(self) -> &'static str {
        match self {
            ViewMode::XLarge => "xlarge",
            ViewMode::Large => "large",
            ViewMode::Medium => "medium",
            ViewMode::Small => "small",
            ViewMode::List => "list",
            ViewMode::Details => "details",
            ViewMode::Tiles => "tiles",
            ViewMode::Content => "content",
        }
    }

    pub fn from_id(id: &str) -> Option<ViewMode> {
        [ViewMode::XLarge, ViewMode::Large, ViewMode::Medium, ViewMode::Small, ViewMode::List, ViewMode::Details, ViewMode::Tiles, ViewMode::Content].into_iter().find(|v| v.id() == id)
    }

    pub fn grid_min(self) -> (f32, f32) {
        match self {
            ViewMode::XLarge => (164.0, 6.0),
            ViewMode::Large => (118.0, 6.0),
            ViewMode::Medium => (92.0, 6.0),
            ViewMode::Small => (210.0, 2.0),
            ViewMode::Tiles => (230.0, 6.0),
            ViewMode::List => (220.0, 2.0),
            ViewMode::Content | ViewMode::Details => (0.0, 0.0),
        }
    }

    pub fn thumb_box(self) -> (f32, f32) {
        match self {
            ViewMode::XLarge => (140.0, 100.0),
            ViewMode::Large => (92.0, 68.0),
            _ => (64.0, 48.0),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Word,
    Excel,
    PowerPoint,
    Images,
    Videos,
    Pdf,
}

pub const IMAGE_EXTS: [&str; 12] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "ico", "svg", "avif", "tif", "tiff", "heic"];
pub const VIDEO_EXTS: [&str; 11] = ["mp4", "mkv", "avi", "mov", "webm", "wmv", "flv", "m4v", "ts", "mpg", "mpeg"];
pub const TEXT_EXTS: [&str; 28] = [
    "txt", "md", "log", "json", "xml", "yml", "yaml", "toml", "ini", "cfg", "conf", "csv", "js", "ts", "css", "html", "htm", "rs", "py", "c",
    "cpp", "h", "cs", "java", "go", "ps1", "bat", "sh",
];

impl Filter {
    pub fn matches(self, e: &Entry) -> bool {
        let exts: &[&str] = match self {
            Filter::All => return true,
            Filter::Word => &["doc", "docx", "docm", "dot", "dotx", "rtf", "odt"],
            Filter::Excel => &["xls", "xlsx", "xlsm", "xlsb", "csv", "ods"],
            Filter::PowerPoint => &["ppt", "pptx", "pptm", "pps", "ppsx", "odp"],
            Filter::Images => &IMAGE_EXTS,
            Filter::Videos => &VIDEO_EXTS,
            Filter::Pdf => &["pdf"],
        };
        !e.is_dir && exts.contains(&e.extension.as_str())
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: i64,
    pub created: i64,
    pub file_type: String,
    pub extension: String,
    pub origin: String,
    pub deleted: i64,
}

impl From<FileEntry> for Entry {
    fn from(e: FileEntry) -> Entry {
        Entry { name: e.name, path: e.path, is_dir: e.is_dir, size: e.size, modified: e.modified, created: e.created, file_type: e.file_type, extension: e.extension, origin: String::new(), deleted: 0 }
    }
}

impl From<crate::win32::recycle_bin::RecycleEntry> for Entry {
    fn from(e: crate::win32::recycle_bin::RecycleEntry) -> Entry {
        Entry { name: e.name, path: e.path, is_dir: e.is_dir, size: e.size, modified: e.modified, created: e.created, file_type: e.file_type, extension: e.extension, origin: e.original_location, deleted: e.deleted }
    }
}

impl Entry {
    pub fn is_image(&self) -> bool {
        !self.is_dir && IMAGE_EXTS.contains(&self.extension.as_str())
    }

    pub fn is_video(&self) -> bool {
        !self.is_dir && VIDEO_EXTS.contains(&self.extension.as_str())
    }
}

pub type PropCache = HashMap<String, HashMap<String, PropertyValue>>;

pub fn column_text(col: &ColId, e: &Entry, props: &PropCache) -> String {
    match col {
        ColId::Name => e.name.clone(),
        ColId::Modified => format_date(e.modified),
        ColId::Created => format_date(e.created),
        ColId::Type => e.file_type.clone(),
        ColId::Size => format_size_column(e.size, e.is_dir && e.deleted == 0),
        ColId::Origin => e.origin.clone(),
        ColId::Deleted => format_date(e.deleted),
        ColId::Prop(key) => props.get(&e.path).and_then(|m| m.get(key)).map(|v| v.0.clone()).unwrap_or_default(),
    }
}

pub fn group_label(col: &ColId, e: &Entry, props: &PropCache) -> String {
    match col {
        ColId::Name => {
            let ch = e.name.chars().next().map(|c| c.to_ascii_uppercase()).unwrap_or(' ');
            match ch {
                'A'..='H' => "A – H",
                'I'..='P' => "I – P",
                'Q'..='Z' => "Q – Z",
                _ => "0 – 9 / Other",
            }
            .to_string()
        }
        ColId::Modified => date_group(e.modified).to_string(),
        ColId::Created => date_group(e.created).to_string(),
        ColId::Type => if e.file_type.is_empty() { "File".to_string() } else { e.file_type.clone() },
        ColId::Size => size_group(e).to_string(),
        ColId::Origin => if e.origin.is_empty() { "Unspecified".to_string() } else { e.origin.clone() },
        ColId::Deleted => date_group(e.deleted).to_string(),
        ColId::Prop(_) => {
            let t = column_text(col, e, props);
            if t.is_empty() { "Unspecified".to_string() } else { t }
        }
    }
}

pub const DATE_GROUPS: [&str; 9] = ["Today", "Yesterday", "Earlier this week", "Last week", "Earlier this month", "Last month", "Earlier this year", "A long time ago", "Unspecified"];

fn local_now() -> SYSTEMTIME {
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
}

fn local_midnight_ms(y: u16, m: u16, d: u16) -> i64 {
    use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
    let local = SYSTEMTIME { wYear: y, wMonth: m, wDay: d, ..Default::default() };
    let mut utc = SYSTEMTIME::default();
    let mut ft = FILETIME::default();
    unsafe {
        if TzSpecificLocalTimeToSystemTime(None, &local, &mut utc).is_err() || SystemTimeToFileTime(&utc, &mut ft).is_err() {
            return 0;
        }
    }
    let ticks = ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64;
    ((ticks.saturating_sub(116_444_736_000_000_000)) / 10_000) as i64
}

fn date_group(ms: i64) -> &'static str {
    if ms <= 0 {
        return "Unspecified";
    }
    let now = local_now();
    let day = 86_400_000i64;
    let today = local_midnight_ms(now.wYear, now.wMonth, now.wDay);
    let this_week = today - now.wDayOfWeek as i64 * day;
    let last_week = this_week - 7 * day;
    let this_month = local_midnight_ms(now.wYear, now.wMonth, 1);
    let (ly, lm) = if now.wMonth == 1 { (now.wYear - 1, 12) } else { (now.wYear, now.wMonth - 1) };
    let last_month = local_midnight_ms(ly, lm, 1);
    let this_year = local_midnight_ms(now.wYear, 1, 1);
    if ms >= today {
        "Today"
    } else if ms >= today - day {
        "Yesterday"
    } else if ms >= this_week {
        "Earlier this week"
    } else if ms >= last_week {
        "Last week"
    } else if ms >= this_month {
        "Earlier this month"
    } else if ms >= last_month {
        "Last month"
    } else if ms >= this_year {
        "Earlier this year"
    } else {
        "A long time ago"
    }
}

fn size_group(e: &Entry) -> &'static str {
    if e.is_dir {
        return "Unspecified";
    }
    let b = e.size;
    if b == 0 {
        "Empty (0 KB)"
    } else if b < 16 * 1024 {
        "Tiny (0 – 16 KB)"
    } else if b < 1024 * 1024 {
        "Small (16 KB – 1 MB)"
    } else if b < 128 * 1024 * 1024 {
        "Medium (1 – 128 MB)"
    } else if b < 1024 * 1024 * 1024 {
        "Large (128 MB – 1 GB)"
    } else {
        "Huge (> 1 GB)"
    }
}

#[derive(Clone, PartialEq)]
pub enum VItem {
    Group(String),
    Row(usize),
    Cards(usize, usize),
}

pub struct TabState {
    pub id: usize,
    pub path: String,
    pub history: Vec<String>,
    pub history_index: usize,
    pub all_entries: Vec<Entry>,
    pub entries: Vec<Entry>,
    pub sort: ColId,
    pub asc: bool,
    pub view: ViewMode,
    pub group_by: Option<ColId>,
    pub filter: Filter,
    pub col_filter: Option<(ColId, String)>,
    pub collapsed: HashSet<String>,
    pub selected: HashSet<String>,
    pub anchor: Option<usize>,
    pub cursor: Option<usize>,
    pub loading: bool,
    pub generation: u64,
    pub error: Option<String>,
    pub list: ListState,
    pub layout: Vec<VItem>,
    pub search: Option<String>,
    pub view_for: String,
    pub nav_anim: Option<(super::anim::NavAnim, u64)>,
}

impl TabState {
    pub fn new(id: usize, path: String) -> TabState {
        TabState {
            id,
            history: vec![path.clone()],
            path,
            history_index: 0,
            all_entries: Vec::new(),
            entries: Vec::new(),
            sort: ColId::Name,
            asc: true,
            view: ViewMode::Details,
            group_by: None,
            filter: Filter::All,
            col_filter: None,
            collapsed: HashSet::new(),
            selected: HashSet::new(),
            anchor: None,
            cursor: None,
            loading: false,
            generation: 0,
            error: None,
            list: ListState::new(0, ListAlignment::Top, px(600.)),
            layout: Vec::new(),
            search: None,
            view_for: String::new(),
            nav_anim: None,
        }
    }

    /// Gallery never shows Details: like 0.1.0 it falls back to Large icons.
    pub fn eff_view(&self) -> ViewMode {
        if self.path == super::places::GALLERY && self.view == ViewMode::Details { ViewMode::Large } else { self.view }
    }

    pub fn sort_and_group(&self) -> Vec<ColId> {
        let mut v = vec![self.sort.clone()];
        if let Some(g) = &self.group_by {
            v.push(g.clone());
        }
        v
    }

    pub fn can_go_back(&self) -> bool {
        self.history_index > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.history_index + 1 < self.history.len()
    }

    pub fn set_path(&mut self, path: String, push: bool) {
        if push {
            self.history.truncate(self.history_index + 1);
            self.history.push(path.clone());
            self.history_index = self.history.len() - 1;
        }
        self.path = path;
        self.all_entries.clear();
        self.entries.clear();
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.error = None;
        self.filter = Filter::All;
        self.col_filter = None;
        self.collapsed.clear();
        self.layout.clear();
        self.list.reset(0);
        self.search = None;
    }

    pub fn refilter(&mut self, props: &PropCache) {
        let filter = self.filter;
        let cf = self.col_filter.clone();
        self.entries = self
            .all_entries
            .iter()
            .filter(|e| filter.matches(e))
            .filter(|e| super::picker::visible(e))
            .filter(|e| cf.as_ref().is_none_or(|(col, value)| group_label(col, e, props) == *value))
            .cloned()
            .collect();
        self.sort_entries(props);
    }

    pub fn sort_entries(&mut self, props: &PropCache) {
        let by = self.sort.clone();
        let asc = self.asc;
        let in_bin = self.path == RECYCLE_BIN;
        if self.search.is_none() && matches!(self.path.as_str(), THIS_PC | super::places::HOME) {
            return;
        }
        let dir = if asc { Ordering::Less } else { Ordering::Greater };
        self.entries.sort_by(|a, b| {
            if !in_bin && a.is_dir != b.is_dir {
                return if a.is_dir { dir } else { dir.reverse() };
            }
            let mut ord = match &by {
                ColId::Name => natural_cmp(&a.name, &b.name),
                ColId::Modified => a.modified.cmp(&b.modified),
                ColId::Created => a.created.cmp(&b.created),
                ColId::Type => a.file_type.to_lowercase().cmp(&b.file_type.to_lowercase()),
                ColId::Size => a.size.cmp(&b.size),
                ColId::Origin => natural_cmp(&a.origin, &b.origin),
                ColId::Deleted => a.deleted.cmp(&b.deleted),
                ColId::Prop(key) => {
                    let va = props.get(&a.path).and_then(|m| m.get(key));
                    let vb = props.get(&b.path).and_then(|m| m.get(key));
                    match (va.and_then(|v| v.1), vb.and_then(|v| v.1)) {
                        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
                        _ => natural_cmp(va.map(|v| v.0.as_str()).unwrap_or(""), vb.map(|v| v.0.as_str()).unwrap_or("")),
                    }
                }
            };
            if ord == Ordering::Equal {
                ord = natural_cmp(&a.name, &b.name);
            }
            if asc { ord } else { ord.reverse() }
        });
        if let Some(col) = self.group_by.clone() {
            let mut keyed: Vec<(usize, String, Entry)> = std::mem::take(&mut self.entries)
                .into_iter()
                .map(|e| {
                    let label = group_label(&col, &e, props);
                    let rank = if matches!(col, ColId::Modified | ColId::Created | ColId::Deleted) { DATE_GROUPS.iter().position(|g| *g == label).unwrap_or(99) } else { 0 };
                    (rank, label, e)
                })
                .collect();
            let mut order: Vec<String> = Vec::new();
            for (_, label, _) in &keyed {
                if !order.contains(label) {
                    order.push(label.clone());
                }
            }
            keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| order.iter().position(|l| *l == a.1).cmp(&order.iter().position(|l| *l == b.1))));
            self.entries = keyed.into_iter().map(|(_, _, e)| e).collect();
        }
    }
}

pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let wa = to_wide_null(a);
    let wb = to_wide_null(b);
    unsafe { StrCmpLogicalW(PCWSTR(wa.as_ptr()), PCWSTR(wb.as_ptr())) }.cmp(&0)
}

pub fn parent_of(path: &str, places: &Places) -> Option<String> {
    // Like File Explorer, Up from This PC and the Recycle Bin goes to the Desktop.
    if path == RECYCLE_BIN || path == THIS_PC {
        return Some(places.known.desktop.clone()).filter(|d| !d.is_empty());
    }
    if Places::is_virtual(path) {
        return None;
    }
    let trimmed = path.trim_end_matches(['\\', '/']);
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        return Some(THIS_PC.to_string());
    }
    match trimmed.rfind('\\') {
        Some(idx) if idx <= 2 => Some(trimmed[..3].to_string()),
        Some(idx) => Some(trimmed[..idx].to_string()),
        None => Some(THIS_PC.to_string()),
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "0 B".to_string();
    }
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let i = ((bytes as f64).ln() / 1024f64.ln()).floor().min(4.0) as usize;
    if i == 0 {
        return format!("{bytes} B");
    }
    let val = bytes as f64 / 1024f64.powi(i as i32);
    let text = if val >= 100.0 {
        format!("{}", val.floor())
    } else if val >= 10.0 {
        format!("{:.1}", (val * 10.0).floor() / 10.0)
    } else {
        format!("{:.2}", (val * 100.0).floor() / 100.0)
    };
    format!("{text} {}", UNITS[i])
}

fn group_thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn format_size_column(bytes: u64, is_dir: bool) -> String {
    if is_dir {
        return String::new();
    }
    if bytes == 0 {
        return "0 KB".to_string();
    }
    format!("{} KB", group_thousands(bytes.div_ceil(1024).max(1)))
}

pub fn format_date(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let ticks = (ms as u64) * 10_000 + 116_444_736_000_000_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err() {
            return String::new();
        }
    }
    format!("{}-{:02}-{:02} {:02}:{:02}", local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute)
}

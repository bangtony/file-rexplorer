use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::{json, Map, Value};

use super::explorer::{Explorer, PaneMode};
use super::model::{ColId, ViewMode, BIN_DEFAULT_COLUMNS, DEFAULT_COLUMNS};
use super::places::{HOME, RECYCLE_BIN, THIS_PC};

thread_local! {
    static CACHE: RefCell<Option<HashMap<String, String>>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut HashMap<String, String>) -> R) -> R {
    CACHE.with(|c| f(c.borrow_mut().get_or_insert_with(crate::win32::settings::get_all)))
}

pub fn raw(key: &str) -> Option<String> {
    with(|m| m.get(key).cloned())
}

pub fn json(key: &str) -> Option<Value> {
    let r = raw(key)?;
    Some(serde_json::from_str(&r).unwrap_or(Value::String(r)))
}

pub fn bool(key: &str, default: bool) -> bool {
    json(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

pub fn set_raw(key: &str, value: String) {
    let changed = with(|m| {
        if m.get(key) == Some(&value) {
            false
        } else {
            m.insert(key.to_string(), value.clone());
            true
        }
    });
    if changed {
        let _ = crate::win32::settings::set(key, Some(&value));
    }
}

pub fn set_json(key: &str, value: &Value) {
    set_raw(key, value.to_string());
}

pub fn col_widths() -> HashMap<ColId, f32> {
    let mut out = HashMap::new();
    if let Some(Value::Object(m)) = json("colWidths") {
        for (k, v) in m {
            let k = if k == "date" { "modified".to_string() } else { k };
            if let (Some(c), Some(w)) = (ColId::from_id(&k), v.as_f64()) {
                out.insert(c, w as f32);
            }
        }
    }
    out
}

pub fn save_col_widths(widths: &HashMap<ColId, f32>) {
    let mut m = match json("colWidths") {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    m.remove("date");
    for (c, w) in widths {
        m.insert(c.id(), json!(w.round() as i64));
    }
    set_json("colWidths", &Value::Object(m));
}

pub fn column_order(kind: &str) -> Option<Vec<ColId>> {
    let Some(Value::Object(m)) = json("columnOrder") else { return None };
    let list: Vec<ColId> = m.get(kind)?.as_array()?.iter().filter_map(|v| v.as_str().and_then(ColId::from_id)).collect();
    list.contains(&ColId::Name).then_some(list)
}

pub fn save_column_order(kind: &str, order: &[ColId]) {
    let mut m = match json("columnOrder") {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    m.insert(kind.to_string(), Value::Array(order.iter().map(|c| Value::String(c.id())).collect()));
    set_json("columnOrder", &Value::Object(m));
}

#[derive(Clone, PartialEq)]
pub struct FolderView {
    pub view: ViewMode,
    pub sort: ColId,
    pub asc: bool,
    pub group: Option<ColId>,
}

pub fn default_folder_view(path: &str, downloads: &str) -> FolderView {
    if !downloads.is_empty() && path.eq_ignore_ascii_case(downloads) {
        FolderView { view: ViewMode::Details, sort: ColId::Modified, asc: false, group: Some(ColId::Modified) }
    } else {
        FolderView { view: ViewMode::Details, sort: ColId::Name, asc: true, group: None }
    }
}

pub fn folder_view(path: &str, downloads: &str) -> FolderView {
    let mut fv = default_folder_view(path, downloads);
    if let Some(Value::Object(m)) = json("folderViews") {
        if let Some(Value::Object(saved)) = m.get(&path.to_lowercase()) {
            if let Some(v) = saved.get("viewMode").and_then(|v| v.as_str()).and_then(ViewMode::from_id) {
                fv.view = v;
            }
            if let Some(c) = saved.get("sortBy").and_then(|v| v.as_str()).and_then(ColId::from_id) {
                fv.sort = c;
            }
            if let Some(a) = saved.get("sortAsc").and_then(|v| v.as_bool()) {
                fv.asc = a;
            }
            if let Some(g) = saved.get("groupBy").and_then(|v| v.as_str()) {
                fv.group = if g == "none" { None } else { ColId::from_id(g) };
            }
        }
    }
    fv
}

pub fn save_folder_view(path: &str, downloads: &str, fv: &FolderView) {
    let key = path.to_lowercase();
    let mut m = match json("folderViews") {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    if *fv == default_folder_view(path, downloads) {
        if m.remove(&key).is_none() {
            return;
        }
    } else {
        let cur = json!({
            "viewMode": fv.view.id(),
            "sortBy": fv.sort.id(),
            "sortAsc": fv.asc,
            "groupBy": fv.group.as_ref().map(|g| g.id()).unwrap_or_else(|| "none".to_string()),
        });
        if m.get(&key) == Some(&cur) {
            return;
        }
        m.insert(key, cur);
        while m.len() > 1000 {
            let Some(first) = m.keys().next().cloned() else { break };
            m.remove(&first);
        }
    }
    set_json("folderViews", &Value::Object(m));
}

#[derive(Clone)]
pub struct Favorite {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

pub fn favorites() -> Vec<Favorite> {
    let Some(Value::Array(list)) = json("favorites") else { return Vec::new() };
    list.iter()
        .filter_map(|v| {
            let path = v.get("path")?.as_str()?.to_string();
            let name = v.get("name").and_then(|n| n.as_str()).map(str::to_string).unwrap_or_else(|| path.rsplit('\\').next().unwrap_or(&path).to_string());
            Some(Favorite { name, path, is_dir: v.get("isDir").and_then(|b| b.as_bool()).unwrap_or(false) })
        })
        .collect()
}

/// Last Quick access list from the shell (label, path), so a new window shows it without the
/// ~25 ms shell enumeration; the live list replaces it as soon as the window is active.
pub fn qa_cache() -> Option<Vec<(String, String)>> {
    let Some(Value::Array(list)) = json("quickAccessCache") else { return None };
    let items: Vec<(String, String)> = list
        .iter()
        .filter_map(|v| {
            let pair = v.as_array()?;
            Some((pair.first()?.as_str()?.to_string(), pair.get(1)?.as_str()?.to_string()))
        })
        .collect();
    (!items.is_empty()).then_some(items)
}

pub fn save_qa_cache(items: &[(String, String)]) {
    if items.is_empty() {
        return;
    }
    set_json("quickAccessCache", &Value::Array(items.iter().map(|(l, p)| json!([l, p])).collect()));
}

/// Navigation-pane order of the pinned Quick access folders (drag to reorder), kept per path.
pub fn apply_qa_order(items: Vec<(String, String)>) -> Vec<(String, String)> {
    let Some(Value::Array(order)) = json("quickAccessOrder") else { return items };
    let order: Vec<String> = order.iter().filter_map(|v| v.as_str().map(str::to_lowercase)).collect();
    let rank = |p: &str| order.iter().position(|o| *o == p.to_lowercase()).unwrap_or(usize::MAX);
    let mut items = items;
    items.sort_by_key(|(_, p)| rank(p));
    items
}

pub fn save_qa_order(items: &[(String, String)]) {
    set_json("quickAccessOrder", &Value::Array(items.iter().map(|(_, p)| Value::String(p.clone())).collect()));
}

pub fn remove_favorite(path: &str) {
    let Some(Value::Array(list)) = json("favorites") else { return };
    let kept: Vec<Value> = list.into_iter().filter(|v| v.get("path").and_then(|p| p.as_str()) != Some(path)).collect();
    set_json("favorites", &Value::Array(kept));
}

impl Explorer {
    pub(super) fn pref_values(&self) -> HashMap<&'static str, String> {
        let mut v: HashMap<&'static str, String> = HashMap::new();
        v.insert("showNavPane", self.show_nav.to_string());
        v.insert("compactView", self.compact.to_string());
        v.insert("showCheckboxes", self.show_checkboxes.to_string());
        v.insert("showExtensions", self.show_extensions.to_string());
        v.insert("showHidden", self.show_hidden.to_string());
        v.insert("detailsOpen", self.pane.is_some().to_string());
        if let Some(p) = self.pane {
            v.insert("rightPaneMode", if p == PaneMode::Preview { "preview" } else { "details" }.to_string());
        }
        v.insert("drivesCollapsed", self.drives_collapsed.to_string());
        v.insert("qaCollapsed", self.qa_collapsed.to_string());
        v.insert("favCollapsed", self.fav_collapsed.to_string());
        v.insert("recentCollapsed", self.recent_collapsed.to_string());
        v.insert("navShowLibraries", self.nav_show_libraries.to_string());
        v.insert("navShowAllFolders", self.nav_show_all.to_string());
        v.insert("navExpandToCurrentFolder", self.nav_expand_current.to_string());
        v.insert("sidebarWidth", (self.sidebar_w.round() as i64).to_string());
        v
    }

    /// Writes only values this window changed, so windows never overwrite each other's settings.
    pub(super) fn persist(&mut self) {
        for (k, val) in self.pref_values() {
            if self.persisted.get(k) != Some(&val) {
                set_raw(k, val.clone());
                self.persisted.insert(k, val);
            }
        }
        if self.col_widths != self.saved_widths {
            save_col_widths(&self.col_widths);
            self.saved_widths = self.col_widths.clone();
        }
        if self.saved_columns.get(self.col_kind) != Some(&self.columns) {
            save_column_order(self.col_kind, &self.columns);
            self.saved_columns.insert(self.col_kind, self.columns.clone());
        }
        let tab = self.tab();
        if tab.search.is_none() && tab.view_for == tab.path && !matches!(tab.path.as_str(), HOME | THIS_PC) {
            let fv = FolderView { view: tab.view, sort: tab.sort.clone(), asc: tab.asc, group: tab.group_by.clone() };
            save_folder_view(&tab.path, &self.places.known.downloads, &fv);
        }
    }

    pub(super) fn sync_columns(&mut self) {
        let kind = if self.tab().path == RECYCLE_BIN { "recycle" } else { "folder" };
        if kind == self.col_kind {
            return;
        }
        let old = std::mem::take(&mut self.columns);
        self.column_sets.insert(self.col_kind, old);
        self.columns = self.column_sets.remove(kind).unwrap_or_else(|| if kind == "recycle" { BIN_DEFAULT_COLUMNS.to_vec() } else { DEFAULT_COLUMNS.to_vec() });
        self.col_kind = kind;
        let cols = self.sort_candidates();
        let tab = self.tab_mut();
        if !cols.contains(&tab.sort) {
            tab.sort = ColId::Name;
            tab.asc = true;
        }
        if tab.group_by.as_ref().is_some_and(|g| !cols.contains(g)) {
            tab.group_by = None;
        }
    }
}

/// Files opened through File Rexplorer, newest first: (path, ms since the Unix epoch). Home's
/// Recent shows these too, so it works even when Windows keeps no recent-files history.
pub fn recent_files() -> Vec<(String, i64)> {
    match json("recentFiles") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| Some((v.get(0)?.as_str()?.to_string(), v.get(1)?.as_i64()?))).collect(),
        _ => Vec::new(),
    }
}

fn add_recent(path: &str) {
    if super::picker::active() || !std::path::Path::new(path).is_file() {
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    let mut list = recent_files();
    list.retain(|(p, _)| !p.eq_ignore_ascii_case(path));
    list.insert(0, (path.to_string(), now));
    list.truncate(500);
    let v = Value::Array(list.into_iter().map(|(p, t)| Value::Array(vec![Value::String(p), Value::from(t)])).collect());
    set_json("recentFiles", &v);
}

/// Opens a file / folder with its default program and remembers files for Home > Recent.
pub fn open_and_remember(path: &str) -> Result<(), String> {
    let r = crate::win32::shell::open_path(path);
    if r.is_ok() {
        add_recent(path);
    }
    r
}

pub fn remove_recent(path: &str) {
    let mut list = recent_files();
    list.retain(|(p, _)| !p.eq_ignore_ascii_case(path));
    let v = Value::Array(list.into_iter().map(|(p, t)| Value::Array(vec![Value::String(p), Value::from(t)])).collect());
    set_json("recentFiles", &v);
}

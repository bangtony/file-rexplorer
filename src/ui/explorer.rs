use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    actions, div, prelude::*, px, App, Context, Entity, FocusHandle, Focusable, KeyBinding, MouseButton, MouseDownEvent,
    NavigationDirection, Rgba, Window,
};

use super::menu::{BoundsMap, OpenMenu};
use super::model::{parent_of, ColId, Entry, PropCache, TabState, VItem, DEFAULT_COLUMNS};
use super::anim::NavAnim;
use super::places::{Places, GALLERY, HOME, RECYCLE_BIN, THIS_PC};
use super::model::ViewMode;
use super::text_input::{InputEvent, TextInput};
use super::theme;

actions!(
    explorer,
    [
        GoBack,
        GoForward,
        GoUp,
        Refresh,
        FocusAddress,
        FocusSearch,
        SelectAll,
        OpenSelected,
        NewTab,
        CloseTab,
        NextTab,
        PrevTab,
        NewWindow,
        CloseMenu,
        TogglePreview,
        ToggleDetails,
        CopyFiles,
        CutFiles,
        PasteFiles,
        CopyPathAction,
        DeleteFiles,
        DeleteForever,
        ViewXLarge,
        ViewLarge,
        ViewMedium,
        ViewSmall,
        ViewList,
        ViewDetails,
        ViewTiles,
        ViewContent,
        ShowProperties,
        ContextMenuKey,
        RenameAction,
        UndoAction,
        RedoAction,
        NewFolder,
        ReopenTab,
        QuitApp,
        CycleFocus,
        Fullscreen,
        OpenInNewTab,
        OpenInNewWindow,
        FitColumns,
        Tab1,
        Tab2,
        Tab3,
        Tab4,
        Tab5,
        Tab6,
        Tab7,
        Tab8,
        Tab9,
    ]
);

pub fn bind_keys(cx: &mut App) {
    let c = Some("Explorer");
    cx.bind_keys([
        KeyBinding::new("alt-left", GoBack, c),
        KeyBinding::new("backspace", GoBack, c),
        KeyBinding::new("alt-right", GoForward, c),
        KeyBinding::new("alt-up", GoUp, c),
        KeyBinding::new("f5", Refresh, c),
        KeyBinding::new("ctrl-r", Refresh, c),
        KeyBinding::new("alt-d", FocusAddress, c),
        KeyBinding::new("ctrl-l", FocusAddress, c),
        KeyBinding::new("f4", FocusAddress, c),
        KeyBinding::new("ctrl-e", FocusSearch, c),
        KeyBinding::new("ctrl-f", FocusSearch, c),
        KeyBinding::new("f3", FocusSearch, c),
        KeyBinding::new("ctrl-a", SelectAll, c),
        KeyBinding::new("enter", OpenSelected, c),
        KeyBinding::new("ctrl-t", NewTab, c),
        KeyBinding::new("ctrl-w", CloseTab, c),
        KeyBinding::new("ctrl-tab", NextTab, c),
        KeyBinding::new("ctrl-shift-tab", PrevTab, c),
        KeyBinding::new("ctrl-n", NewWindow, c),
        KeyBinding::new("escape", CloseMenu, c),
        KeyBinding::new("f2", RenameAction, c),
        KeyBinding::new("ctrl-z", UndoAction, c),
        KeyBinding::new("ctrl-y", RedoAction, c),
        KeyBinding::new("ctrl-shift-n", NewFolder, c),
        KeyBinding::new("ctrl-shift-t", ReopenTab, c),
        KeyBinding::new("ctrl-pageup", PrevTab, c),
        KeyBinding::new("ctrl-pagedown", NextTab, c),
        KeyBinding::new("ctrl-q", QuitApp, c),
        KeyBinding::new("f6", CycleFocus, c),
        KeyBinding::new("f11", Fullscreen, c),
        KeyBinding::new("ctrl-enter", OpenInNewTab, c),
        KeyBinding::new("shift-enter", OpenInNewWindow, c),
        KeyBinding::new("ctrl-+", FitColumns, c),
        KeyBinding::new("ctrl-shift-=", FitColumns, c),
        KeyBinding::new("ctrl-1", Tab1, c),
        KeyBinding::new("ctrl-2", Tab2, c),
        KeyBinding::new("ctrl-3", Tab3, c),
        KeyBinding::new("ctrl-4", Tab4, c),
        KeyBinding::new("ctrl-5", Tab5, c),
        KeyBinding::new("ctrl-6", Tab6, c),
        KeyBinding::new("ctrl-7", Tab7, c),
        KeyBinding::new("ctrl-8", Tab8, c),
        KeyBinding::new("ctrl-9", Tab9, c),
        KeyBinding::new("alt-p", TogglePreview, c),
        KeyBinding::new("alt-shift-p", ToggleDetails, c),
        KeyBinding::new("ctrl-c", CopyFiles, c),
        KeyBinding::new("ctrl-insert", CopyFiles, c),
        KeyBinding::new("ctrl-x", CutFiles, c),
        KeyBinding::new("ctrl-v", PasteFiles, c),
        KeyBinding::new("shift-insert", PasteFiles, c),
        KeyBinding::new("ctrl-shift-c", CopyPathAction, c),
        KeyBinding::new("delete", DeleteFiles, c),
        KeyBinding::new("ctrl-d", DeleteFiles, c),
        KeyBinding::new("shift-delete", DeleteForever, c),
        KeyBinding::new("ctrl-shift-1", ViewXLarge, c),
        KeyBinding::new("ctrl-shift-2", ViewLarge, c),
        KeyBinding::new("ctrl-shift-3", ViewMedium, c),
        KeyBinding::new("ctrl-shift-4", ViewSmall, c),
        KeyBinding::new("ctrl-shift-5", ViewList, c),
        KeyBinding::new("ctrl-shift-6", ViewDetails, c),
        KeyBinding::new("ctrl-shift-7", ViewTiles, c),
        KeyBinding::new("ctrl-shift-8", ViewContent, c),
        KeyBinding::new("alt-enter", ShowProperties, c),
        KeyBinding::new("shift-f10", ContextMenuKey, c),
        KeyBinding::new("menu", ContextMenuKey, c),
    ]);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaneMode {
    Details,
    Preview,
}

/// (selection accent, foreground accent): the foreground one is AccentLight2 on dark, AccentDark1 on light, like Windows.
pub(super) fn accent_pair(p: &crate::win32::mica::WindowsAccentPalette) -> (Rgba, Rgba) {
    let hex = |c: (u8, u8, u8)| gpui::rgb(((c.0 as u32) << 16) | ((c.1 as u32) << 8) | c.2 as u32);
    (hex(p.base), if super::theme::is_light() { hex(p.dark) } else { hex(p.light) })
}

pub struct Explorer {
    pub(super) tabs: Vec<TabState>,
    pub(super) active: usize,
    next_id: usize,
    pub(super) places: Rc<Places>,
    pub(super) hwnd: isize,
    synced: Option<String>,
    pub(super) focus: FocusHandle,
    pub(super) address: Entity<TextInput>,
    pub(super) address_editing: bool,
    /// Address bar suggestions while typing a path (subfolders matching the last part).
    pub(super) addr_suggest: Vec<String>,
    pub(super) addr_sel: Option<usize>,
    pub(super) addr_suggest_gen: usize,
    pub(super) addr_scroll: gpui::ScrollHandle,
    /// Suggestion list scrollbar: (content height, visible height, thumb height) from the last
    /// frame, and a thumb drag (pointer y, scroll offset) in progress.
    pub(super) addr_scroll_metrics: (f32, f32, f32),
    pub(super) addr_thumb_drag: Option<(f32, f32)>,
    pub(super) viewport_h: f32,
    pub(super) search: Entity<TextInput>,
    pub(super) sidebar_w: f32,
    pub(super) expanded: HashSet<String>,
    pub(super) tree: HashMap<String, Vec<(String, String)>>,
    pub(super) col_widths: HashMap<ColId, f32>,
    pub(super) columns: Vec<ColId>,
    pub(super) col_labels: HashMap<String, String>,
    pub(super) prop_columns: Option<Vec<crate::win32::columns::PropertyColumn>>,
    pub(super) props: PropCache,
    pub(super) props_pending: HashSet<String>,
    pub(super) col_drag: Option<(ColId, f32, f32)>,
    pub(super) menu: Option<OpenMenu>,
    pub(super) menu_generation: usize,
    pub(super) menu_closing: Option<super::menu::ClosingMenu>,
    pub(super) menu_render_closing: bool,
    pub(super) bounds: BoundsMap,
    pub(super) pane: Option<PaneMode>,
    pub(super) pane_closing: Option<PaneMode>,
    pub(super) pane_generation: usize,
    /// When the pane's current slide animation started (the list scrollbar follows it).
    pub(super) pane_slide_at: Option<std::time::Instant>,
    pub(super) pane_key: String,
    pub(super) pane_morph: usize,
    pub(super) pane_extra: HashMap<String, Vec<(String, String)>>,
    pub(super) pane_extra_pending: HashSet<String>,
    pub(super) preview_text: HashMap<String, Option<String>>,
    pub(super) show_nav: bool,
    pub(super) show_checkboxes: bool,
    pub(super) cut_paths: HashSet<String>,
    pub(super) clipboard_has_files: bool,
    pub(super) shell_new: Vec<crate::win32::context_menu::ShellNewItem>,
    pub(super) toast: Option<gpui::SharedString>,
    pub(super) toast_generation: usize,
    pub(super) dialog: Option<super::dialog::Dialog>,
    pub(super) dialog_focus: FocusHandle,
    pub(super) dialog_generation: usize,
    /// A closed dialog playing its fade-out (drawn behind an input-blocking cover).
    pub(super) dialog_closing: Option<super::dialog::Dialog>,
    /// Running copy / move (see `transfer.rs`) and the ones waiting behind it.
    pub(super) transfer: Option<super::transfer::Transfer>,
    pub(super) transfer_queue: std::collections::VecDeque<(Vec<String>, String, super::transfer::Mode)>,
    pub(super) transfer_generation: usize,
    /// Focus the dialog / the window on the next render (set where no `Window` is at hand).
    pub(super) focus_dialog: bool,
    pub(super) focus_main: bool,
    pub(super) pending_rename: Option<String>,
    /// Selected and scrolled into view once the first folder has loaded ("/select,<path>").
    pending_reveal: Option<String>,
    /// Selected once the active folder has reloaded (items a copy / move just placed there).
    pub(super) pending_select: Vec<String>,
    pub(super) rename_on_render: Option<String>,
    pub(super) rename: Option<super::interact::Rename>,
    /// Undo history (newest last), like Explorer's Ctrl+Z.
    pub(super) undo_stack: Vec<super::interact::Undo>,
    pub(super) redo_stack: Option<super::interact::Redo>,
    pub(super) drag_pending: Option<(gpui::Point<gpui::Pixels>, Vec<String>)>,
    pub(super) marquee: Option<super::interact::Marquee>,
    pub(super) col_move: Option<super::interact::ColMove>,
    pub(super) suppress_header_click: bool,
    pub(super) nav_move: Option<super::sidebar::NavMove>,
    pub(super) suppress_nav_click: bool,
    /// Open / Save / Select Folder dialog mode (`--pick`).
    pub(super) picker: Option<super::picker::Picker>,
    pub(super) tip: Option<super::interact::Tip>,
    pub(super) tip_generation: usize,
    pub(super) tip_cache: HashMap<String, String>,
    pub(super) type_jump: (String, std::time::Instant),
    pub(super) type_jump_latin: String,
    pub(super) last_ctrl_wheel: std::time::Instant,
    pub(super) closed_tabs: Vec<String>,
    pub(super) tab_drop_timer: Option<(usize, usize)>,
    pub(super) f6_index: usize,
    pub(super) accent: Rgba,
    pub(super) accent_light: Rgba,
    pub(super) compact: bool,
    pub(super) show_hidden: bool,
    pub(super) show_extensions: bool,
    load_counter: u64,
    pub(super) splitter_drag: Option<(f32, f32)>,
    pub(super) thumb_drag: Option<(f32, f32)>,
    watcher: Option<(String, notify::RecommendedWatcher)>,
    pub(super) col_kind: &'static str,
    pub(super) column_sets: HashMap<&'static str, Vec<ColId>>,
    pub(super) saved_columns: HashMap<&'static str, Vec<ColId>>,
    pub(super) saved_widths: HashMap<ColId, f32>,
    pub(super) persisted: HashMap<&'static str, String>,
    nav_seq: u64,
    pub(super) viewport_w: f32,
    search_seq: u64,
    pub(super) spin_seq: usize,
    pub(super) anim_first: usize,
    pub(super) tree_anim: Option<(String, u64)>,
    pub(super) tree_seq: u64,
    pub(super) arrow_hold: Option<u64>,
    pub(super) arrow_seq: u64,
    pub(super) nav_show_libraries: bool,
    pub(super) nav_show_all: bool,
    pub(super) nav_expand_current: bool,
    pub(super) nav_expanded_for: String,
    pub(super) nav_scroll: gpui::ScrollHandle,
    pub(super) nav_reveal: bool,
    pub(super) sb_hover: bool,
    pub(super) sb_fade: u64,
    pub(super) sb_hdr: f32,
    pub(super) chev_toggle: Option<(String, u64)>,
    pub(super) underlines: HashMap<&'static str, (bool, u64)>,
    applied_light: Option<bool>,
    pub(super) tab_enter: Option<(usize, u64)>,
    pub(super) closing_tabs: HashSet<usize>,
    pub(super) drives_collapsed: bool,
    pub(super) qa_collapsed: bool,
    pub(super) fav_collapsed: bool,
    pub(super) recent_collapsed: bool,
    /// WSL has a distribution: show Linux in the navigation pane.
    pub(super) has_linux: bool,
    /// Dragging a tab: (tab id, press position, moved far enough to count as a drag, outside
    /// the tab strip = tear off into a new window on release).
    pub(super) tab_drag: Option<(usize, gpui::Point<gpui::Pixels>, bool, bool)>,
    /// A tab to move into a new window on the next render (needs the `Window` to close it here).
    pub(super) tear_off: Option<usize>,
    /// Home's Recent files (loaded whenever Home loads).
    pub(super) recent: Vec<crate::win32::recent::RecentItem>,
    /// The selected Recent row (Home).
    pub(super) recent_sel: Option<usize>,
    /// Home / This PC page scrolling and its scrollbar drag (pointer y, offset).
    pub(super) dash_scroll: gpui::ScrollHandle,
    pub(super) dash_thumb_drag: Option<(f32, f32)>,
    pub(super) favorites: Vec<super::prefs::Favorite>,
    pub(super) last_qa_sync: Option<std::time::Instant>,
    pub(super) layout_key: Option<(usize, u64, usize, ViewMode, Option<ColId>, usize, usize)>,
    /// Bumped whenever the virtual list's items change, so their height hints are re-applied.
    pub(super) layout_epoch: u64,
    pub(super) list_hint: Rc<std::cell::Cell<Option<(usize, u64, i32, usize, i32)>>>,
}

impl Drop for Explorer {
    fn drop(&mut self) {
        crate::win32::icons::cleanup_window_preview_icon(self.hwnd);
    }
}

impl Explorer {
    pub fn new(path: String, places: Rc<Places>, hwnd: isize, window: &mut Window, cx: &mut Context<Self>) -> Explorer {
        let palette = crate::win32::mica::get_windows_accent_palette();
        let (accent, accent_light) = accent_pair(&palette);
        let selection = gpui::Hsla::from(accent);
        let address = cx.new(|cx| TextInput::new("", theme::c(0xd0d0d0).into(), selection, cx));
        let search = cx.new(|cx| TextInput::new("", theme::c(0xd0d0d0).into(), selection, cx));
        cx.subscribe_in(&address, window, |this, _, event: &InputEvent, window, cx| match event {
            InputEvent::Submit => {
                let text = this.address.read(cx).text().to_string();
                this.address_editing = false;
                this.clear_address_suggestions();
                window.focus(&this.focus, cx);
                this.submit_address(text, cx);
            }
            InputEvent::Cancel => {
                this.address_editing = false;
                this.clear_address_suggestions();
                window.focus(&this.focus, cx);
                cx.notify();
            }
            InputEvent::Changed => {
                this.update_address_suggestions(cx);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&search, window, |this, _, event: &InputEvent, window, cx| {
            match event {
                InputEvent::Cancel => {
                    window.focus(&this.focus, cx);
                }
                InputEvent::Changed => this.search_changed(cx),
                InputEvent::Submit => {}
            }
            cx.notify();
        })
        .detach();
        cx.observe_global::<super::update::Updater>(|_, cx| cx.notify()).detach();
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.on_activated(cx);
            }
        })
        .detach();
        let focus = cx.focus_handle();
        let address_focus = address.read(cx).focus_handle(cx);
        cx.on_blur(&address_focus, window, |this, _, cx| {
            if this.address_editing {
                this.address_editing = false;
                this.clear_address_suggestions();
                cx.notify();
            }
        })
        .detach();
        window.focus(&focus, cx);
        let col_widths = super::prefs::col_widths();
        let folder_cols = super::prefs::column_order("folder").unwrap_or_else(|| DEFAULT_COLUMNS.to_vec());
        let bin_cols = super::prefs::column_order("recycle").unwrap_or_else(|| super::model::BIN_DEFAULT_COLUMNS.to_vec());
        let pane = if super::prefs::bool("detailsOpen", false) {
            Some(if super::prefs::raw("rightPaneMode").as_deref() == Some("preview") { PaneMode::Preview } else { PaneMode::Details })
        } else {
            None
        };
        let sidebar_w = super::prefs::raw("sidebarWidth").and_then(|v| v.parse::<f32>().ok()).unwrap_or(167.0).clamp(135.0, 420.0);
        let mut explorer = Explorer {
            tabs: vec![TabState::new(0, path)],
            active: 0,
            next_id: 1,
            places,
            hwnd,
            synced: None,
            focus,
            address,
            address_editing: false,
            addr_suggest: Vec::new(),
            addr_sel: None,
            addr_suggest_gen: 0,
            addr_scroll: gpui::ScrollHandle::new(),
            addr_scroll_metrics: (0., 0., 0.),
            addr_thumb_drag: None,
            viewport_h: 760.0,
            search,
            sidebar_w,
            expanded: HashSet::new(),
            tree: HashMap::new(),
            saved_widths: col_widths.clone(),
            col_widths,
            columns: folder_cols.clone(),
            col_labels: HashMap::new(),
            prop_columns: None,
            props: PropCache::new(),
            props_pending: HashSet::new(),
            col_drag: None,
            menu: None,
            menu_generation: 0,
            menu_closing: None,
            menu_render_closing: false,
            bounds: Default::default(),
            pane,
            pane_closing: None,
            pane_generation: 0,
            pane_slide_at: None,
            pane_key: String::new(),
            pane_morph: 0,
            pane_extra: HashMap::new(),
            pane_extra_pending: HashSet::new(),
            preview_text: HashMap::new(),
            show_nav: super::prefs::bool("showNavPane", true),
            show_checkboxes: super::prefs::bool("showCheckboxes", false),
            cut_paths: HashSet::new(),
            clipboard_has_files: false,
            shell_new: Vec::new(),
            toast: None,
            toast_generation: 0,
            dialog: None,
            dialog_focus: cx.focus_handle(),
            dialog_generation: 0,
            dialog_closing: None,
            transfer: None,
            transfer_queue: Default::default(),
            transfer_generation: 0,
            focus_dialog: false,
            focus_main: false,
            pending_rename: None,
            pending_reveal: super::take_next_select(),
            pending_select: Vec::new(),
            rename_on_render: None,
            rename: None,
            undo_stack: Vec::new(),
            redo_stack: None,
            drag_pending: None,
            marquee: None,
            col_move: None,
            suppress_header_click: false,
            nav_move: None,
            suppress_nav_click: false,
            picker: None,
            tip: None,
            tip_generation: 0,
            tip_cache: HashMap::new(),
            type_jump: (String::new(), std::time::Instant::now()),
            type_jump_latin: String::new(),
            last_ctrl_wheel: std::time::Instant::now(),
            closed_tabs: Vec::new(),
            tab_drop_timer: None,
            f6_index: 0,
            accent,
            accent_light,
            compact: super::prefs::bool("compactView", true),
            show_hidden: super::prefs::bool("showHidden", crate::win32::fs::windows_show_hidden()),
            show_extensions: super::prefs::bool("showExtensions", true),
            load_counter: 0,
            splitter_drag: None,
            thumb_drag: None,
            watcher: None,
            col_kind: "folder",
            column_sets: HashMap::from([("recycle", bin_cols.clone())]),
            saved_columns: HashMap::from([("folder", folder_cols), ("recycle", bin_cols)]),
            persisted: HashMap::new(),
            nav_seq: 0,
            viewport_w: 1220.0,
            search_seq: 0,
            spin_seq: 0,
            anim_first: 0,
            tree_anim: None,
            tree_seq: 0,
            arrow_hold: None,
            arrow_seq: 0,
            nav_show_libraries: super::prefs::bool("navShowLibraries", false),
            nav_show_all: super::prefs::bool("navShowAllFolders", false),
            nav_expand_current: super::prefs::bool("navExpandToCurrentFolder", false),
            nav_expanded_for: String::new(),
            nav_scroll: gpui::ScrollHandle::new(),
            nav_reveal: false,
            sb_hover: false,
            sb_fade: 0,
            sb_hdr: 0.0,
            chev_toggle: None,
            underlines: HashMap::new(),
            applied_light: None,
            tab_enter: None,
            closing_tabs: HashSet::new(),
            drives_collapsed: super::prefs::bool("drivesCollapsed", false),
            qa_collapsed: super::prefs::bool("qaCollapsed", false),
            fav_collapsed: super::prefs::bool("favCollapsed", false),
            recent_collapsed: super::prefs::bool("recentCollapsed", false),
            has_linux: super::places::has_linux(),
            tab_drag: None,
            tear_off: None,
            recent: Vec::new(),
            recent_sel: None,
            dash_scroll: gpui::ScrollHandle::new(),
            dash_thumb_drag: None,
            favorites: super::prefs::favorites(),
            last_qa_sync: Some(std::time::Instant::now()),
            layout_key: None,
            layout_epoch: 0,
            list_hint: Default::default(),
        };
        explorer.persisted = explorer.pref_values();
        explorer.set_nav_anim(NavAnim::In);
        explorer.load(0, cx);
        explorer
    }

    pub(super) fn tab(&self) -> &TabState {
        &self.tabs[self.active]
    }

    pub(super) fn tab_mut(&mut self) -> &mut TabState {
        &mut self.tabs[self.active]
    }

    fn root_mouse_move(&mut self, e: &gpui::MouseMoveEvent, cx: &mut Context<Self>) {
        let this = self;
        if let Some((start_x, start_w)) = this.splitter_drag {
            this.sidebar_w = (start_w + f32::from(e.position.x) - start_x).clamp(135.0, 420.0);
            cx.notify();
        }
        if this.thumb_drag.is_some() {
            this.drag_thumb(f32::from(e.position.y), cx);
        }
        if let Some((col, start_x, start_w)) = this.col_drag.clone() {
            let w = (start_w + f32::from(e.position.x) - start_x).clamp(col.min_width(), 900.0);
            this.col_widths.insert(col, w);
            this.relayout();
            cx.notify();
        }
        if this.drag_pending.is_some() {
            this.drag_move(e, cx);
        }
        if this.marquee.is_some() {
            this.marquee_move(e, cx);
        }
        if this.tab_drag.is_some() {
            this.tab_drag_move(e, cx);
        }
        if let Some((start_y, start_off)) = this.dash_thumb_drag {
            let view = f32::from(this.dash_scroll.bounds().size.height);
            let max = f32::from(this.dash_scroll.max_offset().y);
            let thumb = (view * view / (view + max)).max(28.);
            let ratio = if view > thumb { max / (view - 4. - thumb) } else { 0. };
            let off = (start_off + (f32::from(e.position.y) - start_y) * ratio).clamp(0., max);
            this.dash_scroll.set_offset(gpui::point(px(0.), px(-off)));
            cx.notify();
        }
        if let Some((start_y, start_off)) = this.addr_thumb_drag {
            let (content, visible, thumb) = this.addr_scroll_metrics;
            let track = (visible - thumb).max(1.);
            let max = (content - visible).max(0.);
            let off = (start_off + (f32::from(e.position.y) - start_y) * max / track).clamp(0., max);
            this.addr_scroll.set_offset(gpui::point(px(0.), px(-off)));
            cx.notify();
        }
        if this.nav_move.is_some() {
            if e.dragging() {
                this.nav_move_update(f32::from(e.position.y), cx);
            } else {
                this.nav_move = None;
                cx.notify();
            }
        }
        if this.col_move.is_some() {
            if e.dragging() {
                this.col_move_update(f32::from(e.position.x), cx);
            } else {
                this.col_move = None;
                cx.notify();
            }
        }
    }

    fn root_mouse_up(&mut self, cx: &mut Context<Self>) {
        let this = self;
        this.splitter_drag = None;
        this.arrow_hold = None;
        this.col_drag = None;
        this.drag_pending = None;
        this.addr_thumb_drag = None;
        if this.dash_thumb_drag.take().is_some() {
            cx.notify();
        }
        if let Some((id, _, true, true)) = this.tab_drag.take() {
            this.tear_off = Some(id);
            cx.notify();
        }
        if this.col_move_finish(cx) {
            this.suppress_header_click = true;
        }
        if this.nav_move_finish(cx) {
            this.suppress_nav_click = true;
        }
        if this.marquee.take().is_some() {
            cx.notify();
        }
        if this.thumb_drag.take().is_some() {
            cx.notify();
        }
    }

    fn outside_drag_listener(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let inside = |p: gpui::Point<gpui::Pixels>, window: &Window| {
                    let size = window.viewport_size();
                    p.x >= px(0.) && p.y >= px(0.) && p.x < size.width && p.y < size.height
                };
                let e1 = entity.clone();
                window.on_mouse_event(move |e: &gpui::MouseMoveEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Bubble && !inside(e.position, window) {
                        let _ = e1.update(cx, |this, cx| this.root_mouse_move(e, cx));
                    }
                });
                let e2 = entity.clone();
                window.on_mouse_event(move |e: &gpui::MouseUpEvent, phase, window, cx| {
                    if phase == gpui::DispatchPhase::Bubble && e.button == MouseButton::Left && !inside(e.position, window) {
                        let _ = e2.update(cx, |this, cx| this.root_mouse_up(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    pub(super) fn row_height(&self) -> f32 {
        if self.compact { 22.0 } else { 30.0 }
    }

    pub(super) fn load(&mut self, index: usize, cx: &mut Context<Self>) {
        self.load_counter += 1;
        let generation = self.load_counter;
        let downloads = self.places.known.downloads.clone();
        let tab = &mut self.tabs[index];
        tab.loading = true;
        tab.generation = generation;
        if tab.view_for != tab.path {
            let fv = super::prefs::folder_view(&tab.path, &downloads);
            tab.view = fv.view;
            tab.sort = fv.sort;
            tab.asc = fv.asc;
            tab.group_by = fv.group;
            tab.view_for = tab.path.clone();
        }
        let id = tab.id;
        let path = tab.path.clone();
        if path == HOME {
            // Files opened here, merged with Windows' own Recent (when it keeps one).
            let own = super::prefs::recent_files();
            let task = cx.background_executor().spawn(async move { crate::win32::recent::merged(own, 500) });
            cx.spawn(async move |this, cx| {
                let items = task.await;
                let _ = this.update(cx, |this, cx| {
                    this.recent = items;
                    cx.notify();
                });
            })
            .detach();
        }
        let show_hidden = self.show_hidden;
        let places = self.places.clone();
        if let Some(q) = self.tabs[index].search.clone() {
            let in_bin = path == RECYCLE_BIN;
            let root = if matches!(path.as_str(), HOME | GALLERY) { THIS_PC.to_string() } else { path.clone() };
            let task = cx.background_executor().spawn(async move {
                if in_bin {
                    let ql = q.to_lowercase();
                    crate::win32::recycle_bin::list_items().into_iter().filter(|e| e.name.to_lowercase().contains(&ql)).map(Entry::from).collect::<Vec<_>>()
                } else {
                    crate::win32::search::search_files(&root, &q, 400).into_iter().map(Entry::from).collect::<Vec<_>>()
                }
            });
            cx.spawn(async move |this, cx| {
                let result = task.await;
                let _ = this.update(cx, |this, cx| this.finish_load(id, generation, Ok(result), cx));
            })
            .detach();
            return;
        }
        if path == THIS_PC {
            let entries = places
                .drives
                .iter()
                .map(|d| Entry { name: d.name.clone(), path: d.path.clone(), is_dir: true, size: d.total, modified: 0, created: 0, file_type: d.kind.clone(), extension: String::new(), origin: String::new(), deleted: 0 })
                .collect();
            self.finish_load(id, generation, Ok(entries), cx);
            return;
        }
        if path == HOME {
            let items = places.quick_access.clone();
            let entries = items
                .into_iter()
                .map(|(label, p)| {
                    let p = places.normalize(&p);
                    Entry { name: label, path: p, is_dir: true, size: 0, modified: 0, created: 0, file_type: "File folder".into(), extension: String::new(), origin: String::new(), deleted: 0 }
                })
                .collect();
            self.finish_load(id, generation, Ok(entries), cx);
            return;
        }
        let task = if path == GALLERY {
            cx.background_executor().spawn(async move { Ok(crate::win32::fs::list_gallery_items().into_iter().map(Entry::from).collect::<Vec<_>>()) })
        } else if path == RECYCLE_BIN {
            cx.background_executor().spawn(async move { Ok(crate::win32::recycle_bin::list_items().into_iter().map(Entry::from).collect::<Vec<_>>()) })
        } else if path == super::places::NETWORK || path == super::places::LINUX {
            let shell = if path == super::places::NETWORK { super::places::NETWORK_SHELL } else { super::places::LINUX_SHELL };
            cx.background_executor().spawn(async move { crate::win32::recycle_bin::list_shell_folder(shell).map(|v| v.into_iter().map(Entry::from).collect::<Vec<_>>()) })
        } else {
            cx.background_executor().spawn(async move {
                // A computer on the network (`\\host`) has shares, not files: list it through the shell.
                crate::win32::fs::list_directory_fast(&path, show_hidden)
                    .or_else(|e| if path.starts_with("\\\\") { crate::win32::recycle_bin::list_shell_folder(&path) } else { Err(e) })
                    .map(|v| v.into_iter().map(Entry::from).collect::<Vec<_>>())
            })
        };
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| this.finish_load(id, generation, result, cx));
        })
        .detach();
    }

    fn finish_load(&mut self, id: usize, generation: u64, result: Result<Vec<Entry>, String>, cx: &mut Context<Self>) {
        crate::win32::instance::trace("folder-loaded");
        let props = std::mem::take(&mut self.props);
        let pending = self.pending_rename.take();
        let active_id = self.tab().id;
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            if tab.generation == generation {
                tab.loading = false;
                match result {
                    Ok(entries) => {
                        tab.all_entries = entries;
                        tab.error = None;
                    }
                    Err(e) => {
                        tab.all_entries.clear();
                        tab.error = Some(e);
                    }
                }
                tab.refilter(&props);
                let paths: HashSet<&str> = tab.entries.iter().map(|e| e.path.as_str()).collect();
                tab.selected.retain(|p| paths.contains(p.as_str()));
            }
        }
        self.props = props;
        if let Some((_, seq)) = self.tabs.iter().find(|t| t.id == id).and_then(|t| t.nav_anim) {
            self.schedule_anim_clear(seq, cx);
        }
        if id == active_id {
            self.relayout();
            let placed = std::mem::take(&mut self.pending_select);
            if !placed.is_empty() {
                let want: HashSet<String> = placed.iter().map(|p| p.to_lowercase()).collect();
                let hits: Vec<usize> = self.tab().entries.iter().enumerate().filter(|(_, e)| want.contains(&e.path.to_lowercase())).map(|(i, _)| i).collect();
                let paths: Vec<String> = hits.iter().map(|&i| self.tab().entries[i].path.clone()).collect();
                let tab = self.tab_mut();
                tab.selected = paths.into_iter().collect();
                if let Some(&ix) = hits.first() {
                    tab.cursor = Some(ix);
                    tab.anchor = Some(ix);
                    let pos = tab.layout.iter().position(|v| match v {
                        VItem::Row(i) => *i == ix,
                        VItem::Cards(a, b) => (*a..*b).contains(&ix),
                        VItem::Group(_) => false,
                    });
                    if let Some(pos) = pos {
                        tab.list.scroll_to(gpui::ListOffset { item_ix: pos.saturating_sub(4), offset_in_item: gpui::px(0.) });
                    }
                }
            }
            if let Some(want) = self.pending_reveal.take() {
                if let Some(ix) = self.tab().entries.iter().position(|e| e.path.eq_ignore_ascii_case(&want)) {
                    let path = self.tab().entries[ix].path.clone();
                    let tab = self.tab_mut();
                    tab.selected.clear();
                    tab.selected.insert(path);
                    tab.cursor = Some(ix);
                    tab.anchor = Some(ix);
                    // Rows not rendered yet count as 0 px, so scroll by item index (a few rows of
                    // context above), not by "reveal".
                    let pos = tab.layout.iter().position(|v| match v {
                        VItem::Row(i) => *i == ix,
                        VItem::Cards(a, b) => (*a..*b).contains(&ix),
                        VItem::Group(_) => false,
                    });
                    if let Some(pos) = pos {
                        tab.list.scroll_to(gpui::ListOffset { item_ix: pos.saturating_sub(4), offset_in_item: gpui::px(0.) });
                    }
                }
            }
            if let Some(path) = pending {
                if let Some(ix) = self.tab().entries.iter().position(|e| e.path == path) {
                    let tab = self.tab_mut();
                    tab.selected.clear();
                    tab.selected.insert(path);
                    tab.cursor = Some(ix);
                    tab.anchor = Some(ix);
                    self.reveal(ix);
                    self.rename_on_render = Some(self.tab().entries[ix].path.clone());
                }
            }
        }
        cx.notify();
    }

    pub(super) fn reveal(&mut self, entry_ix: usize) {
        let tab = self.tab();
        let pos = tab.layout.iter().position(|v| match v {
            VItem::Row(i) => *i == entry_ix,
            VItem::Cards(a, b) => (*a..*b).contains(&entry_ix),
            VItem::Group(_) => false,
        });
        if let Some(pos) = pos {
            tab.list.scroll_to_reveal_item(pos);
        }
    }

    pub(super) fn navigate(&mut self, path: String, cx: &mut Context<Self>) {
        let path = self.places.normalize(&path);
        if path.eq_ignore_ascii_case(&self.tab().path) {
            self.refresh(cx);
            return;
        }
        self.tab_mut().set_path(path, true);
        self.after_navigation(None, cx);
    }

    fn after_navigation(&mut self, select: Option<String>, cx: &mut Context<Self>) {
        self.after_navigation_dir(select, NavAnim::In, cx);
    }

    pub(super) fn set_nav_anim(&mut self, kind: NavAnim) {
        self.nav_seq += 1;
        let seq = self.nav_seq;
        self.tab_mut().nav_anim = Some((kind, seq));
    }

    fn after_navigation_dir(&mut self, select: Option<String>, kind: NavAnim, cx: &mut Context<Self>) {
        self.address_editing = false;
        self.set_nav_anim(kind);
        let index = self.active;
        self.after_navigation_load(select, index, cx);
    }

    /// Theme switched (Options, any window): repaint the DWM frame, menus, accent and inputs of this window.
    fn sync_theme(&mut self, cx: &mut Context<Self>) {
        let light = super::theme::is_light();
        if self.applied_light == Some(light) {
            return;
        }
        let first = self.applied_light.is_none();
        self.applied_light = Some(light);
        if !first {
            crate::win32::mica::set_window_dark(self.hwnd, !light);
            crate::win32::mica::set_menu_theme(!light);
            (self.accent, self.accent_light) = accent_pair(&crate::win32::mica::get_windows_accent_palette());
        }
        let ph: gpui::Hsla = super::theme::c(0xd0d0d0).into();
        self.address.update(cx, |t, _| t.placeholder_color = ph);
        self.search.update(cx, |t, _| t.placeholder_color = ph);
    }

    /// Window focus: what 0.1.0 refreshed on `focus` (bin, clipboard, accent, Quick access + Jump List).
    fn on_activated(&mut self, cx: &mut Context<Self>) {
        self.check_recycle_bin(cx);
        // "Use system setting": pick up a Windows light/dark switch when the user comes back.
        let light = super::theme::resolve(super::prefs::raw("theme").as_deref());
        if light != super::theme::is_light() {
            super::theme::set_light(light);
            cx.refresh_windows();
        }
        if self.tab().path == RECYCLE_BIN && self.tab().search.is_none() {
            self.refresh(cx);
        }
        let mut changed = false;
        let has_files = crate::win32::shell::clipboard_get_files().map(|(p, _)| !p.is_empty()).unwrap_or(false);
        if self.clipboard_has_files != has_files {
            self.clipboard_has_files = has_files;
            changed = true;
        }
        let palette = crate::win32::mica::get_windows_accent_palette();
        let (accent, accent_light) = accent_pair(&palette);
        if self.accent != accent || self.accent_light != accent_light {
            self.accent = accent;
            self.accent_light = accent_light;
            changed = true;
        }
        let due = self.last_qa_sync.map_or(true, |t| t.elapsed() >= std::time::Duration::from_secs(30));
        if due {
            self.last_qa_sync = Some(std::time::Instant::now());
            let task = cx.background_executor().spawn(async move { crate::win32::context_menu::get_quick_access_items() });
            cx.spawn(async move |this, cx| {
                let items = task.await;
                let _ = this.update(cx, |this, cx| {
                    if !super::picker::active() {
                        super::sync_jumplist(items.clone());
                    }
                    if items.is_empty() {
                        return;
                    }
                    let live: Vec<(String, String)> = items.into_iter().map(|q| (q.label, q.path)).collect();
                    super::prefs::save_qa_cache(&live);
                    let fresh = super::prefs::apply_qa_order(live);
                    if fresh != this.places.quick_access {
                        this.places = Rc::new(this.places.with_quick_access(fresh));
                        if this.tab().path == HOME && this.tab().search.is_none() {
                            this.refresh(cx);
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        if changed {
            cx.notify();
        }
    }

    pub(super) fn search_changed(&mut self, cx: &mut Context<Self>) {
        let q = self.search.read(cx).text().trim().to_string();
        self.search_seq += 1;
        let seq = self.search_seq;
        if q.is_empty() {
            if self.tab().search.is_some() {
                self.tab_mut().search = None;
                let index = self.active;
                self.load(index, cx);
            }
            return;
        }
        let tab_id = self.tab().id;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(220)).await;
            let _ = this.update(cx, |this, cx| {
                if this.search_seq != seq {
                    return;
                }
                let Some(index) = this.tabs.iter().position(|t| t.id == tab_id) else { return };
                let tab = &mut this.tabs[index];
                tab.search = Some(q);
                tab.all_entries.clear();
                tab.entries.clear();
                tab.selected.clear();
                tab.anchor = None;
                tab.cursor = None;
                tab.list.reset(0);
                tab.layout.clear();
                this.load(index, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn clear_search(&mut self, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.set_text("", false, cx));
        self.search_seq += 1;
        if self.tab().search.is_some() {
            self.tab_mut().search = None;
            let index = self.active;
            self.load(index, cx);
        }
        cx.notify();
    }

    /// Remember which chevron was just toggled so only that one animates its rotation.
    pub(super) fn toggled_chevron(&mut self, key: String) {
        self.nav_seq += 1;
        self.chev_toggle = Some((key, self.nav_seq));
    }

    pub(super) fn chevron_anim(&self, key: &str) -> Option<u64> {
        self.chev_toggle.as_ref().filter(|(k, _)| k == key).map(|(_, s)| *s)
    }

    pub(super) fn schedule_anim_clear(&mut self, seq: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(800)).await;
            let _ = this.update(cx, |this, cx| {
                for t in this.tabs.iter_mut() {
                    if t.nav_anim.is_some_and(|a| a.1 == seq) {
                        t.nav_anim = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn after_navigation_load(&mut self, select: Option<String>, index: usize, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.set_text("", false, cx));
        if let Some(path) = select {
            let tab = self.tab_mut();
            tab.selected.insert(path);
        }
        self.load(index, cx);
        cx.notify();
    }

    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        if !tab.can_go_back() {
            return;
        }
        let from = tab.path.clone();
        tab.history_index -= 1;
        let path = tab.history[tab.history_index].clone();
        tab.set_path(path, false);
        self.after_navigation_dir(Some(from), NavAnim::Back, cx);
    }

    pub(super) fn go_forward(&mut self, cx: &mut Context<Self>) {
        let tab = self.tab_mut();
        if !tab.can_go_forward() {
            return;
        }
        tab.history_index += 1;
        let path = tab.history[tab.history_index].clone();
        tab.set_path(path, false);
        self.after_navigation(None, cx);
    }

    pub(super) fn go_up(&mut self, cx: &mut Context<Self>) {
        let Some(parent) = parent_of(&self.tab().path, &self.places) else { return };
        let from = self.tab().path.clone();
        self.tab_mut().set_path(parent, true);
        self.after_navigation_dir(Some(from), NavAnim::Up, cx);
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        let index = self.active;
        self.load(index, cx);
        self.check_recycle_bin(cx);
    }

    /// Re-reads whether the Recycle Bin is empty (its icon shows it), off the UI thread.
    pub(super) fn check_recycle_bin(&mut self, cx: &mut Context<Self>) {
        let task = cx.background_executor().spawn(async move { crate::win32::recycle_bin::check_empty() });
        cx.spawn(async move |_, cx| {
            if task.await {
                cx.update(|cx| cx.refresh_windows());
            }
        })
        .detach();
    }

    /// Refresh button / F5: spin the icon and replay the row entrance like 0.1.0.
    pub(super) fn user_refresh(&mut self, cx: &mut Context<Self>) {
        self.spin_seq += 1;
        self.set_nav_anim(NavAnim::In);
        self.refresh(cx);
        cx.notify();
    }

    fn submit_address(&mut self, text: String, cx: &mut Context<Self>) {
        let t = text.trim().trim_matches('"').to_string();
        if t.is_empty() {
            cx.notify();
            return;
        }
        let normalized = self.places.normalize(&t);
        if Places::is_virtual(&normalized) || std::path::Path::new(&normalized).is_dir() {
            self.navigate(normalized, cx);
        } else {
            let _ = super::prefs::open_and_remember(&t);
            cx.notify();
        }
    }

    pub(super) fn begin_address_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.tab().path.clone();
        self.address_editing = true;
        self.address.update(cx, |a, cx| a.set_text(path, true, cx));
        let handle = self.address.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(super) fn open_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(entry) = self.tab().entries.get(index).cloned() else { return };
        if entry.is_dir {
            self.navigate(entry.path, cx);
        } else if !self.picker_open_file(&entry.path, cx) {
            let _ = super::prefs::open_and_remember(&entry.path);
        }
    }

    pub(super) fn click_row(&mut self, index: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let tab = self.tab_mut();
        let Some(path) = tab.entries.get(index).map(|e| e.path.clone()) else { return };
        let m = event.modifiers;
        if tab.path == THIS_PC && tab.search.is_none() && event.click_count == 1 && !m.control && !m.shift && tab.selected.len() == 1 && tab.selected.contains(&path) {
            self.navigate(path, cx);
            return;
        }
        if event.click_count >= 2 && !m.control && !m.shift {
            tab.selected.clear();
            tab.selected.insert(path);
            tab.cursor = Some(index);
            self.open_entry(index, cx);
            return;
        }
        if m.shift {
            let anchor = tab.anchor.unwrap_or(index);
            let (lo, hi) = if anchor <= index { (anchor, index) } else { (index, anchor) };
            if !m.control {
                tab.selected.clear();
            }
            for e in &tab.entries[lo..=hi.min(tab.entries.len() - 1)] {
                tab.selected.insert(e.path.clone());
            }
        } else if m.control {
            if !tab.selected.remove(&path) {
                tab.selected.insert(path);
            }
            tab.anchor = Some(index);
        } else {
            tab.selected.clear();
            tab.selected.insert(path);
            tab.anchor = Some(index);
        }
        tab.cursor = Some(index);
        cx.notify();
    }

    pub(super) fn clear_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let tab = self.tab_mut();
        if !tab.selected.is_empty() {
            tab.selected.clear();
            cx.notify();
        }
    }


    pub(super) fn input_focused(&self, window: &Window, cx: &App) -> bool {
        self.address.read(cx).focus_handle(cx).is_focused(window) || self.search.read(cx).focus_handle(cx).is_focused(window)
    }

    pub(super) fn new_tab(&mut self, path: String, cx: &mut Context<Self>) {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.insert(self.active + 1, TabState::new(id, path));
        self.active += 1;
        let index = self.active;
        self.address_editing = false;
        self.set_nav_anim(NavAnim::Tab);
        self.tab_enter = Some((id, self.nav_seq));
        let seq = self.nav_seq;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(260)).await;
            let _ = this.update(cx, |this, cx| {
                if this.tab_enter.is_some_and(|t| t.1 == seq) {
                    this.tab_enter = None;
                    cx.notify();
                }
            });
        })
        .detach();
        self.load(index, cx);
        cx.notify();
    }

    pub(super) fn select_tab_number(&mut self, n: usize, cx: &mut Context<Self>) {
        let target = if n == 9 { self.tabs.last() } else { self.tabs.get(n - 1) };
        if let Some(id) = target.map(|t| t.id) {
            self.switch_tab(id, cx);
        }
    }

    pub(super) fn switch_tab(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            if i != self.active {
                self.active = i;
                self.address_editing = false;
                self.set_nav_anim(NavAnim::Tab);
                self.refresh(cx);
                cx.notify();
            }
        }
    }

    pub(super) fn close_tab(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.iter().any(|t| t.id == id) || self.closing_tabs.contains(&id) {
            return;
        }
        if self.tabs.len() - self.closing_tabs.len() <= 1 {
            window.remove_window();
            return;
        }
        // `tab-closing`: shrink for 140 ms, then really remove it (0.1.0 waits 145 ms).
        self.closing_tabs.insert(id);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(145)).await;
            let _ = this.update(cx, |this, cx| this.finish_close_tab(id, cx));
        })
        .detach();
    }

    fn finish_close_tab(&mut self, id: usize, cx: &mut Context<Self>) {
        self.closing_tabs.remove(&id);
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return };
        let was_active = i == self.active;
        let closed = self.tabs.remove(i);
        self.closed_tabs.push(closed.path);
        if self.closed_tabs.len() > 20 {
            self.closed_tabs.remove(0);
        }
        if i < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        if was_active {
            self.set_nav_anim(NavAnim::Tab);
            let index = self.active;
            self.load(index, cx);
        }
        cx.notify();
    }

    fn sync_watch(&mut self, cx: &mut Context<Self>) {
        use notify::{RecursiveMode, Watcher};
        let path = self.tab().path.clone();
        if self.watcher.as_ref().is_some_and(|(p, _)| *p == path) {
            return;
        }
        self.watcher = None;
        if Places::is_virtual(&path) {
            return;
        }
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<()>();
        let Ok(mut watcher) = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if res.is_ok() {
                let _ = tx.unbounded_send(());
            }
        }) else {
            return;
        };
        if watcher.watch(std::path::Path::new(&path), RecursiveMode::NonRecursive).is_err() {
            return;
        }
        self.watcher = Some((path.clone(), watcher));
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while rx.next().await.is_some() {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                while rx.try_recv().is_ok() {}
                let alive = this
                    .update(cx, |this, cx| {
                        if this.tab().path == path && !this.tab().loading {
                            this.refresh(cx);
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        })
        .detach();
    }

    fn sync_window(&mut self, window: &mut Window) {
        let path = self.tab().path.clone();
        let title = match &self.tab().search {
            Some(_) => format!("Search Results in {} - File Rexplorer", self.places.title(&path)),
            None => self.places.window_title(&path),
        };
        let key = format!("{path}|{title}");
        if self.synced.as_deref() == Some(key.as_str()) {
            return;
        }
        window.set_window_title(&title);
        crate::win32::icons::set_window_preview_icon(self.hwnd, &self.places.icon_key(&path));
        self.synced = Some(key);
    }
}

impl Focusable for Explorer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Explorer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        super::icons::flush_evicted_images(window, cx);
        if std::mem::take(&mut self.focus_dialog) {
            window.focus(&self.dialog_focus, cx);
        }
        if let Some(id) = self.tear_off.take() {
            self.move_tab_to_new_window(id, window, cx);
        }
        if std::mem::take(&mut self.focus_main) {
            window.focus(&self.focus, cx);
        }
        self.sync_window(window);
        self.sync_theme(cx);
        self.viewport_w = f32::from(window.viewport_size().width);
        self.viewport_h = f32::from(window.viewport_size().height);
        let maximized = if window.is_maximized() { "1" } else { "0" };
        // A picker window keeps the user's window state and settings as they are.
        if super::picker::active() {
            self.persisted.insert("windowMaximized", maximized.to_string());
        }
        if self.persisted.get("windowMaximized").map(String::as_str) != Some(maximized) {
            if self.persisted.contains_key("windowMaximized") || maximized == "1" {
                super::prefs::set_raw("windowMaximized", maximized.to_string());
            }
            self.persisted.insert("windowMaximized", maximized.to_string());
        }
        self.sync_watch(cx);
        self.sync_columns();
        // Pickers too: columns, widths, sort, view and pane settings changed in an Open / Save
        // dialog stay for the next one (the window state above is left alone).
        self.persist();
        if let Some(path) = self.rename_on_render.take() {
            if self.tab().selected.len() == 1 && self.tab().selected.contains(&path) {
                self.start_rename(window, cx);
            }
        }
        div()
            .id("explorer")
            .key_context("Explorer")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &GoBack, _, cx| this.go_back(cx)))
            .on_action(cx.listener(|this, _: &GoForward, _, cx| this.go_forward(cx)))
            .on_action(cx.listener(|this, _: &GoUp, _, cx| this.go_up(cx)))
            .on_action(cx.listener(|this, _: &Refresh, _, cx| this.user_refresh(cx)))
            .on_action(cx.listener(|this, _: &FocusAddress, window, cx| this.begin_address_edit(window, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                let handle = this.search.read(cx).focus_handle(cx);
                window.focus(&handle, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                let tab = this.tab_mut();
                tab.selected = tab.entries.iter().map(|e| e.path.clone()).collect();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenSelected, _, cx| {
                let tab = this.tab();
                let target = tab.cursor.filter(|c| tab.entries.get(*c).is_some_and(|e| tab.selected.contains(&e.path)));
                let target = target.or_else(|| tab.entries.iter().position(|e| tab.selected.contains(&e.path)));
                if let Some(i) = target {
                    this.open_entry(i, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &RenameAction, window, cx| if !this.input_focused(window, cx) { this.start_rename(window, cx) }))
            .on_action(cx.listener(|this, _: &UndoAction, window, cx| if !this.input_focused(window, cx) { this.undo(cx) }))
            .on_action(cx.listener(|this, _: &RedoAction, window, cx| if !this.input_focused(window, cx) { this.redo(cx) }))
            .on_action(cx.listener(|this, _: &NewFolder, window, cx| {
                if !this.input_focused(window, cx) {
                    this.create_new("folder", "", "Folder", window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ReopenTab, _, cx| {
                if let Some(p) = this.closed_tabs.pop() {
                    this.new_tab(p, cx);
                }
            }))
            .on_action(cx.listener(|_, _: &QuitApp, _, cx| cx.quit()))
            .on_action(cx.listener(|_, _: &Fullscreen, window, _| window.toggle_fullscreen()))
            .on_action(cx.listener(|this, _: &CycleFocus, window, cx| {
                match this.f6_index % 3 {
                    0 => this.begin_address_edit(window, cx),
                    1 => {
                        let h = this.search.read(cx).focus_handle(cx);
                        window.focus(&h, cx);
                    }
                    _ => window.focus(&this.focus, cx),
                }
                this.f6_index += 1;
            }))
            .on_action(cx.listener(|this, _: &OpenInNewTab, window, cx| {
                if this.input_focused(window, cx) {
                    return;
                }
                if let Some(e) = this.tab().entries.iter().find(|e| e.is_dir && this.tab().selected.contains(&e.path)).cloned() {
                    this.new_tab(e.path, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &OpenInNewWindow, window, cx| {
                if this.input_focused(window, cx) {
                    return;
                }
                if let Some(e) = this.tab().entries.iter().find(|e| e.is_dir && this.tab().selected.contains(&e.path)).cloned() {
                    super::open_window(cx, e.path);
                }
            }))
            .on_action(cx.listener(|this, _: &FitColumns, _, cx| this.fit_all_columns(cx)))
            .on_action(cx.listener(|this, _: &Tab1, _, cx| this.select_tab_number(1, cx)))
            .on_action(cx.listener(|this, _: &Tab2, _, cx| this.select_tab_number(2, cx)))
            .on_action(cx.listener(|this, _: &Tab3, _, cx| this.select_tab_number(3, cx)))
            .on_action(cx.listener(|this, _: &Tab4, _, cx| this.select_tab_number(4, cx)))
            .on_action(cx.listener(|this, _: &Tab5, _, cx| this.select_tab_number(5, cx)))
            .on_action(cx.listener(|this, _: &Tab6, _, cx| this.select_tab_number(6, cx)))
            .on_action(cx.listener(|this, _: &Tab7, _, cx| this.select_tab_number(7, cx)))
            .on_action(cx.listener(|this, _: &Tab8, _, cx| this.select_tab_number(8, cx)))
            .on_action(cx.listener(|this, _: &Tab9, _, cx| this.select_tab_number(9, cx)))
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, window, cx| this.handle_key(e, window, cx)))
            .on_action(cx.listener(|this, _: &NewTab, _, cx| this.new_tab(super::start_page(), cx)))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                let id = this.tab().id;
                this.close_tab(id, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextTab, _, cx| {
                let next = this.tabs[(this.active + 1) % this.tabs.len()].id;
                this.switch_tab(next, cx);
            }))
            .on_action(cx.listener(|this, _: &PrevTab, _, cx| {
                let n = this.tabs.len();
                let prev = this.tabs[(this.active + n - 1) % n].id;
                this.switch_tab(prev, cx);
            }))
            .on_action(cx.listener(|this, _: &NewWindow, _, cx| {
                let path = this.tab().path.clone();
                super::open_window(cx, path);
            }))
            .on_action(cx.listener(|this, _: &CloseMenu, window, cx| {
                if this.dialog.is_some() {
                    this.close_dialog(window, cx);
                } else if this.menu.is_some() {
                    this.close_menu(cx);
                } else if this.tab().search.is_some() && !this.input_focused(window, cx) {
                    this.hide_tip(cx);
                    this.clear_search(cx);
                } else {
                    this.hide_tip(cx);
                    let tab = this.tab_mut();
                    if !tab.selected.is_empty() {
                        tab.selected.clear();
                        cx.notify();
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &TogglePreview, _, cx| this.toggle_pane(PaneMode::Preview, cx)))
            .on_action(cx.listener(|this, _: &ToggleDetails, _, cx| this.toggle_pane(PaneMode::Details, cx)))
            .on_action(cx.listener(|this, _: &CopyFiles, window, cx| if !this.input_focused(window, cx) { this.copy_or_cut(false, cx) }))
            .on_action(cx.listener(|this, _: &CutFiles, window, cx| if !this.input_focused(window, cx) { this.copy_or_cut(true, cx) }))
            .on_action(cx.listener(|this, _: &PasteFiles, window, cx| if !this.input_focused(window, cx) { this.paste(cx) }))
            .on_action(cx.listener(|this, _: &CopyPathAction, _, cx| this.copy_path(cx)))
            .on_action(cx.listener(|this, _: &DeleteFiles, window, cx| if !this.input_focused(window, cx) { this.delete_selection(false, cx) }))
            .on_action(cx.listener(|this, _: &DeleteForever, window, cx| if !this.input_focused(window, cx) { this.delete_selection(true, cx) }))
            .on_action(cx.listener(|this, _: &ViewXLarge, _, cx| this.set_view(ViewMode::XLarge, cx)))
            .on_action(cx.listener(|this, _: &ViewLarge, _, cx| this.set_view(ViewMode::Large, cx)))
            .on_action(cx.listener(|this, _: &ViewMedium, _, cx| this.set_view(ViewMode::Medium, cx)))
            .on_action(cx.listener(|this, _: &ViewSmall, _, cx| this.set_view(ViewMode::Small, cx)))
            .on_action(cx.listener(|this, _: &ViewList, _, cx| this.set_view(ViewMode::List, cx)))
            .on_action(cx.listener(|this, _: &ViewDetails, _, cx| this.set_view(ViewMode::Details, cx)))
            .on_action(cx.listener(|this, _: &ViewTiles, _, cx| this.set_view(ViewMode::Tiles, cx)))
            .on_action(cx.listener(|this, _: &ViewContent, _, cx| this.set_view(ViewMode::Content, cx)))
            .on_action(cx.listener(|this, _: &ShowProperties, _, _| {
                let target = this.selected_paths().into_iter().next().or_else(|| if this.is_real_dir() { Some(this.tab().path.clone()) } else { None });
                if let Some(t) = target {
                    let _ = crate::win32::shell::open_properties(this.hwnd, &t);
                }
            }))
            .on_action(cx.listener(|this, _: &ContextMenuKey, window, cx| {
                let paths = this.selected_paths();
                if let Some(first) = paths.first().cloned() {
                    let in_bin = this.tab().path == RECYCLE_BIN;
                    this.native_menu(paths, first, false, false, in_bin, window, cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| this.root_mouse_move(e, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.root_mouse_up(cx)))
            // GPUI captures the mouse while a button is down, but element listeners only fire over the
            // window: keep scrollbar/splitter/column/marquee drags going outside it, like native controls.
            .child(self.outside_drag_listener(cx))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Back), cx.listener(|this, _, _, cx| this.go_back(cx)))
            .on_mouse_down(MouseButton::Navigate(NavigationDirection::Forward), cx.listener(|this, _, _, cx| this.go_forward(cx)))
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::titlebar_bg())
            .when(!window.is_maximized(), |el| el.border_t_1().border_color(theme::c(0x2b2b2b)))
            .font_family(theme::FONT)
            .text_size(px(12.))
            .text_color(theme::white())
            .child(self.render_titlebar(window, cx))
            .child(self.render_toolbar(window, cx))
            .child(self.render_command_bar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .bg(theme::content_bg())
                    .when(self.show_nav, |el| el.child(self.render_sidebar(cx)))
                    .child(self.render_details(window, cx))
                    .when_some(self.render_pane(window, cx), |el, pane| el.child(pane)),
            )
            .child(self.render_status(cx))
            .when_some(self.render_picker_bar(cx), |el, bar| el.child(bar))
            .when_some(self.render_marquee(), |el, m| el.child(m))
            .when_some(self.render_col_move(window), |el, m| el.child(m))
            .when_some(self.render_nav_move(window, cx), |el, m| el.child(m))
            .when_some(self.render_tip(window), |el, t| el.child(t))
            .when_some(self.render_menus(cx), |el, m| el.child(m))
            .when_some(self.render_toast(), |el, t| el.child(t))
            .when_some(self.render_transfer_panel(cx), |el, t| el.child(t))
            .when_some(self.render_dialog(cx), |el, d| el.child(d))
    }
}

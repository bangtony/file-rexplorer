use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub const TAB_ADD: &str = "tab-add.svg";
pub const TAB_CLOSE: &str = "tab-close.svg";
pub const WIN_MIN: &str = "win-min.svg";
pub const WIN_MAX: &str = "win-max.svg";
pub const WIN_RESTORE: &str = "win-restore.svg";
pub const WIN_CLOSE: &str = "win-close.svg";
pub const NAV_BACK: &str = "nav-back.svg";
pub const NAV_FORWARD: &str = "nav-forward.svg";
pub const NAV_UP: &str = "nav-up.svg";
pub const NAV_REFRESH: &str = "nav-refresh.svg";
pub const CRUMB_CHEVRON: &str = "crumb-chevron.svg";
pub const TREE_CHEVRON: &str = "tree-chevron.svg";
pub const SEARCH: &str = "search.svg";
pub const ADDR_MONITOR: &str = "addr-monitor.svg";
pub const ADDR_HOME: &str = "addr-home.svg";
pub const ADDR_GALLERY: &str = "addr-gallery.svg";
pub const CLEAR: &str = "clear.svg";
pub const STATUS_DETAILS: &str = "status-details.svg";
pub const STATUS_ICONS: &str = "status-icons.svg";
pub const STATUS_DETAILS_LIGHT: &str = "status-details-light.svg";
pub const STATUS_ICONS_LIGHT: &str = "status-icons-light.svg";
pub const GROUP_CHEVRON: &str = "group-chevron.svg";
pub const COMBO_CHEVRON: &str = "combo-chevron.svg";
pub const TAB_FLARE_L: &str = "tab-flare-l.svg";
pub const TAB_FLARE_R: &str = "tab-flare-r.svg";
pub const SEARCH_CLEAR: &str = "search-clear.svg";
pub const SB_UP: &str = "sb-up.svg";
pub const SB_DOWN: &str = "sb-down.svg";
pub const HDR_CHEV_UP: &str = "hdr-chev-up.svg";
pub const HDR_CHEV_DOWN: &str = "hdr-chev-down.svg";

const FILES: &[(&str, &str)] = &[
    (TAB_ADD, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 11 11" width="11" height="11"><path d="M5.5 0V11M0 5.5H11" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (TAB_CLOSE, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 11 11" width="11" height="11"><path d="M1.5 1.5L9.5 9.5M9.5 1.5L1.5 9.5" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (WIN_MIN, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10"><path d="M0 5.5H10" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (WIN_MAX, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10"><rect x="0.5" y="0.5" width="9" height="9" rx="1" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (WIN_RESTORE, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10"><rect x="0.5" y="2.5" width="7" height="7" rx="1" fill="none" stroke="#fff" stroke-width="1"/><path d="M2.5 0.5H8.5A1 1 0 0 1 9.5 1.5V7.5" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (WIN_CLOSE, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10"><path d="M0.5 0.5L9.5 9.5M9.5 0.5L0.5 9.5" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (NAV_BACK, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path d="M13.5 7.5H2.5M7.5 2.5L2.5 7.5L7.5 12.5" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (NAV_FORWARD, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path d="M2.5 7.5H13.5M8.5 2.5L13.5 7.5L8.5 12.5" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (NAV_UP, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path d="M7.5 13.5V2.5M2.5 7.5L7.5 2.5L12.5 7.5" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (NAV_REFRESH, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path d="M11.54 3.79A5.5 5.5 0 1 0 13.5 8M13.5 2.5V6.5H9.5" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (CRUMB_CHEVRON, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 11" width="8" height="11"><path d="M2 1.8L5.6 5.5 2 9.2" fill="none" stroke="#fff" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (TREE_CHEVRON, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="9" height="9"><path d="M3.2 2l3.4 3-3.4 3" fill="none" stroke="#fff" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (SEARCH, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><circle cx="7.9" cy="6.6" r="3.9" fill="none" stroke="#fff" stroke-width="1"/><path d="M10.7 9.4L14.5 13.2" fill="none" stroke="#fff" stroke-width="1" stroke-linecap="round"/></svg>"##),
    (ADDR_MONITOR, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect x="0.5" y="0.5" width="15" height="11" rx="1.5" fill="none" stroke="#fff" stroke-width="1"/><path d="M8 12V14" stroke="#fff" stroke-width="2"/><path d="M4 14.5H12" fill="none" stroke="#fff" stroke-width="1"/></svg>"##),
    (ADDR_HOME, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path d="M2.5 7.5L8 2.8l5.5 4.7V13a.8.8 0 0 1-.8.8H9.5V9.8h-3v4H3.3a.8.8 0 0 1-.8-.8V7.5z" fill="none" stroke="#fff" stroke-width="1.2" stroke-linejoin="round"/></svg>"##),
    (ADDR_GALLERY, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect x="2" y="3" width="12" height="10" rx="1.2" fill="none" stroke="#fff" stroke-width="1.2"/><circle cx="5.5" cy="6.2" r="1" fill="#fff"/><path d="M2.5 11.5l3.2-3.2 2.4 2.2 2.2-2.2 3.2 3.2" fill="none" stroke="#fff" stroke-width="1.15" stroke-linejoin="round"/></svg>"##),
    (CLEAR, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="9" height="9"><path d="M1.2 1.2l7.6 7.6M8.8 1.2L1.2 8.8" stroke="#fff" stroke-width="1.15"/></svg>"##),
    (HDR_CHEV_UP, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 5" width="8" height="5"><path d="M0.6 4.4L4 1l3.4 3.4" fill="none" stroke="#fff" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (HDR_CHEV_DOWN, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 5" width="8" height="5"><path d="M0.6 0.6L4 4l3.4-3.4" fill="none" stroke="#fff" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (SB_UP, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 6" width="8" height="6"><path d="M3.3 0.45a0.85 0.85 0 0 1 1.4 0l3.15 4.4c0.32 0.45 0 1.15-0.55 1.15H0.7c-0.55 0-0.87-0.7-0.55-1.15z" fill="#fff"/></svg>"##),
    (SB_DOWN, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 6" width="8" height="6"><path d="M3.3 5.55a0.85 0.85 0 0 0 1.4 0l3.15-4.4C8.17 0.7 7.85 0 7.3 0H0.7C0.15 0-0.17 0.7 0.15 1.15z" fill="#fff"/></svg>"##),
    (SEARCH_CLEAR, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10"><path d="M1 1L9 9M9 1L1 9" fill="none" stroke="#fff" stroke-width="1.1" stroke-linecap="round"/></svg>"##),
    (TAB_FLARE_L, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 7 7" width="7" height="7"><path d="M7 0V7H0A7 7 0 0 0 7 0Z" fill="#fff"/></svg>"##),
    (TAB_FLARE_R, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 7 7" width="7" height="7"><path d="M0 0A7 7 0 0 0 7 7H0Z" fill="#fff"/></svg>"##),
    (COMBO_CHEVRON, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" width="12" height="12"><path d="M2.5 4.5L6 8l3.5-3.5" fill="none" stroke="#fff" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (GROUP_CHEVRON, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 8" width="11" height="7"><path d="M1 1.2L6 6.2 11 1.2" fill="none" stroke="#fff" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (STATUS_DETAILS_LIGHT, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect width="16" height="16" rx="2" fill="#5a5a5a"/><path d="M2.5 3.5h11M2.5 6.5h11M2.5 9.5h11M2.5 12.5h11" stroke="#fff" stroke-width="1"/></svg>"##),
    (STATUS_ICONS_LIGHT, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect width="16" height="16" rx="2" fill="#5a5a5a"/><rect x="2.5" y="2.5" width="11" height="9" fill="#fff" stroke="#000" stroke-width="1"/><path d="M2.5 13.5h11" stroke="#fff" stroke-width="1"/></svg>"##),
    (STATUS_DETAILS, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect width="16" height="16" rx="2" fill="#b0b0b0"/><path d="M2.5 3.5h11M2.5 6.5h11M2.5 9.5h11M2.5 12.5h11" stroke="#000" stroke-width="1"/></svg>"##),
    (STATUS_ICONS, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect width="16" height="16" rx="2" fill="#b0b0b0"/><rect x="2.5" y="2.5" width="11" height="9" fill="#fff" stroke="#000" stroke-width="1"/><path d="M2.5 13.5h11" stroke="#000" stroke-width="1"/></svg>"##),
];

pub fn bytes(name: &str) -> &'static [u8] {
    FILES.iter().find(|(n, _)| *n == name).map(|(_, svg)| svg.as_bytes()).unwrap_or_default()
}

thread_local! {
    static IMAGES: std::cell::RefCell<std::collections::HashMap<&'static str, std::sync::Arc<gpui::Image>>> = Default::default();
}

pub fn svg_image(name: &'static str) -> std::sync::Arc<gpui::Image> {
    IMAGES.with(|m| {
        m.borrow_mut()
            .entry(name)
            .or_insert_with(|| std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, bytes(name).to_vec())))
            .clone()
    })
}

pub fn svg_image_static(svg: &'static str) -> std::sync::Arc<gpui::Image> {
    IMAGES.with(|m| {
        m.borrow_mut()
            .entry(svg)
            .or_insert_with(|| std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.as_bytes().to_vec())))
            .clone()
    })
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = super::icon::asset(path).or_else(|| super::pane::pane_icon_asset(path)) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        Ok(FILES.iter().find(|(name, _)| *name == path).map(|(_, svg)| Cow::Borrowed(svg.as_bytes())))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(FILES.iter().map(|(name, _)| SharedString::from(*name)).collect())
    }
}

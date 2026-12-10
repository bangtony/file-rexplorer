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
    (TAB_ADD, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" width="12" height="12"><path d="M6 1v10M1 6h10" stroke="#fff" stroke-width="1.15" stroke-linecap="square"/></svg>"##),
    (TAB_CLOSE, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 11 11" width="11" height="11"><path d="M1.4 1.4l8.2 8.2M9.6 1.4L1.4 9.6" stroke="#fff" stroke-width="1.2"/></svg>"##),
    (WIN_MIN, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10"><path d="M0.5 5h9" stroke="#fff" stroke-width="1.05"/></svg>"##),
    (WIN_MAX, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10"><rect x="0.6" y="0.6" width="8.8" height="8.8" rx="1.2" fill="none" stroke="#fff" stroke-width="1.05"/></svg>"##),
    (WIN_RESTORE, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10"><rect x="0.6" y="2.6" width="6.8" height="6.8" rx="1.2" fill="none" stroke="#fff" stroke-width="1.05"/><path d="M2.6 0.6h5.6a1.2 1.2 0 0 1 1.2 1.2v5.6" fill="none" stroke="#fff" stroke-width="1.05" stroke-linecap="round"/></svg>"##),
    (WIN_CLOSE, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="10" height="10"><path d="M0.8 0.8l8.4 8.4M9.2 0.8L0.8 9.2" stroke="#fff" stroke-width="1.05" stroke-linecap="round"/></svg>"##),
    (NAV_BACK, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path d="M13.5 8H2.6M7.6 3L2.6 8l5 5" fill="none" stroke="#fff" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (NAV_FORWARD, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path d="M2.5 8h10.9M8.4 3l5 5-5 5" fill="none" stroke="#fff" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (NAV_UP, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path d="M8 13.5V2.6M3 7.6L8 2.6l5 5" fill="none" stroke="#fff" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (NAV_REFRESH, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><path d="M13.2 8a5.2 5.2 0 1 1-1.45-3.6M13.2 2.2v3h-3" fill="none" stroke="#fff" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (CRUMB_CHEVRON, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 11" width="8" height="11"><path d="M1.6 1.5L5.6 5.5 1.6 9.5" fill="none" stroke="#fff" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (TREE_CHEVRON, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" width="9" height="9"><path d="M3.2 2l3.4 3-3.4 3" fill="none" stroke="#fff" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##),
    (SEARCH, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="15" height="15"><circle cx="6.7" cy="6.7" r="4.5" fill="none" stroke="#fff" stroke-width="1.3"/><path d="M10.1 10.1L14.2 14.2" stroke="#fff" stroke-width="1.3" stroke-linecap="round"/></svg>"##),
    (ADDR_MONITOR, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect x="1.8" y="2.6" width="12.4" height="8.4" rx="1.1" fill="none" stroke="#fff" stroke-width="1.2"/><path d="M5.2 13.4h5.6M8 11v2.4" stroke="#fff" stroke-width="1.2" stroke-linecap="round"/></svg>"##),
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
    (STATUS_DETAILS_LIGHT, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect x="0" y="0.5" width="16" height="15" rx="1.5" fill="#3a3a3a"/><path d="M2 4.5h12M2 7.5h12M2 10.5h12M2 13.5h12" stroke="#d9d9d9" stroke-width="1"/></svg>"##),
    (STATUS_ICONS_LIGHT, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect x="0.75" y="0.75" width="14.5" height="14.5" rx="2" fill="none" stroke="#3a3a3a" stroke-width="1.5"/><rect x="3" y="3" width="10" height="8" fill="#3a3a3a"/><path d="M1 12.5h14" stroke="#3a3a3a" stroke-width="1"/></svg>"##),
    (STATUS_DETAILS, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect x="0" y="0.5" width="16" height="15" rx="1.5" fill="#c7c7c7"/><path d="M2 4.5h12M2 7.5h12M2 10.5h12M2 13.5h12" stroke="#5a5a5a" stroke-width="1"/></svg>"##),
    (STATUS_ICONS, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" width="16" height="16"><rect x="0.75" y="0.75" width="14.5" height="14.5" rx="2" fill="none" stroke="#dcdcdc" stroke-width="1.5"/><rect x="3" y="3" width="10" height="8" fill="#dcdcdc"/><path d="M1 12.5h14" stroke="#dcdcdc" stroke-width="1"/></svg>"##),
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

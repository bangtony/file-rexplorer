use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

use parking_lot::Mutex;
use windows::core::{Interface, PCWSTR, PROPVARIANT, PWSTR};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyDescription, IPropertyDescriptionList, PSEnumeratePropertyDescriptions,
    PSFormatForDisplayAlloc, PSGetPropertyKeyFromName, PDEF_COLUMN, PDFF_DEFAULT, PROPERTYKEY,
};
use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};

use super::fs::to_wide_null;

#[derive(Debug, Clone)]
pub struct PropertyColumn {
    pub key: String,
    pub label: String,
    pub width: u32,
}

#[derive(Debug, Clone)]
pub struct PropertyValue(pub String, pub Option<f64>);

struct ComGuard(bool);

impl ComGuard {
    fn new() -> Self {
        unsafe { ComGuard(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok()) }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

unsafe fn take_pwstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}

fn columns_cache() -> &'static Mutex<Option<Vec<PropertyColumn>>> {
    static CACHE: OnceLock<Mutex<Option<Vec<PropertyColumn>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

pub fn list_columns() -> Vec<PropertyColumn> {
    if let Some(cached) = columns_cache().lock().as_ref() {
        return cached.clone();
    }
    let _com = ComGuard::new();
    let mut out: Vec<PropertyColumn> = Vec::new();
    unsafe {
        let mut raw = std::ptr::null_mut();
        if PSEnumeratePropertyDescriptions(PDEF_COLUMN, &IPropertyDescriptionList::IID, &mut raw).is_err() || raw.is_null() {
            return out;
        }
        let list = IPropertyDescriptionList::from_raw(raw);
        let count = list.GetCount().unwrap_or(0);
        let mut seen_labels = HashSet::new();
        for i in 0..count {
            let Ok(desc) = list.GetAt::<IPropertyDescription>(i) else { continue };
            let key = desc.GetCanonicalName().map(|p| take_pwstr(p)).unwrap_or_default();
            let label = desc.GetDisplayName().map(|p| take_pwstr(p)).unwrap_or_default();
            if key.is_empty() || label.trim().is_empty() {
                continue;
            }
            if !seen_labels.insert(label.to_lowercase()) {
                continue;
            }
            let chars = desc.GetDefaultColumnWidth().unwrap_or(20).clamp(8, 60);
            out.push(PropertyColumn { key, label, width: chars * 7 + 16 });
        }
    }
    out.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    *columns_cache().lock() = Some(out.clone());
    out
}

fn sort_key(pv: &PROPVARIANT) -> Option<f64> {
    let raw = pv.as_raw();
    let vt = unsafe { raw.Anonymous.Anonymous.vt };
    match vt {
        64 => {
            let ft = unsafe { raw.Anonymous.Anonymous.Anonymous.filetime };
            Some((((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64) as f64)
        }
        2 | 3 | 4 | 5 | 11 | 16 | 17 | 18 | 19 | 20 | 21 | 22 | 23 => f64::try_from(pv).ok(),
        _ => None,
    }
}

pub fn get_values(paths: &[String], keys: &[String]) -> HashMap<String, HashMap<String, PropertyValue>> {
    let _com = ComGuard::new();
    let mut out = HashMap::new();
    let resolved: Vec<(String, PROPERTYKEY)> = keys
        .iter()
        .filter_map(|k| {
            let w = to_wide_null(k);
            let mut pk = PROPERTYKEY::default();
            unsafe { PSGetPropertyKeyFromName(PCWSTR(w.as_ptr()), &mut pk) }
                .ok()
                .map(|_| (k.clone(), pk))
        })
        .collect();
    if resolved.is_empty() {
        return out;
    }
    for path in paths {
        let mut values = HashMap::new();
        let w = to_wide_null(path);
        let item = unsafe { SHCreateItemFromParsingName::<_, _, IShellItem2>(PCWSTR(w.as_ptr()), None) };
        for (name, pk) in &resolved {
            let value = item
                .as_ref()
                .ok()
                .and_then(|it| unsafe { it.GetProperty(pk) }.ok())
                .map(|pv| {
                    if pv.is_empty() {
                        return PropertyValue(String::new(), None);
                    }
                    let text = unsafe { PSFormatForDisplayAlloc(pk, &pv, PDFF_DEFAULT) }
                        .map(|p| unsafe { take_pwstr(p) })
                        .unwrap_or_default()
                        .replace(['\u{200e}', '\u{200f}'], "");
                    PropertyValue(text, sort_key(&pv))
                })
                .unwrap_or(PropertyValue(String::new(), None));
            values.insert(name.clone(), value);
        }
        out.insert(path.clone(), values);
    }
    out
}

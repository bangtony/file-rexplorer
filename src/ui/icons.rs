use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{App, Global, Image, ImageFormat};

use crate::win32::icons::{get_icon_png, IconSize};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Small,
    Large,
    Jumbo,
    Thumb(i32),
}

#[derive(Default)]
pub struct IconStore {
    images: HashMap<String, Option<Arc<Image>>>,
    pending: HashSet<String>,
}

impl Global for IconStore {}

fn cache_key(path: &str, is_dir: bool, kind: Kind) -> String {
    let tag = match kind {
        Kind::Small => "S".to_string(),
        Kind::Large => "L".to_string(),
        Kind::Jumbo => "J".to_string(),
        Kind::Thumb(px) => format!("T{px}"),
    };
    if path.starts_with("__") {
        return format!("{tag}|{path}");
    }
    let lower = path.to_ascii_lowercase();
    if matches!(kind, Kind::Thumb(_)) {
        return format!("{tag}|{lower}");
    }
    let is_root = path.len() <= 3 && path.as_bytes().get(1) == Some(&b':');
    if is_dir || is_root {
        return format!("{tag}|dir:{lower}");
    }
    let ext = std::path::Path::new(&lower).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    if matches!(ext.as_str(), "exe" | "lnk" | "ico" | "cur" | "ani" | "scr") {
        format!("{tag}|{lower}")
    } else {
        format!("{tag}|ext:.{ext}")
    }
}

pub fn shell_image(cx: &mut App, path: &str, is_dir: bool, kind: Kind) -> Option<Arc<Image>> {
    let key = cache_key(path, is_dir, kind);
    if !cx.has_global::<IconStore>() {
        cx.set_global(IconStore::default());
    }
    if let Some(found) = cx.global::<IconStore>().images.get(&key) {
        return found.clone();
    }
    if !cx.global_mut::<IconStore>().pending.insert(key.clone()) {
        return None;
    }
    let target = path.to_string();
    let task = cx.background_executor().spawn(async move {
        match kind {
            Kind::Small => get_icon_png(&target, is_dir, IconSize::Small, 0),
            Kind::Large => get_icon_png(&target, is_dir, IconSize::Large, 0),
            Kind::Jumbo => get_icon_png(&target, is_dir, IconSize::Jumbo, 0),
            Kind::Thumb(px) => get_icon_png(&target, is_dir, IconSize::Thumb, px),
        }
    });
    cx.spawn(async move |cx| {
        let png = task.await;
        cx.update(|cx| {
            let image = png.map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)));
            let store = cx.global_mut::<IconStore>();
            store.pending.remove(&key);
            store.images.insert(key, image);
            if store.images.len() > 3000 {
                store.images.retain(|k, _| k.starts_with("S|"));
            }
            cx.refresh_windows();
        });
    })
    .detach();
    None
}

pub fn small_icon(cx: &mut App, path: &str, is_dir: bool) -> Option<Arc<Image>> {
    shell_image(cx, path, is_dir, Kind::Small)
}

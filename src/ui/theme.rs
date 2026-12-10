use std::cell::Cell;

use gpui::{rgb, rgba, Rgba};

pub const FONT: &str = "Segoe UI";
/// Explorer's WinUI parts (tabs, address, search, command bar) use Segoe UI Variable.
pub const FONT_WINUI: &str = "Segoe UI Variable Text";

thread_local! {
    static LIGHT: Cell<bool> = const { Cell::new(false) };
}

/// Light ("White") app theme, like Windows 11 File Explorer in light mode.
pub fn is_light() -> bool {
    LIGHT.with(|l| l.get())
}

pub fn set_light(light: bool) {
    LIGHT.with(|l| l.set(light));
}

/// Windows "Choose your default app mode" (HKCU\...\Themes\Personalize, AppsUseLightTheme).
pub fn system_is_light() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    status.is_ok() && value == 1
}

/// The `theme` setting: "dark", "light" or (default) follow Windows.
pub fn resolve(setting: Option<&str>) -> bool {
    match setting {
        Some("light") => true,
        Some("dark") => false,
        _ => system_is_light(),
    }
}

/// Colors are written as their dark-theme value (the 0.1.0 palette); in light mode each one maps
/// to the matching Windows 11 light File Explorer color.
fn light_of(hex: u32) -> u32 {
    match hex {
        // surfaces
        0x191919 | 0x1c1c1c | 0x1f1f1f | 0x383838 => 0xffffff,
        0x202020 => 0xf3f3f3,
        0x222222 | 0x2a2a2a | 0x303030 => 0xf5f5f5,
        0x272727 | 0x373737 => 0xfbfbfb,
        0x2c2c2c => 0xf9f9f9,
        0x292929 => 0xd9ebf9,
        0x353535 => 0xebebeb,
        0x3c3c3c => 0xf6f6f6,
        // list states (DirectUI blue)
        0x252525 | 0x2d2d2d | 0x333333 => 0xe5f3ff,
        0x3d3d3d | 0x444444 | 0x525252 | 0x5a5a5a => 0xcce8ff,
        0x5c5c5c => 0x99d1ff,
        // lines
        0x262626 | 0x2b2b2b | 0x2e2e2e | 0x323232 | 0x3a3a3a | 0x3e3e3e | 0x404040 | 0x454545 | 0x767676 => 0xe5e5e5,
        0x424242 => 0xd5d5d5,
        0x8a8a8a | 0x959595 | 0x9a9a9a => 0x8a8a8a,
        0xb5b5b5 => 0x707070,
        // text
        0xffffff | 0xf6f6f6 | 0xf4f4f4 | 0xf3f3f3 | 0xf0f0f0 | 0xefefef | 0xe8e8e8 | 0xe4e4e4 | 0xdcdcdc => 0x1a1a1a,
        0xd2d2d2 | 0xcfcfcf | 0xcccccc | 0xc8c8c8 | 0xb4b4b4 => 0x5f5f5f,
        0xdedede | 0xd0d0d0 | 0xa8a8a8 | 0xa1a1a1 | 0xa0a0a0 | 0x9e9e9e => 0x6e6e6e,
        0x787878 | 0x707070 => 0xa0a0a0,
        // text on accent fills: black on the light accent in dark mode, white on the dark accent in light mode
        0x000000 | 0x111111 => 0xffffff,
        other => other,
    }
}

pub fn c(hex: u32) -> Rgba {
    rgb(if is_light() { light_of(hex) } else { hex })
}

pub fn ca(hex: u32) -> Rgba {
    if !is_light() {
        return rgba(hex);
    }
    let alpha = hex & 0xff;
    match hex >> 8 {
        // white veils over dark surfaces become black veils over light ones
        0xffffff => rgba((alpha as f32 * 0.6).round() as u32),
        0x222222 | 0x171717 => rgba(0xf9f9f900 | alpha),
        0x767676 => rgba(0x0000000f),
        0xafafaf => rgba(0x0000003d),
        0x000000 if alpha == 0x59 => rgba(0x0000000d),
        _ => rgba(hex),
    }
}

/// Explicit value per theme where one dark color has several roles.
pub fn pick(dark: u32, light: u32) -> Rgba {
    rgb(if is_light() { light } else { dark })
}

pub fn titlebar_bg() -> Rgba {
    pick(0x202020, 0xeeeeee)
}

pub fn toolbar_bg() -> Rgba {
    c(0x2c2c2c)
}

pub fn content_bg() -> Rgba {
    c(0x191919)
}

pub fn tab_active_bg() -> Rgba {
    c(0x2c2c2c)
}

pub fn tab_hover_bg() -> Rgba {
    pick(0x292929, 0xf5f5f5)
}

pub fn tab_text() -> Rgba {
    c(0xb4b4b4)
}

pub fn tab_text_hover() -> Rgba {
    c(0xf3f3f3)
}

pub fn white() -> Rgba {
    c(0xffffff)
}

pub fn chrome_text() -> Rgba {
    c(0xf0f0f0)
}

pub fn subtle_hover() -> Rgba {
    ca(0xffffff14)
}

pub fn close_hover() -> Rgba {
    rgb(0xc42b1c)
}

pub const TITLEBAR_H: f32 = 40.0;
pub const TAB_H: f32 = 32.0;
pub const TAB_W: f32 = 240.0;
pub const TAB_MIN_W: f32 = 120.0;
pub const FLARE: f32 = 7.0;

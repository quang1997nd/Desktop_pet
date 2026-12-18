use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::Graphics::Dwm::{
    DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::UI::Controls::MARGINS;
use windows::core::PCWSTR;

use crate::to_wide_null;

const DWMWA_USE_IMMERSIVE_DARK_MODE: i32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: i32 = 33;
const DWMWA_SYSTEMBACKDROP_TYPE: i32 = 38;
const DWMWCP_ROUND: u32 = 2;
const DWMSBT_MAINWINDOW: u32 = 2;

/// Color palette using premultiplied-ready BGR `[B, G, R]` order.
#[derive(Clone, Copy, Debug)]
pub struct FluentPalette {
    pub is_light: bool,
    pub canvas_bg: [u8; 3],
    pub card_bg: [u8; 3],
    pub card_hover: [u8; 3],
    pub card_border: [u8; 3],
    pub text_primary: [u8; 3],
    pub text_secondary: [u8; 3],
    pub control_fill: [u8; 3],
    pub control_hover: [u8; 3],
    pub control_border: [u8; 3],
    pub track_bg: [u8; 3],
    pub toggle_off_border: [u8; 3],
    pub menu_bg: [u8; 3],
    pub menu_hover: [u8; 3],
    pub separator: [u8; 3],
    pub accent: [u8; 3],
    pub accent_hover: [u8; 3],
    pub accent_text: [u8; 3],
    pub danger_hover: [u8; 3],
    pub danger_text: [u8; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct WindowsTheme {
    pub is_light: bool,
    pub accent_bgr: [u8; 3],
    pub build_number: u32,
    pub palette: FluentPalette,
}

impl WindowsTheme {
    pub fn detect() -> Self {
        let is_light = read_reg_dword(
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "AppsUseLightTheme",
        )
        .map(|v| v != 0)
        .unwrap_or(true);

        let raw_accent = read_reg_dword(
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\DWM",
            "AccentColor",
        );

        let accent_bgr = match raw_accent {
            Some(abgr) => {
                let r = (abgr & 0xFF) as u8;
                let g = ((abgr >> 8) & 0xFF) as u8;
                let b = ((abgr >> 16) & 0xFF) as u8;
                if is_light {
                    [b, g, r]
                } else {
                    lighten_bgr([b, g, r], 0.35)
                }
            }
            None => {
                if is_light {
                    [0xd7, 0x78, 0x00] // #0078d7
                } else {
                    [0xff, 0xcd, 0x60] // #60cdff
                }
            }
        };

        let build_number = read_reg_sz(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "CurrentBuildNumber",
        )
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(19044);

        let palette = FluentPalette::for_mode(is_light, accent_bgr);
        Self {
            is_light,
            accent_bgr,
            build_number,
            palette,
        }
    }
}

impl FluentPalette {
    pub fn for_mode(is_light: bool, accent: [u8; 3]) -> Self {
        if is_light {
            Self {
                is_light: true,
                canvas_bg: [0xf3, 0xf3, 0xf3],
                card_bg: [0xff, 0xff, 0xff],
                card_hover: [0xf9, 0xf9, 0xf9],
                card_border: [0xe5, 0xe5, 0xe5],
                text_primary: [0x1a, 0x1a, 0x1a],
                text_secondary: [0x61, 0x61, 0x61],
                control_fill: [0xfb, 0xfb, 0xfb],
                control_hover: [0xf2, 0xf2, 0xf2],
                control_border: [0xd6, 0xd6, 0xd6],
                track_bg: [0x8c, 0x8c, 0x8c],
                toggle_off_border: [0x6e, 0x6e, 0x6e],
                menu_bg: [0xf9, 0xf9, 0xf9],
                menu_hover: [0xeb, 0xeb, 0xeb],
                separator: [0xe4, 0xe4, 0xe4],
                accent,
                accent_hover: darken_bgr(accent, 0.12),
                accent_text: [0xff, 0xff, 0xff],
                danger_hover: [0xe6, 0xe8, 0xfd],
                danger_text: [0x2b, 0x2b, 0xc4],
            }
        } else {
            Self {
                is_light: false,
                canvas_bg: [0x20, 0x20, 0x20],
                card_bg: [0x2c, 0x2c, 0x2c],
                card_hover: [0x35, 0x35, 0x35],
                card_border: [0x3c, 0x3c, 0x3c],
                text_primary: [0xff, 0xff, 0xff],
                text_secondary: [0xb4, 0xb4, 0xb4],
                control_fill: [0x36, 0x36, 0x36],
                control_hover: [0x42, 0x42, 0x42],
                control_border: [0x4c, 0x4c, 0x4c],
                track_bg: [0x74, 0x74, 0x74],
                toggle_off_border: [0x9a, 0x9a, 0x9a],
                menu_bg: [0x2b, 0x2b, 0x2b],
                menu_hover: [0x3a, 0x3a, 0x3a],
                separator: [0x40, 0x40, 0x40],
                accent,
                accent_hover: lighten_bgr(accent, 0.12),
                accent_text: [0x11, 0x11, 0x11],
                danger_hover: [0x28, 0x24, 0x4a],
                danger_text: [0x8b, 0x8b, 0xff],
            }
        }
    }
}

/// Apply Windows 10/11 DWM chrome (dark titlebar, rounded corners on Win11, Mica on Win11 22621+).
/// Returns `true` only when real Mica backdrop succeeded.
pub fn apply_dwm_chrome(hwnd: HWND, theme: &WindowsTheme) -> bool {
    unsafe {
        let dark: BOOL = BOOL(if theme.is_light { 0 } else { 1 });
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(DWMWA_USE_IMMERSIVE_DARK_MODE),
            &dark as *const BOOL as *const c_void,
            size_of::<BOOL>() as u32,
        );

        if theme.build_number >= 22000 {
            let corner = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(DWMWA_WINDOW_CORNER_PREFERENCE),
                &corner as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            );
        }

        if theme.build_number >= 22621 {
            let backdrop = DWMSBT_MAINWINDOW;
            let ok_backdrop = DwmSetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(DWMWA_SYSTEMBACKDROP_TYPE),
                &backdrop as *const u32 as *const c_void,
                size_of::<u32>() as u32,
            )
            .is_ok();
            if ok_backdrop {
                let margins = MARGINS {
                    cxLeftWidth: -1,
                    cxRightWidth: -1,
                    cyTopHeight: -1,
                    cyBottomHeight: -1,
                };
                if DwmExtendFrameIntoClientArea(hwnd, &margins).is_ok() {
                    return true;
                }
            }
        }
    }
    false
}

fn lighten_bgr(bgr: [u8; 3], amount: f32) -> [u8; 3] {
    [
        (bgr[0] as f32 + (255.0 - bgr[0] as f32) * amount).round() as u8,
        (bgr[1] as f32 + (255.0 - bgr[1] as f32) * amount).round() as u8,
        (bgr[2] as f32 + (255.0 - bgr[2] as f32) * amount).round() as u8,
    ]
}

fn darken_bgr(bgr: [u8; 3], amount: f32) -> [u8; 3] {
    [
        (bgr[0] as f32 * (1.0 - amount)).round() as u8,
        (bgr[1] as f32 * (1.0 - amount)).round() as u8,
        (bgr[2] as f32 * (1.0 - amount)).round() as u8,
    ]
}

fn read_reg_dword(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    value: &str,
) -> Option<u32> {
    let sub_w = to_wide_null(subkey);
    let val_w = to_wide_null(value);
    let mut data = 0u32;
    let mut data_size = size_of::<u32>() as u32;
    unsafe {
        let res = RegGetValueW(
            root,
            PCWSTR(sub_w.as_ptr()),
            PCWSTR(val_w.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut c_void),
            Some(&mut data_size),
        );
        if res.is_ok() { Some(data) } else { None }
    }
}

fn read_reg_sz(
    root: windows::Win32::System::Registry::HKEY,
    subkey: &str,
    value: &str,
) -> Option<String> {
    let sub_w = to_wide_null(subkey);
    let val_w = to_wide_null(value);
    let mut buf = [0u16; 64];
    let mut byte_len = (buf.len() * 2) as u32;
    unsafe {
        let res = RegGetValueW(
            root,
            PCWSTR(sub_w.as_ptr()),
            PCWSTR(val_w.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut byte_len),
        );
        if res.is_ok() {
            let char_len = (byte_len as usize / 2).saturating_sub(1);
            Some(String::from_utf16_lossy(&buf[..char_len]))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_theme_and_builds_palettes() {
        let theme = WindowsTheme::detect();
        assert!(theme.build_number > 0);
        let light = FluentPalette::for_mode(true, [0xd7, 0x78, 0x00]);
        let dark = FluentPalette::for_mode(false, [0xff, 0xcd, 0x60]);
        assert!(light.is_light);
        assert!(!dark.is_light);
        assert_ne!(light.canvas_bg, dark.canvas_bg);
    }
}

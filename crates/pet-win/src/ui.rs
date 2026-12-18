use std::path::Path;

use image::imageops::FilterType;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::PCWSTR;

use crate::to_wide_null;

pub fn show_error_dialog(title: &str, message: &str) {
    let title_w = to_wide_null(title);
    let msg_w = to_wide_null(message);
    unsafe {
        let _ = MessageBoxW(
            HWND::default(),
            PCWSTR(msg_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[derive(Clone)]
pub struct MenuVariantItem {
    pub id: String,
    pub display_name: String,
}

#[derive(Clone)]
pub struct MenuToyItem {
    pub id: String,
    pub label: String,
}

pub fn load_tray_icon(png_path: &Path) -> Option<tray_icon::Icon> {
    let img = image::open(png_path).ok()?.to_rgba8();
    let resized = if img.width() > 32 || img.height() > 32 {
        image::imageops::resize(&img, 32, 32, FilterType::Lanczos3)
    } else {
        img
    };
    let (w, h) = (resized.width(), resized.height());
    tray_icon::Icon::from_rgba(resized.into_raw(), w, h).ok()
}

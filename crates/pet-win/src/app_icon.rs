use std::fs;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use pet_core::renderer::PixelBuffer;
use serde::{Deserialize, Serialize};
use windows::Win32::UI::WindowsAndMessaging::{HICON, IMAGE_ICON, LR_LOADFROMFILE, LoadImageW};
use windows::core::PCWSTR;

use crate::to_wide_null;

#[derive(Clone)]
pub struct AppIconEntry {
    pub id: String,
    pub display_name: String,
    pub ico_path: PathBuf,
    pub png_path: PathBuf,
    pub thumb: Option<PixelBuffer>,
}

pub struct AppIconCatalog {
    pub entries: Vec<AppIconEntry>,
}

impl AppIconCatalog {
    pub fn load(assets_dir: &Path) -> Self {
        let icons_dir = assets_dir.join("icons");
        let mut entries = Vec::new();
        if let Ok(rd) = fs::read_dir(&icons_dir) {
            for item in rd.flatten() {
                let path = item.path();
                if path.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("ico")) != Some(true) {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let id = stem.to_string();
                let display_name = friendly_icon_name(&id);
                let png_path = icons_dir.join(format!("{id}.png"));
                let thumb = load_png_thumb(&png_path, 22);
                entries.push(AppIconEntry {
                    id,
                    display_name,
                    ico_path: path,
                    png_path,
                    thumb,
                });
            }
        }
        entries.sort_by_key(|e| match e.id.as_str() {
            "corgi_classic" => (0, e.id.clone()),
            "corgi_tricolor" => (1, e.id.clone()),
            "cat_meo" => (2, e.id.clone()),
            _ => (3, e.id.clone()),
        });
        Self { entries }
    }

    pub fn get(&self, id: &str) -> Option<&AppIconEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn default_entry(&self) -> Option<&AppIconEntry> {
        self.get("corgi_classic").or_else(|| self.entries.first())
    }
}

fn friendly_icon_name(id: &str) -> String {
    match id {
        "corgi_classic" => "Corgi Vàng".to_string(),
        "corgi_tricolor" => "Corgi 3 Màu".to_string(),
        "cat_meo" => "Mèo".to_string(),
        other => other.replace(['_', '-'], " "),
    }
}

fn load_png_thumb(path: &Path, size: u32) -> Option<PixelBuffer> {
    let img = image::open(path).ok()?.to_rgba8();
    let resized = image::imageops::resize(&img, size, size, FilterType::Lanczos3);
    let mut buf = PixelBuffer::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let p = resized.get_pixel(x, y);
            let a = p[3] as u16;
            let idx = ((y * size + x) * 4) as usize;
            if a > 0 {
                buf.data[idx] = ((p[2] as u16 * a + 127) / 255) as u8;
                buf.data[idx + 1] = ((p[1] as u16 * a + 127) / 255) as u8;
                buf.data[idx + 2] = ((p[0] as u16 * a + 127) / 255) as u8;
                buf.data[idx + 3] = a as u8;
            }
        }
    }
    Some(buf)
}

pub fn load_hicon_from_ico(path: &Path, size: i32) -> Option<HICON> {
    let wide = to_wide_null(&path.to_string_lossy());
    unsafe {
        let handle = LoadImageW(
            None,
            PCWSTR(wide.as_ptr()),
            IMAGE_ICON,
            size,
            size,
            LR_LOADFROMFILE,
        )
        .ok()?;
        if handle.is_invalid() {
            None
        } else {
            Some(HICON(handle.0))
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct PersistedSettings {
    app_icon: Option<String>,
}

fn settings_file_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("DesktopPet").join("settings.toml"))
}

pub fn load_saved_icon_id() -> Option<String> {
    let path = settings_file_path()?;
    let text = fs::read_to_string(path).ok()?;
    let parsed: PersistedSettings = toml::from_str(&text).ok()?;
    parsed.app_icon
}

pub fn save_icon_id(id: &str) {
    let Some(path) = settings_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let data = PersistedSettings {
        app_icon: Some(id.to_string()),
    };
    if let Ok(text) = toml::to_string_pretty(&data) {
        let _ = fs::write(path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_generated_icons_and_thumbnails() {
        let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("assets");
        let catalog = AppIconCatalog::load(&assets);
        assert!(catalog.get("corgi_classic").is_some());
        assert!(catalog.get("corgi_tricolor").is_some());
        assert!(catalog.get("cat_meo").is_some());
        assert!(catalog.get("corgi_classic").unwrap().thumb.is_some());
        assert_eq!(catalog.entries[0].id, "corgi_classic");
    }
}

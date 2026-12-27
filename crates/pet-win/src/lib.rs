pub mod app_icon;
pub mod audio;
pub mod capture;
pub mod desktop;
pub mod dpi;
pub mod fluent_draw;
pub mod fluent_menu;
pub mod fluent_settings;
pub mod host;
pub mod input;
pub mod layered_window;
pub mod theme;
pub mod ui;

pub use ui::show_error_dialog;

pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

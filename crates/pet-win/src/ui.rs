use std::mem::size_of;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, HICON, IDI_APPLICATION, LoadIconW, MB_ICONERROR, MB_OK, MessageBoxW, WM_APP,
};
use windows::core::PCWSTR;

use crate::to_wide_null;

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 1;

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

pub struct TrayIcon {
    nid: NOTIFYICONDATAW,
    added: bool,
    owned_icon: Option<HICON>,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, tooltip: &str, initial_icon: Option<HICON>) -> Self {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY_CALLBACK,
            ..Default::default()
        };
        unsafe {
            if let Some(icon) = initial_icon {
                nid.hIcon = icon;
            } else if let Ok(icon) = LoadIconW(None, IDI_APPLICATION) {
                nid.hIcon = icon;
            }
            let tip_utf16: Vec<u16> = tooltip.encode_utf16().collect();
            let copy_len = tip_utf16.len().min(nid.szTip.len() - 1);
            nid.szTip[..copy_len].copy_from_slice(&tip_utf16[..copy_len]);
            let added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
            Self {
                nid,
                added,
                owned_icon: initial_icon,
            }
        }
    }

    pub fn set_icon(&mut self, icon: HICON) {
        self.nid.hIcon = icon;
        self.nid.uFlags = NIF_ICON;
        if self.added {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &self.nid);
            }
        }
        if let Some(old) = self.owned_icon.replace(icon) {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.added {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
            }
            if let Some(icon) = self.owned_icon.take() {
                let _ = DestroyIcon(icon);
            }
        }
    }
}

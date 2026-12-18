use std::ffi::c_void;
use std::mem::size_of;

use pet_core::world::{DesktopSnapshot, Platform, WorkArea};
use pet_platform::DesktopProvider;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsWindowVisible, SM_CXSCREEN, SM_CYSCREEN,
};

const DESKTOP_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
];

pub struct WinDesktopProvider {
    pid: u32,
}

impl WinDesktopProvider {
    pub fn new() -> Self {
        Self {
            pid: std::process::id(),
        }
    }
}

impl Default for WinDesktopProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl DesktopProvider for WinDesktopProvider {
    fn snapshot(&mut self) -> DesktopSnapshot {
        let mut areas: Vec<WorkArea> = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(collect_monitor_proc),
                LPARAM(&mut areas as *mut Vec<WorkArea> as isize),
            );
        }
        if areas.is_empty() {
            let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(800);
            let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(600);
            areas.push(WorkArea {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            });
        }

        let min_x = areas.iter().map(|a| a.left).min().unwrap_or(0);
        let min_y = areas.iter().map(|a| a.top).min().unwrap_or(0);
        let max_x = areas.iter().map(|a| a.right).max().unwrap_or(1920);
        let max_y = areas.iter().map(|a| a.bottom).max().unwrap_or(1080);

        let mut ctx = EnumWindowsCtx {
            pid: self.pid,
            min_x,
            min_y,
            max_x,
            max_y,
            windows: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(
                Some(collect_window_proc),
                LPARAM(&mut ctx as *mut EnumWindowsCtx as isize),
            );
        }

        let primary = areas[0];
        let floor = Platform {
            handle: 0,
            left: primary.left,
            top: primary.bottom,
            right: primary.right,
            bottom: primary.bottom,
        };
        DesktopSnapshot {
            width: max_x - min_x,
            height: max_y - min_y,
            floor,
            windows: ctx.windows,
            work_areas: areas,
        }
    }
}

struct EnumWindowsCtx {
    pid: u32,
    min_x: i32,
    min_y: i32,
    max_x: i32,
    max_y: i32,
    windows: Vec<Platform>,
}

unsafe extern "system" fn collect_monitor_proc(
    monitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let areas = &mut *(lparam.0 as *mut Vec<WorkArea>);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(monitor, &mut info).as_bool() {
        let wa = WorkArea {
            left: info.rcWork.left,
            top: info.rcWork.top,
            right: info.rcWork.right,
            bottom: info.rcWork.bottom,
        };
        if (info.dwFlags & 1) != 0 {
            areas.insert(0, wa);
        } else {
            areas.push(wa);
        }
    }
    BOOL(1)
}

unsafe extern "system" fn collect_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumWindowsCtx);
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }

    let mut owner_pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut owner_pid));
    if owner_pid == ctx.pid {
        return BOOL(1);
    }

    let mut class_buf = [0u16; 128];
    let len = GetClassNameW(hwnd, &mut class_buf);
    if len > 0 {
        let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
        if DESKTOP_CLASSES.contains(&class_name.as_str()) {
            return BOOL(1);
        }
    }

    let mut cloaked = 0u32;
    let _ = DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut c_void,
        size_of::<u32>() as u32,
    );
    if cloaked != 0 {
        return BOOL(1);
    }

    let mut rect = RECT::default();
    let dwm_ok = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut rect as *mut RECT as *mut c_void,
        size_of::<RECT>() as u32,
    )
    .is_ok();
    if !dwm_ok && GetWindowRect(hwnd, &mut rect).is_err() {
        return BOOL(1);
    }

    let left = rect.left.max(ctx.min_x);
    let right = rect.right.min(ctx.max_x);
    if right - left < 100
        || rect.bottom - rect.top < 70
        || rect.top < ctx.min_y
        || rect.top >= ctx.max_y
    {
        return BOOL(1);
    }

    ctx.windows.push(Platform {
        handle: hwnd.0 as u64,
        left,
        top: rect.top,
        right,
        bottom: rect.bottom.min(ctx.max_y),
    });
    BOOL(1)
}

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::OnceLock;

use pet_core::renderer::PixelBuffer;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
    HBITMAP, HDC, ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetCursorPos, GetWindowLongPtrW, IDC_ARROW, LoadCursorW, PostQuitMessage, RegisterClassExW,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WM_CLOSE, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_RBUTTONUP, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};
use windows::core::PCWSTR;

use crate::to_wide_null;

#[derive(Debug, Clone)]
pub enum SurfaceInputEvent {
    MouseDown {
        pet_id: u64,
        local_x: i32,
        local_y: i32,
        screen_x: i32,
        screen_y: i32,
    },
    MouseMove {
        pet_id: u64,
        local_x: i32,
        local_y: i32,
        screen_x: i32,
        screen_y: i32,
        left_down: bool,
    },
    MouseUp {
        pet_id: u64,
        screen_x: i32,
    },
    RightClick {
        pet_id: u64,
        screen_x: i32,
        screen_y: i32,
    },
    EscapePressed,
}

struct WindowUserData {
    pet_id: Option<u64>,
    queue: Rc<RefCell<Vec<SurfaceInputEvent>>>,
}

static SURFACE_CLASS: OnceLock<Vec<u16>> = OnceLock::new();

fn ensure_surface_class() -> PCWSTR {
    let wide = SURFACE_CLASS.get_or_init(|| {
        let name = to_wide_null("DesktopPetLayeredSurface");
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(surface_wnd_proc),
                hInstance: hinst.into(),
                hCursor: cursor,
                lpszClassName: PCWSTR(name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        }
        name
    });
    PCWSTR(wide.as_ptr())
}

pub struct LayeredSurfaceWindow {
    pub hwnd: HWND,
    mem_dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    dib_w: u32,
    dib_h: u32,
    pos: Option<(i32, i32)>,
    visible: bool,
    _user_data: Box<WindowUserData>,
}

impl LayeredSurfaceWindow {
    pub fn new(
        title: &str,
        pet_id: Option<u64>,
        click_through: bool,
        queue: Rc<RefCell<Vec<SurfaceInputEvent>>>,
        width: u32,
        height: u32,
        x: i32,
        y: i32,
    ) -> Result<Self, String> {
        let class_name = ensure_surface_class();
        let title_w = to_wide_null(title);
        let mut user_data = Box::new(WindowUserData { pet_id, queue });
        let user_ptr = &mut *user_data as *mut WindowUserData as *const c_void;

        let mut ex_style = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if click_through {
            ex_style |= WS_EX_TRANSPARENT;
        }

        let hwnd = unsafe {
            let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            CreateWindowExW(
                ex_style,
                class_name,
                PCWSTR(title_w.as_ptr()),
                WS_POPUP,
                x,
                y,
                width.max(1) as i32,
                height.max(1) as i32,
                None,
                None,
                hinst,
                Some(user_ptr),
            )
            .map_err(|e| format!("CreateWindowExW failed: {e}"))?
        };

        let mem_dc = unsafe {
            let screen_dc = GetDC(None);
            let dc = CreateCompatibleDC(screen_dc);
            ReleaseDC(None, screen_dc);
            if dc.is_invalid() {
                let _ = DestroyWindow(hwnd);
                return Err("CreateCompatibleDC failed".into());
            }
            dc
        };

        Ok(Self {
            hwnd,
            mem_dc,
            bitmap: HBITMAP::default(),
            bits: std::ptr::null_mut(),
            dib_w: 0,
            dib_h: 0,
            pos: None,
            visible: false,
            _user_data: user_data,
        })
    }

    fn ensure_dib(&mut self, w: u32, h: u32) -> Result<(), String> {
        if !self.bitmap.is_invalid() && self.dib_w == w && self.dib_h == h {
            return Ok(());
        }
        unsafe {
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap);
                self.bitmap = HBITMAP::default();
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32), // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|e| format!("CreateDIBSection failed: {e}"))?;
            if bmp.is_invalid() || bits.is_null() {
                return Err("CreateDIBSection returned invalid handle".into());
            }
            SelectObject(self.mem_dc, bmp);
            self.bitmap = bmp;
            self.bits = bits as *mut u8;
            self.dib_w = w;
            self.dib_h = h;
        }
        Ok(())
    }

    pub fn upload_bgra(&mut self, buf: &PixelBuffer, x: i32, y: i32) -> Result<(), String> {
        let w = buf.width.max(1);
        let h = buf.height.max(1);
        self.ensure_dib(w, h)?;
        unsafe {
            let expected = (w * h * 4) as usize;
            if buf.data.len() >= expected {
                std::ptr::copy_nonoverlapping(buf.data.as_ptr(), self.bits, expected);
            }
            let screen_dc = GetDC(None);
            let dst_pt = POINT { x, y };
            let src_pt = POINT { x: 0, y: 0 };
            let size = SIZE {
                cx: w as i32,
                cy: h as i32,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let res = UpdateLayeredWindow(
                self.hwnd,
                screen_dc,
                Some(&dst_pt),
                Some(&size),
                self.mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            ReleaseDC(None, screen_dc);
            res.map_err(|e| format!("UpdateLayeredWindow failed: {e}"))?;
        }
        self.pos = Some((x, y));
        if !self.visible {
            self.show();
        }
        Ok(())
    }

    pub fn move_only(&mut self, x: i32, y: i32) {
        if self.pos == Some((x, y)) {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        self.pos = Some((x, y));
    }

    pub fn show(&mut self) {
        if !self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.visible = true;
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }
}

impl Drop for LayeredSurfaceWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap);
            }
            if !self.mem_dc.is_invalid() {
                let _ = DeleteDC(self.mem_dc);
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 as i32 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

fn screen_cursor() -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}

unsafe extern "system" fn surface_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowUserData;
    if !ptr.is_null() {
        let data = &*ptr;
        if let Some(pet_id) = data.pet_id {
            match msg {
                WM_LBUTTONDOWN => {
                    SetCapture(hwnd);
                    let (lx, ly) = lparam_xy(lparam);
                    let (sx, sy) = screen_cursor();
                    data.queue.borrow_mut().push(SurfaceInputEvent::MouseDown {
                        pet_id,
                        local_x: lx,
                        local_y: ly,
                        screen_x: sx,
                        screen_y: sy,
                    });
                    return LRESULT(0);
                }
                WM_MOUSEMOVE => {
                    let (lx, ly) = lparam_xy(lparam);
                    let (sx, sy) = screen_cursor();
                    let left_down = (wparam.0 & 0x0001) != 0; // MK_LBUTTON
                    data.queue.borrow_mut().push(SurfaceInputEvent::MouseMove {
                        pet_id,
                        local_x: lx,
                        local_y: ly,
                        screen_x: sx,
                        screen_y: sy,
                        left_down,
                    });
                    return LRESULT(0);
                }
                WM_LBUTTONUP => {
                    let _ = ReleaseCapture();
                    let (sx, _) = screen_cursor();
                    data.queue
                        .borrow_mut()
                        .push(SurfaceInputEvent::MouseUp { pet_id, screen_x: sx });
                    return LRESULT(0);
                }
                WM_RBUTTONUP => {
                    let (sx, sy) = screen_cursor();
                    data.queue.borrow_mut().push(SurfaceInputEvent::RightClick {
                        pet_id,
                        screen_x: sx,
                        screen_y: sy,
                    });
                    return LRESULT(0);
                }
                WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
                    data.queue.borrow_mut().push(SurfaceInputEvent::EscapePressed);
                    return LRESULT(0);
                }
                WM_CLOSE => {
                    PostQuitMessage(0);
                    return LRESULT(0);
                }
                _ => {}
            }
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

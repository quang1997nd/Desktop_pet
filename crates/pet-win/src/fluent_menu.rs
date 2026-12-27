use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use pet_core::behaviors::MAX_PETS;
use pet_core::renderer::PixelBuffer;
use pet_core::world::WorkArea;
use pet_platform::PlatformEvent;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
    HBITMAP, HDC, ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, IDC_ARROW,
    LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOW, SetForegroundWindow, SetWindowLongPtrW,
    ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WM_ACTIVATE, WM_KEYDOWN, WM_KILLFOCUS,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::PCWSTR;

use crate::fluent_draw::{
    FluentFonts, RectI, draw_menu_icon, draw_soft_shadow, draw_text, fill_rect,
    fill_rounded_rect, measure_text, stroke_rounded_rect,
};
use crate::theme::WindowsTheme;
use crate::to_wide_null;
use crate::ui::{MenuToyItem, MenuVariantItem};

const MENU_W: i32 = 268;
const ADD_BUTTON_W: i32 = 64;
const SHADOW_PAD: i32 = 12;
const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FlyoutHover {
    Row(usize),
    VariantSwitch(usize),
    VariantSpawn(usize),
}

#[derive(Clone)]
enum MenuRowKind {
    Action {
        icon: String,
        label: String,
        badge_on: Option<bool>,
        danger: bool,
        disabled: bool,
        event: PlatformEvent,
    },
    VariantRow {
        label: String,
        active: bool,
        switch_rect: RectI,
        spawn_rect: RectI,
        spawn_disabled: bool,
        switch_event: PlatformEvent,
        spawn_event: PlatformEvent,
    },
    SectionHeader(String),
    Divider,
}

#[derive(Clone)]
struct MenuRowLayout {
    rect: RectI,
    kind: MenuRowKind,
}

struct FlyoutInternal {
    hwnd: HWND,
    mem_dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    dib_w: u32,
    dib_h: u32,
    visible: bool,
    theme: WindowsTheme,
    fonts: Arc<FluentFonts>,
    buffer: PixelBuffer,
    rows: Vec<MenuRowLayout>,
    hover: Option<FlyoutHover>,
    tracking_leave: bool,
    pos: (i32, i32),
    events: Rc<RefCell<Vec<PlatformEvent>>>,
}

static FLYOUT_CLASS: OnceLock<Vec<u16>> = OnceLock::new();

fn ensure_flyout_class() -> PCWSTR {
    let wide = FLYOUT_CLASS.get_or_init(|| {
        let name = to_wide_null("DesktopPetFluentFlyout");
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(flyout_wnd_proc),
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

pub struct FluentFlyoutMenu {
    state: Box<FlyoutInternal>,
}

impl FluentFlyoutMenu {
    pub fn new(
        events: Rc<RefCell<Vec<PlatformEvent>>>,
        fonts: Arc<FluentFonts>,
    ) -> Result<Self, String> {
        let class_name = ensure_flyout_class();
        let title = to_wide_null("Desktop Pet Menu");
        let mem_dc = unsafe {
            let sdc = GetDC(None);
            let dc = CreateCompatibleDC(sdc);
            ReleaseDC(None, sdc);
            dc
        };
        if mem_dc.is_invalid() {
            return Err("CreateCompatibleDC failed for FluentFlyoutMenu".into());
        }

        let mut internal = Box::new(FlyoutInternal {
            hwnd: HWND::default(),
            mem_dc,
            bitmap: HBITMAP::default(),
            bits: std::ptr::null_mut(),
            dib_w: 0,
            dib_h: 0,
            visible: false,
            theme: WindowsTheme::detect(),
            fonts,
            buffer: PixelBuffer::new(1, 1),
            rows: Vec::new(),
            hover: None,
            tracking_leave: false,
            pos: (0, 0),
            events,
        });
        let ptr = &mut *internal as *mut FlyoutInternal as *const c_void;

        let hwnd = unsafe {
            let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name,
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                hinst,
                Some(ptr),
            )
            .map_err(|e| format!("Create FluentFlyoutMenu failed: {e}"))?
        };
        internal.hwnd = hwnd;

        Ok(Self { state: internal })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_at(
        &mut self,
        x: i32,
        y: i32,
        area: WorkArea,
        pet_id: u64,
        pet_count: usize,
        laser_active: bool,
        music_enabled: bool,
        toys: &[MenuToyItem],
        current_variant_id: &str,
        variants: &[MenuVariantItem],
    ) {
        self.state.theme = WindowsTheme::detect();
        self.state.hover = None;
        self.state.build_rows(
            pet_id,
            pet_count,
            laser_active,
            music_enabled,
            toys,
            current_variant_id,
            variants,
        );

        let card_h = self
            .state
            .rows
            .last()
            .map(|r| r.rect.y + r.rect.h + 8 - SHADOW_PAD)
            .unwrap_or(100);
        let total_w = (MENU_W + SHADOW_PAD * 2) as u32;
        let total_h = (card_h + SHADOW_PAD * 2) as u32;

        // Clamp card within active monitor WorkArea
        let mut card_x = x;
        let mut card_y = y - card_h;
        if card_x + MENU_W > area.right {
            card_x = area.right - MENU_W - 6;
        }
        if card_x < area.left {
            card_x = area.left + 6;
        }
        if card_y < area.top {
            card_y = y.min(area.bottom - card_h - 6).max(area.top + 6);
        }
        if card_y + card_h > area.bottom {
            card_y = (area.bottom - card_h - 6).max(area.top + 6);
        }

        self.state.pos = (card_x - SHADOW_PAD, card_y - SHADOW_PAD);
        self.state.render_and_upload(total_w, total_h);

        unsafe {
            let _ = ShowWindow(self.state.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.state.hwnd);
        }
        self.state.visible = true;
    }

    pub fn hide(&mut self) {
        if self.state.visible {
            unsafe {
                let _ = ShowWindow(self.state.hwnd, SW_HIDE);
            }
            self.state.visible = false;
        }
    }

    pub fn render_buffer(&self) -> &PixelBuffer {
        &self.state.buffer
    }
}

impl Drop for FluentFlyoutMenu {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.state.hwnd);
            if !self.state.bitmap.is_invalid() {
                let _ = DeleteObject(self.state.bitmap);
            }
            if !self.state.mem_dc.is_invalid() {
                let _ = DeleteDC(self.state.mem_dc);
            }
        }
    }
}

impl FlyoutInternal {
    #[allow(clippy::too_many_arguments)]
    fn build_rows(
        &mut self,
        pet_id: u64,
        pet_count: usize,
        laser_active: bool,
        music_enabled: bool,
        toys: &[MenuToyItem],
        current_variant_id: &str,
        variants: &[MenuVariantItem],
    ) {
        self.rows.clear();
        let mut cy = SHADOW_PAD + 8;

        fn push_action(
            rows: &mut Vec<MenuRowLayout>,
            cy: &mut i32,
            icon: &str,
            label: String,
            badge_on: Option<bool>,
            danger: bool,
            disabled: bool,
            event: PlatformEvent,
        ) {
            let rect = RectI::new(SHADOW_PAD + 6, *cy, MENU_W - 12, 34);
            *cy += 36;
            rows.push(MenuRowLayout {
                rect,
                kind: MenuRowKind::Action {
                    icon: icon.to_string(),
                    label,
                    badge_on,
                    danger,
                    disabled,
                    event,
                },
            });
        }

        push_action(
            &mut self.rows,
            &mut cy,
            "settings",
            "Cài đặt".into(),
            None,
            false,
            false,
            PlatformEvent::OpenSettings { pet_id },
        );

        push_action(
            &mut self.rows,
            &mut cy,
            "laser",
            "Laser (Ctrl+Shift+L)".into(),
            Some(laser_active),
            false,
            false,
            PlatformEvent::ToggleLaser,
        );

        for toy in toys {
            push_action(
                &mut self.rows,
                &mut cy,
                "toy",
                toy.label.clone(),
                None,
                false,
                false,
                PlatformEvent::DropToy {
                    pet_id,
                    toy_id: toy.id.clone(),
                },
            );
        }

        push_action(
            &mut self.rows,
            &mut cy,
            "music",
            "Nghe nhạc".into(),
            Some(music_enabled),
            false,
            false,
            PlatformEvent::ToggleMusic,
        );

        self.rows.push(MenuRowLayout {
            rect: RectI::new(SHADOW_PAD + 12, cy + 3, MENU_W - 24, 1),
            kind: MenuRowKind::Divider,
        });
        cy += 8;

        self.rows.push(MenuRowLayout {
            rect: RectI::new(SHADOW_PAD + 14, cy + 2, MENU_W - 28, 18),
            kind: MenuRowKind::SectionHeader("Chọn thú cưng".into()),
        });
        cy += 22;

        let spawn_disabled = pet_count >= MAX_PETS;
        for v in variants {
            let row_rect = RectI::new(SHADOW_PAD + 6, cy, MENU_W - 12, 34);
            let spawn_rect = RectI::new(
                row_rect.x + row_rect.w - ADD_BUTTON_W,
                cy + 1,
                ADD_BUTTON_W,
                32,
            );
            let switch_rect = RectI::new(row_rect.x, cy, spawn_rect.x - row_rect.x - 6, 34);
            cy += 36;
            self.rows.push(MenuRowLayout {
                rect: row_rect,
                kind: MenuRowKind::VariantRow {
                    label: v.display_name.clone(),
                    active: v.id == current_variant_id,
                    switch_rect,
                    spawn_rect,
                    spawn_disabled,
                    switch_event: PlatformEvent::SwitchPetVariant {
                        pet_id,
                        variant_id: v.id.clone(),
                    },
                    spawn_event: PlatformEvent::SpawnVariant {
                        variant_id: v.id.clone(),
                        near_pet_id: Some(pet_id),
                    },
                },
            });
        }

        self.rows.push(MenuRowLayout {
            rect: RectI::new(SHADOW_PAD + 12, cy + 3, MENU_W - 24, 1),
            kind: MenuRowKind::Divider,
        });
        cy += 8;

        if pet_count > 1 {
            push_action(
                &mut self.rows,
                &mut cy,
                "remove",
                "Thu hồi thú cưng này".into(),
                None,
                false,
                false,
                PlatformEvent::RemovePet { pet_id },
            );
        }

        push_action(
            &mut self.rows,
            &mut cy,
            "exit",
            "Thoát ứng dụng".into(),
            None,
            true,
            false,
            PlatformEvent::Quit,
        );
    }

    fn ensure_dib(&mut self, w: u32, h: u32) -> bool {
        if !self.bitmap.is_invalid() && self.dib_w == w && self.dib_h == h {
            return true;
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
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(self.mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                return false;
            };
            if bmp.is_invalid() || bits.is_null() {
                return false;
            }
            SelectObject(self.mem_dc, bmp);
            self.bitmap = bmp;
            self.bits = bits as *mut u8;
            self.dib_w = w;
            self.dib_h = h;
            true
        }
    }

    fn render_and_upload(&mut self, w: u32, h: u32) {
        if self.buffer.width != w || self.buffer.height != h {
            self.buffer = PixelBuffer::new(w, h);
        } else {
            self.buffer.clear();
        }
        let pal = self.theme.palette;
        let card_rect = RectI::new(
            SHADOW_PAD,
            SHADOW_PAD,
            w as i32 - SHADOW_PAD * 2,
            h as i32 - SHADOW_PAD * 2,
        );

        draw_soft_shadow(&mut self.buffer, card_rect, 10.0, 9);
        fill_rounded_rect(&mut self.buffer, card_rect, 10.0, pal.menu_bg, 250);
        stroke_rounded_rect(&mut self.buffer, card_rect, 10.0, 1.0, pal.card_border, 255);

        for (i, row) in self.rows.iter().enumerate() {
            match &row.kind {
                MenuRowKind::Divider => {
                    fill_rect(&mut self.buffer, row.rect, pal.separator, 255);
                }
                MenuRowKind::SectionHeader(title) => {
                    draw_text(
                        &mut self.buffer,
                        &self.fonts,
                        title,
                        row.rect.x,
                        row.rect.y,
                        11.5,
                        true,
                        pal.text_secondary,
                    );
                }
                MenuRowKind::Action {
                    icon,
                    label,
                    badge_on,
                    danger,
                    disabled,
                    ..
                } => {
                    let hovered = self.hover == Some(FlyoutHover::Row(i)) && !disabled;
                    if hovered {
                        let bg = if *danger {
                            pal.danger_hover
                        } else {
                            pal.menu_hover
                        };
                        fill_rounded_rect(&mut self.buffer, row.rect, 6.0, bg, 255);
                    }
                    let text_col = if *disabled {
                        pal.text_secondary
                    } else if *danger && hovered {
                        pal.danger_text
                    } else {
                        pal.text_primary
                    };
                    let icon_col = if *danger {
                        pal.danger_text
                    } else if *disabled {
                        pal.text_secondary
                    } else {
                        pal.accent
                    };
                    draw_menu_icon(
                        &mut self.buffer,
                        row.rect.x + 16,
                        row.rect.y + row.rect.h / 2,
                        icon,
                        icon_col,
                    );
                    draw_text(
                        &mut self.buffer,
                        &self.fonts,
                        label,
                        row.rect.x + 34,
                        row.rect.y + 9,
                        13.5,
                        false,
                        text_col,
                    );
                    if let Some(on) = badge_on {
                        let badge_txt = if *on { "BẬT" } else { "TẮT" };
                        let bw = measure_text(&self.fonts, badge_txt, 10.5, true) + 12;
                        let br = RectI::new(
                            row.rect.x + row.rect.w - bw - 8,
                            row.rect.y + 7,
                            bw,
                            20,
                        );
                        let (bbg, bfg) = if *on {
                            (pal.accent, pal.accent_text)
                        } else {
                            (pal.control_fill, pal.text_secondary)
                        };
                        fill_rounded_rect(&mut self.buffer, br, 5.0, bbg, 255);
                        if !*on {
                            stroke_rounded_rect(&mut self.buffer, br, 5.0, 1.0, pal.card_border, 255);
                        }
                        draw_text(
                            &mut self.buffer,
                            &self.fonts,
                            badge_txt,
                            br.x + 6,
                            br.y + 3,
                            10.5,
                            true,
                            bfg,
                        );
                    }
                }
                MenuRowKind::VariantRow {
                    label,
                    active,
                    switch_rect,
                    spawn_rect,
                    spawn_disabled,
                    ..
                } => {
                    let switch_hovered =
                        self.hover == Some(FlyoutHover::VariantSwitch(i)) && !active;
                    let spawn_hovered =
                        self.hover == Some(FlyoutHover::VariantSpawn(i)) && !spawn_disabled;
                    if *active {
                        fill_rounded_rect(&mut self.buffer, *switch_rect, 6.0, pal.control_fill, 255);
                    } else if switch_hovered {
                        fill_rounded_rect(&mut self.buffer, *switch_rect, 6.0, pal.menu_hover, 255);
                    }

                    let icon_name = if *active { "check" } else { "dot" };
                    let icon_col = if *active {
                        pal.accent
                    } else {
                        pal.text_secondary
                    };
                    draw_menu_icon(
                        &mut self.buffer,
                        switch_rect.x + 16,
                        switch_rect.y + switch_rect.h / 2,
                        icon_name,
                        icon_col,
                    );
                    draw_text(
                        &mut self.buffer,
                        &self.fonts,
                        label,
                        switch_rect.x + 34,
                        switch_rect.y + 9,
                        13.5,
                        *active,
                        pal.text_primary,
                    );

                    let spawn_bg = if spawn_hovered {
                        pal.menu_hover
                    } else {
                        pal.control_fill
                    };
                    fill_rounded_rect(&mut self.buffer, *spawn_rect, 6.0, spawn_bg, 255);
                    stroke_rounded_rect(&mut self.buffer, *spawn_rect, 6.0, 1.0, pal.card_border, 255);
                    let add_label = "Thêm";
                    let add_text_w = measure_text(&self.fonts, add_label, 12.0, true);
                    draw_text(
                        &mut self.buffer,
                        &self.fonts,
                        add_label,
                        spawn_rect.x + (spawn_rect.w - add_text_w) / 2,
                        spawn_rect.y + 8,
                        12.0,
                        true,
                        if *spawn_disabled { pal.text_secondary } else { pal.accent },
                    );
                }
            }
        }

        if !self.ensure_dib(w, h) {
            return;
        }
        unsafe {
            let expected = (w * h * 4) as usize;
            if self.buffer.data.len() >= expected {
                std::ptr::copy_nonoverlapping(self.buffer.data.as_ptr(), self.bits, expected);
            }
            let screen_dc = GetDC(None);
            let dst_pt = POINT {
                x: self.pos.0,
                y: self.pos.1,
            };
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
            let _ = UpdateLayeredWindow(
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
        }
    }

    fn hit_target(&self, x: i32, y: i32) -> Option<FlyoutHover> {
        for (i, r) in self.rows.iter().enumerate() {
            match &r.kind {
                MenuRowKind::Action { disabled: false, .. } if r.rect.contains(x, y) => {
                    return Some(FlyoutHover::Row(i));
                }
                MenuRowKind::VariantRow {
                    active,
                    switch_rect,
                    spawn_rect,
                    spawn_disabled,
                    ..
                } => {
                    if !spawn_disabled && spawn_rect.contains(x, y) {
                        return Some(FlyoutHover::VariantSpawn(i));
                    }
                    if !active && switch_rect.contains(x, y) {
                        return Some(FlyoutHover::VariantSwitch(i));
                    }
                }
                _ => {}
            }
        }
        None
    }
}

fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 as i32 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

unsafe extern "system" fn flyout_wnd_proc(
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

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut FlyoutInternal;
    if !ptr.is_null() {
        let st = &mut *ptr;
        match msg {
            WM_ACTIVATE => {
                if (wparam.0 & 0xFFFF) == 0 && st.visible {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    st.visible = false;
                }
                return LRESULT(0);
            }
            WM_KILLFOCUS => {
                if st.visible {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    st.visible = false;
                }
                return LRESULT(0);
            }
            WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
                let _ = ShowWindow(hwnd, SW_HIDE);
                st.visible = false;
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                if !st.tracking_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme).is_ok() {
                        st.tracking_leave = true;
                    }
                }
                let (x, y) = lparam_xy(lparam);
                let hit = st.hit_target(x, y);
                if hit != st.hover {
                    st.hover = hit;
                    let w = st.buffer.width;
                    let h = st.buffer.height;
                    st.render_and_upload(w, h);
                }
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                st.tracking_leave = false;
                if st.hover.is_some() {
                    st.hover = None;
                    let w = st.buffer.width;
                    let h = st.buffer.height;
                    st.render_and_upload(w, h);
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                let (x, y) = lparam_xy(lparam);
                if let Some(target) = st.hit_target(x, y) {
                    match target {
                        FlyoutHover::Row(idx) => {
                            if let MenuRowKind::Action { event, .. } = &st.rows[idx].kind {
                                st.events.borrow_mut().push(event.clone());
                            }
                        }
                        FlyoutHover::VariantSwitch(idx) => {
                            if let MenuRowKind::VariantRow { switch_event, .. } = &st.rows[idx].kind {
                                st.events.borrow_mut().push(switch_event.clone());
                            }
                        }
                        FlyoutHover::VariantSpawn(idx) => {
                            if let MenuRowKind::VariantRow { spawn_event, .. } = &st.rows[idx].kind {
                                st.events.borrow_mut().push(spawn_event.clone());
                            }
                        }
                    }
                }
                let _ = ShowWindow(hwnd, SW_HIDE);
                st.visible = false;
                return LRESULT(0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

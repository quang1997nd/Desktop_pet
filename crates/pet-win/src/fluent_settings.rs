use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

use pet_core::atlas::LoadedSkin;
use pet_core::behaviors::{MAX_PETS, PetSettingsState};
use pet_core::renderer::PixelBuffer;
use pet_platform::PlatformEvent;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, GetDC, HBITMAP, HDC,
    InvalidateRect, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetWindowLongPtrW, HICON, ICON_BIG, ICON_SMALL, IDC_ARROW, IsWindowVisible, LoadCursorW,
    RegisterClassExW, SW_HIDE, SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW,
    ShowWindow, WINDOW_EX_STYLE, WM_CLOSE, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT, WM_SETICON, WM_SETTINGCHANGE, WNDCLASSEXW, WS_CAPTION,
    WS_OVERLAPPED, WS_SYSMENU,
};
use windows::core::PCWSTR;

use crate::app_icon::AppIconEntry;
use crate::fluent_draw::{
    FluentFonts, RectI, blit_sprite_fit, draw_fluent_slider, draw_text, draw_toggle_switch,
    draw_pill_button, fill_rect, fill_rounded_rect, measure_text, stroke_rounded_rect,
};
use crate::theme::{WindowsTheme, apply_dwm_chrome};
use crate::to_wide_null;
use crate::ui::MenuVariantItem;

pub const SETTINGS_W: u32 = 448;
pub const SETTINGS_H: u32 = 672;
const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    SwitchVariant(usize),
    SizeSlider,
    ChaseToggle,
    EdgeToggle,
    EdgeSlider,
    SpawnVariant(usize),
    AppIcon(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragTarget {
    SizeSlider,
    EdgeSlider,
}

#[derive(Clone)]
pub struct SettingsViewModel {
    pub pet_id: u64,
    pub current_variant_id: String,
    pub current_variant_name: String,
    pub variants: Vec<MenuVariantItem>,
    pub preview_skin: Option<Arc<LoadedSkin>>,
    pub state: PetSettingsState,
    pub pet_count: usize,
    pub app_icons: Vec<AppIconEntry>,
    pub current_app_icon: String,
}

impl Default for SettingsViewModel {
    fn default() -> Self {
        Self {
            pet_id: 0,
            current_variant_id: "cat/meo_01".into(),
            current_variant_name: "Mèo 01".into(),
            variants: Vec::new(),
            preview_skin: None,
            state: PetSettingsState {
                size_percent: 100,
                chase_cursor: false,
                edge_enabled: true,
                edge_threshold: 28,
            },
            pet_count: 1,
            app_icons: Vec::new(),
            current_app_icon: "corgi_classic".into(),
        }
    }
}

struct SettingsLayout {
    switch_pills: Vec<RectI>,
    size_slider: RectI,
    chase_toggle: RectI,
    edge_toggle: RectI,
    edge_slider: RectI,
    spawn_pills: Vec<RectI>,
    icon_pills: Vec<RectI>,
}

struct SettingsInternal {
    hwnd: HWND,
    mem_dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    theme: WindowsTheme,
    use_mica: bool,
    fonts: Arc<FluentFonts>,
    buffer: PixelBuffer,
    vm: SettingsViewModel,
    hover: Option<HoverTarget>,
    dragging: Option<DragTarget>,
    tracking_leave: bool,
    events: Rc<RefCell<Vec<PlatformEvent>>>,
}

static FLUENT_SETTINGS_CLASS: OnceLock<Vec<u16>> = OnceLock::new();

fn ensure_settings_class() -> PCWSTR {
    let wide = FLUENT_SETTINGS_CLASS.get_or_init(|| {
        let name = to_wide_null("DesktopPetFluentSettings");
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(fluent_settings_wnd_proc),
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

pub struct FluentSettingsWindow {
    pub hwnd: HWND,
    state: Box<SettingsInternal>,
}

impl FluentSettingsWindow {
    pub fn new(
        events: Rc<RefCell<Vec<PlatformEvent>>>,
        fonts: Arc<FluentFonts>,
    ) -> Result<Self, String> {
        let class_name = ensure_settings_class();
        let title = to_wide_null("Cài đặt Desktop Pet");
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let mut wr = RECT {
            left: 0,
            top: 0,
            right: SETTINGS_W as i32,
            bottom: SETTINGS_H as i32,
        };
        unsafe {
            let _ = AdjustWindowRectEx(&mut wr, style, false, WINDOW_EX_STYLE(0));
        }
        let win_w = wr.right - wr.left;
        let win_h = wr.bottom - wr.top;

        let theme = WindowsTheme::detect();
        let mem_dc = unsafe {
            let sdc = GetDC(None);
            let dc = CreateCompatibleDC(sdc);
            ReleaseDC(None, sdc);
            dc
        };
        if mem_dc.is_invalid() {
            return Err("CreateCompatibleDC failed for FluentSettingsWindow".into());
        }

        let mut internal = Box::new(SettingsInternal {
            hwnd: HWND::default(),
            mem_dc,
            bitmap: HBITMAP::default(),
            bits: std::ptr::null_mut(),
            theme,
            use_mica: false,
            fonts,
            buffer: PixelBuffer::new(1, 1),
            vm: SettingsViewModel::default(),
            hover: None,
            dragging: None,
            tracking_leave: false,
            events,
        });
        let ptr = &mut *internal as *mut SettingsInternal as *const c_void;

        let hwnd = unsafe {
            let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                PCWSTR(title.as_ptr()),
                style,
                160,
                120,
                win_w,
                win_h,
                None,
                None,
                hinst,
                Some(ptr),
            )
            .map_err(|e| format!("Create FluentSettingsWindow failed: {e}"))?
        };

        internal.hwnd = hwnd;
        internal.use_mica = apply_dwm_chrome(hwnd, &internal.theme);

        Ok(Self {
            hwnd,
            state: internal,
        })
    }

    pub fn set_window_icon(&self, small: Option<HICON>, big: Option<HICON>) {
        unsafe {
            if let Some(h) = small {
                SendMessageW(self.hwnd, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(h.0 as isize));
            }
            if let Some(h) = big {
                SendMessageW(self.hwnd, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(h.0 as isize));
            }
        }
    }

    pub fn open_with(&mut self, vm: SettingsViewModel) {
        self.state.theme = WindowsTheme::detect();
        self.state.use_mica = apply_dwm_chrome(self.hwnd, &self.state.theme);
        self.state.vm = vm;
        self.state.hover = None;
        self.state.dragging = None;
        self.state.redraw();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn sync_if_open(&mut self, vm: SettingsViewModel) {
        self.state.vm = vm;
        if unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            self.state.redraw();
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn render_to_buffer(&mut self) -> &PixelBuffer {
        self.state.redraw();
        &self.state.buffer
    }
}

impl Drop for FluentSettingsWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            if !self.state.bitmap.is_invalid() {
                let _ = DeleteObject(self.state.bitmap);
            }
            if !self.state.mem_dc.is_invalid() {
                let _ = DeleteDC(self.state.mem_dc);
            }
        }
    }
}

fn wrap_pills(
    fonts: &FluentFonts,
    labels: impl Iterator<Item = String>,
    start_x: i32,
    start_y: i32,
    max_right: i32,
    min_w: i32,
    max_w: i32,
) -> Vec<RectI> {
    let mut rects = Vec::new();
    let mut x = start_x;
    let mut y = start_y;
    let mut row = 0;
    for label in labels {
        let lw = measure_text(fonts, &label, 12.5, true);
        let pw = (lw + 18).clamp(min_w, max_w);
        if x > start_x && x + pw > max_right {
            row += 1;
            if row >= 2 {
                break;
            }
            x = start_x;
            y += 34;
        }
        if x + pw <= max_right {
            rects.push(RectI::new(x, y, pw, 28));
            x += pw + 6;
        }
    }
    rects
}

impl SettingsInternal {
    fn compute_layout(&self) -> SettingsLayout {
        // Use the full card width for the skin picker below the preview.
        let switch_pills = wrap_pills(
            &self.fonts,
            self.vm.variants.iter().map(|v| v.display_name.clone()),
            32,
            100,
            416,
            72,
            92,
        );

        // Card 2: Size (y=182, h=88)
        let size_slider = RectI::new(32, 230, 384, 24);

        // Card 3: Behavior (y=282, h=174)
        let chase_toggle = RectI::new(376, 304, 40, 20);
        let edge_toggle = RectI::new(376, 360, 40, 20);
        let edge_slider = RectI::new(32, 420, 384, 24);

        // Card 4: Quick Spawn (y=468, h=104)
        let spawn_pills = wrap_pills(
            &self.fonts,
            self.vm
                .variants
                .iter()
                .map(|v| format!("+ {}", v.display_name)),
            32,
            502,
            416,
            72,
            92,
        );

        // Card 5: App Icon (y=584, h=74)
        let mut icon_pills = Vec::new();
        let mut ix = 32;
        for ic in &self.vm.app_icons {
            let lw = measure_text(&self.fonts, &ic.display_name, 13.0, ic.id == self.vm.current_app_icon);
            let pw = (lw + 46).max(106).min(144);
            if ix + pw <= 422 {
                icon_pills.push(RectI::new(ix, 618, pw, 30));
                ix += pw + 8;
            }
        }

        SettingsLayout {
            switch_pills,
            size_slider,
            chase_toggle,
            edge_toggle,
            edge_slider,
            spawn_pills,
            icon_pills,
        }
    }

    fn hit_test(&self, x: i32, y: i32) -> Option<HoverTarget> {
        let lay = self.compute_layout();
        for (i, r) in lay.switch_pills.iter().enumerate() {
            if r.contains(x, y) {
                return Some(HoverTarget::SwitchVariant(i));
            }
        }
        if lay.size_slider.contains(x, y) {
            return Some(HoverTarget::SizeSlider);
        }
        if RectI::new(24, 290, 400, 50).contains(x, y) {
            return Some(HoverTarget::ChaseToggle);
        }
        if RectI::new(24, 346, 400, 48).contains(x, y) {
            return Some(HoverTarget::EdgeToggle);
        }
        if self.vm.state.edge_enabled && lay.edge_slider.contains(x, y) {
            return Some(HoverTarget::EdgeSlider);
        }
        for (i, r) in lay.spawn_pills.iter().enumerate() {
            if r.contains(x, y) {
                return Some(HoverTarget::SpawnVariant(i));
            }
        }
        for (i, r) in lay.icon_pills.iter().enumerate() {
            if r.contains(x, y) {
                return Some(HoverTarget::AppIcon(i));
            }
        }
        None
    }

    fn ensure_surface(&mut self) -> bool {
        if self.buffer.width != SETTINGS_W || self.buffer.height != SETTINGS_H {
            self.buffer = PixelBuffer::new(SETTINGS_W, SETTINGS_H);
        }
        if !self.bitmap.is_invalid() {
            return true;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SETTINGS_W as i32,
                biHeight: -(SETTINGS_H as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        unsafe {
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
        }
        true
    }

    fn redraw(&mut self) {
        if !self.ensure_surface() {
            return;
        }
        let pal = self.theme.palette;
        let lay = self.compute_layout();
        self.buffer.clear();
        if !self.use_mica {
            fill_rect(
                &mut self.buffer,
                RectI::new(0, 0, SETTINGS_W as i32, SETTINGS_H as i32),
                pal.canvas_bg,
                255,
            );
        }

        let card_alpha = if self.use_mica { 232 } else { 255 };

        // Card 1: Hero Pet Preview + Flat Variant Switcher
        let hero_card = RectI::new(16, 14, 416, 156);
        fill_rounded_rect(&mut self.buffer, hero_card, 8.0, pal.card_bg, card_alpha);
        stroke_rounded_rect(&mut self.buffer, hero_card, 8.0, 1.0, pal.card_border, 255);

        let preview_box = RectI::new(32, 24, 64, 64);
        fill_rounded_rect(&mut self.buffer, preview_box, 8.0, pal.control_fill, 255);
        stroke_rounded_rect(&mut self.buffer, preview_box, 8.0, 1.0, pal.card_border, 255);
        if let Some(skin) = &self.vm.preview_skin {
            if let Some(frame) = skin.get_frame("idle", 0) {
                blit_sprite_fit(&mut self.buffer, frame, preview_box);
            }
        }

        draw_text(
            &mut self.buffer,
            &self.fonts,
            &self.vm.current_variant_name,
            108,
            26,
            20.0,
            true,
            pal.text_primary,
        );
        let subtitle = format!(
            "Thú cưng #{} • Kích thước {}%",
            self.vm.pet_id, self.vm.state.size_percent
        );
        draw_text(
            &mut self.buffer,
            &self.fonts,
            &subtitle,
            108,
            52,
            13.0,
            false,
            pal.text_secondary,
        );
        draw_text(
            &mut self.buffer,
            &self.fonts,
            "Chọn skin",
            108,
            72,
            11.5,
            false,
            pal.text_secondary,
        );
        for (i, rect) in lay.switch_pills.iter().enumerate() {
            let v = &self.vm.variants[i];
            let selected = v.id == self.vm.current_variant_id;
            let hovered = self.hover == Some(HoverTarget::SwitchVariant(i));
            draw_pill_button(
                &mut self.buffer,
                &self.fonts,
                *rect,
                &v.display_name,
                None,
                selected,
                hovered,
                false,
                &pal,
            );
        }

        // Card 2: Size Slider
        let size_card = RectI::new(16, 182, 416, 88);
        fill_rounded_rect(&mut self.buffer, size_card, 8.0, pal.card_bg, card_alpha);
        stroke_rounded_rect(&mut self.buffer, size_card, 8.0, 1.0, pal.card_border, 255);
        draw_text(
            &mut self.buffer,
            &self.fonts,
            "Kích thước thú cưng",
            32,
            198,
            14.5,
            true,
            pal.text_primary,
        );
        let size_badge = format!("{}%", self.vm.state.size_percent);
        let sb_w = measure_text(&self.fonts, &size_badge, 12.5, true) + 16;
        let sb_rect = RectI::new(416 - sb_w, 196, sb_w, 24);
        fill_rounded_rect(&mut self.buffer, sb_rect, 6.0, pal.accent, 255);
        let text_w = measure_text(&self.fonts, &size_badge, 12.5, true);
        draw_text(
            &mut self.buffer,
            &self.fonts,
            &size_badge,
            sb_rect.x + (sb_rect.w - text_w) / 2,
            sb_rect.y + 4,
            12.5,
            true,
            pal.accent_text,
        );
        let size_norm = (self.vm.state.size_percent as f32 - 50.0) / 150.0;
        draw_fluent_slider(
            &mut self.buffer,
            lay.size_slider.x,
            lay.size_slider.y,
            lay.size_slider.w,
            size_norm,
            self.hover == Some(HoverTarget::SizeSlider),
            self.dragging == Some(DragTarget::SizeSlider),
            true,
            &pal,
        );

        // Card 3: Behaviors
        let beh_card = RectI::new(16, 282, 416, 174);
        fill_rounded_rect(&mut self.buffer, beh_card, 8.0, pal.card_bg, card_alpha);
        stroke_rounded_rect(&mut self.buffer, beh_card, 8.0, 1.0, pal.card_border, 255);

        draw_text(
            &mut self.buffer,
            &self.fonts,
            "Chạy theo chuột",
            32,
            296,
            14.0,
            true,
            pal.text_primary,
        );
        draw_text(
            &mut self.buffer,
            &self.fonts,
            "Thú cưng chạy theo khi bạn di chuột",
            32,
            316,
            12.0,
            false,
            pal.text_secondary,
        );
        draw_toggle_switch(
            &mut self.buffer,
            lay.chase_toggle.x,
            lay.chase_toggle.y,
            self.vm.state.chase_cursor,
            self.hover == Some(HoverTarget::ChaseToggle),
            &pal,
        );

        fill_rect(&mut self.buffer, RectI::new(32, 342, 384, 1), pal.separator, 255);

        draw_text(
            &mut self.buffer,
            &self.fonts,
            "Bám vào cạnh cửa sổ",
            32,
            352,
            14.0,
            true,
            pal.text_primary,
        );
        draw_text(
            &mut self.buffer,
            &self.fonts,
            "Nhận diện thanh chat, nút bấm để đứng lên",
            32,
            372,
            12.0,
            false,
            pal.text_secondary,
        );
        draw_toggle_switch(
            &mut self.buffer,
            lay.edge_toggle.x,
            lay.edge_toggle.y,
            self.vm.state.edge_enabled,
            self.hover == Some(HoverTarget::EdgeToggle),
            &pal,
        );

        let edge_label = format!("Độ nhạy bám cạnh: {}", self.vm.state.edge_threshold);
        draw_text(
            &mut self.buffer,
            &self.fonts,
            &edge_label,
            32,
            400,
            12.5,
            false,
            pal.text_secondary,
        );
        let edge_norm = (self.vm.state.edge_threshold as f32 - 15.0) / 45.0;
        draw_fluent_slider(
            &mut self.buffer,
            lay.edge_slider.x,
            lay.edge_slider.y,
            lay.edge_slider.w,
            edge_norm,
            self.hover == Some(HoverTarget::EdgeSlider),
            self.dragging == Some(DragTarget::EdgeSlider),
            self.vm.state.edge_enabled,
            &pal,
        );

        // Card 4: Quick Spawn
        let spawn_card = RectI::new(16, 468, 416, 104);
        fill_rounded_rect(&mut self.buffer, spawn_card, 8.0, pal.card_bg, card_alpha);
        stroke_rounded_rect(&mut self.buffer, spawn_card, 8.0, 1.0, pal.card_border, 255);
        draw_text(
            &mut self.buffer,
            &self.fonts,
            "Thả thêm thú cưng",
            32,
            480,
            14.0,
            true,
            pal.text_primary,
        );
        let count_str = if self.vm.pet_count >= MAX_PETS {
            format!("Đã đủ {} thú cưng", MAX_PETS)
        } else {
            format!("{} / {}", self.vm.pet_count, MAX_PETS)
        };
        let cw = measure_text(&self.fonts, &count_str, 12.5, false);
        draw_text(
            &mut self.buffer,
            &self.fonts,
            &count_str,
            416 - cw,
            482,
            12.5,
            false,
            pal.text_secondary,
        );
        let at_limit = self.vm.pet_count >= MAX_PETS;
        for (i, rect) in lay.spawn_pills.iter().enumerate() {
            let lbl = format!("+ {}", self.vm.variants[i].display_name);
            draw_pill_button(
                &mut self.buffer,
                &self.fonts,
                *rect,
                &lbl,
                None,
                false,
                self.hover == Some(HoverTarget::SpawnVariant(i)),
                at_limit,
                &pal,
            );
        }

        // Card 5: App Icon Switcher
        let icon_card = RectI::new(16, 584, 416, 74);
        fill_rounded_rect(&mut self.buffer, icon_card, 8.0, pal.card_bg, card_alpha);
        stroke_rounded_rect(&mut self.buffer, icon_card, 8.0, 1.0, pal.card_border, 255);
        draw_text(
            &mut self.buffer,
            &self.fonts,
            "Biểu tượng ứng dụng",
            32,
            594,
            13.5,
            true,
            pal.text_primary,
        );
        for (i, rect) in lay.icon_pills.iter().enumerate() {
            let entry = &self.vm.app_icons[i];
            let selected = entry.id == self.vm.current_app_icon;
            let hovered = self.hover == Some(HoverTarget::AppIcon(i));
            draw_pill_button(
                &mut self.buffer,
                &self.fonts,
                *rect,
                &entry.display_name,
                entry.thumb.as_ref(),
                selected,
                hovered,
                false,
                &pal,
            );
        }

        // Blit pixel buffer into DIB and invalidate
        unsafe {
            let bytes = (SETTINGS_W * SETTINGS_H * 4) as usize;
            if self.buffer.data.len() >= bytes && !self.bits.is_null() {
                std::ptr::copy_nonoverlapping(self.buffer.data.as_ptr(), self.bits, bytes);
            }
            if !self.hwnd.is_invalid() {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    fn apply_slider_at(&mut self, drag: DragTarget, x: i32) {
        let lay = self.compute_layout();
        match drag {
            DragTarget::SizeSlider => {
                let t = ((x - lay.size_slider.x - 9) as f32 / (lay.size_slider.w - 18).max(1) as f32)
                    .clamp(0.0, 1.0);
                let raw = 50.0 + t * 150.0;
                let snapped = (((raw / 5.0).round() as i32) * 5).clamp(50, 200) as u32;
                if snapped != self.vm.state.size_percent {
                    self.vm.state.size_percent = snapped;
                    self.events.borrow_mut().push(PlatformEvent::SetSizePercent {
                        pet_id: self.vm.pet_id,
                        percent: snapped,
                    });
                    self.redraw();
                }
            }
            DragTarget::EdgeSlider => {
                let t = ((x - lay.edge_slider.x - 9) as f32 / (lay.edge_slider.w - 18).max(1) as f32)
                    .clamp(0.0, 1.0);
                let val = (15.0 + t * 45.0).round().clamp(15.0, 60.0) as u8;
                if val != self.vm.state.edge_threshold {
                    self.vm.state.edge_threshold = val;
                    self.events.borrow_mut().push(PlatformEvent::SetEdgeThreshold {
                        pet_id: self.vm.pet_id,
                        threshold: val,
                    });
                    self.redraw();
                }
            }
        }
    }
}

fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 as i32 & 0xFFFF) as i16 as i32;
    let y = ((lparam.0 as i32 >> 16) & 0xFFFF) as i16 as i32;
    (x, y)
}

unsafe extern "system" fn fluent_settings_wnd_proc(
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

    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SettingsInternal;
    if !ptr.is_null() {
        let st = &mut *ptr;
        match msg {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !st.bitmap.is_invalid() {
                    let _ = BitBlt(
                        hdc,
                        0,
                        0,
                        SETTINGS_W as i32,
                        SETTINGS_H as i32,
                        st.mem_dc,
                        0,
                        0,
                        SRCCOPY,
                    );
                }
                let _ = EndPaint(hwnd, &ps);
                return LRESULT(0);
            }
            WM_CLOSE => {
                let _ = ShowWindow(hwnd, SW_HIDE);
                return LRESULT(0);
            }
            WM_SETTINGCHANGE => {
                st.theme = WindowsTheme::detect();
                st.use_mica = apply_dwm_chrome(hwnd, &st.theme);
                st.redraw();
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
                if let Some(drag) = st.dragging {
                    st.apply_slider_at(drag, x);
                    return LRESULT(0);
                }
                let new_hover = st.hit_test(x, y);
                if new_hover != st.hover {
                    st.hover = new_hover;
                    st.redraw();
                }
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                st.tracking_leave = false;
                if st.hover.is_some() {
                    st.hover = None;
                    st.redraw();
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                match st.hit_test(x, y) {
                    Some(HoverTarget::SizeSlider) => {
                        SetCapture(hwnd);
                        st.dragging = Some(DragTarget::SizeSlider);
                        st.apply_slider_at(DragTarget::SizeSlider, x);
                    }
                    Some(HoverTarget::EdgeSlider) => {
                        SetCapture(hwnd);
                        st.dragging = Some(DragTarget::EdgeSlider);
                        st.apply_slider_at(DragTarget::EdgeSlider, x);
                    }
                    Some(HoverTarget::ChaseToggle) => {
                        st.vm.state.chase_cursor = !st.vm.state.chase_cursor;
                        st.events.borrow_mut().push(PlatformEvent::SetChaseCursor {
                            pet_id: st.vm.pet_id,
                            enabled: st.vm.state.chase_cursor,
                        });
                        st.redraw();
                    }
                    Some(HoverTarget::EdgeToggle) => {
                        st.vm.state.edge_enabled = !st.vm.state.edge_enabled;
                        st.events.borrow_mut().push(PlatformEvent::SetEdgeEnabled {
                            pet_id: st.vm.pet_id,
                            enabled: st.vm.state.edge_enabled,
                        });
                        st.redraw();
                    }
                    Some(HoverTarget::SwitchVariant(i)) => {
                        if let Some(v) = st.vm.variants.get(i) {
                            st.events.borrow_mut().push(PlatformEvent::SwitchPetVariant {
                                pet_id: st.vm.pet_id,
                                variant_id: v.id.clone(),
                            });
                        }
                    }
                    Some(HoverTarget::SpawnVariant(i)) => {
                        if st.vm.pet_count < MAX_PETS {
                            if let Some(v) = st.vm.variants.get(i) {
                                st.events.borrow_mut().push(PlatformEvent::SpawnVariant {
                                    variant_id: v.id.clone(),
                                    near_pet_id: Some(st.vm.pet_id),
                                });
                            }
                        }
                    }
                    Some(HoverTarget::AppIcon(i)) => {
                        if let Some(ic) = st.vm.app_icons.get(i) {
                            st.vm.current_app_icon = ic.id.clone();
                            st.events.borrow_mut().push(PlatformEvent::SelectAppIcon {
                                icon_id: ic.id.clone(),
                            });
                            st.redraw();
                        }
                    }
                    None => {}
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                if st.dragging.is_some() {
                    let _ = ReleaseCapture();
                    st.dragging = None;
                    st.redraw();
                }
                return LRESULT(0);
            }
            _ => {}
        }
    }

    DefWindowProcW(hwnd, msg, wparam, lparam)
}

use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use pet_core::atlas::FrameData;
use pet_core::renderer::PixelBuffer;
use tiny_skia::{Color, FillRule, Paint, Path as SkiaPath, PathBuilder, PixmapMut, Stroke, Transform};

use crate::theme::FluentPalette;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RectI {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl RectI {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
}

pub struct FluentFonts {
    regular: OnceLock<Option<FontArc>>,
    semibold: OnceLock<Option<FontArc>>,
}

impl FluentFonts {
    pub fn load_system() -> Self {
        Self {
            regular: OnceLock::new(),
            semibold: OnceLock::new(),
        }
    }

    pub fn semibold_arc(&self) -> Option<FontArc> {
        self.semibold
            .get_or_init(|| {
                load_first_font(&[
                    r"C:\Windows\Fonts\seguisb.ttf",
                    r"C:\Windows\Fonts\segoeuib.ttf",
                    r"C:\Windows\Fonts\consolab.ttf",
                ])
            })
            .clone()
            .or_else(|| self.regular_arc())
    }

    fn regular_arc(&self) -> Option<FontArc> {
        self.regular
            .get_or_init(|| {
                load_first_font(&[
                    r"C:\Windows\Fonts\segoeui.ttf",
                    r"C:\Windows\Fonts\consola.ttf",
                ])
            })
            .clone()
    }

    fn font(&self, bold: bool) -> Option<&FontArc> {
        if bold {
            self.semibold
                .get_or_init(|| {
                    load_first_font(&[
                        r"C:\Windows\Fonts\seguisb.ttf",
                        r"C:\Windows\Fonts\segoeuib.ttf",
                        r"C:\Windows\Fonts\consolab.ttf",
                    ])
                })
                .as_ref()
                .or_else(|| self.font(false))
        } else {
            self.regular
                .get_or_init(|| {
                    load_first_font(&[
                        r"C:\Windows\Fonts\segoeui.ttf",
                        r"C:\Windows\Fonts\consola.ttf",
                    ])
                })
                .as_ref()
        }
    }
}

fn load_first_font(paths: &[&str]) -> Option<FontArc> {
    for p in paths {
        if Path::new(p).is_file() {
            if let Ok(bytes) = fs::read(p) {
                if let Ok(font) = FontArc::try_from_vec(bytes) {
                    return Some(font);
                }
            }
        }
    }
    None
}

pub fn fill_rect(buf: &mut PixelBuffer, rect: RectI, bgr: [u8; 3], alpha: u8) {
    if alpha == 0 || rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let x0 = rect.x.max(0);
    let y0 = rect.y.max(0);
    let x1 = (rect.x + rect.w).min(buf.width as i32);
    let y1 = (rect.y + rect.h).min(buf.height as i32);
    for y in y0..y1 {
        for x in x0..x1 {
            buf.blend_pixel(x, y, bgr[0], bgr[1], bgr[2], alpha);
        }
    }
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<SkiaPath> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    let x1 = x + w;
    let y1 = y + h;
    pb.move_to(x + r, y);
    pb.line_to(x1 - r, y);
    if r > 0.0 {
        pb.cubic_to(x1 - r + k, y, x1, y + r - k, x1, y + r);
    }
    pb.line_to(x1, y1 - r);
    if r > 0.0 {
        pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    }
    pb.line_to(x + r, y1);
    if r > 0.0 {
        pb.cubic_to(x + r - k, y1, x, y1 - r + k, x, y1 - r);
    }
    pb.line_to(x, y + r);
    if r > 0.0 {
        pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    }
    pb.close();
    pb.finish()
}

fn bgra_paint(bgr: [u8; 3], alpha: u8) -> Paint<'static> {
    let mut paint = Paint::default();
    // PixelBuffer is premultiplied BGRA; mapping B->R and R->B writes BGRA natively.
    paint.set_color(Color::from_rgba8(bgr[0], bgr[1], bgr[2], alpha));
    paint.anti_alias = true;
    paint
}

pub fn fill_rounded_rect(buf: &mut PixelBuffer, rect: RectI, radius: f32, bgr: [u8; 3], alpha: u8) {
    if alpha == 0 || rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let Some(mut pixmap) = PixmapMut::from_bytes(&mut buf.data, buf.width, buf.height) else {
        return;
    };
    let Some(path) = rounded_rect_path(rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32, radius) else {
        return;
    };
    let paint = bgra_paint(bgr, alpha);
    pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
}

pub fn stroke_rounded_rect(
    buf: &mut PixelBuffer,
    rect: RectI,
    radius: f32,
    thickness: f32,
    bgr: [u8; 3],
    alpha: u8,
) {
    if alpha == 0 || rect.w <= 0 || rect.h <= 0 {
        return;
    }
    let Some(mut pixmap) = PixmapMut::from_bytes(&mut buf.data, buf.width, buf.height) else {
        return;
    };
    let half = thickness * 0.5;
    let Some(path) = rounded_rect_path(
        rect.x as f32 + half,
        rect.y as f32 + half,
        (rect.w as f32 - thickness).max(0.5),
        (rect.h as f32 - thickness).max(0.5),
        (radius - half).max(0.0),
    ) else {
        return;
    };
    let paint = bgra_paint(bgr, alpha);
    let stroke = Stroke {
        width: thickness,
        ..Default::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

pub fn draw_soft_shadow(buf: &mut PixelBuffer, rect: RectI, radius: f32, spread: i32) {
    let Some(mut pixmap) = PixmapMut::from_bytes(&mut buf.data, buf.width, buf.height) else {
        return;
    };
    for step in (1..=spread).rev() {
        let t = 1.0 - (step as f32 / (spread as f32 + 1.0));
        let alpha = (t * t * 28.0).round() as u8;
        if alpha == 0 {
            continue;
        }
        let x = (rect.x - step / 2) as f32;
        let y = (rect.y - step / 3 + 3) as f32;
        let w = (rect.w + step) as f32;
        let h = (rect.h + step) as f32;
        if let Some(path) = rounded_rect_path(x, y, w, h, radius + step as f32 * 0.4) {
            let paint = bgra_paint([0, 0, 0], alpha);
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }
}

pub fn measure_text(fonts: &FluentFonts, text: &str, size_px: f32, bold: bool) -> i32 {
    let Some(font) = fonts.font(bold) else {
        return (text.chars().count() as f32 * size_px * 0.55).ceil() as i32;
    };
    let scaled = font.as_scaled(PxScale::from(size_px * 1.15));
    let mut w = 0.0f32;
    for ch in text.chars() {
        w += scaled.h_advance(scaled.glyph_id(ch));
    }
    w.ceil() as i32
}

pub fn draw_text(
    buf: &mut PixelBuffer,
    fonts: &FluentFonts,
    text: &str,
    x: i32,
    y: i32,
    size_px: f32,
    bold: bool,
    bgr: [u8; 3],
) {
    let Some(font) = fonts.font(bold) else {
        return;
    };
    let scaled = font.as_scaled(PxScale::from(size_px * 1.15));
    let mut cursor_x = x as f32;
    let baseline = y as f32 + size_px * 0.88;
    for ch in text.chars() {
        let mut glyph = scaled.scaled_glyph(ch);
        let h_adv = scaled.h_advance(glyph.id);
        glyph.position = point(cursor_x, baseline);
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bb = outlined.px_bounds();
            outlined.draw(|mx, my, cov| {
                let aa = (cov * 255.0).round() as u8;
                if aa > 0 {
                    buf.blend_pixel(
                        bb.min.x as i32 + mx as i32,
                        bb.min.y as i32 + my as i32,
                        bgr[0],
                        bgr[1],
                        bgr[2],
                        aa,
                    );
                }
            });
        }
        cursor_x += h_adv;
    }
}

pub fn draw_toggle_switch(
    buf: &mut PixelBuffer,
    x: i32,
    y: i32,
    on: bool,
    hovered: bool,
    pal: &FluentPalette,
) {
    let rect = RectI::new(x, y, 40, 20);
    if on {
        let fill = if hovered { pal.accent_hover } else { pal.accent };
        fill_rounded_rect(buf, rect, 10.0, fill, 255);
        let thumb_cx = x + 30;
        let thumb_cy = y + 10;
        draw_circle(
            buf,
            thumb_cx as f32,
            thumb_cy as f32,
            if hovered { 6.5 } else { 6.0 },
            pal.accent_text,
            255,
        );
    } else {
        let fill = if hovered {
            pal.control_hover
        } else {
            pal.control_fill
        };
        fill_rounded_rect(buf, rect, 10.0, fill, 255);
        stroke_rounded_rect(buf, rect, 10.0, 1.2, pal.toggle_off_border, 255);
        let thumb_cx = x + 10;
        let thumb_cy = y + 10;
        draw_circle(
            buf,
            thumb_cx as f32,
            thumb_cy as f32,
            if hovered { 6.5 } else { 6.0 },
            pal.toggle_off_border,
            255,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_fluent_slider(
    buf: &mut PixelBuffer,
    x: i32,
    y: i32,
    w: i32,
    norm: f32,
    hovered: bool,
    dragging: bool,
    enabled: bool,
    pal: &FluentPalette,
) {
    let t = norm.clamp(0.0, 1.0);
    let cy = y + 10;
    let track_h = 4;
    let track_y = cy - track_h / 2;
    let alpha = if enabled { 255 } else { 110 };

    fill_rounded_rect(buf, RectI::new(x, track_y, w, track_h), 2.0, pal.track_bg, alpha);
    let active_w = ((w as f32) * t).round() as i32;
    if active_w > 2 {
        fill_rounded_rect(
            buf,
            RectI::new(x, track_y, active_w, track_h),
            2.0,
            pal.accent,
            alpha,
        );
    }

    let thumb_cx = x as f32 + 9.0 + (w - 18).max(1) as f32 * t;
    let outer_r = 9.0f32;
    let inner_r = if dragging {
        4.0
    } else if hovered {
        5.8
    } else {
        5.0
    };
    draw_circle(buf, thumb_cx, cy as f32, outer_r, pal.control_border, alpha);
    draw_circle(buf, thumb_cx, cy as f32, outer_r - 1.0, pal.card_bg, alpha);
    draw_circle(buf, thumb_cx, cy as f32, inner_r, pal.accent, alpha);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_pill_button(
    buf: &mut PixelBuffer,
    fonts: &FluentFonts,
    rect: RectI,
    label: &str,
    thumb: Option<&PixelBuffer>,
    selected: bool,
    hovered: bool,
    disabled: bool,
    pal: &FluentPalette,
) {
    let (bg, border, text_col, alpha) = if disabled {
        (pal.control_fill, pal.card_border, pal.text_secondary, 130)
    } else if selected {
        let fill = if hovered { pal.accent_hover } else { pal.accent };
        (fill, fill, pal.accent_text, 255)
    } else if hovered {
        (pal.control_hover, pal.control_border, pal.text_primary, 255)
    } else {
        (pal.control_fill, pal.control_border, pal.text_primary, 255)
    };

    fill_rounded_rect(buf, rect, 6.0, bg, alpha);
    stroke_rounded_rect(buf, rect, 6.0, 1.0, border, alpha);

    let text_w = measure_text(fonts, label, 13.0, selected);
    if let Some(tb) = thumb {
        let content_w = tb.width as i32 + 6 + text_w;
        let sx = rect.x + (rect.w - content_w).max(8) / 2;
        let ty = rect.y + (rect.h - tb.height as i32) / 2;
        blit_buffer_at(buf, tb, sx, ty, alpha);
        draw_text(
            buf,
            fonts,
            label,
            sx + tb.width as i32 + 6,
            rect.y + (rect.h - 16) / 2,
            13.0,
            selected,
            text_col,
        );
    } else {
        let tx = rect.x + (rect.w - text_w).max(0) / 2;
        draw_text(
            buf,
            fonts,
            label,
            tx,
            rect.y + (rect.h - 16) / 2,
            13.0,
            selected,
            text_col,
        );
    }
}

pub fn draw_menu_icon(buf: &mut PixelBuffer, cx: i32, cy: i32, kind: &str, bgr: [u8; 3]) {
    match kind {
        "laser" => {
            draw_circle(buf, cx as f32, cy as f32, 5.0, [0x45, 0x45, 0xe8], 255);
            draw_circle(buf, cx as f32, cy as f32, 2.2, [0xff, 0xff, 0xff], 255);
        }
        "toy" => {
            draw_circle(buf, cx as f32, cy as f32, 5.2, bgr, 220);
            draw_circle(buf, cx as f32, cy as f32, 3.0, [0xff, 0xff, 0xff], 80);
        }
        "music" => {
            draw_circle(buf, (cx - 2) as f32, (cy + 3) as f32, 2.3, bgr, 255);
            draw_circle(buf, (cx + 4) as f32, (cy + 2) as f32, 2.3, bgr, 255);
            fill_rect(buf, RectI::new(cx, cy - 5, 1, 8), bgr, 255);
            fill_rect(buf, RectI::new(cx + 6, cy - 6, 1, 8), bgr, 255);
            fill_rect(buf, RectI::new(cx, cy - 6, 7, 2), bgr, 255);
        }
        "plus" => {
            fill_rect(buf, RectI::new(cx - 5, cy, 11, 2), bgr, 255);
            fill_rect(buf, RectI::new(cx, cy - 5, 2, 11), bgr, 255);
        }
        "settings" => {
            draw_circle(buf, cx as f32, cy as f32, 5.5, bgr, 230);
            draw_circle(buf, cx as f32, cy as f32, 2.4, [0, 0, 0], 0);
            for y in (cy - 2)..=(cy + 2) {
                for x in (cx - 2)..=(cx + 2) {
                    if (x - cx).hypot(y - cy) <= 2.3 {
                        buf.blend_pixel(x, y, 0xff, 0xff, 0xff, 160);
                    }
                }
            }
        }
        "remove" => {
            fill_rect(buf, RectI::new(cx - 5, cy, 10, 2), bgr, 255);
        }
        "exit" => {
            for k in -4..=4 {
                buf.blend_pixel(cx + k, cy + k, bgr[0], bgr[1], bgr[2], 255);
                buf.blend_pixel(cx + k, cy - k, bgr[0], bgr[1], bgr[2], 255);
                buf.blend_pixel(cx + k + 1, cy + k, bgr[0], bgr[1], bgr[2], 255);
                buf.blend_pixel(cx + k + 1, cy - k, bgr[0], bgr[1], bgr[2], 255);
            }
        }
        "check" => {
            for (dx, dy) in [
                (-4, 0),
                (-3, 1),
                (-2, 2),
                (-1, 3),
                (0, 2),
                (1, 1),
                (2, 0),
                (3, -1),
                (4, -2),
                (5, -3),
            ] {
                buf.blend_pixel(cx + dx, cy + dy, bgr[0], bgr[1], bgr[2], 255);
                buf.blend_pixel(cx + dx, cy + dy + 1, bgr[0], bgr[1], bgr[2], 255);
            }
        }
        "dot" => {
            draw_circle(buf, cx as f32, cy as f32, 3.0, bgr, 180);
        }
        _ => {}
    }
}

trait IntHypot {
    fn hypot(self, other: Self) -> f32;
}
impl IntHypot for i32 {
    fn hypot(self, other: Self) -> f32 {
        (self as f32).hypot(other as f32)
    }
}

pub fn draw_circle(buf: &mut PixelBuffer, cx: f32, cy: f32, r: f32, bgr: [u8; 3], alpha: u8) {
    if alpha == 0 || r <= 0.0 {
        return;
    }
    let Some(mut pixmap) = PixmapMut::from_bytes(&mut buf.data, buf.width, buf.height) else {
        return;
    };
    if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
        let paint = bgra_paint(bgr, alpha);
        pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

pub fn blit_buffer_at(dst: &mut PixelBuffer, src: &PixelBuffer, ox: i32, oy: i32, alpha: u8) {
    for y in 0..src.height as i32 {
        for x in 0..src.width as i32 {
            let si = ((y as u32 * src.width + x as u32) * 4) as usize;
            let pa = src.data[si + 3];
            if pa == 0 {
                continue;
            }
            if alpha == 255 {
                dst.blend_premul(
                    ox + x,
                    oy + y,
                    src.data[si],
                    src.data[si + 1],
                    src.data[si + 2],
                    pa,
                );
            } else {
                let s = alpha as u16;
                dst.blend_premul(
                    ox + x,
                    oy + y,
                    ((src.data[si] as u16 * s + 127) / 255) as u8,
                    ((src.data[si + 1] as u16 * s + 127) / 255) as u8,
                    ((src.data[si + 2] as u16 * s + 127) / 255) as u8,
                    ((pa as u16 * s + 127) / 255) as u8,
                );
            }
        }
    }
}

pub fn blit_sprite_fit(dst: &mut PixelBuffer, frame: &FrameData, rect: RectI) {
    let [bl, bt, br, bb] = frame.bbox(false);
    let cw = (br - bl).max(1) as f32;
    let ch = (bb - bt).max(1) as f32;
    let scale = ((rect.w - 12) as f32 / cw).min((rect.h - 12) as f32 / ch).max(0.1);
    let draw_w = (cw * scale).round() as i32;
    let draw_h = (ch * scale).round() as i32;
    let ox = rect.x + (rect.w - draw_w) / 2;
    let oy = rect.y + (rect.h - draw_h) / 2;

    for dy in 0..draw_h {
        let sy = bt + ((dy as f32 + 0.5) / scale).floor() as u32;
        if sy >= frame.frame_height {
            continue;
        }
        for dx in 0..draw_w {
            let sx = bl + ((dx as f32 + 0.5) / scale).floor() as u32;
            if sx >= frame.frame_width {
                continue;
            }
            let [b, g, r, pa] = frame.sample_bgra(sx, sy, false);
            if pa > 0 {
                dst.blend_premul(ox + dx, oy + dy, b, g, r, pa);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_fluent_controls_non_empty() {
        let pal = FluentPalette::for_mode(true, [0xd7, 0x78, 0x00]);
        let fonts = FluentFonts::load_system();
        let mut buf = PixelBuffer::new(320, 200);
        draw_soft_shadow(&mut buf, RectI::new(16, 16, 288, 168), 10.0, 8);
        fill_rounded_rect(&mut buf, RectI::new(16, 16, 288, 168), 10.0, pal.card_bg, 255);
        stroke_rounded_rect(&mut buf, RectI::new(16, 16, 288, 168), 10.0, 1.0, pal.card_border, 255);
        draw_toggle_switch(&mut buf, 240, 24, true, false, &pal);
        draw_fluent_slider(&mut buf, 24, 80, 260, 0.5, false, false, true, &pal);
        draw_menu_icon(&mut buf, 34, 34, "check", pal.accent);
        draw_text(&mut buf, &fonts, "Cài đặt Tiếng Việt", 52, 24, 15.0, true, pal.text_primary);
        assert!(buf.data.iter().any(|&b| b > 0));
    }
}

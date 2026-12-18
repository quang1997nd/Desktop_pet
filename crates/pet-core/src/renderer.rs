use std::collections::hash_map::DefaultHasher;
use std::f32::consts::TAU;
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;

use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};

use crate::atlas::FrameData;
use crate::behaviors::{PetRuntime, WorldState};
use crate::physics::LocomotionState;

#[derive(Clone, Debug, PartialEq)]
pub struct PixelBuffer {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA pixels
    pub data: Vec<u8>,
}

impl PixelBuffer {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            data: vec![0u8; (width * height * 4) as usize],
        }
    }

    pub fn clear(&mut self) {
        self.data.fill(0);
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, b: u8, g: u8, r: u8, a: u8) {
        if a == 0 || x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = ((y as u32 * self.width + x as u32) * 4) as usize;
        if a == 255 {
            self.data[idx] = b;
            self.data[idx + 1] = g;
            self.data[idx + 2] = r;
            self.data[idx + 3] = 255;
            return;
        }
        let sa = a as u16;
        let sb = (b as u16 * sa + 127) / 255;
        let sg = (g as u16 * sa + 127) / 255;
        let sr = (r as u16 * sa + 127) / 255;
        let inv_a = 255 - sa;
        self.data[idx] = (sb + (self.data[idx] as u16 * inv_a + 127) / 255).min(255) as u8;
        self.data[idx + 1] = (sg + (self.data[idx + 1] as u16 * inv_a + 127) / 255).min(255) as u8;
        self.data[idx + 2] = (sr + (self.data[idx + 2] as u16 * inv_a + 127) / 255).min(255) as u8;
        self.data[idx + 3] = (sa + (self.data[idx + 3] as u16 * inv_a + 127) / 255).min(255) as u8;
    }

    #[inline]
    pub fn blend_premul(&mut self, x: i32, y: i32, pb: u8, pg: u8, pr: u8, pa: u8) {
        if pa == 0 || x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        let idx = ((y as u32 * self.width + x as u32) * 4) as usize;
        if pa == 255 {
            self.data[idx] = pb;
            self.data[idx + 1] = pg;
            self.data[idx + 2] = pr;
            self.data[idx + 3] = 255;
            return;
        }
        let inv_a = 255 - pa as u16;
        self.data[idx] = (pb as u16 + (self.data[idx] as u16 * inv_a + 127) / 255).min(255) as u8;
        self.data[idx + 1] =
            (pg as u16 + (self.data[idx + 1] as u16 * inv_a + 127) / 255).min(255) as u8;
        self.data[idx + 2] =
            (pr as u16 + (self.data[idx + 2] as u16 * inv_a + 127) / 255).min(255) as u8;
        self.data[idx + 3] =
            (pa as u16 + (self.data[idx + 3] as u16 * inv_a + 127) / 255).min(255) as u8;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PetRenderKey {
    pub species_id: String,
    pub skin_id: String,
    pub anim_name: String,
    pub frame_index: usize,
    pub flip_x: bool,
    pub canvas_w: u32,
    pub canvas_h: u32,
    pub sprite_x: i32,
    pub sprite_y: i32,
    pub scale_x_q: i32,
    pub scale_y_q: i32,
    pub lean_q: i32,
}

pub struct PetRendererCache {
    pub last_key: Option<PetRenderKey>,
    pub buffer: PixelBuffer,
}

impl PetRendererCache {
    pub fn new(w: u32, h: u32) -> Self {
        Self {
            last_key: None,
            buffer: PixelBuffer::new(w, h),
        }
    }
}

pub struct SceneRenderer {
    font: OnceLock<Option<FontArc>>,
    loader: Option<Box<dyn Fn() -> Option<FontArc> + Send + Sync>>,
}

pub struct EffectCluster {
    pub screen_x: i32,
    pub screen_y: i32,
    pub width: u32,
    pub height: u32,
    pub content_hash: u64,
    item: OverlayDrawItem,
}

impl SceneRenderer {
    pub fn new(font_bytes: Option<&[u8]>) -> Self {
        let font = font_bytes.and_then(|bytes| FontArc::try_from_vec(bytes.to_vec()).ok());
        let cell = OnceLock::new();
        let _ = cell.set(font);
        Self {
            font: cell,
            loader: None,
        }
    }

    pub fn lazy(loader: impl Fn() -> Option<FontArc> + Send + Sync + 'static) -> Self {
        Self {
            font: OnceLock::new(),
            loader: Some(Box::new(loader)),
        }
    }

    fn font(&self) -> Option<&FontArc> {
        self.font
            .get_or_init(|| self.loader.as_ref().and_then(|f| f()))
            .as_ref()
    }

    /// Render a pet into its cached PixelBuffer if changed. Returns `true` if pixel buffer was re-drawn.
    pub fn render_pet(&self, pet: &PetRuntime, now: f64, cache: &mut PetRendererCache) -> bool {
        let state = pet.anim_state;
        let (scale_x, scale_y, lean) = compute_pose(pet, now);

        let (cw, ch) = pet.canvas_size();
        let dw = pet.display_width();
        let dh = pet.display_height();
        let pad_x = pet.pad_x() as i32;
        let pad_top = pet.pad_top() as i32;
        let transformed = (scale_x - 1.0).abs() > 1e-4
            || (scale_y - 1.0).abs() > 1e-4
            || lean.abs() > 1e-4;

        let pos_x = if transformed { 0 } else { pad_x };
        let pos_y = if transformed { 0 } else { pad_top };

        let (anim_name, _) = pet.resolve_anim_key(state);
        let flip_x = pet.current_flip_x();
        let key = PetRenderKey {
            species_id: pet.species.manifest.id.clone(),
            skin_id: pet.skin_id.clone(),
            anim_name: anim_name.to_string(),
            frame_index: pet.frame_index,
            flip_x,
            canvas_w: cw,
            canvas_h: ch,
            sprite_x: pos_x,
            sprite_y: pos_y,
            scale_x_q: (scale_x * 1000.0).round() as i32,
            scale_y_q: (scale_y * 1000.0).round() as i32,
            lean_q: (lean * 1000.0).round() as i32,
        };

        if cache.last_key.as_ref() == Some(&key) {
            return false;
        }

        if cache.buffer.width != cw || cache.buffer.height != ch {
            cache.buffer = PixelBuffer::new(cw, ch);
        } else {
            cache.buffer.clear();
        }

        if let Some(frame) = pet.skin.get_frame(anim_name, pet.frame_index) {
            if transformed {
                blit_affine_nearest(
                    &mut cache.buffer,
                    frame,
                    flip_x,
                    dw,
                    dh,
                    pad_x as f32,
                    pad_top as f32,
                    pos_x,
                    pos_y,
                    scale_x,
                    scale_y,
                    lean,
                );
            } else {
                blit_nearest(&mut cache.buffer, frame, flip_x, pos_x, pos_y, dw, dh);
            }
        }

        cache.last_key = Some(key);
        true
    }

    /// Collect tight independent effect clusters (bubbles, toys, fading trails, laser dot).
    /// Each cluster hashes its own content so static/moving items avoid re-rasterizing at 60 Hz.
    pub fn collect_effect_clusters(
        &self,
        world: &WorldState,
        pointer: (i32, i32),
        now: f64,
    ) -> Vec<EffectCluster> {
        let mut clusters = Vec::new();

        for pet in &world.pets {
            if let Some(toy) = &pet.toy {
                let item = OverlayDrawItem::Icon {
                    x: toy.x.round() as i32,
                    y: (toy.y - 14.0).round() as i32,
                    radius: 16,
                    kind: toy.icon.clone(),
                    alpha: 255,
                    color: [0x58, 0x90, 0xed],
                };
                clusters.push(make_cluster(item));
            }
            for eff in &pet.effects {
                let age = ((now - eff.start) / eff.duration).clamp(0.0, 1.0) as f32;
                let raw_alpha = (204.0 * (1.0 - age)).round() as u8;
                // Quantize alpha to steps of 16 (~13 redraws over lifetime instead of 60 Hz)
                let alpha = ((raw_alpha as u16 + 8) / 16 * 16).min(255) as u8;
                if alpha == 0 {
                    continue;
                }
                let ey = eff.y - eff.rise * age;
                let item = OverlayDrawItem::Icon {
                    x: eff.x.round() as i32,
                    y: (ey - 12.0).round() as i32,
                    radius: 14,
                    kind: eff.icon.clone(),
                    alpha,
                    color: eff.color,
                };
                clusters.push(make_cluster(item));
            }
            if let Some(bubble) = &pet.bubble {
                let area = world.desktop.area_at(pet.body.x, pet.body.y);
                let (bw, bh) = self.measure_bubble(&bubble.text);
                let cx = pet
                    .body
                    .x
                    .clamp(
                        area.left as f32 + bw as f32 * 0.5,
                        (area.right as f32 - bw as f32 * 0.5)
                            .max(area.left as f32 + bw as f32 * 0.5),
                    )
                    .round() as i32;
                let by = (pet.body.y - pet.display_height() as f32 * 0.85)
                    .max(area.top as f32 + bh as f32)
                    .round() as i32;
                let item = OverlayDrawItem::Bubble {
                    left: cx - bw as i32 / 2,
                    top: by - bh as i32,
                    width: bw,
                    height: bh,
                    text: bubble.text.clone(),
                    color: bubble.color,
                };
                clusters.push(make_cluster(item));
            }
        }

        if world.laser_active {
            clusters.push(make_cluster(OverlayDrawItem::Laser {
                x: pointer.0,
                y: pointer.1,
                radius: 12,
            }));
        }

        clusters
    }

    pub fn render_effect_cluster(&self, cluster: &EffectCluster, buf: &mut PixelBuffer) {
        if buf.width != cluster.width || buf.height != cluster.height {
            *buf = PixelBuffer::new(cluster.width, cluster.height);
        } else {
            buf.clear();
        }
        match &cluster.item {
            OverlayDrawItem::Laser { x, y, radius } => {
                draw_laser_dot(buf, x - cluster.screen_x, y - cluster.screen_y, *radius);
            }
            OverlayDrawItem::Icon {
                x,
                y,
                radius,
                kind,
                alpha,
                color,
            } => {
                draw_icon(
                    buf,
                    x - cluster.screen_x,
                    y - cluster.screen_y,
                    *radius,
                    kind,
                    *alpha,
                    *color,
                );
            }
            OverlayDrawItem::Bubble {
                left,
                top,
                width,
                height,
                text,
                color,
            } => {
                self.draw_bubble(
                    buf,
                    left - cluster.screen_x,
                    top - cluster.screen_y,
                    *width,
                    *height,
                    text,
                    *color,
                );
            }
        }
    }

    fn measure_bubble(&self, text: &str) -> (u32, u32) {
        if text == "♥" || text == "💢" {
            return (36, 30);
        }
        let Some(font) = self.font() else {
            return ((text.chars().count() as u32 * 9 + 20).max(40), 28);
        };
        let scaled = font.as_scaled(PxScale::from(16.5));
        let mut w = 0.0f32;
        for ch in text.chars() {
            w += scaled.h_advance(scaled.glyph_id(ch));
        }
        ((w.ceil() as u32 + 20).max(40), 30)
    }

    fn draw_bubble(
        &self,
        buf: &mut PixelBuffer,
        bx: i32,
        by: i32,
        bw: u32,
        bh: u32,
        text: &str,
        color: [u8; 3],
    ) {
        let bw_i = bw as i32;
        let bh_i = bh as i32;
        let r = 7.0f32;
        // Fill #fff2d6 (BGRA: 0xd6, 0xf2, 0xff) with 1px dark border #4a352a
        for dy in 0..bh_i {
            for dx in 0..bw_i {
                let cx = if (dx as f32) < r {
                    r - dx as f32
                } else if (dx as f32) > bw_i as f32 - 1.0 - r {
                    dx as f32 - (bw_i as f32 - 1.0 - r)
                } else {
                    0.0
                };
                let cy = if (dy as f32) < r {
                    r - dy as f32
                } else if (dy as f32) > bh_i as f32 - 1.0 - r {
                    dy as f32 - (bh_i as f32 - 1.0 - r)
                } else {
                    0.0
                };
                let dist = cx.hypot(cy);
                if dist <= r + 0.5 {
                    let is_border = dist >= r - 1.0
                        || dx == 0
                        || dy == 0
                        || dx == bw_i - 1
                        || dy == bh_i - 1;
                    let aa = ((r + 0.5 - dist).clamp(0.0, 1.0) * 245.0) as u8;
                    if is_border {
                        buf.blend_pixel(bx + dx, by + dy, 0x2a, 0x35, 0x4a, aa);
                    } else {
                        buf.blend_pixel(bx + dx, by + dy, 0xd6, 0xf2, 0xff, 245);
                    }
                }
            }
        }

        if text == "♥" {
            draw_heart(buf, bx + bw_i / 2, by + bh_i / 2, 8, 255, color);
            return;
        }
        if text == "💢" {
            draw_anger(buf, bx + bw_i / 2, by + bh_i / 2, 8, 255, color);
            return;
        }

        let Some(font) = self.font() else {
            return;
        };
        let scaled = font.as_scaled(PxScale::from(16.5));
        let mut cursor_x = bx as f32 + 10.0;
        let baseline = by as f32 + 20.0;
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
                            color[0],
                            color[1],
                            color[2],
                            aa,
                        );
                    }
                });
            }
            cursor_x += h_adv;
        }
    }
}

enum OverlayDrawItem {
    Laser {
        x: i32,
        y: i32,
        radius: i32,
    },
    Icon {
        x: i32,
        y: i32,
        radius: i32,
        kind: String,
        alpha: u8,
        color: [u8; 3],
    },
    Bubble {
        left: i32,
        top: i32,
        width: u32,
        height: u32,
        text: String,
        color: [u8; 3],
    },
}

impl OverlayDrawItem {
    fn bounds(&self) -> (i32, i32, i32, i32) {
        match self {
            Self::Laser { x, y, radius } | Self::Icon { x, y, radius, .. } => {
                (x - radius, y - radius, x + radius + 1, y + radius + 1)
            }
            Self::Bubble {
                left,
                top,
                width,
                height,
                ..
            } => (*left, *top, *left + *width as i32, *top + *height as i32),
        }
    }
}

fn make_cluster(item: OverlayDrawItem) -> EffectCluster {
    let (l, t, r, b) = item.bounds();
    let width = (r - l).max(1) as u32;
    let height = (b - t).max(1) as u32;
    let mut hasher = DefaultHasher::new();
    width.hash(&mut hasher);
    height.hash(&mut hasher);
    match &item {
        OverlayDrawItem::Laser { radius, .. } => {
            0u8.hash(&mut hasher);
            radius.hash(&mut hasher);
        }
        OverlayDrawItem::Icon {
            radius,
            kind,
            alpha,
            color,
            ..
        } => {
            1u8.hash(&mut hasher);
            radius.hash(&mut hasher);
            kind.hash(&mut hasher);
            alpha.hash(&mut hasher);
            color.hash(&mut hasher);
        }
        OverlayDrawItem::Bubble { text, color, .. } => {
            2u8.hash(&mut hasher);
            text.hash(&mut hasher);
            color.hash(&mut hasher);
        }
    }
    EffectCluster {
        screen_x: l,
        screen_y: t,
        width,
        height,
        content_hash: hasher.finish(),
        item,
    }
}

fn compute_pose(pet: &PetRuntime, now: f64) -> (f32, f32, f32) {
    let state = pet.anim_state;
    let dir = pet.body.direction as f32;
    if state == LocomotionState::JumpUp {
        (0.9, 1.15, 0.1 * dir)
    } else if state == LocomotionState::Land && pet.body.landed_from_fall {
        let progress = (pet.body.age / 0.15).min(1.0);
        let squash = 0.2 * (1.0 - progress).powi(2);
        (1.0 + squash, 1.0 - squash, 0.0)
    } else if pet.controlled && state == LocomotionState::Idle && !pet.resting && pet.toy.is_none() && pet.social.is_none() && pet.eating_until == 0.0 {
        let scale_y = 1.0 - ((1.0 + (now as f32 * TAU * 2.0).cos()) * 3.0).round() / 100.0;
        (1.0, scale_y, 0.0)
    } else {
        (1.0, 1.0, 0.0)
    }
}

fn blit_nearest(
    dst: &mut PixelBuffer,
    src: &FrameData,
    flip_x: bool,
    ox: i32,
    oy: i32,
    dw: u32,
    dh: u32,
) {
    let sx_ratio = src.frame_width as f32 / dw.max(1) as f32;
    let sy_ratio = src.frame_height as f32 / dh.max(1) as f32;
    let [bl, bt, br, bb] = src.bbox(flip_x);
    let dx0 = ((bl as f32 * dw as f32) / src.frame_width.max(1) as f32).floor() as u32;
    let dx1 = ((br as f32 * dw as f32) / src.frame_width.max(1) as f32)
        .ceil()
        .min(dw as f32) as u32;
    let dy0 = ((bt as f32 * dh as f32) / src.frame_height.max(1) as f32).floor() as u32;
    let dy1 = ((bb as f32 * dh as f32) / src.frame_height.max(1) as f32)
        .ceil()
        .min(dh as f32) as u32;

    for y in dy0..dy1 {
        let sy = ((y as f32 + 0.5) * sy_ratio).floor() as u32;
        if sy >= src.frame_height {
            continue;
        }
        for x in dx0..dx1 {
            let sx = ((x as f32 + 0.5) * sx_ratio).floor() as u32;
            if sx >= src.frame_width {
                continue;
            }
            let [b, g, r, pa] = src.sample_bgra(sx, sy, flip_x);
            if pa > 0 {
                dst.blend_premul(ox + x as i32, oy + y as i32, b, g, r, pa);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blit_affine_nearest(
    dst: &mut PixelBuffer,
    src: &FrameData,
    flip_x: bool,
    dw: u32,
    dh: u32,
    pad_x: f32,
    pad_top: f32,
    ox: i32,
    oy: i32,
    scale_x: f32,
    scale_y: f32,
    lean: f32,
) {
    let center_x = dw as f32 / 2.0;
    let foot_y = dh as f32 + pad_top;
    let a = 1.0 / scale_x;
    let b = lean / scale_x;
    let c = center_x - (pad_x + center_x + lean * foot_y) / scale_x;
    let e = 1.0 / scale_y;
    let f = dh as f32 - foot_y / scale_y;

    let to_src_x = src.frame_width as f32 / dw.max(1) as f32;
    let to_src_y = src.frame_height as f32 / dh.max(1) as f32;

    for y in 0..dst.height as i32 {
        let dy_f = (y - oy) as f32 + 0.5;
        let sample_y = e * dy_f + f;
        if sample_y < 0.0 || sample_y >= dh as f32 {
            continue;
        }
        let sy = (sample_y * to_src_y).floor() as i32;
        if sy < 0 || sy >= src.frame_height as i32 {
            continue;
        }
        for x in 0..dst.width as i32 {
            let dx_f = (x - ox) as f32 + 0.5;
            let sample_x = a * dx_f + b * dy_f + c;
            if sample_x < 0.0 || sample_x >= dw as f32 {
                continue;
            }
            let sx = (sample_x * to_src_x).floor() as i32;
            if sx < 0 || sx >= src.frame_width as i32 {
                continue;
            }
            let [pb, pg, pr, pa] = src.sample_bgra(sx as u32, sy as u32, flip_x);
            if pa > 0 {
                dst.blend_premul(x, y, pb, pg, pr, pa);
            }
        }
    }
}

fn draw_laser_dot(buf: &mut PixelBuffer, cx: i32, cy: i32, radius: i32) {
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let d = (dx as f32).hypot(dy as f32);
            if d <= 7.0 {
                let core = if d < 2.0 { 220u8 } else { 40u8 };
                let alpha = if d < 5.0 { 255u8 } else { 125u8 };
                buf.blend_pixel(cx + dx, cy + dy, core, core, 255, alpha);
            } else if d <= radius as f32 {
                let falloff = ((1.0 - (d - 7.0) / (radius as f32 - 7.0)) * 75.0) as u8;
                buf.blend_pixel(cx + dx, cy + dy, 30, 30, 255, falloff);
            }
        }
    }
}

fn draw_icon(
    buf: &mut PixelBuffer,
    cx: i32,
    cy: i32,
    radius: i32,
    kind: &str,
    alpha: u8,
    color: [u8; 3],
) {
    match kind {
        "yarn_ball" => {
            for dy in -11i32..=11 {
                for dx in -11i32..=11 {
                    let d = (dx as f32).hypot(dy as f32);
                    if d <= 11.0 {
                        let stripe = ((dx + dy).rem_euclid(5) == 0) || ((dx - dy).rem_euclid(6) == 0);
                        let (b, g, r) = if stripe {
                            (0x45, 0x60, 0xd4)
                        } else {
                            (0x6b, 0x99, 0xf2)
                        };
                        let aa = ((11.0 - d).clamp(0.0, 1.0) * alpha as f32) as u8;
                        buf.blend_pixel(cx + dx, cy + dy, b, g, r, aa);
                    }
                }
            }
            // Trailing yarn string
            for i in 0..8 {
                let sx = cx + 9 + i;
                let sy = cy + 6 + ((i as f32 * 0.6).sin() * 2.5).round() as i32;
                buf.blend_pixel(sx, sy, 0x45, 0x60, 0xd4, alpha);
                buf.blend_pixel(sx, sy + 1, 0x45, 0x60, 0xd4, alpha);
            }
        }
        "fish" => {
            // Body ellipse + tail triangle
            for dy in -6..=6 {
                for dx in -10..=8 {
                    let nx = dx as f32 / 9.0;
                    let ny = dy as f32 / 5.5;
                    if nx * nx + ny * ny <= 1.0 {
                        buf.blend_pixel(cx + dx, cy + dy, 0xe8, 0xa8, 0x5c, alpha);
                    }
                }
            }
            for dx in 7..=13 {
                let span = (dx - 6).min(6);
                for dy in -span..=span {
                    buf.blend_pixel(cx + dx, cy + dy, 0xd2, 0x8e, 0x44, alpha);
                }
            }
            buf.blend_pixel(cx - 5, cy - 1, 0x20, 0x20, 0x20, alpha);
            buf.blend_pixel(cx - 5, cy - 2, 0x20, 0x20, 0x20, alpha);
        }
        "tennis_ball" => {
            for dy in -10i32..=10 {
                for dx in -10i32..=10 {
                    let d = (dx as f32).hypot(dy as f32);
                    if d <= 10.0 {
                        let seam = ((dx as f32 + 5.0).hypot(dy as f32) - 6.0).abs() < 1.15
                            || ((dx as f32 - 5.0).hypot(dy as f32) - 6.0).abs() < 1.15;
                        let (b, g, r) = if d >= 9.0 {
                            (0x22, 0x45, 0x35)
                        } else if seam {
                            (0xf4, 0xfa, 0xff)
                        } else {
                            (0x3a, 0xe2, 0xcc)
                        };
                        let aa = ((10.0 - d).clamp(0.0, 1.0) * alpha as f32) as u8;
                        buf.blend_pixel(cx + dx, cy + dy, b, g, r, aa);
                    }
                }
            }
        }
        "bone" => {
            // Outline + cream fill for cartoon dog bone
            let knobs = [(-8, -3), (-8, 3), (8, -3), (8, 3)];
            for &(kx, ky) in &knobs {
                draw_disc(buf, cx + kx, cy + ky, 4.3, [0x2a, 0x35, 0x4a], alpha);
            }
            for dy in -4..=4 {
                for dx in -8..=8 {
                    buf.blend_pixel(cx + dx, cy + dy, 0x2a, 0x35, 0x4a, alpha);
                }
            }
            for &(kx, ky) in &knobs {
                draw_disc(buf, cx + kx, cy + ky, 3.0, [0xe4, 0xf2, 0xfb], alpha);
            }
            for dy in -2..=2 {
                for dx in -8..=8 {
                    buf.blend_pixel(cx + dx, cy + dy, 0xe4, 0xf2, 0xfb, alpha);
                }
            }
        }
        "paw" => {
            for (px, py, rad) in [
                (0, 2, 4.0f32),
                (-4, -3, 2.0),
                (0, -5, 2.0),
                (4, -3, 2.0),
            ] {
                draw_disc(buf, cx + px, cy + py, rad, color, alpha);
            }
        }
        "claw" => {
            for slash in [-4, 0, 4] {
                for k in -6..=6 {
                    buf.blend_pixel(cx + slash + k / 2, cy + k, color[0], color[1], color[2], alpha);
                    buf.blend_pixel(
                        cx + slash + k / 2 + 1,
                        cy + k,
                        color[0],
                        color[1],
                        color[2],
                        alpha,
                    );
                }
            }
        }
        "note" => {
            draw_disc(buf, cx - 3, cy + 4, 3.2, color, alpha);
            draw_disc(buf, cx + 5, cy + 2, 3.2, color, alpha);
            for y in -6..=4 {
                buf.blend_pixel(cx - 1, cy + y, color[0], color[1], color[2], alpha);
                buf.blend_pixel(cx + 7, cy + y - 2, color[0], color[1], color[2], alpha);
            }
            for x in -1..=7 {
                let y = cy - 6 - (x + 1) / 4;
                buf.blend_pixel(cx + x, y, color[0], color[1], color[2], alpha);
                buf.blend_pixel(cx + x, y + 1, color[0], color[1], color[2], alpha);
            }
        }
        _ => {
            draw_disc(buf, cx, cy, (radius / 2) as f32, color, alpha);
        }
    }
}

fn draw_disc(buf: &mut PixelBuffer, cx: i32, cy: i32, r: f32, color: [u8; 3], alpha: u8) {
    let ri = r.ceil() as i32 + 1;
    for dy in -ri..=ri {
        for dx in -ri..=ri {
            let d = (dx as f32).hypot(dy as f32);
            if d <= r + 0.5 {
                let aa = ((r + 0.5 - d).clamp(0.0, 1.0) * alpha as f32) as u8;
                buf.blend_pixel(cx + dx, cy + dy, color[0], color[1], color[2], aa);
            }
        }
    }
}

fn draw_heart(buf: &mut PixelBuffer, cx: i32, cy: i32, size: i32, alpha: u8, color: [u8; 3]) {
    let s = size as f32;
    for dy in -size..=size {
        for dx in -size..=size {
            let x = dx as f32 / s;
            let y = -dy as f32 / s + 0.15;
            let eq = (x * x + y * y - 0.65).powi(3) - x * x * y * y * y * 1.4;
            if eq <= 0.0 {
                buf.blend_pixel(cx + dx, cy + dy, color[0], color[1], color[2], alpha);
            }
        }
    }
}

fn draw_anger(buf: &mut PixelBuffer, cx: i32, cy: i32, size: i32, alpha: u8, color: [u8; 3]) {
    for (sx, sy) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        for t in 2..=size {
            let ax = cx + sx * t;
            let ay = cy + sy * 2;
            buf.blend_pixel(ax, ay, color[0], color[1], color[2], alpha);
            buf.blend_pixel(ax, ay + sy, color[0], color[1], color[2], alpha);
            let bx = cx + sx * 2;
            let by = cy + sy * t;
            buf.blend_pixel(bx, by, color[0], color[1], color[2], alpha);
            buf.blend_pixel(bx + sx, by, color[0], color[1], color[2], alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas::LoadedSkin;
    use crate::species::{
        AnimSpec, Capabilities, PersonalityConfig, PhysicsConfig, SocialConfig, SpeciesManifest,
        SpeciesRegistry,
    };
    use crate::world::DesktopSnapshot;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    #[test]
    fn renders_pet_and_effects_into_premultiplied_bgra() {
        let mut anims = BTreeMap::new();
        anims.insert(
            "idle".into(),
            AnimSpec {
                frames: "idle".into(),
                fps: 8.0,
                loop_anim: true,
                mirror_when_left: true,
                fallback: None,
            },
        );
        let manifest = SpeciesManifest {
            id: "cat".into(),
            display_name: "Mèo".into(),
            default_skin: "default".into(),
            base_size: [160, 148],
            pad: [24, 28],
            skin_names: BTreeMap::new(),
            capabilities: Capabilities::default(),
            physics: PhysicsConfig::default(),
            animations: anims,
            hitboxes: vec![],
            personality: PersonalityConfig::default(),
            social: SocialConfig::default(),
        };
        let skin = Arc::new(LoadedSkin::from_solid_frame(160, 148, &["idle"]));
        let mut reg = SpeciesRegistry::new();
        reg.register_in_memory(manifest, skin);

        let mut world = WorldState::new(DesktopSnapshot::empty(1920, 1080));
        let id = world.spawn_pet(&reg, "cat", None, 1.0, None).unwrap();
        world.pet_mut(id).unwrap().say("♥".into(), 1.0, 5.0);
        world.laser_active = true;

        let renderer = SceneRenderer::new(None);
        let (cw, ch) = world.pet(id).unwrap().canvas_size();
        let mut cache = PetRendererCache::new(cw, ch);
        assert!(renderer.render_pet(world.pet(id).unwrap(), 1.0, &mut cache));
        assert!(cache.buffer.data.iter().any(|&b| b > 0));
        assert!(!renderer.render_pet(world.pet(id).unwrap(), 1.0, &mut cache));

        let clusters = renderer.collect_effect_clusters(&world, (400, 400), 1.0);
        assert_eq!(clusters.len(), 2);
        let mut obuf = PixelBuffer::new(1, 1);
        for c in &clusters {
            renderer.render_effect_cluster(c, &mut obuf);
            assert!(obuf.data.iter().any(|&b| b > 0));
        }
    }

    #[test]
    fn renders_tennis_ball_and_bone_icons() {
        let mut buf = PixelBuffer::new(40, 40);
        draw_icon(&mut buf, 20, 20, 14, "tennis_ball", 255, [0, 0, 0]);
        assert!(buf.data.iter().any(|&b| b > 0));

        buf.clear();
        draw_icon(&mut buf, 20, 20, 14, "bone", 255, [0, 0, 0]);
        assert!(buf.data.iter().any(|&b| b > 0));
    }
}

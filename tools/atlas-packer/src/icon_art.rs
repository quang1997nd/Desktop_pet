use std::fs;
use std::io::Cursor;
use std::path::Path;

use image::imageops::FilterType;
use image::{ImageFormat, Rgba, RgbaImage};

#[derive(Clone, Copy)]
pub enum AppIconKind {
    CorgiClassic,
    CorgiTricolor,
    CatMeo,
}

struct BadgeColors {
    bg_top: [u8; 3],
    bg_bot: [u8; 3],
    border: [u8; 3],
    outline: [u8; 4],
    cap: [u8; 4],
    cheek: [u8; 4],
    white: [u8; 4],
    ear_pink: [u8; 4],
    eye: [u8; 4],
    nose: [u8; 4],
    tongue: [u8; 4],
}

fn palette(kind: AppIconKind) -> BadgeColors {
    match kind {
        AppIconKind::CorgiClassic => BadgeColors {
            bg_top: [0xff, 0xf3, 0xe0],
            bg_bot: [0xff, 0xdc, 0xb2],
            border: [0xd9, 0x82, 0x3b],
            outline: [0x3a, 0x22, 0x16, 0xff],
            cap: [0xe8, 0x92, 0x38, 0xff],
            cheek: [0xf6, 0xb2, 0x5c, 0xff],
            white: [0xff, 0xfa, 0xf2, 0xff],
            ear_pink: [0xf4, 0x8f, 0xa8, 0xff],
            eye: [0x1e, 0x15, 0x12, 0xff],
            nose: [0x24, 0x1a, 0x17, 0xff],
            tongue: [0xf5, 0x6c, 0x8e, 0xff],
        },
        AppIconKind::CorgiTricolor => BadgeColors {
            bg_top: [0xe8, 0xf4, 0xff],
            bg_bot: [0xc9, 0xe5, 0xff],
            border: [0x4c, 0x8f, 0xc9, 0xff][..3].try_into().unwrap(),
            outline: [0x1a, 0x18, 0x20, 0xff],
            cap: [0x30, 0x2e, 0x36, 0xff],
            cheek: [0xdc, 0x88, 0x3c, 0xff],
            white: [0xff, 0xfa, 0xf2, 0xff],
            ear_pink: [0xf4, 0x8f, 0xa8, 0xff],
            eye: [0x14, 0x12, 0x17, 0xff],
            nose: [0x18, 0x15, 0x1b, 0xff],
            tongue: [0xf5, 0x6c, 0x8e, 0xff],
        },
        AppIconKind::CatMeo => BadgeColors {
            bg_top: [0xf6, 0xee, 0xff],
            bg_bot: [0xe5, 0xd4, 0xff],
            border: [0x92, 0x6c, 0xc7],
            outline: [0x35, 0x23, 0x3a, 0xff],
            cap: [0xf2, 0x9b, 0x4b, 0xff],
            cheek: [0xff, 0xbd, 0x7a, 0xff],
            white: [0xff, 0xf9, 0xf4, 0xff],
            ear_pink: [0xf5, 0x92, 0xae, 0xff],
            eye: [0x22, 0x18, 0x26, 0xff],
            nose: [0xf2, 0x74, 0x92, 0xff],
            tongue: [0xf5, 0x6c, 0x8e, 0xff],
        },
    }
}

struct Grid {
    w: i32,
    h: i32,
    cells: Vec<[u8; 4]>,
}

impl Grid {
    fn new(w: i32, h: i32) -> Self {
        Self {
            w,
            h,
            cells: vec![[0, 0, 0, 0]; (w * h) as usize],
        }
    }

    fn set(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.cells[(y * self.w + x) as usize] = c;
        }
    }

    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: [u8; 4]) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set(x, y, c);
            }
        }
    }

    fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: [u8; 4]) {
        let x0 = (cx - rx - 1.0).floor() as i32;
        let x1 = (cx + rx + 1.0).ceil() as i32;
        let y0 = (cy - ry - 1.0).floor() as i32;
        let y1 = (cy + ry + 1.0).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let nx = (x as f32 - cx) / rx;
                let ny = (y as f32 - cy) / ry;
                if nx * nx + ny * ny <= 1.0 {
                    self.set(x, y, c);
                }
            }
        }
    }

    fn apply_outline(&mut self, outline: [u8; 4]) {
        let orig = self.cells.clone();
        for y in 0..self.h {
            for x in 0..self.w {
                if orig[(y * self.w + x) as usize][3] != 0 {
                    continue;
                }
                let touches = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|&(dx, dy)| {
                    let nx = x + dx;
                    let ny = y + dy;
                    nx >= 0
                        && ny >= 0
                        && nx < self.w
                        && ny < self.h
                        && orig[(ny * self.w + nx) as usize][3] > 0
                });
                if touches {
                    self.set(x, y, outline);
                }
            }
        }
    }
}

fn draw_corgi_head_grid(pal: &BadgeColors) -> Grid {
    let mut g = Grid::new(24, 24);
    // Tall upright Corgi radar ears (left & right)
    for row in 0..8 {
        let half = ((7 - row) as f32 * 0.42).round() as i32;
        for dx in -half..=half {
            g.set(6 + dx, 8 - row, pal.cap);
            g.set(17 + dx, 8 - row, pal.cap);
        }
        if row >= 1 && row <= 5 {
            let ih = ((5 - row) as f32 * 0.25).floor() as i32;
            for dx in -ih..=ih {
                g.set(6 + dx, 8 - row, pal.ear_pink);
                g.set(17 + dx, 8 - row, pal.ear_pink);
            }
        }
    }
    // Fluffy head silhouette
    g.ellipse(11.5, 13.5, 6.8, 5.6, pal.cap);
    g.ellipse(11.5, 15.2, 6.6, 3.8, pal.cheek);
    // White forehead blaze & muzzle ruff
    g.rect(10, 8, 13, 14, pal.white);
    g.ellipse(11.5, 16.0, 4.4, 2.8, pal.white);
    // Eyebrows (tiny accent dots above eyes for tricolor/expressiveness)
    g.rect(7, 10, 8, 10, pal.cheek);
    g.rect(15, 10, 16, 10, pal.cheek);
    // Sparkling dark eyes
    g.rect(7, 12, 8, 13, pal.eye);
    g.set(7, 12, pal.white);
    g.rect(15, 12, 16, 13, pal.eye);
    g.set(15, 12, pal.white);
    // Button nose
    g.rect(11, 14, 12, 15, pal.nose);
    // Smile + happy pink tongue
    g.set(10, 16, pal.outline);
    g.set(13, 16, pal.outline);
    g.rect(11, 17, 12, 19, pal.tongue);
    // Little white chest fluff at bottom
    g.ellipse(11.5, 20.5, 4.5, 2.0, pal.white);
    g.apply_outline(pal.outline);
    g
}

fn draw_cat_head_grid(pal: &BadgeColors) -> Grid {
    let mut g = Grid::new(24, 24);
    // Pointed cat ears
    for row in 0..6 {
        let w = (5 - row) / 2;
        for dx in -w..=w {
            g.set(6 + dx, 9 - row, pal.cap);
            g.set(17 + dx, 9 - row, pal.cap);
        }
        if row >= 1 && row <= 3 {
            g.set(6, 9 - row, pal.ear_pink);
            g.set(17, 9 - row, pal.ear_pink);
        }
    }
    // Round face
    g.ellipse(11.5, 14.0, 6.8, 5.4, pal.cap);
    g.ellipse(11.5, 15.8, 5.8, 3.3, pal.cheek);
    g.ellipse(11.5, 16.4, 3.8, 2.2, pal.white);
    // Forehead tabby stripes
    g.rect(11, 9, 12, 11, pal.outline);
    g.set(9, 10, pal.outline);
    g.set(14, 10, pal.outline);
    // Eyes
    g.rect(7, 13, 8, 14, pal.eye);
    g.set(7, 13, pal.white);
    g.rect(15, 13, 16, 14, pal.eye);
    g.set(15, 13, pal.white);
    // Rosy cheeks
    g.rect(5, 15, 6, 15, pal.ear_pink);
    g.rect(17, 15, 18, 15, pal.ear_pink);
    // Pink nose & ":3" smile
    g.rect(11, 15, 12, 15, pal.nose);
    g.set(10, 16, pal.outline);
    g.set(13, 16, pal.outline);
    g.apply_outline(pal.outline);
    g
}

fn render_badge_256(kind: AppIconKind) -> RgbaImage {
    let pal = palette(kind);
    let size = 256u32;
    let mut img = RgbaImage::new(size, size);

    // Draw smooth rounded squircle badge (margin = 12, radius = 54)
    let margin = 12.0f32;
    let r = 54.0f32;
    let inner = size as f32 - margin * 2.0;
    let half = inner / 2.0;
    let center = size as f32 / 2.0;

    for y in 0..size {
        let t = ((y as f32 - margin) / inner).clamp(0.0, 1.0);
        let bg_r = (pal.bg_top[0] as f32 * (1.0 - t) + pal.bg_bot[0] as f32 * t).round() as u8;
        let bg_g = (pal.bg_top[1] as f32 * (1.0 - t) + pal.bg_bot[1] as f32 * t).round() as u8;
        let bg_b = (pal.bg_top[2] as f32 * (1.0 - t) + pal.bg_bot[2] as f32 * t).round() as u8;
        for x in 0..size {
            let dx = ((x as f32 + 0.5) - center).abs() - (half - r);
            let dy = ((y as f32 + 0.5) - center).abs() - (half - r);
            let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - r;
            if dist <= 1.0 {
                let cov = (1.0 - dist.clamp(0.0, 1.0)) * 255.0;
                if dist > -5.0 {
                    // Soft border ring
                    let mix = ((dist + 5.0) / 5.0).clamp(0.0, 1.0);
                    let cr = (bg_r as f32 * (1.0 - mix) + pal.border[0] as f32 * mix).round() as u8;
                    let cg = (bg_g as f32 * (1.0 - mix) + pal.border[1] as f32 * mix).round() as u8;
                    let cb = (bg_b as f32 * (1.0 - mix) + pal.border[2] as f32 * mix).round() as u8;
                    img.put_pixel(x, y, Rgba([cr, cg, cb, cov.round() as u8]));
                } else {
                    img.put_pixel(x, y, Rgba([bg_r, bg_g, bg_b, 255]));
                }
            }
        }
    }

    let grid = match kind {
        AppIconKind::CorgiClassic | AppIconKind::CorgiTricolor => draw_corgi_head_grid(&pal),
        AppIconKind::CatMeo => draw_cat_head_grid(&pal),
    };

    // Scale 24x24 pixel art by 8x -> 192x192 centered in 256x256
    let scale = 8i32;
    let ox = (size as i32 - grid.w * scale) / 2;
    let oy = (size as i32 - grid.h * scale) / 2 + 4;
    for gy in 0..grid.h {
        for gx in 0..grid.w {
            let c = grid.cells[(gy * grid.w + gx) as usize];
            if c[3] == 0 {
                continue;
            }
            for sy in 0..scale {
                for sx in 0..scale {
                    let px = ox + gx * scale + sx;
                    let py = oy + gy * scale + sy;
                    if px >= 0 && py >= 0 && px < size as i32 && py < size as i32 {
                        img.put_pixel(px as u32, py as u32, Rgba(c));
                    }
                }
            }
        }
    }

    img
}

fn encode_png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(buf.into_inner())
}

fn write_multi_ico(path: &Path, master_256: &RgbaImage) -> Result<(), String> {
    let sizes = [16u32, 32, 48, 256];
    let mut payloads = Vec::with_capacity(sizes.len());
    for s in sizes {
        let resized = if s == 256 {
            master_256.clone()
        } else {
            image::imageops::resize(master_256, s, s, FilterType::Lanczos3)
        };
        payloads.push((s, encode_png(&resized)?));
    }

    let count = payloads.len() as u16;
    let mut out = Vec::new();
    // ICONDIR
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (count as u32) * 16;
    for (s, png) in &payloads {
        let dim_byte = if *s >= 256 { 0u8 } else { *s as u8 };
        out.push(dim_byte);
        out.push(dim_byte);
        out.push(0); // color count
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bit count
        out.extend_from_slice(&(png.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }

    for (_, png) in &payloads {
        out.extend_from_slice(png);
    }

    fs::write(path, out).map_err(|e| format!("Failed writing {}: {e}", path.display()))
}

pub fn generate_all_icons(out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Failed creating {}: {e}", out_dir.display()))?;

    let specs = [
        ("corgi_classic", AppIconKind::CorgiClassic),
        ("corgi_tricolor", AppIconKind::CorgiTricolor),
        ("cat_meo", AppIconKind::CatMeo),
    ];

    for (name, kind) in specs {
        let master = render_badge_256(kind);
        let png_path = out_dir.join(format!("{name}.png"));
        let ico_path = out_dir.join(format!("{name}.ico"));
        master
            .save(&png_path)
            .map_err(|e| format!("Failed saving {}: {e}", png_path.display()))?;
        write_multi_ico(&ico_path, &master)?;
        println!("Generated app icon: {} (.ico + .png)", ico_path.display());
    }
    Ok(())
}

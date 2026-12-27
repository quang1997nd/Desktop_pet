use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct AtlasMeta {
    pub frame_width: u32,
    pub frame_height: u32,
    pub columns: u32,
    #[serde(default = "default_climb_reach_ratio")]
    pub climb_reach_ratio: f32,
    pub animations: BTreeMap<String, AtlasAnimRange>,
}

fn default_climb_reach_ratio() -> f32 {
    0.25
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct AtlasAnimRange {
    pub start_frame: u32,
    pub count: u32,
}

#[derive(Clone)]
pub struct FrameData {
    pub frame_width: u32,
    pub frame_height: u32,
    pub offset_x: u32,
    pub offset_y: u32,
    pub crop_width: u32,
    pub crop_height: u32,
    /// Tight-cropped premultiplied BGRA bytes (B, G, R, A)
    pub bgra: Vec<u8>,
}

impl FrameData {
    /// Non-transparent bounding box `[left, top, right, bottom]` inside logical `frame_width x frame_height`.
    pub fn bbox(&self, flip_x: bool) -> [u32; 4] {
        let l = self.offset_x;
        let t = self.offset_y;
        let r = self.offset_x + self.crop_width;
        let b = self.offset_y + self.crop_height;
        if flip_x {
            [self.frame_width - r, t, self.frame_width - l, b]
        } else {
            [l, t, r, b]
        }
    }

    #[inline]
    pub fn sample_bgra(&self, sx: u32, sy: u32, flip_x: bool) -> [u8; 4] {
        let fx = if flip_x {
            if sx >= self.frame_width {
                return [0, 0, 0, 0];
            }
            self.frame_width - 1 - sx
        } else {
            sx
        };
        if fx < self.offset_x
            || sy < self.offset_y
            || fx >= self.offset_x + self.crop_width
            || sy >= self.offset_y + self.crop_height
        {
            return [0, 0, 0, 0];
        }
        let cx = fx - self.offset_x;
        let cy = sy - self.offset_y;
        let i = ((cy * self.crop_width + cx) * 4) as usize;
        [
            self.bgra[i],
            self.bgra[i + 1],
            self.bgra[i + 2],
            self.bgra[i + 3],
        ]
    }
}

pub struct LoadedSkin {
    pub meta: AtlasMeta,
    pub frames: Vec<FrameData>,
}

impl LoadedSkin {
    pub fn load(skin_dir: &Path) -> Result<Self, String> {
        let meta_path = skin_dir.join("atlas.toml");
        let meta_str = fs::read_to_string(&meta_path)
            .map_err(|e| format!("Failed reading {}: {e}", meta_path.display()))?;
        let meta: AtlasMeta = toml::from_str(&meta_str)
            .map_err(|e| format!("Invalid {}: {e}", meta_path.display()))?;

        let png_path = skin_dir.join("atlas.png");
        let sheet = image::open(&png_path)
            .map_err(|e| format!("Failed opening {}: {e}", png_path.display()))?
            .to_rgba8();

        let (sw, sh) = sheet.dimensions();
        let fw = meta.frame_width;
        let fh = meta.frame_height;
        let cols = meta.columns.max(1);
        let max_frame_idx = meta
            .animations
            .values()
            .map(|r| r.start_frame + r.count)
            .max()
            .unwrap_or(0);

        let mut frames = Vec::with_capacity(max_frame_idx as usize);
        for idx in 0..max_frame_idx {
            let col = idx % cols;
            let row = idx / cols;
            let ox = col * fw;
            let oy = row * fh;
            if ox + fw > sw || oy + fh > sh {
                return Err(format!(
                    "Atlas {} too small for frame {idx} ({ox}+{fw}x{oy}+{fh} vs {sw}x{sh})",
                    png_path.display()
                ));
            }
            frames.push(extract_frame(&sheet, ox, oy, fw, fh));
        }

        Ok(Self { meta, frames })
    }

    pub fn from_solid_frame(frame_w: u32, frame_h: u32, anim_names: &[&str]) -> Self {
        let ox = frame_w / 4;
        let oy = frame_h / 4;
        let cw = (frame_w * 3 / 4).saturating_sub(ox).max(1);
        let ch = (frame_h * 3 / 4).saturating_sub(oy).max(1);
        let mut bgra = vec![0u8; (cw * ch * 4) as usize];
        for px in bgra.chunks_exact_mut(4) {
            px[0] = 80;
            px[1] = 160;
            px[2] = 240;
            px[3] = 255;
        }
        let frame = FrameData {
            frame_width: frame_w,
            frame_height: frame_h,
            offset_x: ox,
            offset_y: oy,
            crop_width: cw,
            crop_height: ch,
            bgra,
        };
        let mut animations = BTreeMap::new();
        for name in anim_names {
            animations.insert(
                (*name).to_string(),
                AtlasAnimRange {
                    start_frame: 0,
                    count: 1,
                },
            );
        }
        Self {
            meta: AtlasMeta {
                frame_width: frame_w,
                frame_height: frame_h,
                columns: 1,
                climb_reach_ratio: 0.25,
                animations,
            },
            frames: vec![frame],
        }
    }

    pub fn animation_range(&self, name: &str) -> Option<AtlasAnimRange> {
        self.meta.animations.get(name).copied()
    }

    pub fn get_frame(&self, name: &str, index: usize) -> Option<&FrameData> {
        let range = self.meta.animations.get(name)?;
        if range.count == 0 {
            return None;
        }
        let i = range.start_frame as usize + (index % range.count as usize);
        self.frames.get(i)
    }
}

fn extract_frame(sheet: &image::RgbaImage, ox: u32, oy: u32, fw: u32, fh: u32) -> FrameData {
    let mut min_x = fw;
    let mut min_y = fh;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    for y in 0..fh {
        for x in 0..fw {
            if sheet.get_pixel(ox + x, oy + y)[3] > 0 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + 1);
                max_y = max_y.max(y + 1);
            }
        }
    }

    if min_x >= max_x || min_y >= max_y {
        return FrameData {
            frame_width: fw,
            frame_height: fh,
            offset_x: 0,
            offset_y: 0,
            crop_width: 1,
            crop_height: 1,
            bgra: vec![0, 0, 0, 0],
        };
    }

    let cw = max_x - min_x;
    let ch = max_y - min_y;
    let mut bgra = vec![0u8; (cw * ch * 4) as usize];
    for cy in 0..ch {
        for cx in 0..cw {
            let p = sheet.get_pixel(ox + min_x + cx, oy + min_y + cy);
            let a = p[3];
            if a > 0 {
                let dst = ((cy * cw + cx) * 4) as usize;
                if a == 255 {
                    bgra[dst] = p[2];
                    bgra[dst + 1] = p[1];
                    bgra[dst + 2] = p[0];
                    bgra[dst + 3] = 255;
                } else {
                    let a16 = a as u16;
                    bgra[dst] = ((p[2] as u16 * a16 + 127) / 255) as u8;
                    bgra[dst + 1] = ((p[1] as u16 * a16 + 127) / 255) as u8;
                    bgra[dst + 2] = ((p[0] as u16 * a16 + 127) / 255) as u8;
                    bgra[dst + 3] = a;
                }
            }
        }
    }

    FrameData {
        frame_width: fw,
        frame_height: fh,
        offset_x: min_x,
        offset_y: min_y,
        crop_width: cw,
        crop_height: ch,
        bgra,
    }
}

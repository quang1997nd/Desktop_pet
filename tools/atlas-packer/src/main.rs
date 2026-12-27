mod corgi_art;
mod icon_art;

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use image::{ImageBuffer, RgbaImage};
use serde::Serialize;

const GRID_COLUMNS: u32 = 4;
const MAGENTA_TOLERANCE: u8 = 48;
const MAGENTA_SATURATION: u8 = 110;
const EDGE_SPILL_ALLOWANCE: u8 = 28;

#[derive(Clone)]
struct RawCell {
    bounds: [f32; 4], // left, top, right, bottom
    image: RgbaImage,
}

#[derive(Serialize)]
struct AtlasMeta {
    frame_width: u32,
    frame_height: u32,
    columns: u32,
    climb_reach_ratio: f32,
    animations: BTreeMap<String, AnimMeta>,
}

#[derive(Serialize)]
struct AnimMeta {
    start_frame: u32,
    count: u32,
}

fn process_sheet(
    path: &Path,
    mut row_count: u32,
    detect_walk_strip: bool,
) -> Result<(u32, Vec<Vec<RawCell>>), String> {
    let img = image::open(path)
        .map_err(|e| format!("Failed to open {}: {e}", path.display()))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    if w % GRID_COLUMNS != 0 {
        return Err(format!(
            "{} width {w} not divisible by {GRID_COLUMNS}",
            path.display()
        ));
    }
    let cell_w = w / GRID_COLUMNS;

    let mut excess_map = vec![0u8; (w * h) as usize];
    let mut alpha_map = vec![0u8; (w * h) as usize];
    let mut rgba = img.into_raw();

    for y in 0..h {
        for x in 0..w {
            let idx = (y * w + x) as usize;
            let p = idx * 4;
            let r = rgba[p];
            let g = rgba[p + 1];
            let b = rgba[p + 2];
            let a = rgba[p + 3];

            let magenta = r.min(b);
            let distance = (255 - magenta).max(g);
            let excess = magenta.saturating_sub(g);
            excess_map[idx] = excess;

            let keep = distance > MAGENTA_TOLERANCE && excess < MAGENTA_SATURATION;
            let new_a = if keep { a } else { 0 };
            alpha_map[idx] = new_a;
            rgba[p + 3] = new_a;
        }
    }

    if detect_walk_strip && w == GRID_COLUMNS * h {
        let mid_y = h / 2;
        let has_mid_art = (0..w).any(|x| alpha_map[(mid_y * w + x) as usize] > 0);
        if has_mid_art {
            row_count = 1;
        }
    }

    if h % row_count != 0 || cell_w == 0 || h / row_count == 0 {
        return Err(format!(
            "{} must divide evenly into a {} x {} grid.",
            path.display(),
            GRID_COLUMNS,
            row_count
        ));
    }
    let cell_h = h / row_count;

    // 9x9 MinFilter on alpha (separable 1D min pass for fast execution)
    let mut min_horiz = vec![0u8; (w * h) as usize];
    let radius: i32 = 4;
    for y in 0..h as i32 {
        let row_off = (y as u32 * w) as usize;
        for x in 0..w as i32 {
            let mut m = 255u8;
            let x0 = (x - radius).max(0);
            let x1 = (x + radius).min(w as i32 - 1);
            for xx in x0..=x1 {
                let v = alpha_map[row_off + xx as usize];
                if v < m {
                    m = v;
                    if m == 0 {
                        break;
                    }
                }
            }
            min_horiz[row_off + x as usize] = m;
        }
    }

    for y in 0..h as i32 {
        let y0 = (y - radius).max(0);
        let y1 = (y + radius).min(h as i32 - 1);
        for x in 0..w as i32 {
            let mut m = 255u8;
            for yy in y0..=y1 {
                let v = min_horiz[(yy as u32 * w + x as u32) as usize];
                if v < m {
                    m = v;
                    if m == 0 {
                        break;
                    }
                }
            }
            let idx = (y as u32 * w + x as u32) as usize;
            let edge = 255 - m;
            let fringe = excess_map[idx].saturating_sub(EDGE_SPILL_ALLOWANCE);
            let spill = ((edge as u16 * fringe as u16) / 255) as u8;
            let p = idx * 4;
            rgba[p] = rgba[p].saturating_sub(spill);
            rgba[p + 2] = rgba[p + 2].saturating_sub(spill);
        }
    }

    let cleaned: RgbaImage = ImageBuffer::from_raw(w, h, rgba).ok_or("buffer size mismatch")?;
    let mut rows = Vec::with_capacity(row_count as usize);
    for r in 0..row_count {
        let mut cells = Vec::with_capacity(GRID_COLUMNS as usize);
        for c in 0..GRID_COLUMNS {
            let left = c * cell_w;
            let top = r * cell_h;
            let mut min_x = cell_w;
            let mut min_y = cell_h;
            let mut max_x = 0u32;
            let mut max_y = 0u32;
            for cy in 0..cell_h {
                for cx in 0..cell_w {
                    let px = cleaned.get_pixel(left + cx, top + cy);
                    if px[3] > 0 {
                        if cx < min_x {
                            min_x = cx;
                        }
                        if cy < min_y {
                            min_y = cy;
                        }
                        if cx + 1 > max_x {
                            max_x = cx + 1;
                        }
                        if cy + 1 > max_y {
                            max_y = cy + 1;
                        }
                    }
                }
            }
            if min_x >= max_x || min_y >= max_y {
                return Err(format!(
                    "{}: empty sprite at row {}, col {}",
                    path.display(),
                    r + 1,
                    c + 1
                ));
            }
            let crop_w = max_x - min_x;
            let crop_h = max_y - min_y;
            let crop = image::imageops::crop_imm(
                &cleaned,
                left + min_x,
                top + min_y,
                crop_w,
                crop_h,
            )
            .to_image();
            cells.push(RawCell {
                bounds: [min_x as f32, min_y as f32, max_x as f32, max_y as f32],
                image: crop,
            });
        }
        rows.push(cells);
    }

    Ok((cell_w, rows))
}

fn alpha_bbox(img: &RgbaImage) -> Option<[u32; 4]> {
    let (w, h) = img.dimensions();
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    for y in 0..h {
        for x in 0..w {
            if img.get_pixel(x, y)[3] > 0 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + 1);
                max_y = max_y.max(y + 1);
            }
        }
    }
    if min_x < max_x && min_y < max_y {
        Some([min_x, min_y, max_x, max_y])
    } else {
        None
    }
}

fn affine_nearest_crop(
    crop: &RgbaImage,
    out_w: u32,
    out_h: u32,
    inv_scale: f32,
    offset_x: f32,
    offset_y: f32,
) -> RgbaImage {
    let mut out = RgbaImage::new(out_w, out_h);
    let (cw, ch) = crop.dimensions();
    for y in 0..out_h {
        let sy = (inv_scale * (y as f32 + 0.5) + offset_y).floor() as i32;
        if sy < 0 || sy >= ch as i32 {
            continue;
        }
        for x in 0..out_w {
            let sx = (inv_scale * (x as f32 + 0.5) + offset_x).floor() as i32;
            if sx >= 0 && sx < cw as i32 {
                out.put_pixel(x, y, *crop.get_pixel(sx as u32, sy as u32));
            }
        }
    }
    out
}

fn load_cat_input(
    input: &Path,
    frame_w: u32,
    frame_h: u32,
) -> Result<(BTreeMap<String, Vec<RgbaImage>>, f32), String> {
    let mut rows: BTreeMap<String, (u32, Vec<RawCell>)> = BTreeMap::new();
    let align_frames = input.is_dir()
        && ["sheet_move.png", "sheet_air.png", "sheet_idle.png"]
            .iter()
            .all(|f| input.join(f).is_file());

    if input.is_file() {
        let states = [
            "run",
            "idle",
            "sleep",
            "dragged",
            "jump_up",
            "fall_down",
            "climb",
            "grooming",
        ];
        let (cell_w, sheet_rows) = process_sheet(input, states.len() as u32, false)?;
        for (state, frames) in states.into_iter().zip(sheet_rows.into_iter()) {
            rows.insert(state.to_string(), (cell_w, frames));
        }
    } else if align_frames {
        let mut sheets: Vec<(&str, Vec<&str>, bool)> = vec![
            (
                "sheet_move.png",
                vec!["run", "run", "grooming", "grooming"],
                false,
            ),
            (
                "sheet_air.png",
                vec!["jump_up", "jump_up", "fall_down", "fall_down"],
                false,
            ),
            (
                "sheet_idle.png",
                vec!["idle", "sleep", "dragged", "climb"],
                false,
            ),
        ];
        if input.join("sheet_walk.png").is_file() {
            sheets.push(("sheet_walk.png", vec!["walk", "walk"], true));
        }
        for (filename, states, detect_walk) in sheets {
            let path = input.join(filename);
            let (cell_w, sheet_rows) = process_sheet(&path, states.len() as u32, detect_walk)?;
            for (state, frames) in states.into_iter().zip(sheet_rows.into_iter()) {
                let entry = rows
                    .entry(state.to_string())
                    .or_insert_with(|| (cell_w, Vec::new()));
                for mut cell in frames {
                    let (cw, ch) = cell.image.dimensions();
                    let left = (cell_w as f32 - cw as f32) / 2.0;
                    cell.bounds = [left, -(ch as f32), left + cw as f32, 0.0];
                    entry.1.push(cell);
                }
            }
        }
    } else {
        return Err(format!(
            "Unsupported skin input layout at {}",
            input.display()
        ));
    }

    let mut half_width = 0.0f32;
    let mut floors: BTreeMap<String, f32> = BTreeMap::new();
    for (state, (cell_w, frames)) in &rows {
        let cw = *cell_w as f32;
        let mut max_bottom = f32::NEG_INFINITY;
        for cell in frames {
            half_width = half_width.max(0.5 - cell.bounds[0] / cw);
            half_width = half_width.max(cell.bounds[2] / cw - 0.5);
            max_bottom = max_bottom.max(cell.bounds[3]);
        }
        floors.insert(state.clone(), max_bottom);
    }

    let mut sprite_height = 0.0f32;
    for (state, (cell_w, frames)) in &rows {
        let cw = *cell_w as f32;
        let floor = floors[state];
        for cell in frames {
            sprite_height = sprite_height.max((floor - cell.bounds[1]) / cw);
        }
    }

    let scale = (frame_w as f32 / (2.0 * half_width)).min(frame_h as f32 / sprite_height);
    let mut anims: BTreeMap<String, Vec<RgbaImage>> = BTreeMap::new();

    for (state, (cell_w, frames)) in &rows {
        let inv_scale = *cell_w as f32 / scale;
        let source_left = *cell_w as f32 / 2.0 - frame_w as f32 * inv_scale / 2.0;
        let source_top = floors[state] - frame_h as f32 * inv_scale;
        let mut out_frames = Vec::with_capacity(frames.len());
        for cell in frames {
            let mut frame = affine_nearest_crop(
                &cell.image,
                frame_w,
                frame_h,
                inv_scale,
                source_left - cell.bounds[0],
                source_top - cell.bounds[1],
            );
            if align_frames {
                let bbox = alpha_bbox(&frame)
                    .ok_or_else(|| format!("{state}: empty sprite after scaling"))?;
                let cw = bbox[2] - bbox[0];
                let ch = bbox[3] - bbox[1];
                let content = image::imageops::crop_imm(&frame, bbox[0], bbox[1], cw, ch).to_image();
                let mut aligned = RgbaImage::new(frame_w, frame_h);
                let paste_x = (frame_w - cw) / 2;
                let paste_y = frame_h - ch;
                image::imageops::replace(&mut aligned, &content, paste_x as i64, paste_y as i64);
                frame = aligned;
            }
            out_frames.push(frame);
        }
        anims.insert(state.clone(), out_frames);
    }

    if !anims.contains_key("walk") {
        let run = anims["run"].clone();
        anims.insert("walk".to_string(), run);
    }
    let fall = &anims["fall_down"];
    let land = if anims.contains_key("grooming") {
        vec![fall.last().cloned().ok_or("missing fall_down")?]
    } else {
        fall[fall.len() / 2..].to_vec()
    };
    anims.insert("land".to_string(), land);

    let climb_right = anims["climb"]
        .iter()
        .filter_map(alpha_bbox)
        .map(|b| b[2])
        .max()
        .unwrap_or(frame_w / 2);
    let climb_reach_ratio = climb_right as f32 / frame_w as f32 - 0.5;

    Ok((anims, climb_reach_ratio))
}

fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let (w, h) = s
        .split_once('x')
        .ok_or_else(|| format!("Invalid frame-size '{s}', expected WxH"))?;
    Ok((
        w.parse().map_err(|_| format!("Invalid width in '{s}'"))?,
        h.parse().map_err(|_| format!("Invalid height in '{s}'"))?,
    ))
}

fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut generate_corgi: Option<PathBuf> = None;
    let mut generate_icons: Option<PathBuf> = None;
    let mut palette = corgi_art::CorgiPaletteKind::Classic;
    let mut frame_size = (320u32, 296u32);

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--input" => {
                i += 1;
                input = args.get(i).map(PathBuf::from);
            }
            "--output" => {
                i += 1;
                output = args.get(i).map(PathBuf::from);
            }
            "--generate-corgi" => {
                i += 1;
                generate_corgi = args.get(i).map(PathBuf::from);
            }
            "--generate-icons" => {
                i += 1;
                generate_icons = args.get(i).map(PathBuf::from);
            }
            "--palette" => {
                i += 1;
                palette = match args.get(i).map(String::as_str) {
                    Some("tricolor") => corgi_art::CorgiPaletteKind::Tricolor,
                    Some("classic") | None => corgi_art::CorgiPaletteKind::Classic,
                    Some(other) => return Err(format!("Unknown palette: {other}")),
                };
            }
            "--frame-size" => {
                i += 1;
                if let Some(val) = args.get(i) {
                    frame_size = parse_size(val)?;
                }
            }
            other => return Err(format!("Unknown argument: {other}")),
        }
        i += 1;
    }

    if let Some(icons_dir) = generate_icons {
        return icon_art::generate_all_icons(&icons_dir);
    }

    let (frame_w, frame_h) = frame_size;
    let (anims, climb_reach_ratio, output) = if let Some(out_dir) = generate_corgi {
        let (a, ratio) = corgi_art::generate_corgi_animations(palette, frame_w, frame_h);
        (a, ratio, out_dir)
    } else {
        let input = input.ok_or("Missing --input <path> or --generate-corgi <dir>")?;
        let output = output.ok_or("Missing --output <dir>")?;
        let (a, ratio) = load_cat_input(&input, frame_w, frame_h)?;
        (a, ratio, output)
    };

    let total_frames: u32 = anims.values().map(|v| v.len() as u32).sum();
    let columns = 8u32.min(total_frames.max(1));
    let grid_rows = (total_frames + columns - 1) / columns;

    let mut atlas = RgbaImage::new(columns * frame_w, grid_rows * frame_h);
    let mut anim_meta = BTreeMap::new();
    let mut cursor = 0u32;

    for (name, frames) in &anims {
        let start = cursor;
        for frame in frames {
            let col = cursor % columns;
            let row = cursor / columns;
            image::imageops::replace(
                &mut atlas,
                frame,
                (col * frame_w) as i64,
                (row * frame_h) as i64,
            );
            cursor += 1;
        }
        anim_meta.insert(
            name.clone(),
            AnimMeta {
                start_frame: start,
                count: frames.len() as u32,
            },
        );
    }

    fs::create_dir_all(&output)
        .map_err(|e| format!("Failed to create {}: {e}", output.display()))?;
    let atlas_png = output.join("atlas.png");
    atlas
        .save(&atlas_png)
        .map_err(|e| format!("Failed to save {}: {e}", atlas_png.display()))?;

    let meta = AtlasMeta {
        frame_width: frame_w,
        frame_height: frame_h,
        columns,
        climb_reach_ratio,
        animations: anim_meta,
    };
    let meta_toml = toml::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    fs::write(output.join("atlas.toml"), meta_toml)
        .map_err(|e| format!("Failed to write atlas.toml: {e}"))?;

    println!(
        "Packed {} frames ({}x{}) -> {}",
        total_frames,
        frame_w,
        frame_h,
        output.display()
    );
    Ok(())
}

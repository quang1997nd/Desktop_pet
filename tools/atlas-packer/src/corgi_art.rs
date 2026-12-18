use std::collections::BTreeMap;

use image::{Rgba, RgbaImage};

#[derive(Clone, Copy)]
pub enum CorgiPaletteKind {
    Classic,
    Tricolor,
}

#[derive(Clone, Copy)]
struct Palette {
    outline: [u8; 4],
    coat: [u8; 4],
    coat_shade: [u8; 4],
    coat_light: [u8; 4],
    head_cap: [u8; 4],
    cheek: [u8; 4],
    white: [u8; 4],
    white_shade: [u8; 4],
    ear_pink: [u8; 4],
    tongue: [u8; 4],
    eye: [u8; 4],
    nose: [u8; 4],
    collar: [u8; 4],
}

impl Palette {
    fn from_kind(kind: CorgiPaletteKind) -> Self {
        match kind {
            CorgiPaletteKind::Classic => Self {
                outline: [0x3a, 0x22, 0x16, 0xff],
                coat: [0xe8, 0x92, 0x38, 0xff],
                coat_shade: [0xc2, 0x6a, 0x1c, 0xff],
                coat_light: [0xf8, 0xbc, 0x6c, 0xff],
                head_cap: [0xe8, 0x92, 0x38, 0xff],
                cheek: [0xf6, 0xb0, 0x5c, 0xff],
                white: [0xff, 0xfa, 0xf0, 0xff],
                white_shade: [0xe6, 0xdd, 0xd0, 0xff],
                ear_pink: [0xf2, 0x8c, 0xa6, 0xff],
                tongue: [0xf4, 0x6e, 0x8e, 0xff],
                eye: [0x1f, 0x16, 0x12, 0xff],
                nose: [0x24, 0x1b, 0x18, 0xff],
                collar: [0xe2, 0x4b, 0x4b, 0xff],
            },
            CorgiPaletteKind::Tricolor => Self {
                outline: [0x1c, 0x1a, 0x20, 0xff],
                coat: [0x2f, 0x2d, 0x34, 0xff],
                coat_shade: [0x20, 0x1e, 0x25, 0xff],
                coat_light: [0x46, 0x43, 0x4d, 0xff],
                head_cap: [0x2f, 0x2d, 0x34, 0xff],
                cheek: [0xd9, 0x84, 0x3b, 0xff],
                white: [0xff, 0xfa, 0xf0, 0xff],
                white_shade: [0xe2, 0xd9, 0xcc, 0xff],
                ear_pink: [0xf2, 0x8c, 0xa6, 0xff],
                tongue: [0xf4, 0x6e, 0x8e, 0xff],
                eye: [0x14, 0x12, 0x16, 0xff],
                nose: [0x18, 0x16, 0x1a, 0xff],
                collar: [0x3d, 0x9b, 0xd9, 0xff],
            },
        }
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

    fn get(&self, x: i32, y: i32) -> [u8; 4] {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.cells[(y * self.w + x) as usize]
        } else {
            [0, 0, 0, 0]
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

    fn into_scaled_frame(self, frame_w: u32, frame_h: u32, scale: u32) -> RgbaImage {
        let mut min_x = self.w;
        let mut min_y = self.h;
        let mut max_x = 0;
        let mut max_y = 0;
        for y in 0..self.h {
            for x in 0..self.w {
                if self.get(x, y)[3] > 0 {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x + 1);
                    max_y = max_y.max(y + 1);
                }
            }
        }
        let mut out = RgbaImage::new(frame_w, frame_h);
        if min_x >= max_x || min_y >= max_y {
            return out;
        }
        let cw = (max_x - min_x) as u32 * scale;
        let ch = (max_y - min_y) as u32 * scale;
        let ox = frame_w.saturating_sub(cw) / 2;
        let oy = frame_h.saturating_sub(ch);

        for gy in min_y..max_y {
            for gx in min_x..max_x {
                let c = self.get(gx, gy);
                if c[3] == 0 {
                    continue;
                }
                let px0 = ox + (gx - min_x) as u32 * scale;
                let py0 = oy + (gy - min_y) as u32 * scale;
                for sy in 0..scale {
                    for sx in 0..scale {
                        if px0 + sx < frame_w && py0 + sy < frame_h {
                            out.put_pixel(px0 + sx, py0 + sy, Rgba(c));
                        }
                    }
                }
            }
        }
        out
    }
}

#[derive(Clone, Copy)]
struct Pose {
    body_dx: i32,
    body_dy: i32,
    head_dx: i32,
    head_dy: i32,
    ear_tilt: i32,
    tail_dy: i32,
    front_leg_dx: [i32; 2],
    front_leg_dy: [i32; 2],
    back_leg_dx: [i32; 2],
    back_leg_dy: [i32; 2],
    tongue: bool,
    mouth_open: bool,
    eyes_closed: bool,
    sploot: bool,
    curled_sleep: bool,
    dangling: bool,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            body_dx: 0,
            body_dy: 0,
            head_dx: 0,
            head_dy: 0,
            ear_tilt: 0,
            tail_dy: 0,
            front_leg_dx: [0, 0],
            front_leg_dy: [0, 0],
            back_leg_dx: [0, 0],
            back_leg_dy: [0, 0],
            tongue: false,
            mouth_open: false,
            eyes_closed: false,
            sploot: false,
            curled_sleep: false,
            dangling: false,
        }
    }
}

fn draw_corgi(pal: &Palette, pose: Pose) -> Grid {
    let mut g = Grid::new(34, 32);

    if pose.curled_sleep {
        let dy = pose.body_dy;
        // Curled loaf body
        g.ellipse(16.0, 24.0 + dy as f32, 9.5, 5.2, pal.coat);
        g.ellipse(15.5, 25.5 + dy as f32, 8.2, 3.3, pal.coat_shade);
        // Fluffy nub tucked
        g.ellipse(7.0, 24.0 + dy as f32, 2.2, 1.8, pal.coat_light);
        // Head resting on front paws
        g.ellipse(22.0, 22.0 + dy as f32, 5.4, 4.6, pal.head_cap);
        g.ellipse(22.5, 23.5 + dy as f32, 4.5, 2.8, pal.cheek);
        g.rect(22, 23 + dy, 26, 25 + dy, pal.white);
        // Relaxed ears
        g.rect(18, 16 + dy, 20, 19 + dy, pal.head_cap);
        g.set(19, 17 + dy, pal.ear_pink);
        g.rect(22, 16 + dy, 24, 19 + dy, pal.head_cap);
        g.set(23, 17 + dy, pal.ear_pink);
        // Closed eye & nose
        g.rect(21, 22 + dy, 23, 22 + dy, pal.eye);
        g.set(26, 23 + dy, pal.nose);
        // White front paw tucked
        g.rect(19, 26 + dy, 24, 28 + dy, pal.white);
        g.apply_outline(pal.outline);
        return g;
    }

    if pose.sploot {
        let dy = pose.body_dy;
        // Stretched hind legs flat backward (iconic Corgi sploot!)
        g.rect(2, 25 + dy, 8, 27 + dy, pal.coat_shade);
        g.rect(1, 26 + dy, 3, 28 + dy, pal.white);
        g.rect(4, 26 + dy, 9, 28 + dy, pal.coat);
        g.rect(2, 27 + dy, 4, 28 + dy, pal.white);
        // Flat plump torso on floor
        g.ellipse(15.0, 24.5 + dy as f32, 8.0, 3.8, pal.coat);
        g.ellipse(15.0, 26.2 + dy as f32, 7.0, 1.8, pal.white);
        // Cute nub tail wagging
        g.ellipse(7.5, 21.5 + (dy + pose.tail_dy) as f32, 2.1, 1.6, pal.coat_light);
        // Front paws stretched forward
        g.rect(22, 26 + dy, 27, 28 + dy, pal.white);
        // Happy head
        draw_head(&mut g, pal, 22, 17 + dy, pose);
        g.apply_outline(pal.outline);
        return g;
    }

    let bx = 14 + pose.body_dx;
    let by = 20 + pose.body_dy;

    // Far-side legs (slightly shaded)
    draw_leg(&mut g, pal.coat_shade, pal.white_shade, bx - 5 + pose.back_leg_dx[1], by + 3 + pose.back_leg_dy[1], pose.dangling);
    draw_leg(&mut g, pal.coat_shade, pal.white_shade, bx + 5 + pose.front_leg_dx[1], by + 3 + pose.front_leg_dy[1], pose.dangling);

    // Nub tail (Corgi bob tail!)
    let tx = bx - 8;
    let ty = by - 2 + pose.tail_dy;
    g.ellipse(tx as f32, ty as f32, 2.4, 2.0, pal.coat_light);
    g.set(tx - 1, ty, pal.white);

    // Chubby barrel body
    g.ellipse(bx as f32, by as f32, 7.8, 5.2, pal.coat);
    g.ellipse((bx - 1) as f32, (by + 2) as f32, 6.8, 2.6, pal.coat_shade);
    g.ellipse((bx + 1) as f32, (by - 3) as f32, 5.6, 1.8, pal.coat_light);
    // White belly & chest ruff
    g.ellipse((bx + 1) as f32, by as f32 + 3.4, 5.6, 1.8, pal.white);
    g.ellipse((bx + 6) as f32, (by + 1) as f32, 3.0, 3.6, pal.white);

    // Collar
    g.rect(bx + 4, by - 3, bx + 6, by + 1, pal.collar);

    // Near-side stubby legs with white socks
    draw_leg(&mut g, pal.coat, pal.white, bx - 6 + pose.back_leg_dx[0], by + 3 + pose.back_leg_dy[0], pose.dangling);
    draw_leg(&mut g, pal.coat, pal.white, bx + 4 + pose.front_leg_dx[0], by + 3 + pose.front_leg_dy[0], pose.dangling);

    // Head
    draw_head(&mut g, pal, bx + 7 + pose.head_dx, by - 6 + pose.head_dy, pose);

    g.apply_outline(pal.outline);
    g
}

fn draw_leg(g: &mut Grid, upper: [u8; 4], sock: [u8; 4], x: i32, y: i32, dangling: bool) {
    if dangling {
        g.rect(x, y, x + 2, y + 2, upper);
        g.rect(x, y + 3, x + 2, y + 5, sock);
        g.set(x + 3, y + 5, sock);
    } else {
        g.rect(x, y, x + 2, y + 1, upper);
        g.rect(x, y + 2, x + 2, y + 4, sock);
        g.set(x + 3, y + 4, sock);
    }
}

fn draw_head(g: &mut Grid, pal: &Palette, hx: i32, hy: i32, pose: Pose) {
    // Far ear (big Corgi radar ear)
    let et = pose.ear_tilt;
    for row in 0..6 {
        let w = (5 - row) / 2;
        for dx in 0..=w {
            g.set(hx - 4 - et + dx, hy - 3 - row, pal.head_cap);
        }
        if row >= 1 && row <= 3 {
            g.set(hx - 3 - et, hy - 3 - row, pal.ear_pink);
        }
    }

    // Cranium + cheeks
    g.ellipse(hx as f32, hy as f32, 5.4, 4.8, pal.head_cap);
    g.ellipse((hx + 1) as f32, hy as f32 + 1.5, 4.6, 3.0, pal.cheek);

    // White muzzle & blaze
    g.ellipse((hx + 4) as f32, hy as f32 + 1.6, 3.2, 2.3, pal.white);
    g.rect(hx + 2, hy - 3, hx + 3, hy + 1, pal.white);

    // Near ear
    for row in 0..6 {
        let w = (5 - row) / 2;
        for dx in 0..=w {
            g.set(hx - 1 - et + dx, hy - 3 - row, pal.head_cap);
        }
        if row >= 1 && row <= 4 {
            g.set(hx - et, hy - 3 - row, pal.ear_pink);
        }
    }

    // Eyes
    if pose.eyes_closed {
        g.rect(hx + 1, hy - 1, hx + 2, hy - 1, pal.eye);
    } else {
        g.rect(hx + 1, hy - 2, hx + 2, hy - 1, pal.eye);
        g.set(hx + 1, hy - 2, pal.white); // eye sparkle
    }

    // Black button nose
    g.rect(hx + 6, hy, hx + 7, hy + 1, pal.nose);

    // Open mouth / happy pink tongue
    if pose.mouth_open {
        g.rect(hx + 4, hy + 2, hx + 6, hy + 4, pal.outline);
        g.rect(hx + 4, hy + 3, hx + 5, hy + 5, pal.tongue);
    } else if pose.tongue {
        g.rect(hx + 4, hy + 3, hx + 5, hy + 5, pal.tongue);
    }
}

pub fn generate_corgi_animations(
    kind: CorgiPaletteKind,
    frame_w: u32,
    frame_h: u32,
) -> (BTreeMap<String, Vec<RgbaImage>>, f32) {
    let pal = Palette::from_kind(kind);
    let scale = (frame_w / 36).min(frame_h / 34).max(1);
    let mut anims: BTreeMap<String, Vec<RgbaImage>> = BTreeMap::new();

    // Idle (4 frames: breathing + happy panting tongue + tail wag)
    let idle: Vec<RgbaImage> = (0..4)
        .map(|i| {
            draw_corgi(
                &pal,
                Pose {
                    body_dy: if i % 2 == 1 { 1 } else { 0 },
                    head_dy: if i % 2 == 1 { 1 } else { 0 },
                    tail_dy: if i < 2 { -1 } else { 0 },
                    tongue: i % 2 == 1,
                    ..Default::default()
                },
            )
            .into_scaled_frame(frame_w, frame_h, scale)
        })
        .collect();
    anims.insert("idle".into(), idle);

    // Walk (4 frames: waddle)
    let walk_poses = [
        Pose {
            front_leg_dx: [1, -1],
            front_leg_dy: [0, -1],
            back_leg_dx: [-1, 1],
            back_leg_dy: [-1, 0],
            tail_dy: -1,
            ..Default::default()
        },
        Pose {
            body_dy: -1,
            head_dy: -1,
            front_leg_dx: [0, 0],
            back_leg_dx: [0, 0],
            tail_dy: 0,
            ..Default::default()
        },
        Pose {
            front_leg_dx: [-1, 1],
            front_leg_dy: [-1, 0],
            back_leg_dx: [1, -1],
            back_leg_dy: [0, -1],
            tail_dy: -1,
            tongue: true,
            ..Default::default()
        },
        Pose {
            body_dy: -1,
            head_dy: -1,
            tail_dy: 0,
            tongue: true,
            ..Default::default()
        },
    ];
    anims.insert(
        "walk".into(),
        walk_poses
            .into_iter()
            .map(|p| draw_corgi(&pal, p).into_scaled_frame(frame_w, frame_h, scale))
            .collect(),
    );

    // Run (6 frames: joyful Corgi gallop)
    let run_poses = [
        Pose {
            body_dy: -1,
            head_dx: 1,
            ear_tilt: 1,
            front_leg_dx: [2, 1],
            front_leg_dy: [-1, -2],
            back_leg_dx: [-2, -1],
            back_leg_dy: [-1, -2],
            tail_dy: -1,
            tongue: true,
            ..Default::default()
        },
        Pose {
            body_dy: -2,
            head_dx: 1,
            ear_tilt: 1,
            front_leg_dx: [3, 2],
            front_leg_dy: [-2, -2],
            back_leg_dx: [-3, -2],
            back_leg_dy: [-2, -2],
            tail_dy: -2,
            tongue: true,
            ..Default::default()
        },
        Pose {
            body_dy: -1,
            head_dx: 1,
            ear_tilt: 1,
            front_leg_dx: [1, 0],
            front_leg_dy: [0, -1],
            back_leg_dx: [-1, 0],
            back_leg_dy: [-1, 0],
            tail_dy: -1,
            tongue: true,
            ..Default::default()
        },
        Pose {
            body_dy: 0,
            head_dx: 0,
            ear_tilt: 1,
            front_leg_dx: [-1, 1],
            front_leg_dy: [-1, 0],
            back_leg_dx: [1, -1],
            back_leg_dy: [0, -1],
            tail_dy: 0,
            tongue: true,
            ..Default::default()
        },
        Pose {
            body_dy: -2,
            head_dx: 1,
            ear_tilt: 1,
            front_leg_dx: [2, 1],
            front_leg_dy: [-2, -1],
            back_leg_dx: [-2, -1],
            back_leg_dy: [-2, -1],
            tail_dy: -2,
            tongue: true,
            ..Default::default()
        },
        Pose {
            body_dy: -1,
            head_dx: 1,
            ear_tilt: 0,
            front_leg_dx: [0, -1],
            back_leg_dx: [0, 1],
            tail_dy: -1,
            tongue: true,
            ..Default::default()
        },
    ];
    anims.insert(
        "run".into(),
        run_poses
            .into_iter()
            .map(|p| draw_corgi(&pal, p).into_scaled_frame(frame_w, frame_h, scale))
            .collect(),
    );

    // Jump up (4 frames)
    let jump_up: Vec<RgbaImage> = (0..4)
        .map(|i| {
            draw_corgi(
                &pal,
                Pose {
                    body_dy: -2,
                    head_dy: -1,
                    ear_tilt: 1,
                    front_leg_dx: [1, 1],
                    front_leg_dy: [-2, -1],
                    back_leg_dx: [-2, -2],
                    back_leg_dy: [1, 1],
                    tail_dy: if i % 2 == 0 { -1 } else { 0 },
                    tongue: true,
                    ..Default::default()
                },
            )
            .into_scaled_frame(frame_w, frame_h, scale)
        })
        .collect();
    anims.insert("jump_up".into(), jump_up);

    // Fall down (4 frames)
    let fall_down: Vec<RgbaImage> = (0..4)
        .map(|i| {
            draw_corgi(
                &pal,
                Pose {
                    body_dy: -1,
                    head_dy: 0,
                    ear_tilt: -1,
                    front_leg_dx: [2, 1],
                    front_leg_dy: [-1, 0],
                    back_leg_dx: [-2, -1],
                    back_leg_dy: [0, -1],
                    tail_dy: if i % 2 == 0 { -2 } else { -1 },
                    dangling: true,
                    ..Default::default()
                },
            )
            .into_scaled_frame(frame_w, frame_h, scale)
        })
        .collect();
    anims.insert("fall_down".into(), fall_down);

    // Land (2 frames)
    let land = vec![
        draw_corgi(
            &pal,
            Pose {
                body_dy: 1,
                head_dy: 2,
                front_leg_dx: [1, 0],
                back_leg_dx: [-1, 0],
                tongue: true,
                ..Default::default()
            },
        )
        .into_scaled_frame(frame_w, frame_h, scale),
        draw_corgi(
            &pal,
            Pose {
                body_dy: 0,
                head_dy: 0,
                tongue: true,
                ..Default::default()
            },
        )
        .into_scaled_frame(frame_w, frame_h, scale),
    ];
    anims.insert("land".into(), land);

    // Sleep (4 frames: curled Corgi loaf)
    let sleep: Vec<RgbaImage> = (0..4)
        .map(|i| {
            draw_corgi(
                &pal,
                Pose {
                    curled_sleep: true,
                    body_dy: if i >= 2 { 1 } else { 0 },
                    ..Default::default()
                },
            )
            .into_scaled_frame(frame_w, frame_h, scale)
        })
        .collect();
    anims.insert("sleep".into(), sleep);

    // Dragged (4 frames: dangling paws kicking)
    let dragged: Vec<RgbaImage> = (0..4)
        .map(|i| {
            let kick = if i % 2 == 0 { 1 } else { -1 };
            draw_corgi(
                &pal,
                Pose {
                    dangling: true,
                    ear_tilt: -1,
                    front_leg_dx: [kick, -kick],
                    back_leg_dx: [-kick, kick],
                    tail_dy: if i < 2 { -1 } else { 0 },
                    ..Default::default()
                },
            )
            .into_scaled_frame(frame_w, frame_h, scale)
        })
        .collect();
    anims.insert("dragged".into(), dragged);

    // Sploot (6 frames: iconic Corgi belly-down sploot + nub wiggle)
    let sploot: Vec<RgbaImage> = (0..6)
        .map(|i| {
            draw_corgi(
                &pal,
                Pose {
                    sploot: true,
                    tail_dy: match i % 3 {
                        0 => -1,
                        1 => 0,
                        _ => 1,
                    },
                    tongue: i % 2 == 0,
                    ..Default::default()
                },
            )
            .into_scaled_frame(frame_w, frame_h, scale)
        })
        .collect();
    anims.insert("sploot".into(), sploot);

    // Bark (4 frames)
    let bark: Vec<RgbaImage> = (0..4)
        .map(|i| {
            draw_corgi(
                &pal,
                Pose {
                    head_dy: if i % 2 == 1 { -1 } else { 0 },
                    tail_dy: if i % 2 == 1 { -2 } else { 0 },
                    mouth_open: i % 2 == 1,
                    ..Default::default()
                },
            )
            .into_scaled_frame(frame_w, frame_h, scale)
        })
        .collect();
    anims.insert("bark".into(), bark);

    (anims, 0.25)
}

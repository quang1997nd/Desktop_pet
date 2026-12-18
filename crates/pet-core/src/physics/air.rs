use rand::Rng;

use crate::edge_detect::StripCaptureRequest;
use crate::physics::{EDGE_WINDOW_LIFT, LocomotionState, PetBody, climb};
use crate::species::SpeciesManifest;
use crate::world::{DesktopSnapshot, Platform};

pub fn step_air<R: Rng>(
    body: &mut PetBody,
    elapsed: f32,
    desktop: &DesktopSnapshot,
    manifest: &SpeciesManifest,
    rng: &mut R,
) {
    if elapsed <= 0.0 {
        return;
    }
    let gravity = manifest.physics.gravity;
    let movement_time = (elapsed - body.air_delay).max(0.0);
    let wait_fraction = (elapsed - movement_time) / elapsed;
    body.air_delay = (body.air_delay - elapsed).max(0.0);

    let dx = body.vx * movement_time;
    let mut dy = (body.vy + 0.5 * gravity * elapsed) * elapsed;
    body.vy += gravity * elapsed;
    if body.y + dy < body.min_y {
        dy = body.min_y - body.y;
        body.vy = 0.0;
    }

    let landing = find_landing(body, desktop, dx, dy, wait_fraction);
    let virtual_hit = find_virtual_landing(body, desktop, dx, dy, wait_fraction);
    let on_virtual = match (&landing, &virtual_hit) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(l), Some(v)) => v.0 < l.0,
    };
    let chosen_landing = if on_virtual { virtual_hit } else { landing };
    let wall = find_wall_contact(body, desktop, dx, dy, wait_fraction);

    match (chosen_landing, wall) {
        (Some((l_frac, platform, lx)), w) if w.as_ref().map_or(true, |ww| l_frac <= ww.0) => {
            body.land(platform, lx, on_virtual, manifest.physics.foot_margin);
        }
        (_, Some((_, platform_opt, dir, wx, wy))) => {
            body.x = wx;
            body.y = wy;
            if manifest.capabilities.has("climb_wall")
                && rng.gen::<f32>() < manifest.physics.climb_chance
            {
                climb::catch_wall(body, desktop, platform_opt, dir);
            } else {
                body.face(-dir);
                body.vx *= -0.65;
            }
        }
        _ => {
            body.x += dx;
            body.y += dy;
        }
    }

    if body.state == LocomotionState::JumpUp && body.vy >= 0.0 {
        body.enter(LocomotionState::FallDown, 0.0);
    }
}

fn find_virtual_landing(
    body: &mut PetBody,
    desktop: &DesktopSnapshot,
    dx: f32,
    dy: f32,
    wait_fraction: f32,
) -> Option<(f32, Platform, f32)> {
    if !body.edge_enabled || body.state != LocomotionState::FallDown || body.vy <= 0.0 || dy <= 0.0
    {
        return None;
    }
    let floor = desktop.floor_at(body.x + dx, body.y);
    let next_y = (body.y + dy).min(floor.top as f32);
    if !desktop.intersects_window_sweep(body.x, body.x + dx, body.y, next_y) {
        return None;
    }

    // Request async background strip scan for upcoming rows.
    let scan_depth = (dy.ceil() as u32 + 24).max(32);
    body.desired_strip_request = Some(StripCaptureRequest {
        pet_id: body.id,
        x: body.x + dx * 0.5,
        y: body.y - EDGE_WINDOW_LIFT as f32,
        width: body.half_width * 2.0,
        scan_depth,
        threshold: body.edge_threshold,
    });

    let edge_y = body.cached_virtual_edge?;
    let edge_yf = edge_y as f32;
    if !(body.y <= edge_yf && edge_yf <= next_y) {
        return None;
    }
    let fraction = (edge_yf - body.y) / dy;
    let mut x = body.x;
    if dx != 0.0 && (1.0 - wait_fraction).abs() > 1e-6 {
        x += dx * ((fraction - wait_fraction) / (1.0 - wait_fraction)).max(0.0);
    }
    if !desktop.inside_window(x, edge_yf) {
        return None;
    }
    let mut vplat = floor;
    vplat.top = edge_y;
    Some((fraction, vplat, x))
}

fn find_landing(
    body: &PetBody,
    desktop: &DesktopSnapshot,
    dx: f32,
    dy: f32,
    wait_fraction: f32,
) -> Option<(f32, Platform, f32)> {
    if dy <= 0.0 {
        return None;
    }
    let mut earliest: Option<(f32, Platform, f32)> = None;
    for platform in desktop.platforms() {
        if (platform.top as f32) < body.min_y || Some(platform.handle) == body.ignored_wall {
            continue;
        }
        let ptop = platform.top as f32;
        if !(body.y <= ptop && ptop <= body.y + dy) {
            continue;
        }
        let fraction = (ptop - body.y) / dy;
        let mut x = body.x;
        if dx != 0.0 && (1.0 - wait_fraction).abs() > 1e-6 {
            x += dx * ((fraction - wait_fraction) / (1.0 - wait_fraction)).max(0.0);
        }
        if (platform.left as f32) <= x
            && x <= platform.right as f32
            && earliest.as_ref().map_or(true, |e| fraction < e.0)
        {
            earliest = Some((fraction, platform, x));
        }
    }
    let floor = desktop.floor_at(body.x + dx, body.y);
    if earliest.is_none() && body.y + dy >= floor.top as f32 {
        earliest = Some((1.0, floor, body.x + dx));
    }
    earliest
}

fn find_wall_contact(
    body: &PetBody,
    desktop: &DesktopSnapshot,
    dx: f32,
    dy: f32,
    wait_fraction: f32,
) -> Option<(f32, Option<Platform>, i32, f32, f32)> {
    if dx == 0.0 {
        return None;
    }
    let direction = if dx > 0.0 { 1 } else { -1 };
    let (left, right) = desktop.horizontal_span(body.x, body.y);
    let margin = body.climb_reach.min((right - left) as f32 / 2.0);
    let low = left as f32 + margin;
    let high = right as f32 - margin;
    let screen_edge = if direction > 0 { high } else { low };

    let mut candidates: Vec<(Option<Platform>, f32)> = vec![(None, screen_edge)];
    for platform in &desktop.windows {
        if Some(platform.handle) == body.ignored_wall || (platform.top as f32) < body.min_y {
            continue;
        }
        let side = if direction > 0 {
            platform.left as f32
        } else {
            platform.right as f32
        };
        let edge = side - direction as f32 * body.climb_reach;
        if low <= edge && edge <= high {
            candidates.push((Some(*platform), edge));
        }
    }

    let mut earliest: Option<(f32, Option<Platform>, i32, f32, f32)> = None;
    for (platform_opt, edge) in candidates {
        let mut fraction = (edge - body.x) / dx;
        if platform_opt.is_none() && (body.x - edge) * direction as f32 > 0.0 {
            fraction = 0.0;
        }
        if !(0.0..=1.0).contains(&fraction) {
            continue;
        }
        fraction = wait_fraction + (1.0 - wait_fraction) * fraction;
        if earliest.as_ref().map_or(false, |e| fraction >= e.0) {
            continue;
        }
        let y = body.y + fraction * dy;
        let hit_y = match platform_opt {
            None => true,
            Some(p) => (p.top as f32 + 8.0) < y && y < (p.bottom as f32 + 68.0),
        };
        if hit_y {
            earliest = Some((fraction, platform_opt, direction, edge, y));
        }
    }
    earliest
}

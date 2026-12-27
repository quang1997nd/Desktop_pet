use rand::Rng;

use crate::physics::{LocomotionState, PetBody, ledge_limits};
use crate::species::SpeciesManifest;
use crate::world::DesktopSnapshot;

pub fn take_off<R: Rng>(
    body: &mut PetBody,
    desktop: &DesktopSnapshot,
    manifest: &SpeciesManifest,
    rng: &mut R,
) {
    let area = desktop.area_at(body.x, body.y);
    let perch = desktop
        .windows
        .iter()
        .filter(|w| w.top as f32 >= body.min_y)
        .nth(rng.gen_range(0..desktop.windows.len().max(1)));

    let target = if let Some(w) = perch {
        let (low, high) = ledge_limits(*w, manifest.physics.foot_margin);
        (rng.gen_range(low..=high), w.top as f32, Some(w.handle))
    } else {
        let tx = rng.gen_range(
            (area.left as f32 + body.half_width)
                ..(area.right as f32 - body.half_width).max(area.left as f32 + body.half_width + 1.0),
        );
        let ty = rng.gen_range(
            (area.top as f32 + body.display_height)
                ..(area.bottom as f32 - 80.0).max(area.top as f32 + body.display_height + 1.0),
        );
        (tx, ty, None)
    };
    body.fly_target = Some(target);
    body.fly_timer = rng.gen_range(2.0..4.5);
    body.support = None;
    body.virtual_support = false;
    body.enter(LocomotionState::Fly, body.fly_timer);
}

pub fn step_fly<R: Rng>(
    body: &mut PetBody,
    elapsed: f32,
    desktop: &DesktopSnapshot,
    manifest: &SpeciesManifest,
    rng: &mut R,
) {
    let Some((tx, ty, perch_handle)) = body.fly_target else {
        body.fly(0.0, 25.0, None, 0.0);
        return;
    };
    let (tx, ty) = if let Some(h) = perch_handle {
        if let Some(p) = desktop.get(h) {
            let (low, high) = ledge_limits(p, manifest.physics.foot_margin);
            (tx.clamp(low, high), p.top as f32)
        } else {
            (tx, ty)
        }
    } else {
        (tx, ty)
    };

    let dx = tx - body.x;
    let dy = ty - body.y;
    let dist = dx.hypot(dy);
    let speed = manifest.physics.fly_speed;
    if dx.abs() > 2.0 {
        body.face(if dx > 0.0 { 1 } else { -1 });
    }

    if dist <= speed * elapsed + 4.0 {
        body.x = tx;
        body.y = ty;
        if let Some(h) = perch_handle {
            if let Some(p) = desktop.get(h) {
                body.land(p, tx, false, manifest.physics.foot_margin);
                return;
            }
        }
        if body.age >= body.fly_timer {
            body.fly(0.0, 25.0, None, 0.0);
        } else {
            // Pick another air waypoint
            let area = desktop.area_at(body.x, body.y);
            let nx = rng.gen_range(
                (area.left as f32 + body.half_width)
                    ..(area.right as f32 - body.half_width).max(area.left as f32 + body.half_width + 1.0),
            );
            let ny = rng.gen_range(
                (area.top as f32 + body.display_height)
                    ..(area.bottom as f32 - 80.0).max(area.top as f32 + body.display_height + 1.0),
            );
            body.fly_target = Some((nx, ny, None));
        }
    } else {
        body.vx = dx / dist * speed;
        body.vy = dy / dist * speed;
        body.x += body.vx * elapsed;
        body.y += body.vy * elapsed;
    }
}

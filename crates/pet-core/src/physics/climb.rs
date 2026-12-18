use crate::physics::{LocomotionState, PetBody, ledge_limits};
use crate::species::SpeciesManifest;
use crate::world::{DesktopSnapshot, Platform};

pub fn catch_wall(
    body: &mut PetBody,
    desktop: &DesktopSnapshot,
    platform: Option<Platform>,
    direction: i32,
) {
    body.climb_wall = platform.map(|p| p.handle);
    let ledge = match platform {
        Some(p) => Some(p),
        None => {
            let (left, right) = desktop.horizontal_span(body.x, body.y);
            let edge = if direction > 0 { right } else { left };
            desktop
                .windows
                .iter()
                .copied()
                .filter(|item| {
                    body.min_y <= item.top as f32
                        && (item.top as f32) < body.y
                        && (if direction > 0 { item.right } else { item.left }) == edge
                })
                .max_by_key(|item| item.top)
        }
    };
    body.climb_ledge = ledge.map(|l| l.handle);
    body.mantling = false;
    body.vx = 0.0;
    body.vy = 0.0;
    body.face(direction);
    body.enter(LocomotionState::Climb, 0.0);
}

pub fn step_climb(
    body: &mut PetBody,
    elapsed: f32,
    desktop: &DesktopSnapshot,
    manifest: &SpeciesManifest,
) {
    let direction = if body.direction > 0 { 1 } else { -1 };
    let wall = body.climb_wall.and_then(|h| desktop.get(h));
    let ledge = body.climb_ledge.and_then(|h| desktop.get(h));
    let run_speed = manifest.physics.run_speed;

    if body.climb_wall.is_some()
        && wall.map_or(true, |w| (w.top as f32) < body.min_y)
    {
        body.fly(-direction as f32 * run_speed, 25.0, None, 0.0);
        return;
    }

    if !body.mantling {
        let edge = if let Some(w) = wall {
            if direction > 0 { w.left } else { w.right }
        } else {
            let (left, right) = desktop.horizontal_span(body.x, body.y);
            if direction > 0 { right } else { left }
        };
        let attachment_x = edge as f32 - direction as f32 * body.climb_reach;
        let (left, right) = desktop.horizontal_span(body.x, body.y);
        if !(left as f32 <= attachment_x && attachment_x <= right as f32) {
            body.fly(-direction as f32 * run_speed, 25.0, None, 0.0);
            return;
        }
        body.x = attachment_x;
        let top = ledge
            .filter(|l| l.top as f32 >= body.min_y)
            .map_or(body.min_y, |l| l.top as f32);
        body.y = (body.y - manifest.physics.climb_speed * elapsed).max(top);
        if body.y > top {
            return;
        }
        body.mantling = true;
    }

    let Some(ledge) = ledge.filter(|l| l.top as f32 >= body.min_y) else {
        body.fly(-direction as f32 * run_speed, 25.0, None, 0.0);
        return;
    };

    let (low, high) = ledge_limits(ledge, manifest.physics.foot_margin);
    let into_ledge = if wall.is_some() { direction } else { -direction };
    let goal = if into_ledge > 0 { low } else { high };
    let dx = goal - body.x;
    let distance = manifest.physics.mantle_speed * elapsed;
    body.y = ledge.top as f32;
    if dx.abs() <= distance {
        body.face(into_ledge);
        body.land(ledge, goal, false, manifest.physics.foot_margin);
    } else {
        body.x += distance.copysign(dx);
    }
}

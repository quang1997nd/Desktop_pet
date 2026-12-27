use rand::Rng;

use crate::edge_detect::StripCaptureRequest;
use crate::physics::{
    EDGE_RECHECK_INTERVAL, EDGE_WINDOW_LIFT, LEDGE_BRAKE_DISTANCE, LocomotionState,
    MIN_LEDGE_SPEED, PetBody, RUN_EASING_TIME, RUN_UP_TIME, SLEEP_IDLE_TIME, clamp, fly, hop,
    ledge_limits,
};
use crate::species::SpeciesManifest;
use crate::world::{DesktopSnapshot, Platform};

pub fn step_ground<R: Rng>(
    body: &mut PetBody,
    elapsed: f32,
    desktop: &DesktopSnapshot,
    manifest: &SpeciesManifest,
    rng: &mut R,
) {
    let foot_margin = manifest.physics.foot_margin;
    let platform = if body.virtual_support {
        if !check_virtual_support(body, elapsed, desktop) {
            body.fly(body.vx, 25.0, None, 0.0);
            return;
        }
        match body.support {
            Some(p) => p,
            None => {
                body.fly(body.vx, 25.0, None, 0.0);
                return;
            }
        }
    } else if let Some(sup) = body.support {
        if sup.handle == 0 {
            let mut plat = desktop.floor_at(body.x, body.y);
            if body.x < sup.left as f32 {
                if let Some(n) = desktop.floor_neighbor(sup, -1) {
                    plat = n;
                }
            } else if body.x >= sup.right as f32 {
                if let Some(n) = desktop.floor_neighbor(sup, 1) {
                    plat = n;
                }
            }
            if plat.top as f32 > body.y {
                body.fly(body.vx, 25.0, None, 0.0);
                return;
            }
            body.support = Some(plat);
            plat
        } else {
            match desktop.get(sup.handle) {
                Some(p) => p,
                None => {
                    body.fly(0.0, 25.0, None, 0.0);
                    return;
                }
            }
        }
    } else {
        body.fly(0.0, 25.0, None, 0.0);
        return;
    };

    if (platform.top as f32) < body.min_y {
        body.fly(0.0, 25.0, None, 0.0);
        return;
    }

    let (mut low, mut high) = ledge_limits(platform, foot_margin);
    if platform.handle == 0 && !body.virtual_support {
        if let Some(n) = desktop.floor_neighbor(platform, -1) {
            low = ledge_limits(n, foot_margin).0;
        }
        if let Some(n) = desktop.floor_neighbor(platform, 1) {
            high = ledge_limits(n, foot_margin).1;
        }
    }

    let sup_left = body.support.map(|s| s.left).unwrap_or(platform.left);
    body.x = clamp(body.x + (platform.left - sup_left) as f32, low, high);
    body.y = platform.top as f32;
    body.support = Some(platform);

    if body.cursor.is_some()
        && (body.state != LocomotionState::Land || body.age >= body.duration)
    {
        chase_cursor(body, elapsed, low, high, manifest);
    } else if body.state.is_moving() && body.duration == 0.0 {
        body.walk(manifest, true, rng);
    } else if body.state.is_moving() {
        step_move(body, elapsed, desktop, manifest, low, high, platform, rng);
    } else {
        if body.vx != 0.0 {
            ease_ground_speed(body, 0.0, elapsed, low, high);
        }
        if body.age < body.duration {
            return;
        }
        if body.state == LocomotionState::Sleep {
            body.enter(LocomotionState::Idle, SLEEP_IDLE_TIME);
        } else if body.pending_sleep > 0.0 {
            let sleep_dur = body.pending_sleep;
            body.enter(LocomotionState::Sleep, sleep_dur);
        } else if body.state == LocomotionState::SpecialIdle && rng.gen::<f32>() < 0.5 {
            body.enter(LocomotionState::Idle, 1.4);
        } else if manifest.capabilities.has("fly") && rng.gen::<f32>() < 0.35 {
            fly::take_off(body, desktop, manifest, rng);
        } else if manifest.capabilities.has("hop") && !manifest.capabilities.has("walk") {
            hop::start_hop(body, manifest, rng);
        } else {
            body.walk(manifest, true, rng);
        }
    }
}

fn check_virtual_support(body: &mut PetBody, elapsed: f32, desktop: &DesktopSnapshot) -> bool {
    if !body.edge_enabled {
        return false;
    }
    body.edge_recheck -= elapsed;
    if body.edge_recheck > 1e-6 {
        return true;
    }
    body.edge_recheck += EDGE_RECHECK_INTERVAL;
    if !desktop.inside_window(body.x, body.y) {
        return false;
    }
    if !body.virtual_check_pending {
        body.virtual_check_pending = true;
        body.desired_strip_request = Some(StripCaptureRequest {
            pet_id: body.id,
            x: body.x,
            y: body.y - EDGE_WINDOW_LIFT as f32,
            width: body.half_width * 2.0,
            scan_depth: 3,
            threshold: body.edge_threshold,
        });
    }
    true
}

pub fn ease_ground_speed(
    body: &mut PetBody,
    target_vx: f32,
    elapsed: f32,
    low: f32,
    high: f32,
) {
    let blend = -(-elapsed / RUN_EASING_TIME).exp_m1();
    body.vx += (target_vx - body.vx) * blend;
    if body.vx.abs() < 0.5 && target_vx == 0.0 {
        body.vx = 0.0;
    }
    body.x = clamp(body.x + body.vx * elapsed, low, high);
}

fn chase_cursor(
    body: &mut PetBody,
    elapsed: f32,
    low: f32,
    high: f32,
    manifest: &SpeciesManifest,
) {
    body.run_up_target = None;
    body.pending_sleep = 0.0;
    let Some((mouse_x, mouse_y)) = body.cursor else {
        return;
    };
    let dx = clamp(mouse_x, low, high) - body.x;
    let direction = if dx > 0.0 { 1 } else { -1 };
    if dx.abs() <= 5.0 || (direction != body.direction && body.turn_cooldown > 0.0) {
        ease_ground_speed(body, 0.0, elapsed, low, high);
        if body.state != LocomotionState::Idle {
            body.enter(LocomotionState::Idle, 0.0);
        }
        return;
    }

    body.face(direction);
    let distance = (mouse_x - body.x).hypot(mouse_y - body.y);
    let fast = distance > manifest.physics.chase_distance && manifest.capabilities.has("run");
    let state = if fast {
        LocomotionState::MoveFast
    } else {
        LocomotionState::MoveSlow
    };
    if body.state != state {
        body.enter(state, 0.0);
    }
    let speed = if fast {
        manifest.physics.run_speed
    } else {
        manifest.physics.walk_speed
    };
    ease_ground_speed(
        body,
        direction as f32 * speed.min(dx.abs() * 4.0),
        elapsed,
        low,
        high,
    );
}

fn step_move<R: Rng>(
    body: &mut PetBody,
    elapsed: f32,
    desktop: &DesktopSnapshot,
    manifest: &SpeciesManifest,
    low: f32,
    high: f32,
    platform: Platform,
    rng: &mut R,
) {
    let max_speed = if body.state == LocomotionState::MoveSlow {
        manifest.physics.walk_speed
    } else {
        manifest.physics.run_speed
    };
    let edge = if body.direction > 0 { high } else { low };
    let edge_speed = max_speed * (edge - body.x).abs() / LEDGE_BRAKE_DISTANCE;
    let speed = clamp(edge_speed, MIN_LEDGE_SPEED, max_speed);
    ease_ground_speed(body, body.direction as f32 * speed, elapsed, low, high);

    if let Some(target_handle) = body.run_up_target {
        if body.age < body.duration {
            return;
        }
        body.run_up_target = None;
        let target = desktop.get(target_handle);
        if let Some((vx, delay)) = target.and_then(|t| jump_plan(body, t, manifest)) {
            body.fly(vx, -manifest.physics.jump_speed, None, delay);
        } else {
            body.walk(manifest, true, rng);
        }
        return;
    }

    if (body.x - edge).abs() < 1e-4 {
        if body.turn_cooldown > 0.0 {
            return;
        }
        if platform.handle != 0 && rng.gen::<f32>() < 0.5 {
            body.fly(
                body.direction as f32 * manifest.physics.drop_speed,
                35.0,
                Some(platform.handle),
                0.0,
            );
        } else {
            body.face(-body.direction);
        }
        return;
    }

    if body.age < body.duration || body.turn_cooldown > 0.0 {
        return;
    }

    if rng.gen::<f32>() < manifest.physics.tail_chance {
        let dur = rng.gen_range(3.0..5.0);
        body.enter(LocomotionState::SpecialIdle, dur);
        return;
    }

    if body.state == LocomotionState::MoveFast {
        body.walk(manifest, false, rng);
        return;
    }

    if manifest.capabilities.has("jump_window") {
        let targets: Vec<Platform> = desktop
            .windows
            .iter()
            .copied()
            .filter(|w| jump_plan(body, *w, manifest).is_some())
            .collect();
        if let Some(target) = targets.into_iter().min_by(|a, b| {
            let (al, ah) = ledge_limits(*a, manifest.physics.foot_margin);
            let (bl, bh) = ledge_limits(*b, manifest.physics.foot_margin);
            let da = (body.x - clamp(body.x, al, ah)).hypot(body.y - a.top as f32);
            let db = (body.x - clamp(body.x, bl, bh)).hypot(body.y - b.top as f32);
            da.total_cmp(&db)
        }) {
            let (tl, th) = ledge_limits(target, manifest.physics.foot_margin);
            let goal = clamp(body.x, tl, th);
            if (goal - body.x).abs() >= 1.0 {
                body.face(if goal > body.x { 1 } else { -1 });
            }
            body.run_up_target = Some(target.handle);
            body.enter(LocomotionState::MoveFast, RUN_UP_TIME);
            return;
        }
    }

    if manifest.capabilities.has("fly") && rng.gen::<f32>() < 0.25 {
        fly::take_off(body, desktop, manifest, rng);
    } else if rng.gen::<f32>() < 0.2 {
        body.fly(
            body.direction as f32 * manifest.physics.run_speed,
            -0.65 * manifest.physics.jump_speed,
            None,
            0.0,
        );
    } else if rng.gen::<f32>() < 0.2 {
        body.enter(LocomotionState::Idle, SLEEP_IDLE_TIME);
        body.pending_sleep = rng.gen_range(4.0..7.0);
    } else {
        body.walk(manifest, true, rng);
    }
}

pub fn jump_plan(
    body: &PetBody,
    target: Platform,
    manifest: &SpeciesManifest,
) -> Option<(f32, f32)> {
    if (target.top as f32) < body.min_y || (target.top as f32) >= body.y {
        return None;
    }
    let rise = body.y - target.top as f32;
    let (low, high) = ledge_limits(target, manifest.physics.foot_margin);
    let dx = clamp(body.x, low, high) - body.x;
    if dx.hypot(rise) >= manifest.physics.max_jump_distance {
        return None;
    }
    let jump_speed = manifest.physics.jump_speed;
    let gravity = manifest.physics.gravity;
    let sq = jump_speed * jump_speed - 2.0 * gravity * rise;
    if sq <= 0.0 {
        return None;
    }
    let crossing_speed = sq.sqrt();
    let delay = (jump_speed - crossing_speed) / gravity;
    let speed = dx / (2.0 * crossing_speed / gravity);
    if speed.abs() <= manifest.physics.max_jump_speed_x {
        Some((speed, delay))
    } else {
        None
    }
}

use std::collections::VecDeque;

use rand::Rng;

use crate::behaviors::{AudioCommand, BubbleState, FloatingEffect, PetRuntime, Toy};
use crate::physics::{LocomotionState, clamp};
use crate::world::DesktopSnapshot;

pub fn handle_stroke<R: Rng>(
    pet: &mut PetRuntime,
    local_x: f32,
    local_y: f32,
    screen_x: f32,
    now: f64,
    audio_out: &mut Vec<AudioCommand>,
    _rng: &mut R,
) {
    if pet.resting || pet.drag_offset.is_some() {
        return;
    }
    let hit = pet.hit_test_region(local_x, local_y);
    let Some(reaction) = hit.and_then(|h| h.on_stroke.clone()) else {
        pet.stroke_x = None;
        return;
    };
    let Some(prev_x) = pet.stroke_x else {
        pet.stroke_x = Some(screen_x);
        return;
    };
    let dx = screen_x - prev_x;
    if dx.abs() < (pet.display_width() as f32 * 0.045).max(3.0) {
        return;
    }
    pet.stroke_x = Some(screen_x);
    let dir = if dx > 0.0 { 1 } else { -1 };
    if dir != pet.stroke_direction {
        pet.stroke_direction = dir;
        if pet.strokes.len() == 3 {
            pet.strokes.pop_front();
        }
        pet.strokes.push_back(now);
    }
    if pet.strokes.len() == 3
        && now - pet.strokes[0] < 1.6
        && now >= pet.purr_after
    {
        pet.say(reaction.bubble.clone(), now, 3.0);
        match reaction.sound.as_deref() {
            Some("purr") => audio_out.push(AudioCommand::Purr),
            Some("bark") => audio_out.push(AudioCommand::Bark),
            _ => {}
        }
        pet.purr_after = now + 2.0;
        pet.strokes.clear();
    }
}

pub fn handle_poke(
    pet: &mut PetRuntime,
    now: f64,
    mouse_x: f32,
    audio_out: &mut Vec<AudioCommand>,
) {
    if pet.pokes.len() == 3 {
        pet.pokes.pop_front();
    }
    pet.pokes.push_back(now);
    if pet.pokes.len() == 3 && now - pet.pokes[0] < 1.0 {
        let reaction = pet
            .species
            .manifest
            .hitboxes
            .iter()
            .find_map(|h| h.on_triple_poke.clone());
        let (action, bubble) = reaction
            .map(|p| (p.action, p.bubble))
            .unwrap_or_else(|| ("flee".to_string(), "💢".to_string()));
        pet.flee_direction = if mouse_x < pet.body.x { 1 } else { -1 };
        if action == "bark_zoomie" {
            pet.flee_until = now + 2.0;
            pet.pounce_until = now + 0.55;
            audio_out.push(AudioCommand::Bark);
        } else {
            pet.flee_until = now + 2.2;
        }
        pet.pokes.clear();
        pet.say(bubble, now, 3.0);
    }
}

impl Toy {
    pub fn spawn(pet: &PetRuntime, desktop: &DesktopSnapshot, kind: &str, icon: &str) -> Self {
        let b = &pet.body;
        let area = desktop.area_at(b.x, b.y);
        let x = clamp(
            b.x + b.direction as f32 * 140.0,
            area.left as f32 + 18.0,
            area.right as f32 - 18.0,
        );
        let y = (b.y - 60.0)
            .min(area.bottom as f32 - 90.0)
            .max(area.top as f32 + 30.0);
        let vx = if kind == "ball" {
            65.0 * b.direction as f32
        } else {
            0.0
        };
        Self {
            kind: kind.to_string(),
            icon: icon.to_string(),
            x,
            y,
            vx,
            vy: 0.0,
            next_kick: 0.0,
        }
    }

    pub fn update(&mut self, desktop: &DesktopSnapshot, dt: f32) {
        let area = desktop.area_at(self.x, self.y);
        let left = area.left as f32;
        let right = area.right as f32;
        let floor = area.bottom as f32;

        self.vy += 880.0 * dt;
        self.x += self.vx * dt;
        self.y += self.vy * dt;

        if self.x < left + 16.0 || self.x > right - 16.0 {
            self.x = clamp(self.x, left + 16.0, right - 16.0);
            self.vx *= -0.85;
        }
        if self.y >= floor {
            self.y = floor;
            self.vy = if self.kind == "ball" && self.vy > 55.0 {
                -self.vy * 0.62
            } else {
                0.0
            };
            self.vx *= (-1.8 * dt).exp();
        }
    }
}

pub fn update_visuals<R: Rng>(
    pet: &mut PetRuntime,
    desktop: &DesktopSnapshot,
    now: f64,
    rng: &mut R,
) {
    if let Some(BubbleState { expires_at, .. }) = pet.bubble {
        if now >= expires_at {
            pet.bubble = None;
        }
    }

    pet.effects.retain(|e| now - e.start < e.duration);

    let climbing = pet.body.state == LocomotionState::Climb;
    let fast_run = pet.body.state == LocomotionState::MoveFast
        && pet.body.vx.abs() > pet.species.manifest.physics.run_speed * 0.8;

    if now >= pet.next_trail && (climbing || fast_run) {
        let icon = if climbing {
            pet.species
                .manifest
                .personality
                .trail_climb
                .as_deref()
                .unwrap_or("claw")
        } else {
            pet.species
                .manifest
                .personality
                .trail_run
                .as_deref()
                .unwrap_or("paw")
        };
        pet.effects.push(FloatingEffect {
            icon: icon.to_string(),
            color: [0x94, 0x9e, 0xb6], // BGR for #b69e94
            x: pet.body.x,
            y: pet.body.y,
            start: now,
            duration: rng.gen_range(3.0..5.0),
            rise: 0.0,
        });
        pet.next_trail = now + rng.gen_range(1.1..2.4);
    }

    let _ = desktop;
}

pub fn new_deque() -> VecDeque<f64> {
    VecDeque::with_capacity(3)
}

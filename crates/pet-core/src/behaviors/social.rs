use rand::Rng;

use crate::behaviors::PetRuntime;
use crate::physics::LocomotionState;
use crate::world::DesktopSnapshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SocialMode {
    Sniff,
    Sleep,
    Chase,
}

#[derive(Debug, Clone, Copy)]
pub struct SocialState {
    pub partner_id: u64,
    pub mode: SocialMode,
    pub side: i32,
    pub until: f64,
    pub meeting: (f32, f32),
}

pub fn coordinate_social<R: Rng>(
    pets: &mut [PetRuntime],
    desktop: &DesktopSnapshot,
    now: f64,
    dt: f32,
    rng: &mut R,
) {
    // 1. Expire finished or missing partnerships
    let alive_ids: Vec<u64> = pets.iter().map(|p| p.id).collect();
    for pet in pets.iter_mut() {
        if let Some(s) = pet.social {
            if now >= s.until || !alive_ids.contains(&s.partner_id) {
                pet.social = None;
            }
        }
    }

    // 2. Pair available nearby pets
    let n = pets.len();
    for i in 0..n {
        if pets[i].social.is_some()
            || now < pets[i].social_after
            || pets[i].controlled
            || pets[i].drag_offset.is_some()
        {
            continue;
        }
        let bx = pets[i].body.x;
        let by = pets[i].body.y;
        let reach = pets[i].display_width() as f32 * 0.75;

        let mut partner_idx = None;
        for j in 0..n {
            if i == j {
                continue;
            }
            let q = &pets[j];
            if q.controlled || q.social.is_some() || now < q.social_after || q.drag_offset.is_some()
            {
                continue;
            }
            if (q.body.x - bx).hypot(q.body.y - by) <= reach {
                partner_idx = Some(j);
                break;
            }
        }

        if let Some(j) = partner_idx {
            let modes = choose_modes(&pets[i], &pets[j]);
            let mode = modes[rng.gen_range(0..modes.len())];
            let dur = if mode == SocialMode::Chase { 7.0 } else { 4.0 };
            let meeting = ((bx + pets[j].body.x) * 0.5, (by + pets[j].body.y) * 0.5);
            let id_i = pets[i].id;
            let id_j = pets[j].id;
            pets[i].social = Some(SocialState {
                partner_id: id_j,
                mode,
                side: -1,
                until: now + dur,
                meeting,
            });
            pets[i].social_after = now + dur + 16.0;
            pets[j].social = Some(SocialState {
                partner_id: id_i,
                mode,
                side: 1,
                until: now + dur,
                meeting,
            });
            pets[j].social_after = now + dur + 16.0;
        }
    }

    // 3. Drive social movement
    let snapshot_positions: Vec<(u64, f32, f32)> =
        pets.iter().map(|p| (p.id, p.body.x, p.body.y)).collect();

    for pet in pets.iter_mut() {
        let Some(s) = pet.social else {
            continue;
        };
        if pet.controlled_by_priority() {
            continue;
        }
        match s.mode {
            SocialMode::Chase => {
                if s.side < 0 {
                    if let Some((_, px, py)) =
                        snapshot_positions.iter().find(|(id, _, _)| *id == s.partner_id)
                    {
                        let speed = pet.species.manifest.physics.run_speed;
                        pet.move_toward((*px, *py), desktop, dt, speed, LocomotionState::Idle);
                    }
                } else {
                    let area = desktop.area_at(s.meeting.0, s.meeting.1);
                    let rx = 130.0f32.min((area.right - area.left) as f32 / 5.0);
                    let ry = 55.0f32.min((area.bottom - area.top) as f32 / 8.0);
                    let cx = s
                        .meeting
                        .0
                        .clamp(area.left as f32 + rx, (area.right as f32 - rx).max(area.left as f32 + rx));
                    let cy = s.meeting.1.clamp(
                        area.top as f32 + pet.display_height() as f32 + ry,
                        (area.bottom as f32 - ry)
                            .max(area.top as f32 + pet.display_height() as f32 + ry),
                    );
                    let phase = (7.0 - (s.until - now)) as f32;
                    let speed = pet.species.manifest.physics.run_speed;
                    pet.move_toward(
                        (cx + rx * phase.sin(), cy + ry * phase.cos()),
                        desktop,
                        dt,
                        speed,
                        LocomotionState::Idle,
                    );
                }
            }
            SocialMode::Sleep | SocialMode::Sniff => {
                let w = pet.display_width() as f32;
                let spacing = if s.mode == SocialMode::Sleep {
                    w * 0.23
                } else {
                    w * (0.36 + 0.025 * (now as f32 * 5.0).cos())
                };
                let pose = if s.mode == SocialMode::Sleep {
                    LocomotionState::Sleep
                } else {
                    LocomotionState::Idle
                };
                let walk_speed = pet.species.manifest.physics.walk_speed;
                let arrived = pet.move_toward(
                    (s.meeting.0 + s.side as f32 * spacing, s.meeting.1),
                    desktop,
                    dt,
                    walk_speed,
                    pose,
                );
                if arrived {
                    pet.body.face(-s.side);
                }
            }
        }
    }
}

fn choose_modes(a: &PetRuntime, b: &PetRuntime) -> Vec<SocialMode> {
    let raw = if a.species.manifest.id == b.species.manifest.id {
        &a.species.manifest.social.same_species
    } else if let Some(cross) = a
        .species
        .manifest
        .social
        .cross_species
        .get(&b.species.manifest.id)
    {
        cross
    } else {
        &a.species.manifest.social.same_species
    };

    let mut out = Vec::new();
    for item in raw {
        match item.as_str() {
            "sniff" => out.push(SocialMode::Sniff),
            "sleep" | "cuddle_sleep" => out.push(SocialMode::Sleep),
            "chase" | "stalk_and_pounce" => out.push(SocialMode::Chase),
            _ => {}
        }
    }
    if out.is_empty() {
        vec![SocialMode::Sniff, SocialMode::Sleep, SocialMode::Chase]
    } else {
        out
    }
}

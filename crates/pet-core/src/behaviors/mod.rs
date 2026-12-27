pub mod play;
pub mod social;

use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::Arc;

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

use crate::atlas::LoadedSkin;
use crate::edge_detect::{StripCaptureRequest, StripCaptureResult};
use crate::physics::{LocomotionState, PetBody, clamp};
use crate::species::{HitboxSpec, SpeciesEntry, SpeciesRegistry};
use crate::world::DesktopSnapshot;

use self::social::SocialState;

pub const DEFAULT_SIZE_PERCENT: u32 = 100;
pub const MAX_PETS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioCommand {
    Purr,
    Bark,
}

#[derive(Debug, Clone)]
pub enum PlatformCommand {
    Audio(AudioCommand),
    NudgeCursor { x: i32, y: i32 },
}

#[derive(Debug, Clone)]
pub struct BubbleState {
    pub text: String,
    pub color: [u8; 3], // BGR
    pub expires_at: f64,
}

#[derive(Debug, Clone)]
pub struct FloatingEffect {
    pub icon: String,
    pub color: [u8; 3], // BGR
    pub x: f32,
    pub y: f32,
    pub start: f64,
    pub duration: f64,
    pub rise: f32,
}

#[derive(Debug, Clone)]
pub struct Toy {
    pub kind: String,
    pub icon: String,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub next_kick: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct PetSettingsState {
    pub size_percent: u32,
    pub chase_cursor: bool,
    pub edge_enabled: bool,
    pub edge_threshold: u8,
}

pub struct PetRuntime {
    pub id: u64,
    pub species: Arc<SpeciesEntry>,
    pub skin_id: String,
    pub skin: Arc<LoadedSkin>,
    pub body: PetBody,
    pub size_percent: u32,
    pub chase_cursor: bool,

    // Animation state
    pub anim_state: LocomotionState,
    pub frame_index: usize,
    pub anim_timer: f64,
    pub run_phase: f32,

    // Interaction & play state
    pub press_point: Option<(i32, i32)>,
    pub drag_offset: Option<(f32, f32)>,
    pub poke_region: bool,
    pub toy: Option<Toy>,
    pub eating_until: f64,
    pub effects: Vec<FloatingEffect>,
    pub bubble: Option<BubbleState>,
    pub resting: bool,
    pub controlled: bool,
    pub flee_until: f64,
    pub flee_direction: i32,
    pub pounce_until: f64,
    pub purr_after: f64,
    pub next_trail: f64,
    pub next_note: f64,
    pub next_quip: f64,
    pub next_prank: f64,
    pub prank_target: Option<(i32, i32)>,
    pub social: Option<SocialState>,
    pub social_after: f64,
    pub stroke_x: Option<f32>,
    pub stroke_direction: i32,
    pub strokes: VecDeque<f64>,
    pub pokes: VecDeque<f64>,
}

impl PetRuntime {
    pub fn new(
        id: u64,
        species: Arc<SpeciesEntry>,
        skin_id: String,
        skin: Arc<LoadedSkin>,
        desktop: &DesktopSnapshot,
        now: f64,
        rng: &mut impl Rng,
    ) -> Self {
        let base_w = species.manifest.base_size[0];
        let base_h = species.manifest.base_size[1];
        let climb_reach = skin.meta.climb_reach_ratio * base_w as f32;
        let body = PetBody::new(id, desktop, (base_w, base_h), climb_reach);
        let anim_state = body.state;
        Self {
            id,
            species,
            skin_id,
            skin,
            body,
            size_percent: DEFAULT_SIZE_PERCENT,
            chase_cursor: false,
            anim_state,
            frame_index: 0,
            anim_timer: 0.0,
            run_phase: 0.0,
            press_point: None,
            drag_offset: None,
            poke_region: false,
            toy: None,
            eating_until: 0.0,
            effects: Vec::new(),
            bubble: None,
            resting: false,
            controlled: false,
            flee_until: 0.0,
            flee_direction: 1,
            pounce_until: 0.0,
            purr_after: 0.0,
            next_trail: 0.0,
            next_note: 0.0,
            next_quip: now + rng.gen_range(65.0..135.0),
            next_prank: now + rng.gen_range(90.0..180.0),
            prank_target: None,
            social: None,
            social_after: now + 4.0,
            stroke_x: None,
            stroke_direction: 0,
            strokes: play::new_deque(),
            pokes: play::new_deque(),
        }
    }

    pub fn scale(&self) -> f32 {
        self.size_percent as f32 / DEFAULT_SIZE_PERCENT as f32
    }

    pub fn display_width(&self) -> u32 {
        ((self.species.manifest.base_size[0] as f32) * self.scale()).round() as u32
    }

    pub fn display_height(&self) -> u32 {
        ((self.species.manifest.base_size[1] as f32) * self.scale()).round() as u32
    }

    pub fn pad_x(&self) -> u32 {
        ((self.species.manifest.pad[0] as f32) * self.scale()).round() as u32
    }

    pub fn pad_top(&self) -> u32 {
        ((self.species.manifest.pad[1] as f32) * self.scale()).round() as u32
    }

    pub fn canvas_size(&self) -> (u32, u32) {
        (
            self.display_width() + 2 * self.pad_x(),
            self.display_height() + self.pad_top(),
        )
    }

    pub fn window_top_left(&self) -> (i32, i32) {
        self.window_top_left_at(0.0)
    }

    pub fn window_top_left_at(&self, now: f64) -> (i32, i32) {
        let (cw, ch) = self.canvas_size();
        let mut y = (self.body.y - ch as f32).round() as i32 - self.body.edge_window_lift();
        let run_speed = self.species.manifest.physics.run_speed.max(1.0);
        let speed_ratio = (self.body.vx.abs() / run_speed).min(1.0);
        if self.anim_state == LocomotionState::MoveFast {
            let bob = 1.5 * (1.0 - self.run_phase.cos()) * speed_ratio;
            y -= bob.round() as i32;
        }
        if now > 0.0 && now < self.pounce_until {
            let phase = ((self.pounce_until - now) / 0.65).min(1.0) as f32;
            y -= (self.pad_top() as f32 * 0.8 * (std::f32::consts::PI * phase).sin()).round() as i32;
        }
        ((self.body.x - cw as f32 / 2.0).round() as i32, y)
    }

    pub fn set_size_percent(&mut self, percent: u32) {
        let p = percent.clamp(50, 200);
        if p == self.size_percent {
            return;
        }
        self.size_percent = p;
        let w = self.display_width();
        let h = self.display_height();
        self.body.half_width = w as f32 / 2.0;
        self.body.display_height = h as f32;
        self.body.climb_reach = self.skin.meta.climb_reach_ratio * w as f32;
    }

    pub fn variant_id(&self) -> String {
        format!("{}/{}", self.species.manifest.id, self.skin_id)
    }

    pub fn variant_display_name(&self) -> String {
        self.species.variant_display_name(&self.skin_id)
    }

    pub fn apply_skin(&mut self, skin_id: String, skin: Arc<LoadedSkin>) {
        self.skin_id = skin_id;
        self.skin = skin;
        self.body.climb_reach = self.skin.meta.climb_reach_ratio * self.display_width() as f32;
        self.frame_index = 0;
        self.anim_timer = 0.0;
    }

    pub fn switch_variant(
        &mut self,
        species: Arc<SpeciesEntry>,
        skin_id: String,
        skin: Arc<LoadedSkin>,
        desktop: &DesktopSnapshot,
    ) {
        self.species = species;
        self.skin_id = skin_id;
        self.skin = skin;

        let w = self.display_width();
        let h = self.display_height();
        self.body.half_width = w as f32 / 2.0;
        self.body.display_height = h as f32;
        self.body.climb_reach = self.skin.meta.climb_reach_ratio * w as f32;

        let area = desktop.area_at(self.body.x, self.body.y);
        self.body.min_y = area.top as f32 + self.body.display_height;
        self.body.x = clamp(
            self.body.x,
            area.left as f32 + self.body.half_width,
            area.right as f32 - self.body.half_width,
        );
        self.body.y = clamp(self.body.y, self.body.min_y, area.bottom as f32);

        if (self.body.state == LocomotionState::Climb
            && !self.species.manifest.capabilities.has("climb_wall"))
            || (self.body.state == LocomotionState::Fly
                && !self.species.manifest.capabilities.has("fly"))
        {
            let fm = self.species.manifest.physics.foot_margin;
            self.body.release(desktop, fm);
        }
        if !self.species.manifest.capabilities.can_prank_cursor {
            self.prank_target = None;
        }
        if self.toy.as_ref().is_some_and(|t| {
            !self
                .species
                .manifest
                .personality
                .toys
                .iter()
                .any(|spec| spec.icon == t.icon)
        }) {
            self.toy = None;
            self.eating_until = 0.0;
        }

        self.anim_state = self.body.state;
        self.frame_index = 0;
        self.anim_timer = 0.0;
        self.run_phase = 0.0;
        self.strokes.clear();
        self.pokes.clear();
        self.stroke_x = None;
        self.stroke_direction = 0;
        self.social = None;
    }

    pub fn resolve_anim_key(&self, state: LocomotionState) -> (&str, bool) {
        let anims = &self.species.manifest.animations;
        let key = state.anim_key();
        let mut spec_opt = anims.get(key);
        if let Some(spec) = spec_opt {
            if self.skin.animation_range(&spec.frames).is_none() {
                if let Some(fb) = spec.fallback.as_deref() {
                    spec_opt = anims.get(fb);
                }
            }
        }
        if let Some(spec) = spec_opt {
            if self.skin.animation_range(&spec.frames).is_some() {
                return (spec.frames.as_str(), spec.mirror_when_left);
            }
        }
        ("idle", true)
    }

    pub fn current_flip_x(&self) -> bool {
        let (frames_name, mirror_when_left) = self.resolve_anim_key(self.anim_state);
        let social_pose = self.social.is_some()
            && matches!(self.anim_state, LocomotionState::Idle | LocomotionState::Sleep);
        let _ = frames_name;
        self.body.direction < 0 && (mirror_when_left || social_pose)
    }

    pub fn current_frame_count(&self) -> usize {
        let (frames_name, _) = self.resolve_anim_key(self.anim_state);
        self.skin
            .animation_range(frames_name)
            .map(|r| r.count as usize)
            .unwrap_or(1)
            .max(1)
    }

    pub fn hit_test_region(&self, local_x: f32, local_y: f32) -> Option<&HitboxSpec> {
        let (frames_name, _) = self.resolve_anim_key(self.anim_state);
        let flip = self.current_flip_x();
        let frame = self.skin.get_frame(frames_name, self.frame_index)?;
        let bbox = frame.bbox(flip);
        let sx = self.display_width() as f32 / frame.frame_width.max(1) as f32;
        let sy = self.display_height() as f32 / frame.frame_height.max(1) as f32;
        let l = bbox[0] as f32 * sx;
        let t = bbox[1] as f32 * sy;
        let r = bbox[2] as f32 * sx;
        let b = bbox[3] as f32 * sy;

        let mut nx = (local_x - self.pad_x() as f32 - l) / (r - l).max(1.0);
        let ny = (local_y - self.pad_top() as f32 - t) / (b - t).max(1.0);
        if !(0.0..=1.0).contains(&nx) || !(0.0..=1.0).contains(&ny) {
            return None;
        }
        if flip {
            nx = 1.0 - nx;
        }
        self.species.manifest.hitboxes.iter().find(|h| {
            nx >= h.rect[0] && ny >= h.rect[1] && nx <= h.rect[2] && ny <= h.rect[3]
        })
    }

    pub fn is_pixel_hit(&self, local_x: i32, local_y: i32) -> bool {
        let (cw, ch) = self.canvas_size();
        if local_x < 0 || local_y < 0 || local_x >= cw as i32 || local_y >= ch as i32 {
            return false;
        }
        let px = local_x - self.pad_x() as i32;
        let py = local_y - self.pad_top() as f32 as i32;
        let dw = self.display_width() as i32;
        let dh = self.display_height() as i32;
        if px < 0 || py < 0 || px >= dw || py >= dh {
            return false;
        }
        let (frames_name, _) = self.resolve_anim_key(self.anim_state);
        let flip = self.current_flip_x();
        let Some(frame) = self.skin.get_frame(frames_name, self.frame_index) else {
            return false;
        };
        let fx = ((px as f32 / dw as f32) * frame.frame_width as f32).floor() as u32;
        let fy = ((py as f32 / dh as f32) * frame.frame_height as f32).floor() as u32;
        let fx = fx.min(frame.frame_width.saturating_sub(1));
        let fy = fy.min(frame.frame_height.saturating_sub(1));
        let alpha = frame.sample_bgra(fx, fy, flip)[3];
        alpha > 10
    }

    pub fn say(&mut self, text: String, now: f64, duration: f64) {
        let color = if text == "♥" || text == "💢" {
            [0x48, 0x2b, 0xb9] // BGR for #b92b48
        } else {
            [0x1f, 0x26, 0x38] // BGR for #38261f
        };
        self.bubble = Some(BubbleState {
            text,
            color,
            expires_at: now + duration,
        });
    }

    pub fn dismiss_break(&mut self) {
        self.resting = false;
        self.bubble = None;
    }

    pub fn move_toward(
        &mut self,
        target: (f32, f32),
        desktop: &DesktopSnapshot,
        dt: f32,
        speed: f32,
        mut pose: LocomotionState,
    ) -> bool {
        let area = desktop.area_at(target.0, target.1);
        let w = self.display_width() as f32;
        let h = self.display_height() as f32;
        let x = clamp(target.0, area.left as f32 + w * 0.5, area.right as f32 - w * 0.5);
        let y = clamp(target.1, area.top as f32 + h, area.bottom as f32);
        let dx = x - self.body.x;
        let dy = y - self.body.y;
        let distance = dx.hypot(dy);
        let ratio = if distance > 0.0 {
            (speed * dt / distance).min(1.0)
        } else {
            0.0
        };
        self.body.x += dx * ratio;
        self.body.y += dy * ratio;
        self.body.vx = if dt > 0.0 { dx * ratio / dt } else { 0.0 };
        self.body.vy = 0.0;
        if dx.abs() > 2.0 {
            self.body.face(if dx > 0.0 { 1 } else { -1 });
        }
        if distance > 4.0 {
            pose = if speed <= self.species.manifest.physics.walk_speed + 0.1 {
                LocomotionState::MoveSlow
            } else {
                LocomotionState::MoveFast
            };
        }
        if self.body.state != pose {
            self.body.enter(pose, 0.0);
        }
        self.body.age += dt;
        self.body.support = None;
        self.body.virtual_support = false;
        self.body.run_up_target = None;
        self.controlled = true;
        distance < (speed * dt).max(5.0)
    }

    pub fn controlled_by_priority(&self) -> bool {
        self.resting
            || self.toy.is_some()
            || self.eating_until > 0.0
            || self.prank_target.is_some()
            || self.drag_offset.is_some()
    }

    pub fn settings_state(&self) -> PetSettingsState {
        PetSettingsState {
            size_percent: self.size_percent,
            chase_cursor: self.chase_cursor,
            edge_enabled: self.body.edge_enabled,
            edge_threshold: self.body.edge_threshold,
        }
    }
}

pub struct WorldState {
    pub desktop: DesktopSnapshot,
    pub pets: Vec<PetRuntime>,
    pub laser_active: bool,
    pub music_enabled: bool,
    pub work_time: f64,
    pub last_tick_wall: Option<f64>,
    pub prev_idle_secs: f32,
    pub rng: StdRng,
    next_pet_id: u64,
    pub pending_commands: Vec<PlatformCommand>,
    pub pending_strip_requests: Vec<StripCaptureRequest>,
}

impl WorldState {
    pub fn new(desktop: DesktopSnapshot) -> Self {
        Self {
            desktop,
            pets: Vec::new(),
            laser_active: false,
            music_enabled: false,
            work_time: 0.0,
            last_tick_wall: None,
            prev_idle_secs: 0.0,
            rng: StdRng::from_entropy(),
            next_pet_id: 1,
            pending_commands: Vec::new(),
            pending_strip_requests: Vec::new(),
        }
    }

    pub fn spawn_pet(
        &mut self,
        registry: &SpeciesRegistry,
        species_id: &str,
        skin_id: Option<&str>,
        now: f64,
        offset_x: Option<f32>,
    ) -> Result<u64, String> {
        self.spawn_variant(registry, species_id, skin_id, now, offset_x)
    }

    pub fn spawn_variant(
        &mut self,
        registry: &SpeciesRegistry,
        variant_or_species: &str,
        explicit_skin: Option<&str>,
        now: f64,
        offset_x: Option<f32>,
    ) -> Result<u64, String> {
        if self.pets.len() >= MAX_PETS {
            return Err("Đã đạt số lượng thú cưng tối đa.".to_string());
        }
        let (species, resolved_skin_id, loaded_skin) =
            registry.resolve_variant(variant_or_species, explicit_skin)?;
        let id = self.next_pet_id;
        self.next_pet_id += 1;

        let mut pet = PetRuntime::new(
            id,
            species,
            resolved_skin_id,
            loaded_skin,
            &self.desktop,
            now,
            &mut self.rng,
        );
        if let Some(ox) = offset_x {
            pet.body.start_drag();
            pet.body.drag_to(ox, pet.body.y, &self.desktop);
            pet.body
                .release(&self.desktop, pet.species.manifest.physics.foot_margin);
        }
        self.pets.push(pet);
        Ok(id)
    }

    pub fn switch_pet_variant(
        &mut self,
        registry: &SpeciesRegistry,
        pet_id: u64,
        variant_id: &str,
    ) -> Result<bool, String> {
        let (species, skin_id, loaded_skin) = registry.resolve_variant(variant_id, None)?;
        let desktop = &self.desktop;
        let Some(pet) = self.pets.iter_mut().find(|p| p.id == pet_id) else {
            return Err(format!("Không tìm thấy thú cưng #{pet_id}"));
        };
        if pet.species.manifest.id == species.manifest.id && pet.skin_id == skin_id {
            return Ok(false);
        }
        pet.switch_variant(species, skin_id, loaded_skin, desktop);
        for other in self.pets.iter_mut() {
            if other.id != pet_id
                && other
                    .social
                    .is_some_and(|s| s.partner_id == pet_id)
            {
                other.social = None;
            }
        }
        Ok(true)
    }

    pub fn remove_pet(&mut self, pet_id: u64) {
        self.pets.retain(|p| p.id != pet_id);
        if self.pets.is_empty() {
            self.laser_active = false;
        }
    }

    pub fn pet_mut(&mut self, pet_id: u64) -> Option<&mut PetRuntime> {
        self.pets.iter_mut().find(|p| p.id == pet_id)
    }

    pub fn pet(&self, pet_id: u64) -> Option<&PetRuntime> {
        self.pets.iter().find(|p| p.id == pet_id)
    }

    pub fn apply_strip_results(&mut self, results: Vec<StripCaptureResult>) {
        for res in results {
            if let Some(pet) = self.pets.iter_mut().find(|p| p.id == res.pet_id) {
                pet.body.apply_strip_result(res, &self.desktop);
            }
        }
    }

    pub fn on_mouse_down(&mut self, pet_id: u64, local_x: i32, local_y: i32, screen_x: i32, screen_y: i32) {
        let Some(pet) = self.pet_mut(pet_id) else {
            return;
        };
        if pet.resting {
            pet.dismiss_break();
            return;
        }
        pet.press_point = Some((screen_x, screen_y));
        pet.poke_region = pet
            .hit_test_region(local_x as f32, local_y as f32)
            .is_some_and(|h| h.on_triple_poke.is_some());
    }

    pub fn on_mouse_move(
        &mut self,
        pet_id: u64,
        local_x: i32,
        local_y: i32,
        screen_x: i32,
        screen_y: i32,
        left_button_down: bool,
        now: f64,
    ) {
        let desktop = &self.desktop;
        let rng = &mut self.rng;
        let pending_commands = &mut self.pending_commands;
        let Some(pet) = self.pets.iter_mut().find(|p| p.id == pet_id) else {
            return;
        };
        if left_button_down {
            if pet.drag_offset.is_none() {
                let Some((px, py)) = pet.press_point else {
                    return;
                };
                if ((px - screen_x) as f32).hypot((py - screen_y) as f32) < 4.0 {
                    return;
                }
                pet.drag_offset = Some((px as f32 - pet.body.x, py as f32 - pet.body.y));
                pet.body.start_drag();
            }
            if let Some((ox, oy)) = pet.drag_offset {
                pet.body
                    .drag_to(screen_x as f32 - ox, screen_y as f32 - oy, desktop);
            }
        } else if pet.press_point.is_none() {
            let mut audio_cmds = Vec::new();
            play::handle_stroke(
                pet,
                local_x as f32,
                local_y as f32,
                screen_x as f32,
                now,
                &mut audio_cmds,
                rng,
            );
            for cmd in audio_cmds {
                pending_commands.push(PlatformCommand::Audio(cmd));
            }
        }
    }

    pub fn on_mouse_up(&mut self, pet_id: u64, screen_x: i32, now: f64) {
        let desktop = &self.desktop;
        let pending_commands = &mut self.pending_commands;
        let Some(pet) = self.pets.iter_mut().find(|p| p.id == pet_id) else {
            return;
        };
        if pet.drag_offset.is_some() {
            pet.drag_offset = None;
            let foot_margin = pet.species.manifest.physics.foot_margin;
            pet.body.release(desktop, foot_margin);
        } else if pet.press_point.is_some() && pet.poke_region {
            let mut audio_cmds = Vec::new();
            play::handle_poke(pet, now, screen_x as f32, &mut audio_cmds);
            for cmd in audio_cmds {
                pending_commands.push(PlatformCommand::Audio(cmd));
            }
        }
        pet.press_point = None;
    }

    pub fn drop_toy(&mut self, pet_id: u64, toy_id: &str) {
        let desktop = &self.desktop;
        let Some(pet) = self.pets.iter_mut().find(|p| p.id == pet_id) else {
            return;
        };
        let Some(spec) = pet
            .species
            .manifest
            .personality
            .toys
            .iter()
            .find(|t| t.id == toy_id)
            .cloned()
        else {
            return;
        };
        pet.toy = Some(Toy::spawn(pet, desktop, &spec.kind, &spec.icon));
        pet.eating_until = 0.0;
    }

    pub fn tick(
        &mut self,
        now: f64,
        pointer: (i32, i32),
        idle_secs: f32,
        any_mouse_down: bool,
    ) {
        let dt = match self.last_tick_wall {
            Some(prev) => (now - prev).clamp(0.0, 0.05) as f32,
            None => 1.0 / 60.0,
        };
        self.last_tick_wall = Some(now);

        // Break reminder tracking
        if !self.pets.is_empty() {
            let resting = self.pets[0].resting;
            if idle_secs < 60.0 && !resting {
                self.work_time += (dt as f64).min(1.0);
            }
            let break_secs = self.pets[0].species.manifest.personality.break_reminder_secs as f64;
            if break_secs > 0.0 && self.work_time >= break_secs {
                self.work_time = 0.0;
                let msg = self.pets[0]
                    .species
                    .manifest
                    .personality
                    .break_message
                    .clone()
                    .unwrap_or_else(|| "Uống ngụm nước / Đứng dậy vươn vai đi sen".to_string());
                self.pets[0].resting = true;
                self.pets[0].say(msg, now, f64::INFINITY);
            }
        }

        // User return greeting (when user was idle >= 15s and just returned)
        let user_returned = self.prev_idle_secs >= 15.0 && idle_secs < 2.0;
        self.prev_idle_secs = idle_secs;
        if user_returned {
            for pet in self.pets.iter_mut() {
                if !pet.resting {
                    if let Some((msg, sound)) = pet.species.brain.on_user_return() {
                        pet.say(msg, now, 3.5);
                        pet.pounce_until = now + 0.65;
                        if let Some(cmd) = sound {
                            self.pending_commands.push(PlatformCommand::Audio(cmd));
                        }
                    }
                }
            }
        }

        // Update toys and individual play overrides
        let desktop = &self.desktop;
        let laser_active = self.laser_active;
        let music_enabled = self.music_enabled;

        for pet in self.pets.iter_mut() {
            if let Some(toy) = pet.toy.as_mut() {
                toy.update(desktop, dt);
            }

            if pet.body.state == LocomotionState::Dragged {
                pet.controlled = false;
                continue;
            }

            let mut handled_by_play = false;
            if pet.resting {
                let area = desktop.area_at(pet.body.x, pet.body.y);
                let speed = pet.species.manifest.physics.run_speed * 2.0;
                pet.move_toward(
                    (
                        (area.left + area.right) as f32 * 0.5,
                        (area.top + area.bottom) as f32 * 0.5 + pet.display_height() as f32 * 0.5,
                    ),
                    desktop,
                    dt,
                    speed,
                    LocomotionState::Idle,
                );
                handled_by_play = true;
            } else if now < pet.flee_until {
                let area = desktop.area_at(pet.body.x, pet.body.y);
                let tx = if pet.flee_direction > 0 {
                    area.right as f32
                } else {
                    area.left as f32
                };
                let speed = pet.species.manifest.physics.run_speed;
                if pet.move_toward((tx, pet.body.y), desktop, dt, speed, LocomotionState::Idle) {
                    pet.flee_direction *= -1;
                }
                handled_by_play = true;
            } else if laser_active && pet.species.manifest.capabilities.can_pounce_laser {
                let speed = pet.species.manifest.physics.run_speed;
                let h = pet.display_height() as f32;
                if pet.move_toward(
                    (pointer.0 as f32, pointer.1 as f32 + h * 0.35),
                    desktop,
                    dt,
                    speed,
                    LocomotionState::Idle,
                ) && now >= pet.pounce_until
                {
                    pet.pounce_until = now + 0.65;
                }
                handled_by_play = true;
            } else if pet.eating_until > 0.0 {
                let bx = pet.body.x;
                let by = pet.body.y;
                let speed = pet.species.manifest.physics.run_speed;
                pet.move_toward((bx, by), desktop, dt, speed, LocomotionState::SpecialIdle);
                if now >= pet.eating_until {
                    pet.eating_until = 0.0;
                    pet.say("♥".to_string(), now, 3.0);
                    let barks = pet
                        .species
                        .manifest
                        .hitboxes
                        .iter()
                        .any(|h| h.on_stroke.as_ref().is_some_and(|s| s.sound.as_deref() == Some("bark")));
                    if barks {
                        self.pending_commands.push(PlatformCommand::Audio(AudioCommand::Bark));
                    }
                }
                handled_by_play = true;
            } else if let Some(toy) = pet.toy.take() {
                let tx = toy.x;
                let ty = toy.y;
                let speed = pet.species.manifest.physics.run_speed;
                pet.move_toward((tx, ty), desktop, dt, speed, LocomotionState::Idle);
                let dist = (pet.body.x - tx).hypot(pet.body.y - ty);
                if dist < pet.display_width() as f32 * 0.36 && now >= toy.next_kick {
                    if toy.kind == "food" {
                        pet.eating_until = now + 0.9;
                    } else {
                        let mut updated = toy;
                        updated.vx = pet.body.direction as f32 * 270.0;
                        updated.vy = -self.rng.gen_range(240.0..340.0);
                        updated.next_kick = now + 0.65;
                        pet.toy = Some(updated);
                    }
                } else {
                    pet.toy = Some(toy);
                }
                handled_by_play = true;
            } else if music_enabled && pet.species.manifest.capabilities.can_dance_music {
                let bx = pet.body.x;
                let by = pet.body.y;
                let speed = pet.species.manifest.physics.run_speed;
                pet.move_toward((bx, by), desktop, dt, speed, LocomotionState::Idle);
                if now >= pet.next_note {
                    let w = pet.display_width() as f32;
                    let h = pet.display_height() as f32;
                    pet.effects.push(FloatingEffect {
                        icon: "note".to_string(),
                        color: [0xe6, 0x86, 0xb6], // BGR for #b686e6
                        x: bx + w * 0.3,
                        y: by - h * 0.65,
                        start: now,
                        duration: 1.4,
                        rise: 35.0,
                    });
                    pet.next_note = now + 1.0;
                }
                handled_by_play = true;
            } else {
                if let Some(pt) = pet.prank_target {
                    if pt != pointer || idle_secs < 8.0 {
                        pet.prank_target = None;
                    }
                }
                if now >= pet.next_prank
                    && idle_secs >= 8.0
                    && pet.species.manifest.capabilities.can_prank_cursor
                {
                    pet.prank_target = Some(pointer);
                    pet.next_prank = now + self.rng.gen_range(90.0..180.0);
                }
                if let Some(pt) = pet.prank_target {
                    let walk_speed = pet.species.manifest.physics.walk_speed;
                    let h = pet.display_height() as f32;
                    if pet.move_toward(
                        (pt.0 as f32, pt.1 as f32 + h * 0.3),
                        desktop,
                        dt,
                        walk_speed,
                        LocomotionState::Idle,
                    ) {
                        if !any_mouse_down && pointer == pt && idle_secs >= 8.0 {
                            let area = desktop.area_at(pt.0 as f32, pt.1 as f32);
                            let shift = if pt.0 + 32 < area.right { 32 } else { -32 };
                            let nx = (pt.0 + shift).clamp(area.left, area.right - 1);
                            self.pending_commands
                                .push(PlatformCommand::NudgeCursor { x: nx, y: pt.1 });
                            pet.pounce_until = now + 0.65;
                        }
                        pet.prank_target = None;
                    }
                    handled_by_play = true;
                }
            }

            if !handled_by_play {
                if now >= pet.next_quip && !pet.species.manifest.personality.quips.is_empty() {
                    let quips = &pet.species.manifest.personality.quips;
                    let idx = self.rng.gen_range(0..quips.len());
                    let q = quips[idx].clone();
                    pet.say(q, now, 3.0);
                    pet.next_quip = now + self.rng.gen_range(75.0..180.0);
                }
            }
        }

        // Social interactions between nearby pets
        social::coordinate_social(&mut self.pets, &self.desktop, now, dt, &mut self.rng);

        // Physics fallback & animation updates
        for pet in self.pets.iter_mut() {
            let under_social = pet.social.is_some() && !pet.controlled_by_priority();
            let controlled_now = pet.controlled_by_priority()
                || (self.laser_active && pet.species.manifest.capabilities.can_pounce_laser)
                || (self.music_enabled && pet.species.manifest.capabilities.can_dance_music)
                || under_social;

            if !controlled_now {
                if pet.controlled {
                    pet.controlled = false;
                    let fm = pet.species.manifest.physics.foot_margin;
                    pet.body.release(&self.desktop, fm);
                }
                pet.body.cursor = if pet.chase_cursor {
                    Some((pointer.0 as f32, pointer.1 as f32))
                } else {
                    None
                };
                let manifest = &pet.species.manifest;
                pet.body.step(dt, &self.desktop, manifest, &mut self.rng);
                if let Some(req) = pet.body.desired_strip_request.take() {
                    self.pending_strip_requests.push(req);
                }
            }

            play::update_visuals(pet, &self.desktop, now, &mut self.rng);

            let state = pet.body.state;
            let run_speed = pet.species.manifest.physics.run_speed.max(1.0);
            let speed_ratio = (pet.body.vx.abs() / run_speed).min(1.0);
            if state == LocomotionState::MoveFast {
                pet.run_phase = (pet.run_phase + TAU * 4.0 * speed_ratio * dt) % TAU;
            } else {
                pet.run_phase = 0.0;
            }

            if state != pet.anim_state {
                pet.anim_state = state;
                pet.frame_index = 0;
                pet.anim_timer = 0.0;
            } else {
                let mut fps = pet
                    .species
                    .manifest
                    .animations
                    .get(state.anim_key())
                    .map(|a| a.fps)
                    .unwrap_or(8.0);
                let count = pet.current_frame_count();
                if state == LocomotionState::MoveFast {
                    fps += 4.0 * speed_ratio;
                } else if state == LocomotionState::Land && count > 2 {
                    fps += 4.0;
                }
                let frame_interval = 1.0 / fps.max(1.0) as f64;
                pet.anim_timer += dt as f64;
                if pet.anim_timer >= frame_interval {
                    pet.anim_timer %= frame_interval;
                    let loop_anim = pet
                        .species
                        .manifest
                        .animations
                        .get(state.anim_key())
                        .map(|a| a.loop_anim)
                        .unwrap_or(true);
                    if loop_anim {
                        pet.frame_index = (pet.frame_index + 1) % count;
                    } else {
                        pet.frame_index = (pet.frame_index + 1).min(count - 1);
                    }
                }
            }
        }
    }

    /// True when high-rate 60 Hz ticks are needed (movement, air, drag, toys, effects, laser, music).
    pub fn is_animating_fast(&self) -> bool {
        if self.laser_active || self.music_enabled {
            return true;
        }
        self.pets.iter().any(|p| {
            p.chase_cursor
                || p.toy.is_some()
                || !p.effects.is_empty()
                || p.resting
                || p.social.is_some()
                || p.prank_target.is_some()
                || p.eating_until > 0.0
                || !matches!(
                    p.body.state,
                    LocomotionState::Idle | LocomotionState::Sleep | LocomotionState::SpecialIdle
                )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::species::{
        AnimSpec, Capabilities, HitboxSpec, PersonalityConfig, PhysicsConfig, PokeReaction,
        SocialConfig, SpeciesManifest, StrokeReaction, ToySpec,
    };
    use crate::world::Platform;

    fn mock_registry() -> SpeciesRegistry {
        let mut anims = std::collections::BTreeMap::new();
        for (k, f) in [
            ("idle", "idle"),
            ("move_slow", "walk"),
            ("move_fast", "run"),
            ("air_up", "jump_up"),
            ("air_down", "fall_down"),
            ("land", "land"),
            ("climb", "climb"),
            ("sleep", "sleep"),
            ("dragged", "dragged"),
            ("special_idle", "grooming"),
            ("fly", "fly"),
            ("hop", "hop"),
        ] {
            anims.insert(
                k.to_string(),
                AnimSpec {
                    frames: f.to_string(),
                    fps: 8.0,
                    loop_anim: !matches!(k, "air_up" | "land"),
                    mirror_when_left: true,
                    fallback: None,
                },
            );
        }

        let cat_manifest = SpeciesManifest {
            id: "cat".to_string(),
            display_name: "Mèo".to_string(),
            default_skin: "default".to_string(),
            base_size: [160, 148],
            pad: [24, 28],
            skin_names: std::collections::BTreeMap::new(),
            capabilities: Capabilities {
                locomotion: vec![
                    "walk".into(),
                    "run".into(),
                    "jump_window".into(),
                    "climb_wall".into(),
                    "virtual_ledge".into(),
                ],
                can_pounce_laser: true,
                can_prank_cursor: true,
                can_dance_music: true,
            },
            physics: PhysicsConfig::default(),
            animations: anims.clone(),
            hitboxes: vec![
                HitboxSpec {
                    name: "poke_rear".into(),
                    rect: [0.0, 0.0, 0.25, 1.0],
                    on_stroke: None,
                    on_triple_poke: Some(PokeReaction {
                        action: "flee".into(),
                        bubble: "💢".into(),
                    }),
                },
                HitboxSpec {
                    name: "back".into(),
                    rect: [0.25, 0.0, 0.83, 0.60],
                    on_stroke: Some(StrokeReaction {
                        bubble: "♥".into(),
                        sound: Some("purr".into()),
                    }),
                    on_triple_poke: None,
                },
            ],
            personality: PersonalityConfig {
                toys: vec![
                    ToySpec {
                        id: "yarn_ball".into(),
                        label: "Ball".into(),
                        kind: "ball".into(),
                        icon: "yarn_ball".into(),
                    },
                    ToySpec {
                        id: "fish".into(),
                        label: "Fish".into(),
                        kind: "food".into(),
                        icon: "fish".into(),
                    },
                ],
                trail_run: Some("paw".into()),
                trail_climb: Some("claw".into()),
                quips: vec!["Meow".into()],
                break_reminder_secs: 3000,
                break_message: Some("Break!".into()),
            },
            social: SocialConfig::default(),
        };

        let bird_manifest = SpeciesManifest {
            id: "bird".to_string(),
            display_name: "Chim".to_string(),
            default_skin: "default".to_string(),
            base_size: [120, 110],
            pad: [16, 16],
            skin_names: std::collections::BTreeMap::new(),
            capabilities: Capabilities {
                locomotion: vec!["walk".into(), "fly".into()],
                can_pounce_laser: false,
                can_prank_cursor: false,
                can_dance_music: true,
            },
            physics: PhysicsConfig::default(),
            animations: anims,
            hitboxes: vec![],
            personality: PersonalityConfig::default(),
            social: SocialConfig::default(),
        };

        let skin = Arc::new(LoadedSkin::from_solid_frame(
            160,
            148,
            &[
                "idle", "walk", "run", "jump_up", "fall_down", "land", "climb", "sleep",
                "dragged", "grooming", "fly", "hop",
            ],
        ));
        let mut reg = SpeciesRegistry::new();
        reg.register_in_memory(cat_manifest, Arc::clone(&skin));
        reg.register_in_memory(bird_manifest, skin);
        reg
    }

    #[test]
    fn stroke_and_poke_trigger_expected_reactions() {
        let reg = mock_registry();
        let desktop = DesktopSnapshot::empty(1920, 1040);
        let mut world = WorldState::new(desktop);
        let id = world.spawn_pet(&reg, "cat", None, 10.0, None).unwrap();

        // Stroke back 3 times back-and-forth
        let (cw, ch) = world.pet(id).unwrap().canvas_size();
        let back_y = (ch as i32) / 2;
        let left_x = (cw as i32) / 2 - 15;
        let right_x = (cw as i32) / 2 + 15;
        world.on_mouse_move(id, left_x, back_y, 500, 500, false, 10.1);
        world.on_mouse_move(id, right_x, back_y, 520, 500, false, 10.2);
        world.on_mouse_move(id, left_x, back_y, 500, 500, false, 10.3);
        world.on_mouse_move(id, right_x, back_y, 520, 500, false, 10.4);

        assert_eq!(
            world.pet(id).unwrap().bubble.as_ref().map(|b| b.text.as_str()),
            Some("♥")
        );
        assert!(world
            .pending_commands
            .iter()
            .any(|c| matches!(c, PlatformCommand::Audio(AudioCommand::Purr))));

        // Triple poke rear hitbox
        let poke_x = 24 + 50; // inside [0.0..0.25] of frame bbox [40..120]
        for dt in [11.0, 11.2, 11.4] {
            world.on_mouse_down(id, poke_x, back_y, 400, 500);
            world.on_mouse_up(id, 400, dt);
        }
        assert!(world.pet(id).unwrap().flee_until > 11.4);
        assert_eq!(
            world.pet(id).unwrap().bubble.as_ref().map(|b| b.text.as_str()),
            Some("💢")
        );
    }

    #[test]
    fn toy_laser_social_and_break_reminder_work() {
        let reg = mock_registry();
        let mut desktop = DesktopSnapshot::empty(1920, 1040);
        desktop.windows.push(Platform {
            handle: 42,
            left: 300,
            top: 400,
            right: 900,
            bottom: 800,
        });
        let mut world = WorldState::new(desktop);
        let id1 = world.spawn_pet(&reg, "cat", None, 0.0, None).unwrap();
        let id2 = world.spawn_pet(&reg, "bird", None, 0.0, Some(960.0)).unwrap();

        // Laser active
        world.laser_active = true;
        for i in 1..=20 {
            world.tick(i as f64 * 0.016, (1000, 900), 0.0, false);
        }
        assert!(world.pet(id1).unwrap().controlled);
        world.laser_active = false;

        // Drop fish & verify toy spawned
        world.drop_toy(id1, "fish");
        assert!(world.pet(id1).unwrap().toy.is_some());

        // Trigger social encounter when close
        world.pet_mut(id1).unwrap().toy = None;
        world.pet_mut(id1).unwrap().controlled = false;
        world.pet_mut(id2).unwrap().controlled = false;
        world.pet_mut(id1).unwrap().body.x = 500.0;
        world.pet_mut(id2).unwrap().body.x = 520.0;
        world.tick(5.0, (0, 0), 0.0, false);
        assert!(world.pet(id1).unwrap().social.is_some());

        // Trigger break reminder
        world.work_time = 2999.98;
        world.tick(6.0, (0, 0), 0.0, false);
        assert!(world.pet(id1).unwrap().resting);
        world.on_mouse_down(id1, 80, 80, 500, 500);
        assert!(!world.pet(id1).unwrap().resting);
    }

    #[test]
    fn corgi_poke_zoomie_and_user_return_greeting_work() {
        let mut reg = SpeciesRegistry::with_builtin_brains();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        reg.load_from_assets(&root.join("assets")).expect("load assets");
        let desktop = DesktopSnapshot::empty(1920, 1040);
        let mut world = WorldState::new(desktop);
        let cid = world.spawn_pet(&reg, "corgi", None, 1.0, None).unwrap();

        let (_cw, ch) = world.pet(cid).unwrap().canvas_size();
        let mid_y = (ch as i32) / 2;
        let poke_x = 24 + 45;
        world.pending_commands.clear();
        for dt in [2.0, 2.2, 2.4] {
            world.on_mouse_down(cid, poke_x, mid_y, 400, 500);
            world.on_mouse_up(cid, 400, dt);
        }
        assert!(world.pet(cid).unwrap().flee_until > 2.4);
        assert_eq!(
            world.pet(cid).unwrap().bubble.as_ref().map(|b| b.text.as_str()),
            Some("Gâu gâu!")
        );
        assert!(world
            .pending_commands
            .iter()
            .any(|c| matches!(c, PlatformCommand::Audio(AudioCommand::Bark))));

        // Simulate user returning after >= 15s idle
        world.pending_commands.clear();
        world.tick(10.0, (0, 0), 20.0, false);
        world.tick(10.1, (0, 0), 0.1, false);
        assert_eq!(
            world.pet(cid).unwrap().bubble.as_ref().map(|b| b.text.as_str()),
            Some("Mừng sen về! Gâu!")
        );
        assert!(world
            .pending_commands
            .iter()
            .any(|c| matches!(c, PlatformCommand::Audio(AudioCommand::Bark))));
    }

    #[test]
    fn switch_pet_variant_morphs_instance_in_place() {
        let mut reg = SpeciesRegistry::with_builtin_brains();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        reg.load_from_assets(&root.join("assets")).expect("load assets");
        let desktop = DesktopSnapshot::empty(1920, 1040);
        let mut world = WorldState::new(desktop);
        let id = world.spawn_variant(&reg, "cat/meo_01", None, 1.0, None).unwrap();

        {
            let pet = world.pet_mut(id).unwrap();
            pet.set_size_percent(125);
            pet.chase_cursor = true;
            pet.body.state = LocomotionState::Climb;
        }
        world.drop_toy(id, "fish");
        assert!(world.pet(id).unwrap().toy.is_some());

        let changed = world.switch_pet_variant(&reg, id, "corgi/classic").unwrap();
        assert!(changed);
        let pet = world.pet(id).unwrap();
        assert_eq!(pet.id, id);
        assert_eq!(pet.variant_id(), "corgi/classic");
        assert_eq!(pet.variant_display_name(), "Corgi Vàng");
        assert_eq!(pet.size_percent, 125);
        assert!(pet.chase_cursor);
        assert_ne!(pet.body.state, LocomotionState::Climb);
        assert!(pet.toy.is_none());
        assert_eq!(pet.display_width(), (156.0_f32 * 1.25).round() as u32);

        let changed2 = world.switch_pet_variant(&reg, id, "cat/master_sheet").unwrap();
        assert!(changed2);
        let pet2 = world.pet(id).unwrap();
        assert_eq!(pet2.variant_id(), "cat/master_sheet");
        assert_eq!(pet2.variant_display_name(), "Mèo Cam");
    }
}

pub mod air;
pub mod climb;
pub mod fly;
pub mod ground;
pub mod hop;

use rand::Rng;

use crate::edge_detect::{DEFAULT_EDGE_THRESHOLD, StripCaptureRequest, StripCaptureResult};
use crate::species::SpeciesManifest;
use crate::world::{DesktopSnapshot, Platform};

pub const RUN_EASING_TIME: f32 = 0.10;
pub const LEDGE_BRAKE_DISTANCE: f32 = 30.0;
pub const MIN_LEDGE_SPEED: f32 = 25.0;
pub const RUN_UP_TIME: f32 = 0.24;
pub const LAND_TIME: f32 = 0.28;
pub const SLEEP_IDLE_TIME: f32 = 0.75;
pub const TURN_COOLDOWN: f32 = 0.2;
pub const EDGE_RECHECK_INTERVAL: f32 = 0.1;
pub const EDGE_WINDOW_LIFT: i32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LocomotionState {
    Idle,
    MoveSlow,
    MoveFast,
    JumpUp,
    FallDown,
    Land,
    Climb,
    Sleep,
    Dragged,
    SpecialIdle,
    Fly,
    Hop,
}

impl LocomotionState {
    pub fn anim_key(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::MoveSlow => "move_slow",
            Self::MoveFast => "move_fast",
            Self::JumpUp => "air_up",
            Self::FallDown => "air_down",
            Self::Land => "land",
            Self::Climb => "climb",
            Self::Sleep => "sleep",
            Self::Dragged => "dragged",
            Self::SpecialIdle => "special_idle",
            Self::Fly => "fly",
            Self::Hop => "hop",
        }
    }

    pub fn is_moving(self) -> bool {
        matches!(self, Self::MoveSlow | Self::MoveFast)
    }

    pub fn is_air(self) -> bool {
        matches!(self, Self::JumpUp | Self::FallDown)
    }
}

pub fn clamp(value: f32, low: f32, high: f32) -> f32 {
    value.clamp(low, high)
}

pub fn ledge_limits(platform: Platform, foot_margin: f32) -> (f32, f32) {
    let margin = foot_margin.min((platform.right - platform.left) as f32 / 2.0);
    (platform.left as f32 + margin, platform.right as f32 - margin)
}

pub struct PetBody {
    pub id: u64,
    pub half_width: f32,
    pub display_height: f32,
    pub climb_reach: f32,
    pub min_y: f32,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub direction: i32,
    pub state: LocomotionState,
    pub age: f32,
    pub duration: f32,
    pub pending_sleep: f32,
    pub turn_cooldown: f32,
    pub support: Option<Platform>,
    pub virtual_support: bool,
    pub edge_enabled: bool,
    pub edge_threshold: u8,
    pub edge_recheck: f32,
    pub cached_virtual_edge: Option<i32>,
    pub virtual_check_pending: bool,
    pub air_delay: f32,
    pub ignored_wall: Option<u64>,
    pub run_up_target: Option<u64>,
    pub climb_wall: Option<u64>,
    pub climb_ledge: Option<u64>,
    pub mantling: bool,
    pub landed_from_fall: bool,
    pub cursor: Option<(f32, f32)>,
    pub fly_target: Option<(f32, f32, Option<u64>)>,
    pub fly_timer: f32,
    pub desired_strip_request: Option<StripCaptureRequest>,
}

impl PetBody {
    pub fn new(
        id: u64,
        desktop: &DesktopSnapshot,
        display_size: (u32, u32),
        climb_reach: f32,
    ) -> Self {
        let display_height = display_size.1 as f32;
        let min_y =
            desktop.area_at(desktop.floor.left as f32, desktop.floor.top as f32).top as f32
                + display_height;
        let x = (desktop.floor.left + desktop.floor.right) as f32 / 2.0;
        let y = desktop.floor.top as f32;
        let mut body = Self {
            id,
            half_width: display_size.0 as f32 / 2.0,
            display_height,
            climb_reach,
            min_y,
            x,
            y,
            vx: 0.0,
            vy: 0.0,
            direction: 1,
            state: LocomotionState::Idle,
            age: 0.0,
            duration: 1.2,
            pending_sleep: 0.0,
            turn_cooldown: 0.0,
            support: Some(desktop.floor),
            virtual_support: false,
            edge_enabled: true,
            edge_threshold: DEFAULT_EDGE_THRESHOLD,
            edge_recheck: 0.0,
            cached_virtual_edge: None,
            virtual_check_pending: false,
            air_delay: 0.0,
            ignored_wall: None,
            run_up_target: None,
            climb_wall: None,
            climb_ledge: None,
            mantling: false,
            landed_from_fall: false,
            cursor: None,
            fly_target: None,
            fly_timer: 0.0,
            desired_strip_request: None,
        };
        body.enter(LocomotionState::Idle, 1.2);
        body
    }

    pub fn edge_window_lift(&self) -> i32 {
        if self.edge_enabled
            && (self.state == LocomotionState::FallDown || self.virtual_support)
        {
            EDGE_WINDOW_LIFT
        } else {
            0
        }
    }

    pub fn enter(&mut self, state: LocomotionState, duration: f32) {
        self.state = state;
        self.age = 0.0;
        self.duration = duration;
        self.pending_sleep = 0.0;
    }

    pub fn face(&mut self, direction: i32) {
        if direction != 0 && direction != self.direction {
            self.direction = if direction > 0 { 1 } else { -1 };
            self.turn_cooldown = TURN_COOLDOWN;
        }
    }

    pub fn start_drag(&mut self) {
        self.support = None;
        self.virtual_support = false;
        self.run_up_target = None;
        self.fly_target = None;
        self.cached_virtual_edge = None;
        self.vx = 0.0;
        self.vy = 0.0;
        self.enter(LocomotionState::Dragged, 0.0);
    }

    pub fn drag_to(&mut self, x: f32, y: f32, desktop: &DesktopSnapshot) {
        let area = desktop.area_at(x, y);
        let (left, right) = desktop.horizontal_span(x, y);
        let padding = self.half_width.min((right - left) as f32 / 2.0);
        self.min_y = area.top as f32 + self.display_height;
        self.x = clamp(x, left as f32 + padding, right as f32 - padding);
        self.y = clamp(y, self.min_y, area.bottom as f32);
    }

    pub fn release(&mut self, desktop: &DesktopSnapshot, foot_margin: f32) {
        let mut platforms = desktop.platforms();
        platforms.sort_by_key(|p| p.top);
        for platform in platforms {
            if platform.top as f32 >= self.min_y
                && (platform.top as f32 - self.y).abs() <= 3.0
                && (platform.left as f32) <= self.x
                && self.x <= platform.right as f32
            {
                self.land(platform, self.x, false, foot_margin);
                return;
            }
        }
        self.fly(0.0, 25.0, None, 0.0);
    }

    pub fn fly(&mut self, vx: f32, vy: f32, ignore: Option<u64>, delay: f32) {
        self.support = None;
        self.virtual_support = false;
        self.run_up_target = None;
        self.fly_target = None;
        self.cached_virtual_edge = None;
        self.ignored_wall = ignore;
        self.air_delay = delay;
        self.vx = vx;
        self.vy = vy;
        if vx != 0.0 {
            self.face(if vx > 0.0 { 1 } else { -1 });
        }
        self.enter(
            if vy < 0.0 {
                LocomotionState::JumpUp
            } else {
                LocomotionState::FallDown
            },
            0.0,
        );
    }

    pub fn land(&mut self, platform: Platform, x: f32, virtual_sup: bool, foot_margin: f32) {
        let (low, high) = ledge_limits(platform, foot_margin);
        self.x = clamp(x, low, high);
        self.y = platform.top as f32;
        self.support = Some(platform);
        self.virtual_support = virtual_sup;
        self.edge_recheck = EDGE_RECHECK_INTERVAL;
        self.cached_virtual_edge = None;
        self.virtual_check_pending = false;
        self.vx = 0.0;
        self.vy = 0.0;
        self.fly_target = None;
        self.landed_from_fall = self.state == LocomotionState::FallDown;
        self.enter(LocomotionState::Land, LAND_TIME);
    }

    pub fn apply_strip_result(&mut self, res: StripCaptureResult, desktop: &DesktopSnapshot) {
        if res.pet_id != self.id {
            return;
        }
        if self.virtual_support {
            self.virtual_check_pending = false;
            let expected_y = self.y.round() as i32;
            let still_valid = self.edge_enabled
                && desktop.inside_window(self.x, self.y)
                && res.edge_y == Some(expected_y);
            if !still_valid {
                self.fly(self.vx, 25.0, None, 0.0);
            }
        } else if self.state == LocomotionState::FallDown {
            self.cached_virtual_edge = res.edge_y;
        }
    }

    pub fn step<R: Rng>(
        &mut self,
        elapsed: f32,
        desktop: &DesktopSnapshot,
        manifest: &SpeciesManifest,
        rng: &mut R,
    ) {
        self.desired_strip_request = None;
        self.min_y = desktop.area_at(self.x, self.y).top as f32 + self.display_height;
        self.age += elapsed;
        self.turn_cooldown = (self.turn_cooldown - elapsed).max(0.0);

        match self.state {
            LocomotionState::Dragged => {}
            LocomotionState::Fly => fly::step_fly(self, elapsed, desktop, manifest, rng),
            LocomotionState::JumpUp | LocomotionState::FallDown => {
                air::step_air(self, elapsed, desktop, manifest, rng);
            }
            LocomotionState::Climb => climb::step_climb(self, elapsed, desktop, manifest),
            _ => ground::step_ground(self, elapsed, desktop, manifest, rng),
        }
    }

    pub fn walk<R: Rng>(&mut self, manifest: &SpeciesManifest, allow_run: bool, rng: &mut R) {
        self.run_up_target = None;
        if manifest.capabilities.has("hop") && !manifest.capabilities.has("walk") {
            hop::start_hop(self, manifest, rng);
            return;
        }
        let can_run = manifest.capabilities.has("run");
        let is_run = can_run
            && (!manifest.capabilities.has("walk")
                || (allow_run && rng.gen::<f32>() < manifest.physics.zoom_chance));
        let state = if is_run {
            LocomotionState::MoveFast
        } else {
            LocomotionState::MoveSlow
        };
        let dur = rng.gen_range(1.4..2.0);
        self.enter(state, dur);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::species::{Capabilities, PhysicsConfig, SpeciesManifest};
    use crate::world::WorkArea;
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use std::collections::BTreeMap;

    fn test_manifest(caps: Vec<&str>) -> SpeciesManifest {
        SpeciesManifest {
            id: "test".into(),
            display_name: "Test".into(),
            default_skin: "default".into(),
            base_size: [160, 148],
            pad: [24, 28],
            skin_names: BTreeMap::new(),
            capabilities: Capabilities {
                locomotion: caps.into_iter().map(String::from).collect(),
                can_pounce_laser: true,
                can_prank_cursor: true,
                can_dance_music: true,
            },
            physics: PhysicsConfig::default(),
            animations: BTreeMap::new(),
            hitboxes: vec![],
            personality: Default::default(),
            social: Default::default(),
        }
    }

    #[test]
    fn jump_lands_on_window_top() {
        let mut desktop = DesktopSnapshot::empty(1920, 1040);
        desktop.windows.push(Platform {
            handle: 10,
            left: 700,
            top: 850,
            right: 1200,
            bottom: 1020,
        });
        let manifest = test_manifest(vec!["walk", "run", "jump_window", "climb_wall"]);
        let mut rng = StdRng::seed_from_u64(42);
        let mut body = PetBody::new(1, &desktop, (160, 148), 40.0);
        body.x = 950.0;
        body.y = 1040.0;
        let plan = ground::jump_plan(&body, desktop.windows[0], &manifest);
        assert!(plan.is_some());
        let (vx, delay) = plan.unwrap();
        body.fly(vx, -manifest.physics.jump_speed, None, delay);

        for _ in 0..120 {
            body.step(1.0 / 60.0, &desktop, &manifest, &mut rng);
            if body.support.map(|s| s.handle) == Some(10) {
                break;
            }
        }
        assert_eq!(body.support.map(|s| s.handle), Some(10));
        assert!((body.y - 850.0).abs() < 1e-3);
    }

    #[test]
    fn wall_climb_and_mantle_onto_window_ledge() {
        let mut desktop = DesktopSnapshot::empty(1920, 1040);
        let win = Platform {
            handle: 77,
            left: 600,
            top: 700,
            right: 1000,
            bottom: 1000,
        };
        desktop.windows.push(win);
        let manifest = test_manifest(vec!["walk", "climb_wall"]);
        let mut rng = StdRng::seed_from_u64(7);
        let mut body = PetBody::new(1, &desktop, (160, 148), 32.0);
        climb::catch_wall(&mut body, &desktop, Some(win), 1);
        body.y = 750.0;
        assert_eq!(body.state, LocomotionState::Climb);

        for _ in 0..120 {
            body.step(1.0 / 60.0, &desktop, &manifest, &mut rng);
            if body.support.map(|s| s.handle) == Some(77) {
                break;
            }
        }
        assert_eq!(body.support.map(|s| s.handle), Some(77));
        assert!((body.y - 700.0).abs() < 1e-3);
    }

    #[test]
    fn fly_and_hop_locomotion_work_out_of_the_box() {
        let desktop = DesktopSnapshot {
            width: 3840,
            height: 1080,
            floor: Platform {
                handle: 0,
                left: 0,
                top: 1040,
                right: 1920,
                bottom: 1040,
            },
            windows: vec![],
            work_areas: vec![
                WorkArea {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1040,
                },
                WorkArea {
                    left: 1920,
                    top: 0,
                    right: 3840,
                    bottom: 1040,
                },
            ],
        };
        let mut rng = StdRng::seed_from_u64(99);
        let bird = test_manifest(vec!["fly"]);
        let mut b = PetBody::new(1, &desktop, (120, 110), 20.0);
        fly::take_off(&mut b, &desktop, &bird, &mut rng);
        assert_eq!(b.state, LocomotionState::Fly);
        b.step(0.016, &desktop, &bird, &mut rng);

        let frog = test_manifest(vec!["hop"]);
        let mut f = PetBody::new(2, &desktop, (100, 100), 10.0);
        f.walk(&frog, false, &mut rng);
        assert_eq!(f.state, LocomotionState::JumpUp);
    }
}

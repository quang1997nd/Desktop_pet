use std::collections::BTreeMap;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct SpeciesManifest {
    pub id: String,
    pub display_name: String,
    pub default_skin: String,
    pub base_size: [u32; 2],
    #[serde(default = "default_pad")]
    pub pad: [u32; 2],
    #[serde(default)]
    pub skin_names: BTreeMap<String, String>,
    #[serde(default)]
    pub capabilities: Capabilities,
    #[serde(default)]
    pub physics: PhysicsConfig,
    #[serde(default)]
    pub animations: BTreeMap<String, AnimSpec>,
    #[serde(default)]
    pub hitboxes: Vec<HitboxSpec>,
    #[serde(default)]
    pub personality: PersonalityConfig,
    #[serde(default)]
    pub social: SocialConfig,
}

fn default_pad() -> [u32; 2] {
    [24, 28]
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct Capabilities {
    #[serde(default)]
    pub locomotion: Vec<String>,
    #[serde(default)]
    pub can_pounce_laser: bool,
    #[serde(default)]
    pub can_prank_cursor: bool,
    #[serde(default)]
    pub can_dance_music: bool,
}

impl Capabilities {
    pub fn has(&self, cap: &str) -> bool {
        self.locomotion.iter().any(|c| c == cap)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct PhysicsConfig {
    pub walk_speed: f32,
    pub run_speed: f32,
    pub zoom_chance: f32,
    pub chase_distance: f32,
    pub drop_speed: f32,
    pub gravity: f32,
    pub jump_speed: f32,
    pub max_jump_distance: f32,
    pub max_jump_speed_x: f32,
    pub climb_chance: f32,
    pub climb_speed: f32,
    pub mantle_speed: f32,
    pub foot_margin: f32,
    pub tail_chance: f32,
    pub fly_speed: f32,
    pub hop_speed_x: f32,
    pub hop_speed_y: f32,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            walk_speed: 57.0,
            run_speed: 150.0,
            zoom_chance: 0.15,
            chase_distance: 250.0,
            drop_speed: 175.0,
            gravity: 1100.0,
            jump_speed: 780.0,
            max_jump_distance: 250.0,
            max_jump_speed_x: 360.0,
            climb_chance: 0.45,
            climb_speed: 155.0,
            mantle_speed: 240.0,
            foot_margin: 22.0,
            tail_chance: 0.15,
            fly_speed: 140.0,
            hop_speed_x: 110.0,
            hop_speed_y: 420.0,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AnimSpec {
    pub frames: String,
    #[serde(default = "default_fps")]
    pub fps: f32,
    #[serde(default = "default_true")]
    pub loop_anim: bool,
    #[serde(default = "default_true")]
    pub mirror_when_left: bool,
    #[serde(default)]
    pub fallback: Option<String>,
}

fn default_fps() -> f32 {
    8.0
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
pub struct HitboxSpec {
    pub name: String,
    pub rect: [f32; 4], // [x0, y0, x1, y1] normalized inside non-transparent sprite bbox
    #[serde(default)]
    pub on_stroke: Option<StrokeReaction>,
    #[serde(default)]
    pub on_triple_poke: Option<PokeReaction>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StrokeReaction {
    pub bubble: String,
    #[serde(default)]
    pub sound: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PokeReaction {
    pub action: String,
    pub bubble: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PersonalityConfig {
    #[serde(default)]
    pub toys: Vec<ToySpec>,
    #[serde(default)]
    pub trail_run: Option<String>,
    #[serde(default)]
    pub trail_climb: Option<String>,
    #[serde(default)]
    pub quips: Vec<String>,
    #[serde(default = "default_break_secs")]
    pub break_reminder_secs: u32,
    #[serde(default)]
    pub break_message: Option<String>,
}

fn default_break_secs() -> u32 {
    3000
}

#[derive(Debug, Clone, Deserialize)]
pub struct ToySpec {
    pub id: String,
    pub label: String,
    pub kind: String, // "ball" | "food"
    pub icon: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct SocialConfig {
    #[serde(default)]
    pub same_species: Vec<String>,
    #[serde(default)]
    pub cross_species: BTreeMap<String, Vec<String>>,
}

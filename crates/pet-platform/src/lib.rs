use pet_core::edge_detect::{StripCaptureRequest, StripCaptureResult};
use pet_core::world::DesktopSnapshot;

pub trait DesktopProvider {
    fn snapshot(&mut self) -> DesktopSnapshot;
}

pub trait SurfaceCapturer {
    fn request_strip(&self, req: StripCaptureRequest);
    fn poll_results(&self) -> Vec<StripCaptureResult>;
}

pub trait AudioOut {
    fn play_wav_memory(&self, wav_bytes: &'static [u8]);
}

pub trait SystemInput {
    fn cursor_pos(&self) -> (i32, i32);
    fn idle_seconds(&self) -> f32;
    fn is_laser_hotkey_down(&self) -> bool;
    fn any_mouse_button_down(&self) -> bool;
    fn nudge_cursor(&self, x: i32, y: i32);
}

#[derive(Debug, Clone)]
pub enum PlatformEvent {
    PetMouseDown {
        pet_id: u64,
        local_x: i32,
        local_y: i32,
        screen_x: i32,
        screen_y: i32,
    },
    PetMouseMove {
        pet_id: u64,
        local_x: i32,
        local_y: i32,
        screen_x: i32,
        screen_y: i32,
        left_down: bool,
    },
    PetMouseUp {
        pet_id: u64,
        screen_x: i32,
    },
    ToggleLaser,
    ToggleMusic,
    DropToy {
        pet_id: u64,
        toy_id: String,
    },
    SwitchPetVariant {
        pet_id: u64,
        variant_id: String,
    },
    SpawnVariant {
        variant_id: String,
        near_pet_id: Option<u64>,
    },
    RemovePet {
        pet_id: u64,
    },
    OpenSettings {
        pet_id: u64,
    },
    SetSizePercent {
        pet_id: u64,
        percent: u32,
    },
    SetChaseCursor {
        pet_id: u64,
        enabled: bool,
    },
    SetEdgeEnabled {
        pet_id: u64,
        enabled: bool,
    },
    SetEdgeThreshold {
        pet_id: u64,
        threshold: u8,
    },
    SelectAppIcon {
        icon_id: String,
    },
    Quit,
}

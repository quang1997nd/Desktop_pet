use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use pet_core::audio_synth::{bark_wav, purr_wav};
use pet_core::behaviors::{AudioCommand, PlatformCommand, WorldState};
use pet_core::renderer::{PetRendererCache, PixelBuffer, SceneRenderer};
use pet_core::species::SpeciesRegistry;
use pet_platform::{AudioOut, DesktopProvider, PlatformEvent, SurfaceCapturer, SystemInput};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetCursorPos, GetWindowLongPtrW, HICON, HWND_MESSAGE, MSG, MsgWaitForMultipleObjectsEx,
    PM_REMOVE, PeekMessageW, QS_ALLINPUT, RegisterClassExW, SetWindowLongPtrW, TranslateMessage,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_NCCREATE, WM_QUIT, WM_RBUTTONUP, WNDCLASSEXW,
};
use windows::core::PCWSTR;

use crate::app_icon::{
    AppIconCatalog, load_hicon_from_ico, load_saved_icon_id, save_icon_id,
};
use crate::audio::WinAudioOut;
use crate::capture::WinStripCapturer;
use crate::desktop::WinDesktopProvider;
use crate::dpi::enable_per_monitor_dpi_v2;
use crate::fluent_draw::FluentFonts;
use crate::fluent_menu::FluentFlyoutMenu;
use crate::fluent_settings::{FluentSettingsWindow, SettingsViewModel};
use crate::input::WinSystemInput;
use crate::layered_window::{LayeredSurfaceWindow, SurfaceInputEvent};
use crate::to_wide_null;
use crate::ui::{MenuToyItem, MenuVariantItem, TrayIcon, WM_TRAY_CALLBACK};

const DESKTOP_SCAN_FAST_SECS: f64 = 0.25;
const DESKTOP_SCAN_IDLE_SECS: f64 = 1.0;
const IDLE_POLL_INTERVAL_SECS: f64 = 1.0;

struct TrayHostData {
    tray_menu_requested: bool,
}

static TRAY_CLASS: OnceLock<Vec<u16>> = OnceLock::new();

fn ensure_tray_class() -> PCWSTR {
    let wide = TRAY_CLASS.get_or_init(|| {
        let name = to_wide_null("DesktopPetTrayHost");
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: PCWSTR(name.as_ptr()),
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
        }
        name
    });
    PCWSTR(wide.as_ptr())
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayHostData;
    if !ptr.is_null() && msg == WM_TRAY_CALLBACK && (lparam.0 as u32) == WM_RBUTTONUP {
        (*ptr).tray_menu_requested = true;
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

struct EffectOverlaySlot {
    win: LayeredSurfaceWindow,
    buf: PixelBuffer,
    last_hash: u64,
    visible: bool,
}

pub struct WindowsHost {
    registry: SpeciesRegistry,
    icon_catalog: AppIconCatalog,
    current_app_icon: String,
    desktop_provider: WinDesktopProvider,
    capturer: WinStripCapturer,
    audio: WinAudioOut,
    input: WinSystemInput,
    renderer: SceneRenderer,
    world: WorldState,
    pet_windows: HashMap<u64, LayeredSurfaceWindow>,
    pet_caches: HashMap<u64, PetRendererCache>,
    effect_slots: Vec<EffectOverlaySlot>,
    input_queue: Rc<RefCell<Vec<SurfaceInputEvent>>>,
    ui_events: Rc<RefCell<Vec<PlatformEvent>>>,
    flyout_menu: FluentFlyoutMenu,
    settings: FluentSettingsWindow,
    settings_pet_id: Option<u64>,
    settings_icons: (Option<HICON>, Option<HICON>),
    tray_hwnd: HWND,
    tray_data: Box<TrayHostData>,
    tray_icon: TrayIcon,
    laser_hotkey_held: bool,
    start_instant: Instant,
    last_desktop_scan: f64,
    last_idle_poll: f64,
    cached_idle_secs: f32,
    quit_requested: bool,
}

impl WindowsHost {
    pub fn new(
        registry: SpeciesRegistry,
        assets_dir: &Path,
        initial_species: &str,
        initial_skin: Option<&str>,
    ) -> Result<Self, String> {
        enable_per_monitor_dpi_v2();

        let icon_catalog = AppIconCatalog::load(assets_dir);
        let saved_icon = load_saved_icon_id().filter(|id| icon_catalog.get(id).is_some());
        let current_app_icon = saved_icon
            .or_else(|| icon_catalog.default_entry().map(|e| e.id.clone()))
            .unwrap_or_else(|| "corgi_classic".to_string());

        let initial_tray_hicon = icon_catalog
            .get(&current_app_icon)
            .and_then(|e| load_hicon_from_ico(&e.ico_path, 16));
        let initial_small_hicon = icon_catalog
            .get(&current_app_icon)
            .and_then(|e| load_hicon_from_ico(&e.ico_path, 16));
        let initial_big_hicon = icon_catalog
            .get(&current_app_icon)
            .and_then(|e| load_hicon_from_ico(&e.ico_path, 32));

        let mut desktop_provider = WinDesktopProvider::new();
        let initial_desktop = desktop_provider.snapshot();
        let world = WorldState::new(initial_desktop);

        let input_queue = Rc::new(RefCell::new(Vec::new()));
        let ui_events = Rc::new(RefCell::new(Vec::new()));
        let shared_fonts = Arc::new(FluentFonts::load_system());
        let fonts_for_renderer = Arc::clone(&shared_fonts);
        let renderer = SceneRenderer::lazy(move || fonts_for_renderer.semibold_arc());

        let flyout_menu = FluentFlyoutMenu::new(Rc::clone(&ui_events), Arc::clone(&shared_fonts))?;
        let settings = FluentSettingsWindow::new(Rc::clone(&ui_events), shared_fonts)?;
        settings.set_window_icon(initial_small_hicon, initial_big_hicon);

        let mut tray_data = Box::new(TrayHostData {
            tray_menu_requested: false,
        });
        let tray_hwnd = unsafe {
            let hinst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                ensure_tray_class(),
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                hinst,
                Some(&mut *tray_data as *mut TrayHostData as *const c_void),
            )
            .map_err(|e| format!("Create tray host hwnd failed: {e}"))?
        };
        let tray_icon = TrayIcon::new(tray_hwnd, "Desktop Pet", initial_tray_hicon);

        let mut host = Self {
            registry,
            icon_catalog,
            current_app_icon,
            desktop_provider,
            capturer: WinStripCapturer::new(),
            audio: WinAudioOut,
            input: WinSystemInput,
            renderer,
            world,
            pet_windows: HashMap::new(),
            pet_caches: HashMap::new(),
            effect_slots: Vec::new(),
            input_queue,
            ui_events,
            flyout_menu,
            settings,
            settings_pet_id: None,
            settings_icons: (initial_small_hicon, initial_big_hicon),
            tray_hwnd,
            tray_data,
            tray_icon,
            laser_hotkey_held: false,
            start_instant: Instant::now(),
            last_desktop_scan: 0.0,
            last_idle_poll: -10.0,
            cached_idle_secs: 0.0,
            quit_requested: false,
        };

        host.spawn_pet(initial_species, initial_skin, None)?;
        Ok(host)
    }

    fn now_secs(&self) -> f64 {
        self.start_instant.elapsed().as_secs_f64()
    }

    fn spawn_pet(
        &mut self,
        species_or_variant: &str,
        skin_id: Option<&str>,
        offset_x: Option<f32>,
    ) -> Result<u64, String> {
        let now = self.now_secs();
        let id = self
            .world
            .spawn_variant(&self.registry, species_or_variant, skin_id, now, offset_x)?;
        let pet = self.world.pet(id).ok_or("spawned pet missing")?;
        let (cw, ch) = pet.canvas_size();
        let (wx, wy) = pet.window_top_left_at(now);
        let mut win = LayeredSurfaceWindow::new(
            &pet.variant_display_name(),
            Some(id),
            false,
            Rc::clone(&self.input_queue),
            cw,
            ch,
            wx,
            wy,
        )?;
        let mut cache = PetRendererCache::new(cw, ch);
        if self.renderer.render_pet(pet, now, &mut cache) {
            win.upload_bgra(&cache.buffer, wx, wy)?;
        }
        self.pet_windows.insert(id, win);
        self.pet_caches.insert(id, cache);
        Ok(id)
    }

    /// Pump pending Win32 messages & input events without stepping world physics.
    /// Returns `(keep_running, drag_moved)`.
    fn pump_messages(&mut self) -> Result<(bool, bool), String> {
        let now = self.now_secs();
        let mut drag_moved = false;

        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    self.quit_requested = true;
                    return Ok((false, false));
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let hotkey_down = self.input.is_laser_hotkey_down();
        if hotkey_down && !self.laser_hotkey_held {
            self.world.laser_active = !self.world.laser_active;
        }
        self.laser_hotkey_held = hotkey_down;

        let surface_events: Vec<SurfaceInputEvent> = self.input_queue.borrow_mut().drain(..).collect();
        for ev in surface_events {
            match ev {
                SurfaceInputEvent::MouseDown {
                    pet_id,
                    local_x,
                    local_y,
                    screen_x,
                    screen_y,
                } => {
                    self.world
                        .on_mouse_down(pet_id, local_x, local_y, screen_x, screen_y);
                }
                SurfaceInputEvent::MouseMove {
                    pet_id,
                    local_x,
                    local_y,
                    screen_x,
                    screen_y,
                    left_down,
                } => {
                    if left_down {
                        drag_moved = true;
                    }
                    self.world.on_mouse_move(
                        pet_id,
                        local_x,
                        local_y,
                        screen_x,
                        screen_y,
                        left_down,
                        now,
                    );
                }
                SurfaceInputEvent::MouseUp { pet_id, screen_x } => {
                    self.world.on_mouse_up(pet_id, screen_x, now);
                }
                SurfaceInputEvent::RightClick {
                    pet_id,
                    screen_x,
                    screen_y,
                } => {
                    self.open_pet_menu(pet_id, screen_x, screen_y);
                }
                SurfaceInputEvent::EscapePressed => {
                    self.quit_requested = true;
                    return Ok((false, false));
                }
            }
        }

        if self.tray_data.tray_menu_requested {
            self.tray_data.tray_menu_requested = false;
            let mut pt = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            if let Some(first_id) = self.world.pets.first().map(|p| p.id) {
                self.open_pet_menu(first_id, pt.x, pt.y);
            }
        }

        let ui_events: Vec<PlatformEvent> = self.ui_events.borrow_mut().drain(..).collect();
        for ev in ui_events {
            self.handle_platform_event(ev)?;
        }
        if self.quit_requested {
            return Ok((false, false));
        }

        Ok((true, drag_moved))
    }

    fn tick_and_render(&mut self) -> Result<bool, String> {
        let now = self.now_secs();
        let scan_interval = if self.world.is_animating_fast() {
            DESKTOP_SCAN_FAST_SECS
        } else {
            DESKTOP_SCAN_IDLE_SECS
        };
        if now - self.last_desktop_scan >= scan_interval {
            self.world.desktop = self.desktop_provider.snapshot();
            self.last_desktop_scan = now;
        }

        let strip_results = self.capturer.poll_results();
        if !strip_results.is_empty() {
            self.world.apply_strip_results(strip_results);
        }

        if now - self.last_idle_poll >= IDLE_POLL_INTERVAL_SECS {
            self.cached_idle_secs = self.input.idle_seconds();
            self.last_idle_poll = now;
        }
        let pointer = self.input.cursor_pos();
        let any_mouse = self.input.any_mouse_button_down();

        self.world
            .tick(now, pointer, self.cached_idle_secs, any_mouse);

        for req in self.world.pending_strip_requests.drain(..) {
            self.capturer.request_strip(req);
        }
        for cmd in self.world.pending_commands.drain(..) {
            match cmd {
                PlatformCommand::Audio(AudioCommand::Purr) => {
                    self.audio.play_wav_memory(purr_wav());
                }
                PlatformCommand::Audio(AudioCommand::Bark) => {
                    self.audio.play_wav_memory(bark_wav());
                }
                PlatformCommand::NudgeCursor { x, y } => {
                    self.input.nudge_cursor(x, y);
                }
            }
        }

        for pet in &self.world.pets {
            let (wx, wy) = pet.window_top_left_at(now);
            if let (Some(win), Some(cache)) = (
                self.pet_windows.get_mut(&pet.id),
                self.pet_caches.get_mut(&pet.id),
            ) {
                if self.renderer.render_pet(pet, now, cache) {
                    win.upload_bgra(&cache.buffer, wx, wy)?;
                } else {
                    win.move_only(wx, wy);
                }
            }
        }

        let clusters = self.renderer.collect_effect_clusters(&self.world, pointer, now);
        while self.effect_slots.len() < clusters.len() {
            let win = LayeredSurfaceWindow::new(
                "DesktopPetEffect",
                None,
                true,
                Rc::clone(&self.input_queue),
                1,
                1,
                0,
                0,
            )?;
            self.effect_slots.push(EffectOverlaySlot {
                win,
                buf: PixelBuffer::new(1, 1),
                last_hash: 0,
                visible: false,
            });
        }

        for (slot, cluster) in self.effect_slots.iter_mut().zip(&clusters) {
            if slot.visible && slot.last_hash == cluster.content_hash {
                slot.win.move_only(cluster.screen_x, cluster.screen_y);
            } else {
                self.renderer.render_effect_cluster(cluster, &mut slot.buf);
                slot.win
                    .upload_bgra(&slot.buf, cluster.screen_x, cluster.screen_y)?;
                slot.last_hash = cluster.content_hash;
                slot.visible = true;
            }
        }

        for slot in self.effect_slots.iter_mut().skip(clusters.len()) {
            if slot.visible {
                slot.win.hide();
                slot.visible = false;
                slot.last_hash = 0;
            }
        }

        Ok(!self.world.pets.is_empty())
    }

    pub fn step_once(&mut self) -> Result<bool, String> {
        let (keep_running, _) = self.pump_messages()?;
        if !keep_running {
            return Ok(false);
        }
        self.tick_and_render()
    }

    pub fn run(&mut self) -> Result<(), String> {
        let mut next_tick = Instant::now();
        loop {
            let (keep_running, drag_moved) = self.pump_messages()?;
            if !keep_running {
                break;
            }

            let now_inst = Instant::now();
            if now_inst >= next_tick {
                if !self.tick_and_render()? {
                    break;
                }
                let interval = if self.world.is_animating_fast() {
                    Duration::from_millis(16)
                } else {
                    Duration::from_millis(80)
                };
                next_tick = Instant::now() + interval;
            } else if drag_moved {
                let now_f = self.now_secs();
                for pet in &self.world.pets {
                    if pet.drag_offset.is_some() {
                        let (wx, wy) = pet.window_top_left_at(now_f);
                        if let Some(win) = self.pet_windows.get_mut(&pet.id) {
                            win.move_only(wx, wy);
                        }
                    }
                }
            }

            let wait_ms = next_tick
                .saturating_duration_since(Instant::now())
                .as_millis()
                .min(100) as u32;
            unsafe {
                MsgWaitForMultipleObjectsEx(None, wait_ms.max(1), QS_ALLINPUT, Default::default());
            }
        }
        Ok(())
    }

    pub fn smoke_test(&mut self) -> Result<(), String> {
        for _ in 0..15 {
            if !self.step_once()? {
                return Err("smoke_test exited prematurely".into());
            }
            std::thread::sleep(Duration::from_millis(16));
        }
        let first_id = self.world.pets.first().ok_or("no pet spawned")?.id;
        let cache = self.pet_caches.get(&first_id).ok_or("missing cache")?;
        if !cache.buffer.data.iter().any(|&b| b > 0) {
            return Err("rendered pet pixel buffer is completely empty".into());
        }
        self.world.laser_active = true;
        let now = self.now_secs();
        if let Some(p) = self.world.pet_mut(first_id) {
            p.say("Smoke test!".into(), now, 2.0);
        }
        self.step_once()?;
        if !self.effect_slots.iter().any(|s| s.visible) {
            return Err("effects overlay failed to render during smoke test".into());
        }

        let orig_variant = self
            .world
            .pet(first_id)
            .ok_or("missing pet")?
            .variant_id();
        for target in ["corgi/classic", "corgi/tricolor", "cat/master_sheet"] {
            self.handle_platform_event(PlatformEvent::SwitchPetVariant {
                pet_id: first_id,
                variant_id: target.to_string(),
            })?;
            self.step_once()?;
            let p = self.world.pet(first_id).ok_or("pet vanished after switch")?;
            if p.variant_id() != target {
                return Err(format!("expected variant {target}, got {}", p.variant_id()));
            }
            let c = self.pet_caches.get(&first_id).ok_or("missing cache after switch")?;
            if !c.buffer.data.iter().any(|&b| b > 0) {
                return Err(format!("empty pixel buffer after switching to {target}"));
            }
        }
        self.handle_platform_event(PlatformEvent::SwitchPetVariant {
            pet_id: first_id,
            variant_id: orig_variant,
        })?;

        let vm = self
            .build_settings_vm(first_id)
            .ok_or("failed building settings vm")?;
        self.settings.sync_if_open(vm);
        if !self.settings.render_to_buffer().data.iter().any(|&b| b > 0) {
            return Err("FluentSettingsWindow buffer is empty".into());
        }
        let orig_icon = self.current_app_icon.clone();
        self.apply_app_icon("corgi_tricolor", false);
        self.apply_app_icon(&orig_icon, false);

        self.open_pet_menu(first_id, 400, 400);
        if !self.flyout_menu.render_buffer().data.iter().any(|&b| b > 0) {
            return Err("FluentFlyoutMenu buffer is empty".into());
        }
        self.flyout_menu.hide();
        Ok(())
    }

    fn variant_menu_items(&self) -> Vec<MenuVariantItem> {
        self.registry
            .list_variants()
            .into_iter()
            .map(|v| MenuVariantItem {
                id: v.id,
                display_name: v.display_name,
            })
            .collect()
    }

    fn build_settings_vm(&self, pet_id: u64) -> Option<SettingsViewModel> {
        let pet = self.world.pet(pet_id)?;
        Some(SettingsViewModel {
            pet_id,
            current_variant_id: pet.variant_id(),
            current_variant_name: pet.variant_display_name(),
            variants: self.variant_menu_items(),
            preview_skin: Some(pet.skin.clone()),
            state: pet.settings_state(),
            pet_count: self.world.pets.len(),
            app_icons: self.icon_catalog.entries.clone(),
            current_app_icon: self.current_app_icon.clone(),
        })
    }

    fn sync_settings_view(&mut self) {
        if let Some(pid) = self.settings_pet_id {
            if let Some(vm) = self.build_settings_vm(pid) {
                self.settings.sync_if_open(vm);
            }
        }
    }

    fn apply_app_icon(&mut self, icon_id: &str, persist: bool) {
        let Some(entry) = self.icon_catalog.get(icon_id).cloned() else {
            return;
        };
        if let Some(tray_h) = load_hicon_from_ico(&entry.ico_path, 16) {
            self.tray_icon.set_icon(tray_h);
        }
        let small = load_hicon_from_ico(&entry.ico_path, 16);
        let big = load_hicon_from_ico(&entry.ico_path, 32);
        self.settings.set_window_icon(small, big);
        if let Some(old) = self.settings_icons.0.take() {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
        if let Some(old) = self.settings_icons.1.take() {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
        self.settings_icons = (small, big);
        self.current_app_icon = entry.id;
        if persist {
            save_icon_id(&self.current_app_icon);
        }
        self.sync_settings_view();
    }

    fn open_pet_menu(&mut self, pet_id: u64, x: i32, y: i32) {
        let Some(pet) = self.world.pet(pet_id) else {
            return;
        };
        let toys: Vec<MenuToyItem> = pet
            .species
            .manifest
            .personality
            .toys
            .iter()
            .map(|t| MenuToyItem {
                id: t.id.clone(),
                label: t.label.clone(),
            })
            .collect();
        let current_variant_id = pet.variant_id();
        let variants = self.variant_menu_items();
        let area = self.world.desktop.area_at(x as f32, y as f32);

        self.flyout_menu.show_at(
            x,
            y,
            area,
            pet_id,
            self.world.pets.len(),
            self.world.laser_active,
            self.world.music_enabled,
            &toys,
            &current_variant_id,
            &variants,
        );
    }

    fn handle_platform_event(&mut self, ev: PlatformEvent) -> Result<(), String> {
        match ev {
            PlatformEvent::ToggleLaser => {
                self.world.laser_active = !self.world.laser_active;
            }
            PlatformEvent::ToggleMusic => {
                self.world.music_enabled = !self.world.music_enabled;
            }
            PlatformEvent::DropToy { pet_id, toy_id } => {
                self.world.drop_toy(pet_id, &toy_id);
            }
            PlatformEvent::SwitchPetVariant { pet_id, variant_id } => {
                if self
                    .world
                    .switch_pet_variant(&self.registry, pet_id, &variant_id)
                    .unwrap_or(false)
                {
                    let now = self.now_secs();
                    if let (Some(pet), Some(win), Some(cache)) = (
                        self.world.pet(pet_id),
                        self.pet_windows.get_mut(&pet_id),
                        self.pet_caches.get_mut(&pet_id),
                    ) {
                        cache.last_key = None;
                        let (wx, wy) = pet.window_top_left_at(now);
                        if self.renderer.render_pet(pet, now, cache) {
                            win.upload_bgra(&cache.buffer, wx, wy)?;
                        }
                    }
                    self.sync_settings_view();
                }
            }
            PlatformEvent::SpawnVariant {
                variant_id,
                near_pet_id,
            } => {
                let offset_x = near_pet_id
                    .and_then(|id| self.world.pet(id))
                    .map(|p| p.body.x + p.display_width() as f32 * 0.6);
                let _ = self.spawn_pet(&variant_id, None, offset_x);
                self.sync_settings_view();
            }
            PlatformEvent::RemovePet { pet_id } => {
                if self.world.pets.len() > 1 {
                    self.world.remove_pet(pet_id);
                    self.pet_windows.remove(&pet_id);
                    self.pet_caches.remove(&pet_id);
                    if self.settings_pet_id == Some(pet_id) {
                        self.settings_pet_id = self.world.pets.first().map(|p| p.id);
                    }
                    self.sync_settings_view();
                }
            }
            PlatformEvent::OpenSettings { pet_id } => {
                self.settings_pet_id = Some(pet_id);
                if let Some(vm) = self.build_settings_vm(pet_id) {
                    self.settings.open_with(vm);
                }
            }
            PlatformEvent::SetSizePercent { pet_id, percent } => {
                if let Some(pet) = self.world.pet_mut(pet_id) {
                    pet.set_size_percent(percent);
                }
            }
            PlatformEvent::SetChaseCursor { pet_id, enabled } => {
                if let Some(pet) = self.world.pet_mut(pet_id) {
                    pet.chase_cursor = enabled;
                }
            }
            PlatformEvent::SetEdgeEnabled { pet_id, enabled } => {
                if let Some(pet) = self.world.pet_mut(pet_id) {
                    pet.body.edge_enabled = enabled;
                }
            }
            PlatformEvent::SetEdgeThreshold { pet_id, threshold } => {
                if let Some(pet) = self.world.pet_mut(pet_id) {
                    pet.body.edge_threshold = threshold;
                }
            }
            PlatformEvent::SelectAppIcon { icon_id } => {
                self.apply_app_icon(&icon_id, true);
            }
            PlatformEvent::Quit => {
                self.quit_requested = true;
            }
            PlatformEvent::PetMouseDown { .. }
            | PlatformEvent::PetMouseMove { .. }
            | PlatformEvent::PetMouseUp { .. } => {}
        }
        Ok(())
    }
}

impl Drop for WindowsHost {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.tray_hwnd);
            if let Some(h) = self.settings_icons.0.take() {
                let _ = DestroyIcon(h);
            }
            if let Some(h) = self.settings_icons.1.take() {
                let _ = DestroyIcon(h);
            }
        }
    }
}

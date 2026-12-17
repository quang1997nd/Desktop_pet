import argparse
import ctypes
import math
import time
import tkinter as tk
from tkinter import messagebox, ttk

from PIL import Image, ImageOps, ImageTk

from cat_behavior import AIR_STATES, RUN_SPEED, RUN_STATES, CatBehavior
from cat_play import CatPlay, PlayGroup
from cat_sprites import ASSET_DIR, CatState, list_skins, load_cat_sprites
from desktop_surfaces import WindowsDesktop, use_physical_pixels
from surface_scanner import DEFAULT_EDGE_THRESHOLD, find_ledge_under_pet


DISPLAY_SIZE = (160, 148)
WINDOW_KEY = "#010203"
MIRRORED_STATES = (*AIR_STATES, CatState.LAND)
DESKTOP_SCAN_INTERVAL = 0.25
PHYSICS_INTERVAL = 1 / 60
BASE_ANIMATION_FPS = 8
RUN_FPS_BOOST = 4
LAND_SQUASH_TIME = 0.15
SPRITE_PAD_X = 24
SPRITE_PAD_TOP = 28
DEFAULT_SIZE_PERCENT = 100
SIZE_UPDATE_DELAY_MS = 120
SKIN_SCAN_MS = 1000


class DesktopCat:
    def __init__(self, window, skin_dir=ASSET_DIR, group=None):
        self.window = window
        self.width, self.height = DISPLAY_SIZE
        self.pad_x, self.pad_top = SPRITE_PAD_X, SPRITE_PAD_TOP
        self.canvas_size = self.width + 2 * self.pad_x, self.height + self.pad_top
        self.size_percent = DEFAULT_SIZE_PERCENT
        self.size_timer = None
        self.desktop_reader = WindowsDesktop()
        self.last_scan = 0.0
        self._scan_desktop(time.monotonic())
        self.behavior = CatBehavior(self.desktop, DISPLAY_SIZE, 0)
        self.edge_enabled = tk.BooleanVar(window, value=True)
        self.chase_cursor = tk.BooleanVar(window, value=False)
        self.behavior.edge_scanner = find_ledge_under_pet
        self.animation_state = None
        if skin_dir == ASSET_DIR:
            available = list_skins(ASSET_DIR)
            if not available:
                raise ValueError("Không tìm thấy skin trong assets.")
            skin_dir = available[0]
        loaded_skin = None
        if group:
            loaded_skin = next((cat.skin_sprites for cat in group.cats if cat.skin_source == skin_dir), None)
        self._apply_skin(skin_dir, loaded_skin or load_cat_sprites(DISPLAY_SIZE, skin_dir))
        self.settings = None
        self.skin_paths = []
        self.drag_offset = None
        self.last_tick = time.monotonic()
        self.group = group or PlayGroup()
        if group is None:
            self.group.music_enabled = tk.BooleanVar(window, value=False)
        self.play = CatPlay(self, self.group, self.last_tick)
        self.group.cats.append(self)
        self.press_point = None
        self.poke_region = False
        self.animation_timer = None
        self.physics_timer = None
        self.settings_timer = None
        self.rendered_image = None
        self.sprite_position = None
        self.run_phase = 0.0
        self.window_position = None

        window.overrideredirect(True)
        window.attributes("-topmost", True)
        window.attributes("-transparentcolor", WINDOW_KEY)
        self._position_window()

        canvas = tk.Canvas(window, width=self.canvas_size[0], height=self.canvas_size[1], bg=WINDOW_KEY,
                           borderwidth=0, highlightthickness=0)
        canvas.pack()
        self.canvas = canvas
        self.sprite = canvas.create_image(0, 0, anchor="nw")
        self.menu = tk.Menu(window, tearoff=False)
        self.menu.add_command(label="Laser (Ctrl+Shift+L)", command=self._toggle_laser)
        self.menu.add_command(label="Thả bóng len", command=lambda: self.play.drop("ball"))
        self.menu.add_command(label="Thả cá", command=lambda: self.play.drop("food"))
        self.menu.add_command(label="Thả thêm mèo", command=self._spawn_cat)
        self.menu.add_checkbutton(label="Nghe nhạc", variable=self.group.music_enabled,
                                  command=self._toggle_music)
        self.menu.add_separator()
        self.menu.add_command(label="Cài đặt", command=self._open_settings)
        self.menu.add_command(label="Thoát", command=window.destroy)
        canvas.bind("<ButtonPress-1>", self._start_drag)
        canvas.bind("<B1-Motion>", self._drag)
        canvas.bind("<ButtonRelease-1>", self._stop_drag)
        canvas.bind("<ButtonRelease-3>", self._open_menu)
        canvas.bind("<Motion>", self._stroke)
        window.bind("<Escape>", lambda event: window.destroy())
        window.bind("<Destroy>", self._on_destroy, add="+")
        self._tick_physics()

    def _toggle_laser(self):
        try:
            self.group.laser.toggle()
        except OSError as exc:
            messagebox.showerror("Laser", str(exc), parent=self.window)

    def _toggle_music(self):
        self.group.music = self.group.music_enabled.get()

    def _spawn_cat(self):
        if len(self.group.cats) >= 3:
            return
        window = tk.Toplevel(self.group.cats[0].window)
        window.withdraw()
        try:
            kitten = DesktopCat(window, self.skin_source, self.group)
        except (OSError, ValueError) as exc:
            window.destroy()
            messagebox.showerror("Thả thêm mèo", str(exc), parent=self.window)
            return
        kitten.behavior.start_drag()
        kitten.behavior.drag_to(self.behavior.x + self.width * 0.6, self.behavior.y, self.desktop)
        kitten.behavior.release(self.desktop)
        kitten._position_window()
        window.deiconify()

    def _on_destroy(self, event):
        if event.widget is self.window and self in self.group.cats:
            for timer in (self.animation_timer, self.size_timer, self.settings_timer, self.physics_timer):
                if timer is not None:
                    self.window.after_cancel(timer)
            self.group.cats.remove(self)
            if not self.group.cats:
                self.group.laser.off()

    def _apply_skin(self, skin_source, sprites):
        self._set_sprite_frames(sprites)
        activity = CatState.GROOMING if CatState.GROOMING in sprites else CatState.CHASE_TAIL
        old_activity = self.behavior.stationary_activity
        if self.behavior.state == old_activity:
            self.behavior.state = activity
        if self.animation_state == old_activity:
            self.animation_state = activity
        self.behavior.stationary_activity = activity
        self.skin_source = skin_source
        self.skin_sprites = sprites
        self.frame_index = 0

    def _set_sprite_frames(self, sprites):
        climb_right = max(frame.getbbox()[2] for frame in sprites[CatState.CLIMB_RIGHT])
        size = self.width, self.height
        if size != DISPLAY_SIZE:
            sprites = {
                state: tuple(frame.resize(size, Image.Resampling.NEAREST) for frame in frames)
                for state, frames in sprites.items()
            }
        sources = {(state, False): frames for state, frames in sprites.items()}
        if CatState.GROOMING not in sprites:
            sources[CatState.FALL_DOWN, False] = sprites[CatState.FALL_DOWN][:len(sprites[CatState.LAND])]
        sources.update({
            (state, True): tuple(ImageOps.mirror(frame) for frame in sources[state, False])
            for state in (*MIRRORED_STATES, CatState.IDLE, CatState.SLEEP)
        })
        self.frames = {
            key: tuple(ImageTk.PhotoImage(frame, master=self.window) for frame in frames)
            for key, frames in sources.items()
        }
        self.sprites = sources
        self.behavior.climb_reach = (climb_right / DISPLAY_SIZE[0] - 0.5) * self.width
        self.render_key = None

    def _open_settings(self):
        if self.settings is None:
            self.settings = tk.Toplevel(self.window)
            self.settings.title("Cài đặt")
            self.settings.protocol("WM_DELETE_WINDOW", self.settings.withdraw)
            panel = ttk.Frame(self.settings, padding=16)
            panel.pack(fill="both", expand=True)
            ttk.Label(panel, text="Skin mèo").pack(anchor="w")
            self.skin_list = ttk.Combobox(panel, width=36, state="readonly")
            self.skin_list.pack(fill="x", pady=(4, 0))
            self.skin_list.bind("<<ComboboxSelected>>", self._select_skin)
            size_slider = tk.Scale(
                panel, from_=50, to=200, resolution=5, orient="horizontal",
                label="Kích thước mèo (%)", command=self._queue_resize,
            )
            size_slider.set(self.size_percent)
            size_slider.pack(fill="x", pady=(8, 0))
            ttk.Checkbutton(panel, text="Đuổi chuột", variable=self.chase_cursor).pack(anchor="w", pady=(12, 0))
            ttk.Checkbutton(
                panel, text="Bắt dính vào khung UI & dải màu (Ô chat, nút bấm...)",
                variable=self.edge_enabled, command=self._toggle_edge_capture,
            ).pack(anchor="w", pady=(12, 0))
            threshold = tk.Scale(
                panel, from_=15, to=60, orient="horizontal",
                label="Độ nhạy bắt dính (Edge Threshold)", command=self._set_edge_threshold,
            )
            threshold.set(DEFAULT_EDGE_THRESHOLD)
            threshold.pack(fill="x", pady=(4, 0))
            self.settings_timer = self.window.after(SKIN_SCAN_MS, self._poll_skin_list)
        self._refresh_skin_list(force=True)
        self.settings.deiconify()
        self.settings.lift()

    def _poll_skin_list(self):
        if self.settings.winfo_viewable():
            self._refresh_skin_list()
        self.settings_timer = self.window.after(SKIN_SCAN_MS, self._poll_skin_list)

    def _refresh_skin_list(self, *, force=False):
        skin_paths = list_skins(ASSET_DIR)
        if not force and skin_paths == self.skin_paths:
            return
        self.skin_paths = skin_paths
        self.skin_list.configure(values=[path.name for path in skin_paths])
        if self.skin_source in skin_paths:
            self.skin_list.current(skin_paths.index(self.skin_source))
        else:
            self.skin_list.set("")

    def _select_skin(self, _event):
        index = self.skin_list.current()
        if index == -1:
            return
        skin_source = self.skin_paths[index]
        if skin_source == self.skin_source:
            return
        try:
            self._apply_skin(skin_source, load_cat_sprites(DISPLAY_SIZE, skin_source))
        except (OSError, ValueError) as exc:
            self._refresh_skin_list(force=True)
            messagebox.showerror("Cài đặt", f"Không thể nạp skin.\n\n{exc}", parent=self.settings)

    def _queue_resize(self, value):
        if self.size_timer is not None:
            self.window.after_cancel(self.size_timer)
        self.size_timer = self.window.after(SIZE_UPDATE_DELAY_MS, self._resize_pet, int(float(value)))

    def _resize_pet(self, percent):
        self.size_timer = None
        if percent == self.size_percent:
            return

        self.size_percent = percent
        scale = percent / DEFAULT_SIZE_PERCENT
        self.width, self.height = (round(dimension * scale) for dimension in DISPLAY_SIZE)
        self.pad_x = round(SPRITE_PAD_X * scale)
        self.pad_top = round(SPRITE_PAD_TOP * scale)
        self.canvas_size = self.width + 2 * self.pad_x, self.height + self.pad_top
        self.behavior.half_width = self.width / 2
        self.behavior.display_height = float(self.height)
        self._set_sprite_frames(self.skin_sprites)
        self.canvas.configure(width=self.canvas_size[0], height=self.canvas_size[1])
        self.window_position = None
        self._position_window()
        self._render_sprite()

    def _position_window(self):
        position = (
            round(self.behavior.x - self.canvas_size[0] / 2),
            round(self.behavior.y - self.canvas_size[1]) - self.behavior.edge_window_lift,
        )
        if position != self.window_position:
            self.window_position = position
            self.window.geometry(f"{self.canvas_size[0]}x{self.canvas_size[1]}+{position[0]}+{position[1]}")

    def _toggle_edge_capture(self):
        self.behavior.edge_scanner = find_ledge_under_pet if self.edge_enabled.get() else None
        self._position_window()

    def _set_edge_threshold(self, value):
        self.behavior.edge_threshold = int(float(value))

    def _scan_desktop(self, now):
        self.desktop = self.desktop_reader.snapshot(self.window.winfo_screenwidth(), self.window.winfo_screenheight())
        self.last_scan = now

    def _start_drag(self, event):
        if self.play.resting:
            self.play.dismiss_break()
            return
        self.window.focus_set()
        self.press_point = event.x_root, event.y_root
        self.poke_region = self.play.body_region(event) == "poke"

    def _stroke(self, event):
        if self.press_point is None and not self.play.resting:
            self.play.stroke(event, time.monotonic())

    def _drag(self, event):
        if self.drag_offset is None:
            if self.press_point is None or math.dist(self.press_point, (event.x_root, event.y_root)) < 4:
                return
            self.drag_offset = self.press_point[0] - self.behavior.x, self.press_point[1] - self.behavior.y
            self.behavior.start_drag()
        offset_x, offset_y = self.drag_offset
        self.behavior.drag_to(event.x_root - offset_x, event.y_root - offset_y, self.desktop)
        self._position_window()

    def _stop_drag(self, event):
        if self.drag_offset is not None:
            self.drag_offset = None
            self.behavior.release(self.desktop)
            self._position_window()
        elif self.press_point is not None and self.poke_region:
            self.play.poke(time.monotonic(), event.x_root)
        self.press_point = None

    def _open_menu(self, event):
        self.menu.entryconfigure("Thả thêm mèo", state="normal" if len(self.group.cats) < 3 else "disabled")
        try:
            self.menu.tk_popup(event.x_root, event.y_root)
        finally:
            self.menu.grab_release()

    def _tick_physics(self):
        now = time.monotonic()
        elapsed = min(now - self.last_tick, 0.05)
        self.last_tick = now
        if now - self.last_scan >= DESKTOP_SCAN_INTERVAL:
            self._scan_desktop(now)
        pointer = self.window.winfo_pointerxy()
        if self is self.group.cats[0]:
            self.group.tick(now)
        self.behavior.cursor = pointer if self.chase_cursor.get() else None
        if not self.play.update(now, elapsed, pointer):
            self.behavior.step(elapsed, self.desktop)
        self.play.visuals(now)
        self._position_window()

        state = self.behavior.state
        if state in RUN_STATES:
            self.run_phase = (self.run_phase + math.tau * 4 * self._run_speed_ratio() * elapsed) % math.tau
        else:
            self.run_phase = 0.0
        if state != self.animation_state:
            self.animation_state = state
            self.frame_index = 0
            if self.animation_timer is not None:
                self.window.after_cancel(self.animation_timer)
            self._schedule_animation()
        self._render_sprite()
        remaining = PHYSICS_INTERVAL - (time.monotonic() - now)
        self.physics_timer = self.window.after(max(1, round(remaining * 1000)), self._tick_physics)

    def _run_speed_ratio(self):
        return min(1.0, abs(self.behavior.vx) / RUN_SPEED)

    def _schedule_animation(self):
        fps = BASE_ANIMATION_FPS
        if self.animation_state in RUN_STATES:
            fps += RUN_FPS_BOOST * self._run_speed_ratio()
        elif self.animation_state == CatState.LAND and len(self.frames[CatState.LAND, False]) > 2:
            fps += RUN_FPS_BOOST
        self.animation_timer = self.window.after(round(1000 / fps), self._tick_animation)

    def _tick_animation(self):
        state = self.animation_state
        count = len(self.frames[state, False])
        if state in (CatState.JUMP_UP, CatState.LAND):
            self.frame_index = min(self.frame_index + 1, count - 1)
        else:
            self.frame_index = (self.frame_index + 1) % count
        self._render_sprite()
        self._schedule_animation()

    def frame_key(self, state):
        social_pose = self.play.partner is not None and state in (CatState.IDLE, CatState.SLEEP)
        return state, self.behavior.direction < 0 and (state in MIRRORED_STATES or social_pose)

    def _render_sprite(self):
        state = self.animation_state
        direction = self.behavior.direction
        frames_key = self.frame_key(state)
        scale_x, scale_y, lean = 1.0, 1.0, 0.0
        if state == CatState.JUMP_UP:
            scale_x, scale_y, lean = 0.9, 1.15, 0.1 * direction
        elif state == CatState.LAND and self.behavior.landed_from_fall:
            progress = min(1.0, self.behavior.age / LAND_SQUASH_TIME)
            squash = 0.2 * (1.0 - progress) ** 2
            scale_x, scale_y = 1.0 + squash, 1.0 - squash
        elif self.group.music and self.play.controlled and state == CatState.IDLE and not self.play.resting:
            scale_y = 1 - round((1 + math.cos(self.last_tick * math.tau * 2)) * 3) / 100

        pose = scale_x, scale_y, lean
        render_key = frames_key, self.frame_index, pose
        transformed = pose != (1.0, 1.0, 0.0)
        if render_key != self.render_key:
            if transformed:
                source = self.sprites[frames_key][self.frame_index]
                frame = self._transform_sprite(source, scale_x, scale_y, lean)
                self.rendered_image = ImageTk.PhotoImage(frame, master=self.window)
            else:
                self.rendered_image = self.frames[frames_key][self.frame_index]
            self.canvas.itemconfigure(self.sprite, image=self.rendered_image)
            self.render_key = render_key

        position = (0, 0) if transformed else (self.pad_x, self.pad_top)
        if state in RUN_STATES:
            bob = 1.5 * (1.0 - math.cos(self.run_phase)) * self._run_speed_ratio()
            position = position[0], position[1] - round(bob)
        if self.last_tick < self.play.pounce_until:
            phase = min(1.0, (self.play.pounce_until - self.last_tick) / 0.65)
            position = position[0], position[1] - round(self.pad_top * 0.8 * math.sin(math.pi * phase))
        if position != self.sprite_position:
            self.canvas.coords(self.sprite, *position)
            self.sprite_position = position

    def _transform_sprite(self, source, scale_x, scale_y, lean):
        # Inverse affine transform around the center of the feet.
        center_x = self.width / 2
        foot_y = self.height + self.pad_top
        return source.transform(
            self.canvas_size,
            Image.Transform.AFFINE,
            (
                1 / scale_x, lean / scale_x,
                center_x - (self.pad_x + center_x + lean * foot_y) / scale_x,
                0, 1 / scale_y, self.height - foot_y / scale_y,
            ),
            resample=Image.Resampling.NEAREST,
        )


def main():
    parser = argparse.ArgumentParser(description="Mèo pixel trên desktop Windows")
    parser.add_argument("--skin", help="Tên thư mục skin hoặc tệp master sheet trong assets")
    args = parser.parse_args()
    skin_dir = ASSET_DIR / args.skin if args.skin else ASSET_DIR

    use_physical_pixels()
    window = tk.Tk()
    window.withdraw()
    window.title("Mèo pixel")
    try:
        DesktopCat(window, skin_dir)
    except (OSError, ValueError) as exc:
        messagebox.showerror("Mèo pixel", f"Không thể tải sprite sheet.\n\n{exc}", parent=window)
        window.destroy()
        return
    window.deiconify()
    # Keep Windows timer granularity below the Tk physics interval.
    winmm = ctypes.windll.winmm
    period_set = winmm.timeBeginPeriod(1) == 0
    try:
        window.mainloop()
    finally:
        if period_set:
            winmm.timeEndPeriod(1)


if __name__ == "__main__":
    main()

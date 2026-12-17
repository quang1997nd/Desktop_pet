import argparse
import time
import tkinter as tk
from tkinter import messagebox

from PIL import ImageOps, ImageTk

from cat_behavior import AIR_STATES, LAND_TIME, CatBehavior
from cat_sprites import ASSET_DIR, CatState, load_cat_sprites
from desktop_surfaces import WindowsDesktop, use_physical_pixels


DISPLAY_SIZE = (160, 148)
WINDOW_KEY = "#010203"
FRAME_INTERVAL = {
    CatState.RUN_RIGHT: 0.12,
    CatState.RUN_LEFT: 0.12,
    CatState.IDLE: 0.38,
    CatState.SLEEP: 0.55,
    CatState.DRAGGED: 0.16,
    CatState.JUMP_UP: 0.12,
    CatState.FALL_DOWN: 0.14,
    CatState.LAND: LAND_TIME / 2,
    CatState.CHASE_TAIL: 0.14,
    CatState.CLIMB_RIGHT: 0.14,
    CatState.CLIMB_LEFT: 0.14,
}
MIRRORED_STATES = (*AIR_STATES, CatState.LAND)
DESKTOP_SCAN_INTERVAL = 0.25


class DesktopCat:
    def __init__(self, window, skin_dir=ASSET_DIR):
        self.window = window
        self.width, self.height = DISPLAY_SIZE
        sprites = load_cat_sprites(DISPLAY_SIZE, skin_dir)
        climb_reach = max(frame.getbbox()[2] for frame in sprites[CatState.CLIMB_RIGHT]) - self.width / 2
        sprites[CatState.FALL_DOWN] = sprites[CatState.FALL_DOWN][:2]
        self.frames = {
            state: tuple(ImageTk.PhotoImage(frame, master=window) for frame in frames)
            for state, frames in sprites.items()
        }
        self.mirrored_frames = {
            state: tuple(ImageTk.PhotoImage(ImageOps.mirror(frame), master=window) for frame in sprites[state])
            for state in MIRRORED_STATES
        }
        self.desktop_reader = WindowsDesktop()
        self.last_scan = 0.0
        self._scan_desktop(time.monotonic())
        self.behavior = CatBehavior(self.desktop, DISPLAY_SIZE, climb_reach)
        self.drag_offset = None
        self.last_tick = time.monotonic()
        self.current_frame = None
        self.window_position = None

        window.overrideredirect(True)
        window.attributes("-topmost", True)
        window.attributes("-transparentcolor", WINDOW_KEY)
        window.geometry(f"{self.width}x{self.height}")
        self._position_window()

        canvas = tk.Canvas(window, width=self.width, height=self.height, bg=WINDOW_KEY,
                           borderwidth=0, highlightthickness=0)
        canvas.pack()
        self.canvas = canvas
        self.sprite = canvas.create_image(0, 0, anchor="nw")
        self.menu = tk.Menu(window, tearoff=False)
        self.menu.add_command(label="Thoát", command=window.destroy)
        canvas.bind("<ButtonPress-1>", self._start_drag)
        canvas.bind("<B1-Motion>", self._drag)
        canvas.bind("<ButtonRelease-1>", self._stop_drag)
        canvas.bind("<ButtonRelease-3>", self._open_menu)
        window.bind("<Escape>", lambda event: window.destroy())
        self._tick()

    def _position_window(self):
        position = round(self.behavior.x - self.width / 2), round(self.behavior.y - self.height)
        if position != self.window_position:
            self.window_position = position
            self.window.geometry(f"+{position[0]}+{position[1]}")

    def _scan_desktop(self, now):
        self.desktop = self.desktop_reader.snapshot(self.window.winfo_screenwidth(), self.window.winfo_screenheight())
        self.last_scan = now

    def _start_drag(self, event):
        self.window.focus_set()
        self.drag_offset = event.x_root - self.behavior.x, event.y_root - self.behavior.y
        self.behavior.start_drag()

    def _drag(self, event):
        if self.drag_offset is None:
            return
        offset_x, offset_y = self.drag_offset
        self.behavior.drag_to(event.x_root - offset_x, event.y_root - offset_y, self.desktop)
        self._position_window()

    def _stop_drag(self, event):
        if self.drag_offset is not None:
            self.drag_offset = None
            self.behavior.release(self.desktop)

    def _open_menu(self, event):
        try:
            self.menu.tk_popup(event.x_root, event.y_root)
        finally:
            self.menu.grab_release()

    def _tick(self):
        now = time.monotonic()
        elapsed = min(now - self.last_tick, 0.05)
        self.last_tick = now
        if now - self.last_scan >= DESKTOP_SCAN_INTERVAL:
            self._scan_desktop(now)
        self.behavior.step(elapsed, self.desktop)
        self._position_window()

        state = self.behavior.state
        mirror = state in self.mirrored_frames and self.behavior.direction < 0
        frames = self.mirrored_frames[state] if mirror else self.frames[state]
        index = int(self.behavior.age / FRAME_INTERVAL[state])
        if state in (CatState.JUMP_UP, CatState.LAND):
            index = min(index, len(frames) - 1)
        else:
            index %= len(frames)
        frame = frames[index]
        if self.current_frame is not frame:
            self.canvas.itemconfigure(self.sprite, image=frame)
            self.current_frame = frame
        self.window.after(16, self._tick)


def main():
    parser = argparse.ArgumentParser(description="Mèo pixel trên desktop Windows")
    parser.add_argument("--skin", help="Tên thư mục skin trong assets")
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
    window.mainloop()


if __name__ == "__main__":
    main()

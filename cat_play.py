import atexit
import ctypes
import io
import math
import random
import struct
import tempfile
import threading
import tkinter as tk
import wave
import winsound
from collections import deque
from functools import lru_cache
from pathlib import Path

import numpy as np

from cat_behavior import CLIMB_STATES, RUN_SPEED, RUN_STATES, WALK_SPEED, WALK_STATES, clamp
from cat_sprites import CatState


KEY_COLOR = "#010203"
BREAK_SECONDS = 50 * 60
QUIPS = ("Đói rồi sen ơi", "Code bug kìa", "Làm lắm thế", "Tắt máy đi ngủ thôi")
user32 = ctypes.windll.user32


class LastInput(ctypes.Structure):
    _fields_ = [("size", ctypes.c_uint32), ("ticks", ctypes.c_uint32)]


def idle_seconds():
    info = LastInput()
    info.size = ctypes.sizeof(info)
    if user32.GetLastInputInfo(ctypes.byref(info)):
        return ((ctypes.windll.kernel32.GetTickCount() - info.ticks) & 0xffffffff) / 1000
    return 0


class Laser:
    def __init__(self):
        self.active = False
        self.held = False
        atexit.register(self.off)

    def off(self):
        if self.active:
            user32.SystemParametersInfoW(0x57, 0, None, 0)  # SPI_SETCURSORS
            self.active = False

    def toggle(self):
        if self.active:
            self.off()
            return
        # Windows CUR with a BGRA bitmap, centered hotspot and transparent mask.
        pixels = bytearray()
        mask = bytearray(32 * 4)
        for y in range(32):
            for x in range(32):
                radius = math.hypot(x - 16, 31 - y - 16)
                if radius > 7:
                    mask[y * 4 + x // 8] |= 128 >> (x % 8)
                    pixels.extend((0, 0, 0, 0))
                else:
                    core = 220 if radius < 2 else 40
                    pixels.extend((core, core, 255, 255 if radius < 5 else 125))
        bitmap = struct.pack("<IiiHHIIiiII", 40, 32, 64, 1, 32, 0, len(pixels), 0, 0, 0, 0) + pixels + mask
        entry = struct.pack("<HHHBBBBHHII", 0, 2, 1, 32, 32, 0, 0, 16, 16, len(bitmap), 22)
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "laser.cur"
            path.write_bytes(entry + bitmap)
            user32.LoadImageW.restype = ctypes.c_void_p
            for cursor_id in (32512, 32513, 32649):
                handle = user32.LoadImageW(None, str(path), 2, 32, 32, 0x10)
                if not handle or not user32.SetSystemCursor(ctypes.c_void_p(handle), cursor_id):
                    if handle:
                        user32.DestroyCursor(ctypes.c_void_p(handle))
                    self.off()
                    raise OSError("Windows không thể bật con trỏ laser.")
                self.active = True

    def poll(self, toggle):
        chord = all(user32.GetAsyncKeyState(key) & 0x8000 for key in (0x11, 0x10, 0x4c))
        if chord and not self.held:
            self.held = True
            toggle()
        self.held = chord


@lru_cache(maxsize=1)
def purr_wav():
    rate = 22050
    t = np.arange(rate) / rate
    pulse = (0.5 + 0.5 * np.sin(2 * np.pi * 26 * t)) ** 3
    signal = pulse * (np.sin(2 * np.pi * 91 * t) + 0.3 * np.sin(2 * np.pi * 182 * t))
    samples = (signal * np.sin(np.pi * t) ** 2 * 4500).astype("<i2")
    buf = io.BytesIO()
    with wave.open(buf, "wb") as wav:
        wav.setparams((1, 2, rate, len(t), "NONE", ""))
        wav.writeframes(samples.tobytes())
    return buf.getvalue()


def purr():
    try:
        winsound.PlaySound(purr_wav(), winsound.SND_MEMORY)
    except RuntimeError:
        pass  # Audio output may be unavailable.


class Overlay:
    """A small, mouse-transparent window in desktop coordinates."""

    def __init__(self, owner, text, color, *, bubble=False):
        self.window = tk.Toplevel(owner, takefocus=False)
        self.window.withdraw()
        self.window.overrideredirect(True)
        self.window.attributes("-topmost", True)
        self.window.attributes("-transparentcolor", KEY_COLOR)
        tk.Label(self.window, text=text, fg=color, bg="#fff2d6" if bubble else KEY_COLOR,
                 font=("Consolas" if bubble else "Segoe UI Symbol", 11 if bubble else 19, "bold"),
                 padx=4, pady=2, relief="solid" if bubble else "flat", bd=int(bubble)).pack()
        self.window.update_idletasks()
        hwnd = ctypes.c_void_p(int(self.window.wm_frame(), 0))
        style = user32.GetWindowLongW(hwnd, -20)
        user32.SetWindowLongW(hwnd, -20, style | 0x20 | 0x80000 | 0x08000000)
        self.width = self.window.winfo_reqwidth()
        self.height = self.window.winfo_reqheight()

    def show(self, x, y):
        self.window.geometry(f"+{round(x - self.width / 2)}+{round(y - self.height)}")
        if self.window.state() == "withdrawn":
            self.window.deiconify()

    def close(self):
        self.window.destroy()


class Toy:
    def __init__(self, pet, kind):
        self.kind = kind
        b = pet.behavior
        left, top, right, floor = pet.desktop.area_at(b.x, b.y)
        self.x = clamp(b.x + b.direction * 140, left + 18, right - 18)
        self.y = max(top + 30, min(floor - 90, b.y - 60))
        self.vx = 65 * b.direction if kind == "ball" else 0
        self.vy = 0
        self.next_kick = 0
        self.view = Overlay(pet.window, "🧶" if kind == "ball" else "🐟", "#ed9058")
        self.view.show(self.x, self.y)

    def update(self, desktop, dt):
        left, _, right, floor = desktop.area_at(self.x, self.y)
        self.vy += 880 * dt
        self.x += self.vx * dt
        self.y += self.vy * dt
        if self.x < left + 16 or self.x > right - 16:
            self.x = clamp(self.x, left + 16, right - 16)
            self.vx *= -0.85
        if self.y >= floor:
            self.y = floor
            self.vy = -self.vy * 0.62 if self.kind == "ball" and self.vy > 55 else 0
            self.vx *= math.exp(-1.8 * dt)
        self.view.show(self.x, self.y)


class PlayGroup:
    def __init__(self):
        self.cats = []
        self.laser = Laser()
        self.music = False
        self.work_time = 0.0
        self.last_tick = None
        self.idle = 0.0
        self.next_idle_poll = 0

    def tick(self, now):
        self.laser.poll(self.cats[0]._toggle_laser)
        if now >= self.next_idle_poll:
            self.idle = idle_seconds()
            self.next_idle_poll = now + 1
        if self.last_tick is not None and self.idle < 60 and not self.cats[0].play.resting:
            self.work_time += min(1, now - self.last_tick)
        self.last_tick = now
        if self.work_time >= BREAK_SECONDS:
            self.work_time = 0
            play = self.cats[0].play
            play.resting = True
            play.say("Uống ngụm nước / Đứng dậy vươn vai đi sen", now, math.inf)


class CatPlay:
    def __init__(self, pet, group, now):
        self.pet = pet
        self.group = group
        self.toy = None
        self.eating_until = 0
        self.effects = []
        self.bubble = None
        self.resting = self.controlled = False
        self.flee_until = self.pounce_until = self.purr_after = 0
        self.next_trail = self.next_note = 0
        self.next_quip = now + random.uniform(65, 135)
        self.next_prank = now + random.uniform(90, 180)
        self.prank_target = None
        self.social_after = now + 4
        self.partner = None
        self.social_until = 0
        self.stroke_x = None
        self.stroke_direction = 0
        self.strokes = deque(maxlen=3)
        self.pokes = deque(maxlen=3)

    def say(self, text, now, duration=3):
        if self.bubble:
            self.bubble[0].close()
        color = "#b92b48" if text in ("♥", "💢") else "#38261f"
        self.bubble = Overlay(self.pet.window, text, color, bubble=True), now + duration

    def mark(self, text, color, x, y, now, duration, rise=0):
        view = Overlay(self.pet.window, text, color)
        view.show(x, y)
        self.effects.append((view, x, y, now, duration, rise))

    def visuals(self, now):
        p, b = self.pet, self.pet.behavior
        if self.bubble:
            view, end = self.bubble
            if now >= end:
                view.close()
                self.bubble = None
            else:
                left, top, right, _ = p.desktop.area_at(b.x, b.y)
                view.show(clamp(b.x, left + view.width/2, right - view.width/2),
                          max(top + view.height, b.y - p.height * 0.85))
        for item in self.effects[:]:
            view, x, y, start, duration, rise = item
            age = (now - start) / duration
            if age >= 1:
                view.close()
                self.effects.remove(item)
            else:
                view.window.attributes("-alpha", 0.8 * (1 - age))
                if rise:
                    view.show(x, y - rise * age)
        climbing = b.state in CLIMB_STATES
        if now >= self.next_trail and (climbing or (b.state in RUN_STATES and abs(b.vx) > RUN_SPEED * 0.8)):
            self.mark("///" if climbing else "🐾", "#b69e94", b.x, b.y, now, random.uniform(3, 5))
            self.next_trail = now + random.uniform(1.1, 2.4)

    def drop(self, kind):
        if self.toy:
            self.toy.view.close()
        self.toy = Toy(self.pet, kind)
        self.eating_until = 0

    def body_region(self, event):
        p = self.pet
        state = p.animation_state
        key = p.frame_key(state)
        frame = p.sprites[key][p.frame_index]
        l, t, r, b = frame.getbbox()
        x = (event.x - p.pad_x - l) / max(1, r-l)
        y = (event.y - p.pad_top - t) / max(1, b-t)
        if not (0 <= x <= 1 and 0 <= y <= 1):
            return ""
        if key[1] or state in (CatState.RUN_LEFT, CatState.WALK_LEFT, CatState.CLIMB_LEFT):
            x = 1-x
        if x < 0.25 or y > 0.60:
            return "poke"
        return "back" if x < 0.83 else ""

    def stroke(self, event, now):
        if self.body_region(event) != "back":
            self.stroke_x = None
            return
        if self.stroke_x is None:
            self.stroke_x = event.x_root
            return
        dx = event.x_root - self.stroke_x
        if abs(dx) < max(3, self.pet.width * 0.045):
            return
        self.stroke_x = event.x_root
        direction = 1 if dx > 0 else -1
        if direction != self.stroke_direction:
            self.stroke_direction = direction
            self.strokes.append(now)
        if len(self.strokes) == 3 and now-self.strokes[0] < 1.6 and now >= self.purr_after:
            self.say("♥", now)
            threading.Thread(target=purr, daemon=True).start()
            self.purr_after = now + 2
            self.strokes.clear()

    def poke(self, now, mouse_x):
        self.pokes.append(now)
        if len(self.pokes) == 3 and now-self.pokes[0] < 1:
            self.flee_until = now + 2.2
            self.flee_direction = 1 if mouse_x < self.pet.behavior.x else -1
            self.pokes.clear()
            self.say("💢", now)

    def move(self, target, dt, speed=RUN_SPEED, pose=CatState.IDLE):
        p, b = self.pet, self.pet.behavior
        left, top, right, bottom = p.desktop.area_at(*target)
        x = clamp(target[0], left + p.width/2, right - p.width/2)
        y = clamp(target[1], top + p.height, bottom)
        dx, dy = x - b.x, y - b.y
        distance = math.hypot(dx, dy)
        ratio = min(1, speed * dt / distance) if distance else 0
        b.x += dx * ratio
        b.y += dy * ratio
        b.vx = dx * ratio / dt if dt else 0
        b.vy = 0
        if abs(dx) > 2:
            b._face(1 if dx > 0 else -1)
        if distance > 4:
            states = WALK_STATES if speed <= WALK_SPEED else RUN_STATES
            pose = states[b.direction > 0]
        if b.state != pose:
            b._enter(pose)
        b.age += dt
        b.support = None
        b.virtual_support = False
        b.run_up_target = None
        self.controlled = True
        return distance < max(5, speed * dt)

    def social(self, now, dt):
        p, b = self.pet, self.pet.behavior
        if self.partner and (self.partner not in self.group.cats or now >= self.social_until):
            self.partner = None
        if not self.partner and now >= self.social_after:
            for other in self.group.cats:
                q = other.play
                if other is p or q.controlled or q.partner or now < q.social_after or other.drag_offset:
                    continue
                if math.hypot(other.behavior.x-b.x, other.behavior.y-b.y) > p.width * 0.75:
                    continue
                mode = random.choice(("sniff", "sleep", "chase"))
                for play, partner, side in ((self, other, -1), (q, p, 1)):
                    play.partner, play.social_mode, play.side = partner, mode, side
                    play.social_until = now + (7 if mode == "chase" else 4)
                    play.social_after = play.social_until + 16
                    play.meeting = ((b.x+other.behavior.x)/2, (b.y+other.behavior.y)/2)
                break
        if not self.partner:
            return False
        if self.social_mode == "chase":
            if self.side < 0:
                self.move((self.partner.behavior.x, self.partner.behavior.y), dt)
            else:
                left, top, right, bottom = p.desktop.area_at(*self.meeting)
                rx = min(130, (right - left) / 5)
                ry = min(55, (bottom - top) / 8)
                center_x = clamp(self.meeting[0], left + rx, right - rx)
                center_y = clamp(self.meeting[1], top + p.height + ry, bottom - ry)
                phase = 7 - (self.social_until - now)
                self.move((center_x + rx * math.sin(phase), center_y + ry * math.cos(phase)), dt)
        else:
            spacing = p.width * (0.23 if self.social_mode == "sleep" else 0.36 + 0.025*math.cos(now*5))
            arrived = self.move((self.meeting[0]+self.side*spacing,self.meeting[1]), dt, WALK_SPEED,
                                CatState.SLEEP if self.social_mode == "sleep" else CatState.IDLE)
            if arrived:
                b._face(-self.side)
        return True

    def update(self, now, dt, pointer):
        p, b = self.pet, self.pet.behavior
        if self.toy:
            self.toy.update(p.desktop, dt)
        if b.state == CatState.DRAGGED:
            self.controlled = False
            return False
        if self.resting:
            left, top, right, bottom = p.desktop.area_at(b.x,b.y)
            self.move(((left+right)/2, (top+bottom+p.height)/2), dt, RUN_SPEED*2)
            return True
        if now < self.flee_until:
            left, _, right, _ = p.desktop.area_at(b.x,b.y)
            if self.move((right if self.flee_direction > 0 else left,b.y), dt):
                self.flee_direction *= -1
            return True
        if self.group.laser.active:
            # Aim the muzzle at the light and hop on contact.
            x, y = pointer
            if self.move((x, y + p.height * 0.35), dt) and now >= self.pounce_until:
                self.pounce_until = now + 0.65
            return True
        if self.eating_until:
            self.move((b.x,b.y), dt, pose=b.stationary_activity)
            if now >= self.eating_until:
                self.eating_until = 0
                self.say("♥", now)
            return True
        if self.toy:
            toy = self.toy
            self.move((toy.x, toy.y), dt)
            if math.hypot(b.x-toy.x,b.y-toy.y) < p.width*0.36 and now >= toy.next_kick:
                if toy.kind == "food":
                    toy.view.close()
                    self.toy = None
                    self.eating_until = now + 0.9
                else:
                    toy.vx, toy.vy = b.direction * 270, -random.uniform(240, 340)
                    toy.next_kick = now + 0.65
            return True
        if self.group.music:
            self.move((b.x,b.y),dt)
            if now >= self.next_note:
                self.mark("♪ ♫", "#b686e6", b.x+p.width*0.3, b.y-p.height*0.65, now, 1.4, 35)
                self.next_note = now + 1
            return True
        if self.prank_target and (pointer != self.prank_target or self.group.idle < 8):
            self.prank_target = None
        if now >= self.next_prank and self.group.idle >= 8:
            self.prank_target = pointer
            self.next_prank = now + random.uniform(90,180)
        if self.prank_target:
            if self.move((pointer[0],pointer[1]+p.height*0.3), dt, WALK_SPEED):
                button_down = any(user32.GetAsyncKeyState(key) & 0x8000 for key in (1, 2, 4))
                if not button_down and p.window.winfo_pointerxy() == pointer and self.group.idle >= 8:
                    left, _, right, _ = p.desktop.area_at(*pointer)
                    shift = 32 if pointer[0]+32 < right else -32
                    user32.SetCursorPos(int(clamp(pointer[0]+shift,left,right-1)),pointer[1])
                    self.pounce_until = now + 0.65
                self.prank_target = None
            return True
        if now >= self.next_quip:
            self.say(random.choice(QUIPS), now)
            self.next_quip = now + random.uniform(75,180)
        if self.social(now,dt):
            return True
        if self.controlled:
            self.controlled = False
            b.release(p.desktop)
        return False

    def dismiss_break(self):
        self.resting = False
        if self.bubble:
            self.bubble[0].close()
            self.bubble = None


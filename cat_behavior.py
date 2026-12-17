import math
import random

from cat_sprites import CatState


RUN_SPEED = 150
DROP_SPEED = 175
GRAVITY = 1100
JUMP_SPEED = 780
MAX_JUMP_DISTANCE = 250
MAX_JUMP_SPEED_X = 360
RUN_UP_TIME = 0.24
FOOT_MARGIN = 22
LAND_TIME = 0.28
TAIL_CHANCE = 0.15
CLIMB_CHANCE = 0.45
CLIMB_SPEED = 155
MANTLE_SPEED = 240
RUN_STATES = (CatState.RUN_LEFT, CatState.RUN_RIGHT)
AIR_STATES = (CatState.JUMP_UP, CatState.FALL_DOWN)
CLIMB_STATES = (CatState.CLIMB_LEFT, CatState.CLIMB_RIGHT)


def clamp(value, low, high):
    return min(high, max(low, value))


def ledge_limits(platform):
    margin = min(FOOT_MARGIN, (platform.right - platform.left) / 2)
    return platform.left + margin, platform.right - margin


class CatBehavior:
    """Track the cat by the center of its feet in desktop coordinates."""

    def __init__(self, desktop, display_size, climb_reach, rng=None):
        self.rng = rng if rng is not None else random.Random()
        self.half_width = display_size[0] / 2
        self.min_y = display_size[1]
        self.climb_reach = climb_reach
        self.x, self.y = desktop.width / 2, desktop.floor.top
        self.support = desktop.floor
        self.direction = 1
        self.vx = self.vy = 0.0
        self.air_delay = 0.0
        self.ignored_wall = None
        self.run_up_target = None
        self.climb_wall = None
        self.climb_ledge = None
        self.mantling = False
        self._enter(CatState.IDLE, 1.2)

    def _enter(self, state, duration=0.0):
        self.state, self.age, self.duration = state, 0.0, duration

    def _walk(self):
        self.run_up_target = None
        self._enter(RUN_STATES[self.direction > 0], self.rng.uniform(2.0, 3.5))

    def start_drag(self):
        self.support = None
        self.run_up_target = None
        self.vx = self.vy = 0.0
        self._enter(CatState.DRAGGED)

    def drag_to(self, x, y, desktop):
        padding = min(self.half_width, desktop.width / 2)
        self.x = clamp(x, padding, desktop.width - padding)
        self.y = clamp(y, self.min_y, desktop.floor.top)

    def release(self, desktop):
        for platform in sorted(desktop.platforms, key=lambda item: item.top):
            if (platform.top >= self.min_y and abs(platform.top - self.y) <= 3
                    and platform.left <= self.x <= platform.right):
                self._land(platform, self.x)
                return
        self._fly(0, 25)

    def step(self, elapsed, desktop):
        self.age += elapsed
        if self.state == CatState.DRAGGED:
            return
        if self.state in AIR_STATES:
            self._step_air(elapsed, desktop)
        elif self.state in CLIMB_STATES:
            self._step_climb(elapsed, desktop)
        else:
            self._step_ground(elapsed, desktop)

    def _step_ground(self, elapsed, desktop):
        platform = desktop.get(self.support.handle)
        if platform is None or platform.top < self.min_y:
            self._fly(0, 25)
            return

        low, high = ledge_limits(platform)
        self.x = clamp(self.x + platform.left - self.support.left, low, high)
        self.y = platform.top
        self.support = platform

        if self.state in RUN_STATES:
            self._step_run(elapsed, desktop, low, high)
        elif self.age >= self.duration:
            if self.state == CatState.CHASE_TAIL and self.rng.random() < 0.5:
                self._enter(CatState.IDLE, 1.4)
            else:
                self._walk()

    def _step_run(self, elapsed, desktop, low, high):
        next_x = self.x + self.direction * RUN_SPEED * elapsed
        self.x = clamp(next_x, low, high)
        if self.run_up_target is not None:
            if self.age < self.duration:
                return
            target = desktop.get(self.run_up_target)
            self.run_up_target = None
            plan = self._jump_plan(target)
            if plan is not None:
                speed, delay = plan
                self._fly(speed, -JUMP_SPEED, delay=delay)
            else:
                self._walk()
            return

        if next_x <= low or next_x >= high:
            if self.support.handle and self.rng.random() < 0.5:
                self._fly(self.direction * DROP_SPEED, 35, ignore=self.support.handle)
            else:
                self.direction *= -1
                self.state = RUN_STATES[self.direction > 0]
            return
        if self.age < self.duration:
            return
        if self.rng.random() < TAIL_CHANCE:
            self._enter(CatState.CHASE_TAIL, self.rng.uniform(3.0, 5.0))
            return

        targets = [platform for platform in desktop.windows if self._jump_plan(platform) is not None]
        if targets:
            target = min(targets, key=lambda item: math.hypot(
                self.x - clamp(self.x, *ledge_limits(item)), self.y - item.top
            ))
            goal = clamp(self.x, *ledge_limits(target))
            if abs(goal - self.x) >= 1:
                self.direction = 1 if goal > self.x else -1
            self.run_up_target = target.handle
            self._enter(RUN_STATES[self.direction > 0], RUN_UP_TIME)
        elif self.rng.random() < 0.2:
            self._fly(self.direction * RUN_SPEED, -0.65 * JUMP_SPEED)
        elif self.rng.random() < 0.2:
            self._enter(CatState.SLEEP, self.rng.uniform(4.0, 7.0))
        else:
            self._walk()

    def _jump_plan(self, target):
        if target is None or not self.min_y <= target.top < self.y:
            return None
        rise = self.y - target.top
        dx = clamp(self.x, *ledge_limits(target)) - self.x
        if math.hypot(dx, rise) >= MAX_JUMP_DISTANCE:
            return None
        # Clear the ledge vertically before moving across its side wall.
        crossing_speed = math.sqrt(JUMP_SPEED ** 2 - 2 * GRAVITY * rise)
        delay = (JUMP_SPEED - crossing_speed) / GRAVITY
        speed = dx / (2 * crossing_speed / GRAVITY)
        if abs(speed) <= MAX_JUMP_SPEED_X:
            return speed, delay
        return None

    def _fly(self, vx, vy, *, ignore=None, delay=0.0):
        self.support = None
        self.run_up_target = None
        self.ignored_wall = ignore
        self.air_delay = delay
        self.vx, self.vy = vx, vy
        if vx:
            self.direction = 1 if vx > 0 else -1
        self._enter(CatState.JUMP_UP if vy < 0 else CatState.FALL_DOWN)

    def _land(self, platform, x):
        self.x = clamp(x, *ledge_limits(platform))
        self.y = platform.top
        self.support = platform
        self.vx = self.vy = 0.0
        self._enter(CatState.LAND, LAND_TIME)

    def _step_air(self, elapsed, desktop):
        if elapsed <= 0:
            return
        movement_time = max(0.0, elapsed - self.air_delay)
        wait_fraction = (elapsed - movement_time) / elapsed
        self.air_delay = max(0.0, self.air_delay - elapsed)
        dx = self.vx * movement_time
        dy = (self.vy + 0.5 * GRAVITY * elapsed) * elapsed
        self.vy += GRAVITY * elapsed
        if self.y + dy < self.min_y:
            dy = self.min_y - self.y
            self.vy = 0.0

        landing = self._landing(desktop, dx, dy, wait_fraction)
        wall = self._wall_contact(desktop, dx, dy, wait_fraction)
        if landing and (not wall or landing[0] <= wall[0]):
            _, platform, x = landing
            self._land(platform, x)
        elif wall:
            _, platform, direction, x, y = wall
            self.x, self.y = x, y
            if self.rng.random() < CLIMB_CHANCE:
                self._catch_wall(desktop, platform, direction)
            else:
                self.direction = -direction
                self.vx *= -0.65
        else:
            self.x += dx
            self.y += dy

        if self.state == CatState.JUMP_UP and self.vy >= 0:
            self._enter(CatState.FALL_DOWN)

    def _landing(self, desktop, dx, dy, wait_fraction):
        if dy <= 0:
            return None
        earliest = None
        for platform in desktop.platforms:
            if platform.top < self.min_y or platform.handle == self.ignored_wall:
                continue
            if not self.y <= platform.top <= self.y + dy:
                continue
            fraction = (platform.top - self.y) / dy
            # Use the x position at contact, including any delay before lateral motion.
            x = self.x
            if dx:
                x += dx * max(0.0, (fraction - wait_fraction) / (1 - wait_fraction))
            if platform.left <= x <= platform.right and (earliest is None or fraction < earliest[0]):
                earliest = fraction, platform, x
        if earliest is None and self.y + dy >= desktop.floor.top:
            earliest = 1.0, desktop.floor, self.x + dx
        return earliest

    def _wall_contact(self, desktop, dx, dy, wait_fraction):
        if not dx:
            return None
        direction = 1 if dx > 0 else -1
        low = min(self.climb_reach, desktop.width / 2)
        high = desktop.width - low
        screen_edge = high if direction > 0 else low
        candidates = [(None, screen_edge)]
        for platform in desktop.windows:
            if platform.handle == self.ignored_wall or platform.top < self.min_y:
                continue
            side = platform.left if direction > 0 else platform.right
            edge = side - direction * self.climb_reach
            if low <= edge <= high:
                candidates.append((platform, edge))

        earliest = None
        for platform, edge in candidates:
            fraction = (edge - self.x) / dx
            if platform is None and (self.x - edge) * direction > 0:
                fraction = 0.0
            if not 0 <= fraction <= 1:
                continue
            fraction = wait_fraction + (1 - wait_fraction) * fraction
            if earliest and fraction >= earliest[0]:
                continue
            y = self.y + fraction * dy
            if platform is None or platform.top + 8 < y < platform.bottom + 68:
                earliest = fraction, platform, direction, edge, y
        return earliest

    def _catch_wall(self, desktop, platform, direction):
        self.climb_wall = platform.handle if platform else None
        ledge = platform
        if ledge is None:
            edge = desktop.width if direction > 0 else 0
            ledge = max(
                (item for item in desktop.windows if self.min_y <= item.top < self.y
                 and (item.right if direction > 0 else item.left) == edge),
                key=lambda item: item.top,
                default=None,
            )
        self.climb_ledge = ledge.handle if ledge else None
        self.mantling = False
        self.vx = self.vy = 0.0
        self._enter(CLIMB_STATES[direction > 0])

    def _step_climb(self, elapsed, desktop):
        direction = 1 if self.state == CatState.CLIMB_RIGHT else -1
        wall = desktop.get(self.climb_wall)
        ledge = desktop.get(self.climb_ledge)
        if self.climb_wall is not None and (wall is None or wall.top < self.min_y):
            self._fly(-direction * RUN_SPEED, 25)
            return
        if not self.mantling:
            if wall:
                edge = wall.left if direction > 0 else wall.right
            else:
                edge = desktop.width if direction > 0 else 0
            attachment_x = edge - direction * self.climb_reach
            if not 0 <= attachment_x <= desktop.width:
                self._fly(-direction * RUN_SPEED, 25)
                return
            self.x = attachment_x
            top = ledge.top if ledge and ledge.top >= self.min_y else self.min_y
            self.y = max(top, self.y - CLIMB_SPEED * elapsed)
            if self.y > top:
                return
            self.mantling = True

        if ledge is None or ledge.top < self.min_y:
            self._fly(-direction * RUN_SPEED, 25)
            return
        low, high = ledge_limits(ledge)
        into_ledge = direction if wall else -direction
        goal = low if into_ledge > 0 else high
        dx = goal - self.x
        distance = MANTLE_SPEED * elapsed
        self.y = ledge.top
        if abs(dx) <= distance:
            self.direction = into_ledge
            self._land(ledge, goal)
        else:
            self.x += math.copysign(distance, dx)

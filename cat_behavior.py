import math
import random
from dataclasses import replace

from cat_sprites import CatState
from surface_scanner import DEFAULT_EDGE_THRESHOLD


RUN_SPEED = 150
WALK_SPEED = RUN_SPEED * 0.38
ZOOM_CHANCE = 0.15
CHASE_DISTANCE = 250
DROP_SPEED = 175
GRAVITY = 1100
JUMP_SPEED = 780
MAX_JUMP_DISTANCE = 250
MAX_JUMP_SPEED_X = 360
RUN_UP_TIME = 0.24
FOOT_MARGIN = 22.0
LAND_TIME = 0.28
SLEEP_IDLE_TIME = 0.75
TURN_COOLDOWN = 0.2
RUN_EASING_TIME = 0.10
LEDGE_BRAKE_DISTANCE = 30.0
MIN_LEDGE_SPEED = 25.0
TAIL_CHANCE = 0.15
CLIMB_CHANCE = 0.45
CLIMB_SPEED = 155
MANTLE_SPEED = 240
RUN_STATES = (CatState.RUN_LEFT, CatState.RUN_RIGHT)
WALK_STATES = (CatState.WALK_LEFT, CatState.WALK_RIGHT)
MOVING_STATES = RUN_STATES + WALK_STATES
AIR_STATES = (CatState.JUMP_UP, CatState.FALL_DOWN)
CLIMB_STATES = (CatState.CLIMB_LEFT, CatState.CLIMB_RIGHT)
EDGE_RECHECK_INTERVAL = 0.1
# Leave the two capture rows at foot level clear of the pet window.
EDGE_WINDOW_LIFT = 2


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
        self.display_height = float(display_size[1])
        self.min_y = desktop.area_at(desktop.floor.left, desktop.floor.top)[1] + self.display_height
        self.climb_reach = climb_reach
        self.x, self.y = (desktop.floor.left + desktop.floor.right) / 2, float(desktop.floor.top)
        self.support = desktop.floor
        self.virtual_support = False
        self.edge_scanner = None
        self.edge_threshold = DEFAULT_EDGE_THRESHOLD
        self.edge_recheck = 0.0
        self.direction = 1
        self.turn_cooldown = 0.0
        self.vx = self.vy = 0.0
        self.air_delay = 0.0
        self.ignored_wall = None
        self.run_up_target = None
        self.climb_wall = None
        self.climb_ledge = None
        self.mantling = False
        self.landed_from_fall = False
        self.stationary_activity = CatState.CHASE_TAIL
        self.cursor = None
        self._enter(CatState.IDLE, 1.2)

    @property
    def edge_window_lift(self):
        if self.edge_scanner is not None and (self.state == CatState.FALL_DOWN or self.virtual_support):
            return EDGE_WINDOW_LIFT
        return 0

    def _enter(self, state, duration=0.0):
        self.state, self.age, self.duration = state, 0.0, duration
        self.pending_sleep = 0.0

    def _walk(self, *, allow_run=True):
        self.run_up_target = None
        states = RUN_STATES if allow_run and self.rng.random() < ZOOM_CHANCE else WALK_STATES
        self._enter(states[self.direction > 0], self.rng.uniform(1.4, 2.0))

    def start_drag(self):
        self.support = None
        self.virtual_support = False
        self.run_up_target = None
        self.vx = self.vy = 0.0
        self._enter(CatState.DRAGGED)

    def drag_to(self, x, y, desktop):
        _, top, _, bottom = desktop.area_at(x, y)
        left, right = desktop.horizontal_span(x, y)
        padding = min(self.half_width, (right - left) / 2)
        self.min_y = top + self.display_height
        self.x = clamp(float(x), left + padding, right - padding)
        self.y = clamp(float(y), self.min_y, float(bottom))

    def release(self, desktop):
        for platform in sorted(desktop.platforms, key=lambda item: item.top):
            if (platform.top >= self.min_y and abs(platform.top - self.y) <= 3
                    and platform.left <= self.x <= platform.right):
                self._land(platform, self.x)
                return
        self._fly(0, 25)

    def step(self, elapsed, desktop):
        self.min_y = desktop.area_at(self.x, self.y)[1] + self.display_height
        self.age += elapsed
        self.turn_cooldown = max(0.0, self.turn_cooldown - elapsed)
        if self.state == CatState.DRAGGED:
            return
        if self.state in AIR_STATES:
            self._step_air(elapsed, desktop)
        elif self.state in CLIMB_STATES:
            self._step_climb(elapsed, desktop)
        else:
            self._step_ground(elapsed, desktop)

    def _step_ground(self, elapsed, desktop):
        if self.virtual_support:
            if not self._check_virtual_support(elapsed, desktop):
                self._fly(self.vx, 25)
                return
            platform = self.support
        elif self.support.handle == 0:
            platform = desktop.floor_at(self.x, self.y)
            for direction, crossed in ((-1, self.x < self.support.left), (1, self.x >= self.support.right)):
                if crossed:
                    platform = desktop.floor_neighbor(self.support, direction) or platform
            if platform.top > self.y:
                self._fly(self.vx, 25)
                return
            self.support = platform
        else:
            platform = desktop.get(self.support.handle)
        if platform is None or platform.top < self.min_y:
            self._fly(0, 25)
            return

        low, high = ledge_limits(platform)
        if platform.handle == 0 and not self.virtual_support:
            neighbor = desktop.floor_neighbor(platform, -1)
            if neighbor:
                low = ledge_limits(neighbor)[0]
            neighbor = desktop.floor_neighbor(platform, 1)
            if neighbor:
                high = ledge_limits(neighbor)[1]
        self.x = clamp(self.x + platform.left - self.support.left, low, high)
        self.y = float(platform.top)
        self.support = platform

        if self.cursor is not None and (self.state != CatState.LAND or self.age >= self.duration):
            self._chase_cursor(elapsed, low, high)
        elif self.state in MOVING_STATES and self.duration == 0:
            self._walk()
        elif self.state in MOVING_STATES:
            self._step_move(elapsed, desktop, low, high)
        else:
            if self.vx:
                self._ease_ground_speed(0.0, elapsed, low, high)
            if self.age < self.duration:
                return
            if self.state == CatState.SLEEP:
                self._enter(CatState.IDLE, SLEEP_IDLE_TIME)
            elif self.pending_sleep:
                self._enter(CatState.SLEEP, self.pending_sleep)
            elif self.state == self.stationary_activity and self.rng.random() < 0.5:
                self._enter(CatState.IDLE, 1.4)
            else:
                self._walk()

    @staticmethod
    def _inside_window(desktop, x, y):
        return any(window.left <= x < window.right and window.top < y < window.bottom
                   for window in desktop.windows)

    def _check_virtual_support(self, elapsed, desktop):
        if self.edge_scanner is None:
            return False
        self.edge_recheck -= elapsed
        if self.edge_recheck > 1e-9:
            return True
        self.edge_recheck += EDGE_RECHECK_INTERVAL
        if not self._inside_window(desktop, self.x, self.y):
            return False
        return self.edge_scanner(
            self.x, self.y - EDGE_WINDOW_LIFT, self.half_width * 2,
            scan_depth=2, threshold=self.edge_threshold,
        ) == self.y

    def _ease_ground_speed(self, target_vx, elapsed, low, high):
        blend = -math.expm1(-elapsed / RUN_EASING_TIME)
        self.vx += (target_vx - self.vx) * blend
        if abs(self.vx) < 0.5 and target_vx == 0:
            self.vx = 0.0
        self.x = clamp(self.x + self.vx * elapsed, low, high)

    def _face(self, direction):
        if direction != self.direction:
            self.direction = direction
            self.turn_cooldown = TURN_COOLDOWN

    def _chase_cursor(self, elapsed, low, high):
        self.run_up_target = None
        self.pending_sleep = 0.0
        mouse_x, mouse_y = self.cursor
        dx = clamp(mouse_x, low, high) - self.x
        direction = 1 if dx > 0 else -1
        if abs(dx) <= 5 or (direction != self.direction and self.turn_cooldown > 0):
            self._ease_ground_speed(0.0, elapsed, low, high)
            if self.state != CatState.IDLE:
                self._enter(CatState.IDLE)
            return

        self._face(direction)
        distance = math.hypot(mouse_x - self.x, mouse_y - self.y)
        states = RUN_STATES if distance > CHASE_DISTANCE else WALK_STATES
        state = states[direction > 0]
        if self.state != state:
            self._enter(state)
        speed = RUN_SPEED if states == RUN_STATES else WALK_SPEED
        self._ease_ground_speed(direction * min(speed, abs(dx) * 4), elapsed, low, high)

    def _step_move(self, elapsed, desktop, low, high):
        states = WALK_STATES if self.state in WALK_STATES else RUN_STATES
        max_speed = WALK_SPEED if states == WALK_STATES else RUN_SPEED
        edge = high if self.direction > 0 else low
        edge_speed = max_speed * abs(edge - self.x) / LEDGE_BRAKE_DISTANCE
        speed = clamp(edge_speed, MIN_LEDGE_SPEED, max_speed)
        self._ease_ground_speed(self.direction * speed, elapsed, low, high)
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

        if self.x == edge:
            if self.turn_cooldown > 0:
                return
            if self.support.handle and self.rng.random() < 0.5:
                self._fly(self.direction * DROP_SPEED, 35, ignore=self.support.handle)
            else:
                self._face(-self.direction)
                self.state = states[self.direction > 0]
            return
        if self.age < self.duration or self.turn_cooldown > 0:
            return
        if self.rng.random() < TAIL_CHANCE:
            self._enter(self.stationary_activity, self.rng.uniform(3.0, 5.0))
            return
        if self.state in RUN_STATES:
            self._walk(allow_run=False)
            return

        targets = [platform for platform in desktop.windows if self._jump_plan(platform) is not None]
        if targets:
            target = min(targets, key=lambda item: math.hypot(
                self.x - clamp(self.x, *ledge_limits(item)), self.y - item.top
            ))
            goal = clamp(self.x, *ledge_limits(target))
            if abs(goal - self.x) >= 1:
                self._face(1 if goal > self.x else -1)
            self.run_up_target = target.handle
            self._enter(RUN_STATES[self.direction > 0], RUN_UP_TIME)
        elif self.rng.random() < 0.2:
            self._fly(self.direction * RUN_SPEED, -0.65 * JUMP_SPEED)
        elif self.rng.random() < 0.2:
            self._enter(CatState.IDLE, SLEEP_IDLE_TIME)
            self.pending_sleep = self.rng.uniform(4.0, 7.0)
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
        self.virtual_support = False
        self.run_up_target = None
        self.ignored_wall = ignore
        self.air_delay = delay
        self.vx, self.vy = vx, vy
        if vx:
            self._face(1 if vx > 0 else -1)
        self._enter(CatState.JUMP_UP if vy < 0 else CatState.FALL_DOWN)

    def _land(self, platform, x, *, virtual=False):
        self.x = clamp(x, *ledge_limits(platform))
        self.y = float(platform.top)
        self.support = platform
        self.virtual_support = virtual
        self.edge_recheck = EDGE_RECHECK_INTERVAL
        self.vx = self.vy = 0.0
        self.landed_from_fall = self.state == CatState.FALL_DOWN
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
        virtual = self._virtual_landing(desktop, dx, dy, wait_fraction)
        on_virtual = virtual is not None and (landing is None or virtual[0] < landing[0])
        if on_virtual:
            landing = virtual
        wall = self._wall_contact(desktop, dx, dy, wait_fraction)
        if landing and (not wall or landing[0] <= wall[0]):
            _, platform, x = landing
            self._land(platform, x, virtual=on_virtual)
        elif wall:
            _, platform, direction, x, y = wall
            self.x, self.y = x, y
            if self.rng.random() < CLIMB_CHANCE:
                self._catch_wall(desktop, platform, direction)
            else:
                self._face(-direction)
                self.vx *= -0.65
        else:
            self.x += dx
            self.y += dy

        if self.state == CatState.JUMP_UP and self.vy >= 0:
            self._enter(CatState.FALL_DOWN)

    def _virtual_landing(self, desktop, dx, dy, wait_fraction):
        if self.edge_scanner is None or self.state != CatState.FALL_DOWN or self.vy <= 0 or dy <= 0:
            return None
        floor = desktop.floor_at(self.x + dx, self.y)
        next_y = min(self.y + dy, floor.top)
        left, right = sorted((self.x, self.x + dx))
        if not any(window.left <= right and left < window.right
                   and window.top < next_y and self.y < window.bottom for window in desktop.windows):
            return None

        # Scan ahead, then land only if this physics step actually crosses the edge.
        edge_y = self.edge_scanner(
            self.x + dx / 2, self.y - EDGE_WINDOW_LIFT, self.half_width * 2,
            scan_depth=max(30, math.ceil(dy) + 2), threshold=self.edge_threshold,
        )
        if edge_y is None or not self.y <= edge_y <= next_y:
            return None
        fraction = (edge_y - self.y) / dy
        x = self.x
        if dx:
            x += dx * max(0.0, (fraction - wait_fraction) / (1 - wait_fraction))
        if not self._inside_window(desktop, x, edge_y):
            return None
        return fraction, replace(floor, top=edge_y), x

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
        floor = desktop.floor_at(self.x + dx, self.y)
        if earliest is None and self.y + dy >= floor.top:
            earliest = 1.0, floor, self.x + dx
        return earliest

    def _wall_contact(self, desktop, dx, dy, wait_fraction):
        if not dx:
            return None
        direction = 1 if dx > 0 else -1
        left, right = desktop.horizontal_span(self.x, self.y)
        margin = min(self.climb_reach, (right - left) / 2)
        low, high = left + margin, right - margin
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
            edge = desktop.horizontal_span(self.x, self.y)[direction > 0]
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
                edge = desktop.horizontal_span(self.x, self.y)[direction > 0]
            attachment_x = edge - direction * self.climb_reach
            left, right = desktop.horizontal_span(self.x, self.y)
            if not left <= attachment_x <= right:
                self._fly(-direction * RUN_SPEED, 25)
                return
            self.x = attachment_x
            top = float(ledge.top) if ledge and ledge.top >= self.min_y else self.min_y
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
        self.y = float(ledge.top)
        if abs(dx) <= distance:
            self._face(into_ledge)
            self._land(ledge, goal)
        else:
            self.x += math.copysign(distance, dx)

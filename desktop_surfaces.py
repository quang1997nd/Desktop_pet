import ctypes
import os
from ctypes import wintypes
from dataclasses import dataclass


@dataclass(frozen=True)
class Platform:
    handle: int
    left: int
    top: int
    right: int
    bottom: int


@dataclass(frozen=True)
class Desktop:
    width: int
    height: int
    floor: Platform
    windows: tuple[Platform, ...] = ()
    work_areas: tuple[tuple[int, int, int, int], ...] = ()

    def area_at(self, x, y):
        areas = self.work_areas or ((0, 0, self.width, self.floor.top),)
        def distance(area):
            left, top, right, bottom = area
            return max(left - x, x - (right - 1), 0) ** 2 + max(top - y, y - bottom, 0) ** 2
        return min(areas, key=distance)

    def floor_at(self, x, y):
        left, _, right, bottom = self.area_at(x, y)
        return Platform(0, left, bottom, right, bottom)

    def horizontal_span(self, x, y):
        left, _, right, _ = self.area_at(x, y)
        for l, top, r, bottom in sorted(self.work_areas, reverse=True):
            if r == left and top <= y <= bottom:
                left = l
        for l, top, r, bottom in sorted(self.work_areas):
            if l == right and top <= y <= bottom:
                right = r
        return left, right

    def floor_neighbor(self, floor, direction):
        for left, top, right, bottom in self.work_areas:
            if ((direction > 0 and left == floor.right) or (direction < 0 and right == floor.left)):
                source_top = self.area_at((floor.left + floor.right) / 2, floor.top)[1]
                if max(top, source_top) < min(floor.top, bottom):
                    return Platform(0, left, bottom, right, bottom)
        return None

    @property
    def platforms(self):
        floors = tuple(Platform(0, l, b, r, b) for l, _, r, b in self.work_areas)
        return (*self.windows, *(floors or (self.floor,)))

    def get(self, handle):
        return next((platform for platform in self.platforms if platform.handle == handle), None)


DWMWA_EXTENDED_FRAME_BOUNDS = 9
DWMWA_CLOAKED = 14
SPI_GETWORKAREA = 0x0030
ENUM_WINDOWS_CALLBACK = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
MONITOR_CALLBACK = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HANDLE, wintypes.HDC,
                                      ctypes.POINTER(wintypes.RECT), wintypes.LPARAM)


class MonitorInfo(ctypes.Structure):
    _fields_ = [("size", wintypes.DWORD), ("monitor", wintypes.RECT),
                ("work", wintypes.RECT), ("flags", wintypes.DWORD)]
DESKTOP_CLASSES = {"Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"}


def use_physical_pixels():
    user = ctypes.windll.user32
    if not hasattr(user, "SetProcessDpiAwarenessContext") or not user.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4)):
        user.SetProcessDPIAware()


class WindowsDesktop:
    def __init__(self):
        self.user = ctypes.windll.user32
        self.user.GetMonitorInfoW.argtypes = (wintypes.HANDLE, ctypes.POINTER(MonitorInfo))
        self.user.EnumWindows.argtypes = (ENUM_WINDOWS_CALLBACK, wintypes.LPARAM)
        self.user.IsWindowVisible.argtypes = (wintypes.HWND,)
        self.user.IsIconic.argtypes = (wintypes.HWND,)
        self.user.GetWindowThreadProcessId.argtypes = (wintypes.HWND, ctypes.POINTER(wintypes.DWORD))
        self.user.GetClassNameW.argtypes = (wintypes.HWND, wintypes.LPWSTR, ctypes.c_int)
        self.user.GetWindowRect.argtypes = (wintypes.HWND, ctypes.POINTER(wintypes.RECT))
        self.user.SystemParametersInfoW.argtypes = (
            wintypes.UINT, wintypes.UINT, ctypes.c_void_p, wintypes.UINT,
        )
        self.dwm_attribute = ctypes.windll.dwmapi.DwmGetWindowAttribute
        self.dwm_attribute.argtypes = (wintypes.HWND, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD)
        self.pid = os.getpid()

    def snapshot(self, width, height):
        areas = []
        @MONITOR_CALLBACK
        def collect_monitor(handle, dc, rect, data):
            info = MonitorInfo()
            info.size = ctypes.sizeof(info)
            if self.user.GetMonitorInfoW(handle, ctypes.byref(info)):
                work = info.work
                area = (work.left, work.top, work.right, work.bottom)
                if info.flags & 1:
                    areas.insert(0, area)
                else:
                    areas.append(area)
            return True
        self.user.EnumDisplayMonitors(None, None, collect_monitor, 0)
        if not areas:
            areas.append((0, 0, width, height))
        left = min(area[0] for area in areas)
        top = min(area[1] for area in areas)
        right = max(area[2] for area in areas)
        bottom = max(area[3] for area in areas)

        windows = []

        @ENUM_WINDOWS_CALLBACK
        def collect(handle, _):
            platform = self._platform(handle, left, top, right, bottom)
            if platform is not None:
                windows.append(platform)
            return True

        self.user.EnumWindows(collect, 0)
        l, _, r, b = areas[0]
        return Desktop(right - left, bottom - top, Platform(0, l, b, r, b), tuple(windows), tuple(areas))

    def _platform(self, handle, min_x, min_y, max_x, max_y):
        if not self.user.IsWindowVisible(handle) or self.user.IsIconic(handle):
            return None

        owner_pid = wintypes.DWORD()
        self.user.GetWindowThreadProcessId(handle, ctypes.byref(owner_pid))
        if owner_pid.value == self.pid:
            return None

        class_name = ctypes.create_unicode_buffer(128)
        self.user.GetClassNameW(handle, class_name, len(class_name))
        if class_name.value in DESKTOP_CLASSES:
            return None

        cloaked = wintypes.DWORD()
        self.dwm_attribute(handle, DWMWA_CLOAKED, ctypes.byref(cloaked), ctypes.sizeof(cloaked))
        if cloaked.value:
            return None

        rect = wintypes.RECT()
        result = self.dwm_attribute(
            handle, DWMWA_EXTENDED_FRAME_BOUNDS, ctypes.byref(rect), ctypes.sizeof(rect)
        )
        if result != 0 and not self.user.GetWindowRect(handle, ctypes.byref(rect)):
            return None

        left, right = max(rect.left, min_x), min(rect.right, max_x)
        if right - left < 100 or rect.bottom - rect.top < 70 or not min_y <= rect.top < max_y:
            return None
        return Platform(handle, left, rect.top, right, min(rect.bottom, max_y))

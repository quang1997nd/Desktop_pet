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

    @property
    def platforms(self):
        return (*self.windows, self.floor)

    def get(self, handle):
        return next((platform for platform in self.platforms if platform.handle == handle), None)


DWMWA_EXTENDED_FRAME_BOUNDS = 9
DWMWA_CLOAKED = 14
SPI_GETWORKAREA = 0x0030
ENUM_WINDOWS_CALLBACK = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
DESKTOP_CLASSES = {"Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"}


def use_physical_pixels():
    ctypes.windll.user32.SetProcessDPIAware()


class WindowsDesktop:
    def __init__(self):
        self.user = ctypes.windll.user32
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
        work_area = wintypes.RECT()
        if self.user.SystemParametersInfoW(SPI_GETWORKAREA, 0, ctypes.byref(work_area), 0):
            floor_y = min(height, max(0, work_area.bottom))
        else:
            floor_y = height

        windows = []

        @ENUM_WINDOWS_CALLBACK
        def collect(handle, _):
            platform = self._platform(handle, width, floor_y)
            if platform is not None:
                windows.append(platform)
            return True

        self.user.EnumWindows(collect, 0)
        return Desktop(width, height, Platform(0, 0, floor_y, width, height), tuple(windows))

    def _platform(self, handle, width, floor_y):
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

        left, right = max(rect.left, 0), min(rect.right, width)
        if right - left < 100 or rect.bottom - rect.top < 70 or not 0 <= rect.top < floor_y:
            return None
        return Platform(handle, left, rect.top, right, min(rect.bottom, floor_y))

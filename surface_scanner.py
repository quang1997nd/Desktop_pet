import atexit
import math
from functools import lru_cache

import numpy as np
from mss import MSS
from mss.exception import ScreenShotError


DEFAULT_EDGE_THRESHOLD = 28
MIN_EDGE_COVERAGE = 0.65


@lru_cache(maxsize=1)
def _get_capture():
    capture = MSS()
    atexit.register(capture.close)
    return capture


def find_ledge_under_pet(x, y, width, scan_depth=30, *, threshold=DEFAULT_EDGE_THRESHOLD):
    """Return the first edge below the pet window's bottom y, in screen pixels."""
    if width <= 0 or scan_depth < 2:
        return None

    try:
        capture = _get_capture()
        monitors = capture.monitors
        if not monitors:
            return None
        monitor = monitors[0]
        first_column = math.floor(x - width / 2)
        left = max(first_column, monitor["left"])
        right = min(first_column + math.ceil(width), monitor["left"] + monitor["width"])
        first_row = math.ceil(y) + 1
        top = max(first_row, monitor["top"])
        bottom = min(first_row + scan_depth, monitor["top"] + monitor["height"])
        if left >= right or bottom - top < 2:
            return None
        shot = capture.grab({"left": left, "top": top, "width": right - left, "height": bottom - top})
    except (ScreenShotError, OSError):
        return None

    # BGRA uses unsigned bytes. Widen before subtracting and ignore the alpha channel.
    colors = np.asarray(shot)[..., :3].astype(np.int16)
    differences = np.max(np.abs(np.diff(colors, axis=0)), axis=2)
    coverage = np.mean(differences > threshold, axis=1)
    matches = np.flatnonzero(coverage >= MIN_EDGE_COVERAGE)
    return top + int(matches[0]) + 1 if matches.size else None

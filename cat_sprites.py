from enum import Enum, auto
from pathlib import Path

from PIL import Image, ImageChops, ImageFilter, ImageOps


class CatState(Enum):
    RUN_RIGHT = auto()
    RUN_LEFT = auto()
    IDLE = auto()
    SLEEP = auto()
    DRAGGED = auto()
    JUMP_UP = auto()
    FALL_DOWN = auto()
    LAND = auto()
    CHASE_TAIL = auto()
    CLIMB_RIGHT = auto()
    CLIMB_LEFT = auto()


ASSET_DIR = Path(__file__).resolve().parent / "assets"
BASIC_ROWS = (CatState.RUN_RIGHT, CatState.IDLE, CatState.SLEEP, CatState.DRAGGED)
ACTION_ROWS = (CatState.JUMP_UP, CatState.FALL_DOWN, CatState.CHASE_TAIL, CatState.CLIMB_RIGHT)
GRID_SIZE = 4
MAGENTA_TOLERANCE = 48
MAGENTA_SATURATION = 110
EDGE_SPILL_ALLOWANCE = 28


def read_sheet(sheet_path, states):
    with Image.open(sheet_path) as source:
        sheet = source.convert("RGBA")
    cell_width, extra_width = divmod(sheet.width, GRID_SIZE)
    cell_height, extra_height = divmod(sheet.height, GRID_SIZE)
    if not cell_width or not cell_height or extra_width or extra_height:
        raise ValueError(f"{sheet_path.name} must divide evenly into a 4 × 4 grid.")

    # Both red and blue are high relative to green in magenta and its fringe.
    red, green, blue, alpha = sheet.split()
    magenta = ImageChops.darker(red, blue)
    distance = ImageChops.lighter(ImageOps.invert(magenta), green)
    excess = ImageChops.subtract(magenta, green)
    outside_key = distance.point(lambda value: 255 if value > MAGENTA_TOLERANCE else 0)
    less_saturated = excess.point(lambda value: 255 if value < MAGENTA_SATURATION else 0)
    alpha = ImageChops.multiply(alpha, ImageChops.multiply(outside_key, less_saturated))

    # Remove residual pink from antialiased edges while preserving interior colors.
    edge = ImageOps.invert(alpha.filter(ImageFilter.MinFilter(9)))
    fringe = excess.point(lambda value: max(0, value - EDGE_SPILL_ALLOWANCE))
    spill = ImageChops.multiply(edge, fringe)
    sheet = Image.merge(
        "RGBA", (ImageChops.subtract(red, spill), green, ImageChops.subtract(blue, spill), alpha)
    )

    rows = {}
    for row, state in enumerate(states):
        frames = []
        for column in range(GRID_SIZE):
            left, top = column * cell_width, row * cell_height
            cell = sheet.crop((left, top, left + cell_width, top + cell_height))
            bounds = cell.getbbox(alpha_only=True)
            if bounds is None:
                raise ValueError(f"{sheet_path.name}: empty sprite at row {row + 1}, column {column + 1}.")
            frames.append((bounds, cell.crop(bounds)))
        rows[state] = cell_width, frames
    return rows


def load_cat_sprites(display_size, skin_dir=ASSET_DIR):
    """Load both sheets with a common scale and fixed anchors within each row."""
    display_width, display_height = display_size
    if display_width <= 0 or display_height <= 0:
        raise ValueError("Display dimensions must be positive.")

    skin_dir = Path(skin_dir)
    rows = read_sheet(skin_dir / "cat_basic.png", BASIC_ROWS)
    rows.update(read_sheet(skin_dir / "cat_actions.png", ACTION_ROWS))

    # Preserve each crop's position in its cell. A moving tail or 'Z' must not
    # recenter the cat, and the lowest point for the entire row sets its floor.
    # Use cell widths as the common unit so sheets may have different resolutions.
    half_width = max(
        max(0.5 - left / cell_width, right / cell_width - 0.5)
        for cell_width, frames in rows.values()
        for (left, _, right, _), _ in frames
    )
    floors = {state: max(bounds[3] for bounds, _ in frames) for state, (_, frames) in rows.items()}
    sprite_height = max(
        (floors[state] - bounds[1]) / cell_width
        for state, (cell_width, frames) in rows.items()
        for bounds, _ in frames
    )
    scale = min(display_width / (2 * half_width), display_height / sprite_height)

    sprites = {}
    for state, (cell_width, frames) in rows.items():
        inverse_scale = cell_width / scale
        source_left = cell_width / 2 - display_width * inverse_scale / 2
        source_top = floors[state] - display_height * inverse_scale
        animation = []
        for (left, top, _, _), crop in frames:
            # Sample the same cell coordinates even when crop bounds change.
            frame = crop.transform(
                display_size,
                Image.Transform.AFFINE,
                (inverse_scale, 0, source_left - left, 0, inverse_scale, source_top - top),
                resample=Image.Resampling.NEAREST,
            )
            animation.append(frame)
        sprites[state] = tuple(animation)
    sprites[CatState.RUN_LEFT] = tuple(ImageOps.mirror(frame) for frame in sprites[CatState.RUN_RIGHT])
    sprites[CatState.CLIMB_LEFT] = tuple(ImageOps.mirror(frame) for frame in sprites[CatState.CLIMB_RIGHT])
    sprites[CatState.LAND] = sprites[CatState.FALL_DOWN][2:]
    return sprites

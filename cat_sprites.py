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
    GROOMING = auto()
    WALK_RIGHT = auto()
    WALK_LEFT = auto()


ASSET_DIR = Path(__file__).resolve().parent / "assets"
DEFAULT_SKIN = "Mèo 01"
BASIC_ROWS = (CatState.RUN_RIGHT, CatState.IDLE, CatState.SLEEP, CatState.DRAGGED)
ACTION_ROWS = (CatState.JUMP_UP, CatState.FALL_DOWN, CatState.CHASE_TAIL, CatState.CLIMB_RIGHT)
MASTER_SHEET = "master_sheet.png"
SKIN_SHEETS = {
    "sheet_move.png": (CatState.RUN_RIGHT, CatState.RUN_RIGHT, CatState.GROOMING, CatState.GROOMING),
    "sheet_air.png": (CatState.JUMP_UP, CatState.JUMP_UP, CatState.FALL_DOWN, CatState.FALL_DOWN),
    "sheet_idle.png": (CatState.IDLE, CatState.SLEEP, CatState.DRAGGED, CatState.CLIMB_RIGHT),
}
MASTER_ROWS = (*BASIC_ROWS, CatState.JUMP_UP, CatState.FALL_DOWN, CatState.CLIMB_RIGHT, CatState.GROOMING)
ACTION_FILES = {
    "run": CatState.RUN_RIGHT,
    "idle": CatState.IDLE,
    "sleep": CatState.SLEEP,
    "dragged": CatState.DRAGGED,
    "jump_up": CatState.JUMP_UP,
    "fall_down": CatState.FALL_DOWN,
    "climb": CatState.CLIMB_RIGHT,
    # Both animations occupy the same stationary activity in the behavior loop.
    "grooming": CatState.CHASE_TAIL,
}
GRID_COLUMNS = 4
GENERATED_ROWS = 2
MAGENTA_TOLERANCE = 48
MAGENTA_SATURATION = 110
EDGE_SPILL_ALLOWANCE = 28


def has_action_sheets(skin_dir):
    return all((skin_dir / f"{action}.png").is_file() for action in ACTION_FILES)


def has_separate_sheets(skin_dir):
    return has_action_sheets(skin_dir) or all(
        (skin_dir / name).is_file() for name in ("cat_basic.png", "cat_actions.png")
    )


def has_skin_sheets(skin_dir):
    return all((skin_dir / name).is_file() for name in SKIN_SHEETS)


def is_skin_directory(skin_dir):
    return has_skin_sheets(skin_dir) or has_separate_sheets(skin_dir) or (skin_dir / MASTER_SHEET).is_file()


def list_skins(assets):
    entries = (
        path for path in assets.iterdir()
        if (path.is_dir() and is_skin_directory(path))
        or (path.is_file() and path.suffix.lower() == ".png" and path.stem.lower().startswith("master_sheet"))
    )
    return sorted(entries, key=lambda path: (path.name != DEFAULT_SKIN, path.name.casefold()))


def read_sprite_rows(sheet_path, row_count, *, detect_walk_strip=False):
    with Image.open(sheet_path) as source:
        sheet = source.convert("RGBA")
    cell_width, extra_width = divmod(sheet.width, GRID_COLUMNS)

    # Both red and blue are high relative to green in magenta and its fringe.
    red, green, blue, alpha = sheet.split()
    magenta = ImageChops.darker(red, blue)
    distance = ImageChops.lighter(ImageOps.invert(magenta), green)
    excess = ImageChops.subtract(magenta, green)
    outside_key = distance.point(lambda value: 255 if value > MAGENTA_TOLERANCE else 0)
    less_saturated = excess.point(lambda value: 255 if value < MAGENTA_SATURATION else 0)
    alpha = ImageChops.multiply(alpha, ImageChops.multiply(outside_key, less_saturated))

    if detect_walk_strip and sheet.width == GRID_COLUMNS * sheet.height:
        middle = sheet.height // 2
        # A single row of square cells has artwork across the horizontal midline.
        if alpha.crop((0, middle, sheet.width, middle + 1)).getbbox():
            row_count = 1
    cell_height, extra_height = divmod(sheet.height, row_count)
    if not cell_width or not cell_height or extra_width or extra_height:
        raise ValueError(f"{sheet_path.name} must divide evenly into a {GRID_COLUMNS} × {row_count} grid.")

    # Remove residual pink from antialiased edges while preserving interior colors.
    edge = ImageOps.invert(alpha.filter(ImageFilter.MinFilter(9)))
    fringe = excess.point(lambda value: max(0, value - EDGE_SPILL_ALLOWANCE))
    spill = ImageChops.multiply(edge, fringe)
    sheet = Image.merge(
        "RGBA", (ImageChops.subtract(red, spill), green, ImageChops.subtract(blue, spill), alpha)
    )

    rows = []
    for row in range(row_count):
        frames = []
        for column in range(GRID_COLUMNS):
            left, top = column * cell_width, row * cell_height
            cell = sheet.crop((left, top, left + cell_width, top + cell_height))
            bounds = cell.getbbox(alpha_only=True)
            if bounds is None:
                raise ValueError(f"{sheet_path.name}: empty sprite at row {row + 1}, column {column + 1}.")
            frames.append((bounds, cell.crop(bounds)))
        rows.append(frames)
    return cell_width, rows


def read_sheet(sheet_path, states):
    cell_width, rows = read_sprite_rows(sheet_path, len(states))
    return {state: (cell_width, frames) for state, frames in zip(states, rows)}


def load_cat_sprites(display_size, skin_dir=ASSET_DIR):
    """Load a skin with a common scale and fixed anchors for each animation."""
    display_width, display_height = display_size
    if display_width <= 0 or display_height <= 0:
        raise ValueError("Display dimensions must be positive.")

    skin_dir = Path(skin_dir)
    if skin_dir == ASSET_DIR:
        available = list_skins(skin_dir)
        if not available:
            raise ValueError("Không tìm thấy skin trong assets.")
        skin_dir = available[0]
    align_frames = skin_dir.is_dir() and has_skin_sheets(skin_dir)
    if skin_dir.is_file():
        rows = read_sheet(skin_dir, MASTER_ROWS)
    elif align_frames:
        rows = {}
        sheets = SKIN_SHEETS.copy()
        if (skin_dir / "sheet_walk.png").is_file():
            sheets["sheet_walk.png"] = (CatState.WALK_RIGHT, CatState.WALK_RIGHT)
        for filename, states in sheets.items():
            cell_width, sheet_rows = read_sprite_rows(
                skin_dir / filename, len(states), detect_walk_strip=filename == "sheet_walk.png"
            )
            for state, frames in zip(states, sheet_rows):
                _, animation = rows.setdefault(state, (cell_width, []))
                for _, crop in frames:
                    # Normalize the anchor before applying the shared skin scale.
                    left = (cell_width - crop.width) / 2
                    animation.append(((left, -crop.height, left + crop.width, 0), crop))
    elif has_action_sheets(skin_dir):
        rows = {}
        for action, state in ACTION_FILES.items():
            cell_width, action_rows = read_sprite_rows(skin_dir / f"{action}.png", GENERATED_ROWS)
            rows[state] = cell_width, action_rows[0] + action_rows[1]
    elif (skin_dir / MASTER_SHEET).is_file() and not has_separate_sheets(skin_dir):
        rows = read_sheet(skin_dir / MASTER_SHEET, MASTER_ROWS)
    else:
        rows = read_sheet(skin_dir / "cat_basic.png", BASIC_ROWS)
        rows.update(read_sheet(skin_dir / "cat_actions.png", ACTION_ROWS))

    # Legacy sheets preserve their original offsets within each row.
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
            if align_frames:
                bounds = frame.getbbox()
                if bounds is None:
                    raise ValueError(f"{state.name}: empty sprite after scaling.")
                content = frame.crop(bounds)
                frame = Image.new("RGBA", display_size)
                frame.paste(content, ((display_width - content.width) // 2, display_height - content.height))
            animation.append(frame)
        sprites[state] = tuple(animation)
    sprites[CatState.RUN_LEFT] = tuple(ImageOps.mirror(frame) for frame in sprites[CatState.RUN_RIGHT])
    sprites.setdefault(CatState.WALK_RIGHT, sprites[CatState.RUN_RIGHT])
    sprites[CatState.WALK_LEFT] = tuple(ImageOps.mirror(frame) for frame in sprites[CatState.WALK_RIGHT])
    sprites[CatState.CLIMB_LEFT] = tuple(ImageOps.mirror(frame) for frame in sprites[CatState.CLIMB_RIGHT])
    falling = sprites[CatState.FALL_DOWN]
    sprites[CatState.LAND] = falling[-1:] if CatState.GROOMING in sprites else falling[len(falling) // 2:]
    return sprites

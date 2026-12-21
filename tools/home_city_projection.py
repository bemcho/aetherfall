#!/usr/bin/env python3
"""The projection of the Table's opening camera at 1280x720, worked out from committed data and the installed
city layout, so that a pick can be checked without a screenshot.

Live Home takes its table from the layout, not from data/home/table.ron (whose flat-table Library marker at
-180 E, 40 S is what the old 479:183 was). The layout's table_city.ron gives start_focus_m, start_distance_m,
library_marker and the roof boxes, heights.bin the street height under the focus, and crates/aetherfall/src/camera.rs
the pitch (PITCH_DEG).

The game's focus altitude is the nearest street's height (ground.rs), 1607.58 m at 0 E, 200 S, not the city root
1600 m: a focus 7.6 m too low moves a roof point by up to 4 px. The field of view is Bevy's default 45 degrees (no
camera code sets one). Checked against the chips of verify ce778eca (Tally Wall chip bottom projected at y 310.5,
drawn at about 308-310), so the model is good to about 3 px, not exact: a pick must lie well inside its target.

Command line: home_city_projection.py ROOT LAYOUT_DIR QUERY [ARGS...], with ROOT the game checkout and LAYOUT_DIR
the installed city layout. Queries:

  project EAST UP SOUTH   the screen point as X:Y
  library                 the screen point of the Library marker's anchor: the chip's bottom middle, the chip
                          standing above it. Whether the chip is drawn there is decided by project_anchors (a lower
                          chip hides it), not by this.
  owner X:Y               the place of the first roof box the ray enters (pick.rs TableSolids lists roofs only), or
                          "none"; ties by list order, not tie_rank
  roof PLACE              the four corners of the place's roof top, each as X:Y

Exit 3 with "city layout missing: ..." when table_city.ron or heights.bin is not installed; exit 1 with the message
on stderr for any other refused query.
"""
import math
import re
import struct
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import NamedTuple

CITY_ROOT_M = 1600.0
SIZE = (1280, 720)
FOV_DEGREES = 45
LAYOUT_MISSING_EXIT = 3
QUERY_REFUSED_EXIT = 1

HEIGHT_COLUMNS, HEIGHT_ROWS = 985, 761
HEIGHT_ORIGIN_EAST, HEIGHT_ORIGIN_SOUTH = 492, 380
NO_STREET_CM = -32768
STREET_SEARCH_RADIUS = 380

ROOF_ROW = re.compile(
    r"place: (?:Some\((\w+)\)|None), footprint: \(min: \((-?\d+), (-?\d+)\), max: \((-?\d+), (-?\d+)\)\), "
    r"foot_alt_m: ([\d.]+), alt_m: ([\d.]+)"
)
PITCH_PATTERN = re.compile(r"PITCH_DEG: f32 = ([\d.]+)")
FOCUS_PATTERN = re.compile(r"start_focus_m: \((-?\d+), (-?\d+)\)")
DISTANCE_PATTERN = re.compile(r"start_distance_m: (\d+)")
LIBRARY_MARKER_PATTERN = re.compile(r"library_marker: \((-?\d+), (-?\d+), (\d+)\)")


class CityQueryError(Exception):
    """A query the layout or the arguments cannot answer; the command line prints it and exits 1."""


class CityLayoutMissing(CityQueryError):
    """table_city.ron or heights.bin is not installed; the command line exits 3."""

    def __init__(self, path):
        super().__init__(f"city layout missing: {path}")


Vector = tuple[float, float, float]


class Layout(NamedTuple):
    table_file: Path
    heights_file: Path
    table: str
    heights: bytes


class Roof(NamedTuple):
    owner: str
    low: Vector
    high: Vector


@dataclass(frozen=True)
class Camera:
    eye: Vector
    forward: Vector
    right: Vector
    up: Vector
    focal: float


def read_layout(layout_dir):
    table_file, heights_file = Path(layout_dir) / "table_city.ron", Path(layout_dir) / "heights.bin"
    for needed in (table_file, heights_file):
        if not needed.is_file():
            raise CityLayoutMissing(needed)
    return Layout(table_file, heights_file, table_file.read_text(), heights_file.read_bytes())


def read_pitch_degrees(root):
    return float(search(PITCH_PATTERN, (Path(root) / "crates/aetherfall/src/camera.rs").read_text(), "PITCH_DEG")[1])


def search(pattern, text, what):
    match = pattern.search(text)
    if match is None:
        raise CityQueryError(f"no {what} found")
    return match


def start_focus_m(table):
    east, south = map(int, search(FOCUS_PATTERN, table, "start_focus_m").groups())
    return east, south


def start_distance_m(table):
    return int(search(DISTANCE_PATTERN, table, "start_distance_m")[1])


def library_anchor_point(table):
    """The Library marker as (east, altitude, south), the order project takes."""
    east, south, altitude = map(int, search(LIBRARY_MARKER_PATTERN, table, "library_marker").groups())
    return east, altitude, south


def street_height_m(layout, east, south):
    """ground.rs: the nearest street cell, north then west on equal squared distance; cells are 1 m, int16 cm."""
    best = None
    for radius in range(STREET_SEARCH_RADIUS + 1):
        for dz in range(-radius, radius + 1):
            sides = range(-radius, radius + 1) if abs(dz) == radius else (-radius, radius)
            for dx in sides:
                col, row = east + dx + HEIGHT_ORIGIN_EAST, south + dz + HEIGHT_ORIGIN_SOUTH
                if 0 <= col < HEIGHT_COLUMNS and 0 <= row < HEIGHT_ROWS:
                    (cm,) = struct.unpack_from("<h", layout.heights, 2 * (row * HEIGHT_COLUMNS + col))
                    if cm != NO_STREET_CM:
                        candidate = (dx * dx + dz * dz, row, col, cm)
                        best = min(best, candidate) if best else candidate
        if best and best[0] < (radius + 1) ** 2:
            return CITY_ROOT_M + best[3] / 100
    raise CityQueryError(f"no street near {east}, {south} in {layout.heights_file}")


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def unit(a):
    length = math.sqrt(dot(a, a))
    return tuple(x / length for x in a)


def opening_camera(layout, pitch_degrees):
    """The camera of table.ron's opening view: the focus on the nearest street, the eye behind it at the pitch."""
    focus_east, focus_south = start_focus_m(layout.table)
    distance = start_distance_m(layout.table)
    focus = (focus_east, street_height_m(layout, focus_east, focus_south), focus_south)
    radians = math.radians(pitch_degrees)
    eye = (focus[0], focus[1] + distance * math.sin(radians), focus[2] + distance * math.cos(radians))
    forward = unit(sub(focus, eye))
    right = unit((forward[1] * 0 - forward[2] * 1, forward[2] * 0 - forward[0] * 0, forward[0] * 1 - forward[1] * 0))
    up = (right[1] * forward[2] - right[2] * forward[1], right[2] * forward[0] - right[0] * forward[2],
          right[0] * forward[1] - right[1] * forward[0])
    focal = 1 / math.tan(math.radians(FOV_DEGREES) / 2)
    return Camera(eye, forward, right, up, focal)


def project(camera, east, height, south):
    d = sub((east, height, south), camera.eye)
    scale = camera.focal * SIZE[1] / 2 / dot(d, camera.forward)
    return SIZE[0] / 2 + dot(d, camera.right) * scale, SIZE[1] / 2 - dot(d, camera.up) * scale


def ray(camera, x, y):
    dx = (x - SIZE[0] / 2) * 2 / (SIZE[1] * camera.focal)
    dy = (SIZE[1] / 2 - y) * 2 / (SIZE[1] * camera.focal)
    return tuple(f + dx * r + dy * u for f, r, u in zip(camera.forward, camera.right, camera.up))


def roofs(table):
    """Every roof box (footprints are in half metres), in the layout's order."""
    if "roofs: [" not in table:
        raise CityQueryError("no roofs found")
    boxes = []
    for row in table.split("roofs: [")[1].splitlines():
        match = ROOF_ROW.search(row)
        if match:
            owner = match[1] or "none"
            a, b, c, d = (int(n) / 2 for n in match.groups()[1:5])
            boxes.append(Roof(owner, (a, float(match[6]), b), (c, float(match[7]), d)))
    return boxes


def entry(camera, low, high, direction):
    """How far along the ray from the eye it enters the box, or None when it misses."""
    near, far = 0.0, math.inf
    for p, d, lo, hi in zip(camera.eye, direction, low, high):
        if d == 0:
            if not lo <= p <= hi:
                return None
            continue
        a, b = (lo - p) / d, (hi - p) / d
        near, far = max(near, min(a, b)), min(far, max(a, b))
        if near > far:
            return None
    return near


def owner_at(camera, boxes, x, y):
    direction = ray(camera, x, y)
    hits = [(t, i, box.owner) for i, box in enumerate(boxes)
            if (t := entry(camera, box.low, box.high, direction)) is not None]
    return min(hits)[2] if hits else "none"


def roof_corners(boxes, place, table_file):
    """The four corners of the place's roof top; the place must own exactly one box."""
    owned = [box for box in boxes if box.owner == place]
    if len(owned) != 1:
        raise CityQueryError(f"{len(owned)} boxes for {place} in {table_file}")
    (low, high), = [(box.low, box.high) for box in owned]
    return [(low[0], high[1], low[2]), (high[0], high[1], low[2]), (high[0], high[1], high[2]),
            (low[0], high[1], high[2])]


def pair(point):
    return "{:.1f}:{:.1f}".format(*point)


def parse_screen_point(text):
    x, y = map(float, text.split(":"))
    return x, y


def require_arguments(mode, args, count):
    if len(args) < count:
        raise CityQueryError(f"{mode} needs {count} argument(s), got {len(args)}")


def answer_query(layout, camera, mode, args):
    if mode == "project":
        require_arguments(mode, args, 3)
        return pair(project(camera, *map(float, args[:3])))
    if mode == "library":
        return pair(project(camera, *library_anchor_point(layout.table)))
    if mode == "owner":
        require_arguments(mode, args, 1)
        return owner_at(camera, roofs(layout.table), *parse_screen_point(args[0]))
    if mode == "roof":
        require_arguments(mode, args, 1)
        corners = roof_corners(roofs(layout.table), args[0], layout.table_file)
        return " ".join(pair(project(camera, *corner)) for corner in corners)
    raise CityQueryError(f"unknown query {mode}")


def main(argv):
    try:
        root, layout_dir, mode, *args = argv
        layout = read_layout(layout_dir)
        camera = opening_camera(layout, read_pitch_degrees(root))
        print(answer_query(layout, camera, mode, args))
    except CityLayoutMissing as missing:
        print(missing, file=sys.stderr)
        return LAYOUT_MISSING_EXIT
    except CityQueryError as refused:
        print(refused, file=sys.stderr)
        return QUERY_REFUSED_EXIT
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

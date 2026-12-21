#!/usr/bin/env bash
# The one pick of the Tree wall on the Table, for the question, news and news-Europe walks. Source it;
# walk_home_news.sh does, and the other two source that.
#
# Screen point at 1280x720, as X:Y, seen from table.ron's opening camera (focus 0 m E, 200 m S, 970 m,
# 60 degrees; live Home opens on it for a new Month and for a continued save alike). Live Home draws the
# Rock City, and a click on it picks the first building box the ray from the eye enters (pick.rs
# TableSolids::place_under), not the label above it; the walk city logs `Home picked <key>` for it
# (input.rs walk_city), and toggle_tree_wall_on_click opens the panel.
# TreeWall is table_city.ron's 52 x 38 x 35 m box centred 283 m E, 222 m S, roof at 1634.5 m. At the
# opening camera its roof is the teal conservatory roof that the Tree wall label stands on, so the pick
# is on that roof, 12 px below the chip (the chip's centre is 903:350 and the roof's centre projects to
# about 905:362). Read off day16 of verify 0cded0c8 (1280x720, x 880-925, y 365-384); the old 930:400
# was the flat table's footprint and now meets bare ground.
# test_walk_home_news.py recomputes the roof from table_city.ron with world_city_query below and fails if this
# point leaves it.
# Nothing may cover the point: the news walks dismiss the digest (x 280-1000, y 378-666) with Escape
# first, and no Home window or HUD control reaches it.
world_tree_wall=903:375

# The steps that click the Tree wall and wait for the game's own pick line, so that a click that missed
# the building fails here, before the panel check on the capture that follows.
tree_wall_pick_steps() {
    printf '%s' "at:$world_tree_wall drag:1:0:0:0.1 waitlog:Home\\spicked\\stree_wall\$:15"
}

# The projection of the Table's opening camera at 1280x720, worked out from committed data and the installed
# city layout (AETHERFALL_CITY_LAYOUT_DIR, default /home/bemcho/.local/share/aetherfall/city), so a pick can be
# checked without a screenshot. Live Home takes its table from the layout, not from data/home/table.ron (whose
# flat-table Library marker at -180 E, 40 S is what the old 479:183 was). It reads the layout's table_city.ron
# (start_focus_m, start_distance_m, library_marker, the building boxes), heights.bin (the street height under
# the focus) and camera.rs (PITCH_DEG).
# The game's focus altitude is the nearest street's height (ground.rs), 1607.58 m at 0 E, 200 S, not the city
# root 1600 m: a focus 7.6 m too low moves a roof point by up to 4 px. The field of view is Bevy's default 45
# degrees (no camera code sets one). Checked against the chips of verify ce778eca (Tally Wall chip bottom
# projected at y 310.5, drawn at about 308-310), so the model is good to about 3 px, not exact: a pick must lie
# well inside its target.
#   world_city_query project EAST UP SOUTH   the screen point as X:Y
#   world_city_query library                 the screen point of the Library marker's anchor: the chip's bottom
#                                            middle, the chip standing above it. Whether the chip is drawn there is
#                                            decided by project_anchors (a lower chip hides it), not by this.
#   world_city_query owner X:Y               the place of the first roof box the ray enters (pick.rs TableSolids
#                                            lists roofs only), or "none"; ties by list order, not tie_rank
#   world_city_query roof PLACE              the four corners of the place's roof top, each as X:Y
# Exit 3 with "city layout missing: ..." when table_city.ron or heights.bin is not installed.
world_city_query() {
    local here
    here=$(dirname "${BASH_SOURCE[0]}")
    python3 -B - "$here/.." "${AETHERFALL_CITY_LAYOUT_DIR:-/home/bemcho/.local/share/aetherfall/city}" "$@" <<'PY'
import math
import re
import struct
import sys
from pathlib import Path

root, layout, mode, *args = sys.argv[1:]
root, layout = Path(root), Path(layout)
table_file, heights_file = layout / "table_city.ron", layout / "heights.bin"
for needed in (table_file, heights_file):
    if not needed.is_file():
        print(f"city layout missing: {needed}", file=sys.stderr)
        sys.exit(3)
table = table_file.read_text()
grid = heights_file.read_bytes()
table_ron = table
CITY_ROOT_M = 1600.0
SIZE = (1280, 720)
FOV_DEGREES = 45
pitch = float(re.search(r"PITCH_DEG: f32 = ([\d.]+)", (root / "crates/aetherfall/src/camera.rs").read_text())[1])
focus_east, focus_south = map(int, re.search(r"start_focus_m: \((-?\d+), (-?\d+)\)", table_ron).groups())
distance = int(re.search(r"start_distance_m: (\d+)", table_ron)[1])


def street_height_m(east, south):
    """ground.rs: the nearest street cell, north then west on equal squared distance; cells are 1 m, int16 cm."""
    best = None
    for radius in range(381):
        for dz in range(-radius, radius + 1):
            sides = range(-radius, radius + 1) if abs(dz) == radius else (-radius, radius)
            for dx in sides:
                col, row = east + dx + 492, south + dz + 380
                if 0 <= col < 985 and 0 <= row < 761:
                    (cm,) = struct.unpack_from("<h", grid, 2 * (row * 985 + col))
                    if cm != -32768:
                        candidate = (dx * dx + dz * dz, row, col, cm)
                        best = min(best, candidate) if best else candidate
        if best and best[0] < (radius + 1) ** 2:
            return CITY_ROOT_M + best[3] / 100
    sys.exit(f"no street near {east}, {south} in {heights_file}")


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def unit(a):
    length = math.sqrt(dot(a, a))
    return tuple(x / length for x in a)


focus = (focus_east, street_height_m(focus_east, focus_south), focus_south)
radians = math.radians(pitch)
eye = (focus[0], focus[1] + distance * math.sin(radians), focus[2] + distance * math.cos(radians))
forward = unit(sub(focus, eye))
right = unit((forward[1] * 0 - forward[2] * 1, forward[2] * 0 - forward[0] * 0, forward[0] * 1 - forward[1] * 0))
up = (right[1] * forward[2] - right[2] * forward[1], right[2] * forward[0] - right[0] * forward[2],
      right[0] * forward[1] - right[1] * forward[0])
focal = 1 / math.tan(math.radians(FOV_DEGREES) / 2)


def project(east, height, south):
    d = sub((east, height, south), eye)
    scale = focal * SIZE[1] / 2 / dot(d, forward)
    return SIZE[0] / 2 + dot(d, right) * scale, SIZE[1] / 2 - dot(d, up) * scale


def ray(x, y):
    dx = (x - SIZE[0] / 2) * 2 / (SIZE[1] * focal)
    dy = (SIZE[1] / 2 - y) * 2 / (SIZE[1] * focal)
    return tuple(f + dx * r + dy * u for f, r, u in zip(forward, right, up))


def solids():
    """(owner, low, high) of every roof box (footprints are in half metres), in the layout's order."""
    boxes = []
    for row in table.split("roofs: [")[1].splitlines():
        match = re.search(r"place: (?:Some\((\w+)\)|None), footprint: \(min: \((-?\d+), (-?\d+)\), max: \((-?\d+), (-?\d+)\)\), "
                          r"foot_alt_m: ([\d.]+), alt_m: ([\d.]+)", row)
        if match:
            owner = match[1] or "none"
            a, b, c, d = (int(n) / 2 for n in match.groups()[1:5])
            boxes.append((owner, (a, float(match[6]), b), (c, float(match[7]), d)))
    return boxes


def entry(low, high, direction):
    near, far = 0.0, math.inf
    for p, d, lo, hi in zip(eye, direction, low, high):
        if d == 0:
            if not lo <= p <= hi:
                return None
            continue
        a, b = (lo - p) / d, (hi - p) / d
        near, far = max(near, min(a, b)), min(far, max(a, b))
        if near > far:
            return None
    return near


def pair(point):
    return "{:.1f}:{:.1f}".format(*point)


if mode == "project":
    print(pair(project(*map(float, args))))
elif mode == "library":
    east, south, altitude = map(int, re.search(r"library_marker: \((-?\d+), (-?\d+), (\d+)\)", table).groups())
    print(pair(project(east, altitude, south)))
elif mode == "owner":
    x, y = map(float, args[0].split(":"))
    hits = [(t, i, owner) for i, (owner, low, high) in enumerate(solids())
            if (t := entry(low, high, ray(x, y))) is not None]
    print(min(hits)[2] if hits else "none")
elif mode == "roof":
    boxes = [(low, high) for owner, low, high in solids() if owner == args[0]]
    if len(boxes) != 1:
        sys.exit(f"{len(boxes)} boxes for {args[0]} in {table_file}")
    (low, high), = boxes
    corners = [(low[0], high[1], low[2]), (high[0], high[1], low[2]), (high[0], high[1], high[2]), (low[0], high[1], high[2])]
    print(" ".join(pair(project(*corner)) for corner in corners))
else:
    sys.exit(f"unknown query {mode}")
PY
}

"""An unseen upright rim round all water that is too deep to walk through, for bake_walk_tiles.py.

Coordinates are the city's: east, up, south, 3 to a real metre. Water is as deep as it lies over the
ground below it. Ground that rises over the water counts as dry, and so does all that hangs over it too
low for a body to wade below: a low deck, a rail. So do the narrow gaps between the stones of
STEPPING_STONES, and there an unseen footing carries the foot from stone to stone. The rim goes round
such a piece and never across it. It stands at most half a unit on the deep side of the true line: less
than a body's radius, so no body's middle comes into deep water.

Level water that lies under other water, a pool under a slanting fall too, is refused: the rim has one
height there. Where deep water meets deep water of another height there is no rim between them, so a
body below the higher one could come into the lower one: check_walk_tiles.py finds that where the
body can walk in, not where it would have to drop.

For whoever comes down inside the rim, `deep_water` writes where deep water is: one small file for the
whole city, that the game asks when a jump ends. It holds the deep points of the rim's grid in rows from
north to south, each row in runs from west to east. All numbers are little-endian:
the header (`WATER_HEADER`), a `RUN` for each run, then for all points in the order of the runs `HEIGHTS`,
the water's surface and the ground under it in steps of 1/`HEIGHT_STEPS` unit, then the SHA-256 of all
before it. Point (row, column) stands at east (column + `PROBE`) / `FINE`, south (row + `PROBE`) / `FINE`.
"""

import hashlib
import struct
from typing import NamedTuple

import numpy as np

from bake_walk_solid import BakeError, Box, part_faces, registered_parts
from check_city_buildings import read_detail
from check_city_full_release import glb_chunks
from check_garden_layout import turning_nodes

UNITS_PER_M = 3.0
BODY_HEIGHT = 1.74 * UNITS_PER_M
DEEP = 0.10 * UNITS_PER_M
RIM_OVER_WATER = 1.5 * UNITS_PER_M
RIM_UNDER_WATER = 1.0
# A body can wade below what hangs higher than this over the water.
WADING_ROOM = BODY_HEIGHT - DEEP
# The rim is drawn through a grid of half a unit, close beside its deep points.
FINE = 2
BESIDE_THE_DEEP_POINT = 0.002
# Level water that lies more than this under other water is a second water. The upward share is that
# of a surface in the finer grid, twice as wide as it is: level is all up to about 44 degrees.
ONE_WATER = 1.0
LEVEL = 0.9
# Where in its square a column of the grid is looked at. The city's edges lie on round numbers, and a
# column on such an edge can fall between two pieces that touch.
PROBE = 0.5137
ALMOST_UPRIGHT = 0.02
AT_ONCE = 10_000
# The ways over the stones in the two ponds, from each lantern tower's door to the bank: east, south.
STEPPING_STONES = (
    ((-36, 254.8), (-35.6, 257.3), (-34.5, 258.8), (-33.2, 260.2), (-31.7, 261.5), (-30.2, 262.6),
     (-28.5, 263.6), (-26.8, 264.5), (-25.1, 265.4), (-23.4, 266.1), (-22.5, 266.5)),
    ((41, 253.8), (41.1, 256.4), (41.1, 258.4), (40.8, 260.4), (40.1, 262.2), (39.0, 263.9),
     (37.7, 265.3), (36.1, 266.6), (34.4, 267.6), (32.6, 268.5), (30.7, 269.2), (29.8, 269.5)),
)
# How far beside the middle of such a way a gap is still one between its stones.
WAY_REACH = 2.2
# The unseen footing: just under the stones' tops, and as far to each side of the middle as a body comes.
FOOTING_HEIGHT = -0.10
FOOTING_REACH = 0.35 * UNITS_PER_M
# Both sides of a gap stand within this of one height.
LEVEL_STONES = 0.10 * UNITS_PER_M
# The two neighbours across a point of the grid, the first as (rows, columns) from it.
ACROSS = ((0, 1), (1, 0), (1, 1), (1, -1))
FLOW = "water/flow.glb"
WATER_MAGIC = b"AFWATER1"
# magic, sum of the city's register, sum of its flowing water, points in a unit, place of a point
# between two lines, height steps in a unit, runs, points
WATER_HEADER = struct.Struct("<8s32s32sIfIII")
# row, first column, points
RUN = np.dtype([("row", "<i4"), ("column", "<i4"), ("points", "<u4")])
HEIGHTS = np.dtype([("surface", "<i4"), ("ground", "<i4")])
HEIGHT_STEPS = 128


class Square(NamedTuple):
    """A piece of the city's plan in whole units: its west and north edge and its size."""
    west: int
    north: int
    wide: int
    deep: int


class Water:
    """Only the water, for `part_faces`: the part of `Obstacles` with the opposite answer."""

    def __init__(self):
        self.turning = turning_nodes()

    def node(self, name):
        return name not in self.turning

    def material(self, name):
        return "water" in name.split(".", 1)[0].rsplit(" | ", 1)[-1].lower()


class Everything:
    """All of a file: the flowing water's has no names."""

    def node(self, _name):
        return True

    def material(self, _name):
        return True


def water_faces(city):
    """The still water of the registered parts and the flowing water, which stands beside them."""
    everywhere = Box(np.full(3, -np.inf), np.full(3, np.inf))
    water = Water()
    for part in registered_parts(city)[1]:
        require_named_materials(city, part)
        yield from part_faces(city, part, water, everywhere)
    raw = (city / FLOW).read_bytes()
    flow = dict(id="flow", translation=[0, 0, 0],
                detail=dict(file=f"../{FLOW}", bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest()))
    yield from part_faces(city, flow, Everything(), everywhere)


def require_named_materials(city, part):
    """Water is known by its material's name alone, and `part_faces` lets through what has none."""
    doc = glb_chunks(read_detail(city, part), part["id"])[0]
    if any("material" not in primitive for mesh in doc.get("meshes", []) for primitive in mesh["primitives"]):
        raise BakeError(f"{part['id']}: a piece without a material, water or not")


def supporting_faces(faces, steepest):
    """Keep faces whose normal has at least this vertical share, in either winding."""
    faces = faces.astype(float)
    a, b, c = faces.transpose(1, 0, 2)
    normal = np.cross(b - a, c - a)
    length = np.linalg.norm(normal, axis=1)
    return faces[(np.abs(normal[:, 1]) >= steepest * length) & (length > 0)]


def surfaces(faces, square, steepest):
    """Every surface over a square's columns: column east and south, height.
    `steepest` is the smallest upward share of a surface's normal that still counts."""
    faces = supporting_faces(faces, steepest)
    plan = faces[:, :, [0, 2]]
    first = (square.west, square.north)
    low = np.maximum(np.ceil(plan.min(1) - PROBE), first).astype(int)
    high = np.minimum(np.floor(plan.max(1) - PROBE), np.add(first, (square.wide, square.deep)) - 1).astype(int)
    span = np.maximum(high - low + 1, 0)
    copies = span.prod(1)
    which = np.repeat(np.arange(len(faces)), copies)
    step = np.arange(len(which)) - np.repeat(np.cumsum(copies) - copies, copies)
    east = low[which, 0] + step % span[which, 0]
    south = low[which, 1] + step // span[which, 0]
    inside, height = heights_at(faces[which], np.stack([east + PROBE, south + PROBE], 1))
    return east[inside], south[inside], height[inside]


def heights_at(faces, plan):
    """Pair each supporting triangle with one (east, south) point. Ignore heights outside it."""
    a, b, c = faces.transpose(1, 0, 2)
    u, v, p = b - a, c - a, plan - a[:, [0, 2]]
    area = u[:, 0] * v[:, 2] - u[:, 2] * v[:, 0]
    s = (p[:, 0] * v[:, 2] - p[:, 1] * v[:, 0]) / area
    t = (u[:, 0] * p[:, 1] - u[:, 2] * p[:, 0]) / area
    inside = (s >= -1e-4) & (t >= -1e-4) & (s + t <= 1 + 1e-4)
    height = a[:, 1] + s * u[:, 1] + t * v[:, 1]
    return inside, height


def fine_surfaces(faces, square, steepest):
    """The same over a grid of half a unit, some faces at a time."""
    fine = Square(*(FINE * line for line in square))
    for start in range(0, len(faces), AT_ONCE):
        yield surfaces(faces[start:start + AT_ONCE] * (FINE, 1, FINE), fine, steepest)


class WaterRim:
    """Lay in all water, then the ground below it, then take the rim's faces."""

    def __init__(self, water, ways=STEPPING_STONES):
        self.ways = ways
        water = list(water)
        if not water:
            self.square = None
            return
        plan = np.concatenate([faces.reshape(-1, 3)[:, [0, 2]] for faces in water])
        west, north = np.floor(plan.min(0)).astype(int) - 2
        wide, deep = np.ceil(plan.max(0)).astype(int) + 2 - (west, north)
        self.square = Square(int(west), int(north), int(wide), int(deep))
        self.level = np.full((deep * FINE, wide * FINE), -np.inf)
        self.ground = np.full(self.level.shape, -np.inf)
        for faces in water:
            for east, south, height in fine_surfaces(faces, self.square, ALMOST_UPRIGHT):
                np.maximum.at(self.level, self.at(east, south), height)
        self.require_one_level(water)

    def require_one_level(self, water):
        """Only level water is asked: the city's own falls lie over themselves where they are steep."""
        for faces in water:
            for east, south, height in fine_surfaces(faces, self.square, LEVEL):
                lower = height < self.level[self.at(east, south)] - ONE_WATER
                if lower.any():
                    raise BakeError(f"water over water near ({east[lower][0] // FINE}, {south[lower][0] // FINE})")

    def at(self, east, south):
        return south - self.square.north * FINE, east - self.square.west * FINE

    def lay_ground(self, faces, square):
        """`square` is the part of the plan that these faces count in."""
        own = self.square and overlap(self.square, square)
        if not own:
            return
        for east, south, height in fine_surfaces(faces, own, ALMOST_UPRIGHT):
            row, column = self.at(east, south)
            low = height <= self.level[row, column] + WADING_ROOM
            np.maximum.at(self.ground, (row[low], column[low]), height[low])

    def is_deep(self):
        wet = np.isfinite(self.level)
        is_deep = np.zeros(self.level.shape, bool)
        is_deep[wet] = self.level[wet] - self.ground[wet] > DEEP
        for way in self.ways:
            is_deep &= ~self.gaps_on(way, is_deep)
            is_deep &= ~self.lone_points_on(way, is_deep)
        return is_deep

    def deep_points_on(self, way, is_deep):
        """The rows and the columns of the deep points close to the middle of `way`."""
        row, column = np.nonzero(is_deep)
        place = np.stack([(column + PROBE) / FINE + self.square.west, (row + PROBE) / FINE + self.square.north], 1)
        near = distance_to(way, place) <= WAY_REACH
        return row[near], column[near]

    def gaps_on(self, way, is_deep):
        """The single deep points between two dry ones of one height, close to the middle of `way`."""
        row, column = self.deep_points_on(way, is_deep)
        is_gap = np.zeros(len(row), bool)
        for rows, columns in ACROSS:  # The grid is two units wider than the water on each side.
            one, other = (row + rows, column + columns), (row - rows, column - columns)
            is_dry = ~is_deep[one] & ~is_deep[other] & np.isfinite(self.ground[one]) & np.isfinite(self.ground[other])
            is_gap[is_dry] |= np.abs(self.ground[one][is_dry] - self.ground[other][is_dry]) <= LEVEL_STONES
        gaps = np.zeros(is_deep.shape, bool)
        gaps[row[is_gap], column[is_gap]] = True
        return gaps

    def lone_points_on(self, way, is_deep):
        """The deep points with dry ones all round, close to the middle of `way`: too narrow for a body. Which
        points are alone is known only once the gaps are dry."""
        row, column = self.deep_points_on(way, is_deep)
        is_alone = np.ones(len(row), bool)
        for rows, columns in ACROSS:
            is_alone &= ~is_deep[row + rows, column + columns] & ~is_deep[row - rows, column - columns]
        alone = np.zeros(is_deep.shape, bool)
        alone[row[is_alone], column[is_alone]] = True
        return alone

    def footing(self):
        """Level faces from the door over all stones of each way that this city's water has."""
        found = [np.zeros((0, 3, 3), "<f4")]
        for way in self.ways:
            door, *stones = np.array(way[:-1], float)
            if self.has_water_at(stones):
                found += [level_strip(start, end) for start, end in zip([door, *stones], stones)]
        return np.concatenate(found)

    def has_water_at(self, places):
        if not self.square:
            return False
        column, row = np.floor((np.array(places) - self.square[:2]) * FINE).astype(int).T
        rows, columns = self.level.shape
        is_inside = (row >= 0) & (row < rows) & (column >= 0) & (column < columns)
        return bool(is_inside.all() and np.isfinite(self.level[row, column]).all())

    def deep_water(self, register, flow):
        """The bytes of the file, for the city with these two sums. Nobody comes down where no ground is."""
        runs, heights = np.zeros(0, RUN), np.zeros(0, HEIGHTS)
        if self.square:
            is_deep = self.is_deep() & np.isfinite(self.ground)
            row, column = np.nonzero(is_deep)
            first = np.flatnonzero((np.diff(row, prepend=-2) != 0) | (np.diff(column, prepend=-2) != 1))
            runs = np.zeros(len(first), RUN)
            runs["row"] = row[first] + self.square.north * FINE
            runs["column"] = column[first] + self.square.west * FINE
            runs["points"] = np.diff(first, append=len(row))
            heights = np.zeros(len(row), HEIGHTS)
            for name, grid in (("surface", self.level), ("ground", self.ground)):
                heights[name] = np.rint(grid[is_deep] * HEIGHT_STEPS)
        header = WATER_HEADER.pack(WATER_MAGIC, register, flow, FINE, PROBE, HEIGHT_STEPS, len(runs), len(heights))
        raw = header + runs.tobytes() + heights.tobytes()
        return raw + hashlib.sha256(raw).digest()

    def faces(self):
        if not self.square:
            return np.zeros((0, 3, 3), "<f4")
        is_deep = self.is_deep()
        lines = shoreline(is_deep)
        row, column = np.floor((lines[:, :2] + lines[:, 2:]) / 2).astype(int).T
        corners = [(row + r, column + c) for r, c in CORNERS]
        level, deep = (np.stack([grid[corner] for corner in corners]) for grid in (self.level, is_deep))
        lowest, highest = np.where(deep, level, np.inf).min(0), np.where(deep, level, -np.inf).max(0)
        ends = [np.stack([(lines[:, i + 1] + PROBE) / FINE + self.square.west, np.zeros(len(lines)),
                          (lines[:, i] + PROBE) / FINE + self.square.north], 1) for i in (0, 2)]
        up = np.array([[0, 1, 0]])
        foot, top = lowest[:, None] - RIM_UNDER_WATER, highest[:, None] + RIM_OVER_WATER
        (low_a, high_a), (low_b, high_b) = ((end + up * foot, end + up * top) for end in ends)
        return np.concatenate([np.stack([low_a, low_b, high_b], 1),
                               np.stack([low_a, high_b, high_a], 1)]).astype("<f4")


def level_strip(start, end):
    """Two faces along the straight line between two places, FOOTING_REACH wide to each side."""
    ahead = end - start
    aside = np.array([-ahead[1], ahead[0]]) * FOOTING_REACH / np.linalg.norm(ahead)
    a, b, c, d = ((east, FOOTING_HEIGHT, south)
                  for east, south in (start + aside, end + aside, end - aside, start - aside))
    return np.array([[a, b, c], [a, c, d]], "<f4")


def distance_to(line, places):
    """How far each place is from a line of several straight pieces."""
    line = np.array(line, float)
    nearest = np.full(len(places), np.inf)
    for start, end in zip(line[:-1], line[1:]):
        ahead = end - start
        share = np.clip((places - start) @ ahead / (ahead @ ahead), 0, 1)
        nearest = np.minimum(nearest, np.linalg.norm(places - start - share[:, None] * ahead, axis=1))
    return nearest


def overlap(one, other):
    west, north = max(one.west, other.west), max(one.north, other.north)
    wide = min(one.west + one.wide, other.west + other.wide) - west
    deep = min(one.north + one.deep, other.north + other.deep) - north
    return Square(west, north, wide, deep) if wide > 0 and deep > 0 else None


# The corners of a small square of the grid, and by which of its sides a line crosses it, for each
# set of deep corners. Side i runs from corner i to the next. Two deep corners across have two lines.
CORNERS = [(0, 0), (0, 1), (1, 1), (1, 0)]
CROSSINGS = {1: [(3, 0)], 2: [(0, 1)], 3: [(3, 1)], 4: [(1, 2)], 5: [(3, 0), (1, 2)], 6: [(0, 2)],
             7: [(3, 2)], 8: [(2, 3)], 9: [(2, 0)], 10: [(0, 1), (2, 3)], 11: [(2, 1)], 12: [(1, 3)],
             13: [(1, 0)], 14: [(0, 3)]}


def shoreline(is_deep):
    """Segments (row, column, row, column) that part the deep points of a grid from the others."""
    rows, columns = np.array(is_deep.shape) - 1
    deep = [is_deep[r:rows + r, c:columns + c] for r, c in CORNERS]
    kind = sum(corner.astype(int) << i for i, corner in enumerate(deep))
    found = [np.zeros((0, 4))]
    for deep_corners, pairs in CROSSINGS.items():
        squares = np.argwhere(kind == deep_corners)
        for pair in pairs:
            found.append(np.concatenate([squares + crossing(side, deep_corners) for side in pair], 1))
    return np.concatenate(found)


def crossing(side, deep_corners):
    """Where the line crosses a side of a small square: beside the side's deep corner."""
    ends = np.array([CORNERS[side], CORNERS[(side + 1) % 4]], float)
    deep, dry = ends if deep_corners >> side & 1 else ends[::-1]
    return deep + BESIDE_THE_DEEP_POINT * (dry - deep)

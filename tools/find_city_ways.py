#!/usr/bin/env python3
"""Finds straight ways for the city's people in each area and writes them as streets.ron.

Run: python3 -B tools/find_city_ways.py CITY --furniture placements.csv > data/home/streets.ron

CITY is a folder with the city's `heights.bin`. Its gardens are read from `garden-layout.json` in
the folder `gardens` beside it, or in the one that `--gardens` names. The furniture is a table of
pieces with their middle in city units, their turn, and their width and depth in real metres. The
walking tiles are read from the folder `walk/cells` beside CITY, or from the one `--tiles` names.

AREAS below says which areas there are, how many people each has and the box its ways lie in. The
ways of the square before the Weigh House were laid by hand and are written as they stand. An area
may have narrow ways (`Width`), where parties walk in single file, and may be found `on_stone`: its
ways then also keep off the cells that the walking tiles show without a free floor, or with deep
water. Its places are judged to the cell as berths.rs judges them (`GameSite`), and the stone
beside its ways is written with the other things.

An area may be linked to the ways of a neighbour (`links`). A link is laid by hand, narrower than
the area's own ways, and checked on the real stone: a cell that is not free, or an end where nobody
can wait, is an error. The people of the neighbour then live with the area (`lives_with`). They
keep their line in AREAS, and with it their numbers, so nobody of the other areas changes.

A way is a straight run over whole map cells, east or south. Every cell of it has ground without a
step for WAY_CELLS to each side and nothing in the way. In the way are furniture, playgrounds and
each plant that reaches between a person's shin and the top of their head. Lower plants are walked
through. One rule holds for all trees, those of the gardens and those of the furniture's table: a
crown that begins above a person's head is walked under, and only the trunk is in the way. Where a
crown begins is read from the model. One that hangs lower, or whose model is not there, is in the
way as a whole: as a circle as wide as the model at its widest. The sheets of earth and moss of the
beds are not looked at: the layout says neither where they lie nor how high.

A run ends on another run or where a party has room to wait. From each longer stretch of open ground
one net of runs is begun and grown, each time by the longest run that joins it. The net that gives
the area's people the most places to wait is taken. The places are counted by the game's own rules,
and only those that a trip leads to from another. They are named on standard error, with a warning
where they are too few for the area's people.

What stands near the ways is written as circles, so that the game lets nobody wait there. The game
proves each area again and says what it carries. The file names the SHA-256 of the walk map, the
gardens' layout, the furniture's table and, for areas on stone, the walking tiles' index and water
it was made from, and a test of the game compares the first two with the installed city. Areas
nearer to each other than the game allows are an error.

Needs NumPy and about three minutes. Errors end it with one line and exit code 2, before
anything is written.
"""

from __future__ import annotations

import argparse
import csv
import itertools
import json
import math
import re
import sys
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, field, replace
from functools import cached_property
from pathlib import Path

import numpy as np

from bake_walk_tiles import unpacked
from check_garden_layout import glb_json, sha256_of
from walk_clearance import Body, have_room
from walk_water import PROBE, RUN, WATER_HEADER, WATER_MAGIC, Square, surfaces


class CannotFindWays(Exception):
    """The input cannot be used, or an area has no way."""


def games_max_step_cm(source: Path) -> int:
    """The highest step between two cells of the walk map that the game lets its people take."""
    found = re.search(r"^const MAX_STEP_CM: u32 = (\d+);", source.read_text(encoding="utf-8"), re.M)
    if not found:
        raise CannotFindWays(f"{source} names no MAX_STEP_CM")
    return int(found[1])


CROWD_SOURCE = Path(__file__).resolve().parents[1] / "crates/aetherfall/src/home/crowd/city.rs"
# The city's walk map as CROWD_SOURCE has it.
NORTH_WEST = (-492, -380)
COLUMNS = 985
MISSING = -32768
MAX_STEP_CM = games_max_step_cm(CROWD_SOURCE)
# City units for one real metre, as in data/home/city_scale.ron.
UNITS_PER_M = 3.0
# From a way's middle to its side: HALF_WIDTH_M in city.rs, and the widest an area may have.
WAY_CELLS = 5
# `berth` in residents.ron: how far a party reaches that waits, and somebody alone, the room between
# two of them, how far past a way's end a place lies, and by how much the ground under it differs.
PARTY_REACH = 1.5 * UNITS_PER_M
ALONE_REACH = 0.506 * UNITS_PER_M
BETWEEN_PARTIES = 0.3 * UNITS_PER_M
ROW = 3.4 * UNITS_PER_M
LEVEL_CM = 60
# A cell of the walk map on the real stone: everything within its half diagonal, from a step a
# person takes over up to the tallest resident's head. A floor lies this near the walk map's height
# and is no steeper than this. The room people need is kept from the cell, as from any gap.
CELL_BODY = Body(0.73, 0.35 * UNITS_PER_M, 2.3 * UNITS_PER_M)
FLOOR_CM = MAX_STEP_CM
STEEPEST = math.cos(math.radians(45))
# The body of a plant is in the way between these heights over the ground.
SHIN = 0.3 * UNITS_PER_M
HEAD = 2.3 * UNITS_PER_M
# A tree's crown begins where its model first reaches farther from its middle than this share of its
# widest. The trunks and branches below the crowns of oaks and olives stay within it.
TRUNK_SHARE = 0.2
# The pieces of the furniture's table that are trees, with the garden species they are made as.
TREES = {"O": "holm-oak-wide"}
# The shortest run or piece of one past a crossing, and how near two that lie side by side may be.
LEAST_RUN = 12
LEAST_APART = 20
# The least room between the ways of two areas: twice REACHES_M in areas.rs.
LEAST_BETWEEN_AREAS = 30
MOST_RUNS = 5
ROUNDING = 1e-4
# A long thing is written as a row of circles, each for no more than this much of its length.
LONGEST_PIECE = 3.0
CIRCLES_IN_A_LINE = 4

Cell = tuple[int, int]
Point = tuple[float, float]
Run = tuple[Cell, Cell]


@dataclass(frozen=True)
class Width:
    """The measures of a way that reaches `cells` from its middle to each side, by the game's rules
    in berths.rs and `is_a_trip` in crowd.rs."""

    cells: int = WAY_CELLS

    def side(self, reach: float) -> float:
        """From a way's middle to a place beside it."""
        return max(self.cells, reach) + reach

    @property
    def clear_of_a_corner(self) -> int:
        """How far from a corner people turn off a way."""
        return 2 * self.cells + 1

    @property
    def least_trip(self) -> int:
        """From one place's turn-off to the next on a trip along one run."""
        return 4 * self.cells

    @property
    def least_trip_to_a_corner(self) -> int:
        """From a corner to each of the two turn-offs on a trip round it."""
        return 2 * self.cells

    @property
    def waits_within(self) -> float:
        """A thing farther from every way than this can touch nobody who waits beside it."""
        return max(self.cells, PARTY_REACH) + 2 * PARTY_REACH + BETWEEN_PARTIES


FULL = Width()
Link = tuple[Run, Width]


@dataclass(frozen=True)
class Area:
    name: str
    people: int
    # West, north, east and south sides of the box its ways lie in.
    box: tuple[int, int, int, int] | None = None
    # Runs laid by hand.
    laid: tuple[Run, ...] = ()
    # `half_width` in areas.rs. Under WAY_CELLS, parties walk in single file and pass nobody.
    width: Width = FULL
    # Whether its ways also keep off what only the walking tiles know: posts, lamps and walls that
    # the walk map has as ground.
    on_stone: bool = False
    # Narrower ways to a neighbour, laid by hand and checked on the real stone.
    links: tuple[Link, ...] = ()
    # The area before this one whose ways its people walk. They have none of their own.
    lives_with: str | None = None


# The free square reaches from about east -54 to 60 and south 46 to 126. One run crosses it north to
# south and goes on up the great stair, two more cross it beside that one, and one joins the three
# across its south and ends a little past the eastern one. No run crosses the stair: a landing is too
# short for a party to wait on, though not for somebody alone. The stair's run ends where its foot's
# ramp is not yet under a waiting party.
SQUARE = Area(
    "the square",
    60,
    laid=(
        ((3, 50), (3, 295)),
        ((-32, 50), (-32, 111)),
        ((36, 50), (36, 111)),
        ((-32, 111), (47, 111)),
    ),
)
# Another number of people in one area gives everybody in the areas after it another number, and so
# other trips: then the stays of all of them are to be counted again (`home::` tests).
AREAS = (
    SQUARE,
    # Its link leads south past the front of the greenhouse and on down the lane.
    Area(
        "the north-west field",
        30,
        (-445, -330, -190, -181),
        links=((((-295, -234), (-295, -185)), Width(2)),),
    ),
    Area("the west field", 15, (-450, 30, -300, 170)),
    # The next three have so few places that a few more people would stand for minutes, or find none.
    # The terrace's link leads round the corner to the yard west of it.
    Area(
        "the north-east terrace",
        6,
        (226, -336, 405, -251),
        links=(
            (((341, -302), (341, -289)), Width(2)),
            (((317, -289), (341, -289)), Width(2)),
            (((317, -289), (317, -283)), Width(2)),
            (((303, -283), (317, -283)), Width(2)),
        ),
    ),
    Area("the court before the Cradle", 3, (137, -42, 345, 60)),
    Area("the south-west water side", 7, (-215, 214, -110, 310)),
    # Narrow ground where only a few spots have room to wait, found on the real stone. A few too
    # many people here and, with some numberings, two take each other's last place and stand for
    # good: keep these counts unless the timetable is replayed. New areas go at the end, so the
    # people of those before them keep their numbers and trips.
    Area("the north-west corner", 4, (-428, -222, -372, -195), width=Width(3), on_stone=True),
    Area("the north walk east", 2, (55, -250, 112, -222), width=Width(2), on_stone=True),
    Area("the north walk west", 2, (-68, -252, -20, -230), width=Width(2), on_stone=True),
    Area(
        "the lane west of the Compass Vault",
        2,
        (122, -135, 168, -115),
        width=Width(2),
        on_stone=True,
    ),
    Area("the far south-east lane", 2, (392, 135, 425, 162), width=Width(2), on_stone=True),
    Area("the north-east yard", 2, lives_with="the north-east terrace"),
    Area("the north-west passage", 1, (-170, -212, -136, -192), width=Width(2), on_stone=True),
    Area("the far west yard", 2, (-410, -156, -378, -128), width=Width(2), on_stone=True),
    Area("the lane below the north-west field", 1, lives_with="the north-west field"),
    Area(
        "the walk east of the Compass Vault",
        1,
        (282, -106, 296, -80),
        width=Width(2),
        on_stone=True,
    ),
    Area("the west approach to the square", 1, (-145, 68, -121, 84), width=Width(2), on_stone=True),
)


@dataclass(frozen=True)
class Circle:
    """Ground that something stands on, in city units."""

    east: float
    south: float
    radius: float

    def lies_in(self, other: Circle) -> bool:
        apart = math.hypot(other.east - self.east, other.south - self.south)
        return apart + self.radius <= other.radius

    def as_written(self) -> Circle:
        """In tenths, as streets.ron has it, and no smaller for it."""
        moved = math.hypot(0.05, 0.05)
        radius = math.ceil((self.radius + moved) * 10) / 10
        return Circle(round(self.east, 1), round(self.south, 1), radius)


@dataclass(frozen=True)
class Ground:
    """The walk map: one height in centimetres for each city unit east and south."""

    heights_cm: np.ndarray
    north_west: Cell = NORTH_WEST

    @staticmethod
    def read(path: Path) -> Ground:
        cells = np.frombuffer(path.read_bytes(), "<i2")
        if not cells.size or cells.size % COLUMNS:
            raise CannotFindWays(f"{path} has no whole rows of {COLUMNS} cells")
        return Ground(cells.reshape(-1, COLUMNS).astype(np.int32))

    def height_at(self, east: float, south: float) -> float | None:
        column = math.floor(east) - self.north_west[0]
        row = math.floor(south) - self.north_west[1]
        rows, columns = self.heights_cm.shape
        if not (0 <= row < rows and 0 <= column < columns):
            return None
        height = self.heights_cm[row, column]
        return None if height == MISSING else float(height) / 100.0


@dataclass(frozen=True)
class Stone:
    """The walking tiles: the city's real stone and deep water."""

    tiles: Path

    def blocked(self, ground: Ground, box: tuple[int, int, int, int]) -> np.ndarray:
        """The cells of the box with ground on the walk map but no free floor there, or with deep
        water."""
        blocked = np.zeros(ground.heights_cm.shape, bool)
        column, row = ground.north_west
        west, north, east, south = box
        rows, columns = blocked.shape
        inside = np.s_[
            max(0, north - row) : min(rows, south - row + 1),
            max(0, west - column) : min(columns, east - column + 1),
        ]
        blocked[inside] = ground.heights_cm[inside] != MISSING
        for faces, square in self._tiles_in(box):
            free_east, free_south = floors_with_room(faces, square, ground)
            blocked[free_south - row, free_east - column] = False
        return blocked | (self._deep_water(ground) & (ground.heights_cm != MISSING))

    def _tiles_in(self, box: tuple[int, int, int, int]) -> Iterator[tuple[np.ndarray, Square]]:
        index = json.loads((self.tiles / "cells.json").read_text(encoding="utf-8"))
        size = index["cell_units"]
        digest = bytes.fromhex(index["register_sha256"])
        west, north, east, south = box
        for entry in index["cells"]:
            cell = (entry["east"], entry["south"])
            square = Square(cell[0] * size, cell[1] * size, size, size)
            apart = (
                square.west > east
                or square.west + size <= west
                or square.north > south
                or square.north + size <= north
            )
            if not apart:
                raw = (self.tiles / entry["file"]).read_bytes()
                yield unpacked(raw, digest, cell).astype(float), square

    def _deep_water(self, ground: Ground) -> np.ndarray:
        raw = (self.tiles / "deep.water").read_bytes()
        magic, _, _, fine, probe, _, count, _ = WATER_HEADER.unpack_from(raw)
        if magic != WATER_MAGIC:
            raise CannotFindWays(f"{self.tiles / 'deep.water'} is no water file")
        deep = np.zeros(ground.heights_cm.shape, bool)
        column, row = ground.north_west
        rows, columns = deep.shape
        for run in np.frombuffer(raw, RUN, count, WATER_HEADER.size):
            south = math.floor((run["row"] + probe) / fine) - row
            first = math.floor((run["column"] + probe) / fine) - column
            last = math.floor((run["column"] + run["points"] - 1 + probe) / fine) - column
            if 0 <= south < rows:
                deep[south, max(0, first) : max(0, last + 1)] = True
        return deep


def floors_with_room(
    faces: np.ndarray, square: Square, ground: Ground
) -> tuple[np.ndarray, np.ndarray]:
    """East and south of the columns of the square with a free floor at the walk map's height.
    A floor with another at most a step over it is not stood on."""
    east, south, up = surfaces(faces, square, STEEPEST)
    order = np.lexsort((up, south, east))
    east, south, up = east[order], south[order], up[order]
    covered = np.zeros(len(up), bool)
    covered[:-1] = (
        (east[1:] == east[:-1]) & (south[1:] == south[:-1]) & (np.diff(up) <= CELL_BODY.step)
    )
    column, row = ground.north_west
    rows, columns = ground.heights_cm.shape
    on_map = (row <= south) & (south < row + rows) & (column <= east) & (east < column + columns)
    east, south, up, covered = east[on_map], south[on_map], up[on_map], covered[on_map]
    heights_cm = ground.heights_cm[south - row, east - column]
    level = ~covered & (heights_cm != MISSING) & (np.abs(up * 100 - heights_cm) <= FLOOR_CM)
    east, south, up = east[level], south[level], up[level]
    # `surfaces` probes a column a little past its north-west corner.
    feet = np.stack([east + PROBE, up, south + PROBE], 1)
    free = have_room(faces, feet, CELL_BODY)
    return east[free], south[free]


def stone_circles(blocked: np.ndarray, ground: Ground) -> list[Circle]:
    """A circle in the middle of each blocked cell that lies beside one that is not. A way that
    keeps off blocked cells clears it, and nobody can wait past it without meeting it."""
    padded = np.pad(blocked, 1)
    inner = padded[:-2, 1:-1] & padded[2:, 1:-1] & padded[1:-1, :-2] & padded[1:-1, 2:]
    column, row = ground.north_west
    return [
        Circle(float(x) + column + 0.5, float(z) + row + 0.5, 0.4)
        for z, x in zip(*np.nonzero(blocked & ~inner))
    ]


def furniture_circles(rows: list[dict[str, str]]) -> list[Circle]:
    """The ground under each piece of furniture, also where it is only reserved."""
    circles = []
    for row in rows:
        try:
            middle = float(row["east"]), float(row["south"])
            turn = float(row["yaw_rad"])
            width, depth = (float(row[key]) * UNITS_PER_M for key in ("width_m", "depth_m"))
        except (KeyError, TypeError, ValueError) as error:
            name = row.get("id", "without a name")
            fault = f"the piece of furniture {name} is not readable: {error}"
            raise CannotFindWays(fault) from error
        circles += rectangle_circles(middle, turn, width, depth)
    return circles


def rectangle_circles(
    middle: tuple[float, float], turn: float, width: float, depth: float
) -> list[Circle]:
    """Circles that cover a rectangle turned about its middle."""
    # Its width lies along the first of these when it is not the shorter side.
    along = (math.cos(turn), -math.sin(turn))
    if depth > width:
        width, depth = depth, width
        along = (math.sin(turn), math.cos(turn))
    pieces = max(1, math.ceil(width / max(depth, LONGEST_PIECE)))
    length = width / pieces
    offsets = ((piece + 0.5) * length - width / 2 for piece in range(pieces))
    radius = math.hypot(length, depth) / 2
    return [
        Circle(middle[0] + along[0] * offset, middle[1] + along[1] * offset, radius)
        for offset in offsets
    ]


@dataclass(frozen=True)
class Crown:
    """Where a tree's crown begins and how wide its trunk is below that, in its model's units."""

    begins: float
    trunk: float

    @staticmethod
    def of(corners: np.ndarray, faces: np.ndarray) -> Crown:
        """From the model's corners (x, y, z) and the three corners of each face."""
        height = corners[:, 1]
        off = np.hypot(corners[:, 0], corners[:, 2])
        of_the_crown = (off[faces] > TRUNK_SHARE * off.max()).any(axis=1)
        begins = float(height[faces[of_the_crown]].min())
        return Crown(begins, float(off[height < begins].max(initial=0.0)))

    @staticmethod
    def read(model: Path) -> Crown | None:
        """The crown of a plant's model, or none where there is no such file."""
        if not model.is_file():
            return None
        data = model.read_bytes()
        document = glb_json(data)
        (mesh,) = document["meshes"]
        (primitive,) = mesh["primitives"]
        corners = accessor(document, data, primitive["attributes"]["POSITION"])
        return Crown.of(corners, accessor(document, data, primitive["indices"]).reshape(-1, 3))


def accessor(document: dict, data: bytes, index: int) -> np.ndarray:
    """The rows of a GLB's accessor. The plants' models have only these two number types."""
    of = document["accessors"][index]
    kind = {5125: "<u4", 5126: "<f4"}[of["componentType"]]
    width = {"SCALAR": 1, "VEC3": 3}[of["type"]]
    view = document["bufferViews"][of["bufferView"]]
    json_bytes = int.from_bytes(data[12:16], "little")
    # Past the file's head, the JSON and the heads of the two chunks.
    start = 28 + json_bytes + view.get("byteOffset", 0) + of.get("byteOffset", 0)
    stride = view.get("byteStride", 4 * width)
    return np.ndarray((of["count"], width), kind, data, start, (stride, 4))


def crowns_in(gardens: Path, layout: dict) -> dict[str, Crown | None]:
    models = gardens / "species" / "detail"
    crowns = {name: Crown.read(models / f"{name}.glb") for name in layout["species"]}
    for name in (name for name, crown in crowns.items() if crown is None):
        print(f"find_city_ways: no model of {name}: it counts with its whole width", file=sys.stderr)
    return crowns


def trees_among(rows: list[dict[str, str]], species: dict) -> list[dict]:
    """The trees of the furniture's table as plants of the gardens."""
    return [
        tree_of(row, TREES[row["piece"]], species) for row in rows if row.get("piece") in TREES
    ]


def tree_of(row: dict[str, str], name: str, species: dict) -> dict:
    try:
        high = float(row["height_m"]) * UNITS_PER_M / species[name]["detail"]["height"]
        return {
            "species": name,
            "east": float(row["east"]),
            "south": float(row["south"]),
            "elevation": {"detail": float(row["elevation"])},
            "scale": {"detail": [float(row["lateral_scale"]), high]},
        }
    except (KeyError, TypeError, ValueError) as error:
        fault = f"the tree {row.get('id', 'without a name')} is not readable: {error!r}"
        raise CannotFindWays(fault) from error


def plant_circles(
    plants: list[dict], species: dict, crowns: dict[str, Crown | None], ground: Ground
) -> list[Circle]:
    """The ground under each plant whose body is in a person's way."""
    circles = []
    for plant in plants:
        name = plant["species"]
        if name.startswith("bed-"):
            continue
        height = ground.height_at(plant["east"], plant["south"])
        circle = plant_circle(plant, species[name], crowns[name], height)
        if circle is not None:
            circles.append(circle)
    return circles


def plant_circle(
    plant: dict, species: dict, crown: Crown | None, ground_height: float | None
) -> Circle | None:
    """A plant's circle, or none where people walk through or under all of it.

    A plant beside the walk map, such as in a raised bed, is judged by its own foot.
    """
    model = species["detail"]
    wide, high = plant["scale"]["detail"]
    foot = plant["elevation"]["detail"]
    over_ground = foot - (foot if ground_height is None else ground_height)
    lowest = over_ground + model["base"] * high
    highest = lowest + model["height"] * high
    if highest <= SHIN or lowest >= HEAD:
        return None
    is_walked_under = crown is not None and over_ground + crown.begins * high >= HEAD
    radius = crown.trunk if is_walked_under else model["radius"]
    return Circle(plant["east"], plant["south"], radius * wide)


def nothing_within(
    keeps: float, ground: Ground, circles: list[Circle], off_cell: Point = (0.0, 0.0)
) -> np.ndarray:
    """The cells that lie `keeps` or more from every circle, measured from the point `off_cell` in
    each."""
    free = np.ones(ground.heights_cm.shape, bool)
    rows, columns = free.shape
    for circle in circles:
        reach = circle.radius + keeps
        east = circle.east - ground.north_west[0] - off_cell[0]
        south = circle.south - ground.north_west[1] - off_cell[1]
        first_row = max(0, math.ceil(south - reach))
        last_row = min(rows - 1, math.floor(south + reach))
        first = max(0, math.ceil(east - reach))
        last = min(columns - 1, math.floor(east + reach))
        if first_row > last_row or first > last:
            continue
        down, across = np.ogrid[first_row : last_row + 1, first : last + 1]
        near = (across - east) ** 2 + (down - south) ** 2 < reach**2
        free[first_row : last_row + 1, first : last + 1] &= ~near
    return free


def any_within(faults: np.ndarray, rows: tuple[int, int], columns: tuple[int, int]) -> np.ndarray:
    """For each cell, whether a fault lies from the first to the last of these rows and columns
    counted from it. Beyond the map's edge all is a fault."""
    reach = WAY_CELLS + 1
    edged = np.pad(faults, reach, constant_values=True)
    # The faults north and west of each cell, so that four of these count any rectangle.
    sums = np.pad(edged.astype(np.int32).cumsum(0).cumsum(1), ((1, 0), (1, 0)))

    def corner(row: int, column: int) -> np.ndarray:
        height, width = faults.shape
        return sums[
            reach + row : reach + row + height,
            reach + column : reach + column + width,
        ]

    (north, south), (west, east) = rows, columns
    count = (
        corner(south + 1, east + 1)
        - corner(north, east + 1)
        - corner(south + 1, west)
        + corner(north, west)
    )
    return count > 0


def without_steps(ground: Ground, before: int, after: int) -> np.ndarray:
    """The cells with ground and without a step for `before` cells north and west of them and
    `after` cells south and east."""
    heights = ground.heights_cm
    has_ground = heights != MISSING
    faults = any_within(~has_ground, (-before, after), (-before, after))
    # Two cells that touch, the second one this far south and east of the first.
    for south, east in ((0, 1), (1, -1), (1, 0), (1, 1)):
        rows, columns = heights.shape
        first = np.s_[: rows - south, max(0, -east) : columns - max(0, east)]
        second = np.s_[south:, max(0, east) : columns + min(0, east)]
        steps = np.zeros(heights.shape, bool)
        steps[first] = (
            (np.abs(heights[first] - heights[second]) > MAX_STEP_CM)
            & has_ground[first]
            & has_ground[second]
        )
        faults |= any_within(
            steps, (-before, after - south), (-before - min(0, east), after - max(0, east))
        )
    return ~faults


def level_ground(ground: Ground, reach: int) -> np.ndarray:
    """The cells round whose north-west corner people stand level who reach `reach` cells to each
    side of it."""

    def widest(cells: np.ndarray) -> np.ndarray:
        for axis in (0, 1):
            edge = [(0, 0), (0, 0)]
            edge[axis] = (reach, reach - 1)
            padded = np.pad(cells, edge, mode="edge")
            cells = np.lib.stride_tricks.sliding_window_view(padded, 2 * reach, axis=axis)
            cells = cells.max(axis=-1)
        return cells

    heights = ground.heights_cm
    return widest(heights) + widest(-heights) <= LEVEL_CM


@dataclass(frozen=True)
class Line:
    """A run along one row or column. `along` is 0 where it leads east, 1 where it leads south."""

    along: int
    at: int
    start: int
    end: int
    width: Width = FULL

    @property
    def length(self) -> int:
        return self.end - self.start

    @property
    def ends(self) -> tuple[int, int]:
        return self.start, self.end

    def point(self, along: float, aside: float = 0) -> Point:
        """The point `along` its row or column and `aside` of it."""
        return (along, self.at + aside) if self.along == 0 else (self.at + aside, along)

    @property
    def run(self) -> Run:
        return self.point(self.start), self.point(self.end)

    def crosses(self, other: Line) -> bool:
        return (
            self.along != other.along
            and self.start <= other.at <= self.end
            and other.start <= self.at <= other.end
        )

    def distance_to(self, point: Point) -> float:
        along, aside = point if self.along == 0 else (point[1], point[0])
        past = max(self.start - along, 0, along - self.end)
        return math.hypot(past, aside - self.at)

    def pieces(self, net: list[Line]) -> list[Line]:
        """The line cut where the others of the net cross it."""
        cuts = sorted({*self.ends, *(other.at for other in net if other.crosses(self))})
        return [replace(self, start=start, end=end) for start, end in zip(cuts, cuts[1:])]


@dataclass(frozen=True)
class Place:
    """Where somebody waits: they turn off the way at `turn` and go straight to `at`."""

    turn: Point
    at: Point
    reach: float

    def distance_to(self, point: Point) -> float:
        """From the way in to the point. It is straight east or south."""
        off = (
            max(min(turn, at) - other, 0, other - max(turn, at))
            for turn, at, other in zip(self.turn, self.at, point)
        )
        return math.hypot(*off)

    def is_clear_of(self, other: Place) -> bool:
        reaches = self.reach + other.reach
        return (
            math.dist(self.at, other.at) >= reaches + BETWEEN_PARTIES
            and self.distance_to(other.at) >= reaches - ROUNDING
            and other.distance_to(self.at) >= reaches - ROUNDING
        )


def places_beside(line: Line, along: float, reach: float) -> list[Place]:
    """The places on both sides of the line, the northern or western one first."""
    side = line.width.side(reach)
    return [
        Place(line.point(along), line.point(along, aside), reach) for aside in (-side, side)
    ]


def has_room_before_its_end(line: Line) -> bool:
    """Whether a party may turn off ROW before one end without coming too near to the other."""
    return ROW <= line.length - line.width.clear_of_a_corner


def places_at_end(line: Line, end: int) -> list[Place]:
    """Where the game tries to let a party wait at a dead end: past it, then beside it and, on a
    longer line, beside that a little before its end, on the right hand first."""
    out = 1 if end == line.end else -1
    places = [Place(line.point(end), line.point(end + out * ROW), PARTY_REACH)]
    # Seen from the end the right hand is south of a line that leads east from it.
    right_is_first = (out == 1) == (line.along == 0)
    backs = (0, ROW) if has_room_before_its_end(line) else (0,)
    for back in backs:
        beside = places_beside(line, end - out * back, PARTY_REACH)
        places += beside if right_is_first else beside[::-1]
    return places


@dataclass(frozen=True)
class Footing:
    """Where people of one reach may be: `open` are the cells their way in may pass over, and
    `level` those round which they stand level."""

    open: np.ndarray
    level: np.ndarray


@dataclass(frozen=True)
class Site:
    """Where in the city ways and places may lie."""

    ground: Ground
    circles: list[Circle]
    width: Width
    # The cells a way may pass over.
    open: np.ndarray
    # By reach: a party has a way's half width to each side of its way in, somebody alone only
    # their own reach.
    footings: dict[float, Footing]
    # The maps of `_is_clear_at` so far.
    clear: dict[tuple[float, Point], np.ndarray] = field(default_factory=dict)
    # The answers of `carried_at_end` so far.
    known: dict[tuple[int, int, int, bool, bool], list[Place]] = field(default_factory=dict)

    @staticmethod
    def of(ground: Ground, circles: list[Circle], width: Width = FULL) -> Site:
        alone = math.ceil(ALONE_REACH)
        party = max(width.cells, math.ceil(PARTY_REACH))
        party_keeps = max(width.cells, PARTY_REACH + BETWEEN_PARTIES)
        footings = {
            PARTY_REACH: Footing(
                without_steps(ground, party, party)
                & nothing_within(party_keeps, ground, circles),
                level_ground(ground, math.ceil(PARTY_REACH)),
            ),
            ALONE_REACH: Footing(
                without_steps(ground, alone, alone - 1)
                & nothing_within(ALONE_REACH + BETWEEN_PARTIES, ground, circles),
                level_ground(ground, alone),
            ),
        }
        # A single walker travels halfway between the centre and the side.
        # On the narrowest ways the widest adult extends past that side.
        way_keeps = max(width.cells + PARTY_REACH + BETWEEN_PARTIES - WAY_CELLS,
                        width.cells * .5 + ALONE_REACH)
        open_cells = without_steps(ground, width.cells, width.cells) & nothing_within(
            way_keeps, ground, circles
        )
        return Site(ground, circles, width, open_cells, footings)

    def carries(self, place: Place) -> bool:
        """Whether the ground carries people on their way in and level in their place, and nothing
        there touches them."""
        footing = self.footings[place.reach]
        level = tuple(math.floor(part + 0.5) for part in place.at)
        return self._has(footing.level, level) and all(
            self._has(footing.open, cell) for cell in cells_between(place.turn, place.at)
        ) and self._is_clear_at(place)

    def _is_clear_at(self, place: Place) -> bool:
        """Whether everything keeps its room to where people wait. That lies between the cells, but
        there are few ways to lie: one map of free cells answers for all that lie alike."""
        cell = tuple(math.floor(part) for part in place.at)
        off_cell = tuple(round(part - whole, 6) for part, whole in zip(place.at, cell))
        key = (place.reach, off_cell)
        if key not in self.clear:
            keeps = place.reach + BETWEEN_PARTIES
            self.clear[key] = nothing_within(keeps, self.ground, self.circles, off_cell)
        return self._has(self.clear[key], cell)

    def _has(self, cells: np.ndarray, cell: Cell) -> bool:
        column, row = (cell[axis] - self.ground.north_west[axis] for axis in (0, 1))
        rows, columns = cells.shape
        return 0 <= row < rows and 0 <= column < columns and bool(cells[row, column])

    def carried_at_end(self, line: Line, end: int) -> list[Place]:
        key = (line.along, line.at, end, end == line.end, has_room_before_its_end(line))
        if key not in self.known:
            self.known[key] = [place for place in places_at_end(line, end) if self.carries(place)]
        return self.known[key]

    def has_room_at(self, line: Line, end: int, net: list[Line]) -> bool:
        """Whether a party may wait at this end, off every way of the net."""
        return any(is_off_ways(place, net) for place in self.carried_at_end(line, end))

    def has_room_for_all(self, net: list[Line]) -> bool:
        """Whether parties may wait at all the net's dead ends at once. This rougher site does
        not ask: the ways of the areas found by it are to stay as they are."""
        return True


@dataclass(frozen=True)
class GameSite(Site):
    """A site that judges a place to the cell as berths.rs does, and takes a run only when all its
    dead ends have their places at once. `Site` judges by a rougher measure."""

    def carries(self, place: Place) -> bool:
        return (
            self._is_level(place) and self._is_supported(place) and self._keeps_off_things(place)
        )

    def has_room_for_all(self, net: list[Line]) -> bool:
        return stops_at_dead_ends(self, net) is not None

    def _is_level(self, place: Place) -> bool:
        heights = self._heights_within((place.at,), place.reach)
        return heights is not None and int(heights.max() - heights.min()) <= LEVEL_CM

    def _is_supported(self, place: Place) -> bool:
        """Whether the walk map carries the way in: a party has the way's half width to each side
        of it, somebody alone only their own reach."""
        side = max(self.width.cells, place.reach) if place.reach == PARTY_REACH else place.reach
        heights = self._heights_within((place.turn, place.at), side)
        return heights is not None and not has_a_step(heights)

    def _heights_within(self, points: tuple[Point, ...], side: float) -> np.ndarray | None:
        """The heights of the cells within `side` of the box round the points, or none where one of
        them has no ground."""
        (west, east), (north, south) = (
            (math.floor(min(part) - side) - corner, math.floor(max(part) + side) - corner)
            for part, corner in zip(zip(*points), self.ground.north_west)
        )
        rows, columns = self.ground.heights_cm.shape
        if west < 0 or north < 0 or east >= columns or south >= rows:
            return None
        heights = self.ground.heights_cm[north : south + 1, west : east + 1]
        return None if (heights == MISSING).any() else heights

    @cached_property
    def _things(self) -> np.ndarray:
        """East, south and radius of each thing, a column each."""
        things = [(one.east, one.south, one.radius) for one in self.circles]
        return np.array(things).reshape(-1, 3).T

    def _keeps_off_things(self, place: Place) -> bool:
        """The people in the place keep their room to every thing, and their way in, which is
        straight east or south, stays out of it."""
        east, south, radius = self._things
        apart = np.hypot(east - place.at[0], south - place.at[1])
        (west, far_east), (north, far_south) = (sorted(pair) for pair in zip(place.turn, place.at))
        off_way = np.hypot(
            east - np.clip(east, west, far_east), south - np.clip(south, north, far_south)
        )
        return bool(
            (apart >= place.reach + radius + BETWEEN_PARTIES).all()
            and (off_way >= place.reach + radius - ROUNDING).all()
        )


def has_a_step(heights: np.ndarray) -> bool:
    """Whether two cells that touch, also at a corner, differ by more than a step."""
    pairs = (
        (heights[:, 1:], heights[:, :-1]),
        (heights[1:, :], heights[:-1, :]),
        (heights[1:, 1:], heights[:-1, :-1]),
        (heights[1:, :-1], heights[:-1, 1:]),
    )
    return any((np.abs(one - other) > MAX_STEP_CM).any() for one, other in pairs)


def cells_between(one: Point, other: Point) -> Iterator[Cell]:
    (west, east), (north, south) = (
        sorted((math.floor(a), math.floor(b))) for a, b in zip(one, other)
    )
    return ((x, z) for x in range(west, east + 1) for z in range(north, south + 1))


def is_off_ways(place: Place, net: list[Line]) -> bool:
    apart = place.reach - ROUNDING
    return all(line.distance_to(place.at) >= line.width.cells + apart for line in net)


@dataclass(frozen=True)
class Stop:
    """A place with the lane it lies beside and the end of the lane it is reached from."""

    place: Place
    lane: int
    node: Cell
    width: Width = FULL

    def is_a_trip_to(self, other: Stop) -> bool:
        """The game's rule for which places a trip may join."""
        turns = self.place.turn, other.place.turn
        if self.lane == other.lane:
            return math.dist(*turns) >= self.width.least_trip
        if self.node == other.node:
            least = self.width.least_trip_to_a_corner
            return all(math.dist(self.node, turn) >= least for turn in turns)
        return True


def places_on(site: Site, net: list[Line]) -> tuple[int, int]:
    """How many places for parties and for people alone the game finds on the net that a trip leads
    to. None at all when a dead end has no place left."""
    stops = stops_on(site, net)
    for_parties = joined_by_trips([stop for stop in stops if stop.place.reach == PARTY_REACH])
    for_alone = [
        stop
        for stop in stops
        if stop.place.reach == ALONE_REACH and any(map(stop.is_a_trip_to, for_parties))
    ]
    return len(for_parties), len(for_alone)


def joined_by_trips(stops: list[Stop]) -> list[Stop]:
    """The most stops of which each can be reached from each other by trips. One that no trip
    leads to is not even joined to itself."""
    left, most = list(stops), []
    while left:
        joined = [left.pop()]
        for stop in joined:
            near = [other for other in left if stop.is_a_trip_to(other)]
            left = [other for other in left if other not in near]
            joined += near
        if len(joined) > max(1, len(most)):
            most = joined
    return most


def stops_on(site: Site, net: list[Line]) -> list[Stop]:
    """The places the game finds on the net, by its own order and rules in berths.rs. None at all
    when a dead end has no place left."""
    lanes, dead = lanes_and_dead_ends(net)
    stops = stops_at_dead_ends(site, net)
    if stops is None:
        return []
    for reach in (PARTY_REACH, ALONE_REACH):
        for index, lane in enumerate(lanes):
            clear = lane.width.clear_of_a_corner
            turns = range(lane.start + clear, lane.end - clear + 1)
            # The game goes along a lane from the end that is not a dead one.
            is_reversed = lane.run[0] in dead
            for along in reversed(turns) if is_reversed else turns:
                places = places_beside(lane, along, reach)
                is_left_first = is_reversed == (lane.along == 0)
                places = places[::-1] if is_left_first else places
                stops += free_stops(site, net, stops, places, index, lane.run[is_reversed])
    return stops


def lanes_and_dead_ends(net: list[Line]) -> tuple[list[Line], list[Cell]]:
    """The net cut at its crossings, and the ends that no other lane goes on from."""
    lanes = [piece for line in in_order(net) for piece in line.pieces(net)]
    nodes = list(dict.fromkeys(cell for lane in lanes for cell in lane.run))
    return lanes, [node for node in nodes if sum(node in lane.run for lane in lanes) == 1]


def stops_at_dead_ends(site: Site, net: list[Line]) -> list[Stop] | None:
    """The places at the net's dead ends, or none where one of them has no room left."""
    lanes, dead = lanes_and_dead_ends(net)
    stops: list[Stop] = []
    for node in dead:
        index, lane = next((i, lane) for i, lane in enumerate(lanes) if node in lane.run)
        end = lane.ends[lane.run.index(node)]
        taken = free_stops(site, net, stops, site.carried_at_end(lane, end), index, node)
        if not taken:
            return None
        stops += taken
    return stops


def free_stops(
    site: Site, net: list[Line], stops: list[Stop], places: list[Place], lane: int, node: Cell
) -> list[Stop]:
    """Those of the places that the site carries, off the ways and clear of the others."""
    taken: list[Stop] = []
    for place in places:
        is_free = is_off_ways(place, net) and all(
            place.is_clear_of(stop.place) for stop in (*stops, *taken)
        )
        if is_free and site.carries(place):
            taken.append(Stop(place, lane, node, site.width))
    return taken


def in_order(net: list[Line]) -> list[Line]:
    return sorted(net, key=lambda line: line.run)


def stretches_in(site: Site, area: Area) -> list[Line]:
    """Every stretch of open cells in the area's box that is long enough for a run."""
    west, north, east, south = area.box
    column, row = site.ground.north_west
    cells = site.open[north - row : south - row + 1, west - column : east - column + 1]
    ways = ((cells, north, west), (cells.T, west, north))
    return [
        Line(along, first_at + index, first + start, first + end, site.width)
        for along, (lines, first_at, first) in enumerate(ways)
        for index, line in enumerate(lines)
        for start, end in open_stretches(line)
        if end - start >= LEAST_RUN
    ]


def open_stretches(line: np.ndarray) -> list[tuple[int, int]]:
    """The first and last index of each unbroken stretch."""
    edges = np.flatnonzero(np.diff(np.concatenate(([False], line, [False])).astype(np.int8)))
    return [(int(start), int(end) - 1) for start, end in zip(edges[::2], edges[1::2])]


def longest_run(site: Site, stretch: Line, net: list[Line]) -> Line | None:
    """The longest run in the stretch that joins the net, or none. Each of its ends lies on a way of
    the net or has room for a party that waits, and it takes no room from the others."""
    crossed = {line.at for line in net if stretch.crosses(line)}
    if net and not crossed:
        return None

    def can_end(end: int, line: Line) -> bool:
        return end in crossed or site.has_room_at(line, end, net)

    first, last, least = stretch.start, stretch.end, LEAST_RUN
    starts = [
        start
        for start in range(first, last - least + 1)
        if can_end(start, replace(stretch, start=start, end=last))
    ]
    ends = [
        end
        for end in range(first + least, last + 1)
        if can_end(end, replace(stretch, start=first, end=end))
    ]
    lines = [
        replace(stretch, start=start, end=end)
        for start in starts
        for end in ends
        if end - start >= least
    ]
    lines.sort(key=lambda line: (-line.length, line.start))
    fitting = (line for line in lines if joins(line, net) and leaves_room(site, [*net, line]))
    return next(fitting, None)


def joins(line: Line, net: list[Line]) -> bool:
    """Whether the line meets the net, and each way it meets at an end of one of the two or well
    away from it, and has a waiting party's room to every way beside it."""
    if net and not any(line.crosses(other) for other in net):
        return False
    return all(
        meets_well(line, other) if line.crosses(other) else is_apart(line, other) for other in net
    )


def meets_well(line: Line, other: Line) -> bool:
    def is_well_within(at: int, ends: tuple[int, int]) -> bool:
        nearest = min(abs(at - end) for end in ends)
        return nearest == 0 or nearest >= LEAST_RUN

    return is_well_within(other.at, line.ends) and is_well_within(line.at, other.ends)


def is_apart(line: Line, other: Line) -> bool:
    if line.along != other.along:
        return min(other.distance_to(end) for end in line.run) >= LEAST_RUN and (
            min(line.distance_to(end) for end in other.run) >= LEAST_RUN
        )
    overlap = min(line.end, other.end) - max(line.start, other.start)
    return overlap < -LEAST_RUN or abs(line.at - other.at) >= LEAST_APART


def leaves_room(site: Site, net: list[Line]) -> bool:
    """Whether parties may wait at every end of the net that lies on no other way, all at once."""
    has_room_at_each_end = all(
        site.has_room_at(piece, end, net)
        for line in net
        for piece in line.pieces(net)
        for end in piece.ends
        if not any(other.crosses(line) and other.at == end for other in net)
    )
    return has_room_at_each_end and site.has_room_for_all(net)


def net_in(site: Site, area: Area) -> list[Line]:
    """The best net of those that begin with the longest run of a stretch at least a third as long
    as the longest one: with two parties' places for every three people, as far as there are so
    many, and then with the most places of both sizes."""
    stretches = sorted(stretches_in(site, area), key=lambda line: -line.length)
    firsts = [line for line in stretches if line.length * 3 >= stretches[0].length]
    nets = [net for first in firsts for net in growing_nets(site, stretches, first)]

    def worth(net: list[Line]) -> tuple[int, int]:
        for_parties, for_alone = places_on(site, net)
        return min(for_parties, area.people * 2 // 3), for_parties + for_alone

    return max(nets, key=worth, default=[])


def growing_nets(site: Site, stretches: list[Line], first: Line) -> Iterator[list[Line]]:
    """The longest run of the first stretch, then that net with the longest one that joins it, and
    so on."""
    run = longest_run(site, first, [])
    net: list[Line] = []
    while run is not None:
        net = [*net, run]
        yield net
        run = None if len(net) == MOST_RUNS else longest_joining(site, stretches, net)


def longest_joining(site: Site, stretches: list[Line], net: list[Line]) -> Line | None:
    """The longest run in the stretches, longest first, that joins the net."""
    best = None
    for stretch in stretches:
        if best is not None and stretch.length <= best.length:
            break
        run = longest_run(site, stretch, net)
        if run is not None and (best is None or run.length > best.length):
            best = run
    return best


def circles_near(circles: list[Circle], runs: list[Run], width: Width = FULL) -> list[Circle]:
    """The circles that somebody who waits beside or past the end of a run could touch."""
    return [
        circle
        for circle in circles
        if any(
            distance_to(run, circle, width) < width.waits_within + circle.radius for run in runs
        )
    ]


def distance_to(run: Run, circle: Circle, width: Width) -> float:
    """From the circle's middle to the run drawn out to where parties wait past its ends."""
    (west, north), (east, south) = run
    past = ROW - max(width.cells, PARTY_REACH)
    along_east = past if north == south else 0
    along_south = past if west == east else 0
    off_east = max(west - along_east - circle.east, 0, circle.east - east - along_east)
    off_south = max(north - along_south - circle.south, 0, circle.south - south - along_south)
    return math.hypot(off_east, off_south)


def without_covered(circles: list[Circle]) -> list[Circle]:
    """The circles, largest first, that lie in no larger one."""
    kept: list[Circle] = []
    for circle in sorted(circles, key=lambda one: (-one.radius, one.east, one.south)):
        if not any(circle.lies_in(one) for one in kept):
            kept.append(circle)
    return kept


@dataclass(frozen=True)
class AreaWays:
    area: Area
    runs: list[Run]
    in_the_way: list[Circle]
    # For parties and for people alone, on the ways found here; not counted for those laid by hand.
    places: tuple[int, int] | None
    links: list[Link] = field(default_factory=list)

    @property
    def all_runs(self) -> list[Run]:
        return [*self.runs, *(run for run, _ in self.links)]


def find_ways(
    ground: Ground,
    circles: list[Circle],
    areas: tuple[Area, ...],
    stone: Stone | None = None,
) -> list[AreaWays]:
    circles = [circle.as_written() for circle in circles]
    sites: dict[Width, Site] = {}
    found = []
    for area in areas:
        if area.laid or area.lives_with:
            found.append(AreaWays(area, list(area.laid), [], None))
            continue
        if area.on_stone:
            site, stone_things = site_on_stone(ground, circles, area, stone)
        else:
            if area.width not in sites:
                sites[area.width] = Site.of(ground, circles, area.width)
            site, stone_things = sites[area.width], []
        own = area_ways(site, area, circles + stone_things)
        found.append(with_links(own, ground, circles, stone) if area.links else own)
    keep_apart(found)
    return found


def keep_apart(found: list[AreaWays]) -> None:
    """The game refuses the whole file when people of two areas could meet."""
    for index, ways in enumerate(found):
        for before in found[:index]:
            pairs = itertools.product(ways.all_runs, before.all_runs)
            if any(gap(one, other) < LEAST_BETWEEN_AREAS for one, other in pairs):
                raise CannotFindWays(f"{before.area.name} and {ways.area.name} are too near")


def gap(one: Run, other: Run) -> float:
    """The room between two runs, each straight east or south."""
    sides = []
    for axis in (0, 1):
        low, high = sorted((one[0][axis], one[1][axis]))
        other_low, other_high = sorted((other[0][axis], other[1][axis]))
        sides.append(max(other_low - high, low - other_high, 0))
    return math.hypot(*sides)


def site_on_stone(
    ground: Ground, circles: list[Circle], area: Area, stone: Stone | None
) -> tuple[Site, list[Circle]]:
    """The site of an area whose ways keep off the real stone, and the stone as things. The game
    sees only the walk map and the things, so places are judged by those, as it judges them."""
    if stone is None:
        raise CannotFindWays(f"{area.name} is found on the walking tiles, and there are none")
    west, north, east, south = area.box
    # Beyond its ways' box, parties wait up to a row past an end and their room past that.
    reach = math.ceil(ROW + area.width.waits_within)
    blocked = stone.blocked(ground, (west - reach, north - reach, east + reach, south + reach))
    things = [circle.as_written() for circle in stone_circles(blocked, ground)]
    seen = Site.of(ground, circles + things, area.width)
    walkable = Ground(np.where(blocked, MISSING, ground.heights_cm), ground.north_west)
    clear_of_stone = without_steps(walkable, area.width.cells, area.width.cells)
    open_cells = seen.open & clear_of_stone
    return GameSite(ground, seen.circles, area.width, open_cells, seen.footings), things


def area_ways(site: Site, area: Area, things: list[Circle]) -> AreaWays:
    net = net_in(site, area)
    places = places_on(site, net)
    if places == (0, 0):
        raise CannotFindWays(f"{area.name} has no room for a way")
    runs = [line.run for line in in_order(net)]
    near = circles_near(things, runs, area.width)
    return AreaWays(area, runs, without_covered(near), places)


def with_links(
    own: AreaWays, ground: Ground, circles: list[Circle], stone: Stone | None
) -> AreaWays:
    """The area's ways with its links, and with what stands beside those."""
    area = own.area
    lines = [line_along(run, area.width) for run in own.runs]
    links = [line_along(run, width) for run, width in area.links]
    beside = []
    for width in dict.fromkeys(link.width for link in links):
        narrow = [link for link in links if link.width == width]
        site, things = site_on_stone(ground, circles, box_round(area, narrow), stone)
        for link in narrow:
            check_link(site, area, link, [*lines, *links])
        beside += circles_near(circles + things, [link.run for link in narrow], width)
    if not are_joined([*lines, *links]):
        raise CannotFindWays(f"{area.name}: its ways and links are not all joined")
    # The area's own ways may be found on the walk map alone, and the game takes no thing in a way.
    clear = [thing for thing in beside if not any(is_in_way(thing, line) for line in lines)]
    return replace(
        own, in_the_way=without_covered(own.in_the_way + clear), links=list(area.links)
    )


def line_along(run: Run, width: Width) -> Line:
    (west, north), (east, south) = run
    if north == south:
        return Line(0, north, west, east, width)
    return Line(1, west, north, south, width)


def box_round(area: Area, links: list[Line]) -> Area:
    """The area as if it lay round these links, all of one width."""
    starts, ends = zip(*(link.run for link in links))
    west, north = map(min, zip(*starts))
    east, south = map(max, zip(*ends))
    return replace(area, box=(west, north, east, south), width=links[0].width, on_stone=True)


def check_link(site: Site, area: Area, link: Line, net: list[Line]) -> None:
    for east, south in cells_between(*link.run):
        column, row = (cell - at for cell, at in zip((east, south), site.ground.north_west))
        if not site.open[row, column]:
            raise CannotFindWays(f"{area.name}: a link is not free at {east}, {south}")
    _, dead_ends = lanes_and_dead_ends(net)
    for end, at in zip(link.ends, link.run):
        if at in dead_ends and not site.has_room_at(link, end, net):
            raise CannotFindWays(f"{area.name}: nobody can wait where a link ends at {at}")


def are_joined(net: list[Line]) -> bool:
    """Whether people can get from every lane of the net to every other. The game leaves an area in
    two pieces empty."""
    left, _ = lanes_and_dead_ends(net)
    reached = set(left.pop().run)
    while joined := [lane for lane in left if reached & set(lane.run)]:
        reached.update(*(lane.run for lane in joined))
        left = [lane for lane in left if lane not in joined]
    return not left


def is_in_way(thing: Circle, line: Line) -> bool:
    return line.distance_to((thing.east, thing.south)) < line.width.cells + thing.radius


HEADER = """\
// Where the city's people walk: its areas, how many people each has and the ways they walk there.
// Written by tools/find_city_ways.py, which says how it finds them. Change its areas and run it
// again; an edit by hand is lost.
//
// The runs are straight, east or south, over whole cells of the city's walk map, in city units.
// Where two cross, people turn. The people of an area stay in it. `half_width` is from a way's
// middle to its side where that is under the full 5: people walk there in single file.
// `narrow_runs` are ways with less room than the others of their area. People who live with
// another area walk its ways.
// `in_the_way` are the circles (east, south, radius) of furniture, plants and, in some areas, real
// stone near the ways, where nobody waits.
//
// The game proves each area by itself on the installed city. One that is not carried stays empty,
// and the log names it. The first area is the great stair's, and its people are numbered first:
// what follows it moves none of them.
//
// The installed-city test checks the heights, gardens, walking cells and water by SHA-256.
// The separate furniture inventory is recorded for the next survey.
"""


def streets_ron(found: list[AreaWays], sources: list[Path]) -> str:
    made_from = [f"// {path.name} {sha256_of(path)}" for path in sources]
    lines = [HEADER + "\n".join(made_from), "(", "    areas: ["]
    for ways in found:
        lines += ["        (", f'            name: "{ways.area.name}",']
        lines.append(f"            people: {ways.area.people},")
        if ways.area.width != FULL:
            lines.append(f"            half_width: {ways.area.width.cells},")
        if ways.area.lives_with:
            lines.append(f'            lives_with: Some("{ways.area.lives_with}"),')
        if ways.runs:
            written = [f"                {as_written(run)}," for run in ways.runs]
            lines += ["            runs: [", *written, "            ],"]
        if ways.links:
            written = [
                f"                (run: {as_written(run)}, half_width: {width.cells}),"
                for run, width in ways.links
            ]
            lines += ["            narrow_runs: [", *written, "            ],"]
        if ways.in_the_way:
            lines.append("            in_the_way: [")
            circles = [
                f"({circle.east:.1f}, {circle.south:.1f}, {circle.radius:.1f}),"
                for circle in ways.in_the_way
            ]
            for first in range(0, len(circles), CIRCLES_IN_A_LINE):
                in_line = circles[first : first + CIRCLES_IN_A_LINE]
                lines.append("                " + " ".join(in_line))
            lines.append("            ],")
        lines.append("        ),")
    return "\n".join([*lines, "    ],", ")", ""])


def as_written(run: Run) -> str:
    (west, north), (east, south) = run
    return f"(({west}, {north}), ({east}, {south}))"


def read_layout(path: Path) -> dict:
    with path.open(encoding="utf-8") as file:
        layout = json.load(file)
    if not isinstance(layout, dict) or not {"plants", "species"} <= layout.keys():
        raise CannotFindWays(f"{path} lists no plants")
    return layout


def main(arguments: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("city", type=Path, help="folder with the city's heights.bin")
    parser.add_argument("--furniture", type=Path, required=True, help="placements.csv of the city")
    parser.add_argument("--gardens", type=Path, help="folder with garden-layout.json")
    parser.add_argument("--tiles", type=Path, help="folder with the walking tiles' cells.json")
    options = parser.parse_args(arguments)
    gardens = options.gardens or options.city.parent / "gardens"
    heights, layout_file = options.city / "heights.bin", gardens / "garden-layout.json"
    tiles = options.tiles or options.city.parent / "walk" / "cells"
    try:
        ground = Ground.read(heights)
        with options.furniture.open(encoding="utf-8", newline="") as file:
            furniture = list(csv.DictReader(file))
        layout = read_layout(layout_file)
        species = layout["species"]
        plants = layout["plants"] + trees_among(furniture, species)
        circles = furniture_circles(furniture)
        circles += plant_circles(plants, species, crowns_in(gardens, layout), ground)
        sources = [heights, layout_file, options.furniture]
        if any(area.on_stone for area in AREAS):
            sources += [tiles / "cells.json", tiles / "deep.water"]
        found = find_ways(ground, circles, AREAS, Stone(tiles))
        text = streets_ron(found, sources)
    except (OSError, ValueError, KeyError, CannotFindWays) as error:
        print(f"find_city_ways: {type(error).__name__}: {error}", file=sys.stderr)
        return 2
    for ways in found:
        if ways.places is not None:
            print(places_line(ways), file=sys.stderr)
    sys.stdout.write(text)
    return 0


def places_line(ways: AreaWays) -> str:
    for_parties, for_alone = ways.places
    people = ways.area.people
    line = (
        f"{ways.area.name}: {people} people, {for_parties} places for parties and {for_alone} "
        "for people alone"
    )
    # About three groups walk among ten people, and one place more lets them change places.
    return line if for_parties * 10 >= people * 4 else f"{line}: too few, it may stay empty"


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

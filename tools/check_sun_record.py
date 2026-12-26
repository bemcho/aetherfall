#!/usr/bin/env python3
"""Checks a packed record of the sun's shadows against itself, the game's sources and the city.

Run: python3 -B tools/check_sun_record.py RECORD CITY_RELEASE

RECORD is a folder of tools/sun_record/pack.py. Each fault is one line; the exit code is 1 when
there is any. Checked: the index's format (another one is checked no further) and shape and the
pictures' sizes and sums; that CITY_RELEASE is the city it was made for, by the SHA-256 of its part
register and of its gardens' SHA256SUMS; where each square is said to lie and its places in the
pictures; the sun and the wind's constants against the game's sources; each square's sum of inputs
against CITY_RELEASE; the codes (their heights lie within the heights of what throws into the
square); that no second surface is above its first; and each of the six values along the common
edges of joined squares, in the fine copies and the coarse.

The edges are a judgement, not a proof: the two columns that meet are a point apart, not the same
points, so they may differ about as often as neighbours inside the squares do. A fault along less of
an edge than EDGE_LIMITS allows passes, and along more where neighbours inside differ often. At the
least that is 3 % of an edge for leaves and plants; for what stands 10 % in the fine copies, and in
the coarse 5 % of the first height, 10 % of the second and 20 % of the shares. So a small plant that
is missing, or plants that are shifted a little, may not be seen, and the missing wall of one house
mostly is not.

A good record can be refused too, mostly where a straight edge lies along a seam. One real square,
with each column and row taken as a seam: of 2,550 coarse seams none was refused; of 12,790 fine
ones 4 in the first height, 19 in the second and 3 in each share. On the same square a missing wall
of 5 m is seen at 4 places in 100 and one of 10 m at 46; a side that is moved 1 m as a whole, at
all of them. Look at a seam that is refused before recording again.

A record may have its shade from finer models than the game draws. The checker has not their files:
it takes the index's list of them for the inputs' sum as recorded, says which they are, and cannot
check them.

Nothing is written. Needs NumPy and, for cut-out pictures, Pillow.
"""

from __future__ import annotations

import argparse
import json
import math
import re
import sys
from pathlib import Path
from typing import NamedTuple

import numpy as np

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS / "sun_record"))
import pack  # noqa: E402
import record  # noqa: E402  (puts the other tools' folders on the path)
from check_garden_layout import sha256_of  # noqa: E402
from release import ReleaseError  # noqa: E402

GAME = TOOLS.parent
SUN_SOURCE = "crates/aetherfall/src/home/mod.rs"
SHADER = "assets/shaders/garden_motion.wesl"
WIND_RS = "crates/aetherfall/src/home/art/gardens/wind.rs"
LAYOUT_RS = "crates/aetherfall/src/home/art/gardens/layout.rs"
NUMBER = r"(-?\d+(?:\.\d+)?)"
SUN_PATTERN = (rf"from_xyz\({NUMBER}, {NUMBER}, {NUMBER}\)\.looking_at\(Vec3::ZERO, Vec3::Y\),"
               r"\s*preview_light::PreviewSun")


def constant(name: str) -> str:
    return rf"const {name}: f32 = {NUMBER};"


# Where the game says each constant of the mean pose: names, file, pattern.
WIND_SOURCES = (
    (("sway",), SHADER, rf"let sway = {NUMBER} \+"),
    (("across_east", "across_south"), SHADER, rf"let air = vec2<f32>\({NUMBER}, {NUMBER} \+"),
    (("low_strength", "tree_strength"), SHADER, rf"let strength = mix\({NUMBER}, {NUMBER}, tree\)"),
    (("tree_from_m", "tree_to_m"), SHADER,
     rf"let tree = smoothstep\({NUMBER}, {NUMBER}, plant_height\)"),
    (("hanging_sway",), SHADER, constant("HANGING_SWAY")),
    (("hanging_shortest_m",), SHADER, constant("HANGING_SHORTEST_M")),
    (("gust_at_most",), SHADER, constant("GUST_AT_MOST")),
    (("breeze",), WIND_RS, constant("BREEZE")),
)
PICTURES = (*pack.SURFACE_PICTURES, *pack.PLANT_PICTURES)
# Heights may lie so far outside those of the boxes of what throws: the wind, the codes' rounding.
HEIGHT_SLACK_M = 0.5
SAME_HEIGHT_M = 0.1
SAME_SHARE = 64
# The columns that meet may differ so many times as often as neighbours inside the squares do, and
# on so much of the edge more. A straight wall can lie along a seam, so what stands gets more room
# than leaves and plants.
STANDING_LIMIT, PLANTS_LIMIT = (3.0, 0.1), (1.5, 0.03)
FINE_LIMITS = {kind: PLANTS_LIMIT if kind in ("leaf", "plants") else STANDING_LIMIT
               for kind in record.VALUE_NAMES}
# In the coarse copies a missing wall shows in the first height, so that is held tighter; a straight
# shadow edge along a seam sets the shares apart, so they get more room.
EDGE_LIMITS = {"fine": FINE_LIMITS,
               "coarse": {**FINE_LIMITS, "first": (3.0, 0.05), "share1": (3.0, 0.2),
                          "share2": (3.0, 0.2)}}


class Unreadable(Exception):
    """The record cannot be checked any further."""


class Many(NamedTuple):
    """A list of items of one shape: `count` of them, or no more than `at_most`."""

    item: object
    count: int | None = None
    at_most: int | None = None

    def allows(self, length: int) -> bool:
        return ((self.count is None or length == self.count)
                and (self.at_most is None or length <= self.at_most))


# What the index must hold for the checks to read it: a type, or a dict or list of shapes.
A_NUMBER = (int, float)
GRAIN_SHAPE = {"side": int, "point_m": A_NUMBER, "disc": int}
DIRECTION_SHAPE = Many(A_NUMBER, count=3)
CORNER_SHAPE = Many(int, count=2)
SQUARE_SHAPE = {
    "cell": CORNER_SHAPE, "low_m": Many(A_NUMBER, count=2), "place": int, "corner": CORNER_SHAPE,
    "coarse_corner": CORNER_SHAPE, "sum": str,
    "codes": {kind: {"low": A_NUMBER, "step": A_NUMBER} for kind in pack.HEIGHTS},
}
# The city's sums in the index, and what each is the SHA-256 of.
CITY_SUMS = {"register": "part register", "gardens": "gardens' SHA256SUMS"}
INDEX_SHAPE = {
    "format": int, "program": {"version": int}, "pose": str, "wind": dict, "nothing": int,
    "city": {name: str for name in CITY_SUMS},
    "sun": {"to_sun": DIRECTION_SHAPE, "right": DIRECTION_SHAPE, "up": DIRECTION_SHAPE,
            "radius": A_NUMBER},
    "grid": {"corner_m": Many(A_NUMBER, count=2), "cell_m": A_NUMBER, "fine": GRAIN_SHAPE,
             "coarse": GRAIN_SHAPE},
    "pictures": Many({"file": str, "sha256": str}),
    "ground_models": Many({"name": str, "sha256": str}),
    "squares": Many(SQUARE_SHAPE, at_most=pack.SQUARES_AT_MOST),
}


def misfit(value, shape, name: str) -> str | None:
    """The name of the first part of `value` that has not the shape; None where all have."""
    if isinstance(shape, Many):
        if not isinstance(value, list) or not shape.allows(len(value)):
            return name
        parts = ((item, shape.item, f"{name}[{number}]") for number, item in enumerate(value))
    elif isinstance(shape, dict):
        if not isinstance(value, dict):
            return name
        parts = ((value.get(key), part, f"{name}.{key}" if name else key)
                 for key, part in shape.items())
    else:
        return None if isinstance(value, shape) else name
    return next(filter(None, (misfit(*part) for part in parts)), None)


class Packed:
    """A packed record, read as far as its index."""

    def __init__(self, folder: Path):
        self.folder = folder
        try:
            self.index = json.loads((folder / pack.INDEX).read_text())
        except (OSError, ValueError) as error:
            raise Unreadable(f"{pack.INDEX} cannot be read: {error!r}") from error
        # Before the shape, which is that of this format alone.
        if isinstance(self.index, dict) and self.index.get("format") != pack.FORMAT:
            raise Unreadable(f"the format is {self.index.get('format')}, not {pack.FORMAT}")
        wrong = misfit(self.index, INDEX_SHAPE, "")
        if wrong is not None:
            raise Unreadable(f"{pack.INDEX} cannot be read: {wrong or 'the whole of it'} is "
                             "missing or not of the kind it must be")
        try:
            self.form = record.Form.from_json(self.index["grid"])
        except TypeError as error:
            raise Unreadable(f"{pack.INDEX} cannot be read: {error}") from error
        self.squares = self.index["squares"]
        self.cells = [tuple(square["cell"]) for square in self.squares]

    def shape(self, name: str) -> tuple:
        side = 2 * self.form.fine.side
        return (side, side, 4) if name in pack.SURFACE_PICTURES else (side, side)

    def picture(self, name: str) -> np.ndarray:
        dtype = "<u2" if name in pack.SURFACE_PICTURES else "u1"
        return np.memmap(self.folder / name, dtype, "r", shape=self.shape(name))

    def region(self, names: tuple, place: int, corner: list, side: int) -> np.ndarray:
        column, row = corner
        picture = self.picture(names[place // pack.PLACES_IN_A_PICTURE])
        return picture[row:row + side, column:column + side]

    def copy(self, names: tuple, number: int, grain: str) -> np.ndarray:
        """One copy of a square in the pictures `names`."""
        square = self.squares[number]
        if grain == "fine":
            return self.region(names, number, square["corner"], self.form.fine.side)
        return self.region(names, pack.COARSE_PLACE, square["coarse_corner"], self.form.coarse.side)

    def surfaces(self, number: int, grain: str) -> np.ndarray:
        return self.copy(pack.SURFACE_PICTURES, number, grain)

    def plants(self, number: int, grain: str) -> np.ndarray:
        return self.copy(pack.PLANT_PICTURES, number, grain)


def format_faults(packed: Packed, form: record.Form):
    index = packed.index
    if index["program"]["version"] != record.PROGRAM_VERSION:
        yield f"the program's version is not {record.PROGRAM_VERSION}"
    if index["pose"] not in record.POSES:
        yield f"the pose {index['pose']} is unknown"
    if index["nothing"] != pack.NOTHING:
        yield f"the code for nothing is not {pack.NOTHING}"
    if packed.form != form or index["grid"]["corner_m"] != list(record.GRID_CORNER_M):
        yield f"the grid is {packed.form.as_json()}, not {form.as_json()}"
    if len(set(packed.cells)) != len(packed.cells):
        yield f"the squares {packed.cells} repeat"


def name_of(square: dict) -> str:
    return "{},{}".format(*square["cell"])


def place_faults(packed: Packed):
    """Where each square is said to lie, and its place among the squares."""
    for number, square in enumerate(packed.squares):
        low = record.square_low(packed.cells[number], packed.form).tolist()
        if square["low_m"] != low:
            yield f"square {name_of(square)} is said to lie at {square['low_m']}, not {low}"
        if square["place"] != number:
            yield f"square {name_of(square)} has the place {square['place']}, not {number}"


def corner_faults(packed: Packed):
    """The corners in the pictures, by which the squares' points are read."""
    for number, square in enumerate(packed.squares):
        expected = (pack.place_corner(number, packed.form.fine.side),
                    pack.coarse_corner(number, packed.form))
        if (square["corner"], square["coarse_corner"]) != expected:
            yield f"square {name_of(square)} is not in its corner of the pictures"


def size_faults(packed: Packed):
    """The pictures' names and sizes, by which their points are read."""
    names = [entry["file"] for entry in packed.index["pictures"]]
    if names != list(PICTURES):
        yield f"the pictures are {names}"
        return
    for name in names:
        path = packed.folder / name
        shape = packed.shape(name)
        size = math.prod(shape) * (2 if name in pack.SURFACE_PICTURES else 1)
        if not path.is_file() or path.stat().st_size != size:
            yield f"{name} is not {size} bytes"


def sum_faults(packed: Packed):
    for entry in packed.index["pictures"]:
        path = packed.folder / entry["file"]
        if path.is_file() and sha256_of(path) != entry["sha256"]:
            yield f"{entry['file']} has another sum than the index says"


def source_numbers(game: Path, name: str, pattern: str) -> list[float] | None:
    try:
        found = re.search(pattern, (game / name).read_text(encoding="utf-8"))
    except OSError:
        return None
    return [float(part) for part in found.groups()] if found else None


def sun_faults(packed: Packed, game: Path):
    place = source_numbers(game, SUN_SOURCE, SUN_PATTERN)
    if place is None:
        yield f"the sun's place cannot be found in {SUN_SOURCE}"
        return
    to_sun = np.array(place) / np.linalg.norm(place)
    sun = packed.index["sun"]
    right, up = sun["right"], sun["up"]
    if not np.allclose(sun["to_sun"], to_sun, atol=1e-9):
        yield f"the record's sun is not the game's, {place} of {SUN_SOURCE}"
    elif not np.allclose((right, up), (record.RIGHT, record.UP), atol=1e-9):
        yield "the record's right and up are not those of the sun plane"
    if sun["radius"] != record.SUN_RADIUS:
        yield f"the sun's radius is {sun['radius']}, not {record.SUN_RADIUS}"


def wind_faults(packed: Packed, game: Path):
    recorded = packed.index["wind"]
    for names, source, pattern in WIND_SOURCES:
        found = source_numbers(game, source, pattern)
        if found is None:
            yield f"the wind's {' and '.join(names)} cannot be found in {source}"
            continue
        for name, number in zip(names, found):
            if recorded.get(name) != number:
                yield f"the wind's {name} is {recorded.get(name)}, {source} says {number}"
    share = source_numbers(game, LAYOUT_RS, constant("HANGING_DEPTH_SHARE"))
    if share != [record.HANGING_DEPTH_SHARE]:
        yield f"{LAYOUT_RS} does not say that a plant hangs from {record.HANGING_DEPTH_SHARE} down"


def other_city_faults(packed: Packed, release: Path):
    """Whether the release is the city the record was made for."""
    try:
        given = record.city_sums(release)
    except OSError as error:
        yield f"the city's sums cannot be taken: {error}"
        return
    for name, summed in CITY_SUMS.items():
        made_for = packed.index["city"][name]
        if made_for != given[name]:
            yield (f"the record was made for another city: the SHA-256 of its {summed} is "
                   f"{made_for}, that of {release} is {given[name]}")


def heights_of(city: record.City, plan: record.SquarePlan) -> tuple[float, float]:
    """The lowest and highest city height of what throws into a square."""
    boxes = [model.box for model in plan.models]
    boxes += [plant.box(city.kind(plant.species)) for plant in plan.plants]
    return (min((box.bottom_m for box in boxes), default=0.0),
            max((box.top_m for box in boxes), default=0.0))


def city_faults(packed: Packed, release: Path):
    """The sums of inputs, and the codes against the heights of what throws."""
    try:
        city = record.City(release)
    except (ReleaseError, OSError, ValueError, KeyError) as error:
        yield f"the city cannot be read: {error}"
        return
    for number, square in enumerate(packed.squares):
        try:
            plan = record.plan_square(city, packed.cells[number], packed.form, packed.index["pose"],
                                      packed.index["ground_models"])
        except (record.RecordError, ReleaseError, OSError, ValueError, KeyError) as error:
            yield f"square {name_of(square)}: {error}"
            continue
        if plan.sum != square.get("sum"):
            yield f"square {name_of(square)}: the city or the program changed since it was recorded"
        yield from code_faults(packed, number, *heights_of(city, plan))


def code_faults(packed: Packed, number: int, lowest_m: float, highest_m: float):
    square = packed.squares[number]
    for grain, size in packed.form.grains():
        surfaces = packed.surfaces(number, grain)
        low_v = record.square_low(packed.cells[number], packed.form)[1]
        up_the_plane = low_v + (np.arange(size.side) + 0.5) * size.point_m
        for channel, kind in enumerate(pack.HEIGHTS):
            codes = square["codes"][kind]
            if not (math.isfinite(codes["low"]) and 0 < codes["step"] < math.inf):
                yield f"square {name_of(square)}: the codes of {kind} are no codes: {codes}"
                continue
            held = surfaces[..., channel] != pack.NOTHING
            rows = np.broadcast_to(up_the_plane[:, None], held.shape)[held]
            along = codes["low"] + surfaces[..., channel][held] * codes["step"]
            heights = along * record.TO_SUN[1] + rows * record.UP[1]
            if heights.size and (heights.min() < lowest_m - HEIGHT_SLACK_M
                                 or heights.max() > highest_m + HEIGHT_SLACK_M):
                yield (f"square {name_of(square)}: the {grain} codes of {kind} reach "
                       f"{heights.min():.1f} to {heights.max():.1f} m, what throws lies from "
                       f"{lowest_m:.1f} to {highest_m:.1f} m")


def decoded(surfaces: np.ndarray, channel: int, codes: dict) -> np.ndarray:
    """The heights of one channel, NaN where nothing is."""
    values = surfaces[..., channel]
    return np.where(values == pack.NOTHING, np.nan, codes["low"] + values * codes["step"])


def order_faults(packed: Packed):
    for number, square in enumerate(packed.squares):
        codes = square["codes"]
        for grain, _ in packed.form.grains():
            surfaces = packed.surfaces(number, grain)
            first = decoded(surfaces, 0, codes["first"])
            second = decoded(surfaces, 1, codes["second"])
            rounding = codes["first"]["step"] + codes["second"]["step"]
            above = int((second > first + rounding).sum())
            alone = int((np.isnan(first) & ~np.isnan(second)).sum())
            if above or alone:
                yield (f"square {name_of(square)}: {grain}: {above} second surfaces above the "
                       f"first and {alone} without a first")


def empty_place_faults(packed: Packed):
    side = packed.form.fine.side
    for place in range(len(packed.squares), pack.COARSE_PLACE):
        corner = pack.place_corner(place, side)
        surfaces = packed.region(pack.SURFACE_PICTURES, place, corner, side)
        plants = packed.region(pack.PLANT_PICTURES, place, corner, side)
        if not ((surfaces == pack.NOTHING).all() and (plants == pack.NO_SHADE).all()):
            yield f"the empty place {place} does not say that nothing is there"


def line(packed: Packed, number: int, grain: str, axis: int,
         index: int) -> dict[str, np.ndarray]:
    """A column (axis 0) or row (axis 1) of a square's copy: each of its six values."""
    square = packed.squares[number]
    values = np.take(packed.surfaces(number, grain), index, axis=1 - axis)
    plants = packed.plants(number, grain)
    heights = {kind: decoded(values, channel, square["codes"][kind])
               for channel, kind in enumerate(pack.HEIGHTS)}
    shares = values[..., 3].astype(int)
    return {**heights, "share1": shares >> 8, "share2": shares & 255,
            "plants": np.take(plants, index, axis=1 - axis).astype(int)}


def differing(kind: str, a: np.ndarray, b: np.ndarray) -> float:
    """The share of points of two lines where one of the values differs."""
    if kind not in pack.HEIGHTS:
        return float((np.abs(a - b) > SAME_SHARE).mean())
    with np.errstate(invalid="ignore"):
        apart = np.abs(a - b) > SAME_HEIGHT_M
    return float((apart | (np.isnan(a) != np.isnan(b))).mean())


def seam_faults(packed: Packed, numbers: tuple[int, int], grain: str, axis: int):
    """The common edge of a square and the one beside it, value by value."""
    near, far = numbers
    across = line(packed, near, grain, axis, -1), line(packed, far, grain, axis, 0)
    # One point away from the edge, so that a spoiled edge does not excuse itself.
    inside = ((line(packed, near, grain, axis, -3), line(packed, near, grain, axis, -2)),
              (line(packed, far, grain, axis, 1), line(packed, far, grain, axis, 2)))
    names = " and ".join(name_of(packed.squares[number]) for number in numbers)
    for kind in record.VALUE_NAMES:
        at_edge = differing(kind, across[0][kind], across[1][kind])
        usual = max(differing(kind, before[kind], after[kind]) for before, after in inside)
        times, more = EDGE_LIMITS[grain][kind]
        if at_edge > times * usual + more:
            yield (f"squares {names} do not meet in {kind} of the {grain} copies: {at_edge:.0%} of "
                   f"the points along their edge differ, {usual:.0%} inside")


def edge_faults(packed: Packed):
    for number, cell in enumerate(packed.cells):
        for axis in (0, 1):
            beside = (cell[0] + (axis == 0), cell[1] + (axis == 1))
            if beside in packed.cells:
                numbers = number, packed.cells.index(beside)
                for grain, _ in packed.form.grains():
                    yield from seam_faults(packed, numbers, grain, axis)


def faults(folder: Path, release: Path, form: record.Form = record.FULL_FORM,
           game: Path = GAME) -> list[str]:
    """Every fault of a packed record, one plain line each."""
    try:
        packed = Packed(folder)
    except Unreadable as error:
        return [str(error)]
    unsized, astray = [*size_faults(packed)], [*corner_faults(packed)]
    found = [*format_faults(packed, form), *astray, *place_faults(packed),
             *other_city_faults(packed, release), *sun_faults(packed, game),
             *wind_faults(packed, game), *unsized, *sum_faults(packed)]
    # Pictures of the wrong shape or corners cannot be read point by point.
    if packed.form != form or unsized or astray:
        return found
    found += [*empty_place_faults(packed), *city_faults(packed, release)]
    found += [*order_faults(packed), *edge_faults(packed)]
    return found


def finer_sources(folder: Path) -> list[str]:
    """From which finer models the shade was made, a line each."""
    try:
        listed = Packed(folder).index["ground_models"]
    except Unreadable:
        return []
    return [f"shade from the finer file {entry['name']}, SHA-256 {entry['sha256']}, which is not "
            f"checked" for entry in listed]


def main(argv: list[str], form: record.Form = record.FULL_FORM) -> int:
    parser = argparse.ArgumentParser(description="Check a packed record of the sun's shadows.")
    parser.add_argument("record", type=Path, metavar="RECORD")
    parser.add_argument("release", type=Path, metavar="CITY_RELEASE")
    arguments = parser.parse_args(argv)
    found = faults(arguments.record, arguments.release, form)
    for one in (*finer_sources(arguments.record), *found):
        print(one)
    if not found:
        print(f"{arguments.record}: no fault")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

#!/usr/bin/env python3
"""Checks a packed record of the sun's shadows against itself, the game's sources and the city.

Run: python3 -B tools/check_sun_record.py RECORD CITY_RELEASE

RECORD is a folder of tools/sun_record/pack.py. Each fault is one line; the exit code is 1 when
there is any. Checked: the index's format and the pictures' sizes and sums; the sun and the wind's
constants against the game's sources; each square's sum of inputs against CITY_RELEASE; the codes
(their heights lie within the heights of what throws into the square); that no second surface is
above its first; and the common edges of joined squares.

The edges are a judgement, not a proof: the two columns that meet are 1 cm apart, not the same
points, so they may differ about as often as neighbours inside the squares do.

Nothing is written. Needs NumPy and, for cut-out pictures, Pillow.
"""

from __future__ import annotations

import argparse
import json
import math
import re
import sys
from pathlib import Path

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
# Heights may lie so far outside those of the boxes of what throws: the wind, the codes' rounding.
HEIGHT_SLACK_M = 0.5
SAME_HEIGHT_M = 0.1
SAME_SHARE = 64
# The columns that meet may differ this much more often than neighbours inside the squares do.
EDGE_TIMES, EDGE_MORE = 3.0, 0.1


class Unreadable(Exception):
    """The record cannot be checked any further."""


class Packed:
    """A packed record, read as far as its index."""

    def __init__(self, folder: Path):
        self.folder = folder
        try:
            self.index = json.loads((folder / pack.INDEX).read_text())
            grid = self.index["grid"]
            self.form = record.Form.from_json(grid)
            self.squares = self.index["squares"]
            self.cells = [tuple(square["cell"]) for square in self.squares]
        except (OSError, ValueError, KeyError, TypeError) as error:
            raise Unreadable(f"{pack.INDEX} cannot be read: {error!r}") from error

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

    def surfaces(self, number: int, grain: str) -> np.ndarray:
        square = self.squares[number]
        if grain == "fine":
            return self.region(pack.SURFACE_PICTURES, number, square["corner"], self.form.fine.side)
        return self.region(pack.SURFACE_PICTURES, pack.COARSE_PLACE, square["coarse_corner"],
                           self.form.coarse.side)


def format_faults(packed: Packed, form: record.Form):
    index = packed.index
    if index.get("format") != pack.FORMAT:
        yield f"the format is {index.get('format')}, not {pack.FORMAT}"
    if index.get("program", {}).get("version") != record.PROGRAM_VERSION:
        yield f"the program's version is not {record.PROGRAM_VERSION}"
    if index.get("pose") not in record.POSES:
        yield f"the pose {index.get('pose')} is unknown"
    if index.get("nothing") != pack.NOTHING:
        yield f"the code for nothing is not {pack.NOTHING}"
    if packed.form != form or index["grid"].get("corner_m") != list(record.GRID_CORNER_M):
        yield f"the grid is {packed.form.as_json()}, not {form.as_json()}"
    if len(packed.squares) > pack.SQUARES_AT_MOST or len(set(packed.cells)) != len(packed.cells):
        yield f"the squares {packed.cells} are too many or repeat"
    for number, square in enumerate(packed.squares):
        expected = (pack.place_corner(number, packed.form.fine.side),
                    pack.coarse_corner(number, packed.form))
        if (square.get("corner"), square.get("coarse_corner")) != expected:
            yield f"square {name_of(square)} is not in its place"


def name_of(square: dict) -> str:
    return "{},{}".format(*square["cell"])


def picture_faults(packed: Packed):
    names = [entry.get("file") for entry in packed.index.get("pictures", [])]
    if names != [*pack.SURFACE_PICTURES, *pack.PLANT_PICTURES]:
        yield f"the pictures are {names}"
        return
    for entry in packed.index["pictures"]:
        path = packed.folder / entry["file"]
        shape = packed.shape(entry["file"])
        size = math.prod(shape) * (2 if entry["file"] in pack.SURFACE_PICTURES else 1)
        if not path.is_file() or path.stat().st_size != size:
            yield f"{entry['file']} is not {size} bytes"
        elif sha256_of(path) != entry.get("sha256"):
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
    sun = packed.index.get("sun", {})
    right, up = sun.get("right", [0] * 3), sun.get("up", [0] * 3)
    if not np.allclose(sun.get("to_sun", 0), to_sun, atol=1e-9):
        yield f"the record's sun is not the game's, {place} of {SUN_SOURCE}"
    elif not np.allclose((right, up), (record.RIGHT, record.UP), atol=1e-9):
        yield "the record's right and up are not those of the sun plane"
    if sun.get("radius") != record.SUN_RADIUS:
        yield f"the sun's radius is {sun.get('radius')}, not {record.SUN_RADIUS}"


def wind_faults(packed: Packed, game: Path):
    recorded = packed.index.get("wind", {})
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
            plan = record.plan_square(city, packed.cells[number], packed.form, packed.index["pose"])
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


def differing(a: tuple, b: tuple) -> float:
    """The share of points of two lines where the first height or its share of the sun differ."""
    heights_a, shares_a = a
    heights_b, shares_b = b
    with np.errstate(invalid="ignore"):
        apart = np.abs(heights_a - heights_b) > SAME_HEIGHT_M
    apart |= np.isnan(heights_a) != np.isnan(heights_b)
    apart |= np.abs(shares_a - shares_b) > SAME_SHARE
    return float(apart.mean())


def line(packed: Packed, number: int, axis: int, index: int) -> tuple:
    """A column (axis 0) or row (axis 1) of a square's first surface and its share."""
    surfaces = packed.surfaces(number, "fine")
    values = surfaces[:, index] if axis == 0 else surfaces[index, :]
    heights = decoded(values, 0, packed.squares[number]["codes"]["first"])
    return heights, (values[..., 3] >> 8).astype(int)


def edge_faults(packed: Packed):
    for number, cell in enumerate(packed.cells):
        for axis in (0, 1):
            beside = (cell[0] + (axis == 0), cell[1] + (axis == 1))
            if beside not in packed.cells:
                continue
            other = packed.cells.index(beside)
            across = differing(line(packed, number, axis, -1), line(packed, other, axis, 0))
            # One point away from the edge, so that a spoiled edge does not excuse itself.
            inside = max(
                differing(line(packed, number, axis, -3), line(packed, number, axis, -2)),
                differing(line(packed, other, axis, 1), line(packed, other, axis, 2)))
            if across > EDGE_TIMES * inside + EDGE_MORE:
                yield (f"squares {cell[0]},{cell[1]} and {beside[0]},{beside[1]} do not meet: "
                       f"{across:.0%} of the points along their edge differ, {inside:.0%} inside")


def faults(folder: Path, release: Path, form: record.Form = record.FULL_FORM,
           game: Path = GAME) -> list[str]:
    """Every fault of a packed record, one plain line each."""
    try:
        packed = Packed(folder)
    except Unreadable as error:
        return [str(error)]
    found = [*format_faults(packed, form), *sun_faults(packed, game), *wind_faults(packed, game)]
    unfit = [*picture_faults(packed)]
    found += unfit
    # Pictures of the wrong shape or places cannot be read point by point.
    if packed.form != form or any("bytes" in one or "pictures are" in one for one in unfit):
        return found
    if any("place" in one for one in found):
        return found
    found += [*empty_place_faults(packed), *city_faults(packed, release)]
    found += [*order_faults(packed), *edge_faults(packed)]
    return found


def main(argv: list[str], form: record.Form = record.FULL_FORM) -> int:
    parser = argparse.ArgumentParser(description="Check a packed record of the sun's shadows.")
    parser.add_argument("record", type=Path, metavar="RECORD")
    parser.add_argument("release", type=Path, metavar="CITY_RELEASE")
    arguments = parser.parse_args(argv)
    found = faults(arguments.record, arguments.release, form)
    for one in found:
        print(one)
    if not found:
        print(f"{arguments.record}: no fault")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

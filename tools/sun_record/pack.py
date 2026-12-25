#!/usr/bin/env python3
"""Packs a record of record.py into the pictures that the graphics card will read.

Run: python3 -B tools/sun_record/pack.py RECORD OUT

OUT gets four pictures of twice a square's points a side (12,800 for the full record), rows running
up the sun plane, little-endian:

  surfaces-0.rgba16, surfaces-1.rgba16  four 16-bit values a point: first surface's height, second
                                        surface's height, first leaf's height, and the first
                                        surface's share (high byte) with the second's (low byte)
  plants-0.r8, plants-1.r8              one byte a point: the plants' share

Each picture holds two by two places of a square: place P is in picture P // 4, column P % 2, row
(P % 4) // 2. The squares take the places in their order, and place 7 holds their coarse copies in
rows of five, in the same order. A height is low + code * step, with low and step of its square and
kind in the index; the code 65535 says nothing is there.

sun-record.json, written last, is the index: its format number is 2. Its city holds the SHA-256 of
the part register and of the gardens' SHA256SUMS of the city it was made for; squares of different
cities are not packed. Its ground_models lists the files of the finer models that threw shade, with
their SHA-256.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import record  # noqa: E402  (puts the other tools' folders on the path)
from check_garden_layout import sha256_of  # noqa: E402

FORMAT = 2
INDEX = "sun-record.json"
NOTHING = 65535
HIGHEST_CODE = NOTHING - 1
NO_SHADE = 255
PLACES_IN_A_PICTURE = 4
SQUARES_AT_MOST = 7
COARSE_PLACE = 7
COARSE_IN_A_ROW = 5
HEIGHTS = ("first", "second", "leaf")
SURFACE_PICTURES = ("surfaces-0.rgba16", "surfaces-1.rgba16")
PLANT_PICTURES = ("plants-0.r8", "plants-1.r8")


class PackError(Exception):
    """What stops a packing."""


class CitiesDiffer(PackError):
    """A square that was recorded from another city than its record names."""


def place_corner(place: int, side: int) -> list[int]:
    """The column and row of a place in its picture."""
    return [place % 2 * side, place % PLACES_IN_A_PICTURE // 2 * side]


def coarse_corner(number: int, form: record.Form) -> list[int]:
    column, row = place_corner(COARSE_PLACE, form.fine.side)
    return [column + number % COARSE_IN_A_ROW * form.coarse.side,
            row + number // COARSE_IN_A_ROW * form.coarse.side]


def codes_of(copies: list[np.ndarray]) -> dict[str, float]:
    """The low and the step that code one kind of height of a square, both its copies."""
    lows, highs = [], []
    for heights in copies:
        held = heights[heights > record.NOTHING_M]
        if held.size:
            lows.append(float(held.min()))
            highs.append(float(held.max()))
    low, high = min(lows, default=0.0), max(highs, default=0.0)
    return {"low": low, "step": (high - low) / HIGHEST_CODE or 1.0}


def coded(heights: np.ndarray, codes: dict[str, float]) -> np.ndarray:
    held = heights > record.NOTHING_M
    result = np.full(heights.shape, NOTHING, "<u2")
    steps = (heights[held].astype("f8") - codes["low"]) / codes["step"]
    result[held] = np.rint(steps).astype("<u2")
    return result


def surfaces_of(values: dict[str, np.ndarray], codes: dict) -> np.ndarray:
    channels = [coded(values[kind], codes[kind]) for kind in HEIGHTS]
    channels.append(values["share1"].astype("<u2") << 8 | values["share2"])
    return np.stack(channels, axis=-1)


class Squares:
    """The finished squares of a record, in their order."""

    def __init__(self, folder: Path):
        path = folder / record.RECORD
        if not path.is_file():
            raise PackError(f"{folder} holds no finished record")
        self.described = json.loads(path.read_text())
        self.form = record.Form.from_json(self.described["form"])
        cells = [tuple(cell) for cell in self.described["squares"]]
        if len(cells) > SQUARES_AT_MOST:
            raise PackError(f"{len(cells)} squares, and the pictures hold {SQUARES_AT_MOST}")
        if self.form.coarse.side * COARSE_IN_A_ROW > self.form.fine.side:
            raise PackError("five coarse copies are wider than a place")
        self.folders = [record.square_folder(folder, cell) for cell in cells]
        self.entries = [self._entry(number, cell) for number, cell in enumerate(cells)]

    def _entry(self, number: int, cell: tuple[int, int]) -> dict:
        folder = self.folders[number]
        if not (folder / record.SQUARE).is_file():
            raise PackError(f"the square {cell[0]},{cell[1]} is not finished")
        square = record.read_square(folder, self.form)
        if square["city"] != self.described.get("city"):
            raise CitiesDiffer(
                f"the square {cell[0]},{cell[1]} was recorded from another city than "
                f"{record.RECORD} names: {square['city']}, not {self.described.get('city')}")
        copies = [record.read_surfaces(folder, name, grain.side)
                  for name, grain in self.form.grains()]
        return {"cell": list(cell), "low_m": square["low_m"], "place": number,
                "corner": place_corner(number, self.form.fine.side),
                "coarse_corner": coarse_corner(number, self.form), "sum": square["sum"],
                "border_points": square["border_points"],
                "codes": {kind: codes_of([copy[kind] for copy in copies]) for kind in HEIGHTS}}

    def pieces(self, picture: int, values_of):
        """What lies in a picture: (corner, values), one square's values in memory at a time."""
        for number, entry in enumerate(self.entries):
            if number // PLACES_IN_A_PICTURE == picture:
                fine = record.read_surfaces(self.folders[number], "fine", self.form.fine.side)
                yield entry["corner"], values_of(fine, entry["codes"])
            if COARSE_PLACE // PLACES_IN_A_PICTURE == picture:
                coarse = record.read_surfaces(self.folders[number], "coarse",
                                              self.form.coarse.side)
                yield entry["coarse_corner"], values_of(coarse, entry["codes"])


def write_picture(path: Path, dtype: str, shape: tuple, nothing: int, pieces) -> dict:
    picture = np.memmap(path, dtype, "w+", shape=shape)
    picture[:] = nothing
    for (column, row), values in pieces:
        picture[row:row + values.shape[0], column:column + values.shape[1]] = values
    picture.flush()
    del picture
    return {"file": path.name, "sha256": sha256_of(path)}


def write_pictures(squares: Squares, out: Path) -> list[dict]:
    side = 2 * squares.form.fine.side
    pictures = [write_picture(out / name, "<u2", (side, side, 4), NOTHING,
                              squares.pieces(number, surfaces_of))
                for number, name in enumerate(SURFACE_PICTURES)]
    pictures += [write_picture(out / name, "u1", (side, side), NO_SHADE,
                               squares.pieces(number, lambda values, _: values["plants"]))
                 for number, name in enumerate(PLANT_PICTURES)]
    return pictures


def index_of(squares: Squares, pictures: list[dict]) -> dict:
    described = squares.described
    return {
        "format": FORMAT,
        "program": described["program"],
        "city": described["city"],
        "sun": {"to_sun": record.TO_SUN.tolist(), "right": record.RIGHT.tolist(),
                "up": record.UP.tolist(), "radius": record.SUN_RADIUS},
        "grid": {"corner_m": list(record.GRID_CORNER_M), **described["form"],
                 "rows": "up the sun plane"},
        "pose": described["pose"],
        "wind": described["wind"],
        "ground_models": described["ground_models"],
        "nothing": NOTHING,
        "pictures": pictures,
        "squares": squares.entries,
    }


def pack(record_dir: Path, out: Path) -> dict:
    """Writes the pictures and then the index, which is returned."""
    squares = Squares(record_dir)
    out.mkdir(parents=True, exist_ok=True)
    (out / INDEX).unlink(missing_ok=True)
    index = index_of(squares, write_pictures(squares, out))
    part = out / (INDEX + ".part")
    part.write_text(json.dumps(index, indent=1))
    part.replace(out / INDEX)
    return index


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Pack a record into the card's pictures.")
    parser.add_argument("record", type=Path, metavar="RECORD")
    parser.add_argument("out", type=Path, metavar="OUT")
    arguments = parser.parse_args(argv)
    try:
        pack(arguments.record, arguments.out)
    except (PackError, record.RecordError, OSError, ValueError, KeyError) as error:
        print(f"pack: {type(error).__name__}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

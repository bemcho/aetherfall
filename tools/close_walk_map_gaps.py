#!/usr/bin/env python3
"""Gives the gaps of the city's walk map that lie under a way the height of the real stone there.

Run: python3 -B tools/close_walk_map_gaps.py CITY --way WEST,NORTH,EAST,SOUTH,CELLS --write NEW.bin

CITY is a folder with `heights.bin`. The walking tiles are read from `walk/cells` beside it, or from
the folder `--tiles` names. A way is straight, east or south, and reaches CELLS to each side of its
middle. `--way` may be given several times.

A gap is closed only where the stone has free floor for a person, at most a step from the cell beside
it, and no deep water. A single gap that cannot be closed is an error, and then nothing is written.
No other cell changes. NEW.bin must not exist: a city's own file is never written over.
"""

from __future__ import annotations

import argparse
from collections.abc import Iterator
from dataclasses import replace
from pathlib import Path
import sys

import numpy as np

from find_city_ways import (
    MAX_STEP_CM,
    MISSING,
    CannotFindWays,
    Ground,
    Line,
    Stone,
    Width,
    line_along,
)

SIDES = ((0, -1), (0, 1), (-1, 0), (1, 0))  # rows and columns to the cells beside a cell
HALF_OF_THE_CELLS_ROUND = ((0, 1), (1, -1), (1, 0), (1, 1))  # the others see the pair from there


class CannotClose(Exception):
    """A gap under a way that has to stay."""


def with_gaps_closed(ground: Ground, stone: Stone, lines: list[Line]) -> Ground:
    """The walk map without gaps under these ways."""
    under = np.zeros(ground.heights_cm.shape, bool)
    for line in lines:
        under[cells_under(line, ground)] = True
    closed = ground
    while (gaps := under & (closed.heights_cm == MISSING)).any():
        wider = with_edges_closed(closed, stone, gaps)
        if (wider.heights_cm == closed.heights_cm).all():
            refuse(gaps, ground, "no free stone within a step of the cells beside it")
        closed = wider
    changed = closed.heights_cm != ground.heights_cm
    refuse(changed & stone.deep_water(ground), ground, "deep water")
    refuse(changed & steps_within(closed.heights_cm, under), ground, "a step to the next cell")
    return closed


def cells_under(line: Line, ground: Ground) -> tuple[slice, slice]:
    along = slice(line.start - line.width.cells, line.end + line.width.cells + 1)
    aside = slice(line.at - line.width.cells, line.at + line.width.cells + 1)
    south, east = (aside, along) if line.along == 0 else (along, aside)
    west, north = ground.north_west
    rows, columns = ground.heights_cm.shape
    if not (north <= south.start and south.stop <= north + rows
            and west <= east.start and east.stop <= west + columns):
        raise CannotClose(f"the way {line.run} leaves the walk map")
    return (slice(south.start - north, south.stop - north),
            slice(east.start - west, east.stop - west))


def with_edges_closed(ground: Ground, stone: Stone, gaps: np.ndarray) -> Ground:
    """The map with those gaps closed that lie beside a cell with ground."""
    heights = ground.heights_cm.copy()
    west, north = ground.north_west
    for side in SIDES:
        beside = np.where(gaps, moved(ground.heights_cm, side), MISSING)
        for east, south, up in stone.free_floors(replace(ground, heights_cm=beside),
                                                 box_of(gaps, ground)):
            row, column = south - north, east - west
            still_open = heights[row, column] == MISSING
            heights[row[still_open], column[still_open]] = np.rint(up[still_open] * 100)
    return replace(ground, heights_cm=heights)


def moved(cells: np.ndarray, side: tuple[int, int]) -> np.ndarray:
    """For each cell the one that lies `side` of it, MISSING beyond the edge."""
    south, east = side
    rows, columns = cells.shape
    padded = np.pad(cells, 1, constant_values=MISSING)
    return padded[1 + south : 1 + south + rows, 1 + east : 1 + east + columns]


def box_of(cells: np.ndarray, ground: Ground) -> tuple[int, int, int, int]:
    rows, columns = np.nonzero(cells)
    west, north = ground.north_west
    return (int(columns.min()) + west, int(rows.min()) + north,
            int(columns.max()) + west, int(rows.max()) + north)


def steps_within(heights_cm: np.ndarray, under: np.ndarray) -> np.ndarray:
    """The cells under a way with more than a step to a cell round them that is under it too."""
    own = np.where(under, heights_cm, MISSING)
    steps = np.zeros(under.shape, bool)
    for south, east in HALF_OF_THE_CELLS_ROUND:
        for side in ((south, east), (-south, -east)):
            other = moved(own, side)
            both = (own != MISSING) & (other != MISSING)
            steps |= both & (np.abs(own - other) > MAX_STEP_CM)
    return steps


def refuse(cells: np.ndarray, ground: Ground, reason: str) -> None:
    if cells.any():
        places = ", ".join(map(str, places_of(cells, ground)))
        raise CannotClose(f"{reason} at east, south: {places}")


def places_of(cells: np.ndarray, ground: Ground) -> Iterator[tuple[int, int]]:
    west, north = ground.north_west
    for row, column in np.argwhere(cells).tolist():
        yield column + west, row + north


def way_named(text: str) -> Line:
    west, north, east, south, cells = map(int, text.split(","))
    is_straight = (west == east) != (north == south)
    if not is_straight or east < west or south < north or cells < 1:
        raise argparse.ArgumentTypeError(f"{text}: a way is straight and leads east or south")
    return line_along(((west, north), (east, south)), Width(cells))


def main(arguments: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("city", type=Path, help="folder with the city's heights.bin")
    parser.add_argument("--way", type=way_named, action="append", required=True, dest="ways",
                        metavar="WEST,NORTH,EAST,SOUTH,CELLS")
    parser.add_argument("--write", type=Path, required=True, help="the new file")
    parser.add_argument("--tiles", type=Path, help="folder with the walking tiles' cells.json")
    options = parser.parse_args(arguments)
    try:
        ground = Ground.read(options.city / "heights.bin")
        stone = Stone(options.tiles or options.city.parent / "walk" / "cells")
        closed = with_gaps_closed(ground, stone, options.ways)
        with options.write.open("xb") as file:
            file.write(closed.heights_cm.astype("<i2").tobytes())
    except (OSError, ValueError, KeyError, CannotFindWays, CannotClose) as error:
        print(f"close_walk_map_gaps: {type(error).__name__}: {error}", file=sys.stderr)
        return 2
    for east, south in places_of(closed.heights_cm != ground.heights_cm, ground):
        print(f"closed ({east}, {south}) at {closed.height_at(east, south):.2f}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

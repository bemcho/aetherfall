#!/usr/bin/env python3
"""Check a city's walking tiles on paper: where does a body get to from the square?

    python3 -B tools/check_walk_tiles.py CITY TILES

TILES is a folder of bake_walk_tiles.py. The check fails when a file is not the one that cells.json
names, when the tiles belong to another city, when deep.water is missing or not that of these tiles,
when the body reaches a floor under water that is deeper than 10 real cm, or when it does not reach
one of PLACES. Still water is known only by the word "water" in the last part of its material's name,
here as in the bake: look at a new city's pools by eye.

The body stands on a floor of at most 45 degrees where there is room for it between a step's height
and its own, both within 3 real cm. It goes on to the next column of the grid where the floors differ
by at most a step. The grid is one unit, a third of a real metre: a gap narrower than about a real metre
may be missed. So a place that is reached can be walked to; one that is not needs a look at the place.

Where the tiles have the Weigh House's rooms, the feet change to their file as in the game, and the
hall is one more place to reach.
"""

import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys
from typing import NamedTuple

import numpy as np
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

from bake_walk_tiles import BORDER, INDEX, NO_CELL, WATER_FILE, deep_water_of, flow_sum, unpacked
from check_city_full_release import MIB, RC_REGISTER, load, read, require
from walk_water import ALMOST_UPRIGHT, BODY_HEIGHT, DEEP, PROBE, UNITS_PER_M, Square, surfaces, water_faces

CELL_LIMIT = 64 * MIB
RADIUS = 0.30 * UNITS_PER_M
STEP = 0.35 * UNITS_PER_M
STEEPEST = np.cos(np.radians(45))
# More than any height in the city, to put a column and a height into one number.
TALLEST = 10_000.0
# The body's room is looked up in small boxes of this size in plan and in height. Every surface is
# walked over in smaller steps than a body is wide and has room, its edges and corners too.
PLAN, UP, SAMPLE = 0.25, 0.1, 0.4
POINTS_AT_ONCE = 2_000_000
START = (3.0, 36.0, 100.0)
# Places that a walker must reach: east, up, south.
PLACES = {
    "the great stair's top, at the Weigh House door": (0, 57, -3),
    "the great stair's foot": (0, 1.3, 330),
    "the west garden": (-50, -0.5, 285),
    "the east garden": (60, -0.3, 290),
    "the greenhouse's first plot": (-309, 1.6, -241),
    "the greenhouse's second plot": (-251, 1.6, -241),
    "the canal bridge's west end": (165, 3.6, 200),
    "the canal bridge's middle": (200, 11.3, 196),
    "the canal bridge's east end": (232, 3, 192),
    "the canal's bank": (170, 3.8, 230),
    "the terrace in the south-west": (-152, -3.6, 329),
    "the north rim": (50, 8.2, -330),
    "the west edge": (-430, 7.6, 0),
    "the east edge": (442, 3.8, 0),
}
IN_THE_ROOMS = {"the Weigh House's hall": (2, 57, -25)}


class Floors(NamedTuple):
    """Places to stand: the grid's column east and south, the height, and how deep under water."""
    east: np.ndarray
    south: np.ndarray
    up: np.ndarray
    depth: np.ndarray

    def where(self, chosen):
        return Floors(*(line[chosen] for line in self))

    def in_order(self):
        return self.where(np.lexsort((self.up, self.south, self.east)))


def without_covered(floors):
    """A floor with another one at most a step over it is not stood on: the body stands on the upper."""
    floors = floors.in_order()
    beside = [np.diff(line, append=np.inf) for line in floors]
    return floors.where((beside[0] != 0) | (beside[1] != 0) | (beside[2] > STEP))


def points_on(faces):
    longest = np.linalg.norm(faces - np.roll(faces, 1, 1), axis=2).max(1)
    parts = np.ceil(longest / SAMPLE).astype(int).clip(1)
    for n in np.unique(parts):
        i, j = np.meshgrid(np.arange(n + 1), np.arange(n + 1))
        inside = i + j <= n
        s, t = i[inside] / n, j[inside] / n
        group = faces[parts == n]
        at_once = max(1, POINTS_AT_ONCE // len(s))
        for start in range(0, len(group), at_once):
            a, b, c = group[start:start + at_once].transpose(1, 0, 2)
            yield (a[:, None] + s[None, :, None] * (b - a)[:, None]
                   + t[None, :, None] * (c - a)[:, None]).reshape(-1, 3)


def room_for_a_body(faces, floors, square):
    """Which floors have it. `faces` reach BORDER beyond the square."""
    corner = np.array([square.west - BORDER, floors.up.min() - 1, square.north - BORDER])
    wide, deep = (int((size + 2 * BORDER) / PLAN) for size in (square.wide, square.deep))
    tall = int((floors.up.max() + BODY_HEIGHT + 1 - corner[1]) / UP) + 2
    taken = np.zeros((wide, deep, tall), bool)
    for points in points_on(faces):
        at = np.floor((points - corner) / (PLAN, UP, PLAN)).astype(int)
        at = at[((at >= 0) & (at < (wide, tall, deep))).all(1)]
        taken[at[:, 0], at[:, 2], at[:, 1]] = True
    below = np.concatenate([np.zeros((wide, deep, 1), np.uint16), np.cumsum(taken, 2, dtype=np.uint16)], 2)
    column_east = ((floors.east + PROBE - corner[0]) / PLAN).astype(int)
    column_south = ((floors.south + PROBE - corner[2]) / PLAN).astype(int)
    knee = np.ceil((floors.up + STEP - corner[1]) / UP).astype(int)
    head = np.floor((floors.up + BODY_HEIGHT - corner[1]) / UP).astype(int)
    free = np.ones(len(floors.up), bool)
    reach = int(np.ceil(RADIUS / PLAN))
    for east in range(-reach, reach):
        for south in range(-reach, reach):
            if np.hypot(east + 0.5, south + 0.5) * PLAN <= RADIUS:
                i, j = column_east + east, column_south + south
                free &= below[i, j, head] == below[i, j, knee]
    return free


def standing_places(faces, square, water):
    east, south, up = surfaces(faces, square, STEEPEST)
    floors = without_covered(Floors(east, south, up, np.zeros(len(up))))
    if not len(floors.up):
        return floors
    floors = floors._replace(depth=depth_under_water(floors, faces, water, square))
    return floors.where(room_for_a_body(faces, floors, square))


def depth_under_water(floors, faces, water, square):
    """Water covers the floor that it lies on, with nothing solid more than a step over the floor between."""
    def in_one_number(east, south, up):
        return ((east - square.west) * square.deep + south - square.north) * TALLEST + up + TALLEST / 2

    depth = np.zeros(len(floors.up))
    standing = in_one_number(floors.east, floors.south, floors.up)
    solid = np.sort(in_one_number(*surfaces(faces, square, ALMOST_UPRIGHT)))
    for sheet in water:
        surface = in_one_number(*surfaces(sheet, square, ALMOST_UPRIGHT))
        floor = np.searchsorted(standing, surface, "right") - 1
        own = (floor >= 0) & (standing[floor] // TALLEST == surface // TALLEST)
        floor, surface = floor[own], surface[own]
        bed = solid[np.searchsorted(solid, surface, "right") - 1]
        covers = bed - standing[floor] <= STEP
        np.maximum.at(depth, floor[covers], (surface - standing[floor])[covers])
    return depth


def water_over(sheets, square):
    """The parts of the water that can lie over the square."""
    low, high = (square.west, square.north), (square.west + square.wide, square.north + square.deep)
    for faces in sheets:
        plan = faces[:, :, [0, 2]]
        yield faces[((plan.max(1) >= low) & (plan.min(1) <= high)).all(1)]


def reached_from(floors, start):
    """The floors that are one with the floor nearest to `start`, in order."""
    floors = floors.in_order()
    long = int(np.ptp(floors.south)) + 3
    column = (floors.east - floors.east.min()) * long + floors.south - floors.south.min()
    pairs = []
    for east, south in ((1, 0), (0, 1), (1, 1), (1, -1)):
        wanted = column + east * long + south
        first, last = (np.searchsorted(column, wanted, side) for side in ("left", "right"))
        for level in range(int((last - first).max(initial=0))):
            here = np.flatnonzero(first + level < last)
            there = first[here] + level
            near = np.abs(floors.up[here] - floors.up[there]) <= STEP * np.hypot(east, south)
            pairs.append(np.stack([here[near], there[near]]))
    here, there = np.concatenate(pairs, 1)
    graph = coo_matrix((np.ones(len(here), bool), (here, there)), (len(column),) * 2)
    piece = connected_components(graph, directed=False)[1]
    away = np.linalg.norm(np.stack(floors[:3], 1) + (0.5, 0.5, 0) - np.array(start)[[0, 2, 1]], axis=1)
    require(away.min() <= 2 * STEP, "no floor at the start")
    return floors.where(piece == piece[np.argmin(away)])


def is_reached(floors, place):
    east, up, south = place
    near = np.hypot(floors.east + 0.5 - east, floors.south + 0.5 - south) <= 2
    return bool((np.abs(floors.up[near] - up) <= STEP).any())


def read_index(city, folder):
    """cells.json, and the sum of the register that every file has to name."""
    index = json.loads(load(folder / INDEX))
    digest = hashlib.sha256(load(city / RC_REGISTER)).digest()
    require(index["register_sha256"] == digest.hex() and index["flow_sha256"] == flow_sum(city),
            "the tiles belong to another city")
    files = index["cells"] + [index[extra] for extra in ("rooms", "greenhouse") if extra in index]
    require({path.name for path in folder.glob("*.solid")} == {entry["file"] for entry in files},
            "files that cells.json does not name, or names without a file")
    return index, digest


def triangles_of(folder, entry, digest, cell):
    raw = read(folder / entry["file"], entry["sha256"], entry["bytes"], CELL_LIMIT)
    return unpacked(raw, digest, cell).astype(float)


def are_asked_of(rooms, floors):
    """Whether the game asks the rooms' file at these floors, and not the cell."""
    feet = np.stack([floors.east + 0.5, floors.up, floors.south + 0.5], 1)
    return ((feet >= rooms["asked_low"]) & (feet <= rooms["asked_high"])).all(1)


def all_standing_places(city, folder, index, digest):
    """Of each cell, and of the rooms where the game asks them."""
    water, size, rooms = list(water_faces(city)), index["cell_units"], index.get("rooms")
    for cell in index["cells"]:
        square = Square(cell["east"] * size, cell["south"] * size, size, size)
        faces = triangles_of(folder, cell, digest, (cell["east"], cell["south"]))
        floors = standing_places(faces, square, water_over(water, square))
        yield floors.where(~are_asked_of(rooms, floors)) if rooms else floors
    if rooms:
        (west, _, north), (east, _, south) = np.floor(rooms["asked_low"]), np.ceil(rooms["asked_high"])
        square = Square(int(west), int(north), int(east - west), int(south - north))
        faces = triangles_of(folder, rooms, digest, NO_CELL)
        floors = standing_places(faces, square, water_over(water, square))
        yield floors.where(are_asked_of(rooms, floors))


def check_greenhouse(folder, entry, digest):
    """That it is whole and fills its box, by which the game finds its cells. It stands where the player builds it."""
    corners = triangles_of(folder, entry, digest, NO_CELL).reshape(-1, 3)
    require(entry["low"] == corners.min(0).tolist() and entry["high"] == corners.max(0).tolist(),
            "cells.json names another box than the greenhouse has")


def check_deep_water(city, folder):
    """Without this file the game plays on, and a jump can end in deep water: only this check tells."""
    path = folder / WATER_FILE
    require(path.is_file(), f"no {WATER_FILE}: bake_walk_tiles.py CITY TILES --only-water writes it")
    require(path.read_bytes() == deep_water_of(city, folder), f"{WATER_FILE} is not that of these tiles")


def check(city, folder, start=START, places=PLACES):
    """What is wrong, line by line, and the floors that the body reaches."""
    index, digest = read_index(city, folder)
    if "greenhouse" in index:
        check_greenhouse(folder, index["greenhouse"], digest)
    found = list(all_standing_places(city, folder, index, digest))
    check_deep_water(city, folder)
    if "rooms" in index:
        places = places | IN_THE_ROOMS
    reached = reached_from(Floors(*map(np.concatenate, zip(*found))), start)
    depth = reached.depth
    faults = [f"not reached: {name}" for name, place in places.items() if not is_reached(reached, place)]
    if (depth > DEEP).any():
        worst = np.argmax(depth)
        faults.append(f"{square_metres((depth > DEEP).sum()):.0f} real m2 of reached floor lie under water, "
                      f"deepest {depth[worst] / UNITS_PER_M * 100:.0f} real cm at "
                      f"({reached.east[worst]}, {reached.up[worst]:.1f}, {reached.south[worst]})")
    return faults, reached


def square_metres(columns):
    return columns / UNITS_PER_M ** 2


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("city", type=Path)
    parser.add_argument("tiles", type=Path)
    parser.add_argument("--reached", type=Path, help="write the reached floors here, as an .npz")
    args = parser.parse_args(argv)
    try:
        faults, reached = check(args.city, args.tiles)
        if args.reached:
            np.savez_compressed(args.reached, **reached._asdict())
    except (OSError, ValueError, KeyError, TypeError, IndexError, struct.error) as error:
        print(f"Cannot check the walking tiles: {error}", file=sys.stderr)
        return 1
    print(f"{square_metres(len(reached.up)):.0f} real m2 of floor reached")
    for fault in faults:
        print(f"FAULT {fault}")
    return int(bool(faults))


if __name__ == "__main__":
    sys.exit(main())

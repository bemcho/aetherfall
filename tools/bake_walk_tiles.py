#!/usr/bin/env python3
"""Bake what stops a walking body in the whole city, in cells that the game loads around the walker.

    python3 -B tools/bake_walk_tiles.py CITY OUT --gardens GARDENS --greenhouse GREENHOUSE [--rooms Walking.glb] [--moving-lift]
    python3 -B tools/bake_walk_tiles.py CITY OUT --only-water

OUT is a new folder. It gets one file EAST_SOUTH.solid for each cell with anything solid in it, and
cells.json with the sums of the city's register and flowing water, and each file's triangles, size
and SHA-256. The same city, gardens, greenhouse and rooms give the same bytes. Coordinates are east,
up from the city root, south, 3 to a real metre. In it are the registered parts as they stand once the gardens of GARDENS are planted,
and the trunks of its trees (walk_gardens.py). The greenhouse, which the player builds, has a file of the same
kind that belongs to no cell (walk_greenhouse.py).

A cell holds every whole triangle that comes within a body's width of it, so that a body near its
border meets the same walls from either side. Its file is a header (`HEADER`), its corners as three
16-bit numbers from `low` in steps of `step`, the same in every file, and three corner numbers a triangle: 16-bit where the
cell has at most 65,536 corners, else 32-bit. All numbers are little-endian. Water deeper than
10 real cm has the unseen rim of walk_water.py.

WATER_FILE says where that deep water is, for whoever comes down inside the rim (walk_water.py). It is made from
the finished cells and cells.json does not name it: it names the city's sums and its own itself. With
--only-water it is added to the finished cells in OUT, with the same bytes.

With --rooms the great gate stands open in the cells and the Weigh House's rooms go into ROOMS, a file
of the same kind that belongs to no cell. CITY has to be one that cut_weigh_house_rooms.py has been
through. The game asks that file, and no cell, while the feet are between `asked_low` and `asked_high`
of cells.json: the rooms' own box, `low` to `high`, a body's width around it and a body's height below.
It also holds all that the cells hold there and as far as a body reaches from there, but for the city's
stone that stands in a room behind the glass. So a body meets the same on both sides of the change, and
another set of rooms changes ROOMS alone.
"""

import argparse
import hashlib
import json
from pathlib import Path
import struct
import sys
import tempfile

import numpy as np

from bake_walk_solid import (GLASS_SOUTH, BakeError, Box, Obstacles, read_rooms, registered_parts,
                             solid_faces)
from check_city_buildings import read_detail
from check_city_full_release import require
from cut_weigh_house_rooms import walked_rooms
from walk_gardens import Gardens
from walk_greenhouse import greenhouse_faces, list_sum
from walk_water import BODY_HEIGHT, FLOW, Square, WaterRim, overlap, water_faces

MAGIC = b"AFCELL01"
# magic, register, cell east and south, corners, triangles, low corner, step
HEADER = struct.Struct("<8s32s2i2I3f3f")
CELL = 32
BORDER = 2.0
TOP = 65535
# One grid for the whole city: a corner has the same bits in every file that holds it, so a wall or a
# floor goes on over a border without a step. 2.6 real mm.
STEPS_PER_UNIT = 128
STEP = 3 * (1 / STEPS_PER_UNIT,)
INDEX = "cells.json"
ROOMS = "rooms.solid"
WATER_FILE = "deep.water"
GREENHOUSE = "greenhouse.solid"
# Stands in the files of the rooms and the greenhouse where a cell has its numbers.
NO_CELL = (-2**31, -2**31)


def file_name(cell):
    return "{}_{}.solid".format(*cell)


def cells_near(faces):
    """Pairs of (triangle, cell east, cell south) that lie within BORDER of each other in plan."""
    plan = faces[:, :, [0, 2]].astype(float)
    low = np.floor((plan.min(1) - BORDER) / CELL).astype(int)
    high = np.floor((plan.max(1) + BORDER) / CELL).astype(int)
    wide, deep = (high - low + 1).T
    copies = wide * deep
    which = np.repeat(np.arange(len(faces)), copies)
    step = np.arange(len(which)) - np.repeat(np.cumsum(copies) - copies, copies)
    return which, low[which, 0] + step % wide[which], low[which, 1] + step // wide[which]


class Heaps:
    """The plain triangles of each cell, on the disk: the whole city does not fit into memory."""

    def __init__(self, folder):
        self.folder = folder
        self.cells = set()

    def add(self, faces):
        which, east, south = cells_near(faces)
        order = np.lexsort((east, south))
        which, east, south = which[order], east[order], south[order]
        borders = np.flatnonzero((np.diff(east) != 0) | (np.diff(south) != 0)) + 1
        for own in np.split(np.arange(len(which)), borders):
            if len(own):
                cell = int(east[own[0]]), int(south[own[0]])
                self.cells.add(cell)
                with self.path(cell).open("ab") as stream:
                    faces[which[own]].astype("<f4").tofile(stream)

    def path(self, cell):
        return self.folder / "{}_{}.f32".format(*cell)

    def faces(self, cell):
        return np.fromfile(self.path(cell), "<f4").reshape(-1, 3, 3)


def packed(faces, digest, cell, name):
    """The bytes of the file `name`, or None where no triangle with an area is left."""
    corners = faces.reshape(-1, 3).astype(float) * STEPS_PER_UNIT
    low = np.floor(corners.min(0))
    grid = (np.rint(corners) - low).astype(int)
    if grid.max() > TOP:
        raise BakeError(f"{name}: longer than {(TOP + 1) // STEPS_PER_UNIT} units")
    grid, index = np.unique(grid, axis=0, return_inverse=True)
    index = index.reshape(-1, 3)
    a, b, c = (grid[corner] for corner in index.T)
    index = np.unique(index[np.cross(b - a, c - a).any(1)], axis=0)
    if not len(index):
        return None
    header = HEADER.pack(MAGIC, digest, *cell, len(grid), len(index), *low / STEPS_PER_UNIT, *STEP)
    return header + grid.astype("<u2").tobytes() + index.astype(index_type(len(grid))).tobytes()


def index_type(corners):
    return "<u2" if corners <= TOP + 1 else "<u4"


def triangles_in(raw):
    return HEADER.unpack_from(raw)[5]


def unpacked(raw, digest, cell):
    """The triangles of a cell's file, as the game will see them."""
    require(len(raw) >= HEADER.size, "short cell file")
    magic, own_digest, east, south, corners, triangles, *box = HEADER.unpack_from(raw)
    require(magic == MAGIC and own_digest == digest and (east, south) == cell, "cell of another city or place")
    on_the_grid = all((low * STEPS_PER_UNIT).is_integer() for low in box[:3])
    require(tuple(box[3:]) == STEP and on_the_grid, "cell of another grid")
    kind = np.dtype(index_type(corners))
    require(len(raw) == HEADER.size + 6 * corners + 3 * kind.itemsize * triangles, "cell file length")
    grid = np.frombuffer(raw, "<u2", 3 * corners, HEADER.size).reshape(-1, 3)
    index = np.frombuffer(raw, kind, 3 * triangles, HEADER.size + 6 * corners).reshape(-1, 3)
    require(index.max(initial=0) < corners, "corner number")
    low, step = np.array(box[:3], "<f4"), np.array(box[3:], "<f4")
    return (low + grid.astype("<f4") * step)[index]


def written(out, name, raw):
    """What cells.json says of every file."""
    (out / name).write_bytes(raw)
    return dict(file=name, triangles=triangles_in(raw), bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())


class House:
    """The Weigh House's rooms, and what of the city a body meets in and around their box."""

    def __init__(self, walking):
        raw = walking.read_bytes()
        self.walking_sum = hashlib.sha256(raw).hexdigest()
        self.rooms = walked_rooms(raw)
        self.stone = read_rooms(walking).faces
        self.low, self.high = self.stone.min((0, 1)).astype(float), self.stone.max((0, 1)).astype(float)
        self.asked = Box(self.low - (BORDER, BODY_HEIGHT, BORDER), self.high + BORDER)
        self.met = Box(self.asked.low - BORDER, self.asked.high + (BORDER, BODY_HEIGHT, BORDER))
        self.city = []

    def add(self, faces):
        faces = faces[((faces.max(1) >= self.met.low) & (faces.min(1) <= self.met.high)).all(1)]
        behind_the_glass = faces[:, :, 2].max(1) < GLASS_SOUTH
        self.city += [faces[~behind_the_glass], self.outside_the_rooms(faces[behind_the_glass])]

    def outside_the_rooms(self, faces):
        """Without the faces that lie wholly in one room. What only reaches into a room stands outside too."""
        for room in self.rooms:
            beyond = faces.astype(float) @ room.planes[:, :3].T + room.planes[:, 3]
            faces = faces[(beyond > 0).any((1, 2))]
        return faces

    def write(self, out, digest):
        """The entry of cells.json."""
        raw = packed(np.concatenate([self.stone, *self.city]), digest, NO_CELL, ROOMS)
        return written(out, ROOMS, raw) | dict(
            walking_sha256=self.walking_sum, low=self.low.tolist(), high=self.high.tolist(), glass_south=GLASS_SOUTH,
            asked_low=self.asked.low.tolist(), asked_high=self.asked.high.tolist())


def heap_up(city, parts, heaps, house=None, gardens=None, *, moving_lift=False):
    """All solid triangles of the city's parts into their cells."""
    everywhere = Box(np.full(3, -np.inf), np.full(3, np.inf))
    obstacles = Obstacles(with_rooms=house is not None, moving_lift=moving_lift)
    for part in parts:
        try:
            raw = gardens.standing(city, part) if gardens else read_detail(city, part)
            if raw is None:
                continue
            for faces in solid_faces(raw, part, obstacles, everywhere):
                heaps.add(faces)
                if house:
                    house.add(faces)
        except (ValueError, KeyError, TypeError, IndexError, struct.error) as error:
            raise BakeError(f"{part['id']}: {error}") from error
    obstacles.check_lift()
    if not heaps.cells:
        raise BakeError("nothing in this city is solid")
    if house and not obstacles.hidden_nodes:
        raise BakeError("stone fills the rooms of this city: run cut_weigh_house_rooms.py on it first")


def rim_of_the_water(city, heaps):
    """Lays the footing between the stepping stones too: it is ground for the rim."""
    rim = WaterRim(water_faces(city))
    heaps.add(rim.footing())
    for cell in sorted(heaps.cells):
        east, south = cell
        rim.lay_ground(heaps.faces(cell), Square(east * CELL, south * CELL, CELL, CELL))
    return rim.faces()


def flow_sum(city):
    """The flowing water is not in the register."""
    return hashlib.sha256((city / FLOW).read_bytes()).hexdigest()


def deep_water_of(city, out):
    """The bytes of WATER_FILE for the city's finished cells in `out`."""
    index = json.loads((out / INDEX).read_text())
    register, flow = registered_parts(city)[0], flow_sum(city)
    require((index["register_sha256"], index["flow_sha256"]) == (register.hex(), flow), "cells of another city")
    rim = WaterRim(water_faces(city))
    for entry in index["cells"]:
        cell = entry["east"], entry["south"]
        square = Square(cell[0] * CELL, cell[1] * CELL, CELL, CELL)
        if not (rim.square and overlap(rim.square, square)):
            continue
        raw = (out / entry["file"]).read_bytes()
        require(hashlib.sha256(raw).hexdigest() == entry["sha256"], f"{entry['file']} is damaged")
        rim.lay_ground(unpacked(raw, register, cell), square)
    return rim.deep_water(register, bytes.fromhex(flow))


def add_water(city, out):
    """Writes the city's deep water beside its finished cells in `out`, and gives back the file's bytes."""
    raw = deep_water_of(city, out)
    (out / WATER_FILE).write_bytes(raw)
    return raw


def bake(city, out, walking=None, gardens_folder=None, greenhouse=None, *, moving_lift=False):
    """`out` appears only when all of it is there. `gardens_folder` and `greenhouse` are the folders of the city's
    gardens and of its greenhouse."""
    require(not out.exists(), f"{out} exists already")
    house = House(walking) if walking else None
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent, prefix=f"{out.name}-") as folder:
        baked, plain = (Path(folder) / name for name in ("baked", "plain"))
        baked.mkdir()
        plain.mkdir()
        index = bake_into(city, baked, Heaps(plain), house, gardens_folder, greenhouse,
                          moving_lift=moving_lift)
        baked.rename(out)
    return index


def write_greenhouse(folder, faces, out, digest):
    """The entry of cells.json."""
    raw = packed(faces, digest, NO_CELL, GREENHOUSE)
    corners = unpacked(raw, digest, NO_CELL).reshape(-1, 3).astype(float)
    return written(out, GREENHOUSE, raw) | dict(list_sha256=list_sum(folder), low=corners.min(0).tolist(),
                                                high=corners.max(0).tolist())


def bake_into(city, out, heaps, house=None, gardens_folder=None, greenhouse=None, *, moving_lift=False):
    digest, parts = registered_parts(city)
    gardens = Gardens(gardens_folder, digest) if gardens_folder else None
    if gardens:
        gardens.check_parts(parts)
    # Before the long work, so that a wrong folder is told at once.
    greenhouse_stone = greenhouse_faces(greenhouse, digest) if greenhouse else None
    heap_up(city, parts, heaps, house, gardens, moving_lift=moving_lift)
    rim = rim_of_the_water(city, heaps)
    for faces in (rim, gardens.trunks()) if gardens else (rim,):
        heaps.add(faces)
        if house:
            house.add(faces)
    files = []
    for cell in sorted(heaps.cells):
        raw = packed(heaps.faces(cell), digest, cell, file_name(cell))
        if raw is None:
            continue
        files.append(written(out, file_name(cell), raw) | dict(east=cell[0], south=cell[1]))
    index = dict(format=MAGIC.decode(), register_sha256=digest.hex(), flow_sha256=flow_sum(city), cell_units=CELL,
                 border_units=BORDER, steps_per_unit=STEPS_PER_UNIT, rim_triangles=len(rim), cells=files)
    if moving_lift:
        index["moving_lift"] = True
    if gardens:
        index["gardens"] = gardens.entry()
    if house:
        index["rooms"] = house.write(out, digest)
    if greenhouse:
        index["greenhouse"] = write_greenhouse(greenhouse, greenhouse_stone, out, digest)
    (out / INDEX).write_text(json.dumps(index, indent=1) + "\n")
    add_water(city, out)
    return index


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("city", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--gardens", type=Path, help="the folder of the city's gardens")
    parser.add_argument("--greenhouse", type=Path, help="the folder of the city's greenhouse")
    parser.add_argument("--rooms", type=Path, help="Walking.glb: the rooms of the Weigh House")
    parser.add_argument("--moving-lift", action="store_true",
                        help="leave the working cabin and its doors to the game's moving solids")
    parser.add_argument("--only-water", action="store_true", help=f"only write {WATER_FILE} beside finished cells")
    args = parser.parse_args(argv)
    if args.only_water == any((args.gardens, args.greenhouse, args.rooms, args.moving_lift)):
        parser.error("either --only-water or the folders of the gardens and the greenhouse")
    if not args.only_water and not (args.gardens and args.greenhouse):
        parser.error("--gardens and --greenhouse are both needed")
    try:
        if args.only_water:
            raw = add_water(args.city, args.out)
            print(f"{WATER_FILE}: {len(raw)} bytes, SHA-256 {hashlib.sha256(raw).hexdigest()}")
            return 0
        index = bake(args.city, args.out, args.rooms, args.gardens, args.greenhouse,
                     moving_lift=args.moving_lift)
    except (OSError, ValueError, KeyError, TypeError, IndexError, struct.error) as error:
        print(f"Cannot bake the walking tiles: {error}", file=sys.stderr)
        return 1
    total = sum(cell["bytes"] for cell in index["cells"])
    print(f"{len(index['cells'])} cells, {total / 1e6:.0f} MB, {index['rim_triangles']} triangles of rim, "
          f"{index['gardens']['trees']} trees")
    return 0


if __name__ == "__main__":
    sys.exit(main())

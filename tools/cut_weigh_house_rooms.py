#!/usr/bin/env python3
"""Group the stone that stands in the Weigh House's rooms, so that the game can hide it.

    python3 -B tools/cut_weigh_house_rooms.py CITY_COPY Walking.glb

No face is lost: triangles go into nodes of their own, with their corners to the bit, so the house
looks the same from outside. `PART | behind the gate` is what stands in the hall behind the glass,
`PART | in the rooms` what stands in the great hall and the other rooms. Only what runs through the front
into the hall is cut, a column's foot or the end of a rail, and that in the plane of the glass, where
the wall covers the cut.
CITY_COPY is a private copy. Its files may be hard links: each is written new. The gardens beside it
draw some parts from files of their own: those are grouped too. The greenhouse beside it names the new
city afterwards, and the game has to be told the new sum of its list.
"""

import argparse
import hashlib
import itertools
import json
import os
from pathlib import Path
import struct
from typing import NamedTuple

import numpy as np
from scipy.spatial import ConvexHull

from check_city_buildings import accessor, matrix_in_part, node_matrix, nodes_above, placed
from check_city_full_release import (BEHIND_THE_GATE, GROUPS_IN_THE_ROOMS, IN_THE_ROOMS, PLACEMENT,
                                     RC_REGISTER, SUMS, decode, glb_chunks, load, mesh_indices, require)

PARTS = ("weigh-house", "meridian-great-doors", "great-stair", "infill")
# The liked front, and the glass that the drawn hall stands behind. The backs of its gates belong in
# the hall, but not the backs of its columns.
KEPT_PREFIX = "Weigh House | Front"
COLUMNS_PREFIX = "Weigh House | Front column"
KEPT = {"Weigh House | Hall glass", "Meridian | Lit glass"}
FLOORS = {"Floor", "Landing", "Half landing", "Tread"}
CEILINGS = {"Ceiling"}
CORNERS = 8
# City units, three to a real metre. The great hall is the tallest room.
TALLEST_ROOM = 69.0
# A face on a room's wall would flicker against it, so the rooms reach this far into their walls.
INTO_THE_WALL = 0.05
# What reaches no farther through a plane than this touches it.
HAIR = 0.005
GLASS_SOUTH = -9.2
HALL_NORTH = -39.2
GARDENS = "gardens"
GREENHOUSE = "greenhouse"
GREENHOUSE_LIST = "house.json"
GARDEN_LAYOUT = "garden-layout.json"
GARDEN_SUBTRACTIONS = "subtractions.json"
THROUGH_THE_FRONT = " | cut at the glass"
WIDTHS = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}
NUMBERS = {5121: "u1", 5123: "<u2", 5125: "<u4", 5126: "<f4"}


class Room:
    """The air over one floor and under one ceiling: half spaces `normal . point + offset <= 0`."""

    def __init__(self, floor, ceiling):
        sides = [ConvexHull(solid[:, [0, 2]]).equations for solid in (floor, ceiling)]
        upright = [(east, 0, south, off - INTO_THE_WALL) for east, south, off in np.concatenate(sides)]
        self.planes = np.array(upright + [(0, -1, 0, floor[:, 1].max() - INTO_THE_WALL),
                                          (0, 1, 0, -ceiling[:, 1].min() - INTO_THE_WALL)])
        self.low = np.maximum(floor.min(0), ceiling.min(0)) - INTO_THE_WALL
        self.high = np.minimum(floor.max(0), ceiling.max(0)) + INTO_THE_WALL
        self.low[1], self.high[1] = floor[:, 1].max() - INTO_THE_WALL, ceiling[:, 1].min() + INTO_THE_WALL

    def holds(self, triangles):
        """Which `triangles` (N x 3 x 3) have a point in the room."""
        near = ((triangles.max(1) >= self.low) & (triangles.min(1) <= self.high)).all(1)
        found = np.zeros(len(triangles), bool)
        for index in np.flatnonzero(near):
            found[index] = self._reaches(triangles[index])
        return found

    def _reaches(self, corners):
        for normal in self.planes:
            beyond = corners @ normal[:3] + normal[3]
            if (beyond > 0).all():
                return False
            if (beyond <= 0).all():
                continue
            kept = []
            for (start, a), (end, b) in zip(zip(corners, beyond),
                                            zip(np.roll(corners, -1, 0), np.roll(beyond, -1))):
                if a <= 0:
                    kept.append(start)
                if (a <= 0) != (b <= 0):
                    kept.append(start + (end - start) * a / (a - b))
            corners = np.array(kept)
        return True


def walked_rooms(raw):
    """The rooms of the walking model, each over a floor and under any ceiling near above it."""
    doc, data = glb_chunks(raw, "walking model")
    floors, ceilings = [], []
    for node in doc["nodes"]:
        group = floors if node.get("name") in FLOORS else ceilings if node.get("name") in CEILINGS else None
        if group is None or "mesh" not in node:
            continue
        for primitive in doc["meshes"][node["mesh"]]["primitives"]:
            points = accessor(doc, data, primitive["attributes"]["POSITION"], True).astype(float)
            require(len(points) % CORNERS == 0, "a walking solid without eight corners")
            group.extend(placed(points, node_matrix(node)).reshape(-1, CORNERS, 3))
    rooms = []
    for floor, ceiling in itertools.product(floors, ceilings):
        height = ceiling[:, 1].min() - floor[:, 1].max()
        apart = np.maximum(floor.min(0), ceiling.min(0)) >= np.minimum(floor.max(0), ceiling.max(0))
        if 0 < height <= TALLEST_ROOM and not apart[[0, 2]].any():
            rooms.append(Room(floor, ceiling))
    require(rooms, "the walking model has no room")
    return rooms


def groups(triangles, rooms):
    """Which triangles go into each group, and which stand in the hall and before it."""
    inside = np.zeros(len(triangles), bool)
    for room in rooms:
        inside[~inside] = room.holds(triangles[~inside])
    north, south = triangles[:, :, 2].min(1), triangles[:, :, 2].max(1)
    behind_the_glass = south <= GLASS_SOUTH + INTO_THE_WALL
    in_the_hall = south > HALL_NORTH
    through_the_front = inside & ~behind_the_glass & (north < GLASS_SOUTH - HAIR)
    return ({BEHIND_THE_GATE: inside & behind_the_glass & in_the_hall, IN_THE_ROOMS: inside & ~in_the_hall},
            through_the_front)


class Cut(NamedTuple):
    """Triangles cut in two by a plane. The new corners count on from the last one of the model, each
    `share` of the way from corner `start` to corner `end`."""

    beside: np.ndarray
    beyond: np.ndarray
    start: np.ndarray
    end: np.ndarray
    share: np.ndarray

    @classmethod
    def of(cls, order, ways, corners):
        """`order` (N x 3) are the corners of the triangles, `ways` how far each lies beside the plane;
        the model has `corners` corners."""
        rows = np.arange(len(order))[:, None]
        beside = ways > 0
        only_one_beside = beside.sum(1) == 1
        alone = np.where(only_one_beside, beside.argmax(1), beside.argmin(1))
        turn = (alone[:, None] + np.arange(3)) % 3
        (tip, left, right), ways = order[rows, turn].T.astype(int), ways[rows, turn]
        share = ways[:, :1] / (ways[:, :1] - ways[:, 1:])
        to_left = corners + np.arange(len(order))
        to_right = to_left + len(order)
        tips = np.stack([tip, to_left, to_right], 1)
        rests = np.stack([to_left, left, right, to_left, right, to_right], 1).reshape(-1, 2, 3)

        def side(tips_of, rests_of):
            return np.concatenate([tips[tips_of], rests[rests_of].reshape(-1, 3)])

        return cls(side(only_one_beside, ~only_one_beside), side(~only_one_beside, only_one_beside),
                   np.tile(tip, 2), np.concatenate([left, right]), share.T.reshape(-1))

    def more(self, values):
        """`values` of the model's corners, and behind them those of the new ones."""
        start, end = values[self.start].astype(float), values[self.end].astype(float)
        new = start + (end - start) * self.share[:, None]
        whole_numbers = np.issubdtype(values.dtype, np.integer)
        return np.concatenate([values, (np.rint(new) if whole_numbers else new).astype(values.dtype)])


class Model:
    """A GLB that grows at its end: what stands in it keeps its place."""

    def __init__(self, raw, name):
        self.doc, data = glb_chunks(raw, name)
        self.before = data
        self.added = bytearray(-len(data) % 4)

    def _append(self, values, like, **changes):
        view = dict(buffer=0, byteOffset=len(self.before) + len(self.added), byteLength=values.nbytes)
        self.added += values.tobytes() + bytes(-values.nbytes % 4)
        self.doc["bufferViews"].append(view)
        new = {key: value for key, value in like.items() if key not in ("byteOffset", "min", "max")}
        new.update(changes, bufferView=len(self.doc["bufferViews"]) - 1, count=len(values))
        self.doc["accessors"].append(new)
        return len(self.doc["accessors"]) - 1

    def _values(self, index):
        like = self.doc["accessors"][index]
        view = self.doc["bufferViews"][like["bufferView"]]
        kind, width = np.dtype(NUMBERS[like["componentType"]]), WIDTHS[like["type"]]
        start = view.get("byteOffset", 0) + like.get("byteOffset", 0)
        stride = view.get("byteStride", kind.itemsize * width)
        return like, np.ndarray((like["count"], width), kind, self.before, start, (stride, kind.itemsize))

    def part_of(self, primitive, order, cut=None):
        """`primitive` with only the corners in `order` (N x 3), which keep every value they have.
        With a `cut`, `order` may name its new corners too."""
        used, renumbered = np.unique(order, return_inverse=True)
        attributes = {}
        for name, index in primitive["attributes"].items():
            like, values = self._values(index)
            values = (cut.more(values) if cut else values)[used]
            ends = {} if name != "POSITION" else dict(min=values.min(0).tolist(), max=values.max(0).tolist())
            attributes[name] = self._append(values, like, **ends)
        return dict(primitive, attributes=attributes, indices=self._numbers(renumbered))

    def without_others(self, primitive, order):
        """`primitive` with only the triangles in `order`. Its corners stay where they are in the file."""
        return dict(primitive, indices=self._numbers(order))

    def _numbers(self, order):
        return self._append(order.reshape(-1, 1).astype("<u4"), {"type": "SCALAR"}, componentType=5125)

    def order(self, primitive):
        return self._values(primitive["indices"])[1].reshape(-1, 3).astype("<u4")

    def positions(self, primitive):
        return self._values(primitive["attributes"]["POSITION"])[1].astype(float)

    def bytes(self):
        binary = bytes(self.before) + bytes(self.added)
        self.doc["buffers"][0]["byteLength"] = len(binary)
        return glb(self.doc, binary)


def glb(doc, binary):
    text = json.dumps(doc, separators=(",", ":"), ensure_ascii=False).encode()
    text += b" " * (-len(text) % 4)
    binary += b"\0" * (-len(binary) % 4)
    return (struct.pack("<4sIII4s", b"glTF", 2, 28 + len(text) + len(binary), len(text), b"JSON") + text
            + struct.pack("<I4s", len(binary), b"BIN\0") + binary)


def stays_with_the_front(material):
    is_front = material.startswith(KEPT_PREFIX) and not material.startswith(COLUMNS_PREFIX)
    return is_front or material in KEPT


def regroup(raw, name, translation, rooms):
    """The part with its stone in the rooms under nodes of their own, and how many triangles moved."""
    model = Model(raw, name)
    doc = model.doc
    require(not any(node.get("name", "").endswith(GROUPS_IN_THE_ROOMS) for node in doc["nodes"]),
            f"{name} is already grouped")
    above, matrices = nodes_above(doc), [node_matrix(node) for node in doc["nodes"]]
    holders = [node.get("mesh") for node in doc["nodes"]]
    moved = {}
    for index in range(len(holders)):
        mesh = holders[index]
        if mesh is None:
            continue
        require(holders.count(mesh) == 1, f"{name}: two nodes share a mesh")
        world = matrix_in_part(matrices, above, index)
        staying, leaving = [], {BEHIND_THE_GATE: [], IN_THE_ROOMS: []}
        for primitive in doc["meshes"][mesh]["primitives"]:
            material = doc["materials"][primitive["material"]].get("name", "")
            if stays_with_the_front(material):
                staying.append(primitive)
                continue
            require(primitive.get("mode", 4) == 4, f"{name}: node {index} is not made of triangles")
            order = model.order(primitive)
            corners = placed(model.positions(primitive), world) + translation
            triangles = corners[order]
            taken, crossing = groups(triangles, rooms)
            for group, chosen in taken.items():
                if chosen.any():
                    leaving[group].append(model.part_of(primitive, order[chosen]))
                    moved[group, material] = moved.get((group, material), 0) + int(chosen.sum())
            if crossing.any():
                cut = Cut.of(order[crossing], triangles[crossing, :, 2] - GLASS_SOUTH, len(corners))
                staying.append(model.part_of(primitive, cut.beside, cut))
                leaving[BEHIND_THE_GATE].append(model.part_of(primitive, cut.beyond, cut))
                moved[THROUGH_THE_FRONT, material] = moved.get((THROUGH_THE_FRONT, material), 0) + int(crossing.sum())
            left = ~np.logical_or.reduce([crossing, *taken.values()])
            if left.all():
                staying.append(primitive)
            elif left.any():
                staying.append(model.without_others(primitive, order[left]))
        require(staying, f"{name}: node {index} would be empty")
        doc["meshes"][mesh]["primitives"] = staying
        for group, primitives in leaving.items():
            if primitives:
                add_beside(doc, above, index, group, primitives)
    return model.bytes() if moved else raw, moved


def add_beside(doc, above, index, group, primitives):
    """A node beside node `index`, placed like it, that holds `primitives`. Its mesh keeps the old
    mesh's name: the game takes the level of detail from it."""
    node = {key: value for key, value in doc["nodes"][index].items() if key != "children"}
    label = node.get("name", "") + group
    doc["meshes"].append(dict(doc["meshes"][node["mesh"]], primitives=primitives))
    doc["nodes"].append(dict(node, name=label, mesh=len(doc["meshes"]) - 1))
    home = doc["nodes"][above[index]]["children"] if index in above else doc["scenes"][doc.get("scene", 0)]["nodes"]
    home.append(len(doc["nodes"]) - 1)


def digest_of(raw):
    return hashlib.sha256(raw).hexdigest()


def write_new(path, raw):
    """Never through a hard link into another city."""
    fresh = path.with_name(path.name + ".new")
    fresh.write_bytes(raw)
    os.replace(fresh, path)


def triangles_in(raw, name):
    return mesh_indices(glb_chunks(raw, name)[0]) // 3


def with_books(city, files):
    """The new `files` (path in the city: bytes) with the placement, the register and the sums that name
    them."""
    digests = {name: digest_of(raw) for name, raw in files.items()}
    counts = {name: triangles_in(raw, name) for name, raw in files.items()}
    files = dict(files)
    for book in (PLACEMENT, RC_REGISTER):
        rows = decode(load(city / book))
        for part in rows["parts"]:
            name = "modules/detail/" + Path(part["detail"]["file"]).name
            if name in files:
                part["detail"].update(sha256=digests[name], bytes=len(files[name]), triangles=counts[name])
        if book == RC_REGISTER:
            rows["placement_sha256"] = digests[PLACEMENT]
        files[book] = (json.dumps(rows, indent=2) + "\n").encode()
        digests[book] = digest_of(files[book])
    return with_sums(city, files)


def with_sums(folder, files):
    digests = {name: digest_of(raw) for name, raw in files.items()}
    lines = (folder / SUMS).read_text().splitlines()
    renewed = [f"{digests.get(name, digest)}  {name}" for digest, name in (line.split("  ", 1) for line in lines)]
    return {**files, SUMS: ("\n".join(renewed) + "\n").encode()}


def group_files(folder, names, translations, rooms):
    """The new bytes of each file of `folder` (part: path) that has stone in the rooms."""
    files = {}
    for part, name in names.items():
        new, moved = regroup(load(folder / name), name, translations[part], rooms)
        if moved:
            files[name] = new
        for (group, material), count in sorted(moved.items()):
            print(f"{name}{group}: {count} of {material}")
    return files


def naming_this_city(book, city):
    """The bytes of `book`, which has to go with this city."""
    raw = book.read_bytes()
    register = digest_of(load(city / RC_REGISTER))
    require(register.encode() in raw, f"{book.parent}: made for another city")
    return raw


def greenhouse_files(greenhouse, city, register):
    """The greenhouse's books, which name the city with the new `register`."""
    raw = naming_this_city(greenhouse / GREENHOUSE_LIST, city)
    require((greenhouse / SUMS).is_file(), f"{greenhouse}: no {SUMS} to renew")
    raw = raw.replace(digest_of(load(city / RC_REGISTER)).encode(), digest_of(register).encode())
    print(f"{GREENHOUSE}/{GREENHOUSE_LIST}: the game has to expect {digest_of(raw)}")
    return with_sums(greenhouse, {GREENHOUSE_LIST: raw})


def with_garden_books(gardens, files, layout, renewed):
    """The new `files` of the gardens with their books, which name each digest of `renewed` (old: new)
    anew."""
    renewed = {**renewed, **{digest_of(load(gardens / name)): digest_of(raw) for name, raw in files.items()}}
    books = {GARDEN_LAYOUT: layout, GARDEN_SUBTRACTIONS: (gardens / GARDEN_SUBTRACTIONS).read_bytes()}
    for name, raw in books.items():
        for old, new in renewed.items():
            raw = raw.replace(old.encode(), new.encode())
        files = {**files, name: raw}
    return with_sums(gardens, files)


def refuse_an_installed_city(path):
    """A folder of a private copy may be a link into the city that the game plays."""
    path = path.resolve()
    require("aetherfall" not in {folder.name for folder in path.parent.parents} | {path.parent.name},
            f"{path} is in an installed city: work on a copy")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("city", type=Path)
    parser.add_argument("walking", type=Path)
    parser.add_argument("--part", action="append", choices=PARTS)
    args = parser.parse_args(argv)
    city = args.city.resolve()
    refuse_an_installed_city(city)
    rooms = walked_rooms(load(args.walking))
    rows = {part["id"]: part for part in decode(load(city / PLACEMENT))["parts"]}
    parts = args.part or PARTS
    places = {part: np.array(rows[part]["translation"], float) for part in parts}
    files = group_files(city, {part: "modules/detail/" + Path(rows[part]["detail"]["file"]).name
                               for part in parts}, places, rooms)
    gardens = city.with_name(GARDENS)
    own = {part: f"replacements/detail/{part}.glb" for part in parts}
    own = {part: name for part, name in own.items() if (gardens / name).is_file()}
    garden_files = group_files(gardens, own, places, rooms)
    files = with_books(city, files)
    new = {city / name: raw for name, raw in files.items()}
    if gardens.is_dir():
        renewed = {digest_of(load(city / name)): digest_of(raw) for name, raw in files.items() if name != SUMS}
        garden_files = with_garden_books(gardens, garden_files, naming_this_city(gardens / GARDEN_LAYOUT, city),
                                         renewed)
        new.update({gardens / name: raw for name, raw in garden_files.items()})
    greenhouse = city.with_name(GREENHOUSE)
    if greenhouse.is_dir():
        own_files = greenhouse_files(greenhouse, city, files[RC_REGISTER])
        new.update({greenhouse / name: raw for name, raw in own_files.items()})
    for path in new:
        refuse_an_installed_city(path)
    for path, raw in new.items():
        write_new(path, raw)


if __name__ == "__main__":
    main()

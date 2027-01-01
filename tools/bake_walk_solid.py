#!/usr/bin/env python3
"""Bake the walk trial's square from the city's registered detail meshes.

    python3 -B tools/bake_walk_solid.py CITY square.solid --report square.json --picture square.png

Coordinates are east, up from the city root, south, in metres. AFSOLID1 stores
whole intersecting triangles. Only the artificial rim is cut to the box.

With `--rooms Walking.glb` the walk goes on through the great gate into the Weigh House. CITY has
to be one that cut_weigh_house_rooms.py has been through. The file is then an AFSOLID2: its header
also counts the triangles of the rooms, which stand just before the rim.
"""

import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import sys
import time
from typing import NamedTuple

import numpy as np

from check_city_buildings import accessor, item, node_matrix, placed, read_detail
from check_city_full_release import (PLACEMENT, RC_REGISTER, INSTALLED, decode, glb_chunks,
                                     load, read, require)
from check_city_walk_grid import NORTH, WEST, cells
from check_city_walking_floor import heights_at_cells
from check_garden_layout import turning_nodes
from cut_weigh_house_rooms import BEHIND_THE_GATE, FLOORS, GLASS_SOUTH, IN_THE_ROOMS
from rock_city_heights import MISSING


HEADER = struct.Struct("<8s32sI")
HEADER_WITH_ROOMS = struct.Struct("<8s32sII")
SQUARE_NORTH = -2.0
MAX_TRIANGLES = 1_500_000
RIM_HEIGHT = 3.0
# The rooms' front wall is this thick at most. Whatever reaches farther out, other than a floor, was
# put there for leaves that open outwards; ours open into the hall.
FRONT_WALL = 0.5
START = (3, 100)
INTEGER_TYPES = {5120: "i1", 5121: "u1", 5122: "<i2", 5123: "<u2"}
LEVEL = re.compile(r"(?:^|[-_ ])(near|middle|far)(?=$|[-_. ])", re.IGNORECASE)
# A body feels no difference between the near and the middle level, and the near one has up to
# eight times the triangles.
BEST_LEVELS = ("middle", "near", "far")
# home/cover_map.rs matches these substrings in the final material field.
PASSED_THROUGH = ("water", "spray", "steam", "condensation", "bloom", "flower", "wisteria",
                  "lilac", "vine", "ivy", "moss", "sedge", "sorrel", "cushion", "broom",
                  "flax", "heather", "sage", "buttercup", "henna")
LOW_PLANTS = {"Houses | Myrtle", "Houses | Citron", "Promenade | Myrtle", "Rim | Ivory"}


class BakeError(ValueError):
    """The city cannot provide a sound solid copy."""


class Box(NamedTuple):
    low: np.ndarray
    high: np.ndarray


class Obstacles:
    """What of the city stops a body. Once there are rooms, neither the stone that the game hides in
    them does, nor the leaves of the great gate, which open by themselves."""

    LEAVES = "Weigh House | Front great-gate"
    # These are the new independently hinged panels. A great-door-* node is its stone frame.
    HOUSE_LEAF = re.compile(r"door-(?:left|right)-(?:near|middle|far)-[0-9]{3}")
    # The game opens these on the terraces of the two lantern towers.
    TERRACE_LEAF = re.compile(r"tower-(?:50|58)-terrace-door-(?:west|east)")
    LIFT = frozenset({
        "cabin", "carupperwest", "caruppereast", "carlowerwest", "carlowereast",
        "upperwest", "uppereast", "lowerwest", "lowereast",
        "laboratory-lock-west-leaf", "laboratory-lock-east-leaf",
        *(f"lift-leaf-{level}-{number:03}" for number in range(1, 9)
          for level in ("near", "middle", "far")),
    })

    def __init__(self, with_rooms, *, moving_lift=False):
        self.turning = turning_nodes()
        self.with_rooms = with_rooms
        self.hidden_nodes = 0
        self.moving_lift = moving_lift
        self.lift_parts = set()

    def node(self, name):
        if self.HOUSE_LEAF.fullmatch(name) or self.TERRACE_LEAF.fullmatch(name):
            return False
        if self.moving_lift and name in self.LIFT:
            if name in self.lift_parts:
                raise BakeError(f"duplicate moving part of the lift: {name}")
            self.lift_parts.add(name)
            return False
        hidden = self.with_rooms and name.endswith((BEHIND_THE_GATE, IN_THE_ROOMS))
        self.hidden_nodes += hidden
        return not hidden and name not in self.turning

    def check_lift(self):
        if self.moving_lift and self.lift_parts != self.LIFT:
            raise BakeError(f"missing moving parts of the lift: {sorted(self.LIFT - self.lift_parts)}")

    def material(self, name):
        return solid_material(name) and not (self.with_rooms and name.startswith(self.LEAVES))


class Rooms(NamedTuple):
    faces: np.ndarray
    # The east ends of each floor that leads out of the house, where the rim stays open.
    gateways: list


def off_the_landing(points, triangles):
    """The triangles without the solids that stand before the front wall."""
    solids = points.reshape(-1, 8, 3)[:, :, 2]
    outside = (solids.min(1) >= GLASS_SOUTH - 1e-3) & (solids.max(1) > GLASS_SOUTH + FRONT_WALL)
    return triangles[~outside[triangles[:, 0] // 8]]


def read_rooms(path):
    doc, data = glb_chunks(load(path), path.name)
    faces, gateways = [], []
    for node in doc["nodes"]:
        if "mesh" not in node:
            continue
        for primitive in doc["meshes"][node["mesh"]]["primitives"]:
            points = placed(accessor(doc, data, primitive["attributes"]["POSITION"], True).astype(float),
                            node_matrix(node))
            triangles = accessor(doc, data, primitive["indices"], False).reshape(-1, 3)
            is_floor = node.get("name") in FLOORS
            faces.append(points[triangles if is_floor else off_the_landing(points, triangles)])
            if is_floor:
                gateways += [(low[0], high[0]) for low, high in
                             ((solid.min(0), solid.max(0)) for solid in points.reshape(-1, 8, 3))
                             if low[2] <= GLASS_SOUTH + 1e-3 < high[2] - 1e-3]
    require(gateways, "no floor of the rooms leads out through the gate")
    return Rooms(np.concatenate(faces, dtype="<f4"), gateways)


def solid_material(name):
    named = name.split(".", 1)[0]
    kind = named.rsplit(" | ", 1)[-1].lower()
    if named in LOW_PLANTS or any(word in kind for word in PASSED_THROUGH):
        return False
    return "glass" not in kind and not re.search(r"\b(?:panes?|lamp|light|glow)$", kind)


def positions(doc, data, index):
    info = item(doc["accessors"], index)
    if info["componentType"] == 5126:
        return accessor(doc, data, index, True)

    require(info["componentType"] in INTEGER_TYPES and info["type"] == "VEC3"
            and "sparse" not in info, "unsupported position accessor")
    dtype = np.dtype(INTEGER_TYPES[info["componentType"]])
    view = item(doc["bufferViews"], info["bufferView"])
    width = 3 * dtype.itemsize
    start, offset = view.get("byteOffset", 0), info.get("byteOffset", 0)
    count, stride = info["count"], view.get("byteStride", width)
    require(view["buffer"] == 0 and min(start, offset) >= 0 and count > 0 and stride >= width
            and offset + (count - 1) * stride + width <= view["byteLength"]
            and start + view["byteLength"] <= len(data), "integer position range")
    values = np.ndarray((count, 3), dtype, data, start + offset, (stride, dtype.itemsize))
    if info.get("normalized"):
        return np.maximum(values / np.iinfo(dtype).max, -1.0)
    return values


def family_and_level(name):
    """`tall-window-near-b` is the family `tall-window` at the level `near`."""
    word = LEVEL.search(name)
    return (name[:word.start()], word[1].lower()) if word else (name, None)


def solid_levels(doc):
    levels = {}
    for mesh in doc.get("meshes", []):
        family, level = family_and_level(mesh.get("name", ""))
        if level:
            levels.setdefault(family, set()).add(level)
    return {family: next(level for level in BEST_LEVELS if level in found)
            for family, found in levels.items()}


def meshes(doc, translation, obstacles):
    chosen = solid_levels(doc)
    scene = item(doc["scenes"], doc.get("scene", 0))
    root = np.eye(4)
    root[:3, 3] = translation
    pending = [(index, root) for index in reversed(scene["nodes"])]
    seen = set()
    while pending:
        index, parent = pending.pop()
        node = item(doc["nodes"], index)
        require(index not in seen, "node visited twice")
        seen.add(index)
        if not obstacles.node(node.get("name", "")):
            continue
        world = parent @ node_matrix(node)
        pending.extend((child, world) for child in reversed(node.get("children", [])))
        if "mesh" in node:
            mesh = item(doc["meshes"], node["mesh"])
            family, level = family_and_level(mesh.get("name", ""))
            if level is None or level == chosen[family]:
                yield mesh, world


def spans_box(faces, box):
    """The box axes already overlap. Check the face normal and edge cross axes
    for separation, including when a triangle surrounds the entire box."""
    points = faces.astype(float) - (box.high + box.low) / 2
    half = (box.high - box.low) / 2
    a, b, c = points.transpose(1, 0, 2)

    def overlaps(axis):
        radius = np.abs(axis) @ half
        projection = np.einsum("ijk,ik->ij", points, axis)
        return (projection.min(1) <= radius) & (projection.max(1) >= -radius)

    keep = overlaps(np.cross(b - a, c - a))
    for edge in (b - a, c - b, a - c):
        for direction in np.eye(3):
            keep &= overlaps(np.cross(edge, direction))
    return keep


def touching(faces, box):
    possible = ((faces.max(1) >= box.low) & (faces.min(1) <= box.high)).all(1)
    faces = faces[possible]
    inside = ((faces >= box.low) & (faces <= box.high)).all(2).any(1)
    outside = ~inside
    if outside.any():
        inside[outside] = spans_box(faces[outside], box)
    return faces[inside]


def part_faces(city, part, obstacles, box):
    yield from solid_faces(read_detail(city, part), part, obstacles, box)


def solid_faces(raw, part, obstacles, box):
    """The solid triangles of the model `raw` in the place of `part`."""
    for _, faces in solid_surfaces(raw, part, obstacles, box):
        yield faces


def solid_surfaces(raw, part, obstacles, box):
    """Yield the material name alongside each group of placed collision triangles."""
    doc, data = glb_chunks(raw, part["id"])
    for mesh, world in meshes(doc, part["translation"], obstacles):
        for primitive in mesh["primitives"]:
            require(primitive.get("mode", 4) == 4, "non-triangle primitive")
            name = ""
            if "material" in primitive:
                name = item(doc["materials"], primitive["material"]).get("name", "")
                if not obstacles.material(name):
                    continue
            local = positions(doc, data, primitive["attributes"]["POSITION"])
            points = placed(local, world).astype("<f4")
            require(np.isfinite(points).all(), "non-finite triangle position")
            order = None
            if "indices" in primitive:
                order = accessor(doc, data, primitive["indices"], False).reshape(-1, 3)
                require(order.max() < len(points), "invalid index")
            low, high = points.min(0), points.max(0)
            if (high < box.low).any() or (low > box.high).any():
                continue
            faces = points.reshape(-1, 3, 3) if order is None else points[order]
            if (low < box.low).any() or (high > box.high).any():
                faces = touching(faces, box)
            if len(faces):
                yield name, faces


def registered_parts(city):
    raw = load(city / RC_REGISTER)
    digest = hashlib.sha256(raw).digest()
    parts = decode(raw)["parts"]
    path = city / PLACEMENT
    if digest.hex() == INSTALLED.register:
        placement = read(path, INSTALLED.pins[PLACEMENT])
    else:
        placement = load(path)
    placements = decode(placement)["parts"]
    registered = {part["id"]: part for part in parts}
    placed_parts = {part["id"]: part for part in placements}
    require(len(placements) == len(registered) == len(parts) and registered == placed_parts,
            "placement/register mismatch")
    return digest, parts


def floor_edges(faces, box, axis, side):
    """Intersect walkable triangles with one side, preserving overlapping floors."""
    along = 2 - axis
    crossing = (faces[:, :, axis].min(1) <= side) & (faces[:, :, axis].max(1) >= side)
    for face in faces[crossing].astype(float):
        a, b, c = face
        x, y, z = np.cross(b - a, c - a)
        if y == 0 or y * y < x * x + z * z:
            continue
        hits = [v for v in face if v[axis] == side]
        for p, q in ((a, b), (b, c), (c, a)):
            if min(p[axis], q[axis]) < side < max(p[axis], q[axis]):
                hits.append(p + (q - p) * ((side - p[axis]) / (q[axis] - p[axis])))
        if len(hits) != 2:
            continue
        p, q = sorted(hits, key=lambda v: v[along])
        if max(p[1], q[1]) < box.low[1] or min(p[1], q[1]) > box.high[1]:
            continue
        lo, hi = max(p[along], box.low[along]), min(q[along], box.high[along])
        if p[1] != q[1]:
            run = (q[along] - p[along]) / (q[1] - p[1])
            limits = [p[along] + run * (y - p[1]) for y in (box.low[1], box.high[1])]
            lo, hi = max(lo, min(limits)), min(hi, max(limits))
        if lo < hi:
            slope = (q[1] - p[1]) / (q[along] - p[along])
            yield lo, p[1] + slope * (lo - p[along]), hi, p[1] + slope * (hi - p[along])


def outside_gateways(segment, gateways):
    """The pieces of a rim segment (from, height, to, height) that stand in no gateway."""
    pieces = [segment]
    for west, east in gateways:
        left = []
        for lo, y0, hi, y1 in pieces:
            def height(at):
                return y0 + (y1 - y0) * (at - lo) / (hi - lo)
            if hi <= west or lo >= east:
                left.append((lo, y0, hi, y1))
                continue
            if lo < west:
                left.append((lo, y0, west, height(west)))
            if hi > east:
                left.append((east, height(east), hi, y1))
        pieces = left
    return pieces


def rim(faces, box, gateways=()):
    walls = []
    for axis, side in ((0, box.low[0]), (0, box.high[0]), (2, box.low[2]), (2, box.high[2])):
        along = 2 - axis
        edges = sorted(set(floor_edges(faces, box, axis, side)))
        # Bridge gaps in the fence without giving the walker an artificial floor.
        end = box.low[along]
        height = edges[0][1] if edges else box.low[1]
        segments = []
        for lo, bottom, hi, top in edges:
            if lo > end:
                segments.append((end, height, lo, bottom))
            segments.append((lo, bottom, hi, top))
            if hi > end:
                end, height = hi, top
        if end < box.high[along]:
            segments.append((end, height, box.high[along], height))
        if (axis, side) == (2, box.low[2]):
            segments = [piece for segment in segments for piece in outside_gateways(segment, gateways)]
        for lo, y0, hi, y1 in segments:
            a = np.array([side, y0, side])
            b = np.array([side, y1, side])
            a[along], b[along] = lo, hi
            # Wind the fence towards the square.
            if (axis, side) in ((0, box.low[0]), (2, box.high[2])):
                a, b = b, a
            up = [0, RIM_HEIGHT, 0]
            walls.extend(((a, b, b + up), (a, b + up, a + up)))
    return np.array(walls, dtype="<f4")


def height_check(faces, box, raw):
    grid = cells(raw, "heights.bin")
    floor = grid / 100
    hits = np.full(grid.shape, -np.inf)
    for start in range(0, len(faces), 4096):
        row, column, y = heights_at_cells(faces[start:start + 4096].astype(float))
        inside = (y >= box.low[1]) & (y <= box.high[1]) & (y <= floor[row, column] + 0.5)
        np.maximum.at(hits, (row[inside], column[inside]), y[inside])

    south, east = np.ogrid[NORTH:NORTH + grid.shape[0], WEST:WEST + grid.shape[1]]
    measured = ((grid != MISSING) & (box.low[0] <= east) & (east <= box.high[0])
                & (box.low[1] <= floor) & (floor <= box.high[1])
                & (box.low[2] <= south) & (south <= box.high[2]))
    # One micrometre of rounding keeps the inclusive 2 cm limit stable at a seam.
    wrong = measured & (np.abs(hits - floor).round(6) > 0.02)
    differences, missing_hits = [], []
    for row, col in np.argwhere(wrong):
        cell = dict(east=int(col) + WEST, south=int(row) + NORTH, expected_m=float(floor[row, col]))
        if np.isfinite(hits[row, col]):
            differences.append(dict(cell, hit_m=round(float(hits[row, col]), 6)))
        else:
            missing_hits.append(cell)
    return dict(measured=int(measured.sum()), differences=differences, missing_hits=missing_hits)


def draw_square(path, faces, box):
    """North up. Draw steep faces last so even a vertical wall has a visible line."""
    from PIL import Image, ImageDraw

    extent = box.high - box.low
    scale = 1152 / max(extent[0], extent[2])
    width, height = np.ceil(extent[[0, 2]] * scale).astype(int) + 1
    plan = Image.new("RGB", (width, height), "#e8e5dc")
    pen = ImageDraw.Draw(plan)
    dark = "#182634"

    def colour(t):
        return tuple(round(lo + (hi - lo) * t) for lo, hi in zip((34, 116, 144), (255, 213, 122)))

    a, b, c = faces.transpose(1, 0, 2)
    normals = np.cross(b - a, c - a)
    steep = normals[:, 1] ** 2 < normals[:, 0] ** 2 + normals[:, 2] ** 2
    levels = ((faces[:, :, 1].mean(1) - box.low[1]) / extent[1]).clip(0, 1)
    for i in np.argsort(levels + 2 * steep):
        xy = ((faces[i][:, [0, 2]] - box.low[[0, 2]]) * scale).ravel().tolist()
        pen.polygon(xy, fill=dark if steep[i] else colour(levels[i]))
    pen.rectangle((0, 0, width - 1, height - 1), outline=dark, width=3)
    x, y = (START - box.low[[0, 2]]) * scale
    if 0 <= x < width and 0 <= y < height:
        pen.ellipse((x - 11, y - 11, x + 11, y + 11), "#d63736", "white", width=3)
        pen.polygon([(x, y - 6), (x + 4, y + 4), (x - 4, y + 4)], "white")
    image = Image.new("RGB", (width, height + 48), "#e8e5dc")
    image.paste(plan)
    pen = ImageDraw.Draw(image)
    for x in range(width):
        pen.line((x, height, x, height + 10), colour(x / max(width - 1, 1)))
    pen.text((6, height + 17), f"{box.low[1]:g} m", fill=dark, font_size=16)
    pen.text((width - 6, height + 17), f"{box.high[1]:g} m", anchor="ra", fill=dark, font_size=16)
    pen.text((width // 2, height + 17), "North up    /    Walls in navy    /    Start at E3 S100",
             anchor="ma", fill=dark, font_size=16)
    image.save(path)


def bake(city, out, box, rooms=None):
    started = time.monotonic()
    digest, parts = registered_parts(city)
    obstacles = Obstacles(with_rooms=rooms is not None)
    chunks = []
    counts = {}
    for part in parts:
        name = part["id"]
        try:
            kept = list(part_faces(city, part, obstacles, box))
        except (ValueError, KeyError, TypeError, IndexError, struct.error) as error:
            raise BakeError(f"{name}: {error}") from error
        counts[name] = sum(map(len, kept))
        chunks.extend(kept)
        print(f"{name}: {counts[name]}")
    if not chunks:
        raise BakeError("no solid triangles touch the box")
    if rooms and not obstacles.hidden_nodes:
        raise BakeError("stone fills the rooms of this city: run cut_weigh_house_rooms.py on it first")
    faces = np.concatenate(chunks, dtype="<f4")
    del chunks
    walls = rim(faces, box, rooms.gateways if rooms else ())
    inside = rooms.faces if rooms else np.zeros((0, 3, 3), "<f4")
    count = len(faces) + len(inside) + len(walls)
    over = count > MAX_TRIANGLES
    written = 0
    if not over:
        with out.open("wb") as stream:
            stream.write(HEADER_WITH_ROOMS.pack(b"AFSOLID2", digest, count, len(inside)) if rooms
                         else HEADER.pack(b"AFSOLID1", digest, count))
            faces.tofile(stream)
            inside.tofile(stream)
            walls.tofile(stream)
            written = stream.tell()
    seconds = time.monotonic() - started
    print(f"{count} triangles including {len(walls)} rim, {written} bytes, {seconds:.3f} s")
    return faces, dict(register_sha256=digest.hex(), box_low_m=box.low.tolist(),
                       box_high_m=box.high.tolist(), parts=counts, rim_triangles=len(walls), rooms_triangles=len(inside),
                       triangles=count, bytes=written, seconds=round(seconds, 6),
                       triangle_limit=MAX_TRIANGLES, over_limit=over)


def arguments(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("city", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--picture", type=Path)
    parser.add_argument("--rooms", type=Path, help="Walking.glb: go on into the Weigh House")
    for flag, default in (("--box-low", None), ("--box-high", (62, 66, 142))):
        parser.add_argument(flag, nargs=3, type=float, default=default, metavar=("E", "UP", "S"))
    args = parser.parse_args(argv)
    args.box_low = np.asarray(args.box_low or (-62, 30, GLASS_SOUTH if args.rooms else SQUARE_NORTH), dtype=float)
    args.box_high = np.asarray(args.box_high, dtype=float)
    if not np.isfinite([args.box_low, args.box_high]).all():
        parser.error("box coordinates must be finite")
    if not (args.box_low < args.box_high).all():
        parser.error("box-low must be below box-high on every axis")
    return args


def main(argv=None):
    args = arguments(argv)
    box = Box(args.box_low, args.box_high)
    try:
        rooms = read_rooms(args.rooms) if args.rooms else None
        faces, report = bake(args.city, args.out, box, rooms)
        failed = report["over_limit"]
        if failed:
            print(f"Stopped above the {MAX_TRIANGLES} triangle limit", file=sys.stderr)
            biggest = sorted(report["parts"].items(), key=lambda p: p[1], reverse=True)[:5]
            for name, count in biggest:
                print(f"{name}: {count}", file=sys.stderr)
        else:
            heights = args.city / "heights.bin"
            pinned = report["register_sha256"] == INSTALLED.register
            if heights.exists():
                raw = read(heights, INSTALLED.pins["heights.bin"]) if pinned else load(heights)
                check = height_check(faces, box, raw)
                report["height_check"] = check
                print(f"{check['measured']} measured cells, {len(check['differences'])} differ, "
                      f"{len(check['missing_hits'])} without a hit")
            elif pinned:
                reason = "required heights.bin is missing"
                report["height_check"] = dict(error=reason)
                print(f"Height check failed: {reason}", file=sys.stderr)
                failed = True
            else:
                reason = "heights.bin is missing"
                report["height_check"] = dict(skipped=reason)
                print(f"Height check skipped: {reason}")
            if args.picture and not failed:
                draw_square(args.picture, faces, box)
        if args.report:
            args.report.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
        return int(failed)
    except (OSError, ValueError, KeyError, TypeError, IndexError, struct.error) as error:
        print(f"Cannot bake square: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())

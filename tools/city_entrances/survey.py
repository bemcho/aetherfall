#!/usr/bin/env python3
"""Measure every registered great door against both city model tiers."""

import argparse
from collections import defaultdict
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import re
import sys

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from bake_walk_solid import solid_material
from check_city_buildings import accessor, matrix_in_part, node_matrix, nodes_above
from check_city_full_release import RC_REGISTER, glb_chunks


TIERS = ("detail", "distance")
LEVELS = ("near", "middle", "far")
DOOR_MODULE = "great-doors"
DOOR_NAME = re.compile(r"great-door-(near|middle|far)-(\d{3})")
SOURCE_HOUSES = Path(__file__).with_name("source_houses.json")
SURVEY_LOW = (-8.0, -6.0, -12.0)
SURVEY_HIGH = (8.0, 15.0, 12.0)
PROBE_SIDE = (-3.5, -2.0, -1.0, 0.0, 1.0, 2.0, 3.5)
WALL_PROBE_HEIGHT = (1.0, 1.5, 2.2, 3.0, 5.0, 7.0, 9.0)
FLOOR_PROBE_DEPTH = (10.0, 8.0, 6.5, 5.0, 3.5, 2.5, 1.5, 0.75, 0.0, -0.5, -1.0,
                     -2.0, -3.0, -4.5, -6.0, -8.0, -10.0)


def points_in(points, matrix):
    return points @ matrix[:3, :3].T + matrix[:3, 3]


def box_corners(low, high):
    return np.array(np.meshgrid(*zip(low, high), indexing="ij")).reshape(3, -1).T


@dataclass(frozen=True)
class Door:
    id: str
    house: str
    source_wall: float
    world: np.ndarray

    @property
    def local(self):
        return np.linalg.inv(self.world)

    @property
    def scale(self):
        return float(self.world[1, 1])

    @property
    def bounds(self):
        corners = points_in(box_corners(SURVEY_LOW, SURVEY_HIGH), self.world)
        return corners.min(0), corners.max(0)


class Model:
    def __init__(self, path):
        self.path = path
        self.doc, self.body = glb_chunks(path.read_bytes(), str(path))
        above = nodes_above(self.doc)
        nodes = self.doc["nodes"]
        matrices = [node_matrix(node) for node in nodes]
        self.matrices = [matrix_in_part(matrices, above, i) for i in range(len(nodes))]

    def primitives(self, unique=False):
        seen = set()
        for i, node in enumerate(self.doc["nodes"]):
            if "mesh" not in node:
                continue
            mesh = node["mesh"]
            if unique and mesh in seen:
                continue
            seen.add(mesh)
            for primitive in self.doc["meshes"][mesh]["primitives"]:
                if primitive.get("mode", 4) != 4:
                    raise ValueError(f"{self.path}: non-triangle primitive")
                yield i, primitive

    def material(self, primitive):
        return self.doc["materials"][primitive["material"]]["name"]

    def positions(self, primitive):
        return accessor(self.doc, self.body, primitive["attributes"]["POSITION"], True)

    def indices(self, primitive):
        if "indices" not in primitive:
            return np.arange(len(self.positions(primitive))).reshape(-1, 3)
        return accessor(self.doc, self.body, primitive["indices"], False).reshape(-1, 3)


def register(city):
    parts = json.loads((city / RC_REGISTER).read_text())["parts"]
    return {part["id"]: part for part in parts}


def model_path(city, part, tier):
    return (city / RC_REGISTER).parent / part[tier]["file"]


def model_doors(model, part, houses):
    nodes = defaultdict(dict)
    for index, node in enumerate(model.doc["nodes"]):
        match = DOOR_NAME.fullmatch(node.get("name", ""))
        if match:
            level, number = match.groups()
            if level in nodes[number] or "mesh" not in node:
                raise ValueError(f"{model.path}: invalid {node['name']}")
            world = model.matrices[index].copy()
            world[:3, 3] += part["translation"]
            nodes[number][level] = world
    if nodes.keys() != houses.keys():
        raise ValueError(f"{model.path}: unpaired doors {sorted(nodes.keys() ^ houses.keys())}")
    result = {}
    for number, levels in sorted(nodes.items()):
        if levels.keys() != set(LEVELS):
            raise ValueError(f"{model.path}: door {number} has tiers {list(levels)}")
        world = levels["near"]
        if any(not np.array_equal(world, pose) for pose in levels.values()):
            raise ValueError(f"{model.path}: door {number} has different poses between tiers")
        if (world[1, 1] <= 0 or not np.allclose(world[:3, 1], (0, world[1, 1], 0))
                or not np.allclose(world[:3, :3].T @ world[:3, :3], np.eye(3) * world[1, 1] ** 2)):
            raise ValueError(f"{model.path}: door {number} does not have a plumb, uniform frame")
        result[number] = Door(number, *houses[number], world)
    return result


def near_bounds(low, high, box):
    return (high >= box[0]).all() and (low <= box[1]).all()


def ray_values(triangles, axis, point):
    """Intersections with a line parallel to one axis, keeping either face winding."""
    side, along = (i for i in range(3) if i != axis)
    a, b, c = triangles.transpose(1, 0, 2)
    b, c = b - a, c - a
    area = b[:, side] * c[:, along] - c[:, side] * b[:, along]
    keep = np.abs(area) > 1e-10
    a, b, c, area = a[keep], b[keep], c[keep], area[keep]
    x, y = (np.asarray(point) - a[:, [side, along]]).T
    u = (x * c[:, along] - y * c[:, side]) / area
    v = (b[:, side] * y - b[:, along] * x) / area
    inside = (u >= -1e-7) & (v >= -1e-7) & (u + v <= 1 + 1e-7)
    return a[inside, axis] + u[inside] * b[inside, axis] + v[inside] * c[inside, axis]


def material_faces(model, part, doors):
    """Stream spatially relevant faces only, with one city part resident at a time."""
    if part["id"] == DOOR_MODULE:
        return
    candidates = {
        number: (door, door.bounds)
        for number, door in doors.items()
        if near_bounds(np.array(part["bounds"]["min"]), np.array(part["bounds"]["max"]), door.bounds)
        or part["id"] == door.house
    }
    if not candidates:
        return
    for index, primitive in model.primitives():
        bounds = model.doc["accessors"][primitive["attributes"]["POSITION"]]
        world = model.matrices[index].copy()
        world[:3, 3] += part["translation"]
        corners = points_in(box_corners(bounds["min"], bounds["max"]), world)
        low, high = corners.min(0), corners.max(0)
        nearby = [door for door, box in candidates.values() if near_bounds(low, high, box)]
        if not nearby:
            continue
        vertices, corners = model.positions(primitive), model.indices(primitive)
        name = model.material(primitive)
        for door in nearby:
            points = points_in(vertices, door.local @ world)
            faces = points[corners]
            close = ((faces.max(1) >= SURVEY_LOW) & (faces.min(1) <= SURVEY_HIGH)).all(1)
            if close.any():
                yield door.id, part["id"], name, faces[close].astype("<f4")


def profiles(raw_faces):
    """A local profile records geometry heights and depths with its source part."""
    by_part = defaultdict(list)
    for part, name, faces in raw_faces:
        by_part[part, solid_material(name)].append(faces)
    profiles = []
    for (part, solid), faces in sorted(by_part.items()):
        mesh = np.concatenate(faces)
        end = mesh.min((0, 1)), mesh.max((0, 1))
        walls = []
        for x in PROBE_SIDE:
            walls.append([ray_profile(mesh, 2, (x, y), -12.0, 4.0) for y in WALL_PROBE_HEIGHT])
        floors = []
        for x in PROBE_SIDE:
            floors.append([ray_profile(mesh, 1, (x, z), -6.0, 14.0) for z in FLOOR_PROBE_DEPTH])
        if any(hits for row in walls + floors for hits in row):
            profiles.append(dict(part=part, solid=solid, faces=len(mesh), depth=list(round(float(v[2]), 4)
                                 for v in end), walls=walls, floors=floors))
    return profiles


def ray_profile(mesh, axis, point, low, high):
    values = ray_values(mesh, axis, point)
    return sorted(set(np.round(values[(values >= low) & (values <= high)], 4).astype(float)))


def scan(city, tiers, only=None):
    parts = register(city)
    houses = json.loads(SOURCE_HOUSES.read_text())
    if not {row[0] for row in houses.values()} <= parts.keys():
        raise ValueError("the city lacks a registered building named in source_houses.json")
    door_parts = parts[DOOR_MODULE]
    reference = None
    report = {}
    for tier in tiers:
        doors = model_doors(Model(model_path(city, door_parts, tier)), door_parts, houses)
        if reference is not None and any(not np.array_equal(reference[k].world, d.world) for k, d in doors.items()):
            raise ValueError("great-door transforms differ in the two city tiers")
        reference = doors
        doors = {k: d for k, d in doors.items() if not only or k in only}
        if only and doors.keys() != only:
            raise ValueError(f"unregistered doors: {sorted(only - doors.keys())}")
        found = defaultdict(list)
        for part in parts.values():
            if part["id"] == DOOR_MODULE or tier not in part:
                continue
            affected = {
                k: d for k, d in doors.items() if part["id"] == d.house
                or near_bounds(np.array(part["bounds"]["min"]), np.array(part["bounds"]["max"]), d.bounds)
            }
            if not affected:
                continue
            model = Model(model_path(city, part, tier))
            for number, source, name, faces in material_faces(model, part, affected):
                found[number].append((source, name, faces))
        report[tier] = {
            k: dict(house=d.house, source_wall=d.source_wall, world=d.world.tolist(), profiles=profiles(found[k]))
            for k, d in doors.items()
        }
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("city", type=Path, help="directory owning modules and the city register")
    parser.add_argument("output", type=Path, help="new private JSON file")
    parser.add_argument("--door", action="append", metavar="NNN")
    parser.add_argument("--tier", action="append", choices=TIERS)
    args = parser.parse_args()
    if args.output.exists() or args.city.resolve() in args.output.resolve().parents:
        parser.error("output must be a new file outside the source city")
    result = scan(args.city, args.tier or TIERS, set(args.door or ()))
    pin = hashlib.sha256((args.city / RC_REGISTER).read_bytes()).hexdigest()
    output = dict(base_register_sha256=pin, side_probes=PROBE_SIDE, wall_height_probes=WALL_PROBE_HEIGHT,
                  floor_depth_probes=FLOOR_PROBE_DEPTH, tiers=result)
    args.output.write_text(json.dumps(output, separators=(",", ":"), allow_nan=False) + "\n")
    for tier, doors in result.items():
        print(f"{tier}: surveyed {len(doors)} great doors and {len({d['house'] for d in doors.values()})} houses")


if __name__ == "__main__":
    main()

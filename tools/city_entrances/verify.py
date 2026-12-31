#!/usr/bin/env python3
"""Reopen the original and fitted city models and measure their walking paths."""

import argparse
from collections import defaultdict
import json
import math
from pathlib import Path
import re

import numpy as np

from .build import digest
from .fit import hall_centres
from .geometry import Primitive
from .leaves import HINGES, OPEN_DEGREES, neutral_area
from .survey import (DOOR_MODULE, DOOR_NAME, LEVELS, TIERS, Door, Model, material_faces,
                     model_path, near_bounds, points_in, ray_values, register, solid_material)

OPEN_LEAF = re.compile(r"door-(left|right)-(near|middle|far)-(\d{3})")
FLOOR_TOLERANCE = 0.19
CONTACT_GAP = 0.12
WALK_SAMPLE_UNITS = 0.22
GLB_DEPTH_TOLERANCE = 0.0001


def rotated(degrees):
    a = math.radians(degrees)
    c, s = math.cos(a), math.sin(a)
    return np.array(((c, 0, s), (0, 1, 0), (-s, 0, c)))


def transformed_faces(model, i, matrix):
    mesh = model.doc["meshes"][model.doc["nodes"][i]["mesh"]]
    return [points_in(model.positions(p), matrix)[model.indices(p)] for p in mesh["primitives"]]


def compare_leaves(source, updated, ids):
    before = {n["name"]: i for i, n in enumerate(source.doc["nodes"])}
    after = {n["name"]: i for i, n in enumerate(updated.doc["nodes"])}
    if len(before) != len(source.doc["nodes"]) or len(after) != len(updated.doc["nodes"]):
        raise ValueError(f"{updated.path}: a door node name is repeated")
    if not before.keys() <= after.keys() or len(after) - len(before) != 2 * len(LEVELS) * len(ids):
        raise ValueError(f"{updated.path}: the number of leaf, frame or ancillary nodes changed")
    if any(source.doc.get(key) != updated.doc.get(key) for key in ("images", "textures")):
        raise ValueError(f"{updated.path}: changed approved texture bindings")
    area = {}
    old_meshes, new_meshes = source.doc["meshes"], updated.doc["meshes"]
    for name, old_i in before.items():
        new_i = after[name]
        old_node, new_node = source.doc["nodes"][old_i], updated.doc["nodes"][new_i]
        if old_node != new_node or not np.array_equal(source.matrices[old_i], updated.matrices[new_i]):
            raise ValueError(f"{updated.path}: moved old node {name}")
        frame = DOOR_NAME.fullmatch(name)
        if not frame:
            old_mesh, new_mesh = old_meshes[old_node["mesh"]], new_meshes[new_node["mesh"]]
            old_p, new_p = old_mesh["primitives"], new_mesh["primitives"]
            if old_mesh.get("name") != new_mesh.get("name") or len(old_p) != len(new_p):
                raise ValueError(f"{updated.path}: changed ancillary mesh {name}")
            for old, new in zip(old_p, new_p):
                if (old["material"] != new["material"] or not np.array_equal(source.positions(old), updated.positions(new))
                        or not np.array_equal(source.indices(old), updated.indices(new))):
                    raise ValueError(f"{updated.path}: changed ancillary geometry {name}")
            continue
        level, door = frame.groups()
        pivot = source.matrices[old_i]
        size = pivot[1, 1]
        leaf_indices = []
        for side, local in HINGES.items():
            leaf_i = after[f"door-{side}-{level}-{door}"]
            leaf_indices.append(leaf_i)
            actual = updated.matrices[leaf_i]
            if not np.allclose(points_in(np.asarray(local), pivot), actual[:3, 3], atol=1e-8, rtol=0):
                raise ValueError(f"{updated.path}: the {side} hinge is displaced at {name}")
            if not np.array_equal(pivot[:3, :3], actual[:3, :3]):
                raise ValueError(f"{updated.path}: the {side} leaf's original rotation or scale is lost at {name}")
        mesh_key = (old_node["mesh"], level)
        if mesh_key in area:
            continue
        # Check in local coordinates to avoid translation precision dominating the result.
        neutral = np.linalg.inv(pivot)
        initial = transformed_faces(source, old_i, neutral @ pivot)
        split = [faces for i in [new_i, *leaf_indices]
                 for faces in transformed_faces(updated, i, neutral @ updated.matrices[i])]
        def surface(groups):
            return sum(neutral_area(p.reshape(-1, 3), np.arange(p.size // 3).reshape(-1, 3)) for p in groups)
        first, finished = surface(initial), surface(split)
        if not np.isclose(first, finished, rtol=2e-7, atol=1e-6):
            raise ValueError(f"{updated.path}: closed original shape area differs at {name}")
        area[mesh_key] = abs(finished - first) * size ** 2
    return dict(frames=len(ids) * len(LEVELS), moving_leaves=2 * len(ids) * len(LEVELS),
                original_ancillary_nodes=len(before) - len(ids) * len(LEVELS),
                max_surface_delta=max(area.values()))


def doorway_faces(model, part, doors):
    """Include the original frame and all moving relief in its settled open pose."""
    for i, node in enumerate(model.doc["nodes"]):
        name = node.get("name", "")
        frame, leaf = DOOR_NAME.fullmatch(name), OPEN_LEAF.fullmatch(name)
        match = frame or leaf
        if not match or match[match.lastindex] not in doors:
            continue
        number = match[match.lastindex]
        world = model.matrices[i].copy()
        world[:3, 3] += part["translation"]
        if leaf:
            world[:3, :3] = world[:3, :3] @ rotated(OPEN_DEGREES[leaf[1]])
        local = doors[number].local @ world
        for faces in transformed_faces(model, i, local):
            yield number, f"{DOOR_MODULE}:{name}", faces


def samples(points, scale):
    for start, end in zip(points, points[1:]):
        delta = end - start
        count = max(1, math.ceil(np.linalg.norm(delta) * scale / WALK_SAMPLE_UNITS))
        for i in range(count):
            yield start + delta * (i / count)
    yield points[-1]


def squared(vectors):
    return np.einsum("...i,...i->...", vectors, vectors)


def point_segment_distance2(point, a, b):
    delta = b - a
    along = np.einsum("...i,...i->...", point - a, delta) / np.maximum(squared(delta), 1e-20)
    return squared(point - a - np.clip(along, 0, 1)[..., None] * delta)


def point_triangle_distance2(point, a, b, c):
    e, f = b - a, c - a
    n = np.cross(e, f)
    n2 = np.maximum(squared(n), 1e-20)
    off = np.einsum("ij,ij->i", point - a, n)
    side0 = np.einsum("ij,ij->i", np.cross(e, point - a), n)
    side1 = np.einsum("ij,ij->i", np.cross(c - b, point - b), n)
    side2 = np.einsum("ij,ij->i", np.cross(a - c, point - c), n)
    inside = (side0 >= 0) & (side1 >= 0) & (side2 >= 0) & (n2 > 1e-20)
    nearest_edge = np.minimum.reduce([point_segment_distance2(point, u, v)
                                      for u, v in ((a, b), (b, c), (c, a))])
    return np.where(inside, off ** 2 / n2, nearest_edge)


def segment_edge_distance2(start, end, a, b):
    v, e, delta = end - start, b - a, start - a
    vv, ee = float(v @ v), squared(e)
    ve, vd, ed = e @ v, delta @ v, np.einsum("ij,ij->i", e, delta)
    det = vv * ee - ve ** 2
    finite = det > 1e-20
    denominator = np.where(finite, det, 1)
    u, t = (ve * ed - ee * vd) / denominator, (vv * ed - ve * vd) / denominator
    interior = finite & (u >= 0) & (u <= 1) & (t >= 0) & (t <= 1)
    middle = squared(delta + u[:, None] * v - t[:, None] * e)
    edge = np.minimum(point_segment_distance2(a, start, end), point_segment_distance2(b, start, end))
    return np.where(interior, np.minimum(middle, edge), edge)


def capsule_touches(triangles, feet, radius, height, contact, bounds=None):
    """Intersections with a standing capsule, allowing a small floor-contact skin."""
    low = feet + (-radius, contact, -radius)
    high = feet + (radius, height, radius)
    if bounds is None:
        bounds = triangles.min(1), triangles.max(1)
    minimum, maximum = bounds
    possible = ((maximum >= low) & (minimum <= high)).all(1)
    faces = triangles[possible]
    if not len(faces):
        return False
    start = feet + (0, radius + contact, 0)
    end = feet + (0, height - radius, 0)
    if start[1] > end[1]:
        raise ValueError("the standing capsule is shorter than its diameter")
    across = ray_values(faces, 1, (feet[0], feet[2]))
    if ((start[1] <= across) & (across <= end[1])).any():
        return True
    a, b, c = faces.transpose(1, 0, 2)
    threshold = radius ** 2
    for endpoint in (start, end):
        if (point_triangle_distance2(endpoint, a, b, c) < threshold).any():
            return True
    return any((segment_edge_distance2(start, end, u, v) < threshold).any()
               for u, v in ((a, b), (b, c), (c, a)))


def probe_path(nearby, path, scale, radius, height, *, support_geometry=None):
    """Check a standing capsule against real surfaces along the centered floor route."""
    failures = defaultdict(list)
    floor_delta = 0.0
    radius, height = radius / scale, height / scale
    limit = FLOOR_TOLERANCE / scale
    def bounded(groups):
        return [(label, faces, (faces.min(1), faces.max(1))) for label, faces in groups if len(faces)]

    obstacles = bounded(nearby)
    floors = obstacles if support_geometry is None else bounded(support_geometry)

    def support(xz, y):
        hits = []
        for _, triangles, (low, high) in floors:
            column = ((low[:, (0, 2)] <= xz) & (high[:, (0, 2)] >= xz)).all(1)
            hits.extend(ray_values(triangles[column], 1, xz))
        return min((abs(y - v) for v in hits), default=math.inf)

    for sample in samples(path, scale):
        x, y, z = (float(v) for v in sample)
        xz = np.array((x, z))
        for label, triangles, bounds in obstacles:
            if capsule_touches(triangles, sample, radius, height, CONTACT_GAP / scale, bounds):
                failures[f"obstruction:{label}"].append(z)
        closest = support(xz, y)
        if closest > limit:
            # At an exported seam, require support on both sides within a few millimetres.
            for axis in np.eye(2):
                step = axis * (0.003 / scale)
                closest = min(closest, max(support(xz - step, y), support(xz + step, y)))
        if closest > limit:
            failures["floor-gap"].append(z)
        if math.isfinite(closest):
            floor_delta = max(floor_delta, closest * scale)
    return dict(failures={reason: [round(min(depths), 4), round(max(depths), 4)]
                          for reason, depths in sorted(failures.items())},
                floor_delta_city_units=round(floor_delta, 5))


def inward_faces(faces, depth):
    before = faces[:, :, 2] <= depth
    entirely = before.all(1)
    crossing = faces[before.any(1) & ~entirely].reshape(-1, 3)
    if not len(crossing):
        return faces[entirely]
    order = np.arange(len(crossing)).reshape(-1, 3)
    primitive = Primitive({}, order, {"POSITION": crossing})
    sides, points = primitive.split(order, crossing[:, 2] - depth, crossing)
    return np.concatenate((faces[entirely], points[sides.inside]))


def section_readback(nearby, path, scale, radius, height, crouch):
    """Distinguish geometry behind the door plane from the visible forecourt."""
    split = -0.025
    i = next(i for i, point in enumerate(path) if point[2] <= split)
    start, end = path[i - 1:i + 1]
    start = start + (end - start) * ((split - start[2]) / (end[2] - start[2]))
    sill_route = np.vstack((start, path[i:]))
    # Float32 GLB positions can straddle the cut plane by a few hundredths of a millimetre.
    inward = [(label, inward_faces(faces, split - GLB_DEPTH_TOLERANCE)) for label, faces in nearby]
    return {
        "crouch": probe_path(nearby, path, scale, radius, crouch),
        "standing_from_sill": probe_path(nearby, sill_route, scale, radius, height),
        "standing_inward_geometry": probe_path(inward, sill_route, scale, radius, height,
                                               support_geometry=nearby),
        "crouch_inward_geometry": probe_path(inward, sill_route, scale, radius, crouch,
                                             support_geometry=nearby),
        "standing_from_inside": probe_path(nearby, path[-2:], scale, radius, height),
        "crouch_from_inside": probe_path(nearby, path[-2:], scale, radius, crouch),
    }


def fitted_path(city, overlays, path):
    name = Path("city") / path.resolve().relative_to(city.resolve())
    return next((layer / name for layer in reversed(overlays) if (layer / name).is_file()), path)


def fit_on_disk(city, overlays, manifest, tier, only):
    parts = register(city)
    root = parts[DOOR_MODULE]
    set_of_doors = {row["id"]: row for row in manifest["doors"] if not only or row["id"] in only}
    doors = {}
    for number, row in set_of_doors.items():
        frame = np.eye(4)
        frame[:3, 0] = np.asarray(row["right"]) * row["scale"]
        frame[:3, 1] = (0, row["scale"], 0)
        frame[:3, 2] = np.asarray(row["outward"]) * row["scale"]
        frame[:3, 3] = row["origin"]
        doors[number] = Door(number, row["building"], 0, frame)
    old = model_path(city, root, tier)
    edited = Model(fitted_path(city, overlays, old))
    base = Model(old)
    all_doors = {match[2] for n in base.doc["nodes"] if (match := DOOR_NAME.fullmatch(n.get("name", "")))}
    evidence = compare_leaves(base, edited, all_doors)
    geometry = defaultdict(list)
    for number, label, faces in doorway_faces(edited, root, doors):
        geometry[number].append((label, faces))
    for part in parts.values():
        if part is root or tier not in part:
            continue
        low, high = map(np.asarray, (part["bounds"]["min"], part["bounds"]["max"]))
        affected = {number: door for number, door in doors.items()
                    if part["id"] == door.house or near_bounds(low, high, door.bounds)}
        if not affected:
            continue
        old = model_path(city, part, tier)
        model = Model(fitted_path(city, overlays, old))
        for number, label, material, faces in material_faces(model, part, affected):
            if solid_material(material):
                geometry[number].append((f"{label}:{material}", faces))
    return doors, set_of_doors, geometry, evidence


def shared_rooms(city, overlays, manifest, tier, radius, height):
    """Read back the enclosed hall between each pair of doors of a shared room."""
    parts = register(city)
    doors = {row["id"]: row for row in manifest["doors"]}
    checked = {}
    for room in manifest["rooms"]:
        numbers = room["doors"]
        if len(numbers) < 2:
            continue
        part = parts[room["id"]]
        source = model_path(city, part, tier)
        model = Model(fitted_path(city, overlays, source))
        room_frame = np.array(room["frame"])
        scale = room_frame[1, 1]
        inverse = np.linalg.inv(room_frame)
        height_floor = room["floor"]
        routes = []
        for i, (first, last) in enumerate(zip(numbers, numbers[1:])):
            a, b = room["rectangles"][i:i + 2]
            joints = [[x, height_floor, z] for x, z in hall_centres(a, b)]
            rest = points_in(np.array([doors[first]["rest"], doors[last]["rest"]]), inverse)
            routes.append((f"{first}-{last}", np.array([rest[0], *joints, rest[-1]])))
        points = np.concatenate([path for _, path in routes])
        low = points.min(0) - (radius / scale, 0.3, radius / scale)
        high = points.max(0) + (radius / scale, height / scale, radius / scale)
        nearby = []
        for index, primitive in model.primitives():
            material = model.material(primitive)
            if not solid_material(material):
                continue
            matrix = model.matrices[index].copy()
            matrix[:3, 3] += part["translation"]
            positions = points_in(model.positions(primitive), inverse @ matrix)
            if not near_bounds(positions.min(0), positions.max(0), (low, high)):
                continue
            faces = positions[model.indices(primitive)]
            relevant = ((faces.max(1) >= low) & (faces.min(1) <= high)).all(1)
            if relevant.any():
                nearby.append((f"{part['id']}:{material}", faces[relevant]))
        checked[room["id"]] = {id: probe_path(nearby, path, scale, radius, height) for id, path in routes}
    return checked


def read_overlays(city, overlays):
    records = {}
    manifest = {}
    for overlay in overlays:
        layout = overlay / "entrances.json"
        if layout.is_file():
            contents = json.loads(layout.read_text())
            for key in ("doors", "rooms"):
                manifest.setdefault(key, {})
                manifest[key].update({item["id"]: item for item in contents[key]})
        paths = json.loads((overlay / "changed_models.json").read_text())["files"]
        for name, record in paths.items():
            if digest(overlay / name) != record["sha256"]:
                raise ValueError(f"{name}: fitted model checksum changed")
            original = records.get(name)
            if original is None:
                original = digest(city / Path(name).relative_to("city"))
            if original != record["base_sha256"]:
                raise ValueError(f"{name}: relationship to the previous model has changed")
            records[name] = record["sha256"]
    return {key: list(rows.values()) for key, rows in manifest.items()}


def inspect(city, overlays, only, radius, height, crouch=None):
    manifest = read_overlays(city, overlays)
    result = {}
    for tier in TIERS:
        doors, rows, where, moved = fit_on_disk(city, overlays, manifest, tier, only)
        report, sections = {}, {}
        for number, door in doors.items():
            row = rows[number]
            path = points_in(np.array([*row["floor_path"], row["inside"], row["rest"]]), door.local)
            report[number] = probe_path(where[number], path, door.scale, radius, height)
            if crouch is not None:
                sections[number] = section_readback(where[number], path, door.scale, radius, height, crouch)
        halls = {} if only else shared_rooms(city, overlays, manifest, tier, radius, height)
        result[tier] = dict(radius_city_units=radius, height_city_units=height, leaves=moved,
                            walks=report, shared_rooms=halls)
        if crouch is not None:
            result[tier].update(crouch_height_city_units=crouch, sections=sections)
        failures = [number for number, data in report.items() if data["failures"]]
        print(f"{tier}: {len(report) - len(failures)}/{len(report)} clear; "
              f"obstructed or missing support {failures}", flush=True)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("city", type=Path)
    parser.add_argument("overlay", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("--layer", action="append", type=Path, default=[])
    parser.add_argument("--door", action="append", default=[])
    parser.add_argument("--radius", type=float, default=0.90, help="standing envelope radius in city units")
    parser.add_argument("--height", type=float, default=5.22, help="standing envelope height in city units")
    parser.add_argument("--crouch", type=float, metavar="HEIGHT",
                        help="also read back the crouched and inward-only path sections")
    parser.add_argument("--require-clear", action="store_true", help="fail if any requested passage is obstructed")
    args = parser.parse_args()
    if args.report.exists() or args.city.resolve() in args.report.resolve().parents:
        parser.error("report must be a new file outside the source city")
    if args.crouch is not None and not 2 * args.radius < args.crouch <= args.height:
        parser.error("crouch height must exceed the diameter and fit below standing height")
    report = inspect(args.city, [args.overlay, *args.layer], set(args.door), args.radius, args.height, args.crouch)
    args.report.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    routes = (row for tier in report.values() for group in (tier["walks"], *tier["shared_rooms"].values())
              for row in group.values())
    if args.require_clear and any(row["failures"] for row in routes):
        parser.exit(1, "one or more measured passages are obstructed or lack support\n")


if __name__ == "__main__":
    main()

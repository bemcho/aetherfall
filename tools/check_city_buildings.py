"""Read-only RC-09 audits. Geometry coverage does not establish native visibility.

  check_city_buildings.py audit CITY CROWNS   the 76 buildings of the 51e4bd78 control (CONTROL)
                                              against the archived building map in CROWNS
  check_city_buildings.py canal CITY          the installed compressed city (CANAL): static
                                              canal surfaces closer to the flowing water than
                                              Z_FIGHT_M

Both read only the folders they are given.
"""
import argparse
from collections import defaultdict
import csv
from pathlib import Path
import struct
from typing import NamedTuple

import numpy as np

from check_city_full_release import INSTALLED, TIERS, decode, read, require, size_limit, vector


class Release(NamedTuple):
    placement: str
    register: str
    register_path: str
    parts: int
    flow: str = ""
    flow_bytes: int = 0


# The control the building map was reviewed on; the live game no longer reads it.
CONTROL = Release("51e4bd7815ca056a58159a32fd597850a29e6a9fdc678ca3416ee07ce239ff32",
                  "a7517b233db4577be3f9af35bc6bebd793f792250412a98428e8e8643d600e68",
                  "release-51e4bd78/parts.json", 190)
# The installed compressed city, with its one flow file outside the parts.
CANAL = Release(INSTALLED.pins["threshold/placement.json"], INSTALLED.register,
                "release-2c4e6706/parts.json", INSTALLED.part_count,
                INSTALLED.pins["water/flow.glb"], 3_572_996)
PLACEMENT = CONTROL.placement
MAP = "7ab06633ecf502fa233f1d75ebaf53a45a0b5da939ff41d658ade2a264ae41be"
# Two surfaces closer than this flicker against each other at the 40 m canal view.
Z_FIGHT_M = 0.02
# How near a static surface the canal check reports, as evidence beside the verdict.
NEAR_M = 0.5
# A surface is a sheet when its normal stands within about 25 degrees of up or down.
SHEET_NORMAL_Y = 0.9
PILOTS = {"rc-26-west-terrace-corner", "rc-80-west-edge-lodge"}
LANDMARKS = {"weigh-house", "north-works", "south-works"}


def item(items, index):
    require(type(index) is int and 0 <= index < len(items), "invalid reference")
    return items[index]


def accessor(doc, data, index, position):
    a = item(doc["accessors"], index)
    view = item(doc["bufferViews"], a["bufferView"])
    types = {5126: "<f4"} if position else {5121: "u1", 5123: "<u2", 5125: "<u4"}
    require(a["componentType"] in types and a["type"] == ("VEC3" if position else "SCALAR")
            and "sparse" not in a and not a.get("normalized") and view["buffer"] == 0,
            "unsupported accessor")
    dtype = np.dtype(types[a["componentType"]])
    width = 3 if position else 1
    size = dtype.itemsize * width
    stride = view.get("byteStride", size)
    start, offset = view.get("byteOffset", 0), a.get("byteOffset", 0)
    count = a["count"]
    require(count > 0 and min(start, offset) >= 0 and stride >= size
            and offset + (count - 1) * stride + size <= view["byteLength"]
            and start + view["byteLength"] <= len(data), "accessor range")
    return np.ndarray((count, width), dtype, data, start + offset, (stride, dtype.itemsize))


def geometry(raw, part, tier):
    entry = part[tier]
    magic, version, total, length, kind = struct.unpack_from("<4sIII4s", raw)
    require((magic, version, total, kind) == (b"glTF", 2, len(raw), b"JSON"), "GLB header")
    end = 20 + length
    doc = decode(raw[20:end])
    size, kind = struct.unpack_from("<I4s", raw, end)
    data = memoryview(raw)[end + 8:]
    buffer, = doc["buffers"]
    require(kind == b"BIN\0" and size == len(data) and "uri" not in buffer
            and 0 <= size - buffer["byteLength"] <= 3, "GLB buffer")
    data = data[:buffer["byteLength"]]
    # The pinned export has one untransformed mesh at the default scene root.
    scene = item(doc["scenes"], doc["scene"])
    node, = doc["nodes"]
    mesh, = doc["meshes"]
    require(scene["nodes"] == [0] and node.get("mesh") == 0 and set(node) <= {"mesh", "name"}
            and len(mesh["primitives"]) == entry["primitives"] > 0, "scene reachability")
    bounds = []
    total = visible = 0
    for primitive in mesh["primitives"]:
        require(primitive.get("mode", 4) == 4, "non-triangle mode")
        material = item(doc["materials"], primitive["material"])
        color = material.get("pbrMetallicRoughness", {}).get("baseColorFactor", [1] * 4)
        require(material.get("alphaMode", "OPAQUE") == "OPAQUE" and len(color) == 4
                and color[3] == 1 and np.isfinite(color).all(), "material opacity")
        pos = accessor(doc, data, primitive["attributes"]["POSITION"], True).astype(float)
        indices = accessor(doc, data, primitive["indices"], False).reshape(-1, 3)
        require(np.isfinite(pos).all() and indices.max() < len(pos), "invalid position/index")
        triangles = pos[indices]
        a, b, c = triangles.transpose(1, 0, 2)
        valid = np.any(np.cross(b - a, c - a) != 0, axis=1)
        require(valid.any(), "degenerate primitive")
        points = triangles[valid].reshape(-1, 3)
        bounds.extend([points.min(0), points.max(0)])
        total += len(indices)
        visible += int(valid.sum())
    require(total == entry["triangles"], "triangle count")
    actual = np.array([np.min(bounds, 0), np.max(bounds, 0)]) + part["translation"]
    expected = [part["bounds"][key] for key in ("min", "max")]
    delta = np.abs(actual - expected).max()
    # Two retained garden distance meshes omit up to 2.961 mm at the extremes.
    require(delta <= (0.003 if tier == "distance" else 0.00001), f"bounds delta {delta} m")
    return total, visible, delta


def indexed(rows, count):
    result = {row["id"]: row for row in rows}
    require(len(result) == len(rows) == count, "duplicate or missing ID")
    return result


def profiles(crowns, buildings):
    review = crowns / "buildings-2c-review"
    rows = indexed(list(csv.DictReader(read(review / "building-map.csv", MAP).decode().splitlines())), 76)
    sites = decode(read(review / "sites.json", "ca7b01668c77ac384cf7d435b76fa7cb6a3d44cccbe235d8ac482cb9c3f40221"))
    details = decode(read(review / "details.json", "a077488b9604ab2d7323a2b32fa61021e1f7f305409f3665f4b263ba164cb24d"))
    fits = decode(read(review / "fit-checks.json", "07e44fe0ff96fcec2befc553f888bc2183fa101ed1406c4bb3399c3ff4e046b0"))
    pilot = decode(read(crowns / "buildings-2c-pilot/fit-checks.json",
                        "6dffbb8f9b5b1d37de2851353e79512c37bcee94888c205ae5d1cacfc82dde11"))
    fitted = sites.keys() | PILOTS
    retained = rows.keys() - fitted
    require(rows.keys() == buildings and sites.keys() == details.keys() and len(sites) == 54
            and len(fitted) == 56 and LANDMARKS <= retained and len(retained - LANDMARKS) == 17,
            "building groups")
    for name, site in sites.items():
        require(site["id"] == name and site["family"] == details[name]["family"], name)
    for checks, names, suffix in ((fits, fitted, ""), (pilot, PILOTS, ".glb")):
        require(checks.keys() == {f"{n}{suffix} {t}" for n in names for t in TIERS}, "fit IDs")
        for key, check in checks.items():
            require(check["missing_edges"] == check.get("overlaps", 0) == 0
                    and 0 <= check["max_bounds_delta_m"] <= 1e-5, key)
    for name, row in rows.items():
        require(row["status"] == ("fitted" if name in fitted else "retained")
                and row["placement_sha256"] == PLACEMENT, name)
    return rows


def reconcile(part, registered, row, tier):
    name = part["id"]
    vector(part["translation"])
    entry = part[tier]
    path = f"modules/{tier}/{name}.glb"
    if name == "east-threshold":
        path = "threshold/east-threshold.glb"
    expected = "east-threshold.glb" if name == "east-threshold" else "../" + path
    require(all(part[k] == registered[k] for k in ("id", "category", "sources"))
            and entry["file"] == expected
            and all(registered[tier][k] == v for k, v in entry.items()), f"register {name} {tier}")
    if row:
        local = row["status"] == "retained" and name not in LANDMARKS
        origin = "Local construction" if local else "Tripo Studio + local adaptation"
        require(registered["origin"] == origin, f"building origin {name}")
        require(row["id"] == name and row[tier + "_glb"] == "candidate/" + path
                and int(row[tier + "_triangles"]) == entry["triangles"]
                and [float(row[k]) for k in ("east_m", "up_m", "south_m")] == part["translation"],
                f"map {name} {tier}")
    return path


def audit(city, crowns):
    placement = decode(read(city / "threshold/placement.json", CONTROL.placement))
    register = decode(read(city / CONTROL.register_path, CONTROL.register))
    parts = indexed(placement["parts"], CONTROL.parts)
    registered = indexed(register["parts"], CONTROL.parts)
    require(parts.keys() == registered.keys() and register["core"]["threshold/placement.json"] == PLACEMENT
            and placement["axes"] == ["east", "up", "south"] and placement["units"] == "metres",
            "placement/register mismatch")
    rows = profiles(crowns, {n for n, p in parts.items() if p["category"] == "Buildings"})
    for tier in TIERS:
        total = visible = primitives = city_total = 0
        for name, part in parts.items():
            path = reconcile(part, registered[name], rows.get(name), tier)
            raw = read(city / path, registered[name][tier]["sha256"], part[tier]["bytes"])
            city_total += part[tier]["triangles"]
            if name in rows:
                try:
                    count, valid, delta = geometry(raw, part, tier)
                except ValueError as error:
                    raise ValueError(f"{name} {tier}: {error}") from error
                total += count
                visible += valid
                primitives += part[tier]["primitives"]
                if delta > 1e-5 or valid != count:
                    print(f"{tier} {name}: bounds delta {delta:.8f} m, degenerate {count-valid}")
        print(f"{tier}: {CONTROL.parts} hashes, {city_total} city triangles, 76 buildings, {primitives} opaque "
              f"primitives, {visible}/{total} nondegenerate indexed triangles")
    print("Offline only: 54 profiles, 2 pilots, 17 retained local, 3 landmarks. Native visibility unverified.")


def sheets(triangles):
    """The triangles of `triangles` (N x 3 x 3, east/up/south) that lie within about 25 degrees
    of level; walls and falls are not sheets."""
    triangles = np.asarray(triangles, float).reshape(-1, 3, 3)
    a, b, c = triangles.transpose(1, 0, 2)
    normal = np.cross(b - a, c - a)
    length = np.linalg.norm(normal, axis=1)
    level = (length > 0) & (np.abs(normal[:, 1]) >= SHEET_NORMAL_Y * np.where(length > 0, length, 1))
    return triangles[level]


def samples(triangles):
    """The corners and middles of `triangles`, the points where two surfaces are compared."""
    return np.concatenate([triangles.reshape(-1, 3), triangles.mean(axis=1)])


class SheetIndex:
    """Level triangles bucketed by 1 m cells of their east/south box, for height look-ups."""

    def __init__(self, triangles):
        self.triangles = triangles
        self.cells = defaultdict(list)
        for index, triangle in enumerate(triangles):
            (e0, s0), (e1, s1) = np.floor(triangle[:, [0, 2]].min(0)), np.floor(triangle[:, [0, 2]].max(0))
            for east in range(int(e0), int(e1) + 1):
                for south in range(int(s0), int(s1) + 1):
                    self.cells[east, south].append(index)

    def heights(self, point):
        """The height of every triangle whose inside (not its edge) holds `point` across."""
        found = []
        for index in self.cells.get((int(np.floor(point[0])), int(np.floor(point[2]))), ()):
            height = height_inside(self.triangles[index], point)
            if height is not None:
                found.append(height)
        return found


def height_inside(triangle, point, edge=1e-6):
    (ax, ay, az), (bx, by, bz), (cx, cy, cz) = triangle
    px, pz = point[0], point[2]
    area = (bx - ax) * (cz - az) - (cx - ax) * (bz - az)
    if area == 0:
        return None
    u = ((bx - px) * (cz - pz) - (cx - px) * (bz - pz)) / area
    v = ((cx - px) * (az - pz) - (ax - px) * (cz - pz)) / area
    w = 1 - u - v
    if min(u, v, w) <= edge:
        return None
    return u * ay + v * by + w * cy


def flow_overlaps(flow, static, tolerance=Z_FIGHT_M):
    """Static parts with a level surface closer than `tolerance` to a level stretch of the flowing
    water, as (part, smallest gap in metres, sample points under the tolerance), nearest first.
    The sample points are the corners and middles of either surface's triangles that lie inside
    the other's triangles across."""
    water = sheets(flow)
    if not len(water):
        return []
    water_index = SheetIndex(water)
    water_points = samples(water)
    found = []
    for part, triangles in static.items():
        level = sheets(triangles)
        if not len(level):
            continue
        part_index = SheetIndex(level)
        gaps = [abs(height - point[1]) for point in water_points for height in part_index.heights(point)]
        gaps += [abs(height - point[1]) for point in samples(level) for height in water_index.heights(point)]
        close = [gap for gap in gaps if gap < tolerance]
        if close:
            found.append((part, min(close), len(close)))
    return sorted(found, key=lambda row: row[1])


NODE_KEYS = frozenset({"mesh", "name", "children", "matrix", "translation", "rotation", "scale"})


def node_numbers(node, key, default):
    """The node's finite numbers under `key`, as many as `default` holds; `default` without them."""
    values = np.asarray(node.get(key, default), float)
    require(values.shape == np.shape(default) and np.isfinite(values).all(), f"invalid node {key}")
    return values


def node_matrix(node):
    """How `node` places what it holds, as a 4 x 4 matrix: its matrix, or else its scale, then its
    unit quaternion (x, y, z, w), then its translation, in glTF's order."""
    require(set(node) <= NODE_KEYS, "unexpected node transform")
    if "matrix" in node:
        require(not {"translation", "rotation", "scale"} & set(node), "unexpected node transform")
        # glTF writes a matrix column by column.
        matrix = node_numbers(node, "matrix", np.eye(4).reshape(-1)).reshape(4, 4).T
        require(np.array_equal(matrix[3], (0, 0, 0, 1)), "invalid node matrix")
        return matrix
    rotation = node_numbers(node, "rotation", (0, 0, 0, 1))
    require(abs(np.linalg.norm(rotation) - 1) <= 1e-4, "rotation is not a unit quaternion")
    x, y, z, w = rotation
    turn = np.array([[1 - 2 * (y*y + z*z), 2 * (x*y - z*w), 2 * (x*z + y*w)],
                     [2 * (x*y + z*w), 1 - 2 * (x*x + z*z), 2 * (y*z - x*w)],
                     [2 * (x*z - y*w), 2 * (y*z + x*w), 1 - 2 * (x*x + y*y)]])
    matrix = np.eye(4)
    matrix[:3, :3] = turn * node_numbers(node, "scale", (1, 1, 1))
    matrix[:3, 3] = node_numbers(node, "translation", (0, 0, 0))
    return matrix


def placed(points, matrix):
    """`points` (N x 3) where the 4 x 4 `matrix` puts them."""
    return points @ matrix[:3, :3].T + matrix[:3, 3]


def node_placed(points, node):
    """`points` (N x 3) where `node` by itself puts its mesh."""
    return placed(points, node_matrix(node))


def nodes_above(doc):
    """The index of the node each held node hangs under. No node hangs under two."""
    above = {}
    for index, node in enumerate(doc["nodes"]):
        children = node.get("children", [])
        require(isinstance(children, list), "invalid node children")
        for child in children:
            item(doc["nodes"], child)
            require(child not in above, "node below two others")
            above[child] = index
    return above


def matrix_in_part(matrices, above, index):
    """How node `index` places its mesh in the part: by its own of the `matrices`, then by that of
    every node above it. Nodes above it that hold each other are refused."""
    matrix, passed = matrices[index], {index}
    while index in above:
        index = above[index]
        require(index not in passed, "node below itself")
        passed.add(index)
        matrix = matrices[index] @ matrix
    return matrix


def glb_triangles(raw, translation=(0.0, 0.0, 0.0), *, bounds=None):
    """Place every mesh node in metres, retaining faces whose boxes meet optional world bounds."""
    magic, version, total, length, kind = struct.unpack_from("<4sIII4s", raw)
    require((magic, version, total, kind) == (b"glTF", 2, len(raw), b"JSON"), "GLB header")
    end = 20 + length
    doc = decode(raw[20:end])
    size, kind = struct.unpack_from("<I4s", raw, end)
    data = memoryview(raw)[end + 8:end + 8 + size]
    require(kind == b"BIN\0", "GLB buffer")
    result = []
    matrices = [node_matrix(node) for node in doc["nodes"]]
    above = nodes_above(doc)
    for index, node in enumerate(doc["nodes"]):
        if "mesh" not in node:
            continue
        matrix = matrix_in_part(matrices, above, index)
        for primitive in item(doc["meshes"], node["mesh"])["primitives"]:
            require(primitive.get("mode", 4) == 4, "non-triangle mode")
            positions = accessor(doc, data, primitive["attributes"]["POSITION"], True).astype(float)
            indices = accessor(doc, data, primitive["indices"], False).reshape(-1, 3)
            require(indices.max() < len(positions), "invalid index")
            points = placed(positions, matrix) + np.asarray(translation, float)
            require(np.isfinite(points).all(), "non-finite position")
            if bounds is None:
                result.append(points[indices])
                continue
            # A small instanced model such as the tall windows expands to millions
            # of faces. Discard distant instances before expanding their indices.
            low, high = bounds
            if (points.max(0) < low).any() or (points.min(0) > high).any():
                continue
            faces = points[indices]
            # A large floor can cover the canal with all three corners outside.
            keep = ((faces.max(1) >= low) & (faces.min(1) <= high)).all(axis=1)
            result.append(faces[keep])
    return np.concatenate(result) if result else np.zeros((0, 3, 3))


def read_detail(city, part):
    """The detail file of `part` by exactly its registered size and SHA-256."""
    detail = part["detail"]
    path = (city / "threshold" / detail["file"]).resolve()
    name = path.relative_to(city.resolve()).as_posix()
    return read(path, detail["sha256"], detail["bytes"], size_limit(name, INSTALLED))


def canal(city):
    """The static parts whose box meets the flowing water's, checked against its level stretches."""
    placement = decode(read(city / "threshold/placement.json", CANAL.placement))
    register = decode(read(city / CANAL.register_path, CANAL.register))
    parts = indexed(placement["parts"], CANAL.parts)
    require(parts.keys() == indexed(register["parts"], CANAL.parts).keys(), "placement/register mismatch")
    require(all(p["detail"]["file"] != "../water/flow.glb" for p in parts.values()), "flow among the parts")
    flow = glb_triangles(read(city / "water/flow.glb", CANAL.flow, CANAL.flow_bytes))
    low, high = flow.reshape(-1, 3).min(0), flow.reshape(-1, 3).max(0)
    water = sheets(flow)
    bounds = None
    if len(water):
        points = water.reshape(-1, 3)
        margin = np.array([0.0, NEAR_M, 0.0])
        bounds = points.min(0) - margin, points.max(0) + margin
    static = {}
    for name, part in parts.items():
        box = part["bounds"]
        if all(box["min"][i] <= high[i] and low[i] <= box["max"][i] for i in (0, 2)):
            raw = read_detail(city, part)
            static[name] = glb_triangles(raw, part["translation"], bounds=bounds)
    near = flow_overlaps(flow, static, NEAR_M)
    found = [row for row in near if row[1] < Z_FIGHT_M]
    print(f"canal: {len(water)} level water triangles of {len(flow)}, {len(static)} static parts "
          f"meet the water's box: {', '.join(sorted(static))}")
    for part, gap, points in near[:5]:
        print(f"canal: {part} comes {gap * 1000:.1f} mm from the water ({points} sample points within "
              f"{NEAR_M * 1000:.0f} mm)")
    require(not found, f"static surfaces within {Z_FIGHT_M * 1000:.0f} mm of the flowing water: "
            + ", ".join(part for part, _, _ in found))
    print(f"canal: no static level surface within {Z_FIGHT_M * 1000:.0f} mm of the flowing water. "
          "Offline only: look at walk 59's 40 m canal pictures of this release for the rendered result.")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    control = commands.add_parser("audit", help="the 51e4bd78 control's buildings")
    control.add_argument("city", type=Path)
    control.add_argument("crowns", type=Path)
    installed = commands.add_parser("canal", help="static canal against the flowing water")
    installed.add_argument("city", type=Path)
    arguments = parser.parse_args()
    if arguments.command == "audit":
        audit(arguments.city, arguments.crowns)
    else:
        canal(arguments.city)


if __name__ == "__main__":
    main()

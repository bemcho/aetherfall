"""Read-only RC-09 audit. Geometry coverage does not establish native visibility."""
import csv
from pathlib import Path
import struct

import numpy as np

from check_city_full_release import TIERS, decode, read, require, vector

CITY = Path("/home/bemcho/.local/share/aetherfall/city")
CROWNS = Path("/home/bemcho/Projects/agentic/archive/Aetherfall/models/studies/rock-city/master-fit/crowns")
PLACEMENT = "51e4bd7815ca056a58159a32fd597850a29e6a9fdc678ca3416ee07ce239ff32"
REGISTER = "a7517b233db4577be3f9af35bc6bebd793f792250412a98428e8e8643d600e68"
MAP = "7ab06633ecf502fa233f1d75ebaf53a45a0b5da939ff41d658ade2a264ae41be"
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


def audit(city=CITY, crowns=CROWNS):
    placement = decode(read(city / "threshold/placement.json", PLACEMENT))
    register = decode(read(city / "release-51e4bd78/parts.json", REGISTER))
    parts = indexed(placement["parts"], 190)
    registered = indexed(register["parts"], 190)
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
        print(f"{tier}: 190 hashes, {city_total} city triangles, 76 buildings, {primitives} opaque "
              f"primitives, {visible}/{total} nondegenerate indexed triangles")
    print("Offline only: 54 profiles, 2 pilots, 17 retained local, 3 landmarks. Native visibility unverified.")


if __name__ == "__main__":
    audit()

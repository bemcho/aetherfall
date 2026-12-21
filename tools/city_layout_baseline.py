"""Rebuild and compare the pinned Rock City table entirely in memory.

Run with Python -B and NumPy, passing the installed art directory and the
baseline directory containing heights.bin and table_city.ron, in that order.
"""

import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import struct
from typing import NamedTuple

import numpy as np


TOOLS = Path(__file__).resolve().parent
PLACEMENT = "51e4bd7815ca056a58159a32fd597850a29e6a9fdc678ca3416ee07ce239ff32"
REGISTER = "a7517b233db4577be3f9af35bc6bebd793f792250412a98428e8e8643d600e68"
DETAIL = "11535df9218ec5a779da8857e4cd5bb18cd66f593d382bfb8de711321cbf3ea7"
GRID = "7a070d3cde643b952b019ebf6a5fe81ab58dab6a22568ef517577db8ad4aedcc"
TABLE = "f79384e7030f21ad33c2bd173670884a6243131e67075db5c406d3a9c7fe1af9"
ORDER = "811c6ba93c4b4f2decb952e64bb85bc4b5d3c984e96ba42046db5b37e6310618"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def checked(path, expected):
    data = path.read_bytes()
    if digest(data) != expected:
        raise ValueError(f"{path.name} SHA256 mismatch")
    return data


def unique_index(rows, key):
    result = {}
    for row in rows:
        name = row[key]
        if name in result:
            raise ValueError(f"duplicate {key}: {name}")
        result[name] = row
    return result


class Roof(NamedTuple):
    source: str
    owner: str | None
    low: tuple
    high: tuple
    bottom: float
    top: float


def unsplit(ids, parts, owners):
    if len(set(ids)) != len(ids) or "weigh-house" in ids:
        raise ValueError("duplicate roof source")
    roofs = []
    for source in ids:
        if source not in parts:
            raise ValueError(f"missing roof source: {source}")
        # Placement bounds are already in world space.
        bounds = parts[source]["bounds"]
        x, bottom, z = bounds["min"]
        east, top, south = bounds["max"]
        low = (math.floor(2*x), math.floor(2*z))
        high = (math.ceil(2*east), math.ceil(2*south))
        roofs.append(Roof(source, owners.get(source), low, high, bottom, top))
    return roofs


def detail_triangles(data, part):
    """Read the pinned GLB's tightly packed, indexed triangle primitives."""
    length, = struct.unpack_from("<I", data, 12)
    model = json.loads(data[20:20+length])
    binary = memoryview(data)[28+length:]

    def accessor(index):
        spec = model["accessors"][index]
        view = model["bufferViews"][spec["bufferView"]]
        offset = view.get("byteOffset", 0) + spec.get("byteOffset", 0)
        dtype = {5123: "<u2", 5125: "<u4", 5126: "<f4"}[spec["componentType"]]
        width = {"SCALAR": 1, "VEC3": 3}[spec["type"]]
        return np.frombuffer(binary, dtype, spec["count"] * width, offset)

    batches = []
    for primitive in model["meshes"][0]["primitives"]:
        vertices = accessor(primitive["attributes"]["POSITION"]).reshape(-1, 3)
        batches.append(vertices[accessor(primitive["indices"])].reshape(-1, 3, 3))
    triangles = np.concatenate(batches).astype(float) + part["translation"]
    actual = [triangles.min((0, 1)), triangles.max((0, 1))]
    expected = [part["bounds"][side] for side in ("min", "max")]
    if not np.allclose(actual, expected, atol=.001, rtol=0):
        raise ValueError("translated detail bounds disagree with placement")
    return triangles


def tiles(triangles):
    low, high = triangles.min(axis=1), triangles.max(axis=1)
    bottom = low[:, 1].min()
    for x in range(-96, 114, 10):
        column = (high[:, 0] >= x) & (low[:, 0] <= x + 10)
        for z in range(-222, 6, 10):
            # Include touching AABBs. Clip only the emitted footprint.
            hits = column & (high[:, 2] >= z) & (low[:, 2] <= z + 10)
            if hits.any():
                corner = (min(2*(x+10), 227), min(2*(z+10), 12))
                yield Roof("weigh-house", "WeighHouse", (2*x, 2*z), corner,
                           bottom, high[hits, 1].max())


def roof_line(roof):
    owner = f"Some({roof.owner})" if roof.owner else "None"
    foot = 1600 + math.floor(roof.bottom * 100) / 100
    top = 1600 + math.ceil(roof.top * 100) / 100
    return (f"        (place: {owner}, footprint: (min: {roof.low}, max: {roof.high}), "
            f"foot_alt_m: {foot:.2f}, alt_m: {top:.2f}), // {roof.source}")


def place_line(place, parts, grid):
    x, z = place["centre_m"]
    if place["source"] is None:
        if not (-492 <= x <= 492 and -380 <= z <= 380):
            raise ValueError("plot outside grid")
        foot = int(grid[z + 380, x + 492])
        if foot == -32768:
            raise ValueError("missing plot height")
        height = 1
    else:
        bounds = parts[place["source"]]["bounds"]
        foot = round(bounds["min"][1] * 100)
        height = math.ceil(bounds["max"][1] - foot * .01)
    size = (*place["size_m"], height)
    label = f", label_cm: {place['label_cm']}" if "label_cm" in place else ""
    return (f"        (place: {place['name']}, centre_m: {(x, z)}, "
            f"size_m: {size}, foot_cm: {foot}{label}),")


def gameplay(template, inputs, parts, grid):
    """Keep shared Table fields and formatting, guarding each city override."""
    lines = [line.partition("//")[0].rstrip() for line in template.splitlines()]
    lines = [line for line in lines if line.strip()]
    start = lines.index("    places: [")
    end = lines.index("    stair_width_m: 6,")
    stairs = tuple(map(tuple, inputs["stairs_m"]))
    lines[start:end] = [
        "    places: [",
        *(place_line(p, parts, grid) for p in inputs["places"]),
        "    ],",
        "    window_boxes: [],",
        "    window_box_size_m: (12, 12, 10),",
        f"    stair_segments: [{stairs}],",
    ]
    text = "\n".join(lines)
    districts = re.findall(r'district: "([^"]+)", faction: ([^,]+)', text)
    expected = [(name, f"Some({f})" if f else "None") for name, f in inputs["districts"]]
    if len(expected) != 6 or districts != expected:
        raise ValueError("district order or faction mismatch")

    def replace(old, new):
        nonlocal text
        if text.count(old) != 1:
            raise ValueError(f"expected one Table anchor: {old}")
        text = text.replace(old, str(new))

    x, z, altitude = inputs["first_name_m"]
    for i in range(9):
        replace(str((-180, 46, 1627 - 3*i)), (x, z, altitude - inputs["name_spacing_m"]*i))
    replace("(-180, 40, 1690)", tuple(inputs["library_marker"]))
    replace("((0, 0, 56), (0, 0, 38))", tuple(map(tuple, inputs["card_offsets"])))
    replace("door: (330, 80)", f"door: {tuple(inputs['cradle_door'])}")
    replace("(260, 400)", tuple(inputs["kite_m"]))
    replace("case_offset_m: (0, 30)", f"case_offset_m: {tuple(inputs['case_offset_m'])}")
    replace("(125, -60)", tuple(inputs["season_board"]))
    replace("(-45, -60)", tuple(inputs["notice_board"]))
    replace("(40, 100), radius_m: 44",
            f"{tuple(inputs['plaza_m'])}, radius_m: {inputs['plaza_radius_m']}")
    periods = ("dawn", "work", "commons", "night")
    replace("dawn_pm: 1000, work_pm: 400, commons_pm: 1000, night_pm: 200",
            ", ".join(f"{p}_pm: {v}" for p, v in zip(periods, inputs["visible_pm"], strict=True)))
    return text.replace("\n", "\n    ")


def generate(art, grid_path):
    inputs = json.loads((TOOLS / "city_layout_inputs.json").read_bytes())
    template = (TOOLS.parent / "data/home/table.ron").read_text(encoding="utf-8")
    placement = json.loads(checked(art / "threshold/placement.json", PLACEMENT))
    register = json.loads(checked(art / "release-51e4bd78/parts.json", REGISTER))
    parts = unique_index(placement["parts"], "id")
    records = unique_index(register["parts"], "id")
    if parts.keys() != records.keys() or records["weigh-house"]["detail"]["sha256"] != DETAIL:
        raise ValueError("inconsistent release register")
    mesh = checked(art / "modules/detail/weigh-house.glb", DETAIL)
    grid = np.frombuffer(checked(grid_path, GRID), "<i2").reshape(761, 985)

    places = unique_index(inputs["places"], "name")
    owned = [p for p in places.values() if p["source"] is not None]
    owned.extend({"source": s, "name": "WeighHouse"} for s in inputs["weigh_house_annexes"])
    owners = {s: p["name"] for s, p in unique_index(owned, "source").items()}
    ids = inputs["roof_sources"]
    roofs = unsplit(ids, parts, owners)
    if len(ids) != 88 or digest(("\n".join(ids) + "\n").encode()) != ORDER:
        raise ValueError("unexpected roof source order")
    if owners.keys() - set(ids) != {"weigh-house"} or sum(r.owner is None for r in roofs) != 77:
        raise ValueError("unexpected roof ownership")
    roofs.extend(tiles(detail_triangles(mesh, parts["weigh-house"])))
    if len(roofs) != 88 + 376:
        raise ValueError("unexpected WeighHouse tile count")

    plaque = inputs["plaque"]
    return "\n".join([
        "// Rock City 51e4bd78, metres east and south from the root.",
        "(",
        f"    table: {gameplay(template, inputs, parts, grid)},",
        f"    plaque: (place: {plaque['place']}, centre_m: {tuple(plaque['centre_m'])}, "
        f"size_m: {tuple(plaque['size_m'])}, foot_cm: {plaque['foot_cm']}),",
        "    // Footprint corners in half-metres. Absolute altitudes in metres.",
        "    roofs: [",
        *map(roof_line, roofs),
        "    ],",
        ")",
        "",
    ]).encode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("art", type=Path)
    parser.add_argument("baseline", type=Path)
    args = parser.parse_args()
    generated = generate(args.art, args.baseline / "heights.bin")
    reference = checked(args.baseline / "table_city.ron", TABLE)
    if generated != reference:
        raise ValueError(f"generated table differs: {digest(generated)}")
    print(f"{digest(generated)} matches all {len(generated)} bytes, 88 roofs + 376 tiles")


if __name__ == "__main__":
    main()

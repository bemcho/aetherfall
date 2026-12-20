"""Read-only integrity check for the f09a4544 city and adjacent assembly.json."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import struct
import sys


ASSEMBLY = "assembly.json"
REGISTER = "release-f09a4544/parts.json"
PLACEMENT = "threshold/placement.json"
CROSSING = "navigation/crossing.json"
TREE = "navigation/street-tree.json"
GRID = "navigation/bank-cells.i16le"
FLOW = "water/flow.glb"
WATER = "water/water.json"
MAPS = "modules/maps.json"
REVIEW = "review.json"
CHECKPOINTS = "water/checkpoints.json"
SUMS = "SHA256SUMS"
CITY_FILES = 430
PINS = {
    SUMS: "f9f831b96b8e67751fcbfc5fc63aee22dc8d3f830240ce0ff86dfa05103699a2",
    ASSEMBLY: "1b05610f88fbc52319e8859285e0a76e501820568c31c86caff56a27652e6d3f",
    REGISTER: "dcb9bb06a82ab240cae10ed1aa7daea8bb9ce94d85a38eb9d17d5610f748cac8",
    PLACEMENT: "f09a4544c9f9e7b0d8193279c0cc744f891e90764c3e396df628b12306490161",
    CROSSING: "298db2eead92df9cfdf691cc0eb2ce528284fd1b23e416ccd350f8b0b36390e2",
    TREE: "3ae307ab1884c1185615c1043fb7047e9b4ce62916ee2f816d4948162bcf723b",
    GRID: "4eaf85da56d63b87df8103d0a8d2b2b662bbd0764f643ebf72a006dafc221649",
    FLOW: "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58",
    REVIEW: "117f63b9b28306ca45fbe4b197d607de0d6b1b35e84da815bf332ef3db6455d6",
}
TIERS = ("detail", "distance")
RETIRED = ["rc-22-canal-and-falls", "rc-70-bridge-section"]
EXCLUSIONS = [
    "distance/*", "detail/understory", "water/*", "spray", "drifting leaves",
    "decorative planting and moss",
]
UNITS = "metres, east/up/south. Add translation once. No scale or rotation."


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate key {key}")
        result[key] = value
    return result


def decode(raw):
    return json.loads(raw, object_pairs_hook=unique)


def read(path, digest, size=None):
    limit = {".glb": 128, ".png": 8}.get(path.suffix, 2) * 1024**2
    require(not path.is_symlink() and path.is_file(), f"unsafe file {path}")
    length = path.stat().st_size
    require(0 < length <= limit, f"size limit {path}")
    if size is not None:
        require(type(size) is int and length == size, f"size mismatch {path}")
    with path.open("rb") as stream:
        raw = stream.read(length + 1)
    require(len(raw) == length and hashlib.sha256(raw).hexdigest() == digest,
            f"SHA256 mismatch {path}")
    return raw


def inventory(city):
    # Only descend through known directories. Never resolve a manifest URI.
    dirs = {"navigation", "water", "modules", "threshold", "release-f09a4544",
            "modules/detail", "modules/distance", "modules/maps"}
    files = set()
    for folder in ["", *sorted(dirs)]:
        path = city / folder
        require(not path.is_symlink() and path.is_dir(), f"unsafe directory {path}")
        for item in path.iterdir():
            name = item.relative_to(city).as_posix()
            require(not item.is_symlink(), f"symlink {name}")
            if name not in dirs:
                require(item.is_file() and len(files) < CITY_FILES, f"unexpected entry {name}")
                files.add(name)
    require(len(files) == CITY_FILES and SUMS in files, "city inventory mismatch")
    return files


def vector(values):
    require(isinstance(values, list) and len(values) == 3 and all(
        type(x) in (float, int) and math.isfinite(x) for x in values
    ), "invalid vector")


def geometry(doc, entry):
    name = entry["file"]
    require(all(set(node) <= {"mesh", "name"} for node in doc["nodes"]),
            f"unexpected node transform {name}")
    positions = []
    indices = 0
    for mesh in doc["meshes"]:
        for primitive in mesh["primitives"]:
            accessors = doc["accessors"]
            positions.append(accessors[primitive["attributes"]["POSITION"]])
            indices += accessors[primitive["indices"]]["count"]
    require(indices == 3 * entry["triangles"] > 0, f"triangle count {name}")
    if "bounds" not in entry:
        return  # Separate water has no registered bounds.
    for key, extreme in (("min", min), ("max", max)):
        expected = entry["bounds"][key]
        vector(expected)
        for pos in positions:
            vector(pos[key])
        for axis, offset in enumerate(entry["translation"]):
            world = extreme(pos[key][axis] for pos in positions) + offset
            require(abs(world - expected[axis]) <= 1e-5, f"{key} bounds {name}")
    require(all(lo <= hi for lo, hi in zip(entry["bounds"]["min"],
                                           entry["bounds"]["max"])), f"bounds {name}")


def glb(raw, entry, used):
    name = entry["file"]
    magic, version, total, length, kind = struct.unpack_from("<4sIII4s", raw)
    require((magic, version, total, kind) == (b"glTF", 2, len(raw), b"JSON")
            and length <= 8 * 1024**2 and length % 4 == 0, f"GLB header {name}")
    end = 20 + length
    doc = decode(raw[20:end])
    size, kind = struct.unpack_from("<I4s", raw, end)
    binary = memoryview(raw)[end + 8:]
    require(kind == b"BIN\0" and size == len(binary) and size % 4 == 0,
            f"GLB binary {name}")
    (buffer,) = doc["buffers"]
    require("uri" not in buffer and 0 <= size - buffer["byteLength"] <= 3,
            f"external or invalid buffer {name}")
    geometry(doc, entry)
    images = dict(enumerate(doc.get("images", [])))
    for ref in entry["external"]:
        image = images.pop(ref["image"])
        uri = image["uri"]
        require(re.fullmatch(r"\.\./maps/[a-z0-9_-]+\.png", uri)
                and uri == ref["uri"] and "bufferView" not in image
                and ref["map"] == "city/modules/" + uri[3:], f"image URI {name}")
        used.add(uri.removeprefix("../maps/"))
    for ref in entry["embedded"]:
        image = images.pop(ref["image"])
        view = doc["bufferViews"][image["bufferView"]]
        start = view.get("byteOffset", 0)
        stop = start + view["byteLength"]
        require("uri" not in image and image["mimeType"] == ref["mime"]
                and view["buffer"] == 0 and 0 <= start < stop <= buffer["byteLength"]
                and view["byteLength"] == ref["bytes"]
                and hashlib.sha256(binary[start:stop]).hexdigest() == ref["sha256"],
                f"embedded image {name}")
    require(not images, f"unregistered images {name}")


def policy(assembly, register, review):
    collision = assembly["collision"]
    for doc in (assembly, register, review):
        require(doc["retired"] == RETIRED and doc["collision"] == collision,
                "retirement or collision policy mismatch")
    require(collision["auto_generate_from_render_mesh"] is False
            and collision["verified_in_engine"] is False
            and collision["exclude_collision_navigation_and_picking"] == EXCLUSIONS
            and collision["quays_excluded_material_indices"] == list(range(9, 17))
            and collision["quays_candidate_floor_material_indices"] == [8],
            "collision exclusions")
    require(assembly["units"] == review["units"] == UNITS
            and assembly["allow_lod_switch"] is False
            and review["status"] == "Offline review only"
            and all(review[k] is False for k in ("install", "activate_walkers",
                                                "allow_lod_switch")), "offline policy")


def parts(city, assembly, rows, used):
    ids = {row["id"] for row in rows}
    require(len(ids) == len(rows) == 191 and ids == set(assembly["detail"])
            == set(assembly["distance"]) and ids.isdisjoint([*RETIRED, "flow"])
            and {"rc-70-quays", "understory"} <= ids, "paired inventory")
    for row in rows:
        key = row["id"]
        require(re.fullmatch("[a-z0-9_-]+", key), "unsafe part id")
        vector(row["translation"])
        require(row["bounds"] == assembly["detail"][key]["bounds"], f"bounds {key}")
        for tier in TIERS:
            entry = assembly[tier][key]
            path = f"modules/{tier}/{key}.glb"
            expected = {k: entry[k] for k in ("sha256", "bytes", "triangles")}
            require(entry["file"] == "city/" + path
                    and row[tier] == dict(expected, file="../" + path)
                    and entry["translation"] == row["translation"]
                    and "bounds" in entry, f"tier mismatch {path}")
            if tier == "distance":
                require(entry["paired_detail_sha256"] == row["detail"]["sha256"],
                        f"pair mismatch {key}")
            glb(read(city / path, entry["sha256"], entry["bytes"]), entry, used)


def check(city):
    city = Path(city).absolute()
    require(".." not in city.parts and not any(p.is_symlink() for p in city.parents),
            "unsafe city path")
    files = inventory(city)
    assembly = decode(read(city.parent / ASSEMBLY, PINS[ASSEMBLY]))
    review = decode(read(city / REVIEW, PINS[REVIEW]))
    records = [review["register"], review["placement"], review["maps"],
               *review["navigation"], *review["water"]]
    names = [REGISTER, PLACEMENT, MAPS, TREE, GRID, CROSSING, FLOW, WATER, CHECKPOINTS]
    require([r["file"] for r in records] == names, "review inventory")
    digests = {record["file"]: record["sha256"] for record in records}
    data = {}
    for name, record in zip(names, records):
        digest = record["sha256"]
        require(digest == PINS.get(name, digest), f"pin mismatch {name}")
        raw = read(city / name, digest, record["bytes"])
        data[name] = decode(raw) if name.endswith(".json") else raw
    register = data[REGISTER]
    policy(assembly, register, review)
    for field, name in (("placement", PLACEMENT), ("maps", MAPS), ("water", WATER)):
        require(register[field + "_sha256"] == digests[name], f"register link {name}")
    navigation(data)
    separate_water(assembly, data)
    render_files(city, files, digests, assembly, data)


def navigation(data):
    crossing = data[CROSSING]
    grid = crossing["grid"]
    require(crossing["placement_sha256"] == PINS[PLACEMENT]
            and crossing["street_tree"] == PINS[TREE]
            and grid["file"] == "bank-cells.i16le" and grid["sha256"] == PINS[GRID]
            and len(data[GRID]) == grid["rows"] * grid["columns"] * 2, "navigation links")


def separate_water(assembly, data):
    water = data[WATER]
    flow = water["asset"]
    require(assembly["water"] == dict(flow, file="city/" + FLOW)
            and flow["file"] == "flow.glb" and flow["sha256"] == PINS[FLOW]
            and flow["bytes"] == len(data[FLOW]) and flow["translation"] == [0, 0, 0]
            and not flow["external"] and not flow["embedded"] and water["instances"] == 1
            and all(water[k] is False for k in ("collision", "navigation", "picking",
                                               "runtime_shader_verified")), "water policy")
    glb(data[FLOW], flow, set())


def check_manifest(city, payloads):
    raw = read(city / SUMS, PINS[SUMS])
    # Reconstruct canonical lines from independently verified payload hashes.
    # Never open a path from the manifest. Equal counts also rule out duplicates.
    expected = {f"{digest}  {name}\n".encode("ascii") for name, digest in payloads.items()}
    require(raw.count(b"\n") == len(expected) == CITY_FILES - 1
            and set(raw.splitlines(keepends=True)) == expected,
            "SHA256SUMS payload mismatch")


def render_files(city, files, digests, assembly, data):
    maps = data[MAPS]
    rows = data[REGISTER]["parts"]
    require(rows == data[PLACEMENT]["parts"], "placement rows")
    require(len(maps) == 37, "map count")
    payloads = {REVIEW: PINS[REVIEW], **digests}
    for key, entry in maps.items():
        require(re.fullmatch(r"[a-z0-9_-]+\.png", key)
                and entry["file"] == "maps/" + key, "unsafe map")
        path = "modules/maps/" + key
        read(city / path, entry["sha256"], entry["bytes"])
        payloads[path] = entry["sha256"]
    for row in rows:
        for tier in TIERS:
            payloads[f"modules/{tier}/{row['id']}.glb"] = row[tier]["sha256"]
    require(files == {*payloads, SUMS}, "city inventory mismatch")
    used = set()
    parts(city, assembly, rows, used)
    require(used == set(maps), "map URI closure")
    check_manifest(city, payloads)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("city", type=Path)
    args = parser.parse_args()
    try:
        check(args.city)
    except (OSError, ValueError, LookupError, TypeError, OverflowError,
            RecursionError, struct.error, AttributeError) as error:
        print(f"Offline integrity failed: {error}", file=sys.stderr)
        return 1
    print("Offline integrity OK: f09a4544, 191 paired rows, 37 maps, separate water, "
          "430 city files, pinned SHA256SUMS covers 429 payloads. "
          "Layout unresolved. Navigation overlay only, retained tree "
          "references older placement. Collision and runtime activation unverified. "
          "No gameplay approval.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

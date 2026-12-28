#!/usr/bin/env python3
"""Make a private close-bed overlay for a checked gardens release (NumPy).

python3 -B tools/optimize_garden_beds.py GARDENS NEW_DIRECTORY

The output is *only* changed GLBs, a replacement SHA256SUMS and a report outside
the overlay. Use with the stationary-bed runtime. Assemble a fresh release
using these files instead of their originals.
Never write through existing hard links. Run check_garden_layout.py with both
folders on the assembled release before sealing. No tracing or pin changes here.
"""

import argparse
from collections import Counter
import hashlib
import json
import os
from pathlib import Path
import struct
import tempfile

os.environ["OPENBLAS_NUM_THREADS"] = os.environ["OMP_NUM_THREADS"] = "1"
import numpy as np

import check_garden_layout as garden


WIDTHS = {"POSITION": 3, "NORMAL": 3, "TEXCOORD_0": 2, "TEXCOORD_1": 2,
          "COLOR_0": 4, "TANGENT": 4}
# Bevy MeshCompressionArgs in gardens/planting.rs. UV0 and positions keep f32.
PACKED = {"POSITION": 12, "NORMAL": 4, "TEXCOORD_0": 8, "TEXCOORD_1": 4,
          "COLOR_0": 8, "TANGENT": 4}
RING = 7
MAX_ERROR_M = 0.003


def require(condition, message):
    if not condition:
        raise ValueError(message)


def stone_faces():
    """The source writer's three strips around a stone, first halves then seconds."""
    edges = [(row + i, row + (i + 1) % RING)
             for row in range(0, 3 * RING, RING) for i in range(RING)]
    return np.array([(a, b, a + RING) for a, b in edges] +
                    [(b, b + RING, a + RING) for a, b in edges])


STONE = stone_faces()


def lighter_stones(attributes, faces):
    """Leave every leaf and both ground sheets alone, including their common rim.

    Match only isolated four-ring stones. The first ring repeats the very
    same apex seven times. Fuse it, removing seven empty triangles. On small
    stones also replace the upper two strips with one fan, keeping the outer
    ring and foot. Project each inner vertex onto its own apex-to-outer edge.
    The projected triangles subdivide that fan. By barycentric interpolation
    the largest vertex move bounds the surface distance in both directions.
    """
    uv = attributes["TEXCOORD_0"]
    spot = (uv == 0.5).all(axis=1)
    candidates = np.flatnonzero(spot[faces[:, 0]] & (faces[:, 1] == faces[:, 0] + 1)
                                & (faces[:, 2] == faces[:, 0] + RING))
    # Only the start of a run of consecutive edges can start a stone.
    starts = candidates[np.diff(candidates, prepend=-2) > 1]
    starts = starts[starts + len(STONE) <= len(faces)]
    rows = starts[:, None] + np.arange(len(STONE))
    first = faces[starts, 0].astype(np.int64)
    match = (faces[rows] == first[:, None, None] + STONE).all(axis=(1, 2))
    rows, first = rows[match], first[match]
    if not len(first):
        return faces, {}

    ids = first[:, None] + np.arange(4 * RING)
    uses = np.bincount(faces.ravel(), minlength=len(uv))
    isolated = (uses[ids] == np.bincount(STONE.ravel())).all(axis=1)
    match = isolated & spot[ids].all(axis=1)
    for values in attributes.values():
        match &= (values[ids[:, :RING]] == values[first, None]).all(axis=(1, 2))
    rows, ids = rows[match], ids[match]
    points = attributes["POSITION"][ids].astype(np.float64)
    top = points[:, :1]
    ray = points[:, 2 * RING:3 * RING] - top
    middle = points[:, RING:2 * RING] - top
    along = np.sum(middle * ray, axis=2) / np.maximum(np.sum(ray * ray, axis=2), 1e-20)
    error = np.linalg.norm(middle - along[:, :, None] * ray, axis=2).max(axis=1)
    small = ((along > 0) & (along < 1)).all(axis=1) & (error <= MAX_ERROR_M)

    keep = np.ones(len(faces), dtype=bool)
    result = faces.copy()
    keep[rows[:, :RING]] = False
    result[rows[:, 3 * RING:4 * RING], 0] = ids[:, :1]
    keep[rows[small, RING:2 * RING]] = False
    keep[rows[small, 3 * RING:4 * RING]] = False
    result[rows[small, 4 * RING:5 * RING], 0] = ids[small, :1]
    return result[keep], dict(stones=len(ids), lighter=int(small.sum()),
                              max_error_m=float(error[small].max(initial=0)))


def unpack(data):
    """Read the specific garden writer's one tightly packed primitive, fail closed."""
    doc = garden.glb_json(data)
    end = 20 + struct.unpack_from("<I", data, 12)[0]
    require(struct.unpack_from("<II", data, 4) == (2, len(data))
            and struct.unpack_from("<I4s", data, end) == (len(data) - end - 8, b"BIN\0"),
            "invalid GLB length or binary chunk")
    body = memoryview(data)[end + 8:]
    require(doc["asset"]["version"] == "2.0" and doc["buffers"] == [{"byteLength": len(body)}]
            and len(doc["meshes"]) == len(doc["materials"]) == 1
            and not any(k in doc for k in ("skins", "animations", "extensionsUsed", "extensionsRequired")),
            "unsupported sheet")
    primitive, = doc["meshes"][0]["primitives"]
    require(primitive.get("mode", 4) == 4 and primitive["material"] == 0
            and set(primitive) <= {"attributes", "indices", "material", "mode", "extras"},
            "expected one triangle list")
    attrs = primitive["attributes"]
    accessors = doc["accessors"]
    require({"POSITION", "NORMAL", "TEXCOORD_0"} <= set(attrs) <= set(WIDTHS)
            and sorted([*attrs.values(), primitive["indices"]]) == list(range(len(accessors)))
            and sorted(a["bufferView"] for a in accessors) == list(range(len(doc["bufferViews"]))),
            "unexpected attributes or shared views")
    require(all("uri" in image and "bufferView" not in image for image in doc.get("images", [])),
            "expected external maps")

    def read(index, width, component):
        a = accessors[index]
        view = doc["bufferViews"][a["bufferView"]]
        size = a["count"] * width * 4
        offset = view.get("byteOffset", 0)
        require(a["componentType"] == component and a["count"] > 0
                and a["type"] == ("SCALAR" if width == 1 else f"VEC{width}")
                and not (a.get("byteOffset") or a.get("normalized") or "sparse" in a)
                and view["buffer"] == 0 and not view.get("byteStride")
                and view["byteLength"] == size and offset >= 0 and offset % 4 == 0
                and offset + size <= len(body), f"bad accessor {index}")
        dtype = "<f4" if component == 5126 else "<u4"
        return np.frombuffer(body, dtype, a["count"] * width, offset).reshape(-1, width)

    arrays = {key: read(index, WIDTHS[key], 5126) for key, index in attrs.items()}
    faces = read(primitive["indices"], 1, 5125).reshape(-1, 3)
    count = len(arrays["POSITION"])
    require(all(len(a) == count and np.isfinite(a).all() for a in arrays.values())
            and faces.max() < count, "invalid vertex or index")
    return doc, arrays, faces


def pack(doc, arrays, faces):
    """Replace only the tightly packed arrays. Recompute bounds from kept values."""
    primitive = doc["meshes"][0]["primitives"][0]
    doc["accessors"], doc["bufferViews"] = [], []
    body = bytearray()

    def append(values, kind, component):
        index = len(doc["accessors"])
        doc["accessors"].append(dict(bufferView=index, componentType=component, type=kind,
                                     count=len(values), min=values.min(axis=0).tolist(),
                                     max=values.max(axis=0).tolist()))
        doc["bufferViews"].append(dict(buffer=0, byteOffset=len(body), byteLength=values.nbytes))
        body.extend(values.tobytes())
        return index

    primitive["attributes"] = {key: append(a, f"VEC{WIDTHS[key]}", 5126) for key, a in arrays.items()}
    primitive["indices"] = append(faces.reshape(-1, 1), "SCALAR", 5125)
    doc["buffers"][0]["byteLength"] = len(body)
    text = json.dumps(doc, separators=(",", ":"), allow_nan=False).encode()
    text += b" " * (-len(text) % 4)
    header = struct.pack("<4sIII4s", b"glTF", 2, 28 + len(text) + len(body), len(text), b"JSON")
    return header + text + struct.pack("<I4s", len(body), b"BIN\0") + body


def counts(arrays, faces, size, packed=False):
    n = len(arrays["POSITION"])
    stride = sum(PACKED[k] if packed else 4 * WIDTHS[k] for k in arrays)
    return dict(files=1, vertices=n, triangles=len(faces), indices=faces.size,
                vertex_bytes=n * stride, index_bytes=faces.size * (2 if packed and n <= 65535 else 4),
                glb_bytes=size)


def convert(doc, arrays, faces, earth):
    require(set(arrays) == set(WIDTHS) and not arrays["TEXCOORD_1"].any(),
            "expected a textured, stationary close sheet")
    require(np.max(np.abs(arrays["COLOR_0"])) <= 65504, "colour exceeds half precision")
    material = doc["materials"][0]
    pbr = material["pbrMetallicRoughness"]
    require("baseColorTexture" in pbr, "expected a textured bed")
    for group in (material, pbr):
        for key, texture in group.items():
            if key.endswith("Texture"):
                require(texture.get("texCoord", 0) == 0
                        and 0 <= texture["index"] < len(doc["textures"])
                        and 0 <= doc["textures"][texture["index"]]["source"] < len(doc["images"]),
                        "bad texture index or secondary UV in use")
    new_faces, stats = lighter_stones(arrays, faces) if earth else (faces, {})
    used = np.zeros(len(arrays["POSITION"]), dtype=bool)
    used[new_faces] = True
    kept = {key: a[used] for key, a in arrays.items()}
    del kept["TEXCOORD_1"]
    doc["meshes"][0]["primitives"][0].setdefault("extras", {})["stationaryBed"] = True
    if np.all(kept["COLOR_0"] == 1):
        del kept["COLOR_0"]
    indices = (np.cumsum(used, dtype="<u4") - 1)[new_faces]
    output = pack(doc, kept, indices)
    written, checked, triangles = unpack(output)
    require(written == doc and checked.keys() == kept.keys() and np.array_equal(indices, triangles)
            and all(np.array_equal(kept[k], checked[k]) for k in kept), "round trip failed")
    # Undo the vertex renumbering and compare the entire ordered ground triangle
    # stream, including every border edge. Only litter samples a single texel.
    spot = (arrays["TEXCOORD_0"] == 0.5).all(axis=1)
    ground = faces[~spot[faces].all(axis=1)]
    restored = np.flatnonzero(used)[triangles]
    require(np.array_equal(ground, restored[~spot[restored].all(axis=1)]), "ground changed")
    stats["ground_triangles"] = len(ground)
    return output, counts(checked, triangles, len(output), True), stats


def checked_bytes(root, sums, name):
    path = root / name
    require(path.is_file() and not path.is_symlink() and path.resolve().is_relative_to(root),
            f"{name}: missing or outside gardens")
    data = path.read_bytes()
    require(hashlib.sha256(data).hexdigest() == sums.get(name), f"{name}: SHA256 mismatch")
    return data


def write_overlay(root, destination):
    problems = []
    sums = garden.read_sums(root, problems)
    require(not problems, "; ".join(problems))
    layout = garden.strict_json(checked_bytes(root, sums, garden.LAYOUT).decode())
    require(layout["format"] == 1 and layout["tiers"] == ["close", *garden.TIERS]
            and "shadows" not in layout, "expected untraced format 1 with close beds")
    beds = sorted(name for name, tiers in layout["species"].items()
                  if name.startswith(("bed-earth-", "bed-moss-")) and "close" in tiers)
    require(beds and all(garden.SPECIES_NAME.fullmatch(name) for name in beds),
            "missing or invalid close bed names")
    expected = {f"species/close/{name}.glb" for name in beds}
    require(expected == {p for p in sums if p.startswith(("species/close/bed-earth-",
                                                         "species/close/bed-moss-"))},
            "bed files disagree with layout")
    del layout
    overlay = destination / "gardens"
    (overlay / "species/close").mkdir(parents=True)
    records, maps = {}, {}
    before, after, loader_only = {}, {}, {}
    for tier in ("close", *garden.TIERS):
        for name in beds:
            path = f"species/{tier}/{name}.glb"
            kind = name.split("-")[1]
            key = f"{tier}-{kind}"
            data = checked_bytes(root, sums, path)
            doc, arrays, faces = unpack(data)
            garden.check_uris(path, garden.named_uris(doc), sums, problems)
            require(not problems, "; ".join(problems))
            old = counts(arrays, faces, len(data))
            record = {"source": sums[path], "before": old}
            if tier == "close":
                for uri in garden.named_uris(doc):
                    image = f"species/close/{uri}"
                    if image not in maps:
                        maps[image] = dict(bytes=len(checked_bytes(root, sums, image)), sha256=sums[image])
                loader = counts(arrays, faces, len(data), True)
                output, new, stats = convert(doc, arrays, faces, kind == "earth")
                target = overlay / path
                target.write_bytes(output)
                digest = hashlib.sha256(output).hexdigest()
                require(garden.sha256_of(target) == digest, f"{path}: write failed")
                sums[path] = digest
                garden.check_glb(overlay, path, sums, problems)
                require(not problems, "; ".join(problems))
                record.update(output=digest, **stats)
                del output
            else:
                loader = new = old
            for totals, row in ((before, old), (after, new), (loader_only, loader)):
                totals.setdefault(key, Counter()).update(row)
            records[path] = dict(record, after=new)
    (overlay / garden.SUMS).write_text("".join(f"{sums[k]}  {k}\n" for k in sorted(sums)))
    report = dict(source_sums=garden.sha256_of(root / garden.SUMS),
                  output_sums=garden.sha256_of(overlay / garden.SUMS), maps=maps,
                  before=before, loader_only=loader_only, after=after, files=records)
    (destination / "report.json").write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    return report


def optimize(root, destination):
    root, destination = root.resolve(), destination.absolute()
    require(not destination.exists() and not destination.is_symlink()
            and not destination.resolve().is_relative_to(root), "need a fresh directory outside gardens")
    with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
        result = write_overlay(root, Path(temp))
        Path(temp).rename(destination)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("gardens", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        optimize(args.gardens, args.output)
    except (OSError, ValueError, KeyError, TypeError, IndexError, AttributeError, struct.error) as error:
        parser.error(str(error))
    print(args.output / "report.json")

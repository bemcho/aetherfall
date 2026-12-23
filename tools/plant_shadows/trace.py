#!/usr/bin/env python3
"""How far does each plant's shadow go? Traced through the city's own triangles.

Run: python3 -B tools/plant_shadows/trace.py CITY_RELEASE --out FILE

CITY_RELEASE holds city/ and gardens/. FILE gets a copy of gardens/garden-layout.json with
`shadows` and each plant's `shadow_m` (the schema is in tools/check_garden_layout.py). The release
itself is never written. Needs NumPy and a C compiler with OpenMP (`cc`, or $CC); trace.c is
compiled on each run, and OMP_NUM_THREADS bounds its threads.

A plant's shadow_m is the distance along the sun's ray, from the middle of the plant's box, to the
farthest place its shadow reaches, and some room:
- The plant is points through its box, as wide as the breeze can carry it.
- A point from which the city itself keeps the sun does not count: the plant adds no shadow there.
- A plant with no point in the sun gets the size of its box.
- A plant with a point whose shadow meets nothing gets no length: the game follows it to the keel.
- So does a mesh too wide for the points to stand for it: the sheets of soil and moss.
- The points are a sample. A shadow that slips between them past a gap or an edge can go farther.

What stops the sun is what the game draws of the city with the gardens on, but for glass and other
see-through surfaces, the steam's cards and the turning parts, which are elsewhere a moment later.
Plants and people stop nothing, so a shadow is followed down to the ground they stand on.

Any fault in what is read stops the tool with one message, and nothing is written.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import re
import struct
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import NamedTuple

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from check_garden_layout import LAYOUT, REGISTER, SUBTRACTIONS, glb_json, sha256_of  # noqa: E402

TURNING = HERE.parents[1] / "data" / "home" / "turning.ron"
# The sun Home spawns (crates/aetherfall/src/home/mod.rs). Under another sun the game does not use
# the lengths.
TO_SUN = np.array([-3.0, 5.0, 2.0]) / math.sqrt(38.0)
FARTHEST_M = 400.0
ROOM_M = 1.5
# A box wider than this from its middle is no plant that the points can stand for. The widest
# plant of release r8b is under 26 m, the narrowest sheet of soil over 60 m.
WIDEST_SAMPLED_M = 30.0
# The breeze carries a plant's points this share of its height aside.
SWAY_SHARE = 0.35
# (share of the width, points round the ring), and the shares of the height.
RINGS = ((0.0, 1), (0.35, 6), (0.7, 10), (1.0, 16))
LEVELS = (0.02, 0.2, 0.4, 0.6, 0.8, 1.0)
# The tier whose box stands for the plant; the tiers differ by less than the room.
TIER = "detail"
# What a node is named that the game always hides, and a mesh that it draws only from afar.
HIDDEN_NODE = "wisp"
FAR_MESHES = ("-middle", "-far")
INDEX_AND_FLOAT_KINDS = {5121: "u1", 5123: "<u2", 5125: "<u4", 5126: "<f4"}
WIDTHS = {"SCALAR": 1, "VEC3": 3}
TRIANGLES_MODE = 4


class TraceError(Exception):
    """What stops the tool."""


class Boxes(NamedTuple):
    """The plants' boxes, one row for each plant, in metres from the city deck."""

    middle: np.ndarray
    half_width: np.ndarray
    height: np.ndarray


def read_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def read_glb(path: Path) -> tuple[dict, bytes]:
    """The document and the binary chunk of a GLB."""
    data = path.read_bytes()
    document = glb_json(data)
    (json_length,) = struct.unpack_from("<I", data, 12)
    return document, data[28 + json_length:]


def accessor(document: dict, binary: bytes, index: int) -> np.ndarray:
    info = document["accessors"][index]
    if "sparse" in info:
        raise TraceError("a sparse accessor is not read")
    view = document["bufferViews"][info["bufferView"]]
    kind = np.dtype(INDEX_AND_FLOAT_KINDS[info["componentType"]])
    width, count = WIDTHS[info["type"]], info["count"]
    element = kind.itemsize * width
    stride = view.get("byteStride", element)
    start = view.get("byteOffset", 0) + info.get("byteOffset", 0)
    raw = np.frombuffer(binary, "u1", stride * (count - 1) + element, start)
    rows = np.lib.stride_tricks.as_strided(raw, (count, element), (stride, 1))
    return np.frombuffer(rows.tobytes(), kind).reshape(count, width)


def node_matrix(node: dict) -> np.ndarray:
    if "matrix" in node:
        return np.array(node["matrix"], float).reshape(4, 4).T
    x, y, z, w = node.get("rotation", (0.0, 0.0, 0.0, 1.0))
    turn = np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ])
    matrix = np.eye(4)
    matrix[:3, :3] = turn * np.array(node.get("scale", (1.0, 1.0, 1.0)))
    matrix[:3, 3] = node.get("translation", (0.0, 0.0, 0.0))
    return matrix


def stops_the_sun(document: dict, mesh: dict, primitive: dict) -> bool:
    material = document["materials"][primitive["material"]] if "material" in primitive else {}
    see_through = (material.get("alphaMode", "OPAQUE") != "OPAQUE"
                   or "glass" in material.get("name", "").lower())
    drawn_only_afar = any(mark in mesh.get("name", "") for mark in FAR_MESHES)
    return not (see_through or drawn_only_afar)


def primitive_triangles(document: dict, binary: bytes, primitive: dict,
                        world: np.ndarray) -> np.ndarray:
    if primitive.get("mode", TRIANGLES_MODE) != TRIANGLES_MODE:
        raise TraceError("a primitive is not a list of triangles")
    points = accessor(document, binary, primitive["attributes"]["POSITION"]).astype(float)
    points = points @ world[:3, :3].T + world[:3, 3]
    if "indices" in primitive:
        points = points[accessor(document, binary, primitive["indices"]).reshape(-1).astype(int)]
    return points.reshape(-1, 3, 3).astype("f4")


def model_triangles(path: Path, place: np.ndarray, turning: set[str]):
    """The triangles of a module's model that stop the sun, one array for each primitive."""
    document, binary = read_glb(path)
    scene = document["scenes"][document.get("scene", 0)]
    pending = [(index, place) for index in scene["nodes"]]
    while pending:
        index, parent = pending.pop()
        node = document["nodes"][index]
        name = node.get("name", "")
        if HIDDEN_NODE in name.lower() or name in turning:
            continue
        world = parent @ node_matrix(node)
        pending += [(child, world) for child in node.get("children", ())]
        if "mesh" not in node:
            continue
        mesh = document["meshes"][node["mesh"]]
        for primitive in mesh["primitives"]:
            if stops_the_sun(document, mesh, primitive):
                yield primitive_triangles(document, binary, primitive, world)


def turning_nodes() -> set[str]:
    return set(re.findall(r'node:\s*"([^"]+)"', TURNING.read_text(encoding="utf-8")))


def city_triangles(release: Path) -> np.ndarray:
    """Every triangle that stops the sun, as the game draws the city with the gardens on."""
    gardens = release / "gardens"
    register = release / "city" / REGISTER
    plan = {entry["module"]: entry for entry in read_json(gardens / SUBTRACTIONS)[TIER]}
    turning = turning_nodes()
    found = []
    for part in read_json(register)["parts"]:
        change = plan.get(part["id"], {})
        if change.get("action") == "omit":
            continue
        if change.get("action") == "replace":
            path = gardens / change["replacement"]
        else:
            path = register.parent / part[TIER]["file"]
        place = np.eye(4)
        place[:3, 3] = part["translation"]
        found += model_triangles(path, place, turning)
    if not found:
        raise TraceError("the city has nothing that stops the sun")
    return np.concatenate(found)


def plant_boxes(layout: dict) -> Boxes:
    """Each plant's box as the game has it: from its species' mesh bounds and its own scale, so
    that a plant which hangs from its place has its box below it."""
    middles, half_widths, heights = [], [], []
    for plant in layout["plants"]:
        bounds = layout["species"][plant["species"]][TIER]
        horizontal, vertical = plant["scale"][TIER]
        height = bounds["height"] * vertical
        bottom = plant["elevation"][TIER] + bounds["base"] * vertical
        middles.append((plant["east"], bottom + height / 2, plant["south"]))
        half_widths.append(bounds["radius"] * horizontal + SWAY_SHARE * height)
        heights.append(height)
    return Boxes(np.array(middles), np.array(half_widths), np.array(heights))


def sample_offsets():
    """Points through a box of half width one and height one, from its middle."""
    for share, count in RINGS:
        for step in range(count):
            angle = 2 * math.pi * (step + 0.5 * share) / count
            for level in LEVELS:
                yield share * math.cos(angle), level - 0.5, share * math.sin(angle)


def sample_points(boxes: Boxes) -> np.ndarray:
    """The points of every plant: an array of plants by points by three."""
    size = np.stack([boxes.half_width, boxes.height, boxes.half_width], axis=1)
    offsets = np.array(list(sample_offsets()))
    return boxes.middle[:, None, :] + offsets[None, :, :] * size[:, None, :]


def compile_tracer(folder: Path) -> Path:
    program = folder / "trace"
    compiler = os.environ.get("CC", "cc")
    subprocess.run([compiler, "-O3", "-fopenmp", "-o", program, HERE / "trace.c", "-lm"],
                   check=True)
    return program


def trace(triangles: np.ndarray, points: np.ndarray) -> np.ndarray:
    """For each point: -1 where the city keeps the sun from it, else how far its shadow goes."""
    with tempfile.TemporaryDirectory(prefix="plant-shadows-") as temporary:
        folder = Path(temporary)
        soup, rays, out = folder / "soup.bin", folder / "rays.bin", folder / "out.bin"
        with soup.open("wb") as file:
            file.write(np.int64(len(triangles)).tobytes())
            triangles.tofile(file)
        points.astype("f4").tofile(rays)
        program = compile_tracer(folder)
        sun = (str(float(part)) for part in TO_SUN)
        subprocess.run([program, soup, rays, out, *sun, str(FARTHEST_M)], check=True)
        return np.fromfile(out, "f4").reshape(points.shape[:2])


def shadow_lengths(boxes: Boxes, points: np.ndarray, found: np.ndarray) -> list[float | None]:
    """Each plant's shadow_m, rounded up to a tenth of a metre; None where it is not known."""
    # How far a point already lies down the sun's ray from the middle of its plant's box.
    ahead = (boxes.middle[:, None, :] - points) @ TO_SUN
    in_the_sun = found >= 0
    unknown = (found >= FARTHEST_M).any(axis=1) | (boxes.half_width > WIDEST_SAMPLED_M)
    farthest = np.where(in_the_sun, found + ahead, -np.inf).max(axis=1)
    box_size = np.sqrt(2 * (2 * boxes.half_width) ** 2 + boxes.height ** 2)
    lengths = np.where(in_the_sun.any(axis=1), np.maximum(farthest, 0.0) + ROOM_M, box_size)
    return [None if no_length else math.ceil(length * 10) / 10
            for length, no_length in zip(lengths.tolist(), unknown.tolist())]


def with_lengths(layout: dict, city: str, lengths: list[float | None]) -> dict:
    plants = []
    for plant, length in zip(layout["plants"], lengths):
        plant = {key: value for key, value in plant.items() if key != "shadow_m"}
        if length is not None:
            plant["shadow_m"] = length
        plants.append(plant)
    return {**layout, "plants": plants, "shadows": {"city": city, "to_sun": TO_SUN.tolist()}}


def trace_release(release: Path, out: Path) -> str:
    """Writes the layout with its shadow lengths to `out`; returns what was found."""
    if out.resolve().is_relative_to(release.resolve()):
        raise TraceError(f"{out} is inside the release, which is never written")
    layout = read_json(release / "gardens" / LAYOUT)
    city = sha256_of(release / "city" / REGISTER)
    if layout["city"] != city:
        raise TraceError(f"the gardens fit the city with register {layout['city']}, not {city}")
    boxes = plant_boxes(layout)
    points = sample_points(boxes)
    found = trace(city_triangles(release), points)
    lengths = shadow_lengths(boxes, points, found)
    known = [length for length in lengths if length is not None]
    if not known:
        raise TraceError("no plant has a shadow that ends, so there is nothing to write")
    out.write_text(json.dumps(with_lengths(layout, city, lengths), allow_nan=False,
                              separators=(",", ":")), encoding="utf-8")
    shaded = sum(length is not None and not (of_plant >= 0).any()
                 for length, of_plant in zip(lengths, found))
    halves = np.percentile(known, (50, 90, 100))
    return (f"{len(lengths)} plants: {len(known)} with a length (half within {halves[0]:.1f} m, "
            f"nine in ten within {halves[1]:.1f} m, all within {halves[2]:.1f} m), "
            f"{len(lengths) - len(known)} followed to the keel, {shaded} wholly in the city's shadow")


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Trace how far each plant's shadow goes.")
    parser.add_argument("release", type=Path, metavar="CITY_RELEASE")
    parser.add_argument("--out", type=Path, required=True, metavar="FILE")
    arguments = parser.parse_args(argv)
    try:
        print(trace_release(arguments.release, arguments.out))
    except (TraceError, OSError, ValueError, KeyError, IndexError,
            subprocess.CalledProcessError) as error:
        print(f"trace: {type(error).__name__}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

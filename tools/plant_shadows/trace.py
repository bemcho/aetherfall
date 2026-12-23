#!/usr/bin/env python3
"""How far does each plant's shadow go? Traced through the city's own triangles.

Run: python3 -B tools/plant_shadows/trace.py CITY_RELEASE --out FILE

CITY_RELEASE holds city/ and gardens/. FILE gets a copy of gardens/garden-layout.json with
`shadows` and each plant's `shadow_m` (the schema is in tools/check_garden_layout.py). The release
itself is never written. `shadows` names what the lengths were traced from, so that the release
check refuses them after a change there. Each city part must be the file the city's register
names, and each replacement the file of gardens/SHA256SUMS.

Needs NumPy and a C compiler with OpenMP (`cc`, or $CC); trace.c is compiled on each run, and
OMP_NUM_THREADS bounds its threads. A whole release is some 1,400 million rays: over ten minutes
on 4 threads, under 5 GB of memory. Which part it is at goes to standard error.

A plant's shadow_m is the distance along the sun's ray, from the middle of the plant's box, to the
farthest place its shadow reaches, and some room:
- The box is round: upright, as wide as the breeze can carry the plant, and as high as the plant.
- One ray stands for each line of sun through that box, the lines on an even grid. Where a line
  enters the box from above, either the city keeps the sun from there, and then nothing on the line
  below is lit, or the first thing the ray hits ends the shadow. So a ray is exact for its line.
- The lines are traced 5 cm apart and again 2.5 cm apart. A plant is settled if the finer grid
  makes its shadow longer by no more than half the room; it gets the finer length.
- A plant with no line in the sun gets the size of its box.
- A plant gets no length, and the game follows its shadow to the keel, if it is not settled, if a
  line of it meets nothing, or if it is too wide to be a plant: the sheets of soil and moss.

Not proven: what passes between the lines. A strip of sun thinner than the finer grid, past a gap
or an edge, can let a shadow go farther than its length, even where the two grids agree.

What stops the sun is what the game draws of the city with the gardens on, a one-sided surface only
where its front is to the sun. Let through are the steam's cards, the turning parts, which are
elsewhere a moment later, see-through surfaces and every material with "glass" in its name. Some
of those are opaque, such as amber glass, and do cast in the game: a length only comes out longer
for it. Plants and people stop nothing, so a shadow is followed down to the ground they stand on.

Any fault in what is read stops the tool with one message, and nothing is written.
"""

from __future__ import annotations

import argparse
import functools
import hashlib
import json
import math
import os
import re
import struct
import subprocess
import sys
import tempfile
from collections.abc import Callable
from pathlib import Path
from typing import NamedTuple

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from check_garden_layout import (LAYOUT, REGISTER, SUBTRACTIONS, SUMS, TURNING,  # noqa: E402
                                 gardens_digest, glb_json, inside, read_sums, sha256_of,
                                 without_length)

# The sun Home spawns (crates/aetherfall/src/home/mod.rs). Under another sun the game does not use
# the lengths.
TO_SUN = np.array([-3.0, 5.0, 2.0]) / math.sqrt(38.0)
# How far east and south a line of sun goes for each metre it rises.
SUN_ASIDE = TO_SUN[[0, 2]] / TO_SUN[1]
FARTHEST_M = 400.0
ROOM_M = 1.5
# A box wider than this from its middle is no plant. The widest plant of release r8b is under
# 26 m, the narrowest sheet of soil over 60 m.
WIDEST_SAMPLED_M = 30.0
# The breeze carries a plant this share of its height aside. It is what the plants reach today, not
# the shader's cap (SWAY_SHARE, 0.51, in gardens/wind.rs): with BREEZE 1 and no contact with
# walkers the largest drift is 0.322 of the height. A BREEZE above 1.08, a stronger gust in
# assets/shaders/garden_motion.wesl or walker contact (CONTACT_GAIN) would make the lengths short:
# look at this number again then, and trace the shadows again.
SWAY_SHARE = 0.35
# The distances between the lines of sun of the two grids, and how much longer the finer one may
# make a plant's shadow for the plant to be settled.
COARSE_SPACING_M, FINE_SPACING_M = 0.05, 0.025
SETTLED_M = ROOM_M / 2
# About how many lines are traced at once: it bounds the memory.
LINES_IN_A_PART = 30_000_000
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


# Takes points and says, for each, -1 where the city keeps the sun from it, else how far its shadow
# goes.
Tracer = Callable[[np.ndarray], np.ndarray]


class Boxes(NamedTuple):
    """The plants' boxes, one row for each plant, in metres from the city deck."""

    middle: np.ndarray
    half_width: np.ndarray
    height: np.ndarray


def read_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def read_verified(path: Path, sha256: str, named_in: str) -> bytes:
    """The bytes of a file, if they are those whose digest `named_in` gives."""
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != sha256:
        raise TraceError(f"{path} is not the file that {named_in} names")
    return data


def split_glb(data: bytes) -> tuple[dict, bytes]:
    """The document and the binary chunk of a GLB."""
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


def material_of(document: dict, primitive: dict) -> dict:
    return document["materials"][primitive["material"]] if "material" in primitive else {}


def stops_the_sun(document: dict, mesh: dict, primitive: dict) -> bool:
    material = material_of(document, primitive)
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


def facing_the_sun(triangles: np.ndarray) -> np.ndarray:
    """Those whose front the sun shines on. The game draws a one-sided surface from its front
    only, into the sun's maps too, so one that has its back to the sun lets the light through."""
    first, second = triangles[:, 1] - triangles[:, 0], triangles[:, 2] - triangles[:, 0]
    return triangles[np.cross(first, second) @ TO_SUN > 0]


def model_triangles(model: bytes, place: np.ndarray, turning: set[str]):
    """The triangles of a module's model that stop the sun, one array for each primitive."""
    document, binary = split_glb(model)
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
            if not stops_the_sun(document, mesh, primitive):
                continue
            triangles = primitive_triangles(document, binary, primitive, world)
            two_sided = material_of(document, primitive).get("doubleSided", False)
            yield triangles if two_sided else facing_the_sun(triangles)


def turning_nodes() -> set[str]:
    return set(re.findall(r'node:\s*"([^"]+)"', TURNING.read_text(encoding="utf-8")))


def drawn_model(release: Path, part: dict, change: dict, sums: dict[str, str]) -> bytes:
    """The model the game draws for a module of the city: its own, or the gardens' replacement."""
    if change.get("action") != "replace":
        register = release / "city" / REGISTER
        return read_verified(register.parent / part[TIER]["file"], part[TIER]["sha256"],
                             "the city's register")
    name = inside(change["replacement"])
    if name not in sums:
        raise TraceError(f"the replacement {change['replacement']} is not listed in {SUMS}")
    return read_verified(release / "gardens" / name, sums[name], SUMS)


def read_pins(gardens: Path) -> dict[str, str]:
    problems: list[str] = []
    sums = read_sums(gardens, problems)
    if problems:
        raise TraceError("; ".join(problems))
    return sums


def city_triangles(release: Path, sums: dict[str, str]) -> np.ndarray:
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
        place = np.eye(4)
        place[:3, 3] = part["translation"]
        found += model_triangles(drawn_model(release, part, change, sums), place, turning)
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


def sun_lines(boxes: Boxes, plant: int, spacing: float) -> np.ndarray:
    """Where the lines of sun through a plant's round box enter it from above, one row each.

    The lines are those of an even grid, `spacing` apart where they are level with the box's
    middle. The line through the middle itself is always among them."""
    radius, half_height = boxes.half_width[plant], boxes.height[plant] / 2
    reach_of_the_grid = radius + np.abs(SUN_ASIDE) * half_height
    steps = [np.arange(-count, count + 1) * spacing
             for count in np.ceil(reach_of_the_grid / spacing)]
    at_middle = np.stack(np.meshgrid(*steps, indexing="ij"), axis=-1).reshape(-1, 2)
    # A line is inside the round of the box between the two heights t, from the box's middle, with
    # square * t * t + 2 * half_linear * t + rest = 0.
    square = SUN_ASIDE @ SUN_ASIDE
    half_linear = at_middle @ SUN_ASIDE
    under_the_root = half_linear ** 2 - square * ((at_middle ** 2).sum(axis=1) - radius ** 2)
    round_it = under_the_root >= 0
    at_middle, half_linear = at_middle[round_it], half_linear[round_it]
    root = np.sqrt(under_the_root[round_it])
    lowest, highest = (-half_linear - root) / square, (-half_linear + root) / square
    through = (lowest <= half_height) & (highest >= -half_height)
    entry = np.minimum(highest[through], half_height)
    east_south = at_middle[through] + entry[:, None] * SUN_ASIDE
    return boxes.middle[plant] + np.stack([east_south[:, 0], entry, east_south[:, 1]], axis=1)


def compile_tracer(folder: Path) -> Path:
    program = folder / "trace"
    compiler = os.environ.get("CC", "cc")
    subprocess.run([compiler, "-O3", "-fopenmp", "-o", program, HERE / "trace.c", "-lm"],
                   check=True)
    return program


def write_soup(path: Path, triangles: np.ndarray) -> None:
    with path.open("wb") as file:
        file.write(np.int64(len(triangles)).tobytes())
        triangles.tofile(file)


def trace(program: Path, soup: Path, points: np.ndarray) -> np.ndarray:
    """A Tracer, once the program and the city's triangles are given."""
    rays, out = soup.with_name("rays.bin"), soup.with_name("out.bin")
    points.astype("f4").tofile(rays)
    sun = (str(float(part)) for part in TO_SUN)
    subprocess.run([program, soup, rays, out, *sun, str(FARTHEST_M)], check=True)
    return np.fromfile(out, "f4")


def parts(boxes: Boxes, plants: np.ndarray, spacing: float) -> list[np.ndarray]:
    """The plants in runs of about LINES_IN_A_PART lines each."""
    sides = 2 * (boxes.half_width[plants, None]
                 + np.abs(SUN_ASIDE) * boxes.height[plants, None] / 2)
    lines_at_most = (sides / spacing).prod(axis=1)
    part_of = np.cumsum(lines_at_most) // LINES_IN_A_PART
    return [plants[part_of == part] for part in np.unique(part_of)]


def reaches_of_a_part(boxes: Boxes, plants: np.ndarray, spacing: float, trace_points: Tracer) -> np.ndarray:
    """For each plant, how far along the sun's ray from the middle of its box its shadow is seen:
    -inf where the city keeps the sun from all of it, inf where a line of it meets nothing."""
    lines = [sun_lines(boxes, plant, spacing) for plant in plants]
    counts = np.array([len(of_plant) for of_plant in lines])
    points = np.concatenate(lines)
    del lines
    found = trace_points(points)
    # How far each point already lies down the sun's ray from the middle of its plant's box.
    ahead = np.repeat(boxes.middle[plants] @ TO_SUN, counts) - points @ TO_SUN
    reach = found + ahead
    reach[found >= FARTHEST_M] = np.inf
    reach[found < 0] = -np.inf
    return np.maximum.reduceat(reach, np.cumsum(counts) - counts)


def reaches(boxes: Boxes, spacing: float, trace_points: Tracer) -> np.ndarray:
    """As reaches_of_a_part, for every plant, part by part; NaN for one too wide to be traced."""
    reach = np.full(len(boxes.height), np.nan)
    runs = parts(boxes, np.flatnonzero(boxes.half_width <= WIDEST_SAMPLED_M), spacing)
    for number, plants in enumerate(runs, 1):
        print(f"trace: {spacing * 100:g} cm grid, part {number} of {len(runs)}",
              file=sys.stderr, flush=True)
        reach[plants] = reaches_of_a_part(boxes, plants, spacing, trace_points)
    return reach


def both_reaches(release: Path, sums: dict[str, str],
                 boxes: Boxes) -> tuple[np.ndarray, np.ndarray]:
    """Every plant's reach through the city of the release, by the coarse grid and the fine."""
    with tempfile.TemporaryDirectory(prefix="plant-shadows-") as temporary:
        soup = Path(temporary) / "soup.bin"
        write_soup(soup, city_triangles(release, sums))
        trace_points = functools.partial(trace, compile_tracer(soup.parent), soup)
        return (reaches(boxes, COARSE_SPACING_M, trace_points),
                reaches(boxes, FINE_SPACING_M, trace_points))


def unsettled(coarse: np.ndarray, fine: np.ndarray) -> np.ndarray:
    """Which plants the finer grid gives a clearly longer shadow."""
    return fine > np.maximum(coarse, 0.0) + SETTLED_M


def shadow_lengths(boxes: Boxes, coarse: np.ndarray, fine: np.ndarray) -> list[float | None]:
    """Each plant's shadow_m, rounded up to a tenth of a metre; None where it is not known."""
    # A plant that was not traced has NaN, which is not below infinity.
    known = (fine < np.inf) & ~unsettled(coarse, fine)
    box_size = np.sqrt(2 * (2 * boxes.half_width) ** 2 + boxes.height ** 2)
    lengths = np.where(np.isneginf(fine), box_size, np.maximum(fine, 0.0) + ROOM_M)
    return [math.ceil(length * 10) / 10 if is_known else None
            for length, is_known in zip(lengths.tolist(), known.tolist())]


def with_lengths(layout: dict, shadows: dict, lengths: list[float | None]) -> dict:
    plants = []
    for plant, length in zip(layout["plants"], lengths):
        plant = without_length(plant)
        if length is not None:
            plant["shadow_m"] = length
        plants.append(plant)
    return {**layout, "plants": plants, "shadows": shadows}


def summary_of(lengths: list[float | None], coarse: np.ndarray, fine: np.ndarray) -> str:
    """What the trace found, for whoever ran it."""
    known = [length for length in lengths if length is not None]
    halves = np.percentile(known, (50, 90, 100))
    return (f"{len(lengths)} plants: {len(known)} with a length (half within {halves[0]:.1f} m, "
            f"nine in ten within {halves[1]:.1f} m, all within {halves[2]:.1f} m), "
            f"{len(lengths) - len(known)} followed to the keel "
            f"({unsettled(coarse, fine).sum()} of them as the two grids disagree), "
            f"{np.isneginf(fine).sum()} wholly in the city's shadow")


def trace_release(release: Path, out: Path) -> str:
    """Writes the layout with its shadow lengths to `out`; returns what was found."""
    if out.resolve().is_relative_to(release.resolve()):
        raise TraceError(f"{out} is inside the release, which is never written")
    gardens = release / "gardens"
    layout = read_json(gardens / LAYOUT)
    city = sha256_of(release / "city" / REGISTER)
    if layout["city"] != city:
        raise TraceError(f"the gardens fit the city with register {layout['city']}, not {city}")
    sums = read_pins(gardens)
    # Taken before the trace, which is long: it names the gardens as the trace read them.
    shadows = {"city": city, "gardens": gardens_digest(gardens, layout, sums),
               "to_sun": TO_SUN.tolist()}
    boxes = plant_boxes(layout)
    coarse, fine = both_reaches(release, sums, boxes)
    lengths = shadow_lengths(boxes, coarse, fine)
    if all(length is None for length in lengths):
        raise TraceError("no plant has a shadow that ends, so there is nothing to write")
    out.write_text(json.dumps(with_lengths(layout, shadows, lengths), allow_nan=False,
                              separators=(",", ":")), encoding="utf-8")
    return summary_of(lengths, coarse, fine)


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

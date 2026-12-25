#!/usr/bin/env python3
"""Records the sun's shadows of a city release for squares of the plane square to the sun.

Run: python3 -B tools/sun_record/record.py CITY_RELEASE OUT [--squares I,J ...]
     [--pose mean|still] [--threads N]

A square is the cell (I, J) of a grid of 64 m whose corner lies at (28, 18) m of the sun plane:
right and up of the direction to the sun, heights over the city's level 0. OUT gets one folder for
each square, square_I_J, with a fine copy of 6,400 points a side, 1 cm apart, and a coarse one of
the same ground, 1,280 points a side, 5 cm apart, recorded on its own. Each holds, row by row up
the plane, the values of VALUES:

  first, second  height towards the sun of the first standing surface and of the second one with a
                 share of its own, in metres (float32; NOTHING_M where nothing is)
  leaf           the same for the first leaf
  share1, share2 how much of the sun's disc the standing things leave to those two surfaces
  plants         how much of it the plants leave to the first standing surface

`--pose mean` records the plants as the game's wind holds them on average, `still` unbent.

A finished square is a finished folder, and its square.json holds the SHA-256 of each recorded
file. A second run keeps the squares whose files are those and whose inputs' sum is unchanged, and
records the others again. record.json, written last, lists the squares of the run.

What the game casts is told in tools/plant_shadows/release.py. A turning part that reaches into a
square stops the run before anything is written. CITY_RELEASE is never written.

Needs Python 3.14 (compression.zstd), NumPy, Pillow (for cut-out pictures) and a C compiler with
OpenMP (`cc`, or $CC). Under 4 GB of memory, one square after another.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import shutil
import struct
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import NamedTuple

import numpy as np

HERE = Path(__file__).resolve().parent
TOOLS = HERE.parent
sys.path[:0] = [str(TOOLS / "plant_shadows"), str(TOOLS)]
import release as city_release  # noqa: E402
from check_garden_layout import LAYOUT, TURNING, sha256_of, turning_nodes  # noqa: E402
from release import TIER, TO_SUN, ReleaseError  # noqa: E402

PROGRAM_VERSION = 1
C_SOURCES = (HERE / "record.c", HERE / "edges.c")
# The files whose change records every square again.
PROGRAM_FILES = (HERE / "record.py", *C_SOURCES, HERE / "record.h",
                 TOOLS / "plant_shadows" / "release.py", TOOLS / "check_garden_layout.py")

RIGHT = np.array([2.0, 0.0, 3.0]) / math.sqrt(13.0)
UP = np.cross(TO_SUN, RIGHT)
# A city point times this gives its (right, up, towards the sun).
SUN_FRAME = np.stack([RIGHT, UP, TO_SUN])
SUN_RADIUS = 0.0093 / 2
GRID_CORNER_M = (28.0, 18.0)
DEFAULT_SQUARES = ((2, -4), (2, -3), (1, -4), (1, -3), (3, -4), (4, -1), (0, -1))
MIN_BORDER_POINTS = 16
# How far past a square's edges things are first looked for: more than any border.
PRESELECT_M = 3.0
# The mean pose moves no point farther than this share of its plant's height.
SWAY_REACH_SHARE = 0.1
# A plant hangs where more than this share of its mesh's height is below its root
# (`HANGING_DEPTH_SHARE` of gardens/layout.rs).
HANGING_DEPTH_SHARE = 0.2
# What starts the name of the beds' sheets of soil and moss (gardens/planting.rs).
SOIL_SHEET = "bed-"
# The game's finest tier of a plant, where the species has it, and the one it has always.
CLOSE_TIER, DETAIL_TIER = "close", TIER
POSES = ("mean", "still")
NOTHING_M = -1e9
VALUES = (("first", "<f4"), ("second", "<f4"), ("leaf", "<f4"),
          ("share1", "u1"), ("share2", "u1"), ("plants", "u1"))
VALUE_NAMES = tuple(name for name, _ in VALUES)
RECORD = "record.json"
SQUARE = "square.json"
TRIANGLES_IN_A_CHUNK = 1 << 20
CUT_TRIANGLE = np.dtype([("corner", "<f4", 9), ("uv", "<f4", 6), ("picture", "<u4")])
PLANT_ROW = np.dtype([("mesh", "<u4"), ("yaw", "<f4"), ("wide", "<f4"), ("high", "<f4"),
                      ("root", "<f4", 3), ("model_height", "<f4")])


class RecordError(Exception):
    """What stops a record."""


class TurningPartInSquare(RecordError):
    """A turning part would be recorded where it is only for a moment."""


class BrokenSquare(RecordError):
    """A finished square whose files are not those that its record made."""


class Grain(NamedTuple):
    """One copy of a square: its points a side, their distance and the sun's points."""

    side: int
    point_m: float
    disc: int


class Form(NamedTuple):
    cell_m: float
    fine: Grain
    coarse: Grain

    def grains(self) -> tuple[tuple[str, Grain], ...]:
        return ("fine", self.fine), ("coarse", self.coarse)

    def as_json(self) -> dict:
        return {"cell_m": self.cell_m, **{name: grain._asdict() for name, grain in self.grains()}}

    @classmethod
    def from_json(cls, data: dict) -> Form:
        return cls(data["cell_m"], Grain(**data["fine"]), Grain(**data["coarse"]))


FULL_FORM = Form(64.0, Grain(6400, 0.01, 256), Grain(1280, 0.05, 64))


class Wind(NamedTuple):
    """The constants of the mean pose, in the order record.c reads them. They are those of
    assets/shaders/garden_motion.wesl and BREEZE of gardens/wind.rs; check_sun_record.py holds
    them against those."""

    sway: float = 0.64
    across_east: float = 0.91
    across_south: float = 0.34
    low_strength: float = 0.134
    tree_strength: float = 0.022
    tree_from_m: float = 1.8
    tree_to_m: float = 3.8
    hanging_sway: float = 0.063
    hanging_shortest_m: float = 0.25
    gust_at_most: float = 2.41
    breeze: float = 1.0


WIND = Wind()


def border_points(relief_m: float, point_m: float) -> int:
    """The points round a square that the sun's disc can reach across a relief."""
    return max(MIN_BORDER_POINTS, math.ceil(SUN_RADIUS * relief_m / point_m - 1e-9))


def program_digest() -> str:
    digest = hashlib.sha256()
    for path in PROGRAM_FILES:
        digest.update(path.read_bytes())
    return digest.hexdigest()


# ---- the city, as far as its files' heads say it ------------------------------------------------


def relief_along_the_sun(lowest_up_m: float, highest_up_m: float) -> float:
    """How far a ray towards the sun goes between two heights of the city."""
    return max(0.0, highest_up_m - lowest_up_m) / TO_SUN[1]


class Box(NamedTuple):
    """A box in the sun's frame, and the city's heights that what it holds lies between."""

    low: np.ndarray
    high: np.ndarray
    bottom_m: float
    top_m: float

    def reaches(self, square_low: np.ndarray, side_m: float, reach_m: float) -> bool:
        return bool(np.all(self.high[:2] >= square_low - reach_m)
                    and np.all(self.low[:2] <= square_low + side_m + reach_m))


def box_round(corners_of_boxes: list[tuple[np.ndarray, np.ndarray, np.ndarray]]) -> Box:
    """The box round boxes given as (low, high, matrix) in a model's units."""
    points = []
    for low, high, matrix in corners_of_boxes:
        corners = np.array([[x, y, z] for x in (low[0], high[0]) for y in (low[1], high[1])
                            for z in (low[2], high[2])])
        points.append(corners @ matrix[:3, :3].T + matrix[:3, 3])
    points = np.concatenate(points)
    placed = points @ SUN_FRAME.T
    return Box(placed.min(axis=0), placed.max(axis=0), float(points[:, 1].min()),
               float(points[:, 1].max()))


def position_bounds(document: dict, primitive: dict) -> tuple[np.ndarray, np.ndarray]:
    info = document["accessors"][primitive["attributes"]["POSITION"]]
    return np.array(info["min"], float), np.array(info["max"], float)


def picture_digests(release: Path, model: Path, document: dict,
                    primitives: list[dict]) -> list[str]:
    """The pinned digests of the pictures that cut these primitives."""
    found = set()
    for primitive in primitives:
        surface = city_release.surface_of(document, primitive)
        if surface.casts and surface.cut is not None and surface.cut.image is not None:
            digest = city_release.picture_digest(release, model, document, surface.cut.image)
            if digest is not None:
                found.add(digest)
    return sorted(found)


class Model(NamedTuple):
    """A drawn module of the city with something in it that casts."""

    drawn: city_release.DrawnModel
    box: Box
    pictures: list[str]


class Kind(NamedTuple):
    """A species in its finest tier."""

    name: str
    tier: str
    path: Path
    sha256: str
    bounds: dict
    low: np.ndarray
    high: np.ndarray
    pictures: list[str]

    @property
    def is_soil(self) -> bool:
        return self.name.startswith(SOIL_SHEET)

    @property
    def model_height(self) -> float:
        """As the wind's shader takes it: below zero for a plant that hangs."""
        hangs = -self.bounds["base"] > HANGING_DEPTH_SHARE * self.bounds["height"]
        return -self.bounds["height"] if hangs else self.bounds["height"]


class Plant(NamedTuple):
    species: str
    root: tuple[float, float, float]
    yaw: float
    wide: float
    high: float

    def box(self, kind: Kind) -> Box:
        height = (kind.high[1] - kind.low[1]) * self.high
        half = (np.hypot(*np.maximum(np.abs(kind.low), np.abs(kind.high))[[0, 2]]) * self.wide
                + SWAY_REACH_SHARE * height)
        low = np.array([-half, kind.low[1] * self.high, -half])
        high = np.array([half, kind.high[1] * self.high, half])
        place = np.eye(4)
        place[:3, 3] = self.root
        return box_round([(low, high, place)])


class TurningPart(NamedTuple):
    name: str
    box: Box


class City:
    """A release's modules, plants and turning parts, without their points."""

    def __init__(self, release: Path):
        self.release = release
        layout = city_release.read_json(release / "gardens" / LAYOUT)
        city_release.fitted_city(release, layout)
        self.turning_names = turning_nodes()
        self.sums = city_release.read_pins(release / "gardens")
        self.models: list[Model] = []
        self.turning: list[TurningPart] = []
        for drawn in city_release.drawn_models(release, self.sums):
            self._read_model(drawn)
        self.bounds = layout["species"]
        self.plants = [self._plant(row) for row in layout["plants"]]
        self._kinds: dict[str, Kind] = {}

    def _read_model(self, drawn: city_release.DrawnModel) -> None:
        document = city_release.glb_document(drawn.path)
        with city_release.naming(drawn.path):
            casting = [(primitive, world)
                       for _, primitive, world in city_release.drawn_primitives(
                           document, drawn.place, self.turning_names)
                       if city_release.surface_of(document, primitive).casts]
        if casting:
            box = box_round([(*position_bounds(document, primitive), world)
                             for primitive, world in casting])
            pictures = picture_digests(self.release, drawn.path, document,
                                       [primitive for primitive, _ in casting])
            self.models.append(Model(drawn, box, pictures))
        self.turning += turning_parts(document, drawn.place, self.turning_names)

    def _finest_tier(self, species: str) -> str:
        return CLOSE_TIER if CLOSE_TIER in self.bounds[species] else DETAIL_TIER

    def _plant(self, row: dict) -> Plant:
        tier = self._finest_tier(row["species"])
        wide, high = row["scale"][tier]
        root = (row["east"], row["elevation"][tier], row["south"])
        return Plant(row["species"], root, row["yaw"], wide, high)

    def kind(self, species: str) -> Kind:
        if species not in self._kinds:
            self._kinds[species] = self._read_kind(species)
        return self._kinds[species]

    def _read_kind(self, species: str) -> Kind:
        tier = self._finest_tier(species)
        name = f"species/{tier}/{species}.glb"
        path = self.release / "gardens" / name
        if name not in self.sums or not path.is_file():
            raise ReleaseError(f"{path}, the finest model of {species}, is missing")
        document = city_release.glb_document(path)
        primitive = document["meshes"][0]["primitives"][0]
        low, high = position_bounds(document, primitive)
        pictures = picture_digests(self.release, path, document, [primitive])
        return Kind(species, tier, path, self.sums[name], self.bounds[species][tier], low, high,
                    pictures)


def turning_parts(document: dict, place: np.ndarray, turning: set[str]) -> list[TurningPart]:
    """Each turning node of a model with the box of all that it can sweep."""
    found = []
    pending = city_release.scene_nodes(document, place)
    while pending:
        index, parent = pending.pop()
        node = document["nodes"][index]
        world = parent @ city_release.node_matrix(node)
        if node.get("name", "") not in turning:
            pending += [(child, world) for child in node.get("children", ())]
            continue
        radius = swept_radius(document, index) * np.linalg.norm(world[:3, :3], axis=0).max()
        centre, up = SUN_FRAME @ world[:3, 3], world[1, 3]
        box = Box(centre - radius, centre + radius, up - radius, up + radius)
        found.append(TurningPart(node["name"], box))
    return found


def swept_radius(document: dict, index: int) -> float:
    """How far from a node's origin its points and those that hang on it can come, however each
    of them turns about its own origin."""
    node = document["nodes"][index]
    radius = 0.0
    if "mesh" in node:
        for primitive in document["meshes"][node["mesh"]]["primitives"]:
            low, high = position_bounds(document, primitive)
            radius = max(radius, float(np.linalg.norm(np.maximum(np.abs(low), np.abs(high)))))
    for child in node.get("children", ()):
        matrix = city_release.node_matrix(document["nodes"][child])
        scale = np.linalg.norm(matrix[:3, :3], axis=0).max()
        reach = np.linalg.norm(matrix[:3, 3]) + scale * swept_radius(document, child)
        radius = max(radius, float(reach))
    return radius


# ---- one square ---------------------------------------------------------------------------------


class SquarePlan(NamedTuple):
    """What throws into a square, and the sum of all that its record comes from."""

    cell: tuple[int, int]
    low: np.ndarray
    reach_m: float
    models: list[Model]
    plants: list[Plant]
    sum: str


def square_low(cell: tuple[int, int], form: Form) -> np.ndarray:
    return np.array(GRID_CORNER_M) + form.cell_m * np.array(cell)


def throwers(city: City, low: np.ndarray, form: Form) -> tuple[float, list[Model], list[Plant]]:
    """What throws into a square, and how far past its edges it was looked for."""
    near = [model for model in city.models if model.box.reaches(low, form.cell_m, PRESELECT_M)]
    plants = [(plant, box) for plant in city.plants
              for box in [plant.box(city.kind(plant.species))]
              if box.reaches(low, form.cell_m, PRESELECT_M)]
    boxes = [model.box for model in near] + [box for _, box in plants]
    relief = relief_along_the_sun(min((box.bottom_m for box in boxes), default=0.0),
                                  max((box.top_m for box in boxes), default=0.0))
    reach = max(border_points(relief, grain.point_m) * grain.point_m for _, grain in form.grains())
    if reach > PRESELECT_M:
        raise RecordError(f"a relief of {relief:.0f} m asks for a border of {reach:.2f} m")
    return (reach, [model for model in near if model.box.reaches(low, form.cell_m, reach)],
            [plant for plant, box in plants if box.reaches(low, form.cell_m, reach)])


def inputs_sum(city: City, cell: tuple[int, int], form: Form, pose: str, models: list[Model],
               plants: list[Plant]) -> str:
    kinds = {plant.species: city.kind(plant.species) for plant in plants}
    inputs = {
        "program": [PROGRAM_VERSION, program_digest()],
        "cell": cell,
        "grid": [GRID_CORNER_M, form.as_json()],
        "sun": [SUN_FRAME.tolist(), SUN_RADIUS],
        "pose": pose,
        "wind": WIND._asdict(),
        "turning": sha256_of(TURNING),
        "models": sorted([model.drawn.module, model.drawn.sha256,
                          model.drawn.place[:3, 3].tolist(), model.pictures] for model in models),
        "plants": sorted(plants),
        "kinds": {name: [kind.tier, kind.sha256, kind.bounds, kind.pictures]
                  for name, kind in kinds.items()},
    }
    fixed_form = json.dumps(inputs, sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(fixed_form.encode()).hexdigest()


def plan_square(city: City, cell: tuple[int, int], form: Form, pose: str) -> SquarePlan:
    low = square_low(cell, form)
    reach, models, plants = throwers(city, low, form)
    for part in city.turning:
        if part.box.reaches(low, form.cell_m, reach):
            raise TurningPartInSquare(
                f"the turning part {part.name} reaches into square {cell[0]},{cell[1]}")
    return SquarePlan(cell, low, reach, models, plants,
                      inputs_sum(city, cell, form, pose, models, plants))


# ---- the scene of a square, for record.c --------------------------------------------------------


def append(path: Path, values: np.ndarray) -> None:
    with path.open("ab") as file:
        values.tofile(file)


class Scene:
    """What throws into a square, written as record.c reads it."""

    def __init__(self, folder: Path, plan: SquarePlan, side_m: float):
        self.folder = folder
        self.low = plan.low - plan.reach_m
        self.high = plan.low + side_m + plan.reach_m
        self.lowest, self.highest = math.inf, -math.inf
        self.pictures: dict[tuple, int] = {}
        self.picture_data: list[bytes] = []
        self.solids = self.cuts = 0
        self.meshes: list[bytes] = []
        self.rows: list[tuple] = []
        self.solid_path, self.cut_path = folder / "solid.bin", folder / "cut.bin"
        self.solid_path.write_bytes(b"")
        self.cut_path.write_bytes(b"")

    def picture(self, held: np.ndarray, wrap: tuple[int, int]) -> int:
        key = (held.shape, wrap, hashlib.sha256(held.tobytes()).digest())
        if key not in self.pictures:
            self.pictures[key] = len(self.picture_data)
            self.picture_data.append(
                struct.pack("<4I", held.shape[1], held.shape[0], *wrap) + held.tobytes())
        return self.pictures[key]

    def take_heights(self, lowest: float, highest: float) -> None:
        self.lowest, self.highest = min(self.lowest, lowest), max(self.highest, highest)

    def relief_m(self) -> float:
        return relief_along_the_sun(self.lowest, self.highest)

    def standing(self, triangles: np.ndarray, two_sided: bool, uv: np.ndarray | None = None,
                 picture: int = 0) -> None:
        """Adds those triangles that lie by the square and cast."""
        for start in range(0, len(triangles), TRIANGLES_IN_A_CHUNK):
            chunk = triangles[start:start + TRIANGLES_IN_A_CHUNK]
            placed = chunk @ SUN_FRAME.T.astype("f4")
            plane = placed[..., :2]
            kept = ((plane.max(axis=1) >= self.low).all(axis=1)
                    & (plane.min(axis=1) <= self.high).all(axis=1))
            if not two_sided:
                kept &= city_release.faces_the_sun(chunk)
            if not kept.any():
                continue
            self.take_heights(float(chunk[kept, :, 1].min()), float(chunk[kept, :, 1].max()))
            if uv is None:
                append(self.solid_path, chunk[kept])
                self.solids += int(kept.sum())
            else:
                self._cut(chunk[kept], uv[start:start + TRIANGLES_IN_A_CHUNK][kept], picture)

    def _cut(self, triangles: np.ndarray, uv: np.ndarray, picture: int) -> None:
        rows = np.zeros(len(triangles), CUT_TRIANGLE)
        rows["corner"] = triangles.reshape(len(triangles), 9)
        rows["uv"] = uv.reshape(len(uv), 6)
        rows["picture"] = picture
        append(self.cut_path, rows)
        self.cuts += len(rows)

    def plant_mesh(self, positions: np.ndarray, weights: np.ndarray, uv: np.ndarray,
                   triangles: np.ndarray, picture: int, two_sided: bool) -> int:
        head = struct.pack("<2IiI", len(positions), len(triangles), picture, two_sided)
        self.meshes.append(head + positions.astype("<f4").tobytes()
                           + weights.astype("<f4").tobytes() + uv.astype("<f4").tobytes()
                           + triangles.astype("<u4").tobytes())
        return len(self.meshes) - 1

    def write(self, pose: str) -> Path:
        path = self.folder / "scene.bin"
        head = struct.pack("<d6I", SUN_RADIUS, len(self.picture_data), self.solids, self.cuts,
                           len(self.meshes), len(self.rows), pose == "mean")
        head += SUN_FRAME.astype("<f4").tobytes() + np.array(WIND, "<f4").tobytes()
        with path.open("wb") as file:
            file.write(head)
            file.writelines(self.picture_data)
            for soup_path in (self.solid_path, self.cut_path):
                with soup_path.open("rb") as soup:
                    shutil.copyfileobj(soup, file, 1 << 24)
                soup_path.unlink()
            file.writelines(self.meshes)
            file.write(np.array(self.rows, PLANT_ROW).tobytes())
        return path


def add_module(scene: Scene, city: City, model: Model) -> None:
    document, binary = city_release.split_glb(model.drawn.read())
    with city_release.naming(model.drawn.path):
        add_primitives(scene, city, model, document, binary)


def add_primitives(scene: Scene, city: City, model: Model, document: dict, binary: bytes) -> None:
    pictures: dict[city_release.Cut, int] = {}
    for _, primitive, world in city_release.drawn_primitives(document, model.drawn.place,
                                                             city.turning_names):
        surface = city_release.surface_of(document, primitive)
        if not surface.casts:
            continue
        triangles = city_release.primitive_triangles(document, binary, primitive, world)
        if surface.cut is None:
            scene.standing(triangles, surface.two_sided)
            continue
        if surface.cut not in pictures:
            held = city_release.cut_picture(city.release, model.drawn.path, document, binary,
                                            surface.cut)
            pictures[surface.cut] = scene.picture(held, surface.cut.wrap)
        uv = uv_of_triangles(document, binary, primitive, world, surface.cut)
        scene.standing(triangles, surface.two_sided, uv, pictures[surface.cut])


def uv_of_triangles(document: dict, binary: bytes, primitive: dict, world: np.ndarray,
                    cut: city_release.Cut) -> np.ndarray:
    """A cut surface's places in its picture; one place where it has none."""
    if cut.attribute not in primitive["attributes"]:
        if cut.image is not None:
            raise city_release.CutOutError(f"a cut-out surface has no {cut.attribute}")
        count = document["accessors"][primitive.get(
            "indices", primitive["attributes"]["POSITION"])]["count"] // 3
        return np.zeros((count, 3, 2), "f4")
    return city_release.primitive_triangles(document, binary, primitive, world, cut.attribute)


class SpeciesMesh(NamedTuple):
    """A species' mesh as the game draws it: primitive 0 of mesh 0, without a node."""

    positions: np.ndarray
    weights: np.ndarray
    uv: np.ndarray
    triangles: np.ndarray
    surface: city_release.Surface
    picture: int


def species_mesh(scene: Scene, city: City, kind: Kind) -> SpeciesMesh:
    data = city_release.read_verified(kind.path, kind.sha256, "SHA256SUMS")
    document, binary = city_release.split_glb(data)
    with city_release.naming(kind.path):
        return mesh_of(scene, city, kind, document, binary)


def mesh_of(scene: Scene, city: City, kind: Kind, document: dict, binary: bytes) -> SpeciesMesh:
    primitive = document["meshes"][0]["primitives"][0]
    attributes = primitive["attributes"]
    positions = city_release.accessor(document, binary, attributes["POSITION"])
    weights = (city_release.accessor(document, binary, attributes["TEXCOORD_1"])
               if "TEXCOORD_1" in attributes else np.tile((1.0, 0.0), (len(positions), 1)))
    indices = (city_release.accessor(document, binary, primitive["indices"]).reshape(-1)
               if "indices" in primitive else np.arange(len(positions)))
    surface = city_release.surface_of(document, primitive)
    uv, picture = np.zeros((len(positions), 2)), -1
    if surface.cut is not None:
        held = city_release.cut_picture(city.release, kind.path, document, binary, surface.cut)
        picture = scene.picture(held, surface.cut.wrap)
        if surface.cut.attribute in attributes:
            uv = city_release.accessor(document, binary, attributes[surface.cut.attribute])
        elif surface.cut.image is not None:
            raise city_release.CutOutError(f"a cut-out surface has no {surface.cut.attribute}")
    return SpeciesMesh(positions, weights, uv, indices.reshape(-1, 3), surface, picture)


def stood(positions: np.ndarray, plant: Plant) -> np.ndarray:
    """A mesh's points as the plant's transform puts them: scale, turn about the upright, place."""
    scaled = positions * (plant.wide, plant.high, plant.wide)
    cos, sin = math.cos(plant.yaw), math.sin(plant.yaw)
    turned = np.stack([cos * scaled[:, 0] + sin * scaled[:, 2], scaled[:, 1],
                       -sin * scaled[:, 0] + cos * scaled[:, 2]], axis=1)
    return (turned + plant.root).astype("f4")


def add_soil(scene: Scene, mesh: SpeciesMesh, plant: Plant) -> None:
    """Soil is ground that the shade falls on, by its real mesh."""
    triangles = stood(mesh.positions, plant)[mesh.triangles]
    if mesh.surface.cut is None:
        scene.standing(triangles, mesh.surface.two_sided)
    else:
        scene.standing(triangles, mesh.surface.two_sided, mesh.uv[mesh.triangles], mesh.picture)


def add_plants(scene: Scene, city: City, plants: list[Plant]) -> None:
    meshes: dict[str, SpeciesMesh] = {}
    numbers: dict[str, int] = {}
    for plant in plants:
        kind = city.kind(plant.species)
        if plant.species not in meshes:
            meshes[plant.species] = species_mesh(scene, city, kind)
        mesh = meshes[plant.species]
        if not mesh.surface.casts:
            continue
        if kind.is_soil:
            add_soil(scene, mesh, plant)
            continue
        if plant.species not in numbers:
            numbers[plant.species] = scene.plant_mesh(
                mesh.positions, mesh.weights, mesh.uv, mesh.triangles, mesh.picture,
                mesh.surface.two_sided)
        box = plant.box(kind)
        scene.take_heights(box.bottom_m, box.top_m)
        scene.rows.append((numbers[plant.species], plant.yaw, plant.wide, plant.high, plant.root,
                           kind.model_height))


def write_scene(folder: Path, city: City, plan: SquarePlan, side_m: float,
                pose: str) -> tuple[Path, float]:
    """The scene file of a square, and its relief."""
    scene = Scene(folder, plan, side_m)
    for model in plan.models:
        add_module(scene, city, model)
    add_plants(scene, city, plan.plants)
    return scene.write(pose), scene.relief_m()


# ---- the run ------------------------------------------------------------------------------------


def compile_command(program: Path, *options: str) -> list:
    compiler = os.environ.get("CC", "cc")
    return [compiler, "-O3", "-fopenmp", "-flto", *options, "-o", program, *C_SOURCES, "-lm"]


def compile_recorder(folder: Path) -> Path:
    program = folder / "sun_record"
    command = compile_command(program)
    try:
        subprocess.run(command, check=True)
    except FileNotFoundError as error:
        raise RecordError(f"the C compiler {command[0]} is not there") from error
    return program


def square_folder(out: Path, cell: tuple[int, int]) -> Path:
    return out / f"square_{cell[0]}_{cell[1]}"


def value_file(grain: str, name: str, kind: str) -> str:
    """The name of the file of one value of one copy, in its square's folder."""
    return f"{grain}/{name}.{'f32' if kind == '<f4' else 'u8'}"


def file_digests(folder: Path, form: Form) -> dict[str, str]:
    """The SHA-256 of each recorded file of a square."""
    names = (value_file(grain, *value) for grain, _ in form.grains() for value in VALUES)
    return {name: sha256_of(folder / name) for name in names}


def read_square(folder: Path, form: Form) -> dict:
    """What square.json says of a finished square, after its files have been held against it."""
    path = folder / SQUARE
    try:
        square = city_release.read_json(path)
    except ValueError as error:
        raise BrokenSquare(f"{path} cannot be read: {error}") from error
    if not (isinstance(square, dict) and "sum" in square and isinstance(square.get("files"), dict)):
        raise BrokenSquare(f"{path} does not describe a square")
    for grain, size in form.grains():
        read_surfaces(folder, grain, size.side)
    for name, digest in file_digests(folder, form).items():
        if square["files"].get(name) != digest:
            raise BrokenSquare(f"{folder / name} is not what was recorded")
    return square


def finished_sum(folder: Path, form: Form) -> str | None:
    """The sum of a square's inputs, if the square is there and whole."""
    try:
        return read_square(folder, form)["sum"]
    except (BrokenSquare, FileNotFoundError):
        return None


def record_grain(program: Path, scene: Path, folder: Path, plan: SquarePlan, grain: Grain,
                 margin: int, threads: int) -> None:
    folder.mkdir()
    low = [round(part / grain.point_m) for part in plan.low]
    numbers = (grain.side, grain.point_m, *low, margin, grain.disc, threads)
    subprocess.run([program, scene, folder, *map(str, numbers)], check=True)


def record_square(program: Path, city: City, plan: SquarePlan, out: Path, pose: str,
                  threads: int, form: Form) -> None:
    """Records into a folder of another name, which takes the square's name when it is whole."""
    folder = square_folder(out, plan.cell)
    part = folder.with_name(folder.name + ".part")
    shutil.rmtree(part, ignore_errors=True)
    part.mkdir()
    scene, relief = write_scene(part, city, plan, form.cell_m, pose)
    borders = {name: border_points(relief, grain.point_m) for name, grain in form.grains()}
    for name, grain in form.grains():
        record_grain(program, scene, part / name, plan, grain, borders[name], threads)
    scene.unlink()
    (part / SQUARE).write_text(json.dumps({
        "cell": plan.cell, "low_m": plan.low.tolist(), "sum": plan.sum, "relief_m": relief,
        "border_points": borders, "pose": pose, "files": file_digests(part, form)}))
    shutil.rmtree(folder, ignore_errors=True)
    part.rename(folder)


def described(squares: list[tuple[int, int]], form: Form, pose: str) -> dict:
    return {"squares": squares, "form": form.as_json(), "pose": pose, "wind": WIND._asdict(),
            "program": {"version": PROGRAM_VERSION, "sha256": program_digest()}}


def write_described(out: Path, description: dict) -> None:
    part = out / (RECORD + ".part")
    part.write_text(json.dumps(description))
    part.replace(out / RECORD)


def record(release: Path, out: Path, squares, pose: str, threads: int,
           form: Form = FULL_FORM) -> list[tuple[tuple[int, int], str]]:
    """Records the squares into `out`; says of each whether it was recorded or left unchanged."""
    if out.resolve().is_relative_to(release.resolve()):
        raise RecordError(f"{out} is inside the release, which is never written")
    if pose not in POSES:
        raise RecordError(f"the pose {pose} is not one of {', '.join(POSES)}")
    squares = list(dict.fromkeys(squares))
    city = City(release)
    plans = [plan_square(city, cell, form, pose) for cell in squares]
    out.mkdir(parents=True, exist_ok=True)
    (out / RECORD).unlink(missing_ok=True)
    outcomes = []
    with tempfile.TemporaryDirectory(prefix="sun-record-") as temporary:
        program = compile_recorder(Path(temporary))
        for plan in plans:
            outcome = "unchanged"
            if finished_sum(square_folder(out, plan.cell), form) != plan.sum:
                record_square(program, city, plan, out, pose, threads, form)
                outcome = "recorded"
            print(f"square {plan.cell[0]},{plan.cell[1]}: {outcome}", file=sys.stderr, flush=True)
            outcomes.append((plan.cell, outcome))
    write_described(out, described(squares, form, pose))
    return outcomes


def read_surfaces(folder: Path, grain: str, side: int) -> dict[str, np.ndarray]:
    """The values of one copy of a finished square, `side` points a side, each row by row up the
    sun plane."""
    values = {}
    for name, kind in VALUES:
        path = folder / value_file(grain, name, kind)
        size = side * side * np.dtype(kind).itemsize
        if path.stat().st_size != size:
            raise BrokenSquare(f"{path} holds {path.stat().st_size} bytes, not {size}")
        values[name] = np.memmap(path, kind, "r", shape=(side, side))
    return values


def cell(text: str) -> tuple[int, int]:
    column, row = text.split(",")
    return int(column), int(row)


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Record the sun's shadows of a city's squares.")
    parser.add_argument("release", type=Path, metavar="CITY_RELEASE")
    parser.add_argument("out", type=Path, metavar="OUT")
    parser.add_argument("--squares", type=cell, nargs="+", default=DEFAULT_SQUARES, metavar="I,J")
    parser.add_argument("--pose", choices=POSES, default=POSES[0])
    parser.add_argument("--threads", type=int, default=8)
    arguments = parser.parse_args(argv)
    try:
        record(arguments.release, arguments.out, arguments.squares, arguments.pose,
               max(1, arguments.threads))
    except (RecordError, ReleaseError, OSError, ValueError, KeyError, IndexError,
            subprocess.CalledProcessError) as error:
        print(f"record: {type(error).__name__}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

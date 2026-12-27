#!/usr/bin/env python3
"""Records the sun's shadows of a city release for squares of the plane square to the sun.

Run: python3 -B tools/sun_record/record.py CITY_RELEASE OUT [--squares I,J ...]
     [--pose mean|still] [--threads N] [--ground-models DIR]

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

`--ground-models DIR` gives some species a finer model than the game can draw, DIR/NAME.glb in the
game's form: one mesh, unmoved, in the frame, size and bend weights of species/close/NAME.glb. A
plant of such a species that is FINER_FROM_M high or more throws its shade (`plants`) by that model;
its leaf's height, which serves the shade of leaf on leaf, stays that of the drawn one. A finer
model is two-sided and cut out exactly when the drawn one is, and at the drawn model's points the
bend weight of the nearest finer point differs by at most BEND_APART_MEDIAN in the median and
BEND_APART_OF_99 for 99 of 100. The pictures of a finer model lie in it or beside it under DIR.
record.json lists every file read, with its SHA-256. No file comes from inside the release.

The gardens' layout and subtractions must be the files that the gardens' SHA256SUMS names.

A finished square is a finished folder, and its square.json holds the SHA-256 of each recorded
file. A second run keeps the squares whose files are those and whose inputs' sum is unchanged, and
records the others again. record.json, written last, lists the squares of the run.

record.json and each square.json say for which city they are: the SHA-256 of its part register and
of its gardens' SHA256SUMS. A kept square is for the city of the run that keeps it, since that city
gives the same inputs' sum.

What the game casts is told in tools/plant_shadows/release.py. A turning part that reaches into a
square stops the run before anything is written. CITY_RELEASE is never written.

Needs Python 3.14 (compression.zstd), NumPy, Pillow (for cut-out pictures) and a C compiler with
OpenMP (`cc`, or $CC). Under 4 GB of memory, one square after another.
"""

from __future__ import annotations

import argparse
import hashlib
import itertools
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
from check_garden_layout import (LAYOUT, REGISTER, SUBTRACTIONS, SUMS, TURNING,  # noqa: E402
                                 inside, sha256_of, turning_nodes)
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
# A plant throws its shade by its finer model from this height of its own upwards.
FINER_FROM_M = 2.0
# How far each side of a finer model's box may lie from the drawn one's, as a share of the height.
OUTLINE_SHARE = 0.01
# How far a finer model's bend weights may lie from the drawn one's: in the median, and for 99 of
# 100.
BEND_APART_MEDIAN, BEND_APART_OF_99 = 0.02, 0.1
# The cells in which the nearest finer point is first looked for, as a share of the plant's height.
NEAR_CELL_SHARE = 0.02
DISTANCES_AT_ONCE = 1 << 21
MODEL_SUFFIX = ".glb"
GROUND_TIER = "ground"
BEND_WEIGHTS = "TEXCOORD_1"
FINER_NAMED_IN = "the list of finer files"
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


class GroundModelError(RecordError):
    """A finer model that cannot throw the shade of the one the game draws."""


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


def city_sums(release: Path) -> dict[str, str]:
    """What tells for which city a record is made."""
    return {"register": sha256_of(release / "city" / REGISTER),
            "gardens": sha256_of(release / "gardens" / SUMS)}


def sealed_bytes(release: Path, sums: dict[str, str], name: str) -> bytes:
    """A file of the gardens, if it is the one that their SHA256SUMS names."""
    path = release / "gardens" / name
    if name not in sums:
        raise ReleaseError(f"{path} is not listed in {SUMS}")
    return city_release.read_verified(path, sums[name], SUMS)


class City:
    """A release's modules, plants and turning parts, without their points."""

    named_in = "SHA256SUMS"

    def __init__(self, release: Path):
        self.release = release
        self.sums = city_release.read_pins(release / "gardens")
        layout = json.loads(sealed_bytes(release, self.sums, LAYOUT))
        sealed_bytes(release, self.sums, SUBTRACTIONS)  # drawn_models reads it.
        city_release.fitted_city(release, layout)
        self.identity = city_sums(release)
        self.turning_names = turning_nodes()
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

    def cut_picture(self, kind: Kind, document: dict, binary: bytes,
                    cut: city_release.Cut) -> np.ndarray:
        return city_release.cut_picture(self.release, kind.path, document, binary, cut)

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


# ---- the finer models that throw shade -----------------------------------------------------------


class GroundModels:
    """The finer models that shade the ground: each species' one, and every file read for them."""

    named_in = FINER_NAMED_IN

    def __init__(self, kinds: dict[str, Kind], digests: dict[str, str]):
        self.kinds, self.digests = kinds, digests

    def listed(self) -> list[dict]:
        return [{"name": name, "sha256": digest} for name, digest in sorted(self.digests.items())]

    def shading(self, plant: Plant, drawn: Kind) -> Kind | None:
        """The finer model that throws this plant's shade, if one does."""
        return self.kinds.get(plant.species) if takes_finer(plant, drawn) else None

    def cut_picture(self, kind: Kind, document: dict, binary: bytes,
                    cut: city_release.Cut) -> np.ndarray:
        name = picture_beside(kind.path, document, cut)
        if name is None:  # In the model itself, or none: the folder named as release is not read.
            return city_release.cut_picture(kind.path.parent, kind.path, document, binary, cut)
        picture = city_release.read_verified(kind.path.parent / name, self.digests[name],
                                             self.named_in)
        return city_release.held_points(city_release.alpha_of(picture), cut)


def takes_finer(plant: Plant, drawn: Kind) -> bool:
    return drawn.bounds["height"] * plant.high >= FINER_FROM_M


def used_files(city: City, plants: list[Plant], listed: list[dict]) -> list[dict]:
    """Those of the listed finer files that the shade of these plants is made of: the models that
    throw it, and every picture."""
    used = {plant.species + MODEL_SUFFIX for plant in plants
            if takes_finer(plant, city.kind(plant.species))}
    return [entry for entry in listed
            if not entry["name"].endswith(MODEL_SUFFIX) or entry["name"] in used]


def digest_outside(path: Path, release: Path) -> str:
    """The SHA-256 of a finer file, which the release must not hold."""
    if path.resolve().is_relative_to(release.resolve()):
        raise GroundModelError(f"{path} is inside the release, which gives no finer file")
    return sha256_of(path)


def picture_beside(model: Path, document: dict, cut: city_release.Cut | None) -> str | None:
    """The name, under the model's folder, of the picture file that cuts it; None without one."""
    if cut is None or cut.image is None:
        return None
    uri = document["images"][cut.image].get("uri")
    if uri is None:
        return None
    name = inside(uri)
    if name is None:
        raise GroundModelError(f"{model}: the picture {uri} lies outside its folder")
    return name


class Primitive(NamedTuple):
    """The first primitive of a species' model, with the file it is read from."""

    document: dict
    binary: bytes
    data: dict

    @classmethod
    def of(cls, document: dict, binary: bytes) -> Primitive:
        return cls(document, binary, document["meshes"][0]["primitives"][0])

    def surface(self) -> city_release.Surface:
        return city_release.surface_of(self.document, self.data)

    def positions(self) -> np.ndarray:
        return city_release.accessor(self.document, self.binary,
                                     self.data["attributes"]["POSITION"])

    def weights(self) -> np.ndarray:
        """Each point's share of the bend and its flutter; the whole bend and no flutter where the
        mesh brings none, as the game's shader takes it."""
        attributes = self.data["attributes"]
        if BEND_WEIGHTS in attributes:
            return city_release.accessor(self.document, self.binary, attributes[BEND_WEIGHTS])
        return np.tile((1.0, 0.0), (len(self.positions()), 1))


def check_form(path: Path, document: dict) -> None:
    """A finer model is one mesh of one primitive that no node moves."""
    meshes = document.get("meshes", [])
    if len(meshes) != 1 or len(meshes[0]["primitives"]) != 1:
        raise GroundModelError(f"{path}: a finer model is one mesh of one primitive")
    if not all(np.allclose(city_release.node_matrix(node), np.eye(4))
               for node in document.get("nodes", [])):
        raise GroundModelError(f"{path}: a node moves the mesh, which the game would not")


def surface_in_words(surface: city_release.Surface) -> str:
    sides = "two-sided" if surface.two_sided else "one-sided"
    return f"{sides} and {'whole' if surface.cut is None else 'cut out'}"


def check_surface(path: Path, finer: Primitive, drawn: Primitive) -> None:
    words = surface_in_words(finer.surface()), surface_in_words(drawn.surface())
    if words[0] != words[1]:
        raise GroundModelError(f"{path}: it is {words[0]}, the drawn one {words[1]}")


def cells_of(points: np.ndarray, cell: float) -> dict[tuple, np.ndarray]:
    """The numbers of the points in each cell that holds some."""
    keys, inverse = np.unique(np.floor(points / cell).astype(int), axis=0, return_inverse=True)
    inverse = inverse.reshape(-1)
    ends = np.cumsum(np.bincount(inverse))[:-1]
    return dict(zip(map(tuple, keys.tolist()), np.split(np.argsort(inverse, kind="stable"), ends)))


def closest(points: np.ndarray, among: np.ndarray,
            candidates: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """For each point, the nearest of the candidates of `among`, and how far it is."""
    found, apart = np.empty(len(points), int), np.empty(len(points))
    at_once = max(1, DISTANCES_AT_ONCE // len(candidates))
    for start in range(0, len(points), at_once):
        part = slice(start, start + at_once)
        distances = np.linalg.norm(points[part, None] - among[candidates][None], axis=2)
        best = distances.argmin(axis=1)
        found[part], apart[part] = candidates[best], distances[np.arange(len(best)), best]
    return found, apart


def nearest_points(points: np.ndarray, among: np.ndarray, cell: float) -> np.ndarray:
    """For each of `points`, the number of the nearest of `among`: looked for in the cells of side
    `cell` around it, and in all of `among` where that cannot be sure."""
    held = cells_of(among, cell)
    everyone = np.arange(len(among))
    nearest = np.empty(len(points), int)
    for key, members in cells_of(points, cell).items():
        near = [held[around] for around in itertools.product(*(range(k - 1, k + 2) for k in key))
                if around in held]
        # In the order of `among`, so that of two as near the first is taken.
        candidates = np.sort(np.concatenate(near)) if near else everyone
        found, apart = closest(points[members], among, candidates)
        unsure = apart >= cell
        if unsure.any():
            found[unsure] = closest(points[members[unsure]], among, everyone)[0]
        nearest[members] = found
    return nearest


def check_bend_weights(path: Path, finer: Primitive, drawn: Primitive, height: float) -> None:
    matched = nearest_points(drawn.positions(), finer.positions(), NEAR_CELL_SHARE * height)
    apart = np.abs(finer.weights()[matched, 0] - drawn.weights()[:, 0])
    median, of_99 = np.quantile(apart, (0.5, 0.99), method="higher")
    if median > BEND_APART_MEDIAN or of_99 > BEND_APART_OF_99:
        raise GroundModelError(
            f"{path}: at the drawn model's points the nearest point's bend weight differs by "
            f"{median:.3f} in the median and {of_99:.3f} for 99 of 100; at most "
            f"{BEND_APART_MEDIAN} and {BEND_APART_OF_99} are taken")


def check_against_drawn(path: Path, finer: Primitive, drawn: Kind, city: City) -> None:
    """A finer model's surface and bend against those of the drawn one."""
    data = city_release.read_verified(drawn.path, drawn.sha256, city.named_in)
    of_drawn = Primitive.of(*city_release.split_glb(data))
    if (BEND_WEIGHTS in of_drawn.data["attributes"]
            and BEND_WEIGHTS not in finer.data["attributes"]):
        raise GroundModelError(f"{path}: the bend weights of the drawn model are missing")
    check_surface(path, finer, of_drawn)
    check_bend_weights(path, finer, of_drawn, drawn.bounds["height"])


def box_in_words(kind: Kind) -> str:
    low, high = (" ".join(f"{part:.3f}" for part in corner) for corner in (kind.low, kind.high))
    return f"({low}) to ({high})"


def check_outline(finer: Kind, drawn: Kind) -> None:
    allowed = OUTLINE_SHARE * drawn.bounds["height"]
    if np.abs(np.concatenate([finer.low - drawn.low, finer.high - drawn.high])).max() > allowed:
        raise GroundModelError(
            f"{finer.path}: its box is {box_in_words(finer)}, the drawn one's "
            f"{box_in_words(drawn)}; a side may differ by {allowed:.3f}")


def picture_digests_beside(model: Path, document: dict, primitive: dict,
                           release: Path) -> dict[str, str]:
    """The digest of the picture file beside a finer model that cuts it, by its name."""
    name = picture_beside(model, document, city_release.surface_of(document, primitive).cut)
    if name is None:
        return {}
    if not (model.parent / name).is_file():
        raise city_release.CutOutError(f"the picture {model.parent / name} is missing")
    return {name: digest_outside(model.parent / name, release)}


def read_ground_model(path: Path, city: City) -> tuple[Kind, dict[str, str]]:
    """A finer model, held against the drawn one, and the digests of the files it is made of."""
    species = path.stem
    if species not in city.bounds:
        raise GroundModelError(f"{path}: {species} is no species of the city")
    drawn = city.kind(species)
    if drawn.is_soil:
        raise GroundModelError(f"{path}: {species} is soil, which throws no shade of plants")
    digests = {path.name: digest_outside(path, city.release)}
    data = city_release.read_verified(path, digests[path.name], FINER_NAMED_IN)
    with city_release.naming(path):
        document, binary = city_release.split_glb(data)
        check_form(path, document)
        model = Primitive.of(document, binary)
        low, high = position_bounds(document, model.data)
        finer = drawn._replace(tier=GROUND_TIER, path=path, sha256=digests[path.name], low=low,
                               high=high, pictures=[])
        check_outline(finer, drawn)
        check_against_drawn(path, model, drawn, city)
        digests.update(picture_digests_beside(path, document, model.data, city.release))
    return finer, digests


def read_ground_models(folder: Path, city: City) -> GroundModels:
    paths = sorted(folder.glob("*" + MODEL_SUFFIX))
    if not paths:
        raise GroundModelError(f"{folder} holds no finer model")
    kinds, digests = {}, {}
    for path in paths:
        kinds[path.stem], read = read_ground_model(path, city)
        digests.update(read)
    return GroundModels(kinds, digests)


NO_GROUND_MODELS = GroundModels({}, {})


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
               plants: list[Plant], listed: list[dict]) -> str:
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
        "finer": used_files(city, plants, listed),
    }
    fixed_form = json.dumps(inputs, sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(fixed_form.encode()).hexdigest()


def plan_square(city: City, cell: tuple[int, int], form: Form, pose: str,
                listed: list[dict]) -> SquarePlan:
    """`listed` are the finer files of the run, as GroundModels lists them."""
    low = square_low(cell, form)
    reach, models, plants = throwers(city, low, form)
    for part in city.turning:
        if part.box.reaches(low, form.cell_m, reach):
            raise TurningPartInSquare(
                f"the turning part {part.name} reaches into square {cell[0]},{cell[1]}")
    return SquarePlan(cell, low, reach, models, plants,
                      inputs_sum(city, cell, form, pose, models, plants, listed))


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
        # The plants as they show their leaf, and as they throw their shade.
        self.leaf_rows: list[tuple] = []
        self.shade_rows: list[tuple] = []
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
        head = struct.pack("<d8I", SUN_RADIUS, len(self.picture_data), self.solids, self.cuts,
                           len(self.meshes), len(self.leaf_rows), len(self.shade_rows),
                           pose == "mean", 0)
        head += SUN_FRAME.astype("<f4").tobytes() + np.array(WIND, "<f4").tobytes()
        with path.open("wb") as file:
            file.write(head)
            file.writelines(self.picture_data)
            for soup_path in (self.solid_path, self.cut_path):
                with soup_path.open("rb") as soup:
                    shutil.copyfileobj(soup, file, 1 << 24)
                soup_path.unlink()
            file.writelines(self.meshes)
            for rows in (self.leaf_rows, self.shade_rows):
                file.write(np.array(rows, PLANT_ROW).tobytes())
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


def species_mesh(scene: Scene, source: City | GroundModels, kind: Kind) -> SpeciesMesh:
    data = city_release.read_verified(kind.path, kind.sha256, source.named_in)
    document, binary = city_release.split_glb(data)
    with city_release.naming(kind.path):
        return mesh_of(scene, source, kind, document, binary)


def mesh_of(scene: Scene, source: City | GroundModels, kind: Kind, document: dict,
            binary: bytes) -> SpeciesMesh:
    model = Primitive.of(document, binary)
    primitive, attributes = model.data, model.data["attributes"]
    positions, weights = model.positions(), model.weights()
    indices = (city_release.accessor(document, binary, primitive["indices"]).reshape(-1)
               if "indices" in primitive else np.arange(len(positions)))
    surface = model.surface()
    uv, picture = np.zeros((len(positions), 2)), -1
    if surface.cut is not None:
        held = source.cut_picture(kind, document, binary, surface.cut)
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


class Meshes:
    """The meshes of one source of species' models, each read and given to the scene once."""

    def __init__(self, scene: Scene, source: City | GroundModels):
        self.scene, self.source = scene, source
        self.read: dict[str, SpeciesMesh] = {}
        self.numbers: dict[str, int] = {}

    def of(self, kind: Kind) -> SpeciesMesh:
        if kind.name not in self.read:
            self.read[kind.name] = species_mesh(self.scene, self.source, kind)
        return self.read[kind.name]

    def stand(self, rows: list[tuple], kind: Kind, plant: Plant) -> None:
        """Adds the plant to one of the scene's sets, where its model casts."""
        mesh = self.of(kind)
        if not mesh.surface.casts:
            return
        if kind.name not in self.numbers:
            self.numbers[kind.name] = self.scene.plant_mesh(
                mesh.positions, mesh.weights, mesh.uv, mesh.triangles, mesh.picture,
                mesh.surface.two_sided)
        box = plant.box(kind)
        self.scene.take_heights(box.bottom_m, box.top_m)
        rows.append((self.numbers[kind.name], plant.yaw, plant.wide, plant.high, plant.root,
                     kind.model_height))


def add_plants(scene: Scene, city: City, plants: list[Plant], ground: GroundModels) -> None:
    drawn, finer = Meshes(scene, city), Meshes(scene, ground)
    for plant in plants:
        kind = city.kind(plant.species)
        if kind.is_soil:
            mesh = drawn.of(kind)
            if mesh.surface.casts:
                add_soil(scene, mesh, plant)
            continue
        drawn.stand(scene.leaf_rows, kind, plant)
        shading = ground.shading(plant, kind)
        if shading is None:
            drawn.stand(scene.shade_rows, kind, plant)
        else:
            finer.stand(scene.shade_rows, shading, plant)


def write_scene(folder: Path, city: City, plan: SquarePlan, side_m: float, pose: str,
                ground: GroundModels) -> tuple[Path, float]:
    """The scene file of a square, and its relief."""
    scene = Scene(folder, plan, side_m)
    for model in plan.models:
        add_module(scene, city, model)
    add_plants(scene, city, plan.plants, ground)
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
    if not (isinstance(square, dict) and "sum" in square
            and all(isinstance(square.get(key), dict) for key in ("city", "files"))):
        raise BrokenSquare(f"{path} does not describe a square")
    for grain, size in form.grains():
        read_surfaces(folder, grain, size.side)
    for name, digest in file_digests(folder, form).items():
        if square["files"].get(name) != digest:
            raise BrokenSquare(f"{folder / name} is not what was recorded")
    return square


def finished_square(folder: Path, form: Form) -> dict | None:
    """What square.json says of a square, if the square is there and whole."""
    try:
        return read_square(folder, form)
    except (BrokenSquare, FileNotFoundError):
        return None


def record_grain(program: Path, scene: Path, folder: Path, plan: SquarePlan, grain: Grain,
                 margin: int, threads: int) -> None:
    folder.mkdir()
    low = [round(part / grain.point_m) for part in plan.low]
    numbers = (grain.side, grain.point_m, *low, margin, grain.disc, threads)
    subprocess.run([program, scene, folder, *map(str, numbers)], check=True)


def record_square(program: Path, city: City, plan: SquarePlan, out: Path, pose: str,
                  threads: int, form: Form, ground: GroundModels) -> None:
    """Records into a folder of another name, which takes the square's name when it is whole."""
    folder = square_folder(out, plan.cell)
    part = folder.with_name(folder.name + ".part")
    shutil.rmtree(part, ignore_errors=True)
    part.mkdir()
    scene, relief = write_scene(part, city, plan, form.cell_m, pose, ground)
    borders = {name: border_points(relief, grain.point_m) for name, grain in form.grains()}
    for name, grain in form.grains():
        record_grain(program, scene, part / name, plan, grain, borders[name], threads)
    scene.unlink()
    write_json(part / SQUARE, {
        "cell": plan.cell, "low_m": plan.low.tolist(), "sum": plan.sum, "city": city.identity,
        "relief_m": relief, "border_points": borders, "pose": pose,
        "files": file_digests(part, form)})
    shutil.rmtree(folder, ignore_errors=True)
    part.rename(folder)


def described(city: City, squares: list[tuple[int, int]], form: Form, pose: str,
              ground: GroundModels) -> dict:
    return {"city": city.identity, "squares": squares, "form": form.as_json(), "pose": pose,
            "wind": WIND._asdict(),
            "ground_models": ground.listed(),
            "program": {"version": PROGRAM_VERSION, "sha256": program_digest()}}


def write_whole(path: Path, text: str) -> None:
    """Writes the file whole or not at all."""
    part = path.with_name(path.name + ".part")
    part.write_text(text)
    part.replace(path)


def write_json(path: Path, data: dict) -> None:
    write_whole(path, json.dumps(data))


def record(release: Path, out: Path, squares, pose: str, threads: int, form: Form = FULL_FORM,
           ground_folder: Path | None = None) -> list[tuple[tuple[int, int], str]]:
    """Records the squares into `out`; says of each whether it was recorded or left unchanged."""
    if out.resolve().is_relative_to(release.resolve()):
        raise RecordError(f"{out} is inside the release, which is never written")
    if pose not in POSES:
        raise RecordError(f"the pose {pose} is not one of {', '.join(POSES)}")
    squares = list(dict.fromkeys(squares))
    city = City(release)
    ground = (NO_GROUND_MODELS if ground_folder is None
              else read_ground_models(ground_folder, city))
    plans = [plan_square(city, cell, form, pose, ground.listed()) for cell in squares]
    out.mkdir(parents=True, exist_ok=True)
    (out / RECORD).unlink(missing_ok=True)
    outcomes = []
    with tempfile.TemporaryDirectory(prefix="sun-record-") as temporary:
        program = compile_recorder(Path(temporary))
        for plan in plans:
            folder = square_folder(out, plan.cell)
            square = finished_square(folder, form)
            if square is None or square["sum"] != plan.sum:
                record_square(program, city, plan, out, pose, threads, form, ground)
                outcome = "recorded"
            else:
                write_json(folder / SQUARE, {**square, "city": city.identity})
                outcome = "unchanged"
            print(f"square {plan.cell[0]},{plan.cell[1]}: {outcome}", file=sys.stderr, flush=True)
            outcomes.append((plan.cell, outcome))
    write_json(out / RECORD, described(city, squares, form, pose, ground))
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
    parser.add_argument("--ground-models", type=Path, metavar="DIR")
    arguments = parser.parse_args(argv)
    try:
        record(arguments.release, arguments.out, arguments.squares, arguments.pose,
               max(1, arguments.threads), ground_folder=arguments.ground_models)
    except (RecordError, ReleaseError, OSError, ValueError, KeyError, IndexError,
            subprocess.CalledProcessError) as error:
        print(f"record: {type(error).__name__}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

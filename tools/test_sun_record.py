"""Tests for tools/sun_record/ and the rule of what the game casts (tools/plant_shadows/release.py),
on a small made-up city. Run: python3 -B tools/test_sun_record.py

The made-up squares are 3.2 m a side in the grid of the real ones, so (0, 0) covers 28 to 31.2 m
right and 18 to 21.2 m up in the sun plane. Things are placed by where they stand in that plane: a
thing and its shadow have the same place there. The city needs no install; gcc is needed.
"""

from contextlib import redirect_stderr
from pathlib import Path
from unittest import mock
import hashlib
import io
import json
import math
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

import numpy as np

TOOLS = Path(__file__).resolve().parent
sys.path[:0] = [str(TOOLS / "sun_record"), str(TOOLS / "plant_shadows"), str(TOOLS)]
import check_garden_layout  # noqa: E402
from check_garden_layout import turning_nodes  # noqa: E402
import pack  # noqa: E402
import record  # noqa: E402
import release  # noqa: E402

RIGHT = np.array((2.0, 0.0, 3.0)) / math.sqrt(13.0)
TO_SUN = np.array((-3.0, 5.0, 2.0)) / math.sqrt(38.0)
UP = np.cross(TO_SUN, RIGHT)
SUN_RADIUS = 0.0093 / 2
SIDE, POINT_M, CELL_M = 320, 0.01, 3.2
CORNER = (28.0, 18.0)
FORM = record.Form(CELL_M, record.Grain(SIDE, POINT_M, 256), record.Grain(SIDE // 5, 0.05, 64))
CELLS = ((0, 0), (1, 0))
STONE = {"name": "stone", "doubleSided": True}


def at(u, v, up):
    """The city point `up` metres over the deck that stands at (u, v) in the sun plane."""
    w = (up - v * UP[1]) / TO_SUN[1]
    return u * RIGHT + v * UP + w * TO_SUN


def place_of(column, row):
    """The sun plane's (u, v) of a point of square (0, 0)."""
    return CORNER[0] + (column + 0.5) * POINT_M, CORNER[1] + (row + 0.5) * POINT_M


def point_at(u, v):
    """The column and row of square (0, 0) whose point holds (u, v)."""
    return int((u - CORNER[0]) / POINT_M), int((v - CORNER[1]) / POINT_M)


def sheet(west, east, south, north, up):
    """A level rectangle of two triangles, its front up, placed by its corners in the sun plane."""
    a, b, c, d = at(west, south, up), at(east, south, up), at(east, north, up), at(west, north, up)
    return np.array([a, b, c, a, c, d])


def wall(west, east, v, bottom, top):
    """An upright rectangle along the sun plane's right, which is level."""
    a, b = at(west, v, bottom), at(east, v, bottom)
    rise = np.array((0.0, top - bottom, 0.0))
    return np.array([a, b, b + rise, a, b + rise, a + rise])


def turned_over(corners):
    return corners.reshape(-1, 3, 3)[:, ::-1].reshape(-1, 3)


# ---- files --------------------------------------------------------------------------------------


def bc7_block(opaque: bool) -> bytes:
    """A BC7 block (mode 6) of one colour, wholly opaque or wholly clear."""
    bits, place = 1 << 6, 7
    for channel in (127,) * 6 + ((127, 127) if opaque else (0, 0)):
        bits |= channel << place
        place += 7
    if opaque:
        bits |= 0b11 << place
    return bits.to_bytes(16, "little")


def ktx2_left_half_clear(width=8, height=8, packing=0) -> bytes:
    """A BC7 picture whose left half is clear and right half opaque."""
    level = b"".join(bc7_block(column >= width // 8) for _ in range(height // 4)
                     for column in range(width // 4))
    stored = level
    if packing == release.KTX2_ZSTD:
        from compression import zstd

        stored = zstd.compress(level)
    header = release.KTX2_MAGIC + struct.pack("<9I", 145, 1, width, height, 0, 0, 1, 1, packing)
    header += struct.pack("<4I2Q", 0, 0, 0, 0, 0, 0)
    return header + struct.pack("<3Q", len(header) + 24, len(stored), len(level)) + stored


def cut_material(uri="maps/leaf.ktx2", mode="MASK"):
    """A material and what it needs of the document for its picture."""
    return {"name": "leaf", "alphaMode": mode, "doubleSided": True,
            "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}, uri


class Piece:
    """One node with one mesh of one primitive."""

    def __init__(self, corners, material=STONE, node="stonework", mesh="stonework", uv=None,
                 weights=None, picture=None, translation=None, parent=None, scale=None,
                 normalized=False):
        self.corners, self.material, self.node, self.mesh = corners, material, node, mesh
        self.uv, self.weights, self.picture = uv, weights, picture
        self.translation, self.parent = translation, parent
        self.scale, self.normalized = scale, normalized


def glb(*pieces) -> bytes:
    document = {"asset": {"version": "2.0"}, "nodes": [], "meshes": [], "materials": [],
                "accessors": [], "bufferViews": [], "textures": [], "images": [], "samplers": []}
    binary = b""

    def stored(values, kind):
        nonlocal binary
        values = np.asarray(values, "<f4")
        document["bufferViews"].append({"buffer": 0, "byteOffset": len(binary),
                                        "byteLength": values.nbytes})
        document["accessors"].append({
            "bufferView": len(document["bufferViews"]) - 1, "componentType": 5126,
            "count": len(values), "type": kind, "min": values.min(axis=0).tolist(),
            "max": values.max(axis=0).tolist()})
        binary += values.tobytes()
        return len(document["accessors"]) - 1

    for number, piece in enumerate(pieces):
        attributes = {"POSITION": stored(piece.corners, "VEC3")}
        if piece.normalized:
            document["accessors"][attributes["POSITION"]]["normalized"] = True
        if piece.uv is not None:
            attributes["TEXCOORD_0"] = stored(piece.uv, "VEC2")
        if piece.weights is not None:
            attributes["TEXCOORD_1"] = stored(piece.weights, "VEC2")
        material = dict(piece.material)
        if piece.picture is not None:
            document["images"].append({"uri": piece.picture, "mimeType": "image/ktx2"})
            document["textures"].append({"source": len(document["images"]) - 1})
            material["pbrMetallicRoughness"] = {
                **material.get("pbrMetallicRoughness", {}),
                "baseColorTexture": {"index": len(document["textures"]) - 1}}
        document["materials"].append(material)
        document["meshes"].append({"name": piece.mesh, "primitives": [
            {"attributes": attributes, "material": number}]})
        node = {"name": piece.node, "mesh": number}
        if piece.translation is not None:
            node["translation"] = list(piece.translation)
        if piece.scale is not None:
            node["scale"] = list(piece.scale)
        document["nodes"].append(node)
        if piece.parent is not None:
            document["nodes"][piece.parent].setdefault("children", []).append(number)
    children = {child for node in document["nodes"] for child in node.get("children", ())}
    document["scenes"] = [{"nodes": [n for n in range(len(pieces)) if n not in children]}]
    document["buffers"] = [{"byteLength": len(binary)}]
    text = json.dumps({key: value for key, value in document.items() if value != []}).encode()
    text += b" " * (-len(text) % 4)
    total = 12 + 8 + len(text) + 8 + len(binary)
    return (struct.pack("<4sII", b"glTF", 2, total) + struct.pack("<I4s", len(text), b"JSON")
            + text + struct.pack("<I4s", len(binary), b"BIN\0") + binary)


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def write_files(folder: Path, files: dict):
    for name, data in files.items():
        path = folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)


def city_sums(release_folder: Path):
    """What a record says of the city it was made for, hashed here on its own."""
    return {"register": sha256((release_folder / "city/release-2c4e6706/parts.json").read_bytes()),
            "gardens": sha256((release_folder / "gardens/SHA256SUMS").read_bytes())}


def seal(folder: Path):
    lines = [f"{sha256(path.read_bytes())}  {path.relative_to(folder).as_posix()}\n"
             for path in sorted(folder.rglob("*"))
             if path.is_file() and path.name != "SHA256SUMS"]
    (folder / "SHA256SUMS").write_text("".join(lines))


class Species:
    """A plant model for each tier, and its bounds in mesh units."""

    def __init__(self, models: dict, radius, base, height):
        self.models = models
        self.bounds = {"radius": radius, "base": base, "height": height}


def plant(species, east_up_south, wide=1.0, high=1.0, yaw=0.0, ident=None):
    east, up, south = (float(part) for part in east_up_south)
    tiers = ("close", "detail", "distance")
    return {"id": ident or species, "species": species, "east": east, "south": south, "yaw": yaw,
            "elevation": {tier: up for tier in tiers},
            "scale": {tier: [wide, high] for tier in tiers}}


class City:
    """A release made of the given modules and plants."""

    def __init__(self, modules: dict, plants=(), species=None, maps=None, plan=(),
                 gardens_of=None):
        self.modules, self.plants = modules, list(plants)
        self.species, self.maps, self.plan = species or {}, maps or {}, list(plan)
        self.gardens_of = gardens_of

    def write(self, folder: Path) -> Path:
        parts = [{"id": name, "translation": [0.0, 0.0, 0.0],
                  "detail": {"file": f"../modules/detail/{name}.glb", "sha256": sha256(data)}}
                 for name, data in self.modules.items()]
        register = json.dumps({"parts": parts}).encode()
        files = {"city/release-2c4e6706/parts.json": register,
                 **{f"city/modules/detail/{name}.glb": data for name, data in self.modules.items()},
                 **{f"city/modules/maps/{name}": data for name, data in self.maps.items()},
                 "gardens/subtractions.json": json.dumps({"detail": self.plan}).encode()}
        for name, data in self.maps.items():
            for tier in ("close", "detail"):
                files[f"gardens/species/{tier}/maps/{name}"] = data
        for name, species in self.species.items():
            for tier, data in species.models.items():
                files[f"gardens/species/{tier}/{name}.glb"] = data
        layout = {"format": 1, "city": self.gardens_of or sha256(register),
                  "species": {name: {tier: species.bounds for tier in species.models}
                              for name, species in self.species.items()},
                  "plants": self.plants}
        files["gardens/garden-layout.json"] = json.dumps(layout).encode()
        write_files(folder, files)
        seal(folder / "city")
        seal(folder / "gardens")
        return folder


# ---- the made-up city ---------------------------------------------------------------------------

FLOOR = sheet(10, 50, 0, 40, 0.0)
WALL = wall(28.2, 29.4, 19.0, 0.0, 3.0)
ROOF_TOP = sheet(30.0, 31.0, 18.4, 19.4, 1.5)
ROOF_UNDERSIDE = turned_over(ROOF_TOP - (0.0, 0.2, 0.0))
BACK_TO_THE_SUN = turned_over(sheet(29.0, 29.4, 18.2, 18.5, 1.0))
POND = sheet(29.7, 30.1, 20.0, 20.4, 2.0)
STANDING = [FLOOR, WALL, ROOF_TOP, ROOF_UNDERSIDE]
BUSH_AT, BUSH_UP = (30.6, 20.6), 6.0
CUT_AT, CUT_UP = (30.6, 19.85), 6.0
BED_AT, BED_UP = (28.5, 18.4), 0.4


def leaf_quad(half, up):
    """A level leaf in mesh units, centred over the model's origin."""
    a, b, c, d = (-half, up, -half), (half, up, -half), (half, up, half), (-half, up, half)
    return np.array([a, d, c, a, c, b])


def rooted_under(u_v, up):
    """Where a plant stands whose leaf `up` metres over its root is at (u, v) in the sun plane."""
    return at(*u_v, up) - (0.0, up, 0.0)


def upright(corners, **extra):
    return glb(Piece(corners, weights=np.tile((1.0, 0.0), (len(corners), 1)), **extra))


def left_half_uv():
    """The corners of `leaf_quad` over the picture, its west (-x) edge at the picture's left."""
    a, b, c, d = (0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)
    return np.array([a, d, c, a, c, b])


def bush_species():
    model = upright(leaf_quad(0.25, 1.0))
    return Species({"close": model, "detail": model}, 0.36, 0.0, 1.0)


def cut_species():
    """A leaf whose close model is cut out by its picture and whose detail model is whole."""
    material = {"name": "leaf", "alphaMode": "MASK", "doubleSided": True}
    close = upright(leaf_quad(0.2, 1.0), material=material, uv=left_half_uv(),
                    picture="maps/leaf.ktx2")
    return Species({"close": close, "detail": upright(leaf_quad(0.2, 1.0))}, 0.29, 0.0, 1.0)


def bed_species():
    model = upright(sheet(28.2, 28.8, 18.2, 18.6, BED_UP) - rooted_under(BED_AT, BED_UP))
    return Species({"close": model, "detail": model}, 1.0, 0.0, 0.5)


def turning_engine(u, v):
    return glb(Piece(sheet(u - 0.3, u + 0.3, v - 0.3, v + 0.3, 5.0), node="north-flywheel"),
               Piece(sheet(u + 0.4, u + 0.6, v - 0.1, v + 0.1, 5.0), node="spoke", parent=0))


def made_up_city():
    town = glb(*(Piece(corners) for corners in STANDING),
               Piece(BACK_TO_THE_SUN, {"name": "stone"}),
               Piece(POND, {"name": release.STILL_WATER, "alphaMode": "BLEND"}))
    species = {"bush": bush_species(), "cutleaf": cut_species(), "bed-earth-a": bed_species()}
    plants = [plant("bush", rooted_under(BUSH_AT, BUSH_UP), high=BUSH_UP),
              plant("cutleaf", rooted_under(CUT_AT, CUT_UP), high=CUT_UP),
              plant("bed-earth-a", rooted_under(BED_AT, BED_UP))]
    return City({"town": town, "engine": turning_engine(12.0, 5.0)}, plants, species,
                {"leaf.ktx2": ktx2_left_half_clear()})


# ---- an independent count of rays ---------------------------------------------------------------


def hits(origin, directions, corners):
    """For each direction, how far the ray goes to each triangle; inf where it misses."""
    triangles = corners.reshape(-1, 3, 3)
    first = triangles[:, 1] - triangles[:, 0]
    second = triangles[:, 2] - triangles[:, 0]
    across = np.cross(directions[:, None], second[None])
    determinant = (first[None] * across).sum(-1)
    determinant = np.where(np.abs(determinant) < 1e-12, np.nan, determinant)
    offset = origin - triangles[:, 0]
    u = (offset[None] * across).sum(-1) / determinant
    turned = np.cross(offset, first)
    v = (directions @ turned.T) / determinant
    far = (second * turned).sum(-1) / determinant
    slack = 1e-9  # A ray through the edge that two triangles share meets the sheet.
    with np.errstate(invalid="ignore"):
        inside = (u >= -slack) & (v >= -slack) & (u + v <= 1 + slack)
        return np.where(inside & (far > 0), far, np.inf)


def surfaces_under(u, v, standing):
    """The heights towards the sun of what stands at (u, v), highest first."""
    origin = u * RIGHT + v * UP + 500.0 * TO_SUN
    found = hits(origin, -TO_SUN[None], standing)[0]
    return [float(origin @ TO_SUN - far) for far in sorted(found[np.isfinite(found)])]


def share_of_sun(u, v, w, throwers):
    """The share of the sun's disc that the point at (u, v, w) sees past the throwers."""
    rings, spokes = 40, 60
    radius = SUN_RADIUS * np.sqrt((np.arange(rings) + 0.5) / rings)
    turn = (np.arange(spokes) + 0.5) * 2 * math.pi / spokes
    aside = (radius[:, None] * np.cos(turn)).ravel()
    above = (radius[:, None] * np.sin(turn)).ravel()
    directions = TO_SUN + aside[:, None] * RIGHT + above[:, None] * UP
    origin = u * RIGHT + v * UP + w * TO_SUN
    far = hits(origin, directions, throwers)
    return 1.0 - np.mean(((far > 0.03) & np.isfinite(far)).any(axis=1))


def mean_pose(corners, root, height, bend=1.0):
    """garden_position of garden_motion.wesl with the sway at its constant part and all sines and
    the pulse at zero, written here on its own."""
    moved = []
    for point in corners:
        h = max(0.0, point[1] - root[1])
        t = min(max((height - 1.8) / 2.0, 0.0), 1.0)
        tree = t * t * (3 - 2 * t)
        strength = 0.134 + (0.022 - 0.134) * tree
        east, south = 0.91 * 0.64 * strength * h * bend, 0.34 * 0.64 * strength * h * bend
        dip = math.sqrt(max(0.0, h * h - east * east - south * south)) - h
        moved.append(point + (east, dip, south))
    return np.array(moved)


def mean_pose_hanging(corners, root, height, yaw):
    """hanging_position of garden_motion.wesl with the sway at its constant part, every sine and
    the pulse at zero, written here on its own."""
    outward = np.array((math.sin(yaw), math.cos(yaw)))
    moved = []
    for point in corners:
        h = abs(point[1] - root[1])
        strength = 0.063 / math.sqrt(max(0.25, height))
        push = np.array((0.91, 0.34)) * 0.64 * strength * h
        outward_part = push @ outward
        folded = max(0.0, outward_part) ** 2 / np.linalg.norm(push)
        push = push + (folded - outward_part) * outward
        kept = h - math.sqrt(max(0.0, h * h - push @ push))
        moved.append(point + (push[0], math.copysign(kept, root[1] - point[1]), push[1]))
    return np.array(moved)


def placed_leaf(half, root, up):
    return leaf_quad(half, 1.0) * (1.0, up, 1.0) + root


# ---- the city of the edge rules -----------------------------------------------------------------


def floor_w(v):
    """The height towards the sun of the floor at up = v of the sun plane."""
    return -v * UP[1] / TO_SUN[1]


# A face that rises 12 m towards the sun for each metre to the right, lit at 5 degrees.
STEEP_WEST, STEEP_SLOPE, STEEP_W = 28.2, 12.0, floor_w(18.5) + 1.0


def steep_w(u):
    return STEEP_W + STEEP_SLOPE * (u - STEEP_WEST)


def steep_face():
    a, b, c, d = (u * RIGHT + v * UP + steep_w(u) * TO_SUN
                  for u, v in ((28.2, 18.2), (28.36, 18.2), (28.36, 18.8), (28.2, 18.8)))
    return np.array([a, b, c, a, c, d])


# 7 cm towards the sun over the floor; its east edge 2 mm short of the middle of a column.
LOW_EAST, LOW_UP = 29.203, 0.06
# 12 cm towards the sun over the floor.
NEAR_UP = 0.10
# Five slabs, 12 cm apart along the sun and each 5 cm thick: with the floor, six surfaces that lie
# 10 cm or more under one another. They end at v = STACK_END.
STACK_END = 20.0
STACK_TOPS = [2.0 + number * 0.12 * TO_SUN[1] for number in range(5)]
STACK = [face for up in STACK_TOPS
         for face in (sheet(30.2, 31.0, 19.4, STACK_END, up),
                      turned_over(sheet(30.2, 31.0, 19.4, STACK_END, up - 0.05 * TO_SUN[1])))]
RULES = [FLOOR, steep_face(), sheet(28.9, LOW_EAST, 19.0, 19.4, LOW_UP),
         sheet(29.6, 30.0, 19.0, 19.4, NEAR_UP), *STACK]


def rules_city():
    return City({"town": glb(*(Piece(corners) for corners in RULES))})


# ---- the city of the swayed plants --------------------------------------------------------------

# Where each plant's leaf rests in the sun plane, how high it is, and the plant's own height.
IVY = {"east": ((29.0, 18.7), math.pi / 2), "west": ((30.2, 18.7), -math.pi / 2)}
IVY_LEAF_UP, IVY_M = 0.5, 4.0
HERBS = {"low": ((29.0, 20.4), 1.0), "mid": ((30.2, 20.4), 2.8)}
HERB_BEND = 0.5


def ivy_root(where):
    return at(*IVY[where][0], IVY_LEAF_UP) + (0.0, IVY_M, 0.0)


def ivy_species():
    model = upright(leaf_quad(0.25, -1.0))
    return Species({"close": model, "detail": model}, 0.36, -1.0, 1.0)


def herb_species():
    corners = leaf_quad(0.25, 1.0)
    model = glb(Piece(corners, weights=np.tile((HERB_BEND, 0.0), (len(corners), 1))))
    return Species({"close": model, "detail": model}, 0.36, 0.0, 1.0)


def swayed_city():
    plants = [plant("ivy", ivy_root(where), high=IVY_M, yaw=yaw, ident=where)
              for where, (_, yaw) in IVY.items()]
    plants += [plant("herb", rooted_under(u_v, high), high=high, ident=name)
               for name, (u_v, high) in HERBS.items()]
    return City({"town": glb(Piece(FLOOR))}, plants,
                {"ivy": ivy_species(), "herb": herb_species()})


# ---- the city of the finer ground models ---------------------------------------------------------

# Where the middle of each crown lies in the sun plane, and the plant's own height.
CROWNS = {"tall": ((28.9, 19.4), 3.0), "small": ((30.5, 19.4), 1.9), "two": ((28.9, 20.6), 2.0)}
CROWN_HALF, SLIT_HALF = 0.5, 0.05


def strip(west, east, half=CROWN_HALF):
    """A level part of a leaf in mesh units, from `west` to `east`, a metre over the root."""
    a, b = (west, 1.0, -half), (east, 1.0, -half)
    c, d = (east, 1.0, half), (west, 1.0, half)
    return np.array([a, d, c, a, c, b])


def crown_model():
    return upright(leaf_quad(CROWN_HALF, 1.0))


def slit_model(half=CROWN_HALF, **extra):
    """The crown with a slit along its middle, its sides `half` from it."""
    return upright(np.concatenate([strip(-half, -SLIT_HALF), strip(SLIT_HALF, half)]), **extra)


def crown_species():
    return Species({"close": crown_model(), "detail": crown_model()}, 0.71, 0.0, 1.0)


def crown_plant(name, species="crown"):
    u_v, high = CROWNS[name]
    return plant(species, rooted_under(u_v, high), high=high, ident=name)


def crown_city(*names, species=("crown",)):
    plants = [crown_plant(name) for name in names or CROWNS]
    return City({"town": glb(Piece(FLOOR))}, plants, {name: crown_species() for name in species})


def finer_folder(folder: Path, files: dict):
    """The folder of finer models that holds `files`; None, as without the option, for none."""
    if not files:
        return None
    write_files(folder, files)
    return folder


def beside_the_slit(name, east):
    """The sun plane's (u, v) of the middle of the point `east` mesh metres from a crown's middle,
    and the crown's height."""
    u_v, high = CROWNS[name]
    u, v = at(*u_v, high) @ RIGHT + east * RIGHT[0], at(*u_v, high) @ UP + east * UP[0]
    return place_of(*point_at(u, v)), high


class Recorded(unittest.TestCase):
    """One record of the made-up city, shared by the tests that only read it."""

    city = staticmethod(made_up_city)
    pose = "mean"
    cells = CELLS
    finer: dict = {}  # The files of --ground-models; none without the option.

    @classmethod
    def setUpClass(cls):
        cls.scratch = tempfile.TemporaryDirectory()
        cls.folder = Path(cls.scratch.name)
        cls.release = cls.city().write(cls.folder / "release")
        cls.out = cls.folder / "record"
        cls.ground_models = finer_folder(cls.folder / "finer", cls.finer)
        cls.outcomes = record.record(cls.release, cls.out, cls.cells, cls.pose, 4, FORM,
                                     cls.ground_models)

    @classmethod
    def tearDownClass(cls):
        cls.scratch.cleanup()

    def surfaces(self, cell=(0, 0), grain="fine"):
        side = dict(FORM.grains())[grain].side
        return record.read_surfaces(record.square_folder(self.out, cell), grain, side)

    def value(self, name, u, v):
        column, row = point_at(u, v)
        return self.surfaces()[name][row, column]

    def share(self, name, u, v):
        return self.value(name, u, v) / 255.0

    def assert_share_as_counted(self, name, surface, u, v, throwers, standing=STANDING):
        """The recorded share at the point that holds (u, v), against the rays from its middle."""
        u, v = place_of(*point_at(u, v))
        w = surfaces_under(u, v, np.concatenate(standing))[surface]
        counted = share_of_sun(u, v, w, throwers)
        self.assertAlmostEqual(self.share(name, u, v), counted, delta=0.03,
                               msg=f"{name} at {u:.3f}, {v:.3f}: counted {counted:.3f}")
        return counted


class TheSharesOfTheSun(Recorded):
    def test_the_walls_soft_edge_on_the_floor_is_as_counted(self):
        far_edge = 19.0 + 3.0 * UP[1]
        soft = [self.assert_share_as_counted("share1", 0, 28.8, far_edge + off,
                                             np.concatenate(STANDING))
                for off in (0.005, 0.012, 0.02, 0.06)]
        self.assertTrue(any(0.2 < share < 0.9 for share in soft), soft)
        self.assertEqual(soft[-1], 1.0)

    def test_the_floor_behind_the_walls_edge_is_the_second_surface(self):
        far_edge = 19.0 + 3.0 * UP[1]
        soft = [self.assert_share_as_counted("share2", 1, 28.8, far_edge - off,
                                             np.concatenate(STANDING))
                for off in (0.005, 0.012)]
        self.assertTrue(any(0.05 < share < 0.8 for share in soft), soft)

    def test_the_roofs_edge_is_as_counted(self):
        for u, v in ((30.5, 19.405), (30.5, 19.42), (29.99, 19.0), (29.95, 19.0)):
            with self.subTest(u=u, v=v):
                self.assert_share_as_counted("share1", 0, u, v, np.concatenate(STANDING))

    def test_deep_under_the_roof_the_second_surface_is_its_underside_which_no_sun_reaches(self):
        heights = surfaces_under(*place_of(*point_at(30.5, 18.9)), np.concatenate(STANDING))
        self.assertAlmostEqual(self.value("second", 30.5, 18.9), heights[1], places=2)
        self.assertEqual(self.value("share2", 30.5, 18.9), 0)

    def test_under_the_roofs_edge_the_second_surface_is_the_floor_that_the_sun_still_reaches(self):
        u, v = place_of(*point_at(30.5, 19.3951))
        heights = surfaces_under(u, v, np.concatenate(STANDING))
        self.assertAlmostEqual(self.value("second", u, v), heights[-1], places=2)
        self.assertGreater(self.value("share2", u, v), 255 * 0.02)


class ThePlants(Recorded):
    def bush(self):
        root = rooted_under(BUSH_AT, BUSH_UP)
        return mean_pose(placed_leaf(0.25, root, BUSH_UP), root, BUSH_UP)

    def test_the_leaf_stands_where_the_mean_pose_of_the_games_wind_puts_it(self):
        corners = self.bush()
        u, v = corners.mean(axis=0) @ RIGHT, corners.mean(axis=0) @ UP
        level = corners[0][1]
        self.assertGreater(np.linalg.norm((u - BUSH_AT[0], v - BUSH_AT[1])), 0.03)
        for off_u, off_v in ((0.0, 0.0), (0.2, 0.0), (-0.2, 0.0), (0.0, 0.2), (0.0, -0.2)):
            with self.subTest(off_u=off_u, off_v=off_v):
                middle_u, middle_v = place_of(*point_at(u + off_u, v + off_v))
                self.assertAlmostEqual(self.value("leaf", middle_u, middle_v),
                                       at(middle_u, middle_v, level) @ TO_SUN, delta=0.01)

    def test_the_plants_share_over_its_soft_edge_is_as_counted(self):
        corners = self.bush()
        centre = corners.mean(axis=0)
        middle = np.array((centre @ RIGHT, centre @ UP))
        half = 0.25 * np.array((RIGHT[0], UP[0]))  # To the leaf's +x edge.
        shares = []
        for off in (-0.04, -0.015, 0.0, 0.015, 0.04):
            u, v = place_of(*point_at(*(middle + half + off * half / np.linalg.norm(half))))
            counted = share_of_sun(u, v, surfaces_under(u, v, FLOOR)[0], corners)
            self.assertAlmostEqual(self.share("plants", u, v), counted, delta=0.03,
                                   msg=f"{off}: counted {counted:.3f}")
            shares.append(counted)
        self.assertTrue(any(0.2 < share < 0.8 for share in shares), shares)

    def test_a_cut_out_leaf_is_cut_by_its_pictures_alpha_in_the_finest_model(self):
        root = rooted_under(CUT_AT, CUT_UP)
        centre = mean_pose(placed_leaf(0.2, root, CUT_UP), root, CUT_UP).mean(axis=0)
        u, v = centre @ RIGHT, centre @ UP
        west, east = place_of(*point_at(u - 0.09, v)), place_of(*point_at(u + 0.09, v))
        self.assertEqual((self.value("leaf", *west), self.share("plants", *west)),
                         (record.NOTHING_M, 1.0))
        self.assertAlmostEqual(self.value("leaf", *east), at(*east, centre[1]) @ TO_SUN,
                               delta=0.01)

    def test_soil_is_a_standing_surface_and_no_leaf(self):
        u, v = place_of(*point_at(*BED_AT))
        self.assertAlmostEqual(self.value("first", u, v), at(u, v, BED_UP) @ TO_SUN, places=3)
        self.assertEqual(self.value("leaf", u, v), record.NOTHING_M)
        self.assertEqual(self.value("plants", u, v), 255)


class WhatThrowsNothing(Recorded):
    def assert_bare_floor(self, u, v):
        u, v = place_of(*point_at(u, v))
        self.assertAlmostEqual(self.value("first", u, v), surfaces_under(u, v, FLOOR)[0], places=3)
        self.assertEqual(self.value("share1", u, v), 255)

    def test_the_ponds_still_water_is_no_surface_and_throws_nothing(self):
        self.assert_bare_floor(29.9, 20.2)

    def test_a_one_sided_surface_with_its_back_to_the_sun_is_let_through(self):
        self.assert_bare_floor(29.2, 18.35)


class TheCoarseCopy(Recorded):
    def test_it_covers_the_same_ground_recorded_at_five_centimetres(self):
        coarse = self.surfaces(grain="coarse")
        self.assertEqual(coarse["first"].shape, (SIDE // 5, SIDE // 5))
        column, row = int((29.9 - CORNER[0]) / 0.05), int((20.2 - CORNER[1]) / 0.05)
        u, v = CORNER[0] + (column + 0.5) * 0.05, CORNER[1] + (row + 0.5) * 0.05
        self.assertAlmostEqual(coarse["first"][row, column], surfaces_under(u, v, FLOOR)[0],
                               places=3)


class TheStillPose(Recorded):
    pose = "still"

    def test_still_records_the_plants_unbent(self):
        root = rooted_under(BUSH_AT, BUSH_UP)
        corners = placed_leaf(0.25, root, BUSH_UP)
        in_plane = np.stack([corners @ RIGHT, corners @ UP], axis=1)
        westmost = in_plane[in_plane[:, 0].argmin()]
        inwards = in_plane.mean(axis=0) - westmost
        inwards /= np.linalg.norm(inwards)
        self.assertNotEqual(self.value("leaf", *(westmost + 0.03 * inwards)), record.NOTHING_M)
        self.assertEqual(self.value("leaf", *(westmost - 0.03 * inwards)), record.NOTHING_M)


class TheRulesOfTheEdges(Recorded):
    city = staticmethod(rules_city)

    def block(self, name, u, south, north):
        """One column of values, from south to north of the sun plane."""
        column, first_row = point_at(u, south)
        return self.surfaces()[name][first_row:point_at(u, north)[1], column]

    def test_a_steep_lit_face_does_not_shade_itself(self):
        for u in (28.235, 28.265, 28.295, 28.325):
            with self.subTest(u=u):
                middle = place_of(*point_at(u, 18.5))[0]
                self.assertAlmostEqual(self.value("first", u, 18.5), steep_w(middle), places=3)
                self.assertEqual(self.block("share1", u, 18.3, 18.7).min(), 255)

    def test_a_thrower_within_fifteen_centimetres_is_shaved_by_a_point_at_its_edge(self):
        beside = LOW_EAST + 0.002
        u, v = place_of(*point_at(beside, 19.2))
        self.assertAlmostEqual(self.value("first", u, v), surfaces_under(u, v, FLOOR)[0], places=3)
        self.assertEqual(self.block("share1", beside, 19.05, 19.35).min(), 255)

    def test_a_thrower_within_fifteen_centimetres_still_shades_inside_its_edge(self):
        u, v = place_of(*point_at(29.8, 19.2))
        under = surfaces_under(u, v, np.concatenate(RULES))
        self.assertAlmostEqual(self.value("second", u, v), under[1], places=3)
        self.assertEqual(self.value("share2", u, v), 0)

    def test_the_lowest_of_six_layers_that_the_sun_reaches_is_the_second_surface(self):
        u, v = place_of(*point_at(30.6, STACK_END - 0.005))
        under = surfaces_under(u, v, np.concatenate(RULES))
        self.assertEqual(len(under), 11)  # Five slabs of two faces, and the floor.
        self.assertAlmostEqual(self.value("second", u, v), under[-1], places=3)
        self.assert_share_as_counted("share2", -1, u, v, np.concatenate(RULES), standing=RULES)

    def test_a_surface_within_ten_centimetres_under_another_is_passed_over(self):
        u, v = place_of(*point_at(30.6, 19.7))
        under = surfaces_under(u, v, np.concatenate(RULES))
        self.assertAlmostEqual(self.value("second", u, v), under[2], places=3)
        self.assertEqual(self.value("share2", u, v), 0)


class SwayedPlants(Recorded):
    city = staticmethod(swayed_city)

    def assert_leaf_stands_at(self, corners):
        """The recorded leaf is where the level quad `corners` of `leaf_quad` is: there 1.2 cm
        inside the middle of each of its edges, not there 1.2 cm outside, and at its height."""
        level = corners[0][1]
        quad = np.stack([corners @ RIGHT, corners @ UP], axis=1)[[0, 1, 2, 5]]
        centre = quad.mean(axis=0)
        for start, end in zip(quad, np.roll(quad, -1, axis=0)):
            middle, along = (start + end) / 2, (end - start) / np.linalg.norm(end - start)
            out = np.array((along[1], -along[0]))
            out *= np.sign(out @ (middle - centre))
            inside = place_of(*point_at(*(middle - 0.012 * out)))
            outside = place_of(*point_at(*(middle + 0.012 * out)))
            self.assertAlmostEqual(self.value("leaf", *inside), at(*inside, level) @ TO_SUN,
                                   delta=2e-4)
            self.assertEqual(self.value("leaf", *outside), record.NOTHING_M)

    def test_a_hanging_plant_sways_below_its_root_and_folds_off_the_rock(self):
        for where, (_, yaw) in IVY.items():
            with self.subTest(where):
                root = ivy_root(where)
                corners = placed_leaf(0.25, root, 0.0) - (0.0, IVY_M, 0.0)
                self.assert_leaf_stands_at(mean_pose_hanging(corners, root, IVY_M, yaw))

    def test_low_and_middling_plants_sway_by_their_height_and_their_bend_weight(self):
        for name, (u_v, high) in HERBS.items():
            with self.subTest(name):
                root = rooted_under(u_v, high)
                corners = placed_leaf(0.25, root, high)
                self.assert_leaf_stands_at(mean_pose(corners, root, high, HERB_BEND))


# ---- joined squares -----------------------------------------------------------------------------

BEAM = sheet(20, 45, 19.0, 19.5, 3.0)
# It ends where the two squares meet.
EAVES = sheet(29.0, 31.2, 20.0, 20.6, 4.0)


# A level leaf of 2.5 m by 2 m whose edges run along the sun plane's right and up. Its plant's root
# lies 90 cm east of the western square, its leaf 25 cm inside it.
CROWN_AT, CROWN_UP, CROWN_YAW = (32.1, 19.3), 2.0, math.atan2(-3.0, 2.0)


def two_squares_city():
    return City({"town": glb(Piece(FLOOR), Piece(BEAM), Piece(EAVES))},
                [plant("bush", rooted_under(CROWN_AT, CROWN_UP), wide=5.0, high=CROWN_UP,
                       yaw=CROWN_YAW)],
                {"bush": bush_species()})


class JoinedSquares(Recorded):
    city = staticmethod(two_squares_city)

    def test_two_joined_squares_give_the_same_values_along_their_common_edge(self):
        west, east = self.surfaces((0, 0)), self.surfaces((1, 0))
        rows = slice(0, point_at(29.0, 19.9)[1])
        for name in record.VALUE_NAMES:
            with self.subTest(name):
                near, far = west[name][rows, -1], east[name][rows, 0]
                np.testing.assert_allclose(near.astype(float), far.astype(float), atol=1e-3)
        self.assertTrue((west["share1"][rows, -1] < 255).any())

    def test_a_plant_rooted_past_the_edge_of_a_square_still_stands_over_it(self):
        west = self.surfaces((0, 0))
        self.assertGreater((west["leaf"][:, -1] != record.NOTHING_M).sum(), 100)
        self.assertGreater((west["plants"][:, -1] < 128).sum(), 100)

    def test_what_stands_past_the_common_edge_shades_the_square_beside_it(self):
        standing = np.concatenate([FLOOR, BEAM, EAVES])
        shares = []
        for column in (0, 1, 3):
            u = CORNER[0] + CELL_M + (column + 0.5) * POINT_M
            _, row = point_at(29.0, 20.3)
            v = place_of(0, row)[1]
            counted = share_of_sun(u, v, surfaces_under(u, v, standing)[0], standing)
            recorded = self.surfaces((1, 0))["share1"][row, column] / 255.0
            self.assertAlmostEqual(recorded, counted, delta=0.03, msg=f"column {column}")
            shares.append(counted)
        self.assertTrue(any(share < 0.9 for share in shares), shares)


class TheBorder(unittest.TestCase):
    def test_it_is_the_suns_radius_times_the_relief_in_whole_points_and_never_under_sixteen(self):
        self.assertEqual(record.border_points(1.0, 0.01), 16)
        self.assertEqual(record.border_points(100.0, 0.01), 47)
        self.assertEqual(record.border_points(100.0, 0.05), 16)


# ---- the rule of what the game casts ------------------------------------------------------------


def surface_of(material):
    document = {"materials": [material], "textures": [{"source": 0}],
                "images": [{"uri": "maps/leaf.ktx2"}]}
    return release.surface_of(document, {"material": 0})


class WhatTheGameCasts(unittest.TestCase):
    def test_glass_and_amber_glass_that_are_opaque_cast_whole(self):
        for name in ("Window | Glass", "Houses | Amber glass"):
            with self.subTest(name):
                self.assertEqual(surface_of({"name": name}), release.Surface(True, False))

    def test_see_through_glass_casts_where_its_alpha_reaches_the_cut_of_the_suns_maps(self):
        for alpha, held in ((0.16, 1), (0.02, 0)):
            with self.subTest(alpha):
                colour = {"baseColorFactor": [1, 1, 1, alpha]}
                surface = surface_of({"name": "Works | Glass", "alphaMode": "BLEND",
                                      "pbrMetallicRoughness": colour})
                picture = release.cut_picture(None, None, {}, b"", surface.cut)
                self.assertEqual(picture.tolist(), [[held]])

    def test_the_ponds_still_water_casts_nothing(self):
        self.assertFalse(surface_of({"name": release.STILL_WATER, "alphaMode": "BLEND"}).casts)

    def test_a_cut_out_is_cut_at_its_cutoff_of_alpha_times_the_base_colours(self):
        cut = surface_of({"alphaMode": "MASK", "alphaCutoff": 0.9, "pbrMetallicRoughness": {
            "baseColorFactor": [1, 1, 1, 0.95], "baseColorTexture": {"index": 0}}}).cut
        alpha = np.array([[255, 200]])
        self.assertEqual(release.held_points(alpha, cut).tolist(), [[1, 0]])

    def test_a_cut_out_picture_is_read_packed_or_not(self):
        for packing in (release.KTX2_PLAIN, release.KTX2_ZSTD):
            with self.subTest(packing):
                alpha = release.alpha_of(ktx2_left_half_clear(packing=packing))
                self.assertEqual(alpha.shape, (8, 8))
                self.assertEqual((alpha[:, :4].max(), alpha[:, 4:].min()), (0, 255))

    def test_a_picture_that_cannot_be_read_is_an_error(self):
        packed = ktx2_left_half_clear(packing=release.KTX2_ZSTD)
        short = release.KTX2_MAGIC + bytes(10)
        garbled = packed[:-8] + bytes(8)
        cut_off = ktx2_left_half_clear()[:-40]
        for picture in (b"not a picture", release.KTX2_MAGIC + bytes(92), short, garbled, cut_off):
            with self.subTest(picture[:4]), self.assertRaises(release.CutOutError):
                release.alpha_of(picture)

    def test_a_moved_picture_is_an_error(self):
        with self.assertRaises(release.CutOutError):
            surface_of({"alphaMode": "MASK", "pbrMetallicRoughness": {"baseColorTexture": {
                "index": 0, "extensions": {"KHR_texture_transform": {}}}}})

    def drawn(self, *pieces):
        document, _ = release.split_glb(glb(*pieces))
        found = release.drawn_primitives(document, np.eye(4), turning_nodes())
        return [mesh["name"] for mesh, _, _ in found]

    def test_hidden_nodes_are_left_out_with_what_hangs_on_them(self):
        corners = sheet(0, 1, 0, 1, 0)
        self.assertEqual(self.drawn(Piece(corners, node="works-vent-1-wisp-00", mesh="card"),
                                    Piece(corners, mesh="on-the-card", parent=0),
                                    Piece(corners, mesh="stays")), ["stays"])

    def test_every_turning_node_is_left_out_with_all_that_hangs_on_it(self):
        corners = sheet(0, 1, 0, 1, 0)
        self.assertEqual(self.drawn(Piece(corners, node="orbit-33", mesh="carriage"),
                                    Piece(corners, node="a-rod", mesh="rod", parent=0),
                                    Piece(corners, mesh="stays")), ["stays"])

    def test_of_parts_that_come_in_levels_only_the_finest_casts(self):
        names = ("kerb-near-1", "kerb-far-1", "stair-lantern-middle", "stair-lantern-near",
                 "tall-window-near-a")
        pieces = [Piece(sheet(0, 1, 0, 1, 0), mesh=name, node=name) for name in names]
        self.assertEqual(sorted(self.drawn(*pieces)),
                         ["kerb-near-1", "stair-lantern-near", "tall-window-near-a"])

    def test_a_one_sided_surface_casts_only_with_its_front_to_the_sun(self):
        front = sheet(0, 1, 0, 1, 0).reshape(-1, 3, 3)
        back = front[:, ::-1]
        self.assertEqual(len(release.facing_the_sun(np.concatenate([front, back]))), 2)

    def test_what_the_gardens_omit_is_not_drawn_and_what_they_replace_is_the_replacement(self):
        whole = glb(Piece(sheet(0, 1, 0, 1, 0)))
        with tempfile.TemporaryDirectory() as scratch:
            plan = [{"module": "omitted", "action": "omit"},
                    {"module": "replaced", "action": "replace",
                     "replacement": "replacements/detail/replaced.glb"}]
            folder = City({"kept": whole, "omitted": whole, "replaced": whole},
                          plan=plan).write(Path(scratch))
            write_files(folder, {"gardens/replacements/detail/replaced.glb": whole})
            seal(folder / "gardens")
            drawn = release.drawn_models(folder, release.read_pins(folder / "gardens"))
            self.assertEqual([(model.module, model.path.parent.parent.name) for model in drawn],
                             [("kept", "modules"), ("replaced", "replacements")])


# ---- the run ------------------------------------------------------------------------------------


class ScratchCity(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.folder = Path(scratch.name)
        self.out = self.folder / "record"

    def record(self, city: City, cells=CELLS, finer: dict | None = None):
        self.release = city.write(self.folder / "release")
        ground_models = None
        if finer:
            shutil.rmtree(self.folder / "finer", ignore_errors=True)
            ground_models = finer_folder(self.folder / "finer", finer)
        return record.record(self.release, self.out, cells, "mean", 4, FORM, ground_models)


class TakenUpAgain(ScratchCity):
    def test_a_second_run_records_only_the_squares_whose_inputs_changed(self):
        city = two_squares_city()
        city.species, city.plants = {"bush": bush_species()}, [
            plant("bush", rooted_under((33.6, 20.0), 2.0), high=2.0)]
        self.assertEqual(self.record(city), [((0, 0), "recorded"), ((1, 0), "recorded")])
        self.assertEqual(self.record(city), [((0, 0), "unchanged"), ((1, 0), "unchanged")])
        city.plants[0]["yaw"] = 1.0
        self.assertEqual(self.record(city), [((0, 0), "unchanged"), ((1, 0), "recorded")])

    def test_another_pose_records_again(self):
        self.record(two_squares_city(), [(0, 0)])
        again = record.record(self.release, self.out, [(0, 0)], "still", 4, FORM)
        self.assertEqual(again, [((0, 0), "recorded")])

    def test_a_square_cut_short_is_not_taken_for_finished(self):
        self.record(two_squares_city(), [(0, 0)])
        half_done = record.square_folder(self.out, (1, 0)).with_name("square_1_0.part")
        write_files(half_done, {"fine/first.f32": b""})
        self.assertEqual(self.record(two_squares_city()),
                         [((0, 0), "unchanged"), ((1, 0), "recorded")])
        self.assertFalse(half_done.exists())

    def test_a_square_with_a_file_of_the_wrong_content_is_not_finished(self):
        self.record(two_squares_city(), [(0, 0)])
        folder = record.square_folder(self.out, (0, 0))
        for name in ("fine/plants.u8", "coarse/leaf.f32"):
            with self.subTest(name):
                whole = (folder / name).read_bytes()
                (folder / name).write_bytes(whole[:-1] + bytes([whole[-1] ^ 1]))
                self.assertEqual(self.record(two_squares_city(), [(0, 0)]),
                                 [((0, 0), "recorded")])
                self.assertEqual((folder / name).read_bytes(), whole)

    def test_a_description_that_is_no_object_is_not_finished(self):
        self.record(two_squares_city(), [(0, 0)])
        folder = record.square_folder(self.out, (0, 0))
        described = json.loads((folder / record.SQUARE).read_text())
        damaged = ("[1]", "3", "null", '"sum"', json.dumps({**described, "files": []}),
                   json.dumps({"sum": described["sum"]}), "\udcff")
        for text in damaged:
            with self.subTest(text[:20]):
                (folder / record.SQUARE).write_bytes(text.encode(errors="surrogateescape"))
                self.assertEqual(self.record(two_squares_city(), [(0, 0)]),
                                 [((0, 0), "recorded")])

    def test_a_square_with_a_file_of_the_wrong_size_is_not_finished(self):
        self.record(two_squares_city(), [(0, 0)])
        folder = record.square_folder(self.out, (0, 0))
        for name in ("fine/plants.u8", "coarse/leaf.f32"):
            with self.subTest(name):
                whole = (folder / name).stat().st_size
                with (folder / name).open("r+b") as file:
                    file.truncate(whole - 1000)
                self.assertEqual(self.record(two_squares_city(), [(0, 0)]),
                                 [((0, 0), "recorded")])
                self.assertEqual((folder / name).stat().st_size, whole)

    def test_a_square_with_a_file_missing_or_a_cut_description_is_not_finished(self):
        self.record(two_squares_city(), [(0, 0)])
        folder = record.square_folder(self.out, (0, 0))
        for damage in ((folder / "fine/share2.u8").unlink,
                       lambda: (folder / record.SQUARE).write_text('{"sum": ')):
            damage()
            self.assertEqual(self.record(two_squares_city(), [(0, 0)]), [((0, 0), "recorded")])


class TheCityOfARecord(ScratchCity):
    def said(self, *path):
        return json.loads(self.out.joinpath(*path).read_text())["city"]

    def test_the_record_and_the_packed_index_say_for_which_city_they_were_made(self):
        self.record(two_squares_city())
        sums = city_sums(self.release)
        self.assertEqual(self.said(record.RECORD), sums)
        self.assertEqual(pack.pack(self.out, self.folder / "packed")["city"], sums)

    def test_a_square_kept_under_a_changed_city_is_for_the_new_one(self):
        city = two_squares_city()
        self.record(city)
        before = city_sums(self.release)
        values = record.square_folder(self.out, (0, 0)) / "fine/first.f32"
        written = values.stat().st_mtime_ns
        city.modules["far"] = glb(Piece(sheet(12.0, 12.5, 5.0, 5.5, 0.5)))
        self.assertEqual(self.record(city), [((0, 0), "unchanged"), ((1, 0), "unchanged")])
        after = city_sums(self.release)
        self.assertNotEqual((after["register"], after["gardens"]),
                            (before["register"], before["gardens"]))
        self.assertEqual(self.said("square_0_0", record.SQUARE), after)
        self.assertEqual(values.stat().st_mtime_ns, written)
        self.assertEqual(pack.pack(self.out, self.folder / "packed")["city"], after)


class TheProgram(ScratchCity):
    def test_every_file_it_is_made_of_is_in_its_sum(self):
        imported = {Path(module.__file__) for module in (record, release, check_garden_layout)}
        compiled = set((TOOLS / "sun_record").glob("*.[ch]"))
        self.assertIn(TOOLS / "sun_record" / "record.h", compiled)
        self.assertLessEqual(imported | compiled, set(record.PROGRAM_FILES))

    def test_the_c_program_compiles_without_a_warning(self):
        command = record.compile_command(self.folder / "sun_record", "-Wall", "-Wextra", "-Werror")
        result = subprocess.run(command, capture_output=True, text=True)
        self.assertEqual((result.returncode, result.stderr), (0, ""))

    def test_the_rays_use_the_suns_radius_of_record_py(self):
        beyond = place_of(*point_at(28.8, 19.0 + 3.0 * UP[1] + 0.06))
        with mock.patch.object(record, "SUN_RADIUS", 0.04):
            self.record(City({"town": glb(Piece(FLOOR), Piece(WALL))}), [(0, 0)])
        column, row = point_at(*beyond)
        share = record.read_surfaces(record.square_folder(self.out, (0, 0)), "fine", SIDE)
        self.assertLess(share["share1"][row, column], 255)


class Refusals(ScratchCity):
    def test_a_turning_part_that_reaches_into_a_square_is_named(self):
        city = City({"town": glb(Piece(FLOOR)), "engine": turning_engine(29.0, 19.0)})
        with self.assertRaisesRegex(record.TurningPartInSquare, "north-flywheel.*0,0"):
            self.record(city)
        self.assertFalse(self.out.exists())

    def test_a_plant_without_its_finest_model_is_an_error_and_no_silent_skip(self):
        city = made_up_city()
        release_folder = city.write(self.folder / "release")
        (release_folder / "gardens/species/close/cutleaf.glb").unlink()
        with self.assertRaisesRegex(release.ReleaseError, "cutleaf"):
            record.record(release_folder, self.out, [(0, 0)], "mean", 4, FORM)

    def test_a_cut_out_without_its_picture_is_an_error(self):
        city = made_up_city()
        release_folder = city.write(self.folder / "release")
        (release_folder / "gardens/species/close/maps/leaf.ktx2").unlink()
        with self.assertRaisesRegex(release.CutOutError, "leaf.ktx2"):
            record.record(release_folder, self.out, [(0, 0)], "mean", 4, FORM)

    def test_a_layout_or_plan_that_the_gardens_sums_do_not_name_is_not_recorded(self):
        for name in ("garden-layout.json", "subtractions.json"):
            for words, spoil in (("is not the file", self.append_to),
                                 ("is not listed", self.unlist)):
                with self.subTest(name, words=words):
                    release_folder = two_squares_city().write(self.folder / f"{name} {words}")
                    spoil(release_folder / "gardens" / name)
                    refusal = f"{name}.*{words}.*SHA256SUMS"
                    with self.assertRaisesRegex(release.ReleaseError, refusal):
                        record.record(release_folder, self.out, [(0, 0)], "mean", 4, FORM)
                    self.assertFalse(self.out.exists())

    @staticmethod
    def append_to(path: Path):
        with path.open("ab") as file:
            file.write(b" ")

    @staticmethod
    def unlist(path: Path):
        sums = path.parent / "SHA256SUMS"
        kept = [line for line in sums.read_text().splitlines(True) if path.name not in line]
        sums.write_text("".join(kept))

    def test_gardens_fitted_to_another_city_are_not_recorded(self):
        city = made_up_city()
        city.gardens_of = "a" * 64
        with self.assertRaisesRegex(release.ReleaseError, "a" * 64):
            self.record(city)
        self.assertFalse(self.out.exists())

    def test_a_mirrored_node_is_an_error_that_names_its_file(self):
        city = City({"town": glb(Piece(FLOOR, scale=(-1.0, 1.0, 1.0)))})
        with self.assertRaisesRegex(release.ReleaseError, "town.glb.*mirrored"):
            self.record(city)

    def test_a_normalized_accessor_is_an_error_that_names_its_file(self):
        city = City({"town": glb(Piece(FLOOR, normalized=True))})
        with self.assertRaisesRegex(release.ReleaseError, "town.glb.*normalized"):
            self.record(city, [(0, 0)])

    def test_the_city_is_never_written(self):
        release_folder = two_squares_city().write(self.folder / "release")
        result = subprocess.run(
            [sys.executable, "-B", TOOLS / "sun_record" / "record.py", release_folder,
             release_folder / "record"], capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("never written", result.stderr)
        self.assertFalse((release_folder / "record").exists())

    def test_a_missing_compiler_is_said_loudly(self):
        release_folder = two_squares_city().write(self.folder / "release")
        result = subprocess.run(
            [sys.executable, "-B", TOOLS / "sun_record" / "record.py", release_folder, self.out],
            capture_output=True, text=True, env={"CC": "no-such-compiler", "PATH": ""})
        self.assertEqual(result.returncode, 1)
        self.assertIn("no-such-compiler", result.stderr)
        self.assertNotIn("Traceback", result.stderr)


# ---- finer models for the shade on the ground ----------------------------------------------------


class FinerGroundModels(Recorded):
    city = staticmethod(crown_city)
    pose = "still"
    cells = ((0, 0),)
    finer = {"crown.glb": slit_model()}

    def assert_shade_and_leaf(self, name, east, share):
        (u, v), high = beside_the_slit(name, east)
        self.assertAlmostEqual(self.share("plants", u, v), share, delta=0.03)
        self.assertAlmostEqual(self.value("leaf", u, v), at(u, v, high) @ TO_SUN, delta=0.01)

    def test_the_plants_share_shows_the_slit_and_the_leaf_does_not(self):
        self.assert_shade_and_leaf("tall", 0.0, 1.0)

    def test_beside_the_slit_the_finer_model_shades(self):
        self.assert_shade_and_leaf("tall", 0.25, 0.0)

    def test_the_share_over_the_slits_edge_is_as_counted(self):
        root = rooted_under(*CROWNS["tall"])
        corners = np.concatenate([strip(-CROWN_HALF, -SLIT_HALF), strip(SLIT_HALF, CROWN_HALF)])
        corners = corners * (1.0, CROWNS["tall"][1], 1.0) + root
        for east in (0.035, 0.05, 0.065):
            with self.subTest(east=east):
                (u, v), _ = beside_the_slit("tall", east)
                counted = share_of_sun(u, v, surfaces_under(u, v, FLOOR)[0], corners)
                self.assertAlmostEqual(self.share("plants", u, v), counted, delta=0.03)

    def test_a_plant_under_two_metres_is_shaded_by_its_drawn_model(self):
        self.assert_shade_and_leaf("small", 0.0, 0.0)

    def test_a_plant_of_two_metres_is_shaded_by_its_finer_model(self):
        self.assert_shade_and_leaf("two", 0.0, 1.0)

    def test_the_record_and_the_packed_index_list_each_finer_file_with_its_sum(self):
        listed = [{"name": "crown.glb", "sha256": sha256(self.finer["crown.glb"])}]
        described = json.loads((self.out / record.RECORD).read_text())
        self.assertEqual(described["ground_models"], listed)
        self.assertEqual(pack.pack(self.out, self.folder / "packed")["ground_models"], listed)


class AllButThePlantsShare(ScratchCity):
    def values(self, files: dict) -> dict:
        """The bytes of every recorded value of the crowns' city with these finer files."""
        self.record(crown_city(), [(0, 0)], files)
        folder = record.square_folder(self.out, (0, 0))
        return {path.relative_to(folder).as_posix(): path.read_bytes()
                for path in sorted(folder.glob("*/*"))}

    def test_a_finer_model_changes_only_the_plants_share(self):
        without = self.values({})
        with_slit = self.values({"crown.glb": slit_model()})
        self.assertEqual({name for name in without if without[name] != with_slit[name]},
                         {"fine/plants.u8", "coarse/plants.u8"})

    def test_the_drawn_model_as_finer_one_gives_the_bytes_of_a_run_without_the_option(self):
        without = self.values({})
        self.assertEqual(self.values({"crown.glb": crown_model()}), without)

    def test_without_the_option_the_list_is_empty(self):
        self.record(crown_city(), [(0, 0)])
        self.assertEqual(json.loads((self.out / record.RECORD).read_text())["ground_models"], [])


class TheFinerFilesTakenUpAgain(ScratchCity):
    def two_species(self):
        city = crown_city(species=("crown", "other"))
        city.plants = [crown_plant("tall"),
                       plant("other", rooted_under((33.6, 20.0), 3.0), high=3.0)]
        return city

    def test_a_changed_finer_file_records_only_the_squares_that_use_it(self):
        city = self.two_species()
        files = {"crown.glb": slit_model(), "other.glb": slit_model()}
        self.record(city, finer=files)
        self.assertEqual(self.record(city, finer=files),
                         [((0, 0), "unchanged"), ((1, 0), "unchanged")])
        self.assertEqual(self.record(city, finer={**files, "other.glb": crown_model()}),
                         [((0, 0), "unchanged"), ((1, 0), "recorded")])

    def test_a_file_that_only_small_plants_could_use_records_nothing_again(self):
        self.record(crown_city("small"), [(0, 0)])
        self.assertEqual(self.record(crown_city("small"), [(0, 0)], {"crown.glb": slit_model()}),
                         [((0, 0), "unchanged")])


class FinerModelsRefused(ScratchCity):
    def assert_refused(self, files: dict, words: str, error=record.GroundModelError, city=None):
        with self.assertRaisesRegex(error, words):
            self.record(city or crown_city("tall"), [(0, 0)], files)
        self.assertFalse(self.out.exists())

    def test_a_model_that_is_too_wide_is_named_with_the_numbers(self):
        self.assert_refused({"crown.glb": slit_model(0.52)},
                            r"crown.glb.*\(-0\.520.*\(0\.520.*\(-0\.500.*\(0\.500.*0\.010")

    def test_a_model_of_another_size_is_refused_before_its_points_are_matched(self):
        with mock.patch.object(record, "nearest_points", side_effect=AssertionError("matched")):
            self.assert_refused({"crown.glb": slit_model(0.52)}, "crown.glb: its box")

    def test_a_box_within_a_hundredth_of_the_height_is_taken(self):
        self.record(crown_city("tall"), [(0, 0)], {"crown.glb": slit_model(0.508)})

    def test_a_name_that_is_no_species_of_the_city(self):
        self.assert_refused({"ghost.glb": slit_model()}, "ghost.glb.*no species")

    def test_a_finer_model_of_soil(self):
        self.assert_refused({"bed-earth-a.glb": slit_model()}, "bed-earth-a.glb.*soil",
                            city=made_up_city())

    def test_a_folder_that_holds_no_model(self):
        self.assert_refused({"crown.gltf": b""}, "no finer model")

    def test_a_model_that_is_not_in_the_games_form(self):
        leaf = leaf_quad(CROWN_HALF, 1.0)
        for words, data in (
                ("one mesh", glb()),
                ("one mesh", glb(Piece(leaf, weights=np.ones((6, 2))),
                                 Piece(leaf, weights=np.ones((6, 2))))),
                ("bend weights", glb(Piece(leaf))),
                ("moves", slit_model(translation=(0.0, 0.1, 0.0)))):
            with self.subTest(words):
                self.assert_refused({"crown.glb": data}, f"crown.glb.*{words}")

    def test_a_one_sided_model_where_the_drawn_one_is_two_sided(self):
        self.assert_refused(
            {"crown.glb": slit_model(material={"name": "stone"})},
            "crown.glb: it is one-sided and whole, the drawn one two-sided and whole")

    def test_a_two_sided_model_where_the_drawn_one_is_one_sided(self):
        city = crown_city("tall")
        one_sided = upright(leaf_quad(CROWN_HALF, 1.0), material={"name": "stone"})
        city.species["crown"] = Species({"close": one_sided, "detail": one_sided}, 0.71, 0.0, 1.0)
        self.assert_refused({"crown.glb": slit_model()}, "it is two-sided.*the drawn one one-sided",
                            city=city)

    def test_a_cut_out_model_where_the_drawn_one_is_whole(self):
        self.assert_refused(
            {"crown.glb": cut_slit_model(), "maps/finer.ktx2": ktx2_left_half_clear()},
            "crown.glb: it is two-sided and cut out, the drawn one two-sided and whole")

    def test_a_whole_model_where_the_drawn_one_is_cut_out(self):
        self.assert_refused({"crown.glb": slit_model()},
                            "two-sided and whole, the drawn one two-sided and cut out",
                            city=cut_crown_city())

    def test_a_finer_model_inside_the_release(self):
        release_folder = crown_city("tall").write(self.folder / "release")
        finer = release_folder / "gardens/species/close"
        with self.assertRaisesRegex(record.GroundModelError, "inside the release"):
            record.record(release_folder, self.out, [(0, 0)], "mean", 4, FORM, finer)
        linked = self.folder / "linked"
        linked.mkdir()
        (linked / "crown.glb").symlink_to(finer / "crown.glb")
        with self.assertRaisesRegex(record.GroundModelError, "inside the release"):
            record.record(release_folder, self.out, [(0, 0)], "mean", 4, FORM, linked)

    def test_the_command_line_takes_the_folder_and_says_what_is_wrong(self):
        release_folder = crown_city("tall").write(self.folder / "release")
        finer = finer_folder(self.folder / "finer", {"ghost.glb": slit_model()})
        with redirect_stderr(io.StringIO()) as said:
            code = record.main([str(release_folder), str(self.out), "--ground-models", str(finer)])
        self.assertEqual(code, 1)
        self.assertIn("ghost.glb", said.getvalue())


# ---- the bend weights of the finer models --------------------------------------------------------


def weighted(corners, bend):
    """A model of the corners, the share of the bend given for each."""
    return glb(Piece(corners, weights=np.stack([bend, np.zeros(len(corners))], axis=1)))


def whole_bend(corners, changed: dict | None = None):
    bend = np.ones(len(corners))
    for point, share in (changed or {}).items():
        bend[point] = share
    return bend


LEAVES = np.concatenate([leaf_quad(0.01, 1.0) + (0.12 * column - 0.42, 0.0, 0.12 * row - 0.24)
                         for column in range(8) for row in range(5)])
# The one corner of each leaf that no other point of the leaf shares a place with.
LONE_CORNERS = range(1, len(LEAVES), 6)


def bending_to_the_east(corners):
    return 0.5 + corners[:, 0]


class BendWeights(ScratchCity):
    crown = leaf_quad(CROWN_HALF, 1.0)

    def of_drawn(self, model: bytes):
        city = crown_city("tall")
        city.species["crown"] = Species({"close": model, "detail": model}, 0.71, 0.0, 1.0)
        return city

    def assert_taken(self, drawn: bytes, finer: bytes):
        self.assertEqual(self.record(self.of_drawn(drawn), [(0, 0)], {"crown.glb": finer}),
                         [((0, 0), "recorded")])

    def assert_refused(self, drawn: bytes, finer: bytes, numbers: str):
        refusal = f"crown.glb: .*bend weight.*{numbers}"
        with self.assertRaisesRegex(record.GroundModelError, refusal):
            self.record(self.of_drawn(drawn), [(0, 0)], {"crown.glb": finer})
        self.assertFalse(self.out.exists())

    def test_the_median_may_differ_by_two_hundredths_and_no_more(self):
        drawn = weighted(self.crown, whole_bend(self.crown))
        self.assert_refused(drawn, weighted(self.crown, np.full(6, 0.97)),
                            "0.030 in the median and 0.030 for 99 of 100")
        self.assert_taken(drawn, weighted(self.crown, np.full(6, 0.985)))

    def test_99_of_100_points_may_differ_by_a_tenth_and_no_more(self):
        drawn = weighted(self.crown, whole_bend(self.crown))
        self.assert_refused(drawn, weighted(self.crown, whole_bend(self.crown, {1: 0.85})),
                            "0.000 in the median and 0.150 for 99 of 100")
        self.assert_taken(drawn, weighted(self.crown, whole_bend(self.crown, {1: 0.91})))

    def test_one_point_in_a_hundred_may_differ_by_more(self):
        drawn = weighted(LEAVES, whole_bend(LEAVES))
        one = whole_bend(LEAVES, {LONE_CORNERS[0]: 0.5})
        five = whole_bend(LEAVES, {point: 0.5 for point in LONE_CORNERS[:5]})
        self.assert_refused(drawn, weighted(LEAVES, five), "0.500 for 99 of 100")
        self.assert_taken(drawn, weighted(LEAVES, one))

    def test_the_points_are_matched_by_their_places_not_their_order(self):
        drawn = weighted(LEAVES, bending_to_the_east(LEAVES))
        turned = LEAVES[::-1]
        self.assert_refused(drawn, weighted(turned, bending_to_the_east(turned)[::-1]),
                            "for 99 of 100")
        self.assert_taken(drawn, weighted(turned, bending_to_the_east(turned)))


class NearestPoints(unittest.TestCase):
    def test_they_are_those_of_a_search_through_all(self):
        at_random = np.random.default_rng(3)
        among = at_random.random((500, 3))
        points = at_random.random((300, 3)) * 1.6 - 0.3  # Some far from every cell that holds one.
        apart = np.linalg.norm(points[:, None] - among[None], axis=2)
        for cell in (0.05, 0.3):
            with self.subTest(cell=cell):
                np.testing.assert_array_equal(record.nearest_points(points, among, cell),
                                              apart.argmin(axis=1))


def cut_slit_model():
    """A crown of one quad that its picture cuts: its west half is clear."""
    material = {"name": "leaf", "alphaMode": "MASK", "doubleSided": True}
    return upright(leaf_quad(CROWN_HALF, 1.0), material=material, uv=left_half_uv(),
                   picture="maps/finer.ktx2")


def cut_crown_city():
    """The tall crown drawn as a cut-out that keeps the whole leaf."""
    material = {"name": "leaf", "alphaMode": "MASK", "doubleSided": True}
    model = upright(leaf_quad(CROWN_HALF, 1.0), material=material)
    species = Species({"close": model, "detail": model}, 0.71, 0.0, 1.0)
    return City({"town": glb(Piece(FLOOR))}, [crown_plant("tall")], {"crown": species},
                {"leaf.ktx2": ktx2_left_half_clear()})


class ACutOutFinerModel(ScratchCity):
    files = {"crown.glb": cut_slit_model(), "maps/finer.ktx2": ktx2_left_half_clear()}

    def test_it_is_cut_by_the_picture_beside_it_which_is_listed_too(self):
        self.record(cut_crown_city(), [(0, 0)], self.files)
        plants = record.read_surfaces(record.square_folder(self.out, (0, 0)), "fine",
                                      SIDE)["plants"]
        for east, share in ((-0.25, 255), (0.25, 0)):
            with self.subTest(east=east):
                (u, v), _ = beside_the_slit("tall", east)
                column, row = point_at(u, v)
                self.assertEqual(plants[row, column], share)
        listed = json.loads((self.out / record.RECORD).read_text())["ground_models"]
        self.assertEqual(listed, [{"name": name, "sha256": sha256(data)}
                                  for name, data in sorted(self.files.items())])

    def test_a_changed_picture_records_again(self):
        self.record(cut_crown_city(), [(0, 0)], self.files)
        changed = {**self.files, "maps/finer.ktx2": ktx2_left_half_clear(16, 8)}
        self.assertEqual(self.record(cut_crown_city(), [(0, 0)], changed),
                         [((0, 0), "recorded")])

    def test_a_missing_picture_is_an_error_that_names_it(self):
        with self.assertRaisesRegex(release.CutOutError, "finer.ktx2"):
            self.record(cut_crown_city(), [(0, 0)], {"crown.glb": cut_slit_model()})

    def test_a_picture_outside_the_models_folder(self):
        outside = upright(leaf_quad(CROWN_HALF, 1.0), uv=left_half_uv(), picture="../finer.ktx2",
                          material={"name": "leaf", "alphaMode": "MASK", "doubleSided": True})
        (self.folder / "finer.ktx2").write_bytes(ktx2_left_half_clear())
        with self.assertRaisesRegex(record.GroundModelError, "finer.ktx2 lies outside its folder"):
            self.record(cut_crown_city(), [(0, 0)], {"crown.glb": outside})
        self.assertFalse(self.out.exists())

    def test_a_picture_that_is_a_link_into_the_release(self):
        release_folder = cut_crown_city().write(self.folder / "release")
        finer = finer_folder(self.folder / "finer", {"crown.glb": cut_slit_model()})
        (finer / "maps").mkdir()
        in_release = release_folder / "gardens/species/close/maps/leaf.ktx2"
        (finer / "maps/finer.ktx2").symlink_to(in_release)
        with self.assertRaisesRegex(record.GroundModelError, "finer.ktx2 is inside the release"):
            record.record(release_folder, self.out, [(0, 0)], "mean", 4, FORM, finer)
        self.assertFalse(self.out.exists())


# ---- the pictures -------------------------------------------------------------------------------


class Packed(Recorded):
    city = staticmethod(two_squares_city)

    @classmethod
    def setUpClass(cls):
        super().setUpClass()
        cls.packed = cls.folder / "packed"
        cls.index = pack.pack(cls.out, cls.packed)

    def picture(self, number, kind):
        dtype, channels = ("<u2", 4) if kind == "surfaces" else ("u1", 1)
        values = np.fromfile(self.packed / self.index["pictures"][number]["file"], dtype)
        return values.reshape(2 * SIDE, 2 * SIDE, channels)

    def test_four_pictures_of_two_by_two_places_and_their_sums(self):
        sizes = [(self.packed / entry["file"]).stat().st_size for entry in self.index["pictures"]]
        points = (2 * SIDE) ** 2
        self.assertEqual(sizes, [8 * points, 8 * points, points, points])
        for entry in self.index["pictures"]:
            self.assertEqual(entry["sha256"], sha256((self.packed / entry["file"]).read_bytes()))
        self.assertEqual(json.loads((self.packed / pack.INDEX).read_text()), self.index)

    def test_the_heights_codes_give_back_what_was_recorded(self):
        for number, square in enumerate(self.index["squares"]):
            recorded = self.surfaces(tuple(square["cell"]))
            column, row = square["corner"]
            codes = self.picture(0, "surfaces")[row:row + SIDE, column:column + SIDE]
            for channel, name in enumerate(("first", "second", "leaf")):
                with self.subTest(square=number, name=name):
                    low, step = (square["codes"][name][key] for key in ("low", "step"))
                    held = recorded[name] != record.NOTHING_M
                    self.assertTrue((codes[..., channel][~held] == pack.NOTHING).all())
                    np.testing.assert_allclose(low + codes[..., channel][held] * step,
                                               recorded[name][held], atol=step)
            np.testing.assert_array_equal(codes[..., 3] >> 8, recorded["share1"])
            np.testing.assert_array_equal(codes[..., 3] & 255, recorded["share2"])

    def test_the_coarse_copies_lie_in_rows_of_five_in_the_eighth_place(self):
        plants = self.picture(3, "plants")[SIDE:, SIDE:, 0]
        side = SIDE // 5
        for number, square in enumerate(self.index["squares"]):
            with self.subTest(number):
                self.assertEqual(square["coarse_corner"], [SIDE + number * side, SIDE])
                recorded = self.surfaces(tuple(square["cell"]), "coarse")["plants"]
                np.testing.assert_array_equal(plants[:side, number * side:(number + 1) * side],
                                              recorded)

    def test_empty_places_say_nothing_there(self):
        third = self.picture(0, "surfaces")[SIDE:, :SIDE]
        self.assertTrue((third == pack.NOTHING).all())
        self.assertTrue((self.picture(2, "plants")[SIDE:, :SIDE] == 255).all())
        self.assertTrue((self.picture(1, "surfaces")[:, :SIDE] == pack.NOTHING).all())

    def assert_not_packed(self, damage, words, error=record.BrokenSquare):
        """Packing a copy of the record that `damage` spoils in square 1,0 is a typed error."""
        with tempfile.TemporaryDirectory() as scratch:
            damaged, packed = Path(scratch) / "record", Path(scratch) / "packed"
            shutil.copytree(self.out, damaged)
            damage(record.square_folder(damaged, (1, 0)))
            with self.assertRaisesRegex(error, words):
                pack.pack(damaged, packed)
            with redirect_stderr(io.StringIO()) as said:
                self.assertEqual(pack.main([str(damaged), str(packed)]), 1)
            self.assertIn(error.__name__, said.getvalue())
            self.assertFalse((packed / pack.INDEX).exists())

    def test_a_square_with_a_file_of_the_wrong_size_is_not_packed(self):
        def damage(folder):
            with (folder / "fine" / "plants.u8").open("r+b") as file:
                file.truncate((SIDE - 3) ** 2)

        self.assert_not_packed(damage, "plants.u8")

    def test_a_square_with_a_file_of_the_wrong_content_is_not_packed(self):
        def damage(folder):
            path = folder / "coarse" / "share1.u8"
            whole = path.read_bytes()
            path.write_bytes(bytes([whole[0] ^ 1]) + whole[1:])

        self.assert_not_packed(damage, "share1.u8")

    def test_a_square_whose_description_is_no_object_is_not_packed(self):
        self.assert_not_packed(lambda folder: (folder / record.SQUARE).write_text("[1]"),
                               "square.json")

    def test_squares_recorded_from_different_cities_are_not_packed(self):
        for of in ("register", "gardens"):
            def damage(folder, of=of):
                path = folder / record.SQUARE
                described = json.loads(path.read_text())
                described["city"][of] = "0" * 64
                path.write_text(json.dumps(described))

            with self.subTest(of):
                self.assert_not_packed(damage, "square 1,0.*another city", pack.CitiesDiffer)

    def test_more_than_seven_squares_are_an_error(self):
        with tempfile.TemporaryDirectory() as scratch:
            described = json.loads((self.out / record.RECORD).read_text())
            described["squares"] = [[number, 0] for number in range(8)]
            (Path(scratch) / record.RECORD).write_text(json.dumps(described))
            with self.assertRaisesRegex(pack.PackError, "7"):
                pack.pack(Path(scratch), Path(scratch) / "packed")


if __name__ == "__main__":
    unittest.main()

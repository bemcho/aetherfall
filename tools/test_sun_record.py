"""Tests for tools/sun_record/ and the rule of what the game casts (tools/plant_shadows/release.py),
on a small made-up city. Run: python3 -B tools/test_sun_record.py

The made-up squares are 3.2 m a side in the grid of the real ones, so (0, 0) covers 28 to 31.2 m
right and 18 to 21.2 m up in the sun plane. Things are placed by where they stand in that plane: a
thing and its shadow have the same place there. The city needs no install; gcc is needed.
"""

from pathlib import Path
import hashlib
import json
import math
import struct
import subprocess
import sys
import tempfile
import unittest

import numpy as np

TOOLS = Path(__file__).resolve().parent
sys.path[:0] = [str(TOOLS / "sun_record"), str(TOOLS / "plant_shadows"), str(TOOLS)]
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
                 weights=None, picture=None, translation=None, parent=None):
        self.corners, self.material, self.node, self.mesh = corners, material, node, mesh
        self.uv, self.weights, self.picture = uv, weights, picture
        self.translation, self.parent = translation, parent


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

    def __init__(self, modules: dict, plants=(), species=None, maps=None, plan=()):
        self.modules, self.plants = modules, list(plants)
        self.species, self.maps, self.plan = species or {}, maps or {}, list(plan)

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
        layout = {"format": 1, "city": sha256(register),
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


def mean_pose(corners, root, height):
    """garden_position of garden_motion.wesl with the sway at its constant part and all sines and
    the pulse at zero, written here on its own."""
    moved = []
    for point in corners:
        h = max(0.0, point[1] - root[1])
        t = min(max((height - 1.8) / 2.0, 0.0), 1.0)
        tree = t * t * (3 - 2 * t)
        strength = 0.134 + (0.022 - 0.134) * tree
        east, south = 0.91 * 0.64 * strength * h, 0.34 * 0.64 * strength * h
        dip = math.sqrt(max(0.0, h * h - east * east - south * south)) - h
        moved.append(point + (east, dip, south))
    return np.array(moved)


def placed_leaf(half, root, up):
    return leaf_quad(half, 1.0) * (1.0, up, 1.0) + root


class Recorded(unittest.TestCase):
    """One record of the made-up city, shared by the tests that only read it."""

    city = staticmethod(made_up_city)
    pose = "mean"

    @classmethod
    def setUpClass(cls):
        cls.scratch = tempfile.TemporaryDirectory()
        cls.folder = Path(cls.scratch.name)
        cls.release = cls.city().write(cls.folder / "release")
        cls.out = cls.folder / "record"
        cls.outcomes = record.record(cls.release, cls.out, CELLS, cls.pose, 4, FORM)

    @classmethod
    def tearDownClass(cls):
        cls.scratch.cleanup()

    def surfaces(self, cell=(0, 0), grain="fine"):
        return record.read_surfaces(record.square_folder(self.out, cell), grain)

    def value(self, name, u, v):
        column, row = point_at(u, v)
        return self.surfaces()[name][row, column]

    def share(self, name, u, v):
        return self.value(name, u, v) / 255.0

    def assert_share_as_counted(self, name, surface, u, v, throwers):
        """The recorded share at the point that holds (u, v), against the rays from its middle."""
        u, v = place_of(*point_at(u, v))
        w = surfaces_under(u, v, np.concatenate(STANDING))[surface]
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


# ---- joined squares -----------------------------------------------------------------------------

BEAM = sheet(20, 45, 19.0, 19.5, 3.0)
# It ends where the two squares meet.
EAVES = sheet(29.0, 31.2, 20.0, 20.6, 4.0)


def two_squares_city():
    return City({"town": glb(Piece(FLOOR), Piece(BEAM), Piece(EAVES))})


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
        for picture in (b"not a picture", release.KTX2_MAGIC + bytes(92)):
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

    def record(self, city: City, cells=CELLS):
        self.release = city.write(self.folder / "release")
        return record.record(self.release, self.out, cells, "mean", 4, FORM)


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

    def test_more_than_seven_squares_are_an_error(self):
        with tempfile.TemporaryDirectory() as scratch:
            described = json.loads((self.out / record.RECORD).read_text())
            described["squares"] = [[number, 0] for number in range(8)]
            (Path(scratch) / record.RECORD).write_text(json.dumps(described))
            with self.assertRaisesRegex(pack.PackError, "7"):
                pack.pack(Path(scratch), Path(scratch) / "packed")


if __name__ == "__main__":
    unittest.main()

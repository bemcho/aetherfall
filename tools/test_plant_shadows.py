"""Tests for tools/plant_shadows/trace.py on a tiny made-up city. Run: python3 -B tools/test_plant_shadows.py

The sun stands west, south and above, so a shadow falls east, north and down: for each metre it
drops, 0.6 m east and 0.4 m north. The cases stand 100 m apart, east of one another.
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

sys.path.insert(0, str(Path(__file__).resolve().parent / "plant_shadows"))
import trace  # noqa: E402

TOOL = Path(__file__).resolve().parent / "plant_shadows" / "trace.py"
TO_SUN = [part / math.sqrt(38.0) for part in (-3.0, 5.0, 2.0)]
# Every plant is 1 m across its mesh and 2 m tall.
TALL_M = 2.0
# The box is this wide each way with the breeze: 0.5 m of plant and 0.35 of its height.
HALF_WIDTH_M = 0.5 + 0.35 * TALL_M
BOX_SIZE_M = math.ceil(10 * math.sqrt(2 * (2 * HALF_WIDTH_M) ** 2 + TALL_M ** 2)) / 10
ROOM_M = 1.5
OPAQUE = {"name": "stone", "doubleSided": True}
ONE_SIDED = {"name": "stone"}


def floor(west, east, up, north=-20.0, south=20.0):
    """Two triangles, flat, their fronts down."""
    a, b, c, d = (west, up, north), (east, up, north), (east, up, south), (west, up, south)
    return [a, b, c, a, c, d]


def turned_over(corners):
    """The same triangles, their fronts on the other side."""
    return [corner for i in range(0, len(corners), 3) for corner in reversed(corners[i:i + 3])]


def wall(east, bottom, top, north=-20.0, south=20.0):
    """Two triangles, upright, facing east and west."""
    a, b, c, d = (east, bottom, north), (east, bottom, south), (east, top, south), (east, top, north)
    return [a, b, c, a, c, d]


def block(west, east, bottom, top):
    """A house: its roof and its four walls."""
    north, south = -20.0, 20.0
    sides = [(west, north, east, north), (east, north, east, south),
             (east, south, west, south), (west, south, west, north)]
    corners = floor(west, east, top)
    for from_east, from_south, to_east, to_south in sides:
        a, b = (from_east, bottom, from_south), (to_east, bottom, to_south)
        c, d = (to_east, top, to_south), (from_east, top, from_south)
        corners += [a, b, c, a, c, d]
    return corners


def model(*pieces):
    """A GLB of one node and mesh for each piece: (corners, material, node name, mesh name)."""
    binary, views, accessors, meshes, nodes, materials = b"", [], [], [], [], []
    for number, (corners, material, node_name, mesh_name) in enumerate(pieces):
        data = b"".join(struct.pack("<3f", *corner) for corner in corners)
        views.append({"buffer": 0, "byteOffset": len(binary), "byteLength": len(data)})
        accessors.append({"bufferView": number, "componentType": 5126, "count": len(corners),
                          "type": "VEC3"})
        binary += data
        materials.append(material)
        meshes.append({"name": mesh_name,
                       "primitives": [{"attributes": {"POSITION": number}, "material": number}]})
        nodes.append({"name": node_name, "mesh": number})
    document = json.dumps({
        "asset": {"version": "2.0"}, "scenes": [{"nodes": list(range(len(nodes)))}],
        "nodes": nodes, "meshes": meshes, "materials": materials, "accessors": accessors,
        "bufferViews": views, "buffers": [{"byteLength": len(binary)}],
    }).encode()
    document += b" " * (-len(document) % 4)
    total = 12 + 8 + len(document) + 8 + len(binary)
    return (struct.pack("<4sII", b"glTF", 2, total) + struct.pack("<I4s", len(document), b"JSON")
            + document + struct.pack("<I4s", len(binary), b"BIN\0") + binary)


def stone(corners):
    return corners, OPAQUE, "stonework", "stonework"


# Where each case stands, east of the first.
OPEN, LEDGE, ROOF, BRIDGE, HOUSE, RIM, HANGING = 0, 100, 200, 300, 400, 500, 600
# Under a plant 10 m up lies a floor at 0 m, and between them, at 5 m, one more of each kind.
BETWEEN = {
    "stone": (700, (OPAQUE, "shelf", "shelf")),
    "glass": (800, ({"name": "Pane Glass"}, "shelf", "shelf")),
    "see-through": (900, ({"name": "gauze", "alphaMode": "BLEND"}, "shelf", "shelf")),
    "drawn-only-afar": (1000, (OPAQUE, "shelf", "shelf-far")),
    "steam-card": (1100, (OPAQUE, "vent-wisp-01", "card")),
    "turning-part": (1200, (OPAQUE, "north-flywheel", "wheel")),
}
OMITTED, REPLACED = 1300, 1400
# As above, one-sided: its front to the sun, or its back.
FRONT, BACK = 1800, 1900
# A roof at 0 m with a slit in it, over a floor 8 m lower. Where the plant's lines of sun pass the
# roof they are 5 cm apart, or 2.5 cm on the finer grid, counted from 0.6 m east of the plant; each
# slit is (its case, its west edge from there, its width).
SLITS = {
    "slit-between-the-coarse-lines": (1500, 0.005, 0.04),
    "slit-under-a-coarse-line": (1600, 0.03, 0.04),
    "wide-slit": (1700, 0.01, 0.2),
}
LINES_PASS_THE_ROOF_EAST_M = 0.6 * TALL_M / 2


def town():
    """The city's own module."""
    pieces = [
        stone(floor(-20, 20, 0)),
        # A ledge high up, with a wall just past it.
        stone(floor(80, 120, 0)),
        stone(wall(LEDGE + 2.0, 0, 30)),
        # A house whose flat roof ends 1 m east of its plant.
        stone(floor(180, 230, 0)),
        stone(block(190, ROOF + 1.0, 0, 10)),
        # A bridge at 0 m over a street 8 m lower.
        stone(floor(280, 340, -8)),
        stone(floor(290, BRIDGE + 2.0, 0)),
        # A house higher than its neighbour, toward the sun.
        stone(floor(380, 420, 0)),
        stone(block(390, HOUSE - 2.0, 0, 40)),
        stone(floor(580, 620, 0)),
    ]
    for east, (material, node_name, mesh_name) in BETWEEN.values():
        pieces.append(stone(floor(east - 20, east + 40, 0)))
        pieces.append((floor(east - 20, east + 40, 5), material, node_name, mesh_name))
    for east, shelf in ((FRONT, turned_over(floor(FRONT - 20, FRONT + 40, 5))),
                        (BACK, floor(BACK - 20, BACK + 40, 5))):
        pieces.append(stone(floor(east - 20, east + 40, 0)))
        pieces.append((shelf, ONE_SIDED, "shelf", "shelf"))
    for east in (OMITTED, REPLACED):
        pieces.append(stone(floor(east - 20, east + 40, 0)))
    for east, from_the_line, width in SLITS.values():
        slit = east + LINES_PASS_THE_ROOF_EAST_M + from_the_line
        pieces.append(stone(floor(east - 20, slit, 0)))
        pieces.append(stone(floor(slit + width, east + 40, 0)))
        pieces.append(stone(floor(east - 20, east + 40, -8)))
    return model(*pieces)


def plant(ident, east, up, species="bush"):
    scale = [1.0, TALL_M]
    return {"id": ident, "species": species, "east": east, "south": 0.0, "yaw": 0.0,
            "height": TALL_M, "radius": 0.5, "elevation": {"detail": up, "distance": up},
            "scale": {"detail": scale, "distance": scale}}


PLANTS = [
    plant("open", OPEN, 0),
    plant("ledge", LEDGE, 20),
    plant("roof-edge", ROOF, 10),
    plant("bridge-edge", BRIDGE + 1.0, 0),
    plant("bridge-middle", BRIDGE - 6.0, 0),
    plant("street-under-bridge", BRIDGE - 4.0, -8),
    plant("house-shadow", HOUSE, 0),
    plant("over-the-rim", RIM, 0),
    plant("hanging", HANGING, 6, species="ivy"),
    *(plant(kind, east, 10) for kind, (east, _) in BETWEEN.items()),
    plant("omitted", OMITTED, 10),
    plant("replaced", REPLACED, 10),
    plant("one-sided-front", FRONT, 10),
    plant("one-sided-back", BACK, 10),
    *(plant(kind, east, 0) for kind, (east, _, _) in SLITS.items()),
    plant("sheet-of-moss", OPEN, 0, species="sheet"),
]


def write_release(folder: Path, layout_city=None):
    """A release with the made-up city; returns the digest of its register."""
    parts = [{"id": ident, "translation": [0.0, 0.0, 0.0],
              "detail": {"file": f"../modules/detail/{ident}.glb"}}
             for ident in ("town", "canopy", "shed")]
    register = json.dumps({"parts": parts}).encode()
    city = hashlib.sha256(register).hexdigest()
    bush = {"radius": 0.5, "base": 0.0, "height": 1.0}
    ivy = {"radius": 0.5, "base": -1.0, "height": 1.0}
    sheet = {"radius": 40.0, "base": 0.0, "height": 1.0}
    layout = {"format": 1, "city": layout_city or city, "tiers": ["detail", "distance"],
              "species": {"bush": {"detail": bush, "distance": bush},
                          "ivy": {"detail": ivy, "distance": ivy},
                          "sheet": {"detail": sheet, "distance": sheet}},
              "plants": PLANTS}
    subtractions = {"distance": [], "detail": [
        {"module": "canopy", "action": "omit"},
        {"module": "shed", "action": "replace", "replacement": "replacements/detail/shed.glb"},
    ]}
    files = {
        "city/release-2c4e6706/parts.json": register,
        "city/modules/detail/town.glb": town(),
        "city/modules/detail/canopy.glb": model(stone(floor(OMITTED - 20, OMITTED + 40, 5))),
        "city/modules/detail/shed.glb": model(stone(floor(REPLACED - 20, REPLACED + 40, 5))),
        # The shed's replacement stands elsewhere.
        "gardens/replacements/detail/shed.glb": model(stone(floor(-20, 20, -30))),
        "gardens/garden-layout.json": json.dumps(layout).encode(),
        "gardens/subtractions.json": json.dumps(subtractions).encode(),
    }
    for name, data in files.items():
        path = folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    return city


def run(release: Path, out: Path):
    return subprocess.run([sys.executable, "-B", TOOL, release, "--out", out],
                          capture_output=True, text=True)


class TracedCity(unittest.TestCase):
    """One run of the tool, asked about one plant at a time."""

    @classmethod
    def setUpClass(cls):
        cls.scratch = tempfile.TemporaryDirectory()
        release = Path(cls.scratch.name) / "release"
        cls.city = write_release(release)
        out = Path(cls.scratch.name) / "traced.json"
        cls.run_of_the_tool = run(release, out)
        if cls.run_of_the_tool.returncode:
            raise AssertionError(cls.run_of_the_tool.stderr)
        cls.layout = json.loads(out.read_text())
        cls.plants = {entry["id"]: entry for entry in cls.layout["plants"]}

    @classmethod
    def tearDownClass(cls):
        cls.scratch.cleanup()

    def length(self, ident):
        return self.plants[ident]["shadow_m"]

    def end_of_the_length(self, ident):
        """How high the shadow of the plant's middle is after its whole length."""
        up = self.plants[ident]["elevation"]["detail"]
        middle = up - TALL_M / 2 if self.plants[ident]["species"] == "ivy" else up + TALL_M / 2
        return middle - self.length(ident) * TO_SUN[1]

    def assert_ends_on_the_ground_it_stands_on(self, ident):
        """No farther than its own box, its sway and the room past where its middle's shadow
        lands."""
        to_the_ground = TALL_M / 2 / TO_SUN[1] + ROOM_M
        self.assertGreater(self.length(ident), to_the_ground)
        self.assertLess(self.length(ident), to_the_ground + 2.5)

    def test_the_copy_names_the_city_and_the_sun_and_keeps_the_rest(self):
        self.assertEqual(self.layout["shadows"]["city"], self.city)
        for traced, expected in zip(self.layout["shadows"]["to_sun"], TO_SUN):
            self.assertAlmostEqual(traced, expected)
        self.assertEqual(self.layout["city"], self.city)
        without = [{key: value for key, value in entry.items() if key != "shadow_m"}
                   for entry in self.layout["plants"]]
        self.assertEqual(without, PLANTS)

    def test_on_open_ground_the_shadow_ends_by_the_plant(self):
        self.assert_ends_on_the_ground_it_stands_on("open")

    def test_a_wall_ends_a_shadow_that_would_fall_far(self):
        self.assertLess(self.length("ledge"), 9.0)

    def test_past_a_roofs_edge_the_shadow_reaches_the_ground_below(self):
        self.assertLessEqual(self.end_of_the_length("roof-edge"), 0.0)

    def test_past_a_bridges_edge_the_shadow_reaches_the_street(self):
        self.assertLessEqual(self.end_of_the_length("bridge-edge"), -8.0)

    def test_in_the_middle_of_a_bridge_the_shadow_stays_on_it(self):
        self.assert_ends_on_the_ground_it_stands_on("bridge-middle")

    def test_a_plant_in_the_citys_shadow_gets_the_size_of_its_box(self):
        for ident in ("street-under-bridge", "house-shadow"):
            with self.subTest(ident):
                self.assertEqual(self.length(ident), BOX_SIZE_M)

    def test_a_shadow_that_meets_nothing_has_no_length(self):
        self.assertNotIn("shadow_m", self.plants["over-the-rim"])

    def test_a_mesh_too_wide_to_be_a_plant_has_no_length(self):
        self.assertNotIn("shadow_m", self.plants["sheet-of-moss"])

    def test_a_narrow_gap_lets_the_shadow_through_or_leaves_no_length(self):
        # Only the finer grid sees through the first: the two disagree.
        self.assertNotIn("shadow_m", self.plants["slit-between-the-coarse-lines"])
        self.assertLessEqual(self.end_of_the_length("slit-under-a-coarse-line"), -8.0)

    def test_past_a_wide_gap_the_shadow_reaches_the_floor_below(self):
        self.assertLessEqual(self.end_of_the_length("wide-slit"), -8.0)

    def test_a_hanging_plant_is_traced_from_where_it_hangs(self):
        self.assertLessEqual(self.end_of_the_length("hanging"), 0.0)
        # An upright plant at the same place would reach 11 m.
        self.assertLess(self.length("hanging"), 9.5)

    def test_stone_between_ends_the_shadow(self):
        for ident in ("stone", "one-sided-front"):
            with self.subTest(ident):
                self.assertGreater(self.end_of_the_length(ident), 0.0)

    def test_what_does_not_stop_the_sun_lets_the_shadow_through(self):
        for ident in (*(kind for kind in BETWEEN if kind != "stone"), "omitted", "replaced",
                      "one-sided-back"):
            with self.subTest(ident):
                self.assertLessEqual(self.end_of_the_length(ident), 0.0)

    def test_it_says_what_it_found(self):
        self.assertIn(f"{len(PLANTS)} plants: {len(PLANTS) - 3} with a length",
                      self.run_of_the_tool.stdout)
        self.assertIn("3 followed to the keel (1 of them as the two grids disagree), "
                      "2 wholly in the city's shadow", self.run_of_the_tool.stdout)
        for spacing in (5, 2.5):
            self.assertIn(f"{spacing} cm grid, part 1 of 1", self.run_of_the_tool.stderr)


class LinesThatStartByASurface(unittest.TestCase):
    """The tracer asked about single points round a terrace that ends in the east at 0, over a
    street 8 m lower."""

    @classmethod
    def setUpClass(cls):
        cls.scratch = tempfile.TemporaryDirectory()
        folder = Path(cls.scratch.name)
        terrace_and_street = np.array(floor(-20, 0, 0) + floor(-20, 40, -8), "f4")
        trace.write_soup(folder / "soup.bin", terrace_and_street.reshape(-1, 3, 3))
        cls.program, cls.soup = trace.compile_tracer(folder), folder / "soup.bin"

    @classmethod
    def tearDownClass(cls):
        cls.scratch.cleanup()

    def shadow_from(self, east, up):
        return float(trace.trace(self.program, self.soup, np.array([(east, up, 0.0)]))[0])

    def test_a_line_that_starts_close_over_or_under_the_terrace_ends_on_it(self):
        for up in (0.004, 0.001, -0.001, -0.004):
            with self.subTest(up):
                self.assertLess(self.shadow_from(-5.0, up), 0.01)

    def test_a_line_that_starts_just_past_the_edge_goes_down_to_the_street(self):
        for up in (0.004, 0.0, -0.004):
            with self.subTest(up):
                self.assertAlmostEqual(self.shadow_from(0.01, up) * TO_SUN[1], 8.0 + up, places=2)


class Refusals(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.folder = Path(scratch.name)
        self.release = self.folder / "release"

    def test_the_release_is_never_written(self):
        write_release(self.release)
        layout = self.release / "gardens" / "garden-layout.json"
        before = layout.read_bytes()
        result = run(self.release, layout)
        self.assertEqual(result.returncode, 1)
        self.assertIn("never written", result.stderr)
        self.assertEqual(layout.read_bytes(), before)

    def test_gardens_of_another_city_are_not_traced(self):
        write_release(self.release, layout_city="a" * 64)
        out = self.folder / "traced.json"
        result = run(self.release, out)
        self.assertEqual(result.returncode, 1)
        self.assertIn("a" * 64, result.stderr)
        self.assertFalse(out.exists())


if __name__ == "__main__":
    unittest.main()

"""Small registered cities for the walking tiles."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
from io import StringIO
import json
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bake_walk_tiles as baker
from test_walk_gardens import planted
from test_cut_weigh_house_rooms import solid, walking_model
from test_walk_water import deep_points, slab
from walk_water import BODY_HEIGHT, FOOTING_HEIGHT

STONE, WATER = "Houses | Stone", "Pond | Still water"
NO_FLOW = np.zeros((1, 3, 3), "<f4")
# The rim cuts each corner of a square pond by a third of a real mm, which the grid makes one line.
SLIVERS = 4 * 2


def model(faces, material, node="stone"):
    points = np.asarray(faces, "<f4").reshape(-1, 3)
    binary = points.tobytes()
    primitive = dict(attributes=dict(POSITION=0)) | (dict(material=0) if material else {})
    doc = dict(scene=0, scenes=[dict(nodes=[0])], nodes=[dict(name=node, mesh=0)], materials=[dict(name=material)],
               meshes=[dict(primitives=[primitive])],
               buffers=[dict(byteLength=len(binary))], bufferViews=[dict(buffer=0, byteLength=len(binary))],
               accessors=[dict(bufferView=0, count=len(points), componentType=5126, type="VEC3")])
    text = json.dumps(doc).encode()
    text += b" " * (-len(text) % 4)
    return (struct.pack("<4sIII4s", b"glTF", 2, 28 + len(text) + len(binary), len(text), b"JSON") + text
            + struct.pack("<I4s", len(binary), b"BIN\0") + binary)


def build_city(root, *parts, flow=NO_FLOW, flow_material=None):
    """A city of (material, faces) or (material, faces, node) parts, and `flow` as its flowing water."""
    city = root / "city"
    folders = {name: city / name for name in ("release-2c4e6706", "threshold", "modules/detail", "water")}
    for folder in folders.values():
        folder.mkdir(parents=True)
    entries = []
    for number, (material, faces, *node) in enumerate(parts):
        raw, name = model(faces, material, *node), f"part-{number}"
        (folders["modules/detail"] / f"{name}.glb").write_bytes(raw)
        entries.append(dict(id=name, translation=[0, 0, 0],
                            detail=dict(file=f"../modules/detail/{name}.glb", bytes=len(raw),
                                        sha256=hashlib.sha256(raw).hexdigest())))
    (folders["water"] / "flow.glb").write_bytes(model(flow, flow_material))
    for file in (folders["threshold"] / "placement.json", folders["release-2c4e6706"] / "parts.json"):
        file.write_text(json.dumps(dict(parts=entries)))
    return city


def wall(east, south, bottom, top):
    """An upright piece that runs from north to south for one unit."""
    a, b, c, d = (east, bottom, south), (east, bottom, south + 1), (east, top, south + 1), (east, top, south)
    return np.array([[a, b, c], [a, c, d]], "<f4")


LEAF = "Weigh House | Front great-gate middle"
BESIDE_THE_GATE = [solid((-32, 57, -9.2), (-8, 88, -8.8)), solid((12, 57, -9.2), (36, 88, -8.8))]


def front(west, east, south):
    """An upright piece from west to east, as of the front or of its gate."""
    a, b, c, d = (west, 57, south), (east, 57, south), (east, 88, south), (west, 88, south)
    return np.array([[a, b, c], [a, c, d]], "<f4")


def house():
    """Paving up to the glass, the shut gate, and stone that the game hides in the rooms."""
    return ((STONE, slab(-60, 60, -11, 60, 57)), (LEAF, front(-8, 12, -9)),
            (STONE, front(-30, 30, -20), "house | behind the gate"))


def rooms_file(root, **more):
    """A hall behind the front, and its floor that leads out through the gate."""
    path = root / "Walking.glb"
    path.write_bytes(walking_model(
        Floor=[solid((-32, 56.5, -39), (36, 57, -9.2)), solid((-8, 56.5, -9.2), (12, 57, -4.8))],
        Ceiling=[solid((-32, 88, -39), (36, 88.4, -9.2))], Wall=BESIDE_THE_GATE, **more))
    return path


class Tiles(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def bake(self, *parts, name="tiles", **more):
        self.city = build_city(self.root, *parts, **more)
        self.out = self.root / name
        return baker.bake(self.city, self.out)

    def cell(self, index, east, south):
        entry = next(cell for cell in index["cells"] if (cell["east"], cell["south"]) == (east, south))
        raw = (self.out / entry["file"]).read_bytes()
        self.assertEqual((len(raw), hashlib.sha256(raw).hexdigest()), (entry["bytes"], entry["sha256"]))
        faces = baker.unpacked(raw, bytes.fromhex(index["register_sha256"]), (east, south))
        self.assertEqual(len(faces), entry["triangles"])
        return faces

    def test_a_cell_gives_back_its_triangles(self):
        faces = np.concatenate([slab(-29, -3, -27, -5, 1.25, 7), wall(-20, -20, 1, 9)])
        own = self.cell(self.bake((STONE, faces)), -1, -1)
        key = lambda triangles: sorted(sorted(map(tuple, t)) for t in triangles.astype(float).round(2).tolist())
        self.assertEqual(key(own), key(faces))

    def test_a_wall_beside_the_border_stands_in_both_cells(self):
        near, far = baker.CELL + baker.BORDER - 0.1, baker.CELL + baker.BORDER + 0.1
        index = self.bake((STONE, slab(10, 28, 10, 28, 0)), (STONE, wall(near, 20, 0, 6)), (STONE, wall(far, 24, 0, 6)))
        east_ends = self.cell(index, 0, 0)[:, :, 0].max(1)
        self.assertEqual((abs(east_ends - near) < 0.01).sum(), 2)
        self.assertEqual((abs(east_ends - far) < 0.01).sum(), 0)
        self.assertEqual(len(self.cell(index, 1, 0)), 4)

    def test_the_same_city_gives_the_same_bytes(self):
        parts = [(STONE, slab(-70, 70, -70, 70, 0, 4)), (STONE, slab(0, 30, 0, 30, -3)), (WATER, slab(0, 30, 0, 30, 6))]
        self.bake(*parts, name="first")
        baker.bake(self.city, self.root / "second")
        first, second = ({path.name: path.read_bytes() for path in (self.root / name).iterdir()}
                         for name in ("first", "second"))
        self.assertGreater(len(first), 4)
        cells = [(cell["east"], cell["south"]) for cell in json.loads(first[baker.INDEX])["cells"]]
        self.assertEqual(cells, sorted(cells))
        self.assertEqual(first, second)

    def test_still_and_flowing_water_have_a_rim_and_are_not_solid_themselves(self):
        bed, water = slab(0, 30, 0, 30, 0), slab(5, 25, 5, 25, 3)
        still = self.bake((STONE, bed), (WATER, water))
        self.assertGreater(still["rim_triangles"], 0)
        self.assertEqual(len(self.cell(still, 0, 0)), len(bed) + still["rim_triangles"] - SLIVERS)
        for name in (None, "Foam"):
            with tempfile.TemporaryDirectory() as folder:
                city = build_city(Path(folder), (STONE, bed), flow=water, flow_material=name)
                flowing = baker.bake(city, Path(folder) / "tiles")
            self.assertEqual(flowing["rim_triangles"], still["rim_triangles"])

    def test_the_cells_hold_the_footing_of_a_way_over_the_water(self):
        index = self.bake((STONE, slab(-40, -10, 250, 280, -5)), (WATER, slab(-40, -10, 250, 280, -0.25)))
        height = self.cell(index, -1, 8)[:, :, 1]
        self.assertTrue(np.isclose(height, FOOTING_HEIGHT, atol=0.01).all(1).any())

    def test_the_deep_water_stands_beside_the_cells_and_can_be_added_later(self):
        index = self.bake((STONE, slab(-40, 40, 0, 40, 0)), (WATER, slab(-10, 10, 10, 20, 3)),
                          flow=slab(-35, -30, 5, 35, 2))
        file, text = self.out / baker.WATER_FILE, (self.out / baker.INDEX).read_bytes()
        self.assertNotIn(baker.WATER_FILE.encode(), text)
        raw = file.read_bytes()
        points = deep_points(raw)
        self.assertEqual(set(points.values()), {(3, 0), (2, 0)})
        self.assertEqual(len(points), (20 * 10 + 5 * 30) * 4)
        self.assertIn(bytes.fromhex(index["register_sha256"]), raw)
        self.assertIn(bytes.fromhex(index["flow_sha256"]), raw)
        file.unlink()
        with redirect_stdout(StringIO()):
            self.assertEqual(baker.main([str(self.city), str(self.out), "--only-water"]), 0)
        self.assertEqual(file.read_bytes(), raw)
        self.assertEqual((self.out / baker.INDEX).read_bytes(), text)

    def test_deep_water_is_never_added_to_another_citys_or_damaged_cells(self):
        index = self.bake((STONE, slab(0, 20, 0, 20, 0)), (WATER, slab(5, 10, 5, 10, 3)))
        cell = self.out / index["cells"][0]["file"]
        whole = cell.read_bytes()
        cell.write_bytes(whole[:-1] + bytes([whole[-1] ^ 1]))
        with self.assertRaisesRegex(ValueError, "damaged"):
            baker.add_water(self.city, self.out)
        cell.write_bytes(whole)
        (self.city / "water/flow.glb").write_bytes(model(slab(0, 1, 0, 1, 1), None))
        with self.assertRaisesRegex(ValueError, "another city"):
            baker.add_water(self.city, self.out)

    def test_water_that_cannot_be_told_is_refused(self):
        with self.assertRaisesRegex(ValueError, "without a material"):
            self.bake((None, slab(0, 30, 0, 30, 0)))

    def test_a_city_without_its_flowing_water_is_refused(self):
        city = build_city(self.root, (STONE, slab(0, 30, 0, 30, 0)))
        (city / "water/flow.glb").unlink()
        with self.assertRaises(OSError):
            baker.bake(city, self.root / "tiles")

    def test_a_cell_too_large_for_sixteen_bits_is_refused(self):
        with self.assertRaisesRegex(ValueError, r"\.solid: longer than 512 units"):
            self.bake((STONE, slab(0, 1000, 0, 30, 0)))

    def test_more_corners_than_sixteen_bits_count(self):
        strips = np.concatenate([slab(0.1 * i, 0.1 * i + 0.05, 0.1 * j, 0.1 * j + 0.05, 0)
                                 for i in range(130) for j in range(130)])
        self.assertEqual(len(self.cell(self.bake((STONE, strips)), 0, 0)), len(strips))

    def test_a_corner_has_the_same_bits_in_every_cell_that_holds_it(self):
        # Crosses the border at 32; more stone gives each cell a low corner and a length of its own.
        crossing = np.array([[(30.123, 5.777, 3.331), (33.456, 5.779, 9.997), (31.999, 9.013, 4.444)]], "<f4")
        index = self.bake((STONE, crossing), (STONE, slab(-25.3, 3.1, 1.7, 9.2, -7.31)), (STONE, slab(40.2, 171.9, 2.2, 3.3, 77.7)))
        self.assertEqual(index["steps_per_unit"], baker.STEPS_PER_UNIT)
        lows = [self.cell(index, east, 0).min((0, 1)).tolist() for east in (0, 1)]
        self.assertNotEqual(*lows)
        for root in (0, 1600):
            held = [self.cell(index, east, 0) + np.float32([0, root, 0]) for east in (0, 1)]
            near = [cell[np.abs(cell - crossing - np.float32([0, root, 0])).max((1, 2)) < 0.01] for cell in held]
            self.assertEqual([part.shape[0] for part in near], [1, 1])
            self.assertEqual(*(sorted(part.reshape(-1, 3).tolist()) for part in near))

    def test_a_triangle_that_the_grid_makes_flat_is_left_out_and_the_floor_stays_closed(self):
        # Two strips with a gapless seam of slivers between them, far thinner than the grid.
        seam = 10.0011
        floor = np.concatenate([slab(0, 10, 0, 20, 1), slab(10, seam, 0, 20, 1), slab(seam, 20, 0, 20, 1)])
        cell = self.cell(self.bake((STONE, floor)), 0, 0)
        self.assertEqual(len(cell), 4)
        ways = np.cross(cell[:, 1] - cell[:, 0], cell[:, 2] - cell[:, 0])
        self.assertEqual(np.abs(ways[:, 1]).sum() / 2, 400)

    def test_three_corners_on_one_line_are_no_triangle(self):
        line = np.array([[(0, 1, 0), (1, 1, 0.001), (2, 1, 0)]], "<f4")
        self.assertEqual(len(self.cell(self.bake((STONE, slab(0, 30, 0, 30, 0)), (STONE, line)), 0, 0)), 2)

    def test_a_damaged_or_foreign_cell_is_refused(self):
        index = self.bake((STONE, slab(0, 30, 0, 30, 0)))
        raw, digest = (self.out / "0_0.solid").read_bytes(), bytes.fromhex(index["register_sha256"])
        for damaged, register, cell in ((raw[:-1], digest, (0, 0)), (raw[:20], digest, (0, 0)),
                                        (raw, bytes(32), (0, 0)), (raw, digest, (0, 1)),
                                        (raw[:-2] + b"\xff\xff", digest, (0, 0)),
                                        (raw.replace(struct.pack("<f", 1 / 128), struct.pack("<f", 1 / 100)), digest, (0, 0)),
                                        (raw[:56] + struct.pack("<f", 0.001) + raw[60:], digest, (0, 0))):
            with self.assertRaises(ValueError):
                baker.unpacked(damaged, register, cell)

    def bake_house(self, *parts, name="tiles", **more):
        self.city = build_city(self.root, *(parts or house()))
        return baker.bake(self.city, self.root / name, rooms_file(self.root, **more))

    def rooms_of(self, index, name="tiles"):
        raw = (self.root / name / baker.ROOMS).read_bytes()
        self.assertEqual(hashlib.sha256(raw).hexdigest(), index["rooms"]["sha256"])
        return baker.unpacked(raw, bytes.fromhex(index["register_sha256"]), baker.NO_CELL)

    def test_the_gate_stands_open_in_the_cells_and_the_rooms_have_a_file_of_their_own(self):
        index = self.bake_house()
        self.out = self.root / "tiles"
        paving = self.cell(index, 0, -1)
        self.assertEqual((len(paving), np.ptp(paving[:, :, 1])), (2, 0), "no leaf, no hidden stone, no room")
        self.assertEqual(index["rooms"]["low"], [-32, 56.5, -39])
        self.assertEqual(index["rooms"]["asked_high"][2], np.float32(-4.8) + baker.BORDER)
        rooms = self.rooms_of(index)
        self.assertEqual(len(rooms), 5 * 12 + 2)

    def test_the_rooms_file_knows_the_stone_that_a_body_meets_before_the_glass(self):
        near, far = -4.8 + 2 * baker.BORDER - 0.1, -4.8 + 2 * baker.BORDER + 0.1
        post = lambda south: (STONE, front(3, 4, south))
        index = self.bake_house(*house(), post(near), post(far), post(-12))
        rooms = self.rooms_of(index)
        posts = [(abs(rooms[:, :, 2] - south) < 0.01).all(1).sum() for south in (near, far, -12)]
        self.assertEqual(posts, [2, 0, 0])

    def test_the_rooms_file_holds_the_city_on_every_side_of_the_house(self):
        inside, reach = 0.1, baker.BORDER
        sides = dict(west=slab(-60, -32 - inside, -30, -20, 57), east=slab(36 + inside, 60, -30, -20, 57),
                     north=slab(-8, 12, -60, -39 - inside, 57), above=slab(-8, 12, -30, -20, 88.4 + reach + BODY_HEIGHT - inside),
                     below=slab(-8, 12, -30, -20, 56.5 - BODY_HEIGHT - reach + inside))
        index = self.bake_house(*house(), *((STONE, faces) for faces in sides.values()))
        rooms = self.rooms_of(index)
        for side, faces in sides.items():
            found = [np.abs(rooms - face).max((1, 2)).min() < 0.01 for face in faces]
            self.assertTrue(all(found), side)
        self.assertEqual(index["rooms"]["asked_low"], [-32 - reach, 56.5 - BODY_HEIGHT, -39 - reach])
        np.testing.assert_allclose(index["rooms"]["asked_high"], [36 + reach, 88.4 + reach, -4.8 + reach], atol=1e-4)

    def test_the_rooms_file_holds_what_a_body_at_the_edge_of_its_box_meets(self):
        edge = baker.BORDER + 1.5
        sides = dict(west=slab(-60, -32 - edge, -30, -20, 57), east=slab(36 + edge, 60, -30, -20, 57),
                     north=slab(-8, 12, -60, -39 - edge, 57))
        rooms = self.rooms_of(self.bake_house(*house(), *((STONE, faces) for faces in sides.values())))
        for side, faces in sides.items():
            self.assertTrue(all(np.abs(rooms - face).max((1, 2)).min() < 0.01 for face in faces), side)

    def test_a_terrace_that_reaches_into_a_room_stays_in_the_rooms_file(self):
        terrace, inside = slab(-45, -31, -30, -20, 57), slab(-20, -10, -30, -20, 57)
        rooms = self.rooms_of(self.bake_house(*house(), (STONE, terrace), (STONE, inside)))
        held = [[np.abs(rooms - face).max((1, 2)).min() < 0.01 for face in faces] for faces in (terrace, inside)]
        self.assertEqual(held, [[True, True], [False, False]])

    def test_water_before_the_house_has_its_rim_in_the_rooms_file_too(self):
        dry = self.rooms_of(self.bake_house(name="dry"), "dry")
        shutil.rmtree(self.city)
        index = self.bake_house(*house(), (WATER, slab(-6, 10, -8, -5, 58)))
        self.assertGreater(index["rim_triangles"], 0)
        self.assertEqual(len(self.rooms_of(index)), len(dry) + index["rim_triangles"] - SLIVERS)

    def test_the_entry_names_the_walking_model(self):
        index = self.bake_house()
        self.assertEqual(index["rooms"]["walking_sha256"], hashlib.sha256(rooms_file(self.root).read_bytes()).hexdigest())

    def test_other_rooms_change_their_own_file_alone(self):
        self.bake_house(name="first")
        first = {path.name: path.read_bytes() for path in (self.root / "first").glob("*.solid")}
        baker.bake(self.city, self.root / "second", rooms_file(self.root, Pillar=[solid((0, 57, -30), (2, 88, -28))]))
        second = {path.name: path.read_bytes() for path in (self.root / "second").glob("*.solid")}
        self.assertEqual({name for name in first if first[name] != second[name]}, {baker.ROOMS})
        self.assertEqual(first.keys(), second.keys())

    def test_rooms_full_of_stone_are_refused(self):
        with self.assertRaisesRegex(ValueError, "cut_weigh_house_rooms"):
            self.bake_house((STONE, slab(-60, 60, -11, 60, 57)))

    def test_a_city_that_cannot_be_read_ends_with_a_reason(self):
        from test_walk_greenhouse import delivered
        city = build_city(self.root, (STONE, slab(0, 30, 0, 30, 0)))
        house = delivered(self.root, baker.registered_parts(city)[0])
        (city / "modules/detail/part-0.glb").write_bytes(b"other")
        said = StringIO()
        with redirect_stderr(said), redirect_stdout(StringIO()):
            self.assertEqual(baker.main([str(city), str(self.root / "tiles"), "--gardens", str(planted(self.root, city)),
                                         "--greenhouse", str(house)]), 1)
        self.assertIn("part-0", said.getvalue())
        self.assertEqual(sorted(path.name for path in self.root.iterdir()), ["city", "gardens", "greenhouse"],
                         "nothing half done is left")


if __name__ == "__main__":
    unittest.main()

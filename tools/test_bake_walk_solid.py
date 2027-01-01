"""Small registered cities for the square's collision bake."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
from io import StringIO
import json
from pathlib import Path
import re
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bake_walk_solid as baker
from check_city_walk_grid import COLUMNS, NORTH, ROWS, WEST
from rock_city_heights import MISSING
from test_check_city_buildings import triangle
from test_cut_weigh_house_rooms import solid, walking_model


FLOOR = [(0, 0, 0), (0, 0, 2), (2, 0, 0)]
PRIMITIVE = dict(attributes={"POSITION": 0}, indices=1, material=0)


def mesh(name, *materials):
    return dict(name=name, primitives=[dict(PRIMITIVE, material=i) for i in materials or (0,)])


def quantized_triangle():
    # Three signed shorts and two padding bytes per vertex. -32768 must become exactly -1.
    raw = triangle(corners=FLOOR, bufferViews=[dict(buffer=0, byteLength=24, byteStride=8),
                                               dict(buffer=0, byteOffset=36, byteLength=6)],
                   accessors=[dict(bufferView=0, componentType=5122, normalized=True,
                                   type="VEC3", count=3),
                              dict(bufferView=1, componentType=5123, type="SCALAR", count=3)],
                   nodes=[dict(children=[1], matrix=[1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 4, 1, 5, 1]),
                          dict(mesh=0, scale=[2, 1, 3], rotation=[0, 1, 0, 0]),
                          dict(mesh=0)])
    points = struct.pack("<3h2x3h2x3h2x", 0, 0, 0, 0, 0, -32768, 32767, 0, 0)
    return raw[:-44] + points + raw[-20:]


class WalkSolid(unittest.TestCase):
    def test_only_the_moving_leaf_is_missing_from_static_stone(self):
        fixed = baker.Obstacles(with_rooms=True)
        for side in ("left", "right"):
            for level in ("near", "middle", "far"):
                self.assertFalse(fixed.node(f"door-{side}-{level}-076"))
                self.assertTrue(fixed.node(f"great-door-{level}-076"))
                self.assertTrue(fixed.node(f"door-{side}-{level}-076-wall"))
        self.assertTrue(fixed.node("entrance-room-076"))
        self.assertEqual(fixed.hidden_nodes, 0)

    def test_the_terrace_doors_of_the_lantern_towers_move_and_their_stone_stays(self):
        fixed = baker.Obstacles(with_rooms=True)
        for tower in ("50", "58"):
            for side in ("west", "east"):
                self.assertFalse(fixed.node(f"tower-{tower}-terrace-door-{side}"))
            for part in ("terrace", "outside", "step-01", "wall-01-01", "rail-bars", "way-in"):
                self.assertTrue(fixed.node(f"tower-{tower}-{part}"), part)
        self.assertTrue(fixed.node("tower-51-terrace-door-west"))

    def test_old_lift_remains_solid_and_a_moving_lift_requires_every_panel(self):
        old = baker.Obstacles(with_rooms=True)
        service = baker.Obstacles(with_rooms=True, moving_lift=True)
        for name in ("shaft-and-landing-stops", "instrument-lock", "upperwest-jamb",
                     "lift-leaf-near-009", "cabin-trim", "concourse-and-lower-passage"):
            self.assertTrue(service.node(name), name)
        for name in ("cabin", "carupperwest", "caruppereast", "carlowerwest", "carlowereast",
                     "upperwest", "uppereast", "lowerwest", "lowereast",
                     "laboratory-lock-west-leaf", "laboratory-lock-east-leaf"):
            self.assertTrue(old.node(name))
            self.assertFalse(service.node(name))
        old.check_lift()
        with self.assertRaisesRegex(baker.BakeError, "lift-leaf"):
            service.check_lift()
        for number in range(1, 9):
            for level in ("near", "middle", "far"):
                panel = f"lift-leaf-{level}-{number:03}"
                self.assertTrue(old.node(panel))
                self.assertFalse(service.node(panel))
        service.check_lift()

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        self.city = root / "city"
        self.register = self.city / "release-2c4e6706/parts.json"
        self.placement = self.city / "threshold/placement.json"
        self.detail = self.city / "modules/detail"
        for path in (self.register.parent, self.placement.parent, self.detail):
            path.mkdir(parents=True)
        self.out = root / "square.solid"
        self.report = root / "square.json"
        self.picture = root / "square.png"

    def install(self, **models):
        parts = []
        for name, (raw, translation) in models.items():
            (self.detail / f"{name}.glb").write_bytes(raw)
            detail = dict(file=f"../modules/detail/{name}.glb", bytes=len(raw),
                          sha256=hashlib.sha256(raw).hexdigest())
            parts.append(dict(id=name, translation=translation, detail=detail))
        self.placement.write_text(json.dumps(dict(parts=parts)))
        self.register.write_text(json.dumps(dict(parts=parts), indent=2))

    def heights(self, measured):
        grid = np.full((ROWS, COLUMNS), MISSING, "<i2")
        for (east, south), cm in measured.items():
            grid[south - NORTH, east - WEST] = cm
        (self.city / "heights.bin").write_bytes(grid.tobytes())

    def bake(self, *options, status=0):
        self.log = StringIO()
        with redirect_stdout(self.log), redirect_stderr(self.log):
            result = baker.main([str(self.city), str(self.out), "--report", str(self.report), *options])
        self.assertEqual(result, status, self.log.getvalue())
        if self.report.exists():
            return json.loads(self.report.read_text())

    def triangles(self):
        raw = self.out.read_bytes()
        magic, digest, count = struct.unpack_from("<8s32sI", raw)
        self.assertEqual(magic, b"AFSOLID1")
        self.assertEqual(digest, hashlib.sha256(self.register.read_bytes()).digest())
        self.assertEqual(len(raw), 44 + 36 * count)
        return np.frombuffer(raw, "<f4", offset=44).reshape(count, 3, 3)

    def test_two_translations_once_header_counts_and_repeatable_bytes(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]),
                     gate=(triangle(corners=FLOOR), [1, 57, -2]))
        report = self.bake()
        faces = self.triangles()
        np.testing.assert_array_equal(faces[0], np.array(FLOOR) + [3, 36, 100])
        np.testing.assert_array_equal(faces[1], np.array(FLOOR) + [1, 57, -2])
        self.assertEqual(report["parts"], {"square": 1, "gate": 1})
        self.assertIn("gate", self.log.getvalue())
        self.assertEqual(report["triangles"], len(faces))
        self.assertEqual(report["bytes"], self.out.stat().st_size)
        self.assertEqual(report["box_low_m"], [-62, 30, -2])
        self.assertEqual(report["box_high_m"], [62, 66, 142])
        before = self.out.read_bytes()
        self.bake()
        self.assertEqual(before, self.out.read_bytes())

    def test_surface_names_follow_their_faces_through_material_filtering(self):
        plain = dict(attributes={"POSITION": 0}, indices=1)
        surfaces = [dict(plain, material=i) for i in range(3)] + [plain]
        raw = triangle(corners=FLOOR, meshes=[dict(primitives=surfaces)],
                       materials=[dict(name="Rock floor"), dict(name="Glass"), dict(name="Paving")])
        part = dict(id="gate", translation=[3, 5, 7])
        box = baker.Box(np.zeros(3), np.full(3, 10.))
        groups = list(baker.solid_surfaces(raw, part, baker.Obstacles(False), box))
        self.assertEqual([name for name, _ in groups], ["Rock floor", "Paving", ""])
        faces = list(baker.solid_faces(raw, part, baker.Obstacles(False), box))
        np.testing.assert_array_equal(faces, [triangles for _, triangles in groups])
        np.testing.assert_array_equal(faces[0][0], np.array(FLOOR) + [3, 5, 7])

    def test_default_scene_nested_matrix_rotation_scale_and_normalized_shorts(self):
        self.install(gate=(quantized_triangle(), [3, 36, 100]))
        self.assertEqual(self.bake()["parts"], {"gate": 1})
        np.testing.assert_array_equal(self.triangles()[0], [[7, 37, 105], [7, 37, 108], [5, 37, 105]])

    def test_middle_and_unlevelled_only_turning_subtree_absent(self):
        names = ["post-near-7", "post-middle-7", "post-far-7", "bracket", "wheel"]
        nodes = [dict(mesh=i, translation=[i, 0, 0]) for i in range(len(names))]
        nodes[4].update(name="orbit-21", children=[5])
        nodes.append(dict(mesh=3))
        raw = triangle(corners=FLOOR, scenes=[dict(nodes=list(range(5)))], nodes=nodes,
                       meshes=[mesh(name) for name in names])
        self.install(armillary=(raw, [3, 36, 100]))
        self.assertEqual(self.bake()["parts"], {"armillary": 2})
        self.assertCountEqual(self.triangles()[:2, 0, 0], [4, 6])

    def test_a_family_without_a_middle_level_stands_at_its_near_one(self):
        names = ["window-near-a", "window-near-b", "window-middle", "post-near", "post-far"]
        raw = triangle(corners=FLOOR, scenes=[dict(nodes=list(range(5)))],
                       nodes=[dict(mesh=i, translation=[i, 0, 0]) for i in range(5)],
                       meshes=[mesh(name) for name in names])
        self.install(front=(raw, [3, 36, 100]))
        self.assertEqual(self.bake()["parts"], {"front": 2})
        self.assertCountEqual(self.triangles()[:2, 0, 0], [5, 6])

    def test_panes_water_plants_and_light_pass_but_lamp_stone_and_brass_stay(self):
        names = ["Canal | Still water.001", "Lit panes", "Window | Glass", "Lantern | Lamp",
                 "Houses | Honey light", "Garden | Wisteria", "Houses | Myrtle",
                 "Lamp | Stone", "Light brass", "Water | Panels"]
        raw = triangle(corners=FLOOR, materials=[dict(name=n) for n in names],
                       meshes=[mesh("lamp-near", *range(len(names)))])
        self.install(lamp=(raw, [3, 36, 100]))
        self.assertEqual(self.bake()["parts"], {"lamp": 3})

    def test_pass_through_lists_match_home_cover_map(self):
        source = (Path(__file__).resolve().parents[1] /
                  "crates/aetherfall/src/home/cover_map.rs").read_text()
        for name in ("PASSED_THROUGH", "LOW_PLANTS"):
            with self.subTest(name=name):
                array = re.search(rf"const {name}:.*?=\s*\[(.*?)\];", source, re.S)
                self.assertIsNotNone(array)
                self.assertCountEqual(getattr(baker, name), re.findall(r'"([^"]+)"', array[1]))

    def test_box_keeps_crossings_and_touches_but_not_just_overlapping_bounds(self):
        crossing = [(-5, 0, 0), (5, 0, 0), (3, 0, 8)]
        miss = [(0, 0, 3), (3, 0, 0), (3, 0, 3)]
        beyond = [(4, 0, 0), (0, 4, 0), (0, 0, 4)]
        self.install(crossing=(triangle(corners=crossing), [0, 0, 0]),
                     corner=(triangle(corners=miss), [0, 0, 0]),
                     plane=(triangle(corners=beyond), [0, 0, 0]),
                     touch=(triangle(corners=FLOOR), [1, 0, 1]),
                     above=(triangle(corners=FLOOR), [0, 3, 0]))
        result = self.bake("--box-low", "-1", "-1", "-1", "--box-high", "1", "1", "1")
        self.assertEqual(result["parts"], dict(crossing=1, corner=0, plane=0, touch=1, above=0))
        np.testing.assert_array_equal(self.triangles()[0], crossing)

    def test_three_metre_rim_on_all_four_sides_at_floor_height(self):
        self.install(paving=(triangle(corners=[(-5, 0, -5), (-5, 0, 10), (10, 0, -5)]), [0, 36, 0]))
        result = self.bake("--box-low", "-1", "30", "-1", "--box-high", "1", "66", "1")
        walls = self.triangles()[1:]
        self.assertEqual(result["rim_triangles"], len(walls))
        for axis in (0, 2):
            for side in (-1, 1):
                faces = walls[(walls[:, :, axis] == side).all(axis=1)]
                self.assertGreaterEqual(len(faces), 2)
                self.assertEqual(set(faces[:, :, 1].flat), {36, 39})
                self.assertEqual((faces[:, :, 2-axis].min(), faces[:, :, 2-axis].max()), (-1, 1))

    def test_floor_crossing_the_vertical_limits_only_raises_a_rim_inside_them(self):
        slope = [(-5, 25, -5), (-5, 25, 10), (10, 40, -5)]
        self.install(ramp=(triangle(corners=slope), [0, 0, 0]))
        self.bake("--box-low", "-1", "30", "-1", "--box-high", "1", "31", "1")
        walls = self.triangles()[1:]
        self.assertEqual(walls[:, :, 1].min(), 30)
        self.assertEqual(walls[:, :, 1].max(), 34)

    def test_nonfinite_even_outside_the_box_is_refused_before_writing(self):
        self.install(bad=(triangle(height=float("nan")), [900, 0, 0]))
        self.bake(status=1)
        self.assertIn("finite", self.log.getvalue())
        self.assertIn("bad", self.log.getvalue())
        self.assertFalse(self.out.exists())

    def test_detail_and_placement_must_match_the_register(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]))
        self.placement.write_text('{"parts": []}')
        self.bake(status=1)
        self.assertIn("placement", self.log.getvalue())
        self.placement.write_bytes(self.register.read_bytes())
        (self.detail / "square.glb").write_bytes(triangle(height=2))
        self.bake(status=1)
        self.assertIn("SHA256", self.log.getvalue())
        self.assertFalse(self.out.exists())

    def test_duplicate_placement_is_refused(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]))
        parts = json.loads(self.placement.read_text())["parts"]
        self.placement.write_text(json.dumps(dict(parts=parts * 2)))
        self.bake(status=1)
        self.assertIn("placement", self.log.getvalue())
        self.assertFalse(self.out.exists())

    def test_roof_hides_neither_a_floor_nor_a_hole(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]),
                     roof=(triangle(corners=FLOOR), [4, 40, 100]))
        self.heights({(4, 100): 3600, (6, 100): 3600})
        check = self.bake()["height_check"]
        self.assertEqual(check["differences"], [])
        self.assertEqual(check["missing_hits"], [dict(east=6, south=100, expected_m=36)])

    def test_only_measured_floors_inside_vertical_limits_count(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]))
        self.heights({(3, 100): 2999, (4, 100): 6601, (5, 100): 3000, (6, 100): 6600})
        check = self.bake()["height_check"]
        self.assertEqual(check["measured"], 2)
        self.assertEqual([cell["east"] for cell in check["missing_hits"]], [5, 6])

    def test_half_metre_above_measured_floor_is_inclusive(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]))
        self.heights({(3, 100): 3550, (4, 100): 3549})
        check = self.bake()["height_check"]
        self.assertEqual([cell["east"] for cell in check["differences"]], [3])
        self.assertEqual([cell["east"] for cell in check["missing_hits"]], [4])

    def test_absent_height_grid_is_reported(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]))
        report = self.bake()
        self.assertIn("heights.bin", self.log.getvalue())
        self.assertIn("heights.bin", report["height_check"]["skipped"])

    def test_absent_pinned_height_grid_is_reported_and_still_fails(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]))
        with patch.object(baker, "INSTALLED") as release:
            release.register = hashlib.sha256(self.register.read_bytes()).hexdigest()
            release.pins = {baker.PLACEMENT: hashlib.sha256(self.placement.read_bytes()).hexdigest()}
            report = self.bake(status=1)
        self.assertIn("heights.bin", self.log.getvalue())
        self.assertIsNotNone(report)
        self.assertIn("heights.bin", report["height_check"]["error"])

    def test_faces_beyond_the_south_rim_do_not_paint_the_legend(self):
        self.install(paving=(triangle(corners=FLOOR), [3, 36, 100]))
        self.bake("--picture", str(self.picture))
        with Image.open(self.picture) as image:
            legend = np.array(image)[-48:]
        self.install(paving=(triangle(corners=[(-50, 0, 140), (50, 0, 140), (0, 0, 170)]),
                             [0, 36, 0]))
        self.bake("--picture", str(self.picture))
        with Image.open(self.picture) as image:
            np.testing.assert_array_equal(np.array(image)[-48:], legend)

    def test_downward_hits_two_centimetres_missing_ground_and_picture(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]),
                     lower=(triangle(corners=FLOOR), [3, 35, 100]))
        self.heights({(3, 100): 3602, (4, 100): 3597, (7, 101): 3600, (300, 0): 3610})
        report = self.bake("--picture", str(self.picture))
        check = report["height_check"]
        self.assertEqual(check["measured"], 3)
        self.assertEqual(check["differences"], [
            dict(east=4, south=100, expected_m=35.97, hit_m=36.0),
        ])
        self.assertEqual(check["missing_hits"], [
            dict(east=7, south=101, expected_m=36.0),
        ])
        with Image.open(self.picture) as image:
            self.assertEqual(image.format, "PNG")
            self.assertGreater(image.height, image.width)
            scale = (image.width - 1) / 124
            red, green, blue = image.getpixel((round(65 * scale) + 6, round(102 * scale)))
            self.assertGreater(red, max(green, blue))

    def test_over_budget_stops_before_floor_check_and_names_parts(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]))
        self.heights({(3, 100): 3600})
        with patch.object(baker, "MAX_TRIANGLES", 1):
            report = self.bake(status=1)
        self.assertGreater(report["triangles"], 1)
        self.assertTrue(report["over_limit"])
        self.assertEqual(report["parts"], {"square": 1})
        self.assertIn("limit", self.log.getvalue())
        self.assertNotIn("height_check", report)
        self.assertFalse(self.out.exists())

    def rooms_file(self, **more):
        """A hall behind the house's front, and the threshold that leads out of it through the gate."""
        path = self.city.parent / "Walking.glb"
        path.write_bytes(walking_model(
            Floor=[solid((-32, 56.5, -39), (36, 57, -9.2)), solid((-8, 56.5, -9.2), (12, 57, -4.8))],
            Ceiling=[solid((-32, 88, -39), (36, 88.4, -9.2))], **more))
        return str(path)

    def house(self, *names, material="Travertine"):
        """A paving before the house, and a node of each of `names` with a floor at its door."""
        nodes = [dict(name=name, mesh=0, translation=[n, 0, 0]) for n, name in enumerate(names)]
        raw = triangle(corners=FLOOR, scenes=[dict(nodes=list(range(len(nodes))))], nodes=nodes,
                       materials=[dict(name=material)])
        paving = triangle(corners=[(-60, 0, -9.5), (-60, 0, 140), (400, 0, -9.5)])
        self.install(paving=(paving, [0, 57, 0]), house=(raw, [0, 57, -1]))

    def test_the_rooms_stand_before_the_rim_and_are_counted(self):
        self.house("house", "house | behind the gate")
        report = self.bake("--rooms", self.rooms_file())
        raw = self.out.read_bytes()
        magic, digest, count, rooms = struct.unpack_from("<8s32sII", raw)
        self.assertEqual((magic, rooms), (b"AFSOLID2", 3 * 12))
        self.assertEqual(len(raw), 48 + 36 * count)
        faces = np.frombuffer(raw, "<f4", offset=48).reshape(count, 3, 3)
        inside = faces[count - report["rim_triangles"] - rooms:count - report["rim_triangles"]]
        self.assertEqual((inside[:, :, 2].min(), inside[:, :, 1].max()), (-39, np.float32(88.4)))
        self.assertEqual(report["rooms_triangles"], rooms)

    def test_nothing_of_the_rooms_but_their_floor_stands_on_the_landing(self):
        self.house("house", "house | behind the gate")
        front = solid((-32, 57, -9.2), (-8, 88, -8.8))
        beside_an_open_leaf = solid((-8.2, 57, -9.2), (-7.9, 85, 2.1))
        self.assertEqual(self.bake("--rooms", self.rooms_file(Wall=[front]))["rooms_triangles"], 4 * 12)
        report = self.bake("--rooms", self.rooms_file(Wall=[beside_an_open_leaf, front]))
        self.assertEqual(report["rooms_triangles"], 4 * 12)
        faces = np.frombuffer(self.out.read_bytes(), "<f4", offset=48).reshape(-1, 3, 3)
        inside = faces[-report["rim_triangles"] - report["rooms_triangles"]:-report["rim_triangles"]]
        self.assertEqual(inside[:, :, 2].max(), np.float32(-4.8))

    def test_hidden_stone_is_no_obstacle_once_there_are_rooms(self):
        self.house("house", "house | behind the gate", "house | in the rooms")
        self.assertEqual(self.bake("--rooms", self.rooms_file())["parts"]["house"], 1)

    def test_the_leaves_of_the_great_gate_are_no_obstacle_once_there_are_rooms(self):
        self.house("house | behind the gate", "house", material="Weigh House | Front great-gate middle")
        self.assertEqual(self.bake()["parts"]["house"], 2)
        self.assertEqual(self.bake("--rooms", self.rooms_file())["parts"]["house"], 0)

    def test_the_rim_leaves_the_gateway_open_and_only_that(self):
        self.house("house", "house | behind the gate")
        report = self.bake("--rooms", self.rooms_file())
        self.assertEqual(report["box_low_m"][2], -9.2)
        faces = np.frombuffer(self.out.read_bytes(), "<f4", offset=48).reshape(-1, 3, 3)
        rim = faces[-report["rim_triangles"]:]
        north = rim[(rim[:, :, 2] == np.float32(-9.2)).all(1)][:, :, 0]
        self.assertEqual((north.min(), north.max()), (-62, 62))
        in_the_gateway = (north.max(1) > -8) & (north.min(1) < 12)
        self.assertFalse(in_the_gateway.any())
        self.assertTrue({-8, 12} <= set(north.flat))

    def test_rooms_in_a_city_whose_stone_still_fills_them_are_refused(self):
        self.house("house")
        self.bake("--rooms", self.rooms_file(), status=1)
        self.assertIn("cut_weigh_house_rooms", self.log.getvalue())
        self.assertFalse(self.out.exists())

    def test_over_budget_preserves_previous_solid(self):
        self.install(square=(triangle(corners=FLOOR), [3, 36, 100]))
        self.out.write_bytes(b"previous bake")
        with patch.object(baker, "MAX_TRIANGLES", 1):
            self.bake(status=1)
        self.assertEqual(self.out.read_bytes(), b"previous bake")


if __name__ == "__main__":
    unittest.main()

"""Where a body gets to in small cities, by way of the baked tiles."""

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from itertools import islice
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bake_walk_tiles as baker
import check_walk_tiles as checker
from test_bake_walk_tiles import STONE, WATER, build_city, front, house, rooms_file
from test_cut_weigh_house_rooms import solid
from test_walk_water import slab
import walk_clearance as clearance
from walk_water import Square

START = (5.5, 0, 30.5)
# The rock over a narrow way in the city, in 1/128 unit: the same stone,
# cut once into large and once into small triangles.
LARGE_TRIANGLES = np.array([
    [[-20549, 1297, 16223], [-20291, 1301, 16256], [-20244, 1239, 16188]],
    [[-20508, 1228, 16159], [-20549, 1297, 16223], [-20244, 1239, 16188]],
    [[-20508, 1228, 16159], [-20244, 1239, 16188], [-20551, 1173, 16120]],
    [[-20244, 1239, 16188], [-19982, 1304, 16237], [-19890, 1155, 16131]],
    [[-19982, 1304, 16237], [-20244, 1239, 16188], [-20291, 1301, 16256]],
    [[-19982, 1304, 16237], [-19732, 1263, 16211], [-19890, 1155, 16131]],
    [[-19890, 1155, 16131], [-20551, 1173, 16120], [-20244, 1239, 16188]]]) / 128
SMALL_TRIANGLES = np.array([
    [[-20508, 1228, 16159], [-20244, 1239, 16188], [-20493, 1207, 16147]],
    [[-20397, 1206, 16154], [-20244, 1239, 16188], [-20243, 1201, 16156]],
    [[-20396, 1268, 16206], [-20244, 1239, 16188], [-20484, 1256, 16188]],
    [[-20267, 1270, 16222], [-20244, 1239, 16188], [-20312, 1277, 16225]],
    [[-20244, 1239, 16188], [-20508, 1228, 16159], [-20484, 1256, 16188]],
    [[-20244, 1239, 16188], [-20397, 1206, 16154], [-20493, 1207, 16147]],
    [[-20244, 1239, 16188], [-20396, 1268, 16206], [-20312, 1277, 16225]],
    [[-20244, 1239, 16188], [-20267, 1270, 16222], [-20223, 1274, 16223]],
    [[-20244, 1239, 16188], [-20113, 1271, 16212], [-20016, 1240, 16191]],
    [[-20244, 1239, 16188], [-19890, 1155, 16131], [-20243, 1201, 16156]],
    [[-20113, 1271, 16212], [-20244, 1239, 16188], [-20223, 1274, 16223]],
    [[-20113, 1271, 16212], [-19982, 1304, 16237], [-20016, 1240, 16191]],
    [[-19982, 1304, 16237], [-19936, 1229, 16184], [-20016, 1240, 16191]],
    [[-19936, 1229, 16184], [-19982, 1304, 16237], [-19732, 1263, 16211]],
    [[-19936, 1229, 16184], [-19890, 1155, 16131], [-20016, 1240, 16191]],
    [[-19890, 1155, 16131], [-20244, 1239, 16188], [-20016, 1240, 16191]],
    [[-19890, 1155, 16131], [-19936, 1229, 16184], [-19732, 1263, 16211]]]) / 128
GROUND = slab(0, 50, 0, 60, 0)

BODY = clearance.Body(radius=0.9, step=1.0, height=5.0)
FOOT = np.zeros((1, 3))
STREWN = 60


def barrier(east, bottom, top, north=0, south=60):
    a, b, c, d = (east, bottom, north), (east, bottom, south), (east, top, south), (east, top, north)
    return np.array([[a, b, c], [a, c, d]], "<f4")


class Reach(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def bake(self, *solids, water=()):
        self.city = build_city(self.root, *((STONE, faces) for faces in solids), *((WATER, faces) for faces in water))
        self.tiles = self.root / "tiles"
        baker.bake(self.city, self.tiles)

    def faults(self, *solids, place=(40.5, 0, 30.5), water=()):
        with self.subTest():
            self.bake(*solids, water=water)
            faults = checker.check(self.city, self.tiles, START, {"there": place})[0]
        self.setUp()
        return faults

    def test_a_hairline_between_two_treads_does_not_end_the_walk(self):
        for edge in (20.5, 20.499, 20.501):
            self.assertEqual(self.faults(slab(0, edge - 0.001, 0, 60, 0), slab(edge + 0.001, 50, 0, 60, 0)), [])

    def test_a_step_is_climbed_and_a_ledge_is_not(self):
        low = slab(0, 20, 0, 60, 0)
        self.assertEqual(self.faults(low, slab(20, 50, 0, 60, 1), barrier(20, 0, 1), place=(40.5, 1, 30.5)), [])
        self.assertEqual(self.faults(low, slab(20, 50, 0, 60, 1.5), barrier(20, 0, 1.5), place=(40.5, 1.5, 30.5)),
                         ["not reached: there"])

    def test_a_wall_stops_the_body_and_a_gap_lets_it_through(self):
        self.assertEqual(self.faults(GROUND, barrier(20.3, 0, 9)), ["not reached: there"])
        self.assertEqual(self.faults(GROUND, barrier(20.3, 0, 9, 0, 27), barrier(20.3, 0, 9, 31, 60)), [])

    def test_a_wall_just_over_a_step_stops_the_body(self):
        self.assertEqual(self.faults(GROUND, barrier(20.3, 0, 1.2)), ["not reached: there"])

    def test_the_same_stone_leaves_the_same_room_however_it_is_cut(self):
        floors = checker.Floors(np.array([-158, -157]), np.array([125, 125]), np.array([8.5225, 8.56454]), np.zeros(2))
        for stone in (LARGE_TRIANGLES, SMALL_TRIANGLES):
            # 29.5 real cm to the rock at the first place, 30.8 at the second.
            self.assertEqual(checker.room_for_a_body(stone, floors).tolist(), [False, True])

    def test_a_low_ceiling_stops_and_a_high_one_does_not(self):
        for height in (4, 5.1):
            self.assertEqual(self.faults(GROUND, slab(18, 22, 0, 60, height)), ["not reached: there"])
        self.assertEqual(self.faults(GROUND, slab(18, 22, 0, 60, 6)), [])

    def test_the_border_of_two_cells_is_crossed_and_a_wall_just_behind_it_is_seen(self):
        long = slab(0, 120, 0, 60, 0)
        self.assertEqual(self.faults(long, place=(100.5, 0, 30.5)), [])
        self.bake(long, barrier(64.2, 0, 9))
        reached = checker.check(self.city, self.tiles, START, {})[1]
        self.assertEqual(reached.east.max(), 62)

    def test_no_reached_floor_lies_under_water_and_a_low_deck_is_a_way_over_it(self):
        banks = slab(0, 15, 0, 60, 0), slab(35, 50, 0, 60, 0)
        bed = slab(15, 25, 0, 60, 0, -3), slab(25, 35, 0, 60, -3, 0)
        river = [slab(10, 40, 0, 60, 0.05)]
        self.assertEqual(self.faults(*banks, *bed, water=river), ["not reached: there"])
        self.assertEqual(self.faults(*banks, *bed, slab(10, 40, 28, 33, 0.5), water=river), [])

    def test_without_the_rim_the_walk_under_water_is_named(self):
        with patch.object(baker, "rim_of_the_water", return_value=np.zeros((0, 3, 3), "<f4")):
            faults = self.faults(slab(0, 50, 0, 60, 0, -4), place=(10.5, -0.84, 30.5), water=[slab(20, 50, 0, 60, 0)])
        self.assertEqual(len(faults), 1)
        self.assertIn("under water", faults[0])

    def test_water_covers_the_floor_it_lies_on_and_no_floor_below_that(self):
        square = Square(0, 0, 32, 32)
        ground, trough = slab(0, 32, 0, 32, 0), slab(0, 32, 0, 32, 7)
        both = np.concatenate([ground, trough])
        for solid, height, depth in ((ground, 13, 13), (both, 7.2, 0.2), (ground, 0.5, 0.5)):
            floors = checker.standing_places(solid.astype(float), square, [slab(0, 32, 0, 32, height).astype(float)])
            self.assertAlmostEqual(floors.depth.max(), depth, places=5)
            self.assertAlmostEqual(floors.depth[floors.up == 0].max(), depth if len(solid) == 2 else 0, places=5)

    def hall_faults(self, *more, rooms=True, **groups):
        city, tiles = build_city(self.root, *house(), *more), self.root / "tiles"
        baker.bake(city, tiles, rooms_file(self.root, **groups) if rooms else None)
        places = {} if rooms else checker.IN_THE_ROOMS
        faults = checker.check(city, tiles, (3.5, 57, 30.5), places)[0]
        self.setUp()
        return faults

    def test_the_walk_goes_through_the_open_gate_into_the_hall(self):
        self.assertEqual(self.hall_faults(), [])
        self.assertEqual(self.hall_faults(rooms=False), ["not reached: the Weigh House's hall"])

    def test_what_stands_in_the_gateway_or_behind_it_stops_the_body(self):
        shut = ["not reached: the Weigh House's hall"]
        for south in (-8.9, -5, -2.9, -2.5):
            self.assertEqual(self.hall_faults((STONE, front(-60, 60, south))), shut, south)
        self.assertEqual(self.hall_faults(Screen=[solid((-32, 57, -14), (36, 88, -13.5))]), shut)

    def test_tiles_without_the_deep_water_or_with_an_old_one_are_refused(self):
        self.bake(GROUND, water=[slab(30, 45, 10, 25, 0.6)])
        path = self.tiles / baker.WATER_FILE
        right = path.read_bytes()
        self.assertEqual(checker.check(self.city, self.tiles, START, {})[0], [])
        path.write_bytes(right[:-1])
        with self.assertRaisesRegex(ValueError, "is not that of these tiles"):
            checker.check(self.city, self.tiles, START, {})
        path.unlink()
        with self.assertRaisesRegex(ValueError, "--only-water"):
            checker.check(self.city, self.tiles, START, {})

    def test_a_file_that_is_not_named_is_refused(self):
        self.bake(GROUND)
        (self.tiles / "9_9.solid").write_bytes(b"left over")
        self.assertIn("does not name", self.refusal())

    def test_a_changed_file_and_another_city_are_refused(self):
        self.bake(GROUND)
        index = self.tiles / baker.INDEX
        kept = index.read_text()
        for name in ("register_sha256", "flow_sha256"):
            index.write_text(json.dumps(json.loads(kept) | {name: "0" * 64}))
            self.assertIn("another city", self.refusal())
        index.write_text(kept)
        cell = self.tiles / "0_0.solid"
        cell.write_bytes(cell.read_bytes()[:-1] + b"\x7f")
        self.assertIn("SHA256 mismatch", self.refusal())

    def refusal(self):
        said = StringIO()
        with redirect_stderr(said), redirect_stdout(StringIO()):
            self.assertEqual(checker.main([str(self.city), str(self.tiles)]), 1)
        return said.getvalue()


def room(*faces, feet=FOOT):
    return clearance.have_room(np.array(faces, float), np.array(feet, float), BODY).tolist()


def distance(face, low=1.0, high=5.0):
    return clearance.distances(np.array([face], float), FOOT, np.array([low]), np.array([high]))[0]


def strewn_points(face):
    """Many points of the triangle, and a length within which each of its points has one of them."""
    i, j = np.meshgrid(np.arange(STREWN + 1), np.arange(STREWN + 1))
    inside = i + j <= STREWN
    s, t = i[inside] / STREWN, j[inside] / STREWN
    a, b, c = face
    longest = max(np.linalg.norm(b - a), np.linalg.norm(c - b), np.linalg.norm(a - c))
    points = a + s[:, None] * (b - a) + t[:, None] * (c - a)
    return points, longest / STREWN


def nearest_of(points, low, high):
    kept = points[(points[:, 1] >= low) & (points[:, 1] <= high)]
    return np.hypot(kept[:, 0], kept[:, 2]).min() if len(kept) else np.inf


class Room(unittest.TestCase):
    """The room of a body beside stone, against answers known by hand."""

    def test_an_upright_wall_stops_a_body_nearer_than_its_radius(self):
        def wall(east):
            return (east, 0, -9), (east, 0, 9), (east, 9, 0)
        self.assertEqual(room(wall(0.89)), [False])
        self.assertEqual(room(wall(0.9)), [True])
        self.assertEqual(room(wall(-0.91)), [True])

    def test_stone_inside_the_body_that_touches_neither_axis_nor_side_is_met(self):
        self.assertEqual(room(((0.3, 2, 0.3), (0.4, 2, 0.3), (0.3, 2.1, 0.4))), [False])

    def test_stone_on_every_side_is_met(self):
        for east, south in ((0.8, 0), (-0.8, 0), (0, 0.8), (0, -0.8)):
            chip = np.array([(0, 2, 0), (0.01, 2, 0), (0, 2, 0.01)]) + (east, 0, south)
            self.assertEqual(room(chip), [False], (east, south))
            self.assertEqual(room(chip + (east / 4, 0, south / 4)), [True], (east, south))

    def test_a_large_ceiling_is_met_though_all_its_edges_are_far_away(self):
        def ceiling(height):
            return (-50, height, -50), (50, height, -50), (0, height, 90)
        self.assertEqual(room(ceiling(3)), [False])
        self.assertEqual(room(ceiling(1)), [True], "a step's height is stepped on")
        self.assertEqual(room(ceiling(5)), [True], "the head's height is free")

    def test_a_wall_in_a_plane_through_the_axis_is_met_only_where_it_stands(self):
        wall = (0.7, -4, 0.7), (3, -4, 3), (2, 0, 2)
        # Over a step's height the wall begins 1.9 units from this foot.
        self.assertEqual(room(wall, feet=[(0, -3, 0)]), [True])
        self.assertEqual(room(wall, feet=[(0, -5, 0)]), [True])
        self.assertEqual(room(wall, feet=[(0.5, -3, 0.5), (1.5, -3, 1.5)]), [True, False])

    def test_a_slope_is_met_only_where_it_lies_between_step_and_head(self):
        def slope(foot):
            """Rises to the east by its own width, at `foot` on the ground."""
            return (foot - 9, -9, -50), (foot - 9, -9, 50), (foot + 20, 20, 0)
        # At the step's height it stands one unit east of its foot.
        self.assertEqual(room(slope(-0.2)), [False])
        self.assertEqual(room(slope(-0.05)), [True])
        # At the head's height it stands five units east of its foot.
        self.assertEqual(room(slope(-5.8)), [False])
        self.assertEqual(room(slope(-5.95)), [True])

    def test_only_an_edge_or_a_corner_reaches_in(self):
        self.assertEqual(room(((0.8, 2, -9), (0.8, 2, 9), (9, 2, 0))), [False])
        self.assertEqual(room(((0.8, 2, 0), (9, 2, -1), (9, 2, 1))), [False])
        self.assertEqual(room(((0.95, 2, 0), (9, 2, -1), (9, 2, 1))), [True])

    def test_each_foot_is_asked_for_itself_at_its_own_height(self):
        ceiling = (-50, 6, -50), (50, 6, -50), (0, 6, 90)
        feet = (0, 0, 0), (0, 2, 0), (0, 5.5, 0), (200, 2, 0)
        self.assertEqual(room(ceiling, feet=feet), [True, False, True, True])

    def test_many_faces_are_asked_in_portions_and_none_is_left_out(self):
        feet = np.stack([np.arange(40.0), np.zeros(40), np.zeros(40)], 1)
        posts = [((e, 2, 0), (e + 0.05, 2, 0), (e, 3, 0.05)) for e in range(0, 40, 4)]
        whole = room(*posts, feet=feet)
        self.assertEqual(whole, [e % 4 != 0 for e in range(40)])
        before, clearance.PAIRS_AT_ONCE = clearance.PAIRS_AT_ONCE, 3
        self.addCleanup(setattr, clearance, "PAIRS_AT_ONCE", before)
        self.assertEqual(room(*posts, feet=feet), whole)

    def test_a_face_over_more_feet_than_a_portion_is_asked_whole(self):
        before, clearance.PAIRS_AT_ONCE = clearance.PAIRS_AT_ONCE, 1
        self.addCleanup(setattr, clearance, "PAIRS_AT_ONCE", before)
        ceilings = np.array([((-50, up, -50), (50, up, -50), (0, up, 90)) for up in (3.0, 9.0)])
        feet = np.array([(0, 0, 0), (1, 0, 0), (2, 2.5, 0)])
        # One portion for each face; read no more than one too many, or a search that stands still never ends.
        portions = list(islice(clearance.pairs_near(ceilings, feet, BODY), 3))
        self.assertEqual([(face.tolist(), sorted(foot)) for face, foot in portions],
                         [([0, 0, 0], [0, 1, 2]), ([1, 1, 1], [0, 1, 2])])
        self.assertEqual(clearance.have_room(ceilings, feet, BODY).tolist(), [False, False, True])

    def test_no_stone_and_no_feet(self):
        self.assertEqual(clearance.have_room(np.zeros((0, 3, 3)), FOOT, BODY).tolist(), [True])
        self.assertEqual(room(((0, 2, 0), (1, 2, 0), (0, 2, 1)), feet=np.zeros((0, 3))), [])


class Distances(unittest.TestCase):
    """Of a body to one triangle, against points strewn over it too."""

    def test_a_triangle_without_a_part_between_the_heights_is_nowhere(self):
        self.assertEqual(distance(((0, 6, 0), (1, 7, 0), (0, 8, 1))), np.inf)
        self.assertEqual(distance(((0, 0, 0), (1, 0.5, 0), (0, 0.9, 1))), np.inf)

    def test_a_triangle_without_width_is_a_line(self):
        self.assertAlmostEqual(distance(((2, 2, -1), (2, 2, 0), (2, 2, 1))), 2)
        self.assertAlmostEqual(distance(((3, 2, 4), (3, 2, 4), (3, 2, 4))), 5)

    def test_points_strewn_over_the_triangle_agree(self):
        chance = np.random.default_rng(18)
        found = 0
        for size in (0.5, 2, 12):
            for _ in range(400):
                face = chance.uniform(-size, size, (3, 3)) + chance.uniform(-2, 2, 3) + (0, 3, 0)
                exact = distance(face)
                points, apart = strewn_points(face)
                self.assertLessEqual(exact, nearest_of(points, 1, 5) + 1e-9, face)
                if np.isfinite(exact):
                    found += 1
                    self.assertGreaterEqual(exact + apart, nearest_of(points, 1 - apart, 5 + apart), face)
        self.assertTrue(600 < found < 1200, found)

    def test_a_triangle_cut_in_four_keeps_its_distance(self):
        chance = np.random.default_rng(17)
        for _ in range(300):
            a, b, c = face = chance.uniform(-4, 4, (3, 3)) + (0, 3, 0)
            ab, bc, ca = (a + b) / 2, (b + c) / 2, (c + a) / 2
            pieces = (a, ab, ca), (ab, b, bc), (ca, bc, c), (ab, bc, ca)
            whole, least = distance(face), min(map(distance, pieces))
            self.assertTrue(whole == least or abs(whole - least) < 1e-9, (whole, least))


if __name__ == "__main__":
    unittest.main()

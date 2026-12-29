"""Where a body gets to in small cities, by way of the baked tiles."""

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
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
from walk_water import Square

START = (5.5, 0, 30.5)
GROUND = slab(0, 50, 0, 60, 0)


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


if __name__ == "__main__":
    unittest.main()

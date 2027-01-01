"""The rim round deep water, on small pieces of plan."""

from itertools import product
import hashlib
from pathlib import Path
import sys
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from bake_walk_solid import BakeError
from walk_water import (BODY_HEIGHT, DEEP, FINE, FOOTING_HEIGHT, FOOTING_REACH, HEIGHT_STEPS, HEIGHTS, PROBE,
                        RIM_OVER_WATER, RIM_UNDER_WATER, RUN, STEPPING_STONES, WATER_HEADER, WATER_MAGIC, Square,
                        WaterRim, heights_at, shoreline)

PLAN = Square(0, 0, 64, 64)


def slab(west, east, north, south, *heights):
    """A level piece, or one that slants from its height in the west to the one in the east."""
    first, last = heights if len(heights) == 2 else heights * 2
    a, b = (west, first, north), (east, last, north)
    c, d = (east, last, south), (west, first, south)
    return np.array([[a, b, c], [a, c, d]], "<f4")


def rim(water, *ground):
    laid = WaterRim([water])
    for faces in ground:
        laid.lay_ground(faces, PLAN)
    return laid.faces()


WATER = slab(0, 40, 0, 20, 5)
BED = slab(0, 40, 0, 20, 2)


class Rim(unittest.TestCase):
    def test_on_a_beach_it_stands_within_half_a_unit_of_the_ten_centimetre_line(self):
        faces = rim(WATER, slab(0, 40, 0, 20, 7, 3))
        inland = faces[(faces[:, :, 2].min(1) > 2) & (faces[:, :, 2].max(1) < 18) & (faces[:, :, 0].max(1) < 38)]
        self.assertTrue(len(inland))
        self.assertGreaterEqual(inland[:, :, 0].min(), 20 + DEEP * 10 - 0.01)
        self.assertLessEqual(inland[:, :, 0].max(), 20 + DEEP * 10 + 0.5)

    def test_it_reaches_from_under_the_water_to_a_metre_and_a_half_over_it(self):
        heights = rim(WATER, BED)[:, :, 1]
        self.assertLess(heights.min(), 5)
        self.assertAlmostEqual(heights.max(), 5 + RIM_OVER_WATER, places=5)

    def test_shallow_water_and_a_city_without_water_have_none(self):
        self.assertEqual(rim(WATER, slab(0, 40, 0, 20, 5 - 0.9 * DEEP)).shape, (0, 3, 3))
        self.assertEqual(WaterRim([]).faces().shape, (0, 3, 3))

    def test_a_high_bridge_changes_nothing(self):
        np.testing.assert_array_equal(rim(WATER, BED), rim(WATER, BED, slab(10, 20, 0, 20, 12)))

    def test_it_never_stands_on_a_low_deck(self):
        for shift, top, bed in product(np.linspace(0, 0.5, 11), (5, 5.2, 6.5, 9), (2, 4.3)):
            west, east = 10 + shift, 13 + shift
            faces = rim(WATER, slab(0, 40, 0, 20, bed), slab(west, east, -2, 22, top)).astype(float)
            middle = faces[(faces[:, :, 2].min(1) > 1) & (faces[:, :, 2].max(1) < 19)]
            on_deck = (middle[:, :, 0] > west + 0.001) & (middle[:, :, 0] < east - 0.001)
            self.assertTrue(len(middle))
            self.assertFalse(on_deck.any(), f"deck from {west} at {top}")

    def test_what_a_body_can_wade_below_does_not_make_the_water_dry(self):
        np.testing.assert_array_equal(rim(WATER, BED), rim(WATER, BED, slab(10, 13, 0, 20, 5 + BODY_HEIGHT - 0.1)))

    def test_ground_counts_only_in_its_own_square(self):
        halves = WaterRim([WATER])
        halves.lay_ground(slab(0, 40, 0, 20, 5), Square(0, 0, 20, 64))
        halves.lay_ground(BED, Square(20, 0, 20, 64))
        np.testing.assert_array_equal(halves.faces(), rim(WATER, slab(0, 20, 0, 20, 5), slab(20, 40, 0, 20, 2)))

    def test_a_pool_over_another_is_refused(self):
        for other in (slab(5, 10, 5, 10, 20), slab(10, 12, 0, 20, 15, 5)):
            with self.assertRaisesRegex(BakeError, "water over water"):
                WaterRim([WATER, other])

    def test_beside_higher_shallow_water_it_keeps_to_its_own_deep_water(self):
        laid = WaterRim([slab(0, 20, 0, 40, 0), slab(20, 30, 0, 40, 20)])
        for ground in (slab(0, 20, 0, 40, -1), slab(20, 40, 0, 40, 0), slab(20, 30, 0, 40, 19.8)):
            laid.lay_ground(ground, PLAN)
        faces = laid.faces()
        between = faces[(faces[:, :, 0].min(1) > 19) & (faces[:, :, 2].min(1) > 2) & (faces[:, :, 2].max(1) < 38)]
        self.assertTrue(len(between))
        np.testing.assert_allclose(between[:, :, 1].min(1), -RIM_UNDER_WATER, atol=1e-5)
        np.testing.assert_allclose(between[:, :, 1].max(1), RIM_OVER_WATER, atol=1e-5)

    def test_the_line_is_closed_round_every_deep_place(self):
        is_deep = np.random.default_rng(7).choice([False, True], (40, 40))
        is_deep[[0, -1]] = is_deep[:, [0, -1]] = False
        ends = shoreline(is_deep).reshape(-1, 2).round(9)
        self.assertTrue((np.unique(ends, axis=0, return_counts=True)[1] == 2).all())


class SteppingStones(unittest.TestCase):
    """Level stones in the pond WATER, with gaps of 11 real cm, along south 10."""
    WAYS = [((2, 10), (38, 10))]
    GAP = 0.33

    def deep_beside_the_way(self, ways=WAYS, tops=(5.1, 5.1), gap=GAP, clear=1.0):
        laid = WaterRim([WATER], ways)
        laid.lay_ground(BED, PLAN)
        for number, west in enumerate(np.arange(2, 38, 2)):
            laid.lay_ground(slab(west, west + 2 - gap, 8, 12, tops[number % 2]), PLAN)
        row, column = np.nonzero(laid.is_deep())
        south = laid.square.north + (row + PROBE) / FINE
        east = laid.square.west + (column + PROBE) / FINE
        return int(((abs(south - 10) < clear) & (east > 2) & (east < 37.5)).sum())

    def test_the_gaps_along_a_named_way_are_stepped_over(self):
        self.assertEqual(self.deep_beside_the_way(), 0)

    def test_the_same_gaps_elsewhere_stay_deep(self):
        self.assertGreater(self.deep_beside_the_way(ways=[]), 0)
        self.assertGreater(self.deep_beside_the_way(ways=[((2, 17), (38, 17))]), 0)

    def test_a_wide_gap_and_a_high_step_stay_deep(self):
        self.assertGreater(self.deep_beside_the_way(gap=1.1), 0)
        self.assertGreater(self.deep_beside_the_way(tops=(5.1, 5.5)), 0)

    def test_the_open_water_beside_the_stones_stays_deep(self):
        self.assertGreater(self.deep_beside_the_way(clear=5), 36 * FINE * 4)

    def test_a_point_left_alone_by_a_dry_gap_is_dry_at_the_way_and_deep_elsewhere(self):
        """As at the east bank: the lower ground ends here, so no two sides of the point have one height."""
        def deep_points_with_two_holes(ways):
            laid = WaterRim([WATER], ways)
            laid.lay_ground(slab(0, 40, 0, 20, 5.1), PLAN)
            row, column = laid.at(40, 20)
            laid.ground[row + 1:] = laid.ground[row, column - 1] = 5.5
            laid.ground[row, column] = laid.ground[row + 1, column + 1] = 4.6
            return int(laid.is_deep().sum())

        self.assertEqual(deep_points_with_two_holes(self.WAYS), 0)
        self.assertEqual(deep_points_with_two_holes([]), 2)

    def test_a_foot_finds_level_ground_from_the_door_to_the_last_stone(self):
        way = (1, 10), (4, 10), (20, 10), (30, 16), (36, 16)
        footing = WaterRim([WATER], [way]).footing()
        for middle in np.concatenate([np.linspace(start, end, 50) for start, end in zip(way[:3], way[1:4])]):
            inside, height = heights_at(footing, np.repeat(middle[None], len(footing), 0))
            self.assertTrue(inside.any(), middle)
            np.testing.assert_allclose(height[inside], FOOTING_HEIGHT, atol=1e-5)
        beside = np.array([[12, 10 + FOOTING_REACH + 0.1], [34, 16]])
        for place in beside:
            self.assertFalse(heights_at(footing, np.repeat(place[None], len(footing), 0))[0].any(), place)

    def test_a_city_without_water_at_a_way_gets_no_footing(self):
        self.assertEqual(WaterRim([WATER]).footing().shape, (0, 3, 3))
        self.assertEqual(WaterRim([]).footing().shape, (0, 3, 3))

    def test_the_citys_two_ways_lead_from_the_towers_doors_to_the_bank(self):
        for way, door in zip(STEPPING_STONES, ((-36, 254.8), (41, 253.8)), strict=True):
            self.assertEqual(way[0], door)
            self.assertTrue((np.linalg.norm(np.diff(way, axis=0), axis=1) < 3).all())


def deep_points(raw):
    """{(east, south): (surface, ground)} of a file of deep water."""
    magic, _, _, fine, probe, steps, runs, points = WATER_HEADER.unpack_from(raw)
    assert (magic, fine, steps) == (WATER_MAGIC, FINE, HEIGHT_STEPS) and abs(probe - PROBE) < 1e-6
    assert hashlib.sha256(raw[:-32]).digest() == raw[-32:]
    run = np.frombuffer(raw, RUN, runs, WATER_HEADER.size)
    heights = np.frombuffer(raw, HEIGHTS, points, WATER_HEADER.size + run.nbytes)
    assert len(raw) == WATER_HEADER.size + run.nbytes + heights.nbytes + 32
    places = [((column + step + PROBE) / FINE, (row + PROBE) / FINE)
              for row, column, count in run.tolist() for step in range(count)]
    assert len(set(places)) == points
    return dict(zip(places, ((surface / steps, ground / steps) for surface, ground in heights.tolist())))


class DeepWater(unittest.TestCase):
    def points(self, *water, ground):
        laid = WaterRim(water)
        for faces in ground:
            laid.lay_ground(faces, Square(-64, -64, 128, 128))
        return deep_points(laid.deep_water(b"r" * 32, b"f" * 32))

    def test_eleven_centimetres_are_deep_and_nine_are_not(self):
        for centimetres, count in ((11, 40 * 20 * FINE**2), (9, 0)):
            found = self.points(WATER, ground=[slab(0, 40, 0, 20, 5 - centimetres * 0.03)])
            self.assertEqual(len(found), count, centimetres)

    def test_two_ponds_keep_their_own_heights_west_and_east_of_nought(self):
        found = self.points(slab(-30, -20, -10, 0, 5), slab(10, 20, -10, 0, 9.25),
                            ground=[slab(-30, -20, -10, 0, 2), slab(10, 20, -10, 0, 8)])
        self.assertEqual({heights for (east, _), heights in found.items() if east < 0}, {(5, 2)})
        self.assertEqual({heights for (east, _), heights in found.items() if east > 0}, {(9.25, 8)})
        self.assertEqual(len(found), 2 * 100 * FINE**2)
        self.assertTrue(all(-10 < south < 0 for _, south in found))

    def test_water_in_a_high_channel_has_its_own_ground_and_not_the_street_below(self):
        found = self.points(slab(0, 10, 0, 10, 30), ground=[slab(0, 10, 0, 10, 28), slab(0, 40, 0, 40, 2)])
        self.assertEqual(set(found.values()), {(30, 28)})

    def test_a_low_deck_and_water_without_ground_have_no_points(self):
        found = self.points(WATER, ground=[slab(0, 20, 0, 20, 2), slab(5, 10, 0, 20, 5.2)])
        self.assertTrue(found)
        self.assertFalse(any(5 < east < 10 or east > 20 for east, _ in found))

    def test_a_city_without_water_has_an_empty_file(self):
        self.assertEqual(self.points(ground=[BED]), {})


if __name__ == "__main__":
    unittest.main()

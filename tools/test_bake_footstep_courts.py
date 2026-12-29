"""The stored layout, audited contacts, and support decisions for the court sounds."""

from pathlib import Path
import struct
import sys
import tempfile
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bake_footstep_courts as courts
from test_bake_walk_tiles import build_city


def floor(height):
    return [[0, height, 0], [0, height, 1], [1, height, 0]]


def first(*layers):
    faces, kinds = zip(*layers)
    return courts.cues(np.array(faces, float), np.array(kinds), (0, 0))[0]


class CourtCues(unittest.TestCase):
    def test_only_exact_material_names(self):
        self.assertEqual({name for name, kind in courts.MATERIALS.items() if kind == 1},
                         {f"Court | Turf {i}" for i in range(1, 6)})
        self.assertEqual(courts.MATERIALS["Court | Earth"], -1)
        self.assertEqual(len(courts.MATERIALS), 6)

    def test_only_exact_transformed_tile_faces_receive_a_label(self):
        with tempfile.TemporaryDirectory() as folder:
            city = build_city(Path(folder), ("Court | Turf 3", [floor(3.001)]))
            _, parts = courts.registered_parts(city)
            part = dict(parts[0], translation=[-96, 1, 160])
            matched = np.array(floor(4)) + [-96, 0, 160]
            tile = np.stack([matched, matched + [0, 1 / 128, 0], matched[::-1]])
            labels, = courts.island_labels(city, part, [tile])
            np.testing.assert_array_equal(labels, [1, 0, 0])

    def test_bin_centres_and_axis_order(self):
        west = courts.centres((-3, 5))
        np.testing.assert_array_equal(west[[0, 1, 128, -1]], [
            [-95.875, 0, 160.125], [-95.625, 0, 160.125],
            [-95.875, 0, 160.375], [-64.125, 0, 191.875]])
        np.testing.assert_array_equal(courts.centres((2, 5))[0], [64.125, 0, 160.125])

    def test_round_interpolated_height_and_ignore_winding(self):
        slope = [[0, 10, 0], [0, 10, 1], [1, 10.25, 0]]
        self.assertEqual(first((slope, 1)), 1284)
        self.assertEqual(first((slope[::-1], -1)), -1284)

    def test_unknown_nonpositive_and_unencodable(self):
        for height in [-2, 0, 256]:
            self.assertEqual(first((floor(height), -1)), 0)
        self.assertEqual(first((floor(3), 0)), 0)

    def test_top_contact_and_cover(self):
        self.assertEqual(first((floor(3), -1), (floor(3.125), 1)), 400)
        self.assertEqual(first((floor(3), -1), (floor(3.125), 0)), 0)
        self.assertEqual(first((floor(3), 1), (floor(6), 0)), 0)

    def test_conflicts_and_multiple_clear_floors(self):
        for other_height in [3, 11]:
            self.assertEqual(first((floor(3), 1), (floor(other_height), -1)), 0)
        self.assertEqual(first((floor(3), 1), (floor(3), 0)), 0)
        self.assertEqual(first((floor(3), 1), (floor(3), 1)), 384)

    def test_no_projecting_across_edges_or_steep_faces(self):
        steep = [[0, 3, 0], [0, 5, 1], [1, 3, 0]]
        self.assertEqual(first((steep, 1)), 0)
        grid = courts.cues(np.array([floor(3)], float), np.array([1]), (0, 0))
        self.assertEqual(grid[3 * 128 + 3], 0)

    def test_shipped_grid_at_both_sides_of_each_boundary(self):
        raw = (Path(__file__).resolve().parents[1] / "assets/audio/footstep-courts.bin").read_bytes()
        self.assertEqual(len(raw), 65536)
        for tile, row, col, expected in [(0, 66, 58, 1236), (0, 66, 62, -1245),
                                         (1, 70, 66, 1236), (1, 74, 66, -1248)]:
            offset = 2 * ((tile * 128 + row) * 128 + col)
            self.assertEqual(struct.unpack_from("<h", raw, offset)[0], expected)
        for tile, counts in enumerate([(10571, 2032, 3781), (11062, 1869, 3453)]):
            grid = np.frombuffer(raw, "<i2", count=16384, offset=tile * 32768)
            self.assertEqual(((grid > 0).sum(), (grid < 0).sum(), (grid == 0).sum()), counts)


if __name__ == "__main__":
    unittest.main()

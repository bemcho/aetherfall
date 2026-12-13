import unittest

import numpy as np

from audit_kit import SAMPLES_PER_PIXEL, MeshAudit, pilot_silhouettes


def mesh(positions, faces):
    positions = np.asarray(positions)
    bounds = np.stack((positions.min(axis=0), positions.max(axis=0)))
    return MeshAudit(positions, np.asarray(faces), bounds, set(), 0)


class PilotSilhouetteTest(unittest.TestCase):
    def setUp(self):
        self.square = mesh([(0, 0, 0), (4, 0, 0), (4, 0, 4), (0, 0, 4)],
                           [(0, 1, 2), (0, 2, 3)])

    def test_identical_coverage_at_both_switch_sizes(self):
        square = self.square
        reverse = mesh(square.positions, square.faces[:, ::-1])
        for diameter in (40, 52):
            with self.subTest(diameter=diameter):
                medium, low = pilot_silhouettes(square, reverse, square.bounds, diameter)
                np.testing.assert_array_equal(medium, low)
                self.assertEqual(medium.sum(axis=1).max(), diameter * SAMPLES_PER_PIXEL)

    def test_shift_is_visible_and_the_protruding_edge_is_kept(self):
        square = self.square
        shifted = mesh(square.positions + (1, 0, 0), square.faces)
        medium, low = pilot_silhouettes(square, shifted, square.bounds, 40)
        self.assertEqual(medium.sum(), low.sum())
        self.assertEqual(4 * (medium & ~low).sum(), medium.sum())
        self.assertEqual(4 * (low & ~medium).sum(), low.sum())

    def test_feature_shift_is_visible_with_matching_bounds(self):
        # Two fixed triangles set the extrema while the central square moves.
        positions = [*self.square.positions, (-1, 0, -1), (-1, 0, 0), (0, 0, -1),
                     (7, 0, 5), (7, 0, 4), (6, 0, 5)]
        faces = [*self.square.faces, (4, 5, 6), (7, 8, 9)]
        fixed = mesh(positions, faces)
        moved = fixed.positions.copy()
        moved[:4, 0] += 1
        shifted = mesh(moved, faces)
        np.testing.assert_array_equal(fixed.bounds, shifted.bounds)
        medium, low = pilot_silhouettes(fixed, shifted, fixed.bounds, 40)
        self.assertTrue((medium & ~low).any())
        self.assertTrue((low & ~medium).any())

    def test_changed_shape_is_visible_with_matching_bounds(self):
        square = self.square
        changed = mesh([*square.positions, (2, 0, 2)], [(0, 1, 4), (2, 3, 4)])
        np.testing.assert_array_equal(square.bounds, changed.bounds)
        medium, low = pilot_silhouettes(square, changed, square.bounds, 52)
        self.assertFalse((low & ~medium).any())
        self.assertAlmostEqual((medium & ~low).sum() / medium.sum(), 0.5, places=2)


if __name__ == "__main__":
    unittest.main()

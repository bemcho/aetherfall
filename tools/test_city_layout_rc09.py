"""Small geometry and publication fixtures, with no private inputs."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import city_layout_rc09 as layout


class Refit(unittest.TestCase):
    def test_clip_crossing_and_reject_aabb_only_contact(self):
        faces = np.array([[[-1, 0, 0], [2, 0, 0], [0, 0, 2]],
                          [[0, 0, 3], [3, 0, 0], [3, 0, 3]]], dtype=float)
        selected = list(layout.clipped(faces, [[0, 0, 0], [1, 1, 1]]))
        self.assertEqual(len(selected), 1)
        np.testing.assert_equal(selected[0].min(0), [0, 0, 0])
        np.testing.assert_equal(selected[0].max(0), [1, 0, 1])

    def test_switchback_landings_and_missing_tier(self):
        faces = np.array([[[-23, y, z], [-23, y, z+4], [27, y, z]]
                          for y, z in ((57, -12), (36, 38), (58, 0))])
        key = "great-stair-annex"
        specs = {"old": (key, ["stairs"], [[-23, 36, -12], [27, 57, 42]])}
        np.testing.assert_equal(layout.select(key, faces, specs["old"][2]), faces[:2])
        meshes = {(tier, "stairs"): faces for tier in ("detail", "distance")}
        # Matching extrema alone cannot prove the switchback coverage.
        with self.assertRaisesRegex(ValueError, "unresolved"):
            layout.replacements(specs, meshes)

    def test_missing_arcade_faces_block(self):
        with self.assertRaisesRegex(ValueError, "unresolved"):
            layout.select("west-arcade-slab", np.zeros((328, 3, 3)), [[0]*3, [1]*3])

    def test_full_floor_footprints(self):
        grid = np.full((761, 985), -32768, dtype=np.int16)
        grid.flat[:225806] = 100
        grid[526:721, 492:499] = 100
        grid.flat[:1365] = -32768
        inputs = dict.fromkeys(("notice_board", "season_board", "kite_m", "plaza_m",
                                "cradle_door"), [0, -200])
        inputs.update(places=[], plaza_radius_m=36)
        layout.floor_checks(grid, inputs)
        for dx, dz in [(13, 2), (-10, 10), (0, 0)]:
            copy = grid.copy()
            copy[180+dz, 492+dx] = -32768
            copy[0, 0] = 100
            with self.assertRaisesRegex(ValueError, "hole"):
                layout.floor_checks(copy, inputs)

    def test_private_exclusive_output(self):
        with tempfile.TemporaryDirectory() as root:
            output = Path(root) / "private"
            files = {"table_city.ron": b"t", "refit.json": b"{}", "SHA256SUMS": b"s"}
            with patch.object(layout, "OUTPUT", output):
                layout.publish(files)
                with self.assertRaises(ValueError):
                    layout.publish(files)
                self.assertEqual({p.name: p.read_bytes() for p in output.iterdir()}, files)
                self.assertEqual(output.stat().st_mode & 0o777, 0o700)

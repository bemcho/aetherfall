"""R25 stone at the west lodge and beyond the new terrace stairs, at both detail levels."""

import os
from pathlib import Path
import unittest

import numpy as np

from bake_walk_solid import Box, Obstacles, registered_parts, solid_faces
from test_city_garden_joints import cuts, model_bytes


# Coordinates are east, up and south, with three units to the metre.
LODGE = Box(np.array([-435, 0, 76]), np.array([-427, 6, 85]))
STAIRS = Box(np.array([-129, 6, -9]), np.array([-121, 12, 1]))
LODGE_HEIGHTS = (
    (-433.099, 1.49519, 82.066), (-433.07, 1.55022, 83.37),
    (-432.55, 1.428, 80.84), (-432.85, 1.45363, 81.55), (-432.14, 1.61638, 80.215),
    (-430.4863, 1.31942, 78.5137), (-428.4863, 1.31943, 78.5137), (-429.4863, 1.32038, 79.5137),
)
JOINT_HEIGHTS = (
    (-124.88, 9.17452, -4.43), (-124.78, 9.21643, -4.32),
    (-124.69, 9.10374, -4.9), (-124.69, 9.33634, -3.85),
)
EYE = np.array([-108.9, 18.6, -26.024])
JOINT_HITS = (
    (-124.792465, 9.255700, -4.132866), (-124.760075, 9.181486, -4.493537),
    (-124.985207, 9.142639, -4.490624), (-124.736543, 9.108190, -4.843045),
)


class InstalledLodge(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
        city = Path(os.environ.get("AETHERFALL_CITY_DIR") or data / "aetherfall/release-2c4e6706-r25/city")
        if not city.exists() and not os.environ.get("AETHERFALL_CITY_DIR"):
            raise unittest.SkipTest("R25 is not installed")
        _, rows = registered_parts(city)
        parts = {p["id"]: p for p in rows}
        cls.lodge, cls.stairs = {}, {}
        for tier in ("detail", "distance"):
            lodge, stairs = [], []
            for name in ("island", "island-seams", "rc-69-west-outer-lodge"):
                part = parts[name]
                raw = model_bytes(city, tier, part)
                obstacles = Obstacles(with_rooms=False)
                lodge.extend(solid_faces(raw, part, obstacles, LODGE))
                if name != "rc-69-west-outer-lodge":
                    stairs.extend(solid_faces(raw, part, obstacles, STAIRS))
            cls.lodge[tier] = np.concatenate(lodge).astype(float)
            cls.stairs[tier] = np.concatenate(stairs).astype(float)

    def test_no_vertical_sheet_above_the_lodge_bank(self):
        for tier, faces in self.lodge.items():
            for south in (81.4, 81.85, 82.066, 82.5, 83., 83.35, 83.8):
                for up in (1.72, 2., 3., 4.):
                    with self.subTest(tier=tier, south=south, up=up):
                        self.assertFalse(cuts(faces, (-434., up, south), (-431.9, up, south)))

    def check_support(self, models, targets, tolerance, top):
        for tier, faces in models.items():
            for east, up, south in targets:
                with self.subTest(tier=tier, east=east, south=south):
                    self.assertTrue(cuts(faces, (east, up + tolerance, south), (east, up - tolerance, south)))
                    self.assertFalse(cuts(faces, (east, top, south), (east, up + tolerance + .005, south)))

    def test_lodge_paving_stays_on_the_bank(self):
        self.check_support(self.lodge, LODGE_HEIGHTS, .01, 5.75)

    def test_ground_meets_the_terrace_beyond_the_stairs(self):
        self.check_support(self.stairs, JOINT_HEIGHTS, .005, 10.1)

    def test_the_first_visible_stone_is_the_local_joint(self):
        # Stop just past the joint. Distant basalt seen through a hole cannot close it.
        for tier, faces in self.stairs.items():
            for point in JOINT_HITS:
                with self.subTest(tier=tier, point=point):
                    near = np.array(point)
                    direction = (near - EYE) / np.linalg.norm(near - EYE)
                    start = EYE + 24 * direction
                    self.assertTrue(cuts(faces, start, EYE + 34 * direction))
                    self.assertFalse(cuts(faces, start, near - .001 * direction))
                    self.assertTrue(cuts(faces, near - .001 * direction, near + .001 * direction))


if __name__ == "__main__":
    unittest.main()

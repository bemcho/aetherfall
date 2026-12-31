"""The right-hand return at door 021 and the old west pond seat, at both model levels."""
import os
from pathlib import Path
import unittest

import numpy as np

from bake_walk_solid import Box, Obstacles, registered_parts, solid_faces
from test_city_garden_joints import cuts, model_bytes


# Registered coordinates in city units. Three units are one real metre.
# Each eastward section crosses the exposed end or the face under the planter.
LIP = (
    (-113.6921, -18.5718),
    (-113.6928, -18.536),
    (-113.6935, -18.5002),
    (-113.756375, -18.3623),
    (-113.81855, -18.2602),
    (-113.880725, -18.1581),
    (-114.083075, -17.383225),
    (-114.22325, -16.71045),
    (-114.363425, -16.037675),
    (-114.417775, -14.89215),
    (-114.33195, -14.4194),
    (-114.246125, -13.94665),
)
INSIDE_RAIL = (
    (-113.718575, -18.6388373),
    (-113.6690156, -18.6726583),
    (-113.6029363, -18.717753),
    (-113.5698966, -18.7403003),
    (-113.5120773, -18.7797581),
    (-113.4542579, -18.8192159),
)
PLANTER = (
    (-113.4863, -18.4863),
    (-112.45, -17.65),
    (-112.25, -17.9),
)
# These short segments stop before reaching the basalt seen through the old
# joint. They sample two small camera turns and the original low camera.
POND = (
    ((-63.586387324, 0.243416963, 278.391394506), (-65.596525227, -0.283582032, 277.669163468)),
    ((-63.581183895, 0.244815876, 278.375974317), (-65.588985564, -0.281555036, 277.646819929)),
    ((-63.5029178, 0.261748093, 278.164040152), (-65.47557959, -0.257020599, 277.339731649)),
    ((-63.497209244, 0.263290199, 278.149475729), (-65.467308009, -0.254786119, 277.318628097)),
    ((-63.491471594, 0.264840635, 278.13497028), (-65.45899427, -0.252539569, 277.297609997)),
    ((-63.588221639, 0.243138429, 278.396712937), (-65.599183112, -0.283985623, 277.676869766)),
    ((-63.504807433, 0.261440683, 278.168762789), (-65.478317628, -0.257466029, 277.346574653)),
    ((-63.496759209, 0.263599624, 278.148216176), (-65.466655917, -0.254337768, 277.316803031)),
    ((-63.592942263, 0.242028486, 278.410782371), (-65.606023199, -0.285593907, 277.697256089)),
    ((-63.511187457, 0.25990875, 278.185128588), (-65.487562154, -0.259685769, 277.370288363)),
    ((-63.502018914, 0.262363927, 278.161503525), (-65.474277122, -0.256128268, 277.336056128)),
    ((-63.427647267, 0.278446746, 277.983860556), (-65.366514123, -0.232824592, 277.078655092)),
    ((-63.500305645, 0.262243484, 278.157490813), (-65.47179463, -0.256302788, 277.330241791)),
)


class InstalledPondAndRail(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
        city = Path(os.environ.get("AETHERFALL_CITY_DIR") or data / "aetherfall/release-2c4e6706-r25/city")
        if not city.exists() and not os.environ.get("AETHERFALL_CITY_DIR"):
            raise unittest.SkipTest("R25 is not installed")
        _, rows = registered_parts(city)
        parts = {p["id"]: p for p in rows}

        def at(tier, name, low, high):
            part = parts[name]
            raw = model_bytes(city, tier, part)
            box = Box(np.array(low), np.array(high))
            return np.concatenate(list(solid_faces(raw, part, Obstacles(with_rooms=False), box))).astype(float)

        cls.door, cls.pond = {}, {}
        for tier in ("detail", "distance"):
            cls.door[tier] = at(tier, "rc-31-inner-terrace-house", [-116, 12, -21], [-108, 17, -12])
            cls.pond[tier] = at(tier, "island", [-66, -.8, 276.8], [-61.6, 1.1, 279])

    def test_paving_has_a_stone_return_beneath_the_flowers(self):
        for tier, faces in self.door.items():
            for east, south in LIP:
                for up in (15.82, 15.65, 15.48):
                    with self.subTest(tier=tier, east=east, south=south, up=up):
                        self.assertTrue(cuts(faces, (east, up, south), (east + .41, up, south)))

    def test_the_return_keeps_the_stair_open_and_the_planting_supported(self):
        for tier, faces in self.door.items():
            with self.subTest(tier=tier):
                for east, south in INSIDE_RAIL:
                    self.assertFalse(cuts(faces, (east, 12.5, south), (east, 16.9, south)))
                for east, south in PLANTER:
                    self.assertTrue(cuts(faces, (east, 15.78, south), (east, 16.18, south)))

    def test_no_deep_rock_shows_through_the_joint_during_a_slow_pan(self):
        for tier, faces in self.pond.items():
            for start, end in POND:
                with self.subTest(tier=tier, start=start):
                    self.assertTrue(cuts(faces, start, end))

    def test_both_approaches_keep_ground_underfoot(self):
        for tier, faces in self.pond.items():
            for east in (-64.49, -64.35, -64.24, -64.08, -63.9):
                with self.subTest(tier=tier, east=east):
                    self.assertTrue(cuts(faces, (east, .4, 277.81), (east, -.4, 277.81)))


if __name__ == "__main__":
    unittest.main()

"""Check the bank and paving joins from the R19 survey in both models.

Run on a staged city with AETHERFALL_CITY_DIR pointing at its city folder.
The installed R20 check is optional when no city has been downloaded.
"""
import os
from pathlib import Path
import sys
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from bake_walk_solid import Box, Obstacles, registered_parts, solid_surfaces
from check_city_buildings import accessor
from check_city_full_release import INSTALLED, glb_chunks, read, size_limit
from test_sun_record import hits


# Camera and target in the city's east, up, south coordinates. At each of these
# angles the two skins ended on the same line in plan, but at different heights.
# Vertical rays alone miss the opening at the west garden house.
OPENINGS = {
    "west dome": ((-335.7697, 28.0577, -116.6862), (-343.1825, 7.2731, -107.2496)),
    "north row": ((216.3666, 23.9423, -242.6666), (205.8824, 9.4988, -258.7123)),
    "west garden row": ((-256.0189, 21.6027, 105.0837), (-256.1903, 7.1592, 124.2502)),
    "west cypresses": ((-169.8727, 22.3049, 78.2623), (-165.6035, 13.3143, 56.4233)),
    "west lodge, south": ((-328.6265, 23.6963, -32.9191), (-344.5839, 5.8609, -31.1139)),
    "west lodge, corner": ((-321.9092, 20.3748, -35.5045), (-340.7941, 5.9312, -32.2268)),
    "west lodge, north": ((-336.2133, 21.6465, -59.5961), (-320.4246, 3.8110, -62.5308)),
    "workshop edge": ((358.4342, 25.5220, -67.6227), (343.4694, 7.6866, -61.7957)),
}

# Short horizontal sections through the unwanted upright crest above two
# low surfaces at RC-35. The level paving at y=2.07 must remain below.
CREST = (
    ((-275.65, 2.85, 105.93), (-274.40, 2.85, 105.93)),
    ((-273.89, 2.85, 103.42), (-273.89, 2.85, 104.68)),
    ((-271.52, 2.85, 102.85), (-271.52, 2.85, 104.05)),
)

# The close-up also showed where the former upright rock would be visible
# as a pale strip after lowering the crest. Sample both ends and the turn.
CURVE = ((-276.00, 109.14), (-275.06, 104.83), (-272.55, 102.97),
         (-269.52, 102.42), (-270.24, 101.96), (-267.59, 104.93))

# The first RC-25 repair closed the central sightline but left a wedge on
# either side of the next corner. Sample each return in three places.
DOME_ENDS = (
    ((-347.08358, 9.282632, -106.118832), (-347.99090, 3.554040, -106.118832)),
    ((-345.35399, 8.870756, -106.219770), (-346.26131, 3.142164, -106.219770)),
    ((-343.912665, 8.527526, -106.303885), (-344.819985, 2.798934, -106.303885)),
    ((-348.898017, 9.772632, -104.981464), (-348.740463, 4.044040, -105.875000)),
    ((-349.241270, 9.815379, -103.196699), (-348.784030, 4.647541, -105.789841)),
    ((-349.469822, 9.846879, -102.035454), (-348.877828, 5.154581, -105.392816)),
)


def cuts(faces, start, end):
    """Does the finite segment hit a triangle from either direction?"""
    origin = np.asarray(start, dtype=float)
    way = np.asarray(end) - origin
    near = (faces.max(1) >= np.minimum(start, end)).all(1)
    near &= (faces.min(1) <= np.maximum(start, end)).all(1)
    return bool((hits(origin, way[None], faces[near]) <= 1).any())


def model_bytes(city, tier, part):
    model = part[tier]
    relative = f"modules/{tier}/{Path(model['file']).name}"
    return read(city / relative, model["sha256"], model["bytes"], size_limit(relative, INSTALLED))


def local_faces(city, tier, parts):
    """Collect just the pieces near the joints. The long-distance models have their own indices."""
    targets = np.array([target for _, target in OPENINGS.values()] + [start for start, _ in CREST])
    bounds = Box(targets.min(0) - 12, targets.max(0) + 12)
    obstacles = Obstacles(with_rooms=False)
    pieces, floors = [], []
    for part in parts:
        if (part["id"] not in ("island", "island-seams", "street-slopes-and-retaining-edges")
                and not part["id"].startswith(("rc-25-", "rc-28-", "rc-35-", "rc-37-", "rc-65-", "rc-75-"))):
            continue
        raw = model_bytes(city, tier, part)
        for material, faces in solid_surfaces(raw, part, obstacles, bounds):
            low, high = faces.min(1), faces.max(1)
            keep = np.zeros(len(faces), dtype=bool)
            for target in targets:
                keep |= ((high >= target - 12) & (low <= target + 12)).all(1)
            if keep.any():
                pieces.append(faces[keep])
                floors.append(np.full(len(pieces[-1]), material.split(" | ", 1)[0] == "Rock floor"))
    return np.concatenate(pieces).astype(float), np.concatenate(floors)


class GardenSightlines(unittest.TestCase):
    def test_only_a_surface_between_the_ends_blocks_the_view(self):
        triangles = np.array([[(0, 0, 0), (1, 0, 0), (0, 0, 1)]])
        a, b = (.25, 1, .25), (.25, -1, .25)
        self.assertTrue(cuts(triangles, a, b))
        self.assertTrue(cuts(triangles, b, a))
        self.assertFalse(cuts(triangles, a, (.25, .01, .25)))
        self.assertFalse(cuts(triangles, (1, 1, 1), (1, -1, 1)))


class InstalledGardenEdges(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
        installed = data / "aetherfall/release-2c4e6706-r20/city"
        cls.city = Path(os.environ.get("AETHERFALL_CITY_DIR") or installed)
        if not cls.city.exists() and not os.environ.get("AETHERFALL_CITY_DIR"):
            raise unittest.SkipTest("R20 is not installed")
        _, cls.parts = registered_parts(cls.city)
        cls.surfaces = {tier: local_faces(cls.city, tier, cls.parts) for tier in ("detail", "distance")}

    def test_garden_banks_have_an_opaque_measured_material_in_each_tier(self):
        slopes = next(part for part in self.parts if part["id"] == "street-slopes-and-retaining-edges")
        for tier in ("detail", "distance"):
            with self.subTest(tier=tier):
                doc, binary = glb_chunks(model_bytes(self.city, tier, slopes), slopes["id"])
                bands = {"Sunwarmed rift | to rock-floor": [], "Sandstone courses | to bank-rock": []}
                for mesh in doc["meshes"]:
                    for primitive in mesh["primitives"]:
                        material = doc["materials"][primitive["material"]]
                        if material["name"] not in bands:
                            continue
                        self.assertEqual(material.get("alphaMode", "OPAQUE"), "OPAQUE")
                        colours = doc["accessors"][primitive["attributes"]["COLOR_0"]]
                        self.assertEqual((colours["type"], colours["componentType"]), ("VEC4", 5126))
                        view = doc["bufferViews"][colours["bufferView"]]
                        offset = view.get("byteOffset", 0) + colours.get("byteOffset", 0)
                        rgba = np.ndarray((colours["count"], 4), "<f4", binary, offset,
                                          (view.get("byteStride", 16), 4))
                        used = accessor(doc, binary, primitive["indices"], False).ravel()
                        bands[material["name"]].append(rgba[used, 3])
                for name, samples in bands.items():
                    self.assertTrue(samples, name)
                    # The shader reads signed distance in city units from the vertex alpha.
                    distance = (np.concatenate(samples) - 0.5) * 128
                    self.assertTrue(np.isfinite(distance).all(), name)
                    self.assertTrue((distance < 0).any() and (distance > 0).any(), name)
                    self.assertLessEqual(np.abs(distance).max(), 0.75)
                    if name.startswith("Sandstone"):
                        self.assertEqual(distance.max(), 0.75, "The wall must end in pure sandstone")

    def test_the_eight_joints_are_backed_and_the_west_garden_has_no_raised_blade(self):
        for tier, (faces, _) in self.surfaces.items():
            for name, (eye, target) in OPENINGS.items():
                # The matched cameras stand 24 units away. Restrict the ray
                # to the joint so a distant wall cannot count as a repair.
                half = (np.array(eye) - target) * 0.5
                with self.subTest(tier=tier, opening=name):
                    self.assertTrue(cuts(faces, target + half, target - half))
            for start, end in CREST:
                with self.subTest(tier=tier, crest=start):
                    self.assertFalse(cuts(faces, start, end))
            with self.subTest(tier=tier, floor="west garden"):
                self.assertTrue(cuts(faces, (-274, 2.16, 105), (-274, 1.98, 105)))

    def test_the_exposed_shoulder_follows_the_earth_around_the_curve(self):
        for tier, (faces, floor) in self.surfaces.items():
            for east, south in CURVE:
                # Check the first hit. A hidden layer of earth under an
                # exposed rock triangle cannot satisfy this regression.
                with self.subTest(tier=tier, curve=(east, south)):
                    origin = np.array([east, 2.64, south])
                    depth = hits(origin, np.array([[0., -1., 0.]]), faces)[0]
                    self.assertLess(depth.min(), 0.85)
                    self.assertTrue(floor[depth.argmin()])

    def test_no_hairline_between_rock_and_the_former_west_paving_overhang(self):
        # A second line of sight becomes visible once the overhang is down.
        # Stay near the floor so the old overhang cannot hide a gap below it.
        above = (-256.8937236235, 2.8542184056, 119.2868566216)
        below = (-257.0982555507, 1.6822187379, 118.3733012212)
        for tier, (faces, _) in self.surfaces.items():
            with self.subTest(tier=tier):
                self.assertTrue(cuts(faces, above, below))

    def test_west_lodge_paving_meets_the_rock_without_a_fin(self):
        # A vertical patch behind the original lip would close the opening
        # but leave the raised sheet. Check the air and the return below it.
        for tier, (faces, _) in self.surfaces.items():
            for east in (-321.59, -320.71, -319.95):
                with self.subTest(tier=tier, east=east):
                    self.assertFalse(cuts(faces, (east, 3.69, -63.10), (east, 3.69, -61.72)))
            with self.subTest(tier=tier, support="steep return"):
                self.assertTrue(cuts(faces, (-319.94, 3.37, -62.06), (-319.94, 1.75, -62.06)))

    def test_both_ends_of_the_west_dome_joint_are_closed(self):
        for tier, (faces, _) in self.surfaces.items():
            for start, end in DOME_ENDS:
                with self.subTest(tier=tier, start=start):
                    self.assertTrue(cuts(faces, start, end))


if __name__ == "__main__":
    unittest.main()

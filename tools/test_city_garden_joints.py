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
from bake_walk_solid import Box, Obstacles, registered_parts, solid_faces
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
    pieces = []
    for part in parts:
        if (part["id"] not in ("island", "island-seams", "street-slopes-and-retaining-edges")
                and not part["id"].startswith(("rc-25-", "rc-28-", "rc-35-", "rc-37-", "rc-65-", "rc-75-"))):
            continue
        raw = model_bytes(city, tier, part)
        for faces in solid_faces(raw, part, obstacles, bounds):
            low, high = faces.min(1), faces.max(1)
            keep = np.zeros(len(faces), dtype=bool)
            for target in targets:
                keep |= ((high >= target - 12) & (low <= target + 12)).all(1)
            if keep.any():
                pieces.append(faces[keep])
    return np.concatenate(pieces).astype(float)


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

    def test_garden_banks_have_an_opaque_measured_material_in_each_tier(self):
        slopes = next(part for part in self.parts if part["id"] == "street-slopes-and-retaining-edges")
        for tier in ("detail", "distance"):
            with self.subTest(tier=tier):
                doc, binary = glb_chunks(model_bytes(self.city, tier, slopes), slopes["id"])
                bands = []
                for mesh in doc["meshes"]:
                    for primitive in mesh["primitives"]:
                        material = doc["materials"][primitive["material"]]
                        if material["name"] != "Sunwarmed rift | to rock-floor":
                            continue
                        self.assertEqual(material.get("alphaMode", "OPAQUE"), "OPAQUE")
                        colours = doc["accessors"][primitive["attributes"]["COLOR_0"]]
                        self.assertEqual((colours["type"], colours["componentType"]), ("VEC4", 5126))
                        view = doc["bufferViews"][colours["bufferView"]]
                        offset = view.get("byteOffset", 0) + colours.get("byteOffset", 0)
                        rgba = np.ndarray((colours["count"], 4), "<f4", binary, offset,
                                          (view.get("byteStride", 16), 4))
                        bands.append(rgba[:, 3])
                self.assertTrue(bands, "no marked bank surface")
                # The border shader decodes the signed distance from the edge in city units.
                distance = (np.concatenate(bands) - 0.5) * 128
                self.assertTrue(np.isfinite(distance).all())
                self.assertTrue((distance < 0).any() and (distance > 0).any())
                self.assertLessEqual(np.abs(distance).max(), 0.75)

    def test_the_eight_joints_are_backed_and_the_west_garden_has_no_raised_blade(self):
        for tier in ("detail", "distance"):
            faces = local_faces(self.city, tier, self.parts)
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


if __name__ == "__main__":
    unittest.main()

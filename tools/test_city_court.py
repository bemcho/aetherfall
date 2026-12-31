"""Walking and planting at the R26 courtyard. Set AETHERFALL_CITY_DIR for an offline candidate."""
import json
import os
from pathlib import Path
import sys
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from bake_walk_solid import Box, Obstacles, registered_parts, solid_faces, solid_surfaces
from check_city_full_release import TABLE, glb_chunks, table_roofs
from test_city_garden_joints import cuts, model_bytes
from walk_clearance import have_room, pairs_near
from walk_links import BODY, POINT, support_heights
from walk_water import heights_at

# The line through the two flights in city coordinates, from the left of the
# lower planting to the upper paving. There are three city units to the metre.
FOOT = np.array([-119.571816, 8.448, -16.358700])
TOP = np.array([-112.171816, 16.09, -21.408700])
EXIT = np.array([-110.4863, 15.918, -22.4863])
COURT = Box(np.array([-124., 5., -26.]), np.array([-104., 23., -12.]))
POT = "trim-50-orchard-court"
TIERS = ("detail", "distance")


def stair_grid(along, across):
    """Horizontal sample positions in the direction of the flights."""
    forward = (TOP - FOOT) * [1, 0, 1]
    forward /= np.linalg.norm(forward)
    right = np.cross(forward, [0, 1, 0])
    a, b = np.meshgrid(along, across)
    return FOOT + a.reshape(-1, 1) * forward + b.reshape(-1, 1) * right


def top_of(faces, sites):
    """First downward hit below the handrails, including steep paving shards."""
    heights = np.full(len(sites), np.nan)
    normal = np.cross(faces[:, 1] - faces[:, 0], faces[:, 2] - faces[:, 0])
    projected = faces[np.abs(normal[:, 1]) > 1e-10]
    for face, point in pairs_near(projected, sites, POINT):
        inside, up = heights_at(projected[face], sites[point][:, [0, 2]])
        keep = inside & (up <= 18.4) & (up >= 7.4)
        np.fmax.at(heights, point[keep], up[keep])
    return heights


class InstalledCourt(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
        cls.city = Path(os.environ.get("AETHERFALL_CITY_DIR") or
                        data / "aetherfall/release-2c4e6706-r26/city")
        if not cls.city.exists() and not os.environ.get("AETHERFALL_CITY_DIR"):
            raise unittest.SkipTest("R26 is not installed")
        digest, parts = registered_parts(cls.city)
        cls.register = digest.hex()
        cls.parts = {part["id"]: part for part in parts}

    def surfaces(self, tier):
        obstacles = Obstacles(with_rooms=False)
        groups = []
        for name in ("upper-court", "rc-31-inner-terrace-house"):
            part = self.parts[name]
            raw = model_bytes(self.city, tier, part)
            groups.extend(solid_faces(raw, part, obstacles, COURT))
        return np.concatenate(groups).astype(float)

    def test_both_flights_have_support_and_headroom(self):
        # Look up the actual stair profile, without assuming the riser height
        # or treating an unobstructed ray through a missing step as success.
        along = np.linspace(0.01, 0.99, 300)[:, None]
        for tier in TIERS:
            with self.subTest(tier=tier):
                faces = self.surfaces(tier)
                points = FOOT + (TOP - FOOT) * along
                heights = support_heights(faces, points)
                self.assertTrue(np.isfinite(heights).all(), "unsupported step")
                self.assertGreater(heights[-1] - heights[0], 7.)
                self.assertGreaterEqual(np.diff(heights).min(), -0.02)
                self.assertLessEqual(np.diff(heights).max(), BODY.step)
                points[:, 1] = heights
                self.assertTrue(have_room(faces, points, BODY).all(), "stair blocked")

    def test_distant_paving_does_not_rise_through_the_landing(self):
        for tier in TIERS:
            with self.subTest(tier=tier):
                height = support_heights(self.surfaces(tier), EXIT[None])[0]
                self.assertAlmostEqual(height, EXIT[1], delta=0.03)

    def test_house_paving_stays_below_the_full_width_between_the_rails(self):
        # A check along the centre missed two overhanging strips by the
        # rails. Check every centimetre across the treads and both landings.
        sites = stair_grid(np.arange(-1.2, 10.94, .03), np.arange(-1.42, 1.43, .03))
        for tier in TIERS:
            with self.subTest(tier=tier):
                flight = self.parts["upper-court"]
                house = self.parts["rc-31-inner-terrace-house"]
                stone = Obstacles(with_rooms=False)
                groups = solid_surfaces(model_bytes(self.city, tier, flight), flight, stone, COURT)
                treads = [f for name, f in groups if name.startswith(("Travertine", "Sandstone courses"))]
                self.assertTrue(treads, "missing stair stone")
                ledge = solid_faces(model_bytes(self.city, tier, house), house, stone, COURT)
                steps = top_of(np.concatenate(treads).astype(float), sites)
                upper = top_of(np.concatenate(list(ledge)).astype(float), sites)
                self.assertGreater(np.isfinite(steps).sum(), 0.9 * len(sites))
                intrusions = np.count_nonzero(upper - steps > .03)
                self.assertEqual(intrusions, 0, f"{tier} paving through the stair")

    def test_the_right_rail_meets_the_terrace_from_above_and_from_the_side(self):
        # Trimming the overhang left a tapered slit beside the rail. A ray
        # through it could meet the lower court or the bank beyond the stairs.
        sites = stair_grid(np.arange(6.6, 8.95, .03), np.arange(1.67, 1.83, .006))
        # The backing is the new lowest point on the house. The selection
        # box uses the same lower edge, rounded to the nearest centimetre.
        house = "rc-31-inner-terrace-house"
        deck, roofs = table_roofs((self.city / TABLE).read_bytes())
        roof, = [row for row in roofs if row[7] == house]
        self.assertAlmostEqual(float(roof[5]) - deck, self.parts[house]["bounds"]["min"][1],
                               delta=.005)
        # Four lines of sight from standing places on the terrace. Stop
        # before the far bank so it cannot hide a missing face at the joint.
        views = (
            ((-103.4863, 21.096875, -41.4863), (-.35941733, -.21384233, .908345)),
            ((-106.4863, 21.096875, -32.4863), (-.41903524, -.31721134, .85075639)),
            ((-104.4863, 21.096875, -36.4863), (-.41348742, -.26015062, .87255362)),
            ((-104.4863, 21.096875, -32.4863), (-.48007398, -.32521328, .81471793)),
        )
        for tier in TIERS:
            faces = self.surfaces(tier)
            with self.subTest(tier=tier, view="above"):
                self.assertTrue((top_of(faces, sites) >= 12.).all(), "open rail joint")
            for start, direction in views:
                with self.subTest(tier=tier, view=start):
                    self.assertTrue(cuts(faces, start, start + 30 * np.array(direction)))

    def test_the_exposed_strips_use_the_rock_transition_in_both_models(self):
        # Five visible sections to the left of the pot, including both lower
        # arms. Some of these surfaces used the bare sandstone of a wall.
        sites = np.array([[-196.42, 9.92, -180.63], [-203.93, 9.17, -179.44],
                          [-208.87, 8.45, -179.08], [-203.37, 7.01, -189.08],
                          [-215.12, 7.43, -186.67]])
        bounds = Box(sites.min(0) - 2, sites.max(0) + 2)
        part = self.parts["street-slopes-and-retaining-edges"]
        for tier in TIERS:
            raw = model_bytes(self.city, tier, part)
            pieces = list(solid_surfaces(raw, part, Obstacles(with_rooms=False), bounds))
            for site in sites:
                with self.subTest(tier=tier, site=site.tolist()):
                    used = {name for name, faces in pieces
                            if (np.linalg.norm(faces.mean(axis=1) - site, axis=1) < 0.45).any()}
                    self.assertEqual(used, {"Sunwarmed rift | to rock-floor"})

    def test_the_orchard_pot_keeps_its_soil_and_uses_live_plants(self):
        layout = json.loads((self.city.parent / "gardens/garden-layout.json").read_bytes())
        self.assertEqual(layout["city"], self.register)
        plants = [p for p in layout["plants"] if p["id"].startswith("orchard-50-")]
        self.assertCountEqual([p["species"] for p in plants],
                              ["olive"] + ["dogrose-violet"] * 2 + ["roof-sage"] * 4)
        part = self.parts[POT]
        for tier in TIERS:
            with self.subTest(tier=tier):
                raw = model_bytes(self.city, tier, part)
                doc, _ = glb_chunks(raw, POT)
                self.assertEqual(len(doc["meshes"][0]["primitives"]), 5,
                                 "the old faceted plant must leave with the replacement")
                self.assertAlmostEqual(part["bounds"]["max"][1], 21.045, delta=0.5)
        for plant in plants:
            self.assertLess(np.hypot(plant["east"] + 250.8, plant["south"] + 174.45), 2.8)
            for tier in ("close", *TIERS):
                base = layout["species"][plant["species"]][tier]["base"]
                root = plant["elevation"][tier] + base * plant["scale"][tier][1]
                self.assertAlmostEqual(root, 21.045 - 0.075, delta=0.01)

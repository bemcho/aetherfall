"""Synthetic geometry and publication checks only."""
from pathlib import Path
import tempfile
import unittest

import numpy as np

import audit_city_bank_sections as audit

STONE = "side-stairs/Houses | Travertine"
ZERO = np.zeros(3)


def wall(x, z, y=1):
    return ("wall", "vertical", np.array([[x, y, z], [x, y+.1, z], [x, y, z+.01]]))


def floor(y):
    return (STONE, "up", np.array([[-2., y, -2.], [0., y, 2.], [2., y, -2.]]))


class Sections(unittest.TestCase):
    def test_thin_between_samples_and_tangent(self):
        end = np.array([1., 0., 0.])
        face = wall(.03125, .35)
        self.assertFalse(audit.sweep([face], ZERO, ZERO)["contacts"])
        hit = audit.sweep([face], ZERO, end)["contacts"][0]
        self.assertAlmostEqual(hit["obstruction_radial_m"], .35)
        self.assertEqual(hit["kind"], "obstruction")
        self.assertFalse(audit.sweep([wall(.03125, .35001)], ZERO, end)["contacts"])

    def test_flat_floor_alone(self):
        hit = audit.sweep([floor(0)], ZERO, np.array([.5, 0., 0.]))
        self.assertEqual(hit["obstruction_contacts"], 0)
        self.assertEqual(hit["support_contacts"], 1)
        self.assertTrue(hit["has_support_candidate"])
        self.assertFalse(audit.sweep([], ZERO, ZERO)["has_support_candidate"])

    def test_step_boundary_and_protrusions(self):
        above = np.nextafter(.36, np.inf)
        hit = audit.sweep([floor(.36), floor(above), wall(0, 0, .3)], ZERO, ZERO)
        self.assertEqual([c["kind"] for c in hit["contacts"]],
                         ["support", "obstruction", "obstruction"])
        self.assertEqual(hit["contacts"][0]["highest_relative_y_bounds_m"][1], .36)
        self.assertGreater(hit["contacts"][1]["highest_relative_y_bounds_m"][0], .36)
        self.assertAlmostEqual(hit["contacts"][2]["highest_relative_y_bounds_m"][0],
                               .4, delta=.000029)

    def test_low_trim_and_wall_are_not_floor_evidence(self):
        trim = ("side-stairs/Houses | Bronze", "up", floor(.12)[2])
        hit = audit.sweep([trim, wall(0, .35, .1)], ZERO, ZERO)
        self.assertEqual(hit["support_contacts"], 2)
        self.assertFalse(hit["has_support_candidate"])
        self.assertEqual(hit["contacts"][0]["surface"], trim[0])

    def test_moving_feet_on_grade(self):
        end = np.array([1., 1., 0.])
        for a, b in ((ZERO, end), (end, ZERO)):
            hit = audit.sweep([floor(.5)], a, b)
            self.assertEqual(hit["obstruction_contacts"], 1)
            self.assertAlmostEqual(hit["contacts"][0]["highest_relative_y_bounds_m"][0],
                                   .5, delta=.000029)
            self.assertEqual(audit.sweep([wall(.8, 0, .6)], a, b)["outcome"],
                             "support band only")

    def test_grade_and_reverse(self):
        end = np.array([1., 1., 0.])
        for a, b in ((ZERO, end), (end, ZERO)):
            self.assertTrue(audit.sweep([wall(.9, .35, 3.1)], a, b)["contacts"])
            self.assertFalse(audit.sweep([wall(.1, .35, 3.1)], a, b)["contacts"])

    def test_stationary_caps_and_interior(self):
        for y, expected in ((0, "support"), (.00001, "support"), (2.2, "obstruction")):
            hit = audit.sweep([floor(y)], ZERO, ZERO)["contacts"][0]
            self.assertEqual(hit["kind"], expected)
            self.assertEqual(hit["radial_m"], 0)
        self.assertFalse(audit.sweep([floor(-.01), floor(2.201), wall(.5, 0)],
                                     ZERO, ZERO)["contacts"])

    def test_coplanar_wall_and_separate_spans(self):
        cuts = audit.cuts([wall(0, 0)], 0, 0, -.35, .35)
        self.assertEqual(len(cuts[0]["points"]), 3)
        cuts = [dict(surface=STONE, side="up", points=[(a, 0), (b, 0)])
                for a, b in [(-1, 0), (0, .2), (.21, .5)]]
        self.assertEqual(audit.spans(cuts, STONE, 0, 0), [1, .2])

    def test_missing_ambiguous_and_disconnected(self):
        layer = dict(y=0, across=[.35, .35], along=[.05, .05], street_delta=0, archive_delta=0)
        pair = [layer, dict(layer, y=.1)]
        self.assertEqual(audit.continuity([pair, pair], .1), [[0, 1], [0, 1]])
        for middle in ([], [dict(layer, across=[.34, .35])], [dict(layer, y=.361)],
                       [dict(layer, along=[.049, .05])]):
            self.assertEqual(audit.continuity([pair[:1], middle, pair[:1]], .1), [[], [], []])

    def test_trim_and_wall_remain(self):
        trim = "side-stairs/Houses | Bronze"
        hits = [(0, 0, STONE, "up"), (.1, .1, trim, "down"), (.15, .15, trim, "up"),
                (-1, 1, STONE, "vertical"), (2., 2., "roof", "down")]
        sample = dict(reference_y=0, detail=dict(hits=hits))
        contacts = audit.layers(sample, "detail", [], [], 0, 0)[0]["obstacles"]
        self.assertEqual(len(contacts), 4)
        self.assertAlmostEqual(contacts[0]["paired_thickness_m"], .05)
        self.assertIn("retained", contacts[0]["kind"])
        self.assertEqual(contacts[-1]["kind"], "possible obstruction")

    def test_stale_and_negative(self):
        for module in ("great-stair", "side-stairs"):
            self.assertEqual(audit.stale(["island", module]),
                             "stale once stairs-4f018c1a-v1 is accepted")
        self.assertIsNone(audit.stale(["south-flights"]))

    def test_exclusive_publication(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            out = root/"out"
            out.mkdir(mode=0o700)
            alias = root/"link"
            alias.symlink_to(out)
            with self.assertRaises(OSError):
                audit.publish(alias, b"x")
            self.assertEqual(audit.publish(out, b"data"), b"data")
            with self.assertRaises(ValueError):
                audit.publish(out, b"replace")
            self.assertEqual((out/"sections.json").read_bytes(), b"data")

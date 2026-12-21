"""Synthetic regressions for the private citywide paired survey."""
import os
from pathlib import Path
import tempfile
import unittest

import numpy as np

import rebuild_city_streets as s


class Streets(unittest.TestCase):
    def test_missing_stale_ambiguous_and_coincident(self):
        hit = (-1., "island/Warm paving", 2, 5)
        other = (-.8, *hit[1:])
        self.assertEqual(s.layer([], None), "missing stone")
        self.assertEqual(s.layer([hit], 1.), "prior layer absent")
        self.assertEqual(s.layer([hit, other], None), "ambiguous layers")
        self.assertEqual(s.layer([hit, hit], None), hit)
        self.assertEqual(s.layer([hit, other], -1.), hit)
        self.assertTrue(s.STONE.isdisjoint({"compass/Cast brass", "south-flights/Houses | Brass",
                                           "island/Garden", "rc-70-quays/Canal | Floor"}))

    def test_both_tiers_required(self):
        hit = (0., "island/Warm paving", 0, 0)
        _, reasons, binding = s.paired([{1: [hit], 2: [hit]}, {2: [(.06, *hit[1:])]}], {}, {1, 2})
        self.assertEqual(reasons, {1: "distance missing stone", 2: "tier mismatch"})
        self.assertFalse(binding)

    def test_clipped_intervals_and_winding(self):
        tri = np.array([[[-1., 0, -1], [-1, 0, 1], [2, 0, 0]]])
        k = s.bank.index((0, 0))
        self.assertFalse(len(s.upward(tri[:, ::-1])))
        self.assertIn(k, s.centres([("island/Warm paving", 0, 0, tri)]))
        ok, lo, hi, _, _ = s.intervals(tri, np.array([k]), 1, 0)
        self.assertTrue(ok[0])
        self.assertEqual((lo[0], hi[0]), (0, 1))

    def test_subprobe_gap_layer_conflict_and_rise(self):
        self.assertIsNone(s.continuous([], 0, 0))
        self.assertIsNone(s.continuous([(0, .51, 0, 0), (.51001, 1, 0, 0)], 0, 0))
        self.assertIsNone(s.continuous([(0, 1, 0, 0), (.1, .2, .1, .1)], 0, 0))
        self.assertEqual(s.continuous([(0, .5, 0, 0), (.5, 1, .36, .36)], 0, .36), (0, .36))
        self.assertIsNone(s.continuous([(0, 1, 0, np.nextafter(.36, 1))], 0, 0))
        self.assertIsNone(s.continuous([(0, 1, .005, .36500000000000005)], .005, .365))

    def test_interior_tangencies_and_support_boundary(self):
        k = s.bank.index((0, 0))
        for y, z, expected in ((.36, 0, False), (np.nextafter(.36, 1), 0, True),
                               (2.2, .35, True), (2.21, 0, False), (1, .351, False)):
            tri = np.array([[[.523, y, z], [.524, y, z], [.523, y, z+.01]]])
            self.assertEqual(s.blocked(tri, np.array([k]), np.array([[0., 0.]]), 1, 0)[0], expected)
        wall = np.array([[[.51, -2, .35], [.51, 4, .35], [.51, -2, .4]]])
        self.assertTrue(s.blocked(wall, np.array([k]), np.array([[0., 0.]]), 1, 0)[0])

    def test_forest_does_not_infer_neighbours(self):
        k = s.ROOT
        p, r = s.components({k-1, k, k+1}, [(k-1, k)])
        self.assertEqual(p, {k: None, k-1: k, k+1: None})
        self.assertEqual(r[k+1], k+1)
        with self.assertRaises(ValueError):
            s.app.forest({"1": [2], "2": [1]}, {1})

    def test_exclusive_publication_and_stale_hash(self):
        with tempfile.TemporaryDirectory() as tmp:
            files = {name: b"content" for name in s.FILES}
            files["SHA256SUMS"] = s.checksums(files)
            with s.bank.directory(Path(tmp)) as fd:
                os.symlink("missing", "coverage.json", dir_fd=fd)
                with self.assertRaises(ValueError):
                    s.publish(fd, files)
                os.unlink("coverage.json", dir_fd=fd)
                self.assertEqual(s.publish(fd, files), files)
                with self.assertRaises(ValueError):
                    s.publish(fd, files)
            with self.assertRaises(ValueError):
                s.checked(Path(tmp)/"coverage.json", "0"*64)

    def test_survey_rejects_a_distance_only_midspan_obstacle(self):
        from unittest.mock import patch
        x, z = s.position(s.ROOT)
        slab = np.array([[[-.1, 0, -.2], [-.1, 0, .2], [1.2, 0, 0]]]) + [x, 0, z]
        trim = np.array([[[.5, 1, 0], [.51, 1, 0], [.5, 1, .1]]]) + [x, 0, z]

        def faces(root, files, tier, floors):
            yield "island/Warm paving", 0, 0, slab
            if tier == "distance" and not floors:
                yield "trim", 1, 0, trim

        old = dict(bindings={}, physical=[], retired=[])
        with patch.object(s, "geometry", faces):
            binding, refused, edges, reasons, gaps = s.survey(
                None, {"street-tree.json": s.dump(old)}, {})
        self.assertEqual(len(binding), 2)
        self.assertFalse(refused or edges)
        self.assertEqual(reasons["distance obstruction"], [[s.ROOT, s.ROOT+1]])
        self.assertEqual(set(gaps), s.GAPS)

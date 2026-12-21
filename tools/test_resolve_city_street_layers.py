"""Small synthetic fixtures for the offline continuity proof."""
from itertools import permutations
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import resolve_city_street_layers as l


class Layers(unittest.TestCase):
    def test_late_disconnected_crossing_and_orphan(self):
        edges = [((1, 0), (2, 0)), ((2, 0), (3, 0)), ((2, 1), (4, 0)), ((4, 0), (5, 0))]
        for order in permutations(edges):
            chosen, conflicts, orphan, links = l.resolve({1, 5}, order)
            self.assertEqual(chosen, {4: 0})
            self.assertEqual(conflicts, {2: {0: [(1, 0), (3, 0)], 1: [(4, 0)]}})
            self.assertEqual(orphan, [3])
            self.assertEqual(links, [(4, 5)])

    def test_unresolved_arrival_propagates_and_alternate_survives(self):
        edges = [((1, 0), (2, 0)), ((1, 0), (2, 1)), ((2, 0), (3, 1)),
                 ((3, 0), (4, 0)), ((3, 1), (5, 0)), ((4, 0), (5, 0))]
        chosen, conflicts, orphan, links = l.resolve({1, 4}, edges)
        self.assertEqual(set(conflicts), {2, 3})
        self.assertEqual((chosen, orphan, links), ({5: 0}, [], [(4, 5)]))

    def test_no_seed_no_evidence_and_no_highest_preference(self):
        self.assertEqual(l.resolve({1}, [((2, 0), (3, 0))]), ({}, {}, [], []))
        self.assertEqual(l.resolve({1}, [((1, 0), (2, 0))])[0], {2: 0})
        hit = (9., "a", 0, 0)
        self.assertEqual(l.levels([hit, hit, (36., "b", 0, 0)], "detail"),
                         [hit, (36., "b", 0, 0)])

    def test_both_tiers_raw_rounded_and_exclusions(self):
        self.assertTrue(l.legal((0., 0.), (.36, -.36)))
        self.assertFalse(l.legal((0., 0.), (0., np.nextafter(.36, 1))))
        self.assertLessEqual(abs(-41.035+40.675), .36)
        self.assertFalse(l.legal((0., -41.035), (0., -40.675)))
        opts = {k: [(0., 0.)] for k in (0, 1, l.W-1, l.W, l.W+1)}
        links = [(a, b) for a, b in l.queries(opts, {0}, {(0, 1)}) if a != b]
        self.assertNotIn(((0, 0), (1, 0)), links)
        self.assertNotIn(((l.W-1, 0), (l.W, 0)), links)
        self.assertIn(((0, 0), (l.W+1, 0)), links)

    def test_substation_hole_and_unbacked_inlay(self):
        rows = [("stone", 0., .521, 0., 0.), ("stone", .522, 1., 0., 0.)]
        self.assertIsNone(l.support(rows, 0., 0.))
        rows = [("compass/Cast brass", 0., 1., 36., 36.)]
        self.assertIsNone(l.support(rows, 36., 36.))
        self.assertIsNotNone(l.support(rows+[(l.s.BACKING, 0., 1., 35.8, 35.8)], 36., 36.))

    def test_stacked_turns_water_and_missing_tier(self):
        k = l.bank.index((0, 0))
        def slab(y):
            return np.array([[[-.2, y, -.2], [-.2, y, .2], [.2, y, 0.]]])

        def source(root, files, tier, floors):
            for i, y in enumerate((0., 2., 4.) if tier == "detail" else (0., 2.)):
                yield "island/Warm paving", 0, i, slab(y)

        for sheet in ("West", "East"):
            with patch.object(l.s, "geometry", source), patch.object(
                    l.s, "water_geometry", return_value=[(sheet, 0, 0, slab(1.))]):
                _, _, options, _ = l.survey(None, {}, {}, {"bindings": {}},
                    {"refused_ids": {"detail ambiguous layers": [k]}})
                self.assertEqual(options, {k: [(2., 2.)]})

    def test_swept_tangencies_allowance_and_stacked_slots(self):
        k = l.bank.index((0, 0))
        probes = [((k, i), (k+1, i)) for i in range(2)]
        grades = np.array([[0.]*17, [4.]*17])
        for y, z, clear in ((.36, 0, True), (np.nextafter(.36, 1), 0, False),
                            (2.2, .35, False), (2.21, 0, True), (1, .351, True)):
            tri = np.array([[[.523, y, z], [.524, y, z], [.523, y, z+.01]]])
            live = l.sweep([("wall", 1, 2, tri)], probes, grades, {}, "detail")
            self.assertEqual(live.tolist(), [clear, True])

    def test_stale_and_exclusive(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"floor.i16le"
            path.write_bytes(b"old")
            with self.assertRaises(ValueError):
                l.checked(path, l.sha(b"new"))
            with l.bank.directory(Path(tmp)) as fd, self.assertRaises(ValueError):
                l.s.publish(fd, {})
            self.assertEqual(path.read_bytes(), b"old")

    def test_moving_grade_catches_chord_clear_head_contact(self):
        k = l.bank.index((0, 0))
        probes = [((k, 0), (k+1, 0))]
        grades = np.zeros((1, 17))
        tri = np.array([[[.5, 2.4, 0.], [.51, 2.4, 0.], [.5, 2.4, .01]]])
        source = [("beam", 0, 0, tri)]
        self.assertTrue(l.sweep(source, probes, grades, {}, "detail")[0])
        grades[0, 8] = .25
        self.assertFalse(l.sweep(source, probes, grades, {}, "detail")[0])

"""Synthetic approach checks without private inputs."""
from contextlib import redirect_stderr
from io import StringIO
from pathlib import Path
import tempfile
import unittest

import numpy as np

import rebuild_city_approaches as app
from test_rebuild_city_bank import release_folder


def slab(y, name="island/Warm paving"):
    return name, 1, 23, np.array([[-3., y, -3.], [0., y, 3.], [3., y, -3.]])


class Approaches(unittest.TestCase):
    def test_missing_stale_downward_ambiguous_and_trim(self):
        for group in ([], [slab(.01)], [(*slab(0)[:3], slab(0)[3][::-1])],
                      [slab(-9e-6), slab(9e-6)], [slab(0, "south-flights/Bronze")]):
            with self.assertRaises(ValueError):
                app.bind((0, 0), 0, group)

    def test_negative_and_coincident_evidence(self):
        result = app.bind((0, 0), -1, [slab(-1), slab(-1), slab(-1, "Bronze")])
        self.assertEqual([f["triangle"] for f in result["faces"]], [23, 23])

    def test_step_and_rounding_boundaries(self):
        measure = app.bank.measure
        self.assertEqual(measure([-.36, 0], [(0, 1)])["max_cm"], 36)
        with self.assertRaises(ValueError):
            measure([0, np.nextafter(.36, 1)], [(0, 1)])
        with self.assertRaises(ValueError):
            app.bind((0, 0), .004999, [slab(.005001)])

    def test_trim_still_blocks_above_allowance(self):
        for y, count in ((.36, 0), (np.nextafter(.36, 1), 1), (2.2, 1), (2.21, 0)):
            cut = app.sweep([0, 0, 0], [1, 0, 0], [slab(0), slab(y, "Bronze")])
            self.assertEqual(cut["chord"]["obstruction_contacts"], count)
            self.assertEqual(len(cut["sampled"]), 16)

    def test_missing_midspan(self):
        with self.assertRaises(ValueError):
            app.sweep([0, 0, 0], [5, 0, 0], [slab(0)])

    def test_cycle_dangling_and_inferred_root(self):
        for parent in (1, 2, None):
            with self.assertRaises(ValueError):
                app.forest({"0": [None], "1": [parent]}, {0})
        self.assertEqual(app.forest({"1": [0], "0": [None]}, {0}), {0: 0, 1: 0})

    def test_fold_order_and_no_straight_pair(self):
        points = list(map(app.position, app.FOLD))
        self.assertEqual([points[i] for i in (0, 24, 35, 59)],
                         [(100, 77), (100, 101), (89, 101), (89, 77)])
        self.assertEqual(len(set(points)), 60)
        self.assertTrue(all(abs(x-u)+abs(z-v) == 1 for (x, z), (u, v) in app.pairwise(points)))
        self.assertTrue(set(app.STRAIGHT).isdisjoint(app.pairwise(app.FOLD)))

    def test_stale_pin_and_exclusive_publication(self):
        files = dict.fromkeys(app.stairs.FILES, b"private")
        with tempfile.TemporaryDirectory() as name:
            path = Path(name)
            with app.bank.directory(path) as fd:
                self.assertEqual(app.stairs.publish(fd, files), files)
                with self.assertRaises(ValueError):
                    app.stairs.publish(fd, files)
            with self.assertRaises(ValueError):
                app.checked(path/"release.json", app.sha(b"old"))


class StairsPairing(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tmp = Path(temporary.name).resolve()
        self.bank = self.root("bank", {"release.json": b"{}"})

    def root(self, name, files):
        return app.bank.release_root(release_folder(self.tmp, name, files))

    def stairs_folder(self, name, bank_release, floor=b"floor"):
        files = {k: b"{}" for k in app.stairs.FILES[:-1]}
        files.update({"placement.json": b"placement", "floor.i16le": floor})
        files["release.json"] = app.dump(dict(
            placement=app.sha(b"placement"), floor=app.sha(b"floor"), bank_release=bank_release))
        return self.root(name, files)

    def test_the_matching_stairs_folder_is_accepted(self):
        files = app.stairs_files(self.stairs_folder("stairs", self.bank.sums), self.bank)
        self.assertEqual(sorted(files), sorted(app.stairs.FILES))

    def test_stairs_made_from_another_bank_are_refused(self):
        with self.assertRaisesRegex(ValueError, "bank_release does not match"):
            app.stairs_files(self.stairs_folder("stairs", "another bank"), self.bank)

    def test_a_mixed_floor_and_a_tampered_file_are_refused(self):
        with self.assertRaisesRegex(ValueError, "placement and floor"):
            app.stairs_files(self.stairs_folder("mixed", self.bank.sums, b"other"), self.bank)
        folder = self.stairs_folder("tampered", self.bank.sums)
        (folder.path/"sections.json").write_bytes(b"edited")
        with self.assertRaisesRegex(ValueError, "stale hash .*sections.json"):
            app.stairs_files(folder, self.bank)


class CommandLine(unittest.TestCase):
    def refused(self, *argv):
        errors = StringIO()
        with redirect_stderr(errors), self.assertRaises(SystemExit):
            app.main(list(argv))
        return errors.getvalue()

    def test_earlier_stages_are_arguments(self):
        self.assertIn("--stairs", self.refused("/crowns", "--bank", "/bank"))

    def test_relative_paths_are_refused(self):
        self.assertIn("absolute path required",
                      self.refused("/crowns", "--bank", "/bank", "--stairs", "stairs"))

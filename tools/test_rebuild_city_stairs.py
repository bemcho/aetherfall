"""Synthetic regressions. No archived data or project output required."""
from contextlib import redirect_stderr
from io import StringIO
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import rebuild_city_stairs as stairs
from test_rebuild_city_bank import release_folder


def slab(y):
    return ("side-stairs/Houses | Travertine", 3, 5,
            np.array([[-2., y, -2.], [0., y, 2.], [2., y, -2.]]))


class Geometry(unittest.TestCase):
    def test_missing_stale_downward_and_ambiguous(self):
        for faces in ([], [slab(.01)], [(*slab(0)[:3], slab(0)[3][::-1])],
                      [slab(-.000009), slab(.000009)]):
            with self.assertRaises(ValueError):
                stairs.support((0, 0), 0, faces)

    def test_coincident_faces_keep_provenance(self):
        result = stairs.support((0, 0), 0, [slab(0), slab(0)])
        self.assertEqual(len(result["faces"]), 2)
        self.assertEqual(result["faces"][0]["triangle"], 5)

    def test_negative_and_exact_limit(self):
        check = stairs.bank.measure
        self.assertEqual(check([-.36, 0], [(0, 1)])["max_cm"], 36)
        self.assertEqual(check([-.005, .355], [(0, 1)])["max_cm"], 36)
        for values in ([0, np.nextafter(.36, 1)], [-.005, -.3651]):
            with self.assertRaises(ValueError):
                check(values, [(0, 1)])

    def test_open_obstruction_boundary(self):
        start = np.zeros(3)
        faces = [(s, "up", tri) for s, _, _, tri in (slab(.36), slab(np.nextafter(.36, 1)))]
        result = stairs.audit.sweep(faces, start, start)
        self.assertEqual([x["kind"] for x in result["contacts"]], ["support", "obstruction"])

    def test_fresh_profile_and_missing_section(self):
        args = ("detail", [0, 0, 0], [.5, 0, 0])
        with self.assertRaises(ValueError):
            stairs.section(*args, [], True)
        self.assertIsNone(stairs.section(*args, [], False)["sampled"])
        result = stairs.section(*args, [slab(0)], True)
        self.assertEqual(len(result["sampled"]), 16)
        self.assertEqual(result["chord"]["outcome"], "support band only")


class Mapping(unittest.TestCase):
    def setUp(self):
        points = [[-1, 0], [0, 0]]
        ids = list(map(stairs.index, reversed(points)))
        self.source = {tuple(ids): dict(samples=[dict(xz=p) for p in reversed(points)],
                                        group="offline", status="review")}
        self.row = dict(ids=ids, old_station_m=[1, 0], new_station_m=[2, 0],
                        source_group="offline", source_status="review",
                        old_status="retire", use_original=False)
        self.route = dict(old_xz=points, correspondence=[0, 2], old_intervals=[self.row],
                          intervals=[dict(station_m=[i, i+1], ids=ids, source_group="offline",
                                          section="head", kind="landing", directed_step=-1)
                                     for i in range(2)])

    def test_uphill_and_wrong_sign(self):
        stairs.correspondence(self.route, self.source)
        self.route["intervals"][1]["directed_step"] = 1
        with self.assertRaises(ValueError):
            stairs.correspondence(self.route, self.source)

    def test_stale_coordinate(self):
        self.route["old_xz"][0] = [1, 0]
        with self.assertRaises(ValueError):
            stairs.correspondence(self.route, self.source)

    def test_retired_shortcut_and_station_gap(self):
        for patch in (dict(use_original=True), dict(new_station_m=[1, 0]),
                      dict(old_station_m=[0, 1]), dict(source_status="stale")):
            self.route["old_intervals"] = [dict(self.row, **patch)]
            with self.assertRaises(ValueError):
                stairs.correspondence(self.route, self.source)

    def test_missing_shared_owner_and_conflicting_station(self):
        names = ["left", "right"]
        points = [[-1, 0], [0, 0], [1, 0]]
        source = [dict(record, ids=list(ids)) for ids, record in self.source.items()]
        routes = {name: dict(self.route, points=points, old_length_m=1, new_length_m=2,
                             alternate_of=None, station_routes=[names]*3,
                             detail=[0]*3, distance=[0]*3) for name in names}
        for arc in self.route["intervals"]:
            arc["shared_with"] = []
        with self.assertRaisesRegex(ValueError, "shared$"):
            stairs.network(routes, source)
        routes["right"]["distance"][1] = .01
        with self.assertRaisesRegex(ValueError, "shared height"):
            stairs.network(routes, source)

    def test_cycle_and_adjacent_components(self):
        edges = [(1, 2), (2, 4), (3, 4), (1, 3), (5, 6)]
        parents, components = stairs.forest(edges)
        self.assertEqual([r["edges"] for r in components], [4, 1])
        self.assertEqual(sum(v is not None for v in parents.values()), 4)
        self.assertIsNone(parents[5])
        self.assertEqual(len(edges), 5)


class BankPairing(unittest.TestCase):
    def rebuilt(self, folder_files):
        files = {"floor.i16le": b"floor"}
        files["SHA256SUMS"] = f"{stairs.sha(b'floor')}  floor.i16le\n".encode()
        with tempfile.TemporaryDirectory() as name:
            folder = stairs.bank.release_root(
                release_folder(Path(name).resolve(), "bank", folder_files))
            with patch.object(stairs.bank, "inputs"), patch.object(
                    stairs.bank, "build", return_value=(files, {})), patch.object(
                    stairs.bank, "readback"), patch.object(
                    stairs.prior, "RELEASE", stairs.sha(files["SHA256SUMS"])):
                return stairs.rebuilt_bank(Path(name), folder)

    def test_the_given_bank_folder_is_accepted(self):
        files, _ = self.rebuilt({"floor.i16le": b"floor"})
        self.assertEqual(files["floor.i16le"], b"floor")

    def test_a_bank_folder_from_another_release_is_refused(self):
        with self.assertRaisesRegex(ValueError, "differs from the rebuilt"):
            self.rebuilt({"floor.i16le": b"another floor"})


class CommandLine(unittest.TestCase):
    def refused(self, *argv):
        errors = StringIO()
        with redirect_stderr(errors), self.assertRaises(SystemExit):
            stairs.main(list(argv))
        return errors.getvalue()

    def test_the_bank_folder_is_an_argument(self):
        self.assertIn("--bank", self.refused("/crowns"))

    def test_relative_paths_are_refused(self):
        for argv in (["/crowns", "--bank", "bank"], ["/crowns", "--bank", "/b", "--write", "out"]):
            self.assertIn("absolute path required", self.refused(*argv))


class Publication(unittest.TestCase):
    def test_private_exclusive_and_stale_hash(self):
        files = {k: b"test" for k in stairs.FILES}
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            with stairs.bank.directory(root) as fd:
                root.chmod(0o755)
                with self.assertRaises(ValueError):
                    stairs.publish(fd, files)
                root.chmod(0o700)
                self.assertEqual(stairs.publish(fd, files), files)
                with self.assertRaises(ValueError):
                    stairs.publish(fd, files)
            with self.assertRaises(ValueError):
                stairs.checked(root / "SHA256SUMS", "0"*64)

    def test_symlink_and_corrupt_inventory(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / "floor.i16le").symlink_to(root / "other")
            with stairs.bank.directory(root) as fd, self.assertRaises(ValueError):
                stairs.publish(fd, {})
            self.assertFalse((root / "other").exists())
        with self.assertRaises(ValueError):
            stairs.readback({k: b"" for k in stairs.FILES}, (None,)*4)


if __name__ == "__main__":
    unittest.main()

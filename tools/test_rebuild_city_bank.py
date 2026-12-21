"""Synthetic fixtures only. No private inputs or publication directory needed."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import rebuild_city_bank as bank


class BankTests(unittest.TestCase):
    def test_coordinate_index_and_diagonal(self):
        rows = np.array([[1., 1., .30], [0., 0., 0], [1., 0., .1], [0., 1., .2]])
        expected = {(0, 0), (0, 8), (8, 0), (8, 8)}
        values = bank.samples(rows, 8, expected)
        self.assertEqual(values, bank.samples(rows[::-1], 8, expected))
        unit = bank.samples(rows, 1, {(x//8, z//8) for x, z in expected})
        self.assertEqual(bank.measure(unit, bank.neighbours(unit)), dict(edges=6, max_m=.3, max_cm=30))

    def test_duplicate_gap_off_grid_and_nonfinite(self):
        for x in (0., .5, np.nan, np.inf):
            with self.subTest(x=x), self.assertRaises(ValueError):
                bank.samples(np.array([[0., 0., 1.], [x, 0., 1.]]), 1, {(0, 0), (1, 0)})
        with self.assertRaises(ValueError):
            bank.samples(np.zeros((1, 3)), 1, {(0, 0), (1, 0)})

    def test_raw_step_rounds_down(self):
        with self.assertRaisesRegex(ValueError, "step"):
            bank.measure({0: 0., 1: .361}, [(0, 1)])

    def test_quantized_step_rounds_up(self):
        # Floating point multiplication at half-centimetre boundaries.
        self.assertLessEqual(41.035 - 40.675, .36)
        with self.assertRaisesRegex(ValueError, "step"):
            bank.measure({0: 40.675, 1: 41.035}, [(0, 1)])

    def test_diagonal_discontinuity(self):
        for a, b in [((0, 0), (1, 1)), ((0, 1), (1, 0))]:
            heights = dict.fromkeys([(0, 0), (1, 0), (0, 1), (1, 1)], .2)
            heights[a], heights[b] = 0., .4
            with self.assertRaises(ValueError):
                bank.measure(heights, bank.neighbours(heights))

    def test_stale_digest_and_unsafe_input(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / "sample"
            path.write_bytes(b"edited")
            with self.assertRaisesRegex(ValueError, "stale"):
                bank.checked(path, bank.sha(b"original"))
            link = Path(name) / "link"
            link.symlink_to(path)
            with self.assertRaises(OSError):
                bank.checked(link, bank.sha(b"edited"))
            link.unlink()
            link.symlink_to(name)
            with self.assertRaises(OSError):
                bank.checked(link / "sample", bank.sha(b"edited"))

    def test_exclusive_publication(self):
        with tempfile.TemporaryDirectory() as name, bank.directory(Path(name)) as fd:
            files = {k: k.encode() for k in bank.FILES}
            self.assertEqual(bank.publish(fd, files), files)
            with self.assertRaises(ValueError):
                bank.publish(fd, dict.fromkeys(bank.FILES, b"overwrite"))
            self.assertEqual({k: bank.read_at(fd, k) for k in bank.FILES}, files)

    def test_output_symlink_refused_before_writing(self):
        with tempfile.TemporaryDirectory() as name, bank.directory(Path(name)) as fd:
            link = Path(name) / bank.FILES[-1]
            link.symlink_to("missing")
            with self.assertRaises(ValueError):
                bank.publish(fd, dict.fromkeys(bank.FILES, b"payload"))
            self.assertEqual(list(Path(name).iterdir()), [link])

    def test_holes_and_detail_rounding(self):
        points = {(-492, -380): [.125, .15], (-490, -380): [-.125, -.15]}
        floor, streets = bank.encode(points, dict.fromkeys(points))
        self.assertEqual(np.frombuffer(floor, "<i2")[:3].tolist(), [12, -32768, -12])
        self.assertEqual(streets["2"], [None, -4900000, -1200, -3800000])

    def test_route_cycle_and_gap(self):
        root, a, b = (3, 150), (4, 150), (5, 150)
        for old in ({root: None, a: b, b: a}, {root: None, b: root}):
            with self.assertRaises(ValueError):
                bank.parents_for(old, [], set(), old)

    def test_readback_tamper_even_with_rehashed_tree(self):
        route = [(121+i, 74) for i in range(7)]
        route.extend((128+min(i, 21), 74+i) for i in range(131))
        points = dict.fromkeys(route, [1., 1.])
        floor, streets = bank.encode(points, dict(zip(route, [None] + route[:-1])))
        ids = list(map(bank.index, route))
        placement = bank.sha(b"fixture")
        tree = dict(streets=streets, main_stair=ids[0], screened_ids=ids,
                    placement=placement, floor=bank.sha(floor))

        def fixture():
            data = bank.dump(tree)
            release = dict(placement=placement, floor=bank.sha(floor), street_tree=bank.sha(data),
                           grid={}, limitations={}, evidence={t: {"parents": {"max_m": 0}} for t in bank.TIERS})
            files = dict(zip(bank.FILES, [b"fixture", data, floor, bank.dump(release)]))
            files["SHA256SUMS"] = "".join(f"{bank.sha(files[k])}  {k}\n" for k in sorted(files)).encode()
            return files

        with patch.object(bank, "PLACEMENT", placement):
            files = fixture()
            bank.readback(files, points)
            files["floor.i16le"] = b"corrupt"
            with self.assertRaisesRegex(ValueError, "checksums"):
                bank.readback(files, points)
            streets[str(ids[2])][1] += 1
            with self.assertRaisesRegex(ValueError, "street floor"):
                bank.readback(fixture(), points)

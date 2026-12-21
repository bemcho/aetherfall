"""Synthetic tests only. No private inputs or publication."""
from collections import defaultdict
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import classify_city_bank as audit

STONE = "side-stairs/Houses | Travertine"


def floor(y=0, material=STONE):
    return y, y, material, "up"


def decide(pairs):
    samples = []
    for a, b in pairs:
        samples.append(dict(detail=audit.observe(a, 0), distance=audit.observe(b, 0),
                            tier_delta_m=abs(a[0][0]-b[0][0]) if a and b else None))
    return audit.decision(samples, {t: audit.profile(samples, t) for t in audit.TIERS})


class ProbeTests(unittest.TestCase):
    def test_translation_once_and_winding(self):
        doc = dict(nodes=[dict(mesh=0)], materials=[dict(name="Houses | Travertine")],
                   meshes=[dict(primitives=[dict(attributes=dict(POSITION=0), indices=1, material=0)])],
                   accessors=[dict(bufferView=0, type="VEC3", count=3, componentType=5126),
                              dict(bufferView=1, type="SCALAR", count=3, componentType=5123)],
                   bufferViews=[dict(buffer=0), dict(buffer=0, byteOffset=36)])
        data = audit.bank.dump(doc)
        raw = bytes(12)+struct.pack("<I", len(data))+b"JSON"+data+bytes(8)
        raw += struct.pack("<9f3H", 0, 0, 0, 0, 0, 1, 1, 0, 0, 0, 1, 2)
        part = dict(id="side-stairs", translation=[-1, 5, 3], detail=dict(file="x", triangles=1))
        (name, faces), = audit.triangles(raw, part, "detail")
        hits = defaultdict(set)
        audit.cast(np.array([[-.75, 3.25], [-.1, 3.9]]), faces, name, hits)
        self.assertEqual(hits, {(-.75, 3.25): {floor(5)}})
        audit.cast(np.array([[-.75, 3.25]]), faces[:, ::-1], name, hits)
        self.assertIn((5, 5, STONE, "down"), hits[-.75, 3.25])

    def test_vertical_slice_not_face_bounds(self):
        hits = defaultdict(set)
        tri = np.array([[[0., 0, 0], [1, 2, 1], [1, 4, 1]]])
        audit.cast(np.array([[.5, .5], [.5, .6]]), tri, "wall", hits)
        self.assertEqual(hits, {(.5, .5): {(1, 2, "wall", "vertical")}})
        self.assertEqual(audit.observe([floor(), *hits[.5, .5]], 0)["issue"], "vertical contact")

    def test_no_topmost_or_decorative_support(self):
        for name in ("trees/Leaves", "side-stairs/Houses | Brass", "roof/Warm paving"):
            self.assertIsNone(audit.observe([floor(0, name)], 0)["y"])
        self.assertEqual(audit.observe([floor(), floor(5)], 0)["y"], 0)
        self.assertEqual(audit.observe([floor(.31)], 0)["issue"], "unmatched layer")
        self.assertEqual(audit.observe([], 0)["issue"], "no data")

    def test_ambiguous_stone_no_selection(self):
        obs = audit.observe([floor(-.1), floor(.1)], 0)
        self.assertIsNone(obs["y"])
        self.assertEqual(obs["issue"], "ambiguous layer")
        self.assertEqual(obs["candidates"][0]["overhead_m"], .2)

    def test_overhead_boundary(self):
        for y, issue in ((2.2, None), (2.199, "low overhead")):
            self.assertEqual(audit.observe([floor(), (y, y, "roof", "down")], 0)["issue"], issue)

    def test_raw_and_rounded_limits(self):
        self.assertFalse(audit.rise(0, .36)["raw_over"])
        self.assertTrue(audit.rise(-.18, .181)["raw_over"])
        self.assertFalse(audit.rise(-.18, .181)["rounded_over"])
        self.assertTrue(audit.rise(-.184, .186)["rounded_over"])
        self.assertEqual(audit.rise(.004, .366)["rounded_cm"], 37)

    def test_interior_missing_obstructed_or_disagreeing(self):
        ok = ([floor()], [floor()])
        for bad in (([], []), ([floor()], [floor(.121)]),
                    ([floor(), floor(.4, "tree")], [floor()])):
            self.assertEqual(decide([ok, bad, ok])[1], "unresolved")
        self.assertEqual(decide([ok, ok])[1], "supported on recheck")

    def test_paired_rise_and_one_tier_only(self):
        first = ([floor(-.18)], [floor(-.18)])
        self.assertEqual(decide([first, ([floor(.181)], [floor(.181)])])[0], "3d_assets")
        self.assertEqual(decide([first, ([floor(.181)], [floor(.17)])])[1], "unresolved")


class AuditTests(unittest.TestCase):
    def test_directed_coverage(self):
        a, b = audit.bank.index((0, 0)), audit.bank.index((1, 0))
        streets = {str(a): [b, 0, 4000, 0], str(b): [None, 10000, 0, 0]}
        row = dict(child=a, parent=b, east_01mm=0, up_01mm=4000, south_01mm=0,
                   parent_east_01mm=10000, parent_up_01mm=0, parent_south_01mm=0,
                   delta_cm=40, status=audit.STEEP, detail_new_cm=40, distance_new_cm=40)
        with patch.object(audit, "COUNTS", {audit.STEEP: 1}), patch.object(audit, "HOLES", []):
            jobs = audit.membership(streets, {}, [row], {}, [])
            probes = list(audit.probes(*jobs[0][1:]))
            self.assertEqual((len(probes), probes[8]), (17, ((.5, 0), .2)))
            for rows in ([], [row, row], [dict(row, child=b, parent=a)],
                         [dict(row, up_01mm=0)], [dict(row, status=audit.REVIEW)]):
                with self.assertRaises(ValueError):
                    audit.membership(streets, {}, rows, {}, [])
            with self.assertRaises(ValueError):
                audit.membership(streets, {}, [row], streets, [])
            with self.assertRaises(ValueError):
                audit.membership(streets, {}, [row], {}, [a])

    def test_stale_release_pin(self):
        with patch.object(audit.bank, "inputs", return_value=()), \
                patch.object(audit.bank, "build", return_value=({"SHA256SUMS": b"stale"}, {})), \
                patch.object(audit.bank, "readback"):
            with self.assertRaisesRegex(ValueError, "release pin"):
                audit.sources(Path("."))

    def test_exclusive_publication(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp)
            path.chmod(0o755)
            with self.assertRaises(ValueError):
                audit.publish(path, b"x")
            path.chmod(0o700)
            target = path/"classification.json"
            target.symlink_to("missing")
            with self.assertRaises(ValueError):
                audit.publish(path, b"x")
            target.unlink()
            self.assertEqual(audit.publish(path, b"first"), b"first")
            with self.assertRaises(ValueError):
                audit.publish(path, b"second")
            self.assertEqual(target.read_bytes(), b"first")
            self.assertEqual((path/"SHA256SUMS").read_text(),
                             audit.bank.sha(b"first")+"  classification.json\n")


if __name__ == "__main__":
    unittest.main()

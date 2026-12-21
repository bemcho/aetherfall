"""Synthetic inputs only. No private city or route files are consulted."""

import hashlib
from io import BytesIO, StringIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import numpy as np

import check_city_full_release as release
import check_city_walk_grid as grid


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


class WalkGridTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.city = Path(directory.name)
        (self.city / "navigation").mkdir()
        self.routes = self.city / "routes.json"
        self.network = self.city / "network.npz"
        self.candidate = self.city / "candidate.bin"
        self.enterContext(patch.dict(release.PINS))
        self.enterContext(patch.object(grid, "FULL_FLOOR_SHA256", None))
        self.floor = np.full((761, 985), -32768, dtype="<i2")
        self.floor[526:721, 492:499] = 125
        self.floor[526, 495] = 894
        self.floor[720, 495] = 47
        self.floor[:3, :425] = -250
        self.bank = self.floor.copy()
        self.bank[3:] = -32768
        self.height = np.where(self.floor == -32768, np.nan, self.floor / 100)
        self.direction = np.isfinite(self.height).astype("u1")
        self.meta = dict(rows=761, columns=985, origin=[-492, -380], step_m=1)
        self.crossing = dict(
            grid=dict(rows=761, columns=985, origin_east_south=[-492, -380], step_m=1),
            joins=[
                dict(street=0, existing_parent=2, existing_xyz_01mm=[-4920000, -25000, -3800000]),
                dict(street=986, existing_parent=0, existing_xyz_01mm=[-4910000, -25000, -3790000]),
            ],
        )
        self.tree = {"streets": {
            "0": [2, -4920000, -25000, -3800000],
            "986": [0, -4910000, -25000, -3790000],
            "2": [None, -4900000, -25000, -3800000],
        }}
        self.seal()

    def seal(self, certified=True):
        data = BytesIO()
        np.savez(data, height=self.height, direction=self.direction)
        self.network.write_bytes(data.getvalue())
        self.meta["hashes"] = {"network": digest(data.getvalue())}
        grid.FULL_FLOOR_SHA256 = self.meta["hashes"]["network"] if certified else None
        self.pin_metadata()

    def pin_metadata(self):
        def pin(name, raw):
            (self.city / name).write_bytes(raw)
            release.PINS[name] = digest(raw)
            return digest(raw)

        self.routes.write_text(json.dumps(self.meta))
        self.tree["source_routes"] = digest(self.routes.read_bytes())
        self.crossing.update(placement_sha256=release.PINS[release.PLACEMENT],
                             street_tree=pin(release.TREE, json.dumps(self.tree).encode()))
        self.crossing["grid"].update(file="bank-cells.i16le",
                                     sha256=pin(release.GRID, self.bank.tobytes()))
        pin(release.CROSSING, json.dumps(self.crossing).encode())
        self.candidate.write_bytes(self.floor.tobytes())

    def findings(self):
        return "\n".join(grid.audit(self.city, self.routes, self.network, self.candidate))

    def test_exact_signed_grid(self):
        self.assertEqual(self.findings(), "")

    def test_stale_evidence_even_when_json_or_archive_still_readable(self):
        for path in (self.routes, self.network, self.city / release.TREE,
                     self.city / release.CROSSING, self.city / release.GRID):
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "SHA256"):
                self.seal()
                path.write_bytes(path.read_bytes() + b" ")
                self.findings()

    def test_nested_network_hash_required_even_with_correct_flat_hash(self):
        self.meta["network"] = self.meta["hashes"]["network"]
        for hashes in ({"network": "0" * 64}, {}, None):
            with self.subTest(hashes=hashes):
                self.meta["hashes"] = hashes
                self.pin_metadata()
                with self.assertRaisesRegex(ValueError, r"routes\.hashes"):
                    self.findings()

    def test_invalid_join_declarations(self):
        join = self.crossing["joins"][1]
        for key, value in (("street", 0), ("street", "986"), ("street", 99),
                           ("existing_parent", False), ("existing_parent", 0.0),
                           ("existing_parent", 2), ("existing_xyz_01mm", [1, 2]),
                           ("existing_xyz_01mm", [-4910000, -25001, -3790000])):
            with self.subTest(key=key, value=value), patch.dict(join, {key: value}):
                self.pin_metadata()
                with self.assertRaisesRegex(ValueError, rf"crossing.joins\[1\].{key}"):
                    self.findings()

    def test_bool_cannot_match_zero_in_join_or_tree(self):
        join = self.crossing["joins"][0]
        record = self.tree["streets"]["0"]
        record[2] = join["existing_xyz_01mm"][1] = 0
        for obj, key, label in ((join, "street", "street"),
                                (join["existing_xyz_01mm"], 1, "existing_xyz_01mm"),
                                (record, 2, "coordinate"),
                                (self.tree["streets"]["986"], 0, "parent")):
            with self.subTest(label=label):
                obj[key] = False
                self.pin_metadata()
                with self.assertRaisesRegex(ValueError, label):
                    self.findings()
                obj[key] = 0

    def test_cli_preserves_findings_before_missing_join_field(self):
        self.floor[0, 0] = -32768
        del self.crossing["joins"][1]["existing_parent"]
        self.seal(certified=False)
        argv = ["audit", *map(str, (self.city, self.routes, self.network, self.candidate))]
        with (
            patch("sys.argv", argv),
            patch("sys.stderr", new_callable=StringIO) as errors,
            patch("sys.stdout", new_callable=StringIO) as output,
            self.assertRaises(SystemExit) as stopped,
        ):
            grid.main()
        self.assertEqual(stopped.exception.code, 1)
        self.assertIn("geometry schema unverified", output.getvalue())
        for issue in ("missing or stale floor pin", "candidate missing floor",
                      "missing crossing.joins[1].existing_parent"):
            self.assertIn(issue, errors.getvalue())

    def test_missing_origin_and_transposed_dimensions(self):
        del self.meta["origin"]
        self.seal()
        with self.assertRaisesRegex(ValueError, r"missing routes\.origin"):
            self.findings()
        self.crossing["grid"].update(rows=985, columns=761)
        self.seal()
        with self.assertRaisesRegex(ValueError, "rows"):
            self.findings()

    def test_no_fill_or_height_substitution(self):
        self.floor[0, 0] = -32768
        self.floor[3, 0] = -250
        self.floor[600, 493] = 900
        self.seal()
        result = self.findings()
        for issue in ("missing floor", "extra mask", "cm mismatch"):
            self.assertIn(issue, result)

    def test_sparse_bank_is_not_floor_proof(self):
        self.seal(certified=False)
        self.candidate.write_bytes(self.bank.tobytes())
        result = self.findings()
        self.assertIn("not a verified full floor", result)
        self.assertIn("missing floor", result)

    def test_missing_join_and_bank_count(self):
        self.crossing["joins"].pop()
        self.seal()
        with self.assertRaisesRegex(ValueError, "both distinct"):
            self.findings()
        self.bank[0, 0] = -32768
        self.seal()
        with self.assertRaisesRegex(ValueError, "1275"):
            self.findings()

    def test_retained_and_both_joins(self):
        self.bank[0, 0] = -249
        self.bank[1, 1] = -32768
        self.bank[3, 0] = -250
        self.tree["streets"]["2"][2] += 100
        self.seal()
        result = self.findings()
        self.assertIn("join 0 bank cm mismatch", result)
        self.assertIn("join 986 missing bank", result)
        self.assertIn("retained 2 floor cm mismatch", result)
        self.tree["streets"]["2"][1] += 1
        self.seal()
        with self.assertRaisesRegex(ValueError, "coordinate"):
            self.findings()

    def test_mask_and_stair_edges(self):
        self.height[600, 498] = np.nan
        self.seal()
        with self.assertRaisesRegex(ValueError, "direction"):
            self.findings()
        self.direction[600, 498] = 0
        self.height[526, 495] = 9
        self.seal()
        result = self.findings()
        self.assertIn("stair missing floor", result)
        self.assertIn("stair cm mismatch", result)


if __name__ == "__main__":
    unittest.main()

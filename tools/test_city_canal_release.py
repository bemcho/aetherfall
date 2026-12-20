"""Portable byte fixtures for the offline canal substitution contract."""

import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import check_city_canal_release as canal


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    raw = data if isinstance(data, bytes) else json.dumps(data).encode()
    path.write_bytes(raw)
    return hashlib.sha256(raw).hexdigest()


class CanalRelease(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.city = Path(temp.name) / "city"
        self.path = Path(temp.name) / "study" / "assembly.json"
        self.data = {"detail": {}, "distance": {}, "replace": sorted(canal.OLD)}
        parts = []
        pins = {}
        for name in sorted(canal.OLD | {"house"}):
            part = {"id": name, "translation": [1, 2, 3]}
            for tier in ("detail", "distance"):
                file = f"../modules/{tier}/{name}.glb"
                raw = file.encode()
                sha = write(self.city / "threshold" / file, raw)
                part[tier] = {"file": file, "bytes": len(raw), "sha256": sha}
                if name == "house":
                    self.data[tier][name] = dict(part[tier], translation=[1, 2, 3])
            parts.append(part)
        placement = write(self.city / canal.PLACEMENT, {"parts": parts})
        register = write(
            self.city / canal.REGISTER,
            {"core": {canal.PLACEMENT: placement}, "parts": parts},
        )
        self.data["parent_sha256"] = register
        for tier in ("detail", "distance"):
            for name in ("water", "island", "rc-70-quays"):
                file = f"{tier}-{name}.glb"
                sha = write(self.path.parent / file, file.encode())
                row = {"file": file, "sha256": sha, "translation": [0, 0, 0]}
                if tier == "detail":
                    pins[name] = sha
                target = self.data if (tier, name) == ("detail", "water") else self.data[tier]
                target[name] = row
        self.enterContext(
            patch.multiple(canal, PLACEMENT_SHA=placement, REGISTER_SHA=register, DETAIL=pins)
        )

    def run_check(self, expected, raw=None):
        write(self.path, self.data if raw is None else raw)
        with patch("sys.argv", ["check", str(self.city), str(self.path)]):
            with patch("sys.stdout", new_callable=io.StringIO) as output:
                status = canal.main()
        report = output.getvalue()
        self.assertEqual(status, int(expected != "COMPATIBLE"), report)
        self.assertIn(expected, report)
        return report

    def test_complete_replacement(self):
        report = self.run_check("COMPATIBLE")
        self.assertIn("actual sha256=" + canal.DETAIL["water"], report)

    def test_wrong_parent_and_missing_distance(self):
        self.data["parent_sha256"] = canal.RESERVOIR_SHA
        del self.data["distance"]
        report = self.run_check("west reservoir")
        self.assertIn("parent must be pinned register", report)
        self.assertIn("missing or invalid distance tier", report)

    def test_frozen_pins(self):
        for file in (canal.REGISTER, canal.PLACEMENT):
            path = self.city / file
            raw = path.read_bytes()
            path.write_bytes(raw + b" ")
            self.run_check("pin mismatch")
            path.write_bytes(raw)

    def test_frozen_bytes(self):
        (self.city / "modules/detail/house.glb").write_bytes(b"changed")
        self.run_check("frozen detail house")

    def test_retained_originals_and_duplicate_water(self):
        for name in ("rc-22-canal-and-falls", "rc-70-bridge-section", "water"):
            self.data["detail"][name] = self.data["water"]
            self.run_check("duplicate geometry")
            del self.data["detail"][name]

    def test_duplicate_replacement_bytes(self):
        self.data["distance"]["water"] = self.data["water"]
        self.run_check("duplicate geometry")

    def test_reused_old_island_under_new_name(self):
        row = self.data["distance"]["island"]
        raw = (self.city / "modules/detail/island.glb").read_bytes()
        row["sha256"] = write(self.path.parent / row["file"], raw)
        self.run_check("repeats detail island")

    def test_wrong_replace_list(self):
        self.data["replace"].append("island")
        self.run_check("replace must list exactly")

    def test_actual_water_and_review_pin(self):
        water = self.data["water"]
        actual = write(self.path.parent / water["file"], b"tampered")
        self.assertIn(actual, self.run_check("declared digest mismatch"))
        water["sha256"] = actual
        self.run_check("detail water expected")

    def test_missing_quays_and_distance_water(self):
        del self.data["detail"]["rc-70-quays"]
        del self.data["distance"]["water"]
        report = self.run_check("missing detail rc-70-quays")
        self.assertIn("missing distance water", report)

    def test_changed_inherited_part_and_translation(self):
        self.data["detail"]["house"]["sha256"] = "0" * 64
        self.data["distance"]["house"]["translation"] = [0, 0, 0]
        self.assertIn("distance moved", self.run_check("changed 1 inherited"))

    def test_invalid_or_duplicate_json(self):
        for raw in (b"{", b'{"detail": {}, "detail": {}}', b"null", b"NaN"):
            self.run_check("invalid input", raw)

    def test_missing_or_unsafe_water(self):
        self.data["water"]["file"] = "gone.glb"
        self.run_check("missing, empty or unsafe")
        self.data["water"]["file"] = "../outside.glb"
        self.run_check("unsafe replacement file")

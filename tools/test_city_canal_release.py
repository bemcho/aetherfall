"""Portable byte fixtures for the offline canal substitution contract."""

import hashlib
import io
import json
import struct
import tempfile
import unittest
from itertools import count
from pathlib import Path
from unittest.mock import patch

import check_city_canal_release as canal


def triangle(width):
    binary = struct.pack("<9f3B", 0, 0, 0, width, 0, 0, 0, 1, 0, 0, 1, 2)
    document = {
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "buffers": [{"byteLength": len(binary)}],
        "bufferViews": [
            {"buffer": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 3},
        ],
        "accessors": [
            {
                "bufferView": 0,
                "componentType": 5126,
                "type": "VEC3",
                "count": 3,
                "min": [0, 0, 0],
                "max": [width, 1, 0],
            },
            {"bufferView": 1, "componentType": 5121, "type": "SCALAR", "count": 3},
        ],
    }
    return document, binary


def strided_triangle():
    doc, packed = triangle(20)
    padding = struct.pack("<f", float("nan"))
    binary = bytearray(padding * 2)
    for offset in range(0, 36, 12):
        binary.extend(packed[offset : offset + 12])
        binary.extend(padding)
    positions, indices = doc["bufferViews"]
    positions.update(byteOffset=4, byteLength=len(binary) - 4, byteStride=16)
    doc["accessors"][0]["byteOffset"] = 4
    indices["byteOffset"] = len(binary)
    binary.extend(packed[36:])
    doc["buffers"][0]["byteLength"] = len(binary)
    return doc, binary


def glb(document, binary):
    data = document if isinstance(document, bytes) else json.dumps(document).encode()
    data += b" " * (-len(data) % 4)
    binary += b"\0" * (-len(binary) % 4)
    length = 28 + len(data) + len(binary)
    header = struct.pack("<4sIII4s", b"glTF", 2, length, len(data), b"JSON")
    return header + data + struct.pack("<I4s", len(binary), b"BIN\0") + binary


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
        widths = count(1)
        for name in sorted(canal.OLD | {"house"}):
            part = {"id": name, "translation": [1, 2, 3]}
            for tier in ("detail", "distance"):
                file = f"../modules/{tier}/{name}.glb"
                raw = glb(*triangle(next(widths)))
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
                sha = write(self.path.parent / file, glb(*triangle(next(widths))))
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

    def reject_distance(self, raw, name="water"):
        row = self.data["distance"][name]
        row["sha256"] = write(self.path.parent / row["file"], raw)
        report = self.run_check(f"distance {name} invalid GLB")
        self.assertNotIn("declared digest mismatch", report)
        return report

    def test_nonfinite_positions_with_matching_digest(self):
        for axis, value in enumerate((float("nan"), float("inf"), float("-inf"))):
            with self.subTest(axis=axis, value=value):
                doc, binary = strided_triangle()
                # Last vertex, after both offsets and two strides.
                struct.pack_into("<f", binary, 4 + 4 + 2 * 16 + axis * 4, value)
                report = self.reject_distance(glb(doc, binary))
                self.assertIn("nonfinite POSITION vertex 2", report)

    def test_strided_positions_ignore_nonfinite_padding(self):
        row = self.data["distance"]["water"]
        row["sha256"] = write(self.path.parent / row["file"], glb(*strided_triangle()))
        self.run_check("COMPATIBLE")

    def test_renamed_text_with_matching_digest(self):
        for name in canal.DETAIL:
            with self.subTest(name=name):
                self.reject_distance(b"plain text disguised as a distance mesh", name)

    def test_truncated_distance_glb(self):
        raw = glb(*triangle(20))
        for end in (4, 19, 27, -8, -1):
            with self.subTest(end=end):
                self.reject_distance(raw[:end])

    def test_malformed_distance_chunks(self):
        doc, binary = triangle(20)
        raw = glb(doc, binary)
        bin_header = 20 + struct.unpack_from("<I", raw, 12)[0]
        for offset, value in (
            (0, b"junk"),
            (4, 1),
            (8, len(raw) + 4),
            (12, 3),
            (12, len(raw)),
            (16, b"BIN\0"),
            (bin_header, 36),
            (bin_header, 44),
            (bin_header + 4, b"JSON"),
        ):
            with self.subTest(offset=offset, value=value):
                field = value if isinstance(value, bytes) else struct.pack("<I", value)
                self.reject_distance(raw[:offset] + field + raw[offset + 4 :])
        self.reject_distance(glb(b"{", binary))
        self.reject_distance(glb(doc, b""))
        self.reject_distance(glb(doc, binary[:-1] + b"\x03"))

    def test_missing_or_unbounded_distance_geometry(self):
        for field, key, value in (
            ("asset", "version", "1.0"),
            ("root", "meshes", []),
            ("mesh", "primitives", []),
            ("primitive", "attributes", {}),
            ("attributes", "POSITION", False),
            ("attributes", "POSITION", -1),
            ("attributes", "POSITION", 2),
            ("primitive", "indices", True),
            ("indices", "count", 4),
            ("position", "bufferView", -1),
            ("position", "componentType", 5123),
            ("position", "count", 0),
            ("position", "count", 4),
            ("position", "byteOffset", 4),
            ("view", "byteStride", 16),
            ("view", "buffer", False),
            ("view", "byteLength", 40),
            ("view", "byteOffset", -1),
            ("buffer", "uri", "external.bin"),
            ("buffer", "byteLength", 38),
            ("buffer", "byteLength", 41),
        ):
            with self.subTest(field=field, key=key, value=value):
                doc, binary = triangle(20)
                mesh = doc["meshes"][0]
                primitive = mesh["primitives"][0]
                fields = {
                    "root": doc,
                    "asset": doc["asset"],
                    "mesh": mesh,
                    "primitive": primitive,
                    "attributes": primitive["attributes"],
                    "position": doc["accessors"][0],
                    "indices": doc["accessors"][1],
                    "view": doc["bufferViews"][0],
                    "buffer": doc["buffers"][0],
                }
                fields[field][key] = value
                self.reject_distance(glb(doc, binary))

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


class VersionedCanal(unittest.TestCase):
    def test_explicit_rc09_requires_full_city_and_no_proposal(self):
        args = ["check", "city", "--version", "2c4e6706"]
        with patch("sys.stdout", io.StringIO()), patch.object(canal.full, "check_rc09") as check:
            with patch("sys.argv", args):
                self.assertEqual(canal.main(), 0)
                check.assert_called_once_with(Path("city"))
                check.side_effect = ValueError("incomplete")
                self.assertEqual(canal.main(), 1)
            with patch("sys.argv", ["check", "city", "assembly.json", *args[2:]]):
                self.assertEqual(canal.main(), 1)
            self.assertEqual(check.call_count, 2)

    def test_each_ktx2_release_checks_its_own_version_and_no_proposal(self):
        for name, version in (("2c4e6706-r6-ktx2", canal.full.R6_KTX2),
                              ("2c4e6706-r7-ktx2", canal.full.R7_KTX2),
                              ("2c4e6706-r8-ktx2", canal.full.R8_KTX2),
                              ("2c4e6706-r8e1-ktx2", canal.full.R8E1_KTX2),
                              ("2c4e6706-r9-ktx2", canal.full.R9_KTX2),
                              ("2c4e6706-r10-ktx2", canal.full.R10_KTX2),
                              ("2c4e6706-r11-ktx2", canal.full.R11_KTX2),
                              ("2c4e6706-r12-ktx2", canal.full.R12_KTX2),
                              ("2c4e6706-r13-ktx2", canal.full.R13_KTX2),
                              ("2c4e6706-r14-ktx2", canal.full.R14_KTX2),
                              ("2c4e6706-r15-ktx2", canal.full.R15_KTX2),
                              ("2c4e6706-r16-ktx2", canal.full.R16_KTX2),
                              ("2c4e6706-r18-ktx2", canal.full.R18_KTX2),
                              ("2c4e6706-r19-ktx2", canal.full.R19_KTX2),
                              ("2c4e6706-r20-ktx2", canal.full.R20_KTX2),
                              ("2c4e6706-r21-ktx2", canal.full.R21_KTX2),
                              ("2c4e6706-r22-ktx2", canal.full.R22_KTX2),
                              ("2c4e6706-r23-ktx2", canal.full.R23_KTX2),
                              ("2c4e6706-r24-ktx2", canal.full.R24_KTX2),
                              ("2c4e6706-r25-ktx2", canal.full.R25_KTX2),
                              ("2c4e6706-r26-ktx2", canal.full.R26_KTX2),
                              ("2c4e6706-r27-ktx2", canal.full.R27_KTX2),
                              ("2c4e6706-r28-ktx2", canal.full.R28_KTX2)):
            args = ["check", "city", "--version", name]
            with self.subTest(version=name), patch("sys.stdout", io.StringIO()) as out, \
                    patch.object(canal.full, "check_rc09") as check:
                with patch("sys.argv", args):
                    self.assertEqual(canal.main(), 0)
                    check.assert_called_once_with(Path("city"), version=version)
                    self.assertIn(name, out.getvalue())
                with patch("sys.argv", ["check", "city", "assembly.json", *args[2:]]):
                    self.assertEqual(canal.main(), 1)
                self.assertEqual(check.call_count, 1)

    def test_the_help_names_the_release_the_game_reads(self):
        self.assertIn(f"{canal.full.INSTALLED.name} CITY_DIR for the compressed release the game reads",
                      " ".join(canal.__doc__.split()))

    def test_r17_has_no_version_of_its_own_for_its_city_is_r16s(self):
        with patch("sys.argv", ["check", "city", "--version", "2c4e6706-r17-ktx2"]), \
                patch("sys.stderr", io.StringIO()) as said, \
                patch.object(canal.full, "check_rc09") as check:
            with self.assertRaises(SystemExit) as refused:
                canal.main()
        self.assertEqual(refused.exception.code, 2)
        self.assertIn("invalid choice", said.getvalue())
        check.assert_not_called()

    def test_the_r8_draft_is_checked_by_its_own_bytes_and_approves_nothing(self):
        args = ["check", "city", "--version", canal.full.DRAFT]
        with patch("sys.stdout", io.StringIO()) as out, \
                patch.object(canal.full, "draft_version") as draft, \
                patch.object(canal.full, "check_rc09") as check:
            with patch("sys.argv", args):
                self.assertEqual(canal.main(), 0)
                draft.assert_called_once_with(Path("city"))
                check.assert_called_once_with(Path("city"), version=draft.return_value)
            self.assertIn("2c4e6706-r8-draft offline canal form OK: draft, not pinned, "
                          "no approval.", out.getvalue())
            self.assertNotIn("integrity", out.getvalue())
            with patch("sys.argv", ["check", "city", "assembly.json", *args[2:]]):
                self.assertEqual(canal.main(), 1)
            self.assertEqual(check.call_count, 1)

    def test_the_retired_releases_and_png_sources_are_not_versions(self):
        for retired in ("2c4e6706-r2", "2c4e6706-r4", "2c4e6706-r4a", "2c4e6706-r4c",
                        "2c4e6706-r5a", "2c4e6706-r5a-ktx2", "2c4e6706-r6"):
            with self.subTest(retired=retired), \
                    patch("sys.argv", ["check", "city", "--version", retired]), \
                    patch("sys.stderr", io.StringIO()), \
                    patch.object(canal.full, "check_rc09") as check, \
                    self.assertRaises(SystemExit) as refused:
                canal.main()
            self.assertEqual(refused.exception.code, 2)
            check.assert_not_called()

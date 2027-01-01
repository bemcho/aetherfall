"""Portable full-size inventory with tiny synthetic GLBs and local test pins."""

from functools import partial
import hashlib
import io
import itertools
import json
import math
import os
from pathlib import Path
import re
import struct
import tempfile
from types import MappingProxyType
from typing import NamedTuple
import unittest
from unittest.mock import patch

import check_city_full_release as release


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def model(images, extent=1, transform=False, triangles=1):
    node = {"mesh": 0}
    if transform:
        node["translation"] = [1, 0, 0]
    doc = {
        "asset": {"version": "2.0"},
        "nodes": [node],
        "buffers": [{"byteLength": 4}],
        "images": images,
        "bufferViews": [{"buffer": 0, "byteLength": 4}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "accessors": [{"min": [0] * 3, "max": [extent] * 3}, {"count": 3 * triangles}],
    }
    raw = json.dumps(doc).encode()
    raw += b" " * (-len(raw) % 4)
    header = struct.pack("<4sIII4s", b"glTF", 2, 32 + len(raw), len(raw), b"JSON")
    return header + raw + struct.pack("<I4s", 4, b"BIN\0") + b"test"


def write(folder, name, value):
    raw = value if isinstance(value, bytes) else json.dumps(value).encode()
    path = folder / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(raw)
    return {"file": name, "bytes": len(raw), "sha256": digest(raw)}


class ExternalImageWarnings(unittest.TestCase):
    def test_warns_only_for_external_images_without_a_material_binding(self):
        doc = {
            "images": [{"uri": "../maps/paving.png"}, {"uri": "../maps/unused.png"},
                       {"bufferView": 0}, {"uri": "../maps/basalt.png"}],
            "textures": [{"source": 1}, {"source": 3}, {"source": 0}, {"source": 2}],
            "materials": [{"normalTexture": {"index": 1},
                           "pbrMetallicRoughness": {"baseColorTexture": {"index": 2}}}],
        }
        with patch("sys.stderr", new_callable=io.StringIO) as errors:
            release.warn_unbound_images(doc, "modules/detail/test.glb")
        self.assertEqual(errors.getvalue().splitlines(), [
            "warning: modules/detail/test.glb image 1 ../maps/unused.png has no material binding"
        ])


class FullRelease(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.city = Path(temp.name).resolve() / "city"
        self.pins = {}
        self.enterContext(patch.object(release, "PINS", self.pins))
        self.collision = {
            "auto_generate_from_render_mesh": False,
            "verified_in_engine": False,
            "exclude_collision_navigation_and_picking": list(release.EXCLUSIONS),
            "quays_excluded_material_indices": list(range(9, 17)),
            "quays_candidate_floor_material_indices": [8],
        }
        common = {"collision": self.collision, "retired": release.RETIRED}
        self.register = dict(common, parts=[])
        self.assembly = dict(common, units=release.UNITS, allow_lod_switch=False,
                             detail={}, distance={})
        self.review = dict(common, units=release.UNITS, allow_lod_switch=False,
                           status="Offline review only", install=False, activate_walkers=False)
        maps = {}
        for i in range(37):
            key = f"map-{i}.png"
            maps[key] = write(self.city / "modules", "maps/" + key, key.encode())
        self.review["maps"] = write(self.city, release.MAPS, maps)
        self.register["maps_sha256"] = self.review["maps"]["sha256"]
        self.images = [{"uri": "../maps/" + key} for key in maps]
        self.images.append({"bufferView": 0, "mimeType": "image/png"})
        ids = ["rc-70-quays", "understory", *(f"part-{i}" for i in range(189))]
        for i, key in enumerate(ids):
            row = {"id": key, "translation": [1, 1, 1]}
            for tier, extent in (("detail", 1), ("distance", 2)):
                images = self.images if i == 0 and tier == "detail" else []
                name = f"modules/{tier}/{key}.glb"
                record = write(self.city, name, model(images, extent))
                record["triangles"] = 1
                row[tier] = dict(record, file="../" + name)
                entry = dict(record, file="city/" + name, translation=[1, 1, 1],
                             bounds={"min": [1] * 3, "max": [1 + extent] * 3},
                             external=[], embedded=[])
                if images:
                    entry["external"] = [
                        {"image": j, "uri": image["uri"],
                         "map": "city/modules/" + image["uri"][3:]}
                        for j, image in enumerate(images[:-1])
                    ]
                    entry["embedded"] = [{"image": 37, "mime": "image/png",
                                          "bytes": 4, "sha256": digest(b"test")}]
                if tier == "detail":
                    row["bounds"] = entry["bounds"]
                else:
                    entry["paired_detail_sha256"] = row["detail"]["sha256"]
                self.assembly[tier][key] = entry
            self.register["parts"].append(row)
        self.first = self.assembly["detail"]["rc-70-quays"]
        self.flow = self.pin(release.FLOW, model([]))
        asset = dict(self.flow, file="flow.glb", translation=[0] * 3,
                     triangles=1, external=[], embedded=[])
        self.assembly["water"] = dict(asset, file="city/" + release.FLOW)
        self.water = dict(asset=asset, instances=1, collision=False, navigation=False,
                          picking=False, runtime_shader_verified=False)

    def pin(self, name, value):
        folder = self.city.parent if name == release.ASSEMBLY else self.city
        record = write(folder, name, value)
        self.pins[name] = record["sha256"]
        return record

    def seal(self, tree_data=None, route=None, cells=b"00"):
        water = write(self.city, release.WATER, self.water)
        self.review["water"] = [self.flow, water, write(self.city, release.CHECKPOINTS, {})]
        self.register["water_sha256"] = water["sha256"]
        placement = self.pin(release.PLACEMENT, {"parts": self.register["parts"]})
        self.register["placement_sha256"] = placement["sha256"]
        self.review["placement"] = placement
        self.review["register"] = self.pin(release.REGISTER, self.register)
        if tree_data is None:
            tree_data = {"placement": "older"}
        tree = self.pin(release.TREE, {"placement": placement["sha256"], **tree_data})
        grid = self.pin(release.GRID, cells)
        if route is None:
            route = {"grid": {"rows": 1, "columns": 1}}
        crossing = self.pin(release.CROSSING, dict(
            route, placement_sha256=placement["sha256"], street_tree=tree["sha256"],
            grid=dict(route["grid"], file="bank-cells.i16le", sha256=grid["sha256"])))
        self.review["navigation"] = [tree, grid, crossing]
        self.pin(release.ASSEMBLY, self.assembly)
        self.pin(release.REVIEW, self.review)
        self.lines = [
            f"{digest(path.read_bytes())}  {path.relative_to(self.city).as_posix()}\n".encode()
            for path in sorted(self.city.rglob("*"), reverse=True)
            if not path.is_symlink() and path.is_file() and path != self.city / release.SUMS
        ]
        self.pin(release.SUMS, b"".join(self.lines))

    def reject(self, reason):
        self.seal()
        with self.assertRaisesRegex(ValueError, reason):
            release.check(self.city)

    def rc09_stage(self):
        rows = self.register["parts"]
        rows[-1]["id"] = "island"
        for tier, extent in (("detail", 1), ("distance", 2)):
            (self.city / f"modules/{tier}/part-188.glb").unlink()
            name = f"modules/{tier}/island.glb"
            record = write(self.city, name, model(self.images, extent))
            rows[-1][tier] = dict(record, file="../" + name, triangles=1)
        flow = self.pin(release.FLOW, model([], triangles=134984))
        self.water["asset"].update(sha256=flow["sha256"], bytes=flow["bytes"], triangles=134984)
        self.water["sheets"] = {"RC22 | West": {}, "RC22 | East": {}}
        self.register["placement_sha256"] = self.pin(release.PLACEMENT, {"parts": rows})["sha256"]
        self.register["water_sha256"] = self.pin(release.WATER, self.water)["sha256"]
        self.pin(release.CHECKPOINTS, {})
        self.pin("heights.bin", b"floor")
        self.pins[release.MAPS] = self.register["maps_sha256"]
        register = write(self.city, release.RC_REGISTER, self.register)
        readme = write(self.city, release.RC_README, b"2a")
        partial = {f.relative_to(self.city).as_posix(): digest(f.read_bytes())
                   for f in self.city.rglob("*") if f.is_file()}
        self.assertEqual(len(partial), 427)
        write(self.city, release.SUMS, release.checksum_bytes(partial))
        bounds = {row["id"]: {"min": [1]*3, "max": [3]*3} for row in rows}
        canal = {row["id"]: row["detail"]["sha256"] for row in (rows[0], rows[-1])}
        self.enterContext(patch.multiple(release, RC09=self.pins, RC_CANAL=canal,
            RC_REGISTER_PIN=register["sha256"], RC_REGISTER_SIZE=register["bytes"],
            RC_README_PIN=readme["sha256"], RC_TABLE=digest(b"table"),
            DISTANCE_BOUNDS=digest(json.dumps(bounds, sort_keys=True).encode())))

    def test_rc09_stage_and_complete(self):
        self.rc09_stage()
        with self.assertRaisesRegex(ValueError, "incomplete"):
            release.check_rc09(self.city)
        with self.assertRaisesRegex(ValueError, "stale table"):
            release.check_rc09(self.city, candidate=b"old")
        predicted = release.check_rc09(self.city, candidate=b"table")
        write(self.city, release.TABLE, b"table")
        with self.assertRaisesRegex(ValueError, "SHA256"):
            release.check_rc09(self.city)
        (self.city / release.SUMS).unlink()
        pins = {f.relative_to(self.city).as_posix(): digest(f.read_bytes())
                for f in self.city.rglob("*") if f.is_file()}
        sums = release.checksum_bytes(pins)
        write(self.city, release.SUMS, sums)
        self.assertEqual(predicted, release.check_rc09(self.city))
        write(self.city, release.SUMS, sums + sums.splitlines(keepends=True)[0])
        with self.assertRaisesRegex(ValueError, "SHA256"):
            release.check_rc09(self.city)

    def test_rc09_mixed_missing_and_unsafe(self):
        self.rc09_stage()
        rows = list(reversed(self.register["parts"]))
        with self.assertRaisesRegex(ValueError, "mixed register"):
            release.rc_register(json.dumps(self.register).encode(), rows)
        with self.assertRaisesRegex(ValueError, "duplicate"):
            release.rc_register(b'{"parts":[],"parts":[]}', rows)
        with self.assertRaises(json.JSONDecodeError):
            release.rc_register(b'{', rows)
        write(self.city, release.RC_REGISTER, dict(self.register, parts=rows))
        with self.assertRaisesRegex(ValueError, "SHA256"):
            release.check_rc09(self.city, candidate=b"table")
        path = self.city / "modules/distance/island.glb"
        path.unlink()
        with self.assertRaises(KeyError):
            release.check_rc09(self.city, candidate=b"table")
        path.symlink_to(self.city / "modules/detail/island.glb")
        with self.assertRaisesRegex(ValueError, "symlink"):
            release.check_rc09(self.city, candidate=b"table")

    def test_rc09_stale_payloads_and_navigation(self):
        self.rc09_stage()
        for key in ("heights.bin", release.FLOW, "modules/maps/map-1.png",
                    "modules/detail/island.glb", "modules/distance/rc-70-quays.glb"):
            path = self.city / key
            original = path.read_bytes()
            path.write_bytes(b"X" + original[1:])
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "SHA256"):
                release.check_rc09(self.city, candidate=b"table")
            path.write_bytes(original)
        write(self.city, release.CROSSING, {})
        with self.assertRaisesRegex(ValueError, "unexpected"):
            release.check_rc09(self.city, candidate=b"table")

    def test_rc09_water_exclusions_even_with_updated_metadata_digest(self):
        self.rc09_stage()
        for key, value in (("instances", 2), ("collision", True), ("picking", True),
                           ("navigation", True), ("sheets", {})):
            self.pin(release.WATER, {**self.water, key: value})
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "water|sheets"):
                release.rc_payloads(release.rc_files(self.city))

    def test_rc09_retired_or_duplicate_pair(self):
        self.rc09_stage()
        rows = self.register["parts"]
        for name in ("rc-11-west-plaza-wall", "flow", rows[0]["id"]):
            rows[1]["id"] = name
            self.pin(release.PLACEMENT, {"parts": rows})
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "inventory"):
                release.rc_payloads(release.rc_files(self.city))

    def test_rc09_model_transform_and_map_escape(self):
        row = dict(detail=dict(file="part", triangles=1), translation=[0]*3,
                   bounds={"min": [0]*3, "max": [1]*3})
        for raw in (model([], transform=True), model([{"uri": "../maps/../bad.png"}]),
                    model([], extent=2)):
            with self.assertRaises(ValueError):
                release.rc_model(raw, row, "detail", set(), release.mesh_boxes)

    def test_complete_distinct_tier_bounds(self):
        self.seal()
        self.assertEqual(len(self.lines), 429)
        release.check(self.city)

    def stairs(self):
        self.streets = {
            "1": [None, 0, 0, -10000],
            "2": [1, -10000, 3600, -10000],
            "3": [2, -10000, 0, 0],
            "4": [1, 10000, -3600, -10000],
            "5": [4, 10000, 0, 0],
        }
        self.tree = dict(main_stair=1, streets=self.streets)
        self.joins = [dict(street=i, existing_parent=self.streets[str(i)][0],
                           existing_xyz_01mm=self.streets[str(i)][1:]) for i in (3, 5)]
        self.route = dict(joins=self.joins, stations=[[-10000, 0, 0, 0], [0, -3600, 0, 1],
                                                     [10000, 0, 0, 0]],
                          grid=dict(rows=2, columns=3, origin_east_south=[-1, -1],
                                    step_m=1, missing=-32768))
        self.cells = [-32768] * 3 + [0, -36, 0]

    def seal_stairs(self):
        self.seal(self.tree, self.route, struct.pack(f"<{len(self.cells)}h", *self.cells))

    def test_stair_cli(self):
        self.stairs()
        self.seal_stairs()
        with patch("sys.argv", ["check", str(self.city), "--require-stair-access"]), \
                patch("sys.stdout", new_callable=io.StringIO) as output:
            self.assertEqual(release.main(), 0)
            self.assertEqual(output.getvalue().count("reaches main_stair"), 2)
            self.assertIn("No gameplay approval", output.getvalue())

    def test_west_access_in_either_crossing_order(self):
        for reverse in (False, True):
            for west, east in ((True, True), (True, False), (False, True), (False, False)):
                with self.subTest(reverse=reverse, west=west, east=east):
                    self.stairs()
                    if not west:
                        self.streets["2"][0] = 3
                    if not east:
                        self.streets["4"][0] = 99
                    if reverse:
                        self.joins.reverse()
                        self.route["stations"].reverse()
                    self.seal_stairs()
                    if west or east:
                        release.check(self.city, require_stair_access=True)
                    if west:
                        report = release.check(self.city, require_west_stair_access=True)
                    else:
                        with self.assertRaises(ValueError) as failure:
                            release.check(self.city, require_west_stair_access=True)
                        report = str(failure.exception)
                    self.assertIn("street 3 (west): " + ("reaches main_stair" if west else "cycle"),
                                  report)
                    self.assertIn("street 5: " + ("reaches main_stair" if east else "orphan"),
                                  report)

    def test_west_cli_rejects_east_only_even_with_either_bank_flag(self):
        self.stairs()
        self.streets["2"][0] = 99
        self.seal_stairs()
        for flags in ([], ["--require-stair-access"]):
            argv = ["check", str(self.city), "--require-west-stair-access", *flags]
            with patch("sys.argv", argv), patch("sys.stderr", new_callable=io.StringIO) as error:
                self.assertEqual(release.main(), 1)
                self.assertIn("street 3 (west): orphan", error.getvalue())

    def test_equal_east_is_ambiguous_only_in_west_mode(self):
        self.stairs()
        self.streets["5"] = [3, -10000, 0, 10000]
        self.joins[1].update(existing_parent=3, existing_xyz_01mm=self.streets["5"][1:])
        self.route["stations"] = [[-10000, 0, 0, 0], [-10000, 0, 10000, 0]]
        self.route["grid"]["rows"] = 3
        self.cells.extend([0, -32768, -32768])
        self.seal_stairs()
        release.check(self.city, require_stair_access=True)
        with self.assertRaisesRegex(ValueError, "ambiguous west"):
            release.check(self.city, require_west_stair_access=True)

    def test_west_requires_both_ordered_joins(self):
        self.stairs()
        self.joins[1]["existing_parent"] = 99
        self.seal_stairs()
        with self.assertRaisesRegex(ValueError, "reaches main_stair.*join parent mismatch"):
            release.check(self.city, require_west_stair_access=True)

    def test_stale_tree_is_opt_in(self):
        self.stairs()
        self.tree["placement"] = "older"
        self.seal_stairs()
        release.check(self.city)
        with self.assertRaisesRegex(ValueError, "stale tree"):
            release.check(self.city, require_stair_access=True)
        with self.assertRaisesRegex(ValueError, "stale tree"):
            release.check(self.city, require_west_stair_access=True)
        (self.city / release.SUMS).write_bytes(b"bad")
        with self.assertRaisesRegex(ValueError, "SHA256"):
            release.check(self.city, require_stair_access=True)
        with self.assertRaisesRegex(ValueError, "SHA256"):
            release.check(self.city, require_west_stair_access=True)

    def test_each_approach_independently(self):
        for reason, row in [
            ("cycle", [3, -10000, 3600, -10000]),
            ("orphan", [99, -10000, 3600, -10000]),
            ("wrong root", [None, -10000, 3600, -10000]),
            ("cardinal", [1, -10000, 0, -20000]),
            ("cardinal", [1, 0, 0, -10000]),
            ("36 cm", [1, -10000, 3651, -10000]),
        ]:
            with self.subTest(row=row):
                self.stairs()
                self.streets["2"] = row
                self.seal_stairs()
                report = release.check(self.city, require_stair_access=True)
                self.assertRegex(report, f"bank 0 .*{reason}.*bank 1 .*reaches main_stair")
                # The root is near the crossing but neither parent chain reaches it.
                self.streets["4"][0] = 99
                self.seal_stairs()
                with self.assertRaisesRegex(ValueError, f"bank 0 .*{reason}.*bank 1 .*orphan"):
                    release.check(self.city, require_stair_access=True)

    def test_only_first_bank_reaches_stair(self):
        self.stairs()
        self.streets["4"][0] = 5
        self.streets["2"][2] = 3649
        self.seal_stairs()
        report = release.check(self.city, require_stair_access=True)
        self.assertRegex(report, "bank 0 .*reaches main_stair.*bank 1 .*cycle")

    def test_both_joins_required(self):
        for reason, change in [
            ("distinct", dict(street=5)),
            ("orphan", dict(street=99)),
            ("parent mismatch", dict(existing_parent=4)),
            ("coordinates", dict(existing_xyz_01mm=[-10000, 1, 0])),
        ]:
            with self.subTest(change=change):
                self.stairs()
                self.joins[0].update(change)
                self.seal_stairs()
                with self.assertRaisesRegex(ValueError, reason):
                    release.check(self.city, require_stair_access=True)
        self.stairs()
        self.joins.reverse()
        self.seal_stairs()
        with self.assertRaisesRegex(ValueError, "endpoint mismatch.*endpoint mismatch"):
            release.check(self.city, require_stair_access=True)
        with self.assertRaisesRegex(ValueError, "endpoint mismatch.*endpoint mismatch"):
            release.check(self.city, require_west_stair_access=True)

    def test_crossing_requires_measured_safe_steps(self):
        for index, value in [(3, -32768), (3, 1), (5, -32768), (5, -1),
                             (4, -32768), (4, -37)]:
            with self.subTest(index=index, value=value):
                self.stairs()
                self.cells[index] = value
                if value == -37:
                    self.route["stations"][1][1] = -3700
                self.seal_stairs()
                with self.assertRaisesRegex(ValueError, "36 cm" if value == -37 else "measured"):
                    release.check(self.city, require_stair_access=True)
                with self.assertRaisesRegex(ValueError, "36 cm" if value == -37 else "measured"):
                    release.check(self.city, require_west_stair_access=True)

    def test_no_diagonal_or_row_wrap_shortcut(self):
        for bridge in (1, 2):
            with self.subTest(bridge=bridge):
                self.stairs()
                self.route["stations"].pop(1)
                self.cells[4] = -32768
                self.cells[bridge] = 0
                self.seal_stairs()
                with self.assertRaisesRegex(ValueError, "cardinal"):
                    release.check(self.city, require_stair_access=True)

    def test_dense_stations_require_independent_measured_detour(self):
        self.stairs()
        for row in self.streets.values():
            row[1] += 1500000
            row[2] += 22015
            row[3] += 2040000
        for join in self.joins:
            join["existing_xyz_01mm"] = self.streets[str(join["street"])][1:]
        self.route["stations"] = [
            [1490000, 22015, 2040000, 0], [1491236, 22008, 2039875, 2],
            [1495000, 22000, 2040150, 1], [1500000, 22000, 2040000, 1],
            [1508750, 22008, 2039900, 2], [1510000, 22015, 2040000, 0],
        ]
        self.route["grid"].update(origin_east_south=[-492, -380], rows=585, columns=644)
        self.cells = [-32768] * (585 * 644)
        start = 584 * 644 + 641
        self.cells[start] = self.cells[start + 2] = 220
        above = start - 644
        self.cells[above:above + 3] = [256, 292, 256]
        self.seal_stairs()
        release.check(self.city, require_stair_access=True)
        self.cells[above + 1] = -32768
        self.seal_stairs()
        with self.assertRaisesRegex(ValueError, "cardinal"):
            release.check(self.city, require_stair_access=True)

    def test_station_units_and_exact_endpoint(self):
        for index, field, value, reason in [(1, 0, 0.5, "invalid station"),
                                            (1, 3, -1, "invalid station"),
                                            (0, 1, 1, "endpoint mismatch"),
                                            (-1, 1, -1, "endpoint mismatch")]:
            with self.subTest(index=index, field=field):
                self.stairs()
                self.route["stations"][index][field] = value
                self.seal_stairs()
                with self.assertRaisesRegex(ValueError, reason):
                    release.check(self.city, require_stair_access=True)

    def test_grid_contract(self):
        for change in [dict(step_m=2), dict(missing=0), dict(origin_east_south=[0, -1]),
                       dict(rows=-2, columns=-3)]:
            with self.subTest(change=change):
                self.stairs()
                self.route["grid"].update(change)
                self.seal_stairs()
                with self.assertRaisesRegex(ValueError, "grid"):
                    release.check(self.city, require_stair_access=True)

    def test_missing_manifest(self):
        self.seal()
        (self.city / release.SUMS).unlink()
        with self.assertRaisesRegex(ValueError, "inventory"):
            release.check(self.city)

    def test_manifest_membership_and_hashes(self):
        self.seal()
        first, *rest = self.lines
        prefix = first[:66]
        cases = {
            "duplicate": [*self.lines, first],
            "duplicate replacing omitted entry": [rest[0], *rest],
            "omission": rest,
            "extra": [*self.lines, prefix + b"extra.png\n"],
            "self": [prefix + b"SHA256SUMS\n", *rest],
            "unknown replacement": [prefix + b"extra.png\n", *rest],
            "wrong digest": [b"0" * 64 + first[64:], *rest],
            "parent": [prefix + b"../assembly.json\n", *rest],
            "alias": [prefix + b"./" + first[66:], *rest],
            "separator": [first[:64] + first[65:], *rest],
            "uppercase": [first[:64].upper() + first[64:], *rest],
            "CRLF": [first[:-1] + b"\r\n", *rest],
            "missing newline": [*self.lines[:-1], self.lines[-1][:-1]],
        }
        for case, lines in cases.items():
            with self.subTest(case=case):
                self.pin(release.SUMS, b"".join(lines))
                with self.assertRaisesRegex(ValueError, "SHA256SUMS payload mismatch"):
                    release.check(self.city)

    def test_independent_pins(self):
        self.seal()
        for name in list(self.pins):
            with self.subTest(name=name), patch.dict(self.pins, {name: "0" * 64}):
                with self.assertRaisesRegex(ValueError, "SHA256|pin mismatch"):
                    release.check(self.city)

    def test_extra_file(self):
        (self.city / "extra").touch()
        self.reject("unexpected entry|inventory")

    def test_symlink(self):
        path = self.city / "modules/maps/map-1.png"
        path.unlink()
        path.symlink_to("map-2.png")
        self.reject("symlink")

    def test_missing_part(self):
        (self.city / "modules/detail/understory.glb").unlink()
        self.reject("inventory")

    def test_map_hash(self):
        (self.city / "modules/maps/map-1.png").write_bytes(b"map-2.png")
        self.reject("SHA256")

    def test_module_size(self):
        (self.city / self.first["file"][5:]).write_bytes(b"x")
        self.reject("size mismatch")

    def test_duplicate_row(self):
        self.register["parts"][-1] = self.register["parts"][0]
        self.reject("inventory")

    def test_retired_id(self):
        key = release.RETIRED[0]
        self.register["parts"][-1]["id"] = key
        for tier in release.TIERS:
            table = self.assembly[tier]
            table[key] = table.pop("part-188")
            folder = self.city / "modules" / tier
            (folder / "part-188.glb").rename(folder / (key + ".glb"))
        self.reject("paired inventory")

    def test_distance_bounds(self):
        self.assembly["distance"]["rc-70-quays"]["bounds"]["max"][0] = 4
        self.reject("max bounds")

    def test_translation(self):
        self.first["translation"][0] = 2
        self.reject("tier mismatch")

    def test_pair_digest(self):
        self.assembly["distance"]["rc-70-quays"]["paired_detail_sha256"] = "x"
        self.reject("pair mismatch")

    def replace_model(self, raw):
        record = write(self.city, self.first["file"][5:], raw)
        for field in ("bytes", "sha256"):
            self.first[field] = record[field]
            self.register["parts"][0]["detail"][field] = record[field]
        self.assembly["distance"]["rc-70-quays"]["paired_detail_sha256"] = digest(raw)

    def rename_first_map(self, name):
        old = self.images[0]["uri"].removeprefix("../maps/")
        maps = json.loads((self.city / release.MAPS).read_bytes())
        del maps[old]
        (self.city / "modules/maps" / old).unlink()
        maps[name] = write(self.city / "modules", "maps/" + name, name.encode())
        self.review["maps"] = write(self.city, release.MAPS, maps)
        self.register["maps_sha256"] = self.review["maps"]["sha256"]
        self.images[0]["uri"] = "../maps/" + name
        self.first["external"][0].update(uri="../maps/" + name, map="city/modules/maps/" + name)
        self.replace_model(model(self.images))

    def test_a_ktx2_map_name_and_uri_are_accepted(self):
        self.rename_first_map("map-0.ktx2")
        self.seal()
        release.check(self.city)

    def test_a_map_name_of_another_kind_is_refused(self):
        self.rename_first_map("map-0.jpg")
        self.reject("unsafe map")

    def test_node_transform(self):
        self.replace_model(model(self.images, transform=True))
        self.reject("node transform")

    def test_uri_escape(self):
        self.images[0]["uri"] = "../../map-0.png"
        self.first["external"][0]["uri"] = "../../map-0.png"
        self.replace_model(model(self.images))
        self.reject("image URI")

    def test_unused_map(self):
        self.images[0] = self.images[1]
        self.first["external"][0] = dict(self.first["external"][1], image=0)
        self.replace_model(model(self.images))
        self.reject("map URI closure")

    def test_module_digest(self):
        path = self.city / self.first["file"][5:]
        path.write_bytes(path.read_bytes()[:-1] + b"x")
        self.reject("SHA256")

    def test_embedded_hash(self):
        self.first["embedded"][0]["sha256"] = "0" * 64
        self.reject("embedded image")

    def test_water_exclusion(self):
        self.water["picking"] = True
        self.reject("water policy")

    def test_collision_exclusion(self):
        self.collision["exclude_collision_navigation_and_picking"].remove("water/*")
        self.reject("collision exclusions")

    def test_activation(self):
        self.review["activate_walkers"] = True
        self.reject("offline policy")



PNG = b"\x89PNG\r\n\x1a\n" + struct.pack(">I", 13) + b"IHDR" + bytes(17)
JPEG = b"\xff\xd8\xff\xe0" + bytes(29)
RC04 = "modules/detail/rc-04-reservoir-towers.glb"
R6_EXCLUSIONS = [*release.EXCLUSIONS, "detail/rc-67-lower-workshop-plume",
                 "detail/rc-73-upper-workshop-plume"]
STEAM_PARTS = ("rc-67-lower-workshop-plume", "rc-73-upper-workshop-plume")
TIER_EXTENTS = (("detail", 1), ("distance", 2))
# Digests of retired releases and PNG sources, which no compressed version may pin.
RETIRED_R2 = {"d94c2d6d8122a3856f77864c15296123ebcee3789df27d92d7aa1ead1e62ead5",
              "e702c2acafbfec8368ba5779d6fbba8eafdf8fdefd424f1c560d8a69b61547c4",
              "ff129580b7af35000ccf443c80b147217485c8c181c2b22d359df86f076b1ff1",
              "88b13167047d641c70f1739f6eb51d36b8df31d1b720376e8b2e14b682f2e599",
              "bed8ad16bdb55d2b501de1d4db4c425194a23e99ac53c4e13db1e18dac67407e"}
RETIRED_R4 = {"39cf52c1ecdbd0d7b6d302bce959a3c22710d571a8360dfa07a2d647bb8d03ba",
              "bb2f567534c048076c867306490b11d9e34035496da32827a89adecd7515b3e5",
              "755cf7dad051e972310c031819792a538c34e48f5fdbd619b58e24f617106763"}
RETIRED_R4A = {"570332a2bf35a6977ebafda80e20bffe6d781b092a0ddc552bee1c390c4945e8",
               "5e4d2d2d42659350adda73b30cdd13985fb5cb11d9e69e7e1eeefb871fd4bd89",
               "925f18b33f6409db710ca9e1e1d05d08fd6c21a8c0451c5d3a8e213d33bf766a"}
RETIRED_R4C = {"bd52a849b734eb834e257d91e16001b9d53f7e78b58cbd5aa8c68619558f34a0",
               "6b7ab0691c753ffe42cfaa6b901d1d343d2e007c5d989161d2573f4f44d385a9",
               "7e13109cc34bcc061067de5f7834a42732a74624793b9e9dcd4a994589ae264e",
               "83e272ce5b7ff0d62f6ec822fc63ce9b3f0e8af284eb110c19ecdb3d7e7ec2a8",
               "79684b32f19005c88ad8b1967f0a8158d75ab874b8cccd6ccf3c1d3d4d254317",
               "c4c79319280cfe76cbfd2704925dd5dd9948924304000f26a8b627add03bde47"}
PNG_R5A = {"87b57db5045dfed44f1235a110bafbaaf9a1a84b8430d5e85c922caafb7b8e7d",
           "9248e69106fae890d707aa3bf85dacc1aa34c998a8c7ce2a26d989b0a5d04278",
           "692098f92d35f8f68e3b587dc416219637a3b79f990b39abf8dc883cd11312da"}
RETIRED_R5A = {"1b0a6fd28387acfb3407fe59e23da8cb84992f964e7296939c0f2b21233a10b2",
               "967480e4d7cd3b0e023f610271daee8842cba972917b62b1dc2d245dc4cab97e",
               "1eb7bbb078a63b9eb8f6fada532ce26a4e081db5f9ec8b06c2d8415737c5aa6d",
               "fb6d055cd8e64945fa4adea05795f1af537df6482478ff75cd94be83b814edd4",
               "968dbc520ec8a474bd6305894a9fca489bc027c03126266e36f6bef8b3efabc8"}
# PNG R6 has the compressed release's floor, so its heights are not listed.
PNG_R6 = {"6d2260a17b9cd658e6e3048bbdcb24f5e112581d0af76385c05a616d7a3f8a22",
          "9636d8e6ecc7ea27768aed84bc17b3377e1f7be5476b85b41d37011dc7dde263",
          "a949d96a8d1676a09d6f94bdf43e59443204c97b755b21fe1ace4a33f3a60f29",
          "f68197b3e46307a331d8a1611e3d18a87e8b7de7239d1a571f350e5b465cb663"}
# The retired compressed R6. R7 keeps its floor and quays, so neither is listed.
RETIRED_R6 = {"ae0aecafed401cb86076dab64110be49a673330498b01e96058a9359b08582ef",
              "ff1b21985ef2ead356ba27dfb3a7a7b43918a8ca72c231d5dcd6bde743cb165a",
              "5890c0dd8ecdc581ad649185359a39ff4f216719415d44e386fab1e35cc01873",
              "7d580a16c1bfe92e8ddeda51c70d97c30fe546eb4aa55061a65f6b655ccd744b",
              "2d56203970e14f415aad0d32c92394e8ee5c6bda09f743d254daa63ce4f6a852"}
# PNG R7: its placement, register, maps.json, island and SHA256SUMS.
PNG_R7 = {"3e734966c4b358c8c625a31d54700f96e151a6799b96a94418766ab89a03a08a",
          "e7f2064961c3fbb9eca3b57de7ea28606c9475abb2b3f754fb99dfc30861279a",
          "2c1474cec93dae9ed63d615f326ebef86c58ffa533f5da7d049076afb8e96fce",
          "aba07a643ff1752b7785f7e1dea59b6929b8aeb8c118c4bb1c217dbc3f3260fa",
          "eabdb4531f29d826b667525fd4706b92fa307736c1ed52669964b11ea582b427"}
REFUSED_BY_R6 = (RETIRED_R2 | RETIRED_R4 | RETIRED_R4A | RETIRED_R4C | PNG_R5A | RETIRED_R5A
                 | PNG_R6)
# The retired compressed R7: its placement, register, maps.json, island, SHA256SUMS, table, heights
# and distance bounds. R8 keeps its water and quays, so neither is listed.
RETIRED_R7 = {"0528dcd3ffba0f56ab3bc39a53f77ca4e8194c222784a74c70aa10f02d6dd5cf",
              "6fde3a20981fd43d621655ecca280d5c02483d11b51a9d55e5801418c7f11bb9",
              "bdea2700a08d2afb84e2c09104760b02a1cea5dd49ea409b7e3a197875b244f3",
              "d160a202b08a004ff3bdd44f45fc101493fdecd4618cd71cb5c70e783842812a",
              "d063ae5f5cc1b1c4f6da033f9795c293138bfb532f682de6bb2e3a4821ffa1ce",
              "b6e6d0708ee27ce3ade7e1797c5ca1ce24679986a63ad95e7b64cf9478d8c620",
              "2f2b9d769af5281ca03a279cafc0e9b18abcc7b7be727865bd11c66f421bdc1e",
              "2a2956c3f0c1e9f54b1bcb7703a697e39a4900ee43e53705e84b68c2741df2e2"}
RETIRED_R8 = {"c02f06cb59eef6eb316870d3d43ac1e4df0040402b75871677a7c487747276f2",
              "1897f39a470192e59a3c69fb91b1ee9c5e355cb9d58e07860ed2326a4a5b31d1",
              "8fc0a2d7e46a6e09921507f07bd0b47df6fef26e679ad78af010f4427e800970",
              "722a0fabad2741b76d640b0e6fe5fd57e08882d919b465173e0423c6a3544286",
              "d1ebec320407e8e2bb58de6ea0eea20a04ab91840a7a3bc6e9c94a0322873550",
              "86f68e6f3d46d3e2c1f08d47d2029494050070203d9b4d6114041b459e171e23"}
# The retired R8e1: its placement, register, maps.json, SHA256SUMS, table, island and quays.
# R9 keeps its water and floor, so neither is listed.
RETIRED_R8E1 = {"c714d59311f9904ce129e258aa8880fb45ec448de0ba62c9597bc4f941da3588",
                "1557caca2d2294f56873bbd959e3703ce6924d3e709faeb0eeff3f9bedad18b1",
                "326b51d51221eca953d69a953b7498fc7812253173e35592e077a984df7cd9f1",
                "f7877101b06e3be7ce123e0c433386b5753f0c1014d910da48fd0f38c65b8401",
                "04133c4f2913c152eff6ff476f61bd1b856bbfb63e0ba5cec01d76a12944c95f",
                "be237b324ef416b1f5b1e6212cc9ca58183cd2c32343195dcf1e90cfb11bdfa9",
                "7a183bca0230d003636dbfd534c11a96bef201d077471a4f8a6345285efbf366"}
R9_DISTANCE_BOUNDS = "609f41810a61b37d16deec2fe4d42247efdceae1751ab69680bafc73d315cdae"
# The retired R9: its placement, register, maps.json, SHA256SUMS, island and distance bounds.
# R10 keeps its table, quays, water and floor, so none of those is listed.
RETIRED_R9 = {"1568e6132b3dc9c7ca262664b122c164e4d45f6d910e87c0b40724fc5bf6505c",
              "66916b813f8c5b7dc93dc28ae6058d133eeabb7713a844786614653788b7279c",
              "3daebc9457b0c8e759180ae1458166501f9f654338108a421dcccb76f7378971",
              "ed9ef063d97e8c8c54e7fc18fcc5c1ceb5000168dafaf867b563942c660f78d2",
              "ccf886b3bb8f7abbefab4ad12c0dc3469741a8651797a2edd7ce05c4a9336459",
              R9_DISTANCE_BOUNDS}
# The retired R10: its placement, register, maps.json, SHA256SUMS, table, island and distance
# bounds. R11 keeps its quays, water and floor, so none of those is listed.
RETIRED_R10 = {"32b2bc2bbbdeac680dd4b5d2399851604abf190e02bdfe08a2ee8ba807b80244",
               "e06948a85fa4eed3404a6fbe8a2407154a1a8913e667b0a78b846a0ae73a0b2c",
               "89e692434e5dc99f776b5e4cc4d029717a6510512bcc434cb23983d1a5888ffe",
               "b2620f971bd42d88a61afbbea1da4b9892500a9ed545e8864a34aac7d16703e1",
               "5a5a67acad06560eed893ff22d9055d8636226c9c66f99828a5afdb870accecf",
               "c5bff6b2480f194810e77c58c844dd11b557469c00e6d3692166710cfe209942",
               "115dca9d129398fb810838c84217df350126b77bbfaf68218c6a2ef7d889630d"}
# The retired R11: its placement, register, maps.json, SHA256SUMS, table, island and distance
# bounds. R12 keeps its quays, water and floor, so none of those is listed.
RETIRED_R11 = {"e842dfea72461a79a60d1987a3f71b30e27078f7590301acb0a2a74083d82a76",
               "58259e1f71a13ccfcbd79d6441222b4de651d4f17bc1b70eb9c93f172713596d",
               "68f4c34a4f1d3fbb75dd80473a7be88badc7362d0dea7b496db061dcfe48c47e",
               "4949e8e899aeef3a3fa60a243d477d9ef31b442e430273aa5c88f30d9003a08f",
               "edbefa09214dc6404f61066fc49d3fb6ff1218a3838d04d973f63b2c5b3f7093",
               "fa9e112b9036651aeb7a3df799d17be850099ddbbf9e6735d2c53a81321eef1b",
               "bbe0a22baa42927629d0f4e346242d75219310ad439148866db920ec0e64dfdb"}
# The retired R12: its placement, register, maps.json, SHA256SUMS, floor, table, island and
# distance bounds. R13 keeps its quays and water, so neither is listed.
RETIRED_R12 = {"2ddffaf5b7d5622f618cc5a8de895d5dd84c6b1b83f970927764550da6dfb58f",
               "c79c30cd0059b09fac82ad29bc3a68d64383753a103cd636d7ae91ff28fd5574",
               "1eb16ff1fcadfb2f9c7e45ba8c504b019cc7af998abc417dcf7d00e066f2d54e",
               "169c391b81b8fd0fcfbe2fc175336235eef8d8f7f4694b70141500f5c6661c73",
               "9c9e82f7c53e113a714d51e49fbf792aacc246042755d293ee56c1644c67f6a6",
               "b34d25700c6b61998acc76740dbf7d24b231f8ea67093bab2f2e4aa8de76a7d7",
               "d51978d83bd01d25f4359305de26ef6756dd9daeb3bc76bc65d05b0318aed71c",
               "68c3b4d2c3508d622c78947a5c63adb3b5c37b84c720283741447ef8d06494da"}
# The retired R13: its placement, register, SHA256SUMS and island. R14 keeps its maps.json, floor,
# table, distance bounds, quays and water, so none of them is listed.
RETIRED_R13 = {"6767b514b0f911a577ad8b64e292eda30517df8eae641ab8833bb1f9cbb0c8d7",
               "a69647834b5f120469ddbeba3e98e13e5587c2b3b177765116f574178cb77688",
               "b29eb6b2458db25ce98a7e0be9dfc447c700253e0967267f46e5ebfbde38e772",
               "e15da1508be0bfc5914c7aedf2f549f4fc9327274b661d3c32f415fa3b5a352c"}
# The retired R14: its placement, register, maps.json, SHA256SUMS, floor, table, island and
# distance bounds. R15 keeps its quays and water, so neither is listed.
RETIRED_R14 = {"abbba6c4edac0e3d047bb4a723ea7718fcd64d475baf90563d402bbdc0411982",
               "b994f420f8e92c81b491363e75a734ab6b92763507ddf179a1f498bdedfc13af",
               "8dbcb1b69066df9d1a7c31fc568910dd053f00ff8d62db5db48a7cf2e2fb6e21",
               "117937cf0ad0683d9fcaa424149c8b223dc10e10187d0c135e0cd0b2b6ea8679",
               "a8aae30a7ffe93e0dc62ffb1762c27553bb768e36e95e90908c02319d52db2d4",
               "12d42bb0973037bfc7cd36e38992b8f95764d15b4c00902d02aa21c58f375c8e",
               "bd212daf9571e2e1054795960cb153260a96b21124157d791b908311285ec129",
               "89fdcb2f81defe9d507e07580d944d16884435928a3eb12d5c8d09351bfff319"}
# The retired R15: its placement, register, maps.json, SHA256SUMS, table and distance bounds. R16
# keeps its floor, island, quays and water, so none of these is listed.
RETIRED_R15 = {"98ba97d08562ca00d6f54e13b75a45a40d55b4f3e6d35a55c45ec36902f9d86b",
               "846152c77932200723952d24f967a217e552ca415d90c05481a683bbf60feb2d",
               "2ff60f69697bb012be366180f137664d9bb2e6b0c355602cbd8b99598c5c02c9",
               "72615416d9ba3ba4ebb2fd679b077789e07a7dd6bd20a0269605496bf8d44816",
               "92126047f679ac0e66c9449788f7c781b4aa9a48a799c1509ea47d778589b757",
               "a9658c9a71bbbe41a6fc832f51fdf25b0136c5c4d1dafb8a254e42aedca50e27"}
# The retired R16, whose city is R17's too: its placement, register, SHA256SUMS, distance bounds and
# island. R18 keeps its maps.json, floor, table, quays and water, so none of these is listed.
RETIRED_R16 = {"9733c3b40be8c97a024b117cfb9abc085f1f418feafa85c081adaaac8a5b0a37",
               "ec5ec2df74d5a3366fe3867ca5ff78abc0864f18f6bfad7a2914e94d36f9b49e",
               "7c6d2239915ee2b4b52a897092b16fb065e117a03c8f1649410d9567ed2bdb93",
               "59ff822fe1f3e78a75bfe1f8649402abeacee8c082bfbbdd10b93946b6e10243",
               "de229a73c3994e886f26e4c52d20a56ce595e4ba9ab7c79fbf8793ee22066ddb"}
# R19 changes the three benches and the rock cuts. The distance bounds still match R18.
RETIRED_R18 = {"e4798785513c79ecaab0973da43e277476b32ac92e36ce0dcd8cbdb432f55b07",
               "e4b73514a2ec725744404a4aa3d68a8d28d82555cdf24b8760db604977cf916b",
               "5fc27e6a631943369a0b7608afb542cc88741565dbcd76f8e53af8ae3af43436",
               "5e1fa5a8c3ce1d88ed3013fc4e9519d4fe1d60f725c950654c83efbf4a79be32"}
# R20 cuts the ground anew. The maps, floor, quays and water stay R19's.
RETIRED_R19 = {"0778d6dd290ae7324a820a7185ab9b9119e7ffd39bb402dd78e07f83d6b6151d",
               "c8391349f24f9f24fd63895288662d56a102c4ed2b77e7c6938d60b1f49bd671",
               "adfcce23701532da85f39dcf837a957ca95fc0d6465076b9d45a99935b56ffa1",
               "0ac6644ec17bbbbcc9c5dad8d52f27be147bf1074150749c85225aea20271266",
               "6cc73fba6c1810bba2d2b6f7aa10405eaa704f87add8aa49fa4a1a7e927a98c6"}
# Only the changed R20 values must be refused. The table stays the same.
RETIRED_R20 = {"0ba6cd59ae928d66b78e27742fd852b23423d7e2e3e4ca7c380f0f07c191b216",
               "295595e9ad786af38b9006a486cff70b2e4db3455d9a2fab7d670474f51fea5d",
               "c7f310f80a94b69d51b02aca9a2dbec652e6c50bc3bd89cf145f033a1a1720ec",
               "e0af3b890707c2d3a10b5ba577953ffb07f060144bfab4f989d1d80bce86874d"}
# Only R21 values that the new court changed belong here.
RETIRED_R21 = {"57d79ef4906533fd6368dc6cc11c43a279e6252f247f7eccd64da7872e037935",
               "4ec54850855f86dfe85df7fb6cca5eebda8b77e2f30f5df94bae77ffc213ae00",
               "22126d8095d7edaf3aa9ef9b3efe6941277e9c7891dcb698fc461b9d0f75bebe",
               "23a8ba40f7bf9ecb15756455c5c5d082455c8f59c5f9ef89caf012159db49a43",
               "556ee6cf4ba2dd50271a9a69d73183a6f79aa3074526b849788144c636935df4"}
# Only R22 values changed at the lodge and the stair.
RETIRED_R22 = {"5bd49d16bbe8a54a0f3c3c89bfc736a5cf819949065c11908dafa84c9edb7256",
               "2cb0d013003c26a3116dee3942c12c01c61bb5b6e401553dec6db9fa08e5d1c4",
               "34a0ecbef92ba1e5a0262740461d35c4cadf85d04e8ed9436d9eff3ed99fc539",
               "93aadd9c7c82ece02de85e7bcb08c242512f987d17868f658e03d5dfeb0792f6",
               "486995b8a0c71f65a785959658bb5c1cc6db53bd6f027c18b7819c79d1a3d21b",
               "e72437c97787317698c4a5183f0f4b6d304f5561a9c6ad5f366f8b78ca373341"}
# Only R23 values superseded by the pond and stair repair.
RETIRED_R23 = {"4cb18374120809ead153cbb8b9c7d8590d0650f11de57facd80376795a94c4a6",
               "d0162e4269efbd52615d12c037cbb053f43d9a460e82ee0536490f757aecaefb",
               "a1f4cf151a6320cce17e2f7f258133e07f0c158c09263e9acbed39f2f0a9cea5",
               "434da08737c82fe5e5ef4c96bebdb433972870697037f60e4d1b2c29346295a5",
               "702e62919adb6ad90fedaf03236377a78e6157cdcff6129d2487db05a3d80725"}
# R24 pins replaced by the R25 door and closure work.
RETIRED_R24 = {"3cd2a73670d721d4d12231923270c370d296cf4d727c42db685d9c4432ca5b30",
               "1bcf7b9d3f3f05c160990f17606d44a28b660323e8daa5d5dfaff08b560dd5fc",
               "1accc526ca3790a558d49a34856873588a07e1c35c3bcadbf1ce591661df53c4",
               "9e993570c02d2b4ca868bbb6b4ecee665c8052374c16531b8e3be15de4531296",
               "b4bf906a793dee4a61a65e981f11ba9b4fa4d88ee867a9bc831f6f272174ce4a",
               "b17fd01695219f5f2a306d5052dfd7d2e43697237f00d4fedf395853e7aa91ee"}
# R25 pins replaced by the railing one metre over the steps.
RETIRED_R25 = {"5f6d2a2e19fe66abaf0f2065787698f59072fa6be76fc835ac8ee274ab5bd1a5",
               "0a130e25e71e7e6d2b2a03a2dce4dda26901640b8a103707d5bf34069181a3f6",
               "3554a6e0d5d90f1ff7dce4699083c8dd1580b56c11505dfb4691e57e090a863f",
               "bcec2b518db22c4ced87287647ad3e7bde44a581a6abbdcb2e48a2a33f254d44"}
# R26 pins replaced by the six benches and the walls that end in the pillars.
RETIRED_R26 = {"45578b8d1631abca9e6f0928715434b24fc81c441c2242ea489136cdc4fa40db",
               "4db11c652b3011e6fded57be1432eee719696af11a98eadccaccd75d92a04c72",
               "53e0f991f8056a87a95c13e81db126dbc28c762446308f4af152893fa12059f2",
               "099d94ac4916ee263518e57f643197b3e0b64e6b2e417e70617f688b2028ade1"}
# R27 pins replaced by the closed stone inside the lantern towers. Its table and far models stay.
RETIRED_R27 = {"7f6835d982c391cda785b2d49c0e94a815bb91726f7e5bfcc4fbfe36661816ea",
               "a5199a6169748e80da9974b88105e4c99140f177c2d38822939240f84480e7be",
               "0b36197bf9c88d71ebf2e15bf1997612fe34e30038c17d4e5f217eff126d8383"}
KTX2_SIGNATURE = b"\xabKTX 20\xbb\r\n\x1a\n"
BC5_NORMAL, BC7_DATA, BC7_COLOUR, RGBA8 = 141, 145, 146, 37
MAP_SLOTS = (("baseColorTexture", BC7_COLOUR), ("emissiveTexture", BC7_COLOUR),
             ("metallicRoughnessTexture", BC7_DATA), ("occlusionTexture", BC7_DATA),
             ("normalTexture", BC5_NORMAL))
COLOUR_SLOTS = ("baseColorTexture", "emissiveTexture")
BC4, R8_UNORM, RG8_UNORM = 139, 9, 16
STONE_FAMILIES = ("ashlar", "worn-ashlar", "flags", "coping", "worn-coping")
RELIEF_BINDING = {"reliefTexture": "linear"}
STONE_COLOUR_MAPS = tuple(f"{family}-colour.ktx2" for family in STONE_FAMILIES)
BUILDING_GRAIN = ("near-stone-relief.ktx2", "near-stone-surface.ktx2")
FLOOR_GRAIN = ("floor-stone-relief.ktx2", "floor-stone-surface.ktx2")
# Each grain map: its side and how maps.json binds it.
GRAIN_LAYOUTS = {
    name: layout for pair in (BUILDING_GRAIN, FLOOR_GRAIN) for name, layout in zip(
        pair, ((2048, {"grainReliefTexture": "linear"}), (1024, {"grainSurfaceTexture": "linear"})))
}
# Each waterfall map: its format, the bytes of one texel and its mip levels.
FALL_LAYOUTS = {
    "water/fall/lamp-reach.ktx2": (RGBA8, 4, 1),
    "water/fall/plumes.ktx2": (RGBA8, 4, 5),
    "water/fall/shreds.ktx2": (RGBA8, 4, 5),
    "water/fall/stone-distance.ktx2": (R8_UNORM, 1, 1),
    "water/fall/web.ktx2": (RG8_UNORM, 2, 5),
}


def positioned(extent, maps=(), embedded=None, mime="image/png", vertices=None,
               accessor_max=None, triangles=1, external_mime=None, materials=None,
               nodes=None, accessor_min=None, scenes=None, scene=0, mesh_names=None):
    """A GLB whose POSITION accessor reads real vertices from its buffer."""
    vertices = vertices or [(0, 0, 0), (extent, 0, 0), (0, extent, extent)]
    blob = struct.pack(f"<{3 * len(vertices)}f", *itertools.chain(*vertices))
    views = [{"buffer": 0, "byteLength": len(blob)}]
    images = []
    for key in maps:
        image = {"uri": "../maps/" + key}
        if external_mime:
            image["mimeType"] = external_mime
        images.append(image)
    if embedded is not None:
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(embedded)})
        images.append({"bufferView": 1, "mimeType": mime})
        blob += embedded
    nodes = [{"mesh": 0}] if nodes is None else nodes
    doc = {
        "asset": {"version": "2.0"},
        "nodes": nodes,
        "scenes": scenes or [{"nodes": list(range(len(nodes)))}],
        "scene": scene,
        "buffers": [{"byteLength": len(blob)}],
        "bufferViews": views,
        "images": images,
        "textures": [{"source": i} for i in range(len(images))],
        "materials": materials or [{"normalTexture": {"index": i}} for i in range(len(images))],
        "meshes": [dict(named, primitives=[{"attributes": {"POSITION": 0}, "indices": 1}])
                   for named in ([{"name": name} for name in mesh_names] if mesh_names else [{}])],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "type": "VEC3", "count": len(vertices),
             "min": accessor_min or [0, 0, 0], "max": accessor_max or [extent] * 3},
            {"count": 3 * triangles},
        ],
    }
    return packed_glb(doc, blob)


def packed_glb(doc, blob):
    """The GLB of the JSON `doc` and the binary chunk `blob`."""
    raw = json.dumps(doc).encode()
    raw += b" " * (-len(raw) % 4)
    blob += b"\0" * (-len(blob) % 4)
    header = struct.pack("<4sIII4s", b"glTF", 2, 28 + len(raw) + len(blob), len(raw), b"JSON")
    return header + raw + struct.pack("<I4s", len(blob), b"BIN\0") + blob


def west_of_origin(extent, *nodes, **doc):
    """A part whose vertices lie one metre west, for nodes that move them back."""
    return positioned(extent, vertices=[(-1, 0, 0), (extent - 1, 0, 0), (-1, extent, extent)],
                      accessor_min=[-1, 0, 0], accessor_max=[extent - 1, extent, extent],
                      nodes=list(nodes), **doc)


def back(name, translation=(1, 0, 0)):
    """A node that stands a `west_of_origin` mesh on the bounds of an unplaced part."""
    return {"name": name, "mesh": 0, "translation": list(translation)}


def stood(extent):
    """A part that stands on the bounds of an unplaced part of `extent` by its node's place."""
    return west_of_origin(extent, back("wheel"))


def standing_part(part):
    """Both tiers of `part`, each standing its mesh by a node translation."""
    return {f"modules/{tier}/{part}.glb": stood(extent) for tier, extent in TIER_EXTENTS}


def sized_maps(size):
    """The shared maps with the first grown to `size` bytes: room after its levels."""
    maps = compressed_maps()
    return maps | {"map-0.ktx2": maps["map-0.ktx2"] + bytes(size - len(maps["map-0.ktx2"]))}


def roof_row(part, translation, extent=1, foot=None, alt=None):
    low = [2 * translation[0], 2 * translation[2]]
    high = [2 * (translation[0] + extent), 2 * (translation[2] + extent)]
    foot = 1600 + translation[1] if foot is None else foot
    alt = 1600 + translation[1] + extent if alt is None else alt
    return (f"        (place: None, footprint: (min: ({low[0]}, {low[1]}), max: ({high[0]}, "
            f"{high[1]})), foot_alt_m: {foot:.2f}, alt_m: {alt:.2f}), // {part}")


def block_bytes(width, height, level, block=16):
    """One mip level's BC blocks: `block` bytes per 4 x 4 texels, rounded up."""
    across, down = ((max(1, side >> level) + 3) // 4 for side in (width, height))
    return block * across * down


def ktx2(vk_format, width=8, height=4, *, levels=None, depth=0, layers=0, faces=1, scheme=2,
         block=16):
    """A KTX2 header, level index and one placeholder block per level, smallest level first as
    KTX2 stores them. The index declares each level's uncompressed size. Nothing decompresses
    it."""
    levels = max(width, height).bit_length() if levels is None else levels
    start = 80 + 24 * levels
    header = struct.pack("<12s9I", KTX2_SIGNATURE, vk_format, 1, width, height, depth, layers,
                         faces, levels, scheme)
    index = b"".join(struct.pack("<3Q", start + 16 * (levels - 1 - level), 16,
                                 block_bytes(width, height, level, block))
                     for level in range(levels))
    return header + bytes(32) + index + bytes(16 * levels)


def level_entry(raw, level):
    """The offset, length and uncompressed length the index of `raw` gives `level`."""
    return struct.unpack_from("<3Q", raw, 80 + 24 * level)


def with_level(raw, level=0, *, offset=None, length=None, uncompressed=None):
    """`raw` with parts of one level's index entry changed."""
    entry = [old if new is None else new
             for old, new in zip(level_entry(raw, level), (offset, length, uncompressed))]
    at = 80 + 24 * level
    return raw[:at] + struct.pack("<3Q", *entry) + raw[at + 24:]


def material(slot, index):
    binding = {slot: {"index": index}}
    if slot in ("baseColorTexture", "metallicRoughnessTexture"):
        return {"pbrMetallicRoughness": binding}
    return binding


def map_slot(index):
    """The material slot that binds shared map `index`."""
    return MAP_SLOTS[index % len(MAP_SLOTS)][0]


def declared_space(slot):
    return "sRGB" if slot in COLOUR_SLOTS else "linear"


def compressed_maps(count=37):
    return {f"map-{i}.ktx2": ktx2(MAP_SLOTS[i % len(MAP_SLOTS)][1]) for i in range(count)}


def map_materials(count=37):
    """Binds each of the `count` maps, in order, in the slot its format suits."""
    return [material(map_slot(i), i) for i in range(count)]


def embedded_ktx2(raw, *slots, materials=None):
    """A part whose one embedded image is `raw`, bound to each of `slots`."""
    materials = materials or [material(slot, 0) for slot in slots]
    return positioned(1, embedded=raw, mime="image/ktx2", materials=materials or [{}])


def relief(vk_format=BC4, width=4096, height=4096, **header):
    """A relief map in little: a real one's header and level index over placeholder bytes."""
    return ktx2(vk_format, width, height, block=8, **header)


def relief_maps():
    return {f"{family}-relief.ktx2": relief() for family in STONE_FAMILIES}


def slot_of(index, name):
    """The material slot that binds shared map `index`: a stone's colour map is its base colour."""
    return "baseColorTexture" if name in STONE_COLOUR_MAPS else map_slot(index)


def shared_materials(names):
    """Binds each of the shared maps `names`, in order, in its slot."""
    return [material(slot_of(i, name), i) for i, name in enumerate(names)]


def stone_maps():
    """R6's 37 shared maps, the first five of them the stones' colour maps."""
    names = [*STONE_COLOUR_MAPS, *(f"map-{i}.ktx2" for i in range(len(STONE_COLOUR_MAPS), 37))]
    return {name: ktx2(dict(MAP_SLOTS)[slot_of(i, name)]) for i, name in enumerate(names)}


def grain_map(side, *, height=None, vk_format=RGBA8, **header):
    """A grain map in little: a real one's header and level index, each level declaring its four
    bytes a texel, over placeholder bytes."""
    height = height or side
    raw = ktx2(vk_format, side, height, **header)
    for level in range(struct.unpack_from("<I", raw, 40)[0]):
        texels = max(1, side >> level) * max(1, height >> level)
        raw = with_level(raw, level, uncompressed=4 * texels)
    return raw


def grain_maps(names=(*BUILDING_GRAIN, *FLOOR_GRAIN)):
    return {name: grain_map(GRAIN_LAYOUTS[name][0]) for name in names}


def tinted(extent, factor, **named):
    """A part with one material of the base colour factor `factor`."""
    material_of_it = {"pbrMetallicRoughness": {"baseColorFactor": factor}, **named}
    return positioned(extent, materials=[material_of_it])


def volume(vk_format, texel, levels, *, width=16, height=8, depth=4, layers=0, faces=1,
           scheme=0):
    """A 3D KTX2 whose levels are stored as they are, each `texel` bytes a texel."""
    sizes = [texel * max(1, width >> level) * max(1, height >> level) * max(1, depth >> level)
             for level in range(levels)]
    header = struct.pack("<12s9I", KTX2_SIGNATURE, vk_format, 1, width, height, depth, layers,
                         faces, levels, scheme)
    offsets = itertools.accumulate(sizes[:-1], initial=80 + 24 * levels)
    index = b"".join(struct.pack("<3Q", offset, size, size)
                     for offset, size in zip(offsets, sizes))
    return header + bytes(32) + index + bytes(sum(sizes))


def fall_maps():
    return {name: volume(*layout) for name, layout in FALL_LAYOUTS.items()}


WINDOWS_PART = "tall-windows"
LEVELS = ("tall-window-near-a", "tall-window-near-b", "tall-window-near-c", "tall-window-middle",
          "tall-window-far")
# Five meshes with the glass, then five with the closed pane, under the same names.
WINDOW_MESHES = LEVELS * 2
OPEN, CLOSED = (0, 3, 4), (6, 8, 9)
# Column-major: one window as it was modelled, at 10 east; one of the wide size turned so that it
# looks east, at 20 east.
STRAIGHT = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 10.0, 0.0, 0.0, 1.0]
TURNED_WIDE = [0.0, 0.0, -1.0426, 0.0, 0.0, 1.0078, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0,
               20.0, 0.0, 0.0, 1.0]
# Every level mesh spans 0 to 1 east, 0 to 2 up and 0 to 3 south before its window's matrix.
WINDOWS_BOUNDS = {"min": [10.0, 0.0, -1.0426], "max": [23.0, 2.0156, 3.0]}
PLACED_TRIANGLES = 6  # Two windows of three levels, one triangle a level.
FIRST, SECOND = "part-5.window-00", "island.window-01"


def window_nodes(*windows, meshes=WINDOW_MESHES):
    """The nodes of the window part and its scene: each window's levels, then the top node that
    stands them."""
    nodes, tops = [], []
    for name, matrix, levels in windows:
        first = len(nodes)
        nodes += [{"name": meshes[mesh], "mesh": mesh} for mesh in levels]
        tops.append(len(nodes))
        nodes.append({"name": name, "matrix": list(matrix),
                      "children": list(range(first, len(nodes)))})
    return nodes, tops


def two_windows():
    return window_nodes((FIRST, STRAIGHT, OPEN), (SECOND, TURNED_WIDE, CLOSED))


def window_glb(nodes, tops, meshes=WINDOW_MESHES):
    return positioned(1, vertices=[(0, 0, 0), (1, 0, 0), (0, 2, 3)], accessor_max=[1, 2, 3],
                      nodes=nodes, scenes=[{"nodes": tops}], mesh_names=list(meshes))


def one_window(matrix=STRAIGHT, levels=OPEN, name=FIRST, meshes=WINDOW_MESHES):
    return window_glb(*window_nodes((name, matrix, levels), meshes=meshes), meshes=meshes)


def both_tiers(raw):
    return {tier: raw for tier in release.TIERS}


ROOFS_PART = "barrel-roofs"
ROOF_LEVELS = ("barrel-roof-near", "barrel-roof-middle", "barrel-roof-far")
# Column-major, but for its place: a roof as it was modelled, and one turned a quarter.
UNTURNED = (1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0)
QUARTER_TURN = (0, 0, 1, 0, 0, 1, 0, 0, -1, 0, 0, 0)


def roof(name, place, turn=UNTURNED):
    return name, [*turn, *place, 1]


def house_place(house):
    """Where the register stands `part-house`, a cube of one metre."""
    return [house + 3, 1, -(house + 3)]


def roof_on(house):
    east, up, south = house_place(house)
    return roof(f"part-{house}.roof-0", (east, up + 1, south))


# Every level mesh is a cube of one metre, and every roof stands one metre above its house: two
# on part-5, which stands on 8..9 east, 1..2 up and -8..-7 south, and one on each of 29 others.
OTHER_HOUSES = range(20, 49)
ROOFS = (roof("part-5.roof-0", (8, 2, -8)), roof("part-5.roof-1", (9, 2, -8), QUARTER_TURN),
         *(roof_on(house) for house in OTHER_HOUSES))
ROOFS_BOUNDS = {"min": [8, 2, -51], "max": [52, 3, -7]}
ROOF_TRIANGLES = 93  # 31 roofs of three levels, one triangle a level.
ROOF = "part-5.roof-0"


def roof_nodes(roofs=ROOFS):
    """The nodes of the roofs part, its scene and the names of its meshes: each roof's three
    levels with meshes of their own, then the top node that stands them."""
    nodes, tops, meshes = [], [], []
    for name, matrix in roofs:
        first = len(nodes)
        for level in ROOF_LEVELS:
            nodes.append({"name": level, "mesh": len(meshes)})
            meshes.append(level)
        tops.append(len(nodes))
        nodes.append({"name": name, "matrix": list(matrix),
                      "children": list(range(first, len(nodes)))})
    return nodes, tops, meshes


def roof_glb(nodes, tops, meshes):
    return positioned(1, nodes=nodes, scenes=[{"nodes": tops}], mesh_names=meshes)


def roofs_with(name=ROOF, matrix=ROOFS[0][1], roofs=ROOFS):
    """The roofs part whose first roof has `name` and `matrix`."""
    return roof_glb(*roof_nodes(((name, matrix), *roofs[1:])))


LANTERNS_PART = "stair-lanterns"
POSTED = tuple(f"stair-lantern-{distance}" for distance in ("near", "middle", "far"))
HEADS = tuple(f"stair-lantern-head-{distance}" for distance in ("near", "middle", "far"))
BRACKET = "stair-lantern-bracket"
# Turns about the upright axis, as quaternions: none, a quarter and a half.
AHEAD, QUARTER, HALF = [0, 0, 0, 1], [0, 0.5 ** 0.5, 0, 0.5 ** 0.5], [0, 1, 0, 0]


def lantern_node(mesh, number, turn=AHEAD, size=1):
    """A lantern's node. The lanterns stand in a row, three metres apart."""
    return {"name": f"{mesh}-{number:02}", "mesh": mesh, "translation": [3 * number, 5, 0],
            "rotation": list(turn), "scale": [size] * 3}


def lantern_nodes(tier):
    """The 87 lanterns of `tier`: each second one a head without a post and smaller, the first
    with a bracket, which reaches the other way, and the last turned a quarter."""
    nodes = [lantern_node(BRACKET, 1, HALF)]
    for number in range(1, 88):
        levels = POSTED if number % 2 else HEADS
        nodes += [lantern_node(mesh, number, QUARTER if number == 87 else AHEAD,
                               1 if number % 2 else 0.58)
                  for mesh in (levels if tier == "detail" else levels[-1:])]
    return nodes


# Every mesh is a cube of one metre from its node's place on. The bracket's half turn takes it to
# 2..3 east and -1..0 south, the last lantern's quarter turn takes that to -1..0 south.
LANTERNS_BOUNDS = {"min": [2, 5, -1], "max": [262, 6, 1]}
# One triangle a level, and one for the bracket.
LANTERN_TRIANGLES = {"detail": 3 * 87 + 1, "distance": 87 + 1}


def lantern_glb(nodes):
    """The lanterns part of `nodes`, whose meshes are given by their names."""
    meshes = sorted({node["mesh"] for node in nodes})
    return positioned(1, mesh_names=meshes,
                      nodes=[dict(node, mesh=meshes.index(node["mesh"])) for node in nodes])


def lantern_tiers():
    return {tier: lantern_glb(lantern_nodes(tier)) for tier in release.TIERS}


class Pieces(NamedTuple):
    """A part of pieces with levels in little: its kinds, each with a size and what its meshes'
    names begin with, how its nodes are named, the levels of each tier, and its row."""
    kinds: dict
    name: str
    levels: dict
    registered: dict
    each: int = 1                    # how many of each kind
    turned: str = ""                 # the kind that is turned a quarter
    without_place: tuple = ()        # the kinds whose names tell no place
    without_far: str = ""            # the kind that has no far level
    near_only: str = ""              # the kind that has no other level than the near one

    def nodes(self, tier):
        """The pieces in a row, two metres apart, kind by kind and level by level."""
        row = [(kind, *form) for kind, form in self.kinds.items() for _ in range(self.each)]
        return [{"name": self.name_of(kind, level, number), "mesh": meshes + level,
                 "translation": [2 * number, 5, 0], "scale": [size] * 3}
                | ({"rotation": QUARTER} if kind == self.turned else {})
                for number, (kind, size, meshes) in enumerate(row)
                for level in self.levels[tier] if (kind, level) != (self.without_far, "far")
                and (kind != self.near_only or level == "near")]

    def name_of(self, kind, level, number):
        if kind in self.without_place:
            return f"{kind}-{level}"
        return self.name.format(kind=kind, level=level, number=number)

    def tiers(self):
        return {tier: lantern_glb(self.nodes(tier)) for tier in release.TIERS}


ALL_LEVELS = ("near", "middle", "far")
PIECES = {
    "flight-steps": Pieces(
        {kind: (0.55, "stair-lantern-") for kind in ("step", "walked", "post", "bars", "rail")},
        "{kind}-{level}-0-{number}--3.88", {"detail": ALL_LEVELS, "distance": ("middle", "far")},
        {"bounds": {"min": [0, 5, 0], "max": [8.55, 5.55, 0.55]},
         "triangles": {"detail": 15, "distance": 10}}),
    "city-lamps": Pieces(
        {"street": (1, "stair-lantern-"), "head": (1.6, "stair-lantern-head-"),
         "bridge": (0.72, "stair-lantern-")},
        "city-lamp-{kind}-{level}-{number:03}", {"detail": ALL_LEVELS, "distance": ALL_LEVELS},
        {"bounds": {"min": [0, 5, 0], "max": [4.72, 6.6, 1.6]}, "triangles": 9}),
    # A quarter turn takes a cube to the north of its place.
    "stair-rails": Pieces(
        dict.fromkeys(("post", "bars", "rail"), (0.55, "stair-lantern-")),
        "{kind}-{level}-6-0-{number}", {"detail": ALL_LEVELS, "distance": ("middle", "far")},
        {"bounds": {"min": [0, 5, -0.55], "max": [4.55, 5.55, 0.55]},
         "triangles": {"detail": 9, "distance": 6}}, turned="post"),
    "side-rails": Pieces(
        dict.fromkeys(("bay", "end", "tip"), (0.55, "stair-lantern-")),
        "{kind}-{level}-6-0-{number}", {"detail": ALL_LEVELS, "distance": ("middle", "far")},
        {"bounds": {"min": [0, 5, -0.55], "max": [4.55, 5.55, 0.55]},
         "triangles": {"detail": 7, "distance": 4}}, turned="bay", near_only="tip"),
    "short-steps": Pieces(
        {"short": (0.55, "stair-lantern-")},
        "{kind}-{level}-0-{number}", {"detail": ALL_LEVELS, "distance": ("middle", "far")},
        {"bounds": {"min": [0, 5, 0], "max": [2.55, 5.55, 0.55]},
         "triangles": {"detail": 6, "distance": 4}}, each=2),
    "roof-garden": Pieces(
        dict.fromkeys(("kerb", "strip", "soil", "moss", "parapet", "seat", "hatch", "paving",
                       "stud"), (0.55, "stair-lantern-")),
        "{kind}-{level}-edge-0-0.{number}",
        {"detail": ALL_LEVELS, "distance": ("middle", "far")},
        {"bounds": {"min": [0, 5, -0.55], "max": [16.55, 5.55, 0.55]},
         "triangles": {"detail": 26, "distance": 17}},
        turned="stud", without_place=("hatch", "paving"), without_far="stud"),
    "great-doors": Pieces(
        {"great-door": (0.74, "stair-lantern-"), "city-lamp-wall": (2.18, "stair-lantern-"),
         "lift-leaf": (2.36 / 5.88, "stair-lantern-")},
        "{kind}-{level}-{number:03}", {"detail": ALL_LEVELS, "distance": ALL_LEVELS},
        {"bounds": {"min": [0, 5, -0.74], "max": [4 + 2.36 / 5.88, 7.18, 2.18]}, "triangles": 9},
        turned="great-door"),
}
R10_PIECES = ("flight-steps", "city-lamps")
R11_PIECES = ("stair-rails", "short-steps", "roof-garden")
R12_PIECES = ("great-doors",)
R13_PIECES = ("side-rails",)


DOMES_PART = "house-domes"
DOME_MESHES = (*(f"house-dome-{distance}" for distance in ALL_LEVELS for _ in range(2)),
               "house-dome-pane")
DOMED_HOUSE = "rc-04-reservoir-towers"  # On 2..3 east, 1..2 up and -2..-1 south.
DOME, SECOND_DOME = "house-dome-rc-04", "house-dome-rc-04-1"
# Each dome's foot and size. The first stands on its house, the second twenty metres east of it.
DOMES = {DOME: ((2, 2, -2), 1), SECOND_DOME: ((22, 2, -2), 0.5)}
PANE = f"{DOMED_HOUSE}.window-40"
TOWER_DOMES_PART = "tower-domes"
# In the last places among the parts, the first on 187..188 east, 1..2 up and -187..-186 south, the
# second one metre further east and north.
WORKS_HOUSE, RC_HOUSE = "works-01-inlet-lantern", "rc-05-lower-lantern"
TOWER, SECOND_TOWER = "tower-dome-01", "tower-dome-02"
RC_TOWER, WORKS_TOWER = "tower-dome-rc-05", "tower-dome-works-01"
TOWERS = {TOWER: ((60, 2, -2), 0.5), SECOND_TOWER: ((70, 2, -2), 0.4),
          RC_TOWER: ((189, 3, -188), 1), WORKS_TOWER: ((190, 2, -187), 2)}
WORKS_PANE = f"{WORKS_HOUSE}.window-00"
DOMES_BUILT = {DOMES_PART: len(DOMES), TOWER_DOMES_PART: len(TOWERS)}


def pane_matrix(foot, size, side, radius=6.27, up=1, scale=0.43):
    """The pane in the middle of one of the twenty sides of a dome's drum, looking outward."""
    turn = (side + 0.5) * math.tau / 20
    sin, cos = math.sin(turn), math.cos(turn)
    wide = scale * size
    return [wide * cos, 0, -wide * sin, 0, 0, wide, 0, 0, wide * sin, 0, wide * cos, 0,
            foot[0] + size * radius * sin, foot[1] + size * up, foot[2] + size * radius * cos, 1]


def dome_nodes(domes=None, radius=6.27):
    """The nodes of the domes' part by name, each dome's levels in its `children`. The meshes are
    given by their names, those of one level told apart by their place among DOME_MESHES."""
    nodes = {}
    for number, (name, (foot, size)) in enumerate((domes or DOMES).items()):
        matrix = [size, 0, 0, 0, 0, size, 0, 0, 0, 0, size, 0, *foot, 1]
        nodes[name] = {"name": name, "matrix": matrix,
                       "children": [{"name": level, "mesh": mesh}
                                    for mesh, level in enumerate(DOME_MESHES[:-1])]}
        for side in range(20):
            pane = f"{DOMED_HOUSE}.window-{40 + 20 * number + side}"
            nodes[pane] = {"name": pane, "mesh": 6,
                           "matrix": pane_matrix(foot, size, side, radius=radius)}
    return nodes


def tower_nodes(towers=None):
    """The nodes of the towers' domes by name, as dome_nodes: only those of the works have panes."""
    towers = towers or TOWERS
    nodes = {name: node for name, node in dome_nodes(towers).items() if name in towers}
    for name, (foot, size) in towers.items():
        if name == WORKS_TOWER:
            for side in range(20):
                pane = f"{WORKS_HOUSE}.window-{side:02}"
                nodes[pane] = {"name": pane, "mesh": 6, "matrix": pane_matrix(foot, size, side)}
    return nodes


def with_real_triangles(raw, material="Works | Bronze"):
    """`raw`, whose one triangle names its corners and has a material."""
    doc, blob = json_and_blob(raw)
    doc["bufferViews"].append({"buffer": 0, "byteOffset": len(blob), "byteLength": 6})
    blob += struct.pack("<3H", 0, 1, 2)
    doc["buffers"][0]["byteLength"] = len(blob)
    doc["accessors"][1] = {"bufferView": len(doc["bufferViews"]) - 1, "componentType": 5123,
                           "type": "SCALAR", "count": 3}
    doc["materials"] = [{"name": material}]
    for mesh in doc["meshes"]:
        for primitive in mesh["primitives"]:
            primitive["material"] = 0
    return packed_glb(doc, blob)


def dome_glb(tops, loose=(), meshes=DOME_MESHES):
    """The domes' part whose scene holds `tops`, and beside them the `loose` nodes it does not."""
    flat, shown = [], []
    for top in tops:
        held = top.get("children", [])
        first = len(flat)
        flat += held
        shown.append(len(flat))
        flat.append(top | ({"children": list(range(first, first + len(held)))} if held else {}))
    return positioned(1, nodes=[*flat, *loose], scenes=[{"nodes": shown}], mesh_names=meshes)


def cube_through(matrix):
    """The corners of a cube of one metre through the column-major `matrix`."""
    return [[sum(matrix[4 * column + axis] * value for column, value in enumerate((*corner, 1)))
             for axis in range(3)] for corner in itertools.product((0, 1), repeat=3)]


def domes_registered(nodes):
    """The row of a domes' part of `nodes`: every mesh is a cube of one metre and one triangle."""
    corners = [corner for node in nodes for corner in cube_through(node["matrix"])]
    return {"bounds": {side: [extreme(axis) for axis in zip(*corners)]
                       for side, extreme in (("min", min), ("max", max))},
            "triangles": sum(len(node.get("children", "1")) for node in nodes)}


def json_and_blob(raw):
    size, = struct.unpack_from("<I", raw, 12)
    return json.loads(raw[20:20 + size]), raw[28 + size:]


def with_mesh_spanning(raw, mesh, low, high, material=None):
    """`raw` whose mesh number `mesh` has vertices of its own, from `low` to `high`."""
    doc, blob = json_and_blob(raw)
    vertices = [low, (high[0], low[1], low[2]), (low[0], high[1], high[2])]
    doc["bufferViews"].append({"buffer": 0, "byteOffset": len(blob), "byteLength": 36})
    blob += struct.pack("<9f", *itertools.chain(*vertices))
    doc["buffers"][0]["byteLength"] = len(blob)
    doc["accessors"].append({"bufferView": len(doc["bufferViews"]) - 1, "componentType": 5126,
                             "type": "VEC3", "count": 3, "min": list(low), "max": list(high)})
    position = len(doc["accessors"]) - 1
    looks = {} if material is None else {"material": material}
    doc["meshes"][mesh]["primitives"] = [{"attributes": {"POSITION": position}, "indices": 1}
                                         | looks]
    return packed_glb(doc, blob)


def added_row(put, part, tiers, registered):
    """The register's row of `part`, one beside the 191, whose files are `tiers`."""
    row = {"id": part, "translation": registered.get("translation", [0, 0, 0]),
           "bounds": registered["bounds"]}
    triangles = registered["triangles"]
    for tier, raw in tiers.items():
        name = f"modules/{tier}/{part}.glb"
        row[tier] = dict(put(name, raw), file="../" + name,
                         triangles=triangles[tier] if isinstance(triangles, dict) else triangles)
    return row


class SyntheticCity(unittest.TestCase):
    """Builds a complete synthetic release in the shape of a compressed one: KTX2 maps and
    images, and maps.json naming each map's colour space. Its steam plume images are PNG, which
    the audits allow."""

    DRAFT = "2c4e6706-r8-draft"

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()

    def build(self, *, rc04=None, registered_rc04=None, maps=None, bindings=None, first=None,
              models=None, roofs=None, exclusions=None, sums=None, form=None, reliefs=None,
              fall=None, grains=None, windows=None, registered_windows=None,
              barrel_roofs=None, registered_barrel_roofs=None, lanterns=None,
              registered_lanterns=None, levelled=None, registered_levelled=None, renamed=None,
              domes=None, registered_domes=None, tower_domes=None, registered_tower_domes=None,
              named=()):
        """Writes the city and returns its Version, pinned on its own bytes. `rc04` is the detail
        file on disk (a KTX2 one by default); the register names `registered_rc04`, which
        defaults to those same bytes. `maps` names the shared maps and their bytes (R6 has 37),
        `bindings` replaces what maps.json declares for a map, `first` replaces the tiers of the
        part that binds every map, and `models` replaces part files by path. `form` is the Version
        whose rules judge the city (R6's by default). `reliefs` names the maps that maps.json lists
        and no model names, `grains` its grain maps, listed alike, and `fall` the files of
        water/fall. `windows` holds the window part's file of each tier, and `registered_windows`
        replaces its registered bounds or triangle count; `barrel_roofs` and
        `registered_barrel_roofs` do the same for the roofs part, `lanterns` and
        `registered_lanterns` for the stair lanterns'. `levelled` holds the files of the parts of
        pieces with levels by part, and `registered_levelled` what their rows say. `domes` holds the
        files of the domes' part, `registered_domes` its whole row. `renamed` registers any added
        part under another part ID."""
        city = self.root / f"city-{len(list(self.root.iterdir()))}"
        self.city = city
        pins = {}

        def put(name, value):
            raw = value if isinstance(value, bytes) else json.dumps(value).encode()
            path = city / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(raw)
            pins[name] = digest(raw)
            return {"sha256": digest(raw), "bytes": len(raw)}

        maps = maps or compressed_maps()
        manifest = {}
        for index, (key, raw) in enumerate(maps.items()):
            slot = slot_of(index, key)
            declared = (bindings or {}).get(key, {slot: declared_space(slot)})
            manifest[key] = dict(put("modules/maps/" + key, raw), file="maps/" + key,
                                 bindings=declared)
        for key, raw in (reliefs or {}).items():
            declared = (bindings or {}).get(key, RELIEF_BINDING)
            manifest[key] = dict(put("modules/maps/" + key, raw), file="maps/" + key,
                                 bindings=declared)
        for key, raw in (grains or {}).items():
            declared = (bindings or {}).get(key, GRAIN_LAYOUTS[key][1])
            manifest[key] = dict(put("modules/maps/" + key, raw), file="maps/" + key,
                                 bindings=declared)
        put(release.MAPS, manifest)
        for name, raw in (fall or {}).items():
            put(name, raw)
        ids = ["rc-70-quays", "island", "rc-04-reservoir-towers",
               *(f"part-{i}" for i in range(186 - len(named))), *named, *STEAM_PARTS]
        bound = [*shared_materials(maps), material("baseColorTexture", len(maps))]
        whole = {tier: positioned(extent, maps, embedded=ktx2(BC7_COLOUR), mime="image/ktx2",
                                  materials=bound) for tier, extent in TIER_EXTENTS}
        steam = {f"modules/{tier}/{part}.glb": positioned(
            extent, embedded=PNG, materials=[material("baseColorTexture", 0)])
            for tier, extent in TIER_EXTENTS for part in STEAM_PARTS}
        models = steam | (models or {})
        rows, distance = [], {}
        measured = rc04 or embedded_ktx2(ktx2(BC7_COLOUR), "baseColorTexture", "emissiveTexture")
        registered = registered_rc04 if registered_rc04 is not None else measured
        for i, key in enumerate(ids):
            translation = [i, 1, -i]
            row = {"id": key, "translation": translation,
                   "bounds": {"min": translation, "max": [v + 1 for v in translation]}}
            for tier, extent in TIER_EXTENTS:
                name = f"modules/{tier}/{key}.glb"
                if i == 0:
                    raw = (first or {}).get(tier) or whole[tier]
                elif name == RC04:
                    raw = measured
                else:
                    raw = models.get(name) or positioned(extent)
                record = put(name, raw)
                if name == RC04:
                    record = {"sha256": digest(registered), "bytes": len(registered)}
                row[tier] = dict(record, file="../" + name, triangles=1)
            distance[key] = {"min": translation, "max": [v + 2 for v in translation]}
            rows.append(row)
        added = ((WINDOWS_PART, windows, registered_windows,
                  {"bounds": WINDOWS_BOUNDS, "triangles": PLACED_TRIANGLES}),
                 (ROOFS_PART, barrel_roofs, registered_barrel_roofs,
                  {"bounds": ROOFS_BOUNDS, "triangles": ROOF_TRIANGLES}),
                 (LANTERNS_PART, lanterns, registered_lanterns,
                  {"bounds": LANTERNS_BOUNDS, "triangles": LANTERN_TRIANGLES}),
                 (DOMES_PART, domes, registered_domes, {}),
                 (TOWER_DOMES_PART, tower_domes, registered_tower_domes, {}),
                 *((part, tiers, (registered_levelled or {}).get(part), PIECES[part].registered)
                   for part, tiers in (levelled or {}).items()))
        for part, tiers, changed, as_built in added:
            if tiers:
                registered = as_built | (changed or {})
                part = (renamed or {}).get(part, part)
                rows.append(added_row(put, part, tiers, registered))
                distance[part] = registered["bounds"]
        flow = put(release.FLOW, positioned(1, triangles=134984))
        water = put(release.WATER, {
            "asset": dict(flow, file="flow.glb", translation=[0, 0, 0], triangles=134984,
                          external=[], embedded=[]),
            "instances": 1, "collision": False, "navigation": False, "picking": False,
            "runtime_shader_verified": False, "sheets": {"RC22 | West": {}, "RC22 | East": {}}})
        put(release.CHECKPOINTS, {})
        put("heights.bin", b"floor")
        placement = put(release.PLACEMENT, {"parts": rows})
        collision = {
            "auto_generate_from_render_mesh": False, "verified_in_engine": False,
            "exclude_collision_navigation_and_picking": exclusions or R6_EXCLUSIONS,
            "quays_excluded_material_indices": list(range(9, 17)),
            "quays_candidate_floor_material_indices": [8],
        }
        register = put(release.RC_REGISTER, {
            "parts": rows, "placement_sha256": placement["sha256"],
            "maps_sha256": pins[release.MAPS], "water_sha256": water["sha256"],
            "retired": release.RETIRED, "collision": collision})
        readme = put(release.RC_README, b"r6")
        if roofs is None:
            roofs = [roof_row("part-5", rows[8]["translation"]),
                     roof_row("west-arcade-slab", [-31, 7, 70], extent=15)]
        table = put(release.TABLE, ("(\n    table: (\n        deck: (size_m: (1200, 800), "
                                    "top_alt_m: 1600, thickness_m: 40),\n    ),\n"
                                    "    roofs: [\n" + "\n".join(roofs) + "\n    ],\n)\n")
                    .encode())
        put(release.SUMS, release.checksum_bytes(dict(pins)))
        form = form or release.R6_KTX2
        return form._replace(
            map_count=form.map_count or len(manifest),
            pins={k: pins[k] for k in (release.PLACEMENT, release.FLOW, release.MAPS,
                                       release.WATER, release.CHECKPOINTS, "heights.bin",
                                       *(name for name in form.fall_maps if name in pins))},
            register=register["sha256"], register_size=register["bytes"],
            readme=readme["sha256"], table=table["sha256"],
            distance_bounds=digest(json.dumps(distance, sort_keys=True).encode()),
            canal={"island": rows[1]["detail"]["sha256"],
                   "rc-70-quays": rows[0]["detail"]["sha256"]},
            exclusions=tuple(exclusions or R6_EXCLUSIONS), sums=sums or pins[release.SUMS])

    def refuse(self, reason, version=None):
        version = version or self.build()
        with self.assertRaisesRegex(ValueError, reason):
            release.check_rc09(self.city, version=version)

    def check_draft(self):
        return release.check_rc09(self.city, version=release.draft_version(self.city))

    def refuse_draft(self, reason):
        with self.assertRaisesRegex(ValueError, reason):
            self.check_draft()

    def run_main(self, *options):
        argv = ["check", str(self.city), "--version", self.DRAFT, *options]
        with patch("sys.argv", argv), patch("sys.stdout", new_callable=io.StringIO) as out, \
                patch("sys.stderr", new_callable=io.StringIO) as errors:
            return release.main(), out.getvalue(), errors.getvalue()


class R6Ktx2Release(SyntheticCity):
    """A complete synthetic compressed R6: the pinned register names every part file by its own
    bytes, and the pins, table roofs and positions are those files'."""

    def test_the_compressed_release_passes(self):
        version = self.build()
        self.assertEqual(release.check_rc09(self.city, version=version), version.sums)

    def test_a_part_is_refused_where_the_register_names_other_bytes(self):
        other = embedded_ktx2(ktx2(BC7_DATA), "occlusionTexture")
        self.refuse("mismatch", self.build(registered_rc04=other))

    def test_one_changed_byte_of_a_part_is_refused(self):
        version = self.build()
        path = self.city / RC04
        changed = bytearray(path.read_bytes())
        changed[-1] ^= 0xff
        path.write_bytes(bytes(changed))
        self.refuse("SHA256 mismatch", version)

    def test_no_replacement_exception_is_left(self):
        self.assertNotIn("replaced", release.Version._fields)
        for name in ("shipped", "R2", "R2_PINS", "R2_REPLACED"):
            with self.subTest(name=name):
                self.assertFalse(hasattr(release, name), name)

    def test_accessor_extrema_the_vertices_do_not_reach_are_refused(self):
        maps = list(compressed_maps())
        short = positioned(1, maps, vertices=[(0, 0, 0), (0.5, 0, 0), (0, 1, 1)],
                           accessor_max=[1, 1, 1], materials=map_materials())
        self.refuse("POSITION extrema", self.build(first={"detail": short}))

    def test_nonfinite_positions_are_refused(self):
        broken = positioned(1, list(compressed_maps()), materials=map_materials(),
                            vertices=[(0, 0, 0), (1, 0, 0), (0, 1, float("nan")), (0, 1, 1)])
        self.refuse("nonfinite POSITION", self.build(first={"detail": broken}))

    def test_flow_positions_are_decoded_too(self):
        version = self.build()
        flow = positioned(1, triangles=134984, vertices=[(0, 0, 0), (0.5, 0, 0), (0, 1, 1)],
                          accessor_max=[1, 1, 1])
        (self.city / release.FLOW).write_bytes(flow)
        water = json.loads((self.city / release.WATER).read_bytes())
        water["asset"].update(sha256=digest(flow), bytes=len(flow))
        raw = json.dumps(water).encode()
        (self.city / release.WATER).write_bytes(raw)
        self.refuse("POSITION extrema", version._replace(pins=dict(
            version.pins, **{release.FLOW: digest(flow), release.WATER: digest(raw)})))

    def test_a_table_roof_off_its_part_is_refused(self):
        version = self.build()
        rows = json.loads((self.city / release.PLACEMENT).read_bytes())["parts"]
        translation = rows[8]["translation"]
        for roof in (roof_row("part-5", translation, alt=1600 + translation[1] + 1.5),
                     roof_row("part-5", translation, foot=1590.0),
                     roof_row("part-5", [translation[0] + 1, *translation[1:]])):
            with self.subTest(roof=roof):
                self.refuse("table roof part-5", self.build(roofs=[roof]))
        self.assertTrue(version.sums)

    def test_tiles_of_a_part_overlap_it_within_one_grid_cell(self):
        def tile(west, north, east, south, foot=1601.0, alt=1601.5):
            return (f"        (place: None, footprint: (min: ({west}, {north}), max: ({east}, "
                    f"{south})), foot_alt_m: {foot:.2f}, alt_m: {alt:.2f}), // part-5")

        # part-5 stands on 16..18 east and -16..-14 south in half-metres.
        inside = tile(16, -16, 18, -14)
        version = self.build(roofs=[inside, tile(17, -17, 18, -15)])
        self.assertEqual(release.check_rc09(self.city, version=version), version.sums)
        for far in (tile(19, -16, 21, -14), tile(16, -13, 18, -11), tile(16, -16, 37, -14),
                    tile(16, -16, 18, -14, foot=1600.0), tile(16, -16, 18, -14, alt=1602.5)):
            with self.subTest(far=far):
                self.refuse("table roof part-5", self.build(roofs=[inside, far]))

    def test_a_table_roof_over_an_excluded_part_is_refused(self):
        rows = [roof_row("part-5", [8, 1, -8])]
        self.refuse("excluded part part-5", self.build(
            roofs=rows, exclusions=[*R6_EXCLUSIONS, "detail/part-5"]))

    def test_a_table_roof_naming_no_part_is_refused(self):
        self.refuse("table roof names no part nothing-here",
                    self.build(roofs=[roof_row("nothing-here", [8, 1, -8])]))

    def test_an_unparsed_table_roof_is_refused(self):
        self.refuse("unparsed table roof",
                    self.build(roofs=["        (place: None, footprint: oops), // part-5"]))

    def test_the_sums_pin_is_required(self):
        self.refuse("SHA256SUMS pin", self.build(sums="0" * 64))

    def test_the_original_version_refuses_r6(self):
        self.build()
        with self.assertRaisesRegex(ValueError, "SHA256 mismatch"):
            release.check_rc09(self.city)

    def test_the_r6_ktx2_pins_are_fixed(self):
        r6 = release.R6_KTX2
        self.assertEqual(r6.name, "2c4e6706-r6-ktx2")
        self.assertEqual(r6.pins[release.PLACEMENT],
                         "ae0aecafed401cb86076dab64110be49a673330498b01e96058a9359b08582ef")
        self.assertEqual(r6.pins["heights.bin"],
                         "2f2b9d769af5281ca03a279cafc0e9b18abcc7b7be727865bd11c66f421bdc1e")
        self.assertEqual(r6.pins[release.MAPS],
                         "7d580a16c1bfe92e8ddeda51c70d97c30fe546eb4aa55061a65f6b655ccd744b")
        self.assertEqual((r6.register, r6.register_size),
                         ("ff1b21985ef2ead356ba27dfb3a7a7b43918a8ca72c231d5dcd6bde743cb165a",
                          158967))
        self.assertEqual(r6.sums,
                         "5890c0dd8ecdc581ad649185359a39ff4f216719415d44e386fab1e35cc01873")
        self.assertEqual(dict(r6.canal), {
            "island": "2d56203970e14f415aad0d32c92394e8ee5c6bda09f743d254daa63ce4f6a852",
            "rc-70-quays": "d1ebec320407e8e2bb58de6ea0eea20a04ab91840a7a3bc6e9c94a0322873550",
        })
        self.assertEqual((r6.model_audit, r6.map_audit, r6.table_audit),
                         (release.ktx2_model, release.ktx2_map, release.roofs_on_placement))

    def test_r6_keeps_the_maps_water_table_readme_bounds_and_exclusions_of_r5a(self):
        r6 = release.R6_KTX2
        changed = (release.PLACEMENT, "heights.bin")
        self.assertEqual(
            {name: sha256 for name, sha256 in r6.pins.items() if name not in changed}, {
                release.FLOW: "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58",
                release.WATER: "805dae3866d6a748ec447b0644b31e123fc0cb992629a3ce9d11e808cbac3b28",
                release.CHECKPOINTS:
                    "faa31ef85e7d35c555db093b0fb4a30eed088ae02ef82cbdd9dda7f19d3d32e4",
                release.MAPS: "7d580a16c1bfe92e8ddeda51c70d97c30fe546eb4aa55061a65f6b655ccd744b",
            })
        self.assertEqual(r6.canal["rc-70-quays"],
                         "d1ebec320407e8e2bb58de6ea0eea20a04ab91840a7a3bc6e9c94a0322873550")
        self.assertEqual(r6.table, release.RC_TABLE)
        self.assertEqual(r6.readme, release.RC_README_PIN)
        self.assertEqual(r6.distance_bounds,
                         "2a2956c3f0c1e9f54b1bcb7703a697e39a4900ee43e53705e84b68c2741df2e2")
        self.assertEqual(list(r6.exclusions), R6_EXCLUSIONS)

    def test_the_r7_ktx2_pins_are_fixed(self):
        r7 = release.R7_KTX2
        self.assertEqual(r7.name, "2c4e6706-r7-ktx2")
        self.assertEqual(r7.pins[release.PLACEMENT],
                         "0528dcd3ffba0f56ab3bc39a53f77ca4e8194c222784a74c70aa10f02d6dd5cf")
        self.assertEqual(r7.pins[release.MAPS],
                         "bdea2700a08d2afb84e2c09104760b02a1cea5dd49ea409b7e3a197875b244f3")
        self.assertEqual((r7.register, r7.register_size),
                         ("6fde3a20981fd43d621655ecca280d5c02483d11b51a9d55e5801418c7f11bb9",
                          158967))
        self.assertEqual(r7.sums,
                         "d063ae5f5cc1b1c4f6da033f9795c293138bfb532f682de6bb2e3a4821ffa1ce")
        self.assertEqual(dict(r7.canal), {
            "island": "d160a202b08a004ff3bdd44f45fc101493fdecd4618cd71cb5c70e783842812a",
            "rc-70-quays": "d1ebec320407e8e2bb58de6ea0eea20a04ab91840a7a3bc6e9c94a0322873550",
        })
        self.assertEqual((r7.map_count, r7.file_count), (38, 430))

    def test_r7_keeps_the_floor_water_table_readme_bounds_exclusions_and_audits_of_r6(self):
        r6, r7 = release.R6_KTX2, release.R7_KTX2
        changed = {release.PLACEMENT, release.MAPS}
        self.assertEqual(
            {name for name in r6.pins.keys() | r7.pins.keys()
             if r6.pins.get(name) != r7.pins.get(name)}, changed)
        for field in ("register_size", "readme", "table", "distance_bounds", "exclusions",
                      "model_audit", "map_audit", "table_audit"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r7, field), getattr(r6, field))

    def test_the_r8_ktx2_pins_are_fixed(self):
        r8 = release.R8_KTX2
        self.assertEqual(r8.name, "2c4e6706-r8-ktx2")
        self.assertEqual(r8.pins[release.PLACEMENT],
                         "c02f06cb59eef6eb316870d3d43ac1e4df0040402b75871677a7c487747276f2")
        self.assertEqual(r8.pins[release.MAPS],
                         "8fc0a2d7e46a6e09921507f07bd0b47df6fef26e679ad78af010f4427e800970")
        self.assertEqual(r8.pins["heights.bin"],
                         "9c9e82f7c53e113a714d51e49fbf792aacc246042755d293ee56c1644c67f6a6")
        self.assertEqual((r8.register, r8.register_size),
                         ("1897f39a470192e59a3c69fb91b1ee9c5e355cb9d58e07860ed2326a4a5b31d1",
                          158930))
        self.assertEqual(r8.table,
                         "04133c4f2913c152eff6ff476f61bd1b856bbfb63e0ba5cec01d76a12944c95f")
        self.assertEqual(r8.distance_bounds,
                         "2007f46637140b18372234ca30f52d9fee646af3eedcf1bd867bedc3217454b2")
        self.assertEqual(r8.sums,
                         "86f68e6f3d46d3e2c1f08d47d2029494050070203d9b4d6114041b459e171e23")
        self.assertEqual(dict(r8.canal), {
            "island": "722a0fabad2741b76d640b0e6fe5fd57e08882d919b465173e0423c6a3544286",
            "rc-70-quays": "d1ebec320407e8e2bb58de6ea0eea20a04ab91840a7a3bc6e9c94a0322873550",
        })
        self.assertEqual((r8.map_count, r8.file_count), (51, 443))

    def test_r8_keeps_the_water_readme_and_exclusions_of_r7_and_is_judged_by_r8s_form(self):
        r7, r8 = release.R7_KTX2, release.R8_KTX2
        self.assertEqual(
            {name for name in r7.pins.keys() | r8.pins.keys()
             if r7.pins.get(name) != r8.pins.get(name)},
            {release.PLACEMENT, release.MAPS, "heights.bin"})
        for field in ("readme", "exclusions", "map_audit", "table_audit"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r8, field), getattr(r7, field))
        for field in ("map_limit", "part_boxes", "tier_places", "model_audit"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r8, field), getattr(release.R8_FORM, field))

    def test_the_r8e1_ktx2_pins_are_fixed(self):
        r8e1 = release.R8E1_KTX2
        self.assertEqual(r8e1.name, "2c4e6706-r8e1-ktx2")
        self.assertEqual({name: r8e1.pins[name] for name in r8e1.pins
                          if r8e1.pins[name] != release.R8_KTX2.pins.get(name)}, {
            release.PLACEMENT: "c714d59311f9904ce129e258aa8880fb45ec448de0ba62c9597bc4f941da3588",
            release.MAPS: "326b51d51221eca953d69a953b7498fc7812253173e35592e077a984df7cd9f1",
            "water/fall/lamp-reach.ktx2": "74a935563ec4287c2e698c5ac80aa6dc72494e5e837ea2a11dabc15678a7f192",
            "water/fall/plumes.ktx2": "73264b28e06592d15723fca347756f145778f086e0c26f472360e9fec29f8950",
            "water/fall/shreds.ktx2": "f80ddbd9eeb018802923f2cedbe41609e10371fd8eac5353b942e27052eddc8a",
            "water/fall/stone-distance.ktx2": "31bfdb4e57187cfe211ecb77c84d6ce041a9d1d58c4b488f1edabda05be59cfa",
            "water/fall/web.ktx2": "97197155f703d331fcc8f223e10147b1c912aa1e35d782393a9510c772adfe92",
        })
        self.assertEqual((r8e1.register, r8e1.register_size),
                         ("1557caca2d2294f56873bbd959e3703ce6924d3e709faeb0eeff3f9bedad18b1",
                          158928))
        self.assertEqual(r8e1.sums,
                         "f7877101b06e3be7ce123e0c433386b5753f0c1014d910da48fd0f38c65b8401")
        self.assertEqual(dict(r8e1.canal), {
            "island": "be237b324ef416b1f5b1e6212cc9ca58183cd2c32343195dcf1e90cfb11bdfa9",
            "rc-70-quays": "7a183bca0230d003636dbfd534c11a96bef201d077471a4f8a6345285efbf366",
        })
        self.assertEqual((r8e1.map_count, r8e1.file_count), (64, 461))

    def test_r8e1_keeps_the_places_floor_and_table_of_r8_and_is_judged_by_r8es_form(self):
        r8, r8e1 = release.R8_KTX2, release.R8E1_KTX2
        self.assertFalse(r8.pins.keys() - r8e1.pins.keys())
        for field in ("readme", "table", "distance_bounds", "exclusions"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r8e1, field), getattr(r8, field))
        for field in ("relief_families", "fall_maps", "map_limit", "part_boxes", "tier_places",
                      "model_audit", "map_audit", "table_audit"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r8e1, field), getattr(release.R8E_FORM, field))

    def test_the_r9_ktx2_pins_are_fixed(self):
        r9 = release.R9_KTX2
        self.assertEqual(r9.name, "2c4e6706-r9-ktx2")
        self.assertEqual({name: r9.pins[name] for name in r9.pins
                          if r9.pins[name] != release.R8E1_KTX2.pins.get(name)}, {
            release.PLACEMENT: "1568e6132b3dc9c7ca262664b122c164e4d45f6d910e87c0b40724fc5bf6505c",
            release.MAPS: "3daebc9457b0c8e759180ae1458166501f9f654338108a421dcccb76f7378971",
        })
        self.assertEqual((r9.register, r9.register_size),
                         ("66916b813f8c5b7dc93dc28ae6058d133eeabb7713a844786614653788b7279c",
                          161353))
        self.assertEqual(r9.distance_bounds, R9_DISTANCE_BOUNDS)
        self.assertEqual(r9.sums,
                         "ed9ef063d97e8c8c54e7fc18fcc5c1ceb5000168dafaf867b563942c660f78d2")
        self.assertEqual(r9.table,
                         "5a5a67acad06560eed893ff22d9055d8636226c9c66f99828a5afdb870accecf")
        self.assertEqual(dict(r9.canal), {
            "island": "ccf886b3bb8f7abbefab4ad12c0dc3469741a8651797a2edd7ce05c4a9336459",
            "rc-70-quays": "6046717d594c9cb15001c2234bc566e1bf1cc26849896ae2b7bd81a0d78c03e1",
        })
        self.assertEqual((r9.map_count, r9.part_count, r9.file_count), (117, 194, 520))

    def test_r9_keeps_the_floor_and_water_of_r8e1_and_is_judged_with_stair_lanterns(self):
        r8e1, r9 = release.R8E1_KTX2, release.R9_KTX2
        own = {release.PLACEMENT, release.MAPS}
        self.assertEqual({name: pin for name, pin in r8e1.pins.items() if name not in own},
                         {name: pin for name, pin in r9.pins.items() if name not in own})
        for field in ("readme", "exclusions"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r9, field), getattr(r8e1, field))
        for field in ("window_part", "roof_part", "lantern_part", "relief_families", "fall_maps",
                      "map_limit", "part_boxes", "tier_places", "model_audit", "map_audit",
                      "table_audit"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r9, field),
                                 getattr(release.R8E_LANTERNS_FORM, field))

    def test_the_r10_ktx2_pins_are_fixed(self):
        r9, r10 = release.R9_KTX2, release.R10_KTX2
        self.assertEqual(r10.name, "2c4e6706-r10-ktx2")
        self.assertEqual({name: r10.pins[name] for name in r10.pins
                          if r10.pins[name] != r9.pins.get(name)}, {
            release.PLACEMENT: "32b2bc2bbbdeac680dd4b5d2399851604abf190e02bdfe08a2ee8ba807b80244",
            release.MAPS: "89e692434e5dc99f776b5e4cc4d029717a6510512bcc434cb23983d1a5888ffe",
        })
        self.assertEqual((r10.register, r10.register_size),
                         ("e06948a85fa4eed3404a6fbe8a2407154a1a8913e667b0a78b846a0ae73a0b2c",
                          162988))
        self.assertEqual(r10.distance_bounds,
                         "115dca9d129398fb810838c84217df350126b77bbfaf68218c6a2ef7d889630d")
        self.assertEqual(r10.sums,
                         "b2620f971bd42d88a61afbbea1da4b9892500a9ed545e8864a34aac7d16703e1")
        self.assertEqual(dict(r10.canal), {
            "island": "c5bff6b2480f194810e77c58c844dd11b557469c00e6d3692166710cfe209942",
            "rc-70-quays": r9.canal["rc-70-quays"],
        })
        self.assertEqual((r10.map_count, r10.part_count, r10.file_count), (157, 196, 564))

    def test_r10_keeps_r9s_floor_water_and_table_and_is_judged_by_its_own_form(self):
        r9, r10 = release.R9_KTX2, release.R10_KTX2
        self.assertEqual(r9.pins.keys(), r10.pins.keys())
        for field in ("readme", "table", "exclusions"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r10, field), getattr(r9, field))
        for field in ("window_part", "roof_part", "lantern_part", "levelled_parts",
                      "relief_families", "fall_maps", "map_limit", "part_boxes", "tier_places",
                      "model_audit", "map_audit", "table_audit"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r10, field), getattr(release.R10_FORM, field))

    def test_the_r11_ktx2_pins_are_fixed(self):
        r10, r11 = release.R10_KTX2, release.R11_KTX2
        self.assertEqual(r11.name, "2c4e6706-r11-ktx2")
        self.assertEqual({name: r11.pins[name] for name in r11.pins
                          if r11.pins[name] != r10.pins.get(name)}, {
            release.PLACEMENT: "e842dfea72461a79a60d1987a3f71b30e27078f7590301acb0a2a74083d82a76",
            release.MAPS: "68f4c34a4f1d3fbb75dd80473a7be88badc7362d0dea7b496db061dcfe48c47e",
        })
        self.assertEqual((r11.register, r11.register_size),
                         ("58259e1f71a13ccfcbd79d6441222b4de651d4f17bc1b70eb9c93f172713596d",
                          166109))
        self.assertEqual(r11.table,
                         "edbefa09214dc6404f61066fc49d3fb6ff1218a3838d04d973f63b2c5b3f7093")
        self.assertEqual(r11.distance_bounds,
                         "bbe0a22baa42927629d0f4e346242d75219310ad439148866db920ec0e64dfdb")
        self.assertEqual(r11.sums,
                         "4949e8e899aeef3a3fa60a243d477d9ef31b442e430273aa5c88f30d9003a08f")
        self.assertEqual(dict(r11.canal), {
            "island": "fa9e112b9036651aeb7a3df799d17be850099ddbbf9e6735d2c53a81321eef1b",
            "rc-70-quays": r10.canal["rc-70-quays"],
        })
        self.assertEqual((r11.map_count, r11.part_count, r11.file_count), (193, 200, 608))

    def test_r11_keeps_r10s_floor_and_water_and_is_judged_by_its_own_form(self):
        r10, r11 = release.R10_KTX2, release.R11_KTX2
        self.assertEqual(r10.pins.keys(), r11.pins.keys())
        for field in ("readme", "exclusions"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r11, field), getattr(r10, field))
        given = {"name", "pins", "register", "register_size", "readme", "table",
                 "distance_bounds", "canal", "sums", "map_count"}
        for field in set(r11._fields) - given:
            with self.subTest(field=field):
                self.assertEqual(getattr(r11, field), getattr(release.R11_FORM, field))

    def test_the_r12_ktx2_pins_are_fixed(self):
        r11, r12 = release.R11_KTX2, release.R12_KTX2
        self.assertEqual(r12.name, "2c4e6706-r12-ktx2")
        self.assertEqual({name: r12.pins[name] for name in r12.pins
                          if r12.pins[name] != r11.pins.get(name)}, {
            release.PLACEMENT: "2ddffaf5b7d5622f618cc5a8de895d5dd84c6b1b83f970927764550da6dfb58f",
            release.MAPS: "1eb16ff1fcadfb2f9c7e45ba8c504b019cc7af998abc417dcf7d00e066f2d54e",
        })
        self.assertEqual((r12.register, r12.register_size),
                         ("c79c30cd0059b09fac82ad29bc3a68d64383753a103cd636d7ae91ff28fd5574",
                          167639))
        self.assertEqual(r12.table,
                         "b34d25700c6b61998acc76740dbf7d24b231f8ea67093bab2f2e4aa8de76a7d7")
        self.assertEqual(r12.distance_bounds,
                         "68c3b4d2c3508d622c78947a5c63adb3b5c37b84c720283741447ef8d06494da")
        self.assertEqual(r12.sums,
                         "169c391b81b8fd0fcfbe2fc175336235eef8d8f7f4694b70141500f5c6661c73")
        self.assertEqual(dict(r12.canal), {
            "island": "d51978d83bd01d25f4359305de26ef6756dd9daeb3bc76bc65d05b0318aed71c",
            "rc-70-quays": r11.canal["rc-70-quays"],
        })
        self.assertEqual((r12.map_count, r12.part_count, r12.file_count), (330, 202, 749))

    def test_r12_keeps_r11s_floor_and_water_and_is_judged_by_its_own_form(self):
        r11, r12 = release.R11_KTX2, release.R12_KTX2
        self.assertEqual(r11.pins.keys(), r12.pins.keys())
        for field in ("readme", "exclusions"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r12, field), getattr(r11, field))
        given = {"name", "pins", "register", "register_size", "readme", "table",
                 "distance_bounds", "canal", "sums", "map_count"}
        for field in set(r12._fields) - given:
            with self.subTest(field=field):
                self.assertEqual(getattr(r12, field), getattr(release.R12_FORM, field))

    def test_the_r13_ktx2_pins_are_fixed(self):
        r12, r13 = release.R12_KTX2, release.R13_KTX2
        self.assertEqual(r13.name, "2c4e6706-r13-ktx2")
        self.assertEqual({name: r13.pins[name] for name in r13.pins
                          if r13.pins[name] != r12.pins.get(name)}, {
            release.PLACEMENT: "6767b514b0f911a577ad8b64e292eda30517df8eae641ab8833bb1f9cbb0c8d7",
            release.MAPS: "8dbcb1b69066df9d1a7c31fc568910dd053f00ff8d62db5db48a7cf2e2fb6e21",
            "heights.bin": "a8aae30a7ffe93e0dc62ffb1762c27553bb768e36e95e90908c02319d52db2d4",
        })
        self.assertEqual((r13.register, r13.register_size),
                         ("a69647834b5f120469ddbeba3e98e13e5587c2b3b177765116f574178cb77688",
                          168347))
        self.assertEqual(r13.table,
                         "12d42bb0973037bfc7cd36e38992b8f95764d15b4c00902d02aa21c58f375c8e")
        self.assertEqual(r13.distance_bounds,
                         "89fdcb2f81defe9d507e07580d944d16884435928a3eb12d5c8d09351bfff319")
        self.assertEqual(r13.sums,
                         "b29eb6b2458db25ce98a7e0be9dfc447c700253e0967267f46e5ebfbde38e772")
        self.assertEqual(dict(r13.canal), {
            "island": "e15da1508be0bfc5914c7aedf2f549f4fc9327274b661d3c32f415fa3b5a352c",
            "rc-70-quays": r12.canal["rc-70-quays"],
        })
        self.assertEqual((r13.map_count, r13.part_count, r13.file_count), (335, 203, 756))

    def test_r13_keeps_r12s_water_and_is_judged_by_its_own_form(self):
        r12, r13 = release.R12_KTX2, release.R13_KTX2
        self.assertEqual(r12.pins.keys(), r13.pins.keys())
        for field in ("readme", "exclusions"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r13, field), getattr(r12, field))
        given = {"name", "pins", "register", "register_size", "readme", "table",
                 "distance_bounds", "canal", "sums", "map_count"}
        for field in set(r13._fields) - given:
            with self.subTest(field=field):
                self.assertEqual(getattr(r13, field), getattr(release.R13_FORM, field))

    def test_the_r14_ktx2_pins_are_fixed(self):
        r13, r14 = release.R13_KTX2, release.R14_KTX2
        self.assertEqual(r14.name, "2c4e6706-r14-ktx2")
        self.assertEqual({name: r14.pins[name] for name in r14.pins
                          if r14.pins[name] != r13.pins.get(name)}, {
            release.PLACEMENT: "abbba6c4edac0e3d047bb4a723ea7718fcd64d475baf90563d402bbdc0411982",
        })
        self.assertEqual((r14.register, r14.register_size),
                         ("b994f420f8e92c81b491363e75a734ab6b92763507ddf179a1f498bdedfc13af",
                          168347))
        self.assertEqual(r14.sums,
                         "117937cf0ad0683d9fcaa424149c8b223dc10e10187d0c135e0cd0b2b6ea8679")
        self.assertEqual(dict(r14.canal), {
            "island": "bd212daf9571e2e1054795960cb153260a96b21124157d791b908311285ec129",
            "rc-70-quays": r13.canal["rc-70-quays"],
        })

    def test_r14_differs_from_r13_only_in_its_places_register_island_and_sums(self):
        r13, r14 = release.R13_KTX2, release.R14_KTX2
        self.assertEqual(r13.pins.keys(), r14.pins.keys())
        for field in set(r14._fields) - {"name", "pins", "register", "canal", "sums"}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r14, field), getattr(r13, field))

    def test_the_r15_ktx2_pins_are_fixed(self):
        r14, r15 = release.R14_KTX2, release.R15_KTX2
        self.assertEqual(r15.name, "2c4e6706-r15-ktx2")
        self.assertEqual({name: r15.pins[name] for name in r15.pins
                          if r15.pins[name] != r14.pins.get(name)}, {
            release.PLACEMENT: "98ba97d08562ca00d6f54e13b75a45a40d55b4f3e6d35a55c45ec36902f9d86b",
            release.MAPS: "2ff60f69697bb012be366180f137664d9bb2e6b0c355602cbd8b99598c5c02c9",
            "heights.bin": "1b5e3fdea936c623485240fb6973a595d76c8be1ae92638020a0d7191307c30b",
        })
        self.assertEqual((r15.register, r15.register_size),
                         ("846152c77932200723952d24f967a217e552ca415d90c05481a683bbf60feb2d",
                          169987))
        self.assertEqual(r15.table,
                         "92126047f679ac0e66c9449788f7c781b4aa9a48a799c1509ea47d778589b757")
        self.assertEqual(r15.distance_bounds,
                         "a9658c9a71bbbe41a6fc832f51fdf25b0136c5c4d1dafb8a254e42aedca50e27")
        self.assertEqual(r15.sums,
                         "72615416d9ba3ba4ebb2fd679b077789e07a7dd6bd20a0269605496bf8d44816")
        self.assertEqual(dict(r15.canal), {
            "island": "de229a73c3994e886f26e4c52d20a56ce595e4ba9ab7c79fbf8793ee22066ddb",
            "rc-70-quays": r14.canal["rc-70-quays"],
        })
        self.assertEqual((r15.map_count, r15.part_count), (363, 205))

    def test_r15_keeps_r14s_water_and_is_judged_by_its_own_form(self):
        r14, r15 = release.R14_KTX2, release.R15_KTX2
        self.assertEqual(r14.pins.keys(), r15.pins.keys())
        for field in ("readme", "exclusions"):
            with self.subTest(field=field):
                self.assertEqual(getattr(r15, field), getattr(r14, field))
        given = {"name", "pins", "register", "register_size", "readme", "table",
                 "distance_bounds", "canal", "sums", "map_count"}
        for field in set(r15._fields) - given:
            with self.subTest(field=field):
                self.assertEqual(getattr(r15, field), getattr(release.R15_FORM, field))

    def test_the_r16_ktx2_pins_are_fixed(self):
        r15, r16 = release.R15_KTX2, release.R16_KTX2
        self.assertEqual(r16.name, "2c4e6706-r16-ktx2")
        self.assertEqual({name: r16.pins[name] for name in r16.pins
                          if r16.pins[name] != r15.pins.get(name)}, {
            release.PLACEMENT: "9733c3b40be8c97a024b117cfb9abc085f1f418feafa85c081adaaac8a5b0a37",
            release.MAPS: "e6ab05b76cd2f1aaba391ddfade1d95002d1fe5a091dac4e02ae9ec2e4321494",
        })
        self.assertEqual((r16.register, r16.register_size),
                         ("ec5ec2df74d5a3366fe3867ca5ff78abc0864f18f6bfad7a2914e94d36f9b49e",
                          169996))
        self.assertEqual(r16.table,
                         "0ac6644ec17bbbbcc9c5dad8d52f27be147bf1074150749c85225aea20271266")
        self.assertEqual(r16.distance_bounds,
                         "59ff822fe1f3e78a75bfe1f8649402abeacee8c082bfbbdd10b93946b6e10243")
        self.assertEqual(r16.sums,
                         "7c6d2239915ee2b4b52a897092b16fb065e117a03c8f1649410d9567ed2bdb93")
        self.assertEqual((r16.map_count, r16.part_count), (369, 205))

    def test_r16_differs_from_r15_only_in_what_the_small_compass_changes(self):
        r15, r16 = release.R15_KTX2, release.R16_KTX2
        self.assertEqual(r15.pins.keys(), r16.pins.keys())
        for field in set(r16._fields) - {"name", "pins", "register", "register_size", "table",
                                         "distance_bounds", "sums", "map_count"}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r16, field), getattr(r15, field))

    def test_the_r18_ktx2_pins_are_fixed(self):
        r16, r18 = release.R16_KTX2, release.R18_KTX2
        self.assertIs(release.COMPRESSED[r18.name], r18)
        self.assertEqual(r18.name, "2c4e6706-r18-ktx2")
        self.assertEqual({name: r18.pins[name] for name in r18.pins
                          if r18.pins[name] != r16.pins.get(name)}, {
            release.PLACEMENT: "e4798785513c79ecaab0973da43e277476b32ac92e36ce0dcd8cbdb432f55b07",
        })
        self.assertEqual({name: r18.canal[name] for name in r18.canal
                          if r18.canal[name] != r16.canal.get(name)}, {
            "island": "5fc27e6a631943369a0b7608afb542cc88741565dbcd76f8e53af8ae3af43436",
        })
        self.assertEqual((r18.register, r18.register_size),
                         ("e4b73514a2ec725744404a4aa3d68a8d28d82555cdf24b8760db604977cf916b",
                          170811))
        self.assertEqual(r18.distance_bounds,
                         "3365d9b5445e73d9196c587ef0a5d657a84cdbfeea88a9248e235818a0b7dbba")
        self.assertEqual(r18.sums,
                         "5e1fa5a8c3ce1d88ed3013fc4e9519d4fe1d60f725c950654c83efbf4a79be32")
        self.assertEqual((r18.map_count, r18.part_count), (369, 206))

    def test_r18_differs_from_r16_only_in_what_the_soft_seams_change(self):
        r16, r18 = release.R16_KTX2, release.R18_KTX2
        self.assertEqual((r16.pins.keys(), r16.canal.keys()), (r18.pins.keys(), r18.canal.keys()))
        for field in set(r18._fields) - {"name", "pins", "canal", "register", "register_size",
                                         "distance_bounds", "sums", "seam_part"}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r18, field), getattr(r16, field))

    def test_the_r19_ktx2_pins_are_fixed(self):
        r18, r19 = release.R18_KTX2, release.R19_KTX2
        self.assertEqual(r19.name, "2c4e6706-r19-ktx2")
        self.assertIs(release.COMPRESSED[r19.name], r19)
        self.assertEqual(r19.pins, dict(r18.pins) | {
            release.PLACEMENT: "0778d6dd290ae7324a820a7185ab9b9119e7ffd39bb402dd78e07f83d6b6151d",
        })
        self.assertEqual(r19.canal, dict(r18.canal) | {
            "island": "adfcce23701532da85f39dcf837a957ca95fc0d6465076b9d45a99935b56ffa1",
        })
        self.assertEqual(r19.register,
                         "c8391349f24f9f24fd63895288662d56a102c4ed2b77e7c6938d60b1f49bd671")
        self.assertEqual(r19.sums,
                         "6cc73fba6c1810bba2d2b6f7aa10405eaa704f87add8aa49fa4a1a7e927a98c6")
        for field in set(r19._fields) - {"name", "pins", "canal", "register", "sums"}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r19, field), getattr(r18, field))

    def test_the_r20_ktx2_pins_are_fixed_and_it_is_retired(self):
        r19, r20 = release.R19_KTX2, release.R20_KTX2
        self.assertEqual(r20.name, "2c4e6706-r20-ktx2")
        self.assertIs(release.COMPRESSED[r20.name], r20)
        self.assertEqual(r20.pins, dict(r19.pins) | {
            release.PLACEMENT: "0ba6cd59ae928d66b78e27742fd852b23423d7e2e3e4ca7c380f0f07c191b216",
        })
        self.assertEqual(r20.canal, dict(r19.canal) | {
            "island": "c7f310f80a94b69d51b02aca9a2dbec652e6c50bc3bd89cf145f033a1a1720ec",
        })
        own = {"register": "295595e9ad786af38b9006a486cff70b2e4db3455d9a2fab7d670474f51fea5d",
               "register_size": 170815,
               "table": "4ec54850855f86dfe85df7fb6cca5eebda8b77e2f30f5df94bae77ffc213ae00",
               "distance_bounds": "556ee6cf4ba2dd50271a9a69d73183a6f79aa3074526b849788144c636935df4",
               "sums": "e0af3b890707c2d3a10b5ba577953ffb07f060144bfab4f989d1d80bce86874d"}
        for field, pin in own.items():
            with self.subTest(field=field):
                self.assertEqual(getattr(r20, field), pin)
        for field in set(r20._fields) - {"name", "pins", "canal", *own}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r20, field), getattr(r19, field))

    def test_the_r21_ktx2_pins_are_fixed_and_it_is_retired(self):
        r20, r21 = release.R20_KTX2, release.R21_KTX2
        self.assertEqual(r21.name, "2c4e6706-r21-ktx2")
        self.assertIs(release.COMPRESSED[r21.name], r21)
        self.assertEqual(r21.pins, dict(r20.pins) | {
            release.PLACEMENT: "57d79ef4906533fd6368dc6cc11c43a279e6252f247f7eccd64da7872e037935",
        })
        self.assertEqual(r21.canal, dict(r20.canal) | {
            "island": "e72437c97787317698c4a5183f0f4b6d304f5561a9c6ad5f366f8b78ca373341",
        })
        own = {"register": "22126d8095d7edaf3aa9ef9b3efe6941277e9c7891dcb698fc461b9d0f75bebe",
               "register_size": 170815,
               "table": "4ec54850855f86dfe85df7fb6cca5eebda8b77e2f30f5df94bae77ffc213ae00",
               "distance_bounds": "556ee6cf4ba2dd50271a9a69d73183a6f79aa3074526b849788144c636935df4",
               "sums": "23a8ba40f7bf9ecb15756455c5c5d082455c8f59c5f9ef89caf012159db49a43"}
        for field, pin in own.items():
            with self.subTest(field=field):
                self.assertEqual(getattr(r21, field), pin)
        for field in set(r21._fields) - {"name", "pins", "canal", *own}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r21, field), getattr(r20, field))

    def test_the_r22_ktx2_pins_are_fixed_and_it_is_retired(self):
        r21, r22 = release.R21_KTX2, release.R22_KTX2
        self.assertEqual(r22.name, "2c4e6706-r22-ktx2")
        self.assertIs(release.COMPRESSED[r22.name], r22)
        self.assertEqual(r22.pins, dict(r21.pins) | {
            release.PLACEMENT: "5bd49d16bbe8a54a0f3c3c89bfc736a5cf819949065c11908dafa84c9edb7256",
        })
        own = {"register": "2cb0d013003c26a3116dee3942c12c01c61bb5b6e401553dec6db9fa08e5d1c4",
               "register_size": 170814,
               "table": "486995b8a0c71f65a785959658bb5c1cc6db53bd6f027c18b7819c79d1a3d21b",
               "distance_bounds": "93aadd9c7c82ece02de85e7bcb08c242512f987d17868f658e03d5dfeb0792f6",
               "sums": "34a0ecbef92ba1e5a0262740461d35c4cadf85d04e8ed9436d9eff3ed99fc539"}
        for field, pin in own.items():
            with self.subTest(field=field):
                self.assertEqual(getattr(r22, field), pin)
        for field in set(r22._fields) - {"name", "pins", *own}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r22, field), getattr(r21, field))

    def test_the_r23_ktx2_pins_are_fixed_and_it_is_retired(self):
        r22, r23 = release.R22_KTX2, release.R23_KTX2
        self.assertEqual(r23.name, "2c4e6706-r23-ktx2")
        self.assertIs(release.COMPRESSED[r23.name], r23)
        self.assertEqual(r23.pins, dict(r22.pins) | {
            release.PLACEMENT: "4cb18374120809ead153cbb8b9c7d8590d0650f11de57facd80376795a94c4a6",
        })
        self.assertEqual(r23.canal, dict(r22.canal) | {
            "island": "702e62919adb6ad90fedaf03236377a78e6157cdcff6129d2487db05a3d80725",
        })
        own = {"register": "d0162e4269efbd52615d12c037cbb053f43d9a460e82ee0536490f757aecaefb",
               "register_size": 170814,
               "table": "b17fd01695219f5f2a306d5052dfd7d2e43697237f00d4fedf395853e7aa91ee",
               "distance_bounds": "434da08737c82fe5e5ef4c96bebdb433972870697037f60e4d1b2c29346295a5",
               "sums": "a1f4cf151a6320cce17e2f7f258133e07f0c158c09263e9acbed39f2f0a9cea5"}
        for field, pin in own.items():
            with self.subTest(field=field):
                self.assertEqual(getattr(r23, field), pin)
        for field in set(r23._fields) - {"name", "pins", "canal", *own}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r23, field), getattr(r22, field))

    def test_the_r24_ktx2_pins_are_fixed_and_it_is_retired(self):
        r23, r24 = release.R23_KTX2, release.R24_KTX2
        self.assertEqual(r24.name, "2c4e6706-r24-ktx2")
        self.assertIs(release.COMPRESSED[r24.name], r24)
        self.assertEqual(r24.pins, dict(r23.pins) | {
            release.PLACEMENT: "3cd2a73670d721d4d12231923270c370d296cf4d727c42db685d9c4432ca5b30",
        })
        self.assertEqual(r24.canal, dict(r23.canal) | {
            "island": "b4bf906a793dee4a61a65e981f11ba9b4fa4d88ee867a9bc831f6f272174ce4a",
        })
        own = {"register": "1bcf7b9d3f3f05c160990f17606d44a28b660323e8daa5d5dfaff08b560dd5fc",
               "register_size": 170816,
               "table": "b17fd01695219f5f2a306d5052dfd7d2e43697237f00d4fedf395853e7aa91ee",
               "distance_bounds": "9e993570c02d2b4ca868bbb6b4ecee665c8052374c16531b8e3be15de4531296",
               "sums": "1accc526ca3790a558d49a34856873588a07e1c35c3bcadbf1ce591661df53c4"}
        for field, pin in own.items():
            with self.subTest(field=field):
                self.assertEqual(getattr(r24, field), pin)
        for field in set(r24._fields) - {"name", "pins", "canal", *own}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r24, field), getattr(r23, field))

    def test_the_r25_ktx2_pins_are_fixed(self):
        r24, r25 = release.R24_KTX2, release.R25_KTX2
        self.assertEqual(r25.name, "2c4e6706-r25-ktx2")
        self.assertIs(release.COMPRESSED[r25.name], r25)
        self.assertEqual(r25.pins, dict(r24.pins) | {
            release.PLACEMENT: "5f6d2a2e19fe66abaf0f2065787698f59072fa6be76fc835ac8ee274ab5bd1a5",
        })
        self.assertEqual(r25.canal, dict(r24.canal) | {
            "island": "a12ee5a70fcd122d18aa8415b71347b2a3411144295ef533133bfe497ff35b78",
        })
        own = {"register": "0a130e25e71e7e6d2b2a03a2dce4dda26901640b8a103707d5bf34069181a3f6",
               "register_size": 170818,
               "table": "370ab89f4e6a77f80e65ed9bd6b81823dfb557a422c836c0b2685739cc594eb0",
               "distance_bounds": "bcec2b518db22c4ced87287647ad3e7bde44a581a6abbdcb2e48a2a33f254d44",
               "sums": "3554a6e0d5d90f1ff7dce4699083c8dd1580b56c11505dfb4691e57e090a863f"}
        for field, pin in own.items():
            with self.subTest(field=field):
                self.assertEqual(getattr(r25, field), pin)
        for field in set(r25._fields) - {"name", "pins", "canal", *own}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r25, field), getattr(r24, field))

    def test_the_r26_ktx2_pins_are_fixed(self):
        r25, r26 = release.R25_KTX2, release.R26_KTX2
        self.assertEqual(r26.name, "2c4e6706-r26-ktx2")
        self.assertIs(release.COMPRESSED[r26.name], r26)
        self.assertEqual(r26.pins, dict(r25.pins) | {
            release.PLACEMENT: "45578b8d1631abca9e6f0928715434b24fc81c441c2242ea489136cdc4fa40db",
        })
        own = {"register": "4db11c652b3011e6fded57be1432eee719696af11a98eadccaccd75d92a04c72",
               "register_size": 170820,
               "distance_bounds": "099d94ac4916ee263518e57f643197b3e0b64e6b2e417e70617f688b2028ade1",
               "sums": "53e0f991f8056a87a95c13e81db126dbc28c762446308f4af152893fa12059f2"}
        for field, pin in own.items():
            with self.subTest(field=field):
                self.assertEqual(getattr(r26, field), pin)
        for field in set(r26._fields) - {"name", "pins", *own}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r26, field), getattr(r25, field))

    def test_the_r27_ktx2_pins_are_fixed(self):
        r26, r27 = release.R26_KTX2, release.R27_KTX2
        self.assertEqual(r27.name, "2c4e6706-r27-ktx2")
        self.assertIs(release.COMPRESSED[r27.name], r27)
        self.assertEqual(r27.pins, dict(r26.pins) | {
            release.PLACEMENT: "7f6835d982c391cda785b2d49c0e94a815bb91726f7e5bfcc4fbfe36661816ea",
        })
        own = {"register": "a5199a6169748e80da9974b88105e4c99140f177c2d38822939240f84480e7be",
               "register_size": 170819,
               "table": "b7ed8b36a357cd8e61919cf8dfb7f7fe5c18997f6d47b19f21cd040cccb63897",
               "distance_bounds": "155f2307e042a91c7cfa35c18015f2ab70e742c6992438e123b7e4b424be284d",
               "sums": "0b36197bf9c88d71ebf2e15bf1997612fe34e30038c17d4e5f217eff126d8383"}
        for field, pin in own.items():
            with self.subTest(field=field):
                self.assertEqual(getattr(r27, field), pin)
        for field in set(r27._fields) - {"name", "pins", *own}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r27, field), getattr(r26, field))

    def test_the_r28_ktx2_pins_are_fixed_and_it_is_the_installed_one(self):
        r27, r28 = release.R27_KTX2, release.INSTALLED
        self.assertEqual(r28.name, "2c4e6706-r28-ktx2")
        self.assertIs(release.COMPRESSED[r28.name], r28)
        self.assertEqual(r28.pins, dict(r27.pins) | {
            release.PLACEMENT: "e5d731cda8dfb542b1aca4b915b3b2b5adb6be5b458c88729a79d6fd21c988ad",
        })
        own = {"register": "b86004561800a8bf5724386ad824cf4857dc29b68daffe5c89184ac7cb0db0e0",
               "sums": "f45d008780adff70def82e64175e0d2a24b96d69a37031bf659d37aead7e58d2"}
        for field, pin in own.items():
            with self.subTest(field=field):
                self.assertEqual(getattr(r28, field), pin)
        for field in set(r28._fields) - {"name", "pins", *own}:
            with self.subTest(field=field):
                self.assertEqual(getattr(r28, field), getattr(r27, field))

    def test_the_compressed_versions_are_distinct_from_the_original_and_the_retired(self):
        original = release.original()
        self.assertEqual(original.name, "2c4e6706")
        self.assertEqual(original.pins[release.PLACEMENT], release.RC09[release.PLACEMENT])
        self.assertEqual(original.sums, None)
        by_r7 = REFUSED_BY_R6 | RETIRED_R6 | PNG_R7
        for version, refused in ((release.R6_KTX2, REFUSED_BY_R6), (release.R7_KTX2, by_r7),
                                 (release.R8_KTX2, by_r7 | RETIRED_R7),
                                 (release.R8E1_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8),
                                 (release.R9_KTX2,
                                  by_r7 | RETIRED_R7 | RETIRED_R8 | RETIRED_R8E1),
                                 (release.R10_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9),
                                 (release.R11_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10),
                                 (release.R12_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11),
                                 (release.R13_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12),
                                 (release.R14_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13),
                                 (release.R15_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14),
                                 (release.R16_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15),
                                 (release.R18_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16),
                                 (release.R19_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16 | RETIRED_R18),
                                 (release.R20_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16 | RETIRED_R18 | RETIRED_R19),
                                 (release.R21_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16 | RETIRED_R18 | RETIRED_R19 | RETIRED_R20),
                                 (release.R22_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16 | RETIRED_R18 | RETIRED_R19 | RETIRED_R20 | RETIRED_R21),
                                 (release.R23_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16 | RETIRED_R18 | RETIRED_R19 | RETIRED_R20 | RETIRED_R21
                                  | RETIRED_R22),
                                 (release.R24_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16 | RETIRED_R18 | RETIRED_R19 | RETIRED_R20 | RETIRED_R21
                                  | RETIRED_R22 | RETIRED_R23),
                                 (release.R25_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16 | RETIRED_R18 | RETIRED_R19 | RETIRED_R20 | RETIRED_R21
                                  | RETIRED_R22 | RETIRED_R23 | RETIRED_R24),
                                 (release.R26_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16 | RETIRED_R18 | RETIRED_R19 | RETIRED_R20 | RETIRED_R21
                                  | RETIRED_R22 | RETIRED_R23 | RETIRED_R24
                                  | RETIRED_R25),
                                 (release.R27_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16 | RETIRED_R18 | RETIRED_R19 | RETIRED_R20 | RETIRED_R21
                                  | RETIRED_R22 | RETIRED_R23 | RETIRED_R24
                                  | RETIRED_R25 | RETIRED_R26),
                                 (release.R28_KTX2, by_r7 | RETIRED_R7 | RETIRED_R8
                                  | RETIRED_R8E1 | RETIRED_R9 | RETIRED_R10 | RETIRED_R11
                                  | RETIRED_R12 | RETIRED_R13 | RETIRED_R14 | RETIRED_R15
                                  | RETIRED_R16 | RETIRED_R18 | RETIRED_R19 | RETIRED_R20 | RETIRED_R21
                                  | RETIRED_R22 | RETIRED_R23 | RETIRED_R24
                                  | RETIRED_R25 | RETIRED_R26 | RETIRED_R27)):
            with self.subTest(version=version.name):
                for field in ("register", "distance_bounds", "canal"):
                    with self.subTest(field=field):
                        self.assertNotEqual(getattr(original, field), getattr(version, field))
                for name in (release.PLACEMENT, "heights.bin"):
                    self.assertNotEqual(original.pins[name], version.pins[name])
                self.assertFalse(refused & {*version.pins.values(), *version.canal.values(),
                                            version.register, version.sums, version.table,
                                            version.distance_bounds})
        for name in ("R4", "R4_PINS", "R4_CANAL", "R4_EXCLUSIONS",
                     "R4A", "R4A_PINS", "R4A_CANAL", "R4A_EXCLUSIONS",
                     "R4C", "R4C_PINS", "R4C_CANAL", "R4C_EXCLUSIONS",
                     "R5A_KTX2", "R5A_KTX2_PINS", "R5A_KTX2_CANAL", "R5A_KTX2_EXCLUSIONS",
                     "png_model", "png_images"):
            with self.subTest(name=name):
                self.assertFalse(hasattr(release, name), name)

    def test_the_command_line_names_the_compressed_versions_and_no_retired_one(self):
        for version in (release.R6_KTX2, release.R7_KTX2, release.R8_KTX2, release.R8E1_KTX2,
                        release.R9_KTX2, release.R10_KTX2, release.R11_KTX2,
                        release.R12_KTX2, release.R13_KTX2, release.R14_KTX2,
                        release.R15_KTX2, release.R16_KTX2, release.R18_KTX2, release.R19_KTX2,
                        release.R20_KTX2, release.R21_KTX2, release.R22_KTX2, release.R23_KTX2, release.R24_KTX2, release.R25_KTX2,
                        release.R26_KTX2, release.R27_KTX2, release.R28_KTX2):
            with self.subTest(version=version.name):
                with patch.object(release, "check_rc09", return_value="ab" * 32) as check, \
                        patch("sys.argv", ["check", "city", "--version", version.name]), \
                        patch("sys.stdout", io.StringIO()) as out:
                    self.assertEqual(release.main(), 0)
                check.assert_called_once_with(Path("city"), version=version)
                for said in (version.name, "KTX2", "colour space",
                             f"{version.part_count} paired rows"):
                    self.assertIn(said, out.getvalue())
                with patch("sys.argv", ["check", "city", "--version", version.name,
                                        "--require-stair-access"]), \
                        patch("sys.stderr", io.StringIO()):
                    self.assertEqual(release.main(), 1)
        for retired in ("2c4e6706-r2", "2c4e6706-r4", "2c4e6706-r4a", "2c4e6706-r4c",
                        "2c4e6706-r5a", "2c4e6706-r5a-ktx2", "2c4e6706-r6", "2c4e6706-r7",
                        "2c4e6706-r7-map38"):
            with self.subTest(retired=retired), \
                    patch("sys.argv", ["check", "city", "--version", retired]), \
                    patch("sys.stderr", io.StringIO()), \
                    self.assertRaises(SystemExit) as refused:
                release.main()
            self.assertEqual(refused.exception.code, 2)


class SharedMapCount(SyntheticCity):
    """Each release pins how many shared maps it has, and with that how many files."""

    def version_of(self, demanded, written):
        return self.build(maps=compressed_maps(written))._replace(map_count=demanded)

    def test_each_known_release_demands_its_own_count(self):
        known = (release.original(), release.R6_KTX2, release.R7_KTX2, release.R8_KTX2)
        self.assertEqual([version.map_count for version in known], [37, 37, 38, 51])
        self.assertEqual([version.file_count for version in known], [429, 429, 430, 443])

    def test_r6_refuses_a_38th_map(self):
        self.refuse("unexpected", self.build(maps=compressed_maps(38)))

    def test_a_release_of_38_maps_passes_with_38(self):
        version = self.version_of(38, 38)
        self.assertEqual(release.check_rc09(self.city, version=version), version.sums)
        self.assertEqual(version.file_count, 430)

    def test_a_release_of_38_maps_is_refused_with_37_or_39(self):
        self.refuse("map count", self.version_of(38, 37))
        self.refuse("unexpected", self.version_of(38, 39))

    def test_the_map_list_is_counted_whatever_the_folder_holds(self):
        for written in (37, 39):
            with self.subTest(written=written):
                version = self.version_of(38, written)
                paths = release.rc_files(self.city, version._replace(map_count=39))
                with self.assertRaisesRegex(ValueError, "map count"):
                    release.rc_payloads(paths, version)


class ColourSpaces(SyntheticCity):
    """The game reads each shared map in the colour space maps.json declares, so it agrees with
    every material slot that binds the map, in a PNG release as in a KTX2 one."""

    def release_declaring(self, suffix, spaces):
        """A release of `suffix` maps, map-0 to map-36 bound in turn to the slots of MAP_SLOTS,
        whose maps.json declares `spaces` (by map number) instead of the right ones."""
        bindings = {f"map-{i}.{suffix}": {map_slot(i): space} for i, space in spaces.items()}
        if suffix == "ktx2":
            return self.build(bindings=bindings)
        maps = {f"map-{i}.png": PNG + str(i).encode() for i in range(37)}
        bound = [*map_materials(), material("baseColorTexture", len(maps))]
        first = {tier: positioned(extent, maps, embedded=PNG, materials=bound)
                 for tier, extent in TIER_EXTENTS}
        version = self.build(maps=maps, bindings=bindings, first=first,
                             rc04=positioned(1, embedded=PNG))
        # No Version audits PNG images: the original 2c4e6706 is checked as it was reviewed.
        return version._replace(model_audit=release.unaudited, map_audit=release.unaudited)

    def refuse_declared(self, wrong, needed, numbers):
        for suffix in ("ktx2", "png"):
            for number in numbers:
                reason = f"colour space of map-{number}.{suffix}: {map_slot(number)} .* {needed}$"
                with self.subTest(suffix=suffix, slot=map_slot(number)):
                    self.refuse(reason, self.release_declaring(suffix, {number: wrong}))

    def test_a_release_that_declares_each_map_for_its_slot_passes(self):
        for suffix in ("ktx2", "png"):
            with self.subTest(suffix=suffix):
                version = self.release_declaring(suffix, {})
                self.assertEqual(release.check_rc09(self.city, version=version), version.sums)

    def test_a_colour_or_emissive_map_declared_linear_is_refused(self):
        self.refuse_declared("linear", "needs sRGB", (0, 1))

    def test_a_data_or_normal_map_declared_srgb_is_refused(self):
        self.refuse_declared("sRGB", "needs linear", (2, 3, 4))


class CompressedImages(SyntheticCity):
    """Every image of the compressed release is a KTX2 in the format of its role, with all its
    mips, except the steam plumes' PNG colour."""

    def test_png_is_allowed_only_in_the_steam_plume_models(self):
        png = positioned(1, embedded=PNG, materials=[material("baseColorTexture", 0)])
        for change in ({"rc04": png}, {"models": {"modules/distance/part-3.glb": positioned(
                2, embedded=PNG, materials=[material("baseColorTexture", 0)])}}):
            with self.subTest(change=list(change)):
                self.refuse("non-KTX2 image", self.build(**change))

    def test_a_steam_png_is_allowed_only_in_a_colour_slot(self):
        for slot in ("normalTexture", "metallicRoughnessTexture", "occlusionTexture", None):
            steam = positioned(1, embedded=PNG,
                               materials=[material(slot, 0) if slot else {}])
            with self.subTest(slot=slot):
                self.refuse("PNG outside a colour slot", self.build(
                    models={f"modules/detail/{STEAM_PARTS[0]}.glb": steam}))

    def test_a_steam_image_must_be_a_png_by_mime_and_bytes(self):
        for reason, mime in (("not a PNG", "image/png"), ("non-KTX2 image", "image/jpeg")):
            steam = positioned(1, embedded=JPEG, mime=mime,
                               materials=[material("baseColorTexture", 0)])
            with self.subTest(mime=mime):
                self.refuse(reason, self.build(
                    models={f"modules/detail/{STEAM_PARTS[0]}.glb": steam}))

    def test_an_image_without_the_ktx2_signature_is_refused(self):
        self.refuse("not a KTX2", self.build(rc04=embedded_ktx2(PNG, "baseColorTexture")))
        self.refuse("not a KTX2", self.build(maps=compressed_maps() | {"map-0.ktx2": PNG}))

    def test_a_map_not_named_ktx2_is_refused(self):
        maps = compressed_maps()
        maps["map-0.png"] = maps.pop("map-0.ktx2")
        self.refuse("non-KTX2 map", self.build(maps=maps))

    def test_a_map_name_of_another_kind_is_refused(self):
        maps = compressed_maps()
        maps["map-0.jpg"] = maps.pop("map-0.ktx2")
        self.refuse("unsafe map", self.build(maps=maps))

    def test_an_external_image_with_another_mime_is_refused(self):
        first = {"detail": positioned(1, list(compressed_maps()), external_mime="image/png",
                                      materials=map_materials())}
        self.refuse("non-KTX2 image", self.build(first=first))

    def test_more_than_one_2d_image_is_refused(self):
        for change in (dict(layers=2), dict(faces=6), dict(faces=0), dict(depth=1)):
            with self.subTest(change=change):
                self.refuse("not one 2D image", self.build(
                    rc04=embedded_ktx2(ktx2(BC7_COLOUR, **change), "baseColorTexture")))

    def test_an_incomplete_or_overlong_mip_chain_is_refused(self):
        for levels in (0, 1, 3, 5):
            with self.subTest(levels=levels):
                self.refuse("mip chain", self.build(
                    rc04=embedded_ktx2(ktx2(BC7_COLOUR, levels=levels), "baseColorTexture")))

    def test_anything_but_zstd_supercompression_is_refused(self):
        for scheme in (0, 1, 3):
            with self.subTest(scheme=scheme):
                self.refuse("not zstd", self.build(
                    rc04=embedded_ktx2(ktx2(BC7_COLOUR, scheme=scheme), "baseColorTexture")))

    def test_a_level_outside_the_file_is_refused(self):
        whole = ktx2(BC7_COLOUR)
        for case, raw in (("truncated", whole[:-1]),
                          ("inside the index", with_level(whole, offset=80)),
                          ("past the end", with_level(whole, offset=len(whole))),
                          ("too long", with_level(whole, length=len(whole))),
                          ("empty", with_level(whole, length=0))):
            with self.subTest(case=case):
                self.refuse("level range", self.build(
                    rc04=embedded_ktx2(raw, "baseColorTexture")))
        self.refuse("level index", self.build(
            rc04=embedded_ktx2(whole[:100], "baseColorTexture")))

    def test_a_size_that_is_not_a_multiple_of_4_is_refused(self):
        for width, height in ((6, 4), (8, 6), (2, 4), (4, 1)):
            with self.subTest(width=width, height=height):
                self.refuse("not a multiple of 4", self.build(rc04=embedded_ktx2(
                    ktx2(BC7_COLOUR, width, height), "baseColorTexture")))

    def test_each_level_declares_the_bytes_of_its_blocks_rounded_up(self):
        # 12 x 20 shrinks to 6 x 10, 3 x 5, 1 x 2 and 1 x 1 texels.
        sizes = [3 * 5 * 16, 2 * 3 * 16, 1 * 2 * 16, 16, 16]
        raw = ktx2(BC7_COLOUR, 12, 20)
        self.assertEqual([level_entry(raw, level)[2] for level in range(5)], sizes)
        version = self.build(rc04=embedded_ktx2(raw, "baseColorTexture"))
        self.assertEqual(release.check_rc09(self.city, version=version), version.sums)

    def test_a_level_of_another_uncompressed_size_is_refused(self):
        whole = ktx2(BC7_COLOUR)
        for case, level, size in (("level 0 too short", 0, 16), ("level 0 empty", 0, 0),
                                  ("level 0 too long", 0, 48), ("last level too short", 3, 8),
                                  ("a middle level too long", 1, 32)):
            with self.subTest(case=case):
                self.refuse("level size", self.build(rc04=embedded_ktx2(
                    with_level(whole, level, uncompressed=size), "baseColorTexture")))

    def test_levels_that_share_bytes_are_refused(self):
        whole = ktx2(BC7_COLOUR)
        shared = level_entry(whole, 1)[0]  # Levels 1 to 3 need 16 bytes each.
        for case, raw in (("the same range", with_level(whole, 2, offset=shared)),
                          ("half a range", with_level(whole, 2, offset=shared - 8))):
            with self.subTest(case=case):
                self.refuse("overlapping levels", self.build(
                    rc04=embedded_ktx2(raw, "baseColorTexture")))

    def test_each_slot_takes_only_the_format_of_its_role(self):
        for slot, right in MAP_SLOTS:
            for wrong in {BC5_NORMAL, BC7_DATA, BC7_COLOUR} - {right}:
                with self.subTest(slot=slot, wrong=wrong):
                    self.refuse("wrong format", self.build(
                        rc04=embedded_ktx2(ktx2(wrong), slot)))

    def test_a_shared_map_in_the_wrong_format_for_its_slot_is_refused(self):
        maps = compressed_maps() | {"map-0.ktx2": ktx2(BC7_DATA)}
        self.refuse("wrong format", self.build(maps=maps))

    def test_an_image_no_material_binds_still_needs_a_compressed_format(self):
        version = self.build(rc04=embedded_ktx2(ktx2(BC7_DATA)))
        with patch("sys.stderr", io.StringIO()):
            self.assertEqual(release.check_rc09(self.city, version=version), version.sums)
        self.refuse("not BC7 or BC5", self.build(rc04=embedded_ktx2(ktx2(RGBA8))))

    def test_a_format_other_than_bc7_or_bc5_is_refused(self):
        self.refuse("not BC7 or BC5", self.build(
            rc04=embedded_ktx2(ktx2(RGBA8), "baseColorTexture")))

    def test_an_image_whose_slots_need_different_roles_is_refused(self):
        self.refuse("conflicting roles", self.build(
            rc04=embedded_ktx2(ktx2(BC7_COLOUR), "baseColorTexture", "normalTexture")))

    def test_a_slot_of_unknown_role_is_refused(self):
        sheen = {"extensions": {"KHR_materials_sheen": {"sheenColorTexture": {"index": 0}}}}
        self.refuse("unknown texture slot", self.build(
            rc04=embedded_ktx2(ktx2(BC7_COLOUR), materials=[sheen])))


class FileLimits(unittest.TestCase):
    def test_a_ktx2_map_has_the_png_limit_of_8_mib(self):
        with tempfile.TemporaryDirectory() as folder:
            for suffix in (".png", ".ktx2"):
                path = Path(folder) / ("map" + suffix)
                for size, accepted in ((8 * 1024**2, True), (8 * 1024**2 + 1, False)):
                    with self.subTest(suffix=suffix, size=size):
                        path.write_bytes(bytes(size))
                        if accepted:
                            self.assertEqual(len(release.read(path, digest(bytes(size)))), size)
                        else:
                            with self.assertRaisesRegex(ValueError, "size limit"):
                                release.read(path, digest(bytes(size)))

    def accepts(self, name, version, size):
        """Whether the part file `name` of `version` may have `size` bytes, by a file of holes."""
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / Path(name).name
            path.touch()
            os.truncate(path, size)
            try:
                return len(release.load(path, release.size_limit(name, version))) == size
            except ValueError as refusal:
                self.assertIn("size limit", str(refusal))
                return False

    def test_the_near_island_of_the_roofs_form_may_have_256_mib(self):
        mib = 1024**2
        self.assertTrue(self.accepts(release.ISLAND, release.R8E_ROOFS_FORM, 256 * mib))
        self.assertFalse(self.accepts(release.ISLAND, release.R8E_ROOFS_FORM, 256 * mib + 1))

    def test_the_near_steps_of_r10s_form_may_have_144_mib(self):
        mib = 1024**2
        self.assertTrue(self.accepts(release.NEAR_STEPS, release.R10_FORM, 144 * mib))
        self.assertFalse(self.accepts(release.NEAR_STEPS, release.R10_FORM, 144 * mib + 1))

    def test_every_other_model_and_every_older_form_keep_128_mib(self):
        for name, version in (("modules/distance/island.glb", release.R8E_ROOFS_FORM),
                              ("modules/detail/cliff.glb", release.R8E_ROOFS_FORM),
                              ("modules/distance/flight-steps.glb", release.R10_FORM),
                              ("modules/detail/city-lamps.glb", release.R10_FORM),
                              (release.NEAR_STEPS, release.R8E_LANTERNS_FORM),
                              (release.ISLAND, release.R8E_WINDOWS_FORM),
                              (release.ISLAND, release.R8_KTX2)):
            with self.subTest(name=name, version=version.name):
                self.assertFalse(self.accepts(name, version, 128 * 1024**2 + 1))


class Load(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.plain = Path(temp.name) / "plain.json"
        self.plain.write_bytes(b"12345")

    def test_a_link_to_a_plain_file_is_refused(self):
        link = self.plain.with_name("link.json")
        link.symlink_to(self.plain)
        with self.assertRaisesRegex(ValueError, "unsafe file"):
            release.load(link)

    def test_a_file_that_changes_length_while_it_is_read_is_refused(self):
        for case, found in (("grown", b"123456"), ("shrunk", b"1234")):
            with self.subTest(case=case), \
                    patch.object(Path, "open", return_value=io.BytesIO(found)), \
                    self.assertRaisesRegex(ValueError, "size mismatch"):
                release.load(self.plain)


class CrossingEvidence(unittest.TestCase):
    def test_no_rc09_version_takes_a_stair_access_flag(self):
        for version in ("2c4e6706", "2c4e6706-r6-ktx2", "2c4e6706-r7-ktx2",
                        "2c4e6706-r8-ktx2"):
            for flag in ("--require-stair-access", "--require-west-stair-access"):
                argv = ["check", "city", "--version", version, flag]
                with self.subTest(version=version, flag=flag), patch("sys.argv", argv), \
                        patch.object(release, "check_rc09") as check, \
                        patch("sys.stderr", new_callable=io.StringIO) as errors:
                    self.assertEqual(release.main(), 1)
                    self.assertIn("no RC-09 crossing evidence", errors.getvalue())
                    check.assert_not_called()


def with_line_last(sums, name):
    """SHA256SUMS with the line of `name` moved to its end."""
    lines = sums.splitlines(keepends=True)
    moved = [line for line in lines if line.endswith(f"  {name}\n".encode())]
    return b"".join([line for line in lines if line not in moved] + moved)


class R8Form(SyntheticCity):
    """R8 adds three looser rules to R7's form: larger shared maps, nodes that stand their mesh
    by a translation, and bounds that count that place."""

    PART = "part-3"

    def build_r8(self, **changes):
        return self.build(form=release.R8_FORM, **changes)

    def accept(self, version):
        self.assertEqual(release.check_rc09(self.city, version=version), version.sums)

    def placed(self, tier, *nodes):
        extent = dict(TIER_EXTENTS)[tier]
        return {f"modules/{tier}/{self.PART}.glb": positioned(extent, nodes=list(nodes))}

    def build_r7(self, **changes):
        changes.setdefault("maps", compressed_maps(38))
        return self.build(form=release.R7_KTX2, **changes)

    def test_a_node_may_stand_its_mesh_away_by_translation(self):
        self.accept(self.build_r8(models=standing_part(self.PART)))

    def test_r7_refuses_a_placed_node_that_fits_its_bounds(self):
        for tier, extent in TIER_EXTENTS:
            models = {f"modules/{tier}/{self.PART}.glb": stood(extent)}
            with self.subTest(tier=tier):
                self.refuse("unexpected node transform", self.build_r7(models=models))

    def test_rotation_scale_matrix_and_children_are_still_refused(self):
        for key, value in (("rotation", [0, 0, 0, 1]), ("scale", [1, 1, 1]),
                           ("matrix", [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]),
                           ("children", [])):
            for tier, _ in TIER_EXTENTS:
                with self.subTest(key=key, tier=tier):
                    self.refuse("unexpected node transform", self.build_r8(
                        models=self.placed(tier, {"mesh": 0, key: value})))

    def test_a_node_moved_off_the_detail_bounds_is_refused(self):
        self.refuse("min bounds", self.build_r8(
            models=self.placed("detail", {"mesh": 0, "translation": [1, 0, 0]})))

    def test_a_node_moved_off_the_distance_bounds_is_refused(self):
        """Both tiers place it alike, and only the distance model leaves its bounds there."""
        self.refuse("distance bounds", self.build_r8(models={
            f"modules/detail/{self.PART}.glb": stood(1),
            **self.placed("distance", back("wheel"))}))

    def test_a_box_of_another_length_is_refused(self):
        for corner in ([0, 0, 0, 0], [0, 0]):
            box = {"min": corner, "max": [1, 1, 1]}
            with self.subTest(corner=corner), self.assertRaises(ValueError):
                release.moved(box, [0, 0, 0])

    def test_a_node_whose_mesh_is_no_number_is_refused(self):
        self.refuse("nodes and meshes do not match",
                    self.build_r8(models=self.placed("detail", {"mesh": False})))

    def test_every_node_stands_in_the_default_scene(self):
        two = [back("wheel"), back("hub")]
        for case, doc in (("left out", {"scenes": [{"nodes": [0]}]}),
                          ("listed twice", {"scenes": [{"nodes": [0, 1, 1]}]}),
                          ("in another scene", {"scenes": [{"nodes": [0, 1]}, {"nodes": []}],
                                                "scene": 1})):
            for tier, extent in TIER_EXTENTS:
                models = {f"modules/{tier}/{self.PART}.glb": west_of_origin(extent, *two, **doc)}
                with self.subTest(case=case, tier=tier):
                    self.refuse("default scene", self.build_r8(models=models))

    def test_the_flow_stands_in_the_default_scene_too(self):
        version = self.build_r8()
        flow = positioned(1, triangles=134984, scenes=[{"nodes": []}])
        self.refuse("default scene", self.with_flow(version, flow))

    def test_r7_does_not_read_the_scenes(self):
        version = self.build_r7(models={f"modules/detail/{self.PART}.glb":
                                        positioned(1, scenes=[{"nodes": []}])})
        self.accept(version)

    def test_a_translation_that_is_no_vector_is_refused(self):
        for value in ([1, 0], [1, 0, "0"], [float("inf"), 0, 0], None):
            with self.subTest(value=value):
                self.refuse("invalid vector", self.build_r8(
                    models=self.placed("detail", {"mesh": 0, "translation": value})))

    def test_a_node_without_a_mesh_is_refused(self):
        for tier, _ in TIER_EXTENTS:
            with self.subTest(tier=tier):
                self.refuse("node without mesh", self.build_r8(
                    models=self.placed(tier, {"mesh": 0}, {"name": "empty"})))

    def test_a_mesh_no_node_places_and_a_node_of_no_mesh_are_refused(self):
        for case, nodes in (("unused", []), ("past the end", [{"mesh": 0}, {"mesh": 1}]),
                            ("from the end", [{"mesh": 0}, {"mesh": -1}])):
            for tier, _ in TIER_EXTENTS:
                with self.subTest(case=case, tier=tier):
                    self.refuse("nodes and meshes do not match",
                                self.build_r8(models=self.placed(tier, *nodes)))

    def test_a_caller_naming_no_form_gets_the_strict_one(self):
        """The street tools call geometry() for a model and its registered entry alone."""
        doc = {"nodes": [{"mesh": 0, "translation": [1, 0, 0]}], "meshes": []}
        with self.assertRaisesRegex(ValueError, "unexpected node transform"):
            release.geometry(doc, {"file": "part", "triangles": 1})

    def with_flow(self, version, flow):
        """`version` pinned on the city with `flow` as its water model."""
        (self.city / release.FLOW).write_bytes(flow)
        water = json.loads((self.city / release.WATER).read_bytes())
        water["asset"].update(sha256=digest(flow), bytes=len(flow))
        raw = json.dumps(water).encode()
        (self.city / release.WATER).write_bytes(raw)
        return version._replace(pins=dict(
            version.pins, **{release.FLOW: digest(flow), release.WATER: digest(raw)}))

    def test_the_flow_has_no_bounds_so_its_node_may_not_move(self):
        version = self.build_r8()
        flow = positioned(1, triangles=134984, nodes=[{"mesh": 0, "translation": [1, 0, 0]}])
        self.refuse("unexpected node transform", self.with_flow(version, flow))

    def test_a_shared_map_may_hold_24_mib_and_no_more(self):
        self.accept(self.build_r8(maps=sized_maps(24 * 1024**2)))
        self.refuse("size limit .*map-0.ktx2", self.build_r8(maps=sized_maps(24 * 1024**2 + 1)))

    def test_r7_refuses_a_shared_map_over_8_mib(self):
        maps = compressed_maps(38)
        maps["map-0.ktx2"] += bytes(8 * 1024**2)
        self.refuse("size limit .*map-0.ktx2", self.build_r7(maps=maps))

    def test_only_r8_holds_the_looser_rules_and_its_form_holds_no_pins(self):
        older = (release.original(), release.R6_KTX2, release.R7_KTX2)
        for version in older:
            with self.subTest(version=version.name):
                self.assertEqual((version.map_limit, version.part_boxes, version.tier_places),
                                 (8 * 1024**2, release.mesh_boxes, release.unaudited))
                self.assertIsNot(version.model_audit, release.r8_model)
        form = release.R8_FORM
        self.assertEqual((form.name, form.map_limit, form.part_boxes),
                         ("2c4e6706-r8-draft", 24 * 1024**2, release.node_boxes))
        self.assertEqual((form.tier_places, form.model_audit),
                         (release.node_places, release.r8_model))
        for field in ("pins", "register", "register_size", "readme", "table", "distance_bounds",
                      "canal", "sums", "map_count"):
            with self.subTest(field=field):
                self.assertIsNone(getattr(form, field))
        for field in ("exclusions", "map_audit", "table_audit"):
            with self.subTest(field=field):
                self.assertEqual(getattr(form, field), getattr(release.R7_KTX2, field))


class R8Draft(SyntheticCity):
    """`--version 2c4e6706-r8-draft` takes its pins from the city's own bytes and judges the rest
    by R8's form. It approves nothing."""

    def build_draft(self, **changes):
        changes.setdefault("maps", sized_maps(9 * 1024**2))
        changes.setdefault("models", standing_part("part-3"))
        return self.build(form=release.R8_FORM, **changes)

    def rewrite_sums(self, change):
        path = self.city / release.SUMS
        path.write_bytes(change(path.read_bytes()))

    def build_tiers(self, detail, distance):
        """A draft whose turning part stands `detail` and `distance` nodes in its two tiers."""
        self.build_draft(models={
            f"modules/{tier}/part-3.glb": west_of_origin(extent, *nodes)
            for (tier, extent), nodes in zip(TIER_EXTENTS, (detail, distance))})

    def test_the_tiers_of_a_part_place_the_same_named_nodes(self):
        both = [back("wheel"), back("hub")]
        for case, distance in (
                ("translations dropped", [{"name": "wheel", "mesh": 0},
                                          {"name": "hub", "mesh": 0}]),
                ("one node moved", [back("wheel", (1, 500, 0)), back("hub")]),
                ("a node missing", [back("wheel")]),
                ("a node renamed", [back("cog"), back("hub")]),
                ("a name lost", [{"mesh": 0, "translation": [1, 0, 0]}, back("hub")]),
                ("places swapped", [back("wheel"), back("hub", (1, 500, 0))])):
            with self.subTest(case=case):
                self.build_tiers(both, distance)
                self.refuse_draft("nodes differ between the tiers part-3")

    def test_what_stands_in_the_rooms_counts_to_the_node_it_was_taken_from(self):
        for group in release.GROUPS_IN_THE_ROOMS:
            with self.subTest(group):
                for node in ("wheel", "wheel.001"):
                    self.build_tiers([back(node), back(node + group)], [back("wheel")])
                    self.check_draft()

    def test_a_group_without_its_node_or_away_from_it_is_a_node_like_any(self):
        group = "wheel" + release.BEHIND_THE_GATE
        for case, detail, distance in (
                ("another node", [back("hub"), back(group)], [back("hub")]),
                ("away", [back("wheel")], [back("wheel"), back(group, (1, 500, 0))]),
                ("twice", [back("wheel"), back(group), back(group)], [back("wheel")]),
                ("another name", [back("wheel"), back("wheel | behind")], [back("wheel")])):
            with self.subTest(case=case):
                self.build_tiers(detail, distance)
                self.refuse_draft("nodes differ between the tiers part-3")

    def test_the_marks_an_export_gives_a_tier_are_no_part_of_a_name(self):
        self.build_tiers([back("Bed"), back("detail | edge"), back("masonry | detail")],
                         [back("masonry | distance"), back("Bed.001"), back("distance | edge")])
        self.check_draft()

    def test_a_name_that_only_resembles_a_tiers_mark_stays_a_name(self):
        for case, name, without_it in (
                ("one digit", "cog.1", "cog"),
                ("four digits", "cog.1234", "cog"),
                ("digits before the end", "cog.001.hub", "cog.hub"),
                ("a word that begins like the mark", "detailed", "ed"),
                ("a word that ends like the mark", "subdistance", "sub")):
            with self.subTest(case=case):
                self.build_tiers([back(name)], [back(without_it)])
                self.refuse_draft("nodes differ between the tiers part-3")

    def test_the_draft_takes_its_pins_from_the_city(self):
        pinned = self.build_draft()
        draft = release.draft_version(self.city)
        self.assertEqual(draft, pinned._replace(sums=None))
        self.assertEqual(release.check_rc09(self.city, version=draft), pinned.sums)

    def test_the_command_says_draft_and_prints_the_pins_it_found(self):
        pinned = self.build_draft()
        status, out, _ = self.run_main()
        self.assertEqual(status, 0)
        verdict, found = out.split("\n", 1)
        self.assertIn(f"{self.DRAFT}: draft, not pinned, no approval", verdict)
        self.assertEqual(json.loads(found), {
            "pins": pinned.pins, "register": pinned.register,
            "register_size": pinned.register_size, "readme": pinned.readme,
            "table": pinned.table, "distance_bounds": pinned.distance_bounds,
            "canal": pinned.canal, "sums": pinned.sums, "map_count": pinned.map_count})

    def test_the_verdict_says_what_is_recorded_and_not_judged(self):
        self.build_draft()
        verdict = self.run_main()[1].split("\n", 1)[0]
        self.assertIn("Recorded, not judged: the floor grid (heights.bin), the water checkpoints, "
                      "the README and the distance bounds beyond the places of their nodes.",
                      verdict)

    def test_the_draft_has_no_crossing_evidence(self):
        self.build_draft()
        status, out, errors = self.run_main("--require-stair-access")
        self.assertEqual((status, out), (1, ""))
        self.assertIn("no RC-09 crossing evidence", errors)

    def test_right_lines_out_of_name_order_are_named(self):
        pinned = self.build_draft()
        self.rewrite_sums(lambda sums: with_line_last(sums, release.MAPS))
        reason = "lines are right but not in plain name order.*modules/maps.json"
        self.refuse_draft(reason)
        self.refuse(reason, pinned)

    def test_wrong_lines_are_a_mismatch_in_any_order(self):
        self.build_draft()
        self.rewrite_sums(lambda sums: with_line_last(sums, release.MAPS).replace(b"a", b"b", 1))
        self.refuse_draft("SHA256 mismatch .*SHA256SUMS")

    def test_the_draft_still_holds_each_file_to_the_register(self):
        self.build_draft()
        (self.city / RC04).write_bytes(embedded_ktx2(ktx2(BC7_DATA), "occlusionTexture"))
        self.refuse_draft("mismatch")

    def test_the_draft_judges_by_the_r8_form(self):
        turned = positioned(2, nodes=[{"mesh": 0, "rotation": [0, 0, 0, 1]}])
        for reason, changes in (
                ("size limit", {"maps": sized_maps(24 * 1024**2 + 1)}),
                ("not a KTX2", {"rc04": embedded_ktx2(PNG, "baseColorTexture")}),
                ("POSITION extrema", {"models": {"modules/distance/part-3.glb": positioned(
                    2, accessor_max=[2, 3, 2])}}),
                ("unexpected node transform",
                 {"models": {"modules/distance/part-3.glb": turned}}),
                ("min bounds", {"models": {"modules/detail/part-3.glb": positioned(
                    1, nodes=[{"mesh": 0, "translation": [1, 0, 0]}])}}),
                ("colour space", {"bindings": {"map-0.ktx2": {"baseColorTexture": "linear"}}}),
                ("table roof part-5", {"roofs": [roof_row("part-5", [9, 1, -8])]})):
            with self.subTest(reason=reason):
                self.build_draft(**changes)
                self.refuse_draft(reason)

    def test_the_draft_opens_no_path_a_part_id_leads_elsewhere(self):
        self.build_draft()
        placement = json.loads((self.city / release.PLACEMENT).read_bytes())
        placement["parts"][0]["id"] = "../../elsewhere"
        (self.city / release.PLACEMENT).write_bytes(json.dumps(placement).encode())
        self.refuse_draft("unsafe part id")


class R8eForm(SyntheticCity):
    """R8e is R8 with the stones' relief maps and the waterfall's maps. A draft is judged as one
    by what the copy holds."""

    def build_r8e(self, **changes):
        changes.setdefault("maps", stone_maps())
        changes.setdefault("reliefs", relief_maps())
        changes.setdefault("fall", fall_maps())
        return self.build(form=release.R8E_FORM, **changes)

    def refuse_r8e(self, reason, **changes):
        self.build_r8e(**changes)
        self.refuse_draft(reason)

    def refuse_one_map(self, name, raw, reason):
        """A copy whose relief or waterfall map `name` holds `raw` is refused for `reason`."""
        kind, maps = ("fall", fall_maps()) if name in FALL_LAYOUTS else ("reliefs", relief_maps())
        self.refuse_r8e(reason, **{kind: maps | {name: raw}})

    def test_a_copy_with_both_new_things_passes_and_is_pinned_by_its_own_bytes(self):
        pinned = self.build_r8e()
        self.assertEqual(release.draft_version(self.city), pinned._replace(sums=None))
        self.assertEqual(self.check_draft(), pinned.sums)
        # 382 models, 42 shared maps, 6 pinned files, 5 waterfall maps and 4 more.
        self.assertEqual(pinned.file_count, 439)

    def test_the_command_names_r8es_form_and_prints_the_waterfall_maps_sums(self):
        self.build_r8e()
        status, out, _ = self.run_main()
        self.assertEqual(status, 0)
        verdict, found = out.split("\n", 1)
        self.assertIn("by R8e's form", verdict)
        printed = json.loads(found)["pins"]
        self.assertEqual({name: printed.get(name) for name in FALL_LAYOUTS},
                         {name: digest(raw) for name, raw in fall_maps().items()})

    def test_half_an_r8e_is_told_what_it_lacks(self):
        self.refuse_r8e("missing water/fall/lamp-reach.ktx2", fall={})
        self.refuse_r8e("missing relief map ashlar-relief.ktx2", reliefs={})

    def test_each_of_the_five_relief_maps_is_required(self):
        for family in STONE_FAMILIES:
            reliefs = relief_maps()
            del reliefs[f"{family}-relief.ktx2"]
            with self.subTest(family=family):
                self.refuse_r8e(f"missing relief map {family}-relief.ktx2", reliefs=reliefs)

    def test_a_relief_map_of_another_name_is_refused(self):
        for name in ("basalt-relief.ktx2", "ashlar-height.ktx2"):
            with self.subTest(name=name):
                self.refuse_r8e(f"not BC7 or BC5 modules/maps/{name}",
                                reliefs=relief_maps() | {name: relief()})

    def test_a_relief_map_is_bound_as_a_linear_relief_and_nothing_else(self):
        for binding in ({"reliefTexture": "sRGB"}, {**RELIEF_BINDING, "normalTexture": "linear"},
                        {"normalTexture": "linear"}, {}):
            with self.subTest(binding=binding):
                self.refuse_r8e("binding of relief map ashlar-relief.ktx2",
                                bindings={"ashlar-relief.ktx2": binding})

    def test_a_relief_map_is_bc4_under_zstd(self):
        for reason, raw in (("not BC4", relief(BC5_NORMAL)), ("not BC4", relief(BC7_DATA)),
                            ("not zstd", relief(scheme=0))):
            with self.subTest(reason=reason):
                self.refuse_one_map("flags-relief.ktx2", raw, reason)

    def test_a_relief_map_has_every_level_of_4096_texels_in_bc4s_size(self):
        for reason, raw in (
                ("not 4096 x 4096", relief(width=2048, height=2048)),
                ("not 4096 x 4096", relief(height=2048)),
                ("mip chain", relief(levels=12)),
                ("level size", with_level(relief(), 0, uncompressed=16 * 1024**2)),
                ("level size", with_level(relief(), 12, uncompressed=16))):
            with self.subTest(reason=reason):
                self.refuse_one_map("coping-relief.ktx2", raw, reason)

    def test_a_relief_map_needs_its_colour_map_among_the_maps(self):
        maps = {("map-0.ktx2" if name == "ashlar-colour.ktx2" else name): raw
                for name, raw in stone_maps().items()}
        self.refuse_r8e("ashlar-relief.ktx2 without ashlar-colour.ktx2", maps=maps)

    def test_a_relief_maps_colour_map_is_used_in_each_tier(self):
        names = list(stone_maps())
        others = names[1:]  # All but ashlar-colour.
        materials = [material(slot_of(names.index(name), name), i)
                     for i, name in enumerate(others)]
        for tier, extent in TIER_EXTENTS:
            first = {tier: positioned(extent, others, materials=materials)}
            with self.subTest(tier=tier):
                self.refuse_r8e(f"ashlar-relief.ktx2 without ashlar-colour.ktx2 in the {tier}",
                                first=first)

    def test_a_model_that_names_a_relief_map_is_refused(self):
        names = [*stone_maps(), "ashlar-relief.ktx2"]
        for reason, binding in (("relief map named by modules/{}/rc-70-quays.glb", {}),
                                ("wrong format for normal",
                                 material("normalTexture", len(names) - 1))):
            for tier, extent in TIER_EXTENTS:
                materials = [*shared_materials(names[:-1]), binding]
                first = {tier: positioned(extent, names, materials=materials)}
                with self.subTest(reason=reason, tier=tier), patch("sys.stderr", io.StringIO()):
                    self.refuse_r8e(reason.format(tier), first=first)

    def test_a_map_of_another_kind_that_no_model_uses_is_still_refused(self):
        self.refuse_r8e("wrong detail maps",
                        reliefs=relief_maps() | {"spare.ktx2": ktx2(BC7_COLOUR)})

    def test_a_missing_extra_or_renamed_waterfall_map_is_named(self):
        for reason, change in (
                ("missing water/fall/web.ktx2", lambda fall: (fall / "web.ktx2").unlink()),
                ("unexpected water/fall/spray.ktx2",
                 lambda fall: (fall / "spray.ktx2").write_bytes(b"spray")),
                ("missing water/fall/web.ktx2, unexpected water/fall/webs.ktx2",
                 lambda fall: (fall / "web.ktx2").rename(fall / "webs.ktx2"))):
            with self.subTest(reason=reason):
                pinned = self.build_r8e()
                change(self.city / "water/fall")
                self.refuse(reason, pinned)
                self.refuse_draft(reason)

    def test_a_link_in_place_of_a_waterfall_map_is_refused(self):
        pinned = self.build_r8e()
        path = self.city / "water/fall/web.ktx2"
        path.unlink()
        path.symlink_to("shreds.ktx2")
        self.refuse("symlink water/fall/web.ktx2", pinned)

    def test_each_waterfall_map_keeps_its_format_and_levels(self):
        for name, (vk_format, texel, levels) in FALL_LAYOUTS.items():
            other_format = RG8_UNORM if vk_format == R8_UNORM else R8_UNORM
            other_levels = 2 if levels == 1 else levels - 1
            for reason, raw in (
                    (f"not VkFormat {vk_format} {name}", volume(other_format, texel, levels)),
                    (f"not {levels} mip levels {name}", volume(vk_format, texel, other_levels))):
                with self.subTest(reason=reason):
                    self.refuse_one_map(name, raw, reason)

    def test_a_waterfall_map_is_one_3d_image_stored_as_it_is(self):
        plumes = (RGBA8, 4, 5)
        for reason, raw in (("not a KTX2", PNG + bytes(80)),
                            ("supercompressed", volume(*plumes, scheme=2)),
                            ("not one 3D image", volume(*plumes, depth=0)),
                            ("not one 3D image", volume(*plumes, layers=2)),
                            ("not one 3D image", volume(*plumes, faces=6))):
            with self.subTest(reason=reason):
                self.refuse_one_map("water/fall/plumes.ktx2", raw, reason)

    def test_every_level_of_a_waterfall_map_has_its_size(self):
        whole = volume(RGBA8, 4, 5)
        short = level_entry(whole, 1)[1] - 4
        for reason, raw in (("level range", whole[:-1]),
                            ("level size", with_level(whole, 0, uncompressed=8)),
                            ("level size", with_level(whole, 1, length=short)),
                            ("level size", with_level(whole, 1, length=short, uncompressed=short))):
            with self.subTest(reason=reason):
                self.refuse_one_map("water/fall/shreds.ktx2", raw, reason)

    def test_a_waterfall_map_may_hold_48_mib_and_no_more(self):
        fall = fall_maps()
        name = "water/fall/plumes.ktx2"
        limit = 48 * 1024**2
        largest = fall[name] + bytes(limit - len(fall[name]))
        pinned = self.build_r8e(fall=fall | {name: largest})
        self.assertEqual(self.check_draft(), pinned.sums)
        self.refuse_r8e("size limit .*plumes.ktx2", fall=fall | {name: largest + b"0"})

    def test_r8s_form_still_refuses_a_relief_map(self):
        self.refuse("not BC7 or BC5", self.build(form=release.R8_FORM, maps=stone_maps(),
                                                 reliefs=relief_maps()))

    def test_r8s_form_still_refuses_water_fall(self):
        self.refuse("unexpected water/fall", self.build(form=release.R8_FORM, fall=fall_maps()))

    def test_only_r8es_form_holds_the_new_things_and_it_holds_no_pins(self):
        for version in (release.original(), release.R6_KTX2, release.R7_KTX2, release.R8_KTX2,
                        release.R8_FORM):
            with self.subTest(version=version.name):
                self.assertEqual((version.relief_families, dict(version.fall_maps)), ((), {}))
        form, r8 = release.R8E_FORM, release.R8_FORM
        self.assertEqual({field for field in form._fields
                          if getattr(form, field) != getattr(r8, field)},
                         {"relief_families", "fall_maps"})

    # The stone's grain maps.

    def test_the_next_city_with_both_grains_passes_and_is_pinned_by_its_own_bytes(self):
        pinned = self.build_r8e(grains=grain_maps())
        self.assertEqual(release.draft_version(self.city), pinned._replace(sums=None))
        self.assertEqual(self.check_draft(), pinned.sums)
        self.assertEqual(pinned.file_count, 443)  # The 439 without grain and its four maps.

    def test_the_buildings_grain_may_stand_without_the_floors(self):
        pinned = self.build_r8e(grains=grain_maps(BUILDING_GRAIN))
        self.assertEqual(self.check_draft(), pinned.sums)

    def test_half_a_grain_is_refused(self):
        for pair in (BUILDING_GRAIN, FLOOR_GRAIN):
            for lacking, held in (pair, pair[::-1]):
                names = [name for name in (*BUILDING_GRAIN, *FLOOR_GRAIN) if name != lacking]
                with self.subTest(lacking=lacking):
                    self.refuse_r8e(f"half a grain: {held} without {lacking}",
                                    grains=grain_maps(names))

    def test_the_floors_grain_without_the_buildings_is_refused(self):
        self.refuse_r8e("floor grain without the building grain",
                        grains=grain_maps(FLOOR_GRAIN))

    def test_a_grain_map_is_bound_as_its_own_linear_map_and_nothing_else(self):
        for name, (_, right) in GRAIN_LAYOUTS.items():
            (slot,) = right
            for binding in ({slot: "sRGB"}, {**right, "normalTexture": "linear"},
                            RELIEF_BINDING, {}):
                with self.subTest(name=name, binding=binding):
                    self.refuse_r8e(f"binding of grain map {name}", grains=grain_maps(),
                                    bindings={name: binding})

    def test_a_grain_map_is_rgba8_of_its_side_with_every_level_under_zstd(self):
        for name, (side, _) in GRAIN_LAYOUTS.items():
            other_side = 3072 - side
            for reason, raw in (
                    ("not VkFormat 37", grain_map(side, vk_format=BC7_DATA)),
                    (f"not {side} x {side}", grain_map(other_side)),
                    (f"not {side} x {side}", grain_map(side, height=side // 2)),
                    ("not one 2D image", grain_map(side, depth=1)),
                    ("incomplete mip chain", grain_map(side, levels=side.bit_length() - 1)),
                    ("not zstd supercompressed", grain_map(side, scheme=0)),
                    ("level size", with_level(grain_map(side), 0, uncompressed=side * side)),
                    ("level size", with_level(grain_map(side), side.bit_length() - 1,
                                              uncompressed=16))):
                with self.subTest(name=name, reason=reason):
                    self.refuse_r8e(f"{reason} modules/maps/{name}",
                                    grains=grain_maps() | {name: raw})

    def test_a_model_that_names_a_grain_map_is_refused(self):
        name = "near-stone-relief.ktx2"
        names = [*stone_maps(), name]
        for tier, extent in TIER_EXTENTS:
            materials = [*shared_materials(names[:-1]), {}]
            first = {tier: positioned(extent, names, materials=materials)}
            with self.subTest(tier=tier), patch("sys.stderr", io.StringIO()):
                self.refuse_r8e(f"grain map named by modules/{tier}/rc-70-quays.glb",
                                grains=grain_maps(), first=first)

    def test_r8s_form_still_refuses_a_grain_map(self):
        self.refuse("not BC7 or BC5 modules/maps/near-stone-relief.ktx2",
                    self.build(form=release.R8_FORM, grains=grain_maps()))

    # Base colour factors.

    def tinted_part(self, factor, **named):
        return {f"modules/{tier}/part-3.glb": tinted(extent, factor, **named)
                for tier, extent in TIER_EXTENTS}

    def test_a_colour_factor_from_0_to_1_passes(self):
        pinned = self.build_r8e(models=self.tinted_part([0, 0.5, 1, 1]))
        self.assertEqual(self.check_draft(), pinned.sums)

    def test_a_colour_factor_outside_0_to_1_is_refused_naming_part_and_material(self):
        for factor in ([1.5, 1, 1, 1], [1, 1, 1, -0.1], [1, float("nan"), 1, 1]):
            for tier, extent in TIER_EXTENTS:
                models = {f"modules/{tier}/part-3.glb": tinted(extent, factor, name="Moss")}
                reason = (f"baseColorFactor outside 0 to 1: modules/{tier}/part-3.glb "
                          "material Moss$")
                with self.subTest(factor=factor, tier=tier):
                    self.refuse_r8e(reason, models=models)

    def test_a_colour_factor_that_is_not_four_numbers_is_refused(self):
        for factor in ([], [1, 1, 1], [1, 1, 1, 1, 1], [1, 1, 1, "1"], [1, 1, 1, True], 1, None):
            with self.subTest(factor=factor):
                self.refuse_r8e("baseColorFactor is not four numbers: .* material Moss$",
                                models=self.tinted_part(factor, name="Moss"))

    def test_a_material_without_a_name_is_named_by_its_number(self):
        self.refuse_r8e("part-3.glb material 0$", models=self.tinted_part([2, 1, 1, 1]))

    def test_the_flows_colour_factor_is_held_too(self):
        self.build_r8e()
        flow = positioned(1, triangles=134984, materials=[
            {"name": "Foam", "pbrMetallicRoughness": {"baseColorFactor": [2, 1, 1, 1]}}])
        (self.city / release.FLOW).write_bytes(flow)
        water = json.loads((self.city / release.WATER).read_bytes())
        water["asset"].update(sha256=digest(flow), bytes=len(flow))
        (self.city / release.WATER).write_bytes(json.dumps(water).encode())
        self.refuse_draft("outside 0 to 1: water/flow.glb material Foam")

    def test_r8s_form_does_not_read_colour_factors(self):
        version = self.build(form=release.R8_FORM, models=self.tinted_part([2, 1, 1, 1]))
        self.assertEqual(release.check_rc09(self.city, version=version), version.sums)

    # The family's colour map is the stone's base colour.

    def test_a_colour_map_no_material_binds_as_base_colour_is_refused_in_each_tier(self):
        names = list(stone_maps())
        for case, binding in (("a glow", material("emissiveTexture", 0)), ("unbound", {})):
            for tier, extent in TIER_EXTENTS:
                materials = [binding, *shared_materials(names)[1:]]
                first = {tier: positioned(extent, names, materials=materials)}
                reason = (f"ashlar-relief.ktx2 without ashlar-colour.ktx2 in the {tier} tier: "
                          "no material binds it as base colour")
                with self.subTest(case=case, tier=tier), patch("sys.stderr", io.StringIO()):
                    self.refuse_r8e(reason, first=first)

    # The waterfall's maps.

    def test_a_waterfall_map_of_one_texel_depth_is_refused(self):
        flat = volume(RGBA8, 4, 5, width=16, height=16, depth=1)
        self.refuse_one_map("water/fall/plumes.ktx2", flat,
                            "not one 3D image water/fall/plumes.ktx2")

    def test_a_waterfall_map_too_small_for_its_levels_is_refused(self):
        small = volume(RGBA8, 4, 5, width=8, height=8, depth=8)
        self.refuse_one_map("water/fall/plumes.ktx2", small,
                            "too small for 5 mip levels water/fall/plumes.ktx2")

    def test_a_waterfall_maps_longest_side_may_be_its_depth(self):
        deep = volume(RGBA8, 4, 5, width=4, height=4, depth=16)
        pinned = self.build_r8e(fall=fall_maps() | {"water/fall/plumes.ktx2": deep})
        self.assertEqual(self.check_draft(), pinned.sums)

    def test_a_wrong_stored_length_and_a_wrong_declared_size_are_told_apart(self):
        whole = volume(RGBA8, 4, 5)
        short = level_entry(whole, 1)[1] - 4
        for reason, raw in (
                ("^stored level size", with_level(whole, 1, length=short)),
                ("^level size", with_level(whole, 0, uncompressed=8))):
            with self.subTest(reason=reason):
                self.refuse_one_map("water/fall/shreds.ktx2", raw,
                                    f"{reason} water/fall/shreds.ktx2")

    # What the folder lacks or has too much.

    def test_a_listed_file_missing_on_disk_is_named(self):
        for name in ("modules/maps/ashlar-relief.ktx2", "modules/maps/floor-stone-surface.ktx2",
                     "modules/detail/part-3.glb"):
            with self.subTest(name=name):
                pinned = self.build_r8e(grains=grain_maps())
                (self.city / name).unlink()
                self.refuse(f"^missing {name}$", pinned)
                self.refuse_draft(f"^missing {name}$")

    def test_a_file_too_many_is_named(self):
        for name in ("modules/maps/basalt-relief.ktx2", "modules/detail/spare.glb", "notes.txt"):
            with self.subTest(name=name):
                pinned = self.build_r8e()
                (self.city / name).write_bytes(b"spare")
                self.refuse(f"^unexpected {name}$", pinned)
                self.refuse_draft(f"^unexpected {name}$")

    def test_a_renamed_file_is_named_both_ways(self):
        self.build_r8e()
        maps = self.city / "modules/maps"
        (maps / "flags-relief.ktx2").rename(maps / "flag-relief.ktx2")
        self.refuse_draft("^missing modules/maps/flags-relief.ktx2, "
                          "unexpected modules/maps/flag-relief.ktx2$")

    # Which form judged.

    def test_every_draft_verdict_says_which_form_judged(self):
        for form, build in (("R8e's", self.build_r8e),
                            ("R8's", lambda: self.build(form=release.R8_FORM))):
            with self.subTest(form=form):
                build()
                status, out, _ = self.run_main()
                self.assertEqual(status, 0)
                self.assertIn(f"by {form} form", out.split("\n", 1)[0])
                (self.city / release.TABLE).write_bytes(b"()")
                status, out, errors = self.run_main()
                self.assertEqual((status, out), (1, ""))
                self.assertEqual(errors, "Offline integrity failed: table without deck or roofs, "
                                         f"judged by {form} form\n")


class TallWindows(SyntheticCity):
    """R8e with windows has one more part, the tall windows, whose nodes hold a matrix."""

    def build_windows(self, raw=None, **changes):
        changes.setdefault("windows", both_tiers(raw or window_glb(*two_windows())))
        changes.setdefault("maps", stone_maps())
        changes.setdefault("reliefs", relief_maps())
        changes.setdefault("fall", fall_maps())
        changes.setdefault("form", release.R8E_WINDOWS_FORM)
        return self.build(**changes)

    def refuse_windows(self, reason, raw=None, **changes):
        self.build_windows(raw, **changes)
        self.refuse_draft(reason)

    def refuse_changed(self, reason, change):
        """The two windows, their nodes changed by `change`, are refused for `reason`."""
        nodes, tops = two_windows()
        change(nodes, tops)
        self.refuse_windows(reason, window_glb(nodes, tops))

    def test_a_part_of_turned_windows_passes_and_is_pinned_by_its_own_bytes(self):
        pinned = self.build_windows()
        self.assertEqual(release.draft_version(self.city), pinned._replace(sums=None))
        self.assertEqual(self.check_draft(), pinned.sums)
        self.assertEqual(release.check_rc09(self.city, version=pinned), pinned.sums)
        # R8e's 439 files and the two tiers of the windows.
        self.assertEqual((pinned.part_count, pinned.file_count), (192, 441))

    def test_the_command_names_the_form_with_tall_windows(self):
        self.build_windows()
        status, out, errors = self.run_main()
        self.assertEqual((status, errors), (0, ""))
        self.assertIn("192 paired rows by R8e's form with tall windows",
                      out.split("\n", 1)[0])

    def test_a_matrix_within_a_ten_thousandth_passes(self):
        nodes, tops = two_windows()
        nodes[tops[0]]["matrix"][5] += 5e-5
        pinned = self.build_windows(window_glb(nodes, tops))
        self.assertEqual(self.check_draft(), pinned.sums)

    def test_a_matrix_that_is_no_upright_turn_of_a_known_size_is_refused(self):
        c, s = 0.999950000416665, 0.009999833334167  # A hundredth of a radian.
        place = [10, 0, 0, 1]
        for case, turn in (
                ("about another axis", [1, 0, 0, 0, 0, 0, 1, 0, 0, -1, 0, 0]),
                ("tilted", [c, s, 0, 0, -s, c, 0, 0, 0, 0, 1, 0]),
                ("a third size", [1.2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]),
                ("half of the wide size", [1.0426, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]),
                ("mirrored", [-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]),
                ("upside down", [1, 0, 0, 0, 0, -1, 0, 0, 0, 0, -1, 0]),
                ("a last row of its own", [1, 0, 0, 1, 0, 1, 0, 0, 0, 0, 1, 0])):
            with self.subTest(case=case):
                self.refuse_windows(f"window {FIRST}: not an upright turn of a known size",
                                    one_window(turn + place))

    def with_houses_of_even_windows(self, *houses):
        kind = release.TURNED_KINDS[release.WINDOW_PART]._replace(
            even_houses=dict.fromkeys(houses, release.SMALL_WALL_SIZES))
        return patch.object(release, "TURNED_KINDS",
                            {**release.TURNED_KINDS, release.WINDOW_PART: kind})

    def test_a_window_of_a_house_with_smaller_walls_stands_in_one_even_size(self):
        house = FIRST.split(".")[0]
        for size in (0.55, 0.8207, 1.05):
            matrix = [*release.turned_matrix(math.radians(13.75), (size,) * 3, (10, 0, 0))]
            with self.subTest(size=size), self.with_houses_of_even_windows(house):
                box = release.box_through(matrix, {"min": [0, 0, 0], "max": [1, 2, 3]})
                pinned = self.build_windows(one_window(matrix), registered_windows={
                    "bounds": box, "triangles": PLACED_TRIANGLES // 2})
                self.assertEqual(self.check_draft(), pinned.sums)

    def test_a_window_of_such_a_house_is_not_uneven_and_not_of_any_size(self):
        house = FIRST.split(".")[0]
        for case, size in (("too small", (0.549,) * 3), ("too large", (1.051,) * 3),
                           ("wider than high", (0.81, 0.8, 0.8)), ("flat", (0.8, 0.8, 0.79)),
                           ("mirrored", (0.8, 0.8, -0.8)), ("upside down", (0.8, -0.8, 0.8))):
            matrix = [*release.turned_matrix(0, size, (10, 0, 0))]
            with self.subTest(case=case), self.with_houses_of_even_windows(house):
                self.refuse_windows(f"window {FIRST}: not an upright turn of a known size",
                                    one_window(matrix))

    def test_a_window_of_any_other_house_keeps_to_the_known_sizes(self):
        matrix = [*release.turned_matrix(0, (0.8,) * 3, (10, 0, 0))]
        with self.with_houses_of_even_windows("part-6"):
            self.refuse_windows(f"window {FIRST}: not an upright turn of a known size",
                                one_window(matrix))

    def test_the_drum_of_the_weigh_house_takes_larger_windows(self):
        kind = release.TURNED_KINDS[release.WINDOW_PART]
        for size, taken in ((0.99, False), (1.28, True), (1.31, False)):
            matrix = release.turned_matrix(0, (size,) * 3, (0, 0, 0))
            with self.subTest(size=size):
                self.assertEqual((size,) * 3 in release.sizes_for(kind, "weigh-house", matrix),
                                 taken)

    ROUND_WALL_STANDS = (("drum-wall", [0, 9, 0]), ("drum-wall-near", [0, 0, 0]))

    def test_the_round_wall_has_its_windows_by_the_names_the_game_knows(self):
        windows = [(f"weigh-house.window-{number}", []) for number in range(27, 47)]
        release.require_round_wall_windows(self.ROUND_WALL_STANDS, windows)
        renamed = [*windows[1:-1], ("weigh-house.window-47", [])]
        with self.assertRaisesRegex(
                ValueError, "missing: weigh-house.window-27, weigh-house.window-46$"):
            release.require_round_wall_windows(self.ROUND_WALL_STANDS, renamed)

    def test_an_older_weigh_house_has_no_such_windows(self):
        release.require_round_wall_windows((("weigh-house", [0, 0, 0]),), ())

    def test_a_release_whose_round_wall_misses_its_windows_is_refused(self):
        house = FIRST.split(".")[0]
        self.build_windows()
        self.check_draft()
        nameless = ""  # As the nodes of the small city's houses are: each of them stands the wall.
        with patch.multiple(release, ROUND_WALL_HOUSE=house, ROUND_WALL=nameless):
            self.refuse_draft("windows of the round wall missing: weigh-house.window-27, ")

    def test_a_window_fitted_to_its_house_has_a_size_of_that_house_alone(self):
        kind = release.TURNED_KINDS[release.WINDOW_PART]
        self.assertEqual(dict(kind.fitted_sizes), {
            "arcades": (1.07,), "great-stair": (0.88,), "infill": (0.5, 1.39),
            "side-stairs": (0.62,), "upper-court": (1.03, 1.55),
            "works-04-arched-forecourt-lights": (1.1, 1.2)})
        for house, size, taken in (("arcades", 1.07, True), ("arcades", 1.08, False),
                                   ("arcades", 0.88, False), ("infill", 0.5, True),
                                   ("infill", 0.9, False), ("upper-court", 1.55, True),
                                   ("part-5", 1.07, False)):
            matrix = release.turned_matrix(0, (size,) * 3, (0, 0, 0))
            with self.subTest(house=house, size=size):
                self.assertEqual((size,) * 3 in release.sizes_for(kind, house, matrix), taken)

    def test_a_fitted_window_stands_and_an_uneven_one_is_refused(self):
        house, kinds = FIRST.split(".")[0], release.TURNED_KINDS
        fitted = kinds[release.WINDOW_PART]._replace(fitted_sizes={house: (1.39,)})
        with patch.object(release, "TURNED_KINDS", kinds | {release.WINDOW_PART: fitted}):
            matrix = [*release.turned_matrix(math.radians(13.75), (1.39,) * 3, (10, 0, 0))]
            box = release.box_through(matrix, {"min": [0, 0, 0], "max": [1, 2, 3]})
            pinned = self.build_windows(one_window(matrix), registered_windows={
                "bounds": box, "triangles": PLACED_TRIANGLES // 2})
            self.assertEqual(self.check_draft(), pinned.sums)
            self.refuse_windows(f"window {FIRST}: not an upright turn of a known size", one_window(
                [*release.turned_matrix(0, (1.39, 1.39, 1.3), (10, 0, 0))]))

    def test_twelve_small_houses_have_windows_in_one_even_size_and_no_roof_does(self):
        kinds = release.TURNED_KINDS
        self.assertEqual(sorted(house for house, sizes
                                in kinds[release.WINDOW_PART].even_houses.items()
                                if sizes == (0.55, 1.05)),
                         ["garden-02-west-cloister", "garden-04-south-loggia",
                          "garden-07-vine-terrace", "garden-10-lantern-loggia",
                          "garden-15-copper-conservatory", "site-01-west-archive",
                          "site-05-terrace-observatory", "site-06-canal-house",
                          "site-17-orchard-lodge", "site-18-east-exchange", "site-20-north-watch",
                          "site-21-north-rotunda"])
        self.assertEqual(kinds[release.ROOF_PART].even_houses, {})

    def test_a_window_whose_last_matrix_number_is_not_one_is_refused(self):
        self.refuse_windows(f"window {FIRST}: not an upright turn of a known size",
                            one_window([*STRAIGHT[:15], 2]))

    def test_a_matrix_that_is_not_sixteen_numbers_is_refused(self):
        for case, matrix in (("short", STRAIGHT[:15]), ("a word", [*STRAIGHT[:15], "1"]),
                             ("no number", [*STRAIGHT[:12], float("nan"), 0, 0, 1])):
            with self.subTest(case=case):
                self.refuse_windows(f"window {FIRST}: matrix is not 16 finite numbers",
                                    one_window(matrix))

    def test_a_window_with_a_level_missing_or_doubled_is_refused(self):
        for case, levels in (("missing", (0, 4)), ("none", ()), ("middle doubled", (0, 3, 3)),
                             ("two nears", (0, 1, 4)), ("one too many", (0, 3, 4, 4))):
            with self.subTest(case=case):
                self.refuse_windows(
                    f"window {FIRST}: not one level for each of near, middle, far",
                    one_window(levels=levels))

    def test_a_mesh_name_that_is_no_level_is_refused(self):
        for case, name in (("another word", "tall-window-nearest"),
                           ("closed by its name", "tall-window-near-a-closed")):
            meshes = (name, *WINDOW_MESHES[1:])
            with self.subTest(case=case):
                self.refuse_windows(f"window {FIRST}: {name} is no level",
                                    one_window(meshes=meshes))

    def test_a_closed_mesh_called_closed_under_an_open_name_is_refused(self):
        meshes = [*LEVELS, *(f"{name}-closed" for name in LEVELS)]
        self.refuse_windows(f"window {SECOND}: tall-window-near-b-closed is no level",
                            window_glb(*two_windows(), meshes))

    def test_a_node_named_otherwise_than_its_mesh_is_refused(self):
        self.refuse_changed(
            f"window {FIRST}: node tall-window-near-b places mesh tall-window-near-a",
            lambda nodes, tops: nodes[0].update(name="tall-window-near-b"))

    def test_a_level_node_holds_nothing_but_its_name_and_mesh(self):
        for key, value in (("translation", [0, 0, 0]), ("matrix", STRAIGHT), ("children", []),
                           ("scale", [1, 1, 1])):
            with self.subTest(key=key):
                self.refuse_changed(f"window {FIRST}: a level node holds more or less than a "
                                    "name and a mesh",
                                    lambda nodes, tops: nodes[1].update({key: value}))

    def test_a_top_node_holds_a_name_a_matrix_and_children_and_nothing_else(self):
        for case, change in (
                ("a mesh", lambda top: top.update(mesh=0)),
                ("a translation", lambda top: top.update(translation=[0, 0, 0])),
                ("no matrix", lambda top: top.pop("matrix")),
                ("no children", lambda top: top.pop("children"))):
            with self.subTest(case=case):
                self.refuse_changed(f"window {FIRST}: its node does not hold just a name, a "
                                    "matrix and children",
                                    lambda nodes, tops: change(nodes[tops[0]]))

    def test_a_window_is_named_after_a_house_of_the_register(self):
        for name in ("cellar.window-00", "part-5.window-1", "part-5.window-001", "part-5",
                     "part-5.window-\u0661\u0662", f"{WINDOWS_PART}.window-00",
                     "part-5.door-00"):
            with self.subTest(name=name):
                self.refuse_windows(f"window {name}: not HOUSE.window-NN of a house of the "
                                    "register", one_window(name=name))

    def test_a_window_name_stands_once(self):
        self.refuse_changed(f"window {FIRST}: named twice",
                            lambda nodes, tops: nodes[tops[1]].update(name=FIRST))

    def test_every_node_is_one_window_or_one_of_its_levels(self):
        for case, change in (
                ("a stray level", lambda nodes, tops: nodes.append(
                    {"name": "tall-window-far", "mesh": 4})),
                ("a window left out of the scene", lambda nodes, tops: tops.pop()),
                ("a window twice in the scene", lambda nodes, tops: tops.append(tops[0])),
                ("a level shared", lambda nodes, tops: nodes[tops[1]].update(
                    children=nodes[tops[0]]["children"]))):
            with self.subTest(case=case):
                reason = ("named twice" if case == "a window twice in the scene"
                          else "nodes are not each one window or one level of it")
                self.refuse_changed(reason, change)

    def test_a_mesh_nobody_places_is_still_one_of_the_levels(self):
        meshes = [*WINDOW_MESHES, "cathedral"]
        self.refuse_windows("tall-windows.glb: mesh cathedral is no level",
                            window_glb(*two_windows(), meshes))

    def test_the_bounds_are_the_boxes_corners_through_the_matrices(self):
        for side, bounds in (
                ("min", {"min": [10, 0, 0], "max": [23, 2.0156, 3]}),
                ("max", {"min": [10, 0, -1.0426], "max": [23, 2, 3]})):
            with self.subTest(side=side):
                self.refuse_windows(f"{side} bounds .*tall-windows.glb",
                                    registered_windows={"bounds": bounds})

    def test_the_triangles_are_counted_over_the_placed_nodes(self):
        for case, triangles in (("once a mesh", len(WINDOW_MESHES)), ("one short", 5)):
            with self.subTest(case=case):
                self.refuse_windows("triangle count .*tall-windows.glb",
                                    registered_windows={"triangles": triangles})

    def test_both_tiers_stand_the_same_windows_at_the_same_places(self):
        moved = list(STRAIGHT)
        moved[13] = 0.00001
        tiers = {"detail": window_glb(*two_windows()),
                 "distance": window_glb(*window_nodes((FIRST, moved, OPEN),
                                                      (SECOND, TURNED_WIDE, CLOSED)))}
        self.refuse_windows("nodes differ between the tiers tall-windows", windows=tiers)

    def test_no_other_part_may_hold_a_matrix(self):
        for tier, extent in TIER_EXTENTS:
            name = f"modules/{tier}/part-3.glb"
            turned = positioned(extent, nodes=[{"mesh": 0, "matrix": STRAIGHT}])
            with self.subTest(tier=tier):
                self.refuse_windows(f"unexpected node transform .*{name}",
                                    models={name: turned})

    def test_the_form_with_tall_windows_needs_them(self):
        pinned = self.build(form=release.R8E_WINDOWS_FORM, maps=stone_maps(),
                            reliefs=relief_maps(), fall=fall_maps())
        self.refuse("paired inventory", pinned)

    def test_r8es_form_still_refuses_the_window_part(self):
        self.refuse("paired inventory", self.build_windows(form=release.R8E_FORM))

    def test_only_the_form_with_tall_windows_holds_them_and_it_holds_no_pins(self):
        for version in (release.original(), release.R6_KTX2, release.R7_KTX2, release.R8_KTX2,
                        release.R8E1_KTX2, release.R8_FORM, release.R8E_FORM):
            with self.subTest(version=version.name):
                self.assertEqual((version.window_part, version.part_count), (None, 191))
        form, r8e = release.R8E_WINDOWS_FORM, release.R8E_FORM
        self.assertEqual({field for field in form._fields
                          if getattr(form, field) != getattr(r8e, field)}, {"window_part"})


class RoofedCity(SyntheticCity):
    """Builds the city with tall windows and copper barrel roofs."""

    def build_roofs(self, raw=None, **changes):
        changes.setdefault("barrel_roofs", both_tiers(raw or roof_glb(*roof_nodes())))
        changes.setdefault("windows", both_tiers(window_glb(*two_windows())))
        changes.setdefault("maps", stone_maps())
        changes.setdefault("reliefs", relief_maps())
        changes.setdefault("fall", fall_maps())
        changes.setdefault("form", release.R8E_ROOFS_FORM)
        changes.setdefault("roofs", self.table_roofs(self.part_5_row(alt=1603)))
        return self.build(**changes)

    def table_roofs(self, *rows):
        """The table's roofs: `rows`, and the right row of each other house with a roof."""
        return [*rows, *(roof_row(f"part-{house}", house_place(house), alt=1603)
                         for house in OTHER_HOUSES)]

    def part_5_row(self, **heights):
        return roof_row("part-5", [8, 1, -8], **heights)


class BarrelRoofs(RoofedCity):
    """R8e with windows and roofs has one more part again: 31 copper barrel roofs, stood by
    turned nodes as the windows are."""

    def refuse_roofs(self, reason, raw=None, **changes):
        self.build_roofs(raw, **changes)
        self.refuse_draft(reason)

    def refuse_changed(self, reason, change):
        """The roofs, their nodes changed by `change`, are refused for `reason`."""
        nodes, tops, meshes = roof_nodes()
        change(nodes, tops, meshes)
        self.refuse_roofs(reason, roof_glb(nodes, tops, meshes))

    def test_a_right_roofs_part_passes_and_is_pinned_by_its_own_bytes(self):
        pinned = self.build_roofs()
        self.assertEqual(release.draft_version(self.city), pinned._replace(sums=None))
        self.assertEqual(self.check_draft(), pinned.sums)
        # The 441 files with tall windows and the two tiers of the roofs.
        self.assertEqual((pinned.part_count, pinned.file_count), (193, 443))

    def test_the_command_names_the_form_with_windows_and_roofs(self):
        self.build_roofs()
        status, out, errors = self.run_main()
        self.assertEqual((status, errors), (0, ""))
        self.assertIn("193 paired rows by R8e's form with windows and roofs", out.split("\n", 1)[0])

    def test_a_roof_is_named_after_a_house_of_the_register(self):
        for name in ("cellar.roof-0", f"{ROOFS_PART}.roof-0", f"{WINDOWS_PART}.roof-0",
                     "part-5.roof-00", "part-5.roof-\u0661", "part-5", "part-5.window-00"):
            with self.subTest(name=name):
                self.refuse_roofs(f"roof {name}: not HOUSE.roof-N of a house of the register",
                                  roofs_with(name=name))

    def test_a_window_is_no_window_of_the_roofs_part(self):
        name = f"{ROOFS_PART}.window-00"
        self.refuse_roofs(f"window {name}: not HOUSE.window-NN of a house of the register",
                          windows=both_tiers(one_window(name=name)))

    def test_a_roof_name_stands_once(self):
        self.refuse_roofs(f"roof {ROOF}: named twice",
                          roof_glb(*roof_nodes((ROOFS[0], ROOFS[0], *ROOFS[2:]))))

    def test_the_scene_holds_30_roofs_or_the_31_up_to_r12(self):
        for count in (30, 31):
            with self.subTest(count=count):
                release.require_every_roof({"scenes": [{"nodes": list(range(count))}]}, "roofs")
        one_more = roof("part-60.roof-0", (0, 5, 0))
        for count, roofs in ((29, ROOFS[:-2]), (32, (*ROOFS, one_more))):
            with self.subTest(count=count):
                self.refuse_roofs(f"{count} roofs, not 30 or 31",
                                  roof_glb(*roof_nodes(roofs)),
                                  registered_barrel_roofs={"triangles": 3 * count})

    def test_a_missing_level_is_refused(self):
        self.refuse_changed(f"roof {ROOF}: not one level for each of near, middle, far",
                            lambda nodes, tops, meshes: nodes[tops[0]].update(children=[0, 2]))

    def test_two_near_levels_are_refused(self):
        def near_twice(nodes, tops, meshes):
            nodes[1]["name"] = meshes[1] = "barrel-roof-near"

        self.refuse_changed(f"roof {ROOF}: not one level for each of near, middle, far",
                            near_twice)

    def test_a_mesh_of_an_unknown_name_is_refused(self):
        def renamed(nodes, tops, meshes):
            nodes[0]["name"] = meshes[0] = "tall-window-near-a"

        self.refuse_changed(f"roof {ROOF}: tall-window-near-a is no level", renamed)
        self.refuse_changed("barrel-roofs.glb: mesh dome is no level",
                            lambda nodes, tops, meshes: meshes.append("dome"))

    def test_each_roof_has_three_meshes_of_its_own(self):
        for case, change in (
                ("a mesh of another roof", lambda nodes, tops, meshes: nodes[4].update(mesh=0)),
                ("a mesh of nobody",
                 lambda nodes, tops, meshes: meshes.append("barrel-roof-far"))):
            with self.subTest(case=case):
                self.refuse_changed("each mesh is not of exactly one roof .*barrel-roofs", change)

    def test_a_turned_over_or_scaled_matrix_is_refused(self):
        place = [8, 2, -8, 1]
        for case, turn in (
                ("upside down", [1, 0, 0, 0, 0, -1, 0, 0, 0, 0, -1, 0]),
                ("mirrored", [-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]),
                ("the wide window's size", [1.0426, 0, 0, 0, 0, 1.0078, 0, 0, 0, 0, 1, 0]),
                ("higher", [1, 0, 0, 0, 0, 1.01, 0, 0, 0, 0, 1, 0])):
            with self.subTest(case=case):
                self.refuse_roofs(f"roof {ROOF}: not an upright turn of a known size",
                                  roofs_with(matrix=turn + place))

    def test_a_node_nobody_holds_is_refused(self):
        self.refuse_changed(
            "nodes are not each one roof or one level of it",
            lambda nodes, tops, meshes: nodes.append({"name": "barrel-roof-far", "mesh": 2}))

    def test_a_top_node_and_a_level_node_hold_nothing_more(self):
        self.refuse_changed(f"roof {ROOF}: its node does not hold just a name",
                            lambda nodes, tops, meshes: nodes[tops[0]].update(
                                translation=[0, 0, 0]))
        self.refuse_changed(f"roof {ROOF}: a level node holds more or less",
                            lambda nodes, tops, meshes: nodes[0].update(
                                translation=[0, 0, 0]))

    def test_the_bounds_and_triangles_are_those_of_the_placed_meshes(self):
        east, up, south = ROOFS_BOUNDS["max"]
        low = dict(ROOFS_BOUNDS, max=[east, up - 1, south])
        self.refuse_roofs("max bounds .*barrel-roofs.glb",
                          registered_barrel_roofs={"bounds": low})
        self.refuse_roofs("triangle count .*barrel-roofs.glb",
                          registered_barrel_roofs={"triangles": 3})

    def test_the_part_is_not_translated(self):
        moved = {side: [east + 1, up, south]
                 for side, (east, up, south) in ROOFS_BOUNDS.items()}
        self.refuse_roofs("barrel-roofs: its translation is not 0",
                          registered_barrel_roofs={"translation": [1, 0, 0], "bounds": moved})

    def test_both_tiers_hold_the_same_bytes(self):
        tiers = {"detail": roof_glb(*roof_nodes()),
                 "distance": roof_glb(*roof_nodes(ROOFS[::-1]))}
        self.refuse_roofs("barrel-roofs: the tiers do not hold the same bytes",
                          barrel_roofs=tiers)

    def test_two_roofs_do_not_stand_at_one_place(self):
        for east in (8, 8.4):
            with self.subTest(east=east):
                twin = roof("part-5.roof-1", (east, 2, -8))
                self.refuse_roofs(f"roof part-5.roof-1: stands at the place of roof {ROOF}",
                                  roof_glb(*roof_nodes((ROOFS[0], twin, *ROOFS[2:]))))

    def far_level_spanning(self, low, high):
        """The roofs, the far level of the first spanning `low` to `high`."""
        return with_mesh_spanning(roof_glb(*roof_nodes()), 2, low, high)

    def test_the_three_levels_of_a_roof_have_matching_bounds(self):
        self.build_roofs(self.far_level_spanning((0, 0, 0), (0.8125, 1, 1)))
        self.check_draft()
        for case, low, high in (("short to the east", (0, 0, 0), (0.75, 1, 1)),
                                ("low", (0, 0, 0), (1, 0.75, 1)),
                                ("short to the north", (0, 0, 0.25), (1, 1, 1))):
            with self.subTest(case=case):
                self.refuse_roofs(f"roof {ROOF}: its levels' bounds differ by more than 0.2 m",
                                  self.far_level_spanning(low, high))

    def test_the_roofs_of_a_house_are_numbered_from_0_without_gaps(self):
        for house, index, number in (("part-5", 1, 2), ("part-20", 2, 1)):
            roofs = list(ROOFS)
            roofs[index] = (f"{house}.roof-{number}", roofs[index][1])
            with self.subTest(house=house):
                self.refuse_roofs(f"{house}: its roofs are not numbered from 0 without gaps",
                                  roof_glb(*roof_nodes(roofs)))

    # The table's roofs.

    def test_a_house_with_a_roof_node_needs_a_judged_row_in_the_table(self):
        last = f"part-{OTHER_HOUSES[-1]}"
        reason = f"a barrel roof or a dome and no judged table roof: {last}"
        with self.subTest(case="no row"):
            self.refuse_roofs(reason,
                              roofs=self.table_roofs(self.part_5_row(alt=1603))[:-1])
        with self.subTest(case="a row that is not judged"), \
                patch.object(release, "MEASURED_ROOFS", release.MEASURED_ROOFS | {last}):
            self.refuse_roofs(reason)

    def test_a_house_with_its_barrel_roof_passes(self):
        pinned = self.build_roofs()
        self.assertEqual(self.check_draft(), pinned.sums)

    def test_the_same_house_without_its_roof_node_fails(self):
        elsewhere = (roof("part-60.roof-0", (8, 2, -8)), roof("part-61.roof-0", (9, 2, -8),
                                                              QUARTER_TURN), *ROOFS[2:])
        self.refuse_roofs("table roof part-5 is not on its placement bounds",
                          roof_glb(*roof_nodes(elsewhere)))

    def test_the_row_of_a_house_with_a_roof_reaches_the_top_of_the_roof(self):
        house_alone = self.table_roofs(self.part_5_row())
        self.refuse_roofs("table roof part-5", roofs=house_alone)

    def test_a_house_without_a_roof_node_keeps_the_old_rule(self):
        right = roof_row("part-7", [10, 1, -10])
        pinned = self.build_roofs(roofs=self.table_roofs(self.part_5_row(alt=1603), right))
        self.assertEqual(self.check_draft(), pinned.sums)
        high = roof_row("part-7", [10, 1, -10], alt=1603)
        self.refuse_roofs("table roof part-7",
                          roofs=self.table_roofs(self.part_5_row(alt=1603), high))

    def test_the_tiles_of_a_house_with_a_roof_are_judged_by_the_joined_box(self):
        def tile(foot, alt):
            return (f"        (place: None, footprint: (min: (16, -16), max: (18, -14)), "
                    f"foot_alt_m: {foot:.2f}, alt_m: {alt:.2f}), // part-5")

        tiles = self.table_roofs(tile(1601, 1602), tile(1601, 1603))
        pinned = self.build_roofs(roofs=tiles)
        self.assertEqual(self.check_draft(), pinned.sums)
        too_high = self.table_roofs(tile(1601, 1602), tile(1601, 1603.5))
        self.refuse_roofs("table roof part-5", roofs=too_high)
        elsewhere = (roof("part-60.roof-0", (8, 2, -8)), roof("part-61.roof-0", (9, 2, -8),
                                                              QUARTER_TURN), *ROOFS[2:])
        self.refuse_roofs("table roof part-5 is not on its placement bounds",
                          roof_glb(*roof_nodes(elsewhere)), roofs=tiles)

    # The ponds' lantern towers.

    def build_tower(self, row, **changes):
        """part-7 as a tower half a metre wide that stands in a pond one metre wide: its points
        above 1.5 m are the tower's, `row` its row of the table."""
        pond = positioned(1, vertices=[(0, 0, 0), (1, 0, 0), (0, 0.4, 1),
                                       (0, 0.6, 0), (0.5, 0.6, 0.5), (0.2, 1, 0.2)])
        changes.setdefault("models", {"modules/detail/part-7.glb": pond})
        changes.setdefault("roofs", self.table_roofs(self.part_5_row(alt=1603), row))
        return self.build_roofs(**changes)

    def tower_row(self, box=(20, -20, 21, -19), foot=1601, alt=1602):
        west, north, east, south = box
        return (f"        (place: None, footprint: (min: ({west}, {north}), max: ({east}, "
                f"{south})), foot_alt_m: {foot:.2f}, alt_m: {alt:.2f}), // part-7")

    def with_pond_tower(self):
        return patch.multiple(release, POND_TOWERS=frozenset({"part-7"}), TOWER_ABOVE_M=1.5)

    def test_the_row_of_a_pond_with_a_tower_is_the_towers_box(self):
        with self.with_pond_tower():
            pinned = self.build_tower(self.tower_row())
            self.assertEqual(self.check_draft(), pinned.sums)

    def test_a_row_off_the_tower_is_refused(self):
        reason = "table roof part-7 is not on its placement bounds"
        for case, row in (("the whole pond", self.tower_row(box=(20, -20, 22, -18))),
                          ("beside the tower", self.tower_row(box=(21, -20, 22, -19))),
                          ("a wrong top", self.tower_row(alt=1602.5)),
                          ("a wrong foot", self.tower_row(foot=1601.6))):
            with self.subTest(case=case), self.with_pond_tower():
                self.build_tower(row)
                self.refuse_draft(reason)

    def test_a_pond_without_a_tower_is_refused(self):
        with self.with_pond_tower(), patch.object(release, "TOWER_ABOVE_M", 9):
            self.build_tower(self.tower_row())
            self.refuse_draft("no tower above 9 m: part-7")

    def test_the_towers_of_the_ponds_are_rc_50_and_rc_58(self):
        self.assertEqual((release.POND_TOWERS, release.TOWER_ABOVE_M),
                         ({"rc-50-west-stair-lantern", "rc-58-east-stair-lantern"}, 14))

    def test_the_form_without_roofs_keeps_the_old_rule_for_a_pond(self):
        whole = roof_row("part-7", [10, 1, -10])
        with self.with_pond_tower():
            pinned = self.build(form=release.R8E_WINDOWS_FORM, roofs=[whole], fall=fall_maps(),
                                windows=both_tiers(window_glb(*two_windows())),
                                maps=stone_maps(), reliefs=relief_maps())
            self.assertEqual(self.check_draft(), pinned.sums)

    # The other forms.

    def test_the_form_with_windows_and_roofs_needs_both(self):
        for lacking in (WINDOWS_PART, ROOFS_PART):
            with self.subTest(lacking=lacking):
                # Another part in its place, so that the number of parts is right.
                self.refuse("paired inventory", self.build_roofs(renamed={lacking: "cellar"}))

    def test_the_form_with_tall_windows_still_refuses_the_roofs_part(self):
        self.refuse("paired inventory", self.build_roofs(form=release.R8E_WINDOWS_FORM))

    def test_no_form_or_release_before_r9_holds_roofs_and_r9_does(self):
        for version in (release.original(), release.R6_KTX2, release.R7_KTX2, release.R8_KTX2,
                        release.R8E1_KTX2, release.R8_FORM, release.R8E_FORM,
                        release.R8E_WINDOWS_FORM):
            with self.subTest(version=version.name):
                self.assertIsNone(version.roof_part)
        self.assertEqual(release.R9_KTX2.roof_part, release.ROOF_PART)
        form, windows = release.R8E_ROOFS_FORM, release.R8E_WINDOWS_FORM
        self.assertEqual({field for field in form._fields
                          if getattr(form, field) != getattr(windows, field)}, {"roof_part"})


class LanternCity(RoofedCity):
    """What a city with tall windows, barrel roofs and stair lanterns is built with."""

    def build_lanterns(self, tiers=None, **changes):
        changes.setdefault("lanterns", tiers or lantern_tiers())
        changes.setdefault("form", release.R8E_LANTERNS_FORM)
        return self.build_roofs(**changes)


class StairLanterns(LanternCity):
    """R8e with windows, roofs and stair lanterns has one more part again: the owner's 87
    lanterns, each node one level of one lantern or the bracket under it."""

    def refuse_lanterns(self, reason, tiers=None, **changes):
        self.build_lanterns(tiers, **changes)
        self.refuse_draft(reason)

    def refuse_changed(self, reason, change, tier="detail"):
        """The lanterns, the nodes of `tier` changed by `change`, are refused for `reason`."""
        nodes = lantern_nodes(tier)
        change(nodes)
        self.refuse_lanterns(reason, lantern_tiers() | {tier: lantern_glb(nodes)})

    def refuse_lantern_1(self, reason, **stand):
        """The three levels of lantern 01, all stood by `stand`, are refused for `reason`."""
        def change(nodes):
            for node in nodes[1:4]:
                node.update(stand)

        self.refuse_changed(reason, change)

    def test_a_right_lanterns_part_passes_and_is_pinned_by_its_own_bytes(self):
        pinned = self.build_lanterns()
        draft = release.draft_version(self.city)
        # The turned lanterns' bounds are the registered ones but for rounding.
        self.assertEqual(draft, pinned._replace(sums=None, distance_bounds=draft.distance_bounds))
        self.assertEqual(self.check_draft(), pinned.sums)
        # The 443 files with windows and roofs and the two tiers of the lanterns.
        self.assertEqual((pinned.part_count, pinned.file_count), (194, 445))

    def test_the_command_names_the_form_with_stair_lanterns(self):
        self.build_lanterns()
        status, out, errors = self.run_main()
        self.assertEqual((status, errors), (0, ""))
        self.assertIn("194 paired rows by R8e's form with windows, roofs and stair lanterns",
                      out.split("\n", 1)[0])

    def test_a_level_missing_or_doubled_is_refused(self):
        reason = "lantern 01: not one level each for near, middle, far"
        self.refuse_changed(reason, lambda nodes: nodes.pop(2))
        self.refuse_changed(reason, lambda nodes: nodes.append(dict(nodes[1])))

    def test_the_distance_model_holds_the_far_level_alone(self):
        self.refuse_changed("lantern 01: not one level each for far$",
                            lambda nodes: nodes.append(lantern_node(POSTED[0], 1)), "distance")

    def test_the_part_holds_the_lanterns_1_to_87(self):
        def one_more(nodes):
            nodes += [lantern_node(mesh, 88) for mesh in POSTED]

        for case, change in (("86", lambda nodes: nodes.__delitem__(slice(-3, None))),
                             ("88", one_more)):
            with self.subTest(case=case):
                self.refuse_changed("not the lanterns 01 to 87", change)

    def test_the_lanterns_that_left_in_r13_go_together(self):
        gone = release.LANTERNS_GONE
        stay = min(release.LANTERNS_TO_R12 - gone)

        def without(numbers):
            return {tier: lantern_glb([node for node in lantern_nodes(tier)
                                       if int(node["name"][-2:]) not in numbers])
                    for tier in release.TIERS}

        fewer = {tier: count - len(gone) * (3 if tier == "detail" else 1)
                 for tier, count in LANTERN_TRIANGLES.items()}
        pinned = self.build_lanterns(without(gone), registered_lanterns={"triangles": fewer})
        self.assertEqual(self.check_draft(), pinned.sums)
        for case, numbers in (("one is still there", gone - {max(gone)}),
                              ("one too many", gone | {stay})):
            with self.subTest(case=case):
                self.refuse_lanterns("not the lanterns 01 to 87", without(numbers))

    def test_a_lantern_has_a_post_at_every_distance_or_at_none(self):
        def headless(nodes):
            nodes[1] = lantern_node(HEADS[0], 1)

        self.refuse_changed("lantern 01: some levels have a post and some have none", headless)

    def test_a_lantern_has_at_most_one_bracket(self):
        self.refuse_changed("lantern 01: more than one bracket",
                            lambda nodes: nodes.append(dict(nodes[0])))

    def test_the_levels_of_a_lantern_stand_as_one(self):
        for case, change in (("place", {"translation": [0, 5, 0]}), ("turn", {"rotation": QUARTER}),
                             ("size", {"scale": [0.9] * 3})):
            with self.subTest(case=case):
                self.refuse_changed("lantern node stair-lantern-far-01: stands apart from the rest",
                                    lambda nodes, change=change: nodes[3].update(change))

    def test_a_bracket_stands_as_its_lantern_but_for_half_a_turn(self):
        for case, change in (("place", {"translation": [0, 5, 0]}), ("turn", {"rotation": AHEAD}),
                             ("a quarter turn", {"rotation": QUARTER}),
                             ("size", {"scale": [0.9] * 3})):
            with self.subTest(case=case):
                self.refuse_changed("stair-lantern-near-01: stands apart from the rest",
                                    lambda nodes, change=change: nodes[0].update(change))

    def test_a_quaternion_and_its_negative_are_one_turn(self):
        for turn in (AHEAD, QUARTER, HALF, [0, -1, 0, 0]):
            tiers = {}
            for tier, sign in zip(release.TIERS, (1, -1)):
                nodes = lantern_nodes(tier)
                for node in nodes:
                    if node["name"].endswith("-03"):
                        node["rotation"] = [sign * value for value in turn]
                tiers[tier] = lantern_glb(nodes)
            with self.subTest(turn=turn):
                places = [release.lantern_places(tiers[tier], tier) for tier in release.TIERS]
                self.assertEqual(*places)

    def test_levels_that_differ_by_rounding_stand_as_one_in_both_tiers(self):
        """Lantern 03 has no bracket, so its own levels are what the tiers compare."""
        for case, turns in (("half round", ((1, 6e-17), (1, -6e-17), (1, 0))),
                            ("ahead", ((1e-9, 1), (-1e-9, 1), (0, 1)))):
            by_mesh = dict(zip(POSTED, turns))
            tiers = {}
            for tier in release.TIERS:
                nodes = lantern_nodes(tier)
                for node in nodes:
                    if node["name"].endswith("-03"):
                        up, w = by_mesh[node["mesh"]]
                        node["rotation"] = [0, up, 0, w]
                tiers[tier] = lantern_glb(nodes)
            with self.subTest(case=case):
                pinned = self.build_lanterns(tiers)
                self.assertEqual(self.check_draft(), pinned.sums)

    def test_the_place_of_a_bracket_among_the_nodes_does_not_matter(self):
        near, far = lantern_nodes("detail"), lantern_nodes("distance")
        near[0]["rotation"] = far[0]["rotation"] = [0, 1, 0, 1e-9]
        pinned = self.build_lanterns({"detail": lantern_glb([*near[1:], near[0]]),
                                      "distance": lantern_glb(far)})
        self.assertEqual(self.check_draft(), pinned.sums)

    def test_a_leaning_lantern_is_refused(self):
        for turn in ([0.1, 0, 0, 0.995], [0, 0, 0.1, 0.995], [0, 0.5, 0, 0.5], [0, 0, 1], None):
            with self.subTest(turn=turn):
                self.refuse_lantern_1("stair-lantern-near-01: not an upright turn", rotation=turn)

    def test_a_stretched_giant_or_tiny_lantern_is_refused(self):
        for size in ([1.05, 1, 1], [1, 1.05, 1], [1, 1, 1.05], [3] * 3, [0.4] * 3):
            with self.subTest(size=size):
                self.refuse_lantern_1("stair-lantern-near-01: not one size from 0.5 to 1.1",
                                      scale=size)

    def test_two_lanterns_do_not_stand_at_one_place(self):
        def onto_the_third(nodes):
            for node in nodes[4:7]:
                node["translation"] = [9.4, 5, 0]

        self.refuse_changed("lantern 03: stands at the place of lantern 02", onto_the_third)

    def test_a_node_places_the_mesh_of_its_name(self):
        self.refuse_changed("stair-lantern-near-01: does not place the mesh of its name",
                            lambda nodes: nodes[1].update(mesh=POSTED[2]))

    def test_every_lantern_stands_in_the_default_scene(self):
        nodes = lantern_nodes("detail")
        meshes = sorted({node["mesh"] for node in nodes})
        nodes = [dict(node, mesh=meshes.index(node["mesh"])) for node in nodes]
        hidden = positioned(1, mesh_names=meshes, nodes=nodes,
                            scenes=[{"nodes": list(range(len(nodes) - 1))}])
        self.refuse_lanterns("default scene", lantern_tiers() | {"detail": hidden})

    def test_two_meshes_of_one_name_are_refused(self):
        tiers = lantern_tiers()
        meshes = sorted({*POSTED, *HEADS, BRACKET})
        nodes = [dict(node, mesh=meshes.index(node["mesh"])) for node in lantern_nodes("detail")]
        nodes[1]["mesh"] = len(meshes)
        tiers["detail"] = positioned(1, mesh_names=[*meshes, POSTED[0]], nodes=nodes)
        self.refuse_lanterns("two meshes of one name", tiers)

    def test_a_strange_name_is_refused(self):
        for name in ("lamp-01", "stair-lantern-near-1", "stair-lantern-near-\u0661\u0661",
                     "stair-lantern-head-bracket-01"):
            with self.subTest(name=name):
                self.refuse_changed(f"lantern node {name}: no name of a stair lantern",
                                    lambda nodes, name=name: nodes[1].update(name=name))

    def test_a_node_holds_nothing_more(self):
        self.refuse_changed("stair-lantern-near-01: its node does not hold just a name",
                            lambda nodes: nodes[1].update(children=[]))

    def test_the_bounds_and_triangles_are_those_of_the_placed_meshes(self):
        low = dict(LANTERNS_BOUNDS, max=[262, 5, 1])
        self.refuse_lanterns("max bounds .*stair-lanterns.glb", registered_lanterns={"bounds": low})
        self.refuse_lanterns("triangle count .*stair-lanterns.glb",
                             registered_lanterns={"triangles": 7})

    def test_a_placed_box_is_turned_and_sized_with_its_lantern(self):
        doc = {"meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
               "accessors": [{"min": [0, 0, 0], "max": [1, 2, 3]}]}
        node = {"name": "lantern", "mesh": 0, "translation": [10, 5, 0], "rotation": QUARTER,
                "scale": [0.6] * 3}
        box, = release.lantern_node_boxes(doc, node)
        # A quarter turn takes south to the east and the east to the north.
        for found, wanted in zip(box["min"] + box["max"], (10, 5, -0.6, 11.8, 6.2, 0)):
            self.assertAlmostEqual(found, wanted)

    def test_both_tiers_stand_the_same_lanterns(self):
        reason = "nodes differ between the tiers stair-lanterns"
        for case, change in (("place", {"translation": [6, 5, 0.1]}),
                             ("turn", {"rotation": HALF}), ("size", {"scale": [0.6] * 3})):
            with self.subTest(case=case):
                # Lantern 02 stands inside the part's bounds at any turn.
                self.refuse_changed(reason, lambda nodes, change=change: nodes[2].update(change),
                                    "distance")

        def posted(nodes):
            nodes[2].update(name=f"{POSTED[2]}-02", mesh=POSTED[2])

        self.refuse_changed(reason, posted, "distance")
        bracketed = lantern_glb([*lantern_nodes("distance"), lantern_node(BRACKET, 5, HALF)])
        one_more = LANTERN_TRIANGLES["distance"] + 1
        self.refuse_lanterns(reason, lantern_tiers() | {"distance": bracketed},
                             registered_lanterns={
                                 "triangles": LANTERN_TRIANGLES | {"distance": one_more}})

    def test_no_window_or_roof_is_named_after_the_lanterns(self):
        name = f"{LANTERNS_PART}.window-00"
        self.refuse_lanterns(f"window {name}: not HOUSE.window-NN of a house of the register",
                             windows=both_tiers(one_window(name=name)))
        name = f"{LANTERNS_PART}.roof-0"
        self.refuse_lanterns(f"roof {name}: not HOUSE.roof-N of a house of the register",
                             barrel_roofs=both_tiers(roofs_with(name=name)))

    def test_the_form_with_stair_lanterns_needs_all_three_parts(self):
        for lacking in (WINDOWS_PART, ROOFS_PART, LANTERNS_PART):
            with self.subTest(lacking=lacking):
                self.refuse("paired inventory", self.build_lanterns(renamed={lacking: "cellar"}))

    def test_the_form_with_roofs_still_refuses_the_lanterns_part(self):
        self.refuse("paired inventory", self.build_lanterns(form=release.R8E_ROOFS_FORM))

    def test_no_form_or_release_before_r9_holds_stair_lanterns_and_r9_does(self):
        for version in (release.original(), release.R6_KTX2, release.R7_KTX2, release.R8_KTX2,
                        release.R8E1_KTX2, release.R8_FORM, release.R8E_FORM,
                        release.R8E_WINDOWS_FORM, release.R8E_ROOFS_FORM):
            with self.subTest(version=version.name):
                self.assertIsNone(version.lantern_part)
        self.assertEqual(release.R9_KTX2.lantern_part, release.LANTERN_PART)
        form, roofs = release.R8E_LANTERNS_FORM, release.R8E_ROOFS_FORM
        self.assertEqual({field for field in form._fields
                          if getattr(form, field) != getattr(roofs, field)}, {"lantern_part"})


GAME_ART = Path(__file__).resolve().parent.parent / "crates/aetherfall/src/home/art"


def without_comments(source):
    return re.sub(r"//.*", "", source)


def families_of_the_game(source):
    """The module and the constant of each family that the game's FAMILIES lists. Every entry must
    be of the known form."""
    count, listed = re.search(r"const FAMILIES: \[&Family; (\d+)\] = \[(.*?)\];",
                              without_comments(source), re.DOTALL).groups()
    families = re.findall(r"&(\w+)::([A-Z_]+)\b", listed)
    if len(families) != int(count):
        raise ValueError(f"FAMILIES has {count} entries and {len(families)} could be read")
    return families


def family_levels(source, name="FAMILY"):
    """The full mesh names of the family that a module's source defines as the constant `name`, each
    with its level. A constant made by a function has the meshes that the function names."""
    source, meshes = without_comments(source), re.compile(r"meshes: &\[(.*?)\],", re.DOTALL)
    defined, = re.findall(rf"const {name}: Family = (.*?);", source, re.DOTALL)
    prefix, = re.findall(r'(?:prefix: |^\w+\()"([^"]+)"', defined)
    listed, = meshes.findall(defined) or meshes.findall(source)
    levels = re.findall(r'\("([^"]+)", Level::(\w+)\)', listed)
    if not levels or len(levels) != listed.count("Level::"):
        raise ValueError(f"{len(levels)} of the meshes of {prefix} could be read")
    return {prefix + name: level for name, level in levels}


def levels_in_the_game():
    """The full name of each mesh the game has levels for, with its level."""
    return {mesh: level
            for module, name in families_of_the_game((GAME_ART / "levels.rs").read_text())
            for mesh, level in family_levels((GAME_ART / f"{module}.rs").read_text(), name).items()}


def ground_surface(triangles, east_m, south_m, alpha=None):
    """The JSON of a model with one surface of this size."""
    shade = {"name": "Basalt"} | ({"alphaMode": alpha} if alpha else {})
    return {"materials": [shade],
            "meshes": [{"primitives": [
                {"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}],
            "accessors": [{"min": [-5, 0, -5], "max": [east_m - 5, 900, south_m - 5]},
                          {"count": 3 * triangles}]}


def named_part(part, mesh):
    """Both tiers of `part`, whose one mesh is called `mesh`."""
    return {f"modules/{tier}/{part}.glb": positioned(extent, mesh_names=[mesh])
            for tier, extent in TIER_EXTENTS}


def wheel_nodes(levels=("flywheel-near", "flywheel-middle", "flywheel-far"), **wheel):
    """A hall's own mesh and its wheel, which stands its levels one metre back east."""
    return [{"name": "north-works", "mesh": 0, "translation": [1, 0, 0]},
            {"name": "north-flywheel", "translation": [1, 0, 0],
             "children": list(range(2, 2 + len(levels)))} | wheel,
            *({"name": level, "mesh": number} for number, level in enumerate(levels, 1))]


class EngineWheels(SyntheticCity):
    """A wheel of the engine halls turns by a node of its own, with its three levels below it."""

    def hall(self, extent, nodes, shown=(0, 1)):
        meshes = ["north-works", *(node["name"] for node in nodes[2:])]
        return west_of_origin(extent, *nodes, mesh_names=meshes, scenes=[{"nodes": list(shown)}])

    def boxes(self, nodes):
        raw = self.hall(1, nodes)
        doc, _ = release.glb_chunks(raw, "hall")
        return release.node_boxes(doc, "hall")

    def refuse_nodes(self, reason, nodes):
        with self.assertRaisesRegex(ValueError, reason):
            self.boxes(nodes)

    def test_the_levels_stand_where_their_wheel_stands(self):
        nodes = wheel_nodes(translation=[11, 2, 3])
        self.assertEqual(self.boxes(nodes), [
            {"min": [0, 0, 0], "max": [1, 1, 1]}, *[{"min": [10, 2, 3], "max": [11, 3, 4]}] * 3])

    def test_only_the_two_wheels_may_have_no_mesh(self):
        self.boxes(wheel_nodes(name="south-flywheel"))
        for name in ("north-generator", "east-flywheel", None):
            with self.subTest(name=name):
                self.refuse_nodes("unexpected node transform", wheel_nodes(name=name))

    def test_a_wheel_holds_a_name_a_place_and_its_levels_alone(self):
        for key, value in (("scale", [1, 1, 1]), ("rotation", [0, 0, 0, 1])):
            with self.subTest(key=key):
                self.refuse_nodes("holder north-flywheel .*does not hold just",
                                  wheel_nodes(**{key: value}))

    def test_a_wheel_with_a_mesh_as_well_is_refused(self):
        self.refuse_nodes("unexpected node transform", wheel_nodes(mesh=0))

    def test_a_wheel_has_each_level_once(self):
        near, middle, far = ("flywheel-near", "flywheel-middle", "flywheel-far")
        for levels in ((near, middle), (near, near, far), (near, middle, far, far)):
            with self.subTest(levels=levels):
                self.refuse_nodes("not one level for each of near, middle, far",
                                  wheel_nodes(levels))

    def test_only_a_level_of_a_wheel_stands_below_it(self):
        self.refuse_nodes("kerb-far-7 is no level",
                          wheel_nodes(("flywheel-near", "flywheel-middle", "kerb-far-7")))

    def test_a_level_is_not_moved_away_from_its_wheel(self):
        nodes = wheel_nodes()
        nodes[2]["translation"] = [1, 0, 0]
        self.refuse_nodes("a level node holds more or less", nodes)

    def test_a_child_that_is_no_node_is_refused(self):
        for child in (9, -1, "2"):
            with self.subTest(child=child):
                self.refuse_nodes("a child is no node", wheel_nodes(children=[2, 3, child]))

    def test_a_hall_with_a_wheel_passes_in_both_tiers(self):
        """The scene holds the wheel, and the wheel its levels."""
        halls = {tier: self.hall(extent, wheel_nodes()) for tier, extent in TIER_EXTENTS}
        for tier, raw in halls.items():
            with self.subTest(tier=tier):
                name = f"modules/{tier}/hall.glb"
                release.r8_model(raw, name, {})
                release.node_boxes(release.glb_chunks(raw, name)[0], name)
        near, far = (release.node_places(raw, "hall") for raw in halls.values())
        self.assertEqual(near, far)

    def old_wheel(self):
        """The wheel of a city before the levels: one mesh of its own, and nothing below it."""
        hall, wheel = wheel_nodes()[:2]
        del wheel["children"]
        return [hall, wheel | {"mesh": 1}]

    def old_hall(self, extent):
        return west_of_origin(extent, *self.old_wheel(),
                              mesh_names=["north-works", "north-flywheel"])

    def test_a_wheel_of_an_older_city_holds_nothing(self):
        doc, _ = release.glb_chunks(self.old_hall(1), "hall")
        self.assertEqual(release.node_boxes(doc, "hall"),
                         [{"min": [0, 0, 0], "max": [1, 1, 1]}] * 2)

    def test_a_wheel_in_one_tier_alone_makes_the_tiers_differ(self):
        """The other tier has no wheel, or one at the same place whose levels are missing."""
        with_wheel = release.node_places(self.hall(1, wheel_nodes()), "hall")
        for case, raw in (("no wheel", self.hall(2, wheel_nodes()[:1], (0,))),
                          ("no levels", self.old_hall(2))):
            with self.subTest(case=case):
                self.assertNotEqual(with_wheel, release.node_places(raw, "hall"))

    def test_a_level_both_below_its_wheel_and_in_the_scene_is_refused(self):
        with self.assertRaisesRegex(ValueError, "default scene"):
            release.r8_model(self.hall(1, wheel_nodes(), shown=(0, 1, 2)), "hall", {})


def sphere_nodes():
    """The sphere on the Weigh House as nested (name, place, own mesh, what it holds)."""
    def levels(family, distances=release.DISTANCES):
        return [(family + distance, None, True, []) for distance in distances]

    wheels = [(f"wheel-33-{number}", [number, 0, 0], False, levels("planet-"))
              for number in (1, 2, 3, 4)]
    return [("armillary", None, True, levels("orbit-rails-", ("near", "far"))),
            ("orbit-21", [0, -2, 0], True, [
                ("planet-21", [5, 0, 0], False, levels("planet-")),
                ("moon-21", [5, 0, 0], False, levels("planet-"))]),
            ("orbit-33", None, False, [
                ("planet-33", [0, 7, 30], False, levels("planet-")),
                ("wheels-33", [0, 0, 30], False, wheels)]),
            ("sun", [0, 0, 0], False, levels("sun-"))]


def glb_nodes(tree):
    """The flat list of a nested tree's glTF nodes, those of its top, and its meshes' names."""
    nodes, meshes = [], []

    def lay(name, place, own_mesh, held):
        index = len(nodes)
        nodes.append({"name": name} | ({"translation": place} if place else {}))
        if own_mesh:
            nodes[index]["mesh"] = len(meshes)
            meshes.append(name)
        if held:
            nodes[index]["children"] = [lay(*node) for node in held]
        return index

    top = [lay(*node) for node in tree]
    return nodes, top, meshes


class TurningSphere(SyntheticCity):
    """The sphere's planets turn in nodes that turn: only its own nodes may hold others."""

    def setUp(self):
        super().setUp()
        self.nodes, self.top, self.meshes = glb_nodes(sphere_nodes())

    def node(self, name):
        node, = [node for node in self.nodes if node["name"] == name]
        return node

    def index(self, name):
        return self.nodes.index(self.node(name))

    def boxes(self):
        raw = west_of_origin(1, *self.nodes, mesh_names=self.meshes, scenes=[{"nodes": self.top}])
        release.r8_model(raw, "sphere", {})
        doc, _ = release.glb_chunks(raw, "sphere")
        return release.node_boxes(doc, "sphere")

    def refuse(self, reason):
        with self.assertRaisesRegex(ValueError, reason):
            self.boxes()

    def test_a_part_in_a_part_stands_where_all_above_it_put_it(self):
        lowest = [box["min"] for box in self.boxes()]
        self.assertEqual(len(lowest), len(self.meshes))
        self.assertEqual(lowest.count([-1, 0, 0]), 1 + 2 + 3)  # The armillary, its rails, the sun.
        self.assertEqual(lowest.count([4, -2, 0]), 3 + 3)      # The planet and its moon.
        self.assertEqual(lowest.count([-1, 7, 30]), 3)
        for number in (1, 2, 3, 4):
            self.assertEqual(lowest.count([number - 1, 0, 30]), 3)

    def test_the_sphere_of_an_older_city_holds_nothing(self):
        self.nodes, self.top, self.meshes = glb_nodes(
            [("armillary", None, True, []), ("orbit-21", [0, -2, 0], True, [])])
        self.assertEqual(len(self.boxes()), 2)

    def top_with(self, *changes):
        """The posts, the wall and the belt of the round upper part, beside the sphere."""
        tree = [(name, [0, 9, 0], own_mesh,
                 [(family + distance, None, True, []) for distance in ("near", "far")])
                for name, own_mesh, family in (("top-posts", False, "top-post-"),
                                               ("drum-wall", False, "drum-wall-"),
                                               ("solar-cage", True, "starred-belt-"))]
        self.nodes, self.top, self.meshes = glb_nodes(sphere_nodes() + tree)
        for change in changes:
            change()

    def test_the_top_holds_two_levels_of_each_piece(self):
        self.top_with()
        self.assertEqual([box["min"] for box in self.boxes()].count([-1, 9, 0]), 2 + 2 + 3)
        for holder in ("top-posts", "drum-wall", "solar-cage"):
            with self.subTest(holder=holder):
                self.top_with(lambda: self.top.append(self.node(holder)["children"].pop()))
                self.refuse(f"holder {holder} .*not one level for each of near, far")

    def test_the_front_holds_three_levels_below_its_holder(self):
        levels = [("house-front-" + distance, None, True, []) for distance in release.DISTANCES]
        self.nodes, self.top, self.meshes = glb_nodes([("house-front", [0, 9, 0], False, levels)])
        self.assertEqual([box["min"] for box in self.boxes()], [[-1, 9, 0]] * 3)
        self.top.append(self.node("house-front")["children"].pop())
        self.refuse("holder house-front .*not one level for each of near, middle, far")

    def front_with_groups(self, *names, mesh=None):
        """The front with its levels, and what of them stands in the hall."""
        levels = [("house-front-" + distance, None, True, []) for distance in release.DISTANCES]
        groups = [(name + release.BEHIND_THE_GATE, None, True, []) for name in names]
        self.nodes, self.top, self.meshes = glb_nodes([("house-front", [0, 9, 0], False, levels + groups)])
        for node in self.nodes:
            if node["name"].endswith(release.BEHIND_THE_GATE):
                self.meshes[node["mesh"]] = mesh or node["name"].removesuffix(release.BEHIND_THE_GATE)

    def test_what_of_a_level_of_the_front_stands_in_the_hall_is_beside_it(self):
        self.front_with_groups("house-front-near", "house-front-far")
        self.assertEqual([box["min"] for box in self.boxes()], [[-1, 9, 0]] * 5)

    def test_a_group_in_the_hall_does_not_stand_for_its_level(self):
        self.front_with_groups("house-front-near")
        self.top.append(self.node("house-front")["children"].pop(0))
        self.refuse("holder house-front .*not one level for each of near, middle, far")

    def test_a_group_in_the_hall_has_the_mesh_name_of_its_level(self):
        self.front_with_groups("house-front-near", mesh="house-front-far")
        self.refuse("holder house-front .*node house-front-near places mesh house-front-far")
        self.front_with_groups("top-post-near")
        self.refuse("holder house-front .*top-post-near is no level")

    def test_a_level_has_one_group_in_the_hall(self):
        self.front_with_groups("house-front-near", "house-front-near")
        self.refuse("holder house-front .*groups of one name")

    def test_a_group_in_the_hall_does_not_draw_its_level_again(self):
        self.front_with_groups("house-front-near")
        group = self.node("house-front-near" + release.BEHIND_THE_GATE)
        self.assertEqual(group["mesh"], len(self.meshes) - 1)
        self.meshes.pop()
        group["mesh"] = self.node("house-front-near")["mesh"]
        self.refuse("holder house-front .*one mesh is drawn twice")

    def test_no_holder_but_the_front_has_groups_in_the_hall(self):
        name = "top-post-near" + release.BEHIND_THE_GATE
        levels = [(level, None, True, []) for level in ("top-post-near", "top-post-far", name)]
        self.nodes, self.top, self.meshes = glb_nodes([("top-posts", None, False, levels)])
        self.refuse("holder top-posts")

    def test_the_compass_holds_three_levels_below_its_holder(self):
        levels = [("vault-compass-" + distance, None, True, []) for distance in release.DISTANCES]
        self.nodes, self.top, self.meshes = glb_nodes(
            [("rc-10-compass-vault", None, True, []), ("vault-compass", [0, 9, 0], False, levels)])
        self.assertEqual([box["min"] for box in self.boxes()], [[-1, 0, 0]] + [[-1, 9, 0]] * 3)
        self.top.append(self.node("vault-compass")["children"].pop())
        self.refuse("holder vault-compass .*not one level for each of near, middle, far")

    def bays(self, *numbers):
        """Bays of the north arcade, each three levels below a holder of its own."""
        levels = [("arcade-bay-" + distance, None, True, []) for distance in release.DISTANCES]
        self.nodes, self.top, self.meshes = glb_nodes(
            [(f"arcade-bay-{number}", [10 * number, 9, 0], False, levels) for number in numbers])

    def test_each_bay_of_the_arcade_holds_three_levels_of_its_own(self):
        self.bays(1, 2, release.ARCADE_BAYS)
        self.assertEqual([box["min"] for box in self.boxes()],
                         [[10 * number - 1, 9, 0] for number in (1, 2, 19) for _ in range(3)])
        self.top.append(self.node("arcade-bay-2")["children"].pop())
        self.refuse("holder arcade-bay-2 .*not one level for each of near, middle, far")

    def test_the_arcade_has_no_more_bays_than_the_row(self):
        self.bays(release.ARCADE_BAYS + 1)
        self.refuse("unexpected node transform")

    def test_the_two_inner_planets_stand_in_their_rings_or_not_at_all(self):
        inner = [(f"orbit-{number}", [0, 6, 0], True, [
            (f"planet-{number}", [5, 0, 0], False,
             [("planet-" + distance, None, True, []) for distance in release.DISTANCES])])
            for number in (11, 16)]
        self.nodes, self.top, self.meshes = glb_nodes(sphere_nodes() + inner)
        self.assertEqual([box["min"] for box in self.boxes()].count([4, 6, 0]), 3 + 3)
        self.top.append(self.index("planet-16"))
        del self.node("orbit-16")["children"]
        self.refuse("node planet-16 sphere stands below")
        self.nodes, self.top, self.meshes = glb_nodes(
            [("orbit-11", None, True, []), ("orbit-16", None, True, [])])
        self.assertEqual(len(self.boxes()), 2)

    def test_the_cage_of_an_older_city_holds_nothing_but_no_posts_no_wall_and_no_bay_do(self):
        for name in ("solar-cage", "top-posts", "drum-wall", "arcade-bay-1"):
            self.nodes, self.top, self.meshes = glb_nodes([(name, [0, 9, 0], True, [])])
            with self.subTest(name=name):
                if name == "solar-cage":
                    self.assertEqual(len(self.boxes()), 1)
                else:
                    self.refuse(f"node {name} sphere holds nothing")

    def test_a_level_beside_its_holder_or_without_one_is_refused(self):
        """Below no holder, nobody would miss the far wall, and beside one the belt draws twice."""
        for level in ("drum-wall-near", "starred-belt-far", "top-post-near-2", "planet-far"):
            with self.subTest(level=level):
                self.nodes, self.top, self.meshes = glb_nodes(
                    [*sphere_nodes(), (level, [0, 9, 0], True, [])])
                self.refuse(rf"levels below no holder sphere: \['{level}'\]")

    def test_a_holder_stands_once(self):
        def twice(name):
            holder = self.node(name)
            self.top.append(len(self.nodes))
            levels = [dict(self.nodes[child]) for child in holder["children"]]
            first = len(self.nodes) + 1
            self.nodes.append(holder | {"children": [*range(first, first + len(levels))]})
            self.nodes.extend(levels)

        for name in ("top-posts", "drum-wall", "solar-cage", "sun"):
            with self.subTest(name=name):
                self.top_with(partial(twice, name))
                self.refuse(rf"holders of one name sphere: \['{name}'\]")

    def test_a_bare_second_holder_is_refused(self):
        """An older city's ring beside the new one would draw the ring twice."""
        for name in ("orbit-21", "armillary"):
            with self.subTest(name=name):
                self.nodes, self.top, self.meshes = glb_nodes(
                    [*sphere_nodes(), (name, [0, 9, 0], True, [])])
                self.refuse(rf"holders of one name sphere: \['{name}'\]")

    def test_any_other_node_that_holds_levels_is_refused(self):
        for name, other in (("sun", "star"), ("planet-21", "planet-22"), ("orbit-33", "orbit-34"),
                            ("wheels-33", "wheels")):
            with self.subTest(name=name):
                self.setUp()
                self.node(name)["name"] = other
                self.refuse("unexpected node transform")

    def test_a_holder_misses_nothing_and_holds_nothing_else(self):
        for holder in ("orbit-21", "orbit-33", "wheels-33"):
            with self.subTest(holder=holder):
                self.setUp()
                self.top.append(self.node(holder)["children"].pop())
                self.refuse(f"holder {holder} .*: it holds")

    def test_a_wheel_below_the_wrong_holder_is_refused(self):
        moved = self.node("wheels-33")["children"].pop()
        self.node("orbit-21")["children"].append(moved)
        self.refuse("it holds")

    def test_a_planet_out_of_its_ring_is_refused(self):
        self.top.append(self.index("planet-21"))
        self.top.append(self.index("moon-21"))
        del self.node("orbit-21")["children"]
        self.refuse("node planet-21 sphere stands below")

    def test_only_the_ring_and_the_armillary_have_a_mesh_beside_what_they_hold(self):
        for name in ("sun", "planet-21", "orbit-33", "wheels-33"):
            with self.subTest(name=name):
                self.setUp()
                self.node(name)["mesh"] = 0
                self.refuse("unexpected node transform")
        for name in ("armillary", "orbit-21"):
            with self.subTest(name=name):
                self.setUp()
                del self.node(name)["mesh"]
                self.refuse("unexpected node transform")

    def test_a_holder_is_not_turned_or_scaled(self):
        for name in ("orbit-33", "planet-21", "wheel-33-4", "armillary"):
            with self.subTest(name=name):
                self.setUp()
                self.node(name)["rotation"] = [0, 0, 0, 1]
                self.refuse(f"holder {name} .*does not hold just")

    def test_a_holder_has_the_levels_of_its_own_family(self):
        planet, rails = self.node("planet-21"), self.node("armillary")
        planet["children"][0], rails["children"][0] = rails["children"][0], planet["children"][0]
        self.refuse("is no level")

    def test_the_rails_have_two_levels_and_a_planet_three(self):
        for name, wanted in (("armillary", "near, far"), ("moon-21", "near, middle, far")):
            with self.subTest(name=name):
                self.setUp()
                self.top.append(self.node(name)["children"].pop())
                self.refuse(f"holder {name} .*not one level for each of {wanted}")

    def test_a_holder_below_itself_is_refused(self):
        self.node("wheels-33")["children"][-1] = self.index("orbit-33")
        doc = {"nodes": self.nodes, "meshes": [{"name": name} for name in self.meshes]}
        with self.assertRaisesRegex(ValueError, "holder wheels-33 .*: it holds"):
            release.node_boxes(doc, "sphere")

    def test_a_planet_with_its_near_level_alone_is_refused(self):
        for name in ("planet-21", "wheel-33-2", "sun"):
            with self.subTest(name=name):
                self.setUp()
                node = self.node(name)
                near, *others = node.pop("children")
                node["mesh"] = self.nodes[near]["mesh"]
                self.top += [near, *others]
                self.refuse(f"node {name} sphere holds nothing")


class PiecesCity(LanternCity):
    """What a city that also has the stair's steps and the city's lamps is built with."""

    def setUp(self):
        super().setUp()
        self.real_kinds = release.LEVELLED_KINDS
        few = {part: kind._replace(counts=dict.fromkeys(PIECES[part].kinds, PIECES[part].each),
                                   earlier_counts=())
               for part, kind in release.LEVELLED_KINDS.items()}
        patched = patch.object(release, "LEVELLED_KINDS", few)
        patched.start()
        self.addCleanup(patched.stop)

    def build_pieces(self, levelled=None, **changes):
        form = changes.setdefault("form", release.R10_FORM)
        built = {part: pieces.tiers() for part, pieces in PIECES.items()
                 if part in form.levelled_parts}
        return self.build_lanterns(levelled=built | (levelled or {}), **changes)


class PieceRules:
    """What holds for every part of pieces with levels: for the `parts` of the class, in the city
    that its `build_with` makes."""

    def refuse_pieces(self, reason, part, change, tier="detail"):
        nodes = PIECES[part].nodes(tier)
        change(nodes)
        self.build_with({part: PIECES[part].tiers() | {tier: lantern_glb(nodes)}})
        self.refuse_draft(reason)

    def refuse_in_each_part(self, reason, change):
        for part in self.parts:
            with self.subTest(part=part):
                self.refuse_pieces(reason, part, change)

    def test_a_node_of_another_name_is_refused(self):
        self.refuse_in_each_part("no name of a", lambda nodes: nodes[0].update(name="gate-near-1"))

    def test_a_node_places_a_mesh_of_its_own_level(self):
        self.refuse_in_each_part("does not place a mesh of its level",
                                 lambda nodes: nodes[0].update(mesh="stair-lantern-far"))

    def test_a_piece_has_the_size_of_its_kind(self):
        for scale in ([0.5] * 3, [0.55, 0.55, 1]):
            self.refuse_in_each_part("not of the size",
                                     lambda nodes, scale=scale: nodes[0].update(scale=scale))

    def test_a_node_holds_nothing_more(self):
        self.refuse_in_each_part("does not hold just a name",
                                 lambda nodes: nodes[0].update(children=[]))

    def test_the_levels_of_a_piece_stand_as_one(self):
        self.refuse_in_each_part("stands apart from the rest of its piece",
                                 lambda nodes: nodes[1].update(translation=[0, 5, 0.1]))

    def test_a_level_missing_or_doubled_is_refused(self):
        self.refuse_in_each_part("not one level each for near, middle, far",
                                 lambda nodes: nodes.pop(0))
        self.refuse_in_each_part("not one level each for near, middle, far",
                                 lambda nodes: nodes.append(dict(nodes[0])))

    def test_a_mesh_that_no_node_places_is_refused(self):
        for part in self.parts:
            nodes = PIECES[part].nodes("detail")
            meshes = sorted({node["mesh"] for node in nodes})
            nodes = [dict(node, mesh=meshes.index(node["mesh"])) for node in nodes]
            raw = positioned(1, mesh_names=[*meshes, meshes[0]], nodes=nodes)
            with self.subTest(part=part):
                self.build_with({part: PIECES[part].tiers() | {"detail": raw}})
                self.refuse_draft("a mesh that no node places .*modules/detail/")

    def test_a_lost_piece_is_refused(self):
        self.refuse_in_each_part(r"\d times .*, not \d: ",
                                 lambda nodes: nodes.__delitem__(slice(0, 3)))

    def test_a_doubled_piece_does_not_hide_a_lost_one(self):
        """The part should have one more of the first kind, and has one of them twice."""
        for part, south_m in itertools.product(self.parts, (0, 0.009)):
            kinds, (first, *_) = release.LEVELLED_KINDS, PIECES[part].kinds
            counts = {**kinds[part].counts, first: PIECES[part].each + 1}

            def first_twice(tier):
                nodes, levels = PIECES[part].nodes(tier), PIECES[part].levels[tier]
                return lantern_glb(nodes + [
                    node | {"name": PIECES[part].name_of(first, level, 9),
                            "translation": [0, 5, south_m]}
                    for level, node in zip(levels, nodes)])

            more = kinds | {part: kinds[part]._replace(counts=counts)}
            with self.subTest(part=part, south_m=south_m), \
                    patch.object(release, "LEVELLED_KINDS", more):
                self.build_with({part: {tier: first_twice(tier) for tier in release.TIERS}})
                self.refuse_draft("stands at the place of")

    def test_both_tiers_stand_the_same_pieces(self):
        def moved(nodes):
            for node in nodes[:len(PIECES[self.part].levels["distance"])]:
                node["translation"] = [0, 5, 0.1]

        for self.part in self.parts:
            with self.subTest(part=self.part):
                self.refuse_pieces(f"nodes differ between the tiers {self.part}", self.part, moved,
                                   "distance")


class PiecesWithLevels(PieceRules, PiecesCity):
    """R10 has two more parts: the great stair's steps and the city's lamps."""

    parts = R10_PIECES

    def build_with(self, levelled):
        return self.build_pieces(levelled)

    def test_right_parts_pass_and_are_pinned_by_their_own_bytes(self):
        pinned = self.build_pieces()
        self.assertEqual(self.check_draft(), pinned.sums)
        # The 445 files with stair lanterns and the two tiers of both new parts.
        self.assertEqual((pinned.part_count, pinned.file_count), (196, 449))

    def test_the_command_names_r10s_form(self):
        self.build_pieces()
        status, out, errors = self.run_main()
        self.assertEqual((status, errors), (0, ""))
        self.assertIn("196 paired rows by R10's form", out.split("\n", 1)[0])

    def test_r10_needs_both_parts(self):
        for part in self.parts:
            with self.subTest(part=part):
                self.build_pieces({part: None})
                # The part that is there chooses R10's form, which then misses the other.
                self.assertEqual(release.draft_version(self.city).levelled_parts, set(self.parts))
                self.refuse_draft("^RC-09 paired inventory")

    def test_a_turned_piece_is_refused_and_a_turn_of_nothing_passes(self):
        self.refuse_in_each_part(": turned", lambda nodes: nodes[0].update(rotation=QUARTER))
        part, pieces = "city-lamps", PIECES["city-lamps"]
        still = {tier: lantern_glb([node | {"rotation": [0, 0.0, 0, 1.0]}
                                    for node in pieces.nodes(tier)]) for tier in release.TIERS}
        pinned = self.build_pieces({part: still})
        self.assertEqual(self.check_draft(), pinned.sums)

    def test_the_stairs_distance_model_has_no_near_level(self):
        near = PIECES["flight-steps"].nodes("detail")[0]
        self.refuse_pieces("not one level each for middle, far$", "flight-steps",
                           lambda nodes: nodes.append(near), "distance")

    def test_two_pieces_more_than_a_centimetre_apart_are_two(self):
        kind = release.LEVELLED_KINDS["flight-steps"]
        near = {("step", "1"): ((0, 5, 0), 0), ("step", "2"): ((0, 5, 0.011), 0)}
        release.require_own_places(near, kind)

    def test_pieces_of_two_kinds_may_share_a_place(self):
        pieces = PIECES["flight-steps"]
        tiers = {tier: pieces.nodes(tier) for tier in release.TIERS}
        for nodes in tiers.values():
            for node in nodes:
                if node["name"].startswith("rail"):
                    node["translation"] = [6, 5, 0]  # The place of the bars.
        self.build_pieces({"flight-steps": {tier: lantern_glb(nodes)
                                            for tier, nodes in tiers.items()}},
                          registered_levelled={"flight-steps": {
                              "bounds": {"min": [0, 5, 0], "max": [6.55, 5.55, 0.55]}}})
        self.check_draft()

    def test_the_real_parts_are_as_many_as_their_makers_say(self):
        """The counts that the other tests make small."""
        self.assertEqual({part: dict(kind.counts) for part, kind in self.real_kinds.items()}, {
            "flight-steps": {"step": 154, "walked": 18, "post": 66, "bars": 60, "rail": 60},
            "city-lamps": {"street": 202, "head": 52, "bridge": 10},
            "stair-rails": {"post": 110, "bars": 99, "rail": 99},
            "side-rails": {"bay": 205, "end": 205, "tip": 80},
            "short-steps": {"short": 216},
            "roof-garden": {"stud": 287, "kerb": 27, "strip": 27, "soil": 27, "moss": 27,
                            "parapet": 15, "seat": 12, "hatch": 1, "paving": 1},
            "great-doors": {"great-door": 75, "city-lamp-wall": 74, "lift-leaf": 8}})

    def test_the_doors_may_be_those_with_the_old_courtyard_house(self):
        """The installed R12 has the house's door and two wall lamps, R13 does not."""
        doors = self.real_kinds["great-doors"]
        for gates, lamps in ((75, 74), (76, 76)):
            with self.subTest(gates=gates, lamps=lamps):
                release.require_counts({**doors.counts, "great-door": gates,
                                        "city-lamp-wall": lamps}, doors, "the doors")
        for kind, count in (("great-door", 74), ("great-door", 77), ("city-lamp-wall", 73),
                            ("city-lamp-wall", 75), ("city-lamp-wall", 77), ("lift-leaf", 7)):
            with self.subTest(kind=kind, count=count), \
                    self.assertRaisesRegex(ValueError, f"{count} times piece of the doors {kind}"):
                release.require_counts({**doors.counts, kind: count}, doors, "the doors")

    def test_the_stair_may_lack_only_the_stones_behind_its_top_steps(self):
        """The installed R12 has 15 worn strips, R13 one more a flight. No other number passes."""
        stair = self.real_kinds["flight-steps"]
        for walked in (15, 18):
            with self.subTest(walked=walked):
                release.require_counts({**stair.counts, "walked": walked}, stair, "the stair")
        for kind, count in (("walked", 14), ("walked", 16), ("walked", 19), ("walked", 0),
                            ("step", 153), ("step", 155)):
            with self.subTest(kind=kind, count=count), \
                    self.assertRaisesRegex(ValueError, f"{count} times piece of the stair {kind}"):
                release.require_counts({**stair.counts, kind: count}, stair, "the stair")
        self.assertEqual({part: kind.earlier_counts for part, kind in self.real_kinds.items()
                          if kind.earlier_counts},
                         {"flight-steps": ({"walked": 15},),
                          "stair-rails": ({"post": 116, "bars": 103, "rail": 103},
                                          {"post": 124, "bars": 109, "rail": 109}),
                          "side-rails": ({"bay": 40, "end": 14, "tip": 0},),
                          "great-doors": ({"great-door": 76, "city-lamp-wall": 76},)})

    def test_the_great_stair_has_the_railing_of_one_city(self):
        """The side passages open first, then the two railings by the lowest lanterns go."""
        rails = self.real_kinds["stair-rails"]
        for posts, spans in ((124, 109), (116, 103), (110, 99)):
            release.require_counts({"post": posts, "bars": spans, "rail": spans}, rails, "the rail")
        no_city, mixed = "times piece of the stairs' rails", "numbers of two cities mixed"
        for posts, spans, refusal in ((116, 99, mixed), (110, 103, mixed), (113, 101, no_city),
                                      (109, 99, no_city), (110, 98, no_city)):
            with self.subTest(posts=posts, spans=spans), \
                    self.assertRaisesRegex(ValueError, refusal):
                release.require_counts({"post": posts, "bars": spans, "rail": spans}, rails,
                                       "the rail")

    def test_the_side_stairs_have_the_railing_of_one_city(self):
        """R25 has it on the landings, R26 on the flights too and with rounded tips. No city has
        the bays of one and the end posts or tips of the other."""
        rails = self.real_kinds["side-rails"]
        for bays, ends, tips in ((205, 205, 80), (40, 14, 0)):
            release.require_counts({"bay": bays, "end": ends, "tip": tips}, rails, "the railing")
        for bays, ends, tips in ((205, 14, 80), (40, 205, 0), (205, 205, 0), (40, 14, 80)):
            with self.subTest(bays=bays, ends=ends, tips=tips), \
                    self.assertRaisesRegex(ValueError, "numbers of two cities mixed"):
                release.require_counts({"bay": bays, "end": ends, "tip": tips}, rails,
                                       "the railing")

    def test_far_away_no_tip_is_counted(self):
        rails = self.real_kinds["side-rails"].in_tier("distance")
        release.require_counts({"bay": 205, "end": 205}, rails, "the railing")
        with self.assertRaisesRegex(ValueError, "204 times piece of the side stairs' rails bay"):
            release.require_counts({"bay": 204, "end": 205}, rails, "the railing")

    def test_no_form_or_release_before_r10_holds_pieces_with_levels(self):
        for version in (release.original(), release.R6_KTX2, release.R7_KTX2, release.R8_KTX2,
                        release.R8E1_KTX2, release.R9_KTX2, release.R8_FORM, release.R8E_FORM,
                        release.R8E_WINDOWS_FORM, release.R8E_ROOFS_FORM,
                        release.R8E_LANTERNS_FORM):
            with self.subTest(version=version.name):
                self.assertEqual(version.levelled_parts, frozenset())
        form, before = release.R10_FORM, release.R8E_LANTERNS_FORM
        self.assertEqual(form.levelled_parts, set(self.parts))
        self.assertEqual({field for field in form._fields
                          if getattr(form, field) != getattr(before, field)}, {"levelled_parts"})


class DomesCity(PiecesCity):
    """What a city that also has the houses' domes is built with, all that R11 has."""

    def setUp(self):
        super().setUp()
        self.real_counts = {part: kind.count for part, kind in release.DOME_KINDS.items()}
        patched = patch.object(release, "DOME_KINDS", {
            part: kind._replace(count=DOMES_BUILT[part])
            for part, kind in release.DOME_KINDS.items()})
        patched.start()
        self.addCleanup(patched.stop)

    def house_row(self, box=(4, -4, 45, -2), alt=1603, house=DOMED_HOUSE):
        """The table's row of a house, the domed one's unless named, which reaches over both its
        domes."""
        west, north, east, south = box
        return (f"        (place: None, footprint: (min: ({west}, {north}), max: ({east}, "
                f"{south})), foot_alt_m: 1601.00, alt_m: {alt:.2f}), // {house}")

    def build_domes(self, nodes=None, raw=None, **changes):
        nodes = nodes or dome_nodes()
        changes.setdefault("domes", both_tiers(raw or dome_glb(nodes.values())))
        if "registered_domes" not in changes:
            changes["registered_domes"] = domes_registered(nodes.values())
        changes.setdefault("form", release.R11_FORM)
        changes.setdefault("roofs", self.table_roofs(self.part_5_row(alt=1603), self.house_row()))
        return self.build_pieces(**changes)


class HouseDomes(DomesCity):
    """R11 has the copper domes on the houses, each with twenty panes that the game lights as
    windows of the house."""

    def refuse_domes(self, reason, **changes):
        """The row is that of the right domes: the form is judged before it."""
        changes.setdefault("registered_domes", domes_registered(dome_nodes().values()))
        self.build_domes(**changes)
        self.refuse_draft(reason)

    def refuse_changed(self, reason, change):
        """The domes, their nodes changed by `change`, are refused for `reason`."""
        nodes = dome_nodes()
        change(nodes)
        self.refuse_domes(reason, nodes=nodes)

    def refuse_node(self, reason, node, /, **changed):
        self.refuse_changed(reason, lambda nodes: nodes[node].update(changed))

    def test_a_right_part_passes_and_is_pinned_by_its_own_bytes(self):
        pinned = self.build_domes()
        self.assertEqual(self.check_draft(), pinned.sums)
        # R10's 196 parts and 449 files, and the two tiers of the domes and of three parts more.
        self.assertEqual((pinned.part_count, pinned.file_count), (200, 457))

    def test_the_command_names_r11s_form(self):
        self.build_domes()
        status, out, errors = self.run_main()
        self.assertEqual((status, errors), (0, ""))
        self.assertIn("200 paired rows by R11's form", out.split("\n", 1)[0])

    def test_the_numbers_the_other_tests_make_small(self):
        self.assertEqual(self.real_counts, {DOMES_PART: 27, TOWER_DOMES_PART: 82})
        self.assertEqual(release.PANES_A_DOME, 20)

    # The domes.

    def test_a_dome_is_named_after_the_place_of_a_house(self):
        for name in ("house-dome-rc-4", "house-dome-rc-04-0", "house-dome-rc-04-10",
                     "house-dome-rc-0\u0664", "house-dome-part-5", "dome", "rc-04", ""):
            with self.subTest(name=name):
                self.refuse_node(f"dome {name}: not house-dome-PLACE", DOME, name=name)
        self.refuse_node("dome house-dome-rc-05: 0 houses of the register are at rc-05", DOME,
                         name="house-dome-rc-05")

    def test_two_houses_at_one_place_give_a_dome_no_house(self):
        with self.assertRaisesRegex(ValueError, "2 houses of the register are at rc-04"):
            release.house_of_dome(DOME, {"rc-04-east", "rc-04-west"},
                                  release.DOME_KINDS[DOMES_PART])

    def test_a_dome_name_stands_once(self):
        self.refuse_node(f"dome {DOME}: named twice", SECOND_DOME, name=DOME)

    def test_a_lost_dome_and_one_too_many_are_refused(self):
        third = {"house-dome-rc-04-2": ((42, 2, -2), 1)}
        for count, domes in ((1, {DOME: DOMES[DOME]}), (3, DOMES | third)):
            with self.subTest(count=count):
                self.refuse_domes(f"{count} domes, not 2: ", nodes=dome_nodes(domes))

    def test_the_domes_of_a_house_are_numbered_without_gaps(self):
        self.refuse_node("rc-04: its domes are not numbered without gaps", SECOND_DOME,
                         name="house-dome-rc-04-2")
        self.refuse_node("rc-04: its domes are not numbered without gaps", DOME,
                         name="house-dome-rc-04-2")

    def test_two_domes_do_not_stand_at_one_place(self):
        for east in (2, 2.4):
            with self.subTest(east=east):
                domes = DOMES | {SECOND_DOME: ((east, 2, -2), 1)}
                self.refuse_domes(f"dome {SECOND_DOME}: stands at the place of dome {DOME}",
                                  nodes=dome_nodes(domes))

    def test_a_dome_is_upright_and_of_one_known_size(self):
        place = [2, 2, -2, 1]
        for case, turn in (("upside down", [1, 0, 0, 0, 0, -1, 0, 0, 0, 0, -1, 0]),
                           ("mirrored", [-1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0]),
                           ("wider than high", [1.01, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1.01, 0]),
                           ("leaning", [1, 0, 0, 0, 0, 1, 0.01, 0, 0, 0, 1, 0])):
            with self.subTest(case=case):
                self.refuse_node(f"dome {DOME}: not an upright turn of a known size", DOME,
                                 matrix=turn + place)
        for size in (0.29, 1.51):
            with self.subTest(size=size):
                self.refuse_domes(f"dome {DOME}: not of a size from 0.3 to 1.5",
                                  nodes=dome_nodes(DOMES | {DOME: ((2, 2, -2), size)}))
        for matrix in (None, [1, 2]):
            with self.subTest(matrix=matrix):
                self.refuse_node(f"dome {DOME}: matrix is not 16 numbers", DOME, matrix=matrix)

    def test_a_dome_is_not_turned_away_from_its_panes(self):
        for degrees in (9, 90, 180):
            sin, cos = math.sin(math.radians(degrees)), math.cos(math.radians(degrees))
            with self.subTest(degrees=degrees):
                self.refuse_node(f"dome {DOME}: turned", DOME, matrix=[
                    cos, 0, -sin, 0, 0, 1, 0, 0, sin, 0, cos, 0, 2, 2, -2, 1])

    def test_a_mesh_laid_twice_in_a_dome_does_not_hide_a_lost_one(self):
        """The other dome still places the lost mesh."""
        self.refuse_changed(f"dome {DOME}: places a mesh twice",
                            lambda nodes: nodes[DOME]["children"][5].update(mesh=4))

    def test_a_dome_has_two_meshes_for_each_level(self):
        reason = f"dome {DOME}: not 2 meshes each for near, middle, far"
        near, far = ({"name": DOME_MESHES[mesh], "mesh": mesh} for mesh in (0, 5))
        self.refuse_changed(reason, lambda nodes: nodes[DOME]["children"].pop())
        self.refuse_changed(reason, lambda nodes: nodes[DOME]["children"].append(far))
        self.refuse_changed(reason, lambda nodes: nodes[DOME]["children"].__setitem__(5, near))

    def test_only_a_level_of_a_dome_stands_below_it(self):
        pane = {"name": "house-dome-pane", "mesh": 6}
        self.refuse_changed(f"dome {DOME}: not 2 meshes each",
                            lambda nodes: nodes[DOME]["children"].append(pane))
        kerbs = ("kerb-near", *DOME_MESHES[1:])
        nodes = dome_nodes()
        for dome in DOMES:
            nodes[dome]["children"][0]["name"] = "kerb-near"
        self.refuse_domes(f"dome {DOME}: kerb-near is no level",
                          raw=dome_glb(nodes.values(), meshes=kerbs))

    def test_a_dome_and_its_levels_hold_nothing_more(self):
        self.refuse_node(f"dome {DOME}: its node does not hold just a name, a matrix and children",
                         DOME, translation=[0, 0, 0])
        self.refuse_changed(f"dome {DOME}: a level node holds more or less",
                            lambda nodes: nodes[DOME]["children"][0].update(
                                translation=[0, 0, 0]))

    def test_the_levels_of_a_dome_are_one_shape(self):
        raw = dome_glb(dome_nodes().values())
        self.build_domes(raw=with_mesh_spanning(raw, 4, (0, 0, 0), (1, 0.75, 1)))
        self.check_draft()  # The other far mesh still reaches as high.
        lower = with_mesh_spanning(with_mesh_spanning(raw, 4, (0, 0, 0), (1, 0.75, 1)),
                                   5, (0, 0, 0), (1, 0.75, 1))
        self.refuse_domes(f"dome {DOME}: its levels' bounds differ by more than 0.2 m", raw=lower)

    # The panes.

    def test_a_pane_has_no_name_that_a_tall_window_has(self):
        windows = both_tiers(window_glb(*window_nodes((PANE, STRAIGHT, OPEN),
                                                      (SECOND, TURNED_WIDE, CLOSED))))
        self.refuse_domes(f"windows of a wall and of a dome too: {PANE}", windows=windows)

    def test_a_pane_is_named_as_a_window_of_a_house_with_a_dome(self):
        self.refuse_node("pane cellar.window-40: of no house of the register", PANE,
                         name="cellar.window-40")
        self.refuse_node(f"pane {DOMES_PART}.window-40: of no house of the register", PANE,
                         name=f"{DOMES_PART}.window-40")
        self.refuse_node("pane part-5.window-40: its house has no dome", PANE,
                         name="part-5.window-40")
        for number in ("4", "39", "040", "4000", "4\u0660"):
            with self.subTest(number=number):
                self.refuse_node("not house-dome-PLACE", PANE,
                                 name=f"{DOMED_HOUSE}.window-{number}")

    def test_a_pane_name_stands_once(self):
        self.refuse_node(f"pane {PANE}: named twice", f"{DOMED_HOUSE}.window-41", name=PANE)

    def test_a_house_with_many_panes_counts_them_in_three_digits(self):
        nodes = dome_nodes()
        nodes[PANE]["name"] = f"{DOMED_HOUSE}.window-140"
        pinned = self.build_domes(nodes=nodes)
        self.assertEqual(self.check_draft(), pinned.sums)

    def test_a_pane_holds_a_name_a_matrix_and_the_mesh_of_a_pane(self):
        self.refuse_node(f"pane {PANE}: its node does not hold just a name", PANE,
                         translation=[0, 0, 0])
        for mesh in (0, 7, -1, "6"):
            with self.subTest(mesh=mesh):
                self.refuse_node(f"pane {PANE}: does not place the mesh house-dome-pane", PANE,
                                 mesh=mesh)

    def test_a_pane_stands_in_its_place_and_looks_outward(self):
        foot, size = DOMES[DOME]
        right = partial(pane_matrix, foot, size, 0)
        inward = pane_matrix(foot, size, 10)[:12] + right()[12:]
        for reason, matrix in (
                ("not in its place on the dome", right(radius=6.29)),
                ("not in its place on the dome", right(up=1.02)),
                ("not in its place on the dome", pane_matrix(foot, size, 0.1)),
                ("not in its place on the dome", pane_matrix((2, 90, -2), size, 0)),
                ("not of its dome's size", right(scale=0.44)),
                ("not an upright turn of a known size", [-value for value in right()[:12]]
                 + right()[12:]),
                ("does not look away from its dome", inward)):
            with self.subTest(reason=reason, place=matrix[12:15]):
                self.refuse_node(f"pane {PANE}: {reason}", PANE, matrix=matrix)

    def test_the_panes_of_a_dome_stand_on_one_drum(self):
        self.build_domes(nodes=dome_nodes(radius=6.9785))
        self.check_draft()
        self.refuse_node(f"dome {DOME}: its panes stand on two drums", PANE,
                         matrix=pane_matrix(*DOMES[DOME], side=0, radius=6.9785))

    def test_a_pane_belongs_to_the_dome_it_stands_on_beside_a_smaller_one(self):
        """The large dome's eastern panes are nearer to the small dome's axis than to its own."""
        nodes = dome_nodes({DOME: ((2, 2, -2), 1.38), SECOND_DOME: ((14, 2, -2), 0.4)})
        panes = {name: node for name, node in nodes.items() if name not in DOMES}
        domes = {name: nodes[name] for name in DOMES}
        release.require_glazed(domes, panes, {DOMED_HOUSE}, release.DOME_KINDS[DOMES_PART])

    def test_a_dome_has_one_pane_on_each_side(self):
        reason = f"dome {DOME}: not one pane on each of its 20 sides"
        self.refuse_changed(reason, lambda nodes: nodes.pop(PANE))
        # A pane laid twice does not hide a lost one.
        self.refuse_node(reason, PANE, matrix=pane_matrix(*DOMES[DOME], side=1))

    # The part.

    def test_a_node_or_a_mesh_that_nobody_shows_is_refused(self):
        lost = {"name": "house-dome-far", "mesh": 4}
        self.refuse_domes("nodes are not each one dome, one level of it or one pane",
                          raw=dome_glb(dome_nodes().values(), loose=[lost]))
        self.refuse_domes("a mesh that no node places",
                          raw=dome_glb(dome_nodes().values(),
                                       meshes=(*DOME_MESHES, "house-dome-far")))

    def test_the_bounds_and_triangles_are_those_of_the_placed_meshes(self):
        row = domes_registered(dome_nodes().values())
        low = dict(row["bounds"], max=[value - 0.1 for value in row["bounds"]["max"]])
        self.refuse_domes("max bounds .*house-domes.glb", registered_domes=row | {"bounds": low})
        self.refuse_domes("triangle count .*house-domes.glb",
                          registered_domes=row | {"triangles": 7})

    def test_the_part_is_not_translated(self):
        row = domes_registered(dome_nodes().values())
        moved = {side: [east + 1, up, south] for side, (east, up, south) in row["bounds"].items()}
        self.refuse_domes("house-domes: its translation is not 0",
                          registered_domes=row | {"translation": [1, 0, 0], "bounds": moved})

    def test_both_tiers_hold_the_same_bytes(self):
        nodes = list(dome_nodes().values())
        self.refuse_domes("house-domes: the tiers do not hold the same bytes",
                          domes={"detail": dome_glb(nodes), "distance": dome_glb(nodes[::-1])})

    # The table.

    def test_the_row_of_a_house_reaches_over_its_domes(self):
        reason = f"table roof {DOMED_HOUSE} is not on its placement bounds"
        for case, row in (("the house alone", self.house_row((4, -4, 6, -2), 1602)),
                          ("without the second dome", self.house_row((4, -4, 6, -2))),
                          ("too high", self.house_row(alt=1604))):
            with self.subTest(case=case):
                self.refuse_domes(reason, roofs=self.table_roofs(self.part_5_row(alt=1603), row))

    def test_a_house_with_a_dome_needs_a_judged_row(self):
        reason = f"a barrel roof or a dome and no judged table roof: {DOMED_HOUSE}"
        self.refuse_domes(reason, roofs=self.table_roofs(self.part_5_row(alt=1603)))

    def test_a_roof_and_a_dome_may_stand_on_one_house(self):
        roofs = (*ROOFS[:-1], roof(f"{DOMED_HOUSE}.roof-0", (2, 3, -2)))
        bounds = dict(ROOFS_BOUNDS, min=[2, 2, -50], max=[51, 4, -1])
        table = self.table_roofs(self.part_5_row(alt=1603), self.house_row(alt=1604))[:-1]
        pinned = self.build_domes(barrel_roofs=both_tiers(roof_glb(*roof_nodes(roofs))),
                                  registered_barrel_roofs={"bounds": bounds}, roofs=table)
        self.assertEqual(self.check_draft(), pinned.sums)

    # The other parts and forms.

    def test_no_other_part_gains_a_matrix(self):
        turned = positioned(1, nodes=[{"name": "house-dome-rc-04", "mesh": 0,
                                       "matrix": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0,
                                                  0, 0, 0, 1]}])
        self.refuse_domes("unexpected node transform modules/distance/part-3.glb",
                          models={f"modules/{tier}/part-3.glb": turned for tier in release.TIERS})

    def test_r11_needs_r10s_parts_and_the_domes(self):
        self.refuse("paired inventory", self.build_domes(renamed={DOMES_PART: "cellar"}))
        self.build_domes(levelled={"city-lamps": None})
        self.refuse_draft("^RC-09 paired inventory")

    def test_r10s_form_still_refuses_the_domes(self):
        self.refuse("paired inventory", self.build_domes(form=release.R10_FORM))

    def test_no_form_or_release_before_r11_holds_domes(self):
        earlier = {**release.COMPRESSED}
        self.assertEqual(earlier.pop(release.R11_KTX2.name).dome_parts, frozenset({DOMES_PART}))
        for later in (release.R12_KTX2, release.R13_KTX2, release.R14_KTX2, release.R15_KTX2,
                      release.R16_KTX2, release.R18_KTX2, release.R19_KTX2,
                      release.R20_KTX2, release.R21_KTX2, release.R22_KTX2, release.R23_KTX2, release.R24_KTX2, release.R25_KTX2,
                        release.R26_KTX2, release.R27_KTX2, release.R28_KTX2):
            self.assertEqual(earlier.pop(later.name).dome_parts, frozenset(release.DOME_KINDS))
        for version in (release.original(), *earlier.values(), release.R8_FORM,
                        release.R8E_FORM, release.R8E_WINDOWS_FORM, release.R8E_ROOFS_FORM,
                        release.R8E_LANTERNS_FORM, release.R10_FORM):
            with self.subTest(version=version.name):
                self.assertEqual(version.dome_parts, frozenset())
        form, before = release.R11_FORM, release.R10_FORM
        self.assertEqual({field for field in form._fields
                          if getattr(form, field) != getattr(before, field)},
                         {"dome_parts", "levelled_parts"})


class TowersCity(DomesCity):
    """What a city that also has the towers' domes and the doors is built with, all that R12 has."""

    def build_towers(self, nodes=None, raw=None, houses_raw=None, **changes):
        nodes = nodes or tower_nodes()
        raw = raw or with_real_triangles(dome_glb(nodes.values()))
        houses_raw = houses_raw or with_real_triangles(dome_glb(dome_nodes().values()))
        changes.setdefault("tower_domes", both_tiers(raw))
        changes.setdefault("registered_tower_domes", domes_registered(tower_nodes().values()))
        changes.setdefault("form", release.R12_FORM)
        changes.setdefault("roofs", self.tower_roofs())
        changes.setdefault("named", (WORKS_HOUSE, RC_HOUSE))
        return self.build_domes(raw=houses_raw, **changes)

    def tower_roofs(self, works=(374, -374, 384, -370)):
        return self.table_roofs(self.part_5_row(alt=1603), self.house_row(),
                                self.house_row(works, 1604, WORKS_HOUSE),
                                self.house_row((376, -376, 380, -374), 1604, RC_HOUSE))


class TowerDomes(TowersCity):
    """R12 has the same domes on the small towers and on the lanterns of the west works, and no
    dome of it closes its windows at any distance."""

    def refuse_towers(self, reason, **changes):
        self.build_towers(**changes)
        self.refuse_draft(reason)

    def refuse_tower(self, reason, node, /, **changed):
        nodes = tower_nodes()
        nodes[node].update(changed)
        self.refuse_towers(reason, nodes=nodes)

    def test_a_right_part_passes_and_the_command_names_r12s_form(self):
        pinned = self.build_towers()
        self.assertEqual(self.check_draft(), pinned.sums)
        self.assertEqual((pinned.part_count, pinned.file_count), (202, 461))
        status, out, errors = self.run_main()
        self.assertEqual((status, errors), (0, ""))
        self.assertIn("202 paired rows by R12's form", out.split("\n", 1)[0])

    def test_a_tower_is_named_by_its_number_or_its_place(self):
        for name in ("tower-dome-1", "tower-dome-001", "tower-dome-garden-01", "tower-dome-rc-05-1",
                     DOME, ""):
            with self.subTest(name=name):
                self.refuse_tower(f"dome {name}: not tower-dome-NN or tower-dome-PLACE", TOWER,
                                  name=name)
        self.refuse_tower("dome tower-dome-rc-99: 0 houses of the register are at rc-99", RC_TOWER,
                          name="tower-dome-rc-99")

    def test_the_towers_are_numbered_from_one_without_gaps(self):
        for name in ("tower-dome-00", "tower-dome-03"):
            with self.subTest(name=name):
                self.refuse_tower("towers: its domes are not numbered without gaps", SECOND_TOWER,
                                  name=name)

    def test_a_lost_tower_is_refused(self):
        nodes = tower_nodes()
        del nodes[SECOND_TOWER]
        self.refuse_towers("3 domes, not 4: ", nodes=nodes)

    def test_the_domes_of_the_works_have_every_pane(self):
        nodes = tower_nodes()
        del nodes[WORKS_PANE]
        self.refuse_towers(f"dome {WORKS_TOWER}: not one pane on each of its 20 sides",
                           nodes=nodes)

    def test_only_the_works_have_panes(self):
        for name in ("part-5.window-00", f"{WORKS_HOUSE}.window-0"):
            with self.subTest(name=name):
                self.refuse_tower(f"dome {name}: not tower-dome-NN", WORKS_PANE, name=name)

    def test_a_tower_dome_may_be_larger_than_a_houses(self):
        for size in (0.29, 3.01):
            with self.subTest(size=size):
                self.refuse_towers(f"dome {TOWER}: not of a size from 0.3 to 3",
                                   nodes=tower_nodes(TOWERS | {TOWER: ((60, 2, -2), size)}))

    def test_a_level_that_closes_a_window_is_refused(self):
        """A wall before the first side, from under the glass to over it."""
        raw = with_real_triangles(dome_glb(tower_nodes().values()))
        self.assertEqual(release.open_dome_places(raw, "domes"),
                         release.turned_places(raw, "domes"))
        for mesh in range(6):
            closing = with_mesh_spanning(raw, mesh, (0, 0, 6.5), (3, 4, 6.5), material=0)
            reason = f"mesh {mesh} {DOME_MESHES[mesh]}: [1-9][0-9]* of 60 looks .* closed domes"
            with self.subTest(mesh=mesh), self.assertRaisesRegex(ValueError, reason):
                release.open_dome_places(closing, "domes")

    def test_the_part_of_the_towers_is_not_translated(self):
        row = domes_registered(tower_nodes().values())
        moved = {side: [east + 1, up, south] for side, (east, up, south) in row["bounds"].items()}
        self.refuse_towers("tower-domes: its translation is not 0",
                           registered_tower_domes=row | {"translation": [1, 0, 0], "bounds": moved})

    def test_both_tiers_of_the_towers_hold_the_same_bytes(self):
        nodes = list(tower_nodes().values())
        tiers = {"detail": with_real_triangles(dome_glb(nodes)),
                 "distance": with_real_triangles(dome_glb(nodes[::-1]))}
        self.refuse_towers("tower-domes: the tiers do not hold the same bytes", tower_domes=tiers)

    def test_a_pane_of_a_tower_has_no_name_that_a_tall_window_has(self):
        windows = both_tiers(window_glb(*window_nodes((WORKS_PANE, STRAIGHT, OPEN),
                                                      (SECOND, TURNED_WIDE, CLOSED))))
        self.refuse_towers(f"windows of a wall and of a dome too: {WORKS_PANE}", windows=windows)

    def test_the_mesh_of_a_pane_may_stand_before_a_window(self):
        raw = with_real_triangles(dome_glb(tower_nodes().values()))
        pane = with_mesh_spanning(raw, 6, (0, 0, 6.5), (3, 4, 6.5), material=0)
        self.assertEqual(release.open_dome_places(pane, "domes"),
                         release.turned_places(pane, "domes"))

    def test_both_parts_of_r12_keep_their_windows_open(self):
        """Looked at low and near the axis, the one triangle of the domes built here is a wall."""
        low = (patch.object(release, "GLASS_MIDDLE_M", 0.5),
               patch.object(release, "DRUM_RADII_M", (0.1, 9)))
        with low[0], low[1]:
            for part, other in ((DOMES_PART, {}), (TOWER_DOMES_PART, {
                    "houses_raw": with_real_triangles(dome_glb(dome_nodes().values()),
                                                      "Grove | Amber glass")})):
                with self.subTest(part=part):
                    self.refuse_towers(rf"of 60 looks .* are closed modules/\w+/{part}.glb", **other)

    def test_r11_as_sealed_may_have_closed_levels(self):
        for form, places in ((release.R11_FORM, release.turned_places),
                             (release.R12_FORM, release.open_dome_places)):
            with self.subTest(form=form.form_name):
                self.assertIs(form.rules_of(DOMES_PART, ()).places, places)

    def test_the_row_of_a_works_house_reaches_over_its_dome(self):
        self.refuse_towers(f"table roof {WORKS_HOUSE} is not on its placement bounds",
                           roofs=self.tower_roofs(works=(374, -374, 376, -372)))

    def test_r12_needs_the_houses_domes_too(self):
        self.build_towers(domes=None)
        self.refuse_draft("^RC-09 paired inventory")

    def test_r11s_form_still_refuses_the_towers(self):
        self.refuse("paired inventory", self.build_towers(form=release.R11_FORM))

    def test_r12_differs_from_r11_by_its_domes_and_its_doors_alone(self):
        form, before = release.R12_FORM, release.R11_FORM
        self.assertEqual({field for field in form._fields
                          if getattr(form, field) != getattr(before, field)},
                         {"dome_parts", "levelled_parts"})
        self.assertEqual(form.added_parts - before.added_parts, {TOWER_DOMES_PART, *R12_PIECES})


class LooksThroughADome(unittest.TestCase):
    """How many of the 60 looks outward end on a dome's mesh."""

    def closed(self, *triangles, material="Works | Bronze", corner=None, **layout):
        """`corner` replaces the last corner's number, `layout` changes how the numbers stand."""
        corners = [corner for triangle in triangles for corner in triangle]
        blob = struct.pack(f"<{3 * len(corners)}f", *itertools.chain(*corners))
        numbers = [*range(len(corners))]
        if corner is not None:
            numbers[-1] = corner
        indices = struct.pack(f"<{len(corners)}H", *numbers)
        doc = {"materials": [{"name": material}],
               "bufferViews": [{"buffer": 0, "byteLength": len(blob)},
                               {"buffer": 0, "byteOffset": len(blob), "byteLength": len(indices)}],
               "accessors": [{"bufferView": 0, "componentType": 5126, "type": "VEC3",
                              "count": len(corners)},
                             {"bufferView": 1, "componentType": 5123, "type": "SCALAR",
                              "count": len(corners)} | layout]}
        mesh = {"primitives": [{"attributes": {"POSITION": 0}, "indices": 1, "material": 0}]}
        return release.closed_looks(doc, memoryview(blob + indices), mesh, "dome")

    def wall(self, first, last, radius=6.5, low=0, high=4):
        """A flat wall across the turns from `first` to `last` degrees."""
        west, east = ((radius * math.sin(math.radians(turn)), radius * math.cos(math.radians(turn)))
                      for turn in (first, last))
        a, b, c, d = ((x, up, z) for (x, z), up in ((west, low), (east, low), (east, high),
                                                    (west, high)))
        return (a, b, c), (a, c, d)

    def test_a_wall_closes_the_looks_it_stands_before(self):
        self.assertEqual(self.closed(*self.wall(1, 17)), 3)
        self.assertEqual(self.closed(*self.wall(1, 7)), 1)
        self.assertEqual(self.closed(*self.wall(-17, 17)), 6)

    def test_a_wall_of_a_strip_or_without_a_material_is_refused(self):
        raw = with_real_triangles(dome_glb(dome_nodes().values()))
        for reason, change in (
                ("not separate triangles domes", lambda primitive: primitive.update(mode=5)),
                ("mesh house-dome-near: a primitive without a material domes",
                 lambda primitive: primitive.pop("material"))):
            doc, blob = json_and_blob(raw)
            change(doc["meshes"][0]["primitives"][0])
            with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason):
                release.open_dome_places(packed_glb(doc, blob), "domes")

    def test_a_frame_between_the_windows_closes_none(self):
        self.assertEqual(self.closed(*self.wall(-5, 5)), 0)

    def test_a_wall_across_the_axis_is_not_closed_on_the_other_side(self):
        self.assertEqual(self.closed(*self.wall(181, 197)), 3)

    def test_a_sill_and_a_lintel_close_none(self):
        self.assertEqual(self.closed(*self.wall(1, 17, high=2.2)), 0)
        self.assertEqual(self.closed(*self.wall(1, 17, low=2.4)), 0)

    def test_only_the_drum_is_looked_at(self):
        self.assertEqual(self.closed(*self.wall(1, 17, radius=2.9)), 0)
        self.assertEqual(self.closed(*self.wall(1, 17, radius=9.2)), 0)

    def test_a_triangle_names_corners_that_are_there_in_the_known_layout(self):
        wall = self.wall(1, 17)
        with self.assertRaisesRegex(ValueError, "a triangle without a corner dome"):
            self.closed(*wall, corner=6)
        for layout in ({"componentType": 5125}, {"count": 9}, {"sparse": {}}):
            with self.subTest(layout=layout), \
                    self.assertRaisesRegex(ValueError, "triangle layout dome"):
                self.closed(*wall, **layout)

    def test_glass_closes_none(self):
        self.assertEqual(self.closed(*self.wall(1, 17), material="Grove | Amber glass"), 0)


class PiecesOfR11(PieceRules, DomesCity):
    """R11 has three more parts of pieces with levels: the railings and the steps of the short
    stairs, and the roof garden."""

    parts = R11_PIECES

    def build_with(self, levelled):
        return self.build_domes(levelled=levelled)

    def test_r11_has_the_three_parts_and_r10_has_none(self):
        self.assertEqual(release.R11_FORM.levelled_parts - release.R10_FORM.levelled_parts,
                         set(R11_PIECES))

    def test_r11_needs_each_of_the_three(self):
        for part in R11_PIECES:
            with self.subTest(part=part):
                self.build_with({part: None})
                self.refuse_draft("^RC-09 paired inventory")

    def test_each_of_the_three_alone_makes_the_city_an_r11(self):
        for part in R11_PIECES:
            with self.subTest(part=part):
                self.build_pieces({part: PIECES[part].tiers()})
                self.assertEqual(release.draft_form(self.city, {}), release.R11_FORM)

    def turn_the_first(self, kind, rotation, levels=3):
        def change(nodes):
            for node in [node for node in nodes if node["name"].startswith(kind)][:levels]:
                node["rotation"] = rotation
        return change

    def test_only_the_rails_and_the_studs_may_be_turned(self):
        for part, kind in (("short-steps", "short"), ("roof-garden", "kerb"),
                           ("roof-garden", "hatch")):
            with self.subTest(kind=kind):
                self.refuse_pieces(": turned", part, self.turn_the_first(kind, QUARTER))

    def test_a_piece_is_turned_upright_only(self):
        for part, kind in (("stair-rails", "bars"), ("roof-garden", "stud")):
            for rotation in ([0.5 ** 0.5, 0, 0, 0.5 ** 0.5], [0, 0.5, 0, 0.5], [0, 1, 0],
                             [0, True, 0, 0], None):
                with self.subTest(kind=kind, rotation=rotation):
                    self.refuse_pieces("not an upright turn", part,
                                       self.turn_the_first(kind, rotation))

    def test_the_levels_of_a_piece_are_turned_alike(self):
        self.refuse_pieces("stands apart from the rest of its piece", "stair-rails",
                           self.turn_the_first("rail", QUARTER, levels=1))

    def test_both_tiers_turn_a_piece_alike(self):
        self.refuse_pieces("nodes differ between the tiers stair-rails", "stair-rails",
                           self.turn_the_first("rail", QUARTER), "distance")

    def test_only_the_hatch_and_the_paving_have_no_place_in_their_names(self):
        def rename(nodes, kind, ending):
            for node in nodes:
                if node["name"].startswith(kind):
                    node["name"] = f"{kind}-{node['mesh'].removeprefix('stair-lantern-')}{ending}"

        for part, kind, ending in (("roof-garden", "kerb", ""), ("stair-rails", "post", ""),
                                   ("roof-garden", "hatch", "-0")):
            with self.subTest(kind=kind):
                self.refuse_pieces("no name of a", part,
                                   partial(rename, kind=kind, ending=ending))

    def test_a_turned_piece_reaches_where_its_turn_takes_it(self):
        """The rows of the right city tell the box of the turned post and stud. Unturned they
        reach another way."""
        for part in ("stair-rails", "roof-garden"):
            tiers = {tier: PIECES[part].nodes(tier) for tier in release.TIERS}
            for nodes in tiers.values():
                for node in nodes:
                    node.pop("rotation", None)
            with self.subTest(part=part):
                self.build_with({part: {tier: lantern_glb(nodes)
                                        for tier, nodes in tiers.items()}})
                self.refuse_draft("bounds")

    def test_a_stud_has_no_far_level(self):
        def add_far(nodes):
            near = next(node for node in nodes if node["name"].startswith("stud-near"))
            nodes.append(near | {"name": near["name"].replace("near", "far"),
                                 "mesh": "stair-lantern-far"})

        self.refuse_pieces("not one level each for near, middle$", "roof-garden", add_far)

    def test_a_second_hatch_is_refused(self):
        def add_hatch(nodes):
            nodes += [dict(node) for node in nodes if node["name"].startswith("hatch")]

        self.refuse_pieces("hatch-: not one level each", "roof-garden", add_hatch)


class PiecesOfR12(PieceRules, TowersCity):
    """R12 has one more part of pieces with levels: the doors, a lamp over each, and the leaves of
    the lifts."""

    parts = R12_PIECES

    def build_with(self, levelled):
        return self.build_towers(levelled=levelled)

    def test_r12_needs_the_doors(self):
        self.build_with({"great-doors": None})
        self.refuse_draft("^RC-09 paired inventory")

    def test_the_doors_alone_make_the_city_an_r12(self):
        self.build_pieces({"great-doors": PIECES["great-doors"].tiers()})
        self.assertEqual(release.draft_form(self.city, {}), release.R12_FORM)

    def test_a_door_has_one_of_the_sizes_of_the_doors(self):
        """A size that only its lamp may have is refused, though it is one of the part's."""
        for size in (2.18, 0.7399, 1.01):
            with self.subTest(size=size):
                self.refuse_pieces(
                    "great-door-near-000: not of the size 0.68 or 0.74 or 0.88 or 1$",
                    "great-doors",
                    lambda nodes, size=size: nodes[0].update(scale=[size] * 3))

    def test_the_sizes_are_those_of_the_file(self):
        """Each hinged leaf matches its frame. Lift panels have their own width."""
        sizes = release.LEVELLED_KINDS["great-doors"].sizes
        self.assertEqual({kind: [*held] for kind, held in sizes.items()}, {
            "great-door": [0.68, 0.74, 0.88, 1],
            "door-left": [0.68, 0.74, 0.88, 1],
            "door-right": [0.68, 0.74, 0.88, 1],
            "city-lamp-wall": [1.6132000000000002, 2.18],
            "lift-leaf": [0.4013605442176871]})

    def test_a_door_is_turned_upright_only(self):
        self.refuse_pieces("not an upright turn", "great-doors",
                           lambda nodes: nodes[0].update(rotation=[0.5 ** 0.5, 0, 0, 0.5 ** 0.5]))


class LanternTowers(unittest.TestCase):
    """The near model of a lantern tower alone shows its stair, its lamp room and its terrace."""
    WEST = "rc-50-west-stair-lantern"
    INSIDE = ("tower-50-step-01", "tower-50-wall-07-12", "tower-50-column-31", "tower-50-foot",
              "tower-50-landing", "tower-50-way-in", "tower-50-sill", "tower-50-terrace",
              "tower-50-terrace-door-west", "tower-50-terrace-door-east", "tower-50-rail-bars",
              "tower-50-rail-top", "tower-50-rail-post-2", "tower-50-lamp-3")

    def places(self, tier, *inside, part=WEST):
        names = (part, "tower-50-outside", *inside)
        doc = {"nodes": [{"name": name, "mesh": mesh} for mesh, name in enumerate(names)]}
        with patch.object(release, "glb_chunks", return_value=(doc, b"")):
            return release.node_places(b"", f"modules/{tier}/{part}.glb")

    def test_the_inside_is_near_alone(self):
        self.assertEqual(self.places("detail", *self.INSIDE), self.places("distance"))

    def test_far_away_no_inside_is_overlooked(self):
        self.assertNotEqual(self.places("detail"), self.places("distance", self.INSIDE[0]))

    def test_no_other_node_and_no_other_house_is_overlooked(self):
        for node in ("tower-58-step-01", "tower-50-step-1", "tower-50-chimney"):
            with self.subTest(node=node):
                self.assertNotEqual(self.places("detail", node), self.places("distance"))
        self.assertNotEqual(self.places("detail", self.INSIDE[0], part="rc-51-hall"),
                            self.places("distance", part="rc-51-hall"))


class NamedPieces(unittest.TestCase):
    """The garden stairs and the people's places: named pieces with a near, a middle and a far
    form each, and bodies that always draw."""
    PART = "modules/detail/people-places.glb"

    def setUp(self):
        self.kind = release.NAMED_KINDS[release.PLACES_PART]._replace(
            count=2, earlier_counts=())
        self.meshes = [f"place-furniture-{level}-{number}"
                       for number, level in enumerate(ALL_LEVELS, 1)]
        self.nodes = [{"name": f"0{piece}-B1-1 | post-1 | {level}", "mesh": mesh,
                       "translation": [4.0 * piece, 0.0, 0.0], "rotation": [0, 0.6, 0, 0.8]}
                      for piece in (1, 2) for mesh, level in enumerate(ALL_LEVELS)]

    def boxes(self):
        corners = [{"min": [0, 0, 0], "max": [1, 1, 1]}]
        meshes = [{"name": name, "primitives": [{"attributes": {"POSITION": 0}}]}
                  for name in self.meshes]
        doc = {"nodes": self.nodes, "meshes": meshes, "accessors": corners}
        return release.named_boxes(doc, self.PART, self.kind)

    def refuse(self, reason):
        with self.assertRaisesRegex(ValueError, reason):
            self.boxes()

    def add_body(self):
        self.kind = release.NAMED_KINDS[release.GARDEN_STAIR_PART]._replace(count=1, bodies=1)
        self.meshes = [f"garden-stair-{level}-{number}"
                       for number, level in enumerate((*ALL_LEVELS, "body"), 1)]
        names = ("stone-104", "stone-104", "stone-104", "Limestone, pier and coping")
        self.nodes = [{"name": f"roof | {name} | {level}", "mesh": mesh,
                       "translation": [0.0, 0.0, 0.0]}
                      for mesh, (name, level) in enumerate(zip(names, (*ALL_LEVELS, "near")))]

    def test_whole_pieces_pass_and_each_level_has_its_box(self):
        self.assertEqual(len(self.boxes()), 6)

    def test_the_places_have_the_furniture_of_one_city(self):
        """R27 has six benches more than the cities from R15 to R26."""
        kind = release.NAMED_KINDS[release.PLACES_PART]
        self.assertEqual((kind.count, kind.earlier_counts), (118, (112,)))
        self.kind = kind._replace(count=3, earlier_counts=(2,))
        self.assertEqual(len(self.boxes()), 6)
        self.kind = kind._replace(count=4, earlier_counts=(3,))
        self.refuse("2 times .* and 0 bodies, not 4 or 3 and 0")

    def test_a_stair_with_its_body_passes(self):
        self.add_body()
        self.assertEqual(len(self.boxes()), 4)

    def test_a_lost_body_is_refused(self):
        self.add_body()
        self.nodes.pop(), self.meshes.pop()
        self.refuse("1 times .* and 0 bodies, not 1 and 1")

    def test_a_stair_is_not_turned(self):
        self.add_body()
        self.nodes[0]["rotation"] = [0, 0.6, 0, 0.8]
        self.refuse(": turned$")

    def test_a_lost_level_is_refused(self):
        self.nodes.pop()
        self.refuse("02-B1-1 . post-1: not one level each for near, middle, far")

    def test_a_lost_piece_is_refused(self):
        del self.nodes[3:]
        self.refuse("1 times .* and 0 bodies, not 2 and 0")

    def test_a_piece_laid_twice_is_refused_under_a_name_of_its_own_too(self):
        for node in self.nodes[3:]:
            node["translation"] = list(self.nodes[0]["translation"])
        self.refuse("laid twice")

    def test_the_levels_of_a_piece_stand_as_one(self):
        self.nodes[1]["translation"] = [4.0, 0.1, 0.0]
        self.refuse("stands apart from the rest of its piece")

    def test_a_node_places_a_mesh_of_its_own_level(self):
        self.nodes[0]["mesh"] = 2
        self.refuse("does not place a mesh of its level")

    def test_a_mesh_of_another_family_is_refused(self):
        self.meshes[0] = "garden-stair-near-1"
        self.refuse("does not place a mesh of its level")

    def test_a_name_without_a_piece_is_refused(self):
        self.nodes[0]["name"] = "near"
        self.refuse("no name of a")

    def test_a_node_holds_nothing_more(self):
        self.nodes[0]["scale"] = [1, 1, 1]
        self.refuse("does not hold just a name")

    def test_a_piece_is_turned_upright_only(self):
        for node in self.nodes[:3]:
            node["rotation"] = [0.6, 0, 0, 0.8]
        self.refuse("not an upright turn")

    def test_a_mesh_that_no_node_places_is_refused(self):
        self.meshes.append("place-furniture-near-9")
        self.refuse("a mesh that no node places")

    def test_only_a_city_from_r15_on_holds_them(self):
        form, before = release.R15_FORM, release.R13_FORM
        self.assertEqual({field for field in form._fields
                          if getattr(form, field) != getattr(before, field)}, {"named_parts"})
        self.assertEqual(form.added_parts - before.added_parts, set(release.NAMED_KINDS))
        self.assertEqual((before.part_count, form.part_count), (203, 205))


class IslandSeams(unittest.TestCase):
    """The soft seams of paving and rock: 34 cells near and 33 far, pinned by name."""

    def setUp(self):
        self.docs = {tier: self.seams(tier) for tier in release.TIERS}

    @staticmethod
    def seams(tier):
        names = sorted(release.SEAM_CELLS[tier])
        return {"nodes": [{"name": name, "mesh": mesh} for mesh, name in enumerate(names)],
                "meshes": [{} for _ in names], "scenes": [{"nodes": list(range(len(names)))}]}

    def places(self, tier, doc=None):
        raw = packed_glb(doc or self.docs[tier], b"")
        return release.seam_places(raw, f"modules/{tier}/island-seams.glb")

    def refuse(self, reason):
        """Refuses the near model as this case left it."""
        with self.assertRaisesRegex(ValueError, reason):
            self.places("detail")

    @property
    def nodes(self):
        return self.docs["detail"]["nodes"]

    def test_each_tier_passes_with_its_own_cells_and_both_stand_alike(self):
        self.assertEqual([len(release.SEAM_CELLS[tier]) for tier in release.TIERS], [34, 33])
        self.assertEqual(self.places("detail"), self.places("distance"))

    def test_the_cells_of_one_tier_alone_are_these_three(self):
        near, far = (release.SEAM_CELLS[tier] for tier in release.TIERS)
        self.assertEqual(near - far, {"island-seams basalt -1 1", "island-seams basalt 2 0"})
        self.assertEqual(far - near, {"island-seams basalt 0 2"})

    def test_models_that_changed_places_are_refused(self):
        for tier, other in (release.TIERS, release.TIERS[::-1]):
            with (self.subTest(tier=tier),
                  self.assertRaisesRegex(ValueError, "seam cells .*missing")):
                self.places(tier, self.docs[other])

    def test_a_missing_cell_is_refused(self):
        gone = self.nodes.pop()["name"]
        self.docs["detail"]["meshes"].pop()
        self.docs["detail"]["scenes"][0]["nodes"].pop()
        self.refuse(re.escape(f"missing ['{gone}'], too many []"))

    def test_an_extra_cell_is_refused(self):
        self.nodes.append({"name": "island-seams 5 5", "mesh": 0})
        self.refuse(re.escape("missing [], too many ['island-seams 5 5']"))

    def test_a_renamed_or_nameless_cell_is_refused(self):
        self.nodes[0]["name"] = "island-seams basalt -1 1.001"
        self.refuse("too many")
        del self.nodes[0]["name"]
        self.refuse("too many")

    def test_a_cell_that_stands_twice_is_refused(self):
        self.nodes.append(dict(self.nodes[0]))
        self.refuse("stands twice")

    def test_a_transform_is_refused_even_where_it_moves_nothing(self):
        for transform in ({"translation": [0, 0, 0]}, {"translation": [0, 0.1, 0]},
                          {"rotation": [0, 0, 0, 1]}, {"scale": [1, 1, 1]},
                          {"matrix": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]}):
            with self.subTest(transform=transform):
                self.docs["detail"] = self.seams("detail")
                self.nodes[3].update(transform)
                self.refuse("holds not just its mesh")

    def test_a_cell_with_a_child_or_without_a_mesh_is_refused(self):
        self.nodes[0]["children"] = [1]
        self.refuse("holds not just its mesh")
        del self.nodes[0]["children"], self.nodes[0]["mesh"]
        self.refuse("holds not just its mesh")

    def test_a_mesh_placed_twice_or_never_is_refused(self):
        self.nodes[1]["mesh"] = 0
        self.refuse("placed twice or never")
        self.nodes[1]["mesh"] = 1
        self.docs["detail"]["meshes"].append({})
        self.refuse("placed twice or never")

    def test_a_cell_outside_the_scene_is_refused(self):
        self.docs["detail"]["scenes"][0]["nodes"].pop()
        self.refuse("not in the scene once")

    @staticmethod
    def rule_of_places(form, part, ids):
        places = form.rules_of(part, ids).places
        return (places.func, places.keywords) if isinstance(places, partial) else places

    def test_every_other_part_keeps_the_rule_for_equal_tiers(self):
        form, before = release.R18_FORM, release.R15_FORM
        ids = {"island", "cliff", *form.added_parts}
        for part in ids - {"island-seams"}:
            with self.subTest(part=part):
                self.assertEqual(self.rule_of_places(form, part, ids),
                                 self.rule_of_places(before, part, ids))
        self.assertIs(form.rules_of("island-seams", ids).places, release.seam_places)
        self.assertIs(before.rules_of("island-seams", ids).places, before.tier_places)

    def test_only_a_city_from_r18_on_holds_them(self):
        form, before = release.R18_FORM, release.R15_FORM
        self.assertEqual({field for field in form._fields
                          if getattr(form, field) != getattr(before, field)}, {"seam_part"})
        self.assertEqual(form.added_parts - before.added_parts, {"island-seams"})
        self.assertEqual((before.part_count, form.part_count), (205, 206))
        self.assertEqual([name for name, version in release.COMPRESSED.items() if version.seam_part],
                         [release.R18_KTX2.name, release.R19_KTX2.name, release.R20_KTX2.name,
                          release.R21_KTX2.name, release.R22_KTX2.name, release.R23_KTX2.name, release.R24_KTX2.name, release.R25_KTX2.name,
                          release.R26_KTX2.name, release.R27_KTX2.name,
                          release.R28_KTX2.name])

    def test_one_file_of_the_seams_makes_a_draft_an_r18(self):
        for tier in release.TIERS:
            with self.subTest(tier=tier), tempfile.TemporaryDirectory() as folder:
                model = Path(folder, f"modules/{tier}/island-seams.glb")
                model.parent.mkdir(parents=True)
                model.touch()
                self.assertEqual(release.draft_form(Path(folder), {}), release.R18_FORM)


class PiecesOfR13(PieceRules, TowersCity):
    """R13 has the great stair's railing on the side stairs' landings too, a whole bay in one
    piece."""

    parts = R13_PIECES

    def build_with(self, levelled):
        return self.build_towers(levelled=levelled, form=release.R13_FORM)

    def test_a_right_part_passes_and_the_command_names_r13s_form(self):
        pinned = self.build_with({})
        self.assertEqual(self.check_draft(), pinned.sums)
        status, out, errors = self.run_main()
        self.assertEqual((status, errors), (0, ""))
        self.assertIn("203 paired rows by R13's form", out.split("\n", 1)[0])

    def test_r13_differs_from_r12_by_the_side_rails_alone(self):
        form, before = release.R13_FORM, release.R12_FORM
        self.assertEqual({field for field in form._fields
                          if getattr(form, field) != getattr(before, field)}, {"levelled_parts"})
        self.assertEqual(form.levelled_parts - before.levelled_parts, set(R13_PIECES))

    def test_the_side_rails_alone_make_the_city_an_r13(self):
        self.build_pieces({"side-rails": PIECES["side-rails"].tiers()})
        self.assertEqual(release.draft_form(self.city, {}), release.R13_FORM)

    def test_r13_needs_the_parts_of_r12_too(self):
        self.build_with({"great-doors": None})
        self.refuse_draft("^RC-09 paired inventory")

    def test_r12s_form_still_refuses_the_side_rails(self):
        self.refuse("paired inventory", self.build_towers(
            levelled={"side-rails": PIECES["side-rails"].tiers()}))

    def test_a_bay_and_an_end_are_turned_upright_only(self):
        for index, kind in ((0, "bay"), (3, "end")):
            with self.subTest(kind=kind):
                self.refuse_pieces(
                    "not an upright turn", "side-rails",
                    lambda nodes, index=index: nodes[index].update(
                        rotation=[0.5 ** 0.5, 0, 0, 0.5 ** 0.5]))

    def shorten(self, kind, deep, levels=ALL_LEVELS):
        """The pieces of `kind` in the `levels` are `deep` instead of 0.55."""
        def change(nodes):
            for node in nodes:
                shape, level, *_ = node["name"].split("-")
                if shape == kind and level in levels:
                    node["scale"] = [0.55, 0.55, deep]
        return change

    def test_a_bay_may_be_shorter_than_the_mesh_it_shares(self):
        rails = release.LEVELLED_KINDS["side-rails"]
        for deep in (0.55, 0.4, 0.39 * 0.55):
            with self.subTest(deep=deep):
                self.assertTrue(rails.allows("bay", [0.55, 0.55, deep]))

    def test_no_other_railing_piece_and_no_other_way_may_be_shortened(self):
        for kind, scale in (("end", [0.55, 0.55, 0.4]), ("bay", [0.55, 0.55, 0.2]),
                            ("bay", [0.55, 0.55, 0.56]), ("bay", [0.55, 0.4, 0.55]),
                            ("bay", [0.4, 0.55, 0.55])):
            with self.subTest(kind=kind, scale=scale):
                self.assertFalse(release.LEVELLED_KINDS["side-rails"].allows(kind, scale))
        for part in ("flight-steps", "stair-rails", "short-steps"):
            with self.subTest(part=part):
                self.assertEqual(release.LEVELLED_KINDS[part].shortest, {})

    def test_a_shortened_end_is_refused(self):
        self.refuse_pieces("not of the size 0.55", "side-rails", self.shorten("end", 0.4))

    def test_a_tip_is_near_only(self):
        """The walking cells are made from the middle level, so a tip there would change them."""
        def also_in_the_middle(nodes):
            tip = next(node for node in nodes if node["name"].startswith("tip-near"))
            nodes.append(tip | {field: tip[field].replace("near", "middle")
                                for field in ("name", "mesh")})
        self.refuse_pieces("tip-6-0-2: not one level each for near", "side-rails",
                           also_in_the_middle)

    def test_far_away_a_tip_is_refused(self):
        def also_far_away(nodes):
            end = next(node for node in nodes if node["name"].startswith("end-middle"))
            nodes.append(end | {"name": "tip-middle-6-0-2", "translation": [4, 5, 0]})
        self.refuse_pieces("tip-6-0-2: has no level in the distance tier$", "side-rails",
                           also_far_away, tier="distance")

    def test_a_bay_is_as_long_in_every_level(self):
        self.refuse_pieces("size changes between levels", "side-rails",
                           self.shorten("bay", 0.4, levels=("near",)))

    def test_the_box_of_a_shortened_bay_is_as_short(self):
        """A quarter turn lays its depth east and west."""
        doc, _ = release.glb_chunks(PIECES["side-rails"].tiers()["detail"], "side-rails")
        bay = next(node for node in doc["nodes"] if node["name"].startswith("bay"))
        whole, = release.levelled_node_boxes(doc, bay)
        short, = release.levelled_node_boxes(doc, bay | {"scale": [0.55, 0.55, 0.275]})
        wide = [box["max"][0] - box["min"][0] for box in (whole, short)]
        self.assertAlmostEqual(wide[1], wide[0] / 2)
        self.assertAlmostEqual(short["max"][1], whole["max"][1])
        self.assertAlmostEqual(short["min"][2], whole["min"][2])


class ShapesOfTheSideRails(unittest.TestCase):
    """All bays of one level bear one mesh name, however long they are, so the name cannot tell
    that a level is another piece's."""

    KIND = release.LEVELLED_KINDS["side-rails"]._replace(
        counts={"bay": 2, "end": 1, "tip": 1}, earlier_counts=())
    DEPTHS = {"bay-long": 12, "bay-short": 9, "end-last": 1, "tip-last": 0.5}

    def railing(self, tier="detail", drawn=MappingProxyType({}), moved_side=None):
        """The GLB JSON of a railing whose pieces each have meshes of their own. `drawn` says by
        piece and level whose mesh is placed instead. `moved_side` is a piece, a level, a side, an
        axis and how far that side of its mesh lies further out."""
        doc = {"nodes": [], "meshes": [], "accessors": []}
        for number, piece in enumerate(self.DEPTHS):
            shape, place = piece.split("-")
            for level in self.KIND.levels_of(shape, tier):
                box = {"min": [0, 0, 0], "max": [1, 4, self.DEPTHS[drawn.get((piece, level), piece)]]}
                if moved_side and moved_side[:2] == (piece, level):
                    _, _, side, axis, outward = moved_side
                    box[side][axis] += outward if side == "max" else -outward
                doc["nodes"].append({
                    "name": f"{shape}-{level}-{place}", "mesh": len(doc["meshes"]),
                    "translation": [2 * number, 5, 0], "scale": [0.55] * 3})
                doc["meshes"].append({
                    "name": f"stair-lantern-{level}",
                    "primitives": [{"attributes": {"POSITION": len(doc["accessors"])}}]})
                doc["accessors"].append(box)
        return doc

    def judge(self, doc, tier="detail"):
        return release.levelled_boxes(doc, f"modules/{tier}/side-rails.glb", self.KIND)

    def test_a_whole_railing_passes(self):
        for tier in release.TIERS:
            with self.subTest(tier=tier):
                self.assertTrue(self.judge(self.railing(tier), tier))

    def test_two_bays_with_one_level_swapped_are_refused(self):
        for tier, levels in (("detail", ALL_LEVELS), ("distance", ("middle", "far"))):
            for level in levels:
                swapped = {("bay-long", level): "bay-short", ("bay-short", level): "bay-long"}
                with self.subTest(tier=tier, level=level), \
                        self.assertRaisesRegex(ValueError, "bay-long: its levels are not one shape"):
                    self.judge(self.railing(tier, swapped), tier)

    def test_an_end_post_in_a_bays_place_is_refused(self):
        with self.assertRaisesRegex(ValueError, "bay-long: its levels are not one shape"):
            self.judge(self.railing(drawn={("bay-long", "far"): "end-last"}))

    def test_each_side_of_a_piece_has_its_own_limit(self):
        for piece, side, axis in itertools.product(("bay-long", "end-last"), ("min", "max"), range(3)):
            limit = self.KIND.levels_apart[piece.split("-")[0]][side][axis]
            with self.subTest(piece=piece, side=side, axis=axis):
                self.judge(self.railing(moved_side=(piece, "far", side, axis, 0.99 * limit)))
                with self.assertRaisesRegex(ValueError, f"{piece}: its levels are not one shape"):
                    self.judge(self.railing(moved_side=(piece, "far", side, axis, 1.01 * limit)))

    def test_the_far_file_has_the_shapes_of_the_near_one(self):
        """A bay whose every level there is another bay's agrees with itself."""
        def places(tier, drawn=MappingProxyType({})):
            raw = packed_glb(self.railing(tier, drawn), b"")
            return release.levelled_places(raw, "side-rails", self.KIND)

        others = {("bay-long", level): "bay-short" for level in ("middle", "far")}
        self.assertEqual(places("detail"), places("distance"))
        self.assertNotEqual(places("detail"), places("distance", others))


class DrawnMoreThanNeeded(SyntheticCity):
    """R9 was sealed with a ground drawn whole and kerbs drawn twice. A later city is refused."""

    TWIN = named_part("island", "pier-near-0508")

    def tiny_limits(self):
        """Limits that the synthetic city's surfaces, one triangle and 1 m wide, are over."""
        for limit, value in (("GROUND_SURFACE_TRIANGLES", 0), ("GROUND_SURFACE_WIDTH_M", 0.5)):
            patched = patch.object(release, limit, value)
            patched.start()
            self.addCleanup(patched.stop)

    def build_named(self, name, **changes):
        return self.build(form=release.R8_FORM._replace(name=name), **changes)

    def test_a_surface_both_heavy_and_wide_is_refused_either_way_it_lies(self):
        for east_m, south_m in ((251, 10), (10, 251)):
            with self.subTest(east_m=east_m, south_m=south_m):
                with self.assertRaisesRegex(
                        ValueError, "uncut ground island: 1 .* Basalt, 10001 triangles, 251 m"):
                    release.require_cut_ground(ground_surface(10_001, east_m, south_m), "island")

    def test_a_surface_heavy_or_wide_alone_passes(self):
        for case, surface in (("heavy", ground_surface(400_000, 250, 250)),
                              ("wide", ground_surface(10_000, 980, 980))):
            with self.subTest(case=case):
                release.require_cut_ground(surface, "island")

    def test_a_see_through_surface_stays_whole(self):
        for alpha in ("BLEND", "MASK"):
            with self.subTest(alpha=alpha):
                release.require_cut_ground(ground_surface(10_001, 251, 251, alpha), "island")

    def test_a_surface_called_opaque_is_opaque(self):
        with self.assertRaisesRegex(ValueError, "uncut ground"):
            release.require_cut_ground(ground_surface(10_001, 251, 251, "OPAQUE"), "island")

    def test_every_surface_of_a_part_is_judged(self):
        doc = ground_surface(5, 10, 10)
        heavy = ground_surface(10_001, 251, 10)
        doc["accessors"] += heavy["accessors"]
        doc["meshes"].append({"primitives": [
            {"attributes": {"POSITION": 2}, "indices": 3, "material": 0}]})
        with self.assertRaisesRegex(ValueError, "uncut ground island: 1 "):
            release.require_cut_ground(doc, "island")

    def test_cells_that_share_their_corners_are_one_surface(self):
        """The game measures a surface by all its corners, so such cells are never left out."""
        doc = ground_surface(6_000, 251, 10)
        surfaces = doc["meshes"][0]["primitives"]
        surfaces.append(dict(surfaces[0]))
        with self.assertRaisesRegex(ValueError, "uncut ground island: 1 surfaces, those that share "
                                    "their corners counted as one, .* 12000 triangles"):
            release.require_cut_ground(doc, "island")

    def test_the_ground_is_the_four_parts_r9_left_whole_and_the_islands_seams(self):
        self.assertEqual(release.GROUND_PARTS, {"island", "island-seams", "understory", "cliff",
                                                "street-slopes-and-retaining-edges"})

    def test_a_draft_with_uncut_ground_is_refused_naming_the_part(self):
        self.tiny_limits()
        self.build_named(self.DRAFT)
        self.refuse_draft("uncut ground modules/detail/island.glb: 1 ")

    def test_only_the_detail_ground_is_judged(self):
        self.tiny_limits()
        with patch.object(release, "GROUND_SURFACE_WIDTH_M", 1.5):  # The distance tier is 2 m.
            self.build_named(self.DRAFT)
            self.check_draft()

    def test_a_twin_the_game_has_no_levels_for_is_refused_in_each_tier(self):
        for tier, extent in TIER_EXTENTS:
            for mesh in ("pier-near-0508", "kerb_far_0508", "Pier middle", "FAR | pier", "near"):
                path = f"modules/{tier}/part-3.glb"
                with self.subTest(tier=tier, mesh=mesh):
                    self.build_named(self.DRAFT,
                                     models={path: positioned(extent, mesh_names=[mesh])})
                    self.refuse_draft(f"no levels in the game {path}: 1 .*{re.escape(mesh)}")

    def test_a_mesh_the_game_has_a_level_for_passes(self):
        """Where it may stand alone: the levels of a held family pass below their holder only."""
        for mesh in release.LEVEL_MESHES:
            held = mesh.startswith(tuple(release.HELD_FAMILIES))
            with self.subTest(mesh=mesh, held=held):
                self.build_named(self.DRAFT, models=named_part("part-3", mesh))
                if held:
                    self.refuse_draft("levels below no holder")
                else:
                    self.check_draft()

    def test_a_mesh_of_a_family_needs_a_name_the_game_knows(self):
        for mesh in ("house-dome-near.001", "tall-window-near", "barrel-roof-closest",
                     "kerb-near.001", "kerb-near7", "kerb-near-", "kerb-near-7a", "kerb-near-7-7",
                     "kerb-near-7\n", "kerb-near-\u0661", "kerb-middle-7", "kerb-7"):
            with self.subTest(mesh=mesh):
                self.build_named(self.DRAFT, models=named_part("part-3", mesh))
                self.refuse_draft(f"no levels in the game .*{re.escape(repr(mesh))}")

    def test_a_number_behind_a_dash_only_tells_a_mesh_from_its_like(self):
        for mesh in ("kerb-near-7", "kerb-far-0508", "stair-lantern-near-07", "house-dome-pane-2"):
            with self.subTest(mesh=mesh):
                self.build_named(self.DRAFT, models=named_part("part-3", mesh))
                self.check_draft()

    def test_a_name_that_only_holds_the_letters_of_a_level_passes(self):
        for mesh in ("linear-kerb", "farm", "nearby pier", "middleton", "afar"):
            with self.subTest(mesh=mesh):
                self.build_named(self.DRAFT, models=named_part("part-3", mesh))
                self.check_draft()

    def test_the_meshes_with_levels_are_those_of_the_game(self):
        self.assertEqual(release.LEVEL_MESHES, set(levels_in_the_game()))

    def test_every_level_serves_the_distance_the_game_draws_it_at(self):
        served = {mesh: distance for family in release.LEVEL_FAMILIES
                  for mesh, distance in release.level_meshes(family).items()}
        drawn = {mesh: level.lower() for mesh, level in levels_in_the_game().items()}
        self.assertEqual(served, drawn)

    def test_a_mesh_of_a_family_that_cannot_be_read_is_an_error(self):
        source = ('const FAMILY: Family = Family {\nprefix: "pier-",\n'
                  'meshes: &[("near", Level::Near), (%s, Level::Far)],\n};')
        self.assertEqual(family_levels(source % '"far"'), {"pier-near": "Near", "pier-far": "Far"})
        for name in ("FAR", "concat!(\"f\", \"ar\")"):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "1 of the meshes"):
                family_levels(source % name)

    def test_two_families_of_one_module_are_read_each_by_its_own_name(self):
        source = ('const PIERS: Family = two("pier-", 150.0);\n'
                  'const BELT: Family = two("belt-", 9.0);\n'
                  'const fn two(prefix: &str) -> Family {\nFamily {\nprefix,\n'
                  'meshes: &[("near", Level::Near)],\n}\n}')
        self.assertEqual(family_levels(source, "PIERS"), {"pier-near": "Near"})
        self.assertEqual(family_levels(source, "BELT"), {"belt-near": "Near"})

    def test_a_family_of_the_game_that_cannot_be_read_is_an_error(self):
        listed = "const FAMILIES: [&Family; 2] = [\n    &domes::FAMILY,\n    %s,\n];"
        self.assertEqual(families_of_the_game(listed % "&kerbs::STEEP"),
                         [("domes", "FAMILY"), ("kerbs", "STEEP")])
        for entry in ("&kerbs::steep", "&super::kerbs::FAMILY", "&KERBS",
                      "// &kerbs::FAMILY"):
            with self.subTest(entry=entry), self.assertRaisesRegex(ValueError, "2 entries and 1"):
                families_of_the_game(listed % entry)

    def test_the_versions_sealed_before_the_rules_are_excepted_by_name(self):
        self.assertEqual(release.SEALED_BEFORE_DRAWING_RULES,
                         {"2c4e6706", "2c4e6706-r6-ktx2", "2c4e6706-r7-ktx2", "2c4e6706-r8-ktx2",
                          "2c4e6706-r8e1-ktx2", "2c4e6706-r9-ktx2"})
        self.tiny_limits()
        for name in release.SEALED_BEFORE_DRAWING_RULES:
            with self.subTest(name=name):
                version = self.build_named(name, models=self.TWIN)
                self.assertEqual(release.check_rc09(self.city, version=version), version.sums)

    def test_a_later_version_is_held_to_both_rules(self):
        later = self.build_named("2c4e6706-r10-ktx2", models=self.TWIN)
        self.refuse("no levels in the game", later)
        self.tiny_limits()
        self.refuse("uncut ground", self.build_named("2c4e6706-r10-ktx2"))


def data_home():
    return Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "aetherfall"


class SealedCompressedRelease:
    """One compressed release on disk, sealed with SEAL.json, read only. Skipped where it is not
    installed."""

    VERSION: release.Version
    PACKAGE: str
    LABEL: str
    ORIGINAL_REFUSAL: str  # How the original 2c4e6706 refuses this release.

    @classmethod
    def setUpClass(cls):
        cls.city = Path(os.environ.get(f"AETHERFALL_{cls.LABEL}_KTX2_CITY_DIR",
                                       data_home() / cls.PACKAGE / "city"))
        if not (cls.city / release.SUMS).is_file():
            raise unittest.SkipTest(f"compressed {cls.LABEL} not installed: {cls.city}")

    def test_the_installed_release_passes_its_own_version_and_not_the_original(self):
        self.assertEqual(release.check_rc09(self.city, version=self.VERSION), self.VERSION.sums)
        with self.assertRaisesRegex(ValueError, self.ORIGINAL_REFUSAL):
            release.check_rc09(self.city)

    def test_the_seal_names_the_digest_of_the_versions_sums(self):
        seal_path = self.city.parent / "SEAL.json"
        if not seal_path.is_file():
            self.skipTest(f"seal missing: {seal_path}")
        seal = json.loads(seal_path.read_bytes())
        self.assertEqual((seal["release"], seal["city_sums"]), (self.PACKAGE, self.VERSION.sums))


class InstalledR8Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R8_KTX2
    PACKAGE = "release-2c4e6706-r8b"  # R8's city, file for file, with new gardens beside it.
    LABEL = "R8"
    ORIGINAL_REFUSAL = "unexpected"  # Its 51 maps are more files than the original has.


class InstalledR8e1Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R8E1_KTX2
    PACKAGE = "release-2c4e6706-r8e1"
    LABEL = "R8E1"
    ORIGINAL_REFUSAL = "unexpected"  # Its 64 maps are more files than the original has.


class InstalledR9Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R9_KTX2
    PACKAGE = "release-2c4e6706-r9"
    LABEL = "R9"
    ORIGINAL_REFUSAL = "unexpected"  # Its 117 maps are more files than the original has.


class InstalledR10Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R10_KTX2
    PACKAGE = "release-2c4e6706-r10"
    LABEL = "R10"
    ORIGINAL_REFUSAL = "unexpected"  # Its 157 maps are more files than the original has.


class InstalledR11Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R11_KTX2
    PACKAGE = "release-2c4e6706-r11"
    LABEL = "R11"
    ORIGINAL_REFUSAL = "unexpected"  # Its 193 maps are more files than the original has.


class InstalledR12Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R12_KTX2
    PACKAGE = "release-2c4e6706-r12"
    LABEL = "R12"
    ORIGINAL_REFUSAL = "unexpected"  # Its 330 maps are more files than the original has.


class InstalledR13Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R13_KTX2
    PACKAGE = "release-2c4e6706-r13"
    LABEL = "R13"
    ORIGINAL_REFUSAL = "unexpected"  # Its 335 maps are more files than the original has.


class InstalledR14Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R14_KTX2
    PACKAGE = "release-2c4e6706-r14"
    LABEL = "R14"
    ORIGINAL_REFUSAL = "unexpected"  # Its 335 maps are more files than the original has.


class InstalledR15Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R15_KTX2
    PACKAGE = "release-2c4e6706-r15"
    LABEL = "R15"
    ORIGINAL_REFUSAL = "unexpected"  # Its 363 maps are more files than the original has.


class InstalledR16Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R16_KTX2
    PACKAGE = "release-2c4e6706-r16"
    LABEL = "R16"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.


class InstalledR17Ktx2(SealedCompressedRelease, unittest.TestCase):
    """R16's city, file for file, so its Version is R16's. The gardens' list tells the two apart."""

    VERSION = release.R16_KTX2
    PACKAGE = "release-2c4e6706-r17"
    LABEL = "R17"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.
    GARDENS_SUMS = "9b98d017d97971d64d9243125f6f5268ad533f358e24458722ee9be1b18f8b98"

    def test_the_gardens_beside_it_are_the_ones_with_the_lighter_beds(self):
        sums = (self.city.parent / "gardens" / release.SUMS).read_bytes()
        self.assertEqual(hashlib.sha256(sums).hexdigest(), self.GARDENS_SUMS)


class InstalledR18Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R18_KTX2
    PACKAGE = "release-2c4e6706-r18"
    LABEL = "R18"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.


class InstalledR19Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R19_KTX2
    PACKAGE = "release-2c4e6706-r19"
    LABEL = "R19"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.

    def test_the_gardens_greenhouse_and_walking_ground_match_the_three_benches(self):
        for folder, expected in (
            ("gardens", "364fa5033640e216e1745fce202c706b8f0a089d57442d143286ac42fff55985"),
            ("greenhouse", "ce4c66db4153079134872aa64ea189b01fba962e80161f1b66cd8cb8b09d7ae7"),
            ("walk", "90ccb007c7dee956b00444e08f47d6fd7c7b5ae50929fec541410891293da9b8"),
        ):
            with self.subTest(folder=folder):
                sums = (self.city.parent / folder / release.SUMS).read_bytes()
                self.assertEqual(hashlib.sha256(sums).hexdigest(), expected)


class InstalledR20Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R20_KTX2
    PACKAGE = "release-2c4e6706-r20"
    LABEL = "R20"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.

    def test_the_gardens_greenhouse_and_walking_ground_match_the_repaired_ground(self):
        for folder, expected in (
            ("gardens", "fc5dfc176de85e4c65893be10721004f1e30fa19c9ddd8f55bd8c4f890bb9a8c"),
            ("greenhouse", "f09e4549dcc40db223e620cff0e78af5676d1c49e2e8e3bb604ae5e1c950c5fb"),
            ("walk", "eb10df697cc0d242cb6c01325aa63b40d3d88dd3d9479c4a5a0245b48c14f76e"),
        ):
            with self.subTest(folder=folder):
                sums = (self.city.parent / folder / release.SUMS).read_bytes()
                self.assertEqual(hashlib.sha256(sums).hexdigest(), expected)


class InstalledR21Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R21_KTX2
    PACKAGE = "release-2c4e6706-r21"
    LABEL = "R21"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.

    def test_the_gardens_greenhouse_and_walking_ground_match_the_repaired_ground(self):
        for folder, expected in (
            ("gardens", "3841a9105baf29e0a94743f7260a62aa154cbdde52d4c49abe3db02ce985c047"),
            ("greenhouse", "d709d77eab341bc27ac47d1ba49874785e0735e307160eb87b50aaaed5d58800"),
            ("walk", "784fad079021f4da11390afb88d984725ed5be9b61a12c7f1763f6b37192828e"),
        ):
            with self.subTest(folder=folder):
                sums = (self.city.parent / folder / release.SUMS).read_bytes()
                self.assertEqual(hashlib.sha256(sums).hexdigest(), expected)


class InstalledR22Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R22_KTX2
    PACKAGE = "release-2c4e6706-r22"
    LABEL = "R22"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.

    def test_the_gardens_greenhouse_and_walking_ground_match_the_new_court(self):
        for folder, expected in (
            ("gardens", "ccb23ff07044c919f2cb1872a5ef9135efc1c00c96486484f96ad43b9aa6e300"),
            ("greenhouse", "fc74b70812bdcabe4d8e471dbe0060e17bf75188a95a40f4acbaa2b54e3c31b2"),
            ("walk", "e580acaed39901e21eed2fc5063f3c4853d9fbd944fcc92da3f988440a8295eb"),
        ):
            with self.subTest(folder=folder):
                sums = (self.city.parent / folder / release.SUMS).read_bytes()
                self.assertEqual(hashlib.sha256(sums).hexdigest(), expected)

    def test_the_installed_surveyor_is_the_playtested_bevy_model(self):
        figures = self.city.parent / "walk/figures"
        with (figures / "Tidewarden-Bevy.glb").open("rb") as model:
            self.assertEqual(hashlib.file_digest(model, "sha256").hexdigest(),
                             "9bbf91619a847f1579e849924c743ef9b60e0e3013bd6a3827b36e918d3189a7")
        with (figures / "m04-moves.glb").open("rb") as moves:
            self.assertEqual(hashlib.file_digest(moves, "sha256").hexdigest(),
                             "3a338e5b40df9f1b7081f08a278a9f210e5ccd78a2dad5692f4da555ca1e5c88")


class InstalledR23Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R23_KTX2
    PACKAGE = "release-2c4e6706-r23"
    LABEL = "R23"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.

    def test_the_gardens_greenhouse_and_walking_ground_match_the_lodge_bank(self):
        for folder, expected in (
            ("gardens", "709b56171a1cd2ed4ea071a4c6fdffa317b378873e0829dffe162654aa3c7831"),
            ("greenhouse", "ad89bf2634852a7d17ec565482083fce4a3a55dbf026eecc815d7ccecb5667a2"),
            ("walk", "ecbc703e8eea1ba8db6b437170bc685179fab6aa731c9554885aa09bcdae8008"),
        ):
            with self.subTest(folder=folder):
                sums = (self.city.parent / folder / release.SUMS).read_bytes()
                self.assertEqual(hashlib.sha256(sums).hexdigest(), expected)

    def test_the_installed_surveyor_is_the_playtested_bevy_model(self):
        figures = self.city.parent / "walk/figures"
        with (figures / "Tidewarden-Bevy.glb").open("rb") as model:
            self.assertEqual(hashlib.file_digest(model, "sha256").hexdigest(),
                             "9bbf91619a847f1579e849924c743ef9b60e0e3013bd6a3827b36e918d3189a7")
        with (figures / "m04-moves.glb").open("rb") as moves:
            self.assertEqual(hashlib.file_digest(moves, "sha256").hexdigest(),
                             "3a338e5b40df9f1b7081f08a278a9f210e5ccd78a2dad5692f4da555ca1e5c88")


class InstalledR24Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R24_KTX2
    PACKAGE = "release-2c4e6706-r24"
    LABEL = "R24"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.

    def test_the_gardens_greenhouse_and_walking_ground_match_the_pond_and_stair(self):
        for folder, expected in (
            ("gardens", "f3df669d75b2a46ccdc16eedef9ea51ba20c913d1253fc043c23849ab5ae4351"),
            ("greenhouse", "136a4b7ea5ad2b882b0b8bd4970569d539709a0b442373167de42c85241936b6"),
            ("walk", "bcb99c57c2b9d011a776afd4557ed61b3c87439cb90926f59eee5805e74589da"),
        ):
            with self.subTest(folder=folder):
                sums = (self.city.parent / folder / release.SUMS).read_bytes()
                self.assertEqual(hashlib.sha256(sums).hexdigest(), expected)

    def test_the_installed_surveyor_is_the_playtested_bevy_model(self):
        figures = self.city.parent / "walk/figures"
        with (figures / "Tidewarden-Bevy.glb").open("rb") as model:
            self.assertEqual(hashlib.file_digest(model, "sha256").hexdigest(),
                             "9bbf91619a847f1579e849924c743ef9b60e0e3013bd6a3827b36e918d3189a7")
        with (figures / "m04-moves.glb").open("rb") as moves:
            self.assertEqual(hashlib.file_digest(moves, "sha256").hexdigest(),
                             "3a338e5b40df9f1b7081f08a278a9f210e5ccd78a2dad5692f4da555ca1e5c88")


class InstalledR25Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R25_KTX2
    PACKAGE = "release-2c4e6706-r25"
    LABEL = "R25"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.

    def test_the_gardens_greenhouse_and_walking_ground_match_the_open_entrances(self):
        for folder, expected in (
            ("gardens", "b55536168cc3a8556e0cd6d0703d9b8e715d123b4ab01bcd46602d6ac7986e16"),
            ("greenhouse", "5cd23d6e88975a3021133ef79cf3c57e69e2ab6a54e7e858f96c9a72d176e2fe"),
            ("walk", "c5f531ed4f06e23447936fa1959f62c5c049166183ea1de723a172e9fd8bedcd"),
        ):
            with self.subTest(folder=folder):
                sums = (self.city.parent / folder / release.SUMS).read_bytes()
                self.assertEqual(hashlib.sha256(sums).hexdigest(), expected)

    def test_the_installed_surveyor_is_the_playtested_bevy_model(self):
        figures = self.city.parent / "walk/figures"
        with (figures / "Tidewarden-Bevy.glb").open("rb") as model:
            self.assertEqual(hashlib.file_digest(model, "sha256").hexdigest(),
                             "9bbf91619a847f1579e849924c743ef9b60e0e3013bd6a3827b36e918d3189a7")
        with (figures / "m04-moves.glb").open("rb") as moves:
            self.assertEqual(hashlib.file_digest(moves, "sha256").hexdigest(),
                             "3a338e5b40df9f1b7081f08a278a9f210e5ccd78a2dad5692f4da555ca1e5c88")


class InstalledR26Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R26_KTX2
    PACKAGE = "release-2c4e6706-r26"
    LABEL = "R26"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.

    def test_the_gardens_greenhouse_and_walking_ground_match_the_side_railings(self):
        for folder, expected in (
            ("gardens", "3555a4260d2030162236f15ef0c920f5fbdb579ff92aeb2689876a35c6440bbf"),
            ("greenhouse", "9569a96856838912413e6419022d1680153d6a7995a5f42c68fa1b3df9908931"),
            ("walk", "d8f474ae49c10f36b3efc068cb541627cb6e3eada1679d87ab177b73506768f4"),
        ):
            with self.subTest(folder=folder):
                sums = (self.city.parent / folder / release.SUMS).read_bytes()
                self.assertEqual(hashlib.sha256(sums).hexdigest(), expected)


class InstalledR27Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R27_KTX2
    PACKAGE = "release-2c4e6706-r27"
    LABEL = "R27"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.

    def test_the_gardens_greenhouse_and_walking_ground_match_the_benches_and_towers(self):
        for folder, expected in (
            ("gardens", "24fc0dda1e5e5d8e1f5afc900f816907928c82f51953af018bdd44cc77b25a77"),
            ("greenhouse", "58ef55819cc3c68ae11d94c6c16eccf999d5b64c73a38d7d6e4c60b40e492bef"),
            ("walk", "f6acfddb2f428bb2bad75080d98df8f7f7b011c8ad062c16e78095826e2a67c2"),
        ):
            with self.subTest(folder=folder):
                sums = (self.city.parent / folder / release.SUMS).read_bytes()
                self.assertEqual(hashlib.sha256(sums).hexdigest(), expected)


class InstalledR28Ktx2(SealedCompressedRelease, unittest.TestCase):
    VERSION = release.R28_KTX2
    PACKAGE = "release-2c4e6706-r28"
    LABEL = "R28"
    ORIGINAL_REFUSAL = "unexpected"  # Its 369 maps are more files than the original has.

    def test_the_gardens_greenhouse_and_walking_ground_match_the_closed_towers(self):
        for folder, expected in (
            ("gardens", "113a3f54350d7e3a31a03b0ec0d53b0b9920f1fd4233ac94acf89d39e8e42e38"),
            ("greenhouse", "2f5271f52e68f77707288ac43dd1832804e78afa26ca3a8ab7eb25d2503cd1e6"),
            ("walk", "80f94967879f878a707767fd94aefdfaebaed6985ba4cc7446c7438e54a3990e"),
        ):
            with self.subTest(folder=folder):
                sums = (self.city.parent / folder / release.SUMS).read_bytes()
                self.assertEqual(hashlib.sha256(sums).hexdigest(), expected)


class InstalledOthers(unittest.TestCase):
    """The retired releases on disk stay distinct inputs: the installed Version refuses them."""

    def test_the_version_refuses_the_installed_r8e1_and_r9_to_r27(self):
        for other in ("r8e1", "r9", "r10", "r11", "r12", "r13", "r14", "r15", "r16", "r17", "r18",
                      "r19", "r20", "r21", "r22", "r23", "r24", "r25", "r26", "r27"):
            city = Path(os.environ.get(f"AETHERFALL_{other.upper()}_CITY_DIR",
                                       data_home() / f"release-2c4e6706-{other}/city"))
            with self.subTest(other=other):
                if not (city / release.SUMS).is_file():
                    self.skipTest(f"{other} not installed: {city}")
                with self.assertRaisesRegex(ValueError, "SHA256 mismatch"):
                    release.check_rc09(city, version=release.INSTALLED)

    def test_the_version_refuses_the_installed_retired_releases(self):
        for other in ("r4c", "r8b"):
            variable = f"AETHERFALL_{other.upper().replace('-', '_')}_CITY_DIR"
            city = Path(os.environ.get(variable,
                                       data_home() / f"release-2c4e6706-{other}/city"))
            with self.subTest(other=other):
                if not (city / release.SUMS).is_file():
                    self.skipTest(f"{other} not installed: {city}")
                with self.assertRaisesRegex(ValueError, "missing water/fall"):
                    release.check_rc09(city, version=release.INSTALLED)


if __name__ == "__main__":
    unittest.main()

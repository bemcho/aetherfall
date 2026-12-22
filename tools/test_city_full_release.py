"""Portable full-size inventory with tiny synthetic GLBs and local test pins."""

import hashlib
import io
import itertools
import json
import os
from pathlib import Path
import struct
import tempfile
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
                release.rc_model(raw, row, "detail", set())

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
R4C_EXCLUSIONS = [*release.EXCLUSIONS, "detail/rc-67-lower-workshop-plume",
                  "detail/rc-73-upper-workshop-plume"]


def positioned(extent, maps=(), embedded=None, mime="image/png", vertices=None,
               accessor_max=None, triangles=1, external_mime=None, materials=None):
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
    doc = {
        "asset": {"version": "2.0"},
        "nodes": [{"mesh": 0}],
        "buffers": [{"byteLength": len(blob)}],
        "bufferViews": views,
        "images": images,
        "textures": [{"source": i} for i in range(len(images))],
        "materials": materials or [{"normalTexture": {"index": i}} for i in range(len(images))],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "type": "VEC3", "count": len(vertices),
             "min": [0, 0, 0], "max": accessor_max or [extent] * 3},
            {"count": 3 * triangles},
        ],
    }
    raw = json.dumps(doc).encode()
    raw += b" " * (-len(raw) % 4)
    blob += b"\0" * (-len(blob) % 4)
    header = struct.pack("<4sIII4s", b"glTF", 2, 28 + len(raw) + len(blob), len(raw), b"JSON")
    return header + raw + struct.pack("<I4s", len(blob), b"BIN\0") + blob


def roof_row(part, translation, extent=1, foot=None, alt=None):
    low = [2 * translation[0], 2 * translation[2]]
    high = [2 * (translation[0] + extent), 2 * (translation[2] + extent)]
    foot = 1600 + translation[1] if foot is None else foot
    alt = 1600 + translation[1] + extent if alt is None else alt
    return (f"        (place: None, footprint: (min: ({low[0]}, {low[1]}), max: ({high[0]}, "
            f"{high[1]})), foot_alt_m: {foot:.2f}, alt_m: {alt:.2f}), // {part}")


STEAM_PARTS = ("rc-67-lower-workshop-plume", "rc-73-upper-workshop-plume")


class SyntheticCity(unittest.TestCase):
    """Builds a complete synthetic release in the shape of R4c."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()

    def build(self, *, rc04=None, registered_rc04=None, maps_bytes=PNG, first=None, roofs=None,
              exclusions=None, sums=None, map_payloads=None, models=None):
        """Writes the city and returns its Version, pinned on its own bytes. `rc04` is the detail
        file on disk (the measured PNG by default); the register names `registered_rc04`, which
        defaults to those same bytes. `map_payloads` names the 37 shared maps and their bytes, and
        `models` replaces part files by path."""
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

        payloads = map_payloads or {f"map-{i}.png": maps_bytes + f"map-{i}.png".encode()
                                    for i in range(37)}
        maps = {key: dict(put("modules/maps/" + key, raw), file="maps/" + key)
                for key, raw in payloads.items()}
        put(release.MAPS, maps)
        ids = ["rc-70-quays", "island", "rc-04-reservoir-towers",
               *(f"part-{i}" for i in range(186)), *STEAM_PARTS]
        rows, distance = [], {}
        measured = rc04 if rc04 is not None else positioned(1, embedded=PNG)
        registered = registered_rc04 if registered_rc04 is not None else measured
        for i, key in enumerate(ids):
            translation = [i, 1, -i]
            row = {"id": key, "translation": translation,
                   "bounds": {"min": translation, "max": [v + 1 for v in translation]}}
            for tier, extent in (("detail", 1), ("distance", 2)):
                name = f"modules/{tier}/{key}.glb"
                if i == 0:
                    raw = (first or {}).get(tier) or positioned(extent, maps, embedded=PNG)
                elif name == RC04:
                    raw = measured
                else:
                    raw = (models or {}).get(name) or positioned(extent)
                record = put(name, raw)
                if name == RC04:
                    record = {"sha256": digest(registered), "bytes": len(registered)}
                row[tier] = dict(record, file="../" + name, triangles=1)
            distance[key] = {"min": translation, "max": [v + 2 for v in translation]}
            rows.append(row)
        flow = put(release.FLOW, positioned(1, triangles=134984))
        # The shared water policy reads the flow pin of the f09a4544 table, as the real R4c does.
        self.enterContext(patch.dict(release.PINS, {release.FLOW: flow["sha256"]}))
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
            "exclude_collision_navigation_and_picking": exclusions or R4C_EXCLUSIONS,
            "quays_excluded_material_indices": list(range(9, 17)),
            "quays_candidate_floor_material_indices": [8],
        }
        register = put(release.RC_REGISTER, {
            "parts": rows, "placement_sha256": placement["sha256"],
            "maps_sha256": pins[release.MAPS], "water_sha256": water["sha256"],
            "retired": release.RETIRED, "collision": collision})
        readme = put(release.RC_README, b"r4c")
        if roofs is None:
            roofs = [roof_row("part-5", rows[8]["translation"]),
                     roof_row("west-arcade-slab", [-31, 7, 70], extent=15)]
        table = put(release.TABLE, ("(\n    table: (\n        deck: (size_m: (1200, 800), "
                                    "top_alt_m: 1600, thickness_m: 40),\n    ),\n"
                                    "    roofs: [\n" + "\n".join(roofs) + "\n    ],\n)\n")
                    .encode())
        put(release.SUMS, release.checksum_bytes(dict(pins)))
        return release.R4C._replace(
            pins={k: pins[k] for k in (release.PLACEMENT, release.FLOW, release.MAPS,
                                       release.WATER, release.CHECKPOINTS, "heights.bin")},
            register=register["sha256"], register_size=register["bytes"],
            readme=readme["sha256"], table=table["sha256"],
            distance_bounds=digest(json.dumps(distance, sort_keys=True).encode()),
            canal={"island": rows[1]["detail"]["sha256"],
                   "rc-70-quays": rows[0]["detail"]["sha256"]},
            exclusions=exclusions or R4C_EXCLUSIONS, sums=sums or pins[release.SUMS])

    def refuse(self, reason, version=None):
        version = version or self.build()
        with self.assertRaisesRegex(ValueError, reason):
            release.check_rc09(self.city, version=version)


class R4cRelease(SyntheticCity):
    """A complete synthetic R4c: the pinned register names rc-04's measured PNG detail by its own
    bytes, with no replacement, and every image of both tiers is a PNG by MIME and bytes."""

    def test_the_measured_png_passes_by_its_own_register_entry(self):
        version = self.build()
        self.assertEqual(release.check_rc09(self.city, version=version), version.sums)

    def test_the_png_is_refused_where_the_register_names_the_retired_jpeg(self):
        jpeg = positioned(1, embedded=JPEG, mime="image/jpeg")
        self.refuse("mismatch", self.build(registered_rc04=jpeg))

    def test_one_changed_byte_of_the_measured_png_is_refused(self):
        version = self.build()
        path = self.city / RC04
        changed = bytearray(path.read_bytes())
        changed[-1] ^= 0xff
        path.write_bytes(bytes(changed))
        self.refuse("SHA256 mismatch", version)

    def test_a_jpeg_detail_is_refused_even_when_the_register_names_it(self):
        self.refuse("non-PNG image", self.build(rc04=positioned(1, embedded=JPEG,
                                                                mime="image/jpeg")))

    def test_png_mime_over_jpeg_bytes_is_refused(self):
        self.refuse("not a PNG", self.build(rc04=positioned(1, embedded=JPEG)))

    def test_no_replacement_exception_is_left(self):
        self.assertNotIn("replaced", release.Version._fields)
        for name in ("shipped", "R2", "R2_PINS", "R2_REPLACED"):
            with self.subTest(name=name):
                self.assertFalse(hasattr(release, name), name)

    def test_a_distance_tier_jpeg_is_refused(self):
        maps = [f"map-{i}.png" for i in range(37)]
        first = {"distance": positioned(2, maps, embedded=JPEG, mime="image/jpeg")}
        self.refuse("non-PNG image", self.build(first=first))

    def test_a_map_that_is_not_png_bytes_is_refused(self):
        self.refuse("not a PNG", self.build(maps_bytes=JPEG))

    def test_r4c_still_refuses_ktx2(self):
        for reason, change in (
            ("non-PNG image", {"rc04": positioned(1, embedded=ktx2(BC7_COLOUR), mime="image/ktx2")}),
            ("not a PNG", {"maps_bytes": ktx2(BC7_COLOUR)}),
            ("non-PNG image", {"first": {"detail": positioned(
                1, [f"map-{i}.ktx2" for i in range(37)], embedded=PNG)}}),
        ):
            with self.subTest(reason=reason):
                self.refuse(reason, self.build(**change))

    def test_an_external_image_with_another_mime_is_refused(self):
        maps = [f"map-{i}.png" for i in range(37)]
        first = {"detail": positioned(1, maps, embedded=PNG, external_mime="image/jpeg")}
        self.refuse("non-PNG image", self.build(first=first))

    def test_accessor_extrema_the_vertices_do_not_reach_are_refused(self):
        short = [(0, 0, 0), (0.5, 0, 0), (0, 1, 1)]
        self.refuse("POSITION extrema", self.build(
            first={"detail": positioned(1, [f"map-{i}.png" for i in range(37)], embedded=PNG,
                                        vertices=short, accessor_max=[1, 1, 1])}))

    def test_nonfinite_positions_are_refused(self):
        broken = [(0, 0, 0), (1, 0, 0), (0, 1, float("nan")), (0, 1, 1)]
        self.refuse("nonfinite POSITION", self.build(
            first={"detail": positioned(1, [f"map-{i}.png" for i in range(37)], embedded=PNG,
                                        vertices=broken)}))

    def test_flow_positions_are_decoded_too(self):
        version = self.build()
        flow = positioned(1, triangles=134984, vertices=[(0, 0, 0), (0.5, 0, 0), (0, 1, 1)],
                          accessor_max=[1, 1, 1])
        (self.city / release.FLOW).write_bytes(flow)
        water = json.loads((self.city / release.WATER).read_bytes())
        water["asset"].update(sha256=digest(flow), bytes=len(flow))
        raw = json.dumps(water).encode()
        (self.city / release.WATER).write_bytes(raw)
        self.enterContext(patch.dict(release.PINS, {release.FLOW: digest(flow)}))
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
            roofs=rows, exclusions=[*R4C_EXCLUSIONS, "detail/part-5"]))

    def test_a_table_roof_naming_no_part_is_refused(self):
        self.refuse("table roof names no part nothing-here",
                    self.build(roofs=[roof_row("nothing-here", [8, 1, -8])]))

    def test_an_unparsed_table_roof_is_refused(self):
        self.refuse("unparsed table roof",
                    self.build(roofs=["        (place: None, footprint: oops), // part-5"]))

    def test_the_sums_pin_is_required(self):
        self.refuse("SHA256SUMS pin", self.build(sums="0" * 64))

    def test_the_original_version_refuses_r4c(self):
        self.build()
        with self.assertRaisesRegex(ValueError, "SHA256 mismatch"):
            release.check_rc09(self.city)

    def test_the_r4c_pins_are_fixed(self):
        r4c = release.R4C
        self.assertEqual(r4c.name, "2c4e6706-r4c")
        self.assertEqual(r4c.pins[release.PLACEMENT],
                         "bd52a849b734eb834e257d91e16001b9d53f7e78b58cbd5aa8c68619558f34a0")
        self.assertEqual((r4c.register, r4c.register_size),
                         ("6b7ab0691c753ffe42cfaa6b901d1d343d2e007c5d989161d2573f4f44d385a9",
                          158964))
        self.assertEqual(r4c.sums,
                         "7e13109cc34bcc061067de5f7834a42732a74624793b9e9dcd4a994589ae264e")
        self.assertEqual(list(r4c.exclusions), R4C_EXCLUSIONS)
        self.assertEqual((r4c.model_audit, r4c.map_audit, r4c.table_audit),
                         (release.png_model, release.png_bytes, release.roofs_on_placement))

    def test_r4c_keeps_the_table_heights_water_maps_canal_details_and_bounds_of_r4a(self):
        r4c = release.R4C
        self.assertEqual(
            {name: sha256 for name, sha256 in r4c.pins.items() if name != release.PLACEMENT}, {
                release.FLOW: "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58",
                release.MAPS: "83e272ce5b7ff0d62f6ec822fc63ce9b3f0e8af284eb110c19ecdb3d7e7ec2a8",
                release.WATER: "805dae3866d6a748ec447b0644b31e123fc0cb992629a3ce9d11e808cbac3b28",
                release.CHECKPOINTS:
                    "faa31ef85e7d35c555db093b0fb4a30eed088ae02ef82cbdd9dda7f19d3d32e4",
                "heights.bin": "fb6d055cd8e64945fa4adea05795f1af537df6482478ff75cd94be83b814edd4",
            })
        self.assertEqual(r4c.table, release.RC_TABLE)
        self.assertEqual(r4c.readme, release.RC_README_PIN)
        self.assertEqual(r4c.distance_bounds,
                         "2a2956c3f0c1e9f54b1bcb7703a697e39a4900ee43e53705e84b68c2741df2e2")
        self.assertEqual(dict(r4c.canal), {
            "island": "79684b32f19005c88ad8b1967f0a8158d75ab874b8cccd6ccf3c1d3d4d254317",
            "rc-70-quays": "c4c79319280cfe76cbfd2704925dd5dd9948924304000f26a8b627add03bde47",
        })

    def test_r4c_is_distinct_from_the_original_and_the_retired_r2_r4_and_r4a(self):
        r4c = release.R4C
        original = release.original()
        self.assertEqual(original.name, "2c4e6706")
        self.assertEqual(original.pins[release.PLACEMENT], release.RC09[release.PLACEMENT])
        self.assertEqual(original.sums, None)
        for field in ("register", "distance_bounds", "canal"):
            with self.subTest(field=field):
                self.assertNotEqual(getattr(original, field), getattr(r4c, field))
        self.assertNotEqual(original.pins[release.PLACEMENT], r4c.pins[release.PLACEMENT])
        self.assertNotEqual(original.pins["heights.bin"], r4c.pins["heights.bin"])
        retired_r2 = {"d94c2d6d8122a3856f77864c15296123ebcee3789df27d92d7aa1ead1e62ead5",
                      "e702c2acafbfec8368ba5779d6fbba8eafdf8fdefd424f1c560d8a69b61547c4",
                      "ff129580b7af35000ccf443c80b147217485c8c181c2b22d359df86f076b1ff1",
                      "88b13167047d641c70f1739f6eb51d36b8df31d1b720376e8b2e14b682f2e599",
                      "bed8ad16bdb55d2b501de1d4db4c425194a23e99ac53c4e13db1e18dac67407e"}
        retired_r4 = {"39cf52c1ecdbd0d7b6d302bce959a3c22710d571a8360dfa07a2d647bb8d03ba",
                      "bb2f567534c048076c867306490b11d9e34035496da32827a89adecd7515b3e5",
                      "755cf7dad051e972310c031819792a538c34e48f5fdbd619b58e24f617106763"}
        retired_r4a = {"570332a2bf35a6977ebafda80e20bffe6d781b092a0ddc552bee1c390c4945e8",
                       "5e4d2d2d42659350adda73b30cdd13985fb5cb11d9e69e7e1eeefb871fd4bd89",
                       "925f18b33f6409db710ca9e1e1d05d08fd6c21a8c0451c5d3a8e213d33bf766a"}
        self.assertFalse((retired_r2 | retired_r4 | retired_r4a)
                         & {*r4c.pins.values(), r4c.register, r4c.sums, r4c.distance_bounds})
        for name in ("R4", "R4_PINS", "R4_CANAL", "R4_EXCLUSIONS",
                     "R4A", "R4A_PINS", "R4A_CANAL", "R4A_EXCLUSIONS"):
            with self.subTest(name=name):
                self.assertFalse(hasattr(release, name), name)

    def test_the_command_line_names_the_r4c_version_and_no_longer_r2_r4_or_r4a(self):
        with patch.object(release, "check_rc09", return_value="ab" * 32) as check, \
                patch("sys.argv", ["check", "city", "--version", "2c4e6706-r4c"]), \
                patch("sys.stdout", io.StringIO()) as out:
            self.assertEqual(release.main(), 0)
        check.assert_called_once_with(Path("city"), version=release.R4C)
        self.assertIn("2c4e6706-r4c", out.getvalue())
        self.assertIn("PNG", out.getvalue())
        self.assertNotIn("replacement", out.getvalue())
        with patch("sys.argv", ["check", "city", "--version", "2c4e6706-r4c",
                                "--require-stair-access"]), \
                patch("sys.stderr", io.StringIO()):
            self.assertEqual(release.main(), 1)
        for retired in ("2c4e6706-r2", "2c4e6706-r4", "2c4e6706-r4a"):
            with self.subTest(retired=retired), \
                    patch("sys.argv", ["check", "city", "--version", retired]), \
                    patch("sys.stderr", io.StringIO()), \
                    self.assertRaises(SystemExit) as refused:
                release.main()
            self.assertEqual(refused.exception.code, 2)


KTX2_SIGNATURE = b"\xabKTX 20\xbb\r\n\x1a\n"
BC5_NORMAL, BC7_DATA, BC7_COLOUR, RGBA8 = 141, 145, 146, 37
MAP_SLOTS = (("baseColorTexture", BC7_COLOUR), ("emissiveTexture", BC7_COLOUR),
             ("metallicRoughnessTexture", BC7_DATA), ("occlusionTexture", BC7_DATA),
             ("normalTexture", BC5_NORMAL))


def block_bytes(width, height, level):
    """One mip level's BC blocks: 16 bytes per 4 x 4 texels, rounded up."""
    across, down = ((max(1, side >> level) + 3) // 4 for side in (width, height))
    return 16 * across * down


def ktx2(vk_format, width=8, height=4, *, levels=None, depth=0, layers=0, faces=1, scheme=2):
    """A KTX2 header, level index and one placeholder block per level, smallest level first as
    KTX2 stores them. The index declares each level's uncompressed size. Nothing decompresses
    it."""
    levels = max(width, height).bit_length() if levels is None else levels
    start = 80 + 24 * levels
    header = struct.pack("<12s9I", KTX2_SIGNATURE, vk_format, 1, width, height, depth, layers,
                         faces, levels, scheme)
    index = b"".join(struct.pack("<3Q", start + 16 * (levels - 1 - level), 16,
                                 block_bytes(width, height, level))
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


def compressed_maps():
    return {f"map-{i}.ktx2": ktx2(MAP_SLOTS[i % len(MAP_SLOTS)][1]) for i in range(37)}


def map_materials():
    """Binds each of the 37 maps, in order, in the slot its format suits."""
    return [material(MAP_SLOTS[i % len(MAP_SLOTS)][0], i) for i in range(37)]


def embedded_ktx2(raw, *slots, materials=None):
    """A part whose one embedded image is `raw`, bound to each of `slots`."""
    materials = materials or [material(slot, 0) for slot in slots]
    return positioned(1, embedded=raw, mime="image/ktx2", materials=materials or [{}])


class CompressedRelease(SyntheticCity):
    """A synthetic release with KTX2 maps and images, and the steam images still PNG. No real
    compressed release has a Version yet, so these tests give R4c's the compressed audits."""

    def compressed(self, *, rc04=None, maps=None, models=None, first=None):
        maps = maps or compressed_maps()
        materials = [*map_materials(), material("baseColorTexture", len(maps))]
        steam = {f"modules/{tier}/{part}.glb": positioned(
            extent, embedded=PNG, materials=[material("baseColorTexture", 0)])
            for tier, extent in (("detail", 1), ("distance", 2)) for part in STEAM_PARTS}
        whole = {tier: positioned(extent, maps, embedded=ktx2(BC7_COLOUR), mime="image/ktx2",
                                  materials=materials)
                 for tier, extent in (("detail", 1), ("distance", 2))}
        version = self.build(
            rc04=rc04 or embedded_ktx2(ktx2(BC7_COLOUR), "baseColorTexture", "emissiveTexture"),
            map_payloads=maps, models=steam | (models or {}), first=first or whole)
        return version._replace(model_audit=release.ktx2_model, map_audit=release.ktx2_map)

    def test_a_compressed_release_passes(self):
        version = self.compressed()
        self.assertEqual(release.check_rc09(self.city, version=version), version.sums)

    def test_png_is_allowed_only_in_the_steam_plume_models(self):
        png = positioned(1, embedded=PNG, materials=[material("baseColorTexture", 0)])
        for change in ({"rc04": png}, {"models": {"modules/distance/part-3.glb": positioned(
                2, embedded=PNG, materials=[material("baseColorTexture", 0)])}}):
            with self.subTest(change=list(change)):
                self.refuse("non-KTX2 image", self.compressed(**change))

    def test_a_steam_png_is_allowed_only_in_a_colour_slot(self):
        for slot in ("normalTexture", "metallicRoughnessTexture", "occlusionTexture", None):
            steam = positioned(1, embedded=PNG,
                               materials=[material(slot, 0) if slot else {}])
            with self.subTest(slot=slot):
                self.refuse("PNG outside a colour slot", self.compressed(
                    models={f"modules/detail/{STEAM_PARTS[0]}.glb": steam}))

    def test_a_steam_image_must_be_a_png_by_mime_and_bytes(self):
        for reason, mime in (("not a PNG", "image/png"), ("non-KTX2 image", "image/jpeg")):
            steam = positioned(1, embedded=JPEG, mime=mime,
                               materials=[material("baseColorTexture", 0)])
            with self.subTest(mime=mime):
                self.refuse(reason, self.compressed(
                    models={f"modules/detail/{STEAM_PARTS[0]}.glb": steam}))

    def test_an_image_without_the_ktx2_signature_is_refused(self):
        self.refuse("not a KTX2", self.compressed(rc04=embedded_ktx2(PNG, "baseColorTexture")))
        self.refuse("not a KTX2", self.compressed(maps=compressed_maps() | {"map-0.ktx2": PNG}))

    def test_a_map_not_named_ktx2_is_refused(self):
        maps = compressed_maps()
        maps["map-0.png"] = maps.pop("map-0.ktx2")
        self.refuse("non-KTX2 map", self.compressed(maps=maps))

    def test_a_map_name_of_another_kind_is_refused(self):
        maps = compressed_maps()
        maps["map-0.jpg"] = maps.pop("map-0.ktx2")
        self.refuse("unsafe map", self.compressed(maps=maps))

    def test_an_external_image_with_another_mime_is_refused(self):
        maps = [f"map-{i}.ktx2" for i in range(37)]
        first = {"detail": positioned(1, maps, external_mime="image/png",
                                      materials=map_materials()),
                 "distance": positioned(2, maps, materials=map_materials())}
        self.refuse("non-KTX2 image", self.compressed(first=first))

    def test_more_than_one_2d_image_is_refused(self):
        for change in (dict(layers=2), dict(faces=6), dict(faces=0), dict(depth=1)):
            with self.subTest(change=change):
                self.refuse("not one 2D image", self.compressed(
                    rc04=embedded_ktx2(ktx2(BC7_COLOUR, **change), "baseColorTexture")))

    def test_an_incomplete_or_overlong_mip_chain_is_refused(self):
        for levels in (0, 1, 3, 5):
            with self.subTest(levels=levels):
                self.refuse("mip chain", self.compressed(
                    rc04=embedded_ktx2(ktx2(BC7_COLOUR, levels=levels), "baseColorTexture")))

    def test_anything_but_zstd_supercompression_is_refused(self):
        for scheme in (0, 1, 3):
            with self.subTest(scheme=scheme):
                self.refuse("not zstd", self.compressed(
                    rc04=embedded_ktx2(ktx2(BC7_COLOUR, scheme=scheme), "baseColorTexture")))

    def test_a_level_outside_the_file_is_refused(self):
        whole = ktx2(BC7_COLOUR)
        for case, raw in (("truncated", whole[:-1]),
                          ("inside the index", with_level(whole, offset=80)),
                          ("past the end", with_level(whole, offset=len(whole))),
                          ("too long", with_level(whole, length=len(whole))),
                          ("empty", with_level(whole, length=0))):
            with self.subTest(case=case):
                self.refuse("level range", self.compressed(
                    rc04=embedded_ktx2(raw, "baseColorTexture")))
        self.refuse("level index", self.compressed(
            rc04=embedded_ktx2(whole[:100], "baseColorTexture")))

    def test_a_size_that_is_not_a_multiple_of_4_is_refused(self):
        for width, height in ((6, 4), (8, 6), (2, 4), (4, 1)):
            with self.subTest(width=width, height=height):
                self.refuse("not a multiple of 4", self.compressed(rc04=embedded_ktx2(
                    ktx2(BC7_COLOUR, width, height), "baseColorTexture")))

    def test_each_level_declares_the_bytes_of_its_blocks_rounded_up(self):
        # 12 x 20 shrinks to 6 x 10, 3 x 5, 1 x 2 and 1 x 1 texels.
        sizes = [3 * 5 * 16, 2 * 3 * 16, 1 * 2 * 16, 16, 16]
        raw = ktx2(BC7_COLOUR, 12, 20)
        self.assertEqual([level_entry(raw, level)[2] for level in range(5)], sizes)
        version = self.compressed(rc04=embedded_ktx2(raw, "baseColorTexture"))
        self.assertEqual(release.check_rc09(self.city, version=version), version.sums)

    def test_a_level_of_another_uncompressed_size_is_refused(self):
        whole = ktx2(BC7_COLOUR)
        for case, level, size in (("level 0 too short", 0, 16), ("level 0 empty", 0, 0),
                                  ("level 0 too long", 0, 48), ("last level too short", 3, 8),
                                  ("a middle level too long", 1, 32)):
            with self.subTest(case=case):
                self.refuse("level size", self.compressed(rc04=embedded_ktx2(
                    with_level(whole, level, uncompressed=size), "baseColorTexture")))

    def test_levels_that_share_bytes_are_refused(self):
        whole = ktx2(BC7_COLOUR)
        shared = level_entry(whole, 1)[0]  # Levels 1 to 3 need 16 bytes each.
        for case, raw in (("the same range", with_level(whole, 2, offset=shared)),
                          ("half a range", with_level(whole, 2, offset=shared - 8))):
            with self.subTest(case=case):
                self.refuse("overlapping levels", self.compressed(
                    rc04=embedded_ktx2(raw, "baseColorTexture")))

    def test_each_slot_takes_only_the_format_of_its_role(self):
        for slot, right in MAP_SLOTS:
            for wrong in {BC5_NORMAL, BC7_DATA, BC7_COLOUR} - {right}:
                with self.subTest(slot=slot, wrong=wrong):
                    self.refuse("wrong format", self.compressed(
                        rc04=embedded_ktx2(ktx2(wrong), slot)))

    def test_a_shared_map_in_the_wrong_format_for_its_slot_is_refused(self):
        maps = compressed_maps() | {"map-0.ktx2": ktx2(BC7_DATA)}
        self.refuse("wrong format", self.compressed(maps=maps))

    def test_an_image_no_material_binds_still_needs_a_compressed_format(self):
        version = self.compressed(rc04=embedded_ktx2(ktx2(BC7_DATA)))
        with patch("sys.stderr", io.StringIO()):
            self.assertEqual(release.check_rc09(self.city, version=version), version.sums)
        self.refuse("not BC7 or BC5", self.compressed(rc04=embedded_ktx2(ktx2(RGBA8))))

    def test_a_format_other_than_bc7_or_bc5_is_refused(self):
        self.refuse("not BC7 or BC5", self.compressed(
            rc04=embedded_ktx2(ktx2(RGBA8), "baseColorTexture")))

    def test_an_image_whose_slots_need_different_roles_is_refused(self):
        self.refuse("conflicting roles", self.compressed(
            rc04=embedded_ktx2(ktx2(BC7_COLOUR), "baseColorTexture", "normalTexture")))

    def test_a_slot_of_unknown_role_is_refused(self):
        sheen = {"extensions": {"KHR_materials_sheen": {"sheenColorTexture": {"index": 0}}}}
        self.refuse("unknown texture slot", self.compressed(
            rc04=embedded_ktx2(ktx2(BC7_COLOUR), materials=[sheen])))

    def test_accessor_extrema_are_still_decoded(self):
        maps = [f"map-{i}.ktx2" for i in range(37)]
        short = positioned(1, maps, vertices=[(0, 0, 0), (0.5, 0, 0), (0, 1, 1)],
                           accessor_max=[1, 1, 1], materials=map_materials())
        self.refuse("POSITION extrema", self.compressed(
            first={"detail": short,
                   "distance": positioned(2, maps, materials=map_materials())}))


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


def data_home():
    return Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share")) / "aetherfall"


class InstalledR4c(unittest.TestCase):
    """The sealed R4c on disk, read only. Skipped where it is not installed."""

    @classmethod
    def setUpClass(cls):
        cls.city = Path(os.environ.get("AETHERFALL_R4C_CITY_DIR",
                                       data_home() / "release-2c4e6706-r4c/city"))
        if not (cls.city / release.SUMS).is_file():
            raise unittest.SkipTest(f"R4c not installed: {cls.city}")

    def test_the_installed_r4c_passes_its_own_version_and_not_the_original(self):
        self.assertEqual(release.check_rc09(self.city, version=release.R4C), release.R4C.sums)
        with self.assertRaisesRegex(ValueError, "SHA256 mismatch"):
            release.check_rc09(self.city)

    def test_the_register_names_the_measured_rc04_png_and_never_the_jpeg(self):
        register = json.loads((self.city / release.RC_REGISTER).read_bytes())
        rows = {row["id"]: row for row in register["parts"]}
        detail = rows["rc-04-reservoir-towers"]["detail"]
        self.assertEqual((detail["sha256"], detail["bytes"]),
                         ("22f74bf746be7fc3d6dcd62cc9a3e0e60245eceb720a86b908aaf28e8c679e1b",
                          57279112))
        self.assertNotIn("051f63db88c9375302ec04742aa073c3edb5981dd32b3700a8cf59401e52c1f7",
                         json.dumps(register))
        raw = (self.city / RC04).read_bytes()
        self.assertEqual((digest(raw), len(raw)), (detail["sha256"], detail["bytes"]))
        release.png_model(raw, RC04)

    def test_the_sealed_pins_record_matches_the_version(self):
        """evidence/pins.json, read as data only, names the same bytes as R4c."""
        pins_path = Path(os.environ.get("AETHERFALL_R4C_PINS",
                                        self.city.parent / "evidence/pins.json"))
        if not pins_path.is_file():
            self.skipTest(f"R4c pins record missing: {pins_path}")
        sealed = json.loads(pins_path.read_bytes())
        r4c = release.R4C
        self.assertEqual((sealed["package"], sealed["distance_bounds"]),
                         ("release-2c4e6706-r4c", r4c.distance_bounds))
        expected = {
            release.PLACEMENT: r4c.pins[release.PLACEMENT],
            release.RC_REGISTER: r4c.register,
            "heights.bin": r4c.pins["heights.bin"],
            release.TABLE: r4c.table,
            release.SUMS: r4c.sums,
            release.MAPS: r4c.pins[release.MAPS],
            "modules/detail/island.glb": r4c.canal["island"],
            "modules/detail/rc-70-quays.glb": r4c.canal["rc-70-quays"],
            release.FLOW: r4c.pins[release.FLOW],
        }
        for name, sha256 in expected.items():
            with self.subTest(name=name):
                self.assertEqual(sealed[name]["sha256"], sha256)
                self.assertEqual(sealed[name]["bytes"], (self.city / name).stat().st_size)
        self.assertEqual(sealed[release.RC_REGISTER]["bytes"], r4c.register_size)


class InstalledRetired(unittest.TestCase):
    """The retired R2, R4 and R4a on disk stay distinct pre-switch inputs: R4c refuses them."""

    def test_r4c_refuses_the_installed_r2_r4_and_r4a(self):
        for retired in ("r2", "r4", "r4a"):
            city = Path(os.environ.get(f"AETHERFALL_{retired.upper()}_CITY_DIR",
                                       data_home() / f"release-2c4e6706-{retired}/city"))
            with self.subTest(retired=retired):
                if not (city / release.SUMS).is_file():
                    self.skipTest(f"{retired} not installed: {city}")
                with self.assertRaisesRegex(ValueError, "SHA256 mismatch"):
                    release.check_rc09(city, version=release.R4C)


if __name__ == "__main__":
    unittest.main()

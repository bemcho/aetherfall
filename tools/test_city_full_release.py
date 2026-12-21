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
R2_EXCLUSIONS = [*release.EXCLUSIONS, "detail/rc-67-lower-workshop-plume",
                 "detail/rc-73-upper-workshop-plume"]


def positioned(extent, maps=(), embedded=None, mime="image/png", vertices=None,
               accessor_max=None, triangles=1, external_mime=None):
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
        "materials": [{"normalTexture": {"index": i}} for i in range(len(images))],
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


class R2Release(unittest.TestCase):
    """A complete synthetic R2: the pinned register names rc-04's original JPEG detail, the city
    ships its PNG re-encode, and every image of both tiers is a PNG by MIME and bytes."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()

    def build(self, *, rc04=None, maps_bytes=PNG, first=None, roofs=None, exclusions=None,
              sums=None, replaced=None):
        """Writes the city and returns its Version, pinned on its own bytes."""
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

        maps = {}
        for i in range(37):
            key = f"map-{i}.png"
            maps[key] = dict(put("modules/maps/" + key, maps_bytes + key.encode()),
                             file="maps/" + key)
        put(release.MAPS, maps)
        ids = ["rc-70-quays", "island", "rc-04-reservoir-towers",
               *(f"part-{i}" for i in range(188))]
        rows, distance = [], {}
        original = positioned(1, embedded=JPEG, mime="image/jpeg")
        shipped = rc04 if rc04 is not None else positioned(1, embedded=PNG)
        self.original, self.shipped = original, shipped
        for i, key in enumerate(ids):
            translation = [i, 1, -i]
            row = {"id": key, "translation": translation,
                   "bounds": {"min": translation, "max": [v + 1 for v in translation]}}
            for tier, extent in (("detail", 1), ("distance", 2)):
                name = f"modules/{tier}/{key}.glb"
                if i == 0:
                    raw = (first or {}).get(tier) or positioned(extent, maps, embedded=PNG)
                elif name == RC04:
                    raw = shipped
                else:
                    raw = positioned(extent)
                record = put(name, raw)
                if name == RC04:
                    record = {"sha256": digest(original), "bytes": len(original)}
                row[tier] = dict(record, file="../" + name, triangles=1)
            distance[key] = {"min": translation, "max": [v + 2 for v in translation]}
            rows.append(row)
        flow = put(release.FLOW, positioned(1, triangles=134984))
        # The shared water policy reads the flow pin of the f09a4544 table, as the real R2 does.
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
            "exclude_collision_navigation_and_picking": exclusions or R2_EXCLUSIONS,
            "quays_excluded_material_indices": list(range(9, 17)),
            "quays_candidate_floor_material_indices": [8],
        }
        register = put(release.RC_REGISTER, {
            "parts": rows, "placement_sha256": placement["sha256"],
            "maps_sha256": pins[release.MAPS], "water_sha256": water["sha256"],
            "retired": release.RETIRED, "collision": collision})
        readme = put(release.RC_README, b"r2")
        if roofs is None:
            roofs = [roof_row("part-5", rows[8]["translation"]),
                     roof_row("west-arcade-slab", [-31, 7, 70], extent=15)]
        table = put(release.TABLE, ("(\n    table: (\n        deck: (size_m: (1200, 800), "
                                    "top_alt_m: 1600, thickness_m: 40),\n    ),\n"
                                    "    roofs: [\n" + "\n".join(roofs) + "\n    ],\n)\n")
                    .encode())
        put(release.SUMS, release.checksum_bytes(dict(pins)))
        replaced = replaced if replaced is not None else {
            RC04: ({"sha256": digest(original), "bytes": len(original)},
                   {"sha256": digest(shipped), "bytes": len(shipped)})}
        return release.R2._replace(
            pins={k: pins[k] for k in (release.PLACEMENT, release.FLOW, release.MAPS,
                                       release.WATER, release.CHECKPOINTS, "heights.bin")},
            register=register["sha256"], register_size=register["bytes"],
            readme=readme["sha256"], table=table["sha256"],
            distance_bounds=digest(json.dumps(distance, sort_keys=True).encode()),
            canal={"island": rows[1]["detail"]["sha256"],
                   "rc-70-quays": rows[0]["detail"]["sha256"]},
            exclusions=exclusions or R2_EXCLUSIONS, sums=sums or pins[release.SUMS],
            replaced=replaced)

    def refuse(self, reason, version=None):
        version = version or self.build()
        with self.assertRaisesRegex(ValueError, reason):
            release.check_rc09(self.city, version=version)

    def test_the_pinned_replacement_and_png_images_pass(self):
        version = self.build()
        self.assertEqual(release.check_rc09(self.city, version=version), version.sums)

    def test_the_original_jpeg_file_is_refused(self):
        version = self.build(rc04=positioned(1, embedded=JPEG, mime="image/jpeg"))
        version = version._replace(replaced={RC04: (
            {"sha256": digest(self.original), "bytes": len(self.original)},
            {"sha256": digest(positioned(1, embedded=PNG)),
             "bytes": len(positioned(1, embedded=PNG))})})
        self.refuse("mismatch", version)

    def test_a_register_naming_other_than_the_replaced_original_is_refused(self):
        version = self.build()
        original, shipped = version.replaced[RC04]
        for field, value in (("sha256", digest(self.shipped)), ("sha256", "0" * 64),
                             ("bytes", original["bytes"] + 1), ("bytes", str(original["bytes"]))):
            with self.subTest(field=field, value=value):
                mixed = version._replace(replaced={RC04: (dict(original, **{field: value}),
                                                          shipped)})
                self.refuse("mixed replacement", mixed)

    def test_a_replacement_naming_no_part_file_is_refused(self):
        version = self.build()
        for path in ("modules/detail/nothing.glb", release.FLOW, "modules/maps/map-1.png"):
            with self.subTest(path=path):
                self.refuse("replacement names no part file",
                            version._replace(replaced={path: version.replaced[RC04]}))

    def test_without_its_replacement_the_shipped_file_is_refused(self):
        self.refuse("mismatch", self.build()._replace(replaced={}))

    def test_a_jpeg_mime_is_refused_even_with_every_pin_matching(self):
        self.refuse("non-PNG image", self.build(rc04=positioned(1, embedded=JPEG,
                                                                mime="image/jpeg")))

    def test_png_mime_over_jpeg_bytes_is_refused(self):
        self.refuse("not a PNG", self.build(rc04=positioned(1, embedded=JPEG)))

    def test_a_distance_tier_jpeg_is_refused(self):
        maps = [f"map-{i}.png" for i in range(37)]
        first = {"distance": positioned(2, maps, embedded=JPEG, mime="image/jpeg")}
        self.refuse("non-PNG image", self.build(first=first))

    def test_a_map_that_is_not_png_bytes_is_refused(self):
        self.refuse("not a PNG", self.build(maps_bytes=JPEG))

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
            roofs=rows, exclusions=[*R2_EXCLUSIONS, "detail/part-5"]))

    def test_a_table_roof_naming_no_part_is_refused(self):
        self.refuse("table roof names no part nothing-here",
                    self.build(roofs=[roof_row("nothing-here", [8, 1, -8])]))

    def test_an_unparsed_table_roof_is_refused(self):
        self.refuse("unparsed table roof",
                    self.build(roofs=["        (place: None, footprint: oops), // part-5"]))

    def test_the_sums_pin_is_required(self):
        self.refuse("SHA256SUMS pin", self.build(sums="0" * 64))

    def test_the_original_version_refuses_r2(self):
        self.build()
        with self.assertRaisesRegex(ValueError, "SHA256 mismatch"):
            release.check_rc09(self.city)

    def test_the_r2_pins_are_fixed_and_distinct_from_the_original(self):
        r2 = release.R2
        self.assertEqual(r2.name, "2c4e6706-r2")
        self.assertEqual(dict(r2.pins), {
            release.PLACEMENT: "d94c2d6d8122a3856f77864c15296123ebcee3789df27d92d7aa1ead1e62ead5",
            release.FLOW: "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58",
            release.MAPS: "83e272ce5b7ff0d62f6ec822fc63ce9b3f0e8af284eb110c19ecdb3d7e7ec2a8",
            release.WATER: "805dae3866d6a748ec447b0644b31e123fc0cb992629a3ce9d11e808cbac3b28",
            release.CHECKPOINTS: "faa31ef85e7d35c555db093b0fb4a30eed088ae02ef82cbdd9dda7f19d3d32e4",
            "heights.bin": "ff129580b7af35000ccf443c80b147217485c8c181c2b22d359df86f076b1ff1",
        })
        self.assertEqual((r2.register, r2.register_size),
                         ("e702c2acafbfec8368ba5779d6fbba8eafdf8fdefd424f1c560d8a69b61547c4",
                          158967))
        self.assertEqual(r2.sums,
                         "88b13167047d641c70f1739f6eb51d36b8df31d1b720376e8b2e14b682f2e599")
        self.assertEqual(r2.table, release.RC_TABLE)
        self.assertEqual(r2.readme, release.RC_README_PIN)
        self.assertEqual(r2.distance_bounds,
                         "bed8ad16bdb55d2b501de1d4db4c425194a23e99ac53c4e13db1e18dac67407e")
        self.assertEqual(list(r2.exclusions), R2_EXCLUSIONS)
        self.assertEqual(dict(r2.replaced), {RC04: (
            {"sha256": "051f63db88c9375302ec04742aa073c3edb5981dd32b3700a8cf59401e52c1f7",
             "bytes": 17745516},
            {"sha256": "22f74bf746be7fc3d6dcd62cc9a3e0e60245eceb720a86b908aaf28e8c679e1b",
             "bytes": 57279112})})
        original = release.original()
        self.assertEqual(original.name, "2c4e6706")
        self.assertEqual(original.pins[release.PLACEMENT], release.RC09[release.PLACEMENT])
        self.assertNotEqual(original.pins[release.PLACEMENT], r2.pins[release.PLACEMENT])
        self.assertNotEqual(original.register, r2.register)
        self.assertNotEqual(original.distance_bounds, r2.distance_bounds)
        self.assertEqual((dict(original.replaced), original.sums), ({}, None))

    def test_the_command_line_names_the_r2_version(self):
        with patch.object(release, "check_rc09", return_value="ab" * 32) as check, \
                patch("sys.argv", ["check", "city", "--version", "2c4e6706-r2"]), \
                patch("sys.stdout", io.StringIO()) as out:
            self.assertEqual(release.main(), 0)
        check.assert_called_once_with(Path("city"), version=release.R2)
        self.assertIn("2c4e6706-r2", out.getvalue())
        self.assertIn("PNG", out.getvalue())
        with patch("sys.argv", ["check", "city", "--version", "2c4e6706-r2",
                                "--require-stair-access"]), \
                patch("sys.stderr", io.StringIO()):
            self.assertEqual(release.main(), 1)


class InstalledR2(unittest.TestCase):
    """The accepted R2 on disk, read only. Skipped where it is not installed."""

    def test_the_installed_r2_passes_its_own_version(self):
        city = Path(os.environ.get(
            "AETHERFALL_R2_CITY_DIR",
            Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))
            / "aetherfall/release-2c4e6706-r2/city"))
        if not (city / release.SUMS).is_file():
            self.skipTest(f"R2 not installed: {city}")
        self.assertEqual(release.check_rc09(city, version=release.R2), release.R2.sums)
        with self.assertRaisesRegex(ValueError, "SHA256 mismatch"):
            release.check_rc09(city)


if __name__ == "__main__":
    unittest.main()

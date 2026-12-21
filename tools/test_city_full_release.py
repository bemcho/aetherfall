"""Portable full-size inventory with tiny synthetic GLBs and local test pins."""

import hashlib
import io
import json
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


if __name__ == "__main__":
    unittest.main()

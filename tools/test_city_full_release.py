"""Portable full-size inventory with tiny synthetic GLBs and local test pins."""

import hashlib
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

import check_city_full_release as release


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def model(images, extent=1, transform=False):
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
        "accessors": [{"min": [0] * 3, "max": [extent] * 3}, {"count": 3}],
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

    def seal(self):
        water = write(self.city, release.WATER, self.water)
        self.review["water"] = [self.flow, water, write(self.city, release.CHECKPOINTS, {})]
        self.register["water_sha256"] = water["sha256"]
        placement = self.pin(release.PLACEMENT, {"parts": self.register["parts"]})
        self.register["placement_sha256"] = placement["sha256"]
        self.review["placement"] = placement
        self.review["register"] = self.pin(release.REGISTER, self.register)
        tree = self.pin(release.TREE, {"placement": "older"})
        grid = self.pin(release.GRID, b"00")
        crossing = self.pin(release.CROSSING, {
            "placement_sha256": placement["sha256"], "street_tree": tree["sha256"],
            "grid": {"file": "bank-cells.i16le", "sha256": grid["sha256"],
                     "rows": 1, "columns": 1},
        })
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

    def test_complete_distinct_tier_bounds(self):
        self.seal()
        self.assertEqual(len(self.lines), 429)
        release.check(self.city)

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

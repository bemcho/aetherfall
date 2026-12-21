"""Offline roof comparisons with synthetic manifests and a single triangle."""

import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

import city_layout_roof_delta as delta
from city_layout_roof_delta import layout, release


def mesh():
    binary = struct.pack("<9f3Hxx", 0, 0, 0, 1, 2, 0, 1, 0, 1, 0, 1, 2)
    model = {
        "bufferViews": [{}, {"byteOffset": 36}],
        "accessors": [
            dict(bufferView=0, type="VEC3", componentType=5126, count=3),
            dict(bufferView=1, type="SCALAR", componentType=5123, count=3),
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
    }
    chunk = json.dumps(model).encode()
    chunk += b" " * (-len(chunk) % 4)
    header = struct.pack("<4sIII4s", b"glTF", 2, 28+len(chunk)+len(binary), len(chunk), b"JSON")
    return header + chunk + struct.pack("<I4s", len(binary), b"BIN\0") + binary


class RoofDeltaTests(unittest.TestCase):
    def test_exact_ids_order_owner_and_rounding(self):
        def part(top):
            return dict(bounds={"min": [-1.01, -.125, 1.49], "max": [.51, top, 2.01]})

        ids = ["z", "a", "missing", "gone", "noise"]
        owners = {"missing": "Vault", "a": "Cradle"}
        old = dict.fromkeys(ids, part(2.879))
        new = {"a": part(2.881), "noise": part(2.878), "missing-2": part(2.879),
               "z": part(2.5)}
        result = delta.compare_boxes(ids, owners, old, new)
        self.assertEqual(result, delta.compare_boxes(ids, owners, old, dict(reversed(new.items()))))
        self.assertEqual([r["id"] for r in result["unowned"]], ["z", "gone"])
        changed, missing = result["owned"]
        self.assertEqual(changed["owner"], "Cradle")
        self.assertEqual(changed["baseline"], (-3, 2, 2, 5, 159987, 160288))
        self.assertEqual(changed["candidate"][-1], 160289)
        self.assertEqual(missing["id"], "missing")
        self.assertIsNone(missing["candidate"])
        self.assertEqual(result["unowned"][1]["status"], "unresolved")

    def test_footprint_join_and_coverage(self):
        def tile(x, y):
            return layout.Roof(delta.HOUSE, "WeighHouse", (x, 0), (x+1, 1), y, y+1)

        old = [tile(0, 0), tile(1, 1), tile(2, 2)]
        new = [tile(2, 1), tile(0, 0), tile(3, 3)]
        result = delta.compare_tiles(old, new)
        self.assertEqual(result, delta.compare_tiles(old[::-1], new[::-1]))
        self.assertEqual(result["lost"], [delta.box(old[1])])
        self.assertEqual(result["added"], [delta.box(new[2])])
        self.assertEqual(result["matched"], 2)
        for key in ("foot_delta_cm", "top_delta_cm"):
            self.assertEqual(result[key], {-100: 1, 0: 1})
        with self.assertRaisesRegex(ValueError, "duplicate"):
            delta.compare_tiles(old, new * 2)


class ManifestTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.city = Path(tmp.name)
        raw = mesh()
        self.house = dict(id=delta.HOUSE, translation=[2, 3, -1],
                          bounds={"min": [2, 3, -1], "max": [3, 5, 0]},
                          detail=dict(file="../" + delta.MESH, bytes=len(raw),
                                      triangles=1, sha256=layout.digest(raw)))
        self.other = dict(self.house, id="other")
        self.mesh = self.city / delta.MESH
        self.mesh.parent.mkdir(parents=True)
        self.mesh.write_bytes(raw)
        self.enterContext(patch.dict(release.PINS))

    def publish(self, *, rows=None, records=None, link=None):
        def write(name, doc):
            path = self.city / name
            path.parent.mkdir(exist_ok=True)
            data = json.dumps(doc).encode()
            path.write_bytes(data)
            release.PINS[name] = layout.digest(data)

        write(release.PLACEMENT, dict(parts=rows or [self.house, self.other]))
        write(release.REGISTER, dict(parts=records or [self.other, self.house],
                                     placement_sha256=link or release.PINS[release.PLACEMENT]))

    def load(self):
        return delta.load(self.city, candidate=True)

    def test_reordered_manifests_and_translation(self):
        self.publish()
        parts, tiles = self.load()
        self.assertEqual([delta.box(t) for t in tiles], [(-12, -4, 8, 12, 160300, 160500)])
        self.publish(rows=[self.other, self.house], records=[self.house, self.other])
        self.assertEqual(self.load(), (parts, tiles))

    def test_duplicate_keys_and_ids(self):
        with self.assertRaisesRegex(ValueError, "duplicate"):
            release.decode(b'{"parts":[],"parts":[]}')
        for field in ("rows", "records"):
            self.publish(**{field: [self.house, self.house]})
            with self.assertRaisesRegex(ValueError, "duplicate"):
                self.load()

    def test_stale_pins_and_links(self):
        self.publish(link="stale")
        with self.assertRaisesRegex(ValueError, "register"):
            self.load()
        for name in (release.REGISTER, release.PLACEMENT, delta.MESH):
            self.publish()
            path = self.city / name
            data = path.read_bytes()
            path.write_bytes(b"!" + data[1:])
            with self.assertRaisesRegex(ValueError, "SHA256"):
                self.load()

    def test_bad_vectors_bounds_and_translation(self):
        for value in ([True, 3, -1], [2, float("inf"), -1], [2], [2, 4, -1]):
            self.house["translation"] = value
            self.publish()
            with self.assertRaises(ValueError):
                self.load()
        self.house["translation"] = [2, 3, -1]
        self.house["bounds"]["max"][0] = 1
        self.publish()
        with self.assertRaisesRegex(ValueError, "inverted"):
            self.load()


if __name__ == "__main__":
    unittest.main()

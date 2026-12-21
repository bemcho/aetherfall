"""Small in-memory GLBs, independent of the installed release."""
import json
import struct
import unittest

from check_city_buildings import geometry, indexed, reconcile


def triangle(indices=(0, 1, 2), height=1.0, **changes):
    binary = struct.pack("<9f3H2x", 0, 0, 0, 1, 0, 0, 2, height, 0, *indices)
    primitive = {"attributes": {"POSITION": 0}, "indices": 1, "material": 0}
    doc = dict(scene=0, scenes=[{"nodes": [0]}], nodes=[{"mesh": 0}],
               meshes=[{"primitives": [primitive]}], materials=[{}],
               buffers=[{"byteLength": len(binary)}],
               bufferViews=[{"buffer": 0, "byteLength": 36},
                            {"buffer": 0, "byteOffset": 36, "byteLength": 6}],
               accessors=[{"bufferView": 0, "count": 3, "componentType": 5126, "type": "VEC3"},
                          {"bufferView": 1, "count": 3, "componentType": 5123, "type": "SCALAR"}])
    doc.update(changes)
    data = json.dumps(doc).encode()
    data += b" " * (-len(data) % 4)
    header = struct.pack("<4sIII4s", b"glTF", 2, 28 + len(data) + len(binary), len(data), b"JSON")
    return header + data + struct.pack("<I4s", len(binary), b"BIN\0") + binary


class BuildingAudit(unittest.TestCase):
    def setUp(self):
        self.part = dict(id="hall", translation=[3, 5, -2], category="Buildings", sources=[],
                         origin="Local construction",
                         bounds={"min": [3, 5, -2], "max": [5, 6, -2]},
                         detail=dict(file="../modules/detail/hall.glb", primitives=1, triangles=1))

    def test_world_bounds_from_indices(self):
        self.assertEqual(geometry(triangle(), self.part, "detail"), (1, 1, 0))
        self.part["translation"][0] += 1
        with self.assertRaisesRegex(ValueError, "bounds"):
            geometry(triangle(), self.part, "detail")

    def test_invalid_or_invisible_mesh(self):
        for changes in (dict(indices=(0, 1, 0)), dict(indices=(0, 1, 3)), dict(height=0),
                        dict(height=float("nan")), dict(scenes=[{"nodes": []}]),
                        dict(nodes=[{"mesh": 0, "scale": [0, 0, 0]}]),
                        dict(materials=[]), dict(materials=[{"alphaMode": "BLEND"}]),
                        dict(materials=[{"pbrMetallicRoughness": {"baseColorFactor": [1, 1, 1, 0]}}])):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                geometry(triangle(**changes), self.part, "detail")

    def test_register_and_map(self):
        p = self.part
        row = dict(id="hall", status="retained", east_m="3", up_m="5", south_m="-2", detail_triangles="1",
                   detail_glb="candidate/modules/detail/hall.glb")
        self.assertEqual(reconcile(p, p, row, "detail"), "modules/detail/hall.glb")
        for change in (dict(status="fitted"), dict(id="other"), dict(up_m="4"), dict(detail_glb="../hall.glb"),
                       dict(detail_triangles="2")):
            with self.assertRaises(ValueError):
                reconcile(p, p, row | change, "detail")
        with self.assertRaises(ValueError):
            reconcile(p, p | {"detail": dict(p["detail"], file="other")}, row, "detail")
        with self.assertRaises(ValueError):
            indexed([p, p], 2)

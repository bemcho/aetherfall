"""Synthetic coverage without private release files."""

import json
import struct
import unittest

import numpy as np

import city_layout_baseline as layout


class LayoutTests(unittest.TestCase):
    def setUp(self):
        self.part = {
            "bounds": {"min": [-1.01, -0.125, 1.49], "max": [0.51, 2.879, 2.01]},
            "translation": [10, 0, 5],
        }
        self.parts = {"b": self.part, "a": self.part}

    def test_explicit_order_and_ownership(self):
        roofs = layout.unsplit(["a", "b"], self.parts, {"b": "Vault"})
        self.assertEqual([(r.source, r.owner) for r in roofs], [("a", None), ("b", "Vault")])

    def test_missing_and_duplicate_sources(self):
        for ids in (["a", "absent"], ["a", "a"], ["weigh-house"]):
            with self.subTest(ids=ids), self.assertRaises(ValueError):
                layout.unsplit(ids, self.parts, {})
        with self.assertRaisesRegex(ValueError, "duplicate"):
            layout.unique_index([{"id": "a"}, {"id": "a"}], "id")

    def test_outward_rounding_without_second_translation(self):
        roof, = layout.unsplit(["b"], self.parts, {})
        self.assertEqual((roof.low, roof.high), ((-3, 2), (2, 5)))
        self.assertIn("foot_alt_m: 1599.87, alt_m: 1602.88", layout.roof_line(roof))

    def test_place_rounds_foot_before_ceiling(self):
        place = dict(name="Vault", source="a", centre_m=[0, 0], size_m=[3, 4])
        line = layout.place_line(place, self.parts, None)
        self.assertIn("size_m: (3, 4, 3), foot_cm: -12", line)

    def test_plot_uses_signed_grid_sample(self):
        place = dict(name="Plot(0)", source=None, centre_m=[-490, -379], size_m=[3, 4])
        grid = np.zeros((2, 3), dtype="<i2")
        grid[1, 2] = -47
        self.assertIn("foot_cm: -47", layout.place_line(place, {}, grid))
        grid[1, 2] = -32768
        with self.assertRaisesRegex(ValueError, "missing"):
            layout.place_line(place, {}, grid)

    def test_indexed_detail_translation(self):
        # The unreferenced fourth vertex must not contribute to bounds.
        binary = struct.pack("<12f3Hxx", 0, 0, 0, 1, 2, 0, 1, 0, 1, 99, 99, 99, 2, 0, 1)
        model = {
            "bufferViews": [{}, {"byteOffset": 48}],
            "accessors": [
                dict(bufferView=0, type="VEC3", componentType=5126, count=4),
                dict(bufferView=1, type="SCALAR", componentType=5123, count=3),
            ],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        }
        chunk = json.dumps(model).encode()
        chunk += b" " * (-len(chunk) % 4)
        header = struct.pack("<4sIII4s", b"glTF", 2, 28+len(chunk)+len(binary), len(chunk), b"JSON")
        glb = header + chunk + struct.pack("<I4s", len(binary), b"BIN\0") + binary
        part = dict(translation=[2, 3, -1], bounds={"min": [2, 3, -1], "max": [3, 5, 0]})
        np.testing.assert_array_equal(layout.detail_triangles(glb, part),
                                      [[[3, 3, 0], [2, 3, -1], [3, 5, -1]]])

    def test_inclusive_aabb_order_global_foot_and_clipping(self):
        triangles = np.array([
            [[-90, -5, -220], [-86, 1, -220], [-90, 2, -212]],
            [[113.75, 4, 7], [114, 9, 7], [114, 3, 8]],
        ])
        roofs = list(layout.tiles(triangles))
        self.assertEqual([r.low for r in roofs], [
            (-192, -444), (-192, -424), (-172, -444), (-172, -424), (208, -4)])
        self.assertEqual(roofs[-1].high, (227, 12))
        self.assertEqual([r.top for r in roofs], [2, 2, 2, 2, 9])
        self.assertTrue(all(r.bottom == -5 for r in roofs))

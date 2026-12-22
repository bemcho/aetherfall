"""The cloud sea's maps: baked again byte for byte, clear round the city, and never steeper than the shader's hops
through them allow."""
import json
from pathlib import Path
import struct
import tempfile
import unittest

import numpy as np

import bake_cloud_sea as bake

FULL_HALF, FULL_BYTE = "<f2", np.uint8
CLEAR_M = 2860.0  # no tower stands nearer to the island's middle


def levels_of(name, kind):
    """Every mip of a baked file, the largest first."""
    data = (bake.FOLDER / name).read_bytes()
    width, height, depth = struct.unpack("<3I", data[20:32])
    count = struct.unpack("<I", data[40:44])[0]
    levels = []
    for level in range(count):
        offset, length, _ = struct.unpack("<3Q", data[80 + 24 * level:104 + 24 * level])
        shape = [max(side >> level, 1) for side in (depth, height, width) if side]
        levels.append(np.frombuffer(data[offset:offset + length], kind).reshape(*shape, 4).astype(np.float64))
    return levels


def steepest(field, texel, wraps):
    """The largest difference of two neighbours, straight and diagonal, per metre."""
    worst = 0.0
    for down, right in ((0, 1), (1, 0), (1, 1), (1, -1)):
        gap = np.abs(np.roll(field, (down, right), (0, 1)) - field)
        if not wraps:
            gap = gap[1:-1, 1:-1]
        worst = max(worst, gap.max() / (texel * np.hypot(down, right)))
    return worst


def glb(corners, triangles):
    """A GLB file with one mesh."""
    points = np.asarray(corners, "<f4").tobytes()
    order = np.asarray(triangles, "<u4").tobytes()
    document = json.dumps({
        "scenes": [{"nodes": [0]}],
        "nodes": [{"translation": [0, 0, 0], "children": [1]}, {"mesh": 0, "scale": [2, 1, 2]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": len(corners), "type": "VEC3"},
                      {"bufferView": 1, "componentType": 5125, "count": 3 * len(triangles), "type": "SCALAR"}],
        "bufferViews": [{"buffer": 0, "byteLength": len(points)},
                        {"buffer": 0, "byteOffset": len(points), "byteLength": len(order)}],
    }).encode()
    document += b" " * (-len(document) % 4)
    chunks = (struct.pack("<II", len(document), 0x4E4F534A) + document
              + struct.pack("<II", len(points + order), 0x004E4942) + points + order)
    return struct.pack("<4sII", b"glTF", 2, 12 + len(chunks)) + chunks


class CloudMapsTest(unittest.TestCase):
    def test_the_maps_bake_again_byte_for_byte(self):
        for name, data in bake.bake_clouds().items():
            with self.subTest(name=name):
                self.assertTrue((bake.FOLDER / name).read_bytes() == data, f"{name} differs from its bake")

    def test_every_map_has_its_mips_down_to_one_texel(self):
        for name, kind, side in (("heads.ktx2", FULL_BYTE, 128), ("cloud_map.ktx2", FULL_HALF, 1024),
                                 ("tops.ktx2", FULL_HALF, 1024), ("deck.ktx2", FULL_HALF, 1024),
                                 ("extra.ktx2", FULL_BYTE, 1024)):
            levels = levels_of(name, kind)
            with self.subTest(name=name):
                self.assertEqual([level.shape[0] for level in levels], [side >> k for k in range(side.bit_length())])
                np.testing.assert_allclose(levels[-1].reshape(4), levels[0].reshape(-1, 4).mean(axis=0), atol=1.0)

    def test_no_tower_stands_near_the_city_in_any_storm(self):
        for level, tops in enumerate(levels_of("tops.ktx2", FULL_HALF)[:2]):
            texel = 2 * bake.RING_HALF_M / tops.shape[0]
            span = (np.arange(tops.shape[0]) + 0.5) * texel - bake.RING_HALF_M
            nearest = np.hypot(span, span[:, None])[tops.max(axis=-1) > 0].min()
            with self.subTest(mip=level):
                self.assertGreater(nearest, CLEAR_M)

    def test_the_seas_tops_keep_their_slope_limit(self):
        # What stands under a metre counts as a gap, so a cloud's foot is a step of two metres at most. The hops
        # keep sixteen metres of room for the heads, and that covers it.
        tops = np.maximum(levels_of("cloud_map.ktx2", FULL_HALF)[0][..., 0], 2.0)
        # Half floats hold these heights to a quarter of a metre, which two neighbours can miss both ways.
        self.assertLess(steepest(tops, bake.FIELD_TEXEL_M, wraps=True), bake.FIELD_STEEPEST + 0.25 / bake.FIELD_TEXEL_M)

    def test_the_towers_keep_their_slope_limit(self):
        tops = np.maximum(levels_of("tops.ktx2", FULL_HALF)[0], 0.0)
        for storm in range(4):
            with self.subTest(storm=bake.STORM_KEYS[storm]):
                self.assertLess(steepest(tops[..., storm], bake.RING_TEXEL_M, wraps=False),
                                bake.TOWER_STEEPEST + 1.0 / bake.RING_TEXEL_M)

    def test_the_upper_clouds_cover_keeps_its_slope_limit(self):
        deck = levels_of("deck.ktx2", FULL_HALF)[0]
        for storm in range(4):
            with self.subTest(storm=bake.STORM_KEYS[storm]):
                self.assertLess(steepest(deck[..., storm], bake.RING_TEXEL_M, wraps=False),
                                bake.DECK_STEEPEST + 0.001 / bake.RING_TEXEL_M)


class OutlineTest(unittest.TestCase):
    def test_a_slab_gives_its_own_outline_at_the_heights_it_reaches(self):
        with tempfile.TemporaryDirectory() as folder:
            city = Path(folder)
            (city / "release-2c4e6706").mkdir()
            (city / "modules/distance").mkdir(parents=True)
            part = {"id": "slab", "translation": [100.0, -60.0, 0.0]}
            (city / bake.REGISTER).write_text(json.dumps({"parts": [part]}))
            corners = [(x, 10.0, z) for x, z in ((-50, -100), (50, -100), (50, 100), (-50, 100))]
            (city / "modules/distance/slab.glb").write_bytes(glb(corners, [(0, 1, 2), (0, 2, 3)]))
            metres = bake.outline(city)
        self.assertEqual(metres.shape, (1024, 1024, 4))

        def at(east, south):
            return metres[int((south + 2048) / 4), int((east + 2048) / 4)]

        # The slab lies at -50 m: above the plane at -105 and under the one at 2.
        np.testing.assert_allclose(at(100, 0)[:2], (-100, -100), atol=6)
        np.testing.assert_allclose(at(300, 0)[0], 100, atol=6)
        self.assertGreater(at(100, 0)[2], 1000)


if __name__ == "__main__":
    unittest.main()

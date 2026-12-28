"""Small registered cities for the walking tiles."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
from io import StringIO
import json
from pathlib import Path
import struct
import sys
import tempfile
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bake_walk_tiles as baker
from test_walk_water import slab

STONE, WATER = "Houses | Stone", "Pond | Still water"
NO_FLOW = np.zeros((1, 3, 3), "<f4")


def model(faces, material):
    points = np.asarray(faces, "<f4").reshape(-1, 3)
    binary = points.tobytes()
    primitive = dict(attributes=dict(POSITION=0)) | (dict(material=0) if material else {})
    doc = dict(scene=0, scenes=[dict(nodes=[0])], nodes=[dict(mesh=0)], materials=[dict(name=material)],
               meshes=[dict(primitives=[primitive])],
               buffers=[dict(byteLength=len(binary))], bufferViews=[dict(buffer=0, byteLength=len(binary))],
               accessors=[dict(bufferView=0, count=len(points), componentType=5126, type="VEC3")])
    text = json.dumps(doc).encode()
    text += b" " * (-len(text) % 4)
    return (struct.pack("<4sIII4s", b"glTF", 2, 28 + len(text) + len(binary), len(text), b"JSON") + text
            + struct.pack("<I4s", len(binary), b"BIN\0") + binary)


def build_city(root, *parts, flow=NO_FLOW, flow_material=None):
    """A city of (material, faces) parts, and `flow` as its flowing water."""
    city = root / "city"
    folders = {name: city / name for name in ("release-2c4e6706", "threshold", "modules/detail", "water")}
    for folder in folders.values():
        folder.mkdir(parents=True)
    entries = []
    for number, (material, faces) in enumerate(parts):
        raw, name = model(faces, material), f"part-{number}"
        (folders["modules/detail"] / f"{name}.glb").write_bytes(raw)
        entries.append(dict(id=name, translation=[0, 0, 0],
                            detail=dict(file=f"../modules/detail/{name}.glb", bytes=len(raw),
                                        sha256=hashlib.sha256(raw).hexdigest())))
    (folders["water"] / "flow.glb").write_bytes(model(flow, flow_material))
    for file in (folders["threshold"] / "placement.json", folders["release-2c4e6706"] / "parts.json"):
        file.write_text(json.dumps(dict(parts=entries)))
    return city


def wall(east, south, bottom, top):
    """An upright piece that runs from north to south for one unit."""
    a, b, c, d = (east, bottom, south), (east, bottom, south + 1), (east, top, south + 1), (east, top, south)
    return np.array([[a, b, c], [a, c, d]], "<f4")


class Tiles(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def bake(self, *parts, name="tiles", **more):
        self.city = build_city(self.root, *parts, **more)
        self.out = self.root / name
        return baker.bake(self.city, self.out)

    def cell(self, index, east, south):
        entry = next(cell for cell in index["cells"] if (cell["east"], cell["south"]) == (east, south))
        raw = (self.out / entry["file"]).read_bytes()
        self.assertEqual((len(raw), hashlib.sha256(raw).hexdigest()), (entry["bytes"], entry["sha256"]))
        faces = baker.unpacked(raw, bytes.fromhex(index["register_sha256"]), (east, south))
        self.assertEqual(len(faces), entry["triangles"])
        return faces

    def test_a_cell_gives_back_its_triangles(self):
        faces = np.concatenate([slab(-29, -3, -27, -5, 1.25, 7), wall(-20, -20, 1, 9)])
        own = self.cell(self.bake((STONE, faces)), -1, -1)
        key = lambda triangles: sorted(sorted(map(tuple, t)) for t in triangles.astype(float).round(2).tolist())
        self.assertEqual(key(own), key(faces))

    def test_a_wall_beside_the_border_stands_in_both_cells(self):
        near, far = baker.CELL + baker.BORDER - 0.1, baker.CELL + baker.BORDER + 0.1
        index = self.bake((STONE, slab(10, 28, 10, 28, 0)), (STONE, wall(near, 20, 0, 6)), (STONE, wall(far, 24, 0, 6)))
        east_ends = self.cell(index, 0, 0)[:, :, 0].max(1)
        self.assertEqual((abs(east_ends - near) < 0.01).sum(), 2)
        self.assertEqual((abs(east_ends - far) < 0.01).sum(), 0)
        self.assertEqual(len(self.cell(index, 1, 0)), 4)

    def test_the_same_city_gives_the_same_bytes(self):
        parts = [(STONE, slab(-70, 70, -70, 70, 0, 4)), (STONE, slab(0, 30, 0, 30, -3)), (WATER, slab(0, 30, 0, 30, 6))]
        self.bake(*parts, name="first")
        baker.bake(self.city, self.root / "second")
        first, second = ({path.name: path.read_bytes() for path in (self.root / name).iterdir()}
                         for name in ("first", "second"))
        self.assertGreater(len(first), 4)
        cells = [(cell["east"], cell["south"]) for cell in json.loads(first[baker.INDEX])["cells"]]
        self.assertEqual(cells, sorted(cells))
        self.assertEqual(first, second)

    def test_still_and_flowing_water_have_a_rim_and_are_not_solid_themselves(self):
        bed, water = slab(0, 30, 0, 30, 0), slab(5, 25, 5, 25, 3)
        still = self.bake((STONE, bed), (WATER, water))
        self.assertGreater(still["rim_triangles"], 0)
        self.assertEqual(len(self.cell(still, 0, 0)), len(bed) + still["rim_triangles"])
        for name in (None, "Foam"):
            with tempfile.TemporaryDirectory() as folder:
                city = build_city(Path(folder), (STONE, bed), flow=water, flow_material=name)
                flowing = baker.bake(city, Path(folder) / "tiles")
            self.assertEqual(flowing["rim_triangles"], still["rim_triangles"])

    def test_water_that_cannot_be_told_is_refused(self):
        with self.assertRaisesRegex(ValueError, "without a material"):
            self.bake((None, slab(0, 30, 0, 30, 0)))

    def test_a_city_without_its_flowing_water_is_refused(self):
        city = build_city(self.root, (STONE, slab(0, 30, 0, 30, 0)))
        (city / "water/flow.glb").unlink()
        with self.assertRaises(OSError):
            baker.bake(city, self.root / "tiles")

    def test_a_cell_too_large_for_sixteen_bits_is_refused(self):
        with self.assertRaisesRegex(ValueError, "real mm"):
            self.bake((STONE, slab(0, 1000, 0, 30, 0)))

    def test_more_corners_than_sixteen_bits_count(self):
        strips = np.concatenate([slab(0.1 * i, 0.1 * i + 0.05, 0.1 * j, 0.1 * j + 0.05, 0)
                                 for i in range(130) for j in range(130)])
        self.assertEqual(len(self.cell(self.bake((STONE, strips)), 0, 0)), len(strips))

    def test_a_damaged_or_foreign_cell_is_refused(self):
        index = self.bake((STONE, slab(0, 30, 0, 30, 0)))
        raw, digest = (self.out / "0_0.solid").read_bytes(), bytes.fromhex(index["register_sha256"])
        for damaged, register, cell in ((raw[:-1], digest, (0, 0)), (raw[:20], digest, (0, 0)),
                                        (raw, bytes(32), (0, 0)), (raw, digest, (0, 1)),
                                        (raw[:-2] + b"\xff\xff", digest, (0, 0))):
            with self.assertRaises(ValueError):
                baker.unpacked(damaged, register, cell)

    def test_a_city_that_cannot_be_read_ends_with_a_reason(self):
        city = build_city(self.root, (STONE, slab(0, 30, 0, 30, 0)))
        (city / "modules/detail/part-0.glb").write_bytes(b"other")
        said = StringIO()
        with redirect_stderr(said), redirect_stdout(StringIO()):
            self.assertEqual(baker.main([str(city), str(self.root / "tiles")]), 1)
        self.assertIn("part-0", said.getvalue())
        self.assertEqual([path.name for path in self.root.iterdir()], ["city"], "nothing half done is left")


if __name__ == "__main__":
    unittest.main()

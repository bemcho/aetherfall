"""A small greenhouse for the walking tiles."""

import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bake_walk_tiles as baker
from test_bake_walk_tiles import STONE, build_city, model
from test_walk_water import slab
from walk_greenhouse import greenhouse_faces

REGISTER = bytes(range(32))
GLASS = "Lantern | Glass"


def delivered(root, city, material=GLASS, node="greenhouse-glass-all"):
    """A greenhouse of one piece, made for the city whose register has the sum `city`."""
    folder = root / "greenhouse"
    folder.mkdir()
    raw = model(slab(-6, 6, -5, 5, 0.1), material, node)
    (folder / "level-1.glb").write_bytes(raw)
    listed = dict(file="level-1.glb", bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())
    (folder / "house.json").write_text(json.dumps(dict(city=city.hex(), model=listed)))
    return folder


class Greenhouse(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def test_its_glass_is_solid(self):
        faces = greenhouse_faces(delivered(self.root, REGISTER), REGISTER)
        np.testing.assert_allclose(faces, slab(-6, 6, -5, 5, 0.1))

    def test_what_hangs_overhead_is_left_out(self):
        folder = delivered(self.root, REGISTER, "Lantern | Bronze", "greenhouse-lamp-middle-3")
        with self.assertRaises(ValueError):
            greenhouse_faces(folder, REGISTER)

    def test_another_citys_greenhouse_is_refused(self):
        with self.assertRaisesRegex(ValueError, "another city"):
            greenhouse_faces(delivered(self.root, bytes(32)), REGISTER)

    def test_a_changed_model_is_refused(self):
        folder = delivered(self.root, REGISTER)
        with (folder / "level-1.glb").open("ab") as stream:
            stream.write(b"\0")
        with self.assertRaisesRegex(ValueError, "damaged"):
            greenhouse_faces(folder, REGISTER)

    def test_the_tiles_hold_it_in_a_file_of_its_own(self):
        city = build_city(self.root, (STONE, slab(0, 30, 0, 30, 0)))
        register = baker.registered_parts(city)[0]
        out = self.root / "tiles"
        index = baker.bake(city, out, greenhouse=delivered(self.root, register))
        entry, cell = index["greenhouse"], index["cells"][0]
        raw = (out / entry["file"]).read_bytes()
        self.assertEqual((len(raw), hashlib.sha256(raw).hexdigest()), (entry["bytes"], entry["sha256"]))
        faces = baker.unpacked(raw, register, baker.NO_CELL)
        self.assertEqual((len(faces), cell["triangles"]), (entry["triangles"], len(slab(0, 30, 0, 30, 0))))
        half_a_step = 0.5 / baker.STEPS_PER_UNIT
        for name, ends in (("low", (-6, 0.1, -5)), ("high", (6, 0.1, 5))):
            np.testing.assert_allclose(entry[name], ends, atol=half_a_step)


if __name__ == "__main__":
    unittest.main()

"""A small greenhouse for the walking tiles."""

from contextlib import redirect_stdout
import hashlib
from io import StringIO
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bake_walk_tiles as baker
import check_walk_tiles as checker
from test_bake_walk_tiles import STONE, build_city, model
from test_walk_water import slab
from walk_greenhouse import greenhouse_faces

REGISTER = bytes(range(32))
GLASS = "Lantern | Glass"
PANE = slab(-6, 6, -5, 5, 0.1)


def delivered(root, city, material=GLASS, node="greenhouse-glass-all", faces=PANE):
    """A greenhouse of one piece, made for the city whose register has the sum `city`."""
    folder = root / "greenhouse"
    folder.mkdir()
    raw = model(faces, material, node)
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
        for piece in ("lamp-middle-3", "rib-middle-1", "end-rib-middle-2", "finial-middle"):
            with self.subTest(piece), tempfile.TemporaryDirectory() as root:
                folder = delivered(Path(root), REGISTER, "Lantern | Bronze", f"greenhouse-{piece}")
                with self.assertRaises(ValueError):
                    greenhouse_faces(folder, REGISTER)

    def test_a_lantern_post_is_half_as_wide_and_as_high_at_its_place(self):
        post = [[[2, 0.5, 4], [3, 1.5, 4], [2, 1.5, 5]]]
        folder = delivered(self.root, REGISTER, "Lantern | Bronze", "greenhouse-stair-post-middle-2", post)
        faces = greenhouse_faces(folder, REGISTER)
        np.testing.assert_allclose(faces, [[[2.25, 0.5, 4.25], [2.75, 1.5, 4.25], [2.25, 1.5, 4.75]]])

    def test_another_citys_greenhouse_is_refused(self):
        with self.assertRaisesRegex(ValueError, f"{self.root}/greenhouse: greenhouse of another city"):
            greenhouse_faces(delivered(self.root, bytes(32)), REGISTER)

    def test_another_citys_greenhouse_is_told_before_the_long_work(self):
        city = build_city(self.root, (STONE, slab(0, 30, 0, 30, 0)))
        house = delivered(self.root, bytes(32))
        with mock.patch.object(baker, "heap_up", side_effect=AssertionError("the long work began")):
            with self.assertRaisesRegex(ValueError, "another city"):
                baker.bake(city, self.root / "tiles", greenhouse=house)

    def test_a_changed_model_is_refused(self):
        folder = delivered(self.root, REGISTER)
        with (folder / "level-1.glb").open("ab") as stream:
            stream.write(b"\0")
        with self.assertRaisesRegex(ValueError, "level-1.glb: damaged"):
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
        self.assertEqual(entry["list_sha256"], hashlib.sha256((self.root / "greenhouse/house.json").read_bytes()).hexdigest())
        half_a_step = 0.5 / baker.STEPS_PER_UNIT
        for name, ends in (("low", (-6, 0.1, -5)), ("high", (6, 0.1, 5))):
            np.testing.assert_allclose(entry[name], ends, atol=half_a_step)

    def test_the_check_wants_its_file_and_its_true_box(self):
        city = build_city(self.root, (STONE, slab(0, 30, 0, 30, 0)))
        out = self.root / "tiles"
        index = baker.bake(city, out, greenhouse=delivered(self.root, baker.registered_parts(city)[0]))
        checker.check_greenhouse(out, index["greenhouse"], checker.read_index(city, out)[1])
        for side in ("low", "high"):
            wrong = index | dict(greenhouse=index["greenhouse"] | {side: [9, 0, 5]})
            (out / checker.INDEX).write_text(json.dumps(wrong))
            with self.assertRaisesRegex(ValueError, "another box"):
                checker.check(city, out)
        (out / index["greenhouse"]["file"]).unlink()
        with self.assertRaisesRegex(ValueError, "does not name"):
            checker.read_index(city, out)

    def test_the_command_bakes_the_house_of_its_folder(self):
        from test_walk_gardens import planted
        city = build_city(self.root, (STONE, slab(0, 30, 0, 30, 0)))
        house = delivered(self.root, baker.registered_parts(city)[0])
        out = self.root / "tiles"
        with redirect_stdout(StringIO()):
            done = baker.main([str(city), str(out), "--gardens", str(planted(self.root, city)), "--greenhouse", str(house)])
        self.assertEqual((done or 0, (out / baker.GREENHOUSE).is_file()), (0, True))


if __name__ == "__main__":
    unittest.main()

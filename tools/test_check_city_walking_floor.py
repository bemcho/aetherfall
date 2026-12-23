"""A small made-up city: one paved square and one arch, and the floors people must not be given."""
from contextlib import redirect_stderr, redirect_stdout
import hashlib
from io import StringIO
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest import mock

import numpy as np

import check_city_walking_floor as walking
from check_city_walk_grid import COLUMNS, NORTH, ROWS, WEST
from rock_city_heights import MISSING

PAVING = "Warm paving | bank"
# A cell in the middle of the square, away from the seam between its two triangles.
HERE = (3, 1)


def level(height, material=PAVING, half=5):
    """A level square of two triangles round the part's origin."""
    a, b, c, d = [(e, height, s) for e, s in ((-half, -half), (half, -half), (half, half), (-half, half))]
    return material, [a, c, b, a, d, c]


def glb(sheets, **node):
    """A model with one mesh of the given (material, corners), placed by `node`."""
    binary, views, accessors, primitives = b"", [], [], []

    def stored(array, kind, form):
        nonlocal binary
        views.append(dict(buffer=0, byteOffset=len(binary), byteLength=array.nbytes))
        accessors.append(dict(bufferView=len(views) - 1, componentType=form, count=len(array), type=kind))
        binary += array.tobytes()
        return len(accessors) - 1

    for material, (_, corners) in enumerate(sheets):
        points = stored(np.array(corners, "<f4"), "VEC3", 5126)
        indices = stored(np.arange(len(corners), dtype="<u4"), "SCALAR", 5125)
        primitives.append(dict(attributes=dict(POSITION=points), indices=indices, material=material))
    text = json.dumps(dict(nodes=[dict(node, mesh=0)], meshes=[dict(primitives=primitives)],
                           materials=[dict(name=name) for name, _ in sheets], accessors=accessors,
                           bufferViews=views)).encode()
    text += b" " * (-len(text) % 4)
    return (struct.pack("<4sIII4s", b"glTF", 2, 28 + len(text) + len(binary), len(text), b"JSON") + text
            + struct.pack("<I4s", len(binary), b"BIN\0") + binary)


class WalkingFloor(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.city = Path(temporary.name).resolve() / "city"
        for folder in ("threshold", "modules/detail"):
            (self.city / folder).mkdir(parents=True)

    def build(self, parts, translation=(0, 0, 0)):
        rows = []
        for name, raw in parts.items():
            (self.city / f"modules/detail/{name}.glb").write_bytes(raw)
            rows.append(dict(id=name, translation=list(translation), detail=dict(
                file=f"../modules/detail/{name}.glb", bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest())))
        (self.city / "threshold/placement.json").write_text(json.dumps(dict(parts=rows)))

    def lay(self, floor, name="heights.bin"):
        """A heights.bin with the given cells, (east, south) to metres, and nothing else measured."""
        grid = np.full((ROWS, COLUMNS), MISSING, "<i2")
        for (east, south), metres in floor.items():
            grid[south - NORTH, east - WEST] = round(metres * 100)
        path = self.city / name
        path.write_bytes(grid.tobytes())
        return path

    def test_a_floor_on_its_paving_passes(self):
        self.build(dict(square=glb([level(8)])))
        self.lay({HERE: 8, (-4, 2): 8.29, (0, -3): 7.9})
        self.assertEqual(walking.audit(self.city), walking.Report(3, [], 0))

    def test_a_floor_left_over_lowered_ground_fails_with_its_place(self):
        self.build(dict(square=glb([level(8)])))
        self.lay({HERE: 23.5, (-4, 2): 8.35, (0, -3): 8})
        self.assertEqual(walking.audit(self.city).floating, [(15.5, *HERE), (mock.ANY, -4, 2)])

    def test_a_cell_beside_every_model_has_no_ground_and_comes_first(self):
        self.build(dict(square=glb([level(8)])))
        self.lay({HERE: 23.5, (40, 40): 8})
        self.assertEqual(walking.audit(self.city).floating, [(None, 40, 40), (15.5, *HERE)])

    def test_a_floor_under_an_arch_passes_and_is_not_counted_as_sunk(self):
        self.build(dict(square=glb([level(8)]), arch=glb([level(12, "Travertine.004")])))
        self.lay({HERE: 8})
        self.assertEqual(walking.audit(self.city), walking.Report(1, [], 0))

    def test_an_arch_overhead_does_not_hide_a_floating_floor(self):
        self.build(dict(square=glb([level(8)]), arch=glb([level(12)])))
        self.lay({HERE: 10})
        self.assertEqual(walking.audit(self.city).floating, [(2, *HERE)])

    def test_a_cell_beside_a_slanting_edge_has_no_ground(self):
        self.build(dict(half=glb([(PAVING, level(8)[1][:3])])))
        self.lay({(-4, 3): 8, (4, -3): 8})
        self.assertEqual(walking.audit(self.city).floating, [(None, -4, 3)])

    def test_a_floor_under_the_visible_ground_is_counted_and_passes(self):
        self.build(dict(cellar=glb([level(8)]), square=glb([level(9)])))
        self.lay({HERE: 8})
        self.assertEqual(walking.audit(self.city), walking.Report(1, [], 1))

    def test_nobody_stands_on_leaves_lamps_or_unknown_materials(self):
        for material in ("Canopy | Olive", "Grove | Bark", "Houses | Amber glass", "Works | L0", "Limestones"):
            with self.subTest(material):
                self.build(dict(square=glb([level(8), level(12, material)])))
                self.lay({HERE: 12})
                self.assertEqual(walking.audit(self.city).floating, [(4, *HERE)])

    def test_a_lantern_is_no_ground(self):
        self.build({"square": glb([level(8)]), "stair-lanterns": glb([level(12, "Lantern | Stone")])})
        self.lay({HERE: 12})
        self.assertEqual(walking.audit(self.city).floating, [(4, *HERE)])

    def test_ground_stands_where_its_part_and_its_node_put_it(self):
        turned = glb([level(1, half=1)], translation=[2, 3, 0], scale=[3, 2, 1],
                     rotation=[0, 2 ** -.5, 0, 2 ** -.5])
        self.build(dict(square=turned), translation=(100, 4, -50))
        self.lay({(102, -48): 9, (104, -50): 9})  # Three metres long to the south once it is turned.
        self.assertEqual(walking.audit(self.city).floating, [(None, 104, -50)])

    def test_sloped_ground_is_met_at_the_cells_own_height(self):
        slope = PAVING, [(-5, 0, -5), (5, 10, 5), (5, 10, -5), (-5, 0, -5), (-5, 0, 5), (5, 10, 5)]
        self.build(dict(ramp=glb([slope])))
        self.lay({(-4, 1): 1, (3, 1): 8})
        self.assertEqual(walking.audit(self.city).floating, [])
        self.lay({(-4, 1): 8})
        self.assertEqual(walking.audit(self.city).floating, [(7, -4, 1)])

    def test_a_changed_model_or_an_empty_floor_is_not_judged(self):
        self.build(dict(square=glb([level(8)])))
        self.lay({})
        with self.assertRaisesRegex(ValueError, "no measured floor"):
            walking.audit(self.city)
        self.lay({HERE: 8})
        (self.city / "modules/detail/square.glb").write_bytes(glb([level(9)]))
        with self.assertRaisesRegex(ValueError, "SHA256 mismatch"):
            walking.audit(self.city)

    def run_tool(self, *arguments):
        out, err = StringIO(), StringIO()
        with mock.patch("sys.argv", ["tool", str(self.city), *map(str, arguments)]), \
                redirect_stdout(out), redirect_stderr(err):
            return walking.main(), out.getvalue(), err.getvalue()

    def test_the_command_judges_the_citys_floor_or_the_one_it_is_given(self):
        self.build(dict(square=glb([level(8)])))
        self.lay({HERE: 8})
        old = self.lay({HERE: 23.5}, "old.bin")
        code, out, err = self.run_tool()
        self.assertEqual((code, err), (0, ""))
        self.assertIn("Walking floor OK", out)
        code, out, err = self.run_tool("--heights", old)
        self.assertEqual(code, 1)
        self.assertIn("1 cells (100.00%) lie more than 0.3 m over any ground", err)
        self.assertIn("(3, 1) 15.5 m", err)
        _, _, err = self.run_tool("--heights", self.lay({(40, 40): 8}, "beside.bin"))
        self.assertIn("(40, 40) no ground", err)
        code, _, err = self.run_tool("--heights", self.city / "missing.bin")
        self.assertEqual(code, 1)
        self.assertIn("not judged", err)


if __name__ == "__main__":
    unittest.main()

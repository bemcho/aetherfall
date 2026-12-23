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


def glb(sheets, *others, mode=4, **node):
    """A model with one mesh of the given (material, corners), placed by `node` and by each of
    `others`."""
    binary, views, accessors, primitives = b"", [], [], []

    def stored(array, kind, form):
        nonlocal binary
        views.append(dict(buffer=0, byteOffset=len(binary), byteLength=array.nbytes))
        accessors.append(dict(bufferView=len(views) - 1, componentType=form, count=len(array),
                              type=kind))
        binary += array.tobytes()
        return len(accessors) - 1

    for material, (_, corners) in enumerate(sheets):
        points = stored(np.array(corners, "<f4"), "VEC3", 5126)
        indices = stored(np.arange(len(corners), dtype="<u4"), "SCALAR", 5125)
        primitives.append(dict(attributes=dict(POSITION=points), indices=indices, material=material,
                               mode=mode))
    text = json.dumps(dict(nodes=[dict(place, mesh=0) for place in (node, *others)],
                           meshes=[dict(primitives=primitives)],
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
        self.lay({HERE: 8, (-4, 2): 8.3, (0, -3): 7.9})
        self.assertEqual(walking.audit(self.city), walking.Report(3, [], 0))

    def test_a_floor_left_over_lowered_ground_fails_with_its_place(self):
        self.build(dict(square=glb([level(8)])))
        self.lay({HERE: 23.5, (-4, 2): 8.31, (0, -3): 8})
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

    def test_a_cell_in_line_with_an_edge_but_past_its_end_has_no_ground(self):
        self.build(dict(corner=glb([(PAVING, [(-1, 8, 0), (5, 8, 5), (2, 8, 0)])])))
        self.lay({(1, 0): 8, (4, 0): 8})
        self.assertEqual(walking.audit(self.city).floating, [(None, 4, 0)])

    def test_a_floor_under_the_visible_ground_is_counted_and_passes(self):
        self.build(dict(cellar=glb([level(7)]), square=glb([level(9)])))
        self.lay({HERE: 7.21, (-4, 2): 7.19})
        self.assertEqual(walking.audit(self.city), walking.Report(2, [], 1))

    def test_a_floor_sunk_with_nothing_under_it_fails(self):
        self.build(dict(square=glb([level(9)])))
        self.lay({HERE: 8})
        self.assertEqual(walking.audit(self.city).floating, [(None, *HERE)])

    def beside_a_gap(self, metres, across):
        """Two level squares with a gap of `metres` between them, and the cell in its middle."""
        away = 5 + metres / 2
        places = ([-away, 0, 0], [away, 0, 0]) if across == "east" else ([0, 0, -away], [0, 0, away])
        return [glb([level(8)], translation=place) for place in places]

    def test_a_hairline_seam_between_two_surfaces_holds_a_cell_and_a_gap_does_not(self):
        for across in ("east", "south"):
            for side in (0, 1):  # Each square alone reaches over its own edge.
                for metres, floating in ((0.000001, []), (0.0015, []), (0.005, [(None, 0, 0)])):
                    with self.subTest(across=across, side=side, metres=metres):
                        self.build(dict(square=self.beside_a_gap(metres, across)[side]))
                        self.lay({(0, 0): 8})
                        self.assertEqual(walking.audit(self.city).floating, floating)

    def test_a_steep_face_beside_a_cell_holds_it_only_at_the_faces_own_height(self):
        face = PAVING, [(3.0005, 8, -5), (3.0006, 12, 5), (3.0006, 12, -5)]  # 10.4 m high at HERE
        self.build(dict(wall=glb([face]), square=glb([level(2)])))
        for floor, floating in ((8, [(6, *HERE)]), (10.4, []), (12, [(1.6, *HERE)])):
            with self.subTest(floor):
                self.lay({HERE: floor})
                self.assertEqual(walking.audit(self.city).floating, floating)

    def test_an_upright_face_holds_nobody(self):
        face = PAVING, [(3, 8, -5), (3, 8, 5), (3, 12, 5)]
        self.build(dict(wall=glb([face])))
        self.lay({HERE: 8})
        self.assertEqual(walking.audit(self.city).floating, [(None, *HERE)])

    def test_ground_across_the_grids_edge_holds_its_own_cells_only(self):
        west, north, east, south = WEST, NORTH, WEST + COLUMNS - 1, NORTH + ROWS - 1
        for ground, far in (((west, 0), (east, 0)), ((east, 0), (west, 0)),
                            ((0, north), (0, south)), ((0, south), (0, north))):
            with self.subTest(ground):
                self.build(dict(square=glb([level(8)], translation=[ground[0], 0, ground[1]])))
                self.lay({ground: 8, far: 8})
                self.assertEqual(walking.audit(self.city).floating, [(None, *far)])

    def test_every_node_of_a_model_is_ground(self):
        self.build(dict(square=glb([level(8, half=1)], dict(translation=[20, 0, 0]))))
        self.lay({(0, 0): 8, (20, 0): 8, (10, 0): 8})
        self.assertEqual(walking.audit(self.city).floating, [(None, 10, 0)])

    def test_a_model_of_another_form_is_not_judged(self):
        self.build(dict(square=glb([level(8)], matrix=[1] * 16)))
        self.lay({HERE: 8})
        with self.assertRaisesRegex(ValueError, "unexpected node transform"):
            walking.audit(self.city)
        self.build(dict(square=glb([level(8)], mode=5)))
        with self.assertRaisesRegex(ValueError, "non-triangle mode"):
            walking.audit(self.city)

    def test_stone_slate_and_metal_hold_people_however_their_names_are_written(self):
        for material in ("Slate", "Cast brass", "Canal | Floor", "Ashlar2", "Travertine.004"):
            with self.subTest(material):
                self.build(dict(square=glb([level(8, material)])))
                self.lay({HERE: 8})
                self.assertEqual(walking.audit(self.city).floating, [])

    def test_nobody_stands_on_leaves_lamps_or_unknown_materials(self):
        for material in ("Canopy | Olive", "Grove | Bark", "Houses | Amber glass", "Works | L0", "Limestones"):
            with self.subTest(material):
                self.build(dict(square=glb([level(8), level(12, material)])))
                self.lay({HERE: 12})
                self.assertEqual(walking.audit(self.city).floating, [(4, *HERE)])

    def test_lanterns_and_parts_of_plants_alone_are_no_ground(self):
        for part, material in (("stair-lanterns", "Lantern | Stone"), ("rc-37-west-cypresses", "Garden"),
                               ("rc-62-cliff-greenery", "Garden"), ("rc-63-east-cypresses", "Garden")):
            with self.subTest(part):
                self.build({"square": glb([level(8)]), part: glb([level(12, material)])})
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
        self.assertIn("1 cells (100.00%) have no ground within 0.3 m under them", err)
        self.assertIn("(3, 1) 15.50 m", err)
        _, _, err = self.run_tool("--heights", self.lay({(40, 40): 8}, "beside.bin"))
        self.assertIn("(40, 40) no ground", err)
        many = {(40 + i, 40): 8 for i in range(12)}
        _, _, err = self.run_tool("--heights", self.lay(many, "many.bin"))
        self.assertEqual(err.count("no ground,") + err.count("no ground."), 10)
        code, _, err = self.run_tool("--heights", self.city / "missing.bin")
        self.assertEqual(code, 1)
        self.assertIn("not judged", err)


if __name__ == "__main__":
    unittest.main()

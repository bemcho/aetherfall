import unittest

import numpy as np

from city_entrances.geometry import Primitive
from city_entrances.playground import compare_part, fragment_faces, seat_mask, transfer


class MeshWriter:
    """Capture the triangles and attributes that transfer passes to the GLB writer."""

    doc = {"accessors": [{"type": "VEC3", "componentType": 5126}]}

    def keep(self, primitive, faces):
        return {key: values[faces] for key, values in primitive.values.items()}


def primitive(positions, faces):
    source = {"material": 1, "attributes": {"POSITION": 0, "NORMAL": 0}}
    points = np.array(positions, dtype=np.float32)
    return Primitive(source, np.array(faces), dict(POSITION=points, NORMAL=points * 0.1))


class SwingMeshTests(unittest.TestCase):
    def setUp(self):
        points = [[0.95, -4.7, 0.1], [0.96, -4.6, 0.1], [0.95, -4.6, 0.2], [0.96, -4.7, 0.3],
                  [2, 0, 0], [3, 0, 1], [4, 0, 0]]
        self.frame = primitive(points, [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3], [4, 5, 6]])
        self.east = primitive([[-1, -3, 0], [0, -3, 1], [1, -3, 0]], [[0, 1, 2]])

    def test_move_closed_component_and_keep_every_other_face(self):
        offset = np.array([-0.01, 0, 0])
        mask = fragment_faces(self.frame, offset, 4)
        kept, seat = transfer(MeshWriter(), self.frame, self.east, offset, mask)
        np.testing.assert_array_equal(kept["POSITION"], self.frame.positions[self.frame.order[~mask]])
        np.testing.assert_array_equal(seat["POSITION"][:1], self.east.positions[self.east.order])
        np.testing.assert_allclose(seat["POSITION"][1:], self.frame.positions[self.frame.order[mask]] + offset,
                                   atol=1e-6, rtol=0)
        np.testing.assert_array_equal(seat["NORMAL"][1:], self.frame.values["NORMAL"][self.frame.order[mask]])
        self.assertFalse(seat_mask(kept["POSITION"] + offset).any())

    def test_refuse_to_open_a_hole_in_the_frame(self):
        self.frame.order[-1, 0] = 0
        with self.assertRaisesRegex(ValueError, "share vertices"):
            fragment_faces(self.frame, np.zeros(3), 4)

    def test_refuse_to_move_an_open_fragment(self):
        self.frame.order = self.frame.order[[0, 1, 2, 4]]
        with self.assertRaisesRegex(ValueError, "open edges"):
            fragment_faces(self.frame, np.zeros(3), 3)

    def test_readback_detects_modified_original_vertex_attributes(self):
        modified = primitive(self.east.positions, self.east.order)
        modified.values["NORMAL"][1, 0] += 1
        with self.assertRaisesRegex(ValueError, "NORMAL"):
            compare_part(self.east, modified, self.east.order, modified.order)


if __name__ == "__main__":
    unittest.main()

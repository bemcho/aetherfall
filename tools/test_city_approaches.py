"""Check the local mesh operations used for doorway steps and clearance cuts."""
import unittest

import numpy as np

from city_approaches import box_faces, cut_box


class ApproachMesh(unittest.TestCase):
    def test_closed_box_has_outward_faces(self):
        faces = box_faces([-2, 0, 1], [2, 1, 4])
        self.assertEqual(faces.shape, (12, 3, 3))
        normal = np.cross(faces[:, 1]-faces[:, 0], faces[:, 2]-faces[:, 0])
        radial = faces.mean(axis=1)-[0,.5,2.5]
        self.assertTrue((np.einsum("ij,ij->i", normal, radial) > 0).all())
        with self.assertRaisesRegex(ValueError, "increasing"):
            box_faces([0, 0, 0], [0, 1, 1])

    def test_cut_keeps_area_and_interpolates_material(self):
        pos = np.array([[[-3, 1, -3], [-3, 1, 3], [3, 1, 3]],
                        [[-3, 1, -3], [3, 1, 3], [3, 1, -3]]], dtype="f4")
        uv = pos[:, :, [0, 2]] / 6
        result = cut_box({"POSITION": pos, "TEXCOORD_0": uv}, [-1, 0, -1], [1, 2, 1])
        a,b,c = result["POSITION"].transpose(1, 0, 2)
        areas = np.cross(b-a,c-a)[:,1] / 2
        self.assertTrue((areas > 0).all())
        self.assertAlmostEqual(areas.sum(), 32)
        np.testing.assert_allclose(result["TEXCOORD_0"], result["POSITION"][:, :, [0, 2]] / 6)

    def test_boundaries_and_empty_intersection_preserve_source(self):
        faces = box_faces([0, 0, 0], [1, 1, 1])
        actual = cut_box({"POSITION": faces}, [1, 0, 0], [2, 1, 1])
        np.testing.assert_array_equal(actual["POSITION"], faces)
        all_removed = cut_box({"POSITION": faces}, [-1, -1, -1], [2, 2, 2])
        self.assertEqual(all_removed["POSITION"].shape, (0, 3, 3))


if __name__ == "__main__":
    unittest.main()

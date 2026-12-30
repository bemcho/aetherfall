import tempfile
import unittest
from pathlib import Path

import numpy as np

from city_entrances.carve import Volume, carve
from city_entrances.geometry import Editor, Primitive
from city_entrances.leaves import neutral_area, partition, split_doors
from city_entrances.rooms import Room, room_faces
from city_entrances.survey import LEVELS, Model, ray_values
from city_entrances.verify import capsule_touches, compare_leaves
from cut_weigh_house_rooms import glb


def fixture(path, copies):
    p = np.array([[-3, 0, 0], [3, 0, 0], [3, 10, 0], [-3, 10, 0]], dtype="<f4")
    i = np.array([0, 1, 2, 0, 2, 3], dtype="<u2")
    uv = (p[:, :2] / [6, 10]).astype("<f4")
    body = p.tobytes() + i.tobytes() + uv.tobytes()
    doc = dict(
        asset=dict(version="2.0"), scene=0,
        scenes=[dict(nodes=list(range(len(copies))))], nodes=copies,
        materials=[dict(name="Houses | Travertine")],
        meshes=[dict(name="stair-lantern-near", primitives=[
            dict(attributes=dict(POSITION=0, TEXCOORD_0=2), indices=1, material=0),
        ])],
        accessors=[
            dict(bufferView=0, type="VEC3", componentType=5126, count=4,
                 min=p.min(0).tolist(), max=p.max(0).tolist()),
            dict(bufferView=1, type="SCALAR", componentType=5123, count=6),
            dict(bufferView=2, type="VEC2", componentType=5126, count=4),
        ],
        bufferViews=[
            dict(buffer=0, byteLength=p.nbytes, byteOffset=0),
            dict(buffer=0, byteLength=i.nbytes, byteOffset=p.nbytes),
            dict(buffer=0, byteLength=uv.nbytes, byteOffset=p.nbytes + i.nbytes),
        ],
        buffers=[dict(byteLength=len(body))],
    )
    path.write_bytes(glb(doc, body))


class EntranceTests(unittest.TestCase):
    def setUp(self):
        private = tempfile.TemporaryDirectory()
        self.addCleanup(private.cleanup)
        self.out = Path(private.name)

    def test_partition_preserves_source_area_and_uv(self):
        vertices = np.array([[-3, 1, 0], [3, 1, 0], [0, 2, 0]], dtype="<f4")
        order = np.array([[0, 1, 2]])
        source = Primitive({}, order, dict(POSITION=vertices, TEXCOORD_0=vertices[:, :2] / 11))
        groups = partition(source)
        self.assertTrue(all(len(p) for p in groups.values()))
        output = sum(neutral_area(source.positions, p) for p in groups.values())
        self.assertAlmostEqual(output, neutral_area(vertices, order), places=6)
        np.testing.assert_allclose(source.positions[:, :2] / 11, source.values["TEXCOORD_0"], atol=1e-7)

    def test_reopened_leaf_mesh_has_full_glb_indices_and_closed_area(self):
        before, after = self.out / "old.glb", self.out / "new.glb"
        fixture(before, [dict(name=f"great-door-{lod}-001", mesh=0,
                              translation=[-2, 3, 4], rotation=[0, 1, 0, 0], scale=[0.74] * 3)
                         for lod in LEVELS])
        after.write_bytes(split_doors(before))
        checked = compare_leaves(Model(before), Model(after), {"001"})
        self.assertEqual(checked["moving_leaves"], 6)
        self.assertLess(checked["max_surface_delta"], 1e-6)

    def test_carve_clones_shared_geometry_only_at_the_cut(self):
        before, after = self.out / "house.glb", self.out / "cut.glb"
        fixture(before, [dict(name="entrance", mesh=0), dict(name="neighbor", mesh=0, translation=[9, 0, 0])])
        model = Editor(before)
        cut = Volume("001", np.eye(4), (-2.0, 0.8, -0.5), (2.0, 8.0, 0.5))
        self.assertGreater(carve(model, (0, 0, 0), [cut])["001"], 0)
        after.write_bytes(model.bytes())
        fitted = Model(after)
        mesh_at, other = (n["mesh"] for n in fitted.doc["nodes"])
        self.assertNotEqual(mesh_at, other)
        cut_prim = fitted.doc["meshes"][mesh_at]["primitives"][0]
        old_prim = fitted.doc["meshes"][other]["primitives"][0]
        self.assertEqual(len(fitted.indices(old_prim)), 2)
        triangles = fitted.positions(cut_prim)[fitted.indices(cut_prim)]
        self.assertEqual(len(ray_values(triangles, 2, (0, 4))), 0)
        self.assertEqual(len(ray_values(triangles, 2, (2.5, 4))), 1)

    def test_adjacent_rooms_have_one_floor_and_no_wall_across_the_join(self):
        room = Room("house", np.eye(4), ((0, 0, 4, 3), (3, 1, 8, 4)), 1.0, 7.0)
        faces = room_faces(room, 0, 1)
        walls = np.asarray(faces.quads[0])[:, [[0, 1, 2], [0, 2, 3]]].reshape(-1, 3, 3)
        floor = np.asarray(faces.quads[1])[:, [[0, 1, 2], [0, 2, 3]]].reshape(-1, 3, 3)
        np.testing.assert_allclose(np.unique(ray_values(walls, 0, (2, 1.7))), [0, 8])
        np.testing.assert_allclose(np.unique(ray_values(floor, 1, (3.8, 1.7))), [1])

    def test_capsule_keeps_floor_and_checks_nearby_wall(self):
        body = np.zeros(3)
        floor = np.array([[[-3, 0, -3], [3, 0, -3], [0, 0, 3]]])
        wall = np.array([[[0.83, 0, -0.5], [0.83, 0, 0.5], [0.83, 5, 0]]])
        self.assertFalse(capsule_touches(floor, body, 0.9, 5.22, 0.12))
        self.assertTrue(capsule_touches(wall, body, 0.9, 5.22, 0.12))
        self.assertFalse(capsule_touches(wall, body, 0.8, 5.22, 0.12))


if __name__ == "__main__":
    unittest.main()

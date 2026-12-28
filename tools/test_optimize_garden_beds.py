"""Focused tests for the garden bed overlay and its packed byte estimates."""

import copy
from pathlib import Path
import shutil
import tempfile
import unittest

import optimize_garden_beds as beds
from optimize_garden_beds import garden, np
from test_check_garden_layout import Release, add_close_tier


NAME = "bed-earth-p0p0"
CLOSE = f"species/close/{NAME}.glb"
MAP = "species/close/maps/earth.ktx2"


def fixture(bulge=0.001):
    # A two-triangle patch to its four borders, a small loose stone and a leaf.
    ground = [[0, 0, 0], [1, 0.1, 0], [1, 0.1, 1], [0, 0, 1]]
    stone = []
    for radius, y in [(0, .08), (.01, .07 + bulge), (.02, .06), (.02, .04)]:
        for angle in np.arange(7) * (2 * np.pi / 7):
            stone.append([.5 + radius * np.cos(angle), y, .5 + radius * np.sin(angle)])
    leaf = [[.1, .02, .1], [.2, .03, .1], [.2, .03, .2], [.1, .02, .2]]
    points = ground + stone + leaf
    n = len(points)
    arrays = {
        "POSITION": np.array(points, "<f4"),
        "NORMAL": np.array([[0, 1, 0]] * n, "<f4"),
        "TANGENT": np.array([[1, 0, 0, -1]] * n, "<f4"),
        "COLOR_0": np.array([[1, 1, 1, 1]] * 4 + [[1, 2, 4, 1]] * (n - 4), "<f4"),
        "TEXCOORD_0": np.array([[-2, 0], [2, 0], [2, 2], [-2, 2]] + [[.5, .5]] * (n - 4), "<f4"),
        "TEXCOORD_1": np.zeros((n, 2), "<f4"),
    }
    faces = np.vstack(([[0, 2, 1], [0, 3, 2]], beds.STONE + 4,
                       [[32, 33, 34], [32, 34, 35]])).astype("<u4")
    doc = {"asset": {"version": "2.0"}, "buffers": [{}], "images": [{"uri": "maps/earth.ktx2"}],
           "textures": [{"source": 0}], "meshes": [{"primitives": [{"material": 0}]}],
           "materials": [{"doubleSided": True, "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}}}]}
    return doc, arrays, faces


class SheetTests(unittest.TestCase):
    def test_retains_footprint_heights_attributes_leaf_and_material(self):
        doc, a, faces = fixture()
        original = copy.deepcopy(doc)
        result, row, stats = beds.convert(doc, a, faces, True)
        after, b, indices = beds.unpack(result)
        self.assertEqual(stats["lighter"], 1)
        self.assertLessEqual(stats["max_error_m"], .003)
        self.assertEqual(row, dict(files=1, vertices=23, triangles=25, indices=75,
                                   vertex_bytes=828, index_bytes=150, glb_bytes=len(result)))
        for key in ("materials", "textures", "images"):
            self.assertEqual(after[key], original[key])
        self.assertNotIn("TEXCOORD_1", b)
        for key in b:
            # Compare entire triangles, including the shared diagonal, by value.
            for part in (slice(2), slice(-2, None)):
                np.testing.assert_array_equal(a[key][faces[part]], b[key][indices[part]])
            np.testing.assert_array_equal(a[key][18:32], b[key][5:19])
        self.assertTrue(np.all(indices[2:9, 1:] != indices[2:9, :1]))

    def test_bulky_stone_keeps_its_shoulder_and_only_loses_empty_faces(self):
        doc, a, faces = fixture(.015)
        data, row, stats = beds.convert(doc, a, faces, True)
        self.assertEqual(stats["lighter"], 0)
        self.assertEqual(row["triangles"], len(faces) - 7)
        _, b, indices = beds.unpack(data)
        for key in b:
            np.testing.assert_array_equal(b[key][indices], a[key][np.delete(faces, slice(2, 9), axis=0)])

    def test_does_not_merge_an_attached_or_differently_shaded_stone(self):
        _, a, faces = fixture()
        joined = np.vstack((faces, [0, 4, 3]))
        np.testing.assert_array_equal(beds.lighter_stones(a, joined)[0], joined)
        a["COLOR_0"][4, 0] = 0.1
        np.testing.assert_array_equal(beds.lighter_stones(a, faces)[0], faces)

    def test_white_moss_omits_only_white_and_keeps_intersections(self):
        doc, a, faces = fixture()
        a["COLOR_0"].fill(1)
        data, row, _ = beds.convert(doc, a, faces, False)
        _, b, indices = beds.unpack(data)
        self.assertEqual(set(b), set(a) - {"COLOR_0", "TEXCOORD_1"})
        self.assertEqual(row["vertex_bytes"], 28 * len(a["POSITION"]))
        np.testing.assert_array_equal(indices, faces)
        for key in b:
            np.testing.assert_array_equal(a[key], b[key])

    def test_rejects_bad_indices_wind_and_truncated_binary(self):
        doc, a, faces = fixture()
        data = beds.pack(doc, a, faces)
        with self.assertRaises(ValueError):
            beds.unpack(data[:-4])
        faces[1, 2] = 99
        with self.assertRaises(ValueError):
            beds.unpack(beds.pack(doc, a, faces))
        a["TEXCOORD_1"][0, 0] = 1
        with self.assertRaises(ValueError):
            beds.convert(doc, a, faces, True)

    def test_large_sheet_keeps_wide_indices(self):
        positions = {"POSITION": np.empty((65536, 3))}
        self.assertEqual(beds.counts(positions, np.array([[0, 1, 65535]]), 0, True)["index_bytes"], 12)

    def test_never_drops_a_material_uv(self):
        doc, a, faces = fixture()
        doc["materials"][0]["normalTexture"] = {"index": 0, "texCoord": 1}
        with self.assertRaisesRegex(ValueError, "secondary UV"):
            beds.convert(doc, a, faces, True)


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.base = Path(temp.name)
        self.out = self.base / "out"
        release = self.release = Release(self.base)
        add_close_tier(release)
        root = self.root = release.folder
        layout = (root / garden.LAYOUT).read_text().replace("cypress", NAME)
        release.write(garden.LAYOUT, layout.encode())
        for tier in ("close", "detail", "distance"):
            (root / f"species/{tier}/cypress.glb").unlink()
            doc, a, faces = fixture()
            if tier != "close":
                doc.pop("images")
                doc.pop("textures")
                doc["materials"] = [{}]
                del a["TANGENT"]
            release.write(f"species/{tier}/{NAME}.glb", beds.pack(doc, a, faces))
        release.write(MAP, b"map")
        release.seal()

    def test_repeatable_partial_overlay_and_full_assembled_check(self):
        garden.check(self.root)
        before = garden.read_sums(self.root, [])
        report = beds.optimize(self.root, self.out)
        self.assertEqual(report, beds.optimize(self.root, self.base / "second"))
        overlay = self.out / "gardens"
        self.assertEqual({p.relative_to(overlay).as_posix() for p in overlay.rglob("*") if p.is_file()},
                         {CLOSE, garden.SUMS})
        after = garden.read_sums(overlay, [])
        self.assertEqual(after, {**before, CLOSE: garden.sha256_of(overlay / CLOSE)})
        self.assertNotEqual(before[CLOSE], after[CLOSE])
        self.assertEqual(self.release.sha(CLOSE), before[CLOSE])
        combined = shutil.copytree(self.root, self.base / "assembled")
        shutil.copytree(overlay, combined, dirs_exist_ok=True)
        garden.check(combined)

    def test_missing_map_and_changed_mesh_publish_nothing(self):
        (self.root / MAP).unlink()
        with self.assertRaisesRegex(ValueError, "missing"):
            beds.optimize(self.root, self.out)
        self.assertFalse(self.out.exists())
        self.release.write(MAP, b"map")
        self.release.write(CLOSE, b"damaged")
        with self.assertRaisesRegex(ValueError, "SHA256"):
            beds.optimize(self.root, self.out)
        self.assertFalse(self.out.exists())

    def test_source_and_existing_files_are_never_destinations(self):
        for target in (self.root, self.root / "private", self.base):
            with self.assertRaises(ValueError):
                beds.optimize(self.root, target)

    def test_refuses_to_change_traced_release(self):
        self.release.edit_json(garden.LAYOUT, lambda layout: layout.update(shadows={}))
        with self.assertRaisesRegex(ValueError, "untraced"):
            beds.optimize(self.root, self.out)


if __name__ == "__main__":
    unittest.main()

"""Small in-memory GLBs, and one witness on the installed release that skips without it."""
from contextlib import redirect_stdout
import hashlib
import io
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import numpy as np

import check_city_buildings
import check_city_full_release as full_release
from check_city_buildings import flow_overlaps, geometry, glb_triangles, indexed, reconcile

TOOLS = Path(__file__).resolve().parent
# A level right triangle of 10 m legs at height 0.
LEVEL = ((0, 0, 0), (10, 0, 0), (0, 0, 10))


def sheet(y, x0=0.0, x1=10.0, z0=0.0, z1=10.0):
    """Two triangles of a level sheet at height `y`."""
    a, b, c, d = (x0, y, z0), (x1, y, z0), (x1, y, z1), (x0, y, z1)
    return np.array([[a, b, c], [a, c, d]], float)


def triangle(indices=(0, 1, 2), height=1.0, corners=None, **changes):
    first, second, third = corners or ((0, 0, 0), (1, 0, 0), (2, height, 0))
    binary = struct.pack("<9f3H2x", *first, *second, *third, *indices)
    primitive = {"attributes": {"POSITION": 0}, "indices": 1, "material": 0}
    doc = dict(scene=0, scenes=[{"nodes": [0]}], nodes=[{"mesh": 0}],
               meshes=[{"primitives": [primitive]}], materials=[{}],
               buffers=[{"byteLength": len(binary)}],
               bufferViews=[{"buffer": 0, "byteLength": 36},
                            {"buffer": 0, "byteOffset": 36, "byteLength": 6}],
               accessors=[{"bufferView": 0, "count": 3, "componentType": 5126, "type": "VEC3"},
                          {"bufferView": 1, "count": 3, "componentType": 5123, "type": "SCALAR"}])
    doc.update(changes)
    data = json.dumps(doc).encode()
    data += b" " * (-len(data) % 4)
    header = struct.pack("<4sIII4s", b"glTF", 2, 28 + len(data) + len(binary), len(data), b"JSON")
    return header + data + struct.pack("<I4s", len(binary), b"BIN\0") + binary


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


class BuildingAudit(unittest.TestCase):
    def setUp(self):
        self.part = dict(id="hall", translation=[3, 5, -2], category="Buildings", sources=[],
                         origin="Local construction",
                         bounds={"min": [3, 5, -2], "max": [5, 6, -2]},
                         detail=dict(file="../modules/detail/hall.glb", primitives=1, triangles=1))

    def test_world_bounds_from_indices(self):
        self.assertEqual(geometry(triangle(), self.part, "detail"), (1, 1, 0))
        self.part["translation"][0] += 1
        with self.assertRaisesRegex(ValueError, "bounds"):
            geometry(triangle(), self.part, "detail")

    def test_invalid_or_invisible_mesh(self):
        for changes in (dict(indices=(0, 1, 0)), dict(indices=(0, 1, 3)), dict(height=0),
                        dict(height=float("nan")), dict(scenes=[{"nodes": []}]),
                        dict(nodes=[{"mesh": 0, "scale": [0, 0, 0]}]),
                        dict(materials=[]), dict(materials=[{"alphaMode": "BLEND"}]),
                        dict(materials=[{"pbrMetallicRoughness": {"baseColorFactor": [1, 1, 1, 0]}}])):
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                geometry(triangle(**changes), self.part, "detail")

    def test_register_and_map(self):
        p = self.part
        row = dict(id="hall", status="retained", east_m="3", up_m="5", south_m="-2", detail_triangles="1",
                   detail_glb="candidate/modules/detail/hall.glb")
        self.assertEqual(reconcile(p, p, row, "detail"), "modules/detail/hall.glb")
        for change in (dict(status="fitted"), dict(id="other"), dict(up_m="4"), dict(detail_glb="../hall.glb"),
                       dict(detail_triangles="2")):
            with self.assertRaises(ValueError):
                reconcile(p, p, row | change, "detail")
        with self.assertRaises(ValueError):
            reconcile(p, p | {"detail": dict(p["detail"], file="other")}, row, "detail")
        with self.assertRaises(ValueError):
            indexed([p, p], 2)


class CanalOverlap(unittest.TestCase):
    """Static canal surfaces closer to the flowing water than the depth buffer can keep apart."""

    def test_a_static_surface_on_the_water_is_reported_with_its_part_and_gap(self):
        flow = sheet(-1.0)
        found = flow_overlaps(flow, {"quay": sheet(-1.004), "bed": sheet(-1.6)}, 0.02)
        self.assertEqual([part for part, _, _ in found], ["quay"])
        part, gap, points = found[0]
        self.assertAlmostEqual(gap, 0.004, places=6)
        # Each surface's two triangle middles lie inside the other's triangles; corners on edges do not count.
        self.assertEqual(points, 4)

    def test_a_bed_below_the_water_and_a_bank_beside_it_are_clear(self):
        flow = sheet(-1.0)
        static = {"bed": sheet(-1.3), "bank": sheet(-1.0, x0=10.5, x1=20.0),
                  "deck": sheet(-0.9, x0=2.0, x1=4.0, z0=2.0, z1=4.0)}
        self.assertEqual(flow_overlaps(flow, static, 0.02), [])

    def test_walls_and_falls_are_not_sheets(self):
        wall = np.array([[[0, -2, 5], [10, -2, 5], [10, 0, 5]]], float)
        fall = np.array([[[0, -1, 5], [10, -1, 5], [10, -50, 5]]], float)
        self.assertEqual(flow_overlaps(np.concatenate([sheet(-1.0), fall]), {"wall": wall}, 0.02), [])
        self.assertEqual(flow_overlaps(sheet(-1.0), {"wall": wall, "fall": fall}, 0.02), [])

    def test_a_small_patch_inside_one_large_water_triangle_is_found(self):
        # No corner or middle of the water's two triangles lies on the patch; the patch's own points do.
        found = flow_overlaps(sheet(-1.0), {"slab": sheet(-1.005, x0=6, x1=7, z0=2, z1=3)}, 0.02)
        self.assertEqual([part for part, _, _ in found], ["slab"])

    def test_large_static_sheets_under_fine_water_are_found(self):
        fine = np.concatenate([sheet(-1.0, x, x + 1, z, z + 1) for x in range(10) for z in range(10)])
        found = flow_overlaps(fine, {"floor": sheet(-0.99)}, 0.02)
        self.assertEqual([part for part, _, _ in found], ["floor"])
        self.assertAlmostEqual(found[0][1], 0.01, places=6)


def level_glb(**node):
    """The LEVEL triangle on one node with the transform `node` gives."""
    return triangle(corners=LEVEL, nodes=[{"mesh": 0, **node}])


class PlacedNodes(unittest.TestCase):
    def test_bounds_keep_a_triangle_crossing_the_water_with_no_corner_in_the_box(self):
        bounds = np.array([1., -1.5, 1.]), np.array([3., -0.5, 3.])
        raw = level_glb(translation=[0, 8, 0])
        move = (0, -9.5, 0)
        np.testing.assert_array_equal(glb_triangles(raw, move, bounds=bounds), glb_triangles(raw, move))
        self.assertEqual(len(glb_triangles(raw, (0, -9.51, 0), bounds=bounds)), 0)
        self.assertEqual(len(glb_triangles(raw, (4, -9, 0), bounds=bounds)), 0)

    def test_bad_indices_are_still_rejected_outside_the_water_box(self):
        far = np.full(3, 100.0)
        with self.assertRaisesRegex(ValueError, "invalid index"):
            glb_triangles(triangle(indices=(0, 1, 9)), bounds=(far, far + 10))

    def test_bounds_filter_faces_within_one_mesh_without_changing_the_overlap_counts(self):
        water = sheet(-1., 1., 3., 1., 3.)
        near = sheet(-1.005, -2., 12., -2., 12.)
        far = sheet(10.)
        points = np.concatenate([near, far]).reshape(-1, 3)
        indices = np.arange(len(points))
        bounds = np.array([1., -1.5, 1.]), np.array([3., -0.5, 3.])
        with mock.patch.object(check_city_buildings, "accessor", side_effect=[points, indices]):
            kept = glb_triangles(level_glb(), bounds=bounds)
        np.testing.assert_array_equal(kept, near)
        both = flow_overlaps(water, {"part": np.concatenate([near, far])})
        self.assertTrue(both)
        self.assertEqual(flow_overlaps(water, {"part": kept}), both)

    def test_a_nonfinite_position_cannot_disappear_in_the_filter(self):
        raw = triangle(corners=[(0, 0, 0), (1, float("nan"), 0), (0, 0, 1)])
        with self.assertRaisesRegex(ValueError, "non-finite position"):
            glb_triangles(raw, bounds=(np.zeros(3), np.ones(3)))

    def test_a_distant_instance_does_not_hide_the_next_instance_of_the_same_mesh(self):
        raw = triangle(corners=LEVEL, nodes=[{"mesh": 0, "translation": [0, 10, 0]}, {"mesh": 0}])
        bounds = np.array([0., -1.5, 0.]), np.array([10., -0.5, 10.])
        kept = glb_triangles(raw, (0, -1, 0), bounds=bounds)
        np.testing.assert_array_equal(kept, glb_triangles(level_glb(), (0, -1, 0)))

    def test_a_near_primitive_after_a_distant_one_still_supplies_its_own_samples(self):
        water = sheet(-1.)
        near = np.array([[6., -1.005, 2.], [7., -1.005, 2.], [6., -1.005, 3.]])
        primitive = {"attributes": {"POSITION": 0}, "indices": 1}
        raw = triangle(meshes=[{"primitives": [primitive, primitive]}])
        bounds = np.array([0., -1.5, 0.]), np.array([10., -0.5, 10.])
        indices = np.arange(3)
        with mock.patch.object(check_city_buildings, "accessor",
                               side_effect=[near + 100., indices, near, indices]):
            kept = glb_triangles(raw, bounds=bounds)
        # No sample of the water lies on the small face. Only its three corners and centre count.
        [(name, gap, count)] = flow_overlaps(water, {"slab": kept})
        self.assertEqual((name, count), ("slab", 4))
        self.assertAlmostEqual(gap, 0.005)

    def assert_corners(self, raw, expected, translation=(0, 0, 0)):
        np.testing.assert_allclose(glb_triangles(raw, translation), [expected], atol=1e-6)

    def test_a_moved_node_lands_where_it_belongs_in_its_moved_part(self):
        self.assert_corners(level_glb(translation=[10, -2, 3]), [(110, -2, 3), (120, -2, 3), (110, -2, 13)],
                            translation=(100, 0, 0))

    def test_a_node_is_scaled_then_turned_then_moved(self):
        quarter_about_up = [0, 0.5 ** 0.5, 0, 0.5 ** 0.5]
        raw = level_glb(scale=[2, 1, 3], rotation=quarter_about_up, translation=[0, 5, 0])
        self.assert_corners(raw, [(0, 5, 0), (0, 5, -20), (30, 5, 0)])

    def test_a_broken_matrix_an_unknown_key_or_an_unusable_number_is_refused(self):
        for node in (dict(matrix=[1, 0, 0, 0] * 4), dict(skin=0), dict(translation=[0, float("nan"), 0]),
                     dict(translation=[0, 0]), dict(scale=[1, float("inf"), 1]), dict(rotation=[0, 0, 0, 2])):
            with self.subTest(node=node), self.assertRaises(ValueError):
                glb_triangles(level_glb(**node))


def window_glb(*nodes, level=None):
    """The LEVEL triangle of node 0 under node 1: a quarter turn about up, wide by 2, then moved."""
    matrix = [0, 0, -2, 0, 0, 1, 0, 0, 1, 0, 0, 0, 5, 7, 9, 1]
    return triangle(corners=LEVEL, nodes=[
        {"mesh": 0, **(level or {})}, {"name": "hall.window-00", "matrix": matrix, "children": [0]}, *nodes])


class TurnedWindows(unittest.TestCase):
    """The tall windows hang their meshes under a node with a matrix."""

    def test_a_mesh_under_a_matrix_is_turned_and_moved_once(self):
        np.testing.assert_allclose(glb_triangles(window_glb(), (100, 0, 0)),
                                   [[(105, 7, 9), (105, 7, -11), (115, 7, 9)]], atol=1e-6)

    def test_a_mesh_takes_its_own_place_before_the_matrix_above_it(self):
        raw = window_glb(level=dict(translation=[1, 2, 3]))
        np.testing.assert_allclose(glb_triangles(raw), [[(8, 9, 7), (8, 9, -13), (18, 9, 7)]],
                                   atol=1e-6)

    def test_a_matrix_below_a_matrix_places_its_own_mesh_first(self):
        raw = window_glb(level=dict(matrix=[1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 1, 2, 3, 1]))
        np.testing.assert_allclose(glb_triangles(raw), [[(8, 9, 7), (8, 9, -13), (18, 9, 7)]],
                                   atol=1e-6)

    def test_a_node_with_a_matrix_has_no_other_placement(self):
        for other in ({"translation": [1, 0, 0]}, {"rotation": [0, 0, 0, 1]}, {"scale": [1, 1, 1]}):
            both = {"matrix": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], **other}
            with self.subTest(other=other), \
                    self.assertRaisesRegex(ValueError, "unexpected node transform"):
                glb_triangles(window_glb(both))

    def test_children_that_are_no_list_are_refused(self):
        for children in (None, 5, {"0": 0}):
            with self.subTest(children=children), \
                    self.assertRaisesRegex(ValueError, "invalid node children"):
                glb_triangles(window_glb({"children": children}))

    def test_a_node_under_two_others_is_refused(self):
        second = {"matrix": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], "children": [0]}
        with self.assertRaisesRegex(ValueError, "node below two others"):
            glb_triangles(window_glb(second))

    def test_a_child_that_is_no_node_is_refused(self):
        for child in (7, -1, None):
            with self.subTest(child=child), self.assertRaisesRegex(ValueError, "invalid reference"):
                glb_triangles(window_glb({"children": [child]}))

    def test_a_matrix_that_is_no_placement_is_refused(self):
        flat = {"matrix": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 2], "children": []}
        with self.assertRaisesRegex(ValueError, "matrix"):
            glb_triangles(window_glb(flat))


class HeldNodes(unittest.TestCase):
    """The wheels of the engine halls and the planets hang several nodes deep, and some that hold
    others have a mesh of their own."""

    QUARTER_ABOUT_UP = (0, 0.5 ** 0.5, 0, 0.5 ** 0.5)

    def test_every_node_above_places_a_mesh_from_the_lowest_up(self):
        raw = triangle(corners=LEVEL, nodes=[
            {"name": "orbit", "translation": [100, 0, 0], "children": [1]},
            {"name": "wheels", "rotation": self.QUARTER_ABOUT_UP, "children": [2]},
            {"mesh": 0, "translation": [1, 2, 3]}])
        np.testing.assert_allclose(glb_triangles(raw), [[(103, 2, -1), (103, 2, -11), (113, 2, -1)]],
                                   atol=1e-6)

    def test_a_node_that_holds_others_draws_its_own_mesh_too(self):
        raw = triangle(corners=LEVEL, nodes=[
            {"mesh": 0, "translation": [0, 5, 0], "children": [1]}, {"mesh": 0}])
        np.testing.assert_allclose(glb_triangles(raw), [[(0, 5, 0), (10, 5, 0), (0, 5, 10)]] * 2,
                                   atol=1e-6)

    def test_a_node_with_an_empty_list_of_children_draws_its_mesh(self):
        self.assertEqual(len(glb_triangles(level_glb(children=[]))), 1)

    def test_nodes_that_hold_each_other_are_refused(self):
        with self.assertRaisesRegex(ValueError, "node below itself"):
            glb_triangles(triangle(corners=LEVEL, nodes=[{"mesh": 0, "children": [1]},
                                                         {"children": [0]}]))


class CanalOfMovedNodes(unittest.TestCase):
    """The whole canal check on a small release whose flow and one bed stand by their nodes."""

    def canal(self, bed_height):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        city = Path(temp.name).resolve()
        for folder in ("modules/detail", "threshold", "water"):
            (city / folder).mkdir(parents=True)
        bed = level_glb(translation=[0, bed_height, 0])
        flow = level_glb(translation=[0, -1, 0])
        detail = {"file": "../modules/detail/bed.glb", "sha256": digest(bed), "bytes": len(bed)}
        part = {"id": "bed", "translation": [0, 0, 0], "detail": detail,
                "bounds": {"min": [0, bed_height, 0], "max": [10, bed_height, 10]}}
        placement = json.dumps({"parts": [part]}).encode()
        register = json.dumps({"parts": [{"id": "bed"}]}).encode()
        for name, raw in (("modules/detail/bed.glb", bed), ("water/flow.glb", flow),
                          ("threshold/placement.json", placement), ("parts.json", register)):
            (city / name).write_bytes(raw)
        release = check_city_buildings.Release(digest(placement), digest(register), "parts.json", 1,
                                               digest(flow), len(flow))
        with mock.patch.object(check_city_buildings, "CANAL", release), redirect_stdout(io.StringIO()):
            check_city_buildings.canal(city)

    def test_a_node_moved_clear_below_the_water_passes(self):
        self.canal(bed_height=-1.3)

    def test_only_faces_near_the_water_reach_the_spatial_index(self):
        with mock.patch.object(check_city_buildings, "flow_overlaps", wraps=flow_overlaps) as compare:
            self.canal(bed_height=20)
            self.assertEqual(len(compare.call_args.args[1]["bed"]), 0)
            self.canal(bed_height=-1.3)
            self.assertEqual(len(compare.call_args.args[1]["bed"]), 1)
            self.canal(bed_height=-1.5)
            self.assertEqual(len(compare.call_args.args[1]["bed"]), 1)
            self.canal(bed_height=-1.501)
            self.assertEqual(len(compare.call_args.args[1]["bed"]), 0)

    def test_a_node_moved_onto_the_water_is_found(self):
        with self.assertRaisesRegex(ValueError, "within 20 mm of the flowing water: bed"):
            self.canal(bed_height=-1.004)


class InstalledRelease(unittest.TestCase):
    def test_the_installed_r16_passes_the_canal_check(self):
        data = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
        city = data / "aetherfall/release-2c4e6706-r17/city"
        if not city.is_dir():
            self.skipTest(f"private city missing: {city}")
        output = io.StringIO()
        with redirect_stdout(output):
            check_city_buildings.canal(city)
        self.assertIn("canal: no static level surface within 20 mm", output.getvalue())


class Pins(unittest.TestCase):
    def test_the_audit_is_the_51e4bd78_control_and_names_no_machine_path(self):
        source = (TOOLS / "check_city_buildings.py").read_text()
        self.assertNotIn("/home/bemcho", source)
        self.assertEqual(check_city_buildings.CONTROL.placement,
                         "51e4bd7815ca056a58159a32fd597850a29e6a9fdc678ca3416ee07ce239ff32")
        self.assertEqual(check_city_buildings.CONTROL.register_path, "release-51e4bd78/parts.json")
        self.assertEqual(check_city_buildings.CONTROL.parts, 190)

    def test_the_canal_check_reads_the_installed_r16_ktx2_and_its_one_flow_file(self):
        canal = check_city_buildings.CANAL
        self.assertEqual(canal.placement, "9733c3b40be8c97a024b117cfb9abc085f1f418feafa85c081adaaac8a5b0a37")
        self.assertEqual(canal.register, "ec5ec2df74d5a3366fe3867ca5ff78abc0864f18f6bfad7a2914e94d36f9b49e")
        self.assertEqual(canal.register_path, "release-2c4e6706/parts.json")
        self.assertEqual(canal.parts, 205)
        self.assertEqual((canal.flow_bytes, canal.flow),
                         (3_572_996, "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58"))
        self.assertEqual((canal.placement, canal.register, canal.flow),
                         (full_release.R16_KTX2.pins["threshold/placement.json"],
                          full_release.R16_KTX2.register,
                          full_release.R16_KTX2.pins["water/flow.glb"]))
        self.assertNotIn("replaced", check_city_buildings.Release._fields)


class RegisteredDetail(unittest.TestCase):
    """The canal reads a detail file by exactly its registered size and SHA-256, and nothing else."""

    REGISTERED = b"registered detail"
    PATH = "modules/detail/tower.glb"

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.city = Path(temp.name).resolve()
        (self.city / "modules/detail").mkdir(parents=True)
        (self.city / "threshold").mkdir()
        self.part = {"detail": {"file": "../" + self.PATH, "sha256": digest(self.REGISTERED),
                                "bytes": len(self.REGISTERED)}}

    def detail(self, on_disk):
        (self.city / self.PATH).write_bytes(on_disk)
        return check_city_buildings.read_detail(self.city, self.part)

    def test_the_registered_bytes_are_read(self):
        self.assertEqual(self.detail(self.REGISTERED), self.REGISTERED)

    def read_of_size(self, name, size):
        """`name` as a file of `size` zero bytes, registered as it is."""
        path = self.city / "modules/detail" / name
        with path.open("w+b") as stream:
            stream.truncate(size)
            sha256 = hashlib.file_digest(stream, "sha256").hexdigest()
        self.part["detail"] = {"file": f"../modules/detail/{name}", "bytes": size, "sha256": sha256}
        return len(check_city_buildings.read_detail(self.city, self.part))

    def test_the_near_island_alone_may_be_larger_than_a_model_as_in_the_release_check(self):
        larger = 128 * full_release.MIB + 1
        self.assertEqual(self.read_of_size("island.glb", larger), larger)
        with self.assertRaisesRegex(ValueError, "size limit"):
            self.read_of_size("tower.glb", larger)

    def test_other_bytes_are_refused_without_any_replacement(self):
        changed = bytes([self.REGISTERED[0] ^ 0xff]) + self.REGISTERED[1:]
        for on_disk in (b"re-encoded detail, longer", changed):
            with self.subTest(on_disk=on_disk), self.assertRaisesRegex(ValueError, "mismatch"):
                self.detail(on_disk)

    def test_the_command_line_takes_the_city_folder_and_refuses_none(self):
        result = subprocess.run([sys.executable, "-B", str(TOOLS / "check_city_buildings.py")],
                                capture_output=True, text=True, check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("usage:", result.stderr)

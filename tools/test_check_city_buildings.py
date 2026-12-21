"""Small in-memory GLBs, independent of the installed release; InstalledStair alone reads one."""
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
from unittest.mock import patch

import numpy as np

import check_city_buildings
import check_city_full_release as full_release
from check_city_buildings import flow_overlaps, geometry, indexed, reconcile

TOOLS = Path(__file__).resolve().parent


def sheet(y, x0=0.0, x1=10.0, z0=0.0, z1=10.0):
    """Two triangles of a level sheet at height `y`."""
    a, b, c, d = (x0, y, z0), (x1, y, z0), (x1, y, z1), (x0, y, z1)
    return np.array([[a, b, c], [a, c, d]], float)


def triangle(indices=(0, 1, 2), height=1.0, **changes):
    binary = struct.pack("<9f3H2x", 0, 0, 0, 1, 0, 0, 2, height, 0, *indices)
    primitive = {"attributes": {"POSITION": 0}, "indices": 1, "material": 0}
    doc = dict(scene=0, scenes=[{"nodes": [0]}], nodes=[{"mesh": 0}],
               meshes=[{"primitives": [primitive]}], materials=[{}],
               buffers=[{"byteLength": len(binary)}],
               bufferViews=[{"buffer": 0, "byteLength": 36},
                            {"buffer": 0, "byteOffset": 36, "byteLength": 6}],
               accessors=[{"bufferView": 0, "count": 3, "componentType": 5126, "type": "VEC3"},
                          {"bufferView": 1, "count": 3, "componentType": 5123, "type": "SCALAR"}])
    doc.update(changes)
    return container(doc, binary)


def container(doc, binary):
    data = json.dumps(doc).encode()
    data += b" " * (-len(data) % 4)
    header = struct.pack("<4sIII4s", b"glTF", 2, 28 + len(data) + len(binary), len(data), b"JSON")
    return header + data + struct.pack("<I4s", len(binary), b"BIN\0") + binary


def skinned(surfaces):
    """A one-mesh GLB with one primitive for each material name of `surfaces`."""
    binary, views, accessors, primitives = b"", [], [], []
    for material, triangles in enumerate(surfaces.values()):
        points = np.asarray(triangles, "<f4").reshape(-1, 3)
        indices = np.arange(len(points), dtype="<u4")
        for values, component, kind in ((points, 5126, "VEC3"), (indices, 5125, "SCALAR")):
            views.append({"buffer": 0, "byteOffset": len(binary), "byteLength": values.nbytes})
            accessors.append({"bufferView": len(views) - 1, "count": len(values),
                              "componentType": component, "type": kind})
            binary += values.tobytes()
        primitives.append({"attributes": {"POSITION": 2 * material}, "indices": 2 * material + 1,
                           "material": material})
    doc = dict(nodes=[{"mesh": 0}], meshes=[{"primitives": primitives}],
               materials=[{"name": name} for name in surfaces], bufferViews=views,
               accessors=accessors)
    return container(doc, binary)


def quad(a, b, c, d):
    return np.array([[a, b, c], [a, c, d]], float)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def installed_city(release):
    default = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))
    variable = f"AETHERFALL_{release.upper()}_CITY_DIR"
    return Path(os.environ.get(variable, default / f"aetherfall/release-2c4e6706-{release}/city"))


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


class DoubledFaces(unittest.TestCase):
    """Two materials on one plane over the same area compete for depth and flicker."""

    def test_a_level_strip_on_a_tread_is_counted(self):
        strip = sheet(0.0, z0=0.88, z1=1.0)
        self.assertEqual(check_city_buildings.doubled_faces(strip, sheet(0.0, z1=1.0)), 2)

    def test_a_strip_on_a_riser_is_counted_whatever_its_winding(self):
        riser = quad((0, 0, 5), (10, 0, 5), (10, 1, 5), (0, 1, 5))
        strip = quad((0, 0.9, 5), (10, 0.9, 5), (10, 1, 5), (0, 1, 5))
        for faces in (strip, strip[:, ::-1]):
            self.assertEqual(check_city_buildings.doubled_faces(faces, riser), 2)

    def test_strips_beside_above_or_across_a_tread_are_single(self):
        tread = sheet(0.0, z1=1.0)
        beside = sheet(0.0, z0=1.0, z1=1.12)
        above = sheet(0.004, z0=0.5, z1=1.0)
        across = quad((0, -1, 0.5), (10, -1, 0.5), (10, 1, 0.5), (0, 1, 0.5))
        for name, faces in (("beside", beside), ("above", above), ("across", across)):
            with self.subTest(name=name):
                self.assertEqual(check_city_buildings.doubled_faces(faces, tread), 0)

    def test_the_stair_skin_compares_lime_with_travertine_only(self):
        tread = sheet(0.0, z1=1.0)
        strip = sheet(0.0, z0=0.88, z1=1.0)
        clear = {"Houses | Travertine": tread, "Houses | Lime": sheet(0.0, z0=1.0, z1=1.12),
                 "Houses | Brass": strip}
        check_city_buildings.require_single_stair_skin(skinned(clear))
        doubled = {"Houses | Travertine": tread, "Houses | Lime": strip}
        with self.assertRaisesRegex(ValueError, "2 Lime faces doubled on Travertine"):
            check_city_buildings.require_single_stair_skin(skinned(doubled))

    def test_a_stair_without_one_of_the_two_materials_is_refused(self):
        for present in ("Houses | Travertine", "Houses | Lime"):
            with self.subTest(present=present), self.assertRaisesRegex(ValueError, "no faces"):
                check_city_buildings.require_single_stair_skin(skinned({present: sheet(0.0)}))


class InstalledStair(unittest.TestCase):
    """The south flights' detail on disk, read only. Skipped where it is not installed."""

    PATH = "modules/detail/south-flights.glb"

    def city(self, release):
        city = installed_city(release)
        if not (city / self.PATH).is_file():
            self.skipTest(f"{release} not installed: {city}")
        return city

    def test_the_installed_r4a_stair_has_one_skin(self):
        with patch("sys.stdout", io.StringIO()) as out:
            check_city_buildings.stair(self.city("r4a"))
        self.assertIn("one skin", out.getvalue())

    def test_the_retired_r4_stair_is_doubled(self):
        raw = (self.city("r4") / self.PATH).read_bytes()
        self.assertEqual(digest(raw),
                         "ce9b0c91b9b8f34281d1ea70b10733dd36d11769c29cdb5f4224f6e86dfcf2eb")
        with self.assertRaisesRegex(ValueError, "Lime faces doubled on Travertine"):
            check_city_buildings.require_single_stair_skin(raw)


class Pins(unittest.TestCase):
    def test_the_audit_is_the_51e4bd78_control_and_names_no_machine_path(self):
        source = (TOOLS / "check_city_buildings.py").read_text()
        self.assertNotIn("/home/bemcho", source)
        self.assertEqual(check_city_buildings.CONTROL.placement,
                         "51e4bd7815ca056a58159a32fd597850a29e6a9fdc678ca3416ee07ce239ff32")
        self.assertEqual(check_city_buildings.CONTROL.register_path, "release-51e4bd78/parts.json")
        self.assertEqual(check_city_buildings.CONTROL.parts, 190)

    def test_the_canal_check_reads_the_installed_r4a_and_its_one_flow_file(self):
        canal = check_city_buildings.CANAL
        self.assertEqual(canal.placement, "570332a2bf35a6977ebafda80e20bffe6d781b092a0ddc552bee1c390c4945e8")
        self.assertEqual(canal.register, "5e4d2d2d42659350adda73b30cdd13985fb5cb11d9e69e7e1eeefb871fd4bd89")
        self.assertEqual(canal.register_path, "release-2c4e6706/parts.json")
        self.assertEqual(canal.parts, 191)
        self.assertEqual((canal.flow_bytes, canal.flow),
                         (3_572_996, "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58"))
        self.assertEqual((canal.placement, canal.register, canal.flow),
                         (full_release.R4A.pins["threshold/placement.json"], full_release.R4A.register,
                          full_release.R4A.pins["water/flow.glb"]))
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

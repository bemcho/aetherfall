"""Exercise the Table kit preflight against disposable files."""

import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import unittest

import check_table_kit as checker


# The Git LFS pointer stored for the medium slab in the shipped kit.
POINTER = (
    b"version https://git-lfs.github.com/spec/v1\n"
    b"oid sha256:22927bc82e8bb3c55304f4341bdb16292185d0fc1f0407fd4cbb499963111bad\n"
    b"size 45180\n"
)
POSITIONS = struct.pack("<9f", 0, 0, 0, 1, 0, 0, 0, 1, 0)
INDICES = struct.pack("<3H", 0, 1, 2)
PILOT_EXTREMA = {
    "hall_bay": ((-18, 0, -15), (18, 33, 15)),
    "tank": ((-14, 0, -14), (14, 44, 14)),
}
PILOT_CATALOGUE = """(
    modules: [
        (id: hall_bay, atlas: Masonry, bounds_m: ((-18, -15, 0), (18, 15, 33)), pivot_m: (0, 0, 0)),
        (id: tank, atlas: Metal, bounds_m: ((-14, -14, 0), (14, 14, 44)), pivot_m: (0, 0, 0)),
    ],
)"""


def gltf(module="slab", atlas="masonry"):
    return {
        "asset": {"version": "2.0"},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": module, "mesh": 0, "extras": {"atlas": atlas}}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3",
             "min": [0, 0, 0], "max": [1, 1, 0]},
            {"bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR"},
        ],
        "bufferViews": [
            {"buffer": 0, "byteLength": 36},
            {"buffer": 0, "byteOffset": 36, "byteLength": 6},
        ],
        "buffers": [{"byteLength": 42}],
    }


def glb(document, binary=POSITIONS + INDICES):
    body = json.dumps(document).encode("utf-8")
    body += b" " * (-len(body) % 4)
    binary += bytes(-len(binary) % 4)
    return (
        struct.pack("<4sIII4s", b"glTF", 2, 28 + len(body) + len(binary), len(body), b"JSON")
        + body + struct.pack("<I4s", len(binary), b"BIN\x00") + binary
    )


def mesh_glb(module, atlas, triangles, *, index_component=5123):
    return glb(*mesh_data(module, atlas, triangles, index_component=index_component))


def mesh_data(module, atlas, triangles, *, index_component=5123):
    document = gltf(module, atlas)
    primitive = document["meshes"][0]["primitives"][0]
    primitive["mode"] = 4
    positions = POSITIONS
    if module in PILOT_EXTREMA:
        lower, upper = PILOT_EXTREMA[module]
        positions = struct.pack("<9f", *lower, *upper, lower[0], upper[1], lower[2])
        document["accessors"][0].update(min=lower, max=upper)
    if index_component is None:
        del primitive["indices"]
        document["accessors"].pop()
        document["bufferViews"].pop()
        binary = positions * triangles
        document["accessors"][0]["count"] = 3 * triangles
        document["bufferViews"][0]["byteLength"] = len(binary)
    else:
        index_format = {5121: "B", 5123: "H", 5125: "I"}[index_component]
        indices = struct.pack(f"<3{index_format}", 0, 1, 2) * triangles
        binary = positions + indices
        document["accessors"][1].update(count=3 * triangles, componentType=index_component)
        document["bufferViews"][1]["byteLength"] = len(indices)
    document["buffers"][0]["byteLength"] = len(binary)
    return document, binary


def atlas_ktx2(channel, *, with_metadata=True):
    # Build the on-disk layout independently of the checker. The payloads are
    # placeholders because the preflight inspects metadata without decoding.
    vk_format, model, transfer, sample_count = {
        "base": (146, 134, 2, 1),
        "normal": (141, 132, 1, 2),
        "orm": (145, 134, 1, 1),
    }[channel]
    dfd_offset = 80 + 12 * 24
    block_size = 24 + 16 * sample_count
    dfd = struct.pack("<IIHH4B4B", 4 + block_size, 0, 2, block_size,
                      model, 1, transfer, 0, 3, 3, 0, 0)
    dfd += bytes((16,)) + bytes(7 + 16 * sample_count)
    kvd = struct.pack("<I", 7) + b"test\0x\0\0" if with_metadata else b""
    kvd_offset = dfd_offset + len(dfd)
    header = struct.pack(
        "<12s13I2Q", b"\xabKTX 20\xbb\r\n\x1a\n", vk_format, 1, 2048, 2048, 0, 0, 1, 12, 2,
        dfd_offset, len(dfd), kvd_offset if kvd else 0, len(kvd), 0, 0,
    )
    payload_start = kvd_offset + len(kvd)
    index = bytearray()
    for level in range(12):
        offset = payload_start + 3 * (11 - level)
        blocks_per_side = max(1, 512 >> level)
        index.extend(struct.pack("<3Q", offset, 3, 16 * blocks_per_side**2))
    return header + index + dfd + kvd + b"mip" * 12


class CheckTableKitTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        for directory in (*checker.TIERS, "textures"):
            (self.root / directory).mkdir()
        for atlas, modules in checker.ATLAS_MODULES.items():
            for module in modules:
                for tier, triangles in (("medium", 10), ("low", 3)):
                    path = self.root / tier / f"{module}.glb"
                    path.write_bytes(mesh_glb(module, atlas, triangles))
            for channel in checker.CHANNELS:
                path = self.root / "textures" / f"{atlas}_{channel}.ktx2"
                path.write_bytes(atlas_ktx2(channel, with_metadata=atlas == "masonry"))
        self.slab = self.root / "medium/slab.glb"

    def invoke(self):
        return subprocess.run(
            [sys.executable, checker.__file__, "--root", self.root],
            capture_output=True, text=True, check=False,
        )

    def assert_rejected(self, path, reason):
        self.assertIn(f"{path}: {reason}", checker.check_kit(self.root))

    def test_complete_inventory_passes(self):
        result = self.invoke()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("30 modules in both LODs, 6 shared KTX2 maps", result.stdout)

    def test_pilot_catalogue_accepts_matching_atlases(self):
        table_art = self.root / "table_art.ron"
        table_art.write_text(PILOT_CATALOGUE, encoding="utf-8")
        self.assertEqual(checker.check_kit(self.root, table_art), [])

    def test_pilot_catalogue_rejects_mismatched_atlases(self):
        table_art = self.root / "table_art.ron"
        for module, expected, actual in (
            ("hall_bay", "Masonry", "Metal"),
            ("tank", "Metal", "Masonry"),
            ("hall_bay", "Masonry", "masonry"),
        ):
            with self.subTest(module=module, actual=actual):
                source = PILOT_CATALOGUE.replace(
                    f"id: {module}, atlas: {expected}", f"id: {module}, atlas: {actual}"
                )
                table_art.write_text(source, encoding="utf-8")
                self.assertEqual(
                    checker.check_kit(self.root, table_art),
                    [f"{table_art}: {module}: expected atlas {expected}, got {actual}"],
                )

    def test_pilot_reads_interleaved_positions_and_accepts_explicit_identity(self):
        path = self.root / "medium/hall_bay.glb"
        document, binary = mesh_data("hall_bay", "masonry", 10)
        document["accessors"][0]["byteOffset"] = 4
        document["bufferViews"][0].update(byteOffset=4, byteStride=16, byteLength=48)
        positions = bytes(4) + b"".join(bytes(4) + binary[i:i + 12] for i in range(0, 36, 12))
        document["bufferViews"][1]["byteOffset"] = len(positions)
        binary = positions + binary[36:]
        document["buffers"][0]["byteLength"] = len(binary)
        document["nodes"][0].update(translation=[0, 0, 0], rotation=[0, 0, 0, -1], scale=[1, 1, 1])
        path.write_bytes(glb(document, binary))

        matrix_doc, matrix_binary = mesh_data("tank", "metal", 3, index_component=None)
        matrix_doc["nodes"][0]["matrix"] = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
        (self.root / "low/tank.glb").write_bytes(glb(matrix_doc, matrix_binary))
        self.assertEqual(checker.check_kit(self.root), [])

    def test_pilot_rejects_stale_or_malformed_declared_extrema(self):
        path = self.root / "medium/tank.glb"
        for value, reason in (
            ([14, 43, 14], "POSITION max [14, 43, 14] disagrees with measured glTF XYZ (14.0, 44.0, 14.0)"),
            ([14, float("inf"), 14], "POSITION max must contain three finite FLOAT values (got [14, inf, 14])"),
            ([14, 44], "POSITION max must contain three finite FLOAT values (got [14, 44])"),
            (None, "POSITION max must contain three finite FLOAT values (got None)"),
        ):
            with self.subTest(value=value):
                document, binary = mesh_data("tank", "metal", 10)
                if value is None:
                    del document["accessors"][0]["max"]
                else:
                    document["accessors"][0]["max"] = value
                path.write_bytes(glb(document, binary))
                self.assert_rejected(path, reason)

    def test_pilot_rejects_nonfinite_position_data(self):
        path = self.root / "low/tank.glb"
        document, binary = mesh_data("tank", "metal", 3)
        for value in (float("nan"), float("inf")):
            with self.subTest(value=value):
                path.write_bytes(glb(document, struct.pack("<f", value) + binary[4:]))
                self.assert_rejected(path, f"nonfinite POSITION vertex 0: ({value}, 0.0, -14.0)")

    def test_pilot_rejects_shifted_low_vertices_with_fresh_metadata(self):
        path = self.root / "low/hall_bay.glb"
        document, binary = mesh_data("hall_bay", "masonry", 3)
        shifted = [struct.pack("<3f", x, y, z + 1) for x, y, z in struct.iter_unpack("<3f", binary[:36])]
        document["accessors"][0].update(min=[-18, 0, -14], max=[18, 33, 16])
        path.write_bytes(glb(document, b"".join(shifted) + binary[36:]))
        self.assert_rejected(
            path,
            "measured bounds_m ((-18.0, -14.0, 0.0), (18.0, 16.0, 33.0)) "
            "disagree with authored ((-18.0, -15.0, 0.0), (18.0, 15.0, 33.0)) "
            "(east, south, up metres, tolerance 5e-06 m)",
        )
        table_art = self.root / "table_art.ron"
        source = checker.TABLE_ART.read_text(encoding="utf-8")
        table_art.write_text(
            source.replace("(-18, -15, 0), (18, 15, 33)", "(-18, -14, 0), (18, 16, 33)"),
            encoding="utf-8",
        )
        self.assertIn(
            f"{path}: pilot pivot is shifted: measured base centre (0.0, 1.0, 0.0) (east, south, up metres)",
            checker.check_kit(self.root, table_art),
        )

    def test_pilot_rejects_bounds_that_depend_on_unused_vertices(self):
        path = self.root / "low/tank.glb"
        document, binary = mesh_data("tank", "metal", 3)
        path.write_bytes(glb(document, binary[:36] + struct.pack("<9H", *([0, 2, 0] * 3))))
        self.assert_rejected(
            path,
            "indexed mesh bounds ((-14.0, 0.0, -14.0), (-14.0, 44.0, -14.0)) "
            "disagree with POSITION bounds ((-14.0, 0.0, -14.0), (14.0, 44.0, 14.0)) (glTF XYZ metres)",
        )

    def test_pilot_rejects_node_transforms_that_move_the_mesh(self):
        path = self.root / "low/hall_bay.glb"
        for field, value in (
            ("translation", [0, 0.01, 0]),
            ("rotation", [0, 1, 0, 0]),
            ("scale", [1, 2, 1]),
            ("matrix", [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 1, 0, 0, 1]),
        ):
            with self.subTest(field=field):
                document, binary = mesh_data("hall_bay", "masonry", 3)
                document["nodes"][0][field] = value
                path.write_bytes(glb(document, binary))
                self.assert_rejected(path, f"pilot node {field} must be identity (got {value!r})")

    def test_pilot_rejects_shifted_authored_pivot(self):
        table_art = self.root / "table_art.ron"
        source = checker.TABLE_ART.read_text(encoding="utf-8")
        table_art.write_text(source.replace("pivot_m: (0, 0, 0)", "pivot_m: (1, 0, 0)", 1), encoding="utf-8")
        self.assertEqual(
            checker.check_kit(self.root, table_art),
            [f"{table_art}: hall_bay: pivot_m must be (0, 0, 0) for the pilot (got (1.0, 0.0, 0.0))"],
        )

    def test_pilot_missing_catalogue_row_does_not_skip_other_checks(self):
        table_art = self.root / "table_art.ron"
        source = checker.TABLE_ART.read_text(encoding="utf-8")
        table_art.write_text(source.replace("(id: hall_bay", "// (id: hall_bay"), encoding="utf-8")
        tank = self.root / "low/tank.glb"
        tank.write_bytes(POINTER)
        self.assertEqual(
            checker.check_kit(self.root, table_art),
            [
                f"{table_art}: hall_bay: expected one pilot row with bounds_m and pivot_m",
                f"{tank}: unhydrated Git LFS pointer",
            ],
        )

    def test_medium_ceiling_for_each_plan_group(self):
        for module, atlas, ceiling in (
            ("slab", "masonry", 1200),
            ("armillary", "metal", 8000),
            ("workshop", "masonry", 4000),
            ("cypress", "metal", 1500),
            ("cliff", "masonry", 3000),
        ):
            with self.subTest(module=module):
                medium = self.root / "medium" / f"{module}.glb"
                original = medium.read_bytes()
                medium.write_bytes(mesh_glb(module, atlas, ceiling))
                self.assertEqual(checker.check_kit(self.root), [])
                medium.write_bytes(mesh_glb(module, atlas, ceiling + 1))
                self.assert_rejected(
                    medium, f"{ceiling + 1} triangles exceed the medium ceiling of {ceiling}",
                )
                medium.write_bytes(original)

    def test_low_budget_uses_matching_medium_even_between_integer_boundaries(self):
        self.slab.write_bytes(mesh_glb("slab", "masonry", 13, index_component=None))
        low = self.root / "low/slab.glb"
        low.write_bytes(mesh_glb("slab", "masonry", 3, index_component=None))
        # A larger medium for a different module must not raise the slab's low limit.
        (self.root / "medium/arch.glb").write_bytes(mesh_glb("arch", "masonry", 30))
        self.assertEqual(checker.check_kit(self.root), [])
        low.write_bytes(mesh_glb("slab", "masonry", 4, index_component=None))
        self.assert_rejected(low, "4 triangles exceed 30% of medium (13 triangles)")

    def test_all_unsigned_index_types_are_supported(self):
        for component in (5121, 5123, 5125):
            with self.subTest(component=component):
                self.slab.write_bytes(mesh_glb("slab", "masonry", 10, index_component=component))
                self.assertEqual(checker.check_kit(self.root), [])

    def test_interleaved_positions_can_count_nonindexed_triangles(self):
        document = gltf()
        del document["meshes"][0]["primitives"][0]["indices"]
        document["accessors"].pop()
        document["bufferViews"].pop()
        document["accessors"][0].update(count=30, byteOffset=4)
        document["bufferViews"][0].update(byteOffset=4, byteStride=16, byteLength=480)
        binary = bytes(4) + struct.pack("<I3fI3fI3f", 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0) * 10
        document["buffers"][0]["byteLength"] = len(binary)
        self.slab.write_bytes(glb(document, binary))
        self.assertEqual(checker.check_kit(self.root), [])

    def test_missing_lod_and_module_missing_from_both_tiers(self):
        missing = ("low/slab.glb", "medium/armillary.glb", "low/armillary.glb")
        for name in missing:
            (self.root / name).unlink()
        result = self.invoke()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertEqual(result.stdout, "")
        for name in missing:
            self.assertIn(f"{self.root / name}: missing required asset", result.stderr)

    def test_missing_and_invalid_shared_textures(self):
        missing = self.root / "textures/metal_normal.ktx2"
        invalid = self.root / "textures/masonry_orm.ktx2"
        missing.unlink()
        invalid.write_bytes(b"\xabKTX 20\xbb\r\n\x1a\n")
        self.assert_rejected(missing, "missing required asset")
        self.assert_rejected(invalid, "expected a KTX2 header")

    def test_rejects_wrong_atlas_dimensions_shape_and_mip_count(self):
        path = self.root / "textures/masonry_base.ktx2"
        original = path.read_bytes()
        for offset, value, reason in (
            (20, 0, "expected KTX2 dimensions 2048x2048, got 0x2048"),
            (24, 1024, "expected KTX2 dimensions 2048x2048, got 2048x1024"),
            (28, 1, "expected a single 2D KTX2 image"),
            (32, 1, "expected a single 2D KTX2 image"),
            (36, 6, "expected a single 2D KTX2 image"),
            (16, 2, "expected KTX2 typeSize 1 for block compression"),
            (40, 0, "expected 12 KTX2 mip levels, got 0"),
            (40, 11, "expected 12 KTX2 mip levels, got 11"),
            (40, 2**32 - 1, "expected 12 KTX2 mip levels, got 4294967295"),
            (44, 0, "expected KTX2 Zstd supercompression"),
        ):
            with self.subTest(offset=offset, value=value):
                mutated = bytearray(original)
                struct.pack_into("<I", mutated, offset, value)
                path.write_bytes(mutated)
                self.assert_rejected(path, reason)

    def test_rejects_texture_formats_and_transfer_functions_for_wrong_channels(self):
        for channel, expected_format, wrong_format, wrong_transfer, label in (
            ("base", 146, 145, 1, "BC7 sRGB"),
            ("normal", 141, 145, 2, "BC5 linear"),
            ("orm", 145, 146, 2, "BC7 linear"),
        ):
            path = self.root / "textures" / f"metal_{channel}.ktx2"
            original = path.read_bytes()
            dfd_offset, = struct.unpack_from("<I", original, 48)
            with self.subTest(channel=channel):
                mutated = bytearray(original)
                struct.pack_into("<I", mutated, 12, wrong_format)
                path.write_bytes(mutated)
                self.assert_rejected(
                    path, f"expected {label} for {channel} (vkFormat {expected_format}), "
                    f"got {wrong_format}",
                )
                for offset, value in ((12, 0), (14, wrong_transfer)):
                    mutated = bytearray(original)
                    mutated[dfd_offset + offset] = value
                    path.write_bytes(mutated)
                    self.assert_rejected(
                        path, f"expected {label} color model and transfer function "
                        f"in KTX2 descriptor for {channel}",
                    )
                path.write_bytes(original)

    def test_rejects_malformed_texture_metadata(self):
        path = self.root / "textures/masonry_normal.ktx2"
        original = path.read_bytes()
        dfd_offset, dfd_size, kvd_offset = struct.unpack_from("<3I", original, 48)
        for offset, value, reason in (
            (48, 80, "invalid KTX2 data format descriptor range"),
            (52, 4, "invalid KTX2 data format descriptor range"),
            (52, len(original), "invalid KTX2 data format descriptor range"),
            (dfd_offset, dfd_size - 4, "invalid KTX2 basic data format descriptor"),
            (56, kvd_offset - 4, "invalid KTX2 key/value data range"),
            (60, len(original), "invalid KTX2 key/value data range"),
            (64, 1, "unexpected KTX2 supercompression global data"),
        ):
            with self.subTest(offset=offset, value=value):
                mutated = bytearray(original)
                struct.pack_into("<I", mutated, offset, value)
                path.write_bytes(mutated)
                self.assert_rejected(path, reason)

    def test_rejects_partial_dfd_sample_records(self):
        for channel, block_sizes in (("base", (25, 39)), ("normal", (41, 55))):
            path = self.root / "textures" / f"masonry_{channel}.ktx2"
            original = path.read_bytes()
            dfd_offset, = struct.unpack_from("<I", original, 48)
            for block_size in block_sizes:
                with self.subTest(channel=channel, block_size=block_size):
                    mutated = bytearray(original)
                    struct.pack_into("<H", mutated, dfd_offset + 10, block_size)
                    path.write_bytes(mutated)
                    self.assert_rejected(
                        path, "KTX2 basic data format descriptor has a partial sample record",
                    )
            path.write_bytes(original)

    def test_rejects_truncated_atlas_index_without_a_traceback(self):
        path = self.root / "textures/metal_orm.ktx2"
        path.write_bytes(path.read_bytes()[:80 + 12 * 24 - 1])
        result = self.invoke()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertEqual(result.stdout, "")
        self.assertEqual(result.stderr, f"{path}: truncated KTX2 level index\n")

    def test_rejects_invalid_mip_ranges_and_lengths(self):
        path = self.root / "textures/masonry_orm.ktx2"
        original = path.read_bytes()
        base_offset, = struct.unpack_from("<Q", original, 80)
        kvd_offset, = struct.unpack_from("<I", original, 56)
        bad_range = "has an empty or out-of-bounds byte range"
        for level, field, value, reason in (
            (0, 0, 80, bad_range),
            (0, 0, kvd_offset, bad_range),
            (0, 0, len(original), bad_range),
            (0, 0, 2**64 - 1, bad_range),
            (0, 8, 0, bad_range),
            (0, 8, 2**64 - 1, bad_range),
            (1, 0, base_offset - 1, "overlaps or is out of order"),
            (11, 0, base_offset, "overlaps or is out of order"),
            (11, 16, 0, "has an invalid uncompressed byte length"),
        ):
            with self.subTest(level=level, field=field, value=value):
                mutated = bytearray(original)
                struct.pack_into("<Q", mutated, 80 + level * 24 + field, value)
                path.write_bytes(mutated)
                self.assert_rejected(path, f"KTX2 mip {level} {reason}")
        path.write_bytes(original[:-1])
        self.assert_rejected(path, f"KTX2 mip 0 {bad_range}")

    def test_reports_lfs_pointers_in_models_and_textures_without_changing_them(self):
        texture = self.root / "textures/metal_base.ktx2"
        for path in (self.slab, texture):
            path.write_bytes(POINTER)
        result = self.invoke()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        for path in (self.slab, texture):
            self.assertIn(f"{path}: unhydrated Git LFS pointer", result.stderr)
            self.assertEqual(path.read_bytes(), POINTER)

    def test_pointer_like_text_is_reported_as_invalid_content(self):
        self.slab.write_bytes(POINTER.replace(b"sha256", b"sha512"))
        self.assert_rejected(self.slab, "expected a GLB v2 file")

    def test_rejects_bad_glb_framing(self):
        valid = glb(gltf())
        for contents, reason in (
            (valid[:12], "truncated GLB header"),
            (valid[:-4], "GLB length does not match file"),
            (valid[:16] + b"BAD " + valid[20:], "invalid GLB JSON chunk"),
            (valid[:-48] + b"BAD " + valid[-44:], "invalid GLB BIN chunk"),
        ):
            with self.subTest(reason=reason):
                self.slab.write_bytes(contents)
                self.assert_rejected(self.slab, reason)

    def test_rejects_invalid_glb_json_without_a_traceback(self):
        valid = glb(gltf())
        self.slab.write_bytes(valid[:20] + b"\xff" + valid[21:])
        result = self.invoke()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn(f"{self.slab}: invalid GLB JSON", result.stderr)
        self.assertNotIn("Traceback", result.stderr)

    def test_rejects_external_resources_and_mismatched_module_metadata(self):
        for path, key, value, reason in (
            (("buffers", 0), "uri", "geometry.bin", "unexpected buffer URI in GLB"),
            ((), "images", [{"uri": "../textures/masonry_base.ktx2"}],
             "unexpected glTF images in geometry-only module"),
            (("nodes", 0), "name", "column", "expected node name 'slab'"),
            (("nodes", 0), "extras", {"atlas": "metal"}, "expected node atlas 'masonry'"),
        ):
            with self.subTest(key=key):
                self.write_glb_with(path, key, value)
                self.assert_rejected(self.slab, reason)

    def test_rejects_broken_internal_references(self):
        primitive = ("meshes", 0, "primitives", 0)
        for path, key, value, reason in (
            ((), "scene", 1, "invalid scene reference 1"),
            (("scenes", 0), "nodes", [-1], "invalid scene node reference -1"),
            (("nodes", 0), "mesh", True, "invalid node mesh reference True"),
            (primitive, "indices", 2, "invalid primitive indices accessor reference 2"),
            ((*primitive, "attributes"), "POSITION", "0", "invalid POSITION accessor reference '0'"),
            (("accessors", 0), "bufferView", 2, "invalid accessor 0 bufferView reference 2"),
            (("bufferViews", 0), "buffer", 1, "invalid bufferView 0 buffer reference 1"),
            (("bufferViews", 1), "byteLength", 8, "bufferView 1 extends outside the embedded buffer"),
        ):
            with self.subTest(path=path, key=key):
                self.write_glb_with(path, key, value)
                self.assert_rejected(self.slab, reason)

    def test_rejects_invalid_topology_and_index_evidence(self):
        primitive = ("meshes", 0, "primitives", 0)
        for path, key, value, reason in (
            (primitive, "mode", 5, "expected TRIANGLES primitive mode"),
            (primitive, "mode", 4.0, "expected TRIANGLES primitive mode"),
            (primitive, "indices", None, "invalid primitive indices accessor reference None"),
            (primitive, "attributes", {}, "missing POSITION attribute"),
            (("accessors", 1), "count", 2, "TRIANGLES element count must be divisible by 3"),
            (("accessors", 1), "type", "VEC3", "indices accessor must be an unsigned integer SCALAR"),
            (("accessors", 1), "componentType", 5126, "indices accessor must be an unsigned integer SCALAR"),
            (("accessors", 1), "normalized", True, "indices accessor must be unnormalized"),
            (("accessors", 1), "count", 6, "indices accessor extends outside its bufferView"),
            (("accessors", 1), "byteOffset", 1, "invalid indices accessor byteOffset or alignment"),
            (("bufferViews", 1), "byteStride", 4, "invalid indices bufferView byteStride"),
        ):
            with self.subTest(path=path, key=key, value=value):
                self.write_glb_with(path, key, value)
                self.assertEqual(checker.check_kit(self.root), [f"{self.slab}: {reason}"])

    def test_rejects_invalid_position_evidence_even_with_indices(self):
        for path, key, value, reason in (
            (("accessors", 0), "type", "VEC2", "POSITION accessor must be a FLOAT VEC3"),
            (("accessors", 0), "count", 4, "POSITION accessor extends outside its bufferView"),
            (("bufferViews", 0), "byteStride", 16, "POSITION accessor extends outside its bufferView"),
            (("bufferViews", 0), "byteStride", 8, "invalid POSITION bufferView byteStride"),
            (("bufferViews", 0), "byteStride", None, "invalid POSITION bufferView byteStride"),
        ):
            with self.subTest(path=path, key=key, value=value):
                self.write_glb_with(path, key, value)
                self.assert_rejected(self.slab, reason)

    def test_rejects_index_values_outside_the_position_accessor(self):
        for component, code in ((5121, "B"), (5123, "H"), (5125, "I")):
            document = gltf()
            accessor = document["accessors"][1]
            view = document["bufferViews"][1]
            accessor.update(componentType=component, count=30, byteOffset=4)
            view["byteOffset"] = len(POSITIONS) + 4
            triangle = struct.Struct(f"<3{code}")
            view["byteLength"] = 4 + 10 * triangle.size
            document["buffers"][0]["byteLength"] = view["byteOffset"] + view["byteLength"]
            prefix = POSITIONS + b"\xff" * 8 + triangle.pack(0, 1, 2) * 9
            with self.subTest(component=component):
                self.slab.write_bytes(glb(document, prefix + triangle.pack(0, 1, 2)))
                self.assertEqual(checker.check_kit(self.root), [])
                self.slab.write_bytes(glb(document, prefix + triangle.pack(0, 1, 3)))
                self.assert_rejected(self.slab, "index value 3 is out of range for 3 POSITION vertices")

    def test_requires_positive_integer_counts_on_both_accessors(self):
        for index, field in ((0, "POSITION"), (1, "indices")):
            reason = f"{field} accessor count must be a positive integer"
            for value in (0, -3, 3.0, True, "3"):
                with self.subTest(field=field, value=value):
                    self.write_glb_with(("accessors", index), "count", value)
                    self.assert_rejected(self.slab, reason)
            document = gltf()
            del document["accessors"][index]["count"]
            self.slab.write_bytes(glb(document))
            self.assert_rejected(self.slab, reason)

    def test_rejects_incomplete_nonindexed_triangle(self):
        document = gltf()
        del document["meshes"][0]["primitives"][0]["indices"]
        document["accessors"][0]["count"] = 2
        self.slab.write_bytes(glb(document))
        self.assert_rejected(self.slab, "TRIANGLES element count must be divisible by 3")

    def write_glb_with(self, path, key, value):
        document = target = gltf()
        for part in path:
            target = target[part]
        target[key] = value
        self.slab.write_bytes(glb(document))


if __name__ == "__main__":
    unittest.main()

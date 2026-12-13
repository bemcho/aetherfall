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


def glb(document):
    body = json.dumps(document).encode("utf-8")
    body += b" " * (-len(body) % 4)
    triangle = struct.pack("<9f3H2x", 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 2)
    return (
        struct.pack("<4sIII4s", b"glTF", 2, 28 + len(body) + len(triangle), len(body), b"JSON")
        + body + struct.pack("<I4s", len(triangle), b"BIN\x00") + triangle
    )


class CheckTableKitTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        for directory in (*checker.TIERS, "textures"):
            (self.root / directory).mkdir()
        for atlas, modules in checker.ATLAS_MODULES.items():
            for module in modules:
                for tier in checker.TIERS:
                    (self.root / tier / f"{module}.glb").write_bytes(glb(gltf(module, atlas)))
            for channel in checker.CHANNELS:
                # The preflight reads the fixed header only.
                header = b"\xabKTX 20\xbb\r\n\x1a\n" + bytes(68)
                (self.root / "textures" / f"{atlas}_{channel}.ktx2").write_bytes(header)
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

    def write_glb_with(self, path, key, value):
        document = target = gltf()
        for part in path:
            target = target[part]
        target[key] = value
        self.slab.write_bytes(glb(document))


if __name__ == "__main__":
    unittest.main()

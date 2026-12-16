"""Exercise the Table LFS checker with isolated files and Git responses."""

from contextlib import redirect_stderr, redirect_stdout
from hashlib import sha256
from io import StringIO
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import check_table_lfs as checker


GLB = b"glTFfixture"
KTX2 = b"\xabKTX 20\xbb\r\n\x1a\nfixture"
ATTRIBUTES = {"filter": "lfs", "diff": "lfs", "merge": "lfs", "text": "unset"}


def pointer(payload):
    return (
        "version https://git-lfs.github.com/spec/v1\n"
        f"oid sha256:{sha256(payload).hexdigest()}\n"
        f"size {len(payload)}\n"
    ).encode("ascii")


class CheckTableLfsTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.source = Path(scratch.name) / "source"
        self.kit = self.source / "assets/models/table"
        self.slab = Path("medium/slab.glb")
        self.texture = Path("textures/masonry_base.ktx2")
        self.pointers = {}
        self.attribute_overrides = {}

        for path in checker.inventory():
            payload = GLB if path.suffix == ".glb" else KTX2
            asset = self.kit / path
            asset.parent.mkdir(parents=True, exist_ok=True)
            asset.write_bytes(payload)
            self.pointers[self.index_path(path)] = pointer(payload)

        self.enterContext(patch.object(checker, "KIT_ROOT", self.kit))
        self.enterContext(patch.object(checker, "SOURCE_ROOT", self.source))
        self.enterContext(patch.object(checker.subprocess, "run", side_effect=self.git_fixture))

    def index_path(self, path):
        return (self.kit / path).relative_to(self.source).as_posix()

    def git_fixture(self, command, *, cwd, capture_output, check):
        self.assertEqual(cwd, self.source)
        self.assertTrue(capture_output and check)
        self.assertEqual(command[:2], ["git", "--no-lazy-fetch"])
        args = command[2:]
        if args[0] == "check-attr":
            divider = args.index("--")
            attributes = args[args.index("-z") + 1:divider]
            fields = []
            for path in args[divider + 1:]:
                for attr in attributes:
                    key = ("--cached" in args, path, attr)
                    value = self.attribute_overrides.get(key, ATTRIBUTES[attr])
                    fields.extend((path, attr, value))
            stdout = ("\0".join(fields) + "\0").encode("ascii")
        else:
            self.assertEqual(args[:2], ["cat-file", "blob"])
            self.assertTrue(args[2].startswith(":"))
            path = args[2][1:]
            if path not in self.pointers:
                raise subprocess.CalledProcessError(
                    128, command, stderr=f"fatal: path '{path}' is not in the index\n".encode(),
                )
            stdout = self.pointers[path]
        return subprocess.CompletedProcess(command, 0, stdout, b"")

    def invoke(self, *args):
        with redirect_stdout(StringIO()) as stdout, redirect_stderr(StringIO()) as stderr:
            status = checker.main(args)
        return status, stdout.getvalue(), stderr.getvalue()

    def assert_rejected(self, path, reason):
        status, stdout, stderr = self.invoke()
        self.assertEqual(status, 1)
        self.assertEqual(stdout, "")
        self.assertIn(f"{self.kit / path}: {reason}", stderr)

    def test_complete_local_inventory_passes(self):
        (self.kit / "textures/sky.ktx2").write_bytes(b"outside Task 3")
        status, stdout, stderr = self.invoke()
        self.assertEqual(status, 0, stderr)
        self.assertIn("60 GLBs, 6 KTX2 maps", stdout)
        self.assertEqual(stderr, "")

    def test_explicit_root_uses_source_git_index(self):
        extracted = self.source.parent / "extracted"
        self.kit.rename(extracted)
        status, stdout, stderr = self.invoke("--root", str(extracted))
        self.assertEqual(status, 0, stderr)
        self.assertIn(str(extracted), stdout)
        (extracted / self.texture).unlink()
        status, _, stderr = self.invoke("--root", str(extracted))
        self.assertEqual(status, 1)
        self.assertIn(f"{extracted / self.texture}: missing required asset", stderr)

    def test_attributes_must_match_in_checkout_and_index(self):
        for cached, path in ((False, self.slab), (True, self.texture)):
            for attr, expected in ATTRIBUTES.items():
                with self.subTest(cached=cached, path=path, attr=attr):
                    self.attribute_overrides[(cached, self.index_path(path), attr)] = "unspecified"
                    location = "indexed" if cached else "checkout"
                    self.assert_rejected(
                        path, f"{location} attribute {attr} is 'unspecified', expected {expected!r}",
                    )
                    self.attribute_overrides.clear()

    def test_missing_indexed_pointer(self):
        del self.pointers[self.index_path(self.texture)]
        self.assert_rejected(self.texture, "cannot read indexed LFS pointer")

    def test_malformed_and_noncanonical_indexed_pointers(self):
        canonical = pointer(GLB)
        for malformed in (
            GLB,
            canonical.replace(b"sha256:", b"sha1:"),
            canonical.replace(b"\n", b"\r\n"),
            canonical.rstrip(b"\n"),
            canonical.replace(b"size ", b"size 0"),
            canonical + b"\n",
        ):
            with self.subTest(pointer=malformed):
                self.pointers[self.index_path(self.slab)] = malformed
                self.assert_rejected(self.slab, "expected a canonical three-line Git LFS pointer in the index")

    def test_absent_asset(self):
        (self.kit / self.slab).unlink()
        self.assert_rejected(self.slab, "missing required asset")

    def test_pointer_stub(self):
        (self.kit / self.texture).write_bytes(pointer(KTX2))
        self.assert_rejected(self.texture, "unhydrated Git LFS pointer")

    def test_incorrect_magic_even_when_identity_matches(self):
        for path, payload, kind in ((self.slab, GLB, "GLB"), (self.texture, KTX2, "KTX2")):
            with self.subTest(path=path):
                wrong = b"?" + payload[1:]
                (self.kit / path).write_bytes(wrong)
                self.pointers[self.index_path(path)] = pointer(wrong)
                self.assert_rejected(path, f"expected {kind} magic bytes")
                (self.kit / path).write_bytes(payload)
                self.pointers[self.index_path(path)] = pointer(payload)

    def test_incorrect_byte_length(self):
        (self.kit / self.texture).write_bytes(KTX2 + b"extra")
        self.assert_rejected(self.texture, "byte length mismatch")

    def test_same_size_corruption_after_first_chunk(self):
        payload = GLB + bytes(1024 * 1024)
        self.pointers[self.index_path(self.slab)] = pointer(payload)
        (self.kit / self.slab).write_bytes(payload[:-1] + b"!")
        self.assert_rejected(self.slab, "SHA-256 mismatch")


if __name__ == "__main__":
    unittest.main()

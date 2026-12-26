"""Small embedded maps stand in for the private figure at the gate."""

import io
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from PIL import Image

from check_city_full_release import (
    BC7_SRGB, BC7_UNORM, embedded_bytes, glb_chunks, ktx2_format, ktx2_header,
)
from test_city_full_release import packed_glb


PACK = Path(__file__).with_name("pack_figure.sh")


def actor():
    stream = io.BytesIO()
    Image.new("RGB", (16, 16), (90, 130, 244)).save(stream, "JPEG")
    jpeg = stream.getvalue()
    binary = bytearray()
    views = []
    for data in (jpeg, b"pose", jpeg, b"skin", jpeg):
        views.append(dict(buffer=0, byteOffset=len(binary), byteLength=len(data)))
        binary.extend(data)
        binary.extend(b"\0" * (-len(binary) % 4))
    doc = dict(
        asset=dict(version="2.0"), buffers=[dict(byteLength=len(binary))],
        bufferViews=views, animations=[dict(name="Walk"), dict(name="Idle")],
        images=[dict(bufferView=i, mimeType="image/jpeg") for i in (0, 2, 4)],
        textures=[dict(source=i) for i in (2, 0, 1)],
        materials=[dict(normalTexture=dict(index=1), pbrMetallicRoughness=dict(
            baseColorTexture=dict(index=0), metallicRoughnessTexture=dict(index=2)))],
    )
    return packed_glb(doc, bytes(binary))


class PackFigure(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.source = Path(folder.name) / "original.glb"
        self.output = Path(folder.name) / "figures" / "actor.glb"
        self.source.write_bytes(actor())

    def run_pack(self, target):
        return subprocess.run([PACK, self.source, target], capture_output=True, text=True)

    @unittest.skipUnless(shutil.which("ctt"), "requires the city texture encoder")
    def test_packs_by_material_slot_and_preserves_pose_and_skin(self):
        result = self.run_pack(self.output)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.source.read_bytes(), actor())
        doc, binary = glb_chunks(self.output.read_bytes(), "actor")
        self.assertEqual(len(binary), doc["buffers"][0]["byteLength"])
        self.assertEqual(doc["animations"], [{"name": "Walk"}, {"name": "Idle"}])
        for i, original in ((1, b"pose"), (3, b"skin")):
            self.assertEqual(embedded_bytes(doc, binary, dict(bufferView=i)), original)
        for image, fmt in zip(doc["images"], (BC7_UNORM, BC7_UNORM, BC7_SRGB), strict=True):
            self.assertEqual(image["mimeType"], "image/ktx2")
            raw = embedded_bytes(doc, binary, image)
            self.assertEqual(ktx2_format(raw, "actor"), fmt)
            self.assertEqual(ktx2_header(raw, "actor").levels, 5)

    def test_never_packs_over_the_input(self):
        result = self.run_pack(self.source)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.source.read_bytes(), actor())

    def test_damage_keeps_the_last_good_copy(self):
        self.output.parent.mkdir()
        self.output.write_bytes(b"good")
        self.source.write_bytes(actor()[:-1])
        result = self.run_pack(self.output)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.output.read_bytes(), b"good")

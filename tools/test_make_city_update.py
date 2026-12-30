"""Use tiny sealed releases. The real upgrade is checked separately before publishing."""

import hashlib
import json
from pathlib import Path
import tempfile
import unittest
import zipfile

import make_city_update as update


def digest(blob):
    return hashlib.sha256(blob).hexdigest()


def city(folder, payload):
    folder.mkdir()
    seal = {"release": folder.name}
    for part in ("city", "gardens", "greenhouse", "walk"):
        root = folder / part
        root.mkdir()
        lines = []
        for path, data in sorted(payload.items()):
            if not path.startswith(part + "/"):
                continue
            dest = folder / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(data)
            lines.append(f"{digest(data)}  {path[len(part) + 1:]}\n")
        sums = "".join(lines).encode()
        (root / "SHA256SUMS").write_bytes(sums)
        seal[part + "_sums"] = digest(sums)
    (folder / "SEAL.json").write_text(json.dumps(seal))
    return folder


class CityUpdate(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        shared = {"gardens/plant.ktx2": b"tree", "greenhouse/roof.glb": b"roof",
                  "walk/figures/m04-moves.glb": b"moves"}
        self.old = city(self.root / "release-example-r1",
                        shared | {"city/road.glb": b"road", "city/gone.glb": b"gone"})
        self.new = city(self.root / "release-example-r2",
                        shared | {"city/road.glb": b"stairs", "walk/figures/Tidewarden-Bevy.glb": b"actor"})
        self.out = self.root / "pack"

    def test_only_new_and_changed_payloads_travel_with_all_control_files(self):
        line = update.make(self.old, self.new, self.out)
        src, dest, name, size, total = line.split()
        self.assertEqual((src, dest, name), (self.old.name, self.new.name, "aetherfall-city-r1-to-r2.zip"))
        patch = self.out / name
        self.assertEqual((int(size), total), (patch.stat().st_size, digest(patch.read_bytes())))
        expected = {"SEAL.json", "city/road.glb", "walk/figures/Tidewarden-Bevy.glb"}
        expected.update(f"{p}/SHA256SUMS" for p in ("city", "gardens", "greenhouse", "walk"))
        with zipfile.ZipFile(patch) as archive:
            self.assertCountEqual(archive.namelist(), [f"{dest}/{p}" for p in expected])
            for path in expected:
                self.assertEqual(archive.read(f"{dest}/{path}"), (self.new / path).read_bytes())
        self.assertEqual(update.make(self.old, self.new, self.root / "repeat"), line)
        with self.assertRaises(FileExistsError):
            update.make(self.old, self.new, self.out)

    def test_bad_inputs_never_publish_an_update(self):
        for item in (self.old / "city/road.glb", self.new / "walk/SHA256SUMS",
                     self.new / "city/road.glb", self.new / "gardens/plant.ktx2"):
            with self.subTest(path=item):
                original = item.read_bytes()
                item.write_bytes(b"damaged")
                with self.assertRaises(ValueError):
                    update.make(self.old, self.new, self.out)
                self.assertEqual(list(self.out.glob("*.zip")), [])
                item.write_bytes(original)

    def test_extra_files_and_symlinks_are_refused(self):
        extra = self.new / "notes"
        extra.write_bytes(b"private")
        with self.assertRaises(ValueError):
            update.make(self.old, self.new, self.out)
        extra.unlink()
        item = self.new / "gardens/plant.ktx2"
        item.unlink()
        item.symlink_to(self.old / "gardens/plant.ktx2")
        with self.assertRaises(ValueError):
            update.make(self.old, self.new, self.out)

    def test_cannot_use_the_same_release_as_both_ends(self):
        with self.assertRaises(ValueError):
            update.make(self.old, self.old, self.out)


if __name__ == "__main__":
    unittest.main()

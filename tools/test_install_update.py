"""Exercise the city upgrade through the actual shell scripts and a local HTTP server."""

import hashlib
import os
import shutil
import subprocess
import unittest
import zipfile

from make_city_update import make
from test_install import ARCHIVE, FILES, Installation, RELEASE
from test_make_city_update import city


def contents(folder):
    return {p.relative_to(folder): p.read_bytes() for p in folder.rglob("*") if p.is_file()}


class IncrementalInstall(Installation):
    def setUp(self):
        super().setUp()
        self.data.mkdir(parents=True)
        payload = {f"{part}/{name}": blob for part, files in FILES.items() for name, blob in files.items()}
        payload["greenhouse/roof.glb"] = b"roof"
        previous = payload | {"city/removed.glb": b"old", "city/modules/wall.glb": b"stone"}
        del previous["walk/figures/Tidewarden-Bevy.glb"]
        self.old = city(self.data / "release-test-r8", previous)
        self.new = city(self.scratch / RELEASE, payload)
        full = self.scratch / ARCHIVE
        with zipfile.ZipFile(full, "w") as archive:
            for name, blob in contents(self.new).items():
                archive.writestr(f"{RELEASE}/{name}", blob)
        self.archive = self.server.files[ARCHIVE] = full.read_bytes()
        self.write_list(self.checkout, [(ARCHIVE, self.archive)])
        self.row = make(self.old, self.new, self.scratch / "updates")
        self.patch = self.scratch / "updates" / self.row.split()[2]
        self.listing = self.checkout / "tools/city_updates.txt"
        self.listing.write_text(f"# from to file bytes sha256\r\n\r\n{self.row}\r\n")
        self.server.files[self.patch.name] = self.patch.read_bytes()

    def manual(self, archive):
        return subprocess.run(["sh", self.checkout / "tools/install_city.sh", archive],
                              env=self.environment, capture_output=True, text=True, timeout=15)

    def test_only_the_update_is_downloaded_and_the_target_is_exact_and_independent(self):
        (self.old / "extra file").write_bytes(b"keep")
        before = contents(self.old)
        self.assert_done(self.install())
        self.assertEqual(self.server.requests, [(self.patch.name, None)])
        self.assertEqual(contents(self.city), contents(self.new))
        self.assertEqual(contents(self.old), before)
        self.assertFalse(os.path.samefile(self.old / "city/table city.ron", self.city / "city/table city.ron"))
        self.assert_done(self.install())
        self.assertEqual(len(self.server.requests), 1)

    def test_fresh_home_uses_the_full_download(self):
        shutil.rmtree(self.old)
        self.assert_done(self.install())
        self.assertEqual(self.server.requests, [(ARCHIVE, None)])
        self.assert_city_installed()

    def test_local_full_archive_wins_over_the_network(self):
        (self.home / "Downloads" / ARCHIVE).write_bytes(self.archive)
        self.assert_done(self.install())
        self.assertEqual(self.server.requests, [])
        self.assert_city_installed()

    def test_cached_update_and_offline_install_work_without_full_zip(self):
        (self.home / "Downloads" / self.patch.name).write_bytes(self.patch.read_bytes())
        self.assert_done(self.install())
        self.assertEqual(self.server.requests, [])
        self.assertEqual(contents(self.city), contents(self.new))

    def test_damaged_base_falls_back_to_full_without_editing_it(self):
        (self.old / "gardens/garden-layout.json").write_bytes(b"damaged")
        before = contents(self.old)
        run = self.install()
        self.assert_done(run)
        self.assertIn("full city", run.output)
        self.assertEqual(self.server.requests[-1], (ARCHIVE, None))
        self.assert_city_installed()
        self.assertEqual(contents(self.old), before)
        self.assertEqual(list(self.data.glob(".install-city.*")), [])

    def test_partial_download_resumes_the_small_archive(self):
        self.download.parent.mkdir()
        (self.download.parent / (self.patch.name + ".part")).write_bytes(self.patch.read_bytes()[:31])
        self.assert_done(self.install())
        self.assertEqual(self.server.requests, [(self.patch.name, "bytes=31-")])
        self.assertEqual(contents(self.city), contents(self.new))

    def test_a_nearly_complete_full_download_can_be_cheaper(self):
        pieces = self.release_in_pieces()
        self.download.parent.mkdir()
        first, last = pieces
        (self.download.parent / first).write_bytes(pieces[first])
        (self.download.parent / (last + ".part")).write_bytes(pieces[last][:-10])
        self.assert_done(self.install())
        self.assertEqual(self.server.requests, [(last, f"bytes={len(pieces[last]) - 10}-")])
        self.assertEqual(contents(self.city), contents(self.new))

    def test_manual_update_will_not_import_a_linked_tree_or_a_broken_base(self):
        original = self.old / "gardens"
        target = self.scratch / "outside"
        original.rename(target)
        original.symlink_to(target, target_is_directory=True)
        run = self.manual(self.patch)
        self.assertNotEqual(run.returncode, 0)
        self.assertFalse(self.city.exists())
        self.assertTrue(original.is_symlink())
        original.unlink()
        run = self.manual(self.patch)
        self.assertNotEqual(run.returncode, 0)
        self.assertFalse(self.city.exists())
        self.assertEqual(list(self.data.glob(".install-city.*")), [])

    def test_unlisted_path_cannot_escape_the_target(self):
        with zipfile.ZipFile(self.patch, "a") as z:
            z.writestr(f"{RELEASE}/../extra", b"unwanted")
        self.listing.write_text(" ".join(self.row.split()[:3]) +
                                f" {self.patch.stat().st_size} {hashlib.sha256(self.patch.read_bytes()).hexdigest()}\n")
        run = self.manual(self.patch)
        self.assertNotEqual(run.returncode, 0)
        self.assertFalse(self.city.exists())
        self.assertFalse((self.data / "extra").exists())

    def test_unlisted_file_in_update_is_refused_even_inside_the_target(self):
        with zipfile.ZipFile(self.patch, "a") as z:
            z.writestr(f"{RELEASE}/city/extra", b"unwanted")
        self.listing.write_text(" ".join(self.row.split()[:3]) +
                                f" {self.patch.stat().st_size} {hashlib.sha256(self.patch.read_bytes()).hexdigest()}\n")
        run = self.manual(self.patch)
        self.assertNotEqual(run.returncode, 0)
        self.assertFalse(self.city.exists())

    def test_manual_update_must_match_the_pinned_archive(self):
        self.patch.write_bytes(self.patch.read_bytes() + b"bad")
        run = self.manual(self.patch)
        self.assertNotEqual(run.returncode, 0)
        self.assertFalse(self.city.exists())
        self.assertIn("checksum", run.stderr)

    def test_update_for_another_release_is_not_selected(self):
        self.listing.write_text(self.row.replace(RELEASE, "release-test-r7") + "\n")
        self.assert_done(self.install())
        self.assertEqual(self.server.requests, [(ARCHIVE, None)])


if __name__ == "__main__":
    unittest.main()

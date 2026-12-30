"""Install small archives with tools/install_city.sh into scratch homes."""

import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "tools/install_city.sh"
CITY_SOURCE = ROOT / "crates/aetherfall/src/home/art/city.rs"
RELEASE = re.search(r'folder_in_data: "([^"/]+)/city"', CITY_SOURCE.read_text())[1]
FILES = {"city": {"table city.ron": b"table", "modules/wall.glb": b"wall"},
         "gardens": {"garden-layout.json": b"{}"},
         "walk": {"figures/Tidewarden-Bevy.glb": b"surveyor", "figures/m04-moves.glb": b"moves"}}


LATER_FILES = {"greenhouse": {"greenhouse.glb": b"glass"},
               "walk": FILES["walk"] | {"square.solid": b"paving", "figures/walker.glb": b"figure"}}


def write_archive(path, release=RELEASE, damaged=None, parts=FILES):
    with zipfile.ZipFile(path, "w") as archive:
        def add(name, data, mode=0o100444):
            entry = zipfile.ZipInfo(f"{release}/{name}")
            entry.create_system = 3
            entry.external_attr = mode << 16
            archive.writestr(entry, data)

        for part, files in parts.items():
            add(f"{part}/", b"", 0o040555)
            for name, data in files.items():
                add(f"{part}/{name}", b"other" if name == damaged else data)
            add(f"{part}/SHA256SUMS", "".join(
                f"{hashlib.sha256(data).hexdigest()}  {name}\n" for name, data in files.items()))


class InstallCity(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.home = Path(scratch.name) / "a home"
        self.downloads = self.home / "Downloads"
        self.downloads.mkdir(parents=True)
        self.archive = self.downloads / f"aetherfall-city-{RELEASE.rsplit('-', 1)[1]}.zip"
        self.data = self.home / ".local/share/aetherfall"

    def install(self, *arguments, system=None, shell=("sh",), **environment):
        variables = {name: value for name, value in os.environ.items() if name != "XDG_DATA_HOME"}
        variables |= {"HOME": str(self.home)} | environment
        if system:
            programs = self.home / "bin"
            programs.mkdir()
            (programs / "uname").write_text(f"#!/bin/sh\necho {system}\n")
            (programs / "uname").chmod(0o755)
            variables["PATH"] = f"{programs}{os.pathsep}{variables['PATH']}"
        return subprocess.run([*shell, str(SCRIPT), *map(str, arguments)], env=variables,
                              capture_output=True, text=True, check=False)

    def assert_installed(self, run, data):
        self.assertEqual(run.returncode, 0, run.stderr)
        for part, files in FILES.items():
            for name, content in files.items():
                self.assertEqual((data / RELEASE / part / name).read_bytes(), content)
        self.assertEqual([entry.name for entry in data.iterdir()], [RELEASE])

    def assert_refused(self, run, message):
        self.assertEqual(run.returncode, 1, run.stdout)
        self.assertIn(message, run.stderr)

    def test_the_archive_in_downloads_goes_to_the_linux_folder(self):
        write_archive(self.archive)
        self.assert_installed(self.install(), self.data)

    @unittest.skipUnless(shutil.which("busybox"), "BusyBox is not installed")
    def test_busybox_sh_finds_the_full_unzip_on_path(self):
        write_archive(self.archive)
        self.assert_installed(self.install(shell=("busybox", "sh")), self.data)

    def test_an_unzip_without_zipinfo_is_reported_before_unpacking(self):
        write_archive(self.archive)
        programs = self.home / "bin"
        programs.mkdir()
        unpack = programs / "unzip"
        unpack.write_text("#!/bin/sh\nexit 1\n")
        unpack.chmod(0o755)
        run = self.install(PATH=f"{programs}{os.pathsep}{os.environ['PATH']}")
        self.assert_refused(run, "unzip with -Z")
        self.assertFalse(self.data.exists())

    def test_unzip_only_needs_to_list_and_extract_the_archive(self):
        write_archive(self.archive)
        programs = self.home / "bin"
        programs.mkdir()
        unpack = programs / "unzip"
        unpack.write_text('''#!/bin/sh
case "$1" in
    -Z1|-q) exec "$REAL_UNZIP" "$@" ;;
    *) exit 1 ;;
esac
''')
        unpack.chmod(0o755)
        run = self.install(PATH=f"{programs}{os.pathsep}{os.environ['PATH']}",
                           REAL_UNZIP=shutil.which("unzip"))
        self.assert_installed(run, self.data)

    def test_a_named_archive_goes_to_the_mac_folder(self):
        archive = self.home / "my city.zip"
        write_archive(archive)
        run = self.install(archive, system="Darwin")
        self.assert_installed(run, self.home / "Library/Application Support/aetherfall")

    def test_xdg_data_home_counts_only_when_absolute(self):
        write_archive(self.archive)
        self.assert_installed(self.install(XDG_DATA_HOME="relative"), self.data)
        elsewhere = self.home / "elsewhere"
        self.assert_installed(self.install(XDG_DATA_HOME=str(elsewhere)), elsewhere / "aetherfall")

    def test_a_second_run_changes_nothing_and_needs_no_archive(self):
        write_archive(self.archive)
        self.install()
        self.archive.unlink()
        run = self.install()
        self.assert_installed(run, self.data)
        self.assertIn("already installed", run.stdout)

    def test_a_changed_installed_city_is_named_and_left_alone(self):
        write_archive(self.archive)
        self.install()
        changed = self.data / RELEASE / "city/modules/wall.glb"
        changed.chmod(0o644)
        changed.write_bytes(b"mine")
        self.assert_refused(self.install(), "incomplete or changed")
        self.assertEqual(changed.read_bytes(), b"mine")

    def test_a_damaged_archive_installs_nothing(self):
        write_archive(self.archive, damaged="modules/wall.glb")
        self.assert_refused(self.install(), "the archive is damaged")
        self.assertEqual(list(self.data.iterdir()), [])

    def test_the_greenhouse_and_the_walk_are_checked_where_they_have_a_list(self):
        for damaged in ("greenhouse.glb", "square.solid", "figures/walker.glb"):
            with self.subTest(damaged=damaged):
                write_archive(self.archive, damaged=damaged, parts=FILES | LATER_FILES)
                self.assert_refused(self.install(), "the archive is damaged")
        write_archive(self.archive, parts=FILES | LATER_FILES)
        self.assert_installed(self.install(), self.data)
        self.assertEqual((self.data / RELEASE / "walk/square.solid").read_bytes(), b"paving")

    def test_a_greenhouse_without_a_list_is_installed(self):
        write_archive(self.archive)
        with zipfile.ZipFile(self.archive, "a") as archive:
            archive.writestr(f"{RELEASE}/greenhouse/greenhouse.glb", b"glass")
        self.assert_installed(self.install(), self.data)

    def test_a_city_without_the_surveyor_or_its_motion_set_is_incomplete(self):
        for missing in FILES["walk"]:
            with self.subTest(missing=missing):
                walk = {name: data for name, data in FILES["walk"].items() if name != missing}
                write_archive(self.archive, parts=FILES | {"walk": walk})
                self.assert_refused(self.install(), "the archive is damaged")
                self.assertFalse((self.data / RELEASE).exists())

    def test_the_gardens_must_have_their_list(self):
        write_archive(self.archive, parts={"city": FILES["city"]})
        self.assert_refused(self.install(), "the archive is damaged")

    def test_a_held_lock_is_named_and_nothing_is_unpacked(self):
        write_archive(self.archive)
        lock = self.data / ".install-lock"
        lock.mkdir(parents=True)
        run = self.install()
        self.assert_refused(run, str(lock))
        self.assertIn(f"{self.data}/.install-city.*", run.stderr)
        self.assertEqual(list(self.data.iterdir()), [lock])

    def test_the_city_of_another_version_is_refused(self):
        write_archive(self.archive, release="release-2c4e6706-r1")
        self.assert_refused(self.install(), f"does not hold {RELEASE}")
        self.assertFalse(self.data.exists())

    def test_a_missing_archive_is_named(self):
        self.assert_refused(self.install(), str(self.archive))


if __name__ == "__main__":
    unittest.main()

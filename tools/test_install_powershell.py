"""Exercise the Windows installers with fake commands, a private checkout and small cities."""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest
import zipfile


POWERSHELL = shutil.which("pwsh") or shutil.which("powershell.exe")
INSTALLER = Path(__file__).resolve().parents[1] / "install.ps1"
CITY_INSTALLER = INSTALLER.parent / "tools/install_city.ps1"

CHECK = r"""
param([string]$Installer)
$errors = $null
$ErrorActionPreference = 'Stop'
$ast = [System.Management.Automation.Language.Parser]::ParseFile($Installer, [ref]$null, [ref]$errors)
if ($errors) { throw $errors }
# Import functions only, so this test cannot trigger the installer or its downloads.
foreach ($node in $ast.EndBlock.Statements) {
    if ($node -is [System.Management.Automation.Language.FunctionDefinitionAst]) {
        . ([scriptblock]::Create($node.Extent.Text))
    }
}
function Assert($Condition, $Message) { if (-not $Condition) { throw $Message } }
function git { $global:LASTEXITCODE = 0; if ($args[0] -eq 'rev-parse') { 'same-revision' } }
function rustc {
    $global:LASTEXITCODE = 0
    if ($args -contains '-vV') { "rustc $script:version"; 'host: x86_64-pc-windows-msvc' }
    elseif ($args -contains 'target-cpus') { " native - CPU (currently $script:cpu)." }
    elseif ($script:noNative) { $global:LASTEXITCODE = 1 }
    else { "target_feature=$script:feature" }
}
function Get-CimInstance { [pscustomobject]@{ FreePhysicalMemory = 4MB } }
function Say-RoomForTheBuild {}
function cargo {
    $script:builds += [pscustomobject]@{
        Command = $args -join ' '
        Flags = $env:CARGO_BUILD_RUSTFLAGS
        Custom = $env:RUSTFLAGS
        Jobs = $env:CARGO_BUILD_JOBS
        Units = $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS
    }
    if ($script:fail) { $global:LASTEXITCODE = 101; return }
    $folder = Join-Path $env:CARGO_TARGET_DIR release
    New-Item -ItemType Directory -Force -Path $folder | Out-Null
    Set-Content -LiteralPath (Join-Path $folder 'aetherfall.exe') -Value 'test'
    $global:LASTEXITCODE = 0
}
$builds = @()
$version = 'one'
$cpu = 'first'
$feature = 'avx2'
$Portable = $false
$root = "$PWD"
$env:CARGO_TARGET_DIR = 'original'
Build-Game $root
Build-Game $root
Assert ($builds.Count -eq 1) 'unchanged release rebuilt'
Assert ($builds[0].Command -eq 'build --release -p aetherfall --all-features') 'missing game features'
Assert ($builds[0].Flags -match 'target-cpu=native') 'missing native flag'
Assert ($builds[0].Jobs -eq [Math]::Min(2, [Environment]::ProcessorCount)) 'multicore job limit missing'
Assert ($builds[0].Units -eq '8' -and !$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS) 'parallel codegen missing or leaked'
Assert ($env:CARGO_TARGET_DIR -eq 'original' -and !$env:CARGO_BUILD_RUSTFLAGS) 'leaked build environment'
$cpu = 'second'
Build-Game $root
$feature = 'fma'
Build-Game $root
$version = 'two'
Build-Game $root
Assert (($builds.Flags | Select-Object -Unique).Count -eq 4) 'stale CPU or compiler fingerprint'
$Portable = $true
Build-Game $root
Assert ($builds.Count -eq 5 -and !$builds[-1].Flags) 'portable build reused a native program'
$Portable = $false
$noNative = $true
Build-Game $root
Assert (!$builds[-1].Flags) 'failed probe enabled native instructions'
$noNative = $false
$env:RUSTFLAGS = '-Copt-level=2'
$env:CARGO_BUILD_JOBS = '2'
Build-Game $root
Assert ($builds[-1].Custom -eq $env:RUSTFLAGS -and !$builds[-1].Flags -and $builds[-1].Jobs -eq 2) 'custom flags changed'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '4'
Build-Game $root
Assert ($builds[-1].Units -eq '4' -and $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS -eq '4') 'codegen override ignored'
Remove-Item Env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS
Remove-Item Env:RUSTFLAGS
$env:CARGO_BUILD_TARGET = 'aarch64-pc-windows-msvc'
$rejected = $false
try { Build-Game $root } catch { $rejected = $_.Exception.Message -like '*CARGO_BUILD_TARGET*' }
Assert $rejected 'a target build could reuse the old host binary'
Remove-Item Env:CARGO_BUILD_TARGET
$fail = $true
$failed = $false
try { Build-Game $root } catch { $failed = $true }
Assert ($failed -and !$env:CARGO_BUILD_RUSTFLAGS -and $env:CARGO_TARGET_DIR -eq 'original') 'failed build leaked flags or succeeded'
$fail = $false
$before = $builds.Count
Set-Content -LiteralPath (Join-Path $root 'target/release/.install-sh') -Value '' -NoNewline
Build-Game $root
Assert ($builds.Count -eq $before + 1) 'an empty note of the last build kept the game from being built'
"""


@unittest.skipUnless(POWERSHELL, "PowerShell is unavailable")
class WindowsBuild(unittest.TestCase):
    def test_city_requires_the_surveyor_and_its_movement_set(self):
        from test_install_city import FILES, RELEASE, ROOT, write_archive

        with tempfile.TemporaryDirectory(prefix="city install ") as tmp:
            archive = Path(tmp) / "city.zip"
            env = dict(os.environ, APPDATA=tmp, POWERSHELL_TELEMETRY_OPTOUT="1")
            folder = Path(tmp) / "aetherfall" / RELEASE

            def install():
                return subprocess.run(
                    [POWERSHELL, "-NoProfile", "-NonInteractive", "-File",
                     str(ROOT / "tools/install_city.ps1"), str(archive)],
                    env=env, capture_output=True, text=True, timeout=45)

            for missing in FILES["walk"]:
                with self.subTest(missing=missing):
                    walk = {name: data for name, data in FILES["walk"].items() if name != missing}
                    write_archive(archive, parts=FILES | {"walk": walk})
                    run = install()
                    self.assertNotEqual(run.returncode, 0)
                    self.assertIn("archive is damaged", run.stderr)
                    self.assertFalse(folder.exists())
            write_archive(archive)
            run = install()
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
            for name, data in FILES["walk"].items():
                self.assertEqual((folder / "walk" / name).read_bytes(), data)

    def test_build_cache_portable_mode_and_environment(self):
        with tempfile.TemporaryDirectory(prefix="game build ") as tmp:
            script = Path(tmp) / "check.ps1"
            script.write_text(CHECK, encoding="utf-8")
            env = {k: v for k, v in os.environ.items()
                   if not k.startswith(("CARGO_", "RUSTFLAGS"))}
            env["POWERSHELL_TELEMETRY_OPTOUT"] = "1"
            run = subprocess.run([POWERSHELL, "-NoProfile", "-NonInteractive",
                                  "-File", str(script), str(INSTALLER)],
                                 cwd=tmp, env=env, capture_output=True, text=True, timeout=45)
            self.assertEqual(run.returncode, 0, run.stdout + run.stderr)


OLD, NEW = "release-test-r1", "release-test-r2"
WHOLE, UPDATE = "aetherfall-city-r2.zip", "aetherfall-city-r1-to-r2.zip"
WALKER = {"figures/Tidewarden-Bevy.glb": b"surveyor", "figures/m04-moves.glb": b"moves"}
OLD_CITY = {"city": {"table city.ron": b"old table", "modules/wall.glb": b"wall", "modules/gone.glb": b"gone"},
            "gardens": {"garden-layout.json": b"{}"}, "greenhouse": {"house.glb": b"glass"}, "walk": WALKER}
NEW_CITY = {"city": {"table city.ron": b"new table", "modules/wall.glb": b"wall", "modules/stair.glb": b"stair"},
            "gardens": {"garden-layout.json": b"{}"}, "greenhouse": {"house.glb": b"glass"}, "walk": WALKER}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def city_files(parts, seal):
    """Every file of a release by its path, with the lists and the seal."""
    files = {f"{part}/{name}": data for part, names in parts.items() for name, data in names.items()}
    for part, names in parts.items():
        files[f"{part}/SHA256SUMS"] = "".join(
            f"{digest(data)}  {name}\n" for name, data in names.items()).encode()
    return files | {"SEAL.json": seal}


OLD_FILES, NEW_FILES = city_files(OLD_CITY, b"old seal"), city_files(NEW_CITY, b"new seal")
UPDATE_FILES = {name: data for name, data in NEW_FILES.items()
                if name.endswith("SHA256SUMS") or OLD_FILES.get(name) != data}


def write_zip(path, files, folder=NEW, links=()):
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, data in files.items():
            entry = zipfile.ZipInfo(f"{folder}/{name}")
            entry.create_system = 3
            entry.external_attr = (0o120777 if name in links else 0o100444) << 16
            archive.writestr(entry, data)


def list_line(path):
    return f"{path.name} {path.stat().st_size} {digest(path.read_bytes())}"


def contents(folder):
    return {path.relative_to(folder).as_posix(): path.read_bytes()
            for path in sorted(folder.rglob("*")) if path.is_file()}


# Runs Install-City of the real install.ps1. The city installer runs for real too; only the server
# is a folder. BREAK_AFTER names how many bytes arrive before the connection stops.
DOWNLOAD = r"""
param([string]$Installer, [string]$Root, [string]$PowerShell, [string]$Server)
$ErrorActionPreference = 'Stop'
$ast = [System.Management.Automation.Language.Parser]::ParseFile($Installer, [ref]$null, [ref]$null)
foreach ($node in $ast.EndBlock.Statements) {
    if ($node -is [System.Management.Automation.Language.FunctionDefinitionAst]) {
        . ([scriptblock]::Create($node.Extent.Text))
    }
}
function powershell.exe { & $PowerShell @args }
function curl.exe {
    $url = $args[-1]
    $part = $args[[array]::IndexOf($args, '--output') + 1]
    $source = Join-Path $Server $url.Split('/')[-1]
    $start = Get-Size $part
    Write-Host "GET $($url.Split('/')[-1]) from $start"
    Write-Host "URL $url"
    if (-not (Test-Path -LiteralPath $source)) { $global:LASTEXITCODE = 22; return '404' }
    $bytes = [IO.File]::ReadAllBytes($source)
    $end = $bytes.Length
    if ($env:BREAK_AFTER) { $end = [int]$env:BREAK_AFTER }
    $output = [IO.File]::Open($part, 'Append')
    try { $output.Write($bytes, $start, $end - $start) }
    finally { $output.Dispose() }
    $global:LASTEXITCODE = if ($env:BREAK_AFTER) { 18 } else { 0 }
    return '200'
}
$cityFolder = & (Join-Path $Root 'tools/install_city.ps1') -Target
Install-City $Root (Read-ArchiveList $Root) $cityFolder
"""


class CityCase(unittest.TestCase):
    """A game that needs r2, a player who has r1, and a folder that stands for the server."""

    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="city step ")
        self.addCleanup(scratch.cleanup)
        self.home = Path(scratch.name)
        self.root = self.home / "the game"
        source = self.root / "crates/aetherfall/src/home/art/city.rs"
        source.parent.mkdir(parents=True)
        source.write_text(f'    folder_in_data: "{NEW}/city",\n')
        (self.root / "tools").mkdir()
        shutil.copy(CITY_INSTALLER, self.root / "tools")
        self.server = self.home / "server"
        self.server.mkdir()
        self.update = self.server / UPDATE
        self.data = self.home / "aetherfall"
        self.old = self.data / OLD
        self.write_old_city()
        (self.data / "home").mkdir()
        (self.data / "home/save.ron").write_bytes(b"my month")
        self.publish_update(UPDATE_FILES)

    def write_old_city(self):
        for name, data in OLD_FILES.items():
            path = self.old / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)

    def publish_update(self, files, **options):
        write_zip(self.update, files, **options)
        self.list_updates(f"{OLD} {NEW} {list_line(self.update)}")

    def list_updates(self, *lines):
        (self.root / "tools/city_updates.txt").write_text("\n".join(["# FROM TO NAME SIZE SHA256", "", *lines, ""]))

    def publish_whole(self, name=WHOLE, files=NEW_FILES, folder=NEW, lines=()):
        """The whole city in two pieces, as the real one is published."""
        whole = self.home / name
        write_zip(whole, files, folder=folder)
        data = whole.read_bytes()
        pieces = [self.server / f"{name}.{number}" for number in (1, 2)]
        pieces[0].write_bytes(data[:700])
        pieces[1].write_bytes(data[700:])
        self.archive_lines = [*lines, "unpacked-bytes 5000", "margin-bytes 1000", *map(list_line, [whole, *pieces])]
        self.list_archive(self.archive_lines)
        return whole

    def list_archive(self, lines):
        (self.root / "tools/city_archive.txt").write_text("\n".join([*lines, ""]))

    def run_script(self, script, *arguments, **environment):
        env = dict(os.environ, HOME=str(self.home), USERPROFILE=str(self.home), APPDATA=str(self.home),
                   POWERSHELL_TELEMETRY_OPTOUT="1", NO_COLOR="1")
        env.pop("AETHERFALL_CITY_URL", None)
        env |= environment
        return subprocess.run([POWERSHELL, "-NoProfile", "-NonInteractive", "-File", str(script),
                               *map(str, arguments)], env=env, cwd=self.home,
                              capture_output=True, text=True, timeout=60)

    def apply(self, archive=None):
        return self.run_script(self.root / "tools/install_city.ps1", archive or self.update)

    def install(self, **environment):
        script = self.home / "download.ps1"
        script.write_text(DOWNLOAD, encoding="utf-8")
        run = self.run_script(script, INSTALLER, self.root, POWERSHELL, self.server, **environment)
        run.requests = [line for line in run.stdout.splitlines() if line.startswith("GET ")]
        run.addresses = [line[4:] for line in run.stdout.splitlines() if line.startswith("URL ")]
        return run

    def assert_installed(self, run):
        self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
        self.assertEqual(contents(self.data / NEW), NEW_FILES)
        self.assert_nothing_left_over()

    def assert_refused(self, run, message):
        self.assertNotEqual(run.returncode, 0, run.stdout)
        # PowerShell breaks a long error over several lines and puts a bar before each.
        self.assertIn(message, " ".join(run.stderr.replace("|", " ").split()))
        self.assertFalse((self.data / NEW).exists())
        self.assert_nothing_left_over()

    def assert_nothing_left_over(self):
        self.assertEqual(list(self.data.glob(".install-city*")), [])
        self.assertEqual((self.data / "home/save.ron").read_bytes(), b"my month")


@unittest.skipUnless(POWERSHELL, "PowerShell is unavailable")
class CityUpdate(CityCase):
    """An installed r1 becomes r2 with a small ZIP that holds only what differs."""

    # ---- tools/install_city.ps1 UPDATE ----

    def test_an_update_and_the_old_city_make_the_new_one(self):
        self.assertNotIn("city/modules/wall.glb", UPDATE_FILES)
        before = {path: path.stat() for path in self.old.rglob("*")}
        self.assert_installed(self.apply())
        self.assertEqual(contents(self.old), OLD_FILES)
        for path, stat in before.items():
            now = path.stat()
            self.assertEqual((now.st_ino, now.st_mtime_ns, now.st_mode, now.st_nlink),
                             (stat.st_ino, stat.st_mtime_ns, stat.st_mode, stat.st_nlink), path)

    def test_a_relative_path_to_the_update_works(self):
        self.assert_installed(self.apply(Path("server") / UPDATE))

    def test_damage_in_an_old_file_that_is_not_reused_does_not_matter(self):
        (self.old / "city/modules/gone.glb").unlink()
        (self.old / "city/table city.ron").write_bytes(b"mine")
        self.assert_installed(self.apply())

    def test_an_old_city_that_cannot_give_a_needed_file_is_refused(self):
        wall = self.old / "city/modules/wall.glb"
        elsewhere = self.home / "elsewhere"

        def link_the_file():
            wall.rename(elsewhere)
            wall.symlink_to(elsewhere)

        def link_the_folder():
            wall.parent.rename(elsewhere)
            wall.parent.symlink_to(elsewhere)

        def link_the_city():
            self.old.rename(elsewhere)
            self.old.symlink_to(elsewhere)

        for name, spoil, message in (
                ("missing", wall.unlink, "city/modules/wall.glb"),
                ("changed", lambda: wall.write_bytes(b"mine"), "city/modules/wall.glb"),
                ("a linked file", link_the_file, "city/modules/wall.glb"),
                ("a linked folder", link_the_folder, "city/modules/wall.glb"),
                ("a linked city", link_the_city, OLD),
                ("no old city", lambda: shutil.rmtree(self.old), OLD)):
            with self.subTest(name):
                spoil()
                before = contents(self.old)
                self.assert_refused(self.apply(), message)
                self.assertEqual(contents(self.old), before)
                for path in (self.old, elsewhere):
                    if path.is_symlink() or path.is_file():
                        path.unlink()
                    elif path.exists():
                        shutil.rmtree(path)
                self.write_old_city()

    def test_an_update_that_is_not_the_listed_one_is_refused(self):
        data = bytearray(self.update.read_bytes())
        data[40] ^= 1
        for name, changed in (("another sum", bytes(data)), ("another size", bytes(data) + b"!")):
            with self.subTest(name):
                self.update.write_bytes(changed)
                self.assert_refused(self.apply(), "city_updates.txt")

    def test_an_update_with_wrong_contents_is_refused(self):
        def without(name):
            return {other: data for other, data in UPDATE_FILES.items() if other != name}

        def with_sums(part, text):
            return UPDATE_FILES | {f"{part}/SHA256SUMS": UPDATE_FILES[f"{part}/SHA256SUMS"] + text.encode()}

        wall = digest(b"wall")
        no_walker = city_files(NEW_CITY | {"walk": {"figures/m04-moves.glb": b"moves"}}, b"new seal")
        for name, files, options in (
                ("a wrong file", UPDATE_FILES | {"city/modules/stair.glb": b"other"}, {}),
                ("a file that no list names", UPDATE_FILES | {"city/run.ps1": b"evil"}, {}),
                ("no seal", without("SEAL.json"), {}),
                ("no list", without("greenhouse/SHA256SUMS"), {}),
                ("no surveyor", no_walker, {}),
                ("a way out in the zip", UPDATE_FILES | {"../../home/save.ron": b"evil"}, {}),
                ("a backslash in the zip", UPDATE_FILES | {"city\\..\\x": b"evil"}, {}),
                ("a way out in a list", with_sums("city", f"{wall}  ../gardens/x\n"), {}),
                ("a drive in a list", with_sums("city", f"{wall}  c:/x\n"), {}),
                ("a device in a list", with_sums("city", f"{wall}  nul.glb\n"), {}),
                ("a name twice in a list", with_sums("city", f"{wall}  Modules/wall.glb\n"), {}),
                ("a broken line in a list", with_sums("city", "wall\n"), {}),
                ("a link", UPDATE_FILES, {"links": ("city/modules/stair.glb",)}),
                ("another city", UPDATE_FILES, {"folder": "release-test-r3"})):
            with self.subTest(name):
                self.publish_update(files, **options)
                self.assert_refused(self.apply(), "update is damaged")
                self.assertEqual(contents(self.old), OLD_FILES)

    def test_a_damaged_list_of_updates_is_named(self):
        good = f"{OLD} {NEW} {list_line(self.update)}"
        for name, lines in (("four fields", [good.rsplit(" ", 1)[0]]),
                            ("capitals in the sum", [good[:-64] + good[-64:].upper()]),
                            ("a size that is no number", [good.replace(f" {self.update.stat().st_size} ", " many ")]),
                            ("a path for a name", [good.replace(UPDATE, f"../{UPDATE}")]),
                            ("a path for a city", [good.replace(OLD, "release-x/../y")]),
                            ("the same step twice", [good, good.replace(UPDATE, "aetherfall-city-other.zip")])):
            with self.subTest(name):
                self.list_updates(*lines)
                self.assert_refused(self.apply(), "city_updates.txt is damaged")

    # ---- install.ps1 ----

    def test_only_the_update_is_downloaded(self):
        self.publish_whole()
        run = self.install()
        self.assert_installed(run)
        self.assertEqual(run.requests, [f"GET {UPDATE} from 0"])
        self.list_updates("damaged")
        run = self.install()
        self.assertEqual(run.requests, [], "an installed city needs no network")
        self.assertIn("already installed and complete", run.stdout)

    def test_an_interrupted_update_goes_on_where_it_stopped(self):
        self.publish_whole()
        run = self.install(BREAK_AFTER="100")
        self.assert_refused(run, "it goes on where it stopped")
        self.assertEqual(run.requests, [f"GET {UPDATE} from 0"])
        run = self.install()
        self.assert_installed(run)
        self.assertEqual(run.requests, [f"GET {UPDATE} from 100"])

    def test_an_update_in_downloads_needs_no_network(self):
        self.publish_whole()
        (self.home / "Downloads").mkdir()
        shutil.copy(self.update, self.home / "Downloads")
        run = self.install()
        self.assert_installed(run)
        self.assertEqual(run.requests, [])

    def test_a_damaged_earlier_download_of_the_update_is_replaced(self):
        self.publish_whole()
        (self.data / "downloads").mkdir()
        (self.data / "downloads" / UPDATE).write_bytes(b"half")
        run = self.install()
        self.assert_installed(run)
        self.assertEqual(run.requests, [f"GET {UPDATE} from 0"])

    def test_a_whole_archive_that_is_here_is_used_first(self):
        whole = self.publish_whole()
        (self.home / "Downloads").mkdir()
        shutil.copy(whole, self.home / "Downloads")
        run = self.install()
        self.assert_installed(run)
        self.assertEqual(run.requests, [])
        self.assertNotIn("update", run.stdout.lower())

    def test_pieces_that_are_all_here_are_joined(self):
        self.publish_whole()
        (self.data / "downloads").mkdir()
        for number in (1, 2):
            shutil.copy(self.server / f"{WHOLE}.{number}", self.data / "downloads")
        run = self.install()
        self.assert_installed(run)
        self.assertEqual(run.requests, [])

    def test_the_whole_city_comes_when_the_update_cannot_be_used(self):
        self.publish_whole()
        whole = [f"GET {WHOLE}.1 from 0", f"GET {WHOLE}.2 from 0"]
        first = [f"GET {UPDATE} from 0"]

        def spoil_the_old_city():
            (self.old / "city/modules/wall.glb").write_bytes(b"mine")

        def publish_another_update():
            self.update.write_bytes(bytes(self.update.stat().st_size))

        for name, spoil, requests in (("a bad old city", spoil_the_old_city, first + whole),
                                      ("another update on the server", publish_another_update, first + whole),
                                      ("no update on the server", self.update.unlink, first + whole)):
            with self.subTest(name):
                self.write_old_city()
                spoil()
                before = contents(self.old)
                run = self.install()
                self.assert_installed(run)
                self.assertEqual(run.requests, requests)
                self.assertIn("The whole city is installed instead", run.stdout)
                self.assertEqual(contents(self.old), before)
                shutil.rmtree(self.data / NEW)
                shutil.rmtree(self.data / "downloads")

    def test_without_a_matching_update_the_whole_city_comes_as_before(self):
        self.publish_whole()

        def list_another_target():
            self.list_updates(f"{OLD} release-test-r3 {list_line(self.update)}")

        for name, change in (("another target", list_another_target),
                             ("no old city", lambda: shutil.rmtree(self.old)),
                             ("no list", (self.root / "tools/city_updates.txt").unlink)):
            with self.subTest(name):
                change()
                run = self.install()
                self.assert_installed(run)
                self.assertEqual(run.requests, [f"GET {WHOLE}.1 from 0", f"GET {WHOLE}.2 from 0"])
                shutil.rmtree(self.data / NEW)
                shutil.rmtree(self.data / "downloads")


BASE = "aetherfall-city-r1.zip"
BASE_LINES = (f"base-release {OLD}", "base-unpacked-bytes 4000")
GET_UPDATE, GET_BASE = [f"GET {UPDATE} from 0"], [f"GET {BASE}.1 from 0", f"GET {BASE}.2 from 0"]


@unittest.skipUnless(POWERSHELL, "PowerShell is unavailable")
class CityFromBase(CityCase):
    """r2 has no whole archive of its own: it is the whole r1 and the update from r1."""

    def setUp(self):
        super().setUp()
        self.base = self.publish_base()

    def publish_base(self, files=OLD_FILES, folder=OLD):
        return self.publish_whole(BASE, files, folder, BASE_LINES)

    def remove_old_city(self):
        shutil.rmtree(self.old)

    def apply_with_base(self, base=None, update=None):
        return self.run_script(self.root / "tools/install_city.ps1", "-Archive", update or self.update,
                               "-BaseArchive", base or self.base)

    def test_a_new_player_gets_the_base_and_the_update(self):
        self.remove_old_city()
        run = self.install()
        self.assert_installed(run)
        self.assertEqual(run.requests, GET_UPDATE + GET_BASE)
        site = "https://github.com/bemcho/aetherfall/releases/download"
        self.assertEqual(run.addresses, [f"{site}/city-r2/{UPDATE}", f"{site}/city-r1/{BASE}.1",
                                         f"{site}/city-r1/{BASE}.2"])
        self.assertFalse(self.old.exists(), "the base was only needed for a moment")
        self.assertEqual({path.stat().st_nlink for path in (self.data / NEW).rglob("*") if path.is_file()}, {1})
        self.assertEqual(self.install().requests, [], "an installed city needs no network")

    def test_another_address_is_used_for_both(self):
        self.remove_old_city()
        run = self.install(AETHERFALL_CITY_URL="http://127.0.0.1:9/city")
        self.assert_installed(run)
        self.assertEqual({address.rsplit("/", 1)[0] for address in run.addresses}, {"http://127.0.0.1:9/city"})

    def test_the_owner_of_the_base_gets_only_the_update(self):
        (self.home / "Downloads").mkdir()
        for name, prepare in (("nothing is here", lambda: None),
                              ("the base archive is here too",
                               lambda: shutil.copy(self.base, self.home / "Downloads"))):
            with self.subTest(name):
                prepare()
                run = self.install()
                self.assert_installed(run)
                self.assertEqual(run.requests, GET_UPDATE)
                self.assertEqual(contents(self.old), OLD_FILES)
                shutil.rmtree(self.data / NEW)
                shutil.rmtree(self.data / "downloads")

    def test_a_damaged_old_city_stays_and_the_base_is_downloaded(self):
        (self.old / "city/modules/wall.glb").write_bytes(b"mine")
        before = contents(self.old)
        run = self.install()
        self.assert_installed(run)
        self.assertEqual(run.requests, GET_UPDATE + GET_BASE, "the update is not downloaded twice")
        self.assertEqual(contents(self.old), before)

    def test_what_is_here_of_the_base_is_used(self):
        self.remove_old_city()
        (self.home / "Downloads").mkdir()

        def keep_the_pieces():
            for number in (1, 2):
                shutil.copy(self.server / f"{BASE}.{number}", self.data / "downloads")

        for name, prepare in (("both pieces", keep_the_pieces),
                              ("the joined archive", lambda: shutil.copy(self.base, self.data / "downloads")),
                              ("the player's own copy", lambda: shutil.copy(self.base, self.home / "Downloads"))):
            with self.subTest(name):
                (self.data / "downloads").mkdir()
                prepare()
                run = self.install()
                self.assert_installed(run)
                self.assertEqual(run.requests, GET_UPDATE)
                shutil.rmtree(self.data / NEW)
                shutil.rmtree(self.data / "downloads")

    def test_an_interrupted_base_goes_on_where_it_stopped(self):
        self.remove_old_city()
        (self.home / "Downloads").mkdir()
        shutil.copy(self.update, self.home / "Downloads")
        self.assert_refused(self.install(BREAK_AFTER="100"), "it goes on where it stopped")
        run = self.install()
        self.assert_installed(run)
        self.assertEqual(run.requests, [f"GET {BASE}.1 from 100", f"GET {BASE}.2 from 0"])

    def test_without_the_update_the_large_base_is_not_downloaded(self):
        self.remove_old_city()
        self.update.unlink()
        run = self.install()
        self.assert_refused(run, "cannot be installed without")
        self.assertEqual(run.requests, GET_UPDATE)

    def test_room_is_needed_for_the_base_as_well(self):
        self.remove_old_city()
        self.list_archive([line.replace(" 4000", " 4000000000000000") for line in self.archive_lines])
        run = self.install()
        self.assert_refused(run, "not enough free space")
        self.assertEqual(run.requests, GET_UPDATE)

    def test_an_update_from_an_even_older_city_still_works(self):
        older = "release-test-r0"
        self.old.rename(self.data / older)
        first = self.server / "aetherfall-city-r0-to-r2.zip"
        shutil.copy(self.update, first)
        self.list_updates(f"{OLD} {NEW} {list_line(self.update)}", f"{older} {NEW} {list_line(first)}")
        run = self.install()
        self.assert_installed(run)
        self.assertEqual(run.requests, [f"GET {first.name} from 0"])

    def test_a_damaged_list_is_named_before_anything_is_downloaded(self):
        self.remove_old_city()
        release, size, *rest = self.archive_lines
        for name, lines in (("no size of the base", [release, *rest]),
                            ("another base archive", [line.replace(BASE, "aetherfall-city-r7.zip")
                                                      for line in self.archive_lines]),
                            ("no base for the size", [size, *rest]),
                            ("an empty base", [release, "base-unpacked-bytes 0", *rest]),
                            ("a size in words", [release, "base-unpacked-bytes many", *rest]),
                            ("two bases", [release, release, size, *rest]),
                            ("a path for a base", [f"base-release release-x/../{OLD}", size, *rest]),
                            ("the city itself as base", [f"base-release {NEW}", size, *rest]),
                            ("a base without an update", ["base-release release-test-r9", size, *rest])):
            with self.subTest(name):
                self.list_archive(lines)
                run = self.install()
                self.assert_refused(run, "damaged")
                self.assertEqual(run.requests, [])
                self.assert_refused(self.apply_with_base(), "damaged")

    # ---- tools/install_city.ps1 UPDATE -BaseArchive BASE ----

    def test_both_archives_by_hand_make_the_city(self):
        (self.old / "city/modules/wall.glb").write_bytes(b"mine")
        before = contents(self.old)
        self.assert_installed(self.apply_with_base())
        self.assertEqual(contents(self.old), before)
        self.assertEqual(self.base.read_bytes()[:2], b"PK", "the archive stays")

    def test_a_base_archive_that_is_not_the_listed_one_is_refused(self):
        data = bytearray(self.base.read_bytes())
        data[40] ^= 1
        changed = self.home / "changed.zip"
        changed.write_bytes(data)
        for name, base in (("changed", changed), ("the update itself", self.update)):
            with self.subTest(name):
                self.assert_refused(self.apply_with_base(base), "city_archive.txt")
        self.assert_refused(self.apply_with_base(self.home / "nowhere.zip"), "no archive at")

    def test_a_base_archive_only_goes_with_an_update_from_it(self):
        self.assert_refused(self.apply_with_base(update=self.base), "-BaseArchive")
        other = self.home / "aetherfall-city-other.zip"
        other.write_bytes(b"another update")
        self.list_updates(f"release-test-r0 {NEW} {list_line(self.update)}", f"{OLD} {NEW} {list_line(other)}")
        self.assert_refused(self.apply_with_base(), "-BaseArchive")
        self.publish_whole()
        self.assert_refused(self.apply_with_base(), "-BaseArchive")

    def test_a_listed_base_with_wrong_contents_is_refused(self):
        without_wall = {name: data for name, data in OLD_FILES.items() if name != "city/modules/wall.glb"}
        for name, files, folder, message in (
                ("another city", OLD_FILES, "release-test-r9", "base archive is damaged"),
                ("a way out", OLD_FILES | {"../../home/save.ron": b"evil"}, OLD, "base archive is damaged"),
                ("a file is missing", without_wall, OLD, "city/modules/wall.glb"),
                ("a file is changed", OLD_FILES | {"city/modules/wall.glb": b"evil"}, OLD, "city/modules/wall.glb")):
            with self.subTest(name):
                self.assert_refused(self.apply_with_base(self.publish_base(files, folder)), message)



# The clean-up and the start of the real install.ps1, for a player who says yes to each deletion.
CLEAN_UP = r"""
param([string]$Installer, [string]$Data, [string]$Root)
$ErrorActionPreference = 'Stop'
$ast = [System.Management.Automation.Language.Parser]::ParseFile($Installer, [ref]$null, [ref]$null)
foreach ($node in $ast.EndBlock.Statements) {
    if ($node -is [System.Management.Automation.Language.FunctionDefinitionAst]) {
        . ([scriptblock]::Create($node.Extent.Text))
    }
}
function Test-Terminal { $true }
function Clear-TypedKeys { $true }
function Read-Host { if ($script:answers) { Write-Host 'y'; 'y' } else { Write-Host 'n'; 'n' } }
$answers = $true
Remove-Downloads ([pscustomobject]@{ Pieces = @() }) (Join-Path $Data 'downloads')
Remove-OtherCities (Join-Path $Data 'release-test-r2')
Remove-BuildLeftovers $Root
$answers = $false
Start-Game $Root
"""

RED, GREEN, YELLOW = "\x1b[91m", "\x1b[92m", "\x1b[93m"
ESCAPES = re.compile(r"\x1b(\[[0-9;?]*[A-Za-z]|[=>])")


@unittest.skipUnless(POWERSHELL, "PowerShell is unavailable")
@unittest.skipIf(os.name == "nt", "Python has no pty on Windows")
class Colours(unittest.TestCase):
    """Colours are for people: a log and NO_COLOR get the plain text."""

    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="colours ")
        self.addCleanup(scratch.cleanup)
        self.home = Path(scratch.name)
        self.data = self.home / "aetherfall"
        self.script = self.home / "clean-up.ps1"
        self.script.write_text(CLEAN_UP, encoding="utf-8")

    def make_what_can_go(self):
        self.gone = [self.data / OLD, self.data / "downloads/aetherfall-city-r2.zip", self.home / "target/release/deps"]
        for release in (OLD, NEW):
            for part in ("city", "gardens"):
                (self.data / release / part).mkdir(parents=True, exist_ok=True)
        self.gone[1].parent.mkdir(exist_ok=True)
        self.gone[1].write_bytes(b"zip")
        self.gone[2].mkdir(parents=True, exist_ok=True)

    def run_script(self, script, *arguments, terminal, **environment):
        import pty

        env = {name: value for name, value in os.environ.items() if name != "NO_COLOR"}
        env |= dict(HOME=str(self.home), TERM="xterm-256color", POWERSHELL_TELEMETRY_OPTOUT="1") | environment
        command = [POWERSHELL, "-NoProfile", "-File", str(script), *map(str, arguments)]
        master, slave = pty.openpty()
        try:
            process = subprocess.Popen(command, env=env, cwd=self.home, stdin=slave, start_new_session=True,
                                       stdout=slave if terminal else subprocess.PIPE, stderr=subprocess.STDOUT)
            os.close(slave)
            source = master if terminal else process.stdout.fileno()
            output = b""
            while chunk := self.read(source):
                output += chunk
            code = process.wait(timeout=60)
            if process.stdout:
                process.stdout.close()
            return code, output.decode()
        finally:
            os.close(master)

    @staticmethod
    def read(source):
        try:
            return os.read(source, 4096)
        except OSError:  # Linux says so when the last program has left the terminal.
            return b""

    def clean_up(self, **options):
        self.make_what_can_go()
        code, output = self.run_script(self.script, INSTALLER, self.data, self.home, **options)
        self.assertEqual(code, 0, output)
        self.assertFalse([path for path in self.gone if path.exists()])
        self.assertTrue((self.data / NEW).is_dir())
        return output

    def test_delete_is_red_in_each_question_and_in_what_was_done(self):
        output = self.clean_up(terminal=True)
        self.assertEqual(output.count(f"{RED}Delete\x1b"), 3, output)
        self.assertEqual(output.count(f"{RED}Deleted\x1b"), 3, output)
        self.assertIn(f"{GREEN}Aetherfall is ready.", output)

    def test_the_words_are_the_same_with_and_without_colours(self):
        coloured = self.clean_up(terminal=True)
        for name, options in (("log", {"terminal": False}), ("NO_COLOR", {"terminal": True, "NO_COLOR": "1"})):
            with self.subTest(name):
                plain = self.clean_up(**options)
                self.assertNotRegex(plain, r"\x1b\[[0-9;]*m")
                self.assertEqual(ESCAPES.sub("", coloured).split(), ESCAPES.sub("", plain).split())
        self.assertIn("Delete another city version, release-test-r1 (0 MB)? Another copy of the game may still need it. [y/N]: y", plain)

    def test_a_stop_has_a_red_name_and_what_is_missing_a_yellow_one(self):
        # A copy outside a checkout: it stops at the missing build tools and could install nothing here.
        installer = shutil.copy(INSTALLER, self.home)
        code, output = self.run_script(installer, "-Into", self.home / "game", terminal=True, PATH="")
        self.assertEqual(code, 1, output)
        self.assertIn(f"{YELLOW}install:", output)
        self.assertIn(f"{RED}install:", output)
        self.assertIn("install: install what is listed above, then run this again.", ESCAPES.sub("", output))


# Runs Add-Shortcuts of the real install.ps1. Only Windows has the program that writes a shortcut,
# so a stand-in prints what it was given.
SHORTCUTS = r"""
param([string]$Installer, [string]$Root, [string]$Programs, [string]$Desktop, [string]$Refused)
$ErrorActionPreference = 'Stop'
$ast = [System.Management.Automation.Language.Parser]::ParseFile($Installer, [ref]$null, [ref]$null)
foreach ($node in $ast.EndBlock.Statements) {
    if ($node -is [System.Management.Automation.Language.FunctionDefinitionAst]) {
        . ([scriptblock]::Create($node.Extent.Text))
    }
}
$env:SystemRoot = '/Windows'
function Get-FolderOfTheUser([string]$Name) { @{ Programs = $Programs; Desktop = $Desktop }[$Name] }
function New-Object([string]$ComObject) {
    if ($ComObject -ne 'WScript.Shell') { throw "unexpected $ComObject" }
    $shell = [pscustomobject]@{}
    $shell | Add-Member ScriptMethod CreateShortcut {
        param($Path)
        $shortcut = [pscustomobject]@{
            Path = $Path; TargetPath = ''; Arguments = ''; WorkingDirectory = ''; IconLocation = ''; WindowStyle = 1
        }
        $shortcut | Add-Member ScriptMethod Save {
            if ($Refused -and $this.Path.StartsWith($Refused)) { throw 'access is denied' }
            Write-Host "saved $($this | ConvertTo-Json -Compress)"
        }
        return $shortcut
    }
    return $shell
}
Add-Shortcuts $Root
"""


@unittest.skipUnless(POWERSHELL, "PowerShell is unavailable")
class WindowsShortcuts(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="shortcuts ")
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name) / "my game"
        self.script = Path(scratch.name) / "shortcuts.ps1"
        self.script.write_text(SHORTCUTS, encoding="utf-8")

    def add_shortcuts(self, programs="/start menu", desktop="/desktop", refused=""):
        run = subprocess.run(
            [POWERSHELL, "-NoProfile", "-NonInteractive", "-File", str(self.script), str(INSTALLER), str(self.root),
             programs, desktop, refused],
            env=dict(os.environ, POWERSHELL_TELEMETRY_OPTOUT="1"), capture_output=True, text=True, timeout=45)
        self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
        saved = [json.loads(line.removeprefix("saved ")) for line in run.stdout.splitlines()
                 if line.startswith("saved ")]
        return saved, run.stdout

    def test_both_shortcuts_start_this_copy_with_its_icon(self):
        saved, output = self.add_shortcuts()
        self.assertEqual([shortcut["Path"] for shortcut in saved],
                         ["/start menu/Aetherfall.lnk", "/desktop/Aetherfall.lnk"])
        for shortcut in saved:
            self.assertTrue(shortcut["TargetPath"].endswith("powershell.exe"), shortcut)
            self.assertEqual(shortcut["Arguments"],
                             f'-NoProfile -ExecutionPolicy Bypass -File "{self.root}/aether.ps1"')
            self.assertEqual(shortcut["WorkingDirectory"], str(self.root))
            self.assertEqual(shortcut["IconLocation"], f"{self.root}/assets/icon/aetherfall.ico")
        self.assertIn("Aetherfall is in the Start menu.", output)
        self.assertIn("Aetherfall is on the desktop.", output)

    def test_the_icon_of_the_shortcuts_is_in_the_repository(self):
        icon = INSTALLER.parent / "assets/icon/aetherfall.ico"
        self.assertEqual(icon.read_bytes()[:4], b"\0\0\1\0")

    def test_a_computer_without_a_desktop_gets_only_the_start_menu(self):
        saved, output = self.add_shortcuts(desktop="")
        self.assertEqual([shortcut["Path"] for shortcut in saved], ["/start menu/Aetherfall.lnk"])
        self.assertNotIn("desktop", output)

    def test_a_shortcut_that_cannot_be_written_is_named_and_the_other_one_comes(self):
        saved, output = self.add_shortcuts(refused="/start menu")
        self.assertEqual([shortcut["Path"] for shortcut in saved], ["/desktop/Aetherfall.lnk"])
        self.assertIn("The shortcut in the Start menu could not be written.", output)
        self.assertIn("access is denied", output)

    def test_the_installation_adds_the_shortcuts_after_the_build(self):
        steps = re.search(r"^function Install-InCheckout.*?^}", INSTALLER.read_text(), re.M | re.S)[0]
        self.assertLess(steps.index("Build-Game $Root"), steps.index("Add-Shortcuts $Root"))


if __name__ == "__main__":
    unittest.main()

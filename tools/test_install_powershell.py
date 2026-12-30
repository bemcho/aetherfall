"""Exercise the Windows installer build with fake commands and a private checkout."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


POWERSHELL = shutil.which("pwsh") or shutil.which("powershell.exe")
INSTALLER = Path(__file__).resolve().parents[1] / "install.ps1"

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


if __name__ == "__main__":
    unittest.main()

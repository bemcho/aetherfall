"""Start a built game with aether.sh and aether.ps1 in a private copy with a stand-in game."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
POWERSHELL = shutil.which("pwsh") or shutil.which("powershell.exe")
GAME = """#!/bin/sh
echo "game in $(pwd) with $BEVY_ASSET_ROOT"
for option in "$@"; do echo "option [$option]"; done
exit "${GAME_STATUS:-0}"
"""


class StartCases:
    """What a player sees, whichever script starts the game."""

    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="aether ")
        self.addCleanup(scratch.cleanup)
        self.elsewhere = Path(scratch.name).resolve()
        self.checkout = self.elsewhere / "the player's game"
        self.release = self.checkout / "target/release"
        self.release.mkdir(parents=True)
        self.script = shutil.copy(ROOT / self.script_name, self.checkout)
        self.git("init", "--quiet")
        self.git("-c", "user.name=t", "-c", "user.email=t@localhost", "commit", "--quiet",
                 "--allow-empty", "-m", "a version")

    def git(self, *arguments):
        run = subprocess.run(["git", *arguments], cwd=self.checkout, check=True,
                             capture_output=True, text=True)
        return run.stdout.strip()

    def build(self, revision=None):
        program = self.release / self.program_name
        program.write_text(GAME)
        program.chmod(0o755)
        revision = revision or self.git("rev-parse", "HEAD")
        (self.release / ".install-sh").write_text(f"{revision} identity sum\n")

    def start(self, *options, **environment):
        return subprocess.run([*self.command, self.script, *options], cwd=self.elsewhere,
                              env=os.environ | {"POWERSHELL_TELEMETRY_OPTOUT": "1"} | environment,
                              capture_output=True, text=True, timeout=45)

    def assert_starts_without_a_word(self):
        run = self.start()
        self.assertEqual((run.returncode, run.stderr), (0, ""))
        self.assertEqual(run.stdout, f"game in {self.checkout} with {self.checkout}\n")

    def test_it_starts_the_game_with_its_files_from_any_folder(self):
        self.build()
        self.assert_starts_without_a_word()

    def test_the_options_reach_the_game_unchanged(self):
        self.build()
        run = self.start("--rock-city", "--home-save", "my save.ron")
        self.assertEqual(run.stdout.splitlines()[1:],
                         ["option [--rock-city]", "option [--home-save]", "option [my save.ron]"])

    def test_a_game_that_fails_is_not_reported_as_a_success(self):
        self.build()
        self.assertEqual(self.start(GAME_STATUS="7").returncode, 7)

    def test_without_a_built_game_it_names_the_installer(self):
        run = self.start()
        self.assertEqual(run.returncode, 1)
        self.assertIn("the game is not built yet", run.stderr)
        self.assertIn(self.installer, run.stderr)

    def test_a_game_of_another_version_starts_with_a_warning(self):
        self.build(revision="an-older-version")
        run = self.start()
        self.assertEqual(run.returncode, 0)
        self.assertIn("may be from another version", run.stdout + run.stderr)
        self.assertIn("game in", run.stdout)

    def test_a_copy_without_git_inside_another_repository_starts_without_a_warning(self):
        self.build(revision="the-version-of-the-copy")
        (self.checkout / ".git").rename(self.elsewhere / ".git")
        self.assert_starts_without_a_word()

    def test_a_game_built_from_changed_files_has_no_note_and_starts_without_a_warning(self):
        self.build()
        (self.release / ".install-sh").unlink()
        self.assert_starts_without_a_word()

    def test_a_damaged_repository_starts_without_a_warning(self):
        self.build()
        (self.checkout / ".git/HEAD").write_text("")
        self.assert_starts_without_a_word()

    def test_an_empty_note_does_not_keep_the_game_from_starting(self):
        self.build()
        (self.release / ".install-sh").write_text("")
        self.assert_starts_without_a_word()


class StartWithSh(StartCases, unittest.TestCase):
    script_name, program_name, installer = "aether.sh", "aetherfall", "sh install.sh"
    command = ("sh",)


@unittest.skipUnless(POWERSHELL, "PowerShell is unavailable")
@unittest.skipIf(os.name == "nt", "The stand-in game is a shell script")
class StartWithPowerShell(StartCases, unittest.TestCase):
    script_name, program_name, installer = "aether.ps1", "aetherfall.exe", "install.ps1"
    command = (POWERSHELL, "-NoProfile", "-NonInteractive", "-File")

    def test_the_players_window_keeps_its_folder_and_its_settings(self):
        self.build()
        look = '& $args[0] | Out-Null; "$PWD [$env:BEVY_ASSET_ROOT]"'
        caller = self.elsewhere / "caller.ps1"
        caller.write_text(look)
        environment = {name: value for name, value in os.environ.items() if name != "BEVY_ASSET_ROOT"}
        run = subprocess.run([*self.command, caller, self.script], cwd=self.elsewhere, env=environment,
                             capture_output=True, text=True, timeout=45)
        self.assertEqual(run.stdout, f"{self.elsewhere} []\n", run.stderr)


if __name__ == "__main__":
    unittest.main()

"""The game's build script names the commit an executable is made from.

crates/aetherfall/build.rs is compiled alone and run as Cargo runs it, in small checkouts of its own.
"""

import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
BUILD_SCRIPT = ROOT / "crates/aetherfall/build.rs"
INCLUDED = re.compile(r'include_(?:str|bytes)!\(\s*(?:concat!\(\s*env!\("CARGO_MANIFEST_DIR"\),\s*)?"([^"]+)"')
TEST_MODULE = re.compile(r"#\[cfg\(test\)\]\n(?:pub(?:\([^)]*\))? )?mod \w+ \{")


def git(folder, *arguments):
    config = ["user.name=Player", "user.email=player@example.invalid", "commit.gpgsign=false",
              "core.hooksPath=/dev/null", "init.defaultBranch=main", "gc.auto=0"]
    options = [part for setting in config for part in ("-c", setting)]
    run = subprocess.run(["git", *options, *arguments], cwd=folder, env=clean_environment(),
                         capture_output=True, text=True, check=True)
    return run.stdout.strip()


def clean_environment(**changes):
    kept = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
    return kept | {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"} | changes


@unittest.skipUnless(shutil.which("rustc") and shutil.which("git"), "needs rustc and Git")
class BuildScript(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tools = tempfile.TemporaryDirectory(prefix="game id script ")
        cls.addClassCleanup(cls.tools.cleanup)
        cls.script = Path(cls.tools.name) / "build-script"
        subprocess.run(["rustc", "--edition", "2024", "-D", "warnings", str(BUILD_SCRIPT), "-o", str(cls.script)],
                       cwd=ROOT, check=True)

    def setUp(self):
        scratch = tempfile.TemporaryDirectory(prefix="game id ")
        self.addCleanup(scratch.cleanup)
        self.home = Path(scratch.name)
        self.game = self.home / "the game"
        self.write_sources(self.game)
        git(self.game, "init", "-q")
        git(self.game, "add", ".")
        git(self.game, "commit", "-qm", "first")

    def write_sources(self, folder):
        for name in ("crates/aetherfall/build.rs", "crates/aetherfall/src/main.rs", "crates/af_sim/src/lib.rs",
                     "data/balance.ron", "assets/shaders/stone.wesl", "assets/models/tree.glb", "Cargo.toml",
                     "Cargo.lock", "README.md"):
            (folder / name).parent.mkdir(parents=True, exist_ok=True)
            (folder / name).write_text("first\n")
        (folder / ".gitignore").write_text("/target\n")

    def run_script(self, folder=None, out="target/debug/build/aetherfall-1a2b/out", **environment):
        folder = folder or self.game
        manifest = folder / "crates/aetherfall"
        run = subprocess.run([str(self.script)], cwd=manifest, capture_output=True, text=True,
                             env=clean_environment(CARGO_MANIFEST_DIR=str(manifest), OUT_DIR=str(folder / out),
                                                   PROFILE="debug") | environment)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.told = dict(line.removeprefix("cargo::rustc-env=").split("=", 1)
                         for line in run.stdout.splitlines() if line.startswith("cargo::rustc-env="))
        self.assertEqual(set(self.told), {"AETHERFALL_REVISION", "AETHERFALL_PROFILE"})
        self.watched = [Path(line.removeprefix("cargo::rerun-if-changed="))
                        for line in run.stdout.splitlines() if line.startswith("cargo::rerun-if-changed=")]
        for path in self.watched:
            # Cargo builds the whole game again on every start for a watched path that is missing.
            self.assertTrue((manifest / path).exists(), path)
        return self.told["AETHERFALL_REVISION"]

    def commit(self, folder=None, name="README.md"):
        folder = folder or self.game
        with (folder / name).open("a") as file:
            file.write("more\n")
        git(folder, "commit", "-qam", "next")
        return git(folder, "rev-parse", "HEAD")

    def stamps(self):
        """What Cargo compares: the files that are watched and those in the folders of Git's own."""
        files = [file for path in self.watched for file in ([path] if path.is_file() else path.rglob("*"))]
        return {file: (file.stat().st_mtime_ns, file.stat().st_ino) for file in files
                if file.name != "README.md"}

    def assert_a_commit_is_noticed(self, folder=None):
        """Cargo runs the script again after a commit that touches no source."""
        before = self.run_script(folder)
        stamps = self.stamps()
        after = self.commit(folder)
        self.assertNotEqual(self.stamps(), stamps)
        self.assertEqual(self.run_script(folder), after)
        self.assertNotEqual(before, after)

    def test_a_clean_checkout_gives_its_full_commit(self):
        self.assertEqual(self.run_script(), git(self.game, "rev-parse", "HEAD"))
        self.assertRegex(self.told["AETHERFALL_REVISION"], r"\A[0-9a-f]{40}\Z")
        self.assert_a_commit_is_noticed()

    def test_nothing_but_the_commit_and_the_profile_goes_into_the_game(self):
        self.run_script()
        self.assertNotIn(str(self.home), "".join(self.told.values()))

    def test_a_linked_worktree_gives_its_own_commit(self):
        linked = self.home / "linked"
        git(self.game, "worktree", "add", "-qb", "task/one", str(linked))
        self.assert_a_commit_is_noticed(linked)
        self.assertEqual(self.run_script(), git(self.game, "rev-parse", "main"))
        self.assertNotEqual(self.run_script(), self.run_script(linked))

    def test_work_in_another_worktree_builds_nothing_again(self):
        linked = self.home / "linked"
        git(self.game, "worktree", "add", "-qb", "task/one", str(linked))
        self.run_script()
        stamps = self.stamps()
        self.commit(linked)
        self.assertEqual(self.stamps(), stamps)

    def test_a_detached_snapshot_of_the_queue_gives_its_commit(self):
        first = git(self.game, "rev-parse", "HEAD")
        second = self.commit()
        snapshot = self.home / "snapshot"
        git(self.game, "worktree", "add", "-q", "--detach", str(snapshot), first)
        self.assertEqual(self.run_script(snapshot), first)
        stamps = self.stamps()
        git(snapshot, "switch", "-q", "--detach", second)
        self.assertNotEqual(self.stamps(), stamps)
        self.assertEqual(self.run_script(snapshot), second)

    def test_a_commit_is_noticed_when_the_branch_is_packed(self):
        git(self.game, "pack-refs", "--all")
        self.assertFalse((self.game / ".git/refs/heads/main").exists())
        self.assert_a_commit_is_noticed()

    def test_a_commit_is_noticed_in_gits_newer_storage_of_branches(self):
        newer = self.home / "newer"
        self.write_sources(newer)
        try:
            git(newer, "init", "-q", "--ref-format=reftable")
        except subprocess.CalledProcessError:
            self.skipTest("this Git has no reftable")
        git(newer, "add", ".")
        git(newer, "commit", "-qm", "first")
        self.assert_a_commit_is_noticed(newer)

    def test_an_edit_that_can_change_the_game_is_marked(self):
        commit = git(self.game, "rev-parse", "HEAD")
        for name in ("crates/af_sim/src/lib.rs", "data/balance.ron", "assets/shaders/stone.wesl", "Cargo.lock",
                     "crates/aetherfall/src/new.rs"):
            with self.subTest(name):
                path = self.game / name
                old = path.read_text() if path.exists() else None
                path.write_text("mine\n")
                self.assertEqual(self.run_script(), f"{commit}-dirty")
                self.assertTrue(any(path.is_relative_to(watched) for watched in self.watched), "Cargo must notice")
                git(self.game, "add", "-A")
                self.assertEqual(self.run_script(), f"{commit}-dirty", "a staged edit counts too")
                git(self.game, "reset", "-q")
                path.unlink() if old is None else path.write_text(old)
                self.assertEqual(self.run_script(), commit)

    def test_an_edit_that_cannot_change_the_program_is_not_marked(self):
        for name in ("README.md", "assets/models/tree.glb"):
            (self.game / name).write_text("mine\n")
        self.assertEqual(self.run_script(), git(self.game, "rev-parse", "HEAD"))

    def test_asking_leaves_the_checkout_as_it_was(self):
        source = self.game / "crates/af_sim/src/lib.rs"
        os.utime(source, (1, 1))
        index = (self.game / ".git/index").read_bytes()
        self.run_script()
        self.assertEqual((self.game / ".git/index").read_bytes(), index)

    def test_a_copy_without_git_is_unknown_also_inside_another_repository(self):
        for name in ("alone", "the game/target/copy"):
            with self.subTest(name):
                copy = self.home / name
                self.write_sources(copy)
                self.assertEqual(self.run_script(copy), "unknown")

    def test_a_copy_that_another_repository_tracks_is_unknown(self):
        copy = self.game / "vendor/aetherfall"
        self.write_sources(copy)
        git(self.game, "add", ".")
        git(self.game, "commit", "-qm", "vendored")
        self.assertEqual(self.run_script(copy), "unknown")

    def test_broken_or_missing_git_never_stops_a_build(self):
        self.assertEqual(self.run_script(PATH=str(self.home)), "unknown")
        empty = self.home / "empty"
        self.write_sources(empty)
        git(empty, "init", "-q")
        self.assertEqual(self.run_script(empty), "unknown", "no commit yet")
        broken = self.home / "broken"
        self.write_sources(broken)
        (broken / ".git").write_text("gitdir: /nowhere\n")
        self.assertEqual(self.run_script(broken), "unknown")

    def test_a_repository_named_by_the_environment_is_not_asked(self):
        other = self.home / "other"
        self.write_sources(other)
        git(other, "init", "-q")
        git(other, "add", ".")
        git(other, "commit", "-qm", "other")
        revision = self.run_script(GIT_DIR=str(other / ".git"), GIT_WORK_TREE=str(other),
                                   GIT_INDEX_FILE=str(other / ".git/index"))
        self.assertEqual(revision, git(self.game, "rev-parse", "HEAD"))

    def test_the_profile_is_the_one_that_was_asked_for(self):
        for out, profile in (("target/debug/build/aetherfall-1a2b/out", "dev"),
                             ("target/release/build/aetherfall-1a2b/out", "release"),
                             ("target/playtest/build/aetherfall-1a2b/out", "playtest"),
                             ("target/x86_64-apple-darwin/release/build/aetherfall-1a2b/out", "release"),
                             ("build/cache/playtest/build/aetherfall/1a2b/out", "playtest"),
                             ("somewhere", "dev")):
            with self.subTest(out):
                self.run_script(out=out)
                self.assertEqual(self.told["AETHERFALL_PROFILE"], profile)


class CompiledInFiles(unittest.TestCase):
    def test_every_file_compiled_into_the_game_is_watched(self):
        inputs = re.search(r"const INPUTS: .*?= \[(.*?)\];", BUILD_SCRIPT.read_text(), re.S)
        watched = re.findall(r'"([^"]+)"', inputs[1])
        for path in watched:
            self.assertTrue((ROOT / path).exists(), path)
        found = 0
        for source in (ROOT / "crates").rglob("*.rs"):
            if source.name.startswith("test") or "tests" in source.parts:
                continue
            program = TEST_MODULE.split(source.read_text())[0]
            for name in INCLUDED.findall(program):
                base = source.parents[len(source.relative_to(ROOT / "crates").parts) - 2] if name.startswith("/") \
                    else source.parent
                file = Path(os.path.normpath(f"{base}/{name}")).relative_to(ROOT)
                found += 1
                with self.subTest(source=source.name, file=str(file)):
                    self.assertTrue(any(file.is_relative_to(path) for path in watched))
        self.assertGreater(found, 40)


if __name__ == "__main__":
    unittest.main()

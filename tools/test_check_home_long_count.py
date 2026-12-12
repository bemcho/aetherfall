"""Offline tests for the M10 Long Count checker and its walk integration."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


CHECKER = Path(__file__).with_name("check_home_long_count.py")
WALK = CHECKER.with_name("walk_home_long_count.sh")
GOLDEN = (
    CHECKER.parent.parent / "crates/af_home/tests/fixtures/long_count_day10.hashes"
)
TRIAL = "Home 960: TrialHeld { project: ProjectId(2) }"
NETS = "Home 2340: ProjectDone { project: ProjectId(1), job: MendingNets }"
RESEARCH = (
    'Home 2340: ProjectDone { project: ProjectId(2), job: Research { discovery: "PLA-2c" } }'
)
DONE = "Home replay done 2400"
DIGEST = "0123456789abcdef"
FINAL_HASH = f"Home 2400 hash {DIGEST}"
VALID_LOG = (TRIAL, NETS, RESEARCH, FINAL_HASH, DONE)
HASH_ROWS = ("layout 2", "60 0000000000000000", f"2400 {DIGEST}")


class CheckHomeLongCountTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.scratch = Path(scratch.name)
        self.log = self.scratch / "game log"
        self.hashes = self.scratch / "fixture hashes"

    def invoke(self, lines=VALID_LOG, hashes=HASH_ROWS):
        self.log.write_text("\n".join(lines) + "\n", encoding="utf-8")
        if isinstance(hashes, Path):
            fixture = hashes
        else:
            fixture = self.hashes
            fixture.write_text("\n".join(hashes) + "\n", encoding="utf-8")
        return subprocess.run(
            [sys.executable, CHECKER, self.log, fixture],
            capture_output=True,
            text=True,
            check=False,
        )

    def assert_rejected(self, reason, lines=VALID_LOG, hashes=HASH_ROWS):
        result = self.invoke(lines, hashes)
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn(reason, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_accepts_plain_messages_and_synthetic_hashes(self):
        result = self.invoke()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"tick 2400, hash {DIGEST}", result.stdout)

    def test_accepts_prefixed_messages_with_the_existing_golden_hashes(self):
        digest = GOLDEN.read_text(encoding="utf-8").splitlines()[-1].split()[1]
        messages = (
            "Home ready",
            "Home 60 hash e5a226a84e4f17c3",
            TRIAL,
            "Home 2340: BenchDay { bench: BenchId(0), project: ProjectId(2) }",
            RESEARCH,
            NETS,
            DONE,
            f"Home 2400 hash {digest}",
            "Agent playtest quit shortcut: F12",
        )
        prefix = "\x1b[2m2026-12-12T10:00:00Z\x1b[0m \x1b[32mINFO\x1b[0m aetherfall::home::driver: "
        lines = [f"{prefix}\x1b[1m{message}\x1b[0m" for message in messages]
        result = self.invoke(lines, GOLDEN)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"tick 2400, hash {digest}", result.stdout)

    def test_walk_rejects_a_different_replays_hashes_at_the_same_end_tick(self):
        tree = self.scratch / "fake checkout"
        fixtures = tree / "crates/af_home/tests/fixtures"
        fixtures.mkdir(parents=True)
        (tree / "tools").mkdir()
        shutil.copyfile(CHECKER, tree / "tools" / CHECKER.name)
        replay = GOLDEN.with_suffix(".log")
        shutil.copyfile(replay, fixtures / replay.name)
        hashes = fixtures / GOLDEN.name
        shutil.copyfile(GOLDEN, hashes)

        factory = self.scratch / "fake factory"
        walker = factory / "integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(
            '#!/bin/sh\n'
            'set -eu\n'
            'out="$PWQ_TREE/target/playtest/walk-home-long-count"\n'
            'mkdir -p "$out"\n'
            'cp "$WALK_TEST_LOG" "$out/game.log"\n',
            encoding="utf-8",
        )
        walker.chmod(0o755)
        env = dict(
            os.environ,
            PWQ_TREE=str(tree),
            DF_FACTORY=str(factory),
            WALK_TEST_LOG=str(self.log),
        )

        tick, digest = GOLDEN.read_text(encoding="utf-8").splitlines()[-1].split()
        self.assertEqual(tick, "2400")
        self.log.write_text(
            "\n".join((TRIAL, RESEARCH, NETS, DONE, f"Home {tick} hash {digest}")) + "\n",
            encoding="utf-8",
        )

        def run_walk():
            return subprocess.run(
                ["sh", WALK], env=env, capture_output=True, text=True, check=False
            )

        result = run_walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"tick 2400, hash {digest}", result.stdout)

        other = GOLDEN.with_name("shelves_and_nets.hashes")
        other_tick, other_digest = other.read_text(encoding="utf-8").splitlines()[-1].split()
        self.assertEqual(other_tick, tick)
        self.assertNotEqual(other_digest, digest)
        shutil.copyfile(other, hashes)

        result = run_walk()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn(
            f"tick 2400 hash mismatch (expected {other_digest}, got {digest})",
            result.stderr,
        )
        self.assertEqual(result.stdout, "")

    def test_rejects_each_missing_record(self):
        for missing in VALID_LOG:
            with self.subTest(missing=missing):
                reason = "expected the final Home hash" if missing == FINAL_HASH else missing
                self.assert_rejected(reason, [line for line in VALID_LOG if line != missing])

    def test_rejects_each_duplicate_record(self):
        for duplicate in VALID_LOG:
            with self.subTest(duplicate=duplicate):
                self.assert_rejected("duplicate", (*VALID_LOG, f"INFO driver: {duplicate}"))

    def test_rejects_wrong_tick_or_payload_even_with_correct_evidence(self):
        for extra in (
            TRIAL.replace("960", "959"),
            TRIAL.replace("ProjectId(2)", "ProjectId(1)"),
            NETS.replace("2340", "0"),
            RESEARCH.replace("2340", "2339"),
            RESEARCH.replace("2340", "2341"),
            RESEARCH.replace("PLA-2c", "PLA-2b"),
            NETS.replace("ProjectId(1)", "ProjectId(3)"),
            DONE.replace("2400", "24000"),
        ):
            with self.subTest(extra=extra):
                self.assert_rejected("unexpected Home evidence", (extra, *VALID_LOG))

    def test_rejects_malformed_selected_messages_even_with_correct_evidence(self):
        for malformed in (
            TRIAL.replace("960:", "abc:"),
            TRIAL.removesuffix(" }"),
            NETS.replace("2340:", "2340"),
            NETS.replace("2340:", "2340::"),
            RESEARCH + " trailing text",
            "Home replay done",
            DONE + " trailing text",
        ):
            with self.subTest(malformed=malformed):
                self.assert_rejected("unexpected Home evidence", (*VALID_LOG, malformed))

    def test_rejects_malformed_home_hashes_even_with_correct_evidence(self):
        for malformed in (
            "Home 2400 hash",
            "Home 2400: hash 0123456789abcdef",
            "Home 2400 hash 0123",
            FINAL_HASH + "0",
            FINAL_HASH + " trailing text",
            FINAL_HASH.replace("abcdef", "abcdeZ"),
        ):
            with self.subTest(malformed=malformed):
                self.assert_rejected("malformed Home hash", (*VALID_LOG, malformed))

    def test_rejects_mismatched_hash(self):
        self.assert_rejected(
            "tick 2400 hash mismatch",
            (*VALID_LOG[:3], "Home 2400 hash fedcba9876543210", DONE),
        )

    def test_rejects_hash_after_the_replay_end(self):
        self.assert_rejected(
            "expected the final Home hash at tick 2400",
            (*VALID_LOG, f"Home 2460 hash {DIGEST}"),
        )

    def test_rejects_missing_duplicate_and_malformed_fixture_evidence(self):
        for hashes, reason in (
            (HASH_ROWS[1:], "expected layout"),
            (HASH_ROWS[:-1], "expected the final hash at tick 2400"),
            ((*HASH_ROWS, HASH_ROWS[-1]), "duplicate"),
            ((*HASH_ROWS, f"2460 {DIGEST}"), "expected the final hash at tick 2400"),
            ((*HASH_ROWS[:-1], f"2400 {DIGEST} extra"), "expected <tick>"),
            ((*HASH_ROWS[:-1], "2400 0123"), "expected <tick>"),
            ((HASH_ROWS[0], "abc 0000000000000000", HASH_ROWS[-1]), "expected <tick>"),
        ):
            with self.subTest(hashes=hashes):
                self.assert_rejected(reason, hashes=hashes)

    def test_reports_unreadable_input_without_a_traceback(self):
        self.assert_rejected("No such file or directory", hashes=self.hashes)


if __name__ == "__main__":
    unittest.main()

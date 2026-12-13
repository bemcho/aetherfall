"""Offline CLI tests for the Shell replay hash comparison."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).with_name("check_soldier_replay.py").resolve()
FIXTURE = (
    SCRIPT.parent.parent / "crates/af_sim/tests/fixtures/plateau_firefight.hashes"
)
LAYOUT, *HASH_LINES = FIXTURE.read_text(encoding="utf-8").splitlines()
FRAME_HEADER = "frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms,squads,tide_dm,seen"
FIRST, SECOND, THIRD = (line.split()[1] for line in HASH_LINES[:3])


def hashes(lines, layout=LAYOUT):
    return "\n".join([layout, *lines]) + "\n"


def frames(*samples):
    rows = [FRAME_HEADER + ",frame_ms"]
    for index, (tick, hash_text) in enumerate(samples):
        rows.append(f"{index},0.000,{tick},{hash_text},0.00,,4,1200,2,16.00")
    return "\n".join(rows) + "\n"


class CheckSoldierReplayTests(unittest.TestCase):
    def setUp(self):
        self.directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.reference = self.write("fight.hashes", hashes(HASH_LINES[:3]))

    def write(self, name, contents):
        path = self.directory / name
        path.write_text(contents, encoding="utf-8")
        return path

    def check_replay(self, *captures, end="120", options=()):
        args = [sys.executable, "-B", str(SCRIPT), *options]
        if end is not None:
            args.extend(["--end-tick", end])
        return subprocess.run(
            [*args, str(self.reference), *map(str, captures)],
            cwd=self.directory,
            capture_output=True,
            text=True,
            check=False,
        )

    def assert_rejected(self, result, *details):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertNotIn("Traceback", result.stderr)
        for detail in details:
            self.assertIn(detail, result.stderr)
        self.assertEqual(result.stdout, "")

    def test_matches_the_entire_real_fixture_in_multiple_capture_formats(self):
        self.reference = FIXTURE
        full = self.write("full.hashes", hashes(HASH_LINES))
        animated = self.write("animated.hashes", hashes(HASH_LINES))
        samples = [line.split() for line in HASH_LINES]
        capsule = self.write("capsule.csv", frames(*samples, samples[-1]))
        result = self.check_replay(full, animated, capsule, end="3600")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("90 checkpoints", result.stdout)
        self.assertIn("tick 3600", result.stdout)

    def test_accepts_separate_files_with_identical_bytes(self):
        self.reference = FIXTURE
        captures = []
        for mode in ("full", "animated", "capsule"):
            capture = self.directory / f"{mode}.hashes"
            capture.write_bytes(FIXTURE.read_bytes())
            captures.append(capture)
        result = self.check_replay(*captures, end="3600")
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertIn("3 captures (90 checkpoints through tick 3600", result.stdout)

    def test_rejects_the_real_fixture_reused_for_all_captures(self):
        self.reference = FIXTURE
        self.assert_rejected(
            self.check_replay(FIXTURE, FIXTURE, FIXTURE, end="3600"),
            f"{FIXTURE}: reuses the same file as {FIXTURE}",
        )

    def test_rejects_aliases_of_the_reference_or_another_capture(self):
        capture = self.write("full.hashes", hashes(HASH_LINES[:3]))
        for original, earlier_captures in ((self.reference, ()), (capture, (capture,))):
            symlink = original.with_suffix(".symlink.csv")
            symlink.symlink_to(original.name)
            hardlink = original.with_suffix(".hardlink.hashes")
            hardlink.hardlink_to(original)
            for alias in (original, original.name, symlink, hardlink):
                with self.subTest(original=original.name, alias=alias):
                    result = self.check_replay(*earlier_captures, alias)
                    self.assert_rejected(result, f"{alias}: reuses the same file as {original}")
                    self.assertEqual(1, result.returncode)

    def test_frame_trace_accepts_consistent_repeats_and_non_checkpoints(self):
        capture = self.write(
            "full.csv",
            frames(
                (0, FIRST), (39, FIRST), (39, FIRST), (40, FIRST),
                (40, FIRST), (76, SECOND), (80, SECOND), (120, THIRD),
            ),
        )
        result = self.check_replay(capture)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_frame_traces_reject_a_shared_non_checkpoint_mismatch(self):
        checkpoints = [(40, FIRST), (80, SECOND), (120, THIRD)]
        full = self.write("full.csv", frames(*checkpoints))
        animated = self.write("animated.csv", frames((39, FIRST), *checkpoints))
        capsule = self.write("capsule.csv", frames((39, SECOND), *checkpoints))
        for earlier_captures in ((), (full,)):
            with self.subTest(earlier_captures=earlier_captures):
                result = self.check_replay(*earlier_captures, animated, capsule)
                self.assert_rejected(
                    result, str(animated), str(capsule), "hash mismatch at tick 39", FIRST, SECOND
                )
                self.assertEqual(1, result.returncode)

    def test_frame_traces_accept_different_sampling_with_matching_shared_ticks(self):
        full = self.write(
            "full.csv",
            frames((39, FIRST), (40, FIRST), (76, SECOND), (80, SECOND), (120, THIRD)),
        )
        animated = self.write("animated.hashes", hashes(HASH_LINES[:3]))
        capsule = self.write(
            "capsule.csv",
            frames(
                (40, FIRST), (75, FIRST), (76, SECOND), (76, SECOND), (80, SECOND), (120, THIRD)
            ),
        )
        result = self.check_replay(full, animated, capsule)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("3 captures (3 checkpoints through tick 120", result.stdout)

    def test_one_changed_hex_digit_fails_even_when_final_hash_matches(self):
        changed = ("0" if SECOND[0] != "0" else "1") + SECOND[1:]
        first = self.write("full.hashes", hashes(HASH_LINES[:3]))
        for name, contents in (
            ("animated.hashes", hashes([HASH_LINES[0], f"80 {changed}", HASH_LINES[2]])),
            ("animated.csv", frames((40, FIRST), (80, changed), (120, THIRD))),
        ):
            with self.subTest(name=name):
                second = self.write(name, contents)
                self.assert_rejected(
                    self.check_replay(first, second), name,
                    "hash mismatch at tick 80", SECOND, changed,
                )

    def test_rejects_conflicting_repeated_ticks_even_off_cadence(self):
        samples = [(39, FIRST), (40, FIRST), (80, SECOND), (120, THIRD)]
        for index in (0, 1, 3):
            tick, hash_text = samples[index]
            with self.subTest(tick=tick):
                conflicting = (tick, FIRST if hash_text != FIRST else SECOND)
                capture = self.write(
                    "full.csv", frames(*samples[:index + 1], conflicting, *samples[index + 1:])
                )
                self.assert_rejected(
                    self.check_replay(capture), "full.csv", f"conflicting hashes at tick {tick}"
                )

    def test_frame_trace_cannot_skip_a_checkpoint_between_renders(self):
        capture = self.write(
            "full.csv", frames((40, FIRST), (79, SECOND), (81, SECOND), (120, THIRD))
        )
        self.assert_rejected(self.check_replay(capture), "full.csv", "missing hash at tick 80")

    def test_rejects_missing_or_truncated_hash_sequences(self):
        for name, contents, tick in (
            ("gap.hashes", hashes([HASH_LINES[0], HASH_LINES[2]]), 80),
            ("prefix.hashes", hashes(HASH_LINES[:2]), 120),
            ("prefix.csv", frames((40, FIRST), (80, SECOND), (119, THIRD)), 120),
            ("empty.hashes", hashes([]), 40),
            ("empty.csv", frames(), 40),
        ):
            with self.subTest(name=name):
                capture = self.write(name, contents)
                self.assert_rejected(
                    self.check_replay(capture), name, f"missing hash at tick {tick}"
                )

    def test_rejects_identically_truncated_reference_and_capture(self):
        self.reference = self.write("fight.hashes", hashes(HASH_LINES[:2]))
        capture = self.write("full.hashes", hashes(HASH_LINES[:2]))
        self.assert_rejected(self.check_replay(capture), "fight.hashes", "missing hash at tick 120")

    def test_rejects_extra_duplicate_and_out_of_order_ticks(self):
        for name, contents, detail in (
            ("extra.hashes", hashes(HASH_LINES[:4]), "unexpected hash at tick 160"),
            ("duplicate.hashes", hashes([HASH_LINES[0], *HASH_LINES[:3]]),
             "unexpected hash at tick 40"),
            ("extra.csv", frames((40, FIRST), (80, SECOND), (120, THIRD), (121, THIRD)),
             "outside replay window"),
            ("backwards.csv", frames((40, FIRST), (80, SECOND), (79, SECOND), (120, THIRD)),
             "tick 79 follows tick 80"),
        ):
            with self.subTest(name=name):
                capture = self.write(name, contents)
                self.assert_rejected(self.check_replay(capture), name, detail)

    def test_rejects_invalid_hash_layout_and_frame_inputs(self):
        for name, contents, detail in (
            ("bad-layout.hashes", hashes(HASH_LINES[:3], "layout -1"), "expected layout"),
            ("different-layout.hashes", hashes(HASH_LINES[:3], "layout 4294967295"),
             "layout mismatch"),
            ("bad-tick.hashes", hashes([f"4294967296 {FIRST}"]), "expected <tick>"),
            ("bad-hash.hashes", hashes([f"40 {FIRST[:-1]}g"]), "16 hex digits"),
            ("bad-header.csv", "tick,hash\n", "state_hash"),
            ("duplicate-header.csv", "tick,state_hash,tick\n", "duplicate column"),
            (
                "short-row.csv", frames((40, FIRST)) + f"1,0.000,80,{SECOND}\n",
                "wrong number of columns",
            ),
            ("bad-cell.csv", frames((40, FIRST), (80, ""), (120, THIRD)), "16 hex digits"),
        ):
            with self.subTest(name=name):
                capture = self.write(name, contents)
                self.assert_rejected(self.check_replay(capture), name, detail)

    def test_rejects_invalid_cli_bounds_and_unreadable_inputs(self):
        capture = self.write("full.hashes", hashes(HASH_LINES[:3]))
        self.assert_rejected(self.check_replay(capture, end=None), "--end-tick")
        self.assert_rejected(self.check_replay(capture, end="121"), "--end-tick")
        self.assert_rejected(self.check_replay(capture, options=("--cadence", "0")), "--cadence")
        self.assert_rejected(self.check_replay(), "capture")
        self.assert_rejected(self.check_replay(self.directory / "missing.csv"), "missing.csv")
        capture.write_bytes(b"\xff")
        self.assert_rejected(self.check_replay(capture), "full.hashes", "decode")

    def test_accepts_the_recordings_cadence_and_nonzero_start(self):
        lines = [f"60 {FIRST}", f"80 {SECOND}", f"100 {THIRD}"]
        self.reference = self.write("fight.hashes", hashes(lines))
        capture = self.write("full.hashes", hashes(lines))
        result = self.check_replay(
            capture, end="100", options=("--start-tick", "40", "--cadence", "20")
        )
        self.assertEqual(result.returncode, 0, result.stderr)


if __name__ == "__main__":
    unittest.main()

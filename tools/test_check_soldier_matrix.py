"""Offline B031 coverage with synthetic traces and retained walker metadata."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))

import check_soldier_matrix as matrix  # noqa: E402
from test_summarize_soldier_probe import Evidence  # noqa: E402


NATIVE_SCREEN = "Screen 0: minimum 8 x 8, current 1920 x 1080, maximum 32767 x 32767\n"


class MatrixTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.paths = []

    def capture(self, mode, count, repeat, *, order=0, batch="batch", tier="medium", view="close",
                sha="a" * 40, display="native", frame_ms=None, draw_calls="400",
                walker_exit=0, status="complete", summary_exit=0, sampler_exit=143):
        fields = (mode, tier, view, str(count), "flat", "idle")
        tag = f"soldier-{'-'.join(fields)}-r{repeat}-o{order}-{batch}"
        out = self.root / f"walk-{tag}"
        out.mkdir()
        evidence = Evidence("/".join(fields))
        evidence.host = (
            f"trial={','.join(fields)}\nrepeat={repeat}\norder={order}\n"
            f"display_kind={display}\ndisplay=:0\nsha={sha}\nasset_root=/private/derivatives\n"
            "Architecture:            x86_64\nModel name:              Synthetic test CPU\n"
            "balanced\n"
        )
        if display == "native":
            evidence.host += NATIVE_SCREEN + "   1920x1080     60.00\n"
        for row in evidence.window:
            row["draw_calls"] = draw_calls
            if frame_ms is not None:
                row["frame_ms"] = frame_ms
        evidence.write(out)
        settings = "fullscreen" if display == "native" else "windowed"
        (out / "settings.txt").write_text(
            f"version = 1\ndisplay.mode = {settings}\ndisplay.size = 1920x1080\ndisplay.vsync = off\n",
            encoding="utf-8",
        )
        (out / "walker.log").write_text("Synthetic walker log\n", encoding="utf-8")
        (out / "trial-status.txt").write_text(
            f"tag={tag}\nstatus={status}\ncode={matrix.STATUS[status]}\n"
            f"walker_exit={walker_exit}\nsummary_exit={summary_exit}\nsampler_exit={sampler_exit}\ndetail=\n",
            encoding="utf-8",
        )
        self.paths.append(out)
        return out

    def complete(self, counts=(1, 5, 10, 20), *, omit=(), view="close"):
        cases = [("capsule", 1), *((mode, n) for n in counts for mode in ("animated", "fall"))]
        for repeat in (1, 2, 3):
            ordered = cases if repeat != 2 else list(reversed(cases))
            for order, (mode, count) in enumerate(ordered):
                if (mode, count, repeat) not in omit:
                    self.capture(mode, count, repeat, order=order, view=view)

    def check(self, code, candidate, *findings):
        actual_code, report = matrix.check_matrix(self.paths, "medium", "close")
        self.assertEqual(actual_code, code, report)
        self.assertIn(f"Timing candidate capacity: {candidate} (", report)
        self.assertIn("M3R acceptance: undecided", report)
        for finding in findings:
            self.assertIn(finding, report)
        return report

    def check_both(self, code, prefix, candidate, *findings):
        actual_code, report = matrix.check_matrix(self.paths, "medium", "both")
        self.assertEqual(actual_code, code, report)
        self.assertIn(f"Common contiguous measured prefix (rigs): {prefix}", report)
        self.assertIn(f"Common timing candidate capacity: {candidate} (", report)
        self.assertIn("M3R acceptance: undecided", report)
        for finding in findings:
            self.assertIn(finding, report)
        return report

    def test_complete_pair_at_cli_entry_point(self):
        self.complete()
        self.complete(view="wide")
        result = subprocess.run(
            [sys.executable, "-B", str(TOOLS / "check_soldier_matrix.py"),
             "--tier", "medium", "--view", "both", *map(str, self.paths)],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr or result.stdout)
        self.assertIn("M3R timing matrix for medium/close/flat/idle", result.stdout)
        self.assertIn("M3R timing matrix for medium/wide/flat/idle", result.stdout)
        self.assertIn("Common timing candidate capacity: 20 (", result.stdout)
        self.assertEqual(result.stdout.count("\nTiming candidate capacity: 20 ("), 2)

    def test_missing_view_is_incomplete_and_has_no_candidate(self):
        self.complete()
        self.check_both(
            3, 0, "none", "Timing candidate capacity: 20 (", "Timing candidate capacity: none (",
            "capsule baseline, missing repeat 1", "Common capacity measurements: incomplete (exit 3)",
        )

    def test_close_baseline_cannot_substitute_for_wide(self):
        self.complete()
        self.complete(view="wide", omit=(("capsule", 1, 2),))
        self.check_both(3, 0, "none", "capsule baseline, missing repeat 2")

    def test_views_require_matching_configuration(self):
        self.complete()
        self.complete(view="wide")
        for field, filename, old, new in (
            ("sha", "host.txt", "a" * 40, "b" * 40),
            ("Model name", "host.txt", "Synthetic test CPU", "Other test CPU"),
            ("asset_root", "host.txt", "/private/derivatives", "/other/derivatives"),
            ("adapter and driver", "game.log", "555.01", "556.01"),
            ("display.vsync", "settings.txt", "vsync = off", "vsync = on"),
        ):
            with self.subTest(field=field):
                originals = {}
                for out in self.root.glob("walk-soldier-*-medium-wide-*"):
                    artifact = out / filename
                    originals[artifact] = artifact.read_text(encoding="utf-8")
                    artifact.write_text(originals[artifact].replace(old, new), encoding="utf-8")
                try:
                    report = self.check_both(2, 0, "none", f"mixed close/wide {field}")
                    if field != "display.vsync":
                        self.assertEqual(report.count("\nTiming candidate capacity: 20 ("), 2)
                finally:
                    for artifact, original in originals.items():
                        artifact.write_text(original, encoding="utf-8")

    def test_common_prefix_uses_the_lower_view_and_preserves_budget_failure(self):
        self.complete()
        self.complete(view="wide", omit=(("fall", 10, 2),))
        out = self.capture("fall", 10, 2, view="wide", frame_ms="24.0")
        self.check_both(
            4, 5, 5, "Timing candidate capacity: 20 (", "Timing candidate capacity: 5 (",
            str(out), "OVER BUDGET: frame interval p99", "Common capacity measurements: over budget (exit 4)",
        )

    def test_common_prefix_below_five_is_not_a_candidate(self):
        self.complete()
        self.complete(view="wide", omit=(("fall", 5, 2),))
        self.check_both(3, 1, "none", "fall 5, missing repeat 2")

    def test_wide_stress_failure_is_reported_without_affecting_common_capacity(self):
        self.complete((1, 5, 10, 20, 40))
        self.complete((1, 5, 10, 20, 40), view="wide", omit=(("fall", 40, 2),))
        out = self.capture("fall", 40, 2, view="wide", walker_exit=7, status="harness-failed")
        self.check_both(
            0, 20, 20, "40-rig stress only: within budget", "40-rig stress only: invalid (exit 2)",
            str(out), "INVALID: walker exit 7",
        )

    def test_invalid_input_beats_missing_and_over_budget_in_both_view_mode(self):
        self.complete(omit=(("fall", 5, 2),))
        self.capture("fall", 5, 2, frame_ms="24.0")
        self.capture("fall", 10, 2, tier="high", view="wide")
        self.paths.append(self.root / "bad-trial-name")
        self.check_both(
            2, 0, "none", "trial belongs to a different configuration", "bad-trial-name",
            "expected a walk-soldier trial directory name", "fall 5, missing repeat 2",
            "OVER BUDGET: frame interval p99",
        )

    def test_complete_primary_matrix_returns_twenty_without_stress_or_acceptance(self):
        self.complete()
        self.check(0, 20, "40-rig stress only: incomplete", "frame interval p50 / p95 / p99")

    def test_equal_csv_contents_in_independent_files_are_accepted(self):
        self.complete(omit=(("fall", 10, 1), ("fall", 10, 2)))
        first = self.capture("fall", 10, 1)
        second = self.capture("fall", 10, 2, batch="other")
        for name in ("probe.csv", "frames.csv"):
            self.assertEqual((first / name).read_bytes(), (second / name).read_bytes())
            self.assertFalse((first / name).samefile(second / name))
        self.check(0, 20)

    def test_linked_repeat_traces_invalidate_the_affected_count(self):
        self.complete(omit=(("fall", 10, 1), ("fall", 10, 2)))
        first = self.capture("fall", 10, 1)
        second = self.capture("fall", 10, 2, batch="other")
        for name in ("probe.csv", "frames.csv"):
            source, alias = first / name, second / name
            original = alias.read_bytes()
            for link in (alias.symlink_to, alias.hardlink_to):
                with self.subTest(trace=name, link=link.__name__):
                    alias.unlink()
                    link(source)
                    try:
                        self.check(2, 5, "shared raw trace", str(source), str(alias),
                                   "fall 10 repeats 1–3: invalid, invalid, within budget")
                    finally:
                        alias.unlink()
                        alias.write_bytes(original)

    def test_shared_trace_beats_missing_and_over_budget_with_diagnostics_intact(self):
        self.complete(omit=(("fall", 10, 1), ("fall", 10, 2)))
        first = self.capture("fall", 10, 1, frame_ms="24.0")
        second = self.capture("fall", 10, 2)
        (second / "frames.csv").unlink()
        (second / "frames.csv").symlink_to(first / "frames.csv")
        (second / "probe.csv").unlink()
        (second / "probe.csv").symlink_to(second / "missing.csv")
        self.check(2, 5, "shared raw trace", "INCOMPLETE: probe.csv missing",
                   "OVER BUDGET: frame interval p99")

    def test_missing_and_dangling_traces_do_not_share_an_identity(self):
        self.complete(omit=(("fall", 10, 1), ("fall", 10, 2)))
        first = self.capture("fall", 10, 1)
        second = self.capture("fall", 10, 2)
        (first / "probe.csv").unlink()
        (second / "probe.csv").unlink()
        (second / "probe.csv").symlink_to(first / "probe.csv")
        report = self.check(3, 5, "fall 10 repeats 1–3: incomplete, incomplete, within budget")
        self.assertEqual(report.count("INCOMPLETE: probe.csv missing"), 2)

    def test_shared_stress_traces_do_not_invalidate_primary_capacity(self):
        self.complete((1, 5, 10, 20, 40), omit=(("fall", 5, 1), ("fall", 40, 1), ("fall", 40, 2)))
        primary = self.capture("fall", 5, 1) / "frames.csv"
        first_stress = self.capture("fall", 40, 1) / "frames.csv"
        second_stress = self.capture("fall", 40, 2) / "frames.csv"
        first_stress.unlink()
        first_stress.hardlink_to(primary)
        self.check(0, 20, "shared raw trace", "40-rig stress only: invalid (exit 2)",
                   "fall 40 repeats 1–3: invalid, within budget, within budget")
        first_stress.unlink()
        first_stress.symlink_to(second_stress)
        self.check(0, 20, "shared raw trace", "40-rig stress only: invalid (exit 2)",
                   "fall 40 repeats 1–3: invalid, invalid, within budget")

    def test_cli_rejects_a_frame_trace_shared_across_views(self):
        self.complete(omit=(("fall", 10, 1),))
        self.complete(view="wide", omit=(("fall", 10, 2),))
        close = self.capture("fall", 10, 1) / "frames.csv"
        wide = self.capture("fall", 10, 2, view="wide") / "frames.csv"
        wide.unlink()
        wide.symlink_to(close)
        result = subprocess.run(
            [sys.executable, "-B", str(TOOLS / "check_soldier_matrix.py"),
             "--tier", "medium", "--view", "both", *map(str, self.paths)],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn(f"{close} and {wide}", result.stdout)
        self.assertIn("Common capacity measurements: invalid (exit 2)", result.stdout)
        self.assertEqual(result.stdout.count("\nContiguous measured prefix (rigs): 5"), 2)

    def test_stress_failure_is_reported_without_reducing_twenty(self):
        self.complete((1, 5, 10, 20, 40), omit=(("fall", 40, 2),))
        self.capture("fall", 40, 2, frame_ms="24.0")
        self.check(0, 20, "40-rig stress only: over budget", "OVER BUDGET: frame interval p99")

    def test_passing_stress_and_twenty_cannot_bridge_missing_ten(self):
        self.complete((1, 5, 10, 20, 40), omit=(("animated", 10, 2),))
        self.check(3, 5, "animated 10, missing repeat 2", "40-rig stress only: within budget")

    def test_two_repeats_and_one_rig_are_below_minimum(self):
        self.complete((1, 5), omit=(("fall", 5, 3),))
        self.check(3, "none", "fall 5, missing repeat 3", "Contiguous measured prefix (rigs): 1")

    def test_missing_capsule_baseline_blocks_candidate(self):
        self.complete(omit=tuple(("capsule", 1, n) for n in (1, 2, 3)))
        self.check(3, "none", "capsule baseline, missing repeat 1")

    def test_duplicate_repeat_across_batches_blocks_that_count(self):
        self.complete()
        duplicate = self.capture("fall", 10, 2, order=8, batch="other")
        self.check(2, 5, "fall 10, duplicate repeat 2", str(duplicate))

    def test_missing_measurements_and_budget_failure_both_survive(self):
        self.complete(omit=(("fall", 10, 2),))
        out = self.capture("fall", 10, 2, frame_ms="24.0")
        (out / "vram.csv").unlink()
        self.check(3, 5, "INCOMPLETE: adapter-matched VRAM", "OVER BUDGET: frame interval p95")

    def test_complete_budget_failure_at_twenty_keeps_ten(self):
        self.complete(omit=(("fall", 20, 3),))
        self.capture("fall", 20, 3, frame_ms="17.0")
        self.check(4, 10, "OVER BUDGET: frame interval p95", "Capacity measurements: over budget")

    def test_failed_walker_takes_precedence_over_retained_and_fresh_summaries(self):
        self.complete((1, 5), omit=(("fall", 5, 2),))
        out = self.capture("fall", 5, 2, walker_exit=7, status="harness-failed", summary_exit=0)
        (out / "vram.csv").unlink()
        self.check(2, "none", "INVALID: walker exit 7", "INCOMPLETE: adapter-matched VRAM")

    def test_retained_sampler_failure_blocks_a_passing_window(self):
        self.complete((1, 5), omit=(("animated", 5, 2),))
        self.capture("animated", 5, 2, status="harness-failed", sampler_exit=1)
        self.check(2, "none", "INVALID: sampler exit 1", "INVALID: retained trial status harness-failed")

    def test_mixed_build_or_wrong_configuration_prevents_candidate(self):
        self.complete((1, 5), omit=(("fall", 5, 2),))
        self.capture("fall", 5, 2, sha="b" * 40)
        self.capture("animated", 10, 1, tier="high")
        self.check(2, "none", "mixed matrix sha", "trial belongs to a different configuration")

    def test_missing_host_configuration_blocks_candidate(self):
        self.complete(omit=(("fall", 5, 2),))
        host = self.capture("fall", 5, 2) / "host.txt"
        original = host.read_text(encoding="utf-8")
        for field, line, replacement in (
            ("Architecture", "Architecture:            x86_64\n", ""),
            ("Model name", "Model name:              Synthetic test CPU\n", "Model name:   \n"),
            ("power profile", "balanced\n", "powerprofilesctl unavailable\n"),
            ("native display resolution", NATIVE_SCREEN, ""),
        ):
            with self.subTest(field=field):
                host.write_text(original.replace(line, replacement), encoding="utf-8")
                self.check(3, "none", f"INCOMPLETE: host.txt: missing {field}")

    def test_mismatched_host_configuration_blocks_candidate(self):
        self.complete(omit=(("fall", 5, 2),))
        host = self.capture("fall", 5, 2) / "host.txt"
        original = host.read_text(encoding="utf-8")
        for field, value, replacement in (
            ("Architecture", "x86_64", "aarch64"),
            ("Model name", "Synthetic test CPU", "Other test CPU"),
            ("power profile", "balanced", "performance"),
        ):
            with self.subTest(field=field):
                host.write_text(original.replace(value, replacement), encoding="utf-8")
                self.check(2, "none", f"INVALID: mixed matrix {field}")

    def test_native_current_resolution_must_match_requested_extent(self):
        self.complete(omit=(("fall", 5, 2),))
        host = self.capture("fall", 5, 2) / "host.txt"
        original = host.read_text(encoding="utf-8")
        host.write_text(original.replace("current 1920 x 1080", "current 2560 x 1440"), encoding="utf-8")
        self.check(2, "none", "INVALID: host.txt: native display resolution is 2560x1440, expected 1920x1080")

    def test_mismatched_stress_resolution_keeps_primary_candidate(self):
        self.complete((1, 5, 10, 20, 40), omit=(("fall", 40, 2),))
        host = self.capture("fall", 40, 2) / "host.txt"
        original = host.read_text(encoding="utf-8")
        host.write_text(original.replace("current 1920 x 1080", "current 2560 x 1440"), encoding="utf-8")
        self.check(0, 20, "40-rig stress only: invalid", "40-rig stress: mixed native display resolution")

    def test_wrong_host_identity_and_missing_status_are_detected(self):
        out = self.capture("fall", 1, 2)
        host = out / "host.txt"
        host.write_text(host.read_text(encoding="utf-8").replace("repeat=2", "repeat=1"), encoding="utf-8")
        (out / "trial-status.txt").unlink()
        self.check(2, "none", "host repeat disagrees with directory", "trial-status.txt missing")

    def test_late_draw_counter_can_close_an_incomplete_summary(self):
        self.complete(omit=(("fall", 20, 2),))
        out = self.capture("fall", 20, 2, draw_calls="", status="incomplete", summary_exit=3)
        self.check(3, 10, "INCOMPLETE: exact draw counts for the complete window")
        draws = "frame_index,draw_calls\n" + "".join(f"{1000 + n},400\n" for n in range(600))
        (out / "draw-calls.csv").write_text(draws, encoding="utf-8")
        self.check(0, 20, "Capacity measurements: within budget")

    def test_xvfb_is_incomplete_at_cli_entry_point(self):
        out = self.capture("capsule", 1, 1, display="xvfb", status="incomplete", summary_exit=3)
        result = subprocess.run(
            [sys.executable, "-B", str(TOOLS / "check_soldier_matrix.py"),
             "--tier", "medium", "--view", "close", str(out)],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 3, result.stderr)
        self.assertIn("INCOMPLETE: uncapped native repeat", result.stdout)
        self.assertIn("M3R acceptance: undecided", result.stdout)


if __name__ == "__main__":
    unittest.main()

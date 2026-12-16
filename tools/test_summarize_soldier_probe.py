"""Offline tests for the M3R soldier-probe summary tool (B031 T1).

Run from the repository root with either of:
    python3 tools/test_summarize_soldier_probe.py
    python3 -m unittest discover -s tools -p 'test_summarize_soldier_probe.py'

Every fixture is synthetic and written to a temporary directory. The tests need
no GPU, game binary, network or dependency beyond the standard library.
"""

import contextlib
import csv
from fractions import Fraction
import io
import itertools
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))  # Lets `python3 -m unittest` from the repository root import the tool.

import summarize_soldier_probe as tool  # noqa: E402

SCRIPT = TOOLS / "summarize_soldier_probe.py"
TRIAL = "fall/medium/close/5/flat/idle"
GPU = "Test GPU 9000"
ROWS = 600  # Frames inside the window: 30 s at 20 frames per second.
RESETS = (0, 120, 240, 360, 480)  # One empty frame at the start of each six-second cohort.
COLUMNS = [
    "trial", "frame_index", "age_s", "elapsed_s", "tick", "width", "height",
    "present_mode", "ready_rigs", "activation", "active_rigs", "bodies", "joints",
    "steps", "dropped_steps", "frame_ms", "pose_ms", "solver_ms", "gpu_ms",
    "gpu_fresh", "visible_probe_rigs", "max_gap_m", "penetration_m",
    "peak_spin_rad_s", "settled", "sleeping", "cpu_visible_triangles",
    "gpu_clipper_primitives_out", "draw_calls", "extra",
]
VRAM_HEADER = (
    "timestamp, index, name, driver_version, memory.total [MiB], "
    "memory.used [MiB], pstate"
)


def probe_row(i, trial, resets=RESETS):
    """Window row `i` (0..599). Rows -5..-1 precede the window and 600 follows it.

    frame_ms is deliberately unrelated to the 50 ms spacing of age_s: the tool
    cross-checks the physics clock against it only through the discarded
    reset frames, and 14 ms keeps every budget comfortably met.
    """
    mode, _, view, count, _, _ = trial.split("/")
    size = 0 if mode == "capsule" else {"close": 40, "wide": 200, "fixture": 1}.get(view, 40)
    falling = mode == "fall" and i >= 0
    target = int(count) if count.isdecimal() else 0
    active = target if falling and i not in resets else 0
    activating = falling and i - 1 in resets
    age = 10 + i * 0.05
    return {
        "trial": trial,
        "frame_index": str(1000 + i),
        "age_s": f"{age:.3f}",
        "elapsed_s": f"{age + 2:.4f}",
        "tick": str(200 + i),
        "width": "1920",
        "height": "1080",
        "present_mode": "AutoNoVsync",
        "ready_rigs": str(size),
        "activation": "1" if activating else "0",
        "active_rigs": str(active),
        "bodies": str(active * 12),
        "joints": str(active * 11),
        "steps": ("7" if activating else "6") if active else "0",
        "dropped_steps": "0",
        "frame_ms": "14.000",
        "pose_ms": "0.500",
        "solver_ms": "1.000",
        "gpu_ms": "6.000",
        "gpu_fresh": "1",
        "visible_probe_rigs": str(min(size, 5)),
        "max_gap_m": "0.010",
        "penetration_m": "0.002",
        "peak_spin_rad_s": "3.0",
        "settled": str(active),
        "sleeping": "0",
        "cpu_visible_triangles": "150000",
        "gpu_clipper_primitives_out": "120000",
        "draw_calls": "400",
        "extra": "ignored",
    }


def vram_line(k, index=0, name=GPU, used=None):
    used = f"{4000 + k} MiB" if used is None else used
    return f"2026/12/12 10:00:{k % 60:02d}.000, {index}, {name}, 555.01, 12288 MiB, {used}, P0"


def write_csv(path, columns, rows):
    with path.open("w", newline="", encoding="utf-8") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(columns)
        for row in rows:
            writer.writerow([row[column] for column in columns])


class Evidence:
    """A mutable, fully valid synthetic trial. Tests break one property at a time."""

    def __init__(self, trial=TRIAL, *, resets=RESETS):
        self.columns = list(COLUMNS)
        self.rows = [probe_row(i, trial, resets) for i in range(-5, ROWS + 1)]
        self.window = self.rows[5 : 5 + ROWS]  # The same dicts: edits show in both.
        blank = dict(self.rows[0], frame_index="990", age_s="")
        self.rows.insert(0, blank)
        self.trace = {
            int(row["frame_index"]): {
                "frame_index": row["frame_index"],
                "elapsed_s": row["elapsed_s"],
                "tick": row["tick"],
            }
            for row in self.rows[1:]
        }
        self.game_log = (
            f"INFO aetherfall::soldier_probe::evidence: Soldier probe adapter Vulkan, {GPU}, "
            "NVIDIA, 555.01\nGame ready\n"
        )
        self.host = "kernel=7.0\ndisplay_kind=native\n"
        self.vram = [VRAM_HEADER]
        self.vram += [vram_line(k) for k in range(40)]
        self.vram += [vram_line(k, index=1, name="Other GPU", used="12000 MiB") for k in range(40)]
        self.draw_trace = None  # {frame_index: draw_calls} when draw-calls.csv exists.

    @classmethod
    def control(cls):
        return cls("capsule/medium/close/5/flat/idle")

    def full_draw_trace(self, value="400"):
        return {1000 + i: value for i in range(ROWS)}

    def write_traces(self, out, probe_path):
        write_csv(probe_path, self.columns, self.rows)
        write_csv(out / "frames.csv", ["frame_index", "elapsed_s", "tick"], self.trace.values())
        (out / "game.log").write_text(self.game_log, encoding="utf-8")
        if self.draw_trace is not None:
            rows = [{"frame_index": str(k), "draw_calls": v} for k, v in self.draw_trace.items()]
            write_csv(out / "draw-calls.csv", ["frame_index", "draw_calls"], rows)

    def write(self, out):
        self.write_traces(out, out / "probe.csv")
        (out / "host.txt").write_text(self.host, encoding="utf-8")
        (out / "vram.csv").write_text("\n".join(self.vram) + "\n", encoding="utf-8")


class ProbeCase(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)

    def materialize(self, evidence=None, omit=()):
        out = Path(tempfile.mkdtemp(dir=self.root))
        (evidence if evidence is not None else Evidence()).write(out)
        for name in omit:
            (out / name).unlink()
        return out

    def summarize(self, evidence=None, omit=()):
        return tool.summarize(self.materialize(evidence, omit))

    def with_cell(self, field, value, row=50):
        evidence = Evidence()
        evidence.window[row][field] = value
        return self.summarize(evidence)

    def assertMentions(self, messages, *fragments):
        self.assertTrue(any(all(f in m for f in fragments) for m in messages), messages)

    def assertClean(self, report):
        self.assertEqual((report.invalid, report.incomplete, report.over_budget), ([], [], []))
        self.assertEqual(report.code, 0)

    def assertCode(self, report, code):
        self.assertEqual(report.code, code, report.render())


class PercentileTests(unittest.TestCase):
    def test_nearest_rank_boundaries(self):
        cases = {
            1: (1, 1, 1),
            2: (1, 2, 2),
            20: (10, 19, 20),
            100: (50, 95, 99),
            101: (51, 96, 100),
            600: (300, 570, 594),
            1000: (500, 950, 990),
        }
        for n, expected in cases.items():
            values = list(range(1, n + 1))
            with self.subTest(n=n):
                self.assertEqual(tuple(tool.percentile(values, p) for p in (50, 95, 99)), expected)

    def test_matches_exact_fractions_for_every_size(self):
        for n in range(1, 401):
            values = list(range(1, n + 1))
            for pct in (50, 95, 99):
                expected = math.ceil(Fraction(pct * n, 100))
                self.assertEqual(tool.percentile(values, pct), expected, (n, pct))

    def test_input_order_is_irrelevant_and_input_is_not_changed(self):
        values = [5.0, 1.0, 4.0, 2.0, 3.0]
        before = list(values)
        self.assertEqual(tool.percentile(values, 50), 3.0)
        self.assertEqual(tool.percentile(values, 95), 5.0)
        self.assertEqual(values, before)

    def test_refuses_what_it_cannot_rank(self):
        with self.assertRaises(ValueError):
            tool.percentile([], 50)
        for bad in ([1.0, float("nan")], [1.0, float("inf")], [float("-inf")]):
            with self.assertRaises(ValueError):
                tool.percentile(bad, 50)
        for pct in (0, 101, -1, 95.5, "95", True):
            with self.subTest(pct=pct), self.assertRaises(ValueError):
                tool.percentile([1.0, 2.0], pct)

    def test_text_form_marks_no_samples_as_missing(self):
        self.assertEqual(tool.percentiles([]), "missing")
        self.assertEqual(tool.percentiles([2.0]), "2.000 / 2.000 / 2.000")


class ContractTests(unittest.TestCase):
    def test_exit_codes_and_thresholds_are_preserved(self):
        self.assertEqual(
            (tool.EXIT_OK, tool.EXIT_INVALID, tool.EXIT_INCOMPLETE, tool.EXIT_OVER_BUDGET),
            (0, 2, 3, 4),
        )
        self.assertEqual(
            (
                tool.FRAME_P95_LIMIT_MS, tool.FRAME_P99_LIMIT_MS,
                tool.POSE_SOLVER_P95_LIMIT_MS, tool.GPU_P95_LIMIT_MS,
                tool.DRAW_CALLS_LIMIT, tool.VISIBLE_TRIANGLES_LIMIT,
                tool.GPU_FRESH_MIN_PERCENT, tool.VRAM_MIN_SAMPLES,
                tool.WINDOW_START_S, tool.WINDOW_END_S,
            ),
            (16.6, 22.0, 3.0, 15.0, 1_500, 2_000_000, 90, 30, 10.0, 40.0),
        )

    def test_priority_is_invalid_then_incomplete_then_over_budget_then_ok(self):
        for invalid, incomplete, over in itertools.product((False, True), repeat=3):
            report = tool.Report()
            for flag, bucket in (
                (invalid, report.invalid),
                (incomplete, report.incomplete),
                (over, report.over_budget),
            ):
                if flag:
                    bucket.append("finding")
            expected = 2 if invalid else 3 if incomplete else 4 if over else 0
            self.assertEqual(report.code, expected, (invalid, incomplete, over))


class ValidEvidenceTests(ProbeCase):
    def test_complete_flat_fall_is_within_thresholds(self):
        self.assertClean(self.summarize())

    def test_complete_control_is_within_thresholds(self):
        self.assertClean(self.summarize(Evidence.control()))
        self.assertClean(self.summarize(Evidence("animated/medium/close/5/flat/idle")))

    def test_window_can_start_occupied_and_end_on_activation(self):
        evidence = Evidence(resets=(118, 238, 358, 478, 598))
        self.assertClean(self.summarize(evidence))

    def test_rows_outside_the_window_and_blank_ages_are_not_measured(self):
        evidence = Evidence()
        # The fixture already has rows before and after the window and one with no age.
        self.assertEqual(len(evidence.rows), ROWS + 7)
        report = self.summarize(evidence)
        self.assertClean(report)
        self.assertIn("600 frames over 29.950 s", report.lines[0])

    def test_summary_lines_keep_the_reference_figures(self):
        text = self.summarize().render()
        for line in (
            f"{TRIAL} | 600 frames over 29.950 s | match ticks 599 | solver steps 3575",
            "frame interval p50 / p95 / p99 ms (600 samples) = 14.000 / 14.000 / 14.000",
            "pose + solver CPU p50 / p95 / p99 ms (600 samples) = 1.500 / 1.500 / 1.500",
            "GPU p50 / p95 / p99 ms (600 samples) = 6.000 / 6.000 / 6.000",
            "worst frame interval after synchronized activation = 14.000 ms",
            "peak simultaneous rigs = 5, visible skinned rigs = 5-5",
            "peak bodies = 60, joints = 55",
            "peak draw calls = 400",
            "VRAM peak = 4039 MiB, minimum headroom = 8249 MiB",
        ):
            self.assertIn(line, text.splitlines())
        self.assertIn("within thresholds", text.splitlines()[-1])

    def test_stale_gpu_values_are_excluded_from_the_budget(self):
        evidence = Evidence()
        for i in range(10, 70):
            evidence.window[i].update(gpu_fresh="0", gpu_ms="50" if i < 40 else "")
        self.assertClean(self.summarize(evidence))

    def test_columns_the_tool_does_not_use_are_not_required(self):
        evidence = Evidence()  # Already carries an unused "extra" column.
        evidence.columns.remove("extra")
        self.assertClean(self.summarize(evidence))

    def test_clipper_evidence_needs_only_one_positive_sample(self):
        evidence = Evidence()
        for row in evidence.window[1:]:
            row["gpu_clipper_primitives_out"] = ""
        self.assertClean(self.summarize(evidence))

    def test_draw_trace_replaces_probe_column(self):
        evidence = Evidence()
        evidence.draw_trace = evidence.full_draw_trace("400")
        evidence.columns.remove("draw_calls")
        self.assertClean(self.summarize(evidence))

    def test_tier_selects_the_joint_gap_limit(self):
        stock = Evidence("fall/stock/fixture/1/flat/idle")
        other = Evidence("fall/high/fixture/1/flat/idle")
        for evidence in (stock, other):
            evidence.window[20]["max_gap_m"] = "0.017"
        self.assertClean(self.summarize(stock))
        report = self.summarize(other)
        self.assertCode(report, 2)
        self.assertIn("joint gap above 1% of height", report.invalid)

    def test_edge_case_is_never_accepted_without_motion_review(self):
        report = self.summarize(Evidence("fall/medium/close/5/rim/idle"))
        self.assertCode(report, 3)
        self.assertEqual(report.incomplete, ["motion review of edge case"])
        self.assertEqual((report.invalid, report.over_budget), ([], []))
        self.assertNotIn("within thresholds", report.render())


class InvalidEvidenceTests(ProbeCase):
    FLOATS = (
        "frame_ms", "pose_ms", "solver_ms", "max_gap_m", "penetration_m",
        "peak_spin_rad_s",
    )
    MEASURED = ("gpu_ms", "gpu_clipper_primitives_out")
    MEASURED_COUNTS = ("cpu_visible_triangles", "draw_calls")
    WHOLE = (
        "frame_index", "tick", "width", "height", "ready_rigs", "active_rigs", "bodies",
        "joints", "steps", "dropped_steps", "visible_probe_rigs", "settled", "sleeping",
    )

    def test_nonfinite_measurements_are_rejected(self):
        for field in self.FLOATS + self.MEASURED:
            for value in ("nan", "-inf", "1e999"):
                with self.subTest(field=field, value=value):
                    report = self.with_cell(field, value)
                    self.assertCode(report, 2)
                    self.assertMentions(report.invalid, field, "nonfinite")
        evidence = Evidence()
        evidence.window[50].update(gpu_fresh="0", gpu_ms="nan")
        report = self.summarize(evidence)
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "gpu_ms", "nonfinite")

    def test_nonfinite_spellings_are_rejected(self):
        for value in ("NaN", "inf", "+Inf", "Infinity", "-infinity"):
            with self.subTest(value=value):
                report = self.with_cell("frame_ms", value)
                self.assertCode(report, 2)
                self.assertMentions(report.invalid, "frame_ms", "nonfinite")

    def test_nonfinite_combined_cpu_time_is_invalid(self):
        evidence = Evidence()
        evidence.window[50].update(pose_ms="1e308", solver_ms="1e308")
        report = self.summarize(evidence)
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "pose_ms + solver_ms", "nonfinite")

    def test_malformed_measurements_are_rejected(self):
        for field in self.FLOATS:
            for value in ("abc", "1_0", ""):
                with self.subTest(field=field, value=value):
                    report = self.with_cell(field, value)
                    self.assertCode(report, 2)
                    self.assertMentions(report.invalid, field)
        for field in self.MEASURED:
            for value in ("abc", "1_0", "0x10"):
                with self.subTest(field=field, value=value):
                    report = self.with_cell(field, value)
                    self.assertCode(report, 2)
                    self.assertMentions(report.invalid, field, "malformed")
        for field in self.WHOLE:
            for value in ("1.5", "-1", ""):
                with self.subTest(field=field, value=value):
                    report = self.with_cell(field, value)
                    self.assertCode(report, 2)
                    self.assertMentions(report.invalid, field)
        for field in self.MEASURED_COUNTS:
            for value in ("1.5", "nan", "-inf"):
                with self.subTest(field=field, value=value):
                    report = self.with_cell(field, value)
                    self.assertCode(report, 2)
                    self.assertMentions(report.invalid, field, "whole number")
        for field, value in (("activation", "2"), ("gpu_fresh", "yes"), ("gpu_fresh", "")):
            with self.subTest(field=field, value=value):
                self.assertCode(self.with_cell(field, value), 2)

    def test_negative_and_zero_measurements_are_rejected(self):
        cases = (
            ("frame_ms", "-1"), ("frame_ms", "0"), ("pose_ms", "-0.1"), ("solver_ms", "-1"),
            ("max_gap_m", "-0.01"), ("peak_spin_rad_s", "-1"), ("sleeping", "-1"),
            ("gpu_ms", "-6"), ("cpu_visible_triangles", "-1"),
            ("gpu_clipper_primitives_out", "-1"), ("draw_calls", "-1"),
        )
        for field, value in cases:
            with self.subTest(field=field, value=value):
                report = self.with_cell(field, value)
                self.assertCode(report, 2)
                self.assertMentions(report.invalid, field)

    def test_bad_age_is_invalid_even_outside_the_window(self):
        for value in ("nan", "inf", "abc"):
            with self.subTest(value=value):
                evidence = Evidence()
                evidence.rows[1]["age_s"] = value  # A frame before the window.
                report = self.summarize(evidence)
                self.assertCode(report, 2)
                self.assertMentions(report.invalid, "age_s")

    def test_bad_label_is_invalid(self):
        for label in (
            "fall/medium/close/5/flat",
            "fall/medium/close/five/flat/idle",
            "fall/medium/huge/5/flat/idle",
            "fall/stock/close/5/flat/idle",
            "fall/medium/fixture/5/flat/idle",
            "fall/medium/close/0/flat/idle",
            "fall/lite/close/5/flat/idle",
            "fall/medium/close/5/edge/idle",
            "fall/medium/close/5/flat/side",
            "idle/medium/close/5/flat/idle",
            "",
        ):
            with self.subTest(label=label):
                evidence = Evidence()
                for row in evidence.rows:
                    row["trial"] = label
                report = self.summarize(evidence)
                self.assertCode(report, 2)
                self.assertMentions(report.invalid, "trial label")

    def test_recorded_host_trial_must_match_probe_label(self):
        evidence = Evidence()
        native_host = evidence.host
        evidence.host = native_host + "trial=" + TRIAL.replace("/", ",") + "\n"
        self.assertClean(self.summarize(evidence))
        for extra in ("trial=fall,high,close,5,flat,idle", "trial=", "trial=" + TRIAL):
            with self.subTest(extra=extra):
                evidence.host = native_host + extra + "\n"
                report = self.summarize(evidence)
                self.assertCode(report, 2)
                self.assertMentions(report.invalid, "host trial does not match probe trial")

    def test_structural_damage_is_invalid(self):
        out = self.materialize()
        lines = (out / "probe.csv").read_text(encoding="utf-8").splitlines()
        lines[100] = lines[100].rsplit(",", 1)[0]
        (out / "probe.csv").write_text("\n".join(lines) + "\n", encoding="utf-8")
        report = tool.summarize(out)
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "probe.csv line 101", "cells")

        out = self.materialize()
        lines = (out / "frames.csv").read_text(encoding="utf-8").splitlines()
        lines[10] += ",extra"
        (out / "frames.csv").write_text("\n".join(lines) + "\n", encoding="utf-8")
        self.assertMentions(tool.summarize(out).invalid, "frames.csv", "cells")

        evidence = Evidence()
        evidence.columns.remove("frame_ms")
        report = self.summarize(evidence)
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "missing column frame_ms")

        evidence = Evidence()
        evidence.columns.remove("draw_calls")  # Required when there is no draw trace.
        self.assertMentions(self.summarize(evidence).invalid, "missing column draw_calls")

    def test_csv_quoting_error_is_invalid(self):
        out = self.materialize()
        with (out / "probe.csv").open("a", encoding="utf-8") as stream:
            stream.write('"cell"garbage\n')
        report = tool.summarize(out)
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "probe.csv", "unreadable")

    def test_duplicate_and_malformed_companion_frame_ids_are_invalid(self):
        for name, cells in (("frames.csv", "12.0000,200"), ("draw-calls.csv", "400")):
            for index, problem in (("1000", "duplicate frame"), ("nan", "whole number")):
                with self.subTest(file=name, index=index):
                    evidence = Evidence()
                    evidence.draw_trace = evidence.full_draw_trace()
                    out = self.materialize(evidence)
                    with (out / name).open("a", encoding="utf-8") as stream:
                        stream.write(f"{index},{cells}\n")
                    report = tool.summarize(out)
                    self.assertCode(report, 2)
                    self.assertMentions(report.invalid, name, "frame_index", problem)

    def test_unreadable_input_is_invalid(self):
        out = Path(tempfile.mkdtemp(dir=self.root))
        (out / "probe.csv").mkdir()
        report = tool.summarize(out)
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "probe.csv", "unreadable")

        out = Path(tempfile.mkdtemp(dir=self.root))
        (out / "probe.csv").write_bytes(b"trial,frame_index\n\xff\xfe\n")
        report = tool.summarize(out)
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "probe.csv", "unreadable")

        report = tool.summarize(self.root / "does-not-exist")
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "not a directory")

    def test_unknown_errors_are_invalid(self):
        out = self.materialize()
        with mock.patch.object(tool, "read_table", side_effect=RuntimeError("boom")):
            report = tool.summarize(out)
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "unexpected RuntimeError", "boom")

    def test_failed_consistency_checks_are_invalid(self):
        def thin_out(evidence):
            for row in evidence.window:
                if row["steps"] != "0":
                    row["steps"] = "8"

        def truncate(evidence):
            evidence.rows = [r for r in evidence.rows if int(r["frame_index"]) < 1580]

        cases = (
            ("incomplete 30 s time span", truncate),
            ("probe frame gap", lambda e: e.rows.remove(e.window[250])),
            ("probe clock moved backwards", lambda e: e.window[250].update(age_s="20.000")),
            ("trial changed", lambda e: e.window[10].update(trial="fall/medium/close/5/flat/stride")),
            ("stock trace join failed", lambda e: e.trace.pop(1010)),
            ("stock trace join failed", lambda e: e.trace[1010].update(tick="1")),
            ("stock trace join failed", lambda e: e.trace[1010].update(elapsed_s="0.001")),
            ("match clock deviated from 20 Hz", lambda e: e.window[599].update(tick="700")),
            (
                "unexpected physical extent or requested present mode",
                lambda e: e.window[3].update(width="1280"),
            ),
            (
                "unexpected physical extent or requested present mode",
                lambda e: e.window[3].update(present_mode="Fifo"),
            ),
            (
                "game log reports a panic",
                lambda e: setattr(e, "game_log", e.game_log + "thread 'main' panicked at x\n"),
            ),
            (
                "missing hardware-adapter line in game log",
                lambda e: setattr(e, "game_log", "Game ready\n"),
            ),
            ("skinned roster incomplete", lambda e: e.window[7].update(ready_rigs="39")),
            ("unexpected concurrent rig count", lambda e: e.window[50].update(active_rigs="4")),
            ("unexpected part or joint occupancy", lambda e: e.window[50].update(bodies="59")),
            ("solver catch-up cap exceeded", lambda e: e.window[50].update(steps="9")),
            ("physics steps dropped", lambda e: e.window[50].update(dropped_steps="1")),
            (
                "expected five synchronized activations and one empty frame per reset",
                lambda e: e.window[RESETS[1] + 1].update(activation="0"),
            ),
            ("physics clock deviated from 120 Hz", thin_out),
            ("joint gap above 1% of height", lambda e: e.window[20].update(max_gap_m="0.0185")),
            ("flat cohort missed supported rest", lambda e: e.window[RESETS[1] - 1].update(settled="4")),
            ("final flat cohort missed supported rest", lambda e: e.window[599].update(settled="4")),
            (
                "probe roster out of view",
                lambda e: [row.update(visible_probe_rigs="4") for row in e.window],
            ),
        )
        for message, mutate in cases:
            with self.subTest(message):
                evidence = Evidence()
                mutate(evidence)
                report = self.summarize(evidence)
                self.assertCode(report, 2)
                self.assertIn(message, report.invalid)

    def test_idle_solver_step_is_invalid_even_with_unchanged_total(self):
        for reset in RESETS[:2]:
            with self.subTest(reset=reset):
                evidence = Evidence()
                evidence.window[reset]["steps"] = "1"
                evidence.window[reset + 1]["steps"] = "6"
                report = self.summarize(evidence)
                self.assertIn("solver steps 3575", report.lines[0])
                self.assertCode(report, 2)
                self.assertEqual(report.invalid, ["solver ran on an empty reset frame"])

    def test_five_flags_must_match_the_reset_transitions(self):
        for reset, offset in itertools.product(RESETS[:2], (0, 2)):
            with self.subTest(reset=reset, offset=offset):
                evidence = Evidence()
                evidence.window[reset + 1]["activation"] = "0"
                evidence.window[reset + offset]["activation"] = "1"
                self.assertEqual(sum(int(row["activation"]) for row in evidence.window), 5)
                report = self.summarize(evidence)
                self.assertCode(report, 2)
                self.assertEqual(report.invalid, ["activation does not match reset transition"])

    def test_consecutive_resets_cannot_activate_an_empty_frame(self):
        evidence = Evidence(resets=(0, 120, 121, 360, 480))
        report = self.summarize(evidence)
        self.assertCode(report, 2)
        self.assertIn("activation does not match reset transition", report.invalid)
        self.assertIn("flat cohort missed supported rest", report.invalid)

    def test_reset_and_activation_cannot_wrap_across_window_boundaries(self):
        # A reset just before the window flags row zero. The last reset's
        # activation falls at age 40, outside the five measured flags.
        evidence = Evidence(resets=(-1, 119, 239, 359, 479, 599))
        report = self.summarize(evidence)
        self.assertCode(report, 2)
        self.assertIn("activation does not match reset transition", report.invalid)
        self.assertIn("final flat cohort missed supported rest", report.invalid)

    def test_control_must_not_run_physics(self):
        for field, value in (("steps", "1"), ("activation", "1")):
            with self.subTest(field=field):
                evidence = Evidence.control()
                evidence.window[10][field] = value
                report = self.summarize(evidence)
                self.assertCode(report, 2)
                self.assertIn("physics ran during a control", report.invalid)

    def test_impossible_vram_readings_are_invalid(self):
        for used in ("99999 MiB", "12.5 MiB", "-4 MiB"):
            with self.subTest(used=used):
                evidence = Evidence()
                evidence.vram[6] = vram_line(5, used=used)
                report = self.summarize(evidence)
                self.assertCode(report, 2)
                self.assertMentions(report.invalid, "vram.csv")

    def test_malformed_vram_rows_are_invalid(self):
        for row in (vram_line(1).rsplit(",", 1)[0], vram_line(1, index="nan"), vram_line(1, used="inf")):
            with self.subTest(row=row):
                evidence = Evidence()
                evidence.vram.append(row)
                report = self.summarize(evidence)
                self.assertCode(report, 2)
                self.assertMentions(report.invalid, "vram.csv")

    def test_malformed_vram_on_another_adapter_is_invalid(self):
        evidence = Evidence()
        evidence.vram.append(vram_line(1, index=1, name="Other GPU", used="garbage"))
        self.assertMentions(self.summarize(evidence).invalid, "malformed memory reading")


class MissingEvidenceTests(ProbeCase):
    def test_absent_files_are_incomplete_not_invalid_or_over_budget(self):
        cases = (
            ("probe.csv", "probe.csv missing"),
            ("frames.csv", "frames.csv missing"),
            ("game.log", "game.log missing"),
            ("host.txt", "host.txt missing"),
            ("vram.csv", "adapter-matched VRAM samples"),
        )
        for name, fragment in cases:
            with self.subTest(name):
                report = self.summarize(omit=(name,))
                self.assertCode(report, 3)
                self.assertMentions(report.incomplete, fragment)
                self.assertEqual((report.invalid, report.over_budget), ([], []))
                self.assertNotIn("within thresholds", report.render())

    def test_absent_probe_is_the_only_finding_without_a_window(self):
        report = self.summarize(omit=("probe.csv",))
        self.assertEqual(report.incomplete, ["probe.csv missing"])

    def test_no_frames_in_the_window_is_incomplete(self):
        empty_table = Evidence()
        empty_table.rows = []
        before_window = Evidence()
        for row in before_window.rows:
            row["age_s"] = "5.000"
        for label, evidence in (("header only", empty_table), ("outside", before_window)):
            with self.subTest(label):
                report = self.summarize(evidence)
                self.assertCode(report, 3)
                self.assertMentions(report.incomplete, "no frames in the 10-40 s")
        out = self.materialize()
        (out / "probe.csv").write_text("", encoding="utf-8")
        self.assertCode(tool.summarize(out), 3)

    def test_host_must_report_an_uncapped_native_run(self):
        for host in (
            "display_kind=vsync\n",
            "display_kind=native_capped\n",
            "xdisplay_kind=native\n",
            "",
        ):
            with self.subTest(host=host):
                evidence = Evidence()
                evidence.host = host
                report = self.summarize(evidence)
                self.assertCode(report, 3)
                self.assertEqual(report.incomplete, ["uncapped native repeat"])
        evidence = Evidence()
        evidence.host = "display_kind=native"  # No trailing newline is still a line.
        self.assertClean(self.summarize(evidence))

    def test_gpu_timings_must_cover_ninety_percent_of_frames(self):
        for stale, code in ((60, 0), (61, 3)):
            with self.subTest(stale=stale):
                evidence = Evidence()
                for i in range(10, 10 + stale):
                    evidence.window[i].update(gpu_fresh="0", gpu_ms="")
                report = self.summarize(evidence)
                self.assertCode(report, code)
                if code:
                    self.assertEqual(
                        report.incomplete, ["fresh GPU timings for at least 90% of frames"]
                    )

    def test_fresh_frames_without_a_timing_are_missing(self):
        for value in ("", "0"):
            with self.subTest(value=value):
                evidence = Evidence()
                for i in range(10, 71):
                    evidence.window[i]["gpu_ms"] = value
                report = self.summarize(evidence)
                self.assertCode(report, 3)
                self.assertEqual((report.invalid, report.over_budget), ([], []))

    def test_unmeasured_gpu_is_missing_not_within_budget_or_over(self):
        evidence = Evidence()
        for row in evidence.window:
            row.update(gpu_fresh="0", gpu_ms="")
        report = self.summarize(evidence)
        self.assertCode(report, 3)
        self.assertEqual(report.over_budget, [])
        self.assertIn("GPU p50 / p95 / p99 ms (0 samples) = missing", report.render())

    def test_cpu_visibility_and_clipper_evidence(self):
        for field, value in (
            ("cpu_visible_triangles", ""),
            ("cpu_visible_triangles", "0"),
        ):
            with self.subTest(field=field, value=value):
                report = self.with_cell(field, value)
                self.assertCode(report, 3)
                self.assertEqual(report.incomplete, ["CPU visibility and GPU clipper evidence"])
        evidence = Evidence()
        for row in evidence.window:
            row["gpu_clipper_primitives_out"] = ""
        report = self.summarize(evidence)
        self.assertCode(report, 3)
        self.assertEqual(report.incomplete, ["CPU visibility and GPU clipper evidence"])

    def test_draw_counts_must_cover_the_window(self):
        for value in ("", "0"):
            with self.subTest(value=value):
                report = self.with_cell("draw_calls", value)
                self.assertCode(report, 3)
                self.assertEqual(report.incomplete, ["exact draw counts for the complete window"])
        evidence = Evidence()
        evidence.draw_trace = evidence.full_draw_trace()
        del evidence.draw_trace[1300]
        report = self.summarize(evidence)
        self.assertCode(report, 3)
        self.assertEqual(report.incomplete, ["exact draw counts for the complete window"])

    def test_draw_trace_takes_precedence_over_the_probe_column(self):
        evidence = Evidence()
        evidence.draw_trace = evidence.full_draw_trace("1500")
        report = self.summarize(evidence)
        self.assertCode(report, 4)
        self.assertEqual(report.over_budget, ["peak draw count at or above 1,500"])
        evidence = Evidence()
        evidence.draw_trace = evidence.full_draw_trace("nan")
        report = self.summarize(evidence)
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "draw-calls.csv", "whole number")

    def test_draw_trace_does_not_hide_malformed_probe_counts(self):
        evidence = Evidence()
        evidence.draw_trace = evidence.full_draw_trace()
        evidence.window[50]["draw_calls"] = "nan"
        report = self.summarize(evidence)
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "probe.csv", "draw_calls", "whole number")

    def test_vram_samples(self):
        def gpu(n):
            return [vram_line(k) for k in range(n)]

        cases = (
            ("29 samples", [VRAM_HEADER] + gpu(29), 3),
            ("30 samples", [VRAM_HEADER] + gpu(30), 0),
            ("no readings", [vram_line(k, used="[N/A]") for k in range(40)], 3),
            ("adapter not in game log", [vram_line(k, name="Elsewhere") for k in range(40)], 3),
            ("partial adapter name", [vram_line(k, name="Test GPU") for k in range(40)], 3),
            ("two adapters", gpu(40) + [vram_line(k, index=1) for k in range(40)], 3),
            ("empty", [], 3),
        )
        for label, lines, code in cases:
            with self.subTest(label):
                evidence = Evidence()
                evidence.vram = lines
                report = self.summarize(evidence)
                self.assertCode(report, code)
                if code:
                    self.assertMentions(report.incomplete, "adapter-matched VRAM samples")
                    self.assertEqual((report.invalid, report.over_budget), ([], []))


class OverBudgetTests(ProbeCase):
    def assertOver(self, report, *messages):
        self.assertCode(report, 4)
        self.assertEqual(report.over_budget, list(messages))
        self.assertEqual((report.invalid, report.incomplete), ([], []))

    def set_range(self, evidence, field, value, rows):
        for i in rows:
            evidence.window[i][field] = value

    def test_frame_p95_boundary_is_the_570th_of_600_samples(self):
        evidence = Evidence()
        self.set_range(evidence, "frame_ms", "17.000", range(10, 40))  # 30 slow frames
        self.assertClean(self.summarize(evidence))
        evidence = Evidence()
        self.set_range(evidence, "frame_ms", "17.000", range(10, 41))  # 31 slow frames
        self.assertOver(self.summarize(evidence), "frame interval p95 above 16.6 ms")

    def test_frame_p95_limit_is_inclusive(self):
        evidence = Evidence()
        self.set_range(evidence, "frame_ms", "16.600", range(ROWS))
        self.assertClean(self.summarize(evidence))
        evidence = Evidence()
        self.set_range(evidence, "frame_ms", "16.601", range(ROWS))
        self.assertOver(self.summarize(evidence), "frame interval p95 above 16.6 ms")

    def test_frame_p99_boundary_is_the_594th_of_600_samples(self):
        evidence = Evidence()
        evidence.window[9]["frame_ms"] = "22.000"
        self.set_range(evidence, "frame_ms", "99.000", range(10, 16))  # 6 outliers above p99
        self.assertClean(self.summarize(evidence))
        evidence = Evidence()
        self.set_range(evidence, "frame_ms", "99.000", range(10, 17))  # 7 outliers
        self.assertOver(self.summarize(evidence), "frame interval p99 above 22 ms")
        evidence = Evidence()
        evidence.window[9]["frame_ms"] = "22.001"
        self.set_range(evidence, "frame_ms", "99.000", range(10, 16))
        self.assertOver(self.summarize(evidence), "frame interval p99 above 22 ms")

    def test_pose_plus_solver_p95(self):
        evidence = Evidence()
        self.set_range(evidence, "solver_ms", "3.500", range(10, 41))
        self.assertOver(self.summarize(evidence), "pose plus solver CPU p95 above 3 ms")
        evidence = Evidence()
        self.set_range(evidence, "solver_ms", "2.500", range(ROWS))  # 0.5 + 2.5 = 3.0
        self.assertClean(self.summarize(evidence))
        evidence = Evidence()
        self.set_range(evidence, "solver_ms", "2.501", range(ROWS))
        self.assertOver(self.summarize(evidence), "pose plus solver CPU p95 above 3 ms")

    def test_gpu_p95(self):
        evidence = Evidence()
        self.set_range(evidence, "gpu_ms", "15.000", range(ROWS))
        self.assertClean(self.summarize(evidence))
        evidence = Evidence()
        self.set_range(evidence, "gpu_ms", "15.001", range(ROWS))
        self.assertOver(self.summarize(evidence), "GPU p95 above 15 ms")

    def test_draw_count_limit_is_at_or_above(self):
        self.assertClean(self.with_cell("draw_calls", "1499", row=5))
        self.assertOver(
            self.with_cell("draw_calls", "1500", row=5), "peak draw count at or above 1,500"
        )

    def test_triangle_limit_is_strictly_above(self):
        self.assertClean(self.with_cell("cpu_visible_triangles", "2000000", row=5))
        self.assertOver(
            self.with_cell("cpu_visible_triangles", "2000001", row=5),
            "peak CPU-visible triangles above 2 million",
        )

    def test_measured_over_budget_with_complete_evidence_is_not_incomplete(self):
        report = self.with_cell("draw_calls", "9000", row=5)
        self.assertEqual(report.incomplete, [])
        self.assertCode(report, 4)
        self.assertIn("OVER BUDGET: peak draw count at or above 1,500", report.render())


class MixedPrecedenceTests(ProbeCase):
    def slow(self, evidence):
        for i in range(10, 41):
            evidence.window[i]["frame_ms"] = "17.000"

    def drop(self, evidence):
        evidence.window[20]["dropped_steps"] = "1"

    def capped(self, evidence):
        evidence.host = "display_kind=vsync\n"

    def test_invalid_beats_incomplete_and_over_budget(self):
        evidence = Evidence()
        self.slow(evidence)
        self.drop(evidence)
        self.capped(evidence)
        report = self.summarize(evidence)
        self.assertCode(report, 2)
        self.assertTrue(report.invalid and report.incomplete and report.over_budget)
        prefixes = ("INVALID", "INCOMPLETE", "OVER")
        kinds = [
            line.split(":")[0] for line in report.render().splitlines() if line.startswith(prefixes)
        ]
        self.assertEqual(kinds, ["INVALID", "INCOMPLETE", "OVER BUDGET"])

    def test_invalid_beats_over_budget(self):
        evidence = Evidence()
        self.slow(evidence)
        self.drop(evidence)
        report = self.summarize(evidence)
        self.assertCode(report, 2)
        self.assertTrue(report.over_budget)
        self.assertEqual(report.incomplete, [])

    def test_invalid_beats_incomplete(self):
        evidence = Evidence()
        self.drop(evidence)
        self.capped(evidence)
        report = self.summarize(evidence)
        self.assertCode(report, 2)
        self.assertEqual(report.incomplete, ["uncapped native repeat"])

    def test_harness_failure_beats_a_missing_probe(self):
        evidence = Evidence()
        evidence.game_log += "thread 'main' panicked at soldier_probe.rs:1:1\n"
        report = self.summarize(evidence, omit=("probe.csv",))
        self.assertCode(report, 2)
        self.assertMentions(report.invalid, "panic")
        self.assertIn("probe.csv missing", report.incomplete)

    def test_incomplete_beats_over_budget(self):
        evidence = Evidence()
        self.slow(evidence)
        self.capped(evidence)
        report = self.summarize(evidence)
        self.assertCode(report, 3)
        self.assertEqual(report.incomplete, ["uncapped native repeat"])
        self.assertEqual(report.over_budget, ["frame interval p95 above 16.6 ms"])
        self.assertNotIn("within thresholds", report.render())

    def test_edge_motion_review_is_incomplete_even_when_over_budget(self):
        evidence = Evidence("fall/medium/close/5/rim/idle")
        self.slow(evidence)
        report = self.summarize(evidence)
        self.assertCode(report, 3)
        self.assertEqual(report.incomplete, ["motion review of edge case"])
        self.assertTrue(report.over_budget)
        evidence = Evidence("fall/medium/close/5/rim/idle")
        self.drop(evidence)
        self.assertCode(self.summarize(evidence), 2)

    def test_malformed_value_still_reports_missing_files_found_earlier(self):
        evidence = Evidence()
        evidence.window[50]["pose_ms"] = "nan"
        report = self.summarize(evidence, omit=("host.txt",))
        self.assertCode(report, 2)
        self.assertIn("host.txt missing", report.incomplete)
        self.assertMentions(report.invalid, "pose_ms", "nonfinite")


class CommandLineTests(ProbeCase):
    def run_main(self, args):
        stdout, stderr = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
            code = tool.main(args)
        return code, stdout.getvalue(), stderr.getvalue()

    def test_main_prints_the_summary_and_returns_the_code(self):
        code, out, _ = self.run_main([str(self.materialize())])
        self.assertEqual(code, 0)
        self.assertIn("p50 / p95 / p99", out)
        for word in ("INVALID", "INCOMPLETE", "OVER BUDGET"):
            self.assertNotIn(word, out)
        evidence = Evidence()
        evidence.host = "display_kind=vsync\n"
        code, out, _ = self.run_main([str(self.materialize(evidence))])
        self.assertEqual(code, 3)
        self.assertIn("INCOMPLETE: uncapped native repeat", out)
        self.assertNotIn("within thresholds", out)

    def test_usage_errors_are_invalid(self):
        for args in ([], ["a", "b"], ["--help", "a"]):
            with self.subTest(args=args):
                code, out, err = self.run_main(args)
                self.assertEqual(code, 2)
                self.assertEqual(out, "")
                self.assertIn("usage:", err)

    def test_help_skips_evidence_reads(self):
        for flag in ("-h", "--help"):
            with self.subTest(flag=flag), mock.patch.object(tool, "summarize") as summarize:
                code, _, _ = self.run_main([flag])
                summarize.assert_not_called()
                self.assertEqual(code, 0)

    def test_script_help_describes_retained_trials(self):
        for flag in ("-h", "--help"):
            with self.subTest(flag=flag):
                done = subprocess.run(
                    [sys.executable, "-I", str(SCRIPT), flag],
                    capture_output=True, text=True, timeout=120, check=False,
                )
                self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
                self.assertEqual(done.stderr, "")
                for detail in (
                    "usage:", "-h, --help",
                    "target/playtest/walk-soldier-<trial>-r<repeat>-o<order>-<batch>",
                    "probe.csv", "frames.csv", "game.log", "host.txt", "vram.csv",
                    "draw-calls.csv", "draw_calls",
                    "2  invalid", "3  incomplete", "4  over budget", "0  complete",
                    "target/playtest/walk-soldier-fall-medium-close-5-flat-idle-r1-o4-example",
                ):
                    self.assertIn(detail, done.stdout)

    def test_a_failure_outside_the_checks_is_invalid(self):
        with mock.patch.object(tool, "summarize", side_effect=RuntimeError("boom")):
            code, out, err = self.run_main([str(self.root)])
        self.assertEqual(code, 2)
        self.assertIn("boom", err)

    def test_script_exit_statuses(self):
        slow = Evidence()
        slow.window[5]["draw_calls"] = "2000"
        capped = Evidence()
        capped.host = "display_kind=vsync\n"
        broken = Evidence()
        broken.window[5]["frame_ms"] = "nan"
        cases = (
            (self.materialize(), 0),
            (self.materialize(capped), 3),
            (self.materialize(slow), 4),
            (self.materialize(broken), 2),
            (self.root / "absent", 2),
        )
        for out, code in cases:
            with self.subTest(code=code):
                done = subprocess.run(
                    [sys.executable, "-I", str(SCRIPT), str(out)],
                    capture_output=True, text=True, timeout=120, check=False,
                )
                self.assertEqual(done.returncode, code, done.stdout + done.stderr)
                self.assertIn("RESULT:", done.stdout)
        done = subprocess.run(
            [sys.executable, "-I", str(SCRIPT)],
            capture_output=True, text=True, timeout=120, check=False,
        )
        self.assertEqual(done.returncode, 2)


if __name__ == "__main__":
    unittest.main()

"""Offline tests for the Home frame-time checker."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


CHECKER = Path(__file__).with_name("check_home_frames.py")
HEADING = "frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms,squads,tide_dm,seen"


def home_rows(count=101, gpu="2.00", tick=lambda frame: 1 + frame // 5):
    """Frames of 50 ms, the last tenth of them 80 ms. Home leaves the battle's columns empty."""
    rows, elapsed = [], 0.0
    for frame in range(count):
        rows.append(f"{frame},{elapsed:.4f},{tick(frame)},,,{gpu},,,")
        elapsed += 0.05 if frame < count * 9 // 10 else 0.08
    return rows


class CheckHomeFramesTests(unittest.TestCase):
    def invoke(self, rows, heading=HEADING):
        with tempfile.TemporaryDirectory() as scratch:
            trace = Path(scratch) / "frames.csv"
            trace.write_text("\n".join([heading, *rows]) + "\n", encoding="utf-8")
            return subprocess.run(
                [sys.executable, CHECKER, trace], capture_output=True, text=True, check=False
            )

    def assert_rejected(self, reason, rows, heading=HEADING):
        result = self.invoke(rows, heading)
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn(reason, result.stderr)
        self.assertNotIn("Traceback", result.stderr)
        self.assertEqual(result.stdout, "")

    def test_prints_rows_and_both_times_on_one_line(self):
        rows = home_rows()
        rows[0] = rows[0].replace("2.00", "")  # No GPU time has come back yet.
        rows[50] = rows[50].replace("2.00", "9.00")
        result = self.invoke(rows)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            result.stdout,
            "home-frames: rows 101, frame ms median 50.00 p95 80.00, gpu ms median 2.00 p95 2.00\n",
        )

    def test_rejects_a_trace_without_enough_rows(self):
        self.assert_rejected("0 rows, expected at least 100", [])
        self.assert_rejected("99 rows, expected at least 100", home_rows(99))

    def test_rejects_a_trace_without_a_gpu_time(self):
        self.assert_rejected("no row has a graphics time", home_rows(gpu=""))

    def test_rejects_a_month_held_by_the_start_card(self):
        self.assert_rejected(
            "the last tick is 1", home_rows(tick=lambda frame: min(frame, 1))
        )

    def test_names_a_missing_column(self):
        self.assert_rejected(
            "no column 'gpu_ms'", home_rows(), HEADING.replace("gpu_ms", "gpu")
        )


if __name__ == "__main__":
    unittest.main()

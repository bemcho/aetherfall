"""Tests for tools/check_label_fan.py. Run: python3 -B tools/test_check_label_fan.py"""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_label_fan import FanCheckFailed, check  # noqa: E402

TOOL = Path(__file__).resolve().parent / "check_label_fan.py"
PREFIX = "2026-12-21T10:00:00.000000Z  INFO aetherfall::widgets: "


def log(*lines):
    return "".join(f"{PREFIX}{line}\n" for line in ("Game ready", *lines))


class CheckLabelFanTests(unittest.TestCase):
    def test_passes_when_every_name_found_a_spot(self):
        text = log("Labels fanned: shown=4 hidden=0 overlaps=0 far=0",
                   "Labels fanned: shown=13 hidden=0 overlaps=0 far=0")
        self.assertIn("at most 13 shown", check(text, 13))

    def test_after_judges_only_the_lines_after_the_last_marker(self):
        text = log("Labels fanned: shown=17 hidden=6 overlaps=0 far=15",
                   "City names: Shown",
                   "Labels fanned: shown=23 hidden=0 overlaps=0 far=0")
        self.assertIn("1 counts, at most 23 shown", check(text, 20, "City names: Shown"))
        with self.assertRaisesRegex(FanCheckFailed, "hidden=6"):
            check(text, 20)

    def test_after_still_fails_on_a_hidden_label_past_the_marker(self):
        text = log("City names: Shown",
                   "Labels fanned: shown=17 hidden=6 overlaps=0 far=15")
        with self.assertRaisesRegex(FanCheckFailed, "hidden=6"):
            check(text, 13, "City names: Shown")

    def test_after_fails_without_its_marker(self):
        with self.assertRaisesRegex(FanCheckFailed, "no line ending in 'City names: Shown'"):
            check(log("Labels fanned: shown=13 hidden=0 overlaps=0 far=0"), 13, "City names: Shown")

    def test_reports_chips_past_the_travel_cap_without_failing(self):
        text = log("Labels fanned: shown=13 hidden=0 overlaps=0 far=2",
                   "Labels fanned: shown=13 hidden=0 overlaps=0 far=0")
        self.assertIn("at most 2 past the travel cap", check(text, 13))

    def test_a_line_without_the_far_count_is_not_a_fan_line(self):
        with self.assertRaisesRegex(FanCheckFailed, "no 'Labels fanned' line"):
            check(log("Labels fanned: shown=13 hidden=0 overlaps=0"), 13)

    def test_fails_on_an_overlap(self):
        with self.assertRaisesRegex(FanCheckFailed, "overlaps=1"):
            check(log("Labels fanned: shown=13 hidden=0 overlaps=1 far=0"), 13)

    def test_fails_on_a_label_without_a_spot(self):
        with self.assertRaisesRegex(FanCheckFailed, "hidden=1"):
            check(log("Labels fanned: shown=13 hidden=0 overlaps=0 far=0",
                      "Labels fanned: shown=12 hidden=1 overlaps=0 far=0"), 13)

    def test_fails_when_too_few_are_shown(self):
        with self.assertRaisesRegex(FanCheckFailed, "at most 12 labels shown"):
            check(log("Labels fanned: shown=12 hidden=0 overlaps=0 far=0"), 13)

    def test_fails_without_the_line(self):
        with self.assertRaisesRegex(FanCheckFailed, "no 'Labels fanned' line"):
            check(log("Home shown after 900 ms"), 13)

    def test_the_command_exits_non_zero_with_the_log_path(self):
        with tempfile.TemporaryDirectory() as folder:
            game_log = Path(folder) / "game.log"
            game_log.write_text(log("Labels fanned: shown=13 hidden=0 overlaps=2 far=0"))
            run = subprocess.run([sys.executable, "-B", str(TOOL), str(game_log), "--expect-shown", "13"],
                                 capture_output=True, text=True, check=False)
            self.assertNotEqual(run.returncode, 0)
            self.assertIn(str(game_log), run.stderr)
            game_log.write_text(log("Labels fanned: shown=13 hidden=0 overlaps=0 far=0"))
            run = subprocess.run([sys.executable, "-B", str(TOOL), str(game_log), "--expect-shown", "13"],
                                 capture_output=True, text=True, check=False)
            self.assertEqual(run.returncode, 0, run.stderr)


if __name__ == "__main__":
    unittest.main()

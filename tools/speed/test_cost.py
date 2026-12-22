"""The arithmetic and the checks every cost report shares (cost.py, card.py)."""

import contextlib
import io
import os
from pathlib import Path
import sys
import tempfile
import unittest

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))

import card  # noqa: E402
import cost  # noqa: E402


WINDOW = cost.Window(length_s=2.0, end_before_still_s=1.0)
PLAIN_LOG = ("INFO gt_playtest: Agent playtest quit shortcut: F12\n"
             "INFO gt_settings: Display settings: window=2560x1440\n"
             "INFO aetherfall: Home golden light: Off\n")


def samples(graphics=2000, memory=10501, used=3000, count=4):
    return [card.CardSample(index * 0.5, graphics, memory, used) for index in range(count)]


def timed(median_ms, **sampled):
    return cost.Timed(median_ms, samples(**sampled))


def line(on, **offs):
    return cost.cost_line("High", on, offs or {"off": timed(8.0), "again": timed(8.0)}, WINDOW)


class Folder(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.folder = Path(directory.name)

    def write(self, name, text):
        path = self.folder / name
        path.write_text(text)
        return path


class CardLog(Folder):
    def test_reads_whole_sample_lines_only(self):
        log = self.write("card.csv", "2026/12/22 10:00:00.500, 1900, 10501, 3000\n"
                                     "2026/12/22 10:00:01.000, [N/A], 10501, 3000\n"
                                     "2026/12/22 10:00:01.500, 1900, 10501, 30")
        found = card.card_samples(log)
        self.assertEqual([sample[1:] for sample in found], [(1900, 10501, 3000)])

    def test_a_missing_log_holds_no_sample(self):
        self.assertEqual(card.card_samples(self.folder / "card.csv"), [])

    def test_describes_the_clock_and_the_memory_of_a_run(self):
        self.assertEqual(card.describe(samples(graphics=1900, used=3100)),
                         "graphics clock MHz lowest/median/highest 1900/1900/1900, card memory median"
                         " 3100 MiB (whole card, other programs included)")
        self.assertEqual(card.describe([]), "card not sampled")


class CostLine(unittest.TestCase):
    def test_states_the_cost_over_the_mean_of_the_off_runs(self):
        printed = line(timed(9.0, used=3400), off=timed(7.9), again=timed(8.1))
        self.assertIn("Off 8.00 ms, High 9.00 ms, cost 1.00 ms, measured;", printed)
        self.assertIn("card memory Off 3000 MiB, High 3400 MiB, difference +400 MiB (whole card,"
                      " other programs included)", printed)

    def test_converts_the_cost_to_one_clock(self):
        offs = {"off": timed(8.0, graphics=1286)}
        self.assertIn("cost at 2572 MHz 0.50 ms", line(timed(9.0, graphics=1286), **offs))

    def test_is_an_estimate_when_the_clocks_cannot_be_compared(self):
        for reason, on in (("the graphics clocks lie more than 3% apart", timed(9.0, graphics=2100)),
                           ("the memory clock changed its step", timed(9.0, memory=5000)),
                           ("fewer than one clock sample a second in High", timed(9.0, count=1))):
            with self.subTest(reason):
                self.assertIn(f"estimate ({reason}", line(on))

    def test_takes_clocks_3_percent_apart_as_alike(self):
        self.assertIn(", measured;", line(timed(9.0, graphics=2060)))

    def test_is_an_estimate_when_the_off_runs_are_more_than_03_ms_apart(self):
        self.assertIn(", measured;", line(timed(9.0), off=timed(8.0), again=timed(8.3)))
        self.assertIn("estimate (the two Off runs are 0.40 ms apart, more than 0.3 ms)",
                      line(timed(9.0), off=timed(8.0), again=timed(8.4)))

    def test_says_so_when_the_card_was_not_sampled(self):
        printed = line(timed(9.0, count=0))
        self.assertIn("no cost at one clock; card memory not sampled", printed)


class Logs(Folder):
    def assert_broken(self, text, message, golden_light=False):
        with self.assertRaisesRegex(cost.BrokenRun, message):
            cost.check_log(self.write("game.log", text), golden_light)

    def test_takes_a_plain_run_at_2560x1440(self):
        cost.check_log(self.write("game.log", PLAIN_LOG), False)

    def test_refuses_a_run_that_is_not_what_it_says(self):
        self.assert_broken(PLAIN_LOG + "ERROR bevy: lost\n", "unexpected ERROR")
        self.assert_broken(PLAIN_LOG.replace("F12", "F1"), "no F12")
        self.assert_broken(PLAIN_LOG.replace("2560x1440", "1280x720"), "no 2560x1440 window")
        self.assert_broken(PLAIN_LOG + "City look TAA pass drawn\n", "a 'City look TAA pass drawn' line")
        self.assert_broken(PLAIN_LOG, "no 'Home golden light: On' line", golden_light=True)


class Frames(Folder):
    def trace(self, *rows):
        trace = self.write("frames.csv", "elapsed_s,gpu_ms\n" + "".join(f"{row}\n" for row in rows))
        os.utime(trace, (1000.0, 1000.0))
        return trace

    def still(self, taken_s):
        still = self.write("view.png", "")
        os.utime(still, (taken_s, taken_s))
        return still

    def test_places_the_trace_by_the_time_of_its_last_row(self):
        self.assertEqual(cost.traced_frames(self.trace("1.0,5.0", "2.0,", "3.0,6.0")),
                         [(998.0, 5.0), (1000.0, 6.0)])

    def test_times_the_frames_of_the_window_before_a_still(self):
        self.trace(*(f"{index / 20},{20.0 if index < 100 else 5.0}" for index in range(201)))
        self.assertEqual(cost.timed_view(self.folder, self.still(999.0), WINDOW).median_ms, 5.0)

    def test_refuses_a_window_with_too_few_frames(self):
        self.trace("1.0,5.0", "3.0,5.0")
        with self.assertRaisesRegex(cost.BrokenRun, "1 frames with a GPU time, fewer than 20"):
            cost.timed_view(self.folder, self.still(999.0), WINDOW)


class Stills(Folder):
    def still(self, name, stripe_left, block=0):
        image = Image.new("L", (64, 64), 60)
        for left in range(stripe_left, 64, 8):
            image.paste(160, (left, 0, left + 2, 64))
        if block:
            image.paste(block, (0, 0, 16, 16))
        image.save(self.folder / f"{name}.png")
        return self.folder / f"{name}.png"

    def test_tells_one_camera_from_another(self):
        first = self.still("first", 0)
        cost.check_same_camera(first, self.still("same", 0), cost.SAME_CAMERA_MIN)
        with self.assertRaisesRegex(cost.BrokenRun, "not one camera"):
            cost.check_same_camera(first, self.still("moved", 4), cost.SAME_CAMERA_MIN)

    def test_tells_whether_a_feature_is_drawn(self):
        off = self.still("off", 0)
        cost.check_drawn(off, self.still("on", 0, block=220))
        with self.assertRaisesRegex(cost.BrokenRun, "is not drawn"):
            cost.check_drawn(off, self.still("bare", 0))


class Report(Folder):
    def test_prints_no_cost_of_a_broken_run_and_fails(self):
        report = cost.CostReport("speed", WINDOW)
        report.timed = {(run, "view"): timed(8.0) for run in ("off", "low", "high")}
        report.checking("high", cost.check_log, self.folder / "missing.log", False)
        costs = (cost.Cost("Low", "Low", "low", ("off",)), cost.Cost("High", "High", "high", ("off",)))
        printed = io.StringIO()
        with contextlib.redirect_stdout(printed), self.assertRaises(SystemExit) as failed:
            report.finish(("view",), costs)
        self.assertIn("speed: cost view, Low: Off 8.00 ms", printed.getvalue())
        self.assertIn("speed: cost of High not printed: high broken", printed.getvalue())
        self.assertIn("speed: high: ", str(failed.exception))


if __name__ == "__main__":
    unittest.main()

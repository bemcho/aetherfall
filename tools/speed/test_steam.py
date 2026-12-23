"""The steam measurement against a fake walker: no game runs."""

import math
from pathlib import Path
import sys
import tempfile
import unittest

SPEED = Path(__file__).resolve().parent
sys.path[:0] = [str(SPEED), str(SPEED.parent)]

from fake_walk import Bench  # noqa: E402
import test_walk_home_steam as steam_walk  # noqa: E402


SCRIPT = SPEED / "steam.sh"
RUNS = ["gpu-off", "gpu-low", "gpu-high", "gpu-off-again", "gpu-off-golden", "gpu-high-golden"]
QUALITIES = ["off", "low", "high", "off", "off", "high"]
VIEWS = ("present", "steep", "closest")
# Each view's distance, tilt and focus, east and south of the city root.
POSES = {"present": (145.6, 20.7, 313.0, 30.0), "steep": (145.6, 86.0, 320.0, 60.0),
         "closest": (95.5, 86.0, 326.0, 62.0)}


class Steam(unittest.TestCase):
    """One run of the measurement on plausible evidence."""

    @classmethod
    def setUpClass(cls):
        directory = tempfile.TemporaryDirectory()
        cls.addClassCleanup(directory.cleanup)
        cls.bench = Bench(directory.name)
        cls.result, cls.launches = cls.bench.run(SCRIPT)
        cls.samplers_left = cls.bench.samplers_still_running()

    def test_passes(self):
        self.assertEqual(self.result.returncode, 0, self.result.stderr)

    def test_times_off_low_high_off_and_then_the_golden_light(self):
        self.assertEqual([launch["run"] for launch in self.launches], RUNS)

    def test_every_run_is_traced_at_2560x1440(self):
        for launch in self.launches:
            with self.subTest(launch["run"]):
                self.assertIn("-f", launch["options"])
                self.assertEqual(launch["options"][launch["options"].index("-S") + 1], "2560x1440")
                self.assertIn("--home", launch["game"])
                self.assertNotIn("--reduce-motion", launch["game"])

    def test_the_settings_name_the_quality_the_window_and_the_light(self):
        for launch, quality in zip(self.launches, QUALITIES):
            golden = launch["run"].endswith("-golden")
            light = "game.gfx_home_look = on\ngame.gfx_aa = taa\n" if golden else "game.gfx_home_look = off\n"
            with self.subTest(launch["run"]):
                self.assertEqual(launch["settings"], f"game.steam = {quality}\ndisplay.mode = windowed\n"
                                 f"display.size = 2560x1440\ndisplay.vsync = off\ngame.gardens = off\ngame.clouds = off\n{light}")

    def test_every_run_looks_at_the_vats_then_steeply_down_and_then_closest(self):
        for launch in self.launches:
            taken = steam_walk.poses_after(launch["steps"])
            for view, (distance, pitch, east, south) in POSES.items():
                with self.subTest(run=launch["run"], view=view):
                    self.assertAlmostEqual(taken[view]["distance"], distance, places=1)
                    self.assertAlmostEqual(taken[view]["pitch"], pitch, delta=0.5)
                    self.assertAlmostEqual(taken[view]["east"], east, delta=1.0)
                    self.assertAlmostEqual(taken[view]["south"], south, delta=1.0)

    def test_the_camera_is_the_same_whatever_a_slow_press_or_release_frame_swallows(self):
        steps = self.launches[0]["steps"]
        exact = steam_walk.poses_after(steps)
        slow = steam_walk.poses_after(steps, lost_s=steam_walk.LOST_AT_EACH_END_S)
        for view in VIEWS:
            for part in ("distance", "pitch", "east", "south"):
                with self.subTest(view=view, part=part):
                    self.assertTrue(math.isclose(slow[view][part], exact[view][part], abs_tol=1e-6))

    def test_each_view_is_held_before_its_still_longer_than_its_timed_window(self):
        steps = self.launches[0]["steps"]
        for view in VIEWS:
            with self.subTest(view):
                self.assertEqual(steps[steps.index(f"shot:{view}") - 1], "sleep:16")

    def test_prints_one_cost_line_a_view_and_quality(self):
        for view in VIEWS:
            for title, off, quality, cost in (("Low", "9.00", "Low 9.50", "0.50"),
                                              ("High", "9.00", "High 10.00", "1.00"),
                                              ("High, golden light", "11.00", "High 12.00", "1.00")):
                with self.subTest(view=view, title=title):
                    self.assertIn(f"speed steam: cost {view}, {title}: Off {off} ms, {quality} ms,"
                                  f" cost {cost} ms, measured;", self.result.stdout)

    def test_leaves_no_card_log_running(self):
        self.assertEqual(self.samplers_left, [])


class Broken(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.bench = Bench(directory.name)

    def assert_fails(self, message, **broken):
        result, _ = self.bench.run(SCRIPT, **broken)
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn(message, result.stderr)
        self.assertEqual(self.bench.samplers_still_running(), [])
        return result.stdout

    def test_a_run_whose_log_lacks_the_hidden_cards_fails_and_costs_nothing(self):
        printed = self.assert_fails("gpu-low: its log failed the steam walk's check", FAKE_NO_CARDS="gpu-low")
        self.assertIn("cost of Low not printed: gpu-low broken", printed)
        self.assertIn("cost present, High:", printed)

    def test_a_missing_trace_fails(self):
        printed = self.assert_fails("gpu-off: ", FAKE_NO_TRACE="gpu-off")
        self.assertNotIn("cost present, High:", printed)

    def test_a_window_of_another_size_fails(self):
        self.assert_fails("gpu-off: no 2560x1440 window", FAKE_WINDOW="1280x720")

    def test_another_camera_than_the_partner_runs_fails(self):
        self.assert_fails("gpu-high: home-steam-gpu-off-present.png and home-steam-gpu-high-present.png"
                          " are not one camera", FAKE_CAMERA_OFF="gpu-high")

    def test_steam_that_is_not_drawn_fails(self):
        self.assert_fails("home-steam-gpu-high-present.png is not drawn", FAKE_NOT_DRAWN="steam")

    def test_a_failed_walker_fails_the_measurement(self):
        self.assert_fails("the walker failed for gpu-high", FAKE_WALKER_FAILS="gpu-high")

    def test_two_off_runs_apart_give_an_estimate_and_no_failure(self):
        result, _ = self.bench.run(SCRIPT, FAKE_SLOWER_MS="gpu-off-again:0.5")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("cost 0.25 ms, estimate (the two Off runs are 0.50 ms apart", result.stdout)


if __name__ == "__main__":
    unittest.main()

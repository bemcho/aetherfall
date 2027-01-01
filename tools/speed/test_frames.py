"""The home frames walk and its measurement against the fake walker: no game runs."""

from pathlib import Path
import tempfile
import unittest

import fake_walk


SPEED = Path(__file__).resolve().parent
SCRIPT = SPEED / "frames.sh"
WALK = SPEED.parent / "walk_home_frames.sh"
SETTINGS = "display.mode = windowed\ndisplay.size = 1920x1080\ndisplay.vsync = off\ngame.gardens = off\ngame.clouds = off\n"\
           "game.tooltips = off\ngame.next_step = off\n"
VIEW_STEPS = [
    r"waitlog:Home\sview:\slive\sHome\sat\stick\s:30",
    r"waitlog:Home\s0:\sPromptOpened\(StartCard\):30", "sleep:1", "key:Return:0.1",
    "sleep:10", "shot:opening",
    "scroll:14", "sleep:10", "shot:close-up",
    "scroll:-20", "sleep:10", "shot:far-out",
    r"waitlog:Home\s60\shash\s:45",
]


class HomeFrames(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.bench = fake_walk.Bench(tmp.name)

    def test_the_picture_walk_takes_its_three_views_and_times_nothing(self):
        result, launches = self.bench.run(WALK)

        self.assertEqual(result.returncode, 0, result.stderr)
        [launch] = launches
        self.assertEqual(launch["steps"], VIEW_STEPS)
        self.assertEqual(launch["settings"], SETTINGS)
        self.assertNotIn("-f", launch["options"])
        self.assertFalse((self.bench.tree / "target/playtest/walk-home-frames/frames.csv").exists())

    def test_times_the_views_of_the_walk_and_reports_the_trace_and_the_card(self):
        result, launches = self.bench.run(SCRIPT)

        self.assertEqual(result.returncode, 0, result.stderr)
        [launch] = launches
        self.assertEqual(launch["steps"], VIEW_STEPS)
        self.assertEqual(launch["settings"], SETTINGS)
        self.assertIn("-f", launch["options"])
        self.assertRegex(result.stdout, r"home-frames: rows \d+, frame ms median 50\.00 p95 50\.00,"
                                        r" gpu ms median 9\.00 p95 9\.00")
        self.assertIn("graphics clock MHz lowest/median/highest 2000/2000/2000", result.stdout)
        self.assertEqual(self.bench.samplers_still_running(), [])

    def test_a_run_that_is_not_what_it_says_fails(self):
        # An earlier good run leaves a trace that must not pass for the next one's.
        self.assertEqual(self.bench.run(SCRIPT)[0].returncode, 0)
        for broken, reason in (({"FAKE_NO_TRACE": "speed"}, "frames.csv"),
                               ({"FAKE_WINDOW": "1280x720"}, "no 1920x1080 window"),
                               ({"FAKE_WALKER_FAILS": "speed"}, "Dark Factory walk failed")):
            with self.subTest(broken=broken):
                result, _ = self.bench.run(SCRIPT, **broken)

                self.assertEqual(result.returncode, 1)
                self.assertIn(reason, result.stderr)
                self.assertEqual(self.bench.samplers_still_running(), [])


if __name__ == "__main__":
    unittest.main()

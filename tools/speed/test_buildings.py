"""The water measurement of the buildings walk against a fake walker: no game runs."""

from pathlib import Path
import sys
import tempfile
import unittest

SPEED = Path(__file__).resolve().parent
sys.path.insert(0, str(SPEED))

from fake_walk import Bench  # noqa: E402


SCRIPT = SPEED / "buildings.sh"
FIXTURE = Path("data/home/saves/board_day8.ron")
SETTINGS = "display.mode = windowed\ndisplay.size = 2560x1440\ndisplay.vsync = off\ngame.gardens = off\ngame.clouds = off\n"


def water_bench(test):
    directory = tempfile.TemporaryDirectory()
    test.addCleanup(directory.cleanup)
    bench = Bench(directory.name)
    (bench.tree / FIXTURE).parent.mkdir(parents=True)
    (bench.tree / FIXTURE).write_bytes((SPEED.parent.parent / FIXTURE).read_bytes())
    return bench


def states_of(launch):
    """The water switches and stills of a launch, in order."""
    return [step.split(r"\s")[-4] if "City" in step else step[5:]
            for step in launch["steps"] if "City\\swater" in step or step.startswith("shot:")]


class Water(unittest.TestCase):
    def test_times_the_water_off_shown_and_off_again_then_under_the_golden_light(self):
        bench = water_bench(self)

        result, launches = bench.run(SCRIPT)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([states_of(launch) for launch in launches],
                         [["Hidden", "off", "Shown", "water", "Hidden", "off-again"],
                          ["Hidden", "off", "Shown", "water"]])
        self.assertEqual([launch["settings"] for launch in launches],
                         [SETTINGS + "game.gfx_home_look = off\n",
                          SETTINGS + "game.gfx_home_look = on\ngame.gfx_aa = taa\n"])
        for launch in launches:
            self.assertIn("-f", launch["options"])
            self.assertEqual(launch["options"][launch["options"].index("-S") + 1], "2560x1440")
            self.assertNotIn("--reduce-motion", launch["game"])
            self.assertIn("--no-sky", launch["game"])
        self.assertIn("speed buildings: cost canal, Water: Off 8.50 ms, Water 9.00 ms, cost 0.50 ms,"
                      " measured;", result.stdout)
        self.assertIn("speed buildings: cost canal, Water, golden light: Off 10.50 ms, Water 11.00 ms,"
                      " cost 0.50 ms, measured;", result.stdout)
        self.assertEqual(bench.samplers_still_running(), [])

    def test_a_launch_that_is_not_what_it_says_fails(self):
        for broken, reason in (({"FAKE_WINDOW": "1280x720"}, "no 2560x1440 window"),
                               ({"FAKE_NOT_DRAWN": "water"}, "is not drawn"),
                               ({"FAKE_WALKER_FAILS": "speed"}, "the walker failed")):
            with self.subTest(reason):
                bench = water_bench(self)

                result, _ = bench.run(SCRIPT, **broken)

                self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                self.assertIn(reason, result.stderr)
                self.assertEqual(bench.samplers_still_running(), [])


if __name__ == "__main__":
    unittest.main()

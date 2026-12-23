"""The stone measurement against a fake walker: no game runs."""

from pathlib import Path
import sys
import tempfile
import unittest

SPEED = Path(__file__).resolve().parent
sys.path.insert(0, str(SPEED))

from fake_walk import Bench  # noqa: E402


SCRIPT = SPEED / "stone.sh"
FIXTURE = Path("data/home/saves/board_day8.ron")
SETTINGS = "display.mode = windowed\ndisplay.size = 2560x1440\ndisplay.vsync = off\ngame.gardens = off\ngame.clouds = off\n"
PLAIN_STILLS = [f"{view}-{state}" for view in ("street-e", "canal")
                for state in ("off", "medium", "strong", "off-again")]
GOLDEN_STILLS = [f"{view}-{state}" for view in ("street-e", "canal") for state in ("off", "strong")]


def stone_bench(test):
    directory = tempfile.TemporaryDirectory()
    test.addCleanup(directory.cleanup)
    bench = Bench(directory.name)
    (bench.tree / FIXTURE).parent.mkdir(parents=True)
    (bench.tree / FIXTURE).write_bytes((SPEED.parent.parent / FIXTURE).read_bytes())
    return bench


class Stone(unittest.TestCase):
    def test_times_two_views_off_medium_strong_and_off_again_then_under_the_golden_light(self):
        bench = stone_bench(self)

        result, launches = bench.run(SCRIPT)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual([[step[5:] for step in launch["steps"] if step.startswith("shot:")]
                          for launch in launches], [PLAIN_STILLS, GOLDEN_STILLS])
        stored = "game.gfx_city_stone = off\n"
        self.assertEqual([launch["settings"] for launch in launches],
                         [SETTINGS + "game.gfx_home_look = off\n" + stored,
                          SETTINGS + "game.gfx_home_look = on\ngame.gfx_aa = taa\n" + stored])
        for launch in launches:
            self.assertIn("-f", launch["options"])
            self.assertEqual(launch["options"][launch["options"].index("-S") + 1], "2560x1440")
            self.assertNotIn("--reduce-motion", launch["game"])
        for view in ("street-e", "canal"):
            for title, off, quality, cost in (("Medium", "8.50", "Medium 8.75", "0.25"),
                                              ("Strong", "8.50", "Strong 9.00", "0.50"),
                                              ("Strong, golden light", "10.50", "Strong 11.00", "0.50")):
                self.assertIn(f"speed stone: cost {view}, {title}: Off {off} ms, {quality} ms,"
                              f" cost {cost} ms, measured;", result.stdout)
        self.assertEqual(bench.samplers_still_running(), [])

    def test_a_launch_that_is_not_what_it_says_fails(self):
        for broken, reason in (({"FAKE_WINDOW": "1280x720"}, "no 2560x1440 window"),
                               ({"FAKE_NOT_DRAWN": "stone"}, "is not drawn"),
                               ({"FAKE_NO_TRACE": "speed-golden"}, "off-golden"),
                               ({"FAKE_WALKER_FAILS": "speed-plain"}, "the walker failed")):
            with self.subTest(reason):
                bench = stone_bench(self)

                result, _ = bench.run(SCRIPT, **broken)

                self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                self.assertIn(reason, result.stderr)
                self.assertEqual(bench.samplers_still_running(), [])


if __name__ == "__main__":
    unittest.main()

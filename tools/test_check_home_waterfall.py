#!/usr/bin/env python3
"""Tests for tools/check_home_waterfall.py and the plan of tools/walk_home_waterfall.sh: no game runs.

Run: python3 -B tools/test_check_home_waterfall.py
"""

import contextlib
import copy
import io
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

from PIL import Image

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))
import check_home_waterfall as checker  # noqa: E402
import home_city_projection as projection  # noqa: E402

REPO = TOOLS.parent
WALK = TOOLS / "walk_home_waterfall.sh"
FALL_SOURCE = REPO / "crates/aetherfall/src/home/art/waterfall"
XSETTINGS_WARNING = (
    "2026-12-23T01:44:21Z  WARN winit::platform_impl::linux::x11::xdisplay: error setting XSETTINGS;"
    " Xft options won't reload automatically")
CASES = ["rows", "changes", "zoom", "without-maps"]
FACTORY = Path(os.environ.get("DF_FACTORY") or Path.home() / "Projects/agentic/XPerimental/dark-factory")
WALKER_STEPS = FACTORY / "integrations/roadside/walk/steps.py"

READY = checker.CITY_READY
STANDS = checker.STANDS
GAP = checker.GAP
ON = checker.ROW + "On"
OFF = checker.ROW + "Off"
NO_MAPS = checker.NO_MAPS + "/city/water/fall/plumes.ktx2 is not there"
UNKNOWN = checker.UNKNOWN_VALUE
BATTLE = checker.BATTLE + "812 ms"
SHOWN = checker.HOME_SHOWN + "9812 ms"
QUIT = "Home: graphics memory moment=quit peak_mib=9001 first_budget_mib=14000 card_mib=16384"
LOGS = {
    "rows": [ON, STANDS, SHOWN, READY, OFF, ON, STANDS, QUIT],
    "changes": [ON, STANDS, SHOWN, READY, BATTLE, checker.HOME_SHOWN + "300 ms", QUIT],
    "zoom": [UNKNOWN, OFF, SHOWN, READY, ON, STANDS, QUIT],
    "without-maps": [NO_MAPS, SHOWN, READY, QUIT],
}
TODAYS_WATER, REAL_WATER, LATER_WATER = 90, 160, 170
# The brightness of each picture's fall.
PICTURES = {
    "rows": {"on": REAL_WATER, "held": REAL_WATER, "row": 40, "off": TODAYS_WATER, "on-again": REAL_WATER},
    "changes": {"before": REAL_WATER, "sky-off": REAL_WATER, "sky-back": REAL_WATER, "ultra": 150, "taa": 151,
                "scaled": 152, "home-again": 152},
    "zoom": {"at93-a": REAL_WATER, "at93-b": LATER_WATER, "at75": 160, "at21": 160, "at17": 160, "at5": 160},
    "without-maps": {"today": TODAYS_WATER, "no-row": 40},
}


def picture(fall, city=120):
    image = Image.new("RGB", checker.SIZE, (70, 80, 90))
    image.paste((city,) * 3, checker.CITY_BESIDE)
    image.paste((fall,) * 3, checker.FALL)
    return image


class CheckerTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.playtest = Path(scratch.name)

    def folder(self, case):
        folder = self.playtest / f"walk-home-waterfall-{case}"
        folder.mkdir(exist_ok=True)
        return folder

    def log(self, case, lines):
        text = "".join(f"2026-12-23T10:00:00.000000Z  INFO aetherfall::home: {line}\n" for line in lines)
        (self.folder(case) / "game.log").write_text(text)

    def shot(self, case, name, image):
        image.save(self.folder(case) / f"home-waterfall-{case}-{name}.png", compress_level=1)

    def good(self, *cases):
        for case in cases:
            self.log(case, LOGS[case])
            for name, fall in PICTURES[case].items():
                self.shot(case, name, picture(fall))

    def judge(self, *cases):
        """What fails, and what was printed."""
        printed = io.StringIO()
        with contextlib.redirect_stdout(printed):
            found = checker.failures(self.playtest, cases)
        return "\n".join(found), printed.getvalue()

    def test_a_good_walk_passes_and_tells_its_numbers(self):
        self.good(*CASES)
        found, printed = self.judge(*CASES)
        self.assertEqual(found, "")
        self.assertIn("rows/on and rows/off differ by 70.00 at the fall and 0.00 beside it", printed)
        self.assertIn("rows: peak graphics memory 9001 MiB", printed)

    def test_each_wrong_log_is_named(self):
        wrong = [
            ("rows", [ON, READY, STANDS, OFF, ON, QUIT], "did not stand once for each On"),
            ("rows", [ON, READY, STANDS, OFF, STANDS], "expected the row to go"),
            ("rows", [ON, READY, STANDS, GAP, OFF, ON, STANDS], "gave way while the row was On"),
            ("rows", [ON, STANDS, OFF, ON, STANDS], "the city never stood"),
            ("changes", [ON, READY, STANDS, GAP, STANDS, BATTLE], "gave way before the battle"),
            ("changes", [ON, READY, STANDS, BATTLE, GAP], "did not come back"),
            ("changes", [ON, READY, STANDS], "the battle was never shown"),
            ("changes", [ON, READY, BATTLE], "never stood"),
            ("zoom", [ON, READY, STANDS], "expected one warning"),
            ("zoom", [UNKNOWN, UNKNOWN, ON, READY, STANDS], "expected one warning"),
            ("zoom", [UNKNOWN, ON, READY, STANDS, GAP], "did not stand throughout"),
            ("zoom", [UNKNOWN, ON, READY, STANDS], "expected the row to go"),
            ("zoom", [UNKNOWN, OFF, STANDS, SHOWN, READY, ON], "did not wait until On"),
            ("without-maps", [READY], "does not say once that the maps are missing"),
            ("without-maps", [NO_MAPS, ON, READY], "offered without maps"),
            ("without-maps", [NO_MAPS, READY, STANDS], "stood without maps"),
        ]
        self.good(*CASES)
        for case, lines, reason in wrong:
            with self.subTest(case=case, reason=reason):
                self.log(case, lines)
                self.assertIn(reason, self.judge(case)[0])

    def test_home_waits_when_the_real_fall_starts_on(self):
        self.good(*CASES)
        for case in ["rows", "changes"]:
            with self.subTest(case=case):
                self.log(case, [SHOWN, *LOGS[case]])
                self.assertIn("Home was shown before the real fall stood", self.judge(case)[0])

    def test_an_error_a_panic_and_a_given_up_fall_fail_any_case(self):
        self.good(*CASES)
        for case in CASES:
            for line, reason in [
                ("ERROR bevy_render: shader", "an error in the log"),
                ("thread 'main' panicked at src/x.rs", "an error in the log"),
                ("WARN x: wgpu error: Validation Error", "an error in the log"),
                (checker.TODAYS_FALL + "a pipeline cannot be made: x", "given up"),
            ]:
                with self.subTest(case=case, line=line):
                    self.log(case, [*LOGS[case], line])
                    self.assertIn(reason, self.judge(case)[0])

    def test_a_window_systems_warning_is_no_error(self):
        self.good(*CASES)
        for case in CASES:
            self.log(case, [XSETTINGS_WARNING, *LOGS[case]])
        self.assertEqual(self.judge(*CASES)[0], "")

    def test_after_the_battle_the_fall_may_wait_if_it_comes_back(self):
        self.good("changes")
        self.log("changes", [ON, READY, STANDS, BATTLE, GAP, STANDS])
        self.assertEqual(self.judge("changes")[0], "")

    def test_each_wrong_picture_is_named(self):
        wrong = [
            ("rows", "held", LATER_WATER, "moved under Reduce Motion"),
            ("rows", "off", REAL_WATER, "Off shows the same fall as On"),
            ("rows", "on-again", TODAYS_WATER, "On again is not On as before"),
            ("changes", "sky-back", TODAYS_WATER, "not the same after the sky came back"),
            ("zoom", "at93-b", REAL_WATER, "the water does not move"),
        ]
        for case, name, fall, reason in wrong:
            with self.subTest(case=case, name=name):
                self.good(case)
                self.shot(case, name, picture(fall))
                self.assertIn(reason, self.judge(case)[0])

    def test_a_moved_camera_holds_the_judgement(self):
        self.good("rows")
        self.shot("rows", "off", picture(TODAYS_WATER, city=140))
        self.assertIn("HOLD: the two cameras of rows/on and rows/off differ", self.judge("rows")[0])

    def test_a_city_without_maps_must_show_the_fall_that_off_shows(self):
        self.good("rows", "without-maps")
        self.shot("without-maps", "today", picture(REAL_WATER))
        self.assertIn("Off is not the fall of a city without the maps", self.judge("rows", "without-maps")[0])
        self.assertEqual(self.judge("without-maps")[0], "", "alone there is nothing to compare it with")

    def test_missing_and_blank_pictures_fail(self):
        self.good("zoom")
        self.shot("zoom", "at5", Image.new("RGB", checker.SIZE))
        self.assertIn("is blank", self.judge("zoom")[0])
        (self.folder("zoom") / "home-waterfall-zoom-at5.png").unlink()
        self.assertIn("at5.png", self.judge("zoom")[0])

    def test_one_missing_log_does_not_hide_the_other_cases(self):
        self.good("zoom")
        self.log("zoom", [ON, READY, STANDS])
        found = self.judge("rows", "zoom")[0]
        self.assertIn("rows: ", found)
        self.assertIn("zoom: expected one warning", found)

    def test_the_command_line_fails_with_the_reasons(self):
        self.good("rows")
        command = [sys.executable, "-B", str(TOOLS / "check_home_waterfall.py"), str(self.playtest)]
        good = subprocess.run([*command, "rows"], capture_output=True, text=True, check=False)
        self.assertEqual((good.returncode, good.stderr), (0, ""))
        bad = subprocess.run([*command, "zoom"], capture_output=True, text=True, check=False)
        self.assertEqual(bad.returncode, 1)
        self.assertIn("home-waterfall: zoom: ", bad.stderr)


class LogLineTests(unittest.TestCase):
    """The checker and the walk read the game's own words."""

    def test_the_game_writes_the_lines_the_checker_reads(self):
        fall = FALL_SOURCE.with_suffix(".rs").read_text()
        row = (FALL_SOURCE / "setting.rs").read_text()
        cover = (REPO / "crates/aetherfall/src/scene/cover.rs").read_text()
        self.assertIn('info!("{} shown after {} ms"', cover)
        self.assertEqual(checker.HOME_SHOWN, "Home shown after ")
        self.assertIn(f'info!("{STANDS}")', fall)
        self.assertIn(f'info!("{GAP}")', fall)
        self.assertIn(f'warn!("{checker.TODAYS_FALL}{{reason}}")', fall)
        self.assertIn(f'info!("{checker.NO_MAPS}{{reason}}")', row)
        self.assertIn(f'info!("{checker.ROW}{{chosen:?}}")', row)
        unknown, counts = UNKNOWN.replace('"wild"', "{:?}").split("; it counts as off")
        self.assertIn(f'"{unknown}"', row)
        self.assertEqual(counts, "")
        self.assertIn('"{unknown}; it counts as {}"', row)


def sourced(function, *arguments):
    result = subprocess.run(["bash", "-c", '. "$1"; shift; "$@"', "bash", str(WALK), function, *arguments],
                            capture_output=True, text=True, check=False)
    if result.returncode != 0:
        raise AssertionError(result.stderr)
    return result.stdout


def steps_of(case):
    return sourced("waterfall_steps", case).split()


class View:
    """The camera after the walk's own input: gt_camera's arithmetic and the walker's units."""

    CANAL = (185.0, 165.0, 40.0, 30.0)
    PAN_PER_PIXEL = 0.001
    NOTCH = 0.9**2
    TURN_RAD_PER_PIXEL = 0.008
    PITCH_LIMITS = (12.0, 86.0)
    NEAREST_M = 5.0
    # The street nearest to the point before the lip in release 2c4e6706's heights.bin.
    GROUND_M = projection.CITY_ROOT_M + 2.36

    def __init__(self):
        self.east, self.south, self.distance, self.pitch = self.CANAL

    def take(self, step):
        name, *values = step.split(":")
        if step.startswith("key:KP_5:"):
            self.__init__()
        elif name == "scroll":
            self.distance = max(self.distance * self.NOTCH ** int(values[0]), self.NEAREST_M)
        elif name == "drag":
            button, right, down = map(int, values[:3])
            if button == 2:
                metres = self.PAN_PER_PIXEL * self.distance
                self.east -= right * metres
                self.south -= down * metres
            else:
                turned = self.pitch + math.degrees(down * self.TURN_RAD_PER_PIXEL)
                self.pitch = min(max(turned, self.PITCH_LIMITS[0]), self.PITCH_LIMITS[1])

    def pixel(self, east, height, south):
        pitch = math.radians(self.pitch)
        eye = (self.east, self.GROUND_M + self.distance * math.sin(pitch),
               self.south + self.distance * math.cos(pitch))
        camera = projection.Camera(eye, (0, -math.sin(pitch), -math.cos(pitch)), (1, 0, 0),
                                   (0, math.cos(pitch), -math.sin(pitch)),
                                   1 / math.tan(math.radians(projection.FOV_DEGREES) / 2))
        return projection.project(camera, east, projection.CITY_ROOT_M + height, south)


def views_at_shots(case):
    view, views = View(), {}
    for step in steps_of(case):
        view.take(step)
        if step.startswith("shot:"):
            views[step[5:]] = copy.copy(view)
    return views


class WalkTests(unittest.TestCase):
    def test_every_case_takes_the_pictures_the_checker_opens(self):
        for case in CASES:
            with self.subTest(case=case):
                shots = [step[5:] for step in steps_of(case) if step.startswith("shot:")]
                self.assertEqual(sorted(shots), sorted(PICTURES[case]))

    @unittest.skipUnless(WALKER_STEPS.is_file(), "the Dark Factory walker is not installed")
    def test_the_walker_reads_every_step(self):
        sys.path.insert(0, str(WALKER_STEPS.parent))
        self.addCleanup(sys.path.remove, str(WALKER_STEPS.parent))
        import steps as walker
        for case in CASES:
            with self.subTest(case=case):
                steps = steps_of(case)
                self.assertTrue(walker.checkpoints(steps))
                for step in steps:
                    if step.startswith("waitlog:"):
                        walker.parse_log_step(step)

    def test_the_waits_pass_in_either_order_of_city_and_fall(self):
        waits = [re.compile(step[len("waitlog:"):].rpartition(":")[0])
                 for step in steps_of("rows") if step.startswith("waitlog:")]
        end = ["Home windows: Hidden", "City names: Hidden",
               "Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40", OFF, ON, STANDS]
        for start in ([READY, STANDS], [STANDS, READY]):
            lines = iter(f"INFO aetherfall: {line}" for line in [ON, *start, *end])
            for wait in waits:
                self.assertTrue(any(wait.search(line) for line in lines), wait.pattern)

    def test_the_boxes_lie_on_the_west_fall_and_beside_it(self):
        half = [208.5 - 9.8, 208.5 + 9.8]
        for case, shot in [("rows", "on"), ("changes", "home-again"), ("without-maps", "today")]:
            view = views_at_shots(case)[shot]
            with self.subTest(case=case):
                self.assertAlmostEqual(view.distance, 75.2, delta=0.1)
                self.assertEqual(view.pitch, 12)
                left, right = (view.pixel(east, -2, 281)[0] for east in half)
                lip, lower = view.pixel(208.5, -2, 281)[1], view.pixel(208.5, -20, 289)[1]
                self.assertLess(left, checker.FALL[0])
                self.assertGreater(right, checker.FALL[2])
                self.assertLess(lip, checker.FALL[1])
                self.assertGreater(lower + 15, checker.FALL[3])
                self.assertLess(checker.CITY_BESIDE[2], left - 100)
                self.assertLess(checker.CITY_BESIDE[3], lip)

    def test_the_zoom_keeps_the_lip_in_the_picture_down_to_5_m(self):
        views = views_at_shots("zoom")
        distances = {"at93-a": 92.9, "at75": 75.2, "at21": 21.2, "at17": 17.2, "at5": 5.0}
        for shot, distance in distances.items():
            with self.subTest(shot=shot):
                self.assertAlmostEqual(views[shot].distance, distance, delta=0.1)
                _, lip = views[shot].pixel(208.5, -2, 281)
                self.assertTrue(300 < lip < 450, lip)

    def test_only_a_city_with_the_maps_plays_the_real_fall(self):
        with tempfile.TemporaryDirectory() as scratch:
            city = Path(scratch)
            self.assertEqual(sourced("waterfall_cases", str(city)).split(), ["without-maps"])
            (city / "water/fall").mkdir(parents=True)
            self.assertEqual(sourced("waterfall_cases", str(city)).split(), CASES)

    def test_a_city_is_shown_without_its_maps_and_left_whole(self):
        with tempfile.TemporaryDirectory() as scratch:
            city, bare = Path(scratch) / "city", Path(scratch) / "bare"
            (city / "water/fall").mkdir(parents=True)
            bare.mkdir()
            for name in ("heights.bin", "water/water.json", "water/fall/plumes.ktx2"):
                (city / name).write_text(name)
            sourced("waterfall_hide_the_maps", str(city), str(bare))
            self.assertEqual((bare / "heights.bin").read_text(), "heights.bin")
            self.assertEqual((bare / "water/water.json").read_text(), "water/water.json")
            self.assertFalse((bare / "water/fall").exists())
            sourced("waterfall_remove_the_links", str(bare))
            self.assertFalse(bare.exists())
            self.assertEqual((city / "water/fall/plumes.ktx2").read_text(), "water/fall/plumes.ktx2")

    def test_the_water_moves_in_the_zoom_alone(self):
        for case in CASES:
            self.assertEqual("--reduce-motion" in sourced("waterfall_flags", case).split(), case != "zoom", case)

    def test_the_zoom_stores_the_value_nobody_knows(self):
        for case in CASES:
            settings = sourced("waterfall_settings", case).splitlines()
            self.assertEqual("game.real_waterfall = wild" in settings, case == "zoom", case)
            self.assertEqual("game.gfx_memory = 4" in settings, case == "zoom", case)
            self.assertEqual("game.real_waterfall = on" in settings, case in ("rows", "changes"), case)

    def test_verify_runs_it_in_a_group_of_its_own(self):
        verify = json.loads((REPO / "pwq.json").read_text())["phases"]["verify"]
        index = verify["run"].index('bash "$PWQ_TREE/tools/walk_home_waterfall.sh"')
        self.assertIn([index, index], verify["walk_groups"])

    def test_it_runs_grouped_in_the_queue_alone(self):
        result = subprocess.run(["bash", str(WALK)], capture_output=True, text=True, check=False,
                                env={"PATH": os.environ["PATH"], "HOME": os.environ["HOME"], "PWQ_TREE": str(REPO)})
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("run this walk grouped", result.stderr)


if __name__ == "__main__":
    unittest.main()

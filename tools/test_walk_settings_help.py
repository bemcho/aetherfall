import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
COMMAND = 'bash "$PWQ_TREE/tools/walk_settings_help.sh"'
SIZES = ("1920x1080", "2560x1440")
# The pointer positions of each size, in the order the walk visits them: 2x in the city for its box
# and for the click, Headroom, a row of Display, Audio,
# Graphics and Controls, the last row, a row of Game, and the right arrow of Clouds.
POINTS = {
    "1920x1080": ["1136:28", "1136:28", "80:67", "785:210", "785:160", "785:210", "785:157", "785:830", "785:360", "1188:210"],
    "2560x1440": ["1456:28", "1456:28", "80:67", "1105:297", "1105:247", "1105:297", "1105:244", "1105:1108",
                  "1105:447", "1508:297"],
}
SHOTS = [
    "city-2x", "city-2x-away", "city-value", "city-zoomed",
    "display-keys", "display", "display-away", "audio", "audio-away", "graphics", "graphics-away",
    "controls", "controls-away", "last-row-keys", "last-row", "last-row-away", "game", "game-away",
    "choice-off", "choice-low", "choice-away",
]
# A slow game needed up to 2 s to show a box.
SLOW_GAME_WAIT = 2.5


def waits_before_shots(steps):
    """The seconds slept between the last other step and each picture."""
    waits, slept = {}, 0.0
    for step in steps:
        kind, _, value = step.partition(":")
        if kind == "sleep":
            slept += float(value)
        elif kind == "shot":
            waits[value] = slept
        else:
            slept = 0.0
    return waits

WALK = r'''#!/usr/bin/env python3
import json, os, sys
from pathlib import Path

from PIL import Image, ImageDraw

args = sys.argv[1:]
cut = args.index("--")
options = dict(zip(args[:cut:2], args[1:cut:2]))
game = args[cut + 1:]
tag, size = options["-t"], options["-S"]
out = Path(options["-c"]) / "target/playtest" / ("walk-" + tag)
assert options["-b"] == "target/playtest/aetherfall"
assert options["-r"] == "Home shown after"
assert os.environ["ROADSIDE_WALK_OUT"] == ""
assert os.environ["WINIT_X11_SCALE_FACTOR"] == "1"
assert "--reduce-motion" in game
assert game[-4:-1] == ["--home", "--continue", "--home-save"]
save = Path(game[-1])
assert save.parent == out / "scratch" and save.read_text() == "the fixture save"
steps = options["-i"].split()
(out / "steps.json").write_text(json.dumps(steps))
(out / "settings-at-launch.txt").write_text((out / "data/aetherfall/settings.txt").read_text())

fault = os.environ.get("HELP_FAULT", "")
window = "1280x720" if fault == "window" else size
log = f"Display settings: file=x mode=windowed size={window} window={window}\n"
if fault == "incomplete":
    log += "ERROR aetherfall::settings_help: Settings help: no text for VSync\n"
if fault == "unknown-row":
    log += "WARN settings: Volume(\"wind\") is described, but the screen has no such row\n"
(out / "game.log").write_text(log)

KEYS_BOXES = {
    "1920x1080": {"display-keys": (1227, 92), "last-row-keys": (1227, 812)},
    "2560x1440": {"display-keys": (1547, 178), "last-row-keys": (1547, 1090)},
}
width, height = map(int, size.split("x"))
pointer = None
shown = None
for step in steps:
    if step.startswith("at:"):
        pointer = tuple(map(int, step.split(":")[1:]))
    if not step.startswith("shot:"):
        continue
    shot = step[5:]
    picture = Image.new("RGB", (width, height), (20, 20, 24))
    box = None
    if shot in KEYS_BOXES[size]:
        box = KEYS_BOXES[size][shot]
    elif not shot.endswith("-away"):
        box = (pointer[0] + 12, pointer[1] + 25)
    if fault == "no-box:" + shot:
        box = None
    if box:
        shown = box
    elif fault == "stays:" + shot:
        box = shown
    if shot == "city-zoomed" and fault != "no-zoom":
        ImageDraw.Draw(picture).rectangle((width // 4, height // 4, width, height), fill=(120, 90, 60))
    if box:
        draw = ImageDraw.Draw(picture)
        left, top = box
        draw.rectangle((left, top, left + 420, top + 60), fill=(200, 200, 200))
        if shot == "choice-low" and fault != "same-choice":
            draw.rectangle((left, top + 61, left + 420, top + 120), fill=(200, 200, 200))
    if fault != "missing:" + shot:
        picture.save(out / f"{tag}-{shot}.png")
sys.exit(23 if fault == "exit" else 0)
'''


class SettingsHelpWalkTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        scratch = Path(directory.name)
        self.tree = scratch / "queue checkout"
        fixture = self.tree / "data/home/saves/board_day8.ron"
        fixture.parent.mkdir(parents=True)
        fixture.write_text("the fixture save")
        walker = scratch / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(WALK)
        walker.chmod(0o755)
        self.env = dict(os.environ, PWQ_TREE=str(self.tree), DF_FACTORY=str(scratch / "factory"),
                        AETHERFALL_CITY_WALK_DIR=str(scratch), AETHERFALL_CITY_WALK_LAYOUT_DIR=str(scratch))

    def walk(self, fault=""):
        return subprocess.run(["bash", ROOT / "tools/walk_settings_help.sh"],
                              env=dict(self.env, HELP_FAULT=fault), capture_output=True, text=True,
                              timeout=60)

    def steps_of(self, size):
        out = self.tree / f"target/playtest/walk-settings-help-{size}"
        return json.loads((out / "steps.json").read_text())

    def test_is_registered_as_its_own_group_that_keeps_its_evidence(self):
        verify = json.loads((ROOT / "pwq.json").read_text())["phases"]["verify"]
        index = verify["run"].index(COMMAND)
        self.assertIn([index, index], verify["walk_groups"])
        self.assertIn("target/playtest/walk-*/**", verify["keep"])

    def test_takes_every_shot_at_both_sizes_with_the_pointer_on_the_rows(self):
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        for size in SIZES:
            with self.subTest(size=size):
                out = self.tree / f"target/playtest/walk-settings-help-{size}"
                steps = self.steps_of(size)
                self.assertEqual([step[5:] for step in steps if step.startswith("shot:")], SHOTS)
                points = [step[3:] for step in steps
                          if step.startswith("at:") and step not in ("at:0:0", "at:100:100")]
                self.assertEqual(points, POINTS[size])
                self.assertEqual((out / "settings-at-launch.txt").read_text().splitlines()[:3],
                                 ["display.mode = windowed", f"display.size = {size}",
                                  "game.clouds = off"])

    def test_reaches_the_last_row_and_changes_the_choice_by_real_input(self):
        self.assertEqual(self.walk().returncode, 0)
        steps = self.steps_of("1920x1080")
        before_last = steps[steps.index("shot:controls-away"):steps.index("shot:last-row-keys")]
        self.assertEqual(before_last.count("key:Up:0.2"), 5)
        choice = steps[steps.index("shot:choice-off"):steps.index("shot:choice-low")]
        self.assertIn("drag:1:0:0:0.1", choice)
        self.assertEqual(steps.count("key:Tab:0.2"), 4)

    def test_clicks_the_time_button_with_its_box_open(self):
        self.assertEqual(self.walk().returncode, 0)
        steps = self.steps_of("1920x1080")
        after = steps[steps.index("shot:city-2x-away") + 1:]
        self.assertEqual(after[:3], ["at:1136:28", "sleep:2.5", "drag:1:0:0:0.1"])
        self.assertRegex(after[3], r"^waitlog:.*speed:\\s2x")

    def test_gives_a_slow_game_time_before_every_picture(self):
        self.assertEqual(self.walk().returncode, 0)
        for size in SIZES:
            with self.subTest(size=size):
                waits = waits_before_shots(self.steps_of(size))
                self.assertEqual(list(waits), SHOTS)
                hurried = {shot: wait for shot, wait in waits.items() if wait < SLOW_GAME_WAIT}
                self.assertEqual(hurried, {})

    def assert_walk_fails(self, fault, message):
        result = self.walk(fault)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(message, result.stderr)

    def test_fails_when_a_box_does_not_show(self):
        for shot in ("city-2x", "city-value", "display-keys", "audio", "last-row-keys", "game"):
            with self.subTest(shot=shot):
                self.assert_walk_fails(f"no-box:{shot}", "no tooltip change")

    def test_fails_when_a_box_does_not_leave(self):
        for shot in ("city-2x-away", "graphics-away", "choice-away"):
            with self.subTest(shot=shot):
                self.assert_walk_fails(f"stays:{shot}", "no tooltip change")

    def test_fails_when_the_wheel_over_a_value_does_not_reach_the_city(self):
        self.assert_walk_fails("no-zoom", "between city-zoomed and city-value")

    def test_fails_when_the_box_does_not_follow_the_choice(self):
        self.assert_walk_fails("same-choice", "between choice-low and choice-off")

    def test_fails_on_bad_runtime_evidence(self):
        for fault, message in (("incomplete", "unexpected ERROR"),
                               ("unknown-row", "is described"),
                               ("window", "no 1920x1080 window"),
                               ("missing:controls", "missing or stale picture"),
                               ("exit", "DF walker failed")):
            with self.subTest(fault=fault):
                self.assert_walk_fails(fault, message)


if __name__ == "__main__":
    unittest.main()

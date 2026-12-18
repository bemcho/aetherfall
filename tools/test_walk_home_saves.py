"""Run walk_home_saves.sh with a fake walker. No test starts the game."""

import json
import math
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
WALK = TOOLS / "walk_home_saves.sh"
SIZES = {"home-saves-large": (1920, 1080), "home-saves": (1280, 720), "home-saves-small": (720, 400)}
SHOTS = ("pause", "save-empty", "slot-saved", "ask-save", "load-list", "ask-load", "loaded-at-once",
         "loaded-3s", "beside-lit", "beside-delete", "lit-row-delete", "ask-delete", "deleted")
# The right edge of the slot windows' content from the middle: a window 720 wide, or 96% of 720 = 691.2,
# less 25 of border and padding, with its edge rounded to a whole pixel.
RIGHT = {"home-saves-large": 335, "home-saves": 335, "home-saves-small": 321}
# Each click from the middle of the window, by the size's right edge R and the Save window's rows.
CLICKS = (
    "Save game", "Slot 1", "Slot 2", "Slot 3",
    "Save game", "Slot 1", "Cancel beside Save", "Back",
    "Load game", "Slot 1 in the Load window", "Load",
    "Load game", "beside Slot 3's Delete", "Slot 1's Delete", "Delete",
)


def clicks(tag):
    right, small = RIGHT[tag], tag == "home-saves-small"
    save_rows = (-87, -37, 13) if small else (-137, -87, -37)
    back = 148 if small else 198
    return [
        (0, -33), *((0, dy) for dy in save_rows),
        (0, -33), (0, save_rows[0]), (right - 136, 48), (right - 39, back),
        (0, 23), (0, -37), (right - 39, 59),
        (0, 23), (right - 83, 63), (right - 52, -37), (right - 45, 48),
    ]


def shots(tag):
    """The Save window scrolls in the small window only, which then shows its last slot too."""
    return {*SHOTS, "save-last-slot"} if tag == "home-saves-small" else set(SHOTS)


# Plays the game's part of one run: its log lines, its save files and the pictures. SAVES_FAULT names
# the one thing that goes wrong.
WALKER = r'''#!/usr/bin/env python3
import json
import os
from pathlib import Path
import sys
import time

from PIL import Image, ImageDraw

args = sys.argv[1:]
args.remove("-f")
options = dict(zip(args[::2], args[1::2]))
tag, size, steps = options["-t"], options["-S"], options["-i"].split()
game = args[args.index("--") + 1:]
assert options["-r"] == "Home shown after"
save = Path(game[game.index("--home-save") + 1])
assert game == ["--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--no-sky", "--home", "--continue", "--home-save", str(save), "--speed", "4"]
out = Path(options["-c"]) / f"target/playtest/walk-{tag}"
assert save.read_text() == "state: ( tick: 1800, )"
(out / "steps.json").write_text(json.dumps(steps))
slots = save.with_name(f"{tag}-slots")
slot, slot_2, slot_3 = (slots / f"save-{n}.txt" for n in (1, 2, 3))
fault = os.environ["SAVES_FAULT"]
saved, dawn, ran = "a" * 16, "b" * 16, "c" * 16
log = (out / "game.log").open("w")


def say(line, level="INFO", color=32):
    """Writes one log line as the game does: with colours unless NO_COLOR is set."""
    parts = ((2, "2026-12-17T20:00:00Z", " "), (color, f"{level:>5}", " "), (2, "aetherfall::home", ""), (2, ":", " "))
    if "NO_COLOR" in os.environ:
        prefix = "".join(text + gap for _, text, gap in parts)
    else:
        prefix = "".join(f"\x1b[{code}m{text}\x1b[0m{gap}" for code, text, gap in parts)
    print(prefix + line, file=log, flush=True)


def wait_for_the_copy(name):
    """Waits until the walk's copier has kept file `name`; a copy that never comes is a fault's."""
    copy, deadline = out / name, time.monotonic() + 2
    while not (copy.exists() and copy.stat().st_size) and time.monotonic() < deadline:
        time.sleep(0.02)


def save_in(path, month):
    path.write_text(month)
    say(f"Home 1800: saved {path} hash {saved}")


say("Home shown after 900 ms")
say(f"Home 1800: loaded {save} hash {saved}")
say("Home view: live Home at tick 1800 hash " + saved)
say(f"Display settings: file=x mode=windowed size={size} window={size}")
save_in(slot, "the Month of tick 1800")
if fault != "no-save-2":
    save_in(slot_2, "the Month of tick 1800, again")
save_in(slot_3, "the Month of tick 1800, once more")
wait_for_the_copy("slot-3-saved.txt")
say("Home speed: 1x")
say(f"Home 1860 hash {ran}")
save.write_text("state: ( tick: 1921, )")
say(f"Home 1921: saved {save} hash {dawn}")
if fault == "no-saves-over":
    slot.write_text("the Month of tick 1930")
if fault == "no-saves-over-loudly":
    say(f"Home 1930: saved {slot} hash {dawn}")
loaded = dawn if fault == "other-month" else saved
if fault != "no-load":
    say(f"Home 1800: loaded {slot} hash {loaded}")
    say(f"Home view: live Home at tick 1800 hash {loaded}")
wait_for_the_copy("slot-1-loaded.txt")
held = "1812 hash " + ran if fault == "not-paused" else "1800 hash " + saved
say(f"Home view: Rock City at tick {held}")
say(f"Home view: live Home at tick {held}")
say("Home speed: 1x")
if fault != "stands-still":
    say(f"Home 1860 hash {dawn if fault == 'runs-differently' else ran}")
if fault == "loads-slot-3":
    say(f"Home 1800: loaded {slot_3} hash {saved}")
if fault == "changes-slot-3":
    slot_3.write_text("the Month of tick 1860")
if fault == "deletes-the-autosave":
    save.unlink()
if fault == "deletes-slot-2":
    slot_2.unlink()
if fault != "keeps-the-slot":
    slot.unlink()
wait_for_the_copy("autosave-after-delete.ron")
save.write_text("state: ( tick: 1871, )")
say(f"Home 1871: saved {save} hash {dawn}")
if fault == "saves-elsewhere":
    say(f"Home 1871: saved /home/player/save.ron hash {dawn}")
if fault == "stray-file":
    stray = out / "data/aetherfall/home/save.ron"
    stray.parent.mkdir(parents=True, exist_ok=True)
    stray.write_text("a save")
if fault == "stray-autosave":
    slots.joinpath("autosave.txt").write_text("a save")
if fault == "stray-slot":
    slots.joinpath("save-4.txt").write_text("a save")
if fault == "error":
    say("no", level="ERROR", color=31)
if fault == "panic":
    print("thread 'main' panicked at x.rs:1", file=log, flush=True)

width, height = map(int, size.split("x"))
PANEL, SLATE, BRASS, RING = (30, 37, 46), (46, 57, 68), (205, 160, 66), (234, 208, 148)
LIFT = 2
# The right edge of the content from the middle: the window 720 wide or 96% of the screen, less 25.
RIGHT = round(width / 2 + min(720, width * 0.96) / 2 - 25) - width // 2
SAVE_ROWS = 4 if height == 400 else 6
LOAD_ROWS = 4


def row_middle(k, rows):
    """Row k of a list of `rows` rows in view, 38 high and 12 apart, the window around them centred."""
    return 13.5 - 25 * rows + 50 * k


# The answers of each question from the right edge: Cancel, then the action, and their middle.
CANCEL = 92
QUESTIONS = {"ask-save": (78, 48.5), "ask-load": (78, 59), "ask-delete": (89, 48.5)}
if fault == "asks-delete-beside":
    QUESTIONS["beside-delete"] = QUESTIONS["ask-delete"]
else:
    QUESTIONS["beside-delete"] = QUESTIONS["ask-load"]
# The lists: their rows in view, the lit row and the middle of Back.
LISTS = {
    "slot-saved": (SAVE_ROWS, {2}),
    "load-list": (LOAD_ROWS, {0}),
    "beside-lit": (LOAD_ROWS, {3}),
    "lit-row-delete": (LOAD_ROWS, {1, 2} if fault == "lights-slot-2" else {1}),
}
if fault == "asks-nothing-beside":
    del QUESTIONS["beside-delete"]
    LISTS["beside-delete"] = (LOAD_ROWS, {3})


def picture_of(shot, shot_size):
    image = Image.new("RGB", shot_size, PANEL)
    draw = ImageDraw.Draw(image)

    def face(left, right, middle, half, lit):
        """A raised face from `left` to `right` px from the middle, `half` high on each side of `middle`."""
        left, right = width // 2 + left, width // 2 + right
        top = height // 2 + middle - half - (LIFT if lit else 0)
        bottom = top + 2 * half
        if lit:
            draw.rounded_rectangle((left - 5, top - 5, right + 4, bottom + 4), radius=12, outline=RING, width=2)
        draw.rounded_rectangle((left, top, right - 1, bottom - 1), radius=7, fill=BRASS if lit else SLATE)

    def button(left, right, middle, lit):
        face(RIGHT + left, RIGHT + right, middle, 22, lit)

    if shot in QUESTIONS and fault != f"unasked-{tag}-{shot}":
        action, middle = QUESTIONS[shot]
        action_lit = fault == f"action-lit-{shot}"
        if fault == f"action-left-{shot}":
            button(-CANCEL - 12 - action, -CANCEL - 12, middle, True)
            button(-CANCEL, 0, middle, False)
        else:
            button(-action - 12 - CANCEL, -action - 12, middle, not action_lit)
            button(-action, 0, middle, action_lit)
    if shot in LISTS:
        rows, lit = LISTS[shot]
        if fault == f"lights-no-row-{shot}":
            lit = set()
        for k in range(rows):
            face(-RIGHT, RIGHT, row_middle(k, rows), 19, k in lit)
            # A lit row shows its Delete, lifted with it. The autosave, a Load list's row 0, has none.
            if k in lit and (k > 0 or shot == "slot-saved") and fault != f"no-delete-{shot}":
                face(RIGHT - 82, RIGHT - 21, row_middle(k, rows) - LIFT, 14, False)
        button(-78, 0, 48.5 + 25 * rows, fault == f"back-lit-{shot}")
    if shot == "load-list" and fault == "asked-already":
        button(-78 - 12 - CANCEL, -78 - 12, 59, True)
    return image


for step in steps:
    if step.startswith("shot:") and not (fault == "missing-picture" and step == "shot:loaded-at-once"):
        shot_size = (width, height - 1) if fault == "picture-size" else (width, height)
        picture_of(step[5:], shot_size).save(out / f"{tag}-{step[5:]}.png")
sys.exit(1 if fault == "walker" else 0)
'''


def points(steps):
    """Each `at:` step's place, with its index."""
    return [(at, tuple(map(int, step.split(":")[1:]))) for at, step in enumerate(steps) if step.startswith("at:")]


def presses(steps):
    """Each click as (its place, the least time in seconds from the start to its press)."""
    found, now, place = [], 0.0, None
    for at, step in enumerate(steps):
        kind, *values = step.split(":")
        if kind == "at":
            place = tuple(map(int, values))
            # The walker's xinput waits 0.3 s between a move and the press after it.
            now += 0.3 if steps[at + 1].startswith("drag:") else 0
        elif kind == "drag":
            found.append((place, now))
            now += float(values[-1])
        elif kind in ("sleep", "key"):
            now += float(values[-1])
    return found


class HomeSavesWalkTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        scratch = Path(directory.name)
        self.tree = scratch / "checkout"
        self.staged = self.tree / "data/home/saves/board_day8.ron"
        self.staged.parent.mkdir(parents=True)
        self.staged.write_text("state: ( tick: 1800, )")
        walker = scratch / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(WALKER)
        walker.chmod(0o755)
        (self.tree / "tools").symlink_to(TOOLS)
        self.env = dict(os.environ, PWQ_TREE=str(self.tree), DF_FACTORY=str(scratch / "factory"))
        self.env.pop("NO_COLOR", None)  # The walk itself must ask for a log without colours.

    def walk(self, fault=""):
        return subprocess.run(["sh", WALK], env=dict(self.env, SAVES_FAULT=fault),
                              capture_output=True, text=True, timeout=30)

    def out(self, tag):
        return self.tree / f"target/playtest/walk-{tag}"

    def steps(self, tag):
        return json.loads((self.out(tag) / "steps.json").read_text())

    def from_the_middle(self, tag, place):
        width, height = SIZES[tag]
        return place[0] - width // 2, place[1] - height // 2

    def test_three_runs_keep_their_evidence_apart(self):
        for attempt in ("first", "over the old output"):
            with self.subTest(attempt=attempt):
                result = self.walk()
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(len(result.stdout.splitlines()), len(SIZES))
                for tag in SIZES:
                    self.assertEqual({path.name for path in self.out(tag).glob("*.png")},
                                     {f"{tag}-{shot}.png" for shot in shots(tag)})
                self.assertEqual(self.staged.read_text(), "state: ( tick: 1800, )")

    def test_every_click_lands_on_its_target_inside_the_window(self):
        self.assertEqual(self.walk().returncode, 0)
        for tag, (width, height) in SIZES.items():
            with self.subTest(tag=tag):
                places = [place for place, _ in presses(self.steps(tag))]
                measured = [self.from_the_middle(tag, place) for place in places]
                self.assertEqual(list(zip(CLICKS, measured, strict=True)), list(zip(CLICKS, clicks(tag), strict=True)))
                self.assertTrue(all(0 < x < width and 0 < y < height for x, y in places))

    def test_the_window_has_time_to_answer_each_click(self):
        self.assertEqual(self.walk().returncode, 0)
        for tag in SIZES:
            with self.subTest(tag=tag):
                steps = self.steps(tag)
                unpaused = [at for at, step in enumerate(steps)
                            if step.startswith("drag:") and steps[at + 1] != "sleep:1"]
                self.assertEqual(len(unpaused), 1)
                # Only the click that loads Slot 1: the game's log answers it, half a second before its picture.
                answer, *picture = steps[unpaused[0] + 1:unpaused[0] + 4]
                self.assertIn(r"\sloaded\s.*-slots/save-1", answer)
                self.assertEqual(picture, ["sleep:0.5", "shot:loaded-at-once"])

    def test_no_two_clicks_fall_under_the_double_click_guard(self):
        # The template drops a second press within 500 ms and 10 px; the walk keeps 1 s or 10 px apart.
        self.assertEqual(self.walk().returncode, 0)
        for tag in SIZES:
            with self.subTest(tag=tag):
                found = presses(self.steps(tag))
                close = [(first, second) for first, second in zip(found, found[1:])
                         if second[1] - first[1] < 1 and math.dist(first[0], second[0]) <= 10]
                self.assertEqual(close, [])

    def test_the_hand_goes_from_slot_3_over_slot_2_to_the_delete_on_slot_1s_row(self):
        self.assertEqual(self.walk().returncode, 0)
        for tag in SIZES:
            with self.subTest(tag=tag):
                steps = self.steps(tag)
                start = steps.index("shot:beside-delete")
                end = steps.index("shot:lit-row-delete")
                self.assertEqual(steps[start + 1:start + 3], ["key:Escape:0.1", "sleep:0.5"])
                hand = steps[start + 3:end - 1]
                self.assertEqual(steps[end - 1], "sleep:0.5")
                self.assertTrue(all(step.startswith("at:") for step in hand[::2]))
                self.assertEqual(set(hand[1::2]), {"sleep:0.15"})
                beside, delete = clicks(tag)[-3:-1]
                path = [beside] + [self.from_the_middle(tag, place) for _, place in points(hand)]
                self.assertEqual(path[-1], delete)
                self.assertLessEqual(max(math.dist(a, b) for a, b in zip(path, path[1:])), 20)
                # Slot 3's row, then Slot 2's, then Slot 1's: 38 high around 63, 13 and -37.
                on_rows = [[point for point in path if abs(point[1] - middle) <= 18] for middle in (63, 13, -37)]
                self.assertTrue(all(on_rows), on_rows)
                self.assertGreaterEqual(len(on_rows[1]), 2)
                # The click on the Delete comes from where the hand stopped.
                self.assertEqual(points(steps[end + 1:])[0][1], points(hand)[-1][1])

    def test_only_the_small_window_shows_the_last_slot(self):
        self.assertEqual(self.walk().returncode, 0)
        for tag in SIZES:
            with self.subTest(tag=tag):
                steps = self.steps(tag)
                after_the_save = steps[steps.index("shot:slot-saved") + 1:]
                last_slot = ["key:Down:0.1", "sleep:0.5"] * 3 + ["shot:save-last-slot"]
                expected = last_slot if tag == "home-saves-small" else []
                self.assertEqual(after_the_save[:len(expected) + 1], [*expected, "key:Escape:0.1"])

    def test_each_fault_fails_and_says_what_was_expected(self):
        for fault, message in (
            ("walker", "expected the walk to reach its end"),
            ("error", "expected no error and no panic"),
            ("panic", "expected no error and no panic"),
            ("no-save-2", "expected one save of"),
            ("no-saves-over", "expected Slot 1 unchanged by the refused save"),
            ("no-saves-over-loudly", "expected one save of"),
            ("no-load", "with hash aaaaaaaaaaaaaaaa, got none"),
            ("other-month", "with hash aaaaaaaaaaaaaaaa, got bbbbbbbbbbbbbbbb"),
            ("not-paused", "expected the loaded Month to stand at tick 1800"),
            ("stands-still", "expected tick 1860 again"),
            ("runs-differently", "expected tick 1860 again"),
            ("loads-slot-3", "expected the click beside the Delete of Slot 3 to load nothing"),
            ("changes-slot-3", "expected Slot 3 kept byte for byte"),
            ("deletes-slot-2", "expected Slot 2 kept byte for byte"),
            ("keeps-the-slot", "expected the deleted slot's file to be gone"),
            ("deletes-the-autosave", "expected the autosave beside the deleted slot"),
            ("saves-elsewhere", "got /home/player/save.ron"),
            ("stray-file", "expected no other save file"),
            ("stray-autosave", "expected no other save file"),
            ("stray-slot", "expected no other save file"),
            ("action-lit-ask-save", "expected Cancel lit in"),
            ("action-lit-ask-load", "expected Cancel lit in"),
            ("action-lit-ask-delete", "expected Cancel lit in"),
            ("action-left-ask-save", "expected Cancel lit in"),
            ("action-left-ask-load", "expected Cancel lit in"),
            ("action-left-ask-delete", "expected Cancel lit in"),
            ("back-lit-slot-saved", "expected Back not lit in"),
            ("back-lit-load-list", "expected Back not lit in"),
            ("back-lit-lit-row-delete", "expected Back not lit in"),
            ("asked-already", "expected no question yet in"),
            ("asks-delete-beside", "expected the load question, not the delete question, in"),
            ("asks-nothing-beside", "expected no list under the load question in"),
            ("lights-no-row-beside-lit", "expected Slot 3 lit in"),
            ("no-delete-beside-lit", "expected Slot 3's Delete drawn in"),
            ("lights-no-row-lit-row-delete", "expected Slot 1 lit in"),
            ("no-delete-lit-row-delete", "expected Slot 1's Delete drawn in"),
            ("lights-slot-2", "expected Slot 2 not lit in"),
            ("missing-picture", "expected a 1920x1080 picture"),
            ("picture-size", "expected a 1920x1080 picture"),
        ):
            with self.subTest(fault=fault):
                result = self.walk(fault)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)
                self.assertEqual(len(result.stderr.splitlines()), 1, result.stderr)

    def test_a_question_that_was_not_asked_fails(self):
        # One question for each size, since every size runs the same check.
        for tag, shot in zip(SIZES, ("ask-save", "ask-load", "ask-delete"), strict=True):
            with self.subTest(tag=tag, shot=shot):
                result = self.walk(f"unasked-{tag}-{shot}")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"expected Cancel lit in {self.out(tag)}/{tag}-{shot}.png", result.stderr)
                self.assertEqual(len(result.stderr.splitlines()), 1, result.stderr)

    def test_verify_runs_home_saves_in_a_group_of_its_own(self):
        verify = json.loads((TOOLS.parent / "pwq.json").read_text())["phases"]["verify"]
        index = verify["run"].index('sh "$PWQ_TREE/tools/walk_home_saves.sh"')
        self.assertIn([index, index], verify["walk_groups"])


if __name__ == "__main__":
    unittest.main()

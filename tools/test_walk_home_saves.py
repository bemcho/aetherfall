"""Run walk_home_saves.sh with a fake walker. No test starts the game."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
WALK = TOOLS / "walk_home_saves.sh"
SIZES = {"home-saves-large": (1920, 1080), "home-saves": (1280, 720), "home-saves-small": (720, 400)}
SHOTS = ("pause", "save-empty", "slot-saved", "ask-save", "load-list", "ask-load", "loaded-at-once",
         "loaded-3s", "ask-delete", "deleted")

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
assert game == ["--home", "--continue", "--home-save", str(save), "--speed", "4", "--no-sound"]
out = Path(options["-c"]) / f"target/playtest/walk-{tag}"
assert save.read_text() == "state: ( tick: 1800, )"
(out / "steps.json").write_text(json.dumps(steps))
slot = save.with_name(f"{tag}-slots") / "save-1.txt"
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


def let_the_copies_happen():
    time.sleep(0.4)


say("Home shown after 900 ms")
say(f"Home 1800: loaded {save} hash {saved}")
say("Home view: live Home at tick 1800 hash " + saved)
say(f"Display settings: file=x mode=windowed size={size} window={size}")
slot.write_text("the Month of tick 1800")
say(f"Home 1800: saved {slot} hash {saved}")
let_the_copies_happen()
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
let_the_copies_happen()
held = "1812 hash " + ran if fault == "not-paused" else "1800 hash " + saved
say(f"Home view: Rock City at tick {held}")
say(f"Home view: live Home at tick {held}")
say("Home speed: 1x")
if fault != "stands-still":
    say(f"Home 1860 hash {dawn if fault == 'runs-differently' else ran}")
if fault == "deletes-the-autosave":
    save.unlink()
if fault != "keeps-the-slot":
    slot.unlink()
let_the_copies_happen()
save.write_text("state: ( tick: 1871, )")
say(f"Home 1871: saved {save} hash {dawn}")
if fault == "saves-elsewhere":
    say(f"Home 1871: saved /home/player/save.ron hash {dawn}")
if fault == "stray-file":
    stray = out / "data/aetherfall/home/save.ron"
    stray.parent.mkdir(parents=True, exist_ok=True)
    stray.write_text("a save")
if fault == "stray-autosave":
    slot.with_name("autosave.txt").write_text("a save")
if fault == "error":
    say("no", level="ERROR", color=31)
if fault == "panic":
    print("thread 'main' panicked at x.rs:1", file=log, flush=True)
width, height = map(int, size.split("x"))
PANEL, SLATE, BRASS = (30, 37, 46), (46, 57, 68), (205, 160, 66)
# The left edge and the top of each question's yes button, from the middle of the window. It ends at
# 201, Cancel goes from 213 to 305, and both are 44 high.
QUESTIONS = {"ask-save": (124, 109), "ask-load": (124, 49), "ask-delete": (113, 41)}


def picture_of(shot, shot_size):
    image = Image.new("RGB", shot_size, PANEL)
    draw = ImageDraw.Draw(image)

    def button(left, right, top, fill):
        x, y = width // 2, height // 2
        draw.rounded_rectangle((x + left, y + top, x + right - 1, y + top + 43), radius=7, fill=fill)

    if shot in QUESTIONS and fault != f"unasked-{tag}-{shot}":
        left, top = QUESTIONS[shot]
        yes, no = (SLATE, BRASS) if fault == "cancel-lit" else (BRASS, SLATE)
        button(left, 201, top, yes)
        button(213, 305, top, no)
    if shot == "load-list" and fault == "asked-already":
        button(124, 201, 49, BRASS)
    return image


for step in steps:
    if step.startswith("shot:") and not (fault == "missing-picture" and step == "shot:loaded-at-once"):
        shot_size = (width, height - 1) if fault == "picture-size" else (width, height)
        picture_of(step[5:], shot_size).save(out / f"{tag}-{step[5:]}.png")
sys.exit(1 if fault == "walker" else 0)
'''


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

    def test_three_runs_keep_their_evidence_apart(self):
        for attempt in ("first", "over the old output"):
            with self.subTest(attempt=attempt):
                result = self.walk()
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(len(result.stdout.splitlines()), len(SIZES))
                for tag in SIZES:
                    self.assertEqual({path.name for path in self.out(tag).glob("*.png")},
                                     {f"{tag}-{shot}.png" for shot in SHOTS})
                self.assertEqual(self.staged.read_text(), "state: ( tick: 1800, )")

    def test_every_click_lands_inside_its_window(self):
        self.assertEqual(self.walk().returncode, 0)
        for tag, (width, height) in SIZES.items():
            with self.subTest(tag=tag):
                steps = json.loads((self.out(tag) / "steps.json").read_text())
                points = [tuple(map(int, step.split(":")[1:])) for step in steps if step.startswith("at:")]
                self.assertEqual([(x - width // 2, y - height // 2) for x, y in points], [
                    (0, -30), (0, -62),
                    (0, -30), (0, -84), (260, 131),
                    (0, 26), (0, 18), (170, 63),
                    (0, 26), (0, 18), (260, 63), (170, 63),
                ])
                self.assertTrue(all(0 < x < width and 0 < y < height for x, y in points))

    def test_each_fault_fails_and_says_what_was_expected(self):
        for fault, message in (
            ("walker", "expected the walk to reach its end"),
            ("error", "expected no error and no panic"),
            ("panic", "expected no error and no panic"),
            ("no-saves-over", "expected Slot 1 unchanged by the refused save"),
            ("no-saves-over-loudly", "expected one save of"),
            ("no-load", "with hash aaaaaaaaaaaaaaaa, got none"),
            ("other-month", "with hash aaaaaaaaaaaaaaaa, got bbbbbbbbbbbbbbbb"),
            ("not-paused", "expected the loaded Month to stand at tick 1800"),
            ("stands-still", "expected tick 1860 again"),
            ("runs-differently", "expected tick 1860 again"),
            ("keeps-the-slot", "expected the deleted slot's file to be gone"),
            ("deletes-the-autosave", "expected the autosave beside the deleted slot"),
            ("saves-elsewhere", "got /home/player/save.ron"),
            ("stray-file", "expected no other save file"),
            ("stray-autosave", "expected no other save file"),
            ("cancel-lit", "expected a lit yes button in"),
            ("asked-already", "expected no question yet in"),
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
                self.assertIn(f"expected a lit yes button in {self.out(tag)}/{tag}-{shot}.png", result.stderr)
                self.assertEqual(len(result.stderr.splitlines()), 1, result.stderr)

    def test_it_is_the_last_command_of_verify_in_a_group_of_its_own(self):
        verify = json.loads((TOOLS.parent / "pwq.json").read_text())["phases"]["verify"]
        last = len(verify["run"]) - 1
        self.assertEqual(verify["run"][last], 'sh "$PWQ_TREE/tools/walk_home_saves.sh"')
        self.assertEqual(verify["walk_groups"][-1], [last, last])


if __name__ == "__main__":
    unittest.main()

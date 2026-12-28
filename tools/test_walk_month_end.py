"""Run walk_month_end.sh with a fake walker and a stand-in game. No test starts the game."""

from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time
import unittest


TOOLS = Path(__file__).resolve().parent
WALK = TOOLS / "walk_month_end.sh"
MONTH, RELOAD = "month-end", "month-end-reload"
EVENTS = (
    ("proof-hall-failure", "pay"),
    ("fever-on-a-terrace", "courier"),
    ("mist-net-tear", "mend"),
    ("lantern-bloom", "nets"),
    ("old-script-found", "give"),
)
PICTURES = {
    MONTH: ("call", "call-banner", "battle-start", "surrender-question", "result", "home-after",
            "stores", "card-proof-hall-failure", "benches-idle",
            *(f"card-{event}" for event, _ in EVENTS[1:]), "close", "closed", "new-month",
            "new-month-runs"),
    RELOAD: ("second-start",),
}


def answered(event, choice):
    return f'EventAnswered {{ id: "{event}", choice: "{choice}" }}'


def month_lines(save):
    """What the game logs in a Month played to its close, in order. {save} is the scratch save."""
    events = []
    for event, choice in EVENTS:
        events += [f'Home 4320: EventOpened {{ id: "{event}" }}', f"Home 4321: {answered(event, choice)}"]
    return [
        f"Home 3361: loaded {save} hash 0123456789abcdef",
        "Home: to the Weighing, seed 1",
        "Game ready",
        "Home: the Weighing is recorded",
        "Home speed: 1x",
        "Home 3600: DayBegan { day: 16 }",
        "Home 3600: PromptOpened(Say)",
        "Home speed: paused",
        "Home speed: 2x",
        "Home speed: paused",
        "Home speed: 3x",
        *events[:2],
        "Home 4740: BenchDay { bench: BenchId(1), project: ProjectId(3) }",
        "Home 4740: Bench panel reopened",
        "Home speed: paused",
        "Home speed: 3x",
        *events[2:],
        "Home 10800: PromptOpened(Close)",
        "Home 10800: MonthClosed",
        f"Home 10800: saved {save} hash fedcba9876543210",
        "Home: the finished Month was kept as /slots/finished-1-fedcba9876543210.ron",
        f"Home 10800: saved {save} hash fedcba9876543210",
        "Home 0: DayBegan { day: 1 }",
        "Home 0: PromptOpened(StartCard)",
        "Home shown after 1889 ms",
        "Home 60 hash 0123456789abcdef",
        f"Home 61: saved {save} hash 0123456789abcdef",
    ]


def reload_lines(save):
    return [
        f"Home 61: loaded {save} hash 0123456789abcdef",
        "Home shown after 0 ms",
        f"Home 61: saved {save} hash 0123456789abcdef",
    ]


# The lines without which the walk must fail, as fixed text.
REQUIRED = {
    MONTH: ("loaded ", "Home: to the Weighing, seed 1", "Game ready", "Home: the Weighing is recorded",
            "DayBegan { day: 16 }", "PromptOpened(Say)", "Bench panel reopened",
            *(answered(event, choice) for event, choice in EVENTS),
            "PromptOpened(Close)", ": MonthClosed", "the finished Month was kept", "DayBegan { day: 1 }"),
    RELOAD: ("loaded ",),
}

# The save of the new Month, and the closed Month as the game keeps it.
NEW_MONTH = "state: ( closed: false, ) a new Month"
KEPT_MONTH = "state: ( weighing: ( result: Some(SetDown), ), closed: true, )"

# Plays the game's part of one run: a stand-in game process, its log lines, its save and the
# pictures. FAULT holds the one thing that goes wrong, or nothing.
WALKER = r'''#!/usr/bin/env python3
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import time

from PIL import Image, ImageDraw

args = sys.argv[1:]
options = dict(zip(args[::2], args[1::2]))
tag, steps = options["-t"], options["-i"].split()
tree = Path(options["-c"])
game_args = args[args.index("--") + 1:]
save = Path(game_args[game_args.index("--home-save") + 1])
out = tree / f"target/playtest/walk-{tag}"
out.mkdir(parents=True, exist_ok=True)
(out / "call.json").write_text(json.dumps({"options": options, "game": game_args, "steps": steps}))
plan = json.loads(os.environ["PLAN"])
fault, run = plan["fault"], plan["runs"][tag]

game = subprocess.Popen([str(tree / options["-b"]), "-c", "for ((i = 0; i < 600; i++)); do sleep 0.05; done"])


def stop(*_):
    game.kill()
    (out / "stopped").touch()
    sys.exit(143)


signal.signal(signal.SIGTERM, stop)

lines = [line.format_map({"save": save}) if "{save}" in line else line for line in run["lines"]]
(out / "game.log").write_text("".join(f"2026-12-23T12:00:00Z  INFO aetherfall: {line}\n" for line in lines))

if tag == "month-end":
    assert save.read_text() == "state: ( closed: false, )"
    save.write_text(run["save"])
    if run["kept"] is not None:
        slots = save.parent / "month-end-slots"
        slots.mkdir(exist_ok=True)
        (slots / "finished-1-fedcba9876543210.ron").write_text(run["kept"])
else:
    assert save.read_text() == run["save"]

BRASS = (213, 168, 71)
for step in steps:
    if not step.startswith("shot:") or step[5:] == fault.get("no_picture"):
        continue
    shot = step[5:]
    picture = Image.new("RGB", (1280, 720), (20, 24, 32))
    draw = ImageDraw.Draw(picture)
    if shot == "result" and not fault.get("dark_result"):
        draw.rectangle((713, 429, 874, 472), fill=BRASS)
    if shot == "closed" and not fault.get("dark_close"):
        draw.rectangle((500, 530, 780, 568), fill=BRASS)
    if shot == "new-month":
        if fault.get("summary_stays"):
            draw.rectangle((500, 530, 780, 568), fill=BRASS)
        if not fault.get("no_start_card"):
            draw.rectangle((600, 367, 681, 410), fill=BRASS)
    if shot == "new-month-runs" and fault.get("start_card_stays"):
        draw.rectangle((600, 367, 681, 410), fill=BRASS)
    if shot != "call":
        if not fault.get("same_day"):
            at = 640 if shot == "new-month" and not fault.get("same_new_day") else 600
            draw.rectangle((at, 22, at + 20, 32), fill=(230, 230, 230))
        if not fault.get("same_stores"):
            draw.rectangle((60, 40, 120, 52), fill=(230, 230, 230))
    picture.save(out / f"{tag}-{shot}.png")

if fault.get("hang_in") == tag:
    time.sleep(1)
    if fault.get("game_dies"):
        game.kill()
        game.wait()
    time.sleep(30)
game.kill()
game.wait()
sys.exit(fault.get("walker_exit", 0))
'''


class Walk:
    """One run of the walk in its own checkout."""

    def __init__(self, scratch, fault=None, change=None):
        """`change(runs, save)` alters what the game logs and saves; `fault` what the walker does."""
        self.tree = scratch / "checkout"
        staged = self.tree / "data/home/saves/call_planet.ron"
        staged.parent.mkdir(parents=True)
        staged.write_text("state: ( closed: false, )")
        (self.tree / "tools").symlink_to(TOOLS)
        binary = self.tree / "target/playtest/aetherfall"
        binary.parent.mkdir(parents=True)
        shutil.copy2("/usr/bin/bash", binary)
        walker = scratch / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(WALKER)
        walker.chmod(0o755)
        self.save = self.out(MONTH).resolve() / "month-end.ron"
        runs = {
            MONTH: {"lines": month_lines(self.save), "save": NEW_MONTH, "kept": KEPT_MONTH},
            RELOAD: {"lines": reload_lines(self.save), "save": NEW_MONTH},
        }
        if change:
            change(runs, self.save)
        env = dict(os.environ, PWQ_TREE=str(self.tree), DF_FACTORY=str(scratch / "factory"),
                   PLAN=json.dumps({"fault": fault or {}, "runs": runs}))
        started = time.monotonic()
        self.result = subprocess.run(["sh", WALK], env=env, capture_output=True, text=True, timeout=60)
        self.seconds = time.monotonic() - started

    def out(self, tag):
        return self.tree / f"target/playtest/walk-{tag}"

    def call(self, tag):
        return json.loads((self.out(tag) / "call.json").read_text())


def without(tag, text):
    def change(runs, _save):
        runs[tag]["lines"] = [line for line in runs[tag]["lines"] if text not in line]
    return change


def adding(tag, line):
    def change(runs, _save):
        runs[tag]["lines"].append(line)
    return change


def keeping(text):
    def change(runs, _save):
        runs[MONTH]["kept"] = text
    return change


def bad_walks():
    """Every way to go wrong: the case, the words its failure must say, and how to make it."""
    for tag, texts in REQUIRED.items():
        for text in texts:
            yield f"{tag} without {text}", "expected one line containing", {"change": without(tag, text)}
    yield ("a doubled recording", "got 2",
           {"change": adding(MONTH, "Home: the Weighing is recorded")})
    yield ("a doubled day 16", "got 2", {"change": adding(MONTH, "Home 3600: DayBegan { day: 16 }")})
    for tag in (MONTH, RELOAD):
        yield (f"an error in {tag}", "no error and no panic",
               {"change": adding(tag, "x ERROR bevy_asset: missing")})
    yield ("a panic", "no error and no panic", {"change": adding(MONTH, "thread 'main' panicked at x")})
    for tag, shot in ((MONTH, "call"), (MONTH, "battle-start"), (MONTH, "result"),
                      (MONTH, "home-after"), (MONTH, "card-fever-on-a-terrace"), (MONTH, "close"),
                      (MONTH, "closed"), (MONTH, "new-month"),
                      (MONTH, "new-month-runs"), (RELOAD, "second-start")):
        yield f"no picture {shot}", f"-{shot}.png", {"fault": {"no_picture": shot}}
    yield "a dark result card", "Back to the Table", {"fault": {"dark_result": True}}
    yield "the same day", "the day on the date line", {"fault": {"same_day": True}}
    yield "the same stores", "the stores to change", {"fault": {"same_stores": True}}
    yield "a dark closing page", "closing page", {"fault": {"dark_close": True}}
    yield "the summary still there", "no closing page", {"fault": {"summary_stays": True}}
    yield "no start card", "the start card's Begin", {"fault": {"no_start_card": True}}
    yield "a start card that stays", "no start card's Begin", {"fault": {"start_card_stays": True}}
    yield "the closed day still there", "the day on the date line", {"fault": {"same_new_day": True}}
    yield "no kept Month", "one finished Month kept", {"change": keeping(None)}
    yield ("a kept Month left open", "closed: true",
           {"change": keeping("state: ( weighing: ( result: Some(SetDown), ), closed: false, )")})
    yield ("a kept Month without the result", "result: Some(SetDown)",
           {"change": keeping("state: ( weighing: ( result: None, ), closed: true, )")})
    for tag, words in ((MONTH, "no word of a closed save"), (RELOAD, "not a closed one")):
        yield (f"a closed save told in {tag}", words,
               {"change": adding(tag, "Home: the saved Month was closed; a new Month begins")})
    yield ("a save somewhere else", "expected no save but",
           {"change": adding(MONTH, "Home 10800: saved /elsewhere/save.ron hash 0123456789abcdef")})
    yield ("a Bench at work after day 20", "both Benches idle",
           {"change": adding(MONTH, "Home 4980: BenchDay { bench: BenchId(1), project: ProjectId(4) }")})
    yield "a walker that fails", "reach its end", {"fault": {"walker_exit": 1}}


def run_in_scratch(case):
    name, words, how = case
    with tempfile.TemporaryDirectory() as directory:
        return name, words, Walk(Path(directory), **how).result


class WalkMonthEndTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.scratch = Path(directory.name)

    def test_a_good_month_passes_and_starts_twice_on_one_private_save(self):
        walk = Walk(self.scratch)
        self.assertEqual(walk.result.returncode, 0, walk.result.stderr)
        self.assertIn("5 cards", walk.result.stdout)
        for tag in (MONTH, RELOAD):
            call = walk.call(tag)
            self.assertEqual(call["options"]["-S"], "1280x720")
            self.assertEqual(call["options"]["-r"], "Home shown after")
            self.assertEqual(call["game"][-5:], ["--continue", "--home-save", str(walk.save), "--speed", "8"])
            self.assertNotIn("--home-script", call["game"])
            self.assertEqual([step[5:] for step in call["steps"] if step.startswith("shot:")],
                             list(PICTURES[tag]))
        kept = list((walk.out(MONTH) / "month-end-slots").glob("finished-*.ron"))
        self.assertEqual([month.read_text() for month in kept], [KEPT_MONTH], "the closed Month is kept")
        self.assertEqual(walk.save.read_text(), NEW_MONTH)

    def test_every_wait_has_a_limit_and_matches_the_log_in_order(self):
        walk = Walk(self.scratch)
        for tag, lines in ((MONTH, month_lines(walk.save)), (RELOAD, reload_lines(walk.save))):
            at = 0
            for step in walk.call(tag)["steps"]:
                if not step.startswith("waitlog:"):
                    continue
                pattern, seconds = step.removeprefix("waitlog:").rsplit(":", 1)
                self.assertLessEqual(float(seconds), 60, step)
                found = next((index for index in range(at, len(lines)) if re.search(pattern, lines[index])), None)
                self.assertIsNotNone(found, f"{tag}: no line from {at} matches {pattern}")
                at = found + 1

    def test_the_player_presses_the_time_buttons_and_answers_each_card(self):
        steps = " ".join(Walk(self.scratch).call(MONTH)["steps"])
        for button, speed in (("816:28", "2x"), ("768:28", "paused"), ("868:28", "3x")):
            self.assertIn(f"at:{button} drag:1:0:0:0.1 waitlog:Home\\sspeed:\\s{speed}$:15", steps)
        for event, choice in EVENTS:
            self.assertRegex(steps, rf"shot:card-{event} at:\d+:\d+ drag:1:0:0:0\.1 "
                                    rf"waitlog:EventAnswered\\s\.\*{event}\.\*{choice}:15")

    def test_each_thing_that_goes_wrong_fails_the_walk(self):
        with ThreadPoolExecutor(max_workers=8) as pool:
            for name, words, result in pool.map(run_in_scratch, bad_walks()):
                with self.subTest(name):
                    self.assertNotEqual(result.returncode, 0, result.stdout)
                    self.assertIn(words, result.stderr)

    def test_an_error_or_a_stopped_game_ends_the_walk_without_waiting_for_the_walker(self):
        for name, words, how in (
            ("an error", "no error and no panic",
             {"change": adding(MONTH, "x ERROR wgpu: lost"), "fault": {"hang_in": MONTH}}),
            ("a stopped game", "the game stopped before the walk was done",
             {"fault": {"hang_in": MONTH, "game_dies": True, "no_picture": "new-month-runs"}}),
        ):
            with self.subTest(name), tempfile.TemporaryDirectory() as directory:
                walk = Walk(Path(directory), **how)
                self.assertNotEqual(walk.result.returncode, 0)
                self.assertIn(words, walk.result.stderr)
                self.assertLess(walk.seconds, 20, "the walker hangs for 30 s")
                self.assertTrue((walk.out(MONTH) / "stopped").exists(), "the walker was stopped")


if __name__ == "__main__":
    unittest.main()

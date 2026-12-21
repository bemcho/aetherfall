"""Offline contract tests for the live Home look walk. Never start the game."""

import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
FIXTURE = Path("data/home/saves/board_day8.ron")
HASH = "43696610d6c33818"
SETTINGS = "display.mode = windowed\ndisplay.size = 1920x1080\ndisplay.vsync = off\n"
VIEW_SHOTS = ("paving", "weigh-house", "house-street", "roof", "garden", "canal-edge")
HOUR_SHOTS = ("noon", "dusk", "night", "rock-city", "night-again")
DUSK_TICK = 1869
NIGHT_TICK = 1894


class FakeGame:
    """Reads the walk's steps in order and writes what the game would have logged and drawn."""

    def __init__(self, steps, out, tag, mode):
        self.steps = iter(steps.split())
        self.out, self.tag, self.mode = out, tag, mode
        self.lines = []
        self.pictures = 0

    def wait(self, line):
        token = next(self.steps)
        assert token.startswith("waitlog:"), token
        pattern = token.removeprefix("waitlog:").rsplit(":", 1)[0]
        assert re.search(pattern, "INFO aetherfall: " + line), (token, line)
        self.lines.append(line)

    def inputs(self, expected):
        for token in expected.split():
            seen = next(self.steps)
            assert seen == token, (seen, token)

    def shot(self, name):
        self.inputs(f"shot:{name}")
        self.pictures += 1
        fault, _, target = self.mode.partition("-of-")
        if fault == "missing" and target == name:
            return
        from PIL import Image

        size = (1280, 720) if (fault, target) == ("size", name) else (1920, 1080)
        picture = Image.new("RGB", size, "grey")
        if (fault, target) != ("blank", name):
            repeat = (fault, target) == ("repeat", name)
            picture.putpixel((0, 0), (1 if repeat else self.pictures, 10, 20))
        picture.save(self.out / f"{self.tag}-{name}.png")

    def open_the_bare_table(self):
        self.wait(f"Home view: live Home at tick 1800 hash {HASH}")
        self.wait("Home: new city ready")
        self.inputs("at:960:540 key:F1:0.2")
        self.wait("Home windows: Hidden")
        self.inputs("key:L:0.2")
        self.wait("City names: Hidden")

    def arrive(self, key, place):
        self.inputs(f"key:{key}:0.2")
        self.wait(f"Home arrived {place} distance=40")

    def views(self):
        self.open_the_bare_table()
        self.arrive("KP_Divide", "street_ne x=120 y=-223")
        self.inputs("sleep:2")
        self.shot("paving")
        self.inputs("at:960:540 scroll:-14 sleep:1 drag:2:157:-331:1 at:960:540 scroll:12 sleep:1")
        self.inputs("drag:3:0:-153:0.5 sleep:2")
        self.shot("weigh-house")
        self.arrive("KP_Multiply", "street_e x=138 y=-183")
        self.inputs("sleep:2")
        self.shot("house-street")
        for key, place, name in (
                ("semicolon", "building id=site-18-east-exchange tier=detail yaw=0 pitch=50 x=368 y=31", "roof"),
                ("apostrophe", "building id=garden-04-south-loggia tier=detail yaw=0 pitch=35 x=-90 y=314", "garden"),
                ("KP_5", "canal yaw=0 pitch=30 x=185 y=165", "canal-edge")):
            self.arrive(key, place)
            self.inputs("sleep:2")
            self.shot(name)

    def run_the_clock(self):
        self.inputs("key:minus:0.1")
        self.wait("Home speed: 1x")

    def pause_the_clock(self):
        self.inputs("key:space:0.1")
        self.wait("Home speed: paused")

    def f3(self, view, tick):
        self.inputs("key:F3:0.2")
        self.wait(f"Home view: {view} at tick {tick} hash {HASH}")

    def hours(self):
        dusk = int(self.mode.removeprefix("dusk-at-")) if self.mode.startswith("dusk-at-") else DUSK_TICK
        night = int(self.mode.removeprefix("night-at-")) if self.mode.startswith("night-at-") else NIGHT_TICK
        self.open_the_bare_table()
        self.inputs("sleep:2")
        self.shot("noon")
        self.run_the_clock()
        self.wait(f"Home 1860 hash {HASH}")
        self.inputs("sleep:2")
        self.pause_the_clock()
        self.inputs("sleep:1")
        self.shot("dusk")
        self.f3("Rock City", dusk)
        self.f3("live Home", dusk)
        self.run_the_clock()
        self.inputs("sleep:6")
        self.pause_the_clock()
        self.inputs("sleep:1")
        self.shot("night")
        self.f3("Rock City", night)
        self.inputs("sleep:2")
        self.shot("rock-city")
        self.f3("live Home", night)
        self.inputs("sleep:1")
        self.shot("night-again")


def fake_walk(args):
    tree = Path.cwd()
    tag = args[1]
    out = tree / "target/playtest" / f"walk-{tag}"
    run = tag.removeprefix("home-look-")
    target, _, case = os.environ["CASE"].partition(":")
    mode = case if target == run else "ok"
    with Path("calls").open("a") as calls:
        print(run, file=calls)

    assert args[:16] == [
        "-t", tag, "-c", str(tree), "-b", "target/playtest/aetherfall",
        "-S", "1920x1080", "-T", "600", "-f", "-r", "Home shown after", "-i", args[14], "--",
    ], args
    save = out / "scratch" / FIXTURE.name
    assert save.read_bytes() == FIXTURE.read_bytes() and not save.samefile(FIXTURE)
    assert args[16:] == [
        "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash",
        "--no-sky-flashes", "--no-sound", "--home", "--continue", "--home-save", str(save),
    ], args[16:]
    assert (out / "data/aetherfall/settings.txt").read_text() == SETTINGS
    assert os.environ["ROADSIDE_WALK_OUT"] == ""
    if mode == "walker":
        sys.exit(7)

    game = FakeGame(args[14], out, tag, mode)
    getattr(game, run)()
    assert not list(game.steps)

    if mode != "no-shortcut":
        game.lines.insert(0, "Agent playtest quit shortcut: F12")
    if mode == "error":
        game.lines.append("ERROR render failure")
    if mode == "panic":
        game.lines.append("thread main panicked at the look")
    (out / "game.log").write_text("".join(f"INFO aetherfall: {line}\n" for line in game.lines))
    rows = 3 if mode == "short-trace" else 120
    (out / "frames.csv").write_text("tick,gpu_ms,elapsed_s\n" + "".join(
        f"{1800 + row},5.0,{row * 0.05}\n" for row in range(rows)))


class HomeLookWalk(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tree = tree = Path(tmp.name).resolve()
        walker = tree / "integrations/roadside/walk/walk.sh"
        for path in (walker, tree / FIXTURE):
            path.parent.mkdir(parents=True, exist_ok=True)
        walker.write_text(f"#!{sys.executable}\n" + Path(__file__).read_text())
        walker.chmod(0o700)
        (tree / FIXTURE).write_bytes((TOOLS.parent / FIXTURE).read_bytes())
        self.env = dict(os.environ, DF_FACTORY=str(tree), PWQ_TREE=str(tree), PWQ_OUT=str(tree),
                        PWQ_GPU_TARGET="90")

    def walk(self, case="ok"):
        return subprocess.run(["bash", TOOLS / "walk_home_look.sh"], cwd=self.tree,
                              env=dict(self.env, CASE=case), capture_output=True, text=True)

    def calls(self):
        calls = self.tree / "calls"
        return calls.read_text().splitlines() if calls.exists() else []

    def test_shoots_the_views_and_the_hours_of_live_home_with_its_sky(self):
        result = self.walk()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls(), ["views", "hours"])
        for tag, shots in (("home-look-views", VIEW_SHOTS), ("home-look-hours", HOUR_SHOTS)):
            for shot in shots:
                picture = self.tree / f"target/playtest/walk-{tag}/{tag}-{shot}.png"
                self.assertTrue(picture.is_file(), picture)
        self.assertEqual(result.stdout.count("gpu ms median 5.00"), 2, result.stdout)
        self.assertIn(f"dusk at tick {DUSK_TICK}, night at tick {NIGHT_TICK}", result.stdout)
        self.assertEqual((self.tree / FIXTURE).read_bytes(), (TOOLS.parent / FIXTURE).read_bytes())

    def test_runs_only_grouped(self):
        del self.env["PWQ_GPU_TARGET"]

        result = self.walk()

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("run this walk grouped", result.stderr)
        self.assertEqual(self.calls(), [])

    def test_bad_evidence(self):
        for case, reason in (
                ("views:walker", "Dark Factory walk failed"),
                ("views:short-trace", "no frame times"),
                ("views:no-shortcut", "missing F12 quit contract"),
                ("hours:error", "unexpected ERROR"),
                ("views:panic", "unexpected panicked at"),
                ("views:missing-of-weigh-house", "Missing picture"),
                ("views:size-of-roof", "Wrong picture size"),
                ("views:blank-of-garden", "Blank or repeated picture"),
                ("views:repeat-of-canal-edge", "Blank or repeated picture"),
                ("hours:repeat-of-night", "Blank or repeated picture"),
                ("hours:missing-of-night-again", "Missing picture"),
                ("hours:dusk-at-1860", "outside the fade of dusk"),
                ("hours:dusk-at-1880", "outside the fade of dusk"),
                ("hours:night-at-1879", "outside the night"),
                ("hours:night-at-1920", "outside the night")):
            with self.subTest(case=case):
                result = self.walk(case)

                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)


if __name__ == "__main__":
    if Path(__file__).name == "walk.sh":
        fake_walk(sys.argv[1:])
    else:
        unittest.main()

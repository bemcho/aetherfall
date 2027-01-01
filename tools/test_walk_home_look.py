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
HASH = "fc46364c22de369c"
SETTINGS = "display.mode = windowed\ndisplay.size = 2560x1440\ndisplay.vsync = off\ngame.gfx_aa = smaa\n"
GOLDEN_LIGHT = ("on", "off")
RUNS = ["views-on", "hours-on", "views-off", "hours-off"]
VIEW_SHOTS = ("paving", "weigh-house", "roof", "garden", "canal-edge", "house-street",
              "house-street-dusk", "canal-edge-dusk", "canal-edge-night", "house-street-night")
HOUR_SHOTS = ("noon", "dusk", "night", "rock-city", "night-again")
# Kept out of RUNS: the speed measurement launches those alone.
SHADOWS_RUN = "shadows-off"
SHADOW_SHOTS = ("settings-row", "opening-off", "opening-on", "close-on", "close-off", "close-on-night",
                "close-off-night", "close-off-again-night", "opening-off-night",
                "opening-on-night", "opening-off-again-night")
# The live menu opens on Display. The height of the tab strip depends on the panel.
PAUSE_SETTINGS = "1280:827"
SETTINGS_TABS = ("Display", "Audio", "Graphics", "Controls", "Game")
# The Sun shadows row's choices as the game logs them, in the row's order, and how far each key
# steps along it. The row wraps.
SUN_SHADOWS_ROW = ("Recorded", "On", "Off")
ROW_STEPS = {"key:Left:0.1": -1, "key:Right:0.1": 1}
# Up from Sun shadows past the first row and Back to Apply.
APPLY_FROM_SUN_SHADOWS = "key:Up:0.1 sleep:0.2 " * 3 + "key:Return:0.1 sleep:0.5"
# The walk's shadows visit and its judge alone, without the four golden light visits.
SHADOWS_ALONE = ('. "$1"; look_setup; prepare_visit home-look-shadows-off off; '
                 'play_visit "$shadows"; shadows_judge home-look')
DUSK_TICK = 1869
NIGHT_TICK = 1894


class FakeGame:
    """Reads the walk's steps in order and writes what the game would have logged and drawn."""

    def __init__(self, steps, out, tag, mode, golden_light):
        self.steps = iter(steps.split())
        self.out, self.tag, self.mode = out, tag, mode
        # A game that ignores the setting logs and draws as with it off, the default.
        self.golden_light = "off" if mode == "setting-ignored" else golden_light
        self.sun_shadows = "On" if mode == "shadows-ignored" else "Off"
        self.lines = [f"Home golden light: {self.golden_light.title()}",
                      f"Home sun shadows: {self.sun_shadows}"]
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

        size = (1280, 720) if (fault, target) == ("size", name) else (2560, 1440)
        red, blue = self.colours(name, fault, target)
        picture = Image.new("RGB", size, (red, 10, blue))
        self.shade(picture, name)
        if (fault, target) != ("blank", name):
            repeat = (fault, target) == ("repeat", name)
            mark = 101 if repeat else 100 + self.pictures
            if (fault, target) == ("noonlike", name):
                mark = 200
            picture.putpixel((0, 0), (mark, 10, blue))
        picture.save(self.out / f"{self.tag}-{name}.png")

    def colours(self, name, fault, target):
        # The Rock City view looks the same with either setting, and not like live Home's noon.
        same = (name == "rock-city") != ((fault, target) == ("wrong", name))
        blue = 20 if same or self.golden_light == "on" else 30
        red = 40 if name == "rock-city" and (fault, target) != ("noonlike", name) else 10
        return red, blue

    def shade(self, picture, name):
        """The golden light visits have no sun shadows to draw."""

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

    def fly_to_the_canal(self):
        self.arrive("KP_5", "canal yaw=0 pitch=30 x=185 y=165")
        self.inputs("sleep:2")

    def fly_to_the_house_street(self):
        self.arrive("KP_Multiply", "street_e x=138 y=-183")
        self.inputs("sleep:2")

    def views(self):
        dusk, night = self.ticks()
        self.open_the_bare_table()
        self.arrive("KP_Divide", "street_ne x=120 y=-223")
        self.inputs("sleep:2")
        self.shot("paving")
        self.inputs("at:1280:720 scroll:-14 sleep:1 drag:2:157:-331:1:0.2 at:1280:720 scroll:12 sleep:1")
        self.inputs("drag:3:0:-153:0.5:0.2 sleep:2")
        self.shot("weigh-house")
        for key, place, name in (
                ("semicolon", "building id=site-18-east-exchange tier=detail yaw=0 pitch=50 x=368 y=31", "roof"),
                ("apostrophe", "building id=garden-04-south-loggia tier=detail yaw=0 pitch=35 x=-90 y=314", "garden")):
            self.arrive(key, place)
            self.inputs("sleep:2")
            self.shot(name)
        self.fly_to_the_canal()
        self.shot("canal-edge")
        self.fly_to_the_house_street()
        self.shot("house-street")
        self.run_to_dusk()
        self.inputs("sleep:1")
        self.shot("house-street-dusk")
        self.fly_to_the_canal()
        self.shot("canal-edge-dusk")
        self.date_the_pictures(dusk)
        self.run_to_night()
        self.inputs("sleep:1")
        self.shot("canal-edge-night")
        self.fly_to_the_house_street()
        self.shot("house-street-night")
        self.date_the_pictures(night)

    def run_the_clock(self):
        self.inputs("key:0:0.1")
        self.wait("Home speed: 1x")

    def pause_the_clock(self):
        self.inputs("key:space:0.1")
        self.wait("Home speed: paused")

    def f3(self, view, tick):
        self.inputs("key:F3:0.2")
        self.wait(f"Home view: {view} at tick {tick} hash {HASH}")

    def run_to_dusk(self):
        self.run_the_clock()
        self.wait(f"Home 1860 hash {HASH}")
        self.inputs("sleep:2")
        self.pause_the_clock()

    def run_to_night(self):
        self.run_the_clock()
        self.inputs("sleep:6")
        self.pause_the_clock()

    def date_the_pictures(self, tick):
        self.f3("Rock City", tick)
        self.f3("live Home", tick)

    def ticks(self):
        dusk = int(self.mode.removeprefix("dusk-at-")) if self.mode.startswith("dusk-at-") else DUSK_TICK
        night = int(self.mode.removeprefix("night-at-")) if self.mode.startswith("night-at-") else NIGHT_TICK
        return dusk, night

    def hours(self):
        dusk, night = self.ticks()
        self.open_the_bare_table()
        self.inputs("sleep:2")
        self.shot("noon")
        self.run_to_dusk()
        self.inputs("sleep:1")
        self.shot("dusk")
        self.date_the_pictures(dusk)
        self.run_to_night()
        self.inputs("sleep:1")
        self.shot("night")
        self.f3("Rock City", night)
        self.inputs("sleep:8")
        self.shot("rock-city")
        self.f3("live Home", night)
        self.inputs("sleep:1")
        self.shot("night-again")


class FakeShadowsGame(FakeGame):
    """The visit that switches Sun shadows: its pictures show the row and the camera it has."""

    view = "opening"

    def colours(self, name, fault, target):
        draws_shadows = (self.sun_shadows == "On" and self.mode != "dead-row"
                         and (fault, target) != ("dead", name))
        red = 10 if self.view == "opening" else 60
        if (fault, target) == ("unlike", name):
            return red, 22
        # The fill light of On lightens the whole picture.
        return red, 30 if draws_shadows else 20

    def shade(self, picture, name):
        """On darkens a twentieth of the picture, unless the game casts no shadow there."""
        fault, _, target = self.mode.partition("-of-")
        casts_shadows = self.sun_shadows == "On" and self.mode != "dead-row"
        if casts_shadows and (fault, target) not in (("dead", name), ("unshaded", name)):
            picture.paste((0, 0, 0), (0, picture.height - picture.height // 20, *picture.size))

    def store(self, choice):
        settings = self.out / "data/aetherfall/settings.txt"
        settings.write_text(re.sub(r"(game\.gfx_sun_shadows =) \w+", rf"\1 {choice.lower()}",
                                   settings.read_text()))

    def shoot(self, name):
        self.inputs("at:0:0 sleep:4")
        self.shot(name)

    def click(self, place):
        self.inputs(f"at:{place} drag:1:0:0:0.1 sleep:0.5")

    def step_the_sun_shadows_row(self):
        self.inputs("key:Escape:0.1 sleep:0.5")
        self.click(PAUSE_SETTINGS)
        self.inputs("at:0:0 sleep:0.2")
        for _ in range(SETTINGS_TABS.index("Game")):
            self.inputs("key:Tab:0.1 sleep:0.2")
        # Down from the tab's first row to Sun shadows, then one step of its choice.
        self.inputs("key:Down:0.1 sleep:0.2")
        step = ROW_STEPS[next(self.steps)]
        self.inputs("sleep:0.2")
        row_place = SUN_SHADOWS_ROW.index(self.sun_shadows) + step
        self.stepped_to = SUN_SHADOWS_ROW[row_place % len(SUN_SHADOWS_ROW)]

    def switch_the_sun_shadows(self):
        self.step_the_sun_shadows_row()
        self.apply_the_sun_shadows()

    def apply_the_sun_shadows(self):
        self.inputs(APPLY_FROM_SUN_SHADOWS)
        self.sun_shadows = self.stepped_to
        self.store(self.sun_shadows)
        self.wait(f"Home sun shadows: {self.sun_shadows}")
        self.inputs("key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5")

    def return_to_the_opening_view(self):
        self.inputs("key:F9:0.2")
        self.wait("Battle shown after 812 ms")
        self.inputs("sleep:1 key:F9:0.2")
        self.wait("Home shown after 640 ms")
        self.inputs("sleep:2")
        if self.mode != "stuck-camera":
            self.view = "opening"

    def shadows(self):
        _, night = self.ticks()
        self.open_the_bare_table()
        self.shoot("opening-off")
        self.step_the_sun_shadows_row()
        self.shot("settings-row")
        self.apply_the_sun_shadows()
        self.shoot("opening-on")
        self.fly_to_the_house_street()
        self.view = "close"
        self.shoot("close-on")
        self.switch_the_sun_shadows()
        self.shoot("close-off")
        self.switch_the_sun_shadows()
        self.run_to_dusk()
        self.run_to_night()
        self.date_the_pictures(night)
        self.shoot("close-on-night")
        self.switch_the_sun_shadows()
        self.shoot("close-off-night")
        self.switch_the_sun_shadows()
        self.switch_the_sun_shadows()
        self.shoot("close-off-again-night")
        self.return_to_the_opening_view()
        self.shoot("opening-off-night")
        self.switch_the_sun_shadows()
        self.shoot("opening-on-night")
        self.switch_the_sun_shadows()
        self.shoot("opening-off-again-night")
        self.date_the_pictures(night + 4 if self.mode == "moved-clock" else night)
        if self.mode == "extra-switch":
            self.lines.append("Home sun shadows: On")
        if self.mode == "extra-recorded":
            self.lines.append("Home sun shadows: Recorded")
        if self.mode == "stored-on":
            self.store("On")


def fake_walk(args):
    traced = "-f" in args
    args = [argument for argument in args if argument != "-f"]
    tree = Path.cwd()
    tag = args[1]
    out = tree / "target/playtest" / f"walk-{tag}"
    run = tag.removeprefix("home-look-").removeprefix("speed-")
    target, _, case = os.environ["CASE"].partition(":")
    mode = case if target == run else "ok"
    with Path("calls").open("a") as calls:
        print(run + " traced" * traced, file=calls)

    assert args[:15] == [
        "-t", tag, "-c", str(tree), "-b", "target/playtest/aetherfall",
        "-S", "2560x1440", "-T", "600", "-r", "Home shown after", "-i", args[13], "--",
    ], args
    save = out / "scratch" / FIXTURE.name
    name, golden_light = run.rsplit("-", 1)
    assert save.read_bytes() == FIXTURE.read_bytes() and not save.samefile(FIXTURE)
    assert args[15:] == [
        "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash",
        "--no-sky-flashes", "--no-sound", "--still-people", "--home", "--continue", "--home-save", str(save),
    ], args[15:]
    settings = SETTINGS + (f"game.gfx_home_look = {golden_light}\ngame.gardens = off\n"
                           "game.gfx_sun_shadows = off\ngame.clouds = off\ngame.tooltips = off\ngame.next_step = off\n")
    assert (out / "data/aetherfall/settings.txt").read_text() == settings
    assert os.environ["ROADSIDE_WALK_OUT"] == ""
    if mode == "walker":
        sys.exit(7)

    player = FakeShadowsGame if name == "shadows" else FakeGame
    game = player(args[13], out, tag, mode, golden_light)
    getattr(game, name)()
    assert not list(game.steps)

    if mode != "no-shortcut":
        game.lines.insert(0, "Agent playtest quit shortcut: F12")
    if mode == "error":
        game.lines.append("ERROR render failure")
    if mode == "panic":
        game.lines.append("thread main panicked at the look")
    (out / "game.log").write_text("".join(f"INFO aetherfall: {line}\n" for line in game.lines))
    if not traced:
        return
    rows = 3 if mode == "short-trace" else 120
    (out / "frames.csv").write_text("tick,gpu_ms,elapsed_s\n" + "".join(
        f"{1800 + row},5.0,{row * 0.05}\n" for row in range(rows)))


def make_checkout(tree, walker_script):
    """A factory with `walker_script` as its walker and the saved Month under `tree`; returns the
    environment a look launcher needs."""
    walker = tree / "integrations/roadside/walk/walk.sh"
    for path in (walker, tree / FIXTURE):
        path.parent.mkdir(parents=True, exist_ok=True)
    walker.write_text(f"#!{sys.executable}\n" + walker_script)
    walker.chmod(0o700)
    (tree / FIXTURE).write_bytes((TOOLS.parent / FIXTURE).read_bytes())
    return dict(os.environ, DF_FACTORY=str(tree), PWQ_TREE=str(tree), PWQ_OUT=str(tree),
                PWQ_GPU_TARGET="90")


class HomeLookWalk(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tree = Path(tmp.name).resolve()
        self.env = make_checkout(self.tree, Path(__file__).read_text())

    def walk(self, case="ok"):
        return subprocess.run(["bash", TOOLS / "walk_home_look.sh"], cwd=self.tree,
                              env=dict(self.env, CASE=case), capture_output=True, text=True)

    def walk_the_shadows_alone(self, case, script=TOOLS / "walk_home_look.sh"):
        return subprocess.run(["bash", "-c", SHADOWS_ALONE, "shadows-alone", script],
                              cwd=self.tree, env=dict(self.env, CASE=case), capture_output=True,
                              text=True)

    def walk_pressing(self, choice, right_key, wrong_key):
        """A copy of the walk that presses `wrong_key` to step Sun shadows to `choice`."""
        folder = self.tree / f"wrong-way-to-{choice}"
        folder.mkdir()
        (folder / "walk_flags.sh").write_bytes((TOOLS / "walk_flags.sh").read_bytes())
        walk = (TOOLS / "walk_home_look.sh").read_text()
        line = f"{choice}) key={right_key} ;;"
        self.assertEqual(walk.count(line), 1, line)
        script = folder / "walk_home_look.sh"
        script.write_text(walk.replace(line, f"{choice}) key={wrong_key} ;;"))
        return script

    def calls(self):
        calls = self.tree / "calls"
        return calls.read_text().splitlines() if calls.exists() else []

    def test_shoots_the_views_and_the_hours_of_live_home_with_both_settings(self):
        result = self.walk()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls(), RUNS + [SHADOWS_RUN])
        for shot in SHADOW_SHOTS:
            tag = f"home-look-{SHADOWS_RUN}"
            picture = self.tree / f"target/playtest/walk-{tag}/{tag}-{shot}.png"
            self.assertTrue(picture.is_file(), picture)
        for on, off in (("opening-on", "opening-off"), ("close-on", "close-off"),
                        ("opening-on-night", "opening-off-night"),
                        ("close-on-night", "close-off-night"),
                        ("close-off-again-night", "close-off-night"),
                        ("opening-off-again-night", "opening-off-night")):
            self.assertIn(f"home-look shadows: {on} against {off} differs by", result.stdout)
        for setting in GOLDEN_LIGHT:
            for run, shots in (("views", VIEW_SHOTS), ("hours", HOUR_SHOTS)):
                tag = f"home-look-{run}-{setting}"
                for shot in shots:
                    picture = self.tree / f"target/playtest/walk-{tag}/{tag}-{shot}.png"
                    self.assertTrue(picture.is_file(), picture)
            self.assertIn(f"home-look {setting}: dusk at tick {DUSK_TICK}, night at tick "
                          f"{NIGHT_TICK}", result.stdout)
        self.assertEqual((self.tree / FIXTURE).read_bytes(), (TOOLS.parent / FIXTURE).read_bytes())

    def test_runs_only_grouped(self):
        del self.env["PWQ_GPU_TARGET"]

        result = self.walk()

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("run this walk grouped", result.stderr)
        self.assertEqual(self.calls(), [])

    def test_bad_evidence(self):
        for case, reason in (
                ("views-on:walker", "Dark Factory walk failed"),
                ("views-off:walker", "Dark Factory walk failed"),
                ("views-on:no-shortcut", "missing F12 quit contract"),
                ("hours-off:error", "unexpected ERROR"),
                ("views-off:panic", "unexpected panicked at"),
                ("views-on:missing-of-weigh-house", "Missing picture"),
                ("views-off:size-of-roof", "Wrong picture size"),
                ("views-on:missing-of-house-street-night", "Missing picture"),
                ("views-on:dusk-at-1860", "outside the fade of dusk"),
                ("views-off:night-at-1879", "outside the night"),
                ("views-off:wrong-of-canal-edge-dusk", "same with the setting on and off"),
                ("hours-on:noonlike-of-rock-city", "Rock City looks like live Home's noon"),
                ("views-on:blank-of-garden", "Blank or repeated picture"),
                ("views-off:repeat-of-canal-edge", "Blank or repeated picture"),
                ("hours-on:repeat-of-night", "Blank or repeated picture"),
                ("hours-off:missing-of-night-again", "Missing picture"),
                ("hours-on:dusk-at-1860", "outside the fade of dusk"),
                ("hours-off:dusk-at-1880", "outside the fade of dusk"),
                ("hours-on:night-at-1879", "outside the night"),
                ("hours-off:night-at-1920", "outside the night"),
                ("views-on:setting-ignored", "did not read the setting on"),
                ("hours-on:setting-ignored", "did not read the setting on"),
                ("views-off:wrong-of-paving", "same with the setting on and off"),
                ("hours-off:wrong-of-night-again", "same with the setting on and off"),
                ("hours-off:wrong-of-rock-city", "setting changes the hours picture rock-city")):
            with self.subTest(case=case):
                result = self.walk(case)

                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)

    def test_the_whole_walk_fails_on_bad_shadow_evidence(self):
        for case, reason in (("views-on:shadows-ignored", "did not read the sun shadows Off"),
                             ("shadows-off:dead-row", "row changes nothing in opening-on")):
            with self.subTest(case=case):
                result = self.walk(case)

                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)

    def test_the_shadows_alone_launch_one_game(self):
        result = self.walk_the_shadows_alone("ok")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls(), [SHADOWS_RUN])

    def test_a_walk_that_steps_the_row_the_wrong_way_fails(self):
        for choice, right_key, wrong_key in (("On", "Left", "Right"), ("Off", "Right", "Left")):
            with self.subTest(choice=choice):
                script = self.walk_pressing(choice, right_key, wrong_key)

                result = self.walk_the_shadows_alone("ok", script)

                self.assertNotEqual(result.returncode, 0)
                # The game logs where the key took the row, and the walk waits for another line.
                self.assertIn("Home sun shadows: Recorded", result.stderr)
                self.assertIn("Dark Factory walk failed", result.stderr)

    def test_bad_shadow_evidence(self):
        for case, reason in (
                ("shadows-off:walker", "Dark Factory walk failed"),
                ("shadows-off:missing-of-close-on", "Missing picture"),
                ("shadows-off:missing-of-settings-row", "Missing picture"),
                ("shadows-off:missing-of-opening-off-again-night", "Missing picture"),
                ("shadows-off:dead-of-close-on-night", "row changes nothing in close-on-night"),
                ("shadows-off:unshaded-of-opening-on", "draws no shadow in opening-on"),
                ("shadows-off:unshaded-of-close-on-night", "draws no shadow in close-on-night"),
                ("shadows-off:unlike-of-close-off-again-night",
                 "Off after On is not like Off before in close-off-again-night"),
                ("shadows-off:unlike-of-opening-off-again-night",
                 "Off after On is not like Off before in opening-off-again-night"),
                ("shadows-off:stuck-camera", "F9 left the camera at the House street"),
                ("shadows-off:stored-on", "did not store Sun shadows off"),
                ("shadows-off:extra-switch", "did not switch as asked"),
                ("shadows-off:extra-recorded", "did not switch as asked"),
                ("shadows-off:moved-clock", "clock did not stand still"),
                ("shadows-off:night-at-1879", "clock did not stand still")):
            with self.subTest(case=case):
                result = self.walk_the_shadows_alone(case)

                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)


if __name__ == "__main__":
    if Path(__file__).name == "walk.sh":
        fake_walk(sys.argv[1:])
    else:
        unittest.main()

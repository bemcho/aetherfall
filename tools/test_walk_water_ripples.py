"""Offline contract tests for the water ripple walk. Never start the game."""

import hashlib
import json
import os
import re
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
FIXTURE = Path("data/home/saves/board_day8.ron")
SHADERS = (Path("assets/shaders/city_flow.wesl"), Path("assets/shaders/city_flow_prepass.wesl"))
HASH = "fc46364c22de369c"
SETTINGS = ("display.mode = windowed\ndisplay.size = 1920x1080\ndisplay.vsync = on\ngame.gfx_aa = smaa\n"
            "game.gardens = off\ngame.clouds = off\ngame.tooltips = off\ngame.next_step = off\n")
FLAGS = ["--no-frame-rate", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people"]
# Inside the walk's water rectangle and outside it.
WATER_PIXELS = [(x, y) for x in range(640, 920, 4) for y in range(270, 590, 4)]
BANK_PIXEL = (100, 100)


class FakeGame:
    """Reads the walk's steps in order and writes what the game would have logged and drawn."""

    def __init__(self, steps, out, tag, case, golden_light):
        self.steps = iter(steps.split())
        self.out, self.tag = out, tag
        self.fault, _, self.target = case.partition("-of-")
        self.golden_light = golden_light
        self.lines = [f"Home golden light: {golden_light.title()}"] if golden_light else []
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
        from PIL import Image

        self.inputs(f"shot:{name}")
        self.pictures += 1
        hit = self.target == name
        if hit and self.fault == "missing":
            return
        gradient = Image.linear_gradient("L")
        picture = Image.merge("RGB", [band.resize((1920, 1080)) for band in
                                      (gradient.rotate(90), gradient, gradient)])
        if hit and self.fault == "blank":
            picture = Image.new("RGB", (1920, 1080), (10, 10, 20))
        if hit and self.fault == "size":
            picture = picture.resize((1280, 720))
        # Every picture differs from the others in the water, as moving water does.
        frozen = self.fault == "frozen" and name.startswith(self.target)
        water = 0 if frozen else self.pictures
        if picture.size == (1920, 1080) and not (hit and self.fault == "blank"):
            for pixel in WATER_PIXELS:
                picture.putpixel(pixel, (water, 0, 0))
            picture.putpixel(BANK_PIXEL, (self.pictures, 0, 0))
        path = self.out / f"{self.tag}-{name}.png"
        if hit and self.fault == "repeated":
            path.write_bytes((self.out / f"{self.tag}-{name.replace('lip', 'canal-far')}.png").read_bytes())
        else:
            picture.save(path)
        if hit and self.fault == "stale":
            os.utime(path, (0, 0))

    def both_views(self, shoot, name):
        shoot(name)
        self.show_view("Rock City")
        shoot(f"rock-{name}")
        self.show_view("live Home")

    def show_view(self, view):
        self.inputs("key:F3:0.2")
        self.wait(f"Home view: {view} at tick 1800 hash {HASH}")
        self.inputs("sleep:2")

    def in_motion(self, name):
        self.shot(f"{name}-1")
        self.inputs("sleep:0.5")
        self.shot(f"{name}-2")
        self.inputs("sleep:0.5")
        self.shot(f"{name}-3")

    def play(self):
        self.wait(f"Home view: live Home at tick 1800 hash {HASH}")
        self.wait("Home: new city ready")
        self.inputs("at:960:540 key:F1:0.2")
        self.wait("Home windows: Hidden")
        self.inputs("key:L:0.2")
        self.wait("City names: Hidden")
        self.inputs("sleep:2")
        self.both_views(self.shot, "canal-far")
        self.inputs("key:KP_5:0.2")
        self.wait("Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40")
        self.inputs("sleep:2")
        self.both_views(self.in_motion, "canal-near")
        self.inputs("at:960:540 scroll:-14 sleep:1 drag:2:-48:-152:1 at:960:540 scroll:10 sleep:2")
        self.both_views(self.shot, "lip")


def fake_walk(args):
    tree = Path.cwd()
    tag = args[1]
    out = tree / "target/playtest" / f"walk-{tag}"
    case = os.environ["CASE"]
    with Path("calls").open("a") as calls:
        print(tag, file=calls)

    assert args[:15] == [
        "-t", tag, "-c", str(tree), "-b", "target/playtest/aetherfall",
        "-S", "1920x1080", "-T", "600", "-r", "Home shown after", "-i", args[13], "--",
    ], args
    save = out / "scratch" / FIXTURE.name
    assert save.read_bytes() == FIXTURE.read_bytes() and not save.samefile(FIXTURE)
    assert args[15:] == [*FLAGS, "--home", "--continue", "--home-save", str(save)], args[15:]
    look = tag.rpartition("-look-")[2] if "-look-" in tag else ""
    settings = SETTINGS + (f"game.gfx_home_look = {look}\n" if look else "")
    assert (out / "data/aetherfall/settings.txt").read_text() == settings
    assert os.environ["ROADSIDE_WALK_OUT"] == ""
    if case == "walker":
        sys.exit(7)

    # A game that ignores the setting keeps the golden light off, the default.
    golden_light = "off" if case == "setting-ignored" else look
    game = FakeGame(args[13], out, tag, case, golden_light)
    game.play()
    assert not list(game.steps)

    for shader in SHADERS:
        if case == f"changed-{shader.stem}":
            (tree / shader).write_text("// edited\n")
    if case != "no-shortcut":
        game.lines.insert(0, "Agent playtest quit shortcut: F12")
    if case == "error":
        game.lines.append("ERROR render failure")
    if case == "panic":
        game.lines.append("thread main panicked at the water")
    (out / "game.log").write_text("".join(f"INFO aetherfall: {line}\n" for line in game.lines))


class WaterRippleWalk(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tree = tree = Path(tmp.name).resolve()
        walker = tree / "integrations/roadside/walk/walk.sh"
        shaders = [tree / shader for shader in SHADERS]
        for path in (walker, tree / FIXTURE, *shaders, tree / "crates/lib.rs"):
            path.parent.mkdir(parents=True, exist_ok=True)
        walker.write_text(f"#!{sys.executable}\n" + Path(__file__).read_text())
        walker.chmod(0o700)
        (tree / FIXTURE).write_bytes((TOOLS.parent / FIXTURE).read_bytes())
        for shader in SHADERS:
            (tree / shader).write_bytes((TOOLS.parent / shader).read_bytes())
        (tree / "crates/lib.rs").write_text("// no golden light\n")
        self.env = dict(os.environ, DF_FACTORY=str(tree), PWQ_TREE=str(tree), PWQ_OUT=str(tree),
                        PWQ_GPU_TARGET="90")
        self.env.pop("WATER_WALK_HOME_LOOK", None)

    def add_golden_light(self):
        (self.tree / "crates/look.rs").write_text('const KEY: &str = "gfx_home_look";\n')

    def walk(self, case="ok", **env):
        return subprocess.run(["bash", TOOLS / "walk_water_ripples.sh"], cwd=self.tree,
                              env=dict(self.env, CASE=case, **env), capture_output=True, text=True)

    def calls(self):
        calls = self.tree / "calls"
        return calls.read_text().splitlines() if calls.exists() else []

    def test_shoots_the_canal_and_the_lip_in_both_views_and_names_the_shaders(self):
        result = self.walk()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls(), ["water-ripples"])
        digests = {shader.name: hashlib.sha256((self.tree / shader).read_bytes()).hexdigest()
                   for shader in SHADERS}
        for name, digest in digests.items():
            self.assertIn(f"{name} sha256 {digest}", result.stdout)
        self.assertIn("no golden light", result.stdout)
        out = self.tree / "target/playtest/walk-water-ripples"
        self.assertEqual((out / "shader.sha256").read_text(),
                         "".join(f"{digest}  {name}\n" for name, digest in digests.items()))
        for view in ("", "rock-"):
            for shot in ("canal-far", "canal-near-1", "canal-near-2", "canal-near-3", "lip"):
                self.assertTrue((out / f"water-ripples-{view}{shot}.png").is_file(), view + shot)
        self.assertEqual((self.tree / FIXTURE).read_bytes(), (TOOLS.parent / FIXTURE).read_bytes())

    def test_stores_the_golden_light_setting_only_when_asked(self):
        self.add_golden_light()

        result = self.walk(WATER_WALK_HOME_LOOK="both")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls(), ["water-ripples-look-on", "water-ripples-look-off"])
        self.assertNotIn("no golden light", result.stdout)

    def test_fails_when_the_game_does_not_read_the_setting(self):
        self.add_golden_light()

        result = self.walk("setting-ignored", WATER_WALK_HOME_LOOK="both")

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("did not read the setting on", result.stderr)

    def test_refuses_to_switch_a_light_that_the_tree_does_not_have(self):
        result = self.walk(WATER_WALK_HOME_LOOK="both")

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("no game.gfx_home_look to switch", result.stderr)
        self.assertEqual(self.calls(), [])

    def test_refuses_an_unknown_request_for_the_setting(self):
        result = self.walk(WATER_WALK_HOME_LOOK="off")

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("is 'both' or unset", result.stderr)
        self.assertEqual(self.calls(), [])

    def test_verify_runs_the_walk_in_a_group_of_its_own_beside_other_walks(self):
        verify = json.loads((TOOLS.parent / "pwq.json").read_text())["phases"]["verify"]
        index = verify["run"].index('bash "$PWQ_TREE/tools/walk_water_ripples.sh"')
        self.assertIn([index, index], verify["walk_groups"])
        self.assertNotIn(index, verify["gpu_exclusive"])

    def test_runs_only_grouped(self):
        del self.env["PWQ_GPU_TARGET"]

        result = self.walk()

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("run this walk grouped", result.stderr)
        self.assertEqual(self.calls(), [])

    def test_bad_evidence(self):
        for case, reason in (
                ("walker", "Dark Factory walk failed"),
                ("no-shortcut", "missing F12 quit contract"),
                ("error", "unexpected ERROR"),
                ("panic", "unexpected panicked at"),
                ("missing-of-canal-far", "Missing picture"),
                ("missing-of-rock-lip", "Missing picture"),
                ("stale-of-lip", "Stale picture"),
                ("size-of-rock-canal-far", "Wrong picture size"),
                ("blank-of-lip", "Blank picture"),
                ("blank-of-rock-canal-near-2", "Blank picture"),
                ("repeated-of-lip", "repeated picture, lip is canal-far"),
                ("repeated-of-rock-lip", "repeated picture, rock-lip is rock-canal-far"),
                ("frozen-of-canal-near", "did not move between canal-near-1 and canal-near-2"),
                ("frozen-of-rock-canal-near", "did not move between rock-canal-near-1"),
                ("changed-city_flow", "a water shader changed during the walk"),
                ("changed-city_flow_prepass", "a water shader changed during the walk")):
            with self.subTest(case=case):
                result = self.walk(case)

                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)


if __name__ == "__main__":
    if Path(__file__).name == "walk.sh":
        fake_walk(sys.argv[1:])
    else:
        unittest.main()

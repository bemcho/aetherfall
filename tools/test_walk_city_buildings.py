"""Exercise the queued walk with a local fake walker only."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
STOPS = """comma south-works 298 39 180 35
period site-21-north-rotunda 80 -306 -20 32
slash north-works 292 -5 0 35
semicolon site-18-east-exchange 368 31 0 50
apostrophe garden-04-south-loggia -90 314 0 35
backslash rc-26-west-terrace-corner -92 -173 -90 60
grave rc-80-west-edge-lodge -431 -172 -90 30"""
CANAL = "Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40"
# What KP_0 makes of the water at the canal, which starts shown.
TOGGLES = ["Hidden", "Shown", "Hidden"]
# The game's graphics memory lines as walk 58 logged them, at quit also with the mark of an early
# reading. "memory" holds every allowed form; each other case holds one line that must stay an event.
SHOWN_MEMORY = ("Home: graphics memory moment=home-shown use_mib=1745 first_budget_mib=14706 "
                "card_mib=16311")
QUIT_MEMORY = SHOWN_MEMORY.replace("home-shown use_mib", "quit peak_mib")
EARLY = " reading=may-be-before-the-moment"
BAD_MEMORY = {
    "memory-trailing": SHOWN_MEMORY + " extra",
    "memory-early-quit": QUIT_MEMORY + EARLY,
    "memory-wrong-amount": SHOWN_MEMORY.replace("use_mib", "peak_mib"),
    "memory-no-number": SHOWN_MEMORY.replace("1745", "many"),
    "memory-other-moment": SHOWN_MEMORY.replace("home-shown", "gardens-fitted quality=off plants_mib=0"),
}
MEMORY_LINES = {"memory": [SHOWN_MEMORY, SHOWN_MEMORY + EARLY, QUIT_MEMORY],
                **{case: [line] for case, line in BAD_MEMORY.items()}}


def water_steps():
    """The canal stop and the water's switch, as the walk must spell them."""
    steps = ["key:KP_5:0.2", r"waitlog:(?:^|:\s)" + CANAL.replace(" ", r"\s") + "$:60", "sleep:2", "shot:canal"]
    for name in TOGGLES:
        steps += ["key:KP_0:0.2", rf"waitlog:(?:^|:\s)City\swater:\s{name}\sat\sframe\s[0-9]+$:15", "sleep:1"]
    return steps + ["shot:canal-hidden"]


def fake(args):
    from PIL import Image, ImageDraw

    def value(key):
        return args[args.index(key) + 1]

    case = os.environ["CASE"]
    tag = value("-t")
    out = Path("target/playtest") / ("walk-" + tag)
    save = Path(value("--home-save"))
    assert save == (out / "scratch/board_day8.ron").resolve()
    assert value("-S") == "1280x720" and value("-r") == "Home shown after"
    assert "--continue" in args and "--home" in args and "--reduce-motion" not in args
    assert "-f" not in args[:args.index("--")], "the walk traces no frames"
    assert (out / "data/aetherfall/settings.txt").read_text() == (
        "game.gfx_aa = smaa\ngame.gardens = off\ngame.clouds = off\ngame.tooltips = off\ngame.next_step = off\n")
    steps = value("-i").split()
    digest = "fc46364c22de369c"
    lines = ["Agent playtest quit shortcut: F12", f"Home 1800: loaded {save} hash {digest}",
             "Home shown after 432 ms", f"Home view: live Home at tick 1800 hash {digest}",
             "Home: new city ready", "Home windows: Hidden"]
    shots = ["opening"]
    for row in STOPS.splitlines():
        key, name, x, y, yaw, pitch = row.split()
        event = f"Home arrived building id={name} tier=detail yaw={yaw} pitch={pitch} x={x} y={y} distance=40"
        lines.append(event)
        shots.append(name)
        index = steps.index(f"key:{key}:0.2")
        wait = r"waitlog:(?:^|:\s)" + event.replace(" ", r"\s") + "$:60"
        assert steps[index + 1:index + 4] == [wait, "sleep:2", "shot:" + name]
    water = water_steps()
    start = steps.index("key:KP_5:0.2")
    assert steps[start:start + len(water)] == water, steps[start:]
    lines.append(CANAL)
    for index, name in enumerate(TOGGLES):
        if not (case == "no-mark" and name == "Shown"):
            lines.append(f"City water: {name} at frame {200 + 20 * index}")
    assert [s[5:] for s in steps if s.startswith("shot:")] == shots + ["canal", "canal-hidden"]
    if case == "load":
        lines[1] += " wrong"
    if case == "distance":
        lines[6] = lines[6].replace("distance=40", "distance=400")
    if case == "order":
        lines[11:13] = reversed(lines[11:13])
    if case == "extra":
        lines.append(lines[12])
    if case == "quit":
        lines.pop(0)
    if case == "tier":
        lines[12] = lines[12].replace("detail", "distance")
    if case == "fallback":
        lines.append("Home: city unavailable reason=missing")
    lines += MEMORY_LINES.get(case, [])
    (out / "game.log").write_text("\n".join(lines))
    for i, name in enumerate(shots + ["canal", "canal-hidden"]):
        image = Image.new("RGB", (1280, 720))
        if case != "blank" or i:
            ImageDraw.Draw(image).rectangle((0, 0, 500 if case == "repeat" else 500+i, 300), "red")
        if name == "canal-hidden" and case != "water-unchanged":
            # The flowing water gone from the lower picture: 600 x 100 px change colour.
            ImageDraw.Draw(image).rectangle((300, 500, 899, 599), "blue")
        if name == "canal-hidden" and case == "water-unchanged":
            image = Image.open(out / f"{tag}-canal.png").copy()
            ImageDraw.Draw(image).rectangle((0, 0, 9, 9), "white")
        path = out / f"{tag}-{name}.png"
        image.save(path)
        if case == "stale" and i == 2:
            os.utime(path, (1, 1))


class BuildingWalk(unittest.TestCase):
    def test_input_presets(self):
        source = (TOOLS.parent / "crates/aetherfall/src/home/input.rs").read_text()
        block = source.split("fn inspect_city_buildings(", 1)[1].split("\n}", 1)[0]
        self.assertIn("distance_m: 40.0", block)
        self.assertIn("building id={id} tier=detail yaw={yaw} pitch={pitch}", block)
        presets = re.sub(r"\s+", "", block)
        for row in STOPS.splitlines():
            key, name, x, y, yaw, pitch = row.split()
            code = {"apostrophe": "Quote", "grave": "Backquote"}.get(key, key.title())
            self.assertIn(f'KeyCode::{code},"{name}",[{x}.,{y}.],[{yaw}.,{pitch}.]', presets)

    def test_canal_preset_and_water_timing_key(self):
        source = (TOOLS.parent / "crates/aetherfall/src/home/input.rs").read_text()
        canal = re.sub(r"\s+", "", source.split("const CANAL_STOP", 1)[1].split("=", 1)[1].split(";", 1)[0])
        self.assertIn('(KeyCode::Numpad5,"canal",[185.,165.],[0.,30.])', canal)
        inspect = source.split("fn inspect_city_canal(", 1)[1].split("\n}", 1)[0]
        self.assertIn("CANAL_STOP", inspect)
        self.assertIn('format!("{id} yaw={yaw} pitch={pitch}")', inspect)
        water = (TOOLS.parent / "crates/aetherfall/src/home/art/water.rs").read_text()
        self.assertIn("const WATER_TIMING_KEY: KeyCode = KeyCode::Numpad0;", water)
        self.assertIn('info!("City water: {state} at frame {}", frame.0)', water)

    def test_isolated_group(self):
        verify = json.loads((TOOLS.parent / "pwq.json").read_text())["phases"]["verify"]
        self.assertIn("walk_home_new_city.sh", verify["run"][58])
        self.assertEqual(verify["run"][59], 'bash "$PWQ_TREE/tools/walk_city_buildings.sh"')
        self.assertEqual([g for g in verify["walk_groups"] if g[0] <= 59 <= g[1]], [[59, 59]])

    def test_fixture(self):
        with tempfile.TemporaryDirectory() as tmp:
            tree = Path(tmp).resolve()
            walker = tree / "integrations/roadside/walk/walk.sh"
            binary = tree / "target/playtest/aetherfall"
            fixture = Path("data/home/saves/board_day8.ron")
            for path in (walker, binary, tree / fixture):
                path.parent.mkdir(parents=True)
                path.touch(mode=0o700)
            walker.write_text(f"#!{sys.executable}\n" + Path(__file__).read_text())
            (tree / fixture).write_bytes((TOOLS.parent / fixture).read_bytes())
            for case in ("good", "load", "distance", "tier", "quit", "order", "extra", "fallback", "blank", "repeat",
                         "stale", "no-mark", "water-unchanged", *MEMORY_LINES, "drift"):
                if case == "drift":
                    (tree / fixture).write_text("wrong")
                env = dict(os.environ, PWQ_TREE=tmp, PWQ_OUT=tmp, PWQ_GPU_TARGET="90",
                           DF_FACTORY=tmp, CASE=case)
                result = subprocess.run(["bash", TOOLS / "walk_city_buildings.sh"], cwd=tree,
                                        env=env, text=True, capture_output=True)
                with self.subTest(case=case):
                    self.assertEqual(result.returncode == 0, case in ("good", "memory"), result.stderr)
                    if case in BAD_MEMORY:
                        self.assertIn("expected ordered live view", result.stderr)
                    if case == "good":
                        self.assertRegex(result.stdout, r"canal: hiding the water changed 60\d{3} pixels")
                    if case == "no-mark":
                        self.assertIn("Expected the water hidden, shown and hidden again", result.stderr)
                    if case == "water-unchanged":
                        self.assertIn("Hiding the water did not change the canal picture", result.stderr)


if __name__ == "__main__":
    if "-t" in sys.argv and "CASE" in os.environ:
        fake(sys.argv)
    else:
        unittest.main()

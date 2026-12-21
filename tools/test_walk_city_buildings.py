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
    steps = value("-i").split()
    digest = "43696610d6c33818"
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
    assert [s[5:] for s in steps if s.startswith("shot:")] == shots
    if case == "load":
        lines[1] += " wrong"
    if case == "distance":
        lines[6] = lines[6].replace("distance=40", "distance=400")
    if case == "order":
        lines[-2:] = reversed(lines[-2:])
    if case == "extra":
        lines.append(lines[-1])
    if case == "quit":
        lines.pop(0)
    if case == "tier":
        lines[-1] = lines[-1].replace("detail", "distance")
    if case == "fallback":
        lines.append("Home: city unavailable reason=missing")
    (out / "game.log").write_text("\n".join(lines))
    for i, name in enumerate(shots):
        image = Image.new("RGB", (1280, 720))
        if case != "blank" or i:
            ImageDraw.Draw(image).rectangle((0, 0, 500 if case == "repeat" else 500+i, 300), "red")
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
                         "stale", "drift"):
                if case == "drift":
                    (tree / fixture).write_text("wrong")
                env = dict(os.environ, PWQ_TREE=tmp, PWQ_OUT=tmp, PWQ_GPU_TARGET="90",
                           DF_FACTORY=tmp, CASE=case)
                result = subprocess.run(["bash", TOOLS / "walk_city_buildings.sh"], cwd=tree,
                                        env=env, text=True, capture_output=True)
                with self.subTest(case=case):
                    self.assertEqual(result.returncode == 0, case == "good", result.stderr)


if __name__ == "__main__":
    if "-t" in sys.argv and "CASE" in os.environ:
        fake(sys.argv)
    else:
        unittest.main()

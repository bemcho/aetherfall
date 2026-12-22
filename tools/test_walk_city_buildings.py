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
# The fake's frames: 20 a second. The water starts shown and is toggled from frame 200 on: a one second
# hidden gap, an 8 s shown stretch (warm-up, then shown 1), hidden 1, then 4 s windows, one 8 s hidden
# stretch (hidden 3, then hidden 4) in the middle, and a last hide that closes shown 6.
TOGGLES = [("Hidden", 200), ("Shown", 220), ("Hidden", 380), ("Shown", 460), ("Hidden", 540),
           ("Shown", 620), ("Hidden", 700), ("Shown", 860), ("Hidden", 940), ("Shown", 1020),
           ("Hidden", 1100), ("Shown", 1180), ("Hidden", 1260)]
# Seconds the walk waits after each toggle but the last, until the next one.
HOLDS = [1, 8, 4, 4, 4, 4, 8, 4, 4, 4, 4, 4]
LAST_FRAME = 1300
HEADING = "frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms,squads,tide_dm,seen"
WARM_UP = range(220, 300)
HIDDEN_3 = range(700, 780)
SHOWN_6 = range(1180, 1260)


def gpu_ms(case, frame):
    """The fake GPU time of a frame: 3.0 ms with the water hidden, 3.4 ms shown, per case."""
    if case == "no-gpu":
        return ""
    state, since = "Shown", 0
    for name, at in TOGGLES:
        if frame >= at:
            state, since = name, at
    if case == "short" and frame - since > 26:
        return ""
    # One slow shown window. The hidden spread decides whether its cost is reliable.
    if case in ("stable-limit", "stable-over", "unstable"):
        if frame in HIDDEN_3:
            return "3.051" if case == "unstable" else "3.050"
        if frame in SHOWN_6:
            return "4.010" if case == "stable-over" else "4.000"
    base = 0.002 * frame if case == "common-drift" else 0.0
    if state == "Hidden":
        return f"{base + 3.0 + (0.8 if case == 'noisy' and frame in HIDDEN_3 else 0.0):.3f}"
    if case == "warmup-outlier" and frame in WARM_UP:
        return "9.000"
    return f"{base + (4.2 if case == 'over-budget' else 3.4):.3f}"


def write_frames(path, case):
    rows = [f"{frame},{frame * 0.05:.3f},1800,,,{gpu_ms(case, frame)},,," for frame in range(LAST_FRAME)]
    if case == "no-frames":
        rows = [row for row in rows if int(row.split(",")[0]) not in range(460, 540)]
    if case in ("malformed", "non-finite"):
        invalid = "abc" if case == "malformed" else "NaN"
        rows[450] = f"450,{450 * 0.05:.3f},1800,,,{invalid},,,"
    if case == "unordered":
        rows[450], rows[451] = rows[451], rows[450]
    path.write_text("\n".join([HEADING] + rows) + "\n")


def water_steps():
    """The canal stop and the timed windows, as the walk must spell them."""
    steps = ["key:KP_5:0.2", r"waitlog:(?:^|:\s)" + CANAL.replace(" ", r"\s") + "$:60", "sleep:2", "shot:canal"]
    for (name, _), hold in zip(TOGGLES, HOLDS + [None]):
        steps += ["key:KP_0:0.2", rf"waitlog:(?:^|:\s)City\swater:\s{name}\sat\sframe\s[0-9]+$:15"]
        if hold:
            steps.append(f"sleep:{hold}")
    return steps + ["sleep:1", "shot:canal-hidden"]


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
    assert "-f" in args[:args.index("--")], "the walk records frames.csv"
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
    water = water_steps()
    start = steps.index("key:KP_5:0.2")
    assert steps[start:start + len(water)] == water, steps[start:]
    lines.append(CANAL)
    for name, frame in TOGGLES:
        if not (case == "no-mark" and name == "Shown" and frame == 860):
            lines.append(f"City water: {name} at frame {frame}")
    assert [s[5:] for s in steps if s.startswith("shot:")] == shots + ["canal", "canal-hidden"]
    write_frames(out / "frames.csv", case)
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
                         "stale", "over-budget", "noisy", "no-gpu", "short", "no-frames",
                         "malformed", "non-finite", "unordered",
                         "no-mark", "water-unchanged", "common-drift", "warmup-outlier",
                         "stable-limit", "stable-over", "unstable", "drift"):
                if case == "drift":
                    (tree / fixture).write_text("wrong")
                env = dict(os.environ, PWQ_TREE=tmp, PWQ_OUT=tmp, PWQ_GPU_TARGET="90",
                           DF_FACTORY=tmp, CASE=case)
                result = subprocess.run(["bash", TOOLS / "walk_city_buildings.sh"], cwd=tree,
                                        env=env, text=True, capture_output=True)
                with self.subTest(case=case):
                    passes = case in ("good", "common-drift", "warmup-outlier", "stable-limit")
                    self.assertEqual(result.returncode == 0, passes, result.stderr)
                    output = result.stdout + result.stderr
                    verdict = {"good": "PASS", "common-drift": "PASS", "warmup-outlier": "PASS",
                               "over-budget": "FAIL", "noisy": "HOLD", "no-gpu": "HOLD", "short": "HOLD",
                               "no-frames": "HOLD", "stable-limit": "PASS", "stable-over": "FAIL",
                               "unstable": "HOLD"}.get(case)
                    if verdict:
                        self.assertIn(f"Water budget {verdict}:", output)
                    if case in ("good", "warmup-outlier"):
                        self.assertRegex(output, r"water costs 0\.40 ms of the 1\.00 ms budget")
                        # Every case leaves its own report in the same playtest tree.
                        retained = re.search(r"^Retained building evidence at (.+)$", result.stdout, re.M)
                        self.assertIsNotNone(retained, result.stdout)
                        evidence = (Path(retained[1]) / "water-budget.txt").read_text()
                        warmup = "9.00" if case == "warmup-outlier" else "3.40"
                        self.assertIn(f"warm-up shown frames 220-299: 60 timed of 80, median {warmup} ms, discarded",
                                      evidence)
                        self.assertIn("shown 2 frames 460-539: 60 timed of 80, median 3.40 ms", evidence)
                        self.assertIn("hidden 3 frames 700-779", evidence)
                        self.assertIn("hidden 4 frames 780-859", evidence)
                        for pair in range(1, 7):
                            self.assertRegex(
                                evidence, rf"pair {pair}: shown 3\.40 ms - hidden 3\.00 ms = \+0\.40 ms")
                        self.assertIn("spread 0.00 ms", evidence)
                    if case == "common-drift":
                        # Both states drift 4 ms over the run; only each adjacent pair's own difference counts.
                        self.assertRegex(output, r"water costs 0\.\d\d ms of the 1\.00 ms budget")
                        self.assertNotIn("HOLD", output)
                    if case in ("stable-limit", "stable-over"):
                        peak = "1.00" if case == "stable-limit" else "1.01"
                        self.assertIn(f"maximum paired cost {peak} ms", output)
                        self.assertIn(f"water costs {peak} ms of the 1.00 ms budget", output)
                    if case in ("noisy", "unstable"):
                        self.assertIn("paired deltas spread", output)
                    if case == "no-frames":
                        self.assertIn("shown 2 has 0 timed frames", output)
                    if case in ("malformed", "non-finite", "unordered"):
                        self.assertIn("Malformed frames.csv", result.stderr)
                    if case == "no-mark":
                        self.assertIn("Expected thirteen alternating water toggles", result.stderr)
                    if case == "water-unchanged":
                        self.assertIn("Hiding the water did not change the canal picture", result.stderr)


if __name__ == "__main__":
    if "-t" in sys.argv and "CASE" in os.environ:
        fake(sys.argv)
    else:
        unittest.main()

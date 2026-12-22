"""Exercise the stone walk with a local fake walker and a fake nvidia-smi only."""
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent
DIGEST = "43696610d6c33818"
# The views in walking order: screenshot name and the arrival the walk waits for (None: no preset
# logs one). The street view at house level and the canal stop are also timed.
VIEWS = [
    ("opening", None),
    ("street-ne", ("key:KP_Divide:0.2", "Home arrived street_ne x=120 y=-223 distance=40")),
    ("weigh-house", None),
    ("street-e", ("key:KP_Multiply:0.2", "Home arrived street_e x=138 y=-183 distance=40")),
    ("roof", ("key:semicolon:0.2",
              "Home arrived building id=site-18-east-exchange tier=detail yaw=0 pitch=50 x=368 y=31 distance=40")),
    ("garden", ("key:apostrophe:0.2",
                "Home arrived building id=garden-04-south-loggia tier=detail yaw=0 pitch=35 x=-90 y=314 distance=40")),
    ("canal", ("key:KP_5:0.2", "Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40")),
]
TIMED = ("street-e", "canal")
# The timed switches from a standing camera, the stone off before the first: an 8 s on stretch
# (warm-up, then on 1), off 1, on 2, ... one 8 s off stretch (off 3, off 4) in the middle, and a
# last switch off that closes on 6.
TIMING = ["procedural", "classic"] * 6
HOLDS = [8, 4, 4, 4, 4, 8, 4, 4, 4, 4, 4]
HEADING = "frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms,squads,tide_dm,seen"
FPS = 20


def event_wait(event):
    return r"waitlog:(?:^|:\s)" + event.replace(" ", r"\s") + "$:60"


def stone_steps(key, detail):
    def wait(mark, timeout):
        return rf"waitlog:(?:^|:\s)City\sstone:\s{mark}\sat\sframe\s[0-9]+$:{timeout}"

    ready = [] if detail == "classic" else [wait("ready", 60)]
    return [f"key:{key}:0.2", wait(detail, 15)] + ready


def pair_steps(view):
    again = ["sleep:3", f"shot:{view}-off-again"] if view == VIEWS[0][0] else []
    return (["sleep:3", f"shot:{view}-off"] + stone_steps("KP_1", "procedural")
            + [f"shot:{view}-on"] + stone_steps("KP_1", "classic") + again)


def timing_steps():
    steps = []
    for detail, hold in zip(TIMING, HOLDS + [None]):
        steps += stone_steps("KP_1", detail)
        if hold:
            steps.append(f"sleep:{hold}")
    return steps


def contains(steps, part):
    return any(steps[i:i + len(part)] == part for i in range(len(steps)))


def marks(timed_views):
    """The stone switches of a view run as (detail, frame), and the frame after the last."""
    frame, out = 100, []
    for view, _ in VIEWS:
        out += [("procedural", frame), ("classic", frame + 100)]
        frame += 200
        if view in timed_views:
            for detail, hold in zip(TIMING, HOLDS + [1]):
                out.append((detail, frame))
                frame += hold * FPS
            frame += 100
    return out, frame


# The frames from a switch on to the game's ready line.
READY_AFTER = 10


def mark_lines(switched):
    lines = []
    for detail, frame in switched:
        lines.append(f"City stone: {detail} at frame {frame}")
        if detail != "classic":
            lines.append(f"City stone: ready at frame {frame + READY_AFTER}")
    return lines


def gpu_ms(case, frame, switched):
    """The fake GPU time of a frame: 4.0 ms off, 4.2 ms on, per case."""
    if case == "no-gpu":
        return ""
    detail, since = "classic", 0
    for name, at in switched:
        if frame >= at:
            detail, since = name, at
    if detail == "procedural":
        return "4.700" if case == "over-budget" else "4.200"
    # One slow off window: neither a stable baseline nor consistent pairs.
    return "4.600" if case == "noisy" and since == timing_frame(switched, 3) else "4.000"


def timing_frame(switched, index):
    """The frame of the given switch of the first timed block, which follows three views' pairs
    and the fourth's."""
    return switched[2 * 4 + index][1]


def picture(view, on, case, size):
    from PIL import Image, ImageDraw

    index = [name for name, _ in VIEWS].index(view)
    image = Image.new("RGB", size, (128, 120, 110))
    draw = ImageDraw.Draw(image)
    draw.rectangle((0, 0, 20 + index, 20), (200, 40, 40))
    if on:
        shade = (150, 141, 129) if case == "brightened" else (108, 102, 94)
        if case == "canal-brightened" and view == "canal":
            shade = (150, 141, 129)
        if case != "unchanged":
            draw.rectangle((100, 100, 599, 399), shade)
    return image


def fake(args):
    def value(key):
        return args[args.index(key) + 1]

    case = os.environ["CASE"]
    tag = value("-t")
    out = Path("target/playtest") / ("walk-" + tag)
    save = Path(value("--home-save"))
    assert save == (out / "scratch/board_day8.ron").resolve()
    assert value("-r") == "Home shown after"
    assert "--continue" in args and "--home" in args and "--agent-playtest" not in args
    assert "--reduce-motion" not in args and "--no-edge-pan" in args
    steps = value("-i").split()
    kind = "orbit" if "stone-orbit" in tag else "large" if "stone-large" in tag else "views"
    lines = ["Agent playtest quit shortcut: F12", f"Home 1800: loaded {save} hash {DIGEST}",
             "Home shown after 432 ms"]
    centre = "at:960:540" if kind == "large" else "at:640:360"
    prelude = [event_wait(f"Home view: live Home at tick 1800 hash {DIGEST}"),
               event_wait("Home: new city ready"), centre, "sleep:1", "key:F1:0.2",
               event_wait("Home windows: Hidden"), "key:L:0.2", event_wait("City names: Hidden")]
    assert steps[:len(prelude)] == prelude, steps[:len(prelude)]
    lines += [f"Home view: live Home at tick 1800 hash {DIGEST}", "Home: new city ready",
              "Home windows: Hidden", "City names: Hidden"]
    if kind == "large":
        assert value("-S") == "1920x1080"
        settings = (out / "data/aetherfall/settings.txt").read_text()
        assert "display.size = 1920x1080" in settings
        lines.append("Display: mode=windowed size=1920x1080 window=1920x1080")
    else:
        assert value("-S") == "1280x720"
    if case == "stone-broken" and kind == "views":
        lines.append("WARN City stone: the shader cannot be built, the city keeps its plain materials: x")
    if kind == "orbit":
        fake_orbit(args, steps, lines, out, tag, case)
    else:
        fake_views(args, steps, lines, out, tag, case, kind)
    (out / "game.log").write_text("\n".join(lines))


def fake_orbit(args, steps, lines, out, tag, case):
    assert "-V" in args[:args.index("--")], "the orbit is recorded"
    assert contains(steps, ["key:KP_Multiply:0.2"])
    for detail, key in (("procedural", "KP_1"), ("unfiltered", "KP_2")):
        assert contains(steps, stone_steps(key, detail) + ["at:20:360", "drag:3:1240:0:20"]), steps
    lines.append("Home arrived street_e x=138 y=-183 distance=40")
    lines += mark_lines([("procedural", 100), ("unfiltered", 700)])
    if case != "no-video":
        (out / f"{tag}.mp4").write_bytes(b"video")


def fake_views(args, steps, lines, out, tag, case, kind):
    assert "-V" not in args
    timed = TIMED if kind == "views" else ()
    assert ("-f" in args[:args.index("--")]) == (kind == "views")
    weigh = ["scroll:-11"]
    drag = ["at:960:540" if kind == "large" else "at:640:360", "drag:2:137:-282:0.5"]
    weigh += drag + drag + [drag[0], "scroll:9", drag[0], "drag:3:0:-153:0.5"]
    assert contains(steps, weigh), steps
    for view, arrival in VIEWS:
        if arrival:
            key, event = arrival
            assert contains(steps, [key, event_wait(event)]), (view, steps)
            lines.append(event)
        part = pair_steps(view) + (timing_steps() if view in timed else [])
        assert contains(steps, part), (view, steps)
    switched, last = marks(timed)
    written = mark_lines(switched)
    if case == "no-mark" and kind == "views":
        del written[12]
    lines += written
    if kind == "views":
        rows = [f"{frame},{frame / FPS:.3f},1800,,,{gpu_ms(case, frame, switched)},,,"
                for frame in range(last + 20)]
        (out / "frames.csv").write_text("\n".join([HEADING] + rows) + "\n")
    small = kind == "views" or case == "small-large"
    size = (1280, 720) if small else (1920, 1080)
    for view, _ in VIEWS:
        again = [(case == "left-on", "off-again")] if view == VIEWS[0][0] else []
        for on, state in [(False, "off"), (True, "on")] + again:
            picture(view, on, case, size).save(out / f"{tag}-{view}-{state}.png")


class StoneWalk(unittest.TestCase):
    def test_the_presets_and_the_stone_keys_are_the_games(self):
        source = (TOOLS.parent / "crates/aetherfall/src/home/input.rs").read_text()
        squeezed = re.sub(r"\s+", "", source)
        for preset in ('KeyCode::NumpadDivide){("street_ne",120.0,-223.0)',
                       'KeyCode::NumpadMultiply){("street_e",138.0,-183.0)',
                       'KeyCode::Semicolon,"site-18-east-exchange",[368.,31.],[0.,50.]',
                       'KeyCode::Quote,"garden-04-south-loggia",[-90.,314.],[0.,35.]',
                       '(KeyCode::Numpad5,"canal",[185.,165.],[0.,30.])'):
            self.assertIn(preset, squeezed)
        stone = (TOOLS.parent / "crates/aetherfall/src/home/art/stone.rs").read_text()
        self.assertIn("const STONE_KEY: KeyCode = KeyCode::Numpad1;", stone)
        self.assertIn("const UNFILTERED_KEY: KeyCode = KeyCode::Numpad2;", stone)
        self.assertIn('info!("City stone: {} at frame {}", next.name(), frame.0)', stone)

    def test_the_walk(self):
        with tempfile.TemporaryDirectory() as tmp:
            tree = Path(tmp).resolve()
            walker = tree / "integrations/roadside/walk/walk.sh"
            binary = tree / "target/playtest/aetherfall"
            smi = tree / "bin/nvidia-smi"
            fixture = Path("data/home/saves/board_day8.ron")
            for path in (walker, binary, smi, tree / fixture):
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch(mode=0o700)
            walker.write_text(f"#!{sys.executable}\n" + Path(__file__).read_text())
            smi.write_text("#!/bin/sh\necho 2048\n")
            (tree / fixture).write_bytes((TOOLS.parent / fixture).read_bytes())
            cases = {
                "good": None,
                "over-budget": "Stone budget FAIL:",
                "noisy": "Stone budget HOLD:",
                "no-gpu": "Stone budget HOLD:",
                "no-mark": "Expected the stone switches",
                "unchanged": "did not darken",
                "brightened": "did not darken",
                "canal-brightened": None,
                "left-on": "off again differs from the first off picture",
                "stone-broken": "unexpected City stone: the shader",
                "small-large": "Wrong picture size",
                "no-video": "Missing, stale or out-of-order evidence",
                "drift": "Unexpected board_day8 fixture",
            }
            for case, failure in cases.items():
                if case == "drift":
                    (tree / fixture).write_text("wrong")
                env = dict(os.environ, PWQ_TREE=str(tree), PWQ_OUT=str(tree), PWQ_GPU_TARGET="90",
                           DF_FACTORY=str(tree), CASE=case,
                           PATH=f"{smi.parent}{os.pathsep}{os.environ['PATH']}")
                result = subprocess.run(["bash", TOOLS / "walk_city_stone.sh"], cwd=tree,
                                        env=env, text=True, capture_output=True)
                with self.subTest(case=case):
                    output = result.stdout + result.stderr
                    self.assertEqual(result.returncode == 0, failure is None, output)
                    if failure:
                        self.assertIn(failure, output)
                    else:
                        self.check_the_report(result.stdout)
                    if case in ("unchanged", "brightened", "left-on"):
                        self.check_the_verdicts(result.stdout)

    def retained_report(self, stdout):
        retained = re.search(r"^Retained stone evidence at (.+)$", stdout, re.M)
        self.assertIsNotNone(retained, stdout)
        return (Path(retained[1]) / "stone-budget.txt").read_text()

    def check_the_verdicts(self, stdout):
        report = self.retained_report(stdout)
        for view in TIMED:
            self.assertIn(f"Stone budget PASS: at {view} the stone costs 0.20 ms of the 0.50 ms budget", report)

    def check_the_report(self, stdout):
        self.check_the_verdicts(stdout)
        report = self.retained_report(stdout)
        for view in TIMED:
            for pair in range(1, 7):
                self.assertIn(f"{view} pair {pair}: on 4.20 ms - off 4.00 ms = +0.20 ms", report)
        self.assertIn("GPU memory at opening: off 2048 MiB, on 2048 MiB", report)
        self.assertRegex(report, r"opening: mean colour off \(\d+, \d+, \d+\), on \(\d+, \d+, \d+\)")


if __name__ == "__main__":
    if "-t" in sys.argv and "CASE" in os.environ:
        fake(sys.argv)
    else:
        unittest.main()

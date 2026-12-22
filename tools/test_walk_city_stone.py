"""Exercise the stone walk with a local fake walker and a fake nvidia-smi only, and compare the
block grids of stone.rs with the joints the installed stone maps draw."""
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import unittest

from PIL import Image, ImageChops, ImageDraw, ImageFilter

TOOLS = Path(__file__).resolve().parent
STONE_SOURCE = TOOLS.parent / "crates/aetherfall/src/home/art/stone.rs"
BORDER_SOURCE = TOOLS.parent / "crates/aetherfall/src/home/art/stone/border.rs"
SETTING_SOURCE = TOOLS.parent / "crates/aetherfall/src/home/art/stone/setting.rs"
LOOK_SOURCE = TOOLS.parent / "crates/aetherfall/src/home/art/look.rs"
# What a settings file holds: the stored stone choice, and the large window.
HOME_LOOK_OFF = "game.gfx_home_look = off"
STORED_OFF = "game.gfx_city_stone = off"
LARGE_WINDOW = ["display.mode = windowed", "display.size = 1920x1080"]
WALK = TOOLS / "walk_city_stone.sh"
# A marked material, as border.rs and the walk each write it beside its module's file.
MARK = r'"([a-z-]+\.glb)",\s*"([^"]+ \| bank)"'
# The marked primitives of the detail tier in the made-up marked city: two of the island's, one of
# the slopes'.
MARKED_PRIMITIVES = 3
# The two modules that carry marks, with the materials they have without marks (R6).
UNMARKED_MODELS = {"island": ["Warm paving", "Sunwarmed rift"],
                   "street-slopes-and-retaining-edges": ["Warm paving"]}
# R4c's PNG colour maps: the block maps the installed release's KTX2 copies were made from.
STONE_MAPS = (Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share")
              / "aetherfall/release-2c4e6706-r4c/city/modules/maps")
# A pixel belongs to a joint when it is this much darker than its surroundings, and a line is a
# joint when most of its pixels do.
SURROUND_PX, JOINT_DARKNESS, JOINT_SHARE = 12, 20, 0.5
# How far a drawn joint may lie off the grid, in blocks: what city_stone.wesl softens (JOINT_SOFT).
JOINT_TOLERANCE = 0.02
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
# A city with marked materials is also pictured at a border: the garden stop again, then from
# further out.
BORDER_VIEWS = [("border-near", VIEWS[5][1]), ("border-far", None)]
# The timed switches from a standing camera, the stone off before the first: an 8 s strong stretch
# (warm-up, then strong 1), off 1, strong 2, ... one 8 s off stretch (off 3, off 4) in the middle,
# and a last switch off that closes on strong 6. Strong is reached through medium.
TIMING = ["strong", "off"] * 6
HOLDS = [8, 4, 4, 4, 4, 8, 4, 4, 4, 4, 4]
HEADING = "frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms,squads,tide_dm,seen"
FPS = 20
# The fake log's and clock samples' time of the trace's second zero, in 2001: the walk's own sampler
# adds lines of the present beside them, which fall in no window.
EPOCH = 1_000_000_000
GRAPHICS_MHZ, MEMORY_MHZ = 1980, 14001
# A case's clocks while the stone is strong: within 3 percent of off, or past it.
STRONG_CLOCKS = {
    "clocks-close": (1940, MEMORY_MHZ),
    "clocks-differ": (1900, MEMORY_MHZ),
    "memory-clock-differs": (GRAPHICS_MHZ, 13001),
}


def event_wait(event):
    return r"waitlog:(?:^|:\s)" + event.replace(" ", r"\s") + "$:60"


def stone_steps(key, state):
    def wait(mark, timeout):
        return rf"waitlog:(?:^|:\s)City\sstone:\s{mark}\sat\sframe\s[0-9]+$:{timeout}"

    ready = [] if state == "off" else [wait("ready", 60)]
    return [f"key:{key}:0.2", wait(state.replace(" ", r"\s"), 15)] + ready


def capture_steps(view):
    steps = ["sleep:3", f"shot:{view}-off"]
    for state in ("medium", "strong"):
        steps += stone_steps("KP_1", state) + [f"shot:{view}-{state}"]
    steps += stone_steps("KP_1", "off")
    if view == VIEWS[0][0]:
        steps += ["sleep:3", f"shot:{view}-off-again"]
    return steps


def timing_steps():
    steps = []
    for state, hold in zip(TIMING, HOLDS + [None]):
        if state == "strong":
            steps += stone_steps("KP_1", "medium")
        steps += stone_steps("KP_1", state)
        if hold:
            steps.append(f"sleep:{hold}")
    return steps


def default_steps():
    """The launch that stores nothing: what it shows, then off, then strong again."""
    steps = ["sleep:3", "shot:opening-first"] + stone_steps("KP_1", "off")
    steps += ["sleep:3", "shot:opening-off"]
    steps += stone_steps("KP_1", "medium") + stone_steps("KP_1", "strong")
    return steps + ["sleep:3", "shot:opening-strong"]


def contains(steps, part):
    return any(steps[i:i + len(part)] == part for i in range(len(steps)))


def views_of(marked):
    return VIEWS + (BORDER_VIEWS if marked else [])


def marks(timed_views, views):
    """The stone switches of a view run as (state, frame), and the frame after the last."""
    frame, out = 100, []
    for view, _ in views:
        out += [("medium", frame), ("strong", frame + 100), ("off", frame + 200)]
        frame += 300
        if view in timed_views:
            for state, hold in zip(TIMING, HOLDS + [1]):
                if state == "strong":
                    out.append(("medium", frame))
                    frame += 30
                out.append((state, frame))
                frame += hold * FPS
            frame += 100
    return out, frame


# The frames from a switch on to the game's ready line.
READY_AFTER = 10


def mark_lines(switched):
    def line(mark, frame):
        moment = datetime.fromtimestamp(EPOCH + frame / FPS, timezone.utc)
        return (f"{moment:%Y-%m-%dT%H:%M:%S.%fZ}  INFO aetherfall::home::art::water::stone: "
                f"City stone: {mark} at frame {frame}")

    lines = []
    for state, frame in switched:
        lines.append(line(state, frame))
        if state != "off":
            lines.append(line("ready", frame + READY_AFTER))
    return lines


def state_at(frame, switched):
    """The state the stone is in at a frame, and the frame of the switch to it."""
    state, since = "off", 0
    for name, at in switched:
        if frame >= at:
            state, since = name, at
    return state, since


def clock_lines(case, switched, frames):
    """A clock sample every half second of the trace. One case takes none in an off window."""
    lines = []
    for frame in range(0, frames, FPS // 2):
        state, since = state_at(frame, switched)
        if case == "clock-missing" and since == timing_frame(switched, 3):
            continue
        graphics, memory = GRAPHICS_MHZ, MEMORY_MHZ
        if state == "strong":
            graphics, memory = STRONG_CLOCKS.get(case, (graphics, memory))
        lines.append(f"{EPOCH + frame / FPS:.3f},2048, {graphics}, {memory}\n")
    return lines


def gpu_ms(case, frame, switched):
    """The fake GPU time of a frame: 4.0 ms off, 4.1 ms medium, 4.2 ms strong, per case."""
    if case == "no-gpu":
        return ""
    state, since = state_at(frame, switched)
    if state == "strong":
        return "4.700" if case == "over-budget" else "4.200"
    if state == "medium":
        return "4.100"
    # One slow off window: neither a stable baseline nor consistent pairs.
    return "4.600" if case == "noisy" and since == timing_frame(switched, 3) else "4.000"


def timing_frame(switched, index):
    """The frame of the given strong or off switch of the first timed block, which follows the three
    switches of each of four views. Every strong switch has a medium one before it."""
    return switched[3 * 4 + index + index // 2 + 1][1]


BASE = (128, 120, 110)
DARKER = (100, 94, 86)
LIGHTER = (156, 146, 134)


def patches(view, state, case):
    """The blocks a view shows in a state: a darker and a lighter patch of the same size, strong
    twice as wide as medium, so that the average brightness stays."""
    if state == "off" or case == "unchanged" or (case == "canal-flat" and view == "canal"):
        return []
    width = 400 if state == "strong" or case == "strong-not-more" else 200
    darker, lighter = DARKER, LIGHTER
    if case == "marked-flat-border" and view.startswith("border"):
        return []
    if case == "one-way" and view != "opening":
        lighter = BASE
    if case == "opening-moved" and view == "opening":
        lighter = DARKER
    return [((100, 100, 99 + width, 399), darker), ((600, 100, 599 + width, 399), lighter)]


def picture(view, state, case, size):
    index = [name for name, _ in views_of(True)].index(view)
    image = Image.new("RGB", size, BASE)
    draw = ImageDraw.Draw(image)
    draw.rectangle((0, 0, 20 + index, 20), (200, 40, 40))
    for box, shade in patches(view, state, case):
        draw.rectangle(box, shade)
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
    kind = next((kind for kind in ("orbit", "large", "default") if f"stone-{kind}" in tag), "views")
    is_large = kind in ("large", "default")
    lines = ["Agent playtest quit shortcut: F12", f"Home 1800: loaded {save} hash {DIGEST}",
             "Home shown after 432 ms"]
    centre = "at:960:540" if is_large else "at:640:360"
    prelude = [event_wait(f"Home view: live Home at tick 1800 hash {DIGEST}"),
               event_wait("Home: new city ready"), centre, "sleep:1", "key:F1:0.2",
               event_wait("Home windows: Hidden"), "key:L:0.2", event_wait("City names: Hidden")]
    if kind == "default":
        prelude.insert(0, "shot:opening-shown")
    assert steps[:len(prelude)] == prelude, steps[:len(prelude)]
    lines += [f"Home view: live Home at tick 1800 hash {DIGEST}", "Home: new city ready",
              "Home windows: Hidden", "City names: Hidden"]
    marked = Path(os.environ["AETHERFALL_CITY_DIR"]).name == "city-marked"
    lines += border_lines(marked, case)
    assert value("-S") == ("1920x1080" if is_large else "1280x720")
    if is_large:
        lines.append("Display: mode=windowed size=1920x1080 window=1920x1080")
    lines.append(stored_choice_line(out, kind, case))
    if case == "stone-broken" and kind == "views":
        lines.append("WARN City stone: the shader cannot be built, the city keeps its plain materials: x")
    if kind == "orbit":
        fake_orbit(args, steps, lines, out, tag, case)
    elif kind == "default":
        assert steps[len(prelude):] == default_steps(), steps
        fake_default(lines, out, tag, case)
    else:
        fake_views(args, steps, lines, out, tag, case, kind)
    (out / "game.log").write_text("\n".join(lines))


def stored_choice_line(out, kind, case):
    """Checks what the run stored, and what the game logs about the stored stone choice."""
    stored = (out / "data/aetherfall/settings.txt").read_text().splitlines()
    wanted = {"views": [STORED_OFF], "large": LARGE_WINDOW + [STORED_OFF], "orbit": [STORED_OFF],
              "default": LARGE_WINDOW}
    assert stored == [HOME_LOOK_OFF] + wanted[kind], (kind, stored)
    choice = "off" if STORED_OFF in stored else "strong"
    if case == "stored-ignored" and kind == "views":
        choice = "strong"
    if case == "default-choice-off" and kind == "default":
        choice = "off"
    return f"INFO aetherfall::home::art::water::stone::setting: City stone: stored choice {choice}"


def fake_default(lines, out, tag, case):
    switched = [("off", 100), ("medium", 200), ("strong", 300)]
    if case == "default-started-plain":
        switched = [("medium", 100), ("strong", 200), ("off", 300)]
    lines += mark_lines(switched)
    first = {"default-first-plain": "off", "default-first-medium": "medium"}.get(case, "strong")
    for shot, shown in (("first", first), ("off", "off"), ("strong", "strong")):
        picture("opening", shown, case, (1920, 1080)).save(out / f"{tag}-opening-{shot}.png")


def border_lines(marked, case):
    """What the game logs about borders. The count changes as the meshes arrive."""
    prefix = "aetherfall::home::art::water::stone::border: "

    def count(meshes):
        return f"INFO {prefix}City border: meshes with the border material={meshes}"

    if case == "unmarked-blend":
        return [count(3)]
    if not marked or case == "marked-hard":
        return []
    last = {"marked-partial": 2, "marked-over": 4}.get(case, MARKED_PRIMITIVES)
    lines = [count(1), count(last)]
    if case == "marked-warning":
        lines.append(f"WARN {prefix}City border: the city lists no bank-rock-colour map for x, "
                     "its seam stays hard")
    return lines


def fake_orbit(args, steps, lines, out, tag, case):
    assert "-V" in args[:args.index("--")], "the orbit is recorded"
    arrival = "Home arrived terrace_ne x=101 y=-210 distance=40"
    assert contains(steps, ["key:bracketleft:0.2", event_wait(arrival)]), steps
    # Tilted down, then turned to the free side of the stop before the sweeps.
    turned = ["at:640:360", "drag:3:0:-153:0.5", "at:640:360", "drag:3:-175:0:1"]
    sweep = ["at:1030:360", "drag:3:-785:0:13", "at:245:360", "drag:3:785:0:13"]
    for part in (turned + stone_steps("KP_1", "medium") + stone_steps("KP_1", "strong") + sweep,
                 stone_steps("KP_2", "strong unfiltered") + sweep):
        assert contains(steps, part), (part, steps)
    lines.append(arrival)
    lines += mark_lines([("medium", 100), ("strong", 200), ("strong unfiltered", 700)])
    if case != "no-video":
        (out / f"{tag}.mp4").write_bytes(b"video")


def fake_views(args, steps, lines, out, tag, case, kind):
    assert "-V" not in args
    timed = TIMED if kind == "views" else ()
    marked = Path(os.environ["AETHERFALL_CITY_DIR"]).name == "city-marked"
    views = views_of(marked)
    assert ("-f" in args[:args.index("--")]) == (kind == "views")
    weigh = ["scroll:-11"]
    drag = ["at:960:540" if kind == "large" else "at:640:360", "drag:2:137:-282:0.5"]
    weigh += drag + drag + [drag[0], "scroll:9", drag[0], "drag:3:0:-153:0.5"]
    assert contains(steps, weigh), steps
    if marked:
        # Out from the near picture without turning, to about 175 m.
        assert contains(steps, capture_steps("border-near") + [drag[0], "scroll:-7"]), steps
        assert contains(steps, ["scroll:-7", "sleep:3", "shot:border-far-off"]), steps
    else:
        assert "scroll:-7" not in steps and not any("border" in step for step in steps), steps
    for view, arrival in views:
        if arrival:
            key, event = arrival
            assert contains(steps, [key, event_wait(event)]), (view, steps)
            lines.append(event)
        part = capture_steps(view) + (timing_steps() if view in timed else [])
        assert contains(steps, part), (view, steps)
    switched, last = marks(timed, views)
    written = mark_lines(switched)
    if case == "no-mark" and kind == "views":
        del written[20]
    lines += written
    if kind == "views":
        rows = [f"{frame},{frame / FPS:.3f},1800,,,{gpu_ms(case, frame, switched)},,,"
                for frame in range(last + 20)]
        (out / "frames.csv").write_text("\n".join([HEADING] + rows) + "\n")
        with (out / "vram.csv").open("a") as samples:
            samples.writelines(clock_lines(case, switched, last + 20))
    small = kind == "views" or case == "small-large"
    size = (1280, 720) if small else (1920, 1080)
    for view, _ in views:
        shots = [(state, state) for state in ("off", "medium", "strong")]
        if view == VIEWS[0][0]:
            shots.append(("off-again", "strong" if case == "left-on" else "off"))
        if view == "opening" and case == f"faint-opening-{kind}":
            shots = [(shot, "off") for shot, _ in shots]
        for shot, shown in shots:
            picture(view, shown, case, size).save(out / f"{tag}-{view}-{shot}.png")


class StoneWalk(unittest.TestCase):
    def test_the_presets_and_the_stone_keys_are_the_games(self):
        source = (TOOLS.parent / "crates/aetherfall/src/home/input.rs").read_text()
        squeezed = re.sub(r"\s+", "", source)
        for preset in ('KeyCode::BracketLeft){("terrace_ne",101.0,-210.0)',
                       'KeyCode::NumpadDivide){("street_ne",120.0,-223.0)',
                       'KeyCode::NumpadMultiply){("street_e",138.0,-183.0)',
                       'KeyCode::Semicolon,"site-18-east-exchange",[368.,31.],[0.,50.]',
                       'KeyCode::Quote,"garden-04-south-loggia",[-90.,314.],[0.,35.]',
                       '(KeyCode::Numpad5,"canal",[185.,165.],[0.,30.])'):
            self.assertIn(preset, squeezed)
        stone = STONE_SOURCE.read_text()
        self.assertIn("const STONE_KEY: KeyCode = KeyCode::Numpad1;", stone)
        self.assertIn("const UNFILTERED_KEY: KeyCode = KeyCode::Numpad2;", stone)
        self.assertIn('info!("City stone: {state} at frame {}", frame.0)', stone)
        for name in ('"off"', '"medium"', '"strong"', 'format!("{} unfiltered", strength.name())'):
            self.assertIn(name, stone)
        setting = SETTING_SOURCE.read_text()
        key = re.search(r'const CITY_STONE_SETTING: &str = "(\w+)";', setting)[1]
        self.assertEqual(STORED_OFF, f"game.{key} = off")
        self.assertIn(f"stored_off='{STORED_OFF}'", WALK.read_text())
        look_key = re.search(r'const HOME_LOOK_SETTING: &str = "(\w+)";', LOOK_SOURCE.read_text())[1]
        self.assertEqual(HOME_LOOK_OFF, f"game.{look_key} = off")
        self.assertIn('info!("City stone: stored choice {}", choice.setting())', setting)

    def test_the_marks_and_the_blend_line_are_the_games(self):
        source = BORDER_SOURCE.read_text()
        games = set(re.findall(MARK, source))
        self.assertEqual(len(games), 3, games)
        self.assertEqual(set(re.findall(MARK, WALK.read_text())), games)
        self.assertIn('info!("City border: meshes with the border material={count}")', source)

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
            smi.write_text(f"#!/bin/sh\necho '2048, {GRAPHICS_MHZ}, {MEMORY_MHZ}'\n")
            (tree / fixture).write_bytes((TOOLS.parent / fixture).read_bytes())
            write_city(tree / "city-unmarked", UNMARKED_MODELS)
            # The game loads the detail tier only: the other tier's marks are not counted.
            write_city(tree / "city-marked", {
                part: materials + [f"{name} | bank" for name in materials]
                for part, materials in UNMARKED_MODELS.items()
            }, distance_copies=2)
            cases = {
                "good": None,
                "over-budget": "Stone budget FAIL:",
                "noisy": "Stone budget HOLD:",
                "no-gpu": "Stone budget HOLD:",
                "clocks-close": None,
                "clocks-differ": "pair 1 does not compare, strong at graphics 1900 MHz memory 14001 MHz, "
                                 "off at graphics 1980 MHz memory 14001 MHz",
                "memory-clock-differs": "strong at graphics 1980 MHz memory 13001 MHz, "
                                        "off at graphics 1980 MHz memory 14001 MHz",
                "clock-missing": "off at no clock sample",
                "no-mark": "Expected the stone switches",
                "unchanged": "did not change",
                "one-way": "did not go both ways",
                "strong-not-more": "strong changes no more than medium",
                "opening-moved": "the average brightness moved",
                # The 1280x720 opening only records its changed pixels; the large one has the limit.
                "faint-opening-views": None,
                "faint-opening-large": "large run: opening: the strong stone did not change",
                "canal-flat": None,
                "left-on": "off again differs from the first off picture",
                "stone-broken": "unexpected City stone: the shader",
                "small-large": "Wrong picture size",
                "no-video": "Missing, stale or out-of-order evidence",
                "marked": None,
                # A border is judged by eye: its pictures are only recorded.
                "marked-flat-border": None,
                "marked-hard": "expected 'meshes with the border material=3'",
                "marked-partial": "saw 'meshes with the border material=2'",
                "marked-over": "saw 'meshes with the border material=4'",
                "marked-warning": "unexpected City border: the city lists no bank-rock-colour map",
                "unmarked-blend": "unexpected City border: meshes with the border material=3",
                "no-models": "Cannot read the city's models",
                "stored-ignored": "expected 'City stone: stored choice off'",
                "default-choice-off": "expected 'City stone: stored choice strong'",
                "default-started-plain": "Expected the stone switches",
                "default-first-plain": "default run: opening: the first picture has no stone",
                "default-first-medium": "default run: opening: the first picture differs from the strong",
                "drift": "Unexpected board_day8 fixture",
            }
            for case, failure in cases.items():
                if case == "drift":
                    (tree / fixture).write_text("wrong")
                city = "city-marked" if case.startswith("marked") else "city-unmarked"
                if case == "no-models":
                    city = "city-absent"
                env = dict(os.environ, PWQ_TREE=str(tree), PWQ_OUT=str(tree), PWQ_GPU_TARGET="90",
                           DF_FACTORY=str(tree), CASE=case,
                           AETHERFALL_CITY_WALK_DIR=str(tree / city),
                           PATH=f"{smi.parent}{os.pathsep}{os.environ['PATH']}")
                result = subprocess.run(["bash", WALK], cwd=tree,
                                        env=env, text=True, capture_output=True)
                with self.subTest(case=case):
                    output = result.stdout + result.stderr
                    self.assertEqual(result.returncode == 0, failure is None, output)
                    if failure:
                        self.assertIn(failure, output)
                    else:
                        self.check_the_report(result.stdout)
                    if case in STRONG_CLOCKS or case == "clock-missing":
                        verdict = "PASS" if case == "clocks-close" else "HOLD"
                        self.assertIn(f"Stone budget {verdict}:", result.stdout)
                    if case == "marked":
                        self.check_the_border_pictures(result.stdout)
                    if case in ("unchanged", "one-way", "left-on"):
                        self.check_the_verdicts(result.stdout)
                    if case in ("over-budget", "unchanged"):
                        self.assertIn("Retained orbit evidence at", result.stdout, "a miss stopped the walk")
                    if case == "unchanged":
                        for miss in ("views run: street-ne", "views run: garden", "large run: opening"):
                            self.assertIn(f"{miss}: the strong stone did not change", result.stderr)

    def retained_report(self, stdout):
        retained = re.search(r"^Retained stone evidence at (.+)$", stdout, re.M)
        self.assertIsNotNone(retained, stdout)
        return (Path(retained[1]) / "stone-budget.txt").read_text()

    def check_the_border_pictures(self, stdout):
        report = self.retained_report(stdout)
        for view, _ in BORDER_VIEWS:
            self.assertIn(f"{view}: mean colour off", report)
            for state in ("off", "medium", "strong"):
                self.assertRegex(stdout, rf"{view} {state}: \S+-{view}-{state}\.png")

    def check_the_verdicts(self, stdout):
        report = self.retained_report(stdout)
        for view in TIMED:
            self.assertIn(f"Stone budget PASS: at {view} the strong stone costs 0.20 ms of the 0.50 ms budget", report)

    def check_the_report(self, stdout):
        self.check_the_verdicts(stdout)
        report = self.retained_report(stdout)
        for view in TIMED:
            for pair in range(1, 7):
                self.assertIn(f"{view} pair {pair}: strong 4.20 ms - off 4.00 ms = +0.20 ms", report)
            self.assertRegex(report, rf"{view} off 1 frames [^\n]*, median 4\.00 ms at "
                             rf"graphics {GRAPHICS_MHZ} MHz memory {MEMORY_MHZ} MHz")
        self.assertIn("GPU memory at opening: off 2048 MiB, strong 2048 MiB", report)
        colour = r"\(\d+, \d+, \d+\)"
        counts = r"\d+ pixels darker, \d+ lighter"
        self.assertRegex(report, f"opening: mean colour off {colour}; medium {colour}, {counts}; "
                         f"strong {colour}, {counts}")
        launch = re.search(r"^Retained default-launch evidence at (.+)$", stdout, re.M)
        self.assertIsNotNone(launch, stdout)
        self.assertRegex((Path(launch[1]) / "stone-views.txt").read_text(),
                         r"opening: the first picture differs from off in \d+ pixels, from strong in 0")


def write_city(city, models, distance_copies=1):
    """The marked modules of a city in both tiers: a glTF binary holding the materials' names and
    a primitive of each, in the distance tier `distance_copies` of each."""
    for tier, copies in (("detail", 1), ("distance", distance_copies)):
        folder = city / "modules" / tier
        folder.mkdir(parents=True)
        for part, names in models.items():
            primitives = [{"material": index} for index in range(len(names))] * copies
            chunk = json.dumps({"materials": [{"name": name} for name in names],
                                "meshes": [{"primitives": primitives}]}).encode()
            chunk += b" " * (-len(chunk) % 4)
            header = struct.pack("<4sII", b"glTF", 2, 20 + len(chunk))
            (folder / f"{part}.glb").write_bytes(header + struct.pack("<I4s", len(chunk), b"JSON") + chunk)


def block_grids():
    """The (family, columns, rows) of every block map in stone.rs."""
    table = re.search(r"const STONE_FAMILIES\b.*?= \[(.*?)\];", STONE_SOURCE.read_text(), re.S)[1]
    return [(family, int(columns), int(rows))
            for family, columns, rows in re.findall(r'\("([a-z-]+)", blocks\((\d+), (\d+)\)\)', table)]


def joint_mask(colour_map):
    grey = colour_map.convert("L")
    darker = ImageChops.subtract(grey.filter(ImageFilter.BoxBlur(SURROUND_PX)), grey)
    return darker.point(lambda v: 255 if v > JOINT_DARKNESS else 0)


def line_shares(mask, size):
    """The share of joint pixels in each row, for size (1, height), or column, for (width, 1)."""
    return [value / 255 for value in mask.resize(size, Image.Resampling.BOX).tobytes()]


def joints(shares, blocks):
    """The middles of the joint lines, in blocks from the edge of the repeating map."""
    length = len(shares)
    clear = next(index for index, share in enumerate(shares) if share <= JOINT_SHARE)
    middles, run = [], []
    for index in range(clear, clear + length + 1):
        if shares[index % length] > JOINT_SHARE:
            run.append(index)
        elif run:
            middles.append((run[0] + run[-1] + 1) / 2)
            run = []
    # A joint on the seam of the repeat counts as the one at the start of the map.
    return sorted((middle / length * blocks + 0.25) % blocks - 0.25 for middle in middles)


def head_joints(mask, courses, columns, parity):
    """The head joints of every second course from `parity`, taken together, so that a stain in one
    course is no joint. `courses` are the course joints in rows, from the top of the map."""
    width, height = mask.size
    rows = len(courses)
    edges = courses + [courses[0] + rows]
    shares = []
    for row in range(parity, rows, 2):
        top, bottom = (edge * height / rows for edge in edges[row:row + 2])
        # A tenth of the course is left out at each end, so that no course joint counts.
        inset = (bottom - top) / 10
        course = mask.crop((0, round(top + inset), width, round(bottom - inset)))
        shares.append(line_shares(course, (width, 1)))
    return joints([sum(column) / len(column) for column in zip(*shares)], columns)


class StoneMaps(unittest.TestCase):
    def assert_joints_at(self, found, wanted):
        self.assertEqual(len(found), len(wanted), found)
        for joint, place in zip(found, wanted):
            self.assertAlmostEqual(joint, place, delta=JOINT_TOLERANCE, msg=found)

    def test_the_maps_draw_the_blocks_the_game_counts(self):
        if not STONE_MAPS.is_dir():
            self.skipTest(f"Joints not measured: the PNG stone maps are not installed at {STONE_MAPS}")
        grids = block_grids()
        self.assertEqual(len(grids), 5, grids)
        for family, columns, rows in grids:
            with self.subTest(family=family), Image.open(STONE_MAPS / f"{family}-colour.png") as image:
                mask = joint_mask(image)
                courses = joints(line_shares(mask, (1, mask.height)), rows)
                self.assert_joints_at(courses, range(rows))
                # The top course starts at a block's edge, the next one half a block along.
                for parity, shift in enumerate((0.0, 0.5)):
                    self.assert_joints_at(head_joints(mask, courses, columns, parity),
                                          [column + shift for column in range(columns)])


if __name__ == "__main__":
    if "-t" in sys.argv and "CASE" in os.environ:
        fake(sys.argv)
    else:
        unittest.main()

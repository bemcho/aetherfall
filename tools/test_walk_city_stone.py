"""Exercise the stone walk with a local fake walker only, count the marks of made-up and installed
cities, and compare the block grids of stone.rs with the joints the installed stone maps draw."""
import ast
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
SMAA = "game.gfx_aa = smaa"
STORED_OFF = "game.gfx_city_stone = off"
LARGE_WINDOW = ["display.mode = windowed", "display.size = 1920x1080"]
WALK = TOOLS / "walk_city_stone.sh"
ISLAND, SLOPES, SEAMS = "island", "street-slopes-and-retaining-edges", "island-seams"
# The marked primitives of the detail tier in the made-up marked cities. The first is marked as R7:
# two of the island's, one of the slopes'. The second wears each of the 16 marks once.
MARKED_PRIMITIVES = {"city-marked": 3, "city-seams": 16}
# The marked primitives of the installed releases: r18 is the first with the seams part.
SEALED_PRIMITIVES = {"release-2c4e6706-r16": 153, "release-2c4e6706-r17": 153,
                     "release-2c4e6706-r18": 282, "release-2c4e6706-r19": 286,
                     "release-2c4e6706-r20": 312, "release-2c4e6706-r21": 312,
                     "release-2c4e6706-r22": 313,
                     "release-2c4e6706-r23": 313,
                     "release-2c4e6706-r24": 313,
                     "release-2c4e6706-r25": 313,
                     "release-2c4e6706-r26": 313,
                     "release-2c4e6706-r27": 313,
                     "release-2c4e6706-r28": 313}
# The two modules that carry marks, with the materials they have without marks (R6).
UNMARKED_MODELS = {ISLAND: ["Warm paving", "Sunwarmed rift"], SLOPES: ["Warm paving"]}
RELEASES = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share") / "aetherfall"
# R4c's PNG colour maps: the block maps the installed release's KTX2 copies were made from.
STONE_MAPS = RELEASES / "release-2c4e6706-r4c/city/modules/maps"
# A pixel belongs to a joint when it is this much darker than its surroundings, and a line is a
# joint when most of its pixels do.
SURROUND_PX, JOINT_DARKNESS, JOINT_SHARE = 12, 20, 0.5
# How far a drawn joint may lie off the grid, in blocks: what city_stone.wesl softens (JOINT_SOFT).
JOINT_TOLERANCE = 0.02
DIGEST = "fc46364c22de369c"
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
# The views in walking order: screenshot name and the arrival the walk waits for (None: no preset
# logs one).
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
# A city with marked materials is also pictured at a border: the garden stop again, then from
# further out.
BORDER_VIEWS = [("border-near", VIEWS[5][1]), ("border-far", None)]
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


def marks(views):
    """The stone switches of a view run as (state, frame)."""
    states = ["medium", "strong", "off"] * len(views)
    return [(state, 100 + 100 * index) for index, state in enumerate(states)]


# The frames from a switch on to the game's ready line.
READY_AFTER = 10


def mark_lines(switched):
    def line(mark, frame):
        return f"INFO aetherfall::home::art::water::stone: City stone: {mark} at frame {frame}"

    lines = []
    for state, frame in switched:
        lines.append(line(state, frame))
        if state != "off":
            lines.append(line("ready", frame + READY_AFTER))
    return lines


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
    lines += border_lines(marked_primitives_of_the_city(), case)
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
    lines += MEMORY_LINES.get(case, [])
    (out / "game.log").write_text("\n".join(lines))


def stored_choice_line(out, kind, case):
    """Checks what the run stored, and what the game logs about the stored stone choice."""
    stored = (out / "data/aetherfall/settings.txt").read_text().splitlines()
    wanted = {"views": [STORED_OFF], "large": LARGE_WINDOW + [STORED_OFF], "orbit": [STORED_OFF],
              "default": LARGE_WINDOW}
    assert stored == [HOME_LOOK_OFF, SMAA, "game.gardens = off"] + wanted[kind] + ["game.clouds = off", "game.tooltips = off", "game.next_step = off"], (kind, stored)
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


def marked_primitives_of_the_city():
    return MARKED_PRIMITIVES.get(Path(os.environ["AETHERFALL_CITY_DIR"]).name, 0)


def border_lines(marked, case):
    """What the game logs about borders. The count changes as the meshes arrive."""
    prefix = "aetherfall::home::art::water::stone::border: "

    def count(meshes):
        return f"INFO {prefix}City border: meshes with the border material={meshes}"

    if case == "unmarked-blend":
        return [count(3)]
    if not marked or case == "marked-hard":
        return []
    last = {"marked-partial": 2, "marked-over": 4, "seams-hard": 6}.get(case, marked)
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
    turned = ["at:640:360", "drag:3:0:-153:0.5:0.2", "at:640:360", "drag:3:-175:0:1:0.2"]
    sweep = ["at:1030:360", "drag:3:-785:0:13", "at:245:360", "drag:3:785:0:13"]
    for part in (turned + stone_steps("KP_1", "medium") + stone_steps("KP_1", "strong") + sweep,
                 stone_steps("KP_2", "strong unfiltered") + sweep):
        assert contains(steps, part), (part, steps)
    lines.append(arrival)
    lines += mark_lines([("medium", 100), ("strong", 200), ("strong unfiltered", 700)])
    if case != "no-video":
        (out / f"{tag}.mp4").write_bytes(b"video")


def fake_views(args, steps, lines, out, tag, case, kind):
    assert "-V" not in args and "-f" not in args[:args.index("--")]
    marked = marked_primitives_of_the_city() > 0
    views = views_of(marked)
    weigh = ["scroll:-11"]
    drag = ["at:960:540" if kind == "large" else "at:640:360", "drag:2:137:-282:0.5:0.2"]
    weigh += drag + drag + [drag[0], "scroll:9", drag[0], "drag:3:0:-153:0.5:0.2"]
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
        assert contains(steps, capture_steps(view)), (view, steps)
    written = mark_lines(marks(views))
    if case == "no-mark" and kind == "views":
        del written[20]
    lines += written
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
        self.assertEqual(sorted(walk_marks()), sorted(game_marks(source)))
        self.assertIn('info!("City border: meshes with the border material={count}")', source)

    def test_the_walk(self):
        with tempfile.TemporaryDirectory() as tmp:
            tree = Path(tmp).resolve()
            walker = tree / "integrations/roadside/walk/walk.sh"
            binary = tree / "target/playtest/aetherfall"
            fixture = Path("data/home/saves/board_day8.ron")
            for path in (walker, binary, tree / fixture):
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch(mode=0o700)
            walker.write_text(f"#!{sys.executable}\n" + Path(__file__).read_text())
            (tree / fixture).write_bytes((TOOLS.parent / fixture).read_bytes())
            write_city(tree / "city-unmarked", UNMARKED_MODELS)
            # The game loads the detail tier only: the other tier's marks are not counted.
            write_city(tree / "city-marked", {
                part: materials + [f"{name} | bank" for name in materials]
                for part, materials in UNMARKED_MODELS.items()
            }, distance_copies=2)
            write_city(tree / "city-seams", models_of(walk_marks()), distance_copies=2)
            cases = {
                "good": None,
                "memory": None,
                **dict.fromkeys(BAD_MEMORY, "expected ordered live view and arrivals"),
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
                "seams": None,
                # Only the six marks outside the seams part are drawn.
                "seams-hard": "expected 'meshes with the border material=16', one for each marked "
                              "primitive, saw 'meshes with the border material=6'",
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
                city = {"marked": "city-marked", "seams": "city-seams"}.get(
                    case.split("-")[0], "city-unmarked")
                if case == "no-models":
                    city = "city-absent"
                env = dict(os.environ, PWQ_TREE=str(tree), PWQ_OUT=str(tree), PWQ_GPU_TARGET="90",
                           DF_FACTORY=str(tree), CASE=case,
                           AETHERFALL_CITY_WALK_DIR=str(tree / city))
                result = subprocess.run(["bash", WALK], cwd=tree,
                                        env=env, text=True, capture_output=True)
                with self.subTest(case=case):
                    output = result.stdout + result.stderr
                    self.assertEqual(result.returncode == 0, failure is None, output)
                    if failure:
                        self.assertIn(failure, output)
                    else:
                        self.check_the_report(result.stdout)
                    if case in ("marked", "seams"):
                        self.check_the_border_pictures(result.stdout)
                    if case == "unchanged":
                        self.assertIn("Retained orbit evidence at", result.stdout, "a miss stopped the walk")
                    if case == "unchanged":
                        for miss in ("views run: street-ne", "views run: garden", "large run: opening"):
                            self.assertIn(f"{miss}: the strong stone did not change", result.stderr)

    def retained_report(self, stdout):
        retained = re.search(r"^Retained stone evidence at (.+)$", stdout, re.M)
        self.assertIsNotNone(retained, stdout)
        return (Path(retained[1]) / "stone-views.txt").read_text()

    def check_the_border_pictures(self, stdout):
        report = self.retained_report(stdout)
        for view, _ in BORDER_VIEWS:
            self.assertIn(f"{view}: mean colour off", report)
            for state in ("off", "medium", "strong"):
                self.assertRegex(stdout, rf"{view} {state}: \S+-{view}-{state}\.png")

    def check_the_report(self, stdout):
        """The walk's four picture runs, and what it found in the views."""
        runs = re.findall(r"^Retained ([a-z -]+) evidence at ", stdout, re.M)
        self.assertEqual(runs, ["stone", "large-window", "orbit", "default-launch"])
        report = self.retained_report(stdout)
        colour = r"\(\d+, \d+, \d+\)"
        counts = r"\d+ pixels darker, \d+ lighter"
        self.assertRegex(report, f"opening: mean colour off {colour}; medium {colour}, {counts}; "
                         f"strong {colour}, {counts}")
        launch = re.search(r"^Retained default-launch evidence at (.+)$", stdout, re.M)
        self.assertIsNotNone(launch, stdout)
        self.assertRegex((Path(launch[1]) / "stone-views.txt").read_text(),
                         r"opening: the first picture differs from off in \d+ pixels, from strong in 0")


def game_marks(source):
    """The (file, material) pairs of border.rs, as many as its table says it has."""
    seams = re.search(r'const SEAMS_PART: &str = "([^"]+)";', source)[1]
    count, table = re.search(r"const MARKS: \[[^;]+; (\d+)\] = \[(.*?)\n\];", source, re.S).groups()
    pairs = [(seams if file == "SEAMS_PART" else file.strip('"'), material) for file, material
             in re.findall(r'\(\s*(SEAMS_PART|"[^"]+"),\s*"([^"]+)",\s*Side::', table)]
    assert len(pairs) == int(count), pairs
    return pairs


def walk_marks():
    """The (file, material) pairs the walk counts."""
    table = re.search(r"^MARKS = (\{.*?^\})", WALK.read_text(), re.S | re.M)[1]
    return [(file, material) for file, materials in ast.literal_eval(table).items()
            for material in materials]


def models_of(pairs):
    """The modules of a city that wears each (file, material) of `pairs` once, with the two that
    every city has."""
    models = {ISLAND: [], SLOPES: []}
    for file, material in pairs:
        models.setdefault(file.removesuffix(".glb"), []).append(material)
    return models


def glb(chunk, magic=b"glTF", version=2, kind=b"JSON", length=None):
    """A glTF binary of one chunk. `length` is what its header says, if not the truth."""
    chunk += b" " * (-len(chunk) % 4)
    header = struct.pack("<4sII", magic, version, 20 + len(chunk) if length is None else length)
    return header + struct.pack("<I4s", len(chunk), kind) + chunk


def model(names, primitives):
    return json.dumps({"materials": [{"name": name} for name in names],
                       "meshes": [{"primitives": primitives}]}).encode()


def write_city(city, models, distance_copies=1):
    """The marked modules of a city in both tiers, and its register. A module is a glTF binary with
    the materials' names and a primitive of each, in the distance tier `distance_copies` of each."""
    for tier, copies in (("detail", 1), ("distance", distance_copies)):
        folder = city / "modules" / tier
        folder.mkdir(parents=True)
        for part, names in models.items():
            primitives = [{"material": index} for index in range(len(names))] * copies
            (folder / f"{part}.glb").write_bytes(glb(model(names, primitives)))
    write_register(city, models)


def write_register(city, parts, release="release-made-up"):
    register = city / release / "parts.json"
    register.parent.mkdir(exist_ok=True)
    register.write_text(json.dumps({"parts": [
        {"id": part, "detail": {"file": f"../modules/detail/{part}.glb"}} for part in parts]}))


class MarkedPrimitives(unittest.TestCase):
    """What the walk counts in a city's files, without a walk."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name).resolve()

    def city(self, name, models=None):
        city = self.folder / name
        write_city(city, models_of(walk_marks()) if models is None else models)
        return city

    def count(self, city):
        return subprocess.run(["bash", "-c", '. "$1"; marked_primitives', "count", WALK], text=True,
                              env=dict(os.environ, AETHERFALL_CITY_WALK_DIR=str(city)),
                              capture_output=True)

    def assert_counts(self, city, wanted):
        result = self.count(city)
        self.assertEqual((result.returncode, result.stdout), (0, f"{wanted}\n"), result.stderr)

    def assert_refused(self, city, reason):
        result = self.count(city)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertEqual(result.stdout, "")
        self.assertIn(f"Cannot read the city's models at {city}: ", result.stderr)
        self.assertIn(reason, result.stderr)
        self.assertNotIn("Traceback", result.stderr)

    def test_each_mark_counts_in_its_own_file_and_nowhere_else(self):
        pairs = game_marks(BORDER_SOURCE.read_text())
        self.assert_counts(self.city("all"), len(pairs))
        for number, (file, material) in enumerate(pairs):
            with self.subTest(file=file, material=material):
                self.assert_counts(self.city(f"one-{number}", models_of([(file, material)] * 2)), 2)
                strangers = [(other, material) for other in (f"{ISLAND}.glb", f"{SLOPES}.glb", f"{SEAMS}.glb")
                             if (other, material) not in pairs]
                self.assert_counts(self.city(f"elsewhere-{number}", models_of(strangers)), 0)

    def test_only_the_exact_name_counts(self):
        near = ["Rock floor | to rift.001", "rock floor | to rift", "Rock floor | to rift ",
                "Rock floor", "Rock floor | to flags"]
        self.assert_counts(self.city("near", {**UNMARKED_MODELS, SEAMS: near}), 0)

    def test_only_the_bank_with_a_measured_floor_edge_counts_on_the_slopes(self):
        banks = ["Sunwarmed rift", "Sunwarmed rift | to rock-floor", "Sunwarmed rift | to flags"]
        self.assert_counts(self.city("banks", {**UNMARKED_MODELS, SLOPES: banks}), 1)

    def test_only_the_measured_sandstone_return_counts_on_the_slopes(self):
        names = ["Sandstone courses", "Sandstone courses | to bank-rock", "Sandstone courses | to rift"]
        self.assert_counts(self.city("returns", {**UNMARKED_MODELS, SLOPES: names}), 1)

    def test_a_city_from_before_the_seams_part_counts_without_it(self):
        old = [(file, material) for file, material in walk_marks()
               if file != f"{SEAMS}.glb" and " | to " not in material]
        self.assert_counts(self.city("old", models_of(old)), 4)

    def test_a_missing_model_is_refused(self):
        for part in (ISLAND, SLOPES, SEAMS):
            with self.subTest(part=part):
                city = self.city(f"without-{part}")
                (city / "modules/detail" / f"{part}.glb").unlink()
                self.assert_refused(city, f"modules/detail/{part}.glb")

    def test_a_model_every_city_has_is_refused_when_the_register_leaves_it_out_too(self):
        for part in (ISLAND, SLOPES):
            with self.subTest(part=part):
                models = models_of(walk_marks())
                del models[part]
                self.assert_refused(self.city(f"never-{part}", models),
                                    f"the register does not name {part}.glb")

    def test_a_register_that_does_not_fit_the_models_is_refused(self):
        for part in (ISLAND, SLOPES, SEAMS):
            with self.subTest(part=part):
                city = self.city(f"unnamed-{part}")
                write_register(city, [other for other in (ISLAND, SLOPES, SEAMS) if other != part])
                self.assert_refused(city, f"the register does not name {part}.glb")
        without = self.city("no-register")
        (without / "release-made-up/parts.json").unlink()
        self.assert_refused(without, "expected one register, found 0")
        twice = self.city("two-registers")
        write_register(twice, [ISLAND, SLOPES], "release-other")
        self.assert_refused(twice, "expected one register, found 2")
        for number, text in enumerate(("{", "[]", '{"parts": 3}', '{"parts": [{"id": "island"}]}')):
            with self.subTest(register=text):
                broken = self.city(f"broken-register-{number}")
                (broken / "release-made-up/parts.json").write_text(text)
                self.assert_refused(broken, "parts.json")

    def test_a_malformed_model_is_refused(self):
        names = ["Rock floor | to rift"]
        good = model(names, [{"material": 0}])
        whole = glb(good)
        broken = {
            "empty": b"",
            "half-a-header": whole[:15],
            "cut-off": whole[:-4],
            "longer-than-it-says": whole + b"more",
            "wrong-length": glb(good, length=len(whole) + 4),
            "no-glb": glb(good, magic=b"glTX"),
            "old-version": glb(good, version=1),
            "no-json-first": glb(good, kind=b"BIN\0"),
            "chunk-past-the-end": whole[:12] + struct.pack("<I", len(whole)) + whole[16:],
            "no-json": glb(b"{"),
            "no-text": glb(b"\xff\xfe\xff\xfe"),
            "a-list": glb(b"[]"),
            "no-meshes": glb(json.dumps({"materials": [{"name": names[0]}]}).encode()),
            "meshes-no-list": glb(json.dumps({"meshes": 3}).encode()),
            "no-primitives": glb(json.dumps({"meshes": [{}]}).encode()),
            "material-past-the-end": glb(model(names, [{"material": 1}])),
            "material-before-the-start": glb(model(names, [{"material": -1}])),
            "material-no-number": glb(model(names, [{"material": "0"}])),
        }
        for case, data in broken.items():
            with self.subTest(case=case):
                city = self.city(case)
                (city / f"modules/detail/{SEAMS}.glb").write_bytes(data)
                self.assert_refused(city, f"modules/detail/{SEAMS}.glb")

    def test_a_primitive_without_a_material_and_a_material_without_a_name_do_not_count(self):
        city = self.city("plain")
        document = {"materials": [{}, {"name": "Rock floor | to rift"}],
                    "meshes": [{"primitives": [{}, {"material": 0}, {"material": 1}]}]}
        (city / f"modules/detail/{SEAMS}.glb").write_bytes(glb(json.dumps(document).encode()))
        # Only the named primitive in the replacement should add to the other models.
        others = sum(file != f"{SEAMS}.glb" for file, _ in game_marks(BORDER_SOURCE.read_text()))
        self.assert_counts(city, others + 1)

    def test_the_sealed_cities_keep_their_count(self):
        for release, wanted in SEALED_PRIMITIVES.items():
            with self.subTest(release=release):
                if not (RELEASES / release / "city").is_dir():
                    self.skipTest(f"Marks not counted: {release} is not installed")
                self.assert_counts(RELEASES / release / "city", wanted)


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

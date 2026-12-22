"""Tests for tools/walk_home_gardens.sh with a fake walker that draws what a game would show.

Run: python3 -B tools/test_walk_home_gardens.py"""

from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from itertools import product
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

from PIL import Image, ImageDraw

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))
import home_city_projection as city_projection  # noqa: E402
from test_check_garden_layout import City, Release, layout, plant  # noqa: E402

WALK = TOOLS / "walk_home_gardens.sh"
INPUT_RS = TOOLS.parent / "crates/aetherfall/src/home/input.rs"
# The real walker's own step parser, which refuses a run before the game opens.
FACTORY = Path(os.environ.get("DF_FACTORY") or Path.home() / "Projects/agentic/XPerimental/dark-factory")
WALKER_STEPS = FACTORY / "integrations/roadside/walk/steps.py"

# The two views whose plants the walk looks for: the focus (east, south), the yaw and pitch of the
# game's building stop and the metres from the focus.
VIEWS = {
    "grove": ((-431, -172), -90, 30, 40.0),
    "orchard": ((80, -306), -20, 32, 40.0 / 0.9 ** 12),
}
# Where the test's plants stand around each focus, in metres east and south.
AROUND = tuple(product((-6, -2, 2, 6), (-4, 0, 4)))
# The timed runs in order, all at 2560x1440: in plain light, then under the golden light.
TIMED_RUNS = ("gpu-off", "gpu-low", "gpu-high", "gpu-off-again")
GOLDEN_RUNS = ("gpu-off-golden", "gpu-high-golden")
# The runs before them, at 1280x720; only the last two let things move.
UNTIMED_RUNS = ("off", "off-line", "low", "high", "high-return", "off-return", "bare", "absent",
                "off-motion", "high-motion")

# The fake reads what the walk set up (the city folder, the gardens beside it, the stored setting
# and the keys pressed) and draws each shot the steps ask for. Old plants, new plants and the
# ground are blocks of colour; in the grove and orchard views each new plant is a square where the
# layout puts it, on the flat test city.
FAKE_WALKER = r'''#!/usr/bin/env python3
from datetime import datetime, timezone
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import time

from PIL import Image, ImageDraw

args = sys.argv[1:]
value = lambda flag: args[args.index(flag) + 1]
tag, tree, steps = value("-t"), Path(value("-c")), value("-i").split()
run = tag.removeprefix("home-gardens-")
out = tree / "target/playtest" / f"walk-{tag}"
flags = args[args.index("--") + 1:]
reduced = "--reduce-motion" in flags
fault = os.environ.get("FAULT", "")
with (tree / "calls").open("a") as calls:
    print(run, value("-S"), "reduced" if reduced else "moving", file=calls)
if fault == f"walker-{run}":
    sys.exit(7)
subprocess.run([sys.executable, "-B", os.environ["WALKER_STEPS"], "names", value("-i")],
               stdout=subprocess.DEVNULL, check=True)

settings = out / "data/aetherfall/settings.txt"
stored = dict(line.split(" = ") for line in settings.read_text().splitlines())
assert stored.get("game.steam") == "off", "plumes would move in the compared pictures"
quality = stored.get("game.gardens", "off")
# The game draws the golden light only when it is stored on.
lit = stored.get("game.gfx_home_look", "off") == "on" or fault == f"lit-{run}"


def walk_the_game_tab():
    """Moves one selection through the tab's rows as the keys ask; Apply stores what changed."""
    after = os.environ.get("ROWS_AFTER_STEAM", "").split()
    rows = ["news-sources", "news-switch", "clouds", "gardens", "steam", *after, "apply", "back"]
    choices = ["off", "low", "high"]
    selected, chosen, inside = 0, {}, False
    for step in steps[:steps.index("shot:settings")]:
        inside = inside or step == "at:790:48"
    assert inside, "the walk never opened the Game tab"
    for step in steps[steps.index("at:790:48"):]:
        if step.startswith("key:Escape"):
            break
        if step == "key:Down:0.1":
            selected = (selected + 1) % len(rows)
        elif step == "key:Up:0.1":
            selected = (selected - 1) % len(rows)
        elif step == "key:Right:0.1":
            row = rows[selected]
            chosen[row] = min(chosen.get(row, 0) + 1, 2)
        elif step == "key:Return:0.1" and rows[selected] == "apply":
            return {row: choices[index] for row, index in chosen.items()}
    return {}


turned_on_in_game = "shot:settings" in steps
if turned_on_in_game:
    assert quality == "off", "the walk must turn Gardens on through Settings, not seed it"
    applied = walk_the_game_tab()
    if fault != "keys-miss":
        with settings.open("a") as file:
            file.writelines(f"game.{row} = {choice}\n" for row, choice in applied.items())
    quality = applied.get("gardens", "off")

gardens = Path(os.environ["AETHERFALL_CITY_DIR"]).parent / "gardens"
assert Path(os.environ["AETHERFALL_CITY_LAYOUT_DIR"]) == Path(os.environ["EXPECTED_CITY"])
lines = []
old, new, plants = True, False, []
if quality != "off" and not gardens.is_dir():
    lines.append("Home: gardens unavailable reason=missing: no folder")
    if fault != "no-message":
        lines.append("Home alert prompt: Garden files are missing: the city shows its usual trees.")
    old = fault != "absent-differs"
elif quality != "off":
    release = json.loads((gardens / "garden-layout.json").read_bytes())
    plants = release["plants"]
    sunk = all(max(scale) < 0.001 for plant in plants for scale in plant["scale"].values())
    if sunk:
        # A plant's visibility range comes from its radius and height (tiers.rs): the stand-in
        # keeps both, so it submits the meshes the real release submits.
        installed = json.loads(Path(os.environ["INSTALLED_LAYOUT"]).read_bytes())["plants"]
        assert [(p["radius"], p["height"]) for p in plants] == [
            (p["radius"], p["height"]) for p in installed], "the bare stand-in changed the ranges"
    old, new = False, not sunk
    if fault in ("invisible-plants", f"invisible-{quality}"):
        new = False
    if fault == "no-swap":
        old, new = True, False
    if fault == "double":
        old = True
    count = len(plants) + (fault == "wrong-counts")
    # Each quality has meshes of its own; a run can draw the other one's.
    drawn_as = {f"drew-high-{run}": "high", f"drew-low-{run}": "low"}.get(fault, quality)
    if fault != "no-fit-line":
        lines.append(f"Home gardens: fitted plants={count} replaced=1 omitted=1 "
                     f"mesh_bytes={ {'low': 41, 'high': 71}[drawn_as]} "
                     f"texture_bytes={20 + (fault == f'other-textures-{run}')}")
elif fault == "off-touched":
    lines.append("Home gardens: fitted plants=2 replaced=1 omitted=1 mesh_bytes=1 texture_bytes=1")
if fault == f"refused-{run}":
    lines, old, new = ["Home: gardens unavailable reason=invalid: a file does not load"], True, False
if fault == f"touched-{run}":
    lines.append("Home gardens: fitted plants=2 replaced=1 omitted=1 mesh_bytes=1 texture_bytes=1")
if fault == f"unfitted-{run}":
    lines = [line for line in lines if not line.startswith("Home gardens: fitted")]
if fault == f"error-{run}":
    lines.append("x  ERROR bevy: broken")
fits = [line for line in lines if line.startswith("Home gardens: fitted")]
others = [line for line in lines if line not in fits]
shown = f"Home shown after {100 if quality == 'off' else 150} ms"
ready = "Home: new city ready"


def home_entry(late):
    """What the game logs as Home opens with the gardens on: under the cover, or `late`."""
    return [shown, *fits, ready] if late else [*fits, shown, ready]


window = "800x600" if fault == f"wrong-window-{run}" else value("-S")
others = [f"Display settings: file={settings} mode=windowed size={value('-S')} window={window}",
          *others]
if turned_on_in_game:
    log = [*others, shown, ready, *fits]
else:
    log = [*others, *home_entry(fault == f"late-launch-{run}")]
if fault != f"lightless-{run}":
    others.append(f"Home golden light: {'On' if lit else 'Off'}")
    log.insert(1, others[-1])
if lit:
    log.append("City look antialiasing: Taa")
    if fault != f"dark-{run}":
        log.append("City look TAA pass drawn")
returns = "key:F9:0.2" in steps
old_on_return = returns and fault == "old-on-return"
if returns:
    log += ["Battle shown after 100 ms",
            *home_entry(old_on_return or fault == "late-fit-on-return")]
(out / "game.log").write_text("".join(f"INFO aetherfall: {line}\n" for line in log))

wheel_missed = (fault == "wheel-missed" and run == "gpu-off" or fault == f"wheel-missed-{run}"
                or (fault == "wheel-missed-golden" and run.endswith("-golden")))

# A timed run is played step by step against a clock: the game logs what the keys do at their
# times, and every frame is traced with the GPU time of what it shows.
timed = run.startswith("gpu-")
golden = run.endswith("-golden")
size = "2560x1440" if timed else "1280x720"
assert value("-S") == size and stored.get("display.size") == size, "the run's size"
TRACE_START = 1_750_000_000.0  # the wall second at which the trace's elapsed_s was 0
FIRST_FRAME_S = 4.0
FRAME_S = 0.060  # what the private display takes for a 2560x1440 frame
BASE_MS = {"opening": {"off": 8.0, "low": 8.6, "high": 9.0},
           "nearer": {"off": 8.5, "low": 9.2, "high": 9.7}}
kind_of_run = next((kind for kind in ("low", "high") if kind in run), "off")
# What the card does in a run unless the test says otherwise: the graphics and memory clock in MHz
# and the memory in use in MiB, a sample every half second. With "ms" a frame's GPU time is that in
# both views; "more_ms" is added to what the run would cost; with "dip_mhz" every eighth sample has
# that graphics clock; with "nearer_mhz" the clock changes to it as the wheel turns; with
# "dies_s" the sampler writes nothing from that many seconds after the wheel.
card = ({"mhz": 1800, "mem": 7001, "every": 0.5, "used": {"off": 2000, "low": 2200, "high": 2500}[kind_of_run]}
        | json.loads(os.environ["CARD"]).get(run, {}))
MOVING_MS, NAMES_SHOWN_MS = 500.0, 300.0
# How many frames in a row of each long view keep one GPU time, as when no new one comes.
HELD_FRAMES = json.loads(os.environ["HELD"]).get(run, 0)


def gpu_ms(view):
    """A frame's GPU time in a view at rest; the golden light costs 2 ms in every run."""
    ms = card.get("ms", BASE_MS[view][kind_of_run] + (2 if golden else 0))
    return round(ms + card.get("more_ms", 0), 2)


def stamp(elapsed):
    at = datetime.fromtimestamp(TRACE_START + elapsed, timezone.utc)
    return at.strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def play_timed():
    """game.log, frames.csv and gpu.csv of a timed run, from its steps."""
    events = [(FIRST_FRAME_S, line) for line in log]
    events.append((FIRST_FRAME_S, "Home view: live Home at tick 1800 hash 43696610d6c33818"))
    frame_s = {f"slow-frames-{run}": 0.13, f"slowest-seen-frames-{run}": 0.1}.get(fault, FRAME_S)
    rows, elapsed, view, names, seen = [], FIRST_FRAME_S, "opening", True, 0
    changed_at, arrives_at = FIRST_FRAME_S, FIRST_FRAME_S
    turned_at = None

    def frames(seconds):
        nonlocal elapsed
        held = HELD_FRAMES if seconds >= 9 else 0
        for index in range(max(1, round(seconds / frame_s))):
            ms = MOVING_MS if elapsed < arrives_at else NAMES_SHOWN_MS if names else gpu_ms(view)
            # A real card never takes the same time twice in a row for long.
            ms = round(ms + (-0.01, 0.0, 0.01)[len(rows) % 3], 2)
            # With "groups", of each 20 frames one is 3 ms quicker, one 9 ms slower and four,
            # a second group, 2 ms slower.
            if "groups" in card:
                ms = round(ms + {0: -3, 1: 9, 2: 2, 7: 2, 12: 2, 17: 2}.get(len(rows) % 20, 0), 2)
            rows.append((elapsed, 7.77 if 100 <= index < 100 + held else ms))
            elapsed += frame_s

    def press(line):
        events.append((elapsed, line))

    for step in steps:
        kind, _, rest = step.partition(":")
        if kind == "waitlog":
            pattern = rest.rpartition(":")[0]
            found = [index for index, (_, line) in enumerate(events)
                     if index >= seen and re.search(pattern, line)]
            assert found, f"{step} never comes in run {run}"
            seen = found[0] + 1
            continue
        if step.startswith("key:F1:"):
            press("Home windows: Hidden")
            changed_at = elapsed
        elif step.startswith("key:L:"):
            names = not names
            press(f"City names: {'Shown' if names else 'Hidden'}")
        elif step == "scroll:2":
            changed_at, arrives_at, turned_at = elapsed, elapsed + 0.7, elapsed
            view = "opening" if wheel_missed else "nearer"
        elif kind == "sleep":
            frames(float(rest))
        elif kind == "settle":
            assert not golden, "no two captures are alike under TAA, so this never settles"
            # The walker captures until the camera stands, then once more.
            frames(max(arrives_at - elapsed, 0) + 1.0)
        elif kind == "shot":
            assert golden, f"{step}: a still in plain light is taken by the settle step"
            assert elapsed - changed_at >= 3, f"{step} is taken before TAA's history can fill"
        elif kind != "at":
            raise AssertionError(f"the fake game does not know {step}")
        frames(0.2)
    if fault == f"extra-mark-{run}":
        press("City names: Shown")
    saved_at = rows[-1][0] + (5.0 if (fault, run) == ("clock-jump", "gpu-high") else 0.0)
    if (fault, run) != ("no-save-line", "gpu-high"):
        events.append((saved_at, "Home 1800: saved save.ron hash 43696610d6c33818"))
    (out / "game.log").write_text("".join(f"{stamp(at)}  INFO aetherfall: {line}\n"
                                          for at, line in events))
    (out / "frames.csv").write_text("frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms\n" + "".join(
        f"{index},{at:.4f},1800,,,{ms}\n" for index, (at, ms) in enumerate(rows)))
    write_card_plan(turned_at, elapsed)


def write_card_plan(turned_at, until):
    """What the fake nvidia-smi writes when the walk stops it, the last line cut short."""
    every = card["every"]
    count = int((until - FIRST_FRAME_S) / every) if every else 0
    lines = []
    for index in range(count):
        elapsed = FIRST_FRAME_S + index * every
        if "dies_s" in card and elapsed >= turned_at + card["dies_s"]:
            break
        at = datetime.fromtimestamp(TRACE_START + elapsed)
        mhz = card["dip_mhz"] if "dip_mhz" in card and index % 8 == 0 else card["mhz"]
        if "nearer_mhz" in card and elapsed >= turned_at:
            mhz = card["nearer_mhz"]
        lines.append(f"{at:%Y/%m/%d %H:%M:%S.%f}"[:-3] + f", {mhz}, {card['mem']}, {card['used']}\n")
    (tree / "card-plan").write_text("".join(lines) + "2026/12/22 10:00:")
    # A game takes seconds to start, so the walk's sampler is running before there is a frame.
    ready = tree / "card-ready"
    deadline = time.monotonic() + float(os.environ.get("CARD_WAIT_S", "20"))
    while not ready.exists() and time.monotonic() < deadline:
        time.sleep(0.02)
    ready.unlink(missing_ok=True)


if timed:
    play_timed()

VIEWS = json.loads(os.environ["VIEWS"])


def pixel(view, plant):
    """Where the middle of a plant shows from the view, on the flat city without roofs."""
    (east, south), yaw, pitch, distance = VIEWS[view]
    yaw, pitch = math.radians(yaw), math.radians(pitch)
    back = (math.cos(pitch) * math.sin(yaw), math.sin(pitch), math.cos(pitch) * math.cos(yaw))
    forward = [-axis for axis in back]
    right = (-forward[2], 0.0, forward[0])
    length = math.hypot(right[0], right[2])
    right = (right[0] / length, 0.0, right[2] / length)
    up = (right[1] * forward[2] - right[2] * forward[1], right[2] * forward[0] - right[0] * forward[2],
          right[0] * forward[1] - right[1] * forward[0])
    middle = (plant["east"], plant["elevation"]["detail"] + plant["height"] / 2, plant["south"])
    offset = [m - f - distance * b for m, f, b in zip(middle, (east, 0.0, south), back)]
    depth = sum(o * a for o, a in zip(offset, forward))
    scale = 360 / math.tan(math.radians(45) / 2) / depth
    across = sum(o * a for o, a in zip(offset, right))
    above = sum(o * a for o, a in zip(offset, up))
    return (640 + across * scale, 360 - above * scale) if depth > 1 else None


# What the camera sees under the plants: at the opening, and two wheel notches nearer.
OPENING_GROUND, NEARER_GROUND = (90, 90, 90), (40, 40, 200)
# The share of a still of a run ("run" for its nearer still, "run/opening") that differs from other
# runs': what TAA's crawl leaves under the golden light, unless the test says otherwise.
CRAWL = json.loads(os.environ["CRAWL"])
# The share of a golden still that the golden light changes.
TINT = float(os.environ["TINT"])
# The share of the new plants that a run's opening still shows.
DRAWN = json.loads(os.environ["DRAWN"])


def crawl_share(shot):
    still = run if shot == "nearer" else f"{run}/{shot}"
    return CRAWL.get(still, 0.004 if run == "gpu-high-golden" and shot == "nearer" else 0)


def ground(shot):
    if shot != "nearer" or wheel_missed:
        return Image.new("RGB", (1280, 720), OPENING_GROUND)
    image = Image.new("RGB", (1280, 720), NEARER_GROUND)
    if fault == f"lost-notch-{run}":
        # With one notch lost the camera stays farther, and more than half the picture shows it.
        ImageDraw.Draw(image).rectangle((576, 0, 1279, 719), fill=OPENING_GROUND)
    return image


def shown_plants(shot):
    """Whether the still shows the old plants and the new ones."""
    if shot == "return" and old_on_return:
        return True, False
    if fault == f"old-city-{run}" or (shot == "nearer" and fault == f"old-nearer-{run}"):
        return True, False
    if fault == f"no-plants-{run}":
        return False, False
    return old, new


def lit_by_the_golden_light(image):
    rows = round(720 * TINT)
    if rows:
        box = (0, 720 - rows, 1280, 720)
        image.paste(image.crop(box).point(lambda v: v + 60 if v <= 195 else v - 60), box)


def draw_new_plants(draw, shot, shift):
    view = "grove" if shot in ("grove", "grove-still", "move-a", "move-b") else shot
    if view not in VIEWS:
        bottom = 100 + round(400 * (DRAWN.get(run, 1) if shot == "opening" else 1))
        draw.rectangle((600 + shift, 100, 900 + shift, bottom), fill=(40, 200, 40))
        return
    misplaced = 170 if fault == "misplaced" else 0
    for plant in plants:
        point = pixel(view, plant)
        if point:
            x, y = point[0] + shift + misplaced, point[1] + misplaced
            draw.rectangle((x - 16, y - 16, x + 15, y + 15), fill=(40, 200, 40))


for step in steps:
    kind, _, rest = step.partition(":")
    if kind not in ("shot", "settle"):
        continue
    shot = rest.split(":")[0]
    if fault == f"settle-{shot}-{run}":
        sys.exit(f"ValueError: {shot} never settled in 30s")
    old_shown, new_shown = shown_plants(shot)
    image = ground(shot)
    draw = ImageDraw.Draw(image)
    if old_shown:
        draw.rectangle((100, 100, 500, 250), fill=(200, 40, 40))
    if new_shown:
        moves = shot == "move-b" and not reduced and fault != "no-wind"
        draw_new_plants(draw, shot, 12 if moves else 0)
    if shot == "grove-still" and fault == "still-moves":
        draw.rectangle((1100, 100, 1250, 300), fill=(255, 255, 255))
    if shot == "return" and fault == "return-differs":
        draw.rectangle((1100, 400, 1250, 600), fill=(255, 255, 255))
    if run == "off-line" and fault == "off-differs":
        draw.rectangle((700, 100, 900, 300), fill=(255, 255, 255))
    if (rows_crawling := round(720 * crawl_share(shot))):
        draw.rectangle((0, 720 - rows_crawling, 1279, 719), fill=(255, 255, 255))
    if golden:
        lit_by_the_golden_light(image)
    # Everything is drawn as on 1280x720 and fills the run's window.
    size = "640x360" if fault == f"wrong-still-{run}" and shot == "nearer" else value("-S")
    image = image.resize(tuple(map(int, size.split("x"))), Image.NEAREST)
    image.save(out / f"{tag}-{shot}.png", compress_level=1)
'''

# Records how it was asked and its process, then writes what the fake game planned once it is
# stopped, as the real one writes while it runs.
FAKE_NVIDIA_SMI = r'''#!/usr/bin/env bash
trap 'kill $!; cat "$PWQ_TREE/card-plan"; exit 0' TERM
sleep 60 >/dev/null 2>&1 &
echo "$$ $*" >> "$PWQ_TREE/card-calls"
: > "$PWQ_TREE/card-ready"
wait $!
'''
SAMPLER_QUERY = ("-i 0 --query-gpu=timestamp,clocks.gr,clocks.mem,memory.used "
                 "--format=csv,noheader,nounits -lms 500")


def plants_around_the_views():
    """Twelve plants around each of the two focuses."""
    plants = []
    for view, ((east, south), *_) in VIEWS.items():
        for index, (across, down) in enumerate(AROUND):
            record = plant(f"{view}-{index}", "cypress", east + across)
            plants.append(record | {"south": south + down})
    return plants


class WalkHomeGardens(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name).resolve()
        installed = root / "installed"
        installed.mkdir()
        release = Release(installed)
        self.plants = plants_around_the_views()
        release.write_json("garden-layout.json", layout(self.plants))
        city = City(installed, release)
        self.city = city.folder
        release.seal()
        (self.city / "table_city.ron").write_text("(\n  roofs: [\n  ],\n)\n")
        cells = city_projection.HEIGHT_COLUMNS * city_projection.HEIGHT_ROWS
        (self.city / "heights.bin").write_bytes(bytes(2 * cells))
        self.gardens = release.folder
        self.layout = release.folder / "garden-layout.json"
        self.installed = installed
        self.tree = root / "tree"
        fixture = self.tree / "data/home/saves/board_day8.ron"
        fixture.parent.mkdir(parents=True)
        fixture.write_text("saved month")
        binary = self.tree / "target/playtest/aetherfall"
        binary.parent.mkdir(parents=True)
        binary.write_text("")
        walker = root / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(FAKE_WALKER)
        walker.chmod(0o755)
        self.factory = root / "factory"
        self.programs = root / "bin"
        self.programs.mkdir()
        sampler = self.programs / "nvidia-smi"
        sampler.write_text(FAKE_NVIDIA_SMI)
        sampler.chmod(0o755)

    def walk(self, fault="", slots="1", exclusive="", rows_after_steam="", card=None, crawl=None,
             tint=1.0, drawn=None, held=None):
        environment = os.environ | {
            "HELD": json.dumps(held or {}),
            "TINT": str(tint),
            "DRAWN": json.dumps(drawn or {}),
            "CRAWL": json.dumps(crawl or {}),
            "PATH": f"{self.programs}{os.pathsep}{os.environ['PATH']}",
            "CARD": json.dumps(card or {}),
            "PWQ_TREE": str(self.tree),
            "PWQ_WALK_SLOTS": slots,
            "PWQ_GPU_EXCLUSIVE": exclusive,
            "DF_FACTORY": str(self.factory),
            "WALKER_STEPS": str(WALKER_STEPS),
            "AETHERFALL_CITY_WALK_DIR": str(self.city),
            "AETHERFALL_CITY_WALK_LAYOUT_DIR": str(self.city),
            "EXPECTED_CITY": str(self.city),
            "VIEWS": json.dumps(VIEWS),
            "ROWS_AFTER_STEAM": rows_after_steam,
            "INSTALLED_LAYOUT": str(self.layout),
            "FAULT": fault,
        }
        return subprocess.run(["bash", str(WALK)], env=environment, capture_output=True,
                              text=True, check=False)

    def runs(self):
        return (self.tree / "calls").read_text().splitlines()

    def assert_fails(self, fault, message, **options):
        run = self.walk(fault, **options)
        self.assertNotEqual(run.returncode, 0, f"{fault} passed:\n{run.stdout}")
        self.assertIn(message, run.stderr, fault)
        return run

    def walk_through(self, fault="", **options):
        run = self.walk(fault, **options)
        self.assertEqual(run.returncode, 0, run.stderr)
        return run

    def line_of(self, run, kind, view="opening", quality="High", light="plain light"):
        start = f"home-gardens: {kind} 2560x1440 {light} {view} {quality}: "
        found = [line.removeprefix(start) for line in run.stdout.splitlines()
                 if line.startswith(start)]
        self.assertEqual(len(found), 1, run.stdout)
        return found[0]

    def assert_estimate(self, card, reason, **which):
        """An estimate says why and is no failure."""
        line = self.line_of(self.walk_through(card=card), "cost", **which)
        self.assertRegex(line, f"; estimate: .*{reason}")
        return line

    def assert_measured(self, card, **which):
        line = self.line_of(self.walk_through(card=card), "cost", **which)
        self.assertTrue(line.endswith("; measured"), line)
        return line

    def assert_breaks_the_timing(self, name, fault, message):
        self.assert_breaks_the_timing_with(name, fault, message)

    def assert_breaks_the_timing_with(self, name, fault, message, **options):
        """A broken run gives no cost in its light. A golden one fails the walk after the plain
        light's lines."""
        run = self.assert_fails(fault, message, **options)
        self.assertNotIn("2560x1440 golden light", run.stdout, fault)
        if name in GOLDEN_RUNS:
            self.assertIn("cost 2560x1440 plain light nearer High: ", run.stdout, fault)
        else:
            self.assertNotIn("cost 2560x1440", run.stdout, fault)

    def release_snapshot(self):
        return sorted((path.relative_to(self.installed).as_posix(), path.read_bytes())
                      for path in self.installed.rglob("*") if path.is_file())

    def test_a_working_game_passes_and_the_release_is_only_read(self):
        before = self.release_snapshot()
        run = self.walk_through()
        self.assertIn(f"Home gardens: fitted plants={len(self.plants)} replaced=1 omitted=1",
                      run.stdout)
        for view in VIEWS:
            self.assertRegex(run.stdout, rf"placement {view}: (\d+) of \1 projected plants show")
        same_clock = "Off 1800/1800/1800, {0} 1800/1800/1800; cost at 2572 MHz {1} ms; measured"
        for view, quality, off, off_spread, with_quality, spread, cost, converted in (
            ("opening", "Low", "8.00", "7.99/8.01", "8.60", "8.59/8.61", "0.60", "0.42"),
            ("opening", "High", "8.00", "7.99/8.01", "9.00", "8.99/9.01", "1.00", "0.70"),
            ("nearer", "Low", "8.50", "8.49/8.51", "9.20", "9.19/9.21", "0.70", "0.49"),
            ("nearer", "High", "8.50", "8.49/8.51", "9.70", "9.69/9.71", "1.20", "0.84"),
        ):
            self.assertEqual(
                self.line_of(run, "cost", view, quality),
                f"Off {off} ms (p10/p90 {off_spread} and {off_spread}), "
                f"{quality} {with_quality} ms (p10/p90 {spread}), cost {cost} ms; graphics MHz "
                f"lowest/median/highest: {same_clock.format(quality, converted)}")
        for view in ("opening", "nearer"):
            self.assertIn("cost 1.00 ms" if view == "opening" else "cost 1.20 ms",
                          self.line_of(run, "cost", view, light="golden light"))
        self.assertEqual(self.line_of(run, "memory"),
                         "graphics memory Off 2000 MiB, High 2500 MiB, difference 500 MiB "
                         "(whole card, other programs included)")
        for kind in ("cost", "memory"):
            # Two views: Low and High in plain light, High under the golden light.
            self.assertEqual(run.stdout.count(f"home-gardens: {kind} 2560x1440 "), 6)
        self.assertNotRegex(run.stdout, r"PASS|FAIL|HOLD|budget|BUDGET")
        for name in TIMED_RUNS + GOLDEN_RUNS:
            stills = sorted(path.name for path in
                            (self.tree / f"target/playtest/walk-home-gardens-{name}").glob("*.png"))
            self.assertEqual(stills, [f"home-gardens-{name}-nearer.png",
                                      f"home-gardens-{name}-opening.png"])
        self.assertEqual(self.release_snapshot(), before)
        self.assertFalse((self.tree / "target/playtest/walk-home-gardens-releases").exists())
        self.assertEqual(self.runs(), [
            f"{name} 1280x720 {'moving' if name.endswith('-motion') else 'reduced'}"
            for name in UNTIMED_RUNS
        ] + [f"{name} 2560x1440 reduced" for name in TIMED_RUNS + GOLDEN_RUNS])

    def test_rows_after_gardens_leave_the_keyboard_path_alone(self):
        self.walk_through(rows_after_steam="another-row")
        for quality in ("low", "high"):
            settings = (self.tree / f"target/playtest/walk-home-gardens-{quality}"
                        / "data/aetherfall/settings.txt").read_text()
            self.assertIn(f"game.gardens = {quality}", settings)
            self.assertIn("game.steam = off", settings)
            self.assertNotIn("another-row", settings)

    def test_a_second_run_replaces_the_stand_in_releases_and_leaves_the_installed_one(self):
        self.walk_through()
        before = self.release_snapshot()
        self.walk_through()
        self.assertEqual(self.release_snapshot(), before)

    def test_invisible_plants_fail_whether_or_not_the_old_ones_are_gone(self):
        # The old plants hidden and nothing in their place: the picture is the bare one.
        self.assert_fails("invisible-plants", "no plant shows where the old ones stood")
        self.assert_fails("invisible-low", "low-ivory and bare-ivory")
        self.assert_fails("invisible-high", "high-ivory and bare-ivory")

    def test_old_plants_that_still_show_beside_the_new_ones_fail(self):
        self.assert_fails("double", "the old plants still show")

    def test_plants_in_the_wrong_place_fail(self):
        self.assert_fails("misplaced", "do not stand where the layout puts them")

    def test_old_plants_on_a_return_from_battle_fail(self):
        self.assert_fails("old-on-return", "the return shows the old plants")

    def test_a_return_picture_that_is_not_the_gardens_fails(self):
        self.assert_fails("return-differs", "the first picture after the return")

    def test_gardens_that_fit_after_home_shows_fail(self):
        # The picture can be taken late enough to look right: the log order still tells.
        for fault, run in (("late-fit-on-return", "high-return"),
                           ("late-launch-bare", "bare"),
                           ("late-launch-high-motion", "high-motion")):
            with self.subTest(fault=fault):
                self.assert_fails(fault, f"the gardens were not in the first picture of run {run}")

    def test_a_city_that_is_not_taken_over_fails(self):
        self.assert_fails("no-swap", "the opening did not change")

    def test_each_broken_behaviour_fails(self):
        for fault, message in (
            ("keys-miss", "Settings did not store Gardens low"),
            ("no-fit-line", "did not log exactly once"),
            ("wrong-counts", "did not log exactly once"),
            ("off-touched", "the gardens were touched with Gardens Off"),
            ("off-differs", "a stored Off is not today's picture"),
            ("absent-differs", "with no gardens folder the picture is not today's"),
            ("no-message", "the player was not told"),
            ("still-moves", "something moves under Reduce Motion"),
            ("no-wind", "the plants do not sway with Clouds Off"),
            ("wheel-missed", "the wheel did not reach the Table"),
            ("error-high", "an error or a panic"),
            ("walker-bare", "Dark Factory walk bare failed"),
        ):
            with self.subTest(fault=fault):
                self.assert_fails(fault, message)

    def test_a_timed_run_without_the_gardens_it_should_have_fails(self):
        # Refused gardens cost nothing, which must not be reported as their cost.
        faults = [("gpu-high", "unfitted", "run gpu-high did not log exactly once"),
                  ("gpu-off", "refused", "the gardens were touched with Gardens Off in run gpu-off")]
        for name in TIMED_RUNS:
            if "off" in name:
                faults.append((name, "touched",
                               f"the gardens were touched with Gardens Off in run {name}"))
            else:
                faults.append((name, "refused", f"the gardens were refused in run {name}"))
        for name, kind, message in faults:
            with self.subTest(run=name, fault=kind):
                self.assert_breaks_the_timing(name, f"{kind}-{name}", message)

    def test_a_timed_run_that_fitted_another_quality_than_its_untimed_run_fails(self):
        for name, kind, untimed in (("gpu-low", "drew-high", "low"),
                                    ("gpu-high", "drew-low", "high"),
                                    ("gpu-high-golden", "drew-low", "high"),
                                    ("gpu-high", "other-textures", "high")):
            with self.subTest(run=name, fault=kind):
                self.assert_breaks_the_timing(
                    name, f"{kind}-{name}", f"run {name} did not fit what run {untimed} fitted")

    def test_golden_high_without_its_plants_fails(self):
        # The old trees are gone, so its nearer still differs from golden Off's all the same.
        self.assert_breaks_the_timing("gpu-high-golden", "no-plants-gpu-high-golden",
                                      "the plants of run gpu-high-golden are missing")

    def test_golden_high_needs_a_quarter_of_the_new_plants_pixels(self):
        self.walk_through(drawn={"gpu-high-golden": 0.26})
        self.assert_breaks_the_timing_with(
            "gpu-high-golden", "", "the plants of run gpu-high-golden are missing",
            drawn={"gpu-high-golden": 0.24})

    def test_too_few_new_plant_pixels_to_judge_golden_high_is_a_failure_of_its_own(self):
        # The plain runs agree with each other on either side of 0.1 % of the picture.
        def planted(share):
            return {"high": share, "gpu-high": share}

        self.walk_through(drawn=planted(0.0075))
        self.assert_breaks_the_timing_with(
            "gpu-high-golden", "", "too few pixels to judge the plants of run gpu-high-golden",
            drawn=planted(0.005))

    def test_an_error_in_a_timed_run_fails(self):
        for name in TIMED_RUNS + GOLDEN_RUNS:
            with self.subTest(run=name):
                self.assert_breaks_the_timing(name, f"error-{name}", "an error or a panic")

    def test_a_timed_run_that_breaks_off_fails_the_walk(self):
        for name, fault, message in (
            ("gpu-low", "walker-gpu-low", "Dark Factory walk gpu-low failed"),
            ("gpu-off-again", "walker-gpu-off-again", "Dark Factory walk gpu-off-again failed"),
            ("gpu-high", "extra-mark-gpu-high", "cannot tell its views apart"),
            ("gpu-high", "clock-jump", "cannot tie the trace to the log"),
            ("gpu-high", "no-save-line", "cannot tie the trace to the log"),
        ):
            with self.subTest(fault=fault):
                self.assert_breaks_the_timing(name, fault, message)

    def test_a_timed_run_in_the_wrong_window_or_with_a_still_of_another_size_fails(self):
        for name in ("gpu-off", "gpu-high", "gpu-high-golden"):
            for fault, message in (
                ("wrong-window", f"run {name} did not run in a 2560x1440 window"),
                ("wrong-still", f"the nearer still of run {name} is 640x360, not 2560x1440"),
            ):
                with self.subTest(run=name, fault=fault):
                    self.assert_breaks_the_timing(name, f"{fault}-{name}", message)

    def test_a_wheel_notch_lost_in_an_off_run_fails(self):
        # The picture still differs from the opening: only the other Off run shows the loss.
        for name in ("gpu-off", "gpu-off-again"):
            with self.subTest(run=name):
                self.assert_breaks_the_timing(name, f"lost-notch-{name}",
                                              "the two Off runs did not reach the same nearer view")

    def test_a_wheel_notch_lost_in_a_run_with_the_gardens_fails(self):
        for name in ("gpu-low", "gpu-high", "gpu-off-golden", "gpu-high-golden"):
            with self.subTest(run=name):
                self.assert_breaks_the_timing(name, f"lost-notch-{name}",
                                              "too much for one camera")

    def test_a_nearer_view_30_percent_away_from_offs_is_another_camera(self):
        # The fake's plants change 19.7 % of the picture.
        for name in ("gpu-low", "gpu-high", "gpu-high-golden"):
            with self.subTest(run=name):
                self.walk_through(crawl={name: 0.10})
                run = self.assert_fails("", f"{name}-nearer and gpu-off", crawl={name: 0.11})
                self.assertIn("too much for one camera", run.stderr)

    def test_a_nearer_view_like_offs_shows_no_new_plants(self):
        # Half a percent in plain light; more than TAA's crawl under the golden light.
        for name, too_little, enough in (("gpu-high", 0.004, 0.006),
                                         ("gpu-high-golden", 0.018, 0.022)):
            with self.subTest(run=name):
                self.assert_breaks_the_timing_with(name, f"old-nearer-{name}",
                                                   "too little for new plants",
                                                   crawl={name: too_little})
                self.walk_through(f"old-nearer-{name}", crawl={name: enough})

    def test_an_opening_without_the_plants_of_the_untimed_run_fails(self):
        for name, fault in (("gpu-high", "no-plants"), ("gpu-high", "old-city"),
                            ("gpu-low", "no-plants"), ("gpu-off", "no-plants")):
            with self.subTest(run=name, fault=fault):
                self.assert_breaks_the_timing(name, f"{fault}-{name}",
                                              f"the opening of run {name} is nearer the city "
                                              "without new plants")

    def test_an_opening_is_compared_by_which_of_the_two_cities_it_is_nearer(self):
        for name in ("gpu-low", "gpu-high"):
            with self.subTest(run=name):
                self.walk_through(drawn={name: 0.6})
                self.assert_fails("", f"the opening of run {name} is nearer the city without",
                                  drawn={name: 0.4})

    def test_an_opening_30_percent_away_from_the_untimed_runs_is_another_camera(self):
        for name in ("gpu-off", "gpu-high"):
            with self.subTest(run=name):
                self.walk_through(crawl={f"{name}/opening": 0.29})
                self.assert_fails("", f"run {name} did not open on the view of run",
                                  crawl={f"{name}/opening": 0.31})

    def test_the_golden_light_has_to_be_in_the_picture(self):
        run = self.assert_fails("", "the golden light is not in the picture", tint=0.018)
        self.assertIn("gpu-off-golden-opening and gpu-off-opening", run.stderr)
        self.walk_through(tint=0.022)

    def test_a_still_that_never_settles_is_named_with_its_run_in_the_last_message(self):
        for run_name, still in (("off", "at222"), ("gpu-low", "opening"), ("gpu-high", "nearer"),
                                ("gpu-off-golden", "nearer")):
            with self.subTest(run=run_name, still=still):
                run = self.assert_fails(f"settle-{still}-{run_name}", "never settled")
                self.assertEqual(run.stderr.splitlines()[-1],
                                 f"home-gardens: Dark Factory walk {run_name} failed before it had "
                                 f"its still {still}")

    def test_frames_as_slow_as_kept_runs_drew_are_enough(self):
        # 100 ms a frame: slower than the slowest kept median, 88 ms.
        for name in ("gpu-high", "gpu-off-golden"):
            with self.subTest(run=name):
                self.walk_through(f"slowest-seen-frames-{name}")

    def test_a_run_with_too_few_frames_fails(self):
        for name in ("gpu-high", "gpu-off-golden"):
            with self.subTest(run=name):
                self.assert_breaks_the_timing(
                    name, f"slow-frames-{name}",
                    f"run {name} has only")

    def test_a_cost_is_reported_and_never_judged(self):
        for card, words in (
            ({"gpu-high": {"more_ms": 30}}, r"High 39\.00 ms \([^)]*\), cost 31\.00 ms"),
            # Cheaper than Off, as a quality that draws less may be.
            ({"gpu-high": {"ms": 1.0}}, r"High 1\.00 ms \([^)]*\), cost -7\.00 ms"),
        ):
            with self.subTest(card=card):
                self.assertRegex(self.assert_measured(card), words)

    def test_a_second_group_of_frames_shows_beside_the_median(self):
        line = self.assert_measured({"gpu-high": {"groups": True}})
        self.assertIn("High 9.00 ms (p10/p90 8.99/11.01), cost 1.00 ms", line)

    def test_the_same_work_at_different_clocks_is_an_estimate_of_about_nothing(self):
        # 2 ms of work at 2572 MHz takes longer on the lightly loaded Off runs' card.
        slow, fast = ({"mhz": mhz, "ms": 2 * 2572 / mhz} for mhz in (870, 1762))
        line = self.assert_estimate(
            {"gpu-off": slow, "gpu-off-again": slow, "gpu-high": fast},
            "the graphics clocks' medians, 870 to 1762 MHz, are more than 3% apart")
        self.assertIn("Off 870/870/870, High 1762/1762/1762; cost at 2572 MHz 0.00 ms", line)

    def test_clocks_2_percent_apart_are_measured_and_4_percent_apart_are_not(self):
        self.assert_measured({"gpu-high": {"mhz": 1836}})
        self.assert_estimate({"gpu-high": {"mhz": 1872}}, "1800 to 1872 MHz, are more than 3% apart")

    def test_a_memory_clock_of_another_step_is_an_estimate(self):
        self.assert_estimate({"gpu-high": {"mem": 810}},
                             "the memory clocks, 810 and 7001 MHz, differ")

    def test_off_runs_0_3_ms_apart_are_measured_and_further_apart_are_not(self):
        line = self.assert_measured({"gpu-off-again": {"more_ms": 0.3}})
        self.assertIn("Off 8.15 ms (p10/p90 7.99/8.01 and 8.29/8.31), High 9.00 ms", line)
        self.assertIn("cost 0.85 ms", line)
        self.assert_estimate({"gpu-off-again": {"more_ms": 0.31}},
                             "the two Off runs are 0.31 ms apart, more than 0.3 ms")

    def test_a_run_without_clock_samples_is_an_estimate(self):
        # No samples at all, and one every two seconds, as the walker's own log has.
        for every in (0, 2):
            with self.subTest(every=every):
                line = self.assert_estimate({"gpu-high": {"every": every}},
                                            "a run has too few clock samples")
                self.assertIn("High 9.00 ms (p10/p90 8.99/9.01), cost 1.00 ms", line)
                self.assertIn("cost at 2572 MHz not known", line)
        self.assert_measured({"gpu-high": {"every": 1}})

    def test_each_view_is_measured_with_the_clock_of_its_own_seconds(self):
        card = {"gpu-high": {"nearer_mhz": 870}}
        self.assert_measured(card)
        self.assert_estimate(card, "870 to 1800 MHz", view="nearer")

    def test_a_sampler_that_stops_halfway_through_a_view_leaves_its_clock_unknown(self):
        card = {"gpu-high": {"dies_s": 14}}
        self.assert_measured(card)
        self.assert_estimate(card, "a run has too few clock samples", view="nearer")

    def test_a_gpu_time_that_stands_still_fails_the_run(self):
        self.walk_through(held={"gpu-high": 60})
        for name, frames in (("gpu-high", 61), ("gpu-off-golden", 1000)):
            with self.subTest(run=name, frames=frames):
                self.assert_breaks_the_timing_with(name, "", f"run {name} held one gpu_ms for",
                                                   held={name: frames})

    def test_the_graphics_clocks_lowest_median_and_highest_are_printed(self):
        line = self.assert_measured({"gpu-high": {"dip_mhz": 1200}})
        self.assertIn("Off 1800/1800/1800, High 1200/1800/1800", line)

    def test_the_graphics_memory_is_the_median_of_both_off_runs_and_of_the_quality(self):
        card = {"gpu-off-again": {"used": 2100}, "gpu-low": {"used": 1900}}
        run = self.walk_through(card=card)
        self.assertEqual(self.line_of(run, "memory", quality="Low"),
                         "graphics memory Off 2050 MiB, Low 1900 MiB, difference -150 MiB "
                         "(whole card, other programs included)")
        run = self.walk_through(card={"gpu-high": {"every": 0}})
        self.assertEqual(self.line_of(run, "memory"),
                         "graphics memory not known (whole card, other programs included)")

    def test_the_golden_light_is_reported_like_the_plain_one(self):
        golden = {"light": "golden light"}
        line = self.assert_measured({"gpu-high-golden": {"more_ms": 3}}, **golden)
        self.assertIn("Off 10.00 ms (one Off run, p10/p90 9.99/10.01), "
                      "High 14.00 ms (p10/p90 13.99/14.01), cost 4.00 ms", line)
        line = self.assert_estimate({"gpu-high-golden": {"mhz": 870}}, "870 to 1800 MHz", **golden)
        self.assertIn("one Off run", line)

    def test_a_broken_golden_light_run_fails_the_walk_after_the_plain_lines(self):
        for name, kind, message in (
            ("gpu-high-golden", "dark", "did not draw the golden light"),
            ("gpu-off-golden", "lightless", "did not draw the golden light"),
            ("gpu-high-golden", "walker", "Dark Factory walk gpu-high-golden failed"),
            ("gpu-high-golden", "refused", "were refused in run gpu-high-golden"),
            ("gpu-high-golden", "wheel-missed", "the wheel did not reach the Table"),
        ):
            with self.subTest(run=name, fault=kind):
                self.assert_breaks_the_timing(name, f"{kind}-{name}", message)

    def test_the_golden_wheel_has_to_move_more_than_taa_crawls(self):
        def crawling(share):
            return {"gpu-off-golden": share, "gpu-high-golden": share}

        self.assert_fails("wheel-missed-golden", "the wheel did not reach the Table",
                          crawl=crawling(0.09))
        self.walk_through("wheel-missed-golden", crawl=crawling(0.11))

    def test_the_gpu_is_left_alone_when_other_walks_share_it(self):
        run = self.walk_through(slots="3")
        self.assertIn("GPU not measured, the walk does not have it to itself", run.stdout)
        self.assertFalse([call for call in self.runs() if call.startswith("gpu-")])

    def test_a_walk_with_the_gpu_to_itself_is_measured_whatever_the_slots(self):
        run = self.walk_through(slots="3", exclusive="1")
        self.line_of(run, "cost")

    def test_each_timed_run_has_the_card_sampled_and_the_sampler_stopped(self):
        self.walk_through()
        calls = (self.tree / "card-calls").read_text().splitlines()
        self.assertEqual([call.split(" ", 1)[1] for call in calls],
                         [SAMPLER_QUERY] * len(TIMED_RUNS + GOLDEN_RUNS))
        for call in calls:
            with self.assertRaises(ProcessLookupError, msg=call):
                os.kill(int(call.split()[0]), 0)

    def test_only_the_golden_runs_store_the_golden_light_on_with_taa(self):
        self.walk_through()

        def settings_of(name):
            return (self.tree / f"target/playtest/walk-home-gardens-{name}"
                    / "data/aetherfall/settings.txt").read_text().splitlines()

        for name in UNTIMED_RUNS + TIMED_RUNS:
            self.assertIn("game.gfx_home_look = off", settings_of(name), name)
            self.assertNotIn("game.gfx_aa = taa", settings_of(name), name)
        for name in GOLDEN_RUNS:
            self.assertIn("game.gfx_home_look = on", settings_of(name), name)
            self.assertIn("game.gfx_aa = taa", settings_of(name), name)

    def test_a_plain_run_that_was_not_drawn_in_plain_light_fails(self):
        for name, fault in (("gpu-off", "lit"), ("gpu-low", "lit"), ("gpu-high", "lightless")):
            with self.subTest(run=name, fault=fault):
                self.assert_breaks_the_timing(name, f"{fault}-{name}",
                                              f"run {name} was not drawn in plain light")

    def test_the_two_off_runs_stills_are_compared_without_a_tolerance_for_crawl(self):
        self.walk_through(crawl={"gpu-off-again": 0.0005})
        self.assert_fails("", "the two Off runs did not reach the same nearer view",
                          crawl={"gpu-off-again": 0.004})

    def test_the_cover_times_with_and_without_the_gardens_stand_side_by_side(self):
        run = self.walk_through()
        for moment in ("launch", "return from battle"):
            self.assertIn(f"cover at {moment}: Off 100 ms, High 150 ms", run.stdout)

    def test_a_release_that_does_not_fit_the_city_stops_before_any_game_runs(self):
        shutil.copy(self.gardens / "flowering.json", self.gardens / "notes.json")
        run = self.walk()
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("does not fit the city", run.stderr)
        self.assertFalse((self.tree / "calls").exists())


def the_walks_judge():
    """The walk's judging functions, loaded without judging anything."""
    source = re.findall(r"<<'PY'\n(.*?)\nPY\n", WALK.read_text(), re.DOTALL)[-1]
    names = {"__name__": "judge"}
    exec(compile(source, str(WALK), "exec"), names)
    return names


class TheWalksViews(unittest.TestCase):
    def test_the_judged_views_are_the_games_stops(self):
        stops = INPUT_RS.read_text()
        for stop, view in (("rc-80-west-edge-lodge", "grove"), ("site-21-north-rotunda", "orchard")):
            found = re.search(rf'"{stop}",\s*\[(-?\d+)\., (-?\d+)\.\],\s*\[(-?\d+)\., (-?\d+)\.\]',
                              stops)
            self.assertIsNotNone(found, stop)
            east, south, yaw, pitch = map(int, found.groups())
            focus, known_yaw, known_pitch, _ = VIEWS[view]
            self.assertEqual((focus, known_yaw, known_pitch), ((east, south), yaw, pitch), stop)


class TheTimedViewsFrames(unittest.TestCase):
    """Which traced frames count for a view, from a log and a trace written by hand."""

    TRACE_START = 1_750_000_000.0
    # The wall-clock second, after the trace's start, of each "City names" line.
    MARKS = ((8, "Hidden"), (10, "Shown"), (11, "Hidden"), (20, "Shown"), (21, "Hidden"),
             (25, "Shown"), (26, "Hidden"), (35, "Shown"), (36, "Hidden"))

    def log(self):
        def line(at, text):
            stamp = datetime.fromtimestamp(self.TRACE_START + at, timezone.utc)
            return f"{stamp:%Y-%m-%dT%H:%M:%S.%fZ}  INFO aetherfall: {text}\n"

        marks = "".join(line(at, f"City names: {names}") for at, names in self.MARKS)
        return (line(4, "Home view: live Home at tick 1800 hash 0") + marks
                + line(40, "Home 1800: saved save.ron hash 0"))

    def test_frames_of_the_camera_moving_and_of_the_other_view_are_never_counted(self):
        # A frame every quarter second: 11 to 20 is the opening, 26 to 35 the nearer view, the
        # wheel turns at 22 and everything else is some other picture.
        def shown(at):
            return 1.0 if 11.5 <= at <= 19.75 else 2.0 if 26.5 <= at <= 34.75 else 900.0

        rows = [(quarter / 4, shown(quarter / 4)) for quarter in range(16, 161)]
        judge, log = the_walks_judge(), self.log()
        frames = judge["view_frames"](judge["view_spans"]("gpu-high", log),
                                      judge["trace_start_s"]("gpu-high", log, rows), rows)
        self.assertEqual(frames, {"opening": [1.0] * 34, "nearer": [2.0] * 34})


class TheGoldenPlants(unittest.TestCase):
    """The golden light's plant proof on pictures made by hand, where the new plants stand partly
    where the old ones stood, as in the game."""

    OLD, NEW = (0, 0, 40, 40), (20, 0, 60, 40)

    def picture(self, run, size, *blocks):
        image = Image.new("RGB", size, (90, 90, 90))
        scale = size[0] // 100
        for box, colour in blocks:
            ImageDraw.Draw(image).rectangle([side * scale for side in box], fill=colour)
        folder = self.base / f"walk-home-gardens-{run}"
        folder.mkdir(exist_ok=True)
        image.save(folder / f"home-gardens-{run}-opening.png")

    def test_old_trees_that_are_gone_do_not_stand_for_new_plants(self):
        judge = the_walks_judge()
        old, new = (self.OLD, (200, 40, 40)), (self.NEW, (40, 200, 40))
        with tempfile.TemporaryDirectory() as scratch:
            self.base = judge["base"] = Path(scratch)
            self.picture("off", (100, 100), old)
            self.picture("bare", (100, 100))
            self.picture("high", (100, 100), new)
            self.picture("gpu-off-golden", (200, 200), old)
            self.picture("gpu-high-golden", (200, 200), new)
            judge["require_golden_plants"]("gpu-off-golden", "gpu-high-golden")
            self.picture("gpu-high-golden", (200, 200))
            with self.assertRaisesRegex(judge["WalkFailure"], "are missing"):
                judge["require_golden_plants"]("gpu-off-golden", "gpu-high-golden")


class TheCardsClock(unittest.TestCase):
    """The clock rules on samples written by hand."""

    def setUp(self):
        self.judge = the_walks_judge()

    def doubt(self, *clocks):
        card = self.judge["CardClock"]
        return self.judge["clock_doubt"]([card(*clock) for clock in clocks])

    def test_clocks_up_to_3_percent_apart_are_compared(self):
        self.assertIsNone(self.doubt((1000, 7001), (1030, 7001), (1015, 7001)))
        self.assertIsNotNone(self.doubt((1000, 7001), (1031, 7001)))

    def test_the_clock_of_a_span_is_the_median_of_the_samples_inside_it(self):
        sample = self.judge["CardSample"]
        samples = [sample(at / 2, 2000 if at % 4 else 1000, 7001, 900) for at in range(40)]
        outside = [sample(30.0, 9999, 810, 900)]
        self.assertEqual(self.judge["clock_over"](samples + outside, 2.0, 10.0), (2000, 7001))
        self.assertIsNone(self.judge["clock_over"](samples[::4], 2.0, 10.0))

    def clock_without(self, *silent):
        """The clock of the span from 2 to 10 s, sampled twice a second except in the silent
        stretches, each open at both ends."""
        sample = self.judge["CardSample"]
        samples = [sample(at / 2, 1800, 7001, 900) for at in range(40)
                   if not any(start < at / 2 < end for start, end in silent)]
        return self.judge["clock_over"](samples, 2.0, 10.0)

    def test_the_samples_must_cover_the_whole_span_without_a_gap_over_a_second(self):
        for where, second, longer in (
            ("in the middle", (5.0, 6.0), (5.0, 6.5)),
            ("at the start", (1.0, 3.0), (1.0, 3.5)),
            ("at the end", (9.0, 11.0), (8.5, 11.0)),
        ):
            with self.subTest(where=where):
                self.assertEqual(self.clock_without(second), (1800, 7001))
                self.assertIsNone(self.clock_without(longer))

    def test_lines_cut_short_or_without_numbers_are_no_samples(self):
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "card.csv"
            path.write_text("2026/12/22 10:00:00.000, [N/A], 7001, 900\n"
                            "2026/12/22 10:00:00.500, 1800, 7001, 900\n"
                            "2026/12/22 10:00:01.000, 1800, 7001, 9")
            samples = self.judge["card_samples"](path)
        self.assertEqual([sample[1:] for sample in samples], [(1800, 7001, 900)])


class TheWalkOnTheInstalledCity(unittest.TestCase):
    def test_the_tally_wall_pick_hits_the_wall_from_the_opening_focus(self):
        # Skips, saying so, when the installed city is not there.
        import test_city_label_distribution as mirror

        table, heights, parts = mirror.installed()
        _, solids = mirror.geometry(table)
        focus = mirror.focus_at(heights, 0, 200)
        project = mirror.plots.opening_camera((1280, 720), 2400, focus)
        pick = re.search(r"scroll:-36 sleep:1 at:(\d+):(\d+) ", WALK.read_text())
        self.assertIsNotNone(pick)
        x, y = map(int, pick.groups())
        for dx, dy in product((-2, 0, 2), repeat=2):
            hit = mirror.first(project.ray(x + dx, y + dy), solids)
            self.assertEqual(hit and hit.owner, "tally_wall", (dx, dy, hit))

    def test_the_installed_plants_stand_in_both_judged_views(self):
        release = Path.home() / ".local/share/aetherfall/release-2c4e6706-r7-map38-ktx2"
        if not (release / "gardens/garden-layout.json").is_file():
            self.skipTest(f"the installed gardens are not at {release}")
        judge = the_walks_judge()
        layout_files = city_projection.read_layout(release / "city")
        roofs = city_projection.roofs(layout_files.table)
        plants = json.loads((release / "gardens/garden-layout.json").read_bytes())["plants"]
        for view in VIEWS:
            with self.subTest(view=view):
                camera = judge["view_camera"](layout_files, view)
                windows = judge["windows_of"](camera, roofs, plants)
                self.assertEqual(len(windows), judge["PLACED_PLANTS"])


# Most of a case's time is spent in the walk's own processes, and every case builds a scratch tree of
# its own, so they can run side by side.
CASES_AT_ONCE = 8


def cases_of(suite):
    for test in suite:
        yield from cases_of(test) if isinstance(test, unittest.TestSuite) else (test,)


def run_apart(case):
    result = unittest.TestResult()
    case.run(result)
    return result


class AtOnce(unittest.TestSuite):
    """Runs its cases side by side, each into a result of its own, and gathers them."""

    def run(self, result, debug=False):
        with ThreadPoolExecutor(CASES_AT_ONCE) as pool:
            for apart in pool.map(run_apart, self):
                result.testsRun += apart.testsRun
                for outcome in ("errors", "failures", "skipped", "unexpectedSuccesses"):
                    getattr(result, outcome).extend(getattr(apart, outcome))
        return result


def load_tests(loader, tests, pattern):
    return AtOnce(cases_of(tests))


if __name__ == "__main__":
    unittest.main()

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
# The timed runs in order: Off and High at each size, the geometry-only "bare" at the first.
TIMED_RUNS = (("gpu-off", "1280x720"), ("gpu-high", "1280x720"), ("gpu-bare", "1280x720"),
              ("gpu-off-again", "1280x720"), ("gpu-off-1440", "2560x1440"),
              ("gpu-high-1440", "2560x1440"), ("gpu-off-again-1440", "2560x1440"))
# The runs under the golden light, after the judged ones.
GOLDEN_RUNS = (("gpu-off-golden-1440", "2560x1440"), ("gpu-high-golden-1440", "2560x1440"))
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
if fault == f"walker-{run}" or (fault, run) == ("gpu-over-and-broken-1440", "gpu-off-1440"):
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
    if fault != "no-fit-line":
        lines.append(f"Home gardens: fitted plants={count} replaced=1 omitted=1 "
                     "mesh_bytes=10 texture_bytes=20")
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

wheel_missed = fault == "wheel-missed" and run == "gpu-off" or fault == f"wheel-missed-{run}"

# A timed run is played step by step against a clock: the game logs what the keys do at their
# times, and every frame is traced with the GPU time of what it shows.
timed = run.startswith("gpu-")
golden = "golden" in run
big = run.endswith("-1440")
size = "2560x1440" if big else "1280x720"
assert value("-S") == size and stored.get("display.size") == size, "the run's size"
TRACE_START = 1_750_000_000.0  # the wall second at which the trace's elapsed_s was 0
FIRST_FRAME_S = 4.0
# What the private display takes for a frame at each size.
FRAME_S = 0.060 if big else 0.017
BASE_MS = {"opening": {"off": 4.0, "bare": 4.4, "high": 5.0},
           "nearer": {"off": 4.5, "bare": 5.0, "high": 5.7}}
# What the card does in a run unless the test says otherwise: the graphics and memory clock in MHz,
# a sample every half second, and (with "ms") a frame's GPU time in both views.
card = {"mhz": 1800, "mem": 7001, "every": 0.5} | json.loads(os.environ["CARD"]).get(run, {})
MOVING_MS, NAMES_SHOWN_MS = 500.0, 300.0
kind_of_run = "high" if "high" in run else "bare" if "bare" in run else "off"


def gpu_ms(view):
    """A frame's GPU time in a view at rest; the second size costs 4 ms more in every run."""
    if "ms" in card:
        return card["ms"]
    off = BASE_MS[view]["off"]
    ms = BASE_MS[view][kind_of_run]
    if (fault, run) == ("gpu-over", "gpu-high") or (fault, run) == ("gpu-over-1440", "gpu-high-1440"):
        ms = off + 3
    if (fault, run, view) == ("gpu-over-nearer", "gpu-high", "nearer"):
        ms = off + 3
    if (fault, run) == ("gpu-over-and-broken-1440", "gpu-high"):
        ms = off + 3
    if (fault, run) == ("gpu-cheap", "gpu-high"):
        ms = 1.0
    if fault == "off-unsteady":
        ms = {"gpu-off": 2.0, "gpu-high": 40.0, "gpu-off-again": 30.0}.get(run, ms)
    if (fault, run) == ("off-within-noise", "gpu-off-again"):
        ms = off + 0.3
    if (fault, run) == ("off-unsteady-1440", "gpu-off-again-1440"):
        ms = off + 3
    if (fault, run) == ("golden-over", "gpu-high-golden-1440"):
        ms = off + 3
    # The golden light costs 2 ms in every run that draws it.
    return (ms + 4 if big else ms) + (2 if golden else 0)


def stamp(elapsed):
    at = datetime.fromtimestamp(TRACE_START + elapsed, timezone.utc)
    return at.strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def play_timed():
    """game.log, frames.csv and gpu.csv of a timed run, from its steps."""
    events = [(FIRST_FRAME_S, line) for line in log]
    events.append((FIRST_FRAME_S, "Home view: live Home at tick 1800 hash 43696610d6c33818"))
    frame_s = 0.1 if fault == f"slow-frames-{run}" else FRAME_S
    rows, elapsed, view, names, seen = [], FIRST_FRAME_S, "opening", True, 0
    changed_at, arrives_at = FIRST_FRAME_S, FIRST_FRAME_S

    def frames(seconds):
        nonlocal elapsed
        for _ in range(max(1, round(seconds / frame_s))):
            ms = MOVING_MS if elapsed < arrives_at else NAMES_SHOWN_MS if names else gpu_ms(view)
            rows.append((elapsed, ms))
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
            changed_at, arrives_at = elapsed, elapsed + 0.7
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
    write_card_plan(elapsed)


def write_card_plan(until):
    """What the fake nvidia-smi writes when the walk stops it, the last line cut short."""
    every = card["every"]
    count = int((until - FIRST_FRAME_S) / every) if every else 0
    lines = []
    for index in range(count):
        at = datetime.fromtimestamp(TRACE_START + FIRST_FRAME_S + index * every)
        lines.append(f"{at:%Y/%m/%d %H:%M:%S.%f}"[:-3] + f", {card['mhz']}, {card['mem']}\n")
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


# The share of a run's nearer still that differs from other runs': what TAA's crawl leaves under the
# golden light, unless the test says otherwise for a run.
CRAWL = json.loads(os.environ["CRAWL"])


def crawl_share(shot):
    if shot == "nearer" and run in CRAWL:
        return CRAWL[run]
    return 0.004 if run == "gpu-high-golden-1440" else 0


def draw_new_plants(draw, shot, shift):
    view = "grove" if shot in ("grove", "grove-still", "move-a", "move-b") else shot
    if view not in VIEWS:
        draw.rectangle((600 + shift, 100, 900 + shift, 500), fill=(40, 200, 40))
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
    if shot == "return" and old_on_return:
        old, new = True, False
    image = Image.new("RGB", (1280, 720), (90, 90, 90))
    draw = ImageDraw.Draw(image)
    if old:
        draw.rectangle((100, 100, 500, 250), fill=(200, 40, 40))
    if new:
        moves = shot == "move-b" and not reduced and fault != "no-wind"
        draw_new_plants(draw, shot, 12 if moves else 0)
    if shot == "grove-still" and fault == "still-moves":
        draw.rectangle((1100, 100, 1250, 300), fill=(255, 255, 255))
    if shot == "return" and fault == "return-differs":
        draw.rectangle((1100, 400, 1250, 600), fill=(255, 255, 255))
    if run == "off-line" and fault == "off-differs":
        draw.rectangle((700, 100, 900, 300), fill=(255, 255, 255))
    if shot == "nearer" and not wheel_missed:
        # With one notch lost the camera stays farther, and more than half the picture shows it.
        across = 576 if fault == f"lost-notch-{run}" else 1280
        draw.rectangle((0, 0, across - 1, 719), fill=(40, 40, 200))
    if (rows_crawling := round(720 * crawl_share(shot))):
        draw.rectangle((0, 0, 1279, rows_crawling - 1), fill=(255, 255, 255))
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
SAMPLER_QUERY = ("-i 0 --query-gpu=timestamp,clocks.gr,clocks.mem "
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
             budget=None):
        inherited = {key: value for key, value in os.environ.items()
                     if key != "AETHERFALL_GARDENS_BUDGET"}
        asked = {} if budget is None else {"AETHERFALL_GARDENS_BUDGET": budget}
        environment = inherited | asked | {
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

    def assert_breaks_the_timing(self, name, fault, message):
        """A broken run of the judged size gives no verdict. One of the reported size fails the walk
        only after the judged size's numbers and verdicts. The failure names the size."""
        run = self.assert_fails(fault, message)
        size = dict(TIMED_RUNS)[name]
        self.assertIn(f"at {size}: ", run.stderr, fault)
        self.assertNotIn("golden light 2560x1440", run.stdout, fault)
        if size == "1280x720":
            self.assertNotIn("Gardens budget", run.stdout, fault)
        else:
            for view in ("opening", "nearer"):
                self.assertIn(f"gpu 1280x720 {view} split: ", run.stdout, fault)
                self.assertIn(f"Gardens budget 1280x720 {view} PASS", run.stdout, fault)
            self.assertNotIn(f"Gardens budget {size}", run.stdout, fault)

    def release_snapshot(self):
        return sorted((path.relative_to(self.installed).as_posix(), path.read_bytes())
                      for path in self.installed.rglob("*") if path.is_file())

    def test_a_working_game_passes_and_the_release_is_only_read(self):
        before = self.release_snapshot()
        run = self.walk()
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn(f"Home gardens: fitted plants={len(self.plants)} replaced=1 omitted=1",
                      run.stdout)
        for view in VIEWS:
            self.assertRegex(run.stdout, rf"placement {view}: (\d+) of \1 projected plants show")
        for line in (
            "gpu 1280x720 opening: Off 4.00 ms (p90 4.00, ",
            "gpu 1280x720 nearer: Off 4.50 ms (p90 4.50, ",
            "gpu 2560x1440 opening: Off 8.00 ms (p90 8.00, ",
            "gpu 2560x1440 nearer: Off 8.50 ms (p90 8.50, ",
            "gpu 1280x720 opening split: new geometry less the old plants 0.40 ms (bare less Off), "
            "drawing the new plants' surfaces 0.60 ms (High less bare)",
            "gpu 1280x720 nearer split: new geometry less the old plants 0.50 ms (bare less Off), "
            "drawing the new plants' surfaces 0.70 ms (High less bare)",
            "Gardens budget 1280x720 opening PASS: the gardens cost 1.00 ms of the 1.5 ms budget",
            "Gardens budget 1280x720 nearer PASS: the gardens cost 1.20 ms of the 1.5 ms budget",
            "Gardens budget 2560x1440 opening PASS: the gardens cost 1.00 ms of the 1.5 ms budget "
            "(reported, not judged)",
            "Gardens budget 2560x1440 nearer PASS: the gardens cost 1.20 ms of the 1.5 ms budget "
            "(reported, not judged)",
        ):
            self.assertIn(line, run.stdout)
        self.assertRegex(run.stdout, r"High 5\.00 ms \(p90 5\.00, \d{3} frames, 1800/7001 MHz, "
                                     r"3\.50 ms at 2572 MHz\)")
        self.assertRegex(run.stdout, r"bare 4\.40 ms \(p90 4\.40, \d{3} frames, 1800/7001 MHz, "
                                     r"3\.08 ms at 2572 MHz\)")
        for name, _ in TIMED_RUNS + GOLDEN_RUNS:
            stills = sorted(path.name for path in
                            (self.tree / f"target/playtest/walk-home-gardens-{name}").glob("*.png"))
            self.assertEqual(stills, [f"home-gardens-{name}-nearer.png",
                                      f"home-gardens-{name}-opening.png"])
        self.assertEqual(self.release_snapshot(), before)
        self.assertFalse((self.tree / "target/playtest/walk-home-gardens-releases").exists())
        self.assertEqual(self.runs(), [
            f"{name} 1280x720 {'moving' if name.endswith('-motion') else 'reduced'}"
            for name in UNTIMED_RUNS
        ] + [f"{name} {size} reduced" for name, size in TIMED_RUNS + GOLDEN_RUNS])

    def test_rows_after_gardens_leave_the_keyboard_path_alone(self):
        run = self.walk(rows_after_steam="another-row")
        self.assertEqual(run.returncode, 0, run.stderr)
        for quality in ("low", "high"):
            settings = (self.tree / f"target/playtest/walk-home-gardens-{quality}"
                        / "data/aetherfall/settings.txt").read_text()
            self.assertIn(f"game.gardens = {quality}", settings)
            self.assertIn("game.steam = off", settings)
            self.assertNotIn("another-row", settings)

    def test_a_second_run_replaces_the_stand_in_releases_and_leaves_the_installed_one(self):
        self.assertEqual(self.walk().returncode, 0)
        before = self.release_snapshot()
        run = self.walk()
        self.assertEqual(run.returncode, 0, run.stderr)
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
            ("gpu-over", "Gardens budget 1280x720 opening FAIL: the gardens cost 3.00 ms, "
                         "over the 1.5 ms budget"),
            ("wheel-missed", "the wheel did not reach the Table"),
            ("error-high", "an error or a panic"),
            ("walker-bare", "Dark Factory walk bare failed"),
        ):
            with self.subTest(fault=fault):
                self.assert_fails(fault, message)

    def test_a_timed_run_without_the_gardens_it_should_have_fails(self):
        # Refused gardens cost nothing, which must not read as a kept budget.
        faults = [("gpu-high", "unfitted", "run gpu-high did not log exactly once"),
                  ("gpu-off", "refused", "the gardens were touched with Gardens Off in run gpu-off")]
        for name, _ in TIMED_RUNS:
            if "off" in name:
                faults.append((name, "touched",
                               f"the gardens were touched with Gardens Off in run {name}"))
            else:
                faults.append((name, "refused", f"the gardens were refused in run {name}"))
        for name, kind, message in faults:
            with self.subTest(run=name, fault=kind):
                self.assert_breaks_the_timing(name, f"{kind}-{name}", message)

    def test_an_error_in_a_timed_run_fails(self):
        for name, _ in TIMED_RUNS:
            with self.subTest(run=name):
                self.assert_breaks_the_timing(name, f"error-{name}", "an error or a panic")

    def test_a_timed_run_that_breaks_off_fails_the_walk_and_names_its_size(self):
        for name, fault, message in (
            ("gpu-high", "walker-gpu-high", "Dark Factory walk gpu-high failed"),
            ("gpu-off-1440", "walker-gpu-off-1440", "Dark Factory walk gpu-off-1440 failed"),
            ("gpu-off-again-1440", "walker-gpu-off-again-1440",
             "Dark Factory walk gpu-off-again-1440 failed"),
            ("gpu-high-1440", "extra-mark-gpu-high-1440", "cannot tell its views apart"),
        ):
            with self.subTest(fault=fault):
                self.assert_breaks_the_timing(name, fault, message)

    def test_a_timed_run_in_the_wrong_window_or_with_a_still_of_another_size_fails(self):
        for name, size in (("gpu-off", "1280x720"), ("gpu-high-1440", "2560x1440")):
            for fault, message in (
                ("wrong-window", f"run {name} did not run in a {size} window"),
                ("wrong-still", f"the nearer still of run {name} is 640x360, not {size}"),
            ):
                with self.subTest(run=name, fault=fault):
                    self.assert_breaks_the_timing(name, f"{fault}-{name}", message)

    def test_a_wheel_notch_lost_in_an_off_run_fails(self):
        # The picture still differs from the opening: only the other Off run shows the loss.
        for name in ("gpu-off", "gpu-off-again", "gpu-off-1440", "gpu-off-again-1440"):
            with self.subTest(run=name):
                self.assert_breaks_the_timing(name, f"lost-notch-{name}",
                                              "the two Off runs did not reach the same nearer view")

    def test_a_broken_2560x1440_run_keeps_the_judged_failure_in_the_message(self):
        run = self.assert_fails("gpu-over-and-broken-1440", "Dark Factory walk gpu-off-1440 failed")
        self.assertIn("Gardens budget 1280x720 opening FAIL", run.stderr)

    def test_a_disturbed_gpu_timing_is_inconclusive_and_never_over_budget(self):
        for fault, message in (
            ("gpu-cheap", "High measured -3.00 ms against Off, below -0.3 ms"),
            ("off-unsteady", "the two Off medians differ by 28.00 ms, more than 0.3 ms"),
        ):
            with self.subTest(fault=fault):
                run = self.assert_fails(fault, "Gardens budget 1280x720 opening HOLD: inconclusive")
                self.assertIn(message, run.stderr)
                self.assertNotIn("over the 1.5 ms budget", run.stdout + run.stderr)

    def test_off_medians_0_3_ms_apart_are_still_measured(self):
        run = self.walk("off-within-noise")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("1280x720 opening PASS: the gardens cost 0.85 ms of the 1.5 ms budget",
                      run.stdout)

    def assert_not_measured(self, run, why):
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(run.stdout.splitlines()[-1],
                         f"home-gardens: THE GARDENS BUDGET WAS NOT MEASURED ({why}); "
                         "this is no pass of it.")

    def test_a_measured_budget_is_passed_in_both_modes_without_a_word_of_doubt(self):
        for budget in (None, "required"):
            with self.subTest(budget=budget):
                run = self.walk(budget=budget)
                self.assertEqual(run.returncode, 0, run.stderr)
                self.assertIn("Gardens budget 1280x720 nearer PASS", run.stdout)
                self.assertNotIn("NOT MEASURED", run.stdout)

    def test_a_failure_at_matching_clocks_fails_both_modes(self):
        for budget in (None, "required"):
            with self.subTest(budget=budget):
                self.assert_fails("gpu-over", "1280x720 opening FAIL", budget=budget)

    def test_a_broken_or_disturbed_run_fails_without_the_budget_being_required_too(self):
        for options, message in (
            ({"fault": "off-unsteady"}, "the two Off medians differ"),
            ({"fault": "slow-frames-gpu-high"}, "a run has only"),
            ({"card": {"gpu-high": {"every": 0}}}, "a run has no clock samples"),
            # Too few frames are a broken run, whatever the clocks say on top.
            ({"fault": "slow-frames-gpu-high", "card": {"gpu-high": {"mhz": 870}}},
             "a run has only"),
        ):
            with self.subTest(options=options):
                run = self.walk(**options)
                self.assertNotEqual(run.returncode, 0, run.stdout)
                self.assertIn(message, run.stderr)
                self.assertNotIn("NOT MEASURED", run.stdout)

    def test_a_shared_gpu_is_not_measured_and_fails_a_required_budget(self):
        self.assert_not_measured(self.walk(slots="3"), "the walk does not have the GPU to itself")
        run = self.walk(slots="3", budget="required")
        self.assertNotEqual(run.returncode, 0, run.stdout)
        self.assertIn("the budget is required, and the walk does not have the GPU to itself",
                      run.stderr)

    def test_an_unknown_budget_mode_is_refused_before_any_game_runs(self):
        for value in ("", "yes", "Required", "optional"):
            with self.subTest(value=value):
                run = self.walk(budget=value)
                self.assertNotEqual(run.returncode, 0, run.stdout)
                self.assertIn(f"AETHERFALL_GARDENS_BUDGET is '{value}'", run.stderr)
                self.assertFalse((self.tree / "calls").exists())

    def test_the_golden_light_is_timed_and_printed_with_its_clocks(self):
        run = self.walk(card={"gpu-high-golden-1440": {"mhz": 1836}})
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("golden light 2560x1440 opening: Off 10.00 ms (p90 10.00, ", run.stdout)
        self.assertRegex(run.stdout, r"golden light 2560x1440 opening: Off .*, 1800/7001 MHz, .*"
                                     r"High 11\.00 ms \(p90 11\.00, \d{3} frames, 1836/7001 MHz, "
                                     r"7\.85 ms at 2572 MHz\), High less Off 1\.00 ms "
                                     r"\(reported, not judged\)")
        self.assertIn("golden light 2560x1440 nearer: Off 10.50 ms", run.stdout)

    def test_neither_a_high_cost_nor_a_hold_under_the_golden_light_fails_a_walk(self):
        for options, words in (
            ({"fault": "golden-over"}, "High less Off 3.00 ms (reported"),
            ({"card": {"gpu-high-golden-1440": {"mhz": 870}}}, "(HOLD: estimate at 2572 MHz)"),
            ({"card": {"gpu-high-golden-1440": {"every": 0}}},
             "High less Off HOLD: a run has no clock samples"),
            ({"fault": "slow-frames-gpu-high-golden-1440"}, "High less Off 1.00 ms (reported"),
        ):
            for budget in (None, "required"):
                with self.subTest(options=options, budget=budget):
                    run = self.walk(budget=budget, **options)
                    self.assertEqual(run.returncode, 0, run.stderr)
                    self.assertIn(words, run.stdout)
                    self.assertNotIn("NOT MEASURED", run.stdout)

    def test_a_broken_golden_light_run_fails_the_walk_after_the_judged_lines(self):
        for fault, message in (
            ("dark-gpu-high-golden-1440", "run gpu-high-golden-1440 did not draw the golden light"),
            ("lightless-gpu-off-golden-1440",
             "run gpu-off-golden-1440 did not draw the golden light"),
            ("walker-gpu-high-golden-1440", "Dark Factory walk gpu-high-golden-1440 failed"),
            ("refused-gpu-high-golden-1440", "were refused in run gpu-high-golden-1440"),
            ("wheel-missed-gpu-high-golden-1440", "the wheel did not reach the Table"),
        ):
            with self.subTest(fault=fault):
                run = self.assert_fails(fault, "under the golden light: ")
                self.assertIn(message, run.stderr)
                self.assertIn("Gardens budget 1280x720 nearer PASS", run.stdout)
                self.assertIn("Gardens budget 2560x1440 nearer PASS", run.stdout)

    def test_a_broken_golden_light_run_keeps_the_held_views_in_the_message(self):
        run = self.walk("walker-gpu-off-golden-1440", card={"gpu-high": {"mhz": 870}})
        self.assertNotEqual(run.returncode, 0, run.stdout)
        self.assertIn("Gardens budget 1280x720 opening HOLD", run.stderr)

    def test_the_golden_wheel_has_to_move_more_than_taa_crawls(self):
        fault = "wheel-missed-gpu-high-golden-1440"
        self.assert_fails(fault, "the wheel did not reach the Table",
                          crawl={"gpu-high-golden-1440": 0.09})
        run = self.walk(fault, crawl={"gpu-high-golden-1440": 0.11})
        self.assertEqual(run.returncode, 0, run.stderr)

    def test_a_view_over_budget_only_two_notches_nearer_fails_the_walk(self):
        run = self.assert_fails("gpu-over-nearer",
                                "Gardens budget 1280x720 nearer FAIL: the gardens cost 3.00 ms")
        self.assertNotIn("opening FAIL", run.stdout + run.stderr)

    def test_over_budget_at_2560x1440_alone_does_not_fail_the_walk(self):
        run = self.walk("gpu-over-1440")
        self.assertEqual(run.returncode, 0, run.stderr)
        for view in ("opening", "nearer"):
            self.assertIn(f"Gardens budget 2560x1440 {view} FAIL: the gardens cost 3.00 ms, over "
                          "the 1.5 ms budget (reported, not judged)", run.stdout)

    def test_disturbed_off_runs_at_2560x1440_are_printed_as_inconclusive(self):
        run = self.walk("off-unsteady-1440")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertRegex(run.stdout, r"Gardens budget 2560x1440 opening HOLD: inconclusive, the two "
                                     r"Off medians differ by 3\.00 ms.*\(reported, not judged\)")

    def test_every_number_is_printed_before_a_budget_failure(self):
        run = self.assert_fails("gpu-over", "1280x720 opening FAIL")
        for size in ("1280x720", "2560x1440"):
            for view in ("opening", "nearer"):
                self.assertIn(f"gpu {size} {view}: Off ", run.stdout)
                self.assertIn(f"Gardens budget {size} {view} ", run.stdout)
        for view in ("opening", "nearer"):
            self.assertIn(f"gpu 1280x720 {view} split: ", run.stdout)

    def test_a_view_with_too_few_frames_is_inconclusive(self):
        self.assert_fails("slow-frames-gpu-high",
                          "1280x720 opening HOLD: inconclusive, a run has only")
        run = self.walk("slow-frames-gpu-high-1440")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("2560x1440 opening HOLD: inconclusive, a run has only", run.stdout)

    def test_a_timed_run_whose_views_cannot_be_told_apart_fails(self):
        for fault, message in (
            ("clock-jump", "cannot tie the trace to the log"),
            ("no-save-line", "cannot tie the trace to the log"),
            ("extra-mark-gpu-high", "cannot tell its views apart"),
        ):
            with self.subTest(fault=fault):
                run = self.assert_fails(fault, message)
                self.assertNotIn("Gardens budget", run.stdout)

    def test_the_gpu_is_left_alone_when_other_walks_share_it(self):
        run = self.walk("gpu-over", slots="3")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("GPU not measured, the walk does not have it to itself", run.stdout)
        self.assertFalse([call for call in self.runs() if call.startswith("gpu-")])

    def test_a_walk_with_the_gpu_to_itself_is_measured_whatever_the_slots(self):
        run = self.walk(slots="3", exclusive="1")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("Gardens budget 1280x720 nearer PASS", run.stdout)

    def assert_held(self, card, *messages):
        """A HOLD for the card's clock at the judged size is neither a PASS nor a FAIL: it fails a
        walk that requires the budget, and any other says in its last line that it was not measured."""
        run = self.walk(card=card)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("Gardens budget 1280x720 opening HOLD: inconclusive", run.stdout)
        self.assertNotRegex(run.stdout, r"Gardens budget 1280x720 opening (PASS|FAIL)")
        self.assertRegex(run.stdout.splitlines()[-1],
                         r"BUDGET WAS NOT MEASURED \(HOLD for the card's clock at 1280x720, view "
                         r"opening and nearer\); this is no pass of it")
        for message in messages:
            self.assertIn(message, run.stdout)
        required = self.walk(card=card, budget="required")
        self.assertNotEqual(required.returncode, 0, required.stdout)
        self.assertIn("Gardens budget 1280x720 opening HOLD: inconclusive", required.stderr)
        self.assertNotIn("NOT MEASURED", required.stdout)

    def test_the_same_work_at_different_clocks_is_held_and_costs_about_nothing(self):
        # 2 ms of work at 2572 MHz takes longer on the lightly loaded Off runs' card.
        slow, fast = ({"mhz": mhz, "ms": 2 * 2572 / mhz} for mhz in (870, 1762))
        self.assert_held({"gpu-off": slow, "gpu-off-again": slow, "gpu-high": fast},
                         "the graphics clocks, 870 to 1762 MHz, are more than 3% apart; estimate "
                         "at 2572 MHz: the gardens cost 0.00 ms of the 1.5 ms budget",
                         "High less Off 0.00 ms (HOLD: estimate at 2572 MHz)",
                         "870/7001 MHz, 2.00 ms at 2572 MHz")

    def test_a_cost_hidden_by_a_clock_difference_shows_in_the_estimate(self):
        off, high = {"mhz": 870, "ms": 4.0}, {"mhz": 1762, "ms": 4.0}
        self.assert_held({"gpu-off": off, "gpu-off-again": off, "gpu-high": high},
                         "estimate at 2572 MHz: the gardens cost 1.39 ms",
                         "Off difference 0.00 ms, High less Off 1.39 ms (HOLD: estimate")

    def test_clocks_2_percent_apart_are_judged_and_4_percent_apart_are_not(self):
        run = self.walk(card={"gpu-high": {"mhz": 1836}})
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("1280x720 opening PASS: the gardens cost 1.00 ms", run.stdout)
        self.assertIn("High less Off 1.00 ms\n", run.stdout)
        self.assert_held({"gpu-high": {"mhz": 1872}}, "1800 to 1872 MHz, are more than 3% apart")

    def test_the_two_off_runs_are_not_compared_across_clocks(self):
        self.assert_held({"gpu-off-again": {"mhz": 1872, "ms": 4.0}},
                         "Off difference 0.11 ms (HOLD: estimate at 2572 MHz)")

    def test_a_memory_clock_of_another_step_is_held(self):
        self.assert_held({"gpu-high": {"mem": 810}}, "the memory clocks, 810 and 7001 MHz, differ")

    def test_a_run_without_clock_samples_is_held_and_fails_the_walk(self):
        # No samples at all, and one every two seconds, as the walker's own log has.
        for every in (0, 2):
            with self.subTest(every=every):
                run = self.walk(card={"gpu-high": {"every": every}})
                self.assertNotEqual(run.returncode, 0, run.stdout)
                self.assertIn("Gardens budget 1280x720 opening HOLD: inconclusive", run.stderr)
                self.assertNotIn("the gardens cost", run.stderr)
                for message in ("a run has no clock samples, or fewer than one a second",
                                "High 5.00 ms (p90 5.00, ", "clock not recorded",
                                "High less Off HOLD: a run has no clock samples",
                                "split: HOLD: a run has no clock samples"):
                    self.assertIn(message, run.stdout)

    def test_a_sample_a_second_is_enough(self):
        run = self.walk(card={"gpu-high": {"every": 1}})
        self.assertEqual(run.returncode, 0, run.stderr)

    def test_a_held_2560x1440_view_is_reported_and_does_not_fail_the_walk(self):
        run = self.walk(card={"gpu-high-1440": {"every": 0}})
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertRegex(run.stdout, r"Gardens budget 2560x1440 opening HOLD: inconclusive, a run has "
                                     r"no clock samples.*\(reported, not judged\)")

    def test_the_split_is_an_estimate_when_the_bare_run_ran_at_another_clock(self):
        run = self.walk(card={"gpu-bare": {"mhz": 1300}})
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("1280x720 opening PASS", run.stdout)
        # 4.4 ms at 1300 MHz is 2.22 ms at 2572, less than Off's 2.80.
        self.assertIn("opening split: new geometry less the old plants -0.58 ms (bare less Off), "
                      "drawing the new plants' surfaces 1.28 ms (High less bare) (HOLD: estimate at "
                      "2572 MHz)", run.stdout)

    def test_each_timed_run_has_the_card_sampled_and_the_sampler_stopped(self):
        run = self.walk()
        self.assertEqual(run.returncode, 0, run.stderr)
        calls = (self.tree / "card-calls").read_text().splitlines()
        self.assertEqual([call.split(" ", 1)[1] for call in calls],
                         [SAMPLER_QUERY] * len(TIMED_RUNS + GOLDEN_RUNS))
        for call in calls:
            with self.assertRaises(ProcessLookupError, msg=call):
                os.kill(int(call.split()[0]), 0)

    def test_only_the_golden_runs_store_the_golden_light_on(self):
        run = self.walk()
        self.assertEqual(run.returncode, 0, run.stderr)
        judged = [name for name, _ in TIMED_RUNS]
        golden = [name for name, _ in GOLDEN_RUNS]
        for names, value in (((*UNTIMED_RUNS, *judged), "off"), (golden, "on")):
            for name in names:
                settings = (self.tree / f"target/playtest/walk-home-gardens-{name}"
                            / "data/aetherfall/settings.txt").read_text()
                self.assertIn(f"game.gfx_home_look = {value}\n", settings, name)
        for size in ("1280x720", "2560x1440"):
            self.assertIn(f"gpu {size}: plain light, the golden light off in every run\n", run.stdout)

    def test_a_judged_run_that_was_not_drawn_in_plain_light_fails(self):
        for name, fault in (("gpu-off", "lit"), ("gpu-bare", "lit"), ("gpu-high-1440", "lit"),
                            ("gpu-high", "lightless")):
            with self.subTest(run=name, fault=fault):
                self.assert_breaks_the_timing(name, f"{fault}-{name}",
                                              f"run {name} was not drawn in plain light")

    def test_the_two_off_runs_stills_are_compared_without_a_tolerance_for_crawl(self):
        run = self.walk(crawl={"gpu-off-again": 0.0005})
        self.assertEqual(run.returncode, 0, run.stderr)
        run = self.walk(crawl={"gpu-off-again": 0.004})
        self.assertIn("the two Off runs did not reach the same nearer view", run.stderr)

    def test_the_cover_times_with_and_without_the_gardens_stand_side_by_side(self):
        run = self.walk()
        self.assertEqual(run.returncode, 0, run.stderr)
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
        samples = [(at / 2, 2000 if at % 4 else 1000, 7001) for at in range(40)]
        outside = [(30.0, 9999, 810)]
        self.assertEqual(self.judge["clock_over"](samples + outside, 2.0, 10.0), (2000, 7001))
        self.assertIsNone(self.judge["clock_over"](samples[::4], 2.0, 10.0))

    def test_lines_cut_short_or_without_numbers_are_no_samples(self):
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "card.csv"
            path.write_text("2026/12/22 10:00:00.000, [N/A], 7001\n"
                            "2026/12/22 10:00:00.500, 1800, 7001\n"
                            "2026/12/22 10:00:01.000, 1800, 70")
            samples = self.judge["card_samples"](path)
        self.assertEqual([sample[1:] for sample in samples], [(1800, 7001)])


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

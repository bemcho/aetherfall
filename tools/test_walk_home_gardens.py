"""Tests for tools/walk_home_gardens.sh with a fake walker that draws what a game would show.

Run: python3 -B tools/test_walk_home_gardens.py"""

from concurrent.futures import ThreadPoolExecutor
from itertools import product
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest

from PIL import Image, ImageDraw

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))
import home_city_projection as city_projection  # noqa: E402
from test_check_garden_layout import City, Release, glb, layout, mapped_glb, plant  # noqa: E402

WALK = TOOLS / "walk_home_gardens.sh"
INPUT_RS = TOOLS.parent / "crates/aetherfall/src/home/input.rs"
TIERS_RS = TOOLS.parent / "crates/aetherfall/src/home/art/gardens/tiers.rs"
PLANTING_RS = TIERS_RS.with_name("planting.rs")
CHECK_LAYOUT = TOOLS / "check_garden_layout.py"
PWQ_JSON = TOOLS.parent / "pwq.json"
# The real walker's own step parser, which refuses a run before the game opens.
FACTORY = Path(os.environ.get("DF_FACTORY") or Path.home() / "Projects/agentic/XPerimental/dark-factory")
WALKER_STEPS = FACTORY / "integrations/roadside/walk/steps.py"

# The two views whose plants the walk looks for: the focus (east, south), the yaw and pitch of the
# game's building stop and the metres from the focus.
VIEWS = {
    "grove": ((-431, -172), -90, 30, 40.0),
    "orchard": ((80, -306), -20, 32, 40.0 / 0.9 ** 12),
}
# The East Exchange stop, where close meshes are looked for, and the height of the test's plants
# there: tall enough for Ultra to draw every one from its close mesh.
EXCHANGE = ((368, 31), 0, 50, 40.0)
EXCHANGE_PLANT_HEIGHT = 20.0
# The species around the views. Not the cypress: at the East Exchange its close mesh has given way.
VIEWED_SPECIES = "dandelion"
# Where the test's plants stand around each focus, in metres east and south.
AROUND = tuple(product((-6, -2, 2, 6), (-4, 0, 4)))
# Every picture run of the walk, in order, with its window and whether things move in it.
PICTURE_RUNS = (
    "off 1280x720 reduced",
    "off-line 1280x720 reduced",
    "low 1280x720 reduced",
    "high 1280x720 reduced",
    "new-player 1280x720 reduced",
    "high-return 1280x720 reduced",
    "bare 1280x720 reduced",
    "absent 1280x720 reduced",
    "off-motion 1280x720 moving",
    "high-motion 1280x720 moving",
    "off-large 2560x1440 reduced",
    "low-large 2560x1440 reduced",
    "high-large 2560x1440 reduced",
    "off-golden 2560x1440 reduced",
    "high-golden 2560x1440 reduced",
)
# The runs that a release with close meshes adds.
ULTRA_RUNS = (
    "ultra 1280x720 reduced",
    "ultra-copies 1280x720 reduced",
    "ultra-large 2560x1440 reduced",
)
LARGE_RUNS = ("off-large", "low-large", "high-large")
GOLDEN_RUNS = ("off-golden", "high-golden")

# The fake reads what the walk set up (the city folder, the gardens beside it, the stored setting
# and the keys pressed) and draws each shot the steps ask for. Old plants, new plants and the
# ground are blocks of colour; in the grove, orchard and East Exchange views each new plant is a
# square where the layout puts it, on the flat test city. At the East Exchange Ultra's plants are lit
# otherwise, and one drawn from a close mesh that is not its detail mesh shows another half.
FAKE_GAME = r'''#!/usr/bin/env python3
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys

from PIL import Image, ImageDraw

args = sys.argv[1:]
value = lambda flag: args[args.index(flag) + 1]
tag, tree, steps = value("-t"), Path(value("-c")), value("-i").split()
run = tag.removeprefix("home-gardens-")
out = tree / "target/playtest" / f"walk-{tag}"
flags = args[args.index("--") + 1:]
reduced = "--reduce-motion" in flags
fault = os.environ.get("FAULT", "")
traced = ["traced"] if "-f" in args[:args.index("--")] else []
with (tree / "calls").open("a") as calls:
    print(run, value("-S"), "reduced" if reduced else "moving", *traced, file=calls)
if fault == f"walker-{run}":
    sys.exit(7)
subprocess.run([sys.executable, "-B", os.environ["WALKER_STEPS"], "names", value("-i")],
               stdout=subprocess.DEVNULL, check=True)

settings = out / "data/aetherfall/settings.txt"
stored = dict(line.split(" = ") for line in settings.read_text().splitlines())
assert stored.get("game.steam") == "off", "plumes would move in the compared pictures"
if run == "auto-switch":
    assert stored["game.gfx_memory"] == "4" and stored["game.gardens"] == "auto"
    assert [s for s in steps if s.startswith(("key:Right:", "key:Left:"))] == ["key:Left:0.1", "key:Right:0.1"]
    assert steps.count("key:Return:0.1") == 2
    fit = "Home gardens: fitted plants=36 replaced=1 omitted=1 mesh_bytes=900"
    auto = ["Home garden preset: 4 GB plants=36 beds=0 detail=1 close=0 far=0",
            fit, "Home gardens: Auto fitted 4 GB detail=1 close=0 far=0"]
    manual = [fit, "Home gardens: Ultra draws the close meshes of 1 species, ranged for 720 lines"]
    if fault == "limited-ultra":
        manual[0] = fit.replace("36", "18")
    if fault == "late-ultra":
        manual.append("Home: garden close mesh unavailable file=species/close/cypress.glb")
    reused = "Home gardens: reusing 3 species models and 1 replacement scenes"
    restored = [] if fault == "no-reuse" else [reused]
    if fault == "lost-model":
        restored = [reused.replace("3 species", "2 species")]
    if fault == "lost-scene":
        restored = [reused.replace("1 replacement", "0 replacement")]
    lines = ["Startup graphics: adapter=test profile=Minimum auto_shadows=1024", *auto,
             "Home shown after 1 ms", reused, *manual, *restored, *auto]
    if fault == "early-map":
        lines.insert(1, "Home camera map: reading 200 parts")
    lines.insert(5, "Home camera map: reading 167 parts")
    if fault == "temporary-map":
        lines.insert(6, "Home camera map: reading 200 parts")
    (out / "game.log").write_text("\n".join(lines))
    for shot in (s.split(":")[1] for s in steps if s.startswith("settle:")):
        green = shot == "full" or (shot == "restored" and fault == "not-restored")
        Image.new("RGB", (1280, 720), "green" if green else "blue").save(out / f"{tag}-{shot}.png")
    sys.exit(0)

profile = fault.title() if fault in ("minimum", "compact", "balanced", "high") else "Full"
if fault.startswith("bad-auto-"):
    profile = "Compact"
default = "high" if profile == "Minimum" else "ultra"
quality = stored.get("game.gardens", default)
# The game draws the golden light only when it is stored on.
lit = stored.get("game.gfx_home_look", "off") == "on" or fault == f"lit-{run}"


def walk_the_game_tab():
    """Moves one selection through the tab's rows as the keys ask; Apply stores what changed."""
    after = os.environ.get("ROWS_AFTER_STEAM", "").split()
    rows = ["golden-light", "sun-shadows", "clouds", "gardens", "steam", *after, "city-stone",
            "news-sources", "news-switch", "apply", "back"]
    choices = ["off", "low", "high", "ultra"]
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
            chosen[row] = min(chosen.get(row, 0) + 1, len(choices) - 1)
        elif step == "key:Return:0.1" and rows[selected] == "apply":
            return {row: choices[index] for row, index in chosen.items()}
    return {}


turned_on_in_game = "shot:settings" in steps
if turned_on_in_game:
    assert quality == "off", "the walk must turn Gardens on through Settings, not seed it"
    applied = walk_the_game_tab()
    if fault not in ("keys-miss", f"keys-miss-{run}"):
        with settings.open("a") as file:
            file.writelines(f"game.{row} = {choice}\n" for row, choice in applied.items())
    quality = applied.get("gardens", "off")

gardens = Path(os.environ["AETHERFALL_CITY_DIR"]).parent / "gardens"
assert Path(os.environ["AETHERFALL_CITY_LAYOUT_DIR"]) == Path(os.environ["EXPECTED_CITY"])
lines = [f"Startup graphics: adapter=test profile={profile} auto_shadows=2048"]
old, new, plants = True, False, []
close, own_close_meshes = set(), False
if quality != "off" and not gardens.is_dir():
    lines.append("Home: gardens unavailable reason=missing: no folder")
    if fault != "no-message":
        lines.append("Home alert prompt: Garden files are missing: the city shows its usual trees.")
    old = fault != "absent-differs"
elif quality != "off":
    release = json.loads((gardens / "garden-layout.json").read_bytes())
    plants = release["plants"]
    if run == "ultra-copies":
        # The game takes a stand-in only if it is a release.
        subprocess.run([sys.executable, "-B", os.environ["CHECK_LAYOUT"], str(gardens)],
                       stdout=subprocess.DEVNULL, check=True)
        for texture in (gardens / "species/detail/maps").glob("*"):
            assert (gardens / "species/close/maps" / texture.name).read_bytes() == texture.read_bytes()
    close = {name for name, meshes in release["species"].items() if "close" in meshes}
    mesh = lambda tier, name: (gardens / f"species/{tier}/{name}.glb").read_bytes()
    own_close_meshes = any(mesh("close", name) != mesh("detail", name) for name in close)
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
                     f"mesh_bytes={ {'low': 41, 'high': 71, 'ultra': 91}[drawn_as]} "
                     f"texture_bytes={20 + (fault == f'other-textures-{run}')}")
    if "game.gardens" not in stored and profile != "Full":
        gb = {"Minimum": 4, "Compact": 6, "Balanced": 8, "High": 12}[profile]
        detail = 1 if profile == "Minimum" else 2
        close_count = len(close - {"dandelion"}) if profile == "Compact" else len(close)
        if profile == "Minimum":
            close_count = 0
        lines.append(f"Home garden preset: {gb} GB plants={count - (fault == 'bad-auto-count')} beds=0 "
                     f"detail={detail} close={close_count} far=0")
        lines.append(f"Home gardens: Auto fitted {gb} GB detail={detail} "
                     f"close={close_count + (fault == 'bad-auto-meshes')} far=0")
    elif quality == "ultra":
        drawn = len(close) - (fault == f"fewer-close-{run}")
        rows = 720 if fault == f"wrong-lines-{run}" else int(value("-S").split("x")[1])
        if fault == f"wrong-lines-{run}" and value("-S") == "1280x720":
            rows = 1080
        if fault != f"no-close-line-{run}":
            lines.append(f"Home gardens: Ultra draws the close meshes of {drawn} species, "
                         f"ranged for {rows} lines")
        if fault == f"lost-close-{run}":
            lines.append("Home: garden close mesh unavailable file=species/close/cypress.glb "
                         "reason=invalid: it does not load")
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
chosen = "Smaa" if stored.get("game.gfx_aa") == "smaa" else "Taa"
if fault != f"unsmoothed-{run}":
    log.append(f"City look antialiasing: {chosen}")
if fault == f"resmoothed-{run}":
    log.append(f"City look antialiasing: { {'Smaa': 'Taa', 'Taa': 'Smaa'}[chosen]}")
if chosen == "Taa" and fault != f"dark-{run}":
    log.append("City look TAA pass drawn")
height_map = "Home camera map: 936516 triangles, 800 x 900 cells, read and made in 2.00 s"
if fault == f"map-not-made-{run}":
    height_map = "Home camera map: not made, the eye is held as before: a part cannot be read"
if fault == f"map-roof-boxes-{run}":
    height_map = "Home camera map: the roof boxes stay, no standing part of the city is solid"
log.append(height_map)
returns = "key:F9:0.2" in steps
old_on_return = returns and fault in ("old-on-return", f"old-on-return-{run}")
if returns:
    battle = "Battle shown after 100 ms"
    if fault == "expired-battle":
        battle = "Battle loading cover expired after 3s: 2 frames, waiting for pipelines"
    log += ["Game ready", battle,
            *home_entry(old_on_return
                        or fault in ("late-fit-on-return", f"late-return-{run}"))]
(out / "game.log").write_text("".join(f"INFO aetherfall: {line}\n" for line in log))

golden = run.endswith("-golden")
wheel_missed = fault == f"wheel-missed-{run}" or (fault == "wheel-missed-golden" and golden)
assert stored.get("display.size") == value("-S"), "the run's size"


def require_stills_after_waits():
    """`settle:` accepts two alike captures less than a second apart, and a card shared with other
    games can take longer than that to show a camera move. So a wait comes first, after a wheel turn
    or an arrival and before every still of a large run. Under TAA nothing settles, so a still comes
    some seconds after the camera last changed."""
    large = value("-S") == "2560x1440"
    # A measurement has the card to itself.
    wait_s = 0 if run.startswith("gpu-") else 2 if large else 1
    # A large run's first still waits as well.
    rested = 0.0 if large else math.inf
    for step in steps:
        kind, _, rest = step.partition(":")
        if kind == "sleep":
            rested += float(rest)
        elif (step.startswith(("scroll:", r"waitlog:Home\sarrived"))
              or (large and step.startswith("key:F1:"))):
            rested = 0.0
        elif kind == "settle":
            assert not golden, "no two captures are alike under TAA, so this never settles"
            assert rested >= wait_s, f"{step} can keep the picture from before the camera moved"
        elif kind == "shot" and large:
            assert golden, f"{step}: a still in plain light is taken by the settle step"
            assert rested >= 3, f"{step} is taken before TAA's history can fill"


require_stills_after_waits()

'''

FAKE_STILLS = r'''VIEWS = json.loads(os.environ["VIEWS"])
MAP_UNDER_EYE_M = json.loads(os.environ["MAP_UNDER_EYE_M"])


def pixel(view, plant):
    """Where the middle of a plant shows from the view, on the flat city, the eye over the map."""
    (east, south), yaw, pitch, distance = VIEWS[view]
    yaw, pitch = math.radians(yaw), math.radians(pitch)
    back = (math.cos(pitch) * math.sin(yaw), math.sin(pitch), math.cos(pitch) * math.cos(yaw))
    focus = (east, 0.0, south)
    eye = [f + distance * b for f, b in zip(focus, back)]
    eye[1] = max(eye[1], MAP_UNDER_EYE_M.get(view, 0.0))
    reach = math.dist(focus, eye)
    forward = [(f - e) / reach for f, e in zip(focus, eye)]
    right = (-forward[2], 0.0, forward[0])
    length = math.hypot(right[0], right[2])
    right = (right[0] / length, 0.0, right[2] / length)
    up = (right[1] * forward[2] - right[2] * forward[1], right[2] * forward[0] - right[0] * forward[2],
          right[0] * forward[1] - right[1] * forward[0])
    middle = (plant["east"], plant["elevation"]["detail"] + plant["height"] / 2, plant["south"])
    offset = [m - e for m, e in zip(middle, eye)]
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
# A plant as every quality draws it, as Ultra lights it, and what a close mesh shows otherwise.
PLANT, LIT_PLANT, CLOSE_PART = (40, 200, 40), (110, 250, 110), (20, 110, 20)


def crawl_share(shot):
    still = run if shot == "nearer" else f"{run}/{shot}"
    return CRAWL.get(still, 0.004 if run.endswith("high-golden") and shot == "nearer" else 0)


def ground(shot):
    if fault == f"other-camera-{shot}-{run}":
        # The eye stands higher in this run: some of the picture happens to look as before, less than
        # half of what one camera keeps of this view.
        image = Image.new("RGB", (1280, 720), (130, 130, 130))
        image.paste(OPENING_GROUND, (0, 660 if shot == "grove" else 480, 1280, 720))
        return image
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
    if fault in (f"old-city-{run}", f"old-{shot}-{run}"):
        return True, False
    if fault in (f"no-plants-{run}", f"empty-{shot}-{run}"):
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
        draw.rectangle((600 + shift, 100, 900 + shift, bottom), fill=PLANT)
        return
    misplaced = 170 if fault == "misplaced" else 0
    ultra = view == "exchange" and quality == "ultra" and fault != "ultra-as-high"
    for plant in plants:
        if plant["id"] in ("exchange-4", "exchange-7") and (
                fault == "hidden-close" or fault == "two-close-holes" and run == "ultra"
                or fault == "two-holes-in-both-ultras" and run in ("ultra", "ultra-copies")):
            continue
        from_close = ultra and plant["species"] in close
        point = pixel(view, plant)
        if point and not (from_close and fault == "close-hole"):
            x, y = point[0] + shift + misplaced, point[1] + misplaced
            draw.rectangle((x - 16, y - 16, x + 15, y + 15), fill=LIT_PLANT if ultra else PLANT)
            if from_close and own_close_meshes and fault != "close-as-detail":
                draw.rectangle((x - 16, y - 16, x - 1, y + 15), fill=CLOSE_PART)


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
    if shot == "opening" and fault == f"other-opening-{run}":
        draw.rectangle((0, 0, 639, 719), fill=(255, 255, 255))
    if shot == "grove-still" and fault == "still-moves":
        draw.rectangle((1100, 100, 1250, 300), fill=(255, 255, 255))
    if shot == "return" and fault in ("return-differs", f"return-differs-{run}"):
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

# Records that it was asked at all.
FAKE_NVIDIA_SMI = r'''#!/usr/bin/env bash
echo "$$ $*" >> "$PWQ_TREE/card-calls"
'''


def plants_around_the_views():
    """Twelve plants around each of the three focuses, the East Exchange's tall."""
    plants = []
    for view, ((east, south), *_) in (VIEWS | {"exchange": EXCHANGE}).items():
        for index, (across, down) in enumerate(AROUND):
            record = plant(f"{view}-{index}", VIEWED_SPECIES, east + across)
            tall = {"height": EXCHANGE_PLANT_HEIGHT if view == "exchange" else 4.0}
            plants.append(record | {"south": south + down} | tall)
    return plants


def waits_pass(waits, lines):
    """Whether each wait finds its line with the walker's log cursor, which only moves forward."""
    log = iter(lines)
    return all(any(re.search(wait.removeprefix("waitlog:").rsplit(":", 1)[0], line) for line in log)
               for wait in waits)


class EveryRunWaitsForTheHeightMap(unittest.TestCase):
    CITY = "Home: new city ready"
    READING = "Home camera map: reading 201 parts; until it stands the roof boxes, or the last map, hold the eye"
    SAID = ("Home camera map: 936516 triangles, 800 x 900 cells, read and made in 2.00 s",
            "Home camera map: not made, the eye is held as before: a part cannot be read",
            "Home camera map: the roof boxes stay, no standing part of the city is solid")

    def setUp(self):
        self.waits = subprocess.run(["bash", "-c", '. "$1"; printf "%s" "$city_ready"', "bash", str(WALK)],
                                    capture_output=True, text=True, check=True).stdout.split()

    def test_battle_wait_stops_on_a_drawn_picture_or_expiry_but_never_game_ready(self):
        steps = subprocess.check_output(
            ["bash", "-c", '. "$1"; printf "%s" "$round_trip"', "bash", str(WALK)], text=True)
        waits = [step for step in steps.split() if step.startswith("waitlog:Battle")]
        self.assertEqual(len(waits), 1)
        self.assertFalse(waits_pass(waits, ["Game ready"]))
        for result in ("Battle shown after 500 ms", "Battle loading cover expired after 3s"):
            self.assertTrue(waits_pass(waits, ["Game ready", result]))

    def test_the_citys_line_and_the_maps_may_come_in_either_order(self):
        for said in self.SAID:
            with self.subTest(said=said):
                self.assertTrue(waits_pass(self.waits, [self.CITY, self.READING, said]))
                self.assertTrue(waits_pass(self.waits, [self.READING, said, self.CITY]))

    def test_neither_the_city_alone_nor_a_map_still_being_read_will_do(self):
        self.assertFalse(waits_pass(self.waits, [self.CITY]))
        self.assertFalse(waits_pass(self.waits, [self.CITY, self.READING]))
        self.assertFalse(waits_pass(self.waits, [self.SAID[0]]))


class GardensTree(unittest.TestCase):
    """A scratch tree with an installed release, a fake walker and a fake nvidia-smi, for running a
    script that plays the gardens."""

    SCRIPT = WALK
    FAKE_WALKER = FAKE_GAME + FAKE_STILLS
    FAKE_NVIDIA_SMI = FAKE_NVIDIA_SMI

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name).resolve()
        installed = root / "installed"
        installed.mkdir()
        release = Release(installed)
        self.plants = plants_around_the_views()
        release.write_json("garden-layout.json", layout(self.plants))
        self.gardens_release = release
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
        walker.write_text(self.FAKE_WALKER)
        walker.chmod(0o755)
        self.factory = root / "factory"
        self.programs = root / "bin"
        self.programs.mkdir()
        card = self.programs / "nvidia-smi"
        card.write_text(self.FAKE_NVIDIA_SMI)
        card.chmod(0o755)

    def environment(self, fault, rows_after_steam="", crawl=None, tint=1.0, drawn=None):
        outside = {name: value for name, value in os.environ.items()
                   if not name.startswith("PWQ_")}
        return outside | {
            "TINT": str(tint),
            "DRAWN": json.dumps(drawn or {}),
            "CRAWL": json.dumps(crawl or {}),
            "PATH": f"{self.programs}{os.pathsep}{os.environ['PATH']}",
            "PWQ_TREE": str(self.tree),
            "DF_FACTORY": str(self.factory),
            "WALKER_STEPS": str(WALKER_STEPS),
            "AETHERFALL_CITY_WALK_DIR": str(self.city),
            "AETHERFALL_CITY_WALK_LAYOUT_DIR": str(self.city),
            "EXPECTED_CITY": str(self.city),
            "VIEWS": json.dumps(VIEWS | {"exchange": EXCHANGE}),
            "MAP_UNDER_EYE_M": json.dumps(the_walks_judge()["MAP_UNDER_EYE_M"]),
            "CHECK_LAYOUT": str(CHECK_LAYOUT),
            "ROWS_AFTER_STEAM": rows_after_steam,
            "INSTALLED_LAYOUT": str(self.layout),
            "FAULT": fault,
        }

    def run_script(self, fault="", **options):
        return subprocess.run(["bash", str(self.SCRIPT)],
                              env=self.environment(fault, **options), capture_output=True,
                              text=True, check=False)

    def runs(self):
        return (self.tree / "calls").read_text().splitlines()

    def folder_of(self, run):
        return self.tree / f"target/playtest/walk-home-gardens-{run}"

    def stills_of(self, run):
        prefix = f"home-gardens-{run}-"
        return sorted(path.stem.removeprefix(prefix) for path in self.folder_of(run).glob("*.png"))

    def settings_of(self, run):
        return (self.folder_of(run) / "data/aetherfall/settings.txt").read_text().splitlines()

    def assert_fails(self, fault, message, **options):
        run = self.run_script(fault, **options)
        self.assertNotEqual(run.returncode, 0, f"{fault} passed:\n{run.stdout}")
        self.assertIn(message, run.stderr, fault)
        return run

    def run_through(self, fault="", **options):
        run = self.run_script(fault, **options)
        self.assertEqual(run.returncode, 0, run.stderr)
        return run

    def release_snapshot(self):
        return sorted((path.relative_to(self.installed).as_posix(), path.read_bytes())
                      for path in self.installed.rglob("*") if path.is_file())


class WalkHomeGardens(GardensTree):
    def test_an_unset_choice_follows_the_startup_profile(self):
        for profile in ("minimum", "compact", "balanced", "high"):
            with self.subTest(profile=profile):
                self.run_through(profile)

    def test_auto_must_keep_protected_plants_and_fit_the_selected_models(self):
        self.assert_fails("bad-auto-count", "wrong number of plants or beds")
        self.assert_fails("bad-auto-meshes", "did not fit the selected models")

    def test_a_release_without_close_meshes_skips_the_ultra_runs_and_says_so(self):
        run = self.run_through()
        self.assertIn("the runs ultra, ultra-copies and ultra-large are skipped", run.stdout)
        self.assertEqual(tuple(self.runs()), PICTURE_RUNS)
        self.assertNotIn("exchange", self.stills_of("high"))

    def test_a_working_game_passes_and_the_release_is_only_read(self):
        before = self.release_snapshot()
        run = self.run_through()
        self.assertIn(f"Home gardens: fitted plants={len(self.plants)} replaced=1 omitted=1",
                      run.stdout)
        for view in VIEWS:
            self.assertRegex(run.stdout, rf"placement {view}: (\d+) of \1 projected plants show")
        self.assertNotRegex(run.stdout, r"cost|memory|cover at|measured")
        for name in LARGE_RUNS + GOLDEN_RUNS:
            self.assertEqual(self.stills_of(name), ["nearer", "opening"], name)
        self.assertEqual(self.release_snapshot(), before)
        self.assertFalse((self.tree / "target/playtest/walk-home-gardens-releases").exists())

    def test_the_picture_runs_are_these_and_none_is_traced(self):
        self.run_through()
        self.assertEqual(tuple(self.runs()), PICTURE_RUNS)
        self.assertFalse((self.tree / "card-calls").exists(), "the walk asked the card")

    def test_a_claim_on_the_card_changes_no_run(self):
        environment = self.environment("") | {"PWQ_GPU_TARGET": "90", "PWQ_GPU_EXCLUSIVE": "1",
                                              "PWQ_WALK_SLOTS": "1"}
        run = subprocess.run(["bash", str(WALK)], env=environment, capture_output=True, text=True,
                             check=False)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertEqual(tuple(self.runs()), PICTURE_RUNS)
        self.assertFalse((self.tree / "card-calls").exists(), "the walk asked the card")

    def test_a_stored_off_goes_to_battle_and_back_with_the_gardens_left_alone(self):
        self.run_through()
        self.assertEqual(self.stills_of("off-line"), ["at222", "before", "opening", "return"])
        self.assertIn("Battle shown", (self.folder_of("off-line") / "game.log").read_text())
        self.assert_fails("touched-off-line",
                          "the gardens were touched with Gardens Off in run off-line")

    def test_rows_after_gardens_leave_the_keyboard_path_alone(self):
        self.run_through(rows_after_steam="another-row")
        for quality in ("low", "high"):
            settings = "\n".join(self.settings_of(quality))
            self.assertIn(f"game.gardens = {quality}", settings)
            self.assertIn("game.steam = off", settings)
            self.assertNotIn("another-row", settings)

    def test_a_second_run_replaces_the_stand_in_releases_and_leaves_the_installed_one(self):
        self.run_through()
        before = self.release_snapshot()
        self.run_through()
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

    def test_a_run_whose_eye_stands_elsewhere_is_told_from_missing_plants(self):
        for shot, run in (("grove", "high"), ("ivory", "low"), ("wisteria", "bare"),
                          ("orchard", "new-player")):
            with self.subTest(shot=shot, run=run):
                self.assert_fails(f"other-camera-{shot}-{run}", f"the cameras differ in {shot}")

    def test_an_expired_battle_is_a_failure_even_if_home_returns(self):
        self.assert_fails("expired-battle", "Battle loading cover expired after 3s: 2 frames, waiting for pipelines")
        self.assertEqual(tuple(self.runs()), PICTURE_RUNS[:2])

    def test_old_plants_on_a_return_from_battle_fail(self):
        self.assert_fails("old-on-return", "the return shows the old plants")

    def test_a_return_picture_that_is_not_the_gardens_fails(self):
        self.assert_fails("return-differs", "the first picture after the return")

    def test_a_stored_off_that_comes_back_from_battle_to_another_picture_fails(self):
        run = self.assert_fails("return-differs-off-line",
                                "a stored Off does not come back from battle as it was")
        self.assertIn("off-line-return and off-line-before", run.stderr)

    def test_gardens_that_fit_after_home_shows_fail(self):
        # The picture can be taken late enough to look right: the log order still tells.
        for fault, run in (("late-fit-on-return", "high-return"),
                           ("late-launch-bare", "bare"),
                           ("late-launch-high-motion", "high-motion")):
            with self.subTest(fault=fault):
                self.assert_fails(fault, f"the gardens were not in the first picture of run {run}")

    def test_a_city_that_is_not_taken_over_fails(self):
        self.assert_fails("no-swap", "the opening did not change")

    def test_a_game_that_says_it_has_no_height_map_fails(self):
        for fault, said in (("map-not-made-off", "not made"),
                            ("map-roof-boxes-high-large", "the roof boxes stay")):
            with self.subTest(fault=fault):
                run = self.assert_fails(fault, "the Home camera has no height map")
                self.assertIn(said, run.stderr)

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
            ("wheel-missed-off-large", "the wheel did not reach the Table"),
            ("error-high", "an error or a panic"),
            ("walker-bare", "Dark Factory walk bare failed"),
        ):
            with self.subTest(fault=fault):
                self.assert_fails(fault, message)

    def test_a_large_run_without_the_gardens_it_should_have_fails(self):
        for fault, message in (
            ("unfitted-low-large", "run low-large did not log exactly once"),
            ("unfitted-high-large", "run high-large did not log exactly once"),
            ("refused-low-large", "the gardens were refused in run low-large"),
            ("refused-high-golden", "the gardens were refused in run high-golden"),
            ("refused-off-large", "the gardens were touched with Gardens Off in run off-large"),
            ("touched-off-golden", "the gardens were touched with Gardens Off in run off-golden"),
        ):
            with self.subTest(fault=fault):
                self.assert_fails(fault, message)

    def test_a_large_run_that_fitted_another_quality_than_its_small_run_fails(self):
        for name, kind, small in (("low-large", "drew-high", "low"),
                                  ("high-large", "drew-low", "high"),
                                  ("high-golden", "drew-low", "high"),
                                  ("high-large", "other-textures", "high")):
            with self.subTest(run=name, fault=kind):
                self.assert_fails(f"{kind}-{name}",
                                  f"run {name} did not fit what run {small} fitted")

    def test_golden_high_without_its_plants_fails(self):
        # The old trees are gone, so its nearer still differs from golden Off's all the same.
        self.assert_fails("no-plants-high-golden", "the plants of run high-golden are missing")

    def test_golden_high_needs_a_quarter_of_the_new_plants_pixels(self):
        self.run_through(drawn={"high-golden": 0.26})
        self.assert_fails("", "the plants of run high-golden are missing",
                          drawn={"high-golden": 0.24})

    def test_too_few_new_plant_pixels_to_judge_golden_high_is_a_failure_of_its_own(self):
        # The plain runs agree with each other on either side of 0.1 % of the picture.
        def planted(share):
            return {"high": share, "high-large": share}

        self.run_through(drawn=planted(0.0075))
        self.assert_fails("", "too few pixels to judge the plants of run high-golden",
                          drawn=planted(0.005))

    def test_an_error_in_a_large_run_fails(self):
        for name in LARGE_RUNS + GOLDEN_RUNS:
            with self.subTest(run=name):
                self.assert_fails(f"error-{name}", "an error or a panic")

    def test_a_large_run_that_breaks_off_fails_the_walk(self):
        for name in ("low-large", "high-golden"):
            with self.subTest(run=name):
                self.assert_fails(f"walker-{name}", f"Dark Factory walk {name} failed")

    def test_a_large_run_in_the_wrong_window_or_with_a_still_of_another_size_fails(self):
        for name in ("off-large", "high-large", "high-golden"):
            for fault, message in (
                ("wrong-window", f"run {name} did not run in a 2560x1440 window"),
                ("wrong-still", f"the nearer still of run {name} is 640x360, not 2560x1440"),
            ):
                with self.subTest(run=name, fault=fault):
                    self.assert_fails(f"{fault}-{name}", message)

    def test_a_wheel_notch_lost_in_a_large_run_fails(self):
        for name in LARGE_RUNS + GOLDEN_RUNS:
            with self.subTest(run=name):
                self.assert_fails(f"lost-notch-{name}", "too much for one camera")

    def test_a_nearer_view_30_percent_away_from_offs_is_another_camera(self):
        # The fake's plants change 19.7 % of the picture.
        for name in ("low-large", "high-large", "high-golden"):
            with self.subTest(run=name):
                self.run_through(crawl={name: 0.10})
                run = self.assert_fails("", f"{name}-nearer and off", crawl={name: 0.11})
                self.assertIn("too much for one camera", run.stderr)

    def test_a_nearer_view_like_offs_shows_no_new_plants(self):
        # Half a percent in plain light; more than TAA's crawl under the golden light.
        for name, too_little, enough in (("high-large", 0.004, 0.006),
                                         ("high-golden", 0.018, 0.022)):
            with self.subTest(run=name):
                self.assert_fails(f"old-nearer-{name}", "too little for new plants",
                                  crawl={name: too_little})
                self.run_through(f"old-nearer-{name}", crawl={name: enough})

    def test_an_opening_without_the_plants_of_the_small_run_fails(self):
        for name, fault in (("high-large", "no-plants"), ("high-large", "old-city"),
                            ("low-large", "no-plants"), ("off-large", "no-plants")):
            with self.subTest(run=name, fault=fault):
                self.assert_fails(f"{fault}-{name}",
                                  f"the opening of run {name} is nearer the city "
                                  "without new plants")

    def test_an_opening_is_compared_by_which_of_the_two_cities_it_is_nearer(self):
        for name in ("low-large", "high-large"):
            with self.subTest(run=name):
                self.run_through(drawn={name: 0.6})
                self.assert_fails("", f"the opening of run {name} is nearer the city without",
                                  drawn={name: 0.4})

    def test_an_opening_30_percent_away_from_the_small_runs_is_another_camera(self):
        for name in ("off-large", "high-large"):
            with self.subTest(run=name):
                self.run_through(crawl={f"{name}/opening": 0.29})
                self.assert_fails("", f"run {name} did not open on the view of run",
                                  crawl={f"{name}/opening": 0.31})

    def test_the_golden_light_has_to_be_in_the_picture(self):
        run = self.assert_fails("", "the golden light is not in the picture", tint=0.018)
        self.assertIn("off-golden-opening and off-large-opening", run.stderr)
        self.run_through(tint=0.022)

    def test_the_golden_wheel_has_to_move_more_than_taa_crawls(self):
        def crawling(share):
            return {"off-golden": share, "high-golden": share}

        self.assert_fails("wheel-missed-golden", "the wheel did not reach the Table",
                          crawl=crawling(0.09))
        self.run_through("wheel-missed-golden", crawl=crawling(0.11))

    def test_a_still_that_never_settles_is_named_with_its_run_in_the_last_message(self):
        for run_name, still in (("off", "at222"), ("off-large", "opening"),
                                ("high-large", "nearer"), ("off-golden", "nearer")):
            with self.subTest(run=run_name, still=still):
                run = self.assert_fails(f"settle-{still}-{run_name}", "never settled")
                self.assertEqual(run.stderr.splitlines()[-1],
                                 f"home-gardens: Dark Factory walk {run_name} failed before it had "
                                 f"its still {still}")

    def test_the_golden_runs_store_the_golden_light_on_with_taa_and_the_others_off_with_smaa(self):
        self.run_through()
        for line in PICTURE_RUNS:
            name = line.split()[0]
            light, row = ("on", "taa") if name in GOLDEN_RUNS else ("off", "smaa")
            self.assertIn(f"game.gfx_home_look = {light}", self.settings_of(name), name)
            self.assertIn(f"game.gfx_aa = {row}", self.settings_of(name), name)

    def test_a_large_run_drawn_in_the_wrong_light_fails(self):
        for name, fault, message in (
            ("off-large", "lit", "run off-large was not drawn in plain light"),
            ("low-large", "lit", "run low-large was not drawn in plain light"),
            ("high-large", "lightless", "run high-large was not drawn in plain light"),
            ("high-golden", "dark", "run high-golden did not draw the golden light"),
            ("off-golden", "lightless", "run off-golden did not draw the golden light"),
        ):
            with self.subTest(run=name, fault=fault):
                self.assert_fails(f"{fault}-{name}", message)

    def test_a_large_run_smoothed_by_another_row_fails(self):
        for name, fault, row in (
            ("off-large", "unsmoothed", "SMAA"),
            ("low-large", "resmoothed", "SMAA"),
            ("high-golden", "resmoothed", "TAA"),
        ):
            with self.subTest(run=name, fault=fault):
                self.assert_fails(f"{fault}-{name}", f"run {name} was not smoothed by {row} alone")

    def test_a_release_that_does_not_fit_the_city_stops_before_any_game_runs(self):
        shutil.copy(self.gardens / "flowering.json", self.gardens / "notes.json")
        run = self.run_script()
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("does not fit the city", run.stderr)
        self.assertFalse((self.tree / "calls").exists())


def add_close_meshes(release):
    """Gives the plants around the views a close mesh, as a release of three tiers has them."""
    release.write(f"species/close/{VIEWED_SPECIES}.glb",
                  glb(("POSITION", "NORMAL", "TEXCOORD_0", "TEXCOORD_1", "COLOR_0")))

    def change(value):
        value["tiers"] = ["close", "detail", "distance"]
        meshes = value["species"][VIEWED_SPECIES]
        meshes["close"] = meshes["detail"]
        viewed = [record for record in value["plants"] if record["species"] == VIEWED_SPECIES]
        value["counts"]["close"] = {VIEWED_SPECIES: len(viewed)}
        for record in viewed:
            record["elevation"]["close"] = record["elevation"]["detail"]
            record["scale"]["close"] = record["scale"]["detail"]
        value["diffuse_transmission"] = {"cypress": 0.085, "dandelion": 0}

    release.edit_json("garden-layout.json", change)


class WalkHomeGardensAtUltra(GardensTree):
    """The walk on a release with close meshes."""

    def setUp(self):
        super().setUp()
        add_close_meshes(self.gardens_release)

    def test_one_visit_can_check_auto_to_ultra_and_back(self):
        for fault, reason in [("", ""), ("limited-ultra", "full planting"),
                              ("late-ultra", "lost a close mesh"), ("early-map", "before the gardens"),
                              ("temporary-map", "temporary city"), ("not-restored", "did not restore"),
                              ("no-reuse", "reuse"), ("lost-model", "reuse"), ("lost-scene", "reuse")]:
            with self.subTest(fault=fault):
                run = subprocess.run(["bash", str(WALK), "--auto-switch"],
                                     env=self.environment(fault), capture_output=True, text=True)
                self.assertEqual(run.returncode == 0, not fault, run.stderr)
                if reason:
                    self.assertIn(reason, run.stderr)

    def test_a_working_game_passes_with_the_ultra_runs_after_the_others(self):
        before = self.release_snapshot()
        run = self.run_through()
        self.assertEqual(tuple(self.runs()), PICTURE_RUNS + ULTRA_RUNS)
        self.assertNotIn("skipped", run.stdout)
        self.assertEqual(self.stills_of("ultra-large"), ["nearer", "opening"])
        for name in ("high", "bare", "ultra", "ultra-copies"):
            self.assertIn("exchange", self.stills_of(name), name)
        self.assertEqual(self.stills_of("ultra-copies"), self.stills_of("ultra"))
        for name in ("ultra", "ultra-copies"):
            self.assertIn("game.gardens = ultra", self.settings_of(name), name)
        self.assertIn("close plants in exchange: 12 of 12 show in run ultra", run.stdout)
        self.assertIn("close plants in exchange: ultra and ultra-copies differ in ", run.stdout)
        self.assertEqual(self.release_snapshot(), before)

    def test_a_write_protected_release_is_copied_and_the_copies_go(self):
        folders = [self.gardens, *(path for path in self.gardens.rglob("*") if path.is_dir())]
        for folder in folders:
            self.addCleanup(folder.chmod, 0o755)
            folder.chmod(0o555)
        # What a run that broke off leaves behind.
        shutil.copytree(self.gardens, self.tree / "target/playtest/walk-home-gardens-releases/copies/gardens",
                        copy_function=os.symlink)
        self.run_through()
        self.assertEqual({folder.stat().st_mode & 0o777 for folder in folders}, {0o555})
        self.assertFalse((self.tree / "target/playtest/walk-home-gardens-releases").exists())

    def test_detail_copies_take_their_maps_even_when_the_close_tier_has_the_same_name(self):
        release = self.gardens_release
        release.write(f"species/detail/{VIEWED_SPECIES}.glb", mapped_glb("maps/leaf.ktx2"))
        release.write("species/detail/maps/leaf.ktx2", b"leaves")
        release.write("species/detail/maps/bark.ktx2", b"detail bark")
        release.write("species/close/maps/bark.ktx2", b"close bark")
        release.seal()
        before = self.release_snapshot()
        self.run_through()
        self.assertEqual(self.release_snapshot(), before)

    def test_close_meshes_that_are_not_drawn_fail(self):
        self.assert_fails("close-hole", "Ultra shows no plant where its close meshes stand")

    def test_a_close_plant_hidden_in_every_run_is_not_looked_for(self):
        run = self.run_through("hidden-close")
        self.assertRegex(run.stdout, r"close plants in exchange: 10 of 12 show")

    def test_a_close_plant_that_ultra_alone_does_not_show_fails(self):
        run = self.assert_fails("two-close-holes", "Ultra shows no plant where its close meshes stand")
        self.assertIn("ultra-copies-exchange in ", run.stderr)

    def test_a_close_plant_that_high_alone_shows_fails(self):
        run = self.assert_fails("two-holes-in-both-ultras", "Ultra shows no plant where its close meshes stand")
        self.assertRegex(run.stderr, r"ultra-copies-exchange in 0\.00% and high-exchange in \d\d")

    def test_an_exchange_seen_by_another_camera_fails(self):
        for run in ("high", "bare", "ultra", "ultra-copies"):
            with self.subTest(run=run):
                self.assert_fails(f"other-camera-exchange-{run}", "the cameras differ in exchange")

    def test_ultras_light_on_highs_meshes_fails(self):
        run = self.assert_fails("close-as-detail", "Ultra draws its close plants as detail meshes")
        self.assertIn("ultra-exchange and ultra-copies-exchange", run.stderr)

    def test_no_plant_near_enough_for_a_close_mesh_fails(self):
        def lower(value):
            for record in value["plants"]:
                record["height"] = 1.0

        self.gardens_release.edit_json("garden-layout.json", lower)
        self.assert_fails("", "no plant of the layout stands near enough in exchange")

    def assert_each_fails(self, faults):
        for fault, message in faults:
            with self.subTest(fault=fault):
                self.assert_fails(fault, message)

    def test_an_ultra_log_without_what_it_has_to_say_fails(self):
        drew = "did not log: Home gardens: Ultra draws the close meshes of 1 species, ranged for"
        self.assert_each_fails((
            ("unfitted-ultra", "run ultra did not log exactly once"),
            ("unfitted-ultra-copies", "run ultra-copies did not log exactly once"),
            ("lost-close-ultra-copies", "run ultra-copies lost a close mesh"),
            ("fewer-close-ultra-copies", f"run ultra-copies {drew} 720 lines"),
            ("keys-miss-ultra", "Settings did not store Gardens ultra"),
            ("lost-close-ultra", "run ultra lost a close mesh"),
            ("lost-close-ultra-large", "run ultra-large lost a close mesh"),
            ("no-close-line-ultra", f"run ultra {drew} 720 lines"),
            ("fewer-close-ultra", f"run ultra {drew} 720 lines"),
            ("wrong-lines-ultra", f"run ultra {drew} 720 lines"),
            ("wrong-lines-ultra-large", f"run ultra-large {drew} 1440 lines"),
            ("late-return-ultra", "the gardens were not in the first picture of run ultra:"),
            ("late-launch-ultra-large",
             "the gardens were not in the first picture of run ultra-large"),
            ("unfitted-ultra-large",
             "the gardens were not in the first picture of run ultra-large"),
        ))

    def test_an_ultra_picture_that_is_not_as_it_has_to_be_fails(self):
        self.assert_each_fails((
            ("old-city-ultra", "the opening did not change"),
            ("old-on-return-ultra", "the return shows the old plants"),
            ("return-differs-ultra", "the first picture after the return"),
            ("old-grove-ultra", "the city was not taken over: ultra-grove"),
            ("empty-grove-ultra", "no plant shows where the old ones stood: ultra-grove"),
            ("other-opening-ultra", "run ultra did not open on the view of run high"),
            ("ultra-as-high", "Ultra does not differ from High near the camera"),
        ))

    def test_ultra_large_is_judged_as_a_large_run_in_plain_light(self):
        self.assert_each_fails((
            ("lit-ultra-large", "run ultra-large was not drawn in plain light"),
            ("drew-high-ultra-large", "run ultra-large did not fit what run ultra fitted"),
            ("old-nearer-ultra-large", "too little for new plants"),
        ))


class TheWalkAsksNothingAboutSpeed(unittest.TestCase):
    def test_the_walk_names_no_card_no_frame_time_and_no_trace(self):
        source = WALK.read_text().lower()
        for word in ("gpu", "nvidia", "frames.csv", "card.csv", "trace-frames", "pwq_walk_slots",
                     "median", "speed_", "cover_times", "elapsed_s"):
            with self.subTest(word=word):
                self.assertNotIn(word, source)

    def test_the_walk_does_not_ask_the_queue_for_the_card_to_itself(self):
        verify = json.loads(PWQ_JSON.read_text())["phases"]["verify"]
        index = next(index for index, command in enumerate(verify["run"])
                     if WALK.name in command)
        self.assertNotIn(index, verify["gpu_exclusive"])


def judging_code(script):
    """The Python that a script judges its runs with, one piece per heredoc."""
    return re.findall(r"<<'PY'\n(.*?)\nPY\n", script.read_text(), re.DOTALL)


def load_judge(script, *pieces):
    """The judging functions in these pieces, loaded without judging anything."""
    names = {"__name__": "judge"}
    exec(compile("\n".join(pieces), str(script), "exec"), names)
    return names


def the_walks_judge():
    shared, walk_only = judging_code(WALK)[-2:]
    return load_judge(WALK, shared, walk_only)


class TheWalksViews(unittest.TestCase):
    def test_auto_rejects_mixed_plant_and_far_counts_even_when_the_log_agrees(self):
        judge = the_walks_judge()
        # A complete distant mesh is only allowed if every member of its group survived.
        check = judge["check_measured_selection"]
        for digest, expected in [
            ("20c0b6b2d102ca9e351440c1fd49ed5c821a106317848abf0365eeae921355b2", (26058, 212, 29, 344)),
            ("1fc6508b9635ad9baeb0f1aaf4380bb42bf2823191c05f7091b3d0d87d79d6e7", (26075, 212, 29, 343)),
            ("b2fceeb8f851ba97a3e8d1b28797a585a8d7067480c98c53f803430442a6dc5b", (26075, 212, 29, 343)),
            ("6fa77a5e8cddd5596a9b460ddb26a372c9e0c330df61f590d00c7ff6c2c6ab2c", (26075, 212, 29, 343)),
            ("7af7b39e2fef25573cf508e36500a077d5b63527f01508a7c6cfd0e116460a94", (26075, 212, 29, 343)),
            ("65c2582d142f4fd7aa7a1a79a20eebcc3f8291d07ba29cf903ea04b0a8b818db", (26077, 212, 29, 343)),
            ("0050c3505eed7950d71853e14e0670f7176dc5ae96869cad40074239ffaaaee7", (26077, 212, 29, 343)),
            ("cb2a765be3244ca87506b8d998a1f1a0ce17ffce523203b6a38c6a73e4b9e56d", (26077, 212, 29, 343)),
            ("8bb44fefdf882039ad66eb0b9779481ede22fe86814d61bd0e86d6dc40d15d80", (26077, 212, 29, 342)),
            ("de345a482550b70acb5081dde50336295aea192d02d1e3ffed3464bbb17b15a4", (26077, 212, 29, 342)),
            ("6cf82c48a0a6d0f250561aa639d4bfc9ad348732e274800683eca5a210832f73", (26077, 212, 29, 342)),
            ("dd85b1788efae89036af015ff1fe86bab2d583ebb8fddee01d7b6c0e1357fe39", (26077, 212, 29, 342)),
        ]:
            check("new-player", "Compact", digest, expected)
            for index in range(len(expected)):
                wrong = list(expected)
                wrong[index] += 1
                with self.assertRaisesRegex(judge["WalkFailure"], "measured"):
                    check("new-player", "Compact", digest, tuple(wrong))

    def test_the_ultra_view_is_the_games_east_exchange_stop(self):
        self.assertRegex(INPUT_RS.read_text(), r'KeyCode::Semicolon,\s*"site-18-east-exchange"')
        self.assertRegex(WALK.read_text(), r"key:semicolon:\S+ .*site-18-east-exchange")

    def test_close_plants_are_looked_for_as_the_game_ranges_them(self):
        judge = the_walks_judge()
        ranging = TIERS_RS.read_text()
        for name in ("CLOSE_PX", "CLOSE_ONLY_NEAR_PX", "CLOSE_ONLY_NEAR_AT_LEAST_M",
                     "SLOW_CHANGE_M", "SWITCH_MARGIN"):
            found = re.search(rf"const {name}: f32 = ([\d.]+);", ranging)
            self.assertEqual(float(found[1]), judge[name], name)
        nearer = re.search(r"const CLOSE_MESH_FOR_NEAR_VIEWS: \[&str; \d+\] = \[([^\]]*)\];",
                           PLANTING_RS.read_text())
        self.assertEqual(tuple(re.findall(r'"([^"]+)"', nearer[1])),
                         judge["CLOSE_MESH_FOR_NEAR_VIEWS"])
        self.assertEqual(judge["VIEWS"]["exchange"], EXCHANGE)

    def test_a_close_plant_is_looked_for_as_far_as_its_kind_keeps_the_close_mesh(self):
        judge = the_walks_judge()
        # In the walk's 720 lines a plant of 4 m has 175 of them at 19.9 m, and a cypress of 64 m
        # has 1200 at 46.4 m. A cypress of 4 m has them nearer than 34.8 m, where its change is
        # half way at the least. Both begin it 5 m before.
        for species, height, metres, close in (
                ("olive", 4.0, 19.0, True), ("olive", 4.0, 20.0, False),
                ("cypress", 4.0, 29.7, True), ("cypress", 4.0, 29.9, False),
                ("cypress", 64.0, 41.0, True), ("cypress", 64.0, 42.0, False)):
            plant = {"species": species, "radius": 1.0, "height": height,
                     "east": 0.0, "south": 0.0, "elevation": {"close": 0.0}}
            camera = SimpleNamespace(eye=(metres, city_projection.CITY_ROOT_M, 0.0),
                                     focal=1 / math.tan(math.radians(22.5)))
            with self.subTest(species=species, height=height, metres=metres):
                self.assertEqual(judge["drawn_from_close"](camera, plant), close)

    def test_the_judged_views_are_the_games_stops(self):
        stops = INPUT_RS.read_text()
        for stop, view in (("rc-80-west-edge-lodge", "grove"), ("site-21-north-rotunda", "orchard"),
                           ("site-18-east-exchange", "exchange")):
            found = re.search(rf'"{stop}",\s*\[(-?\d+)\., (-?\d+)\.\],\s*\[(-?\d+)\., (-?\d+)\.\]',
                              stops)
            self.assertIsNotNone(found, stop)
            east, south, yaw, pitch = map(int, found.groups())
            focus, known_yaw, known_pitch, _ = (VIEWS | {"exchange": EXCHANGE})[view]
            self.assertEqual((focus, known_yaw, known_pitch), ((east, south), yaw, pitch), stop)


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
            self.picture("off-golden", (200, 200), old)
            self.picture("high-golden", (200, 200), new)
            judge["require_golden_plants"]("off-golden", "high-golden")
            self.picture("high-golden", (200, 200))
            with self.assertRaisesRegex(judge["WalkFailure"], "are missing"):
                judge["require_golden_plants"]("off-golden", "high-golden")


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
        release = Path.home() / ".local/share/aetherfall/release-2c4e6706-r28"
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

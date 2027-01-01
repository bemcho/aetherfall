"""Runs tools/walk_taa.sh against a fake walker and a fake nvidia-smi: no game, no display."""

import ast
import functools
import itertools
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest

WALK = Path(__file__).resolve().with_name("walk_taa.sh")
REPO = WALK.parent.parent
# Where the walk reads the default of the Antialiasing row from.
ANTIALIASING_SOURCE = Path("crates/aetherfall/src/graphics/antialiasing.rs")
RUNS = ["smaa-1x", "taa-1x", "taa-15x"]
# Live Home in today's light: the run, its antialiasing, its clouds, what it holds still and its
# Render scale.
LIVE_RUNS = {
    "live-smaa": ("smaa", "off", "held", "1"),
    "live-taa": ("taa", "off", "held", "1"),
    "live-truth": ("smaa", "off", "held", "2"),
    "live-moving": ("taa", "off", "moving", "1"),
    "live-clouds": ("taa", "high", "moving", "1"),
}
TRUTH_STILLS = ["canal", "pan-settled", "orbit-settled", "at-40"]
# The still flags of walk_flags.sh without --reduce-motion.
MOVING = ["--no-frame-rate", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people"]
PAIRS = ["steam", "water-near", "garden-wind", "cloud-sea"]

# It plays the game's log in the order the game writes it, so a wait in the wrong order times out as
# it would, and writes what the walker would capture.
FAKE_GAME = textwrap.dedent(
    r"""
    import json
    import math
    import os
    from pathlib import Path
    import random
    import re
    import sys

    from PIL import Image, ImageChops, ImageFilter

    argv = sys.argv[1:]
    split = argv.index("--")
    walker, game = argv[:split], argv[split + 1:]
    value = lambda flag: walker[walker.index(flag) + 1]
    tag, tree, steps = value("-t"), Path(value("-c")), value("-i").split()
    run = tag.removeprefix("taa-").removeprefix("speed-").split(".")[0]
    out = tree / "target/playtest" / f"walk-{tag}"
    settings = out / "data/aetherfall/settings.txt"
    saved = settings.read_text().splitlines()
    stored = dict(line.split(" = ", 1) for line in saved)
    city = Path(os.environ["AETHERFALL_CITY_DIR"])

    # What crates/aetherfall/src/args.rs refuses beside --rock-city. The walker's -f is --trace-frames.
    NOT_WITH_ROCK_CITY = {"--trace-frames", "--mock-board", "--home", "--new-city", "--new",
                          "--continue", "--home-save", "--home-debug", "--home-record",
                          "--home-replay", "--home-script", "--scenario", "--script", "--replay",
                          "--record", "--data", "--seat", "--seed", "--speed", "--skip-menu",
                          "--fade-rock"}
    asked = game + (["--trace-frames"] if "-f" in walker else [])
    refused = [flag for flag in asked if flag in NOT_WITH_ROCK_CITY]
    if "--rock-city" in asked and refused:
        sys.exit(f"--rock-city cannot be combined with {refused[0]}")

    names = [step[5:] for step in steps if step.startswith("shot:")]
    for name in names:
        if not re.fullmatch(r"[a-zA-Z][a-zA-Z0-9_-]{0,63}", name) or names.count(name) > 1:
            sys.exit(f"invalid or duplicate checkpoint: {name}")

    save = Path(game[game.index("--home-save") + 1]) if "--home-save" in game else None
    with open(os.environ["FAKE_CALLS"], "a") as calls:
        print(json.dumps({
            "run": run,
            "walker": walker,
            "game": game,
            "steps": steps,
            "out": str(out),
            "settings": saved,
            "save": save and str(save),
            "saved_month": save and save.read_text(),
            "city": str(city),
        }), file=calls)

    # RUN:FAULT, or several with a comma between them, one a run.
    faults = dict(each.split(":") for each in os.environ.get("FAKE_FAULT", ":").split(","))
    fault = faults.get(run, "")
    taa = stored["game.gfx_aa"] == "taa"
    drawn = os.environ.get("FAKE_DRAWN") or ("Taa" if taa or fault == "draws-taa" else "Smaa")
    passes = os.environ.get("FAKE_TAA_PASS", "as-asked")
    scale = stored.get("game.gfx_scale", "1")

    log = ["Agent playtest quit shortcut: F12",
           f"Display settings: file={settings} mode=windowed size=2560x1440 window=2560x1440"]
    if scale != "1" and fault != "no-scale-line":
        picture = f"{int(2560 * float(scale))}x{int(1440 * float(scale))}"
        log.append(f"Render scale: {scale}x, picture {picture}, window 2560x1440")
    if stored.get("game.clouds") == "high":
        log.append("Home weather: first frame drawn quality=High clock=1.00s")
    log.append(f"Home golden light: {'On' if fault == 'golden' else 'Off'}")
    taa_drawn = passes == "always" or (passes == "as-asked" and taa) or fault == "taa-pass"
    if fault != "msaa":
        log.append(f"City look antialiasing: {drawn}")
    if taa_drawn and fault not in ("msaa", "no-taa-pass"):
        log.append("City look TAA pass drawn")
    if fault != "no-steam":
        log.append("Home steam: on quality=High vents=4 clock=1.00s")
    if fault != "no-gardens":
        log.append("Home gardens: fitted plants=9 replaced=9 omitted=0")
    log += ["Home: new city ready", "Home shown after 9000 ms"]

    BY_KEY = {
        "key:F3:0.2": ["Home view: Rock City at tick 1800 hash 43696610d6c33818"],
        "key:F1:0.2": ["Home windows: Hidden"],
        "key:L:0.2": ["City names: Hidden"],
    }
    read, ready = 0, False
    for step in steps:
        if step == "key:F3:0.2" and not ready:
            sys.exit("F3 before the walk waited for the city")
        log += BY_KEY.get(step, [])
        if step.startswith("waitlog:"):
            pattern, _, seconds = step.removeprefix("waitlog:").rpartition(":")
            float(seconds)
            found = next((at for at in range(read, len(log)) if re.search(pattern, log[at])), None)
            if found is None:
                sys.exit(f"waitlog timed out waiting for {pattern!r}")
            read = found + 1
            ready = ready or log[found] == "Home: new city ready"
    log.append(os.environ.get("FAKE_LOG_LINE", ""))
    (out / "game.log").write_text("\n".join(log) + "\n")
    if "-V" in walker:
        (out / f"{tag}.mp4").write_bytes(b"video")

    # The second still of a pair differs everywhere, unless FAKE_CHANGES names its run and scene:
    # then only the given pixel differs, or none.
    changes = json.loads(os.environ.get("FAKE_CHANGES", "{}"))

    def picture_of(name):
        scene, _, number = name.rpartition("-")
        image = Image.new("RGB", (64, 36))
        if number == "2":
            key = f"{run} {scene}"
            if key not in changes:
                image.paste((255, 255, 255), (0, 0, *image.size))
            elif changes[key]:
                image.putpixel(tuple(changes[key]), (255, 255, 255))
        return image

    # A live still is noise seeded by what the camera sees: the same in every run, one picture after
    # a drag and once settled, and another for every other view or moment. Its grain is 2 px, as
    # neighbouring pixels of a city picture are alike, so that one 1 px off differs by less than the
    # walk's level limit for a patch in place, and only the fit beside it tells.
    SIZE = (320, 180)

    def noise(view):
        half = (SIZE[0] // 2, SIZE[1] // 2)
        pixels = random.Random(view).randbytes(half[0] * half[1])
        grain = Image.frombytes("L", half, pixels).point(lambda value: 100 + value // 4)
        image = grain.resize(SIZE, Image.Resampling.BILINEAR).convert("RGB")
        if view == "opening":
            left, top, right, bottom = FINE_EDGED
            for x in range(left, right):
                smooth = x < SMOOTH_HALF[2] and fault != "no-smooth-pixels"
                image.paste((130 if smooth else 95 + 70 * (x % 2),) * 3, (x, top, x + 1, bottom))
        return image

    # The tile of the opening view that has fine edges, as the walk judges its smooth pixels alone: here
    # its left half is smooth and the other striped.
    FINE_EDGED = (150, 130, 160, 140)
    SMOOTH_HALF, EDGED_HALF = (150, 130, 155, 140), (155, 130, 160, 140)
    # A little over 1 % of one of the two boxes of bare stone in the 222 m view.
    PLANTS = (190, 170, 194, 171)

    def fine_edged_tile(image):
        # smooth-by-LEVELS and edges-by-LEVELS brighten one half of the tile.
        asked = re.fullmatch(r"(smooth|edges)-by-(\d+)", fault)
        if asked:
            box = SMOOTH_HALF if asked[1] == "smooth" else EDGED_HALF
            image.paste(image.crop(box).point(lambda value: value + int(asked[2])), box)

    def view_of(name):
        if fault == "frozen" and name == "water-near-2":
            name = "water-near-1"
        if name.startswith(("pan-", "orbit-")):
            view = name.partition("-")[0]
        else:
            view = "opening" if name.startswith("opening-") else name
        return "canal" if fault == "stuck" and view == "pan" else view

    def jittered(image, seed, levels):
        # Every pixel up to `levels` off, evenly either way, as no two TAA pictures are alike.
        pixels = random.Random(seed).randbytes(SIZE[0] * SIZE[1])
        off = Image.frombytes("L", SIZE, pixels).point(lambda value: value % (2 * levels + 1))
        return ImageChops.add(image, off.convert("RGB"), offset=-levels)

    # The share of the picture's width that a full ghost covers, from column 60, between the patches
    # that tell the camera. The strip is one of the walk's 32 tiles across.
    GHOST_WIDTHS = {"ghost-tenth": 0.1, "ghost-strip": 1 / 32}

    def ghosted(image):
        # The picture after a move, with the one of 2 px earlier still showing.
        earlier = ImageChops.offset(image, 2, 0)
        if fault == "ghost-quarter":
            return Image.blend(image, earlier, 0.25)
        if fault in GHOST_WIDTHS:
            left = 60
            box = (left, 0, left + round(GHOST_WIDTHS[fault] * SIZE[0]), SIZE[1])
            image.paste(earlier.crop(box), box)
        return image

    def rolled(image, px, radius):
        # The camera turned about the middle so that a point `radius` px out moves by `px`.
        return image.rotate(math.degrees(px / radius), resample=Image.Resampling.BICUBIC)

    # The stills after a move that still show the camera short of where it stops.
    SHORT_STILLS = {"hitch": "12", "short-hitch": "1", "late-rest": "123", "hazy-short": "1234"}

    def as_the_camera_stands(image, name):
        if fault == "turned-all" and name.startswith("pan-"):
            return rolled(image, 1, SIZE[0] / 2)
        moment = name.partition("-")[2]
        if not moment.startswith("after-"):
            return ImageChops.offset(image, 6, 0) if fault == "restless" and moment == "still" else image
        if moment[-1] in SHORT_STILLS.get(fault, ""):
            return ImageChops.offset(image, 6, 0)
        if fault == "turned-corners":
            # The corners of the picture move 5 px, those of its patches 3 to 5, the middle not at all.
            return rolled(image, 5, math.hypot(*SIZE) / 2)
        if fault == "turned-1px":
            return rolled(image, 1, SIZE[0] / 2)
        return ghosted(image)

    # How far TAA's sky is off SMAA's, red/green/blue, in even and in odd columns.
    SKY_OFF = {
        "sky-1.5-levels": ((1, 1, 1), (2, 2, 2)),
        "sky-red-3-levels": ((3, 0, 0), (3, 0, 0)),
    }
    # The two lower corners of the opening view, where the walk takes the sky's colour.
    SKY_CORNERS = ((0, 130, 50, 180), (270, 130, 320, 180))

    def off_in_the_sky(image, off):
        columns = Image.new("RGB", SIZE)
        for x in range(SIZE[0]):
            columns.paste(off[x % 2], (x, 0, x + 1, SIZE[1]))
        shifted = ImageChops.add(image, columns)
        for box in SKY_CORNERS:
            image.paste(shifted.crop(box), box)
        return image

    # The boxes of the known stairs fault on this picture: the three flights and the great stair of
    # the opening view, and the stone of the main stair at 222 m.
    FLIGHTS = {"hall": (155, 50, 166, 58), "west": (149, 75, 154, 93), "east": (168, 75, 172, 93),
               "great": (157, 68, 164, 106)}
    STONE = (153, 125, 172, 144)
    STONE_OFF = {"stone-3-off": 3, "stone-6-off": 6}

    def flickering_stairs():
        if fault == "stairs-flicker":
            # The upper rows of every box: two of a flight, one of the great stair with its low cap.
            return [(left, top, right, top + (1 if name == "great" else 2))
                    for name, (left, top, right, _) in FLIGHTS.items()]
        flight = FLIGHTS.get(fault.removesuffix("-flight-flickers"))
        return [flight] if flight else []

    # A tile of 10 px, clear of every box and of the patches that tell the camera.
    TILE = (200, 40, 210, 50)
    # Exactly COUNT pixels of a picture raised by LEVELS, row by row from a left, a top and a width:
    # inside a stair box, in TILE, in TILE's two lowest rows, or in the part of a tile that the hall
    # stairs' box leaves out. "outside" spreads them over the tiles that no box touches.
    RAISED_FROM = {"tile": (200, 40, 10), "foot": (200, 48, 10), "cut": (150, 50, 5),
                   **{name: (box[0], box[1], box[2] - box[0]) for name, box in FLIGHTS.items()}}

    def free_tiles():
        return [(left, top) for top in range(0, SIZE[1], 10) for left in range(0, SIZE[0], 10)
                if all(left + 10 <= box[0] or box[2] <= left or top + 10 <= box[1] or box[3] <= top
                       for box in FLIGHTS.values())]

    def raised_spot(place, at):
        if place != "outside":
            left, top, width = RAISED_FROM[place]
            return left + at % width, top + at // width
        tiles = free_tiles()
        left, top = tiles[at % len(tiles)]
        nth = at // len(tiles)
        return left + nth % 10, top + nth // 10

    def raise_pixels(image, name):
        # raise-PLACE-COUNT-by-LEVELS, in the second held still unless -in-SHOT names others.
        asked = re.fullmatch(r"raise-([a-z]+)-(\d+)-by-(\d+)(?:-in-([a-z0-9-]+))?", fault)
        if asked and name.startswith(asked[4] or "opening-2"):
            for at in range(int(asked[2])):
                spot = raised_spot(asked[1], at)
                image.putpixel(spot, tuple(level + int(asked[3]) for level in image.getpixel(spot)))

    def lifted(image, name):
        # lift-SHOT-by-LEVELS brightens those pictures all over, tile-lift-SHOT-by-LEVELS in TILE. Below
        # zero it darkens them. Of a part of a level, that share of the rows gets the next whole one.
        asked = re.fullmatch(r"(tile-)?lift-([a-z0-9-]+)-by-(-?\d+(?:\.\d+)?)", fault)
        if asked and name.startswith(asked[2]):
            left, top, right, bottom = TILE if asked[1] else (0, 0, *SIZE)
            levels = math.floor(float(asked[3]))
            parted = top + round((bottom - top) * (float(asked[3]) - levels))
            for box, by in (((left, top, right, parted), levels + 1), ((left, parted, right, bottom), levels)):
                if box[1] < box[3]:
                    image.paste(image.crop(box).point(lambda value: value + by), box)
        return image

    # The view before the pan, much brighter than the one after it, as a ghost of it shows.
    GHOSTS = {"ghost-fades-late": (("pan-after-1", "pan-after-2"), 0.5),
              "ghost-stays": (("pan-",), 0.3), "tenth-ghost-stays": (("pan-",), 0.1)}

    def with_the_view_before(image, name):
        shots, share = GHOSTS.get(fault, ((), 0))
        if not name.startswith(shots):
            return image
        return Image.blend(image, noise("canal").point(lambda value: value + 60), share)

    def black(name):
        # No two the same: one pixel a picture.
        image = Image.new("RGB", SIZE)
        image.putpixel((names.index(name), 0), (1, 1, 1))
        return image

    def flashing_patch(image, name):
        # 6x6 px, the 50x50 of the game's picture, in the stills that no colour is read from.
        level = {"opening-2": 255, "opening-3": 0}.get(name)
        if fault == "flashing-patch" and level is not None:
            image.paste((level,) * 3, (200, 40, 206, 46))

    def stood_in_for(name):
        # The TAA picture that NAME repeats pixel for pixel: same-A-as-B, or every opening still.
        if fault == "repeated-opening" and name.startswith("opening"):
            return "opening"
        asked = re.fullmatch(r"same-([a-z0-9-]+)-as-([a-z0-9-]+)", fault)
        return asked[2] if asked and asked[1] == name else name

    def shimmering(image, seed):
        # Every pixel 9 levels up or down, so that the mean colour stays and no two swing by more
        # than 20.
        pixels = random.Random(seed).randbytes(SIZE[0] * SIZE[1])
        lift = Image.frombytes("L", SIZE, pixels).point(lambda value: 18 * (value % 2))
        return ImageChops.add(image, lift.convert("RGB"), offset=-9)

    def live_picture_of(name):
        flat = re.fullmatch(r"flat-([a-z0-9-]+)-(\d+)", fault)
        if flat and flat[1] == name:
            return Image.new("RGB", SIZE, (int(flat[2]),) * 3)
        if taa and fault.startswith("black-") and name.startswith(fault.removeprefix("black-")):
            return black(name)
        stands_for = stood_in_for(name) if taa else name
        if stands_for != name:
            return live_picture_of(stands_for)
        image = noise(view_of(name))
        if name.startswith(("pan-", "orbit-")):
            image = as_the_camera_stands(image, name)
        image = with_the_view_before(image, name)
        if fault == "soft":
            image = image.filter(ImageFilter.GaussianBlur(2))
        if fault == "tinted":
            image = image.point(lambda value: value + 3)
        # Half the contrast, so that 6 px off is within the level limit for a patch in place.
        if fault == "hazy-short":
            image = image.point(lambda value: 100 + (value - 100) // 2)
        if fault in SKY_OFF and taa and name.startswith("opening"):
            image = off_in_the_sky(image, SKY_OFF[fault])
        if not taa:
            image = lifted(image, name)
            raise_pixels(image, name)
            return image
        seed = f"{view_of(name)} {name}" if fault != "frozen" else view_of(name)
        # TAA that has not settled yet: more noise everywhere, and far more in one tile of a corner.
        settling = fault == "settling" and "-after-" in name
        image = jittered(image, seed, 3 if settling else 1)
        if settling:
            box = (20, 10, 30, 20)
            image.paste(jittered(image, f"settling {seed}", 12).crop(box), box)
        if fault == "noisy-still" and name.endswith("-still"):
            image = jittered(image, f"noise {seed}", 16)
        image = lifted(image, name)
        raise_pixels(image, name)
        flashing_patch(image, name)
        if fault == "warm-city" and name.startswith("opening"):
            box = (88, 19, 238, 106)
            image.paste(image.crop(box).point(lambda value: value + 10), box)
        if name.startswith("opening"):
            for box in flickering_stairs():
                image.paste(jittered(image, f"{box} {seed}", 9).crop(box), box)
        if name.startswith("opening"):
            fine_edged_tile(image)
        if fault == "plants-on-the-stone" and name == "at-222":
            image.paste((90, 120, 60), PLANTS)
        if fault in STONE_OFF and name == "at-222":
            image.paste(image.crop(STONE).point(lambda value: value + STONE_OFF[fault]), STONE)
        # One tile's worth of every still shimmers, as a roof edge would.
        if fault == "shimmer":
            box = (100, 100, 110, 110)
            image.paste(shimmering(image, f"shimmer {seed}").crop(box), box)
        return image

    taken = live_picture_of if run.startswith("live-") else picture_of
    for name in names:
        if name != os.environ.get("FAKE_LOST_PICTURE") and fault != f"lost-{name}":
            taken(name).save(out / f"{tag}-{name}.png")
    """
)
FAKE_EXIT = 'sys.exit(int(os.environ.get("FAKE_STATUS", "0")))\n'


def gt_camera_source():
    """The rig as the game's pinned template revision has it, from Cargo's checkout."""
    manifest = (REPO / "Cargo.toml").read_text()
    revision = re.search(r'^gt_camera = \{[^}]*rev = "([0-9a-f]{40})"', manifest, re.MULTILINE)[1]
    cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    path = f"git/checkouts/rust-game-template-*/{revision[:7]}/crates/gt_camera/src/plugin.rs"
    found = next(cargo.glob(path), None)
    if found is None:
        raise FileNotFoundError(f"fetch the game's crates first: no {path} under {cargo}")
    return found.read_text()


# What one walk pixel of a right drag comes to in device counts, as kept pictures show (walk
# bc8760f9's water-near still against the release's canal mesh). A middle drag pans by one.
RIGHT_DRAG_COUNTS_PER_WALK_PIXEL = 2


@functools.cache
def rotate_rad_per_walk_pixel():
    """Read at the first turn, so that without the checkout only the tests that turn fail."""
    rate = re.search(
        r"^const ROTATE_SENSITIVITY: f32 = ([0-9.]+);$", gt_camera_source(), re.MULTILINE)[1]
    return float(rate) * RIGHT_DRAG_COUNTS_PER_WALK_PIXEL


class Rig:
    """The Table camera as the walk's steps move it: gt_camera's pan, zoom and orbit rules, from
    the opening view that live Home and F3 share (data/home/table.ron)."""

    BOUNDS = ((-600.0, 600.0), (-400.0, 400.0))

    def __init__(self):
        self.east, self.south = 0.0, 200.0
        self.yaw, self.tilt, self.distance = 0.0, 60.0, 970.0

    def play(self, step):
        """Takes the step's own input. A held key pans only while the walk sleeps."""
        kind, *values = step.split(":")
        if kind == "scroll":
            self.distance = min(max(self.distance * 0.9 ** (2 * int(values[0])), 5.0), 2400.0)
        elif kind == "drag":
            button, dx, dy = (int(value) for value in values[:3])
            if button == 2:
                # A share of the distance per pixel, whatever the window's size.
                self.pan_ground(-0.001 * dx, 0.001 * dy)
            else:
                self.yaw -= rotate_rad_per_walk_pixel() * dx
                tilted = self.tilt + math.degrees(rotate_rad_per_walk_pixel() * dy)
                self.tilt = min(max(tilted, 12.0), 86.0)

    def pan_ground(self, right, forward):
        """Both as shares of the distance."""
        sin, cos = math.sin(self.yaw), math.cos(self.yaw)
        east = self.east + self.distance * (right * cos - forward * sin)
        south = self.south - self.distance * (right * sin + forward * cos)
        (west_edge, east_edge), (north_edge, south_edge) = self.BOUNDS
        self.east = min(max(east, west_edge), east_edge)
        self.south = min(max(south, north_edge), south_edge)


def rig_at(steps, shot):
    rig = Rig()
    for step in steps[: steps.index(f"shot:{shot}")]:
        rig.play(step)
    return rig


def between(steps, first, last):
    return steps[steps.index(f"shot:{first}") : steps.index(f"shot:{last}")]


def seconds_of(step):
    kind, *values = step.split(":")
    if kind == "sleep":
        return float(values[0])
    if kind != "drag":
        return 0.0
    # The drag's own time, and its hold after the press and before the release.
    return float(values[3]) + 2 * float(values[4])


def write(path, text, executable=False):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    if executable:
        path.chmod(0o755)


def make_checkout(root, walker):
    """A checkout with a binary and a save, a factory with `walker` and a city release under
    `root`; returns the environment a TAA launcher needs."""
    write(root / "tree/target/playtest/aetherfall", "", executable=True)
    write(root / "tree/data/home/saves/board_day8.ron", "month")
    write(root / "tree" / ANTIALIASING_SOURCE, (REPO / ANTIALIASING_SOURCE).read_text())
    write(root / "factory/integrations/roadside/walk/walk.sh",
          f"#!{sys.executable}\n{walker}", executable=True)
    write(root / "release/city/parts.json", "{}")
    (root / "job").mkdir()
    return dict(
        os.environ,
        PWQ_TREE=str(root / "tree"),
        PWQ_OUT=str(root / "job"),
        PWQ_GPU_TARGET="90",
        DF_FACTORY=str(root / "factory"),
        AETHERFALL_CITY_WALK_DIR=str(root / "release/city"),
        AETHERFALL_CITY_WALK_LAYOUT_DIR=str(root / "release/city"),
        FAKE_CALLS=str(root / "calls.jsonl"),
    )


def calls_under(root):
    calls = root / "calls.jsonl"
    if not calls.exists():
        return []
    return [json.loads(line) for line in calls.read_text().splitlines()]


def make_taa_the_default(case):
    source = case.tree / ANTIALIASING_SOURCE
    text = source.read_text()
    moved = text.replace("    #[default]\n    Smaa,\n    Taa,\n",
                         "    Smaa,\n    #[default]\n    Taa,\n")
    case.assertNotEqual(moved, text, "the source marks SMAA as the default")
    source.write_text(moved)


class WalkTaaCase(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        self.tree = self.root / "tree"
        self.release = self.root / "release"
        self.env = make_checkout(self.root, FAKE_GAME + FAKE_EXIT)

    def walk(self, script=WALK, **changes):
        return subprocess.run(
            ["bash", str(script)],
            cwd=self.tree,
            env={**self.env, **changes},
            capture_output=True,
            text=True,
            timeout=60,
        )

    def runs(self):
        return calls_under(self.root)

    def good_walk(self, **changes):
        result = self.walk(**changes)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result

    def steps_of_a_walk(self):
        self.good_walk()
        return self.runs()[0]["steps"]

    def assert_fails(self, result, reason):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(reason, result.stderr)

    def assert_fails_for_that_alone(self, result, reason):
        """Every reason the pictures' judge gives matches the pattern."""
        self.assertNotEqual(result.returncode, 0, result.stdout)
        reasons = result.stderr.splitlines()[0].removeprefix("walk-taa: ").split("; ")
        self.assertEqual([each for each in reasons if not re.search(reason, each)], [], reasons)


class TheQueueTest(unittest.TestCase):
    def test_the_walk_is_a_group_of_its_own_and_takes_the_card_alone(self):
        verify = json.loads((WALK.parent.parent / "pwq.json").read_text())["phases"]["verify"]
        index = verify["run"].index('bash "$PWQ_TREE/tools/walk_taa.sh"')

        self.assertIn([index, index], verify["walk_groups"])
        self.assertIn(index, verify["gpu_exclusive"])


class TheRunsTest(WalkTaaCase):
    def test_smaa_then_taa_then_taa_at_one_and_a_half_run_live_home_in_motion(self):
        self.good_walk()

        runs = self.runs()
        self.assertEqual([run["run"] for run in runs], [*RUNS, *LIVE_RUNS])
        for run, (choice, scale) in zip(runs, (("smaa", "1"), ("taa", "1"), ("taa", "1.5"))):
            self.assertEqual(
                run["settings"],
                [
                    "display.mode = windowed",
                    "display.size = 2560x1440",
                    "display.vsync = off",
                    f"game.gfx_aa = {choice}",
                    f"game.gfx_scale = {scale}",
                    "game.gfx_home_look = off",
                    "game.clouds = high",
                    "game.gardens = high",
                    "game.steam = high",
                    "game.tooltips = off",
                    "game.next_step = off",
                ],
            )
            walker = run["walker"]
            self.assertEqual(walker[walker.index("-S") + 1], "2560x1440")
            self.assertEqual(walker[walker.index("-r") + 1], "Home shown after")
            self.assertIn("-V", walker)
            self.assertNotIn("-f", walker)
            self.assertEqual(run["game"][:-1], [*MOVING, "--home", "--continue", "--home-save"])

    def test_every_run_loads_its_own_copy_of_the_save(self):
        self.good_walk()

        runs = self.runs()
        self.assertEqual({run["saved_month"] for run in runs}, {"month"})
        self.assertEqual(len({run["save"] for run in runs}), len(RUNS) + len(LIVE_RUNS))
        for run in runs:
            self.assertTrue(run["save"].startswith(run["out"] + "/"), run["save"])

    def test_the_runs_take_the_same_input_after_the_scale_wait(self):
        self.good_walk()

        smaa, taa, scaled = (run["steps"] for run in self.runs()[: len(RUNS)])
        self.assertEqual(smaa, taa)
        self.assertEqual(smaa, scaled[1:])
        self.assertIn(r"1.5x,\spicture\s3840x2160", scaled[0])

    def test_f3_follows_the_loaded_city_and_the_windows_and_names_go_before_the_scenes(self):
        steps = self.steps_of_a_walk()

        order = [
            next(at for at, step in enumerate(steps) if part in step)
            for part in (r"new\scity\sready", "key:F3", r"Rock\sCity\sat\stick", "key:F1",
                         r"Home\swindows:\sHidden", "key:L", r"City\snames:\sHidden",
                         "shot:owner-start")
        ]
        self.assertEqual(order, sorted(order), steps)

    def test_every_drag_holds_still_at_both_ends(self):
        drags = [step for step in self.steps_of_a_walk() if step.startswith("drag:")]

        self.assertEqual([step for step in drags if not step.endswith(":0.2")], [])

    def test_a_run_stays_short(self):
        steps = self.steps_of_a_walk()

        self.assertLess(sum(seconds_of(step) for step in steps), 100)


class TheSceneTest(WalkTaaCase):
    def test_the_owners_scene_comes_first(self):
        steps = self.steps_of_a_walk()

        shots = [step[5:] for step in steps if step.startswith("shot:")]
        self.assertEqual(
            shots[:5],
            ["owner-start", "owner-front", "owner-orbit", "owner-stair", "owner-end"],
        )

    def test_it_looks_low_over_the_front_of_the_city_and_comes_nearer_by_wheel_alone(self):
        steps = self.steps_of_a_walk()
        start, front = rig_at(steps, "owner-start"), rig_at(steps, "owner-front")

        for rig in (start, front):
            self.assertTrue(12 <= rig.tilt <= 30, rig.tilt)
            self.assertAlmostEqual(rig.yaw, 0.0)
        self.assertTrue(200 <= front.distance <= 350, front.distance)
        self.assertGreater(start.distance, 1.5 * front.distance)
        approach = between(steps, "owner-start", "owner-front")
        self.assertFalse([step for step in approach if step.startswith(("drag:", "down:"))])
        self.assertGreater(len([step for step in approach if step.startswith("scroll:")]), 1)

    def test_it_orbits_slowly_and_ends_near_the_stair(self):
        steps = self.steps_of_a_walk()
        front, orbit = rig_at(steps, "owner-front"), rig_at(steps, "owner-orbit")
        stair = rig_at(steps, "owner-stair")

        self.assertAlmostEqual(math.degrees(abs(orbit.yaw - front.yaw)), 37, delta=1)
        self.assertAlmostEqual(orbit.distance, front.distance)
        self.assertLess(stair.distance, 80)
        self.assertAlmostEqual(stair.tilt, 78, delta=1)
        self.assertLess(math.dist((stair.east, stair.south), (0, 200)), 25)

    def test_no_key_pans_before_the_last_compared_scene(self):
        steps = self.steps_of_a_walk()

        last_compared = steps.index(f"shot:{PAIRS[-1]}-2")
        self.assertFalse([step for step in steps[:last_compared] if step.startswith("down:")])

    def assert_focus_within(self, shot, east, south):
        rig = rig_at(self.steps_of_a_walk(), shot)
        self.assertTrue(east[0] <= rig.east <= east[1], f"{shot}: {rig.east:.1f} m east")
        self.assertTrue(south[0] <= rig.south <= south[1], f"{shot}: {rig.south:.1f} m south")

    # The vats stand where data/home/steam.ron puts them.
    def test_the_steam_still_looks_across_at_the_vats(self):
        self.assert_focus_within("steam-1", east=(300, 325), south=(-43, 73))
        rig = rig_at(self.runs()[0]["steps"], "steam-1")
        self.assertTrue(250 <= rig.distance <= 450, rig.distance)
        self.assertAlmostEqual(rig.tilt, 18, delta=1)

    # The canal and the planting are where the installed release 2c4e6706 has them.
    def test_the_water_still_looks_at_the_canal(self):
        self.assert_focus_within("water-near-1", east=(135, 248), south=(52, 326))

    def test_the_garden_still_looks_at_the_planted_block(self):
        self.assert_focus_within("garden-wind-1", east=(-74, -62), south=(89, 121))
        self.assertLess(rig_at(self.runs()[0]["steps"], "garden-wind-1").distance, 70)

    def test_the_cloud_sea_still_is_taken_from_the_far_limit(self):
        self.assertEqual(rig_at(self.steps_of_a_walk(), "cloud-sea-1").distance, 2400.0)


class TheMotionTest(WalkTaaCase):
    def walk_with_changes(self, changes):
        return self.walk(FAKE_CHANGES=json.dumps(changes))

    def test_each_compared_pair_prints_the_share_of_its_part_that_changed(self):
        result = self.walk_with_changes({"smaa-1x steam": [32, 18], "smaa-1x cloud-sea": [2, 18]})

        self.assertEqual(result.returncode, 0, result.stderr)
        # The 64x36 picture's middle has 576 pixels, its two sides 1,152 together.
        for line in (
            "walk-taa: steam changed 1 of 576 pixels (0.174%) in its middle",
            "walk-taa: water-near changed 576 of 576 pixels (100.000%) in its middle",
            "walk-taa: garden-wind changed 576 of 576 pixels (100.000%) in its middle",
            "walk-taa: cloud-sea changed 1 of 1152 pixels (0.087%) at its sides",
        ):
            self.assertIn(line, result.stdout)
        self.assertEqual(result.stdout.count(" changed "), 4)

    def test_a_scene_standing_still_under_smaa_fails(self):
        for scene in PAIRS:
            with self.subTest(scene=scene):
                result = self.walk_with_changes({f"smaa-1x {scene}": None})
                self.assert_fails(result, f"{scene} did not move")

    def test_motion_beside_the_subject_does_not_vouch_for_it(self):
        middle, side = [32, 18], [2, 18]
        for scene, elsewhere in (("steam", side), ("garden-wind", side), ("cloud-sea", middle)):
            with self.subTest(scene=scene):
                result = self.walk_with_changes({f"smaa-1x {scene}": elsewhere})
                self.assert_fails(result, f"{scene} did not move")

    def test_the_taa_stills_are_not_compared(self):
        result = self.walk_with_changes({"taa-1x water-near": None, "taa-15x steam": None})

        self.assertEqual(result.returncode, 0, result.stderr)


class TheRefusalsTest(WalkTaaCase):
    def test_taa_that_was_asked_for_but_never_drew_fails(self):
        self.assert_fails(self.walk(FAKE_TAA_PASS="never"), "TAA never drew")
        self.assertEqual(len(self.runs()), 2)

    def test_taa_drawing_in_the_smaa_run_fails(self):
        self.assert_fails(self.walk(FAKE_TAA_PASS="always"), "TAA drew in the SMAA run")
        self.assertEqual(len(self.runs()), 1)

    def test_a_setting_that_did_not_arrive_fails(self):
        self.assert_fails(self.walk(FAKE_DRAWN="Smaa"), "did not draw with Taa")

    def test_a_second_antialiasing_in_one_run_fails(self):
        result = self.walk(FAKE_LOG_LINE="City look antialiasing: Taa")

        self.assert_fails(result, "also drew with another antialiasing")

    def test_a_scaled_run_without_its_size_line_fails(self):
        self.assert_fails(self.walk(FAKE_FAULT="taa-15x:no-scale-line"), "the walker failed")

    def test_a_run_at_1x_that_scales_the_picture_fails(self):
        line = "Render scale: 2x, picture 5120x2880, window 2560x1440"

        self.assert_fails(self.walk(FAKE_LOG_LINE=line), "not the render scale of this run")

    def test_steam_that_was_never_drawn_fails(self):
        self.assert_fails(self.walk(FAKE_FAULT="smaa-1x:no-steam"), "the steam was not drawn")

    def test_a_run_without_the_gardens_fails(self):
        self.assert_fails(self.walk(FAKE_FAULT="taa-1x:no-gardens"), "the gardens were not drawn")

    def test_a_lost_picture_fails(self):
        self.assert_fails(self.walk(FAKE_LOST_PICTURE="water-near-2"),
                          "missing picture water-near-2")

    def test_a_refusal_in_the_log_fails(self):
        for line in ("WARN Home: gardens unavailable reason=missing: no layout",
                     "WARN Home gardens: shader pipelines are still compiling after 30 s",
                     "wgpu validation error: a bad binding"):
            with self.subTest(line=line):
                self.assert_fails(self.walk(FAKE_LOG_LINE=line), "a refusal, an error or a panic")


class TheLiveRunsTest(WalkTaaCase):
    def live_runs(self):
        self.good_walk()
        runs = {run["run"]: run for run in self.runs()[len(RUNS):]}
        self.assertEqual(list(runs), list(LIVE_RUNS))
        return runs

    def test_each_runs_in_todays_light_at_1440_with_its_antialiasing_and_clouds(self):
        for name, run in self.live_runs().items():
            choice, clouds, held, scale = LIVE_RUNS[name]
            with self.subTest(run=name):
                self.assertEqual(
                    run["settings"],
                    [
                        "display.mode = windowed",
                        "display.size = 2560x1440",
                        "display.vsync = off",
                        f"game.gfx_aa = {choice}",
                        f"game.gfx_scale = {scale}",
                        "game.gfx_home_look = off",
                        f"game.clouds = {clouds}",
                        "game.gardens = high",
                        "game.steam = high",
                        "game.tooltips = off",
                        "game.next_step = off",
                    ],
                )
                motion = ["--reduce-motion"] if held == "held" else []
                self.assertEqual(run["game"][:-1],
                                 [*MOVING, *motion, "--home", "--continue", "--home-save"])

    def test_each_waits_for_its_antialiasing_and_stays_in_live_home(self):
        for name, run in self.live_runs().items():
            steps = run["steps"][1:] if name == "live-truth" else run["steps"]
            with self.subTest(run=name):
                self.assertNotIn("key:F3:0.2", steps)
                self.assertIn("antialiasing", steps[0])
                self.assertEqual("TAA" in steps[1], LIVE_RUNS[name][0] == "taa", steps[1])

    def test_the_held_runs_take_the_same_views_of_the_same_places(self):
        runs = self.live_runs()
        steps = runs["live-smaa"]["steps"]
        self.assertEqual([step for step in runs["live-taa"]["steps"] if "TAA" not in step][1:], steps[1:])

        self.assertEqual(rig_at(steps, "opening").distance, 970.0)
        self.assertAlmostEqual(rig_at(steps, "at-222").distance, 222, delta=1)
        self.assertAlmostEqual(rig_at(steps, "at-40").distance, 41.1, delta=0.1)
        canal = rig_at(steps, "canal")
        self.assertAlmostEqual(canal.east, 189, delta=1)
        self.assertAlmostEqual(canal.south, 200, delta=1)
        self.assertAlmostEqual(canal.tilt, 45, delta=1)
        self.assertAlmostEqual(canal.distance, 118, delta=1)

    def test_the_held_runs_take_four_stills_of_the_held_opening_view(self):
        steps = self.live_runs()["live-taa"]["steps"]

        stills = ["opening", "opening-2", "opening-3", "opening-4"]
        first, last = (steps.index(f"shot:{name}") for name in (stills[0], stills[-1]))
        between_them = steps[first : last + 1]
        self.assertEqual([step[5:] for step in between_them if step.startswith("shot:")], stills)
        self.assertEqual({step.split(":")[0] for step in between_them}, {"shot", "sleep"})

    def test_the_held_runs_take_eight_more_stills_for_the_hall_stairs(self):
        runs = self.live_runs()
        for run in ("live-taa", "live-smaa"):
            with self.subTest(run=run):
                steps = runs[run]["steps"]

                first, last = (steps.index(f"shot:opening-{number}") for number in (4, 12))
                expected = [step for number in range(5, 13) for step in ("sleep:0.7", f"shot:opening-{number}")]
                self.assertEqual(steps[first + 1 : last + 1], expected)

    def test_a_slow_pan_and_orbit_are_followed_by_stills_until_long_settled(self):
        steps = self.live_runs()["live-taa"]["steps"]

        for move in ("pan", "orbit"):
            first = steps.index(f"shot:{move}-after-1")
            with self.subTest(move=move):
                self.assertTrue(steps[first - 1].startswith("drag:"), steps[first - 1])
                self.assertGreaterEqual(float(steps[first - 1].split(":")[4]), 3)
                self.assertEqual(
                    steps[first : first + 11],
                    [f"shot:{move}-after-1", "sleep:0.5", f"shot:{move}-after-2", "sleep:0.5",
                     f"shot:{move}-after-3", "sleep:0.5", f"shot:{move}-after-4", "sleep:3",
                     f"shot:{move}-settled", "sleep:0.7", f"shot:{move}-still"],
                )
        turned = rig_at(steps, "orbit-after-1").yaw - rig_at(steps, "canal").yaw
        self.assertAlmostEqual(math.degrees(abs(turned)), 30, delta=1)

    def test_the_moving_run_pictures_the_canal_the_plants_and_a_pan_under_way(self):
        steps = self.live_runs()["live-moving"]["steps"]

        canal, garden = rig_at(steps, "water-near-1"), rig_at(steps, "garden-wind-1")
        self.assertAlmostEqual(canal.east, 189, delta=1)
        self.assertTrue(-74 <= garden.east <= -62 and 89 <= garden.south <= 121, vars(garden))
        self.assertEqual(steps[steps.index("shot:pan-moving") - 2], "down:Left")
        self.assertAlmostEqual(rig_at(steps, "pan-moving").distance, 41, delta=1)

    def test_the_truth_is_smaa_at_twice_the_scale_at_the_held_runs_own_places(self):
        runs = self.live_runs()
        truth, held = runs["live-truth"]["steps"], runs["live-taa"]["steps"]

        self.assertIn(r"2x,\spicture\s5120x2880", truth[0])
        self.assertEqual([step[5:] for step in truth if step.startswith("shot:")], TRUTH_STILLS)
        for still in TRUTH_STILLS:
            with self.subTest(still=still):
                self.assertEqual(vars(rig_at(truth, still)), vars(rig_at(held, still)))
                self.assertGreaterEqual(seconds_of(truth[truth.index(f"shot:{still}") - 1]), 3)

    def test_every_live_run_stays_short_and_all_but_the_truth_keep_a_video(self):
        for name, run in self.live_runs().items():
            with self.subTest(run=name):
                self.assertEqual("-V" in run["walker"], name != "live-truth")
                self.assertLess(sum(seconds_of(step) for step in run["steps"]), 100)


class TheLivePicturesTest(WalkTaaCase):
    def assert_live_fault_fails(self, fault, reason):
        self.assert_fails(self.walk(FAKE_FAULT=fault), reason)

    def printed(self, pattern, **changes):
        """The numbers of the one line the walk prints that matches the pattern."""
        output = self.good_walk(**changes).stdout
        found = re.search(pattern, output)
        self.assertIsNotNone(found, output)
        return [float(number) for number in found.groups()]

    def test_the_numbers_are_printed(self):
        output = self.good_walk().stdout

        for pattern in (r"sky differs by 0\.[0-4]\d levels", r"water differs by 0\.[0-4]\d levels",
                        r"opening holds 1\.0\d of SMAA's", r"pan: moved the view by 1\d\.\d\d levels",
                        r"orbit: at rest, .* over the picture .* in the worst tile"):
            self.assertRegex(output, pattern)

    def test_every_measured_number_says_what_it_leaves_unproven(self):
        output = self.good_walk().stdout

        measured = [line for line in output.splitlines()
                    if re.search(r" changed | differs? by | holds | moved the view | at rest, | stills of "
                                 r"| swing | mean colour,", line)]
        # 4 Rock City pairs, 3 colours, 4 stills' sharpness, the held view's difference and swing,
        # its swing over 20 levels, its worst tile over 8 and 20, the 4 views' colours by tile, the
        # fine-edged tile, the known stairs fault's 4 boxes over 8, 20 and 60 (there the hall stairs
        # twice) and its stone, the sky and city, and 2 live pairs. Each of 2 moves: how far it
        # moved, its 3 stills from the one at rest, its settled picture against SMAA's, its settled
        # pair over 8 and 20 over the picture and in the worst tile, and the tile colour of both
        # settled pictures.
        self.assertEqual(len(measured), 61, output)
        for line in measured:
            self.assertRegex(line, "unproven|no limit yet|does not prove")

    def test_the_rock_city_runs_say_that_their_taa_line_is_live_homes(self):
        output = self.good_walk().stdout

        claims = [line.split(":")[1].strip() for line in output.splitlines()
                  if "does not prove a TAA pass in the Rock City view" in line]
        self.assertEqual(claims, ["taa-1x", "taa-15x"])

    def test_live_home_that_draws_with_msaa_fails(self):
        self.assert_live_fault_fails("live-taa:msaa", "antialiasing")
        self.assertEqual(self.runs()[-1]["run"], "live-taa")

    def test_live_home_without_its_taa_pass_fails(self):
        self.assert_live_fault_fails("live-moving:no-taa-pass", "TAA")

    def test_live_home_outside_todays_light_fails(self):
        self.assert_live_fault_fails("live-smaa:golden", "not in today's light")

    def test_another_colour_under_taa_fails(self):
        self.assert_live_fault_fails("live-taa:tinted", "sky differs by 3.")

    def test_the_sky_may_be_further_off_than_a_surface_of_the_city(self):
        apart = self.printed(r"sky differs by ([\d.]+) levels.*limit 2\.00",
                             FAKE_FAULT="live-taa:sky-1.5-levels")

        self.assertAlmostEqual(apart[0], 1.5, delta=0.1)

    def test_one_channel_of_the_sky_over_its_limit_fails(self):
        result = self.walk(FAKE_FAULT="live-taa:sky-red-3-levels")

        self.assert_fails(result, "sky differs by ")
        self.assertNotIn("stone differs", result.stderr)

    def test_a_soft_still_under_taa_fails(self):
        self.assert_live_fault_fails("live-taa:soft", "opening is softer than SMAA's blurred")

    def test_a_full_ghost_on_a_tenth_of_the_picture_fails(self):
        self.assert_live_fault_fails("live-taa:ghost-tenth", "the pan smears in a tile")

    def test_a_trail_too_small_to_show_over_the_whole_picture_fails_in_its_tile(self):
        result = self.walk(FAKE_FAULT="live-taa:ghost-strip")

        self.assert_fails(result, "the pan smears in a tile")
        self.assertNotIn("smears over the picture", result.stderr)

    def test_a_quarter_ghost_of_the_edges_everywhere_fails_over_the_whole_picture(self):
        result = self.walk(FAKE_FAULT="live-taa:ghost-quarter")

        self.assert_fails(result, "the pan smears over the picture")
        self.assertNotIn("smears in a tile", result.stderr)

    SMEAR = (r"{move}: at rest, still \d of 4: the TAA picture is ([\d.]+) from the settled one.*and "
             r"([\d.]+) in the worst tile.*judged on still (\d) of the first 3 under TAA and (\d) under SMAA")

    def test_a_picture_at_rest_is_the_second_still_that_shows_the_settled_camera(self):
        _, _, under_taa, under_smaa = self.printed(self.SMEAR.format(move="pan"))

        self.assertEqual((under_taa, under_smaa), (2, 2))

    def test_taa_still_settling_is_a_camera_at_rest_and_passes(self):
        moved, worst, under_taa, _ = self.printed(self.SMEAR.format(move="orbit"),
                                                  FAKE_FAULT="live-taa:settling")

        # Job d5247f83 read 1.81 and 7.0 as the orbit came to rest.
        self.assertTrue(1.6 <= moved <= 2.0, moved)
        self.assertTrue(5.0 <= worst <= 7.0, worst)
        self.assertEqual(under_taa, 2)

    def test_a_hitch_before_the_last_steps_does_not_fail_a_good_run(self):
        moved, _, under_taa, under_smaa = self.printed(
            self.SMEAR.format(move="orbit"), FAKE_FAULT="live-taa:short-hitch")

        self.assertEqual((under_taa, under_smaa), (3, 2))
        self.assertLess(moved, 1.0)

    def test_a_hitch_across_two_stills_fails_as_still_moving_or_smeared(self):
        self.assert_live_fault_fails("live-taa:hitch", "under TAA: still moving, or smeared")

    def test_a_strong_ghost_is_not_waited_away(self):
        result = self.walk(FAKE_FAULT="live-taa:ghost-fades-late")

        self.assert_fails_for_that_alone(result, "after the pan under TAA: still moving, or smeared")

    def test_a_still_far_off_that_fits_nowhere_better_is_not_at_rest(self):
        result = self.walk(FAKE_FAULT="live-taa:lift-pan-after-by-15")

        self.assert_fails_for_that_alone(result, "after the pan under TAA: still moving, or smeared")

    def test_a_tile_just_over_the_smear_limit_fails(self):
        result = self.walk(FAKE_FAULT="live-taa:tile-lift-pan-after-by-9")

        self.assert_fails_for_that_alone(result, "the pan smears in a tile")

    def test_a_tile_just_under_the_smear_limit_passes(self):
        _, worst, _, _ = self.printed(self.SMEAR.format(move="pan"),
                                      FAKE_FAULT="live-taa:tile-lift-pan-after-2-by-8")

        self.assertTrue(6.5 < worst < 7.0, worst)

    def test_a_ghost_that_never_fades_fails_against_smaas_settled_picture(self):
        result = self.walk(FAKE_FAULT="live-taa:ghost-stays")

        self.assert_fails_for_that_alone(result, "the pan's settled picture under TAA|pan-(settled|still): ")

    def test_black_pictures_after_a_move_fail(self):
        for move in ("pan", "orbit"):
            with self.subTest(move=move):
                result = self.walk(FAKE_FAULT=f"live-taa:black-{move}")

                self.assert_fails_for_that_alone(
                    result, f"the {move}'s settled picture under TAA|{move}-(settled|still): mean colour")

    def test_a_turned_camera_in_every_taa_picture_of_a_move_fails_against_smaas(self):
        result = self.walk(FAKE_FAULT="live-taa:turned-all")

        self.assert_fails_for_that_alone(
            result, "the pan's settled picture under TAA shows another camera than SMAA's|"
                    "pan-(settled|still): mean colour")
        self.assertIn("the pan's settled picture under TAA shows another camera than SMAA's", result.stderr)

    def test_a_settled_picture_6_levels_off_smaas_fails_and_4_passes(self):
        result = self.walk(FAKE_FAULT="live-taa:lift-pan-by-6")

        self.assert_fails_for_that_alone(
            result, r"the pan's settled picture under TAA is [56]\.\d\d levels|pan-(settled|still): mean colour")
        self.assertRegex(result.stderr, r"the pan's settled picture under TAA is [56]\.\d\d levels")
        self.good_walk(FAKE_FAULT="live-taa:lift-pan-by-4")

    def test_one_opening_picture_four_times_fails(self):
        result = self.walk(FAKE_FAULT="live-taa:repeated-opening")

        self.assert_fails_for_that_alone(result, "TAA's opening.* and opening-.* are pixel for pixel")

    def test_two_later_stills_for_the_hall_stairs_may_be_alike(self):
        # TAA's jitter comes round again every 8 pictures, so among twelve stills some share it.
        self.good_walk(FAKE_FAULT="live-taa:same-opening-9-as-opening-5")

    def test_a_repeated_still_of_a_move_fails(self):
        for first, second in (("pan-after-1", "pan-after-2"), ("pan-settled", "pan-still"),
                              ("orbit-after-3", "orbit-after-4")):
            with self.subTest(second=second):
                result = self.walk(FAKE_FAULT=f"live-taa:same-{second}-as-{first}")

                self.assert_fails_for_that_alone(
                    result, f"TAA's {first} and {second} are pixel for pixel the same")

    def test_noise_between_the_two_settled_pictures_fails(self):
        result = self.walk(FAKE_FAULT="live-taa:noisy-still")

        self.assert_fails_for_that_alone(result, "(pan|orbit)'s two settled pictures")
        for move in ("pan", "orbit"):
            self.assertIn(f"the {move}'s two settled pictures", result.stderr)

    def test_the_settled_pair_is_held_to_half_a_percent_and_a_tenth(self):
        # Of 57,600 pixels.
        for move in ("pan", "orbit"):
            for count, levels in ((289, 14), (58, 40)):
                with self.subTest(move=move, levels=levels):
                    fault = f"raise-outside-{count}-by-{levels}-in-{move}-still"
                    result = self.walk(FAKE_FAULT=f"live-taa:{fault}")

                    over = 8 if levels == 14 else 20
                    self.assert_fails_for_that_alone(
                        result, f"the {move}'s two settled pictures.*by more than {over} levels")
                    self.good_walk(FAKE_FAULT=f"live-taa:{fault.replace(str(count), str(count - 1))}")

    def test_smaas_own_move_may_not_make_room_for_a_smear(self):
        # 20,000 and 14,000 of 57,600 pixels by 1 level: 0.35 and 0.24 levels over the picture.
        result = self.walk(FAKE_FAULT="live-smaa:raise-outside-20000-by-1-in-pan-after")

        self.assert_fails_for_that_alone(result, "SMAA's own pictures after the pan differ")
        self.good_walk(FAKE_FAULT="live-smaa:raise-outside-14000-by-1-in-pan-after")

    def test_a_camera_that_rests_too_late_fails_and_says_so(self):
        self.assert_live_fault_fails(
            "live-taa:late-rest", "the camera never came to rest after the pan under TAA")

    def test_a_camera_turned_a_little_at_the_edges_fails(self):
        for fault in ("turned-corners", "turned-1px"):
            for run, edges in (("live-taa", "TAA"), ("live-smaa", "SMAA")):
                with self.subTest(fault=fault, run=run):
                    self.assert_live_fault_fails(
                        f"{run}:{fault}", f"the camera never came to rest after the orbit under {edges}")

    def test_a_camera_6_px_short_in_a_hazy_picture_is_not_at_rest(self):
        self.assert_live_fault_fails(
            "live-taa:hazy-short", "the camera never came to rest after the pan under TAA")

    def test_settled_pictures_of_two_cameras_fail(self):
        self.assert_live_fault_fails(
            "live-taa:restless", "the camera still moved under TAA when the pan's settled pictures")

    def test_a_lost_drag_fails_under_taa_though_no_two_taa_pictures_are_alike(self):
        self.assert_live_fault_fails("live-taa:stuck", "the pan left the TAA picture as it was")

    def test_a_lost_drag_fails_under_smaa(self):
        self.assert_live_fault_fails("live-smaa:stuck", "the pan did not move the view under SMAA")

    def test_a_picture_that_stands_still_while_the_scene_moves_fails(self):
        self.assert_live_fault_fails("live-moving:frozen", "water-near stood still")

    def test_a_black_or_one_coloured_picture_of_the_moving_run_fails(self):
        for shot, level in (("water-near-1", 0), ("water-near-2", 0), ("garden-wind-1", 0),
                            ("garden-wind-2", 0), ("pan-moving", 0), ("pan-moving", 90)):
            with self.subTest(shot=shot, level=level):
                result = self.walk(FAKE_FAULT=f"live-moving:flat-{shot}-{level}")

                self.assert_fails_for_that_alone(result, f"live {shot} is one colour")

    def test_a_still_view_prints_how_much_its_stills_differ_under_taa_and_smaa(self):
        line = (r"4 stills of the held opening view.*over the picture TAA ([\d.]+), SMAA ([\d.]+) levels; "
                r"in the worst tile TAA ([\d.]+), SMAA ([\d.]+) levels.*no limit yet")

        over_taa, over_smaa, tile_taa, tile_smaa = self.printed(line)
        self.assertEqual((over_smaa, tile_smaa), (0.0, 0.0))
        self.assertTrue(0 < over_taa <= tile_taa < 2, (over_taa, tile_taa))

    SWINGING = r"([\d.]+)% of the pixels swing by more than 8 levels under TAA.*and ([\d.]+)% under SMAA"

    def test_a_calm_held_view_passes_with_no_pixel_swinging(self):
        self.assertEqual(self.printed(self.SWINGING), [0.0, 0.0])

    def test_a_patch_of_shimmer_is_within_the_views_share_and_fails_in_its_tile(self):
        result = self.walk(FAKE_FAULT="live-taa:shimmer")

        self.assert_fails_for_that_alone(
            result, "flickers under TAA in a tile|two settled pictures under TAA differ in a tile")
        under_taa = float(re.search(self.SWINGING, result.stdout)[1])
        self.assertTrue(0 < under_taa <= 0.5, under_taa)

    def mean_colours(self, part, output):
        """The mean colour of the opening view's part under TAA and under SMAA."""
        line = (rf"opening {part}: mean colour, red/green/blue, under TAA ([\d.]+)/([\d.]+)/([\d.]+), "
                r"under SMAA ([\d.]+)/([\d.]+)/([\d.]+)")
        numbers = [float(number) for number in re.search(line, output).groups()]
        return numbers[:3], numbers[3:]

    def test_the_sky_and_the_city_of_the_opening_view_are_measured_apart(self):
        output = self.walk(FAKE_FAULT="live-taa:warm-city").stdout
        city_taa, city_smaa = self.mean_colours("city", output)
        sky_taa, sky_smaa = self.mean_colours("sky", output)

        for under_taa, under_smaa in zip(city_taa, city_smaa):
            self.assertAlmostEqual(under_taa - under_smaa, 10, delta=0.5)
        for under_taa, under_smaa in zip(sky_taa, sky_smaa):
            self.assertAlmostEqual(under_taa - under_smaa, 0, delta=0.5)

    def test_a_shimmering_tile_shows_in_the_stills_and_is_not_called_smear(self):
        line = r"in the worst tile TAA ([\d.]+), SMAA"

        result = self.walk(FAKE_FAULT="live-taa:shimmer")

        self.assertGreater(float(re.search(line, result.stdout)[1]), 8)
        self.assertNotIn("smears", result.stderr)


class ThePicturesAfterAMoveTest(WalkTaaCase):
    """A tile of the fake picture has 100 pixels."""

    def test_a_settled_tile_6_levels_off_smaas_fails_and_4_passes(self):
        for move, moment in itertools.product(("pan", "orbit"), ("settled", "still")):
            shot = f"{move}-{moment}"
            with self.subTest(shot=shot):
                result = self.walk(FAKE_FAULT=f"live-taa:tile-lift-{shot}-by-6")

                self.assert_fails_for_that_alone(
                    result, rf"{shot}: mean colour .* in the tile at 1600:320, over 5\.00")
                self.good_walk(FAKE_FAULT=f"live-taa:tile-lift-{shot}-by-4")

    def test_a_tile_that_flashes_between_the_two_settled_pictures_fails(self):
        # Over 8 % of the tile by 14 levels, over 3 % by 40; one pixel less passes.
        for move in ("pan", "orbit"):
            for count, levels, over in ((9, 14, 8), (4, 40, 20)):
                with self.subTest(move=move, over=over):
                    fault = f"live-taa:raise-tile-{count}-by-{levels}-in-{move}-still"
                    result = self.walk(FAKE_FAULT=fault)

                    self.assert_fails_for_that_alone(
                        result, f"the {move}'s two settled pictures .* in a tile.*more than {over} levels")
                    self.good_walk(FAKE_FAULT=fault.replace(f"tile-{count}", f"tile-{count - 1}"))

    def test_a_smear_in_a_still_after_the_judged_one_fails(self):
        for move, number in itertools.product(("pan", "orbit"), (3, 4)):
            with self.subTest(move=move, still=number):
                fault = f"live-taa:tile-lift-{move}-after-{number}-by"
                result = self.walk(FAKE_FAULT=f"{fault}-9")

                self.assert_fails_for_that_alone(result, f"the {move} smears in a tile on still {number}")
                self.good_walk(FAKE_FAULT=f"{fault}-7")

    def test_a_black_fourth_still_fails(self):
        result = self.walk(FAKE_FAULT="live-taa:black-pan-after-4")

        self.assert_fails_for_that_alone(result, "the pan smears .* on still 4")


class TheColourOfTheViewsTest(WalkTaaCase):
    def assert_colour_fails(self, fault, reason):
        self.assert_fails_for_that_alone(self.walk(FAKE_FAULT=f"live-taa:{fault}"), reason)

    def test_the_middle_of_the_city_10_levels_brighter_fails(self):
        self.assert_colour_fails("warm-city", "opening: mean colour")

    def test_a_close_view_20_levels_brighter_all_over_fails(self):
        self.assert_colour_fails("lift-at-40-by-20", "at-40: mean colour")

    def test_a_view_3_levels_off_as_a_whole_fails_and_1_passes(self):
        self.assert_colour_fails("lift-at-40-by-3", r"at-40: mean colour .* over the view, over 2\.00")
        self.good_walk(FAKE_FAULT="live-taa:lift-at-40-by-1")

    def test_a_tile_6_levels_off_fails_and_4_passes(self):
        for shot in ("opening", "canal", "at-40"):
            with self.subTest(shot=shot):
                self.assert_colour_fails(f"tile-lift-{shot}-by-6",
                                         f"{shot}: mean colour .* in the tile at 1600:320, over 5\\.00")
                self.good_walk(FAKE_FAULT=f"live-taa:tile-lift-{shot}-by-4")

    def test_the_fine_edged_tile_is_judged_by_its_smooth_pixels(self):
        self.assert_colour_fails("smooth-by-4", r"smooth pixels of the tile at 1200:1040 .* over 2\.00")
        self.good_walk(FAKE_FAULT="live-taa:smooth-by-1")

    def test_edges_alone_fail_the_fine_edged_tile_only_over_8_levels(self):
        # Half of the tile by 14 levels is 7 over the whole, which fails any other tile.
        self.good_walk(FAKE_FAULT="live-taa:edges-by-14")
        self.assert_colour_fails("edges-by-20", r"fine-edged tile at 1200:1040 differs by .* over 8\.00")

    def test_a_fine_edged_tile_without_smooth_pixels_fails(self):
        self.assert_colour_fails("no-smooth-pixels", "of the tile at 1200:1040 is smooth, under 10%")

    def test_plants_on_the_bare_stone_fail_by_name(self):
        self.assert_colour_fails("plants-on-the-stone", r"plants or deep shade on the bare stone of at-222: .* at 1490:1330")

    def test_the_222_m_view_has_a_cap_of_12_and_a_half_levels(self):
        self.assert_colour_fails("tile-lift-at-222-by-13", r"at-222: mean colour .*, over 12\.50")
        self.good_walk(FAKE_FAULT="live-taa:tile-lift-at-222-by-12")

    def test_the_222_m_cap_is_gone_once_taa_is_the_default(self):
        make_taa_the_default(self)

        self.assert_colour_fails("tile-lift-at-222-by-6", r"at-222: mean colour .*, over 5\.00")
        self.good_walk(FAKE_FAULT="live-taa:tile-lift-at-222-by-4")


class TheTruthTest(WalkTaaCase):
    """Where SMAA itself is off, TAA may be near the truth instead: SMAA at Render scale 2."""

    # SMAA at 1x draws the new paving up to 6 levels lighter than the truth.
    LIGHT_SMAA = "live-smaa:tile-lift-{shot}-by-{levels}"

    def of_the_truth(self, fault):
        return self.walk(FAKE_FAULT=f"live-truth:{fault}")

    def test_a_tile_far_from_smaa_and_near_the_truth_passes_and_is_counted(self):
        for shot in (*TRUTH_STILLS, "pan-still", "orbit-still"):
            with self.subTest(shot=shot):
                output = self.good_walk(FAKE_FAULT=self.LIGHT_SMAA.format(shot=shot, levels=6)).stdout

                self.assertRegex(output, rf"walk-taa: {shot}: mean colour .* 1 more tile .* at most 3\.00 from the truth")

    def test_a_tile_far_from_smaa_in_a_view_without_a_truth_fails(self):
        result = self.walk(FAKE_FAULT=self.LIGHT_SMAA.format(shot="opening", levels=6))

        self.assert_fails_for_that_alone(result, r"opening: mean colour .* in the tile at 1600:320, over 5\.00")

    def test_taa_2_or_3_percent_darker_than_the_truth_fails(self):
        # On the kept paving, about 175 levels light, TAA is 1 level darker than the truth. 2 % more
        # is 4 to 5 levels, 3 % is 6; there SMAA is 3 levels and more lighter than the truth.
        for shot, darker in itertools.product(("canal", "at-40", "pan-settled", "orbit-settled"), (4, 6)):
            with self.subTest(shot=shot, darker=darker):
                light = self.LIGHT_SMAA.format(shot=shot, levels=3)
                result = self.walk(FAKE_FAULT=f"{light},live-taa:tile-lift-{shot}-by--{darker}")

                self.assert_fails_for_that_alone(
                    result, rf"{shot}: mean colour .* in the tile at 1600:320, over 5\.00 .* the truth")

    def test_just_under_3_levels_from_the_truth_passes_and_just_over_fails(self):
        # The drawn noise moves a tile's mean by up to 0.15.
        for shot in TRUTH_STILLS:
            with self.subTest(shot=shot):
                fault = f"{self.LIGHT_SMAA.format(shot=shot, levels=3)},live-taa:tile-lift-{shot}-by--"
                self.good_walk(FAKE_FAULT=f"{fault}2.7")

                self.assert_fails_for_that_alone(
                    self.walk(FAKE_FAULT=f"{fault}3.3"),
                    rf"{shot}: mean colour .* in the tile at 1600:320, over 5\.00 and over 3\.00 from the truth")

    def test_what_both_taa_and_the_truth_lack_in_a_tile_fails(self):
        for shot in TRUTH_STILLS:
            with self.subTest(shot=shot):
                self.good_walk(FAKE_FAULT=self.LIGHT_SMAA.format(shot=shot, levels=7.7))

                self.assert_fails_for_that_alone(
                    self.walk(FAKE_FAULT=self.LIGHT_SMAA.format(shot=shot, levels=8.3)),
                    rf"{shot}: mean colour .* in the tile at 1600:320, over 5\.00 and over 8\.00, where the truth")

    def test_a_truth_of_another_brightness_fails_though_every_tile_is_near_smaas(self):
        for still in TRUTH_STILLS:
            with self.subTest(still=still):
                self.good_walk(FAKE_FAULT=f"live-truth:lift-{still}-by-0.9")

                self.assert_fails_for_that_alone(
                    self.of_the_truth(f"lift-{still}-by-1.2"),
                    rf"the truth of {still} differs by 1\.\d+ levels from SMAA's over the view, over 1\.00")

    def test_a_ghost_of_a_tenth_that_stays_fails_in_its_tiles(self):
        self.assert_fails(self.walk(FAKE_FAULT="live-taa:tenth-ghost-stays"),
                          "pan-settled: mean colour differs by")

    def test_a_truth_that_did_not_draw_with_smaa_at_twice_the_scale_fails(self):
        for fault, reason in (("draws-taa", "the walker failed"), ("taa-pass", "TAA drew in the SMAA run"),
                              ("no-scale-line", "the walker failed"), ("golden", "not in today's light")):
            with self.subTest(fault=fault):
                self.assert_fails(self.of_the_truth(fault), reason)

    def test_a_missing_truth_picture_fails_though_every_tile_is_near_smaas(self):
        for still in TRUTH_STILLS:
            with self.subTest(still=still):
                self.assert_fails(self.of_the_truth(f"lost-{still}"), f"missing picture {still}")

    def test_a_truth_of_another_camera_fails(self):
        self.assert_fails_for_that_alone(self.of_the_truth("turned-all"),
                                         "the truth of pan-settled shows another camera than SMAA's")


class TheHeldViewOutsideTheStairsTest(WalkTaaCase):
    """The fake picture has 57,084 pixels outside the four stair boxes."""

    SHARES = (r"outside the stair boxes: ([\d.]+)% of the pixels swing by more than {levels} levels "
              r"under TAA")

    def assert_fails_for_the_levels_alone(self, fault, levels, other_levels):
        result = self.walk(FAKE_FAULT=f"live-taa:{fault}")

        self.assert_fails(result, f"swing by more than {levels} levels, over ")
        self.assertNotIn(f"swing by more than {other_levels} levels", result.stderr)
        self.assertNotIn("known stairs fault", result.stderr)

    def shares_of_a_good_walk(self, fault):
        output = self.good_walk(FAKE_FAULT=f"live-taa:{fault}").stdout
        return [float(re.search(self.SHARES.format(levels=levels), output)[1]) for levels in (8, 20)]

    def test_just_over_1_percent_swinging_by_9_to_20_levels_fails(self):
        self.assert_fails_for_the_levels_alone("raise-outside-571-by-14", 8, 20)

    def test_just_under_1_percent_swinging_by_9_to_20_levels_passes(self):
        self.assertEqual(self.shares_of_a_good_walk("raise-outside-570-by-14"), [0.999, 0.0])

    def test_just_over_a_tenth_percent_swinging_by_over_20_levels_fails(self):
        self.assert_fails_for_the_levels_alone("raise-outside-58-by-40", 20, 8)

    def test_just_under_a_tenth_percent_swinging_by_over_20_levels_passes(self):
        self.assertEqual(self.shares_of_a_good_walk("raise-outside-57-by-40"), [0.1, 0.1])


class TheTilesOfTheHeldViewTest(WalkTaaCase):
    """A tile of the fake picture has 100 pixels."""

    def assert_tile_fails(self, fault, levels):
        result = self.walk(FAKE_FAULT=f"live-taa:{fault}")

        self.assert_fails_for_that_alone(
            result, f"flickers under TAA in a tile.*swing by more than {levels} levels")

    def test_over_8_percent_of_a_tile_swinging_fails_and_8_percent_passes(self):
        self.assert_tile_fails("raise-tile-9-by-14", 8)
        self.good_walk(FAKE_FAULT="live-taa:raise-tile-8-by-14")

    def test_over_3_percent_of_a_tile_swinging_hard_fails_and_3_percent_passes(self):
        self.assert_tile_fails("raise-tile-4-by-40", 20)
        self.good_walk(FAKE_FAULT="live-taa:raise-tile-3-by-40")

    def test_a_flashing_patch_fails(self):
        for levels in (8, 20):
            self.assert_tile_fails("flashing-patch", f"({levels}|8|20)")

    def test_a_tile_that_a_box_cuts_counts_by_its_pixels_outside(self):
        # 5 of the 60 pixels that the hall stairs' box leaves of this tile.
        self.assert_tile_fails("raise-cut-5-by-14", 8)

    def walk_with_the_great_stair_at(self, box, **changes):
        for name in ("walk_taa.sh", "walk_flags.sh"):
            write(self.root / "copy" / name, WALK.with_name(name).read_text())
        script = self.root / "copy/walk_taa.sh"
        text = script.read_text()
        moved = text.replace("(1258, 540, 1312, 845)", box)
        self.assertNotEqual(moved, text)
        script.write_text(moved)
        return self.walk(script, **changes)

    def test_a_tile_with_under_a_quarter_outside_the_boxes_is_left_out(self):
        fault = "live-taa:raise-foot-5-by-40"

        left_out = self.walk_with_the_great_stair_at("(1600, 320, 1680, 384)", FAKE_FAULT=fault)
        counted = self.walk_with_the_great_stair_at("(1600, 320, 1680, 376)", FAKE_FAULT=fault)

        self.assertEqual(left_out.returncode, 0, left_out.stderr)
        self.assert_fails(counted, "flickers under TAA in a tile")


def stair_boxes():
    """The stair boxes as the walk's source lists them."""
    found = re.search(r"^STAIR_BOXES = (\{.*?^\})", WALK.read_text(), re.MULTILINE | re.DOTALL)
    return {name: box for name, (box, *_) in ast.literal_eval(found[1]).items()}


class TheStairBoxesTest(unittest.TestCase):
    def test_no_two_overlap_so_that_no_pixel_is_left_out_twice(self):
        for (first, a), (second, b) in itertools.combinations(stair_boxes().items(), 2):
            with self.subTest(first=first, second=second):
                apart = a[2] <= b[0] or b[2] <= a[0] or a[3] <= b[1] or b[3] <= a[1]
                self.assertTrue(apart, (a, b))


class TheKnownStairsFaultTest(WalkTaaCase):
    CAPS = {"hall stairs": 45.0, "west side flights": 27.0, "east side flights": 25.0,
            "great stair": 7.0}
    FLICKER = (r"KNOWN STAIRS FAULT, {flight}: ([\d.]+)% of its pixels swing by more than 8 levels "
               r"under TAA across the held stills, ([\d.]+)% under SMAA \({rule}")
    STONE = r"KNOWN STAIRS FAULT, main stair stone: differs by ([\d.]+) levels.*\({rule}"
    TOLERATED = "cap .*, tolerated while TAA is not the default"

    def numbers(self, pattern, output):
        found = re.search(pattern, output)
        self.assertIsNotNone(found, output)
        return [float(number) for number in found.groups()]

    def test_a_good_walk_prints_each_part_with_its_cap(self):
        output = self.good_walk().stdout

        self.assertEqual(output.count("KNOWN STAIRS FAULT"), 14, output)
        for flight, cap in self.CAPS.items():
            rule = f"cap {cap:.3f}%, tolerated while TAA is not the default"
            self.assertEqual(self.numbers(self.FLICKER.format(flight=flight, rule=rule), output),
                             [0.0, 0.0])
        self.numbers(self.STONE.format(rule="cap 4.50 levels, tolerated"), output)

    def test_flicker_inside_the_caps_passes_and_is_not_counted_in_the_rest_of_the_view(self):
        output = self.good_walk(FAKE_FAULT="live-taa:stairs-flicker").stdout

        for flight, cap in self.CAPS.items():
            with self.subTest(flight=flight):
                pattern = self.FLICKER.format(flight=flight, rule=self.TOLERATED)
                under_taa, _ = self.numbers(pattern, output)
                self.assertTrue(0.5 < under_taa <= cap, under_taa)
        self.assertEqual(self.numbers(TheLivePicturesTest.SWINGING, output), [0.0, 0.0])

    def test_stone_inside_its_cap_passes(self):
        output = self.good_walk(FAKE_FAULT="live-taa:stone-3-off").stdout

        (apart,) = self.numbers(self.STONE.format(rule=self.TOLERATED), output)
        self.assertTrue(1.0 < apart <= 4.5, apart)

    def test_a_flight_over_its_cap_fails_by_its_name_alone(self):
        for flight in self.CAPS:
            with self.subTest(flight=flight):
                fault = f"{flight.split()[0]}-flight-flickers"
                result = self.walk(FAKE_FAULT=f"live-taa:{fault}")

                self.assert_fails(result, f"known stairs fault: {flight}: ")
                self.assertEqual(result.stderr.count("known stairs fault"), 1, result.stderr)

    def test_the_great_stair_just_over_its_cap_fails_by_its_name_alone(self):
        result = self.walk(FAKE_FAULT="live-taa:raise-great-19-by-14")

        self.assert_fails(result, "known stairs fault: great stair: ")
        self.assertIn("over 7.000%", result.stderr)
        self.assertEqual(result.stderr.count("known stairs fault"), 1, result.stderr)
        self.assertNotIn("the held view flickers", result.stderr)

    def test_the_great_stair_just_inside_its_cap_passes(self):
        output = self.good_walk(FAKE_FAULT="live-taa:raise-great-18-by-14").stdout

        pattern = self.FLICKER.format(flight="great stair", rule=self.TOLERATED)
        self.assertEqual(self.numbers(pattern, output), [6.767, 0.0])

    def test_the_great_stair_inside_its_cap_fails_while_taa_is_the_default(self):
        make_taa_the_default(self)

        result = self.walk(FAKE_FAULT="live-taa:raise-great-18-by-14")

        self.assert_fails(result, "known stairs fault: great stair: ")
        self.assertIn("over 0.500%", result.stderr)
        self.assertEqual(result.stderr.count("known stairs fault"), 1, result.stderr)

    # Each box: its pixels just over and just under the cap over 20 levels, of 88, 90, 72 and 266.
    GLARING = {"hall stairs": (27, 26, "30.000%"), "west side flights": (10, 9, "11.000%"),
               "east side flights": (8, 7, "11.000%"), "great stair": (3, 2, "1.000%")}

    def test_stair_pixels_flashing_hard_fail_over_their_second_cap(self):
        for box, (over, under, cap) in self.GLARING.items():
            with self.subTest(box=box):
                place = box.split()[0]
                result = self.walk(FAKE_FAULT=f"live-taa:raise-{place}-{over}-by-40")

                self.assert_fails_for_that_alone(
                    result, f"known stairs fault: {box}: .*more than 20 levels.*over {cap}")
                self.good_walk(FAKE_FAULT=f"live-taa:raise-{place}-{under}-by-40")

    def test_a_tenth_percent_is_the_second_limit_once_taa_is_the_default(self):
        make_taa_the_default(self)

        result = self.walk(FAKE_FAULT="live-taa:raise-great-1-by-40")

        self.assert_fails_for_that_alone(result, "great stair: .*more than 20 levels.*over 0.100%")

    # Each side flight: its pixels just over and just under the cap over 60 levels, of 90 and 72.
    FLASHING = {"west side flights": (1, 0, "1.000%"), "east side flights": (1, 0, "1.000%")}

    def test_stair_pixels_that_swing_hard_may_not_flash_black_and_white(self):
        for box, (over, under, cap) in self.FLASHING.items():
            with self.subTest(box=box):
                place = box.split()[0]
                result = self.walk(FAKE_FAULT=f"live-taa:raise-{place}-{over}-by-70")

                self.assert_fails_for_that_alone(
                    result, f"known stairs fault: {box}: .*more than 60 levels.*over {cap}")
                self.good_walk(FAKE_FAULT=f"live-taa:raise-{place}-{over}-by-55")
                self.good_walk(FAKE_FAULT=f"live-taa:raise-{place}-{under}-by-70")

    HALL_FLASHES = (r"hall stairs: ([\d.]+)% of its pixels swing by more than 60 levels under TAA in {of} "
                    r"of the 495 sets of 4 out of 12 stills, ([\d.]+)% under SMAA")

    def test_two_hall_stair_pixels_of_88_flash_in_the_median_set(self):
        # In three of the twelve stills, so that most sets of four hold one of them and a calm one.
        fault = "live-taa:raise-hall-{}-by-70-in-opening-1"

        result = self.walk(FAKE_FAULT=fault.format(2))

        self.assert_fails_for_that_alone(
            result, "known stairs fault: hall stairs: .*in the median of .*over 2.000%")
        output = self.good_walk(FAKE_FAULT=fault.format(1)).stdout
        self.assertEqual(self.numbers(self.HALL_FLASHES.format(of="the median"), output), [1.136, 0.0])
        self.good_walk(FAKE_FAULT="live-taa:raise-hall-26-by-55")

    def test_a_flash_of_the_hall_stairs_in_one_still_fails_by_the_worst_set(self):
        result = self.walk(FAKE_FAULT="live-taa:raise-hall-4-by-70")

        self.assert_fails_for_that_alone(
            result, "known stairs fault: hall stairs: .*in the worst of .*over 4.000%")
        output = self.good_walk(FAKE_FAULT="live-taa:raise-hall-3-by-70").stdout
        self.assertEqual(self.numbers(self.HALL_FLASHES.format(of="the median"), output), [0.0, 0.0])
        self.assertEqual(self.numbers(self.HALL_FLASHES.format(of="the worst"), output), [3.409, 0.0])

    def test_the_great_stair_has_the_third_cap_too(self):
        # 3 and 2 of its 266 pixels.
        result = self.walk(FAKE_FAULT="live-taa:raise-great-3-by-70")

        self.assertRegex(result.stderr, "great stair: [^;]*more than 60 levels[^;]*over 1.000%")
        self.good_walk(FAKE_FAULT="live-taa:raise-great-2-by-70")

    def test_stone_over_its_cap_fails(self):
        result = self.walk(FAKE_FAULT="live-taa:stone-6-off")

        self.assert_fails(result, "known stairs fault: main stair stone")
        self.assertIn("over 4.50 levels", result.stderr)

    def test_flicker_inside_the_caps_fails_while_taa_is_the_default(self):
        make_taa_the_default(self)

        result = self.walk(FAKE_FAULT="live-taa:stairs-flicker")

        for flight in self.CAPS:
            self.assert_fails(result, f"known stairs fault: {flight}: ")
        self.assertIn("over 0.500%", result.stderr)
        self.assertIn("TAA is the default, so the fault is not tolerated", result.stdout)

    def test_stone_inside_its_cap_fails_while_taa_is_the_default(self):
        make_taa_the_default(self)

        result = self.walk(FAKE_FAULT="live-taa:stone-3-off")

        self.assert_fails(result, "known stairs fault: main stair stone")
        self.assertIn("over 1.00 levels", result.stderr)

    def test_calm_stairs_pass_while_taa_is_the_default(self):
        make_taa_the_default(self)

        self.good_walk()

    def test_a_source_that_marks_no_default_fails_before_any_run(self):
        source = self.tree / ANTIALIASING_SOURCE
        source.write_text(source.read_text().replace("    #[default]\n", ""))

        self.assert_fails(self.walk(), "no default antialiasing in ")
        self.assertEqual(self.runs(), [])


class TheFilesTest(WalkTaaCase):
    def test_every_run_shows_the_installed_city(self):
        self.good_walk()

        self.assertEqual({run["city"] for run in self.runs()}, {str(self.release / "city")})

    def test_a_failed_walker_fails_and_starts_no_further_run(self):
        self.assert_fails(self.walk(FAKE_STATUS="1"), "the walker failed")
        self.assertEqual(len(self.runs()), 1)

    def test_nothing_starts_outside_grouped_verify(self):
        self.assert_fails(self.walk(PWQ_GPU_TARGET=""), "expected grouped DF verify")
        self.assertEqual(self.runs(), [])


if __name__ == "__main__":
    unittest.main()

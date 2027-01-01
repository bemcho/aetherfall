#!/usr/bin/env python3
"""The Home weather walk's launches and captures, read through a fake walker: no game runs.

tools/speed/test_clouds.py imports the fake walker, its stills and the launcher from here."""
from concurrent.futures import ThreadPoolExecutor
import functools
import json
import math
import os
from pathlib import Path
import random
import re
import subprocess
import tempfile
import textwrap
from typing import NamedTuple
import unittest

from PIL import Image, ImageDraw, ImageFilter

TOOLS = Path(__file__).resolve().parent
REPO = TOOLS.parent
WALK = TOOLS / "walk_home_weather.sh"
# The real walker's own step parser, which refuses a run before the game opens.
FACTORY = Path(os.environ.get("DF_FACTORY") or Path.home() / "Projects/agentic/XPerimental/dark-factory")
WALKER_STEPS = FACTORY / "integrations/roadside/walk/steps.py"
DAY_RUNS = ("day-off", "day-clouds-low", "day-high")
# The runs that picture the steam's plume.
PLUME_PICTURES = ("day-off", "plume-clouds-low", "day-high")
STILL_RUNS = [*DAY_RUNS, "plume-clouds-low"]
LARGE_STILL_RUNS = [f"{run}-1440" for run in STILL_RUNS]
LOOK_RUNS = ["tour", "rock", "rock-taa", *STILL_RUNS, *LARGE_STILL_RUNS, "clip"]
PLAIN_VIEW_RUNS = ["views-off-1440", "views-low-1440", "views-high-1440"]
GOLDEN_VIEW_RUNS = ["views-off-golden-1440", "views-high-golden-1440"]
VIEW_RUNS = [*PLAIN_VIEW_RUNS, *GOLDEN_VIEW_RUNS]
RUNS = LOOK_RUNS + VIEW_RUNS
# The runs whose pictures are set beside another's or must not dim, and the pictures they may take
# before the light is held: on the start card, which holds the Month itself.
COMPARED_RUNS = [*STILL_RUNS, *LARGE_STILL_RUNS, *VIEW_RUNS, "clip"]
START_CARD_SHOTS = {"held-a", "held-b"}
STEAM_RUNS = [*PLUME_PICTURES, *(f"{run}-1440" for run in PLUME_PICTURES), *VIEW_RUNS]
LARGE_RUNS = [*LARGE_STILL_RUNS, "clip", *VIEW_RUNS]
# The five views in the path's order.
VIEWS = ["opening", "at-222m", "at-40m", "far", "low"]
ROCK_RUNS = ("rock", "rock-taa")
DAY_SHOTS = ["day-opening", "day-low", "day-edge"]
HELD_STEPS = " sleep:2 shot:held-a sleep:3 shot:held-b"
OPENING_POSE = (970.0, 0.0, 60.0)
TOUR_SHOTS = [
    "opening", "opening-later", "pan", "at-222m", "at-40m", "orbit", "orbit-back",
    "weather-off", "weather-on", "low", "home-again",
]
ROCK_SHOTS = ["original", "dawn", "night", "original-again", "low"]
# The runs that picture the low view, and the picture's name.
LOW_VIEWS = (("tour", "low"), ("rock", "low"), ("rock-taa", "low"), *((run, "day-low") for run in DAY_RUNS),
             ("clip", "clip-start"))
# The runs that picture Clouds Low or High, and the log lines their first picture waits on.
PICTURE_RUNS = ("tour", "day-clouds-low", "day-high", "plume-clouds-low", "clip", "day-high-1440",
                "plume-clouds-low-1440")
# A right-drag turns this far a walk pixel: two device counts a pixel at gt_camera's 0.004 each.
RADIANS_PER_WALK_PX = 0.008
# xinput.py, the walker's input tool, sends a drag as this many relative motions a second.
XINPUT_STEPS_PER_SECOND = 60
# The low view's turn: the most one motion may move the pointer, so that a motion the game drops
# costs no more, and the whole turn.
LOW_TURN_STEP_PX = 1
LOW_TURN_PX = -330
VIEW = "INFO aetherfall::home: Home view: live Home at tick 0 hash 00000000000000aa"
CARD = "INFO aetherfall::home::driver: Home 0: PromptOpened(StartCard)"
DRAWN = "INFO aetherfall::home::art::weather: Home weather: first frame drawn quality=High clock=0.00s"
ROCK_VIEW = VIEW.replace("live Home", "Rock City")
LIGHTS = [
    f"INFO aetherfall::home::preview_light: Home light {name}"
    for name in ("dawn", "night", "original")
]
CLOUDS = {
    "tour": "high", "rock": "high", "rock-taa": "high", "clip": "high",
    "views-off-1440": "off", "views-low-1440": "low", "views-high-1440": "high",
    "views-off-golden-1440": "off", "views-high-golden-1440": "high",
    **{f"{view}{size}": quality
       for view, quality in (("day-off", None), ("day-clouds-low", "low"), ("day-high", "high"),
                             ("plume-clouds-low", "low"))
       for size in ("", "-1440")},
}
DAY_AND_PLUME = [*DAY_SHOTS, "plume"]
PICTURES = {
    "tour": TOUR_SHOTS,
    "rock": ROCK_SHOTS,
    "rock-taa": ["original", "low"],
    "day-off": DAY_AND_PLUME,
    "day-clouds-low": DAY_SHOTS,
    "day-high": ["held-a", "held-b", *DAY_AND_PLUME],
    "plume-clouds-low": ["plume"],
    "day-off-1440": DAY_AND_PLUME,
    "day-clouds-low-1440": DAY_SHOTS,
    "day-high-1440": DAY_AND_PLUME,
    "plume-clouds-low-1440": ["plume"],
    "clip": ["clip-start", "clip-end"],
    **dict.fromkeys(VIEW_RUNS, VIEWS),
}
def city_of(view):
    """The city of my own making that a view shows: sharp blocks, the same for every run."""
    seeded = random.Random(view)
    city = Image.new("RGB", (1280, 720), (128, 122, 112))
    draw = ImageDraw.Draw(city)
    for _ in range(2500):
        left, top = seeded.randrange(1280), seeded.randrange(720)
        shade = seeded.randrange(60, 200)
        draw.rectangle((left, top, left + seeded.randrange(4, 30), top + seeded.randrange(4, 30)),
                       fill=(shade, shade - 6, shade - 14))
    return city


def zoomed(picture, factor):
    """The picture as seen from 1 / factor times the distance."""
    centre = (640 * (1 - 1 / factor), 360 * (1 - 1 / factor))
    return picture.transform(picture.size, Image.Transform.AFFINE,
                             (1 / factor, 0, centre[0], 0, 1 / factor, centre[1]), Image.Resampling.BILINEAR)


def under_golden_light(picture, view):
    """Warmer, and with shadows of its own, as the golden light's other sun makes them."""
    seeded = random.Random(f"shadows of {view}")
    draw = ImageDraw.Draw(picture)
    for _ in range(500):
        left, top = seeded.randrange(1280), seeded.randrange(720)
        draw.polygon((left, top, left + 18, top + 6, left + 14, top + 14), fill=(45, 40, 48))
    red, green, blue = picture.split()
    return Image.merge("RGB", (red, green.point(lambda v: v * 4 // 5), blue.point(lambda v: v // 2)))


def under_clouds(picture, run):
    """A little paler all over, as HDR makes it, with soft clouds that stand elsewhere in each run."""
    seeded = random.Random(f"clouds of {run}")
    cover = Image.new("L", (320, 180), 0)
    draw = ImageDraw.Draw(cover)
    for _ in range(20):
        left, top = seeded.randrange(320), seeded.randrange(180)
        draw.ellipse((left, top, left + 60, top + 30), fill=20)
    cover = cover.filter(ImageFilter.GaussianBlur(8)).resize(picture.size)
    paler = picture.point(lambda v: v * 15 // 16 + 10)
    return Image.composite(Image.new("RGB", picture.size, "white"), paler, cover)


def with_people(picture, run):
    seeded = random.Random(f"people of {run}")
    draw = ImageDraw.Draw(picture)
    for _ in range(150):
        left, top = seeded.randrange(1280), seeded.randrange(720)
        draw.rectangle((left, top, left + 2, top + 5), fill=(30, 25, 25))


def in_half_shade(picture):
    """Half the city in a deep shade, as one great cloud might lay it: much of the picture changes and
    little of its detail."""
    west = (0, 0, picture.width // 2, picture.height)
    picture.paste(picture.crop(west).point(lambda v: v // 3), west)
    return picture


def view_still(run, view, quality, fault):
    """A still of one of the five views. A fault makes it wrong: zoom90 and zoom81 are a lost wheel
    line and notch, of-opening a wheel that did nothing, unlit a golden run without its light, blank
    a still with nothing on it. shaded is no fault of the camera and comes alone or before a zoom."""
    if fault == "blank":
        return Image.new("RGB", (2560, 1440), (128, 122, 112))
    picture = city_of("opening" if fault == "of-opening" else view)
    zoom = fault.removeprefix("shaded-")
    if zoom.startswith("zoom"):
        picture = zoomed(picture, int(zoom.removeprefix("zoom")) / 100)
    if "-golden" in run and fault != "unlit":
        picture = under_golden_light(picture, view)
    with_people(picture, run)
    if quality != "off":
        picture = under_clouds(picture, run)
    if fault.startswith("shaded"):
        picture = in_half_shade(picture)
    return picture.resize((2560, 1440), Image.Resampling.NEAREST)


def still_name(run, view, fault):
    return "-".join(part for part in (run, view, fault) if part) + ".png"


def make_stills(directory, qualities, faults):
    """The stills every fake walk links to: each named run's five views at its Clouds quality, and
    the faulty ones asked for, as (run, view, fault). Returns each (view, path) made."""
    directory.mkdir()

    def make(wanted):
        run, view, fault = wanted
        path = directory / still_name(run, view, fault)
        view_still(run, view, qualities[run], fault).save(path, compress_level=1)
        return view, path

    plain = [(run, view, "") for run in qualities for view in VIEWS]
    with ThreadPoolExecutor(WALKS_AT_ONCE) as pool:
        return list(pool.map(make, [*plain, *faults]))


def stills_of(*faults):
    """The FAKE_STILL value for (run, view, fault) stills."""
    return ",".join(":".join(fault) for fault in faults)


def faults_of(walks):
    """Every faulty still that one of the walks asks for."""
    asked = (entry for fake in walks for entry in fake.get("FAKE_STILL", "").split(",") if entry)
    return sorted({tuple(entry.split(":")) for entry in asked})


# Stands in for the DF walker: parses the steps as the walker does, records its arguments and the
# settings file the game would read, then writes the game log (the render world's first drawn frame
# for each Home visit when Clouds is Low or High, and the weather clock then; the steam's line with
# steam; the antialiasing lines of a run with the city's look), one picture per shot at the screen's
# size and a video when asked. A picture is a link to the FAKE_STILLS one of that run and shot, where
# there is one (FAKE_STILL=run:view:fault,... takes faulty ones instead), else a plain colour: one
# per shot name, except that F4 back to Original gives Original's colour again, the held pictures
# share one colour, so the clock holds, and the day pictures take one per shot and Clouds value, so
# that Off, Low and High differ. FAKE_LIGHT=run:On (or Off) makes a run say, and
# show in its log, the other golden light. FAKE_* variables break one part. FAKE_WOVEN and FAKE_BENT
# give one run's opening and low day pictures a march's texels blended linearly, standing on the
# march's own columns and rows or between them. FAKE_SKY gives the day-edge pictures a textured sky,
# 9 darker with clouds. FAKE_PLUMES puts a white patch where the plumes stand on the day-opening of
# the steam runs. The day-edge and plume pictures carry in the city's box the fine detail of
# FAKE_STILLS/day-detail.png over their colour, the same in every run, so they stand at one camera;
# FAKE_TURNED=run:shot moves that detail sideways by one lost motion of a turn (7 px of a 1280-wide
# picture).
FAKE_WALKER = textwrap.dedent(
    r'''
    #!/usr/bin/env python3
    import json, hashlib, os, re, subprocess, sys
    from pathlib import Path
    from PIL import Image, ImageChops, ImageDraw

    def profile(length, scale, phase):
        """Texel values 0 and 40 in turn, a texel on every `scale`th pixel from `phase`."""
        values = []
        for pixel in range(length):
            texel, step = divmod(pixel - phase, scale)
            here, after = (40 * ((texel + next_one) % 2) for next_one in (0, 1))
            values.append(30 + here + (after - here) * step // scale)
        return bytes(values)

    def texels(size, scale, phase):
        width, height = size
        across = Image.frombytes("L", (width, 1), profile(width, scale, phase)).resize(size, Image.Resampling.NEAREST)
        down = Image.frombytes("L", (1, height), profile(height, scale, phase)).resize(size, Image.Resampling.NEAREST)
        return ImageChops.add(across, down).convert("RGB")

    def seen_from_one_camera(picture, turned):
        detail = Image.open(Path(os.environ["FAKE_STILLS"]) / "day-detail.png").resize(picture.size, Image.Resampling.NEAREST)
        factor = picture.width // 1280
        detail = ImageChops.offset(detail, 7 * factor if turned else 0, 0)
        city = tuple(factor * side for side in (320, 280, 960, 520))
        picture.paste(Image.blend(picture, detail, 0.5).crop(city), city[:2])
        return picture

    def sky(size, darker):
        row = bytes(100 - darker + 20 * (x // 4 % 2) for x in range(size[0]))
        return Image.frombytes("L", (size[0], 1), row).resize(size, Image.Resampling.NEAREST).convert("RGB")

    argv = sys.argv[1:]
    split = argv.index("--")
    options, game = argv[:split], argv[split + 1:]
    tag = options[options.index("-t") + 1]
    checkout = options[options.index("-c") + 1]
    script = options[options.index("-i") + 1]
    subprocess.run([sys.executable, "-B", os.environ["WALKER_STEPS"], "names", script],
                   stdout=subprocess.DEVNULL, check=True)
    steps = script.split()
    out = Path(checkout) / "target/playtest" / f"walk-{tag}"
    settings = (out / "data/aetherfall/settings.txt").read_text()
    rows = dict(line.split(" = ") for line in settings.splitlines())
    clouds = rows["game.clouds"]
    size = tuple(int(side) for side in options[options.index("-S") + 1].split("x"))
    run = tag.removeprefix("home-weather-")
    with open(os.environ["FAKE_RECORD"], "a") as record:
        record.write(json.dumps({"tag": tag, "options": options, "game": game, "settings": settings}) + "\n")
    view = "Rock City" if "--rock-city" in game else "live Home"
    lines = ["INFO gt_playtest: Agent playtest quit shortcut: F12", "INFO aetherfall: Home shown after 900 ms",
             f"INFO aetherfall::home: Home view: {view} at tick 0 hash 00000000000000aa"]
    quality = {"high": "High", "low": "Low"}.get(clouds)
    def drawn(clock):
        return f"INFO aetherfall::home::art::weather: Home weather: first frame drawn quality={quality} clock={clock:.2f}s"
    if quality and not os.environ.get("FAKE_NOTHING_DRAWN"):
        lines.append(drawn(1.5))
    if "key:F9:0.2" in steps:
        lines += ["INFO aetherfall: Game ready", "INFO aetherfall::home: Home view: live Home at tick 90 hash 00000000000000bb"]
        if quality and not os.environ.get("FAKE_DRAWN_ONCE"):
            lines.append(drawn(1.5 if os.environ.get("FAKE_CLOCK_HELD") else 24.0))
    if os.environ.get("FAKE_CANNOT_DRAW"):
        lines.append("WARN aetherfall::home::art::weather: Home weather: Clouds High cannot draw: the frame is not HDR")
    if os.environ.get("FAKE_SHADER_ERROR"):
        lines.append("ERROR bevy_render: failed to process shader home_weather.wesl")
    if rows.get("game.steam") == "high" and not os.environ.get("FAKE_NO_STEAM"):
        lines.append("INFO aetherfall::home::art::weather: Home steam: on quality=High vents=4 clock=0.00s")
    light = rows["game.gfx_home_look"].title()
    light = dict(entry.split(":") for entry in os.environ.get("FAKE_LIGHT", "").split(",") if entry).get(run, light)
    lines.append(f"INFO aetherfall::home::art::look: Home golden light: {light}")
    if not os.environ.get("FAKE_NO_ANTIALIASING"):
        antialiasing = "Smaa" if rows.get("game.gfx_aa") == "smaa" else "Taa"
        antialiasing = dict(entry.split(":") for entry in os.environ.get("FAKE_ANTIALIASING", "").split(",")
                            if entry).get(run, antialiasing)
        lines.append(f"INFO aetherfall::graphics: City look antialiasing: {antialiasing}")
        if antialiasing == "Taa" or os.environ.get("FAKE_TAA_ALWAYS"):
            lines.append("INFO aetherfall::graphics: City look TAA pass drawn")
    (out / "game.log").write_text("\n".join(lines) + "\n")
    if "-V" in options and not os.environ.get("FAKE_NO_VIDEO"):
        (out / f"{tag}.mp4").write_bytes(b"video")
    views = [step[5:] for step in steps if step.startswith("shot:")]
    faults = dict(entry.rsplit(":", 1) for entry in os.environ.get("FAKE_STILL", "").split(",") if entry)
    for shot in views:
        name = "-".join(part for part in (run, shot, faults.get(f"{run}:{shot}")) if part)
        drawn_still = Path(os.environ["FAKE_STILLS"]) / f"{name}.png"
        if drawn_still.exists():
            os.link(drawn_still, out / f"{tag}-{shot}.png")
            continue
        key = shot
        lights_dead = os.environ.get("FAKE_F4_DEAD") and shot in ("dawn", "night")
        if shot == "original-again" or lights_dead:
            key = "original"
        stuck = os.environ.get("FAKE_LOW_STUCK")
        if shot == "low" and stuck and tag == f"home-weather-{stuck}":
            key = {"tour": "weather-on", "rock": "original"}[stuck]
        if shot == "opening-later" and os.environ.get("FAKE_NO_DRIFT"):
            key = "opening"
        if shot.startswith("held-"):
            key = "held:moved" if shot == "held-b" and os.environ.get("FAKE_STILLS_MOVE") else "held"
        if shot.startswith("day-"):
            drawn_as = "off" if os.environ.get("FAKE_DAY_UNCHANGED") == shot else clouds
            if os.environ.get("FAKE_LOW_LIKE_HIGH") and drawn_as == "low":
                drawn_as = "high"
            key = f"{shot}:{drawn_as}"
        colour = tuple(hashlib.sha256(key.encode()).digest()[:3])
        picture = Image.new("RGB", size, colour)
        scale = {"low": 4}.get(clouds, 2)
        if shot in ("day-opening", "day-low"):
            if run in os.environ.get("FAKE_WOVEN", "").split(","):
                picture = texels(size, scale, scale // 2)
            if run in os.environ.get("FAKE_BENT", "").split(","):
                picture = texels(size, scale, 0)
        if shot in ("day-edge", "plume"):
            picture = seen_from_one_camera(picture, f"{run}:{shot}" in os.environ.get("FAKE_TURNED", "").split(","))
        if shot == "day-edge" and os.environ.get("FAKE_SKY"):
            picture = sky(size, 0 if clouds == "off" else 9)
        if shot == "day-opening" and os.environ.get("FAKE_PLUMES") and rows["game.steam"] == "high":
            factor = size[0] // 1280
            ImageDraw.Draw(picture).rectangle([factor * side for side in (881, 89, 991, 261)], fill="white")
        picture.save(out / f"{tag}-{shot}.png", compress_level=1)
    '''
).lstrip()


# Stands in for nvidia-smi on the walk's PATH: the walk must never call it.
UNWANTED_SMI = textwrap.dedent(
    r'''
    #!/bin/sh
    echo called >> "$FAKE_RECORD.smi"
    '''
).lstrip()


def bash(*arguments, env=None):
    return subprocess.run(["bash", "-c", *arguments], capture_output=True, text=True, check=False, env=env)


def sourced(function, *arguments):
    result = bash(f'. "$1"; shift; {function} "$@"', "bash", str(WALK), *arguments)
    if result.returncode != 0:
        raise AssertionError(result.stderr)
    return result.stdout



def poses_of(steps):
    """The Table's orbit at each picture: distance (m), yaw and pitch (degrees), from a run's
    wheel and right-drag steps. The limits are layout.rs's table_orbit; an F9 trip opens anew."""
    distance, yaw, pitch = OPENING_POSE
    poses = {}
    presses = 0
    for step in steps.split():
        kind, _, value = step.partition(":")
        if kind == "scroll":
            distance = min(max(distance * 0.9 ** (2 * int(value)), 5.0), 2400.0)
        elif step.startswith("drag:3:"):
            dx, dy = (int(part) for part in step.split(":")[2:4])
            yaw -= math.degrees(RADIANS_PER_WALK_PX * dx)
            pitch = min(max(pitch + math.degrees(RADIANS_PER_WALK_PX * dy), 12.0), 86.0)
        elif step == "key:F9:0.2":
            presses += 1
            if presses == 2:
                distance, yaw, pitch = OPENING_POSE
        elif kind == "shot":
            poses[value] = (distance, yaw, pitch)
    return poses



def camera_at_each_shot(run):
    return poses_of(sourced("weather_steps", run))


def motions(drag):
    """The relative motions xinput.py sends for a drag step, as (dx, dy) pairs."""
    _, _, dx, dy, seconds, _hold_s = drag.split(":")
    count = max(1, int(float(seconds) * XINPUT_STEPS_PER_SECOND))

    def share(total, index):
        return round(total * (index + 1) / count) - round(total * index / count)

    return [(share(int(dx), index), share(int(dy), index)) for index in range(count)]


def eye_from_the_city_root(distance, yaw, pitch):
    """East and south of the city root (m), for the opening's focus 200 m south of it."""
    level = distance * math.cos(math.radians(pitch))
    return level * math.sin(math.radians(yaw)), 200.0 + level * math.cos(math.radians(yaw))


def waits(steps):
    """Each waitlog step's regex, in order, without the timeout after its last colon."""
    return [re.compile(step[len("waitlog:"):].rpartition(":")[0]) for step in steps if step.startswith("waitlog:")]


def waits_pass(steps, lines):
    """Whether every wait finds its line, each after the last match: the walker keeps one cursor."""
    cursor = 0
    for pattern in waits(steps):
        found = next((index for index in range(cursor, len(lines)) if pattern.search(lines[index])), None)
        if found is None:
            return False
        cursor = found + 1
    return True


def before_first_shot(run):
    steps = sourced("weather_steps", run).split()
    return steps[:next(index for index, step in enumerate(steps) if step.startswith("shot:"))]


class Plan(unittest.TestCase):
    def test_the_script_parses(self):
        self.assertEqual(bash('bash -n "$1"', "bash", str(WALK)).returncode, 0)

    def test_the_runs_are_the_tour_the_rock_the_stills_the_clip_and_the_views(self):
        self.assertEqual(sourced('printf "%s\\n" "${WEATHER_RUNS[@]}"').split(), RUNS)

    def test_the_picture_runs_and_their_pictures(self):
        self.assertEqual({run: sourced("weather_shots", run).split() for run in RUNS}, PICTURES)

    def test_the_walk_knows_no_timing(self):
        """What the clouds cost is tools/speed/clouds.sh's to say."""
        script = WALK.read_text()
        for word in ("gpu_ms", "nvidia-smi", "frames.csv", "card.csv", "trace-frames", "vsync",
                     "PWQ_GPU_EXCLUSIVE", "PWQ_WALK_SLOTS", "check_home_frames", "speed_"):
            with self.subTest(word=word):
                self.assertNotIn(word, script)
        self.assertNotRegex(script, r"(?<![\w-])-f -i\b")

    def test_the_day_runs_picture_the_opening_the_low_view_and_it_again_without_windows(self):
        shots = {"day-off": [*DAY_SHOTS, "plume"], "day-clouds-low": DAY_SHOTS,
                 "day-high": ["held-a", "held-b", *DAY_SHOTS, "plume"], "day-high-1440": [*DAY_SHOTS, "plume"]}
        for run, expected in shots.items():
            with self.subTest(run=run):
                self.assertEqual(sourced("weather_shots", run).split(), expected)
                poses = camera_at_each_shot(run)
                self.assertEqual(poses["day-opening"], OPENING_POSE)
                self.assertEqual(poses["day-low"], camera_at_each_shot("rock")["low"])
                self.assertEqual(poses["day-edge"], poses["day-low"])
                steps = sourced("weather_steps", run).split()
                self.assertIn("key:F1:0.2", steps[steps.index("shot:day-low"):steps.index("shot:day-edge")])

    def test_the_day_runs_give_the_game_the_same_input(self):
        """A wait and day-high's held pictures move nothing; the runs with steam go on to the plume."""
        off, low, high = (
            [step for step in sourced("weather_steps", run).replace(HELD_STEPS, "").split()
             if not step.startswith("waitlog:")]
            for run in DAY_RUNS
        )
        self.assertEqual(high, off)
        self.assertEqual(off[:len(low)], low)
        self.assertEqual(low[-1], "shot:day-edge")

    def test_the_large_stills_take_the_same_input_with_the_pointer_in_their_own_middle(self):
        for run in STILL_RUNS:
            with self.subTest(run=run):
                small = sourced("weather_steps", run).replace(HELD_STEPS, "")
                self.assertIn("at:640:360", small)
                self.assertEqual(sourced("weather_steps", f"{run}-1440"), small.replace("at:640:360", "at:1280:720"))

    def test_the_plume_runs_look_north_at_the_vats_from_338_m_with_the_windows_hidden(self):
        self.assertEqual(sourced("weather_shots", "plume-clouds-low").split(), ["plume"])
        for run in PLUME_PICTURES:
            with self.subTest(run=run):
                distance, yaw, pitch = camera_at_each_shot(run)["plume"]
                self.assertAlmostEqual(distance, 338.2, places=1)
                self.assertEqual((yaw, pitch), (0.0, 12.0))
                all_steps = sourced("weather_steps", run).split()
                steps = all_steps[:all_steps.index("shot:plume")]
                self.assertIn("key:F1:0.2", steps)
                steam_walk = (TOOLS / "walk_home_steam.sh").read_text()
                pan = re.search(r'STEAM_PAN="(drag:2:-323:175:6\.0):\$STEAM_DRAG_HOLD_S"', steam_walk)[1]
                self.assertIn(f"{pan}:0.2", steps)

    def test_the_clip_turns_the_camera_slowly_there_and_back_after_the_low_view(self):
        steps = sourced("weather_steps", "clip").split()
        turn = steps[steps.index("shot:clip-start"):steps.index("shot:clip-end")]
        drags = [step.split(":") for step in turn if step.startswith("drag:3:")]
        self.assertEqual([(int(drag[2]), float(drag[4])) for drag in drags], [(-120, 8.0), (120, 8.0)])

    def test_the_compared_runs_picture_only_in_a_light_held_still(self):
        """Full daylight begins at tick 60 and the golden light's noon is under way at 120; Space,
        pressed as the run's tick is logged, stops the Home clock there. Nothing after it may run
        the clock again."""
        time = (REPO / "crates/af_home/src/time.rs").read_text()
        light = (REPO / "crates/aetherfall/src/home/light.rs").read_text()
        self.assertIn("DAWN_TICKS: HomeTick = TICKS_PER_DAY / 4;", light)
        dawn = int(re.search(r"TICKS_PER_DAY: HomeTick = (\d+);", time)[1]) // 4
        for run in COMPARED_RUNS:
            with self.subTest(run=run):
                steps = sourced("weather_steps", run).split()
                begin = steps.index("key:Return:0.1")
                full_daylight, pause, paused = steps[begin + 1:begin + 4]
                tick = 2 * dawn if run in GOLDEN_VIEW_RUNS else dawn
                self.assertTrue(waits_pass([full_daylight], [f"Home {tick} hash 00000000000000aa"]))
                self.assertEqual(pause, "key:space:0.1")
                self.assertTrue(waits_pass([paused], ["Home speed: paused"]))
                self.assertFalse(waits_pass([paused], ["Home speed: 1x"]))
                keys_after = {step for step in steps[begin + 4:] if step.startswith(("key:", "down:", "click:"))}
                self.assertLessEqual(keys_after, {"key:F1:0.2"})
                shots_before = {step.removeprefix("shot:") for step in steps[:begin] if step.startswith("shot:")}
                self.assertLessEqual(shots_before, START_CARD_SHOTS)

    def test_the_golden_runs_hold_the_middle_of_the_golden_noon(self):
        time = (REPO / "crates/af_home/src/time.rs").read_text()
        light = (REPO / "crates/aetherfall/src/home/light.rs").read_text()
        home = (REPO / "data/home/home.ron").read_text()
        dawn = int(re.search(r"TICKS_PER_DAY: HomeTick = (\d+);", time)[1]) // 4
        dusk = int(re.search(r"DUSK_TICK: HomeTick = (\d+);", time)[1])
        golden_hour = int(re.search(r"GOLDEN_HOUR_TICKS: HomeTick = (\d+);", light)[1])
        middle = (dawn + golden_hour + dusk - golden_hour) // 2
        self.assertEqual(int(sourced('printf "%s" "$WEATHER_GOLDEN_NOON_TICK"')), middle)
        hash_every = int(re.search(r"hash_every_ticks: (\d+),", home)[1])
        self.assertEqual(middle % hash_every, 0, "the walker waits for that tick's hash line")

    def test_every_drag_holds_still_after_its_press_and_before_its_release(self):
        """The game drops the motion of the frame in which the button changes, so without a hold one
        launch turns less than another."""
        drags = [step.split(":") for run in RUNS for step in sourced("weather_steps", run).split()
                 if step.startswith("drag:")]
        self.assertTrue(drags)
        self.assertEqual([drag for drag in drags if drag[5:] != ["0.2"]], [])

    def test_verify_runs_the_walk_in_a_group_of_its_own_beside_other_walks(self):
        verify = json.loads((REPO / "pwq.json").read_text())["phases"]["verify"]
        index = verify["run"].index(f'sh "$PWQ_TREE/tools/{WALK.name}"')
        self.assertIn([index, index], verify["walk_groups"])
        self.assertNotIn(index, verify["gpu_exclusive"])

    def test_the_tour_takes_every_picture_the_brief_asks_for_in_order(self):
        self.assertEqual(sourced("weather_shots", "tour").split(), TOUR_SHOTS)

    def test_the_rock_run_pictures_original_dawn_night_and_original_again(self):
        self.assertEqual(sourced("weather_shots", "rock").split(), ROCK_SHOTS)

    def test_only_the_rock_run_presses_f4(self):
        """F4 does nothing in live Home, whose clock owns the light."""
        for run in RUNS:
            with self.subTest(run=run):
                presses = sourced("weather_steps", run).split().count("key:F4:0.2")
                self.assertEqual(presses, 3 if run == "rock" else 0)

    def test_the_taa_run_pictures_the_rock_runs_opening_and_low_view(self):
        self.assertEqual(sourced("weather_shots", "rock-taa").split(), ["original", "low"])
        rock, taa = camera_at_each_shot("rock"), camera_at_each_shot("rock-taa")
        self.assertEqual({shot: rock[shot] for shot in taa}, taa)
        self.assertTrue(waits_pass(before_first_shot("rock-taa"), [ROCK_VIEW, DRAWN]))

    def test_the_rock_run_waits_for_the_preview_its_first_frame_and_each_light(self):
        steps = sourced("weather_steps", "rock").split()
        lines = [ROCK_VIEW, DRAWN, *LIGHTS]
        self.assertTrue(waits_pass(steps, lines))
        for missing in lines:
            with self.subTest(missing=missing):
                self.assertFalse(waits_pass(steps, [line for line in lines if line != missing]))
        self.assertTrue(waits_pass(before_first_shot("rock"), [ROCK_VIEW, DRAWN]))
        self.assertFalse(waits_pass(before_first_shot("rock"), [ROCK_VIEW]))

    def test_the_view_runs_share_one_path_with_the_windows_hidden(self):
        """But for the tick the golden runs hold."""
        paths = {sourced("weather_steps", run).replace("Home\\s120\\shash", "Home\\s60\\shash") for run in VIEW_RUNS}
        self.assertEqual(len(paths), 1)
        steps = paths.pop().split()
        self.assertIn("at:1280:720", steps)
        first_shot = steps.index("shot:opening")
        for before in ("key:Return:0.1", "key:F1:0.2"):
            self.assertLess(steps.index(before), first_shot)
        lines = [VIEW, CARD, "Home 60 hash 00000000000000aa", "Home speed: paused", "Home windows: Hidden"]
        self.assertTrue(waits_pass(steps, lines))

    def test_the_views_are_at_970_222_41_1198_and_636_m(self):
        poses = camera_at_each_shot("views-off-1440")
        expected = {"opening": (970.0, 0.0, 60.0), "at-222m": (221.9, 0.0, 60.0), "at-40m": (41.1, 0.0, 60.0),
                    "far": (1197.5, 0.0, 60.0), "low": (636.4, 0.0, 12.0)}
        for view, pose in expected.items():
            with self.subTest(view=view):
                self.assertEqual(tuple(round(value, 1) for value in poses[view]), pose)

    def test_no_input_of_the_view_path_turns_or_pans(self):
        """A frame longer than a drag's hold would cost a turn or a pan a step, and leave two runs at
        different places; a tilt stops at its limit."""
        steps = sourced("weather_steps", "views-off-1440").split()
        drags = [step.split(":") for step in steps if step.startswith("drag:")]
        self.assertEqual([(drag[1], int(drag[2])) for drag in drags], [("3", 0)])
        self.assertLessEqual(60.0 + math.degrees(RADIANS_PER_WALK_PX * int(drags[0][3]) * 0.75), 12.0)

    def test_the_camera_rests_before_each_view_is_pictured(self):
        steps = sourced("weather_steps", "views-off-1440").split()
        for view in VIEWS:
            with self.subTest(view=view):
                self.assertEqual(steps[steps.index(f"shot:{view}") - 1], "sleep:1")

    def test_the_held_pictures_are_taken_on_the_held_start_card(self):
        steps = sourced("weather_steps", "day-high")
        self.assertIn(HELD_STEPS, steps.partition(" key:Return:0.1 ")[0])

    def test_the_tour_reaches_222_m_and_41_m_and_goes_back_out(self):
        steps = sourced("weather_steps", "tour")
        self.assertIn("scroll:7 sleep:1 shot:at-222m", steps)
        self.assertIn("scroll:8 sleep:1 shot:at-40m", steps)
        self.assertIn("scroll:-16", steps)

    def test_the_tour_goes_one_notch_past_the_opening_to_about_1198_m(self):
        """No view reaches a zoom limit, so 15 of the 16 notches out undo the way in."""
        self.assertAlmostEqual(camera_at_each_shot("tour")["orbit"][0], 970.0 / 0.81, places=1)

    def test_the_low_view_is_at_the_tilt_limit_north_of_the_root_and_inside_the_rim_ring(self):
        for run, shot in LOW_VIEWS:
            with self.subTest(run=run):
                distance, yaw, pitch = camera_at_each_shot(run)[shot]
                east, south = eye_from_the_city_root(distance, yaw, pitch)
                self.assertEqual(pitch, 12.0)
                self.assertTrue(600.0 < distance < 640.0, distance)
                self.assertAlmostEqual(yaw, 151.3, places=1)
                self.assertLess(south, 0.0, "it looks back south across the city")
                self.assertLess(math.hypot(east, south), 0.9 * 790.0, "the ring starts to fade")

    def test_the_low_view_keeps_its_tilt_when_a_quarter_of_the_drag_is_lost(self):
        dy = int(sourced('printf "%s" "$WEATHER_LOW_TILT"').split(":")[3])
        self.assertLessEqual(60.0 + math.degrees(RADIANS_PER_WALK_PX * dy * 0.75), 12.0)

    def test_the_low_view_tilts_first_and_then_turns_in_steps_of_at_most_1_px(self):
        """A motion the game drops costs the tilt nothing, past its limit, and the turn one step."""
        for run, shot in LOW_VIEWS:
            with self.subTest(run=run):
                steps = sourced("weather_steps", run).split()
                before = steps[:steps.index(f"shot:{shot}")]
                tilt, turn = [motions(step) for step in before if step.startswith("drag:3:")][-2:]
                self.assertEqual({dx for dx, _ in tilt}, {0})
                self.assertEqual({dy for _, dy in turn}, {0})
                self.assertLessEqual(max(abs(dx) for dx, _ in turn), LOW_TURN_STEP_PX)
                self.assertEqual(sum(dx for dx, _ in turn), LOW_TURN_PX)

    def test_the_tour_takes_the_low_view_last_before_the_battle(self):
        """Its clamped tilt does not undo; F9 back opens Home's camera anew."""
        steps = sourced("weather_steps", "tour").split()
        self.assertEqual(steps[steps.index("shot:low") + 1], "key:F9:0.2")
        self.assertEqual(camera_at_each_shot("tour")["home-again"], OPENING_POSE)

    def test_each_run_picturing_the_clouds_waits_for_their_first_frame_before_its_first_picture(self):
        for run in PICTURE_RUNS:
            steps = before_first_shot(run)
            if "key:Return:0.1" in steps:
                steps = steps[:steps.index("key:Return:0.1")]
            # The drawn line and the card's prompt both come as the cover lifts, in either order.
            for lines in ([VIEW, DRAWN, CARD], [VIEW, CARD, DRAWN]):
                with self.subTest(run=run, lines=lines):
                    self.assertTrue(waits_pass(steps, lines))
            with self.subTest(run=run, lines="no drawn frame"):
                self.assertFalse(waits_pass(steps, [VIEW, CARD]))

    def test_the_tour_waits_for_the_first_frame_again_after_the_battle(self):
        steps = sourced("weather_steps", "tour").split()
        back = len(steps) - steps[::-1].index("key:F9:0.2")
        return_steps = steps[back:steps.index("shot:home-again")]
        again = VIEW.replace("tick 0", "tick 90")
        self.assertTrue(waits_pass(return_steps, [again, DRAWN]))
        self.assertFalse(waits_pass(return_steps, [again]))

    def test_the_runs_without_cloud_pictures_never_wait_for_a_drawn_frame(self):
        for run in ("day-off", "day-off-1440", *VIEW_RUNS):
            with self.subTest(run=run):
                steps = sourced("weather_steps", run).split()
                self.assertFalse(any(pattern.search(DRAWN) for pattern in waits(steps)))

    def test_the_tour_waits_for_f6_and_f9_to_be_logged(self):
        steps = sourced("weather_steps", "tour")
        for wait in (r"Home\ssky\sdisabled", r"Home\ssky\senabled", r"Game\sready"):
            with self.subTest(wait=wait):
                self.assertIn(f"waitlog:{wait}", steps)

class Walk(NamedTuple):
    """One run of a script against the fake walker: what it said, what it launched, where."""
    result: subprocess.CompletedProcess
    records: dict
    directory: Path


WALKS_AT_ONCE = min(10, os.cpu_count() or 1)


def install_fakes(root, walker_source, smi_source):
    walker = root / "factory/integrations/roadside/walk/walk.sh"
    walker.parent.mkdir(parents=True)
    walker.write_text(walker_source)
    walker.chmod(0o755)
    smi = root / "bin/nvidia-smi"
    smi.parent.mkdir()
    smi.write_text(smi_source)
    smi.chmod(0o755)


def run_script(script, root, number, fake):
    """The script in a checkout of its own under root, so that runs can go side by side, with the
    fakes of install_fakes. A queue variable stands only where `fake` names it."""
    directory = root / f"walk-{number}"
    tree = directory / "tree"
    binary = tree / "target/playtest/aetherfall"
    binary.parent.mkdir(parents=True)
    binary.write_text("#!/bin/sh\nexit 0\n")
    binary.chmod(0o755)
    record = directory / "record.jsonl"
    env = {name: value for name, value in os.environ.items() if not name.startswith("PWQ_")}
    env.update(
        PATH=f"{root / 'bin'}{os.pathsep}{os.environ['PATH']}",
        PWQ_TREE=str(tree), PWQ_GPU_TARGET="90", PWQ_OUT=str(directory / "out"),
        DF_FACTORY=str(root / "factory"), WALKER_STEPS=str(WALKER_STEPS),
        FAKE_RECORD=str(record), FAKE_STILLS=str(root / "stills"),
    )
    env.update(fake)
    result = subprocess.run(["bash", str(script)], capture_output=True, text=True, check=False, env=env)
    records = [json.loads(line) for line in record.read_text().splitlines()] if record.exists() else []
    return Walk(result, {entry["tag"].removeprefix("home-weather-"): entry for entry in records}, directory)


class DeclaredWalks:
    """The walks a module's tests read, filled in as the tests are declared, so that they all run
    side by side before the first test: one walk takes seconds, and there are dozens."""

    def __init__(self, **always):
        self.always = always
        self.fakes = {}

    def declare(self, fake):
        """The key of the walk with this fake environment, declared so that it runs."""
        fake = {**self.always, **fake}
        key = tuple(sorted(fake.items()))
        self.fakes[key] = fake
        return key

    def walking(self, **fake):
        """Hands the test the walk made with this fake environment."""
        key = self.declare(fake)

        def decorate(test):
            @functools.wraps(test)
            def run(case):
                test(case, case.walked[key])
            return run
        return decorate

    def walking_each(self, cases):
        """Hands the test one walk for each named fake environment."""
        keys = {name: self.declare(fake) for name, fake in cases.items()}

        def decorate(test):
            @functools.wraps(test)
            def run(case):
                for name, key in keys.items():
                    with case.subTest(case=name):
                        test(case, name, case.walked[key])
            return run
        return decorate

    def run(self, script, root):
        """Every declared walk, by key."""
        def one(number, fake):
            return run_script(script, root, number, fake)

        with ThreadPoolExecutor(WALKS_AT_ONCE) as pool:
            return dict(zip(self.fakes, pool.map(one, range(len(self.fakes)), self.fakes.values())))


WALKS = DeclaredWalks()


class FarGoldenLight(unittest.TestCase):
    def test_clouds_below_the_island_cannot_mask_or_imitate_city_lighting(self):
        checks = {}
        exec(sourced("weather_checks_py"), checks)
        for scale in [1, 2]:
            def view(lit, clouds):
                # R13 at 1198 m shows a band of open sky below the central plaza.
                image = Image.new("RGB", (1280 * scale, 720 * scale), (80,) * 3)
                sky = (0, 400 * scale, 1280 * scale, 720 * scale)
                image.paste((190 if clouds else 50,) * 3, sky)
                if lit:
                    image.paste((105,) * 3, (0, 0, 1280 * scale, 400 * scale))
                return {"far": image}

            for golden in (True, False):
                with self.subTest(scale=scale, golden=golden):
                    checks["failures"].clear()
                    pictures = {
                        "off": view(False, False), "golden": view(True, False),
                        "high": view(False, True), "high-golden": view(golden, True),
                    }
                    checks["check_golden_light"](pictures, "off", "golden", "high", "high-golden")
                    if golden:
                        self.assertEqual(checks["failures"], [])
                    else:
                        self.assertIn("high-golden: far shows no golden light", checks["failures"][0])


class Launches(unittest.TestCase):
    """The walk against the fake walker."""

    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory()
        root = Path(cls.directory.name)
        install_fakes(root, FAKE_WALKER, UNWANTED_SMI)
        plain = WALKS.declare({})
        make_stills(root / "stills", {run: CLOUDS[run] for run in VIEW_RUNS}, faults_of(WALKS.fakes.values()))
        city_of("day detail").save(root / "stills/day-detail.png")
        cls.walked = WALKS.run(WALK, root)
        cls.result, cls.records, cls.directory_of_plain = cls.walked[plain]

    @classmethod
    def tearDownClass(cls):
        cls.directory.cleanup()

    def test_the_walk_passes_on_plausible_evidence(self):
        self.assertEqual(self.result.returncode, 0, self.result.stderr)

    def test_every_run_launches_once_in_order(self):
        self.assertEqual(list(self.records), RUNS)

    def test_each_run_sets_its_own_clouds_steam_gardens_antialiasing_light_size_and_vsync(self):
        self.assertEqual(sorted(CLOUDS), sorted(RUNS))
        for run, clouds in CLOUDS.items():
            with self.subTest(run=run):
                steam = "high" if run in STEAM_RUNS else "off"
                antialiasing = "taa" if run in ("rock-taa", *GOLDEN_VIEW_RUNS) else "smaa"
                light = "on" if run in GOLDEN_VIEW_RUNS else "off"
                expected = [f"game.steam = {steam}", "game.gardens = off", f"game.gfx_aa = {antialiasing}",
                            f"game.gfx_home_look = {light}"]
                expected += [f"game.clouds = {'off' if clouds is None else clouds}"]
                if run in LARGE_RUNS:
                    expected += ["display.mode = windowed", "display.size = 2560x1440"]
                expected += ["game.tooltips = off", "game.next_step = off"]
                self.assertEqual(self.records[run]["settings"].splitlines(), expected)

    def test_every_run_at_its_size_with_the_sky_on(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                options, game = entry["options"], entry["game"]
                size = "2560x1440" if run in LARGE_RUNS else "1280x720"
                self.assertEqual(options[options.index("-S") + 1], size)
                self.assertEqual(options[options.index("-r") + 1], "Home shown after")
                self.assertNotIn("--no-sky", game)
                self.assertNotIn("--settings", game)

    def test_every_run_but_the_rock_runs_is_live_home_with_its_own_save(self):
        for run, entry in self.records.items():
            if run in ROCK_RUNS:
                continue
            with self.subTest(run=run):
                game = entry["game"]
                self.assertEqual(game[-6:-1], ["--home", "--new", "--age-seed", "1", "--home-save"])
                save = Path(game[-1])
                self.assertEqual(save, self.directory_of_plain / f"tree/target/playtest/walk-home-weather-{run}/save.ron")
                self.assertNotIn("--rock-city", game)

    def test_the_rock_runs_start_the_preview_with_no_live_home_flag(self):
        for run in ROCK_RUNS:
            with self.subTest(run=run):
                game = self.records[run]["game"]
                self.assertEqual(game[-1], "--rock-city")
                # The game refuses --rock-city beside any of these (args.rs).
                self.assertFalse({"--home", "--new", "--home-save", "--continue"} & set(game))

    def test_only_the_held_runs_reduce_motion(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                held = run in (*ROCK_RUNS, *STILL_RUNS, *LARGE_STILL_RUNS)
                self.assertEqual("--reduce-motion" in entry["game"], held)

    def test_no_run_traces_frames_or_samples_the_card(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                self.assertNotIn("-f", entry["options"])
        self.assertFalse((self.directory_of_plain / "record.jsonl.smi").exists())

    def test_only_the_clip_records_video(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                self.assertEqual("-V" in entry["options"], run == "clip")

    @WALKS.walking(FAKE_NO_VIDEO="1", FAKE_NO_ANTIALIASING="1", FAKE_NO_STEAM="1")
    def test_missing_video_antialiasing_and_steam_each_fail_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        for failure in ("clip: no video",
                        "rock: no 'City look antialiasing: Smaa' line",
                        "rock-taa: no 'City look TAA pass drawn' line",
                        "day-off: no 'Home steam: on quality=High vents=4' line"):
            with self.subTest(failure=failure):
                self.assertIn(failure, result.stderr)

    @WALKS.walking(FAKE_TAA_ALWAYS="1")
    def test_taa_in_the_smaa_rock_run_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("rock: a 'City look TAA pass drawn' line", result.stderr)

    @WALKS.walking(FAKE_WOVEN="day-clouds-low,day-high,day-clouds-low-1440,day-high-1440")
    def test_woven_dots_in_a_low_or_high_day_picture_fail_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        for run in ("day-clouds-low", "day-high", "day-clouds-low-1440", "day-high-1440"):
            for shot in ("day-opening", "day-low"):
                with self.subTest(run=run, shot=shot):
                    self.assertRegex(result.stderr, rf"{run}: the clouds show woven dots in {shot}: \+[1-9]")

    @WALKS.walking(FAKE_BENT="day-clouds-low,day-high-1440", FAKE_WOVEN="day-off")
    def test_a_blend_that_bends_between_the_texels_passes_and_clouds_off_is_not_judged(self, walk):
        result = walk.result
        self.assertEqual(result.returncode, 0, result.stderr)
        for run in ("day-clouds-low", "day-high-1440"):
            with self.subTest(run=run):
                self.assertRegex(result.stdout, rf"{run}: day-low woven dots -[0-9.]+")

    def test_the_speckle_number_is_printed_for_off_low_and_high_at_both_sizes(self):
        for run, clouds in (("day-off", "Off"), ("day-clouds-low", "Low"), ("day-high", "High")):
            for size in ("", "-1440"):
                for shot in ("day-opening", "day-low"):
                    with self.subTest(run=run + size, shot=shot):
                        self.assertIn(f"{run}{size}: {shot} speckle 0.00 (Clouds {clouds})", self.result.stdout)

    @WALKS.walking(FAKE_BENT="day-high,day-high-1440")
    def test_dots_off_the_checked_phase_pass_the_check_and_show_in_the_speckle_number(self, walk):
        result = walk.result
        self.assertEqual(result.returncode, 0, result.stderr)
        for run in ("day-high", "day-high-1440"):
            with self.subTest(run=run):
                found = re.search(rf"{run}: day-opening speckle ([0-9.]+)", result.stdout)
                self.assertGreater(float(found[1]), 0.5)

    def test_the_walk_says_the_dots_check_sees_one_fault_only(self):
        self.assertIn("That check sees one", self.result.stdout)
        self.assertIn("fault only, dots on the march's own columns and rows", self.result.stdout)

    @WALKS.walking(FAKE_SKY="1")
    def test_how_much_darker_the_clear_sky_is_is_printed(self, walk):
        result = walk.result
        self.assertEqual(result.returncode, 0, result.stderr)
        for run in ("day-clouds-low", "day-high"):
            self.assertIn(f"{run}: the clear sky is 9.0 of 255 darker than with Clouds Off (mean over 640 blocks)",
                          result.stdout)

    def test_a_sky_with_no_clear_part_does_not_fail_and_says_so(self):
        self.assertIn("day-high: the sky's darkening is unknown, no clear sky found", self.result.stdout)

    def assert_passes(self, walk):
        self.assertEqual(walk.result.returncode, 0, walk.result.stderr)

    def assert_fails_for(self, walk, *failures):
        self.assertNotEqual(walk.result.returncode, 0)
        for failure in failures:
            self.assertIn(failure, walk.result.stderr)

    @WALKS.walking(FAKE_LIGHT="views-high-golden-1440:Off,views-off-1440:On")
    def test_a_view_run_that_logs_the_other_golden_light_fails_the_walk(self, walk):
        self.assert_fails_for(walk,
                              "views-high-golden-1440: no 'Home golden light: On' line",
                              "views-high-golden-1440: a 'Home golden light: Off' line",
                              "views-off-1440: no 'Home golden light: Off' line",
                              "views-off-1440: a 'Home golden light: On' line")

    @WALKS.walking(FAKE_ANTIALIASING="views-off-1440:Taa,views-off-golden-1440:Smaa")
    def test_a_view_run_smoothed_by_the_other_row_fails_the_walk(self, walk):
        self.assert_fails_for(walk,
                              "views-off-1440: no 'City look antialiasing: Smaa' line",
                              "views-off-1440: a 'City look antialiasing: Taa' line",
                              "views-off-golden-1440: no 'City look antialiasing: Taa' line",
                              "views-off-golden-1440: a 'City look antialiasing: Smaa' line")

    @WALKS.walking(FAKE_NO_ANTIALIASING="1")
    def test_a_golden_run_without_its_antialiasing_lines_fails_the_walk(self, walk):
        self.assert_fails_for(walk, "views-off-golden-1440: no 'City look antialiasing: Taa' line",
                              "views-high-golden-1440: no 'City look TAA pass drawn' line")

    @WALKS.walking(FAKE_TAA_ALWAYS="1", FAKE_LIGHT="views-high-1440:On")
    def test_a_plain_view_run_that_drew_the_looks_taa_fails_the_walk(self, walk):
        self.assert_fails_for(walk, "views-high-1440: a 'City look TAA pass drawn' line")

    @WALKS.walking(FAKE_STILL=stills_of(("views-off-golden-1440", "far", "unlit")))
    def test_off_that_shows_no_golden_light_fails_the_walk(self, walk):
        self.assert_fails_for(walk, "views-off-golden-1440: far shows no golden light")
        self.assertNotIn("views-off-golden-1440: opening shows", walk.result.stderr)

    @WALKS.walking(FAKE_STILL=stills_of(("views-high-golden-1440", "low", "unlit")))
    def test_high_that_shows_no_golden_light_fails_the_walk(self, walk):
        self.assert_fails_for(walk, "views-high-golden-1440: low shows no golden light")
        self.assertNotIn("views-off-golden-1440:", walk.result.stderr)

    def test_one_camera_passes_with_clouds_and_people_elsewhere_and_across_the_two_lights(self):
        for run, partner in (("views-low-1440", "views-off-1440"), ("views-high-1440", "views-off-1440"),
                             ("views-off-golden-1440", "views-off-1440"),
                             ("views-high-golden-1440", "views-off-golden-1440")):
            with self.subTest(run=run):
                self.assertRegex(self.result.stdout,
                                 rf"{run} against {partner}, city detail shared: opening [0-9.]+, at-222m")

    @WALKS.walking(FAKE_STILL=stills_of(("views-high-1440", "far", "shaded")))
    def test_a_broad_shade_over_half_the_city_is_not_another_camera(self, walk):
        self.assert_passes(walk)

    @WALKS.walking(FAKE_STILL=stills_of(("views-off-1440", "far", "shaded"), ("views-high-1440", "far", "shaded-zoom90")))
    def test_a_shade_both_stills_share_does_not_hide_another_camera(self, walk):
        self.assert_fails_for(walk, "views-high-1440: far is not from views-off-1440's camera")

    # A lost wheel line (zoom90) or notch (zoom81) in one still of one run: the run, the view, and
    # the partner it is told by.
    LOST_WHEEL = {
        "Low, a line": ("views-low-1440", "far", "zoom90", "views-off-1440"),
        "High, a notch": ("views-high-1440", "at-222m", "zoom81", "views-off-1440"),
        "golden Off, a notch": ("views-off-golden-1440", "low", "zoom81", "views-off-1440"),
        "golden High, a line": ("views-high-golden-1440", "at-40m", "zoom90", "views-off-golden-1440"),
        "High, a blank still": ("views-high-1440", "far", "blank", "views-off-1440"),
    }

    @WALKS.walking_each({name: {"FAKE_STILL": stills_of(case[:3])} for name, case in LOST_WHEEL.items()})
    def test_a_still_from_another_camera_fails_the_walk(self, name, walk):
        run, view, _, partner = self.LOST_WHEEL[name]
        self.assert_fails_for(walk, f"{run}: {view} is not from {partner}'s camera")

    @WALKS.walking(FAKE_STILL=stills_of(("views-off-1440", "at-222m", "zoom81")))
    def test_a_lost_notch_in_off_itself_fails_the_runs_compared_with_it(self, walk):
        self.assert_fails_for(walk, *(f"{run}: at-222m is not from views-off-1440's camera"
                                      for run in ("views-high-1440", "views-off-golden-1440")))

    @WALKS.walking(FAKE_STILL=stills_of(*((run, "at-222m", "of-opening") for run in VIEW_RUNS)))
    def test_a_wheel_that_did_nothing_in_every_run_fails_the_walk(self, walk):
        self.assert_fails_for(walk, "views-off-1440: the camera did not move from opening to at-222m",
                              "views-off-golden-1440: the camera did not move from opening to at-222m")

    def test_the_day_and_plume_pictures_prove_their_camera_against_offs_at_both_sizes(self):
        for size in ("", "-1440"):
            for run, shots in (("day-clouds-low", "day-edge [0-9.]+"),
                               ("day-high", "day-edge [0-9.]+, plume [0-9.]+"),
                               ("plume-clouds-low", "plume [0-9.]+")):
                with self.subTest(run=run + size):
                    self.assertRegex(self.result.stdout,
                                     rf"{run}{size} against day-off{size}, city detail shared: {shots}\n")

    # A still that one lost motion of a turn moved: the run and the shot.
    TURNED = {
        "High's day-edge": ("day-high", "day-edge"),
        "Low's day-edge at 1440": ("day-clouds-low-1440", "day-edge"),
        "High's plume at 1440": ("day-high-1440", "plume"),
        "Low's plume": ("plume-clouds-low", "plume"),
    }

    @WALKS.walking_each({name: {"FAKE_TURNED": ":".join(case)} for name, case in TURNED.items()})
    def test_a_day_or_plume_still_turned_from_offs_camera_fails_the_walk(self, name, walk):
        run, shot = self.TURNED[name]
        off = "day-off-1440" if run.endswith("-1440") else "day-off"
        self.assert_fails_for(walk, f"{run}: {shot} is not from {off}'s camera")

    def test_the_walk_says_a_stutter_in_the_clip_is_not_the_clouds(self):
        self.assertIn("a stutter in the clip proves nothing about the clouds", self.result.stdout)

    # The queue's own variables: the walk asks none of them whether it is alone on the card.
    @WALKS.walking_each({name: claim for name, claim in {
        "alone": {"PWQ_WALK_SLOTS": "1", "PWQ_GPU_EXCLUSIVE": "1"},
        "among eight": {"PWQ_WALK_SLOTS": "8"},
    }.items()})
    def test_the_walk_takes_the_same_pictures_alone_and_among_others(self, _name, walk):
        self.assert_passes(walk)
        self.assertEqual(list(walk.records), RUNS)

    @WALKS.walking_each({shot: {"FAKE_DAY_UNCHANGED": shot} for shot in DAY_SHOTS})
    def test_a_day_picture_that_high_did_not_change_fails_the_walk(self, shot, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(f"day-high: Clouds High drew nothing visible in {shot}", result.stderr)
        self.assertIn(f"day-clouds-low: Clouds Low drew nothing visible in {shot}", result.stderr)

    @WALKS.walking(FAKE_PLUMES="1", FAKE_LOW_LIKE_HIGH="1")
    def test_a_plume_cannot_stand_in_for_a_march_that_draws_nothing(self, walk):
        """day-high pictures the plumes and day-clouds-low does not: High and Low are told apart in
        the sky boxes, which the plumes do not reach."""
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("High and Low look alike", result.stderr)

    @WALKS.walking(FAKE_STILLS_MOVE="1")
    def test_clouds_that_move_under_reduce_motion_fail_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Reduce Motion did not hold the clouds", result.stderr)

    def test_the_first_drawn_frames_are_printed_per_run(self):
        self.assertIn("home-weather: tour: first drawn frames ['High', 'High']", self.result.stdout)
        self.assertIn("home-weather: rock: first drawn frames ['High']", self.result.stdout)
        self.assertIn("home-weather: day-clouds-low: first drawn frames ['Low']", self.result.stdout)
        self.assertIn("home-weather: day-off: first drawn frames []", self.result.stdout)
        self.assertIn("home-weather: views-off-1440: first drawn frames []", self.result.stdout)

    def test_the_weather_clock_between_the_tour_visits_is_printed(self):
        self.assertIn("home-weather: tour: the weather clock ran 22.50 s between the two visits' first frames",
                      self.result.stdout)

    @WALKS.walking(FAKE_CLOCK_HELD="1")
    def test_a_weather_clock_that_did_not_run_between_the_visits_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("tour: the weather clock did not run", result.stderr)

    @WALKS.walking(FAKE_NOTHING_DRAWN="1")
    def test_a_run_with_no_first_drawn_frame_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("views-high-1440: expected 1 of quality High", result.stderr)

    @WALKS.walking(FAKE_DRAWN_ONCE="1")
    def test_a_visit_back_to_home_with_no_first_drawn_frame_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("tour: expected 2 of quality High", result.stderr)

    @WALKS.walking(FAKE_CANNOT_DRAW="1")
    def test_a_weather_warning_in_the_log_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("a weather warning", result.stderr)

    @WALKS.walking(FAKE_NO_DRIFT="1")
    def test_clouds_that_do_not_drift_while_the_clock_runs_fail_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("the clouds did not drift", result.stderr)

    @WALKS.walking(FAKE_F4_DEAD="1")
    def test_f4_that_does_not_change_the_preview_light_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("rock: F4 did not change the light from original to dawn", result.stderr)

    @WALKS.walking_each({run: {"FAKE_LOW_STUCK": run} for run in ("tour", "rock")})
    def test_a_low_view_that_did_not_move_fails_the_walk(self, run, walk):
        before = {"tour": "weather-on", "rock": "original-again"}[run]
        self.assertNotEqual(walk.result.returncode, 0)
        self.assertIn(f"{run}: the view did not move from {before} to low", walk.result.stderr)

    @WALKS.walking(FAKE_LOW_LIKE_HIGH="1")
    def test_low_that_looks_like_high_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("High and Low look alike", result.stderr)

    @WALKS.walking(FAKE_SHADER_ERROR="1")
    def test_a_shader_error_in_the_log_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("failed to process shader", result.stderr)

    def test_the_walk_refuses_to_run_outside_grouped_verify(self):
        env = dict(os.environ, PWQ_TREE=str(self.directory_of_plain / "tree"))
        env.pop("PWQ_GPU_TARGET", None)
        result = subprocess.run(["bash", str(WALK)], capture_output=True, text=True, check=False, env=env)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("through pwq verify", result.stderr)


if __name__ == "__main__":
    unittest.main()

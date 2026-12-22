#!/usr/bin/env python3
"""The Home weather walk's launches and captures, read through a fake walker: no game runs."""
from concurrent.futures import ThreadPoolExecutor
import functools
import json
import math
import os
from pathlib import Path
import random
import re
import subprocess
import sys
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
GOLDEN_RUNS = ["gpu-off-golden", "gpu-high-golden"]
TIMED_RUNS = ["gpu-off", "gpu-low", "gpu-high", "gpu-off-again", *GOLDEN_RUNS]
RUNS = LOOK_RUNS + TIMED_RUNS
# The runs whose pictures or costs are set beside another run's, and the pictures they may take
# before the light is held: on the start card, which holds the Month itself.
COMPARED_RUNS = [*STILL_RUNS, *LARGE_STILL_RUNS, *TIMED_RUNS]
START_CARD_SHOTS = {"held-a", "held-b"}
STEAM_RUNS = [*PLUME_PICTURES, *(f"{run}-1440" for run in PLUME_PICTURES), *TIMED_RUNS]
LARGE_RUNS = [*LARGE_STILL_RUNS, "clip", *TIMED_RUNS]
# The timed views in the path's order, and the poses the path takes them from.
TIMED_VIEWS = ["opening", "at-222m", "at-40m", "far", "low"]
# The cost lines of a view: their title and the quality's name.
COST_TITLES = (("Low", "Low"), ("High", "High"), ("High, golden light", "High"))
# The fakes' own time: the still of timed view number i (from 0) is dated 10 * (i + 1) s after it,
# the trace begins at it, and each view's frames and card samples that count stand from 5.4 s to
# 8.1 s of its ten. What the fakes give outside those spans is dearer and slower, so a span read
# wrongly shows.
FAKE_EPOCH = 1_800_000_000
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
    "gpu-off": "off", "gpu-low": "low", "gpu-high": "high", "gpu-off-again": "off",
    "gpu-off-golden": "off", "gpu-high-golden": "high",
    **{f"{view}{size}": quality
       for view, quality in (("day-off", None), ("day-clouds-low", "low"), ("day-high", "high"),
                             ("plume-clouds-low", "low"))
       for size in ("", "-1440")},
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


def timed_still(run, view, fault):
    """A timed run's still of a view. A fault makes it wrong: zoom90 and zoom81 are a lost wheel
    line and notch, of-opening a wheel that did nothing, unlit a golden run without its light, blank
    a still with nothing on it. shaded is no fault of the camera and comes alone or before a zoom."""
    if fault == "blank":
        return Image.new("RGB", (2560, 1440), (128, 122, 112))
    picture = city_of("opening" if fault == "of-opening" else view)
    zoom = fault.removeprefix("shaded-")
    if zoom.startswith("zoom"):
        picture = zoomed(picture, int(zoom.removeprefix("zoom")) / 100)
    if run.endswith("-golden") and fault != "unlit":
        picture = under_golden_light(picture, view)
    with_people(picture, run)
    if CLOUDS[run] != "off":
        picture = under_clouds(picture, run)
    if fault.startswith("shaded"):
        picture = in_half_shade(picture)
    return picture.resize((2560, 1440), Image.Resampling.NEAREST)


def still_name(run, view, fault):
    return "-".join(part for part in (run, view, fault) if part) + ".png"


def make_stills(directory, faults):
    """The timed stills every fake walk links to: each run's five views, and the faulty ones asked
    for, as (run, view, fault). Each is dated as its view's still."""
    directory.mkdir()

    def make(wanted):
        run, view, fault = wanted
        path = directory / still_name(run, view, fault)
        timed_still(run, view, fault).save(path, compress_level=1)
        dated = FAKE_EPOCH + 10 * (TIMED_VIEWS.index(view) + 1)
        os.utime(path, (dated, dated))

    plain = [(run, view, "") for run in TIMED_RUNS for view in TIMED_VIEWS]
    with ThreadPoolExecutor(WALKS_AT_ONCE) as pool:
        list(pool.map(make, [*plain, *faults]))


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
# steam; the antialiasing lines of a Rock City run), one picture per shot at the screen's size (a
# plain colour: one per shot name, except that F4 back to Original gives Original's colour again,
# the held pictures share one colour, so the clock holds; the day pictures take one per shot and
# Clouds value, so that High and Low differ and no Clouds line is Off), a video when
# asked and a frame trace when asked. A traced run's stills are dated by FAKE_EPOCH, and its trace
# holds FAKE_<RUN>_MS, or FAKE_<RUN>_<VIEW>_MS, in each view's counted span and 9 ms more outside.
# FAKE_GAP=run:view leaves that view's span all but empty of frames. A traced run's stills are
# links to the FAKE_STILLS ones; FAKE_STILL=run:view:fault,... takes faulty ones instead.
# FAKE_LIGHT=run:On (or Off) makes a run say, and show in its log, the other golden light.
# FAKE_* variables break one part. FAKE_WOVEN and FAKE_BENT give one run's opening and low day
# pictures a march's texels blended linearly, standing on the march's own columns and rows or
# between them. FAKE_SKY gives the day-edge pictures a textured sky, 9 darker with clouds.
# FAKE_PLUMES puts a white patch where the plumes stand on the day-opening of the steam runs.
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
    clouds = rows.get("game.clouds")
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
    if ("--rock-city" in game or light == "On") and not os.environ.get("FAKE_NO_ANTIALIASING"):
        antialiasing = {"taa": "Taa"}.get(rows.get("game.gfx_aa"), "Smaa")
        lines.append(f"INFO aetherfall::graphics: City look antialiasing: {antialiasing}")
        if antialiasing == "Taa" or os.environ.get("FAKE_TAA_ALWAYS"):
            lines.append("INFO aetherfall::graphics: City look TAA pass drawn")
    (out / "game.log").write_text("\n".join(lines) + "\n")
    if "-V" in options and not os.environ.get("FAKE_NO_VIDEO"):
        (out / f"{tag}.mp4").write_bytes(b"video")
    epoch = float(os.environ["FAKE_EPOCH"])
    views = [step[5:] for step in steps if step.startswith("shot:")]
    faults = dict(entry.rsplit(":", 1) for entry in os.environ.get("FAKE_STILL", "").split(",") if entry)
    for shot in views:
        if "-f" in options:
            name = "-".join(part for part in (run, shot, faults.get(f"{run}:{shot}")) if part)
            os.link(Path(os.environ["FAKE_STILLS"]) / f"{name}.png", out / f"{tag}-{shot}.png")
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
            drawn_as = "off" if clouds is None or os.environ.get("FAKE_DAY_UNCHANGED") == shot else clouds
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
        if shot == "day-edge" and os.environ.get("FAKE_SKY"):
            picture = sky(size, 0 if clouds is None else 9)
        if shot == "day-opening" and os.environ.get("FAKE_PLUMES") and rows["game.steam"] == "high":
            factor = size[0] // 1280
            ImageDraw.Draw(picture).rectangle([factor * side for side in (881, 89, 991, 261)], fill="white")
        picture.save(out / f"{tag}-{shot}.png", compress_level=1)
    if "-f" in options and run != os.environ.get("FAKE_NO_TRACE"):
        key = "FAKE_" + run.upper().replace("-", "_")
        default = {"gpu-low": "2.4", "gpu-high": "3.1", "gpu-off-golden": "5.0", "gpu-high-golden": "6.5"}
        whole_run = os.environ.get(f"{key}_MS", default.get(run, "2.0"))
        rows = ["frame_index,elapsed_s,tick,gpu_ms"]
        for index in range(1100):
            elapsed = index * 0.05
            view = views[min(int(elapsed // 10), len(views) - 1)]
            counted = 5.4 <= elapsed % 10 <= 8.1
            gpu = float(os.environ.get(f"{key}_{view.upper().replace('-', '_')}_MS", whole_run))
            if counted and os.environ.get("FAKE_GAP") == f"{run}:{view}" and index % 10:
                continue
            rows.append(f"{index},{elapsed:.4f},{2 + index},{gpu if counted else gpu + 9:.2f}")
        (out / "frames.csv").write_text("\n".join(rows) + "\n")
        os.utime(out / "frames.csv", (epoch + elapsed, epoch + elapsed))
    '''
).lstrip()


# Stands in for nvidia-smi. Its output is the run's card.csv, which names the run. It writes a
# sample every half second about FAKE_EPOCH: in each view's counted span the run's clocks and used
# memory, outside them 300 MHz and 100 MiB. FAKE_<RUN>_MHZ, or FAKE_<RUN>_<VIEW>_MHZ, sets a
# graphics clock, FAKE_<RUN>_MEM_MHZ the memory clock, FAKE_<RUN>_USED_MIB the used memory and
# FAKE_<RUN>_SAMPLE_S the samples' spacing (0: none). With FAKE_SMI_PIDS it then stays, as
# nvidia-smi does, until it is stopped.
FAKE_SMI = textwrap.dedent(
    r'''
    #!/usr/bin/env python3
    import json, os, sys, time
    from datetime import datetime
    from pathlib import Path

    run = Path(os.readlink("/proc/self/fd/1")).parent.name.removeprefix("walk-home-weather-")
    key = "FAKE_" + run.upper().replace("-", "_")
    with open(os.environ["FAKE_RECORD"] + ".smi", "a") as record:
        record.write(json.dumps({"run": run, "arguments": sys.argv[1:]}) + "\n")
    whole_run = os.environ.get(f"{key}_MHZ", "1305")
    memory = os.environ.get(f"{key}_MEM_MHZ", "9501")
    used = os.environ.get(f"{key}_USED_MIB", {"gpu-low": "3100", "gpu-high": "3200", "gpu-off-golden": "3500",
                                              "gpu-high-golden": "3800"}.get(run, "3000"))
    spacing = float(os.environ.get(f"{key}_SAMPLE_S", "0.5"))
    epoch = float(os.environ["FAKE_EPOCH"])
    views = ["OPENING", "AT_222M", "AT_40M", "FAR", "LOW"]
    for index in range(int(70 / spacing) if spacing else 0):
        elapsed = index * spacing
        view = views[min(int(elapsed // 10), len(views) - 1)]
        counted = 5.4 <= elapsed % 10 <= 8.1
        graphics = os.environ.get(f"{key}_{view}_MHZ", whole_run) if counted else "300"
        stamp = f"{datetime.fromtimestamp(epoch + elapsed):%Y/%m/%d %H:%M:%S.%f}"
        print(f"{stamp}, {graphics}, {memory}, {used if counted else 100}")
    sys.stdout.flush()
    pids = os.environ.get("FAKE_SMI_PIDS")
    if pids:
        with open(pids, "a") as record:
            record.write(f"{os.getpid()}\n")
        os.dup2(os.open(os.devnull, os.O_WRONLY), 2)
        time.sleep(60)
    '''
).lstrip()


def bash(*arguments, env=None):
    return subprocess.run(["bash", "-c", *arguments], capture_output=True, text=True, check=False, env=env)


def sourced(function, *arguments):
    result = bash(f'. "$1"; shift; {function} "$@"', "bash", str(WALK), *arguments)
    if result.returncode != 0:
        raise AssertionError(result.stderr)
    return result.stdout


def camera_at_each_shot(run):
    """The Table's orbit at each picture: distance (m), yaw and pitch (degrees), from the run's
    wheel and right-drag steps. The limits are layout.rs's table_orbit; an F9 trip opens anew."""
    distance, yaw, pitch = OPENING_POSE
    poses = {}
    presses = 0
    for step in sourced("weather_steps", run).split():
        kind, _, value = step.partition(":")
        if kind == "scroll":
            distance = min(max(distance * 0.9 ** (2 * int(value)), 40.0), 2400.0)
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

    def test_the_runs_are_the_tour_the_rock_the_stills_and_the_timed_runs(self):
        self.assertEqual(sourced('printf "%s\\n" "${WEATHER_RUNS[@]}"').split(), RUNS)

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

    def test_the_compared_runs_picture_and_time_only_in_full_daylight_held_still(self):
        """Full daylight begins at tick 60, and Space, pressed as that tick is logged, stops the Home
        clock there. Nothing after it may run the clock again."""
        time = (REPO / "crates/af_home/src/time.rs").read_text()
        light = (REPO / "crates/aetherfall/src/home/light.rs").read_text()
        self.assertIn("DAWN_TICKS: HomeTick = TICKS_PER_DAY / 4;", light)
        dawn = int(re.search(r"TICKS_PER_DAY: HomeTick = (\d+);", time)[1]) // 4
        for run in COMPARED_RUNS:
            with self.subTest(run=run):
                steps = sourced("weather_steps", run).split()
                begin = steps.index("key:Return:0.1")
                full_daylight, pause, paused = steps[begin + 1:begin + 4]
                self.assertTrue(waits_pass([full_daylight], [f"Home {dawn} hash 00000000000000aa"]))
                self.assertEqual(pause, "key:space:0.1")
                self.assertTrue(waits_pass([paused], ["Home speed: paused"]))
                self.assertFalse(waits_pass([paused], ["Home speed: 1x"]))
                keys_after = {step for step in steps[begin + 4:] if step.startswith(("key:", "down:", "click:"))}
                self.assertLessEqual(keys_after, {"key:F1:0.2"})
                shots_before = {step.removeprefix("shot:") for step in steps[:begin] if step.startswith("shot:")}
                self.assertLessEqual(shots_before, START_CARD_SHOTS)

    def test_every_drag_holds_still_after_its_press_and_before_its_release(self):
        """The game drops the motion of the frame in which the button changes, so without a hold one
        launch turns less than another."""
        drags = [step.split(":") for run in RUNS for step in sourced("weather_steps", run).split()
                 if step.startswith("drag:")]
        self.assertTrue(drags)
        self.assertEqual([drag for drag in drags if drag[5:] != ["0.2"]], [])

    def test_verify_runs_the_walk_in_a_group_of_its_own_with_the_gpu_to_itself(self):
        verify = json.loads((REPO / "pwq.json").read_text())["phases"]["verify"]
        index = verify["run"].index(f'sh "$PWQ_TREE/tools/{WALK.name}"')
        self.assertIn([index, index], verify["walk_groups"])
        self.assertIn(index, verify["gpu_exclusive"])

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

    def test_the_timed_runs_share_one_path_of_five_held_views_with_the_windows_hidden(self):
        paths = {sourced("weather_steps", run) for run in TIMED_RUNS}
        self.assertEqual(len(paths), 1)
        self.assertEqual(sourced("weather_shots", "gpu-high").split(), TIMED_VIEWS)
        steps = paths.pop().split()
        self.assertIn("at:1280:720", steps)
        first_shot = steps.index("shot:opening")
        for before in ("key:Return:0.1", "key:F1:0.2"):
            self.assertLess(steps.index(before), first_shot)
        lines = [VIEW, CARD, "Home 60 hash 00000000000000aa", "Home speed: paused", "Home windows: Hidden"]
        self.assertTrue(waits_pass(steps, lines))

    def test_the_timed_views_are_at_970_222_40_1164_and_619_m(self):
        poses = camera_at_each_shot("gpu-off")
        expected = {"opening": (970.0, 0.0, 60.0), "at-222m": (221.9, 0.0, 60.0), "at-40m": (40.0, 0.0, 60.0),
                    "far": (1164.9, 0.0, 60.0), "low": (619.1, 0.0, 12.0)}
        for view, pose in expected.items():
            with self.subTest(view=view):
                self.assertEqual(tuple(round(value, 1) for value in poses[view]), pose)

    def test_no_input_of_the_timed_path_turns_or_pans(self):
        """A frame longer than a drag's hold would cost a turn or a pan a step, and leave two runs at
        different places; a tilt stops at its limit."""
        steps = sourced("weather_steps", "gpu-off").split()
        drags = [step.split(":") for step in steps if step.startswith("drag:")]
        self.assertEqual([(drag[1], int(drag[2])) for drag in drags], [("3", 0)])
        self.assertLessEqual(60.0 + math.degrees(RADIANS_PER_WALK_PX * int(drags[0][3]) * 0.75), 12.0)

    def test_each_timed_view_is_held_for_its_window_before_its_still(self):
        script = WALK.read_text()
        window, before_still = (float(re.search(rf"^{name} = ([0-9.]+)$", script, re.M)[1])
                                for name in ("VIEW_WINDOW_S", "VIEW_END_BEFORE_STILL_S"))
        steps = sourced("weather_steps", "gpu-off").split()
        for view in TIMED_VIEWS:
            with self.subTest(view=view):
                hold = steps[steps.index(f"shot:{view}") - 1]
                self.assertTrue(hold.startswith("sleep:"), hold)
                self.assertGreaterEqual(float(hold.removeprefix("sleep:")), window + before_still)

    def test_the_held_pictures_are_taken_on_the_held_start_card(self):
        steps = sourced("weather_steps", "day-high")
        self.assertIn(HELD_STEPS, steps.partition(" key:Return:0.1 ")[0])

    def test_the_tour_reaches_222_m_the_40_m_stop_and_back_to_the_opening(self):
        steps = sourced("weather_steps", "tour")
        self.assertIn("scroll:7 sleep:1 shot:at-222m", steps)
        self.assertIn("scroll:9 sleep:1 shot:at-40m", steps)
        self.assertIn("scroll:-16", steps)

    def test_the_tour_leaves_the_40_m_stop_for_about_1164_m(self):
        """The stop clamps the zoom, so the way out does not come back to 970 m."""
        self.assertAlmostEqual(camera_at_each_shot("tour")["orbit"][0], 1164.9, places=1)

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
        for run in ("day-off", "day-off-1440", *TIMED_RUNS):
            with self.subTest(run=run):
                steps = sourced("weather_steps", run).split()
                self.assertFalse(any(pattern.search(DRAWN) for pattern in waits(steps)))

    def test_the_tour_waits_for_f6_and_f9_to_be_logged(self):
        steps = sourced("weather_steps", "tour")
        for wait in (r"Home\ssky\sdisabled", r"Home\ssky\senabled", r"Game\sready"):
            with self.subTest(wait=wait):
                self.assertIn(f"waitlog:{wait}", steps)


class Walk(NamedTuple):
    """One run of the walk against the fake walker: what it said, what it launched, where."""
    result: subprocess.CompletedProcess
    records: dict
    directory: Path


# Every walk the tests read, filled in as the tests are declared, so that they all run side by side
# before the first test: one walk takes seconds, and there are dozens.
DECLARED_WALKS = {}
WALKS_AT_ONCE = min(10, os.cpu_count() or 1)


def declared(fake):
    """The key of the walk with this fake environment, declared so that it runs."""
    key = tuple(sorted(fake.items()))
    DECLARED_WALKS[key] = fake
    return key


def walking(**fake):
    """Hands the test the walk made with this fake environment."""
    key = declared(fake)

    def decorate(test):
        @functools.wraps(test)
        def run(self):
            test(self, self.walked[key])
        return run
    return decorate


def walking_each(cases):
    """Hands the test one walk for each named fake environment."""
    keys = {name: declared(fake) for name, fake in cases.items()}

    def decorate(test):
        @functools.wraps(test)
        def run(self):
            for name, key in keys.items():
                with self.subTest(case=name):
                    test(self, name, self.walked[key])
        return run
    return decorate


class Launches(unittest.TestCase):
    """The walk against the fake walker; the plain walk has the GPU to itself."""

    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory()
        root = Path(cls.directory.name)
        walker = root / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(FAKE_WALKER)
        walker.chmod(0o755)
        smi = root / "bin/nvidia-smi"
        smi.parent.mkdir()
        smi.write_text(FAKE_SMI)
        smi.chmod(0o755)
        cls.root = root
        plain = declared({})
        make_stills(root / "stills", faults_of(DECLARED_WALKS.values()))
        with ThreadPoolExecutor(WALKS_AT_ONCE) as pool:
            walks = pool.map(cls.walk, range(len(DECLARED_WALKS)), DECLARED_WALKS.values())
            cls.walked = dict(zip(DECLARED_WALKS, walks))
        cls.result, cls.records, cls.directory_of_plain = cls.walked[plain]

    @classmethod
    def tearDownClass(cls):
        cls.directory.cleanup()

    @classmethod
    def walk(cls, number, fake):
        """A walk in a directory of its own, so that walks can run side by side."""
        fake = dict(fake)
        slots, exclusive = fake.pop("slots", "1"), fake.pop("exclusive", None)
        directory = cls.root / f"walk-{number}"
        tree = directory / "tree"
        binary = tree / "target/playtest/aetherfall"
        binary.parent.mkdir(parents=True)
        binary.write_text("#!/bin/sh\nexit 0\n")
        binary.chmod(0o755)
        record = directory / "record.jsonl"
        if fake.pop("FAKE_SMI_STAYS", None):
            fake["FAKE_SMI_PIDS"] = str(directory / "smi-pids")
        env = dict(os.environ)
        env.update(
            PATH=f"{cls.root / 'bin'}{os.pathsep}{os.environ['PATH']}",
            PWQ_TREE=str(tree), PWQ_GPU_TARGET="90", PWQ_OUT=str(directory / "out"),
            DF_FACTORY=str(cls.root / "factory"), WALKER_STEPS=str(WALKER_STEPS),
            FAKE_RECORD=str(record), FAKE_EPOCH=str(FAKE_EPOCH), FAKE_STILLS=str(cls.root / "stills"), **fake,
        )
        for name, value in (("PWQ_WALK_SLOTS", slots), ("PWQ_GPU_EXCLUSIVE", exclusive)):
            env.pop(name, None)
            if value is not None:
                env[name] = value
        result = subprocess.run(["bash", str(WALK)], capture_output=True, text=True, check=False, env=env)
        records = [json.loads(line) for line in record.read_text().splitlines()] if record.exists() else []
        return Walk(result, {entry["tag"].removeprefix("home-weather-"): entry for entry in records}, directory)

    def test_the_walk_passes_on_plausible_evidence(self):
        self.assertEqual(self.result.returncode, 0, self.result.stderr)

    def test_every_run_launches_once_in_order(self):
        self.assertEqual(list(self.records), RUNS)

    def test_each_run_sets_its_own_clouds_steam_gardens_antialiasing_light_size_and_vsync(self):
        self.assertEqual(sorted(CLOUDS), sorted(RUNS))
        for run, clouds in CLOUDS.items():
            with self.subTest(run=run):
                steam = "high" if run in STEAM_RUNS else "off"
                antialiasing = "taa" if run in ("rock-taa", *GOLDEN_RUNS) else "smaa"
                light = "on" if run in GOLDEN_RUNS else "off"
                expected = [f"game.steam = {steam}", "game.gardens = off", f"game.gfx_aa = {antialiasing}",
                            f"game.gfx_home_look = {light}"]
                expected += [] if clouds is None else [f"game.clouds = {clouds}"]
                if run in LARGE_RUNS:
                    expected += ["display.mode = windowed", "display.size = 2560x1440"]
                if run in TIMED_RUNS:
                    expected += ["display.vsync = off"]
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

    def test_only_the_gpu_runs_trace_frames(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                self.assertEqual("-f" in entry["options"], run in TIMED_RUNS)

    def test_only_the_clip_records_video(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                self.assertEqual("-V" in entry["options"], run == "clip")

    @walking(slots="8", FAKE_NO_VIDEO="1", FAKE_NO_ANTIALIASING="1", FAKE_NO_STEAM="1")
    def test_missing_video_antialiasing_and_steam_each_fail_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        for failure in ("clip: no video",
                        "rock: no 'City look antialiasing: Smaa' line",
                        "rock-taa: no 'City look TAA pass drawn' line",
                        "day-off: no 'Home steam: on quality=High vents=4' line"):
            with self.subTest(failure=failure):
                self.assertIn(failure, result.stderr)

    @walking(slots="8", FAKE_TAA_ALWAYS="1")
    def test_taa_in_the_smaa_rock_run_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("rock: a 'City look TAA pass drawn' line", result.stderr)

    @walking(slots="8", FAKE_WOVEN="day-clouds-low,day-high,day-clouds-low-1440,day-high-1440")
    def test_woven_dots_in_a_low_or_high_day_picture_fail_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        for run in ("day-clouds-low", "day-high", "day-clouds-low-1440", "day-high-1440"):
            for shot in ("day-opening", "day-low"):
                with self.subTest(run=run, shot=shot):
                    self.assertRegex(result.stderr, rf"{run}: the clouds show woven dots in {shot}: \+[1-9]")

    @walking(slots="8", FAKE_BENT="day-clouds-low,day-high-1440", FAKE_WOVEN="day-off")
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

    @walking(slots="8", FAKE_BENT="day-high,day-high-1440")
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

    @walking(slots="8", FAKE_SKY="1")
    def test_how_much_darker_the_clear_sky_is_is_printed(self, walk):
        result = walk.result
        self.assertEqual(result.returncode, 0, result.stderr)
        for run in ("day-clouds-low", "day-high"):
            self.assertIn(f"{run}: the clear sky is 9.0 of 255 darker than with Clouds Off (mean over 640 blocks)",
                          result.stdout)

    def test_a_sky_with_no_clear_part_does_not_fail_and_says_so(self):
        self.assertIn("day-high: the sky's darkening is unknown, no clear sky found", self.result.stdout)

    def cost_lines(self, walk, title):
        """The walk's cost lines of one quality, by view."""
        pattern = rf"^home-weather: cost ([a-z0-9-]+), {title}: (.+)$"
        return dict(re.findall(pattern, walk.result.stdout, re.M))

    def assert_passes(self, walk):
        self.assertEqual(walk.result.returncode, 0, walk.result.stderr)

    @walking()
    def test_each_view_and_quality_has_one_line_with_its_cost_clocks_and_card_memory(self, walk):
        expected = {
            "Low": "Off 2.00 ms, Low 2.40 ms, cost 0.40 ms, measured; graphics clock MHz lowest/median/highest:"
                   " Off 1305/1305/1305, Low 1305/1305/1305; cost at 2572 MHz 0.20 ms; card memory Off 3000 MiB,"
                   " Low 3100 MiB, difference +100 MiB (whole card, other programs included)",
            "High": "Off 2.00 ms, High 3.10 ms, cost 1.10 ms, measured; graphics clock MHz lowest/median/highest:"
                    " Off 1305/1305/1305, High 1305/1305/1305; cost at 2572 MHz 0.56 ms; card memory Off 3000 MiB,"
                    " High 3200 MiB, difference +200 MiB (whole card, other programs included)",
            "High, golden light": "Off 5.00 ms, High 6.50 ms, cost 1.50 ms, measured, one Off run; graphics clock"
                                  " MHz lowest/median/highest: Off 1305/1305/1305, High 1305/1305/1305; cost at 2572"
                                  " MHz 0.76 ms; card memory Off 3500 MiB, High 3800 MiB, difference +300 MiB (whole"
                                  " card, other programs included)",
        }
        for title, line in expected.items():
            with self.subTest(title=title):
                self.assertEqual(self.cost_lines(walk, title), dict.fromkeys(TIMED_VIEWS, line))

    def assert_fails_for(self, walk, *failures):
        self.assertNotEqual(walk.result.returncode, 0)
        for failure in failures:
            self.assertIn(failure, walk.result.stderr)

    @walking(FAKE_LIGHT="gpu-high-golden:Off,gpu-off:On")
    def test_a_timed_run_that_logs_the_other_golden_light_fails_and_its_cost_is_not_printed(self, walk):
        self.assert_fails_for(walk,
                              "gpu-high-golden: no 'Home golden light: On' line",
                              "gpu-high-golden: a 'Home golden light: Off' line",
                              "gpu-high-golden: no 'City look TAA pass drawn' line",
                              "gpu-off: no 'Home golden light: Off' line",
                              "gpu-off: a 'Home golden light: On' line",
                              "gpu-off: a 'City look antialiasing:' line")
        for title in ("Low", "High", "High, golden light"):
            self.assertEqual(self.cost_lines(walk, title), {})

    @walking(FAKE_NO_ANTIALIASING="1")
    def test_a_golden_run_without_its_antialiasing_lines_fails_the_walk(self, walk):
        self.assert_fails_for(walk, "gpu-off-golden: no 'City look antialiasing: Taa' line",
                              "gpu-high-golden: no 'City look TAA pass drawn' line")

    @walking(FAKE_TAA_ALWAYS="1", FAKE_LIGHT="gpu-high:On")
    def test_a_plain_timed_run_that_drew_the_looks_taa_fails_the_walk(self, walk):
        self.assert_fails_for(walk, "gpu-high: a 'City look TAA pass drawn' line")

    @walking(FAKE_STILL=stills_of(("gpu-off-golden", "far", "unlit")))
    def test_off_that_shows_no_golden_light_fails_the_walk(self, walk):
        self.assert_fails_for(walk, "gpu-off-golden: far shows no golden light")
        self.assertNotIn("gpu-off-golden: opening shows", walk.result.stderr)
        self.assertEqual(self.cost_lines(walk, "High, golden light"), {})
        self.assertEqual(list(self.cost_lines(walk, "High")), TIMED_VIEWS)

    @walking(FAKE_STILL=stills_of(("gpu-high-golden", "low", "unlit")))
    def test_high_that_shows_no_golden_light_fails_the_walk(self, walk):
        self.assert_fails_for(walk, "gpu-high-golden: low shows no golden light")
        self.assertNotIn("gpu-off-golden:", walk.result.stderr)
        self.assertEqual(self.cost_lines(walk, "High, golden light"), {})

    @walking()
    def test_one_camera_passes_with_clouds_and_people_elsewhere_and_across_the_two_lights(self, walk):
        self.assert_passes(walk)
        for run, partner in (("gpu-low", "gpu-off"), ("gpu-high", "gpu-off"), ("gpu-off-again", "gpu-off"),
                             ("gpu-off-golden", "gpu-off"), ("gpu-high-golden", "gpu-off-golden")):
            with self.subTest(run=run):
                self.assertRegex(walk.result.stdout,
                                 rf"{run} against {partner}, city detail shared: opening [0-9.]+, at-222m")

    @walking(FAKE_STILL=stills_of(("gpu-low", "far", "shaded")))
    def test_a_broad_shade_over_half_the_city_is_not_another_camera(self, walk):
        self.assert_passes(walk)

    @walking(FAKE_STILL=stills_of(("gpu-off", "far", "shaded"), ("gpu-low", "far", "shaded-zoom90")))
    def test_a_shade_both_stills_share_does_not_hide_another_camera(self, walk):
        self.assert_fails_for(walk, "gpu-low: far is not from gpu-off's camera")

    # A lost wheel line (zoom90) or notch (zoom81) in one still of one run: the run, the view, the
    # partner it is told by, and the cost lines that go unprinted.
    LOST_WHEEL = {
        "Low, a line": ("gpu-low", "far", "zoom90", "gpu-off", ["Low"]),
        "High, a notch": ("gpu-high", "at-222m", "zoom81", "gpu-off", ["High"]),
        "Off again, a line": ("gpu-off-again", "opening", "zoom90", "gpu-off", ["Low", "High"]),
        "golden Off, a notch": ("gpu-off-golden", "low", "zoom81", "gpu-off", ["High, golden light"]),
        "golden High, a notch": ("gpu-high-golden", "at-40m", "zoom81", "gpu-off-golden", ["High, golden light"]),
        "High, a blank still": ("gpu-high", "far", "blank", "gpu-off", ["High"]),
    }

    @walking_each({name: {"FAKE_STILL": stills_of(case[:3])} for name, case in LOST_WHEEL.items()})
    def test_a_still_from_another_camera_fails_the_walk_and_its_costs_are_not_printed(self, name, walk):
        run, view, _, partner, unprinted = self.LOST_WHEEL[name]
        self.assert_fails_for(walk, f"{run}: {view} is not from {partner}'s camera")
        for title, _ in COST_TITLES:
            self.assertEqual(self.cost_lines(walk, title) == {}, title in unprinted, title)

    @walking(FAKE_STILL=stills_of(("gpu-off", "at-222m", "zoom81")))
    def test_a_lost_notch_in_off_itself_fails_the_runs_compared_with_it(self, walk):
        self.assert_fails_for(walk, *(f"{run}: at-222m is not from gpu-off's camera"
                                      for run in ("gpu-low", "gpu-high", "gpu-off-again", "gpu-off-golden")))
        for title, _ in COST_TITLES:
            self.assertEqual(self.cost_lines(walk, title), {})

    @walking(FAKE_STILL=stills_of(*((run, "at-222m", "of-opening") for run in TIMED_RUNS)))
    def test_a_wheel_that_did_nothing_in_every_run_fails_the_walk(self, walk):
        self.assert_fails_for(walk, "gpu-off: the camera did not move from opening to at-222m",
                              "gpu-off-golden: the camera did not move from opening to at-222m")
        for title, _ in COST_TITLES:
            self.assertEqual(self.cost_lines(walk, title), {})

    @walking(FAKE_GPU_HIGH_MS="40.0", FAKE_GPU_LOW_MS="1.0")
    def test_no_cost_is_judged_however_dear_or_cheap(self, walk):
        self.assert_passes(walk)
        self.assertIn("cost 38.00 ms, measured", self.cost_lines(walk, "High")["opening"])
        self.assertIn("cost -1.00 ms, measured", self.cost_lines(walk, "Low")["opening"])
        said = walk.result.stdout + walk.result.stderr
        for word in ("PASS", "FAIL", "HOLD", "budget"):
            self.assertNotIn(word, said)

    @walking(FAKE_GPU_OFF_AGAIN_MS="2.2", FAKE_GPU_HIGH_FAR_MS="9.0")
    def test_a_view_is_timed_alone_and_counted_from_the_mean_of_its_two_off_runs(self, walk):
        lines = self.cost_lines(walk, "High")
        self.assertIn("Off 2.10 ms, High 9.00 ms, cost 6.90 ms, measured", lines["far"])
        self.assertIn("Off 2.10 ms, High 3.10 ms, cost 1.00 ms, measured", lines["low"])

    @walking(FAKE_GPU_OFF_MS="6.0", FAKE_GPU_OFF_AGAIN_MS="6.0", FAKE_GPU_OFF_MHZ="870",
             FAKE_GPU_OFF_AGAIN_MHZ="870", FAKE_GPU_HIGH_MS="4.0")
    def test_the_same_work_at_two_clocks_is_an_estimate_of_no_cost_at_one_clock(self, walk):
        """6.00 ms at 870 MHz and 4.00 ms at 1305 MHz are the same 5220 kilocycles."""
        self.assert_passes(walk)
        line = self.cost_lines(walk, "High")["opening"]
        self.assertIn("estimate (the graphics clocks lie more than 3% apart: gpu-off 870 MHz,"
                      " gpu-off-again 870 MHz, gpu-high 1305 MHz)", line)
        self.assertIn("cost -2.00 ms", line)
        self.assertIn("cost at 2572 MHz 0.00 ms", line)

    @walking(FAKE_GPU_HIGH_MHZ="1331", FAKE_GPU_LOW_AT_40M_MHZ="1357")
    def test_each_view_has_its_own_clock_and_3_percent_is_the_limit(self, walk):
        """1331 MHz is 2 % over Off's 1305, 1357 MHz 4 %, and that only at the 40 m view."""
        self.assert_passes(walk)
        for view, line in self.cost_lines(walk, "High").items():
            self.assertIn(", measured;", line, view)
        low = self.cost_lines(walk, "Low")
        self.assertIn("estimate (the graphics clocks lie more than 3% apart", low.pop("at-40m"))
        for view, line in low.items():
            self.assertIn(", measured;", line, view)

    @walking(FAKE_GPU_LOW_MEM_MHZ="810")
    def test_another_memory_clock_step_is_an_estimate(self, walk):
        self.assert_passes(walk)
        self.assertIn("estimate (the memory clock changed its step", self.cost_lines(walk, "Low")["far"])
        self.assertIn(", measured;", self.cost_lines(walk, "High")["far"])

    @walking_each({spacing: {"FAKE_GPU_HIGH_SAMPLE_S": spacing} for spacing in ("0", "4")})
    def test_too_few_clock_samples_are_an_estimate_with_no_cost_at_one_clock(self, spacing, walk):
        self.assert_passes(walk)
        line = self.cost_lines(walk, "High")["low"]
        self.assertIn("cost 1.10 ms, estimate (fewer than one clock sample a second in gpu-high)", line)
        self.assertIn("no cost at one clock", line)
        self.assertNotIn("cost at 2572 MHz", line)
        self.assertEqual("card memory not sampled" in line, spacing == "0")

    @walking_each({"0.3 apart": {"FAKE_GPU_OFF_AGAIN_MS": "2.3"}, "0.5 apart": {"FAKE_GPU_OFF_AGAIN_MS": "2.5"}})
    def test_two_off_runs_more_than_0_3_ms_apart_make_an_estimate(self, name, walk):
        self.assert_passes(walk)
        for title in ("Low", "High"):
            line = self.cost_lines(walk, title)["opening"]
            self.assertEqual("estimate (the two Off runs are 0.50 ms apart, more than 0.3 ms)" in line,
                             name == "0.5 apart", line)
        self.assertIn(", measured, one Off run;", self.cost_lines(walk, "High, golden light")["opening"])

    @walking(FAKE_GAP="gpu-high:at-40m")
    def test_a_view_with_too_few_frames_fails_the_walk_and_its_cost_is_not_printed(self, walk):
        self.assertNotEqual(walk.result.returncode, 0)
        self.assertRegex(walk.result.stderr, r"gpu-high: at-40m has \d+ frames with a GPU time, fewer than 20")
        self.assertIn("cost of High not printed: gpu-high broken", walk.result.stdout)
        self.assertEqual(self.cost_lines(walk, "High"), {})
        self.assertEqual(list(self.cost_lines(walk, "Low")), TIMED_VIEWS)

    @walking(FAKE_NO_TRACE="gpu-off-again")
    def test_a_missing_trace_fails_the_walk_and_spoils_the_costs_counted_from_it(self, walk):
        self.assertNotEqual(walk.result.returncode, 0)
        self.assertIn("gpu-off-again: the frame trace", walk.result.stderr)
        for title in ("Low", "High"):
            self.assertEqual(self.cost_lines(walk, title), {})
        self.assertEqual(list(self.cost_lines(walk, "High, golden light")), TIMED_VIEWS)

    @walking_each({repr(slots): {"slots": slots} for slots in ("8", "2", "", "many", None)})
    def test_a_walk_that_shares_the_gpu_times_nothing_and_says_so(self, _slots, walk):
        self.assert_passes(walk)
        self.assertEqual(list(walk.records), LOOK_RUNS)
        self.assertNotIn("home-weather: cost", walk.result.stdout)
        notes = [line for line in walk.result.stdout.splitlines() if "no costs" in line]
        self.assertEqual(len(notes), 1, walk.result.stdout)
        self.assertIn("run this walk alone", notes[0])

    def test_only_the_timed_runs_sample_the_card_twice_a_second(self):
        record = self.directory_of_plain / "record.jsonl.smi"
        sampled = [json.loads(line) for line in record.read_text().splitlines()]
        self.assertEqual(sorted(entry["run"] for entry in sampled), sorted(TIMED_RUNS))
        for entry in sampled:
            arguments = entry["arguments"]
            self.assertIn("--query-gpu=timestamp,clocks.gr,clocks.mem,memory.used", arguments)
            self.assertEqual(arguments[arguments.index("-lms") + 1], "500")

    @walking(FAKE_SMI_STAYS="1")
    def test_the_card_sampler_is_stopped_after_its_run(self, walk):
        self.assertEqual(walk.result.returncode, 0, walk.result.stderr)
        started = [int(pid) for pid in (walk.directory / "smi-pids").read_text().split()]
        self.assertEqual(len(started), len(TIMED_RUNS))
        for pid in started:
            with self.subTest(pid=pid), self.assertRaises(ProcessLookupError):
                os.kill(pid, 0)

    @walking(slots="8", exclusive="1")
    def test_a_walk_the_queue_gave_the_gpu_measures_among_eight_slots(self, walk):
        self.assertEqual(walk.result.returncode, 0, walk.result.stderr)
        self.assertEqual(list(walk.records), RUNS)

    @walking(slots="8", FAKE_STILLS_MOVE="1")
    def test_a_walk_that_shares_the_gpu_still_judges_the_pictures_and_logs(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Reduce Motion did not hold the clouds", result.stderr)

    @walking_each({(slots, shot): {"slots": slots, "FAKE_DAY_UNCHANGED": shot}
                   for slots in ("1", "8") for shot in DAY_SHOTS})
    def test_a_day_picture_that_high_did_not_change_fails_the_walk(self, case, walk):
        result, shot = walk.result, case[1]
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(f"day-high: Clouds High drew nothing visible in {shot}", result.stderr)
        self.assertIn(f"day-clouds-low: Clouds Low drew nothing visible in {shot}", result.stderr)

    @walking(slots="8", FAKE_PLUMES="1", FAKE_LOW_LIKE_HIGH="1")
    def test_a_plume_cannot_stand_in_for_a_march_that_draws_nothing(self, walk):
        """day-high pictures the plumes and day-clouds-low does not: High and Low are told apart in
        the sky boxes, which the plumes do not reach."""
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("High and Low look alike", result.stderr)

    @walking(FAKE_STILLS_MOVE="1")
    def test_clouds_that_move_under_reduce_motion_fail_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Reduce Motion did not hold the clouds", result.stderr)

    def test_the_first_drawn_frames_are_printed_per_run(self):
        self.assertIn("home-weather: tour: first drawn frames ['High', 'High']", self.result.stdout)
        self.assertIn("home-weather: rock: first drawn frames ['High']", self.result.stdout)
        self.assertIn("home-weather: day-clouds-low: first drawn frames ['Low']", self.result.stdout)
        self.assertIn("home-weather: day-off: first drawn frames []", self.result.stdout)
        self.assertIn("home-weather: gpu-off: first drawn frames []", self.result.stdout)

    def test_the_weather_clock_between_the_tour_visits_is_printed(self):
        self.assertIn("home-weather: tour: the weather clock ran 22.50 s between the two visits' first frames",
                      self.result.stdout)

    @walking(FAKE_CLOCK_HELD="1")
    def test_a_weather_clock_that_did_not_run_between_the_visits_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("tour: the weather clock did not run", result.stderr)

    @walking(FAKE_NOTHING_DRAWN="1")
    def test_a_run_with_no_first_drawn_frame_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("gpu-high: expected 1 of quality High", result.stderr)

    @walking(FAKE_DRAWN_ONCE="1")
    def test_a_visit_back_to_home_with_no_first_drawn_frame_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("tour: expected 2 of quality High", result.stderr)

    @walking(FAKE_CANNOT_DRAW="1")
    def test_a_weather_warning_in_the_log_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("a weather warning", result.stderr)

    @walking(FAKE_NO_DRIFT="1")
    def test_clouds_that_do_not_drift_while_the_clock_runs_fail_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("the clouds did not drift", result.stderr)

    @walking(FAKE_F4_DEAD="1")
    def test_f4_that_does_not_change_the_preview_light_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("rock: F4 did not change the light from original to dawn", result.stderr)

    @walking_each({run: {"FAKE_LOW_STUCK": run} for run in ("tour", "rock")})
    def test_a_low_view_that_did_not_move_fails_the_walk(self, run, walk):
        before = {"tour": "weather-on", "rock": "original-again"}[run]
        self.assertNotEqual(walk.result.returncode, 0)
        self.assertIn(f"{run}: the view did not move from {before} to low", walk.result.stderr)

    @walking(FAKE_LOW_LIKE_HIGH="1")
    def test_low_that_looks_like_high_fails_the_walk(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("High and Low look alike", result.stderr)

    @walking(FAKE_SHADER_ERROR="1")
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

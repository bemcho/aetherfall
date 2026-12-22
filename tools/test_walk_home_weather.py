#!/usr/bin/env python3
"""The Home weather walk's launches and captures, read through a fake walker: no game runs."""
from concurrent.futures import ThreadPoolExecutor
import functools
import json
import math
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import textwrap
from typing import NamedTuple
import unittest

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
GPU_RUNS = ["gpu-off", "gpu-high", "gpu-low", "gpu-off-again"]
OWNER_RUNS = ["gpu-off-steam-1440", "gpu-high-steam-1440", "gpu-low-steam-1440"]
TIMED_RUNS = GPU_RUNS + OWNER_RUNS
RUNS = LOOK_RUNS + TIMED_RUNS
STEAM_RUNS = [*PLUME_PICTURES, *(f"{run}-1440" for run in PLUME_PICTURES), *OWNER_RUNS]
LARGE_RUNS = [*LARGE_STILL_RUNS, "clip", *OWNER_RUNS]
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
    "tour": "high", "rock": "high", "rock-taa": "high", "gpu-high": "high", "gpu-low": "low",
    "gpu-off": "off", "gpu-off-again": "off", "clip": "high",
    "gpu-off-steam-1440": "off", "gpu-high-steam-1440": "high", "gpu-low-steam-1440": "low",
    **{f"{view}{size}": quality
       for view, quality in (("day-off", None), ("day-clouds-low", "low"), ("day-high", "high"),
                             ("plume-clouds-low", "low"))
       for size in ("", "-1440")},
}

# Stands in for the DF walker: parses the steps as the walker does, records its arguments and the
# settings file the game would read, then writes the game log (the render world's first drawn frame
# for each Home visit when Clouds is Low or High, and the weather clock then; the steam's line with
# steam; the antialiasing lines of a Rock City run), one picture per shot at the screen's size (a
# plain colour: one per shot name, except that F4 back to Original gives Original's colour again,
# the held pictures share one colour, so the clock holds; the day pictures take one per shot and
# Clouds value, so that High and Low differ and no Clouds line is Off), a video when
# asked and a frame trace when asked, whose last sixth is 1 ms dearer than the rest, so its p90
# stands apart from its median.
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
    if "--rock-city" in game and not os.environ.get("FAKE_NO_ANTIALIASING"):
        antialiasing = {"taa": "Taa"}.get(rows.get("game.gfx_aa"), "Smaa")
        lines.append(f"INFO aetherfall::graphics: City look antialiasing: {antialiasing}")
        if antialiasing == "Taa" or os.environ.get("FAKE_TAA_ALWAYS"):
            lines.append("INFO aetherfall::graphics: City look TAA pass drawn")
    (out / "game.log").write_text("\n".join(lines) + "\n")
    if "-V" in options and not os.environ.get("FAKE_NO_VIDEO"):
        (out / f"{tag}.mp4").write_bytes(b"video")
    for step in steps:
        if not step.startswith("shot:"):
            continue
        shot = step[5:]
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
        default = {"gpu-high": "3.1", "gpu-low": "2.4", "gpu-off-steam-1440": "4.0",
                   "gpu-high-steam-1440": "6.5", "gpu-low-steam-1440": "5.0"}.get(run, "2.0")
        gpu = float(os.environ.get(f"FAKE_{run.upper().replace('-', '_')}_MS", default))
        rows = ["frame_index,elapsed_s,tick,gpu_ms"]
        rows += [f"{i},{i * 0.05:.4f},{2 + i},{gpu + (i >= 100):.2f}" for i in range(120)]
        (out / "frames.csv").write_text("\n".join(rows) + "\n")
    '''
).lstrip()


# Stands in for nvidia-smi. Its output is the run's card.csv, which names the run. It writes five
# minutes of samples before and after now, half a second apart: the run's clocks within 30 s of
# now, 300 MHz outside, so that only a median over the trace's own seconds reads the run's clock.
# FAKE_<RUN>_MHZ and FAKE_<RUN>_MEM_MHZ set a run's clocks, FAKE_<RUN>_SAMPLE_S their spacing
# (0: none). With FAKE_SMI_PIDS it then stays, as nvidia-smi does, until it is stopped.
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
    graphics, memory = os.environ.get(f"{key}_MHZ", "1305"), os.environ.get(f"{key}_MEM_MHZ", "9501")
    spacing = float(os.environ.get(f"{key}_SAMPLE_S", "0.5"))
    now = time.time()
    for index in range(int(600 / spacing) if spacing else 0):
        at = now - 300 + index * spacing
        clock = graphics if abs(at - now) < 30 else "300"
        print(f"{datetime.fromtimestamp(at):%Y/%m/%d %H:%M:%S.%f}, {clock}, {memory}")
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
    _, _, dx, dy, seconds = drag.split(":")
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

    def test_the_runs_are_the_tour_the_rock_the_stills_the_two_pairs_and_the_gpu_window(self):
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

    def test_the_day_runs_picture_nothing_before_full_daylight(self):
        time = (REPO / "crates/af_home/src/time.rs").read_text()
        light = (REPO / "crates/aetherfall/src/home/light.rs").read_text()
        self.assertIn("DAWN_TICKS: HomeTick = TICKS_PER_DAY / 4;", light)
        dawn = int(re.search(r"TICKS_PER_DAY: HomeTick = (\d+);", time)[1]) // 4
        for run in DAY_RUNS:
            with self.subTest(run=run):
                steps = sourced("weather_steps", run).split()
                steps = steps[:steps.index("shot:day-opening")]
                self.assertIn("key:Return:0.1", steps)
                after_begin = steps[steps.index("key:Return:0.1") + 1:]
                self.assertTrue(waits_pass(after_begin, [f"Home {dawn} hash 00000000000000aa"]))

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

    def test_the_gpu_runs_share_one_camera_path_and_take_no_picture(self):
        """The owner's size moves only the pointer to its own middle."""
        paths = {sourced("weather_steps", run).replace("at:1280:720", "at:640:360") for run in TIMED_RUNS}
        self.assertEqual(len(paths), 1)
        self.assertIn("at:1280:720", sourced("weather_steps", "gpu-high-steam-1440"))
        self.assertEqual(sourced("weather_shots", "gpu-high"), "")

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
        for run in ("day-off", "day-off-1440", *GPU_RUNS):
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
            FAKE_RECORD=str(record), **fake,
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

    def test_each_run_sets_its_own_clouds_steam_gardens_antialiasing_light_and_size(self):
        self.assertEqual(sorted(CLOUDS), sorted(RUNS))
        for run, clouds in CLOUDS.items():
            with self.subTest(run=run):
                steam = "high" if run in STEAM_RUNS else "off"
                antialiasing = "taa" if run == "rock-taa" else "smaa"
                light = "on" if run in TIMED_RUNS else "off"
                expected = [f"game.steam = {steam}", "game.gardens = off", f"game.gfx_aa = {antialiasing}",
                            f"game.gfx_home_look = {light}"]
                expected += [] if clouds is None else [f"game.clouds = {clouds}"]
                if run in LARGE_RUNS:
                    expected += ["display.mode = windowed", "display.size = 2560x1440"]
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

    @walking(FAKE_NO_STEAM="1")
    def test_a_timed_run_at_the_owners_size_must_log_its_steam(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("gpu-high-steam-1440: no 'Home steam: on quality=High vents=4' line", result.stderr)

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

    def test_the_medians_their_p90_and_the_off_difference_are_printed(self):
        self.assertIn("gpu medians: Off 2.00 ms (p90 3.00), High 3.10 ms (p90 4.10), Low 2.40 ms (p90 3.40),"
                      " Off again 2.00 ms (p90 3.00), Off difference 0.00 ms", self.result.stdout)

    def test_a_steady_gpu_window_passes_both_budgets(self):
        self.assertIn("Clouds budget, High: PASS: the clouds cost 1.10 ms of the 1.5 ms budget",
                      self.result.stdout)
        self.assertIn("Clouds budget, Low: PASS: the clouds cost 0.40 ms of the 0.8 ms budget",
                      self.result.stdout)

    @walking(FAKE_GPU_OFF_AGAIN_MS="2.2")
    def test_the_cost_is_counted_from_the_mean_of_the_two_off_medians(self, walk):
        result = walk.result
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Clouds budget, High: PASS: the clouds cost 1.00 ms of the 1.5 ms budget", result.stdout)

    def assert_held_on_the_clock(self, walk, quality, reason, estimate):
        """The quality's budget is HOLD for the card's clock, never a pass, and the walk fails."""
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        held = [line for line in result.stderr.splitlines() if f"Clouds budget, {quality}: HOLD" in line]
        self.assertEqual(len(held), 1, result.stderr)
        self.assertIn(reason, held[0])
        self.assertIn(estimate, held[0])
        for verdict in ("PASS:", "FAIL:"):
            self.assertNotIn(f"Clouds budget, {quality}: {verdict}", result.stdout + result.stderr)

    @walking(FAKE_GPU_OFF_MS="6.0", FAKE_GPU_OFF_AGAIN_MS="6.0", FAKE_GPU_OFF_MHZ="870",
             FAKE_GPU_OFF_AGAIN_MHZ="870", FAKE_GPU_HIGH_MS="4.0", FAKE_GPU_LOW_MS="4.0")
    def test_the_same_work_at_two_clocks_is_held_and_estimated_as_no_cost(self, walk):
        """6.00 ms at 870 MHz and 4.00 ms at 1305 MHz are the same 5220 kilocycles."""
        for quality in ("High", "Low"):
            with self.subTest(quality=quality):
                self.assert_held_on_the_clock(
                    walk, quality, "the graphics clocks lie more than 3% apart", "estimated cost 0.00 ms at 2572 MHz")

    @walking(FAKE_GPU_OFF_MS="5.71", FAKE_GPU_OFF_AGAIN_MS="5.71", FAKE_GPU_OFF_MHZ="870",
             FAKE_GPU_OFF_AGAIN_MHZ="870", FAKE_GPU_HIGH_MS="7.19")
    def test_a_cost_hidden_by_the_clocks_shows_in_the_estimate(self, walk):
        """Walk d5c0d48's 1.48 ms passed; with Off clocked lower the cost is over budget."""
        self.assert_held_on_the_clock(
            walk, "High", "Off 870 MHz, High 1305 MHz, Off again 870 MHz", "estimated cost 1.72 ms")

    @walking_each({"2 percent": {"FAKE_GPU_HIGH_MHZ": "1331"}, "4 percent": {"FAKE_GPU_HIGH_MHZ": "1357"}})
    def test_clocks_2_percent_apart_are_judged_and_4_percent_are_not(self, name, walk):
        if name == "4 percent":
            self.assert_held_on_the_clock(walk, "High", "more than 3% apart", "estimate")
            return
        self.assertEqual(walk.result.returncode, 0, walk.result.stderr)
        self.assertIn("Clouds budget, High: PASS:", walk.result.stdout)

    @walking(FAKE_GPU_HIGH_MHZ="1700")
    def test_one_held_quality_leaves_the_other_judged(self, walk):
        result = walk.result
        self.assertIn("Clouds budget, High: HOLD", result.stderr)
        self.assertIn("Clouds budget, Low: PASS:", result.stdout)

    @walking(FAKE_GPU_LOW_MEM_MHZ="810")
    def test_another_memory_clock_step_is_held(self, walk):
        self.assert_held_on_the_clock(walk, "Low", "the memory clock changed its step", "estimate")

    @walking_each({spacing: {"FAKE_GPU_HIGH_SAMPLE_S": spacing} for spacing in ("0", "4")})
    def test_no_clock_samples_or_fewer_than_one_a_second_are_held(self, spacing, walk):
        self.assert_held_on_the_clock(
            walk, "High", "fewer than one clock sample a second in High",
            "no estimate without the clocks, the raw 1.10 ms is not judged")

    def test_each_timed_run_prints_its_clocks_and_its_time_at_one_clock(self):
        self.assertRegex(self.result.stdout,
                         r"gpu-high: card 1305 MHz graphics, 9501 MHz memory \(\d+ samples\),"
                         r" 3\.10 ms is 1\.57 ms at 2572 MHz")

    def test_only_the_timed_runs_sample_the_card_twice_a_second(self):
        record = self.directory_of_plain / "record.jsonl.smi"
        sampled = [json.loads(line) for line in record.read_text().splitlines()]
        self.assertEqual(sorted(entry["run"] for entry in sampled), sorted(TIMED_RUNS))
        for entry in sampled:
            arguments = entry["arguments"]
            self.assertIn("--query-gpu=timestamp,clocks.gr,clocks.mem", arguments)
            self.assertEqual(arguments[arguments.index("-lms") + 1], "500")

    @walking(FAKE_SMI_STAYS="1")
    def test_the_card_sampler_is_stopped_after_its_run(self, walk):
        self.assertEqual(walk.result.returncode, 0, walk.result.stderr)
        started = [int(pid) for pid in (walk.directory / "smi-pids").read_text().split()]
        self.assertEqual(len(started), len(TIMED_RUNS))
        for pid in started:
            with self.subTest(pid=pid), self.assertRaises(ProcessLookupError):
                os.kill(pid, 0)

    @walking(FAKE_GPU_HIGH_STEAM_1440_MS="40.0")
    def test_where_the_owner_plays_is_printed_and_never_judged(self, walk):
        result = walk.result
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("where the owner plays (2560x1440, Workshop steam High), not judged: gpu medians: Off 4.00 ms"
                      " (p90 5.00), High 40.00 ms (p90 41.00), Low, at half resolution with the steam, 5.00 ms"
                      " (p90 6.00)", result.stdout)
        self.assertIn("where the owner plays: High less Off: 36.00 ms, 18.27 ms at 2572 MHz\n", result.stdout)
        self.assertIn("where the owner plays: Low less Off: 1.00 ms, 0.51 ms at 2572 MHz\n", result.stdout)
        self.assertEqual(sum("Clouds budget" in line for line in result.stdout.splitlines()), 2)

    @walking(FAKE_GPU_OFF_STEAM_1440_MHZ="870")
    def test_unlike_clocks_mark_the_owners_numbers_as_an_estimate(self, walk):
        result = walk.result
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("(an estimate only: the graphics clocks lie more than 3% apart: Off 870 MHz, High 1305 MHz)",
                      result.stdout)

    @walking(FAKE_GPU_HIGH_MS="4.0")
    def test_a_walk_alone_on_the_gpu_fails_over_budget(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Clouds budget, High: FAIL: the clouds cost 2.00 ms, over the 1.5 ms budget",
                      result.stderr)

    def assert_inconclusive(self, walk, reasons):
        """A disturbed timing fails the walk, and never as a pass or as over budget."""
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        held = [line for line in result.stderr.splitlines() if "HOLD: inconclusive" in line]
        self.assertEqual(len(held), 1, result.stderr)
        self.assertIn("the machine was disturbed, repeat this walk alone", held[0])
        for reason in reasons:
            self.assertIn(reason, held[0])
        for verdict in ("PASS:", "FAIL:", "over the"):
            self.assertNotIn(verdict, result.stdout + result.stderr)
        self.assertIn("gpu medians: Off ", result.stdout)

    @walking(FAKE_GPU_OFF_MS="9.48", FAKE_GPU_HIGH_MS="6.88", FAKE_GPU_OFF_AGAIN_MS="5.60")
    def test_the_numbers_of_job_02e049fc_are_inconclusive(self, walk):
        """Another program started on the GPU just as gpu-off began; the walk passed it."""
        self.assert_inconclusive(walk, ["the two Off medians differ by 3.88 ms, more than 0.3 ms",
                                        "High measured -0.66 ms against Off, below -0.3 ms"])

    @walking_each({"High": {"FAKE_GPU_HIGH_MS": "1.4"}, "Low": {"FAKE_GPU_LOW_MS": "1.4"}})
    def test_high_or_low_below_two_steady_off_medians_is_inconclusive(self, name, walk):
        self.assert_inconclusive(walk, [f"{name} measured -0.60 ms against Off, below -0.3 ms"])

    @walking(FAKE_GPU_OFF_AGAIN_MS="2.5", FAKE_GPU_HIGH_MS="4.5")
    def test_a_disturbed_second_off_is_inconclusive_however_dear_high_reads(self, walk):
        self.assert_inconclusive(walk, ["the two Off medians differ by 0.50 ms, more than 0.3 ms"])

    @walking(FAKE_NO_TRACE="gpu-off-again")
    def test_a_second_off_with_no_trace_fails_the_walk_with_no_verdict(self, walk):
        result = walk.result
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("gpu-off-again: the frame trace", result.stderr)
        for verdict in ("PASS:", "FAIL:", "HOLD:"):
            self.assertNotIn(verdict, result.stdout + result.stderr)

    @walking_each({repr(slots): {"slots": slots, "FAKE_GPU_HIGH_MS": "4.0"} for slots in ("8", "2", "", "many", None)})
    def test_a_walk_that_shares_the_gpu_skips_the_budget_and_never_reports_it_passed(self, _slots, walk):
        result = walk.result
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(list(walk.records), LOOK_RUNS)
        for verdict in ("PASS:", "FAIL:", "HOLD:", "gpu medians"):
            self.assertNotIn(verdict, result.stdout)
        notes = [line for line in result.stdout.splitlines() if "budget" in line]
        self.assertEqual(len(notes), 1, notes)
        self.assertIn("GPU budget NOT MEASURED", notes[0])
        self.assertIn("running this walk alone", notes[0])

    @walking(slots="8", exclusive="1")
    def test_a_walk_the_queue_gave_the_gpu_measures_among_eight_slots(self, walk):
        self.assertEqual(walk.result.returncode, 0, walk.result.stderr)
        self.assertEqual(list(walk.records), RUNS)

    def test_a_walk_alone_on_the_gpu_prints_no_skip_note(self):
        self.assertNotIn("NOT MEASURED", self.result.stdout)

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

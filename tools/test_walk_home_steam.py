#!/usr/bin/env python3
"""The workshop steam walk's plan, launches and judging, read through a fake walker: no game runs."""
import ast
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import textwrap
from typing import NamedTuple
import unittest

import home_city_projection

TOOLS = Path(__file__).resolve().parent
REPO = TOOLS.parent
WALK = TOOLS / "walk_home_steam.sh"
LOOK_RUNS = ["high", "off", "still", "rock", "clouds", "clip"]
GPU_RUNS = ["gpu-off", "gpu-high", "gpu-off-again"]
RUNS = LOOK_RUNS + GPU_RUNS
LIVE_RUNS = ["high", "off", "still", "clouds", "clip", *GPU_RUNS]
STEAM = {"high": "high", "off": "off", "still": "high", "rock": "high", "clouds": "high", "clip": "high",
         "gpu-off": "off", "gpu-high": "high", "gpu-off-again": "off"}
# What only a steam that costs too much may say.
OVER_BUDGET_WORDS = ("FAIL", "OVER", "over the", "the steam costs")
# The views every gpu run holds, in order.
VIEWS = ("present", "steep", "closest")
# A slower press frame or release frame than this is a stalled machine.
LOST_AT_EACH_END_S = 0.1
PAIR_SHOTS = ["whole-a", "whole-b", "tops", "at222-a", "at222-b", "close-a", "close-b"]
# The walker's own step parser: it reads the shot names and the log waits before the game opens.
FACTORY = Path(os.environ.get("DF_FACTORY") or Path.home() / "Projects/agentic/XPerimental/dark-factory")
WALKER_STEPS = FACTORY / "integrations/roadside/walk/steps.py"
# The input steps xinput.py takes, as the walk uses them.
INPUT_STEP = re.compile(
    r"sleep:[0-9.]+|key:[A-Za-z0-9_]+:[0-9.]+|drag:[1-3]:-?[0-9]+:-?[0-9]+:[0-9.]+:[0-9.]+|at:[0-9]+:[0-9]+|scroll:-?[0-9]+"
)
VIEW = "INFO aetherfall::home: Home view: live Home at tick 0 hash 00000000000000aa"
ROCK_VIEW = VIEW.replace("live Home", "Rock City")
CARD = "INFO aetherfall::home::driver: Home 0: PromptOpened(StartCard)"
ON = "INFO aetherfall::home::art::weather: Home steam: on quality=High vents=4 clock=1.00s"
DAY = "INFO aetherfall::home::driver: Home 60 hash 00000000000000bb"
PAUSED = "INFO aetherfall::home::driver: Home speed: paused"
SKY_OFF = "INFO aetherfall::home::art::sky: Home sky disabled"

# Stands in for the DF walker: records its arguments and the settings file the game would read,
# then writes the game log, one picture per shot and a frame trace when asked. A picture is grey
# with a few city marks in the control boxes, lighter or darker under each light of F4. With Steam
# Off the vent cards are a bright block below the judged boxes; steam High takes them away and
# paints a column over the view's steam and colour boxes, short of the sky box west of it and the
# placement box east of it. Unless Reduce Motion holds them, both are drawn differently in every
# second picture. A frame trace follows the steps in wall time, a screenshot taking FAKE_SHOT_S:
# the sleep after a view's picture holds that view's steady frames, every fifth 0.5 ms slower, and
# every other frame is a slow one. Each picture's file time is when the trace says it was taken;
# FAKE_STALL_BEFORE and FAKE_STALL_S stall the machine before one of them. FAKE_* variables break
# one part.
FAKE_WALKER = textwrap.dedent(
    r'''
    #!/usr/bin/env python3
    import json, os, sys
    from pathlib import Path
    from PIL import Image

    CARDS = (640, 130, 750, 270)
    STEAM = {"whole": (590, 0, 785, 200), "at222": (575, 0, 840, 250)}
    # Stripes 5 px wide every 10 px: a camera 5 px off changes every one of them.
    CITY_MARKS = tuple((left, top, left + 5, bottom) for top, bottom in ((250, 340), (450, 600))
                       for left in range(100, 200, 10))
    SKY = (400, 20, 500, 90)
    HORIZON = (800, 90, 1280, 130)

    argv = sys.argv[1:]
    split = argv.index("--")
    options, game = argv[:split], argv[split + 1:]
    tag = options[options.index("-t") + 1]
    run = tag.removeprefix("home-steam-")
    checkout = options[options.index("-c") + 1]
    steps = options[options.index("-i") + 1].split()
    out = Path(checkout) / "target/playtest" / f"walk-{tag}"
    settings = (out / "data/aetherfall/settings.txt").read_text()
    with open(os.environ["FAKE_RECORD"], "a") as record:
        record.write(json.dumps({"tag": tag, "options": options, "game": game, "settings": settings}) + "\n")
    high = "game.steam = high\n" in settings
    clouds = "game.clouds = high\n" in settings
    view = "Rock City" if "--rock-city" in game else "live Home"
    lines = ["INFO gt_playtest: Agent playtest quit shortcut: F12", "INFO aetherfall: Home shown after 900 ms",
             f"INFO aetherfall::home: Home view: {view} at tick 0 hash 00000000000000aa"]
    if high or os.environ.get("FAKE_OFF_LOGS_STEAM"):
        lines.append("INFO aetherfall::home::art::weather: Home steam: on quality=High vents=4 clock=1.00s")
        if os.environ.get("FAKE_NO_CARDS"):
            lines.append("WARN aetherfall::home::art::steam: Home steam: no vent card found below the city")
        else:
            cards = os.environ.get("FAKE_CARDS_HIDDEN", "46")
            lines.append(f"INFO aetherfall::home::art::steam: Home steam: hid {cards} vent cards")
    if (clouds and not os.environ.get("FAKE_NO_CLOUDS")) or os.environ.get("FAKE_CLOUDS_DRAWN"):
        lines.append("INFO aetherfall::home::art::weather: Home weather: first frame drawn quality=High clock=0.00s")
    if os.environ.get("FAKE_CANNOT_DRAW"):
        lines.append("WARN aetherfall::home::art::weather: Home weather: Workshop steam High cannot draw: "
                     "the Home camera has no depth prepass")
    if os.environ.get("FAKE_SHADER_ERROR"):
        lines.append("ERROR bevy_render: failed to process shader home_weather.wesl")
    (out / "game.log").write_text("\n".join(lines) + "\n")
    held = "--reduce-motion" in game
    for step in steps:
        if not step.startswith("shot:"):
            continue
        shot = step[5:]
        second = shot.endswith("-b")
        light = {"dawn": 40, "night": 80}.get(shot, 0)
        if os.environ.get("FAKE_F4_DEAD"):
            light = 0
        if second and not held and os.environ.get("FAKE_ALL_ELSE_MOVES"):
            light += 20
        shift = int(os.environ.get("FAKE_HDR_SHIFT", "0")) if high else 0
        image = Image.new("RGB", (1280, 720), (60 + light + shift,) * 3)
        moved_camera = 5 if os.environ.get("FAKE_CAMERA_OFF") == run else 0
        city = 120 + light + shift + (2 if clouds else 0)
        for left, top, right, bottom in CITY_MARKS:
            image.paste((city,) * 3, (left + moved_camera, top, right + moved_camera, bottom))
        if high and os.environ.get("FAKE_SKY_TINT"):
            image.paste((75 + light,) * 3, SKY)
        if not held and os.environ.get("FAKE_HORIZON_DRIFTS"):
            image.paste((70 + light,) * 3, HORIZON)
        if not high:
            image.paste((150 + light + (20 if second and not held else 0),) * 3, CARDS)
        elif not os.environ.get("FAKE_HIGH_ONLY_REMOVES_THE_CARDS") and not (
                clouds and os.environ.get("FAKE_CLOUDS_LOSE_THE_STEAM")):
            moves = os.environ.get("FAKE_HELD_STEAM_MOVES") if held else not os.environ.get("FAKE_STEAM_STILL")
            view_name = "WHOLE" if shot.startswith("whole") else "AT222"
            level = int(os.environ.get(f"FAKE_{view_name}_LEVEL", os.environ.get("FAKE_STEAM_LEVEL", "150")))
            level += 20 if second and moves else 0
            if clouds:
                level += int(os.environ.get("FAKE_CLOUDS_STEAM_SHIFT", "0"))
            left, top, right, bottom = STEAM["whole" if shot.startswith("whole") else "at222"]
            east = int(os.environ.get("FAKE_STEAM_EAST_PX", "0"))
            image.paste((level + light,) * 3, (left + east, top, right + east, bottom))
        if shot == "back" and os.environ.get("FAKE_CARDS_AFTER_F3"):
            image.paste((210,) * 3, CARDS)
        image.save(out / f"{tag}-{shot}.png")
    if "-f" in options and run != os.environ.get("FAKE_NO_TRACE"):
        kind = run.removeprefix("gpu-").replace("-", "_").upper()

        def steady(view):
            both = os.environ.get(f"FAKE_{kind}_GPU_MS", "2.4" if high else "2.0")
            return float(os.environ.get(f"FAKE_{kind}_{view.upper()}_GPU_MS", both))

        # (seconds, the view held or None): loading first, the quit after the last step.
        spans, pictured = [(10.0, None)], None
        for step in steps:
            name, _, value = step.partition(":")
            if step == "shot:" + os.environ.get("FAKE_STALL_BEFORE", ""):
                spans.append((float(os.environ["FAKE_STALL_S"]), None))
            if name == "sleep":
                spans.append((float(value), pictured))
            elif name == "drag":
                moving, *still = value.split(":")[3:]
                spans.append((float(moving) + 2 * sum(map(float, still)), None))
            elif name == "key":
                spans.append((float(value.split(":")[-1]), None))
            elif name == "shot":
                spans.append((float(os.environ.get("FAKE_SHOT_S", "0.5")), None))
                taken = 1.0e9 + sum(seconds for seconds, _ in spans)
                os.utime(out / f"{tag}-{value}.png", (taken, taken))
                pictured = value
                continue
            pictured = None
        spans.append((0.5, spans[-1][1]))
        frames, end = [], 0.0
        for seconds, view in spans:
            end += seconds
            while len(frames) * 0.05 < end:
                i = len(frames)
                gpu = 9.0 if view is None else steady(view) + (0.5 if i % 5 == 0 else 0.0)
                frames.append((i * 0.05, f"{i},{i * 0.05:.4f},{2 + i},{gpu:.2f}"))
        kept = float(os.environ.get("FAKE_TRACE_KEEPS_S", "inf"))
        rows = [row for elapsed, row in frames if elapsed >= end - kept]
        (out / "frames.csv").write_text("\n".join(["frame_index,elapsed_s,tick,gpu_ms", *rows]) + "\n")
    '''
).lstrip()


def bash(*arguments, env=None):
    return subprocess.run(["bash", "-c", *arguments], capture_output=True, text=True, check=False, env=env)


def sourced(function, *arguments):
    result = bash(f'. "$1"; shift; {function} "$@"', "bash", str(WALK), *arguments)
    if result.returncode != 0:
        raise AssertionError(result.stderr)
    return result.stdout


def steps_of(run):
    return sourced("steam_steps", run).split()


def inputs_of(run):
    return [step for step in steps_of(run) if not step.startswith("waitlog:")]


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


# ---- The camera, from the run's own steps -----------------------------------------------------

# gt_camera and home/art: the opening pose, the drag pan's metres a pixel per metre of distance,
# a wheel notch (two lines of 0.9) and the right-drag's radians a pixel.
OPENING = {"distance": 970.0, "pitch": 60.0, "east": 0.0, "south": 200.0}
PAN_PER_PIXEL = 0.001
NOTCH = 0.9**2
# gt_camera turns 0.004 rad a device count and the walk's display gives two counts a walk pixel.
TURN_RAD_PER_PIXEL = 0.008
# The focus stands on the ground under it (camera.rs, TableGround): its height over the city root at
# the opening and at the vats, as the installed release's heights.bin gives it.
OPENING_GROUND_M = 19.95
VAT_GROUND_M = 5.39
GROUND_ERROR_MAX_M = 0.5
# The furthest the ground on the pan's way stands from the ground at its end.
PAN_GROUND_GAP_M = 16.7
# The bank's wind (east, south) the shader leans the plumes on.
BANK_WIND = (1.17, -0.43)
# Each old vent card's reach over its whole loop, from the installed plume modules: east, up and
# south of the city root, each as low and high.
CARD_BOUNDS = {
    "south 1": ((299.47, 335.4), (39.37, 81.34), (51.18, 85.18)),
    "south 2": ((314.16, 340.31), (39.49, 69.56), (53.19, 76.14)),
    "north 1": ((297.43, 334.29), (42.36, 84.14), (-58.89, -25.57)),
    "north 2": ((312.23, 339.14), (41.91, 72.17), (-57.36, -34.83)),
}
# The south vents' mouths on screen in walk b51507f4's pictures, the west one first.
SEEN_MOUTHS = {"whole-a": ((620, 292), (660, 292)), "at222-a": ((607, 245), (673, 246)),
               "close-a": ((580, 150), (700, 158))}
# The gust and both swings come round together after 1001 s: sampled times of that cycle.
TIMES_S = tuple(2.3 * index for index in range(436))
SHARES = tuple(index / 50 for index in range(51))
# The plume's shape and motion, from the shader.
SHADER = (REPO / "assets/shaders/home_weather.wesl").read_text()


def shader_value(name):
    return float(re.search(rf"^const {name}: f32 = ([0-9.]+);$", SHADER, re.MULTILINE)[1])


SHADER_VALUES = {
    name: shader_value(f"STEAM_{name}")
    for name in ("RISE_MS", "SPREAD", "BOUND_SHARE", "LEAN_AT_MOUTH", "GUST_SHARE", "GUST_S", "SWAY_M",
                 "SWAY_S", "SWAY_CROSS_S", "SWAY_CROSS_SHARE")
}


def vents():
    number = r"(-?[0-9.]+)"
    row = re.compile(
        rf'name: "([^"]+)", east_m: {number}, south_m: {number}, mouth_m: {number}, radius_m: {number}, plume_m: {number}'
    )
    text = (REPO / "data/home/steam.ron").read_text()
    return [(found[1], *map(float, found.groups()[1:])) for found in row.finditer(text)]


def installed_city(variable):
    """The folder the walk's game reads (walk_flags.sh)."""
    script = '. "$1"; printf %s "${!2}"'
    return Path(bash(script, "bash", str(TOOLS / "walk_flags.sh"), variable).stdout)


def installed_layout():
    """The installed street grid, as home_city_projection reads it, or None where there is none."""
    heights = installed_city("AETHERFALL_CITY_LAYOUT_DIR") / "heights.bin"
    if not heights.is_file():
        return None
    return home_city_projection.Layout(None, heights, None, heights.read_bytes())


INSTALLED_LAYOUT = installed_layout()


def street_m(east, south):
    """The installed street's height over the city root."""
    height = home_city_projection.street_height_m(INSTALLED_LAYOUT, round(east), round(south))
    return height - home_city_projection.CITY_ROOT_M


def known_ground_m(pose):
    opening = math.hypot(pose["east"] - OPENING["east"], pose["south"] - OPENING["south"]) < 1
    return OPENING_GROUND_M if opening else VAT_GROUND_M


def ground_m(pose):
    """The focus height under a pose: the installed city's where there is one."""
    return street_m(pose["east"], pose["south"]) if INSTALLED_LAYOUT else known_ground_m(pose)


def pitch_limit(name):
    """Home's tilt limit, from the camera's setup."""
    layout = (REPO / "crates/aetherfall/src/home/layout.rs").read_text()
    return float(re.search(rf"orbit\.{name} = ([0-9.]+)_f32\.to_radians\(\);", layout)[1])


class Drag(NamedTuple):
    """A drag step (xinput.py): still for `hold_s` after the press, moving for `moving_s`, then
    still for `hold_s` before the release."""
    button: int
    dx: int
    dy: int
    moving_s: float
    hold_s: float

    @classmethod
    def of(cls, step):
        button, dx, dy, moving_s, *hold_s = step.split(":")[1:]
        return cls(int(button), int(dx), int(dy), float(moving_s), float(hold_s[0]) if hold_s else 0.0)

    @property
    def length_s(self):
        return self.moving_s + 2 * self.hold_s


def motions_that_arrive(pixels, drag, lost_s):
    """The pixels of one axis of a drag (xinput.py: 60 motions a second) that are not within
    `lost_s` of its press or its release."""
    count = max(1, int(drag.moving_s * 60))
    lost = math.ceil(max(0.0, lost_s - drag.hold_s) * 60)
    return sum(round(pixels * (index + 1) / count) - round(pixels * index / count)
               for index in range(lost, count - lost))


def waited_s(step):
    """How long a sleep or a drag keeps the walk before its next step."""
    if step.startswith("drag:"):
        return Drag.of(step).length_s
    return float(step.split(":")[1]) if step.startswith("sleep:") else 0.0


def poses(run, lost_s=0.0):
    """The camera at each picture of a run, from its wheel and drag steps. The game drops the
    motions of the frame that releases a drag's button, and for a right-drag also of the one that
    presses it. This drops both for every drag, the harder case: `lost_s` at each end."""
    pose = dict(OPENING)
    taken = {}
    for step in steps_of(run):
        kind, _, value = step.partition(":")
        if kind == "scroll":
            pose["distance"] *= NOTCH ** int(value)
        elif kind == "drag":
            drag = Drag.of(step)
            right, down = (motions_that_arrive(pixels, drag, lost_s) for pixels in (drag.dx, drag.dy))
            if drag.button == 2:
                pose["east"] -= right * PAN_PER_PIXEL * pose["distance"]
                pose["south"] -= down * PAN_PER_PIXEL * pose["distance"]
            elif drag.button == 3:
                assert drag.dx == 0, "the walk does not turn"
                tilted = pose["pitch"] + math.degrees(TURN_RAD_PER_PIXEL * down)
                pose["pitch"] = min(max(tilted, pitch_limit("min_pitch")), pitch_limit("max_pitch"))
        elif kind == "shot":
            taken[value] = dict(pose, up=ground_m(pose))
    return taken


def eye(pose):
    """East, up and south of the city root."""
    pitch = math.radians(pose["pitch"])
    return (
        pose["east"],
        pose["up"] + pose["distance"] * math.sin(pitch),
        pose["south"] + pose["distance"] * math.cos(pitch),
    )


FOCAL_PX = 360 / math.tan(math.radians(45) / 2)


def in_view(pose, east, up, south):
    """Right of, above and in front of the eye, looking north and `pitch` down."""
    pitch = math.radians(pose["pitch"])
    camera_east, camera_up, camera_south = eye(pose)
    rise = up - camera_up
    north = camera_south - south
    depth = north * math.cos(pitch) - rise * math.sin(pitch)
    above = north * math.sin(pitch) + rise * math.cos(pitch)
    return east - camera_east, above, depth


def project(pose, east, up, south):
    """The screen point at 1280x720, 45 degrees of view."""
    right, above, depth = in_view(pose, east, up, south)
    return 640 + right * FOCAL_PX / depth, 360 - above * FOCAL_PX / depth


JUDGED_VIEWS = ("whole", "at222")


def judged_boxes(name="PLUME_REGION"):
    """One of the walk's box tables, by view."""
    found = re.search(rf"^{name} = (\{{.*\}})$", WALK.read_text(), re.MULTILINE)
    return ast.literal_eval(found[1])


def view_poses():
    """The camera of each judged view, from the High run's steps."""
    taken = poses("high")
    return {view: taken[f"{view}-a"] for view in JUDGED_VIEWS}


def card_rect(pose, bounds):
    corners = [project(pose, east, up, south) for east in bounds[0] for up in bounds[1] for south in bounds[2]]
    across, down = zip(*corners)
    return min(across), min(down), max(across), max(down)


def overlap(first, second):
    return first[0] < second[2] and second[0] < first[2] and first[1] < second[3] and second[1] < first[3]


def plume_axis(vent, share, time):
    """East, up and south of a plume's axis at a share of its height (the shader's steam_axis)."""
    _, east, south, mouth, _, plume = vent
    above = share * plume
    phase = east * 0.37 + south * 0.19
    gust = 1 + SHADER_VALUES["GUST_SHARE"] * math.sin(math.tau * time / SHADER_VALUES["GUST_S"] + phase)
    lean_share = SHADER_VALUES["LEAN_AT_MOUTH"] + (1 - SHADER_VALUES["LEAN_AT_MOUTH"]) * share
    drift = above / SHADER_VALUES["RISE_MS"] * lean_share * gust
    carried = above / SHADER_VALUES["RISE_MS"] - time
    swing = SHADER_VALUES["SWAY_M"] * share
    sway = swing * math.sin(math.tau * carried / SHADER_VALUES["SWAY_S"] + phase)
    cross = swing * SHADER_VALUES["SWAY_CROSS_SHARE"] * math.sin(
        math.tau * carried / SHADER_VALUES["SWAY_CROSS_S"] + 2 * phase)
    return east + BANK_WIND[0] * drift + sway, mouth + above, south + BANK_WIND[1] * drift + cross


def screen_plumes(pose, east_m=0.0):
    """Every sampled point of every axis, each vent moved `east_m`: the screen point, the plume's
    radius there in pixels and the time's index."""
    for name, east, *rest in vents():
        vent = (name, east + east_m, *rest)
        radius = vent[4]
        for share in SHARES:
            wide_m = radius * (1 + SHADER_VALUES["SPREAD"] * share)
            for index, time in enumerate(TIMES_S):
                point = plume_axis(vent, share, time)
                depth = in_view(pose, *point)[2]
                yield project(pose, *point), wide_m * FOCAL_PX / depth, index


def radii_clear(pose, box, east_m=0.0):
    """How near any plume ever comes to the box, in its own radius there."""
    return min(math.hypot(max(box[0] - x, 0, x - box[2]), max(box[1] - y, 0, y - box[3])) / wide
               for (x, y), wide, _ in screen_plumes(pose, east_m))


def times_covered(pose, box):
    """The share of the sampled times at which a plume is over the box's centre."""
    centre = ((box[0] + box[2]) / 2, (box[1] + box[3]) / 2)
    covered = {index for (x, y), wide, index in screen_plumes(pose)
               if math.hypot(x - centre[0], y - centre[1]) < wide}
    return len(covered) / len(TIMES_S)


def vertices(path):
    """Every vertex of a glb whose nodes stand where their meshes do."""
    raw = path.read_bytes()
    length = struct.unpack_from("<I", raw, 12)[0]
    document, blob = json.loads(raw[20:20 + length]), raw[28 + length:]
    moved = [node for node in document["nodes"] if {"translation", "rotation", "scale", "matrix"} & set(node)]
    assert not moved, f"{path}: a node moves its mesh: {moved}"
    for mesh in document["meshes"]:
        for primitive in mesh["primitives"]:
            accessor = document["accessors"][primitive["attributes"]["POSITION"]]
            view = document["bufferViews"][accessor["bufferView"]]
            assert accessor["componentType"] == 5126 and view.get("byteStride", 12) == 12, f"{path}: not packed floats"
            start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
            yield from struct.iter_unpack("<3f", blob[start:start + 12 * accessor["count"]])


def judging_function(name):
    """One function of the walk's judging script, by itself."""
    script = WALK.read_text().split("<<'PY'\n", 1)[1].split("\nPY\n", 1)[0]
    definition = next(node for node in ast.parse(script).body
                      if isinstance(node, ast.FunctionDef) and node.name == name)
    namespace = {}
    exec(compile(ast.Module([definition], []), str(WALK), "exec"), namespace)
    return namespace[name]


class Plan(unittest.TestCase):
    def test_the_script_parses(self):
        self.assertEqual(bash('bash -n "$1"', "bash", str(WALK)).returncode, 0)

    def test_the_runs_are_the_looks_then_off_high_off_on_the_gpu(self):
        self.assertEqual(sourced('printf "%s\\n" "${STEAM_RUNS[@]}"').split(), RUNS)

    def test_the_walkers_parser_takes_every_runs_steps(self):
        self.assertTrue(WALKER_STEPS.is_file(), f"the walk needs the DF walker: {WALKER_STEPS}")
        for run in RUNS:
            with self.subTest(run=run):
                result = subprocess.run(
                    [sys.executable, "-B", str(WALKER_STEPS), "names", sourced("steam_steps", run)],
                    capture_output=True, text=True, check=False,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout.split(), sourced("steam_shots", run).split())
                for step in inputs_of(run):
                    if not step.startswith("shot:"):
                        self.assertRegex(step, f"^(?:{INPUT_STEP.pattern})$")

    def test_each_run_takes_its_pictures(self):
        expected = {
            "high": [*PAIR_SHOTS, "sky-off"], "off": [*PAIR_SHOTS, "sky-off"],
            "still": [*PAIR_SHOTS, "back"], "rock": ["original", "dawn", "night", "original-again"],
            "clouds": ["at222-a"], "clip": [], **{run: list(VIEWS) for run in GPU_RUNS},
        }
        for run, shots in expected.items():
            with self.subTest(run=run):
                self.assertEqual(sourced("steam_shots", run).split(), shots)

    def test_high_and_off_give_the_game_the_same_input(self):
        """Only Steam High has a first drawn frame to wait for; a wait moves nothing."""
        self.assertEqual(inputs_of("high"), inputs_of("off"))
        self.assertEqual(inputs_of("gpu-high"), inputs_of("gpu-off"))
        self.assertEqual(steps_of("gpu-off"), steps_of("gpu-off-again"))

    def test_the_budget_note_and_the_walk_group_name_this_walks_run_index(self):
        verify = json.loads((REPO / "pwq.json").read_text())["phases"]["verify"]
        index = int(sourced('printf "%s" "$STEAM_RUN_INDEX"'))
        self.assertIn(WALK.name, verify["run"][index])
        self.assertIn([index, index], verify["walk_groups"])

    def test_each_key_is_pressed_only_by_the_runs_that_need_it(self):
        """F4 does nothing in live Home, whose clock owns the light."""
        for run in RUNS:
            with self.subTest(run=run):
                steps = steps_of(run)
                self.assertEqual(steps.count("key:F4:0.2"), 3 if run == "rock" else 0)
                self.assertEqual(steps.count("key:F6:0.2"), 1 if run in ("high", "off") else 0)
                self.assertEqual(steps.count("key:F3:0.2"), 2 if run == "still" else 0)

    def test_still_waits_for_the_preview_and_then_for_live_home_again(self):
        there = [VIEW, ON, CARD, DAY, PAUSED, ROCK_VIEW]
        self.assertTrue(waits_pass(steps_of("still"), [*there, VIEW]))
        self.assertFalse(waits_pass(steps_of("still"), there))

    def test_steam_high_waits_for_its_first_frame_and_the_card_in_either_order(self):
        rest = [DAY, PAUSED, SKY_OFF]
        for lines in ([VIEW, ON, CARD, *rest], [VIEW, CARD, ON, *rest]):
            with self.subTest(lines=lines):
                self.assertTrue(waits_pass(steps_of("high"), lines))
        self.assertFalse(waits_pass(steps_of("high"), [VIEW, CARD, *rest]))
        self.assertTrue(waits_pass(steps_of("off"), [VIEW, CARD, *rest]))
        self.assertFalse(any(pattern.search(ON) for pattern in waits(steps_of("off"))))
        self.assertTrue(waits_pass(steps_of("rock")[:2], [ROCK_VIEW, ON]))
        self.assertFalse(waits_pass(steps_of("rock")[:2], [ROCK_VIEW]))

    def test_live_pictures_are_taken_in_full_daylight_with_the_month_paused_and_the_windows_hidden(self):
        dawn_ticks = int(re.search(r"TICKS_PER_DAY: HomeTick = (\d+);",
                                   (REPO / "crates/af_home/src/time.rs").read_text())[1]) // 4
        for run in LIVE_RUNS:
            with self.subTest(run=run):
                steps = steps_of(run)
                begin = steps.index("key:Return:0.1")
                day = steps.index(rf"waitlog:Home\s{dawn_ticks}\shash\s:45")
                pause, hide = steps.index("key:space:0.1"), steps.index("key:F1:0.2")
                self.assertTrue(begin < day < pause < hide < steps.index("at:640:360"))

    def test_the_camera_is_the_same_whatever_a_slow_press_or_release_frame_swallows(self):
        """Walk b66e99d3: the off run lost one step of the pan, by the game's code its last, and
        stood 0.97 m further west."""
        for run in RUNS:
            exact = poses(run)
            slow = poses(run, lost_s=LOST_AT_EACH_END_S)
            for shot, pose in exact.items():
                for part in ("distance", "pitch", "east", "south"):
                    with self.subTest(run=run, shot=shot, part=part):
                        self.assertAlmostEqual(slow[shot][part], pose[part], places=6)

    def test_every_drag_holds_longer_than_a_slow_frame(self):
        """The tilts would pass the test above without a hold: a limit or a slow start covers them."""
        for run in RUNS:
            for step in (step for step in steps_of(run) if step.startswith("drag:")):
                with self.subTest(run=run, step=step):
                    self.assertGreater(Drag.of(step).hold_s, LOST_AT_EACH_END_S)

    def test_a_drag_is_judged_to_last_its_motion_and_a_hold_at_each_end(self):
        seconds = judging_function("seconds")
        for step, length_s in (("drag:2:-46:-201:3.0:0.2", 3.4), ("drag:2:-46:-201:3.0", 3.0),
                               ("sleep:16", 16.0), ("shot:steep", 0.0), ("at:640:360", 0.0)):
            with self.subTest(step=step):
                self.assertAlmostEqual(seconds(step), length_s)

    def test_the_pictures_are_taken_at_their_distances_tilted_to_20_degrees_over_the_vats(self):
        taken = {**poses("still"), **poses("high")}
        for shot, distance in (("whole-a", 338.2), ("whole-b", 338.2), ("tops", 417.6), ("at222-a", 221.9),
                               ("close-a", 145.6), ("sky-off", 221.9), ("back", 221.9)):
            with self.subTest(shot=shot):
                self.assertAlmostEqual(taken[shot]["distance"], distance, places=1)
                self.assertAlmostEqual(taken[shot]["pitch"], 20.7, delta=0.2)
                self.assertAlmostEqual(taken[shot]["east"], 313.0, delta=1.0)
                self.assertAlmostEqual(taken[shot]["south"], 30.0, delta=1.0)

    def test_the_camera_puts_the_south_mouths_where_the_walks_pictures_show_them(self):
        south = [vent for vent in vents() if vent[0].startswith("south")]
        taken = poses("high")
        for shot, seen in SEEN_MOUTHS.items():
            for vent, (x, y) in zip(south, seen):
                with self.subTest(shot=shot, vent=vent[0]):
                    across, down = project(taken[shot], *plume_axis(vent, 0.0, 0.0))
                    # The data's mouth stands about 0.7 m over the vat's dark floor seen in the
                    # pictures: 4 px at 146 m. A tilt taken as 40 degrees is off by 45 px or more.
                    self.assertAlmostEqual(across, x, delta=5.0)
                    self.assertAlmostEqual(down, y, delta=5.0)

    def test_the_eye_is_outside_every_plume(self):
        self.assertEqual(len(vents()), 4)
        swing = SHADER_VALUES["SWAY_M"] * math.hypot(1, SHADER_VALUES["SWAY_CROSS_SHARE"])
        for shot, pose in poses("high").items():
            east, _, south = eye(pose)
            for name, vent_east, vent_south, _, radius, _ in vents():
                with self.subTest(shot=shot, vent=name):
                    widest = radius * (1 + SHADER_VALUES["SPREAD"]) * SHADER_VALUES["BOUND_SHARE"]
                    # The axis bends north (-south), away from the eye: its mouth is the nearest.
                    self.assertGreater(math.hypot(east - vent_east, south - vent_south), widest + swing)

    def test_the_preview_and_the_clouds_are_seen_from_222_m(self):
        self.assertAlmostEqual(poses("rock")["original"]["distance"], 221.9, places=1)
        self.assertAlmostEqual(poses("clouds")["at222-a"]["distance"], 221.9, places=1)

    def test_every_gpu_run_looks_at_the_vats_as_before_then_steeply_down_and_then_closest(self):
        for run in GPU_RUNS:
            taken = poses(run)
            for view, distance, pitch, east, south in (("present", 145.6, 20.7, 313.0, 30.0),
                                                       ("steep", 145.6, 86.0, 320.0, 60.0),
                                                       ("closest", 95.5, 86.0, 326.0, 62.0)):
                with self.subTest(run=run, view=view):
                    self.assertAlmostEqual(taken[view]["distance"], distance, places=1)
                    self.assertAlmostEqual(taken[view]["pitch"], pitch, delta=0.5)
                    self.assertAlmostEqual(taken[view]["east"], east, delta=1.0)
                    self.assertAlmostEqual(taken[view]["south"], south, delta=1.0)

    def test_the_steep_tilt_drags_well_past_the_limit_so_that_a_lost_motion_cannot_matter(self):
        down = int(sourced('printf %s "$STEAM_STEEP_TILT"').split(":")[3])
        dragged_to = poses("gpu-high")["present"]["pitch"] + math.degrees(TURN_RAD_PER_PIXEL * down)
        self.assertGreater(dragged_to, pitch_limit("max_pitch") + 5.0)

    def test_each_gpu_view_is_pictured_before_a_hold_long_enough_to_judge(self):
        tail, margin = (float(re.search(rf"^{name} = ([0-9.]+)$", WALK.read_text(), re.MULTILINE)[1])
                        for name in ("TRACE_TAIL_S", "GAP_MARGIN_S"))
        steps = steps_of("gpu-high")
        for view in VIEWS:
            with self.subTest(view=view):
                kind, _, seconds = steps[steps.index(f"shot:{view}") + 1].partition(":")
                self.assertEqual(kind, "sleep")
                # The first view's window stands a margin early for each later view.
                self.assertGreaterEqual(float(seconds), max(14.0, tail + margin * (len(VIEWS) - 1)))
        self.assertEqual(steps[-2], f"shot:{VIEWS[-1]}")

    @unittest.skipUnless(INSTALLED_LAYOUT, "no installed city layout")
    def test_the_installed_streets_are_where_the_boxes_were_worked_out(self):
        for pose in (OPENING, *poses("high").values()):
            with self.subTest(east=pose["east"], south=pose["south"]):
                self.assertAlmostEqual(street_m(pose["east"], pose["south"]), known_ground_m(pose),
                                       delta=GROUND_ERROR_MAX_M)

    @unittest.skipUnless(INSTALLED_LAYOUT, "no installed city layout")
    def test_the_ground_on_the_pans_way_is_no_further_off_than_the_settling_allows_for(self):
        end = poses("high")["whole-a"]
        for step in range(101):
            share = step / 100
            east = OPENING["east"] + share * (end["east"] - OPENING["east"])
            south = OPENING["south"] + share * (end["south"] - OPENING["south"])
            with self.subTest(share=share):
                self.assertLessEqual(abs(street_m(east, south) - end["up"]), PAN_GROUND_GAP_M)

    def test_the_focus_has_settled_on_the_ground_before_the_first_picture(self):
        camera = (REPO / "crates/aetherfall/src/camera.rs").read_text()
        rate, reached = (float(re.search(rf"const {name}: f32 = ([0-9.]+);", camera)[1])
                         for name in ("FOCUS_HEIGHT_RATE", "FOCUS_HEIGHT_REACHED_M"))
        settles_s = math.log(PAN_GROUND_GAP_M / reached) / rate
        for run in (run for run in LOOK_RUNS if run != "clip"):
            with self.subTest(run=run):
                steps = steps_of(run)
                after = steps[steps.index(sourced('printf %s "$STEAM_PAN"')) + 1:]
                first = next(index for index, step in enumerate(after) if step.startswith("shot:"))
                waited = sum(map(waited_s, after[:first]))
                self.assertGreater(waited, settles_s)

    def test_no_box_that_judges_against_off_touches_an_old_vent_card(self):
        for name in ("PLUME_REGION", "PLACEMENT_REGION", "HORIZON_REGION", "SKY_REGION", "CONTROL_REGION"):
            boxes = judged_boxes(name)
            for view, pose in view_poses().items():
                for card, bounds in CARD_BOUNDS.items():
                    with self.subTest(box=name, view=view, card=card):
                        self.assertFalse(overlap(boxes[view], card_rect(pose, bounds)), card_rect(pose, bounds))

    def test_the_cards_box_covers_every_old_vent_card(self):
        left, top, right, bottom = judged_boxes("CARDS_REGION")["at222"]
        for card, bounds in CARD_BOUNDS.items():
            with self.subTest(card=card):
                west, high, east, low = card_rect(view_poses()["at222"], bounds)
                self.assertTrue(left <= west + 1 and top <= high + 1, (west, high))
                self.assertTrue(east - 1 <= right and low - 1 <= bottom, (east, low))

    def test_the_placement_boxes_are_clear_of_the_swaying_plumes_and_steam_20_m_east_covers_them(self):
        boxes = judged_boxes("PLACEMENT_REGION")
        for view, pose in view_poses().items():
            with self.subTest(view=view):
                self.assertGreater(radii_clear(pose, boxes[view]), 1.2)
                self.assertLess(radii_clear(pose, boxes[view], east_m=20.0), 0.5)

    def test_the_horizon_boxes_share_the_placement_boxes_rows_and_miss_steam_20_m_east(self):
        placement, horizon = judged_boxes("PLACEMENT_REGION"), judged_boxes("HORIZON_REGION")
        for view, pose in view_poses().items():
            with self.subTest(view=view):
                self.assertEqual(horizon[view][1::2], placement[view][1::2])
                self.assertGreater(radii_clear(pose, horizon[view], east_m=20.0), 1.2)

    def test_no_plume_ever_reaches_a_sky_a_horizon_or_a_control_box(self):
        for name in ("SKY_REGION", "HORIZON_REGION", "CONTROL_REGION"):
            boxes = judged_boxes(name)
            for view, pose in view_poses().items():
                with self.subTest(box=name, view=view):
                    self.assertGreater(radii_clear(pose, boxes[view]), SHADER_VALUES["BOUND_SHARE"])

    @unittest.skipUnless(INSTALLED_LAYOUT, "no installed city")
    def test_no_box_holds_the_moving_water(self):
        water = list(vertices(installed_city("AETHERFALL_CITY_DIR") / "water/flow.glb"))
        for view, pose in view_poses().items():
            seen = [project(pose, *vertex) for vertex in water if in_view(pose, *vertex)[2] > 1]
            for name in ("PLUME_REGION", "PLACEMENT_REGION", "HORIZON_REGION", "CONTROL_REGION"):
                left, top, right, bottom = judged_boxes(name)[view]
                with self.subTest(box=name, view=view):
                    self.assertFalse(any(left <= x < right and top <= y < bottom for x, y in seen))

    def test_a_plume_is_over_the_centre_of_every_steam_and_colour_box_at_every_time(self):
        for name in ("PLUME_REGION", "COLOUR_REGION"):
            for view, box in judged_boxes(name).items():
                with self.subTest(box=name, view=view):
                    self.assertEqual(times_covered(view_poses()[view], box), 1.0)

    def test_the_south_mouths_are_on_screen_at_338_m_and_every_top_at_418_m(self):
        taken = poses("high")
        south = [vent for vent in vents() if vent[0].startswith("south")]
        for shot, share, seen in (("whole-a", 0.0, south), ("tops", 1.0, vents())):
            for vent in seen:
                for time in TIMES_S[::20]:
                    with self.subTest(shot=shot, vent=vent[0], time=time):
                        x, y = project(taken[shot], *plume_axis(vent, share, time))
                        self.assertTrue(0 < x < 1280 and 0 < y < 720, (x, y))

    def test_the_clip_run_holds_the_vats_at_338_m_for_ten_seconds(self):
        steps = steps_of("clip")
        self.assertEqual(steps[-2:], ["at:640:360", "sleep:10"])
        wheel = [int(step.partition(":")[2]) for step in steps if step.startswith("scroll:")]
        self.assertAlmostEqual(OPENING["distance"] * NOTCH ** sum(wheel), 338.2, places=1)


class Launches(unittest.TestCase):
    """The walk against the fake walker; the shared run has the GPU to itself."""

    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory()
        root = Path(cls.directory.name)
        cls.tree = root / "tree"
        binary = cls.tree / "target/playtest/aetherfall"
        binary.parent.mkdir(parents=True)
        binary.write_text("#!/bin/sh\nexit 0\n")
        binary.chmod(0o755)
        walker = root / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(FAKE_WALKER)
        walker.chmod(0o755)
        cls.root = root
        cls.result, cls.records = cls.walk()

    @classmethod
    def tearDownClass(cls):
        cls.directory.cleanup()

    @classmethod
    def walk(cls, slots="1", **fake):
        record = cls.root / f"record-{slots}-{'-'.join(fake)}.jsonl"
        record.unlink(missing_ok=True)
        env = dict(os.environ)
        env.update(
            PWQ_TREE=str(cls.tree), PWQ_GPU_TARGET="90", PWQ_OUT=str(cls.root / "out"),
            DF_FACTORY=str(cls.root / "factory"), FAKE_RECORD=str(record), **fake,
        )
        for name in ("PWQ_WALK_SLOTS", "PWQ_GPU_EXCLUSIVE"):
            if name not in fake:
                env.pop(name, None)
        if slots is not None:
            env["PWQ_WALK_SLOTS"] = slots
        result = subprocess.run(["bash", str(WALK)], capture_output=True, text=True, check=False, env=env)
        records = [json.loads(line) for line in record.read_text().splitlines()] if record.exists() else []
        return result, {entry["tag"].removeprefix("home-steam-"): entry for entry in records}

    def assert_fails(self, message, **fake):
        result, _ = self.walk(**fake)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(message, result.stderr)

    def test_the_walk_passes_on_plausible_evidence(self):
        self.assertEqual(self.result.returncode, 0, self.result.stderr)

    def test_every_run_launches_once_in_order_with_its_settings(self):
        self.assertEqual(list(self.records), RUNS)
        for run, steam in STEAM.items():
            with self.subTest(run=run):
                clouds = "game.clouds = high\n" if run == "clouds" else ""
                self.assertEqual(self.records[run]["settings"],
                                 f"game.steam = {steam}\ngame.gfx_home_look = off\n{clouds}")

    def test_every_run_at_1280x720_with_the_sky_on(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                options, game = entry["options"], entry["game"]
                self.assertEqual(options[options.index("-S") + 1], "1280x720")
                self.assertEqual(options[options.index("-r") + 1], "Home shown after")
                self.assertNotIn("--no-sky", game)

    def test_every_run_but_rock_is_live_home_with_its_own_save(self):
        for run in LIVE_RUNS:
            with self.subTest(run=run):
                game = self.records[run]["game"]
                self.assertEqual(game[-6:-1], ["--home", "--new", "--age-seed", "1", "--home-save"])
                self.assertEqual(Path(game[-1]), self.tree / f"target/playtest/walk-home-steam-{run}/save.ron")

    def test_the_rock_run_starts_the_preview_with_no_live_home_flag(self):
        game = self.records["rock"]["game"]
        self.assertEqual(game[-1], "--rock-city")
        # The game refuses --rock-city beside any of these (args.rs).
        self.assertFalse({"--home", "--new", "--home-save", "--continue"} & set(game))

    def test_only_the_held_runs_reduce_motion_and_only_the_gpu_runs_trace_frames(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                self.assertEqual("--reduce-motion" in entry["game"], run in ("still", "rock", "clouds"))
                self.assertEqual("-f" in entry["options"], run in GPU_RUNS)

    def test_only_the_clip_run_records_a_clip(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                self.assertEqual("-V" in entry["options"], run == "clip")

    def assert_passes_the_budget(self, cost, verdict="PASS", **fake):
        result, _ = self.walk(**fake)
        self.assertEqual(result.returncode, 0, result.stderr)
        for view in VIEWS:
            self.assertIn(f"Steam budget, {view} view: {verdict}: the steam costs {cost} ms of the 0.6 ms budget",
                          result.stdout)

    def assert_inconclusive(self, reason, **fake):
        result, _ = self.walk(**fake)
        self.assertNotEqual(result.returncode, 0)
        for view in VIEWS:
            self.assertIn(f"Steam budget, {view} view: HOLD: inconclusive, {reason}", result.stderr)
        self.assertIn("the machine was disturbed, repeat this walk alone", result.stderr)
        for words in OVER_BUDGET_WORDS:
            self.assertNotIn(words, result.stdout + result.stderr)

    def assert_judges_each_view_on_its_own(self, view, verdict, **fake):
        """`view` alone gets `verdict` and fails the walk; the other views still pass."""
        result, _ = self.walk(**fake)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(f"Steam budget, {view} view: {verdict}", result.stderr)
        for other in set(VIEWS) - {view}:
            self.assertIn(f"Steam budget, {other} view: PASS: the steam costs 0.40 ms", result.stdout)
            self.assertNotIn(f"{other} view", result.stderr)

    def test_the_budget_is_judged_on_each_views_steady_frames_and_prints_what_it_measured(self):
        for view in VIEWS:
            with self.subTest(view=view):
                self.assertIn(f"gpu medians, {view} view: Off 2.00 ms (p90 2.50), High 2.40 ms (p90 2.90),"
                              " Off again 2.00 ms (p90 2.50), Off difference 0.00 ms", self.result.stdout)
                self.assertIn(f"Steam budget, {view} view: PASS: the steam costs 0.40 ms of the 0.6 ms budget",
                              self.result.stdout)

    def test_the_cost_is_taken_over_the_mean_of_the_two_off_runs(self):
        """Against the first Off alone High would cost 0.65 ms and fail."""
        self.assert_passes_the_budget("0.55", "PASS, but over 0.46 ms",
                                      FAKE_OFF_AGAIN_GPU_MS="2.2", FAKE_HIGH_GPU_MS="2.65")

    def test_a_pass_above_046_ms_says_so_in_every_view(self):
        """A closer camera than the walk's can cost more, so so much leaves little room."""
        self.assert_passes_the_budget("0.46", FAKE_HIGH_GPU_MS="2.46")
        self.assert_passes_the_budget("0.47", "PASS, but over 0.46 ms", FAKE_HIGH_GPU_MS="2.47")

    def test_a_walk_alone_on_the_gpu_fails_over_budget(self):
        result, _ = self.walk(FAKE_HIGH_GPU_MS="3.0")
        self.assertNotEqual(result.returncode, 0)
        for view in VIEWS:
            self.assertIn(f"Steam budget, {view} view: FAIL: the steam costs 1.00 ms, over the 0.6 ms budget",
                          result.stderr)

    def test_a_steep_view_alone_over_budget_fails_the_walk(self):
        self.assert_judges_each_view_on_its_own(
            "steep", "FAIL: the steam costs 1.00 ms, over the 0.6 ms budget", FAKE_HIGH_STEEP_GPU_MS="3.0")

    def test_a_closest_view_alone_over_budget_fails_the_walk(self):
        self.assert_judges_each_view_on_its_own(
            "closest", "FAIL: the steam costs 1.00 ms, over the 0.6 ms budget", FAKE_HIGH_CLOSEST_GPU_MS="3.0")

    def test_a_present_view_alone_over_budget_fails_the_walk(self):
        self.assert_judges_each_view_on_its_own(
            "present", "FAIL: the steam costs 1.00 ms, over the 0.6 ms budget", FAKE_HIGH_PRESENT_GPU_MS="3.0")

    def test_a_steep_view_alone_disturbed_is_a_hold(self):
        self.assert_judges_each_view_on_its_own(
            "steep", "HOLD: inconclusive, the two Off medians differ by 0.60 ms",
            FAKE_OFF_STEEP_GPU_MS="2.6", FAKE_HIGH_STEEP_GPU_MS="3.0")

    def test_a_present_view_alone_disturbed_is_a_hold(self):
        self.assert_judges_each_view_on_its_own(
            "present", "HOLD: inconclusive, the two Off medians differ by 0.60 ms",
            FAKE_OFF_AGAIN_PRESENT_GPU_MS="2.6", FAKE_HIGH_PRESENT_GPU_MS="3.0")

    def test_the_windows_stay_in_their_holds_when_the_screenshots_are_slow_or_instant(self):
        """A window that strays into a drag or a picture reads the slow frames in its p90."""
        for seconds in ("0", "1.5"):
            with self.subTest(shot_s=seconds):
                result, _ = self.walk(FAKE_SHOT_S=seconds)
                self.assertEqual(result.returncode, 0, result.stderr)
                for view in VIEWS:
                    self.assertIn(f"gpu medians, {view} view: Off 2.00 ms (p90 2.50), High 2.40 ms (p90 2.90),",
                                  result.stdout)

    def assert_left_holds(self, held, kept, **fake):
        """The views in `held` are HOLD by the pictures' file times; those in `kept` pass."""
        result, _ = self.walk(**fake)
        self.assertNotEqual(result.returncode, 0)
        for view in held:
            self.assertIn(f"Steam budget, {view} view: HOLD: inconclusive, the pictures' file times show",
                          result.stderr)
        for view in kept:
            self.assertIn(f"Steam budget, {view} view: PASS", result.stdout)
        self.assertNotIn("FAIL", result.stdout + result.stderr)

    def test_screenshots_so_slow_that_a_window_left_its_hold_are_a_hold(self):
        """Review 5: at 14 s a screenshot the walk passed a view 0.4 ms over budget at 0.00 ms."""
        for seconds in ("4", "14"):
            with self.subTest(shot_s=seconds):
                self.assert_left_holds(("present", "steep"), ("closest",),
                                       FAKE_SHOT_S=seconds, FAKE_HIGH_PRESENT_GPU_MS="2.8")

    def test_a_stall_moves_only_the_windows_counted_back_across_it(self):
        self.assert_left_holds(("present",), ("steep", "closest"),
                               FAKE_STALL_BEFORE="steep", FAKE_STALL_S="5")
        self.assert_left_holds(("present", "steep"), ("closest",),
                               FAKE_STALL_BEFORE="closest", FAKE_STALL_S="5")

    def test_a_trace_too_short_for_every_view_fails_the_walk_with_no_budget_verdict(self):
        result, _ = self.walk(FAKE_TRACE_KEEPS_S="30")
        self.assertNotEqual(result.returncode, 0)
        for run in GPU_RUNS:
            self.assertIn(f"{run}: the frame trace is too short for its views", result.stderr)
        self.assertNotIn("Steam budget", result.stdout + result.stderr)

    def test_the_limits_themselves_are_still_judged(self):
        self.assert_passes_the_budget("0.60", "PASS, but over 0.46 ms", FAKE_HIGH_GPU_MS="2.6")
        self.assert_passes_the_budget("-0.30", FAKE_HIGH_GPU_MS="1.7")
        self.assert_passes_the_budget("0.00", FAKE_OFF_GPU_MS="2.05", FAKE_OFF_AGAIN_GPU_MS="2.35",
                                      FAKE_HIGH_GPU_MS="2.2")

    def test_a_disturbed_first_off_run_is_inconclusive_not_over_budget(self):
        self.assert_inconclusive("the two Off medians differ by 0.60 ms, more than 0.3 ms",
                                 FAKE_OFF_GPU_MS="2.6", FAKE_HIGH_GPU_MS="3.0")

    def test_a_disturbed_second_off_run_is_inconclusive_not_over_budget(self):
        self.assert_inconclusive("the two Off medians differ by 0.60 ms, more than 0.3 ms",
                                 FAKE_OFF_AGAIN_GPU_MS="2.6", FAKE_HIGH_GPU_MS="3.0")

    def test_high_well_below_off_is_inconclusive(self):
        """Job 02e049fc passed "within budget" at -2.60 ms: another program slowed its Off run."""
        self.assert_inconclusive("High measured -0.50 ms against Off, below -0.3 ms", FAKE_HIGH_GPU_MS="1.5")

    def test_a_missing_frame_trace_fails_the_walk_with_no_budget_verdict(self):
        for run in GPU_RUNS:
            with self.subTest(run=run):
                result, _ = self.walk(FAKE_NO_TRACE=run)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"{run}: the frame trace", result.stderr)
                self.assertNotIn("Steam budget", result.stdout + result.stderr)

    def test_an_exclusive_group_of_a_full_verify_measures_the_budget(self):
        result, records = self.walk(slots="8", PWQ_GPU_EXCLUSIVE="1")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(list(records), RUNS)
        self.assertNotIn("NOT MEASURED", result.stdout)

    def test_a_walk_that_shares_the_gpu_skips_the_budget_and_never_reports_it_passed(self):
        """The full walk in setUpClass left frame traces behind: none may be judged here."""
        for slots in ("8", "2", "", "many", None):
            with self.subTest(slots=slots):
                result, records = self.walk(slots=slots, FAKE_HIGH_GPU_MS="4.0")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(list(records), LOOK_RUNS)
                for verdict in ("Steam budget", "gpu medians"):
                    self.assertNotIn(verdict, result.stdout)
                notes = [line for line in result.stdout.splitlines() if "budget" in line]
                self.assertEqual(len(notes), 1, notes)
                self.assertIn("GPU budget NOT MEASURED", notes[0])
                self.assertIn("pwq focused-verify --run-indices 60", notes[0])

    def test_every_walk_prints_what_each_box_measured_pass_or_fail(self):
        failed, _ = self.walk(FAKE_HIGH_ONLY_REMOVES_THE_CARDS="1")
        shots = (("whole-a", "high"), ("at222-a", "high"), ("sky-off", "high"), ("back", "still"))
        for result in (self.result, failed):
            for shot, run in shots:
                with self.subTest(shot=shot, code=result.returncode):
                    self.assertRegex(result.stdout, rf"{shot}: {run} against Off: plume box [0-9.]+, "
                                                    r"control box [0-9.]+, placement box [0-9.]+, "
                                                    r"horizon box [0-9.]+")
            for line in ("camera: high whole-a against off whole-a: control box", "whole-a: sky box",
                         "whole-a -> whole-b: moved", "at222-a -> at222-b: moved", "there and back: cards box",
                         "colour box: the two paths differ by"):
                with self.subTest(line=line, code=result.returncode):
                    self.assertIn(line, result.stdout)

    def assert_holds_the_cameras(self, pair, **fake):
        result, _ = self.walk(**fake)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("HOLD: the two cameras differ", result.stderr)
        self.assertIn(pair, result.stderr)
        for words in ("does not show", "did not move", "wrong place"):
            self.assertNotIn(words, result.stderr)

    def test_a_camera_that_differs_is_a_hold_and_never_missing_steam(self):
        self.assert_holds_the_cameras("high whole-a against off whole-a",
                                      FAKE_CAMERA_OFF="high", FAKE_HIGH_ONLY_REMOVES_THE_CARDS="1")
        self.assert_holds_the_cameras("still at222-a against off at222-a", FAKE_CAMERA_OFF="still")
        self.assert_holds_the_cameras("clouds at222-a against still at222-a", FAKE_CAMERA_OFF="clouds")

    def test_a_change_of_the_whole_picture_is_a_hold_not_steam(self):
        self.assert_holds_the_cameras("high whole-a against off whole-a",
                                      FAKE_HDR_SHIFT="10", FAKE_STEAM_LEVEL="72")

    def test_steam_drawn_east_of_its_plumes_fails_the_walk(self):
        for drifts in ("", "1"):
            with self.subTest(drifts=drifts):
                result, _ = self.walk(FAKE_STEAM_EAST_PX="90", FAKE_HORIZON_DRIFTS=drifts)
                self.assertNotEqual(result.returncode, 0)
                for shot in ("whole-a", "at222-a", "sky-off", "back"):
                    self.assertIn(f"the steam is in the wrong place in {shot}", result.stderr)
                self.assertNotIn("does not show", result.stderr)

    def test_a_horizon_that_drifts_only_without_reduce_motion_is_not_steam(self):
        result, _ = self.walk(FAKE_HORIZON_DRIFTS="1")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertRegex(result.stdout, r"back: still against Off: .*placement box 4\.00, horizon box 4\.00")

    def test_high_that_only_removes_the_vent_cards_fails_the_walk(self):
        self.assert_fails("high: the steam does not show in whole-a", FAKE_HIGH_ONLY_REMOVES_THE_CARDS="1")

    def test_steam_too_faint_to_see_fails_the_walk(self):
        self.assert_fails("high: the steam does not show in whole-a", FAKE_STEAM_LEVEL="63")

    def assert_judged(self, passes, failing=(), **fake):
        result, _ = self.walk(**fake)
        self.assertEqual(result.returncode == 0, passes, result.stderr)
        for message in ("does not show in whole-a", "does not show in at222-a", "colour box does not tell"):
            self.assertEqual(message in result.stderr, message in failing, result.stderr)

    def test_steam_as_thin_as_the_rejected_one_fails_the_walk(self):
        """Walk b51507f4's steam over Off: 20 at 338 m, 8 at 222 m, 25 in the colour box."""
        self.assert_judged(False, ("does not show in whole-a", "does not show in at222-a", "colour box does not tell"),
                           FAKE_WHOLE_LEVEL="80", FAKE_AT222_LEVEL="68")

    def test_each_thickness_bar_is_judged_on_its_own(self):
        """The fake's city is 60: the bars are 28 at 338 m, 14 at 222 m and 30 in the colour box."""
        self.assert_judged(False, ("does not show in whole-a",), FAKE_WHOLE_LEVEL="86")
        self.assert_judged(False, ("does not show in at222-a", "colour box does not tell"), FAKE_AT222_LEVEL="72")
        self.assert_judged(False, ("colour box does not tell",), FAKE_AT222_LEVEL="88")
        self.assert_judged(True, FAKE_WHOLE_LEVEL="90", FAKE_AT222_LEVEL="92")

    def test_the_closing_lines_say_that_only_the_clip_shows_the_outline_move(self):
        self.assertIn("Only the clip shows that the outline moves", self.result.stdout)

    def test_steam_that_changes_the_sky_fails_the_walk(self):
        self.assert_fails("high: the sky is not as with Steam Off in whole-a", FAKE_SKY_TINT="1")

    def test_cards_that_show_beside_the_steam_after_f3_fail_the_walk(self):
        self.assert_fails("still: the vats are not as before F3 there and back", FAKE_CARDS_AFTER_F3="1")

    def test_a_colour_that_differs_between_the_drawing_paths_fails_the_walk(self):
        message = "clouds: the steam's colour differs between the two drawing paths"
        self.assert_fails(message, FAKE_CLOUDS_STEAM_SHIFT="20")
        self.assert_fails(message, FAKE_CLOUDS_LOSE_THE_STEAM="1")

    def test_steam_that_does_not_move_fails_the_walk(self):
        self.assert_fails("high: the steam did not move from whole-a to whole-b", FAKE_STEAM_STILL="1")

    def test_a_frozen_steam_clock_is_not_hidden_by_what_else_moves(self):
        self.assert_fails("high: the steam did not move from at222-a to at222-b",
                          FAKE_STEAM_STILL="1", FAKE_ALL_ELSE_MOVES="1")

    def test_steam_that_moves_under_reduce_motion_fails_the_walk(self):
        self.assert_fails("still: Reduce Motion did not hold the steam", FAKE_HELD_STEAM_MOVES="1")

    def test_f4_that_does_not_change_the_preview_fails_the_walk(self):
        self.assert_fails("rock: F4 did not change the light from original to dawn", FAKE_F4_DEAD="1")

    def test_cards_that_were_not_hidden_fail_the_walk(self):
        self.assert_fails("high: expected one line hiding the installed modules' 46 vent cards, saw []",
                          FAKE_NO_CARDS="1")

    def test_any_other_count_of_hidden_cards_than_the_installed_modules_hold_fails_the_walk(self):
        for cards in ("45", "47", "0"):
            with self.subTest(cards=cards):
                self.assert_fails(f"high: expected one line hiding the installed modules' 46 vent cards, saw [{cards}]",
                                  FAKE_CARDS_HIDDEN=cards)

    def test_steam_off_that_logs_steam_fails_the_walk(self):
        self.assert_fails("off: Steam Off logged steam", FAKE_OFF_LOGS_STEAM="1")

    def test_clouds_drawn_with_their_row_off_fail_the_walk(self):
        self.assert_fails("clouds were drawn with the Clouds row off", FAKE_CLOUDS_DRAWN="1")

    def test_a_clouds_run_that_draws_no_clouds_fails_the_walk(self):
        self.assert_fails("clouds: expected one 'Home weather: first frame drawn' line, saw 0",
                          FAKE_NO_CLOUDS="1")

    def test_a_steam_warning_or_a_shader_error_in_the_log_fails_the_walk(self):
        self.assert_fails("a steam warning", FAKE_CANNOT_DRAW="1")
        self.assert_fails("failed to process shader", FAKE_SHADER_ERROR="1")

    def test_the_walk_refuses_to_run_outside_grouped_verify(self):
        env = dict(os.environ, PWQ_TREE=str(self.tree))
        env.pop("PWQ_GPU_TARGET", None)
        result = subprocess.run(["bash", str(WALK)], capture_output=True, text=True, check=False, env=env)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("through pwq verify", result.stderr)


if __name__ == "__main__":
    unittest.main()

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
import unittest

import home_city_projection

TOOLS = Path(__file__).resolve().parent
REPO = TOOLS.parent
WALK = TOOLS / "walk_home_steam.sh"
LOOK_RUNS = ["high", "off", "still", "rock"]
GPU_RUNS = ["gpu-off", "gpu-high", "gpu-off-again"]
RUNS = LOOK_RUNS + GPU_RUNS
LIVE_RUNS = ["high", "off", "still", *GPU_RUNS]
STEAM = {"high": "high", "off": "off", "still": "high", "rock": "high",
         "gpu-off": "off", "gpu-high": "high", "gpu-off-again": "off"}
# What only a steam that costs too much may say.
OVER_BUDGET_WORDS = ("FAIL", "OVER", "over the", "the steam costs")
PAIR_SHOTS = ["whole-a", "whole-b", "at222-a", "at222-b", "close-a", "close-b"]
# The walker's own step parser: it reads the shot names and the log waits before the game opens.
FACTORY = Path(os.environ.get("DF_FACTORY") or Path.home() / "Projects/agentic/XPerimental/dark-factory")
WALKER_STEPS = FACTORY / "integrations/roadside/walk/steps.py"
# The input steps xinput.py takes, as the walk uses them.
INPUT_STEP = re.compile(
    r"sleep:[0-9.]+|key:[A-Za-z0-9_]+:[0-9.]+|drag:[1-3]:-?[0-9]+:-?[0-9]+:[0-9.]+|at:[0-9]+:[0-9]+|scroll:-?[0-9]+"
)
VIEW = "INFO aetherfall::home: Home view: live Home at tick 0 hash 00000000000000aa"
ROCK_VIEW = VIEW.replace("live Home", "Rock City")
CARD = "INFO aetherfall::home::driver: Home 0: PromptOpened(StartCard)"
ON = "INFO aetherfall::home::art::weather: Home steam: on quality=High vents=4 clock=1.00s"
DAY = "INFO aetherfall::home::driver: Home 60 hash 00000000000000bb"
PAUSED = "INFO aetherfall::home::driver: Home speed: paused"
SKY_OFF = "INFO aetherfall::home::art::sky: Home sky disabled"

# Stands in for the DF walker: records its arguments and the settings file the game would read,
# then writes the game log, one picture per shot and a frame trace when asked. A picture is grey,
# lighter or darker under each light of F4. With Steam Off the vent cards are a bright block below
# the judged boxes; steam High takes them away and paints a column over the view's steam box, short
# of the box east of it. Unless Reduce Motion holds them, both are drawn differently in every second
# picture. A frame trace holds slow frames first and, in its last 12 s, the steady ones with every
# fifth 0.5 ms slower. FAKE_* variables break one part.
FAKE_WALKER = textwrap.dedent(
    r'''
    #!/usr/bin/env python3
    import json, os, sys
    from pathlib import Path
    from PIL import Image

    CARDS = (575, 105, 800, 460)
    STEAM = {"whole": (590, 0, 785, 200), "at222": (590, 0, 840, 250)}

    argv = sys.argv[1:]
    split = argv.index("--")
    options, game = argv[:split], argv[split + 1:]
    tag = options[options.index("-t") + 1]
    checkout = options[options.index("-c") + 1]
    steps = options[options.index("-i") + 1].split()
    out = Path(checkout) / "target/playtest" / f"walk-{tag}"
    settings = (out / "data/aetherfall/settings.txt").read_text()
    with open(os.environ["FAKE_RECORD"], "a") as record:
        record.write(json.dumps({"tag": tag, "options": options, "game": game, "settings": settings}) + "\n")
    high = settings == "game.steam = high\n"
    view = "Rock City" if "--rock-city" in game else "live Home"
    lines = ["INFO gt_playtest: Agent playtest quit shortcut: F12", "INFO aetherfall: Home shown after 900 ms",
             f"INFO aetherfall::home: Home view: {view} at tick 0 hash 00000000000000aa"]
    if high or os.environ.get("FAKE_OFF_LOGS_STEAM"):
        lines.append("INFO aetherfall::home::art::weather: Home steam: on quality=High vents=4 clock=1.00s")
        if os.environ.get("FAKE_NO_CARDS"):
            lines.append("WARN aetherfall::home::art::steam: Home steam: no vent card found below the city")
        else:
            lines.append("INFO aetherfall::home::art::steam: Home steam: hid 46 vent cards")
    if os.environ.get("FAKE_CLOUDS_DRAWN"):
        lines.append("INFO aetherfall::home::art::weather: Home weather: first frame drawn quality=High clock=0.00s")
    if os.environ.get("FAKE_CANNOT_DRAW"):
        lines.append("WARN aetherfall::home::art::weather: Home weather: Steam High cannot draw: the frame is not HDR")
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
        if not high:
            image.paste((150 + light + (20 if second and not held else 0),) * 3, CARDS)
        elif not os.environ.get("FAKE_HIGH_ONLY_REMOVES_THE_CARDS"):
            moves = os.environ.get("FAKE_HELD_STEAM_MOVES") if held else not os.environ.get("FAKE_STEAM_STILL")
            level = int(os.environ.get("FAKE_STEAM_LEVEL", "150")) + (20 if second and moves else 0)
            left, top, right, bottom = STEAM["whole" if shot.startswith("whole") else "at222"]
            east = int(os.environ.get("FAKE_STEAM_EAST_PX", "0"))
            image.paste((level + light,) * 3, (left + east, top, right + east, bottom))
        image.save(out / f"{tag}-{shot}.png")
    run = tag.removeprefix("home-steam-")
    if "-f" in options and run != os.environ.get("FAKE_NO_TRACE"):
        cost_name = "FAKE_" + run.removeprefix("gpu-").replace("-", "_").upper() + "_GPU_MS"
        steady = float(os.environ.get(cost_name, "2.4" if high else "2.0"))
        rows = ["frame_index,elapsed_s,tick,gpu_ms"]
        for i in range(601):
            gpu = 9.0 if i < 360 else steady + (0.5 if i % 5 == 0 else 0.0)
            rows.append(f"{i},{i * 0.05:.4f},{2 + i},{gpu:.2f}")
        (out / "frames.csv").write_text("\n".join(rows) + "\n")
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
TURN_RAD_PER_PIXEL = 0.004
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
# The plume's shape and lean, from the shader.
SHADER = (REPO / "assets/shaders/home_weather.wesl").read_text()


def shader_value(name):
    return float(re.search(rf"^const {name}: f32 = ([0-9.]+);$", SHADER, re.MULTILINE)[1])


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


def poses(run):
    """The camera at each picture of a run, from its wheel and drag steps."""
    pose = dict(OPENING)
    taken = {}
    for step in steps_of(run):
        kind, _, value = step.partition(":")
        if kind == "scroll":
            pose["distance"] *= NOTCH ** int(value)
        elif step.startswith("drag:2:"):
            dx, dy = (int(part) for part in step.split(":")[2:4])
            pose["east"] -= dx * PAN_PER_PIXEL * pose["distance"]
            pose["south"] -= dy * PAN_PER_PIXEL * pose["distance"]
        elif step.startswith("drag:3:"):
            dx, dy = (int(part) for part in step.split(":")[2:4])
            assert dx == 0, "the walk does not turn"
            pose["pitch"] += math.degrees(TURN_RAD_PER_PIXEL * dy)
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


def axis_point(vent, share):
    """East, up and south of a plume's axis at a share of its height."""
    _, east, south, mouth, _, plume = vent
    above = share * plume
    drift = above / shader_value("STEAM_RISE_MS")
    return east + BANK_WIND[0] * drift, mouth + above, south + BANK_WIND[1] * drift


def on_axis(pose, vent, share):
    """The screen point of a plume's axis at a share of its height."""
    return project(pose, *axis_point(vent, share))


def radii_clear(pose, box, east_m=0.0):
    """How near any plume, its vent moved `east_m`, comes to the box, in its own radius there."""
    spread = shader_value("STEAM_SPREAD")
    nearest = math.inf
    for name, east, *rest in vents():
        vent = (name, east + east_m, *rest)
        radius = vent[4]
        for step in range(101):
            share = step / 100
            x, y = on_axis(pose, vent, share)
            depth = in_view(pose, *axis_point(vent, share))[2]
            wide = radius * (1 + spread * share) * FOCAL_PX / depth
            gap = math.hypot(max(box[0] - x, 0, x - box[2]), max(box[1] - y, 0, y - box[3]))
            nearest = min(nearest, gap / wide)
    return nearest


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


class Plan(unittest.TestCase):
    def test_the_script_parses(self):
        self.assertEqual(bash('bash -n "$1"', "bash", str(WALK)).returncode, 0)

    def test_the_runs_are_high_off_still_rock_then_off_high_off_on_the_gpu(self):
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
            "high": [*PAIR_SHOTS, "sky-off"], "off": [*PAIR_SHOTS, "sky-off"], "still": PAIR_SHOTS,
            "rock": ["original", "dawn", "night", "original-again"], **{run: [] for run in GPU_RUNS},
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

    def test_only_the_rock_run_presses_f4_and_only_high_and_off_press_f6(self):
        """F4 does nothing in live Home, whose clock owns the light."""
        for run in RUNS:
            with self.subTest(run=run):
                steps = steps_of(run)
                self.assertEqual(steps.count("key:F4:0.2"), 3 if run == "rock" else 0)
                self.assertEqual(steps.count("key:F6:0.2"), 1 if run in ("high", "off") else 0)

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

    def test_the_pictures_are_at_338_222_and_146_m_tilted_to_40_degrees_over_the_vats(self):
        taken = poses("high")
        for shot, distance in (("whole-a", 338.2), ("whole-b", 338.2), ("at222-a", 221.9), ("close-a", 145.6),
                               ("sky-off", 221.9)):
            with self.subTest(shot=shot):
                self.assertAlmostEqual(taken[shot]["distance"], distance, places=1)
                self.assertAlmostEqual(taken[shot]["pitch"], 40.0, delta=0.5)
                self.assertAlmostEqual(taken[shot]["east"], 313.0, delta=1.0)
                self.assertAlmostEqual(taken[shot]["south"], 30.0, delta=1.0)

    def test_the_eye_is_outside_every_plume(self):
        self.assertEqual(len(vents()), 4)
        spread, share = shader_value("STEAM_SPREAD"), shader_value("STEAM_BOUND_SHARE")
        for shot, pose in poses("high").items():
            east, _, south = eye(pose)
            for name, vent_east, vent_south, _, radius, _ in vents():
                with self.subTest(shot=shot, vent=name):
                    widest = radius * (1 + spread) * share
                    # The axis leans north (-south), away from the eye: its mouth is the nearest.
                    self.assertGreater(math.hypot(east - vent_east, south - vent_south), widest)

    def test_the_budget_and_the_preview_are_measured_at_their_own_distances(self):
        self.assertAlmostEqual(poses("rock")["original"]["distance"], 221.9, places=1)
        wheel = [int(step.partition(":")[2]) for step in steps_of("gpu-high") if step.startswith("scroll:")]
        self.assertAlmostEqual(OPENING["distance"] * NOTCH ** sum(wheel), 145.6, places=1)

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
        for run in LOOK_RUNS:
            with self.subTest(run=run):
                steps = steps_of(run)
                after = steps[steps.index(sourced('printf %s "$STEAM_PAN"')) + 1:]
                first = next(index for index, step in enumerate(after) if step.startswith("shot:"))
                waited = sum(float(step.split(":")[-1]) for step in after[:first]
                             if step.startswith(("sleep:", "drag:")))
                self.assertGreater(waited, settles_s)

    def test_no_box_touches_an_old_vent_card(self):
        for name in ("PLUME_REGION", "PLACEMENT_REGION", "CONTROL_REGION"):
            boxes = judged_boxes(name)
            for view, pose in view_poses().items():
                for card, bounds in CARD_BOUNDS.items():
                    with self.subTest(box=name, view=view, card=card):
                        self.assertFalse(overlap(boxes[view], card_rect(pose, bounds)), card_rect(pose, bounds))

    def test_the_placement_boxes_are_just_clear_of_the_plumes_and_steam_20_m_east_covers_them(self):
        """The noise can pull an edge to 1.7 radii, but over the billows it leaves these boxes empty."""
        boxes = judged_boxes("PLACEMENT_REGION")
        for view, pose in view_poses().items():
            with self.subTest(view=view):
                self.assertGreater(radii_clear(pose, boxes[view]), 0.9)
                self.assertLess(radii_clear(pose, boxes[view], east_m=20.0), 0.5)

    def test_no_plume_reaches_a_control_box(self):
        boxes = judged_boxes("CONTROL_REGION")
        for view, pose in view_poses().items():
            with self.subTest(view=view):
                self.assertGreater(radii_clear(pose, boxes[view]), shader_value("STEAM_BOUND_SHARE"))

    @unittest.skipUnless(INSTALLED_LAYOUT, "no installed city")
    def test_no_box_holds_the_moving_water(self):
        water = list(vertices(installed_city("AETHERFALL_CITY_DIR") / "water/flow.glb"))
        for view, pose in view_poses().items():
            seen = [project(pose, *vertex) for vertex in water if in_view(pose, *vertex)[2] > 1]
            for name in ("PLUME_REGION", "PLACEMENT_REGION", "CONTROL_REGION"):
                left, top, right, bottom = judged_boxes(name)[view]
                with self.subTest(box=name, view=view):
                    self.assertFalse(any(left <= x < right and top <= y < bottom for x, y in seen))

    def test_every_judged_box_has_a_plume_over_its_centre(self):
        boxes = judged_boxes()
        spread = shader_value("STEAM_SPREAD")
        for view, pose in view_poses().items():
            left, top, right, bottom = boxes[view]
            centre = ((left + right) / 2, (top + bottom) / 2)
            reached = []
            for vent in vents():
                for step in range(101):
                    share = step / 100
                    x, y = on_axis(pose, vent, share)
                    # The plume's own radius at this height, on screen.
                    radius = vent[4] * (1 + spread * share)
                    wide = radius * 360 / math.tan(math.radians(45) / 2) / pose["distance"]
                    reached.append(math.hypot(x - centre[0], y - centre[1]) < wide)
            with self.subTest(view=view):
                self.assertTrue(any(reached))

    def test_the_south_plumes_are_on_screen_from_mouth_to_top_at_the_whole_stop(self):
        pose = view_poses()["whole"]
        for vent in vents():
            if not vent[0].startswith("south"):
                continue
            for share in (0.0, 1.0):
                with self.subTest(vent=vent[0], share=share):
                    x, y = on_axis(pose, vent, share)
                    self.assertTrue(0 < x < 1280 and 0 < y < 720, (x, y))

    def test_the_whole_plume_view_is_held_long_enough_for_the_clip_to_show_the_drift(self):
        steps = steps_of("high")
        held = steps[steps.index("shot:whole-a"):steps.index("shot:whole-b")]
        self.assertGreaterEqual(sum(float(step.partition(":")[2]) for step in held if step.startswith("sleep:")), 8)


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
        env.pop("PWQ_WALK_SLOTS", None)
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

    def test_every_run_launches_once_in_order_with_only_its_steam_line(self):
        self.assertEqual(list(self.records), RUNS)
        for run, steam in STEAM.items():
            with self.subTest(run=run):
                self.assertEqual(self.records[run]["settings"], f"game.steam = {steam}\n")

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

    def test_only_still_and_rock_reduce_motion_and_only_the_gpu_runs_trace_frames(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                self.assertEqual("--reduce-motion" in entry["game"], run in ("still", "rock"))
                self.assertEqual("-f" in entry["options"], run in GPU_RUNS)

    def test_only_the_high_run_records_a_clip(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                self.assertEqual("-V" in entry["options"], run == "high")

    def assert_passes_the_budget(self, cost, **fake):
        result, _ = self.walk(**fake)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"Steam budget PASS: the steam costs {cost} ms of the 0.6 ms budget", result.stdout)

    def assert_inconclusive(self, reason, **fake):
        result, _ = self.walk(**fake)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(f"Steam budget HOLD: inconclusive, {reason}", result.stderr)
        self.assertIn("the machine was disturbed, repeat this walk alone", result.stderr)
        for words in OVER_BUDGET_WORDS:
            self.assertNotIn(words, result.stdout + result.stderr)

    def test_the_budget_is_judged_on_the_steady_frames_and_prints_what_it_measured(self):
        self.assertIn("gpu medians: Off 2.00 ms (p90 2.50), High 2.40 ms (p90 2.90), Off again 2.00 ms (p90 2.50),"
                      " Off difference 0.00 ms", self.result.stdout)
        self.assertIn("Steam budget PASS: the steam costs 0.40 ms of the 0.6 ms budget", self.result.stdout)

    def test_the_cost_is_taken_over_the_mean_of_the_two_off_runs(self):
        """Against the first Off alone High would cost 0.65 ms and fail."""
        self.assert_passes_the_budget("0.55", FAKE_OFF_AGAIN_GPU_MS="2.2", FAKE_HIGH_GPU_MS="2.65")

    def test_a_walk_alone_on_the_gpu_fails_over_budget(self):
        self.assert_fails("Steam budget FAIL: the steam costs 1.00 ms, over the 0.6 ms budget",
                          FAKE_HIGH_GPU_MS="3.0")

    def test_the_limits_themselves_are_still_judged(self):
        self.assert_passes_the_budget("0.60", FAKE_HIGH_GPU_MS="2.6")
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
        for result in (self.result, failed):
            for shot in ("whole-a", "at222-a", "sky-off"):
                with self.subTest(shot=shot, code=result.returncode):
                    self.assertRegex(result.stdout, rf"{shot}: High against Off: plume box [0-9.]+, "
                                                    r"control box [0-9.]+, placement box [0-9.]+")
            for pair in ("whole-a -> whole-b", "at222-a -> at222-b"):
                with self.subTest(pair=pair, code=result.returncode):
                    self.assertRegex(result.stdout, rf"{pair}: moved [0-9.]+, Off [0-9.]+")

    def test_steam_drawn_east_of_its_plumes_fails_the_walk(self):
        result, _ = self.walk(FAKE_STEAM_EAST_PX="90")
        self.assertNotEqual(result.returncode, 0)
        for shot in ("whole-a", "at222-a", "sky-off"):
            self.assertIn(f"high: the steam is in the wrong place in {shot}", result.stderr)
        self.assertNotIn("does not show", result.stderr)

    def test_high_that_only_removes_the_vent_cards_fails_the_walk(self):
        self.assert_fails("high: the steam does not show in whole-a", FAKE_HIGH_ONLY_REMOVES_THE_CARDS="1")

    def test_a_change_of_the_whole_picture_is_not_taken_for_steam(self):
        """The box differs a little more than the control, by less than the margin."""
        self.assert_fails("high: the steam does not show in whole-a", FAKE_HDR_SHIFT="10", FAKE_STEAM_LEVEL="72")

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
        self.assert_fails("high: expected one line hiding vent cards", FAKE_NO_CARDS="1")

    def test_steam_off_that_logs_steam_fails_the_walk(self):
        self.assert_fails("off: Steam Off logged steam", FAKE_OFF_LOGS_STEAM="1")

    def test_clouds_drawn_with_their_row_off_fail_the_walk(self):
        self.assert_fails("clouds were drawn with the Clouds row off", FAKE_CLOUDS_DRAWN="1")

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

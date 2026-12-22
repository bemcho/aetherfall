"""Runs tools/walk_taa.sh against a fake walker and a fake nvidia-smi: no game, no display."""

import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
import unittest

WALK = Path(__file__).resolve().with_name("walk_taa.sh")
RUNS = ["smaa-1x", "taa-1x", "taa-15x"]
# The still flags of walk_flags.sh without --reduce-motion.
MOVING = ["--no-frame-rate", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound"]
PAIRS = ["steam", "water-near", "garden-wind", "cloud-sea"]

# It plays the game's log in the order the game writes it, so a wait in the wrong order times out as
# it would, and writes what the walker would capture.
FAKE_WALKER = textwrap.dedent(
    r"""
    import json
    import os
    from pathlib import Path
    import re
    import sys
    import time

    from PIL import Image

    argv = sys.argv[1:]
    split = argv.index("--")
    walker, game = argv[:split], argv[split + 1:]
    value = lambda flag: walker[walker.index(flag) + 1]
    tag, tree, steps = value("-t"), Path(value("-c")), value("-i").split()
    run = tag.removeprefix("taa-").split(".")[0]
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
            "city_entries": sorted(entry.name for entry in city.iterdir()),
            "gardens_found": (city / "gardens/garden-layout.json").is_file(),
        }), file=calls)

    faulty, _, fault = os.environ.get("FAKE_FAULT", ":").partition(":")
    fault = fault if faulty == run else ""
    taa = stored["game.gfx_aa"] == "taa"
    drawn = os.environ.get("FAKE_DRAWN") or ("Taa" if taa else "Smaa")
    passes = os.environ.get("FAKE_TAA_PASS", "as-asked")
    scale = stored.get("game.gfx_scale", "1")

    log = ["Agent playtest quit shortcut: F12",
           f"Display settings: file={settings} mode=windowed size=2560x1440 window=2560x1440"]
    if scale != "1" and fault != "no-scale-line":
        picture = f"{int(2560 * float(scale))}x{int(1440 * float(scale))}"
        log.append(f"Render scale: {scale}x, picture {picture}, window 2560x1440")
    log.append("Home weather: first frame drawn quality=High clock=1.00s")
    if fault != "no-steam":
        log.append("Home steam: on quality=High vents=4 clock=1.00s")
    log += ["Home: new city ready", "Home shown after 9000 ms"]

    BY_KEY = {
        "key:F3:0.2": ["Home view: Rock City at tick 1800 hash 43696610d6c33818",
                       f"Rock City antialiasing: {drawn}"]
        + (["Rock City TAA pass drawn"] if passes == "always" or (passes == "as-asked" and taa)
           else []),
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

    for name in names:
        if name != os.environ.get("FAKE_LOST_PICTURE"):
            picture_of(name).save(out / f"{tag}-{name}.png")

    if "-f" in walker:
        card = out / "card.csv"
        deadline = time.monotonic() + 30
        while not (card.exists() and card.read_text().count("\n") >= 5):
            if time.monotonic() > deadline:
                sys.exit("the walk does not record the graphics card")
            time.sleep(0.02)
        # The game ends now, after 100 s; the owner scene ran from its 40th to its 80th second.
        end = time.time()
        for name, elapsed in (("owner-start", 40), ("owner-end", 80)):
            shot = out / f"{tag}-{name}.png"
            if shot.exists():
                os.utime(shot, (end - 100 + elapsed, end - 100 + elapsed))
        inside = {"smaa-1x": [2, 4, 3], "taa-1x": [9, 30, 6], "taa-15x": [12, 14, 13]}[run]
        if fault == "no-gpu":
            inside = ["", "", ""]
        frames = [(10, 500), *zip((45, 50, 70), inside), (95, 500), (100, 500)]
        rows = "".join(f"{at},{elapsed},0,{gpu}\n" for at, (elapsed, gpu) in enumerate(frames))
        trace = out / "frames.csv"
        trace.write_text("frame_index,elapsed_s,tick,gpu_ms\n" + rows)
        os.utime(trace, (end, end))
    sys.exit(int(os.environ.get("FAKE_STATUS", "0")))
    """
)

# Another game before this one, the idle card, two samples of the owner scene and one after it. It
# runs on until it is stopped, and holds no pipe of the test.
FAKE_NVIDIA_SMI = r"""#!/bin/sh
echo $$ >> "$FAKE_CARD_PIDS"
scene=$(date -d '30 seconds ago' '+%Y/%m/%d %H:%M:%S.%3N')
later=$(date -d '5 seconds ago' '+%Y/%m/%d %H:%M:%S.%3N')
echo "2020/01/01 08:00:00.000, 2900, 11000"
echo "2020/01/01 08:00:01.000, 210, 800"
case "${FAKE_CARD:-}" in
    no-clock) slow='[N/A]' fast='[N/A]' ;;
    *) slow=2400 fast=2600 ;;
esac
echo "$scene, $slow, 5000"
echo "$scene, $fast, 4000"
echo "$later, 3000, 6000"
exec sleep 60 2>/dev/null
"""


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
            self.distance = min(max(self.distance * 0.9 ** (2 * int(values[0])), 40.0), 2400.0)
        elif kind == "drag":
            button, dx, dy = (int(value) for value in values[:3])
            if button == 2:
                # A share of the distance per pixel, whatever the window's size.
                self.pan_ground(-0.001 * dx, 0.001 * dy)
            else:
                self.yaw -= 0.004 * dx
                self.tilt = min(max(self.tilt + math.degrees(0.004 * dy), 12.0), 86.0)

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


class WalkTaaCase(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name).resolve()
        self.root = root
        self.tree = root / "tree"
        self.release = root / "release"
        self.calls = root / "calls.jsonl"
        self.write(self.tree / "target/playtest/aetherfall", "", executable=True)
        self.write(self.tree / "data/home/saves/board_day8.ron", "month")
        factory = root / "factory"
        self.write(factory / "integrations/roadside/walk/walk.sh",
                   f"#!{sys.executable}\n{FAKE_WALKER}", executable=True)
        self.write(root / "bin/nvidia-smi", FAKE_NVIDIA_SMI, executable=True)
        self.write(self.release / "city/parts.json", "{}")
        self.write(self.release / "gardens/garden-layout.json", "{}")
        (root / "job").mkdir()
        self.env = dict(
            os.environ,
            PWQ_TREE=str(self.tree),
            PWQ_OUT=str(root / "job"),
            PWQ_GPU_TARGET="90",
            DF_FACTORY=str(factory),
            AETHERFALL_CITY_WALK_DIR=str(self.release / "city"),
            AETHERFALL_CITY_WALK_LAYOUT_DIR=str(self.release / "city"),
            FAKE_CALLS=str(self.calls),
            FAKE_CARD_PIDS=str(root / "card-pids"),
            PATH=f"{root / 'bin'}:{os.environ['PATH']}",
        )

    def write(self, path, text, executable=False):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        if executable:
            path.chmod(0o755)

    def walk(self, **changes):
        return subprocess.run(
            ["bash", str(WALK)],
            cwd=self.tree,
            env={**self.env, **changes},
            capture_output=True,
            text=True,
            timeout=60,
        )

    def runs(self):
        if not self.calls.exists():
            return []
        return [json.loads(line) for line in self.calls.read_text().splitlines()]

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
        self.assertEqual([run["run"] for run in runs], RUNS)
        for run, (choice, scale) in zip(runs, (("smaa", "1"), ("taa", "1"), ("taa", "1.5"))):
            self.assertEqual(
                run["settings"],
                [
                    "display.mode = windowed",
                    "display.size = 2560x1440",
                    "display.vsync = off",
                    f"game.gfx_aa = {choice}",
                    f"game.gfx_scale = {scale}",
                    "game.clouds = high",
                    "game.gardens = high",
                    "game.steam = high",
                ],
            )
            walker = run["walker"]
            self.assertEqual(walker[walker.index("-S") + 1], "2560x1440")
            self.assertEqual(walker[walker.index("-r") + 1], "Home shown after")
            self.assertLessEqual({"-V", "-f"}, set(walker))
            self.assertEqual(run["game"][:-1], [*MOVING, "--home", "--continue", "--home-save"])

    def test_every_run_loads_its_own_copy_of_the_save(self):
        self.good_walk()

        runs = self.runs()
        self.assertEqual({run["saved_month"] for run in runs}, {"month"})
        self.assertEqual(len({run["save"] for run in runs}), 3)
        for run in runs:
            self.assertTrue(run["save"].startswith(run["out"] + "/"), run["save"])

    def test_the_runs_take_the_same_input_after_the_scale_wait(self):
        self.good_walk()

        smaa, taa, scaled = (run["steps"] for run in self.runs())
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

        self.assertTrue(0.1 <= abs(orbit.yaw - front.yaw) <= 0.6, orbit.yaw)
        self.assertAlmostEqual(orbit.distance, front.distance)
        self.assertLess(stair.distance, 80)
        self.assertTrue(45 <= stair.tilt <= 60, stair.tilt)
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
        self.assertTrue(20 <= rig.tilt <= 35, rig.tilt)

    # The canal and the planting are where the installed release 2c4e6706 has them.
    def test_the_water_still_looks_at_the_canal(self):
        self.assert_focus_within("water-near-1", east=(135, 248), south=(52, 326))

    def test_the_garden_still_looks_at_the_planted_block(self):
        self.assert_focus_within("garden-wind-1", east=(-74, -62), south=(89, 121))
        self.assertLess(rig_at(self.runs()[0]["steps"], "garden-wind-1").distance, 70)

    def test_the_cloud_sea_still_is_taken_from_the_far_limit(self):
        self.assertEqual(rig_at(self.steps_of_a_walk(), "cloud-sea-1").distance, 2400.0)


class TheFiguresTest(WalkTaaCase):
    def test_each_run_prints_the_median_gpu_time_of_the_owners_scene_alone(self):
        result = self.good_walk()

        for run, median in zip(RUNS, ("3.00", "9.00", "13.00")):
            self.assertIn(f"walk-taa: {run}: median gpu_ms {median} over 3 frames of the owner's scene",
                          result.stdout)

    def test_each_run_prints_the_cards_clock_and_peak_memory(self):
        result = self.good_walk()

        for run in RUNS:
            self.assertIn(f"walk-taa: {run}: graphics clock 2400 to 2600 MHz, median 2500, "
                          "over 2 samples of the owner's scene", result.stdout)
            self.assertIn(f"walk-taa: {run}: memory of the whole card at most 6000 MiB, "
                          "800 before the game", result.stdout)

    def test_a_scene_without_a_clock_sample_fails(self):
        self.assert_fails(self.walk(FAKE_CARD="no-clock"), "no graphics clock in the owner's scene")

    def test_a_scene_without_graphics_times_fails(self):
        self.assert_fails(self.walk(FAKE_FAULT="taa-1x:no-gpu"), "no gpu_ms in the owner's scene")

    def test_no_card_log_outlives_the_walk(self):
        for changes in ({}, {"FAKE_STATUS": "1"}, {"FAKE_FAULT": "smaa-1x:no-gpu"}):
            with self.subTest(changes=changes):
                self.walk(**changes)
                for pid in (self.root / "card-pids").read_text().split():
                    self.assertFalse(Path("/proc", pid).exists(), pid)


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
        result = self.walk(FAKE_LOG_LINE="Rock City antialiasing: Taa")

        self.assert_fails(result, "also drew with another antialiasing")

    def test_a_scaled_run_without_its_size_line_fails(self):
        self.assert_fails(self.walk(FAKE_FAULT="taa-15x:no-scale-line"), "the walker failed")

    def test_a_run_at_1x_that_scales_the_picture_fails(self):
        line = "Render scale: 2x, picture 5120x2880, window 2560x1440"

        self.assert_fails(self.walk(FAKE_LOG_LINE=line), "not the render scale of this run")

    def test_steam_that_was_never_drawn_fails(self):
        self.assert_fails(self.walk(FAKE_FAULT="smaa-1x:no-steam"), "the steam was not drawn")

    def test_a_lost_picture_fails(self):
        self.assert_fails(self.walk(FAKE_LOST_PICTURE="water-near-2"),
                          "missing picture water-near-2")

    def test_a_refusal_in_the_log_fails(self):
        for line in ("WARN Home: gardens unavailable reason=missing: no layout",
                     "wgpu validation error: a bad binding"):
            with self.subTest(line=line):
                self.assert_fails(self.walk(FAKE_LOG_LINE=line), "a refusal, an error or a panic")


class TheFilesTest(WalkTaaCase):
    def assert_the_links_are_gone(self):
        for run in self.runs():
            self.assertFalse(Path(run["city"]).exists(), run["city"])
        self.assertTrue((self.release / "city/parts.json").is_file())
        self.assertTrue((self.release / "gardens/garden-layout.json").is_file())

    def test_the_game_finds_the_gardens_that_lie_beside_the_city(self):
        self.good_walk()

        for run in self.runs():
            self.assertTrue(run["gardens_found"])
            self.assertEqual(run["city_entries"], ["gardens", "parts.json"])
        self.assert_the_links_are_gone()

    def test_gardens_inside_the_city_are_used_as_they_are(self):
        (self.release / "gardens").rename(self.release / "city/gardens")

        self.good_walk()

        self.assertEqual(self.runs()[0]["city_entries"], ["gardens", "parts.json"])

    def test_a_failed_walker_fails_and_leaves_no_links(self):
        self.assert_fails(self.walk(FAKE_STATUS="1"), "the walker failed")
        self.assertEqual(len(self.runs()), 1)
        self.assert_the_links_are_gone()

    def test_nothing_starts_outside_grouped_verify(self):
        self.assert_fails(self.walk(PWQ_GPU_TARGET=""), "expected grouped DF verify")
        self.assertEqual(self.runs(), [])


if __name__ == "__main__":
    unittest.main()

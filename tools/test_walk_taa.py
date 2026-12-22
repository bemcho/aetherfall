"""Runs tools/walk_taa.sh against a fake walker: no game, no display."""

import json
import math
import os
from pathlib import Path
import subprocess
import tempfile
import textwrap
import unittest

WALK = Path(__file__).resolve().with_name("walk_taa.sh")

FAKE_WALKER = textwrap.dedent(
    """\
    #!/usr/bin/env python3
    import json
    import os
    from pathlib import Path
    import sys

    from PIL import Image

    argv = sys.argv[1:]
    value = lambda flag: argv[argv.index(flag) + 1]
    tag, tree, steps = value("-t"), Path(value("-c")), value("-i")
    out = tree / "target/playtest" / f"walk-{tag}"
    settings = out / "data/aetherfall/settings.txt"
    text = settings.read_text()
    city = Path(os.environ["AETHERFALL_CITY_DIR"])
    with open(os.environ["FAKE_CALLS"], "a") as calls:
        print(json.dumps({
            "argv": argv,
            "steps": steps.split(),
            "out": str(out),
            "settings": text.splitlines(),
            "city": str(city),
            "city_entries": sorted(entry.name for entry in city.iterdir()),
            "gardens_found": (city / "gardens/garden-layout.json").is_file(),
        }), file=calls)

    taa = "game.gfx_aa = taa" in text
    drawn = os.environ.get("FAKE_DRAWN") or ("Taa" if taa else "Smaa")
    passes = os.environ.get("FAKE_TAA_PASS", "as-asked")
    pass_ran = passes == "always" or (passes == "as-asked" and taa)
    log = [
        f"Display settings: file={settings} mode=windowed size=2560x1440 window=2560x1440",
        f"Rock City antialiasing: {drawn}",
        "Rock City TAA pass drawn" if pass_ran else "",
        "Home weather: first frame drawn quality=High clock=1.00s",
        os.environ.get("FAKE_LOG_LINE", ""),
    ]
    (out / "game.log").write_text("\\n".join(log) + "\\n")
    (out / f"{tag}.mp4").write_bytes(b"video")
    # The second still of a pair differs everywhere, unless FAKE_CHANGES names its run and scene:
    # then only the given pixel differs, or none.
    changes = json.loads(os.environ.get("FAKE_CHANGES", "{}"))
    run = "taa" if taa else "smaa"

    def picture(name):
        scene, _, number = name.rpartition("-")
        image = Image.new("RGB", (64, 36))
        if number == "2":
            key = f"{run} {scene}"
            if key not in changes:
                image.paste((255, 255, 255), (0, 0, *image.size))
            elif changes[key]:
                image.putpixel(tuple(changes[key]), (255, 255, 255))
        return image

    for step in steps.split():
        name = step.removeprefix("shot:")
        if name != step and name != os.environ.get("FAKE_LOST_PICTURE"):
            picture(name).save(out / f"{tag}-{name}.png")
    times = ["9.0", "30.0", "6.0"] if taa else ["2.0", "", "4.0", "3.0"]
    rows = "".join(f"{frame},{time}\\n" for frame, time in enumerate(times))
    (out / "frames.csv").write_text("frame,gpu_ms\\n" + rows)
    sys.exit(int(os.environ.get("FAKE_STATUS", "0")))
    """
)


class Rig:
    """The Table camera as the walk's steps move it: gt_camera's pan, zoom and orbit rules, from
    Rock City's opening view."""

    BOUNDS = ((-600.0, 600.0), (-400.0, 400.0))

    def __init__(self):
        self.east, self.south = 0.0, 200.0
        self.yaw, self.distance = 0.0, 970.0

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


class TaaWalkTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name).resolve()
        self.tree = root / "tree"
        self.release = root / "release"
        self.calls = root / "calls.jsonl"
        self.write(self.tree / "target/playtest/aetherfall", "", executable=True)
        factory = root / "factory"
        self.write(factory / "integrations/roadside/walk/walk.sh", FAKE_WALKER, executable=True)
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

    def assert_fails(self, result, reason):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(reason, result.stderr)

    def assert_the_links_are_gone(self):
        for run in self.runs():
            self.assertFalse(Path(run["city"]).exists(), run["city"])
        self.assertTrue((self.release / "city/parts.json").is_file())
        self.assertTrue((self.release / "gardens/garden-layout.json").is_file())

    def test_smaa_then_taa_take_the_same_input_in_moving_rock_city(self):
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        smaa, taa = self.runs()
        self.assertEqual(smaa["steps"], taa["steps"])
        for run, choice in ((smaa, "smaa"), (taa, "taa")):
            self.assertEqual(
                run["settings"],
                [
                    "display.mode = windowed",
                    "display.size = 2560x1440",
                    f"game.gfx_aa = {choice}",
                    "game.clouds = high",
                    "game.gardens = high",
                ],
            )
            argv = run["argv"]
            self.assertEqual(argv[argv.index("-S") + 1], "2560x1440")
            self.assertIn("-V", argv)
            self.assertIn("-f", argv)
            flags = argv[argv.index("--") + 1 :]
            self.assertEqual(
                flags,
                [
                    "--no-frame-rate",
                    "--no-edge-pan",
                    "--short-splash",
                    "--no-sky-flashes",
                    "--no-sound",
                    "--rock-city",
                ],
            )

    def test_every_scene_has_its_stills(self):
        self.assertEqual(self.walk().returncode, 0)
        pictures = {step.removeprefix("shot:") for step in self.runs()[0]["steps"] if step.startswith("shot:")}
        for scene in ("cloud-sea", "weather-clouds", "water", "garden-wind", "move-near", "move-far"):
            self.assertTrue(any(name.startswith(scene + "-") for name in pictures), scene)

    def steps_of_a_walk(self):
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        return self.runs()[0]["steps"]

    def walk_with_changes(self, changes):
        return self.walk(FAKE_CHANGES=json.dumps(changes))

    def test_a_held_key_moves_nothing_that_is_pictured_later(self):
        steps = self.steps_of_a_walk()
        first_held = next(at for at, step in enumerate(steps) if step.startswith("down:"))
        self.assertEqual(
            [step for step in steps[first_held:] if step.startswith("shot:")],
            ["shot:move-far-moving", "shot:move-near-moving"],
        )

    def assert_focus_within(self, shot, east, south):
        rig = rig_at(self.steps_of_a_walk(), shot)
        self.assertTrue(east[0] <= rig.east <= east[1], f"{shot}: {rig.east:.1f} m east")
        self.assertTrue(south[0] <= rig.south <= south[1], f"{shot}: {rig.south:.1f} m south")

    # The canal and the planting are where the installed release 2c4e6706 has them.
    def test_the_water_stops_look_at_the_canal(self):
        for shot in ("water-1", "water-near-1"):
            self.assert_focus_within(shot, east=(135, 248), south=(52, 326))

    def test_the_garden_stop_looks_at_the_planted_block(self):
        self.assert_focus_within("garden-wind-1", east=(-72, -62), south=(89, 121))

    def test_the_near_move_starts_where_its_setup_drags_aim(self):
        self.assert_focus_within("move-near-start", east=(-71, -67), south=(166, 170))

    def test_the_far_key_pan_ends_at_the_edge_however_long_the_picture_takes(self):
        steps = self.steps_of_a_walk()
        held = steps[steps.index("down:Left") : steps.index("up:Left")]
        seconds = sum(float(step.removeprefix("sleep:")) for step in held if step.startswith("sleep:"))
        rig = Rig()
        for step in steps[: steps.index("down:Left")]:
            rig.play(step)

        def left_for(duration):
            panned = Rig()
            panned.__dict__.update(rig.__dict__)
            panned.pan_ground(-duration, 0.0)
            return panned.east, panned.south

        self.assertEqual(left_for(seconds), left_for(seconds + 60))

    def test_each_compared_pair_prints_the_share_of_its_part_that_changed(self):
        result = self.walk_with_changes({"smaa water": [32, 18], "smaa cloud-sea": [2, 18]})
        self.assertEqual(result.returncode, 0, result.stderr)
        # The 64x36 picture's middle has 576 pixels, its two sides 1,152 together.
        for line in (
            "walk-taa: cloud-sea changed 1 of 1152 pixels (0.087%) at its sides",
            "walk-taa: weather-clouds changed 1152 of 1152 pixels (100.000%) at its sides",
            "walk-taa: water changed 1 of 576 pixels (0.174%) in its middle",
            "walk-taa: water-near changed 576 of 576 pixels (100.000%) in its middle",
            "walk-taa: garden-wind changed 576 of 576 pixels (100.000%) in its middle",
        ):
            self.assertIn(line, result.stdout)
        self.assertEqual(result.stdout.count(" changed "), 5)

    def test_a_still_pair_still_prints_every_share(self):
        result = self.walk_with_changes({"smaa cloud-sea": None, "smaa water": None})
        self.assert_fails(result, "cloud-sea, water did not move")
        self.assertEqual(result.stdout.count(" changed "), 5)

    def test_a_scene_standing_still_under_smaa_fails(self):
        steps = self.steps_of_a_walk()
        scenes = [step[len("shot:") : -len("-2")] for step in steps if step.endswith("-2")]
        self.assertEqual(
            scenes,
            ["cloud-sea", "weather-clouds", "water", "water-near", "garden-wind"],
        )
        for scene in scenes:
            result = self.walk_with_changes({f"smaa {scene}": None})
            self.assert_fails(result, f"{scene} did not move")

    def test_motion_beside_the_subject_does_not_vouch_for_it(self):
        middle, side = [32, 18], [2, 18]
        for scene, elsewhere in (("water", side), ("garden-wind", side), ("cloud-sea", middle)):
            result = self.walk_with_changes({f"smaa {scene}": elsewhere})
            self.assert_fails(result, f"{scene} did not move")

    def test_one_changed_pixel_of_the_subject_is_motion(self):
        changes = {
            "smaa water": [32, 18],
            "smaa cloud-sea": [2, 18],
            "smaa weather-clouds": [61, 18],
        }
        result = self.walk_with_changes(changes)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_the_taa_stills_are_not_compared(self):
        result = self.walk_with_changes({"taa water": None})
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_taa_that_was_asked_for_but_never_drew_fails(self):
        self.assert_fails(self.walk(FAKE_TAA_PASS="never"), "TAA never drew")
        self.assertEqual(len(self.runs()), 2)

    def test_taa_drawing_in_the_smaa_run_fails(self):
        self.assert_fails(self.walk(FAKE_TAA_PASS="always"), "TAA drew in the SMAA run")
        self.assertEqual(len(self.runs()), 1)

    def test_both_medians_are_printed_and_neither_is_judged(self):
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("walk-taa: median gpu_ms smaa 3.00 over 3 frames", result.stdout)
        self.assertIn("walk-taa: median gpu_ms taa 9.00 over 3 frames", result.stdout)

    def test_the_game_finds_the_gardens_that_lie_beside_the_city(self):
        self.assertEqual(self.walk().returncode, 0)
        for run in self.runs():
            self.assertTrue(run["gardens_found"])
            self.assertEqual(run["city_entries"], ["gardens", "parts.json"])
        self.assert_the_links_are_gone()

    def test_gardens_inside_the_city_are_used_as_they_are(self):
        (self.release / "gardens").rename(self.release / "city/gardens")
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.runs()[0]["city_entries"], ["gardens", "parts.json"])

    def test_a_setting_that_did_not_arrive_fails(self):
        self.assert_fails(self.walk(FAKE_DRAWN="Smaa"), "did not draw with Taa")

    def test_a_second_antialiasing_in_one_run_fails(self):
        line = "Rock City antialiasing: Taa"
        self.assert_fails(self.walk(FAKE_LOG_LINE=line), "also drew with another antialiasing")

    def test_a_lost_picture_fails(self):
        self.assert_fails(self.walk(FAKE_LOST_PICTURE="water-2"), "missing picture water-2")

    def test_a_refusal_in_the_log_fails(self):
        line = "WARN Home: gardens unavailable reason=missing: no layout"
        self.assert_fails(self.walk(FAKE_LOG_LINE=line), "a refusal, an error or a panic")

    def test_a_failed_walker_fails_and_leaves_no_links(self):
        self.assert_fails(self.walk(FAKE_STATUS="1"), "the walker failed")
        self.assertEqual(len(self.runs()), 1)
        self.assert_the_links_are_gone()

    def test_nothing_starts_outside_grouped_verify(self):
        self.assert_fails(self.walk(PWQ_GPU_TARGET=""), "expected grouped DF verify")
        self.assertEqual(self.runs(), [])


if __name__ == "__main__":
    unittest.main()

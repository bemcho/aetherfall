"""Tests for tools/walk_home_gardens.sh with a fake walker that draws what a game would show.

Run: python3 -B tools/test_walk_home_gardens.py"""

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
from test_check_garden_layout import City, Release  # noqa: E402

WALK = TOOLS / "walk_home_gardens.sh"

# The fake reads what the walk set up (the city folder, the gardens beside it, the stored setting
# and the keys pressed) and draws each shot the steps ask for. Old plants, new plants and the
# ground are blocks of colour.
FAKE_WALKER = r'''#!/usr/bin/env python3
import json
import os
from pathlib import Path
import re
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
with (tree / "calls").open("a") as calls:
    print(run, value("-S"), "reduced" if reduced else "moving", file=calls)
if fault == f"walker-{run}":
    sys.exit(7)

settings = out / "data/aetherfall/settings.txt"
stored = dict(line.split(" = ") for line in settings.read_text().splitlines())
quality = stored.get("game.gardens", "off")
if "shot:settings" in steps:
    assert quality == "off", "the walk must turn Gardens on through Settings, not seed it"
    presses = steps.count("key:Right:0.1")
    assert steps.count("key:Up:0.1") == 3 and steps.count("key:Return:0.1") == 1
    quality = ["off", "low", "high"][presses]
    if fault != "keys-miss":
        with settings.open("a") as file:
            file.write(f"game.gardens = {quality}\n")

gardens = Path(os.environ["AETHERFALL_CITY_DIR"]).parent / "gardens"
assert Path(os.environ["AETHERFALL_CITY_LAYOUT_DIR"]) == Path(os.environ["EXPECTED_CITY"])
lines = ["Home: new city ready"]
scene = "old"
if quality != "off" and not gardens.is_dir():
    lines.append("Home: gardens unavailable reason=missing: no folder")
    if fault == "absent-differs":
        scene = "ground"
elif quality != "off":
    layout = json.loads((gardens / "garden-layout.json").read_bytes())
    sunk = all(max(scale) < 0.001 for plant in layout["plants"] for scale in plant["scale"].values())
    scene = "ground" if sunk else "new"
    if fault in ("invisible-plants", f"invisible-{quality}") and not sunk:
        scene = "ground"
    if fault == "no-swap":
        scene = "old"
    plants = len(layout["plants"]) + (fault == "wrong-counts")
    if fault != "no-fit-line":
        lines.append(f"Home gardens: fitted plants={plants} replaced=1 omitted=1 "
                     "mesh_bytes=10 texture_bytes=20")
elif fault == "off-touched":
    lines.append("Home gardens: fitted plants=2 replaced=1 omitted=1 mesh_bytes=1 texture_bytes=1")
if fault == f"error-{run}":
    lines.append("x  ERROR bevy: broken")
(out / "game.log").write_text("".join(f"INFO aetherfall: {line}\n" for line in lines))

COLOURS = {"ground": None, "old": (200, 40, 40), "new": (40, 200, 40)}
for step in steps:
    if not step.startswith("shot:"):
        continue
    shot = step.removeprefix("shot:")
    image = Image.new("RGB", (1280, 720), (90, 90, 90))
    draw = ImageDraw.Draw(image)
    drawn = COLOURS[scene]
    shift = 0
    if shot == "move-b" and not reduced and scene == "new" and fault != "no-wind":
        shift = 40
    if drawn:
        draw.rectangle((100 + shift, 100, 500 + shift, 500), fill=drawn)
    if shot == "grove-still" and fault == "still-moves":
        draw.rectangle((700, 100, 900, 300), fill=(255, 255, 255))
    if run == "off-line" and fault == "off-differs":
        draw.rectangle((700, 100, 900, 300), fill=(255, 255, 255))
    image.save(out / f"{tag}-{shot}.png")

gpu = 4.0 + (3.0 if fault == "gpu-over" and scene == "new" else 1.0 if scene == "new" else 0.0)
rows = "".join(f"{index},{index / 2},1800,,,{gpu}\n" for index in range(40))
(out / "frames.csv").write_text("frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms\n" + rows)
'''


class WalkHomeGardens(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name).resolve()
        installed = root / "installed"
        installed.mkdir()
        release = Release(installed)
        self.city = City(installed, release).folder
        self.gardens = release.folder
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

    def walk(self, fault="", slots="1"):
        environment = os.environ | {
            "PWQ_TREE": str(self.tree),
            "PWQ_WALK_SLOTS": slots,
            "DF_FACTORY": str(self.factory),
            "AETHERFALL_CITY_WALK_DIR": str(self.city),
            "AETHERFALL_CITY_WALK_LAYOUT_DIR": str(self.city),
            "EXPECTED_CITY": str(self.city),
            "FAULT": fault,
        }
        return subprocess.run(["bash", str(WALK)], env=environment, capture_output=True,
                              text=True, check=False)

    def runs(self):
        return (self.tree / "calls").read_text().splitlines()

    def assert_fails(self, fault, message):
        run = self.walk(fault)
        self.assertNotEqual(run.returncode, 0, f"{fault} passed:\n{run.stdout}")
        self.assertIn(message, run.stderr, fault)

    def release_snapshot(self):
        return sorted((path.relative_to(self.installed).as_posix(), path.read_bytes())
                      for path in self.installed.rglob("*") if path.is_file())

    def test_a_working_game_passes_and_the_release_is_only_read(self):
        before = self.release_snapshot()
        run = self.walk()
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("Home gardens: fitted plants=2 replaced=1 omitted=1", run.stdout)
        self.assertIn("Off 4.00 ms, High 5.00 ms", run.stdout)
        self.assertEqual(self.release_snapshot(), before)
        self.assertFalse((self.tree / "target/playtest/walk-home-gardens-releases").exists())
        self.assertEqual(self.runs(), [
            f"{name} 1280x720 {motion}" for name, motion in (
                ("off", "reduced"), ("off-line", "reduced"), ("low", "reduced"),
                ("high", "reduced"), ("bare", "reduced"), ("absent", "reduced"),
                ("off-motion", "moving"), ("high-motion", "moving"),
                ("gpu-off", "reduced"), ("gpu-high", "reduced"))
        ])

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
            ("still-moves", "something moves under Reduce Motion"),
            ("no-wind", "the plants do not sway with Clouds Off"),
            ("gpu-over", "High costs 3.00 ms over Off"),
            ("error-high", "an error or a panic"),
            ("walker-bare", "Dark Factory walk bare failed"),
        ):
            with self.subTest(fault=fault):
                self.assert_fails(fault, message)

    def test_the_gpu_is_left_alone_when_other_walks_share_it(self):
        run = self.walk("gpu-over", slots="3")
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("GPU not measured, walk slots are 3, not 1", run.stdout)
        self.assertNotIn("gpu-off 1280x720 reduced", self.runs())

    def test_a_release_that_does_not_fit_the_city_stops_before_any_game_runs(self):
        shutil.copy(self.gardens / "flowering.json", self.gardens / "notes.json")
        run = self.walk()
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("does not fit the city", run.stderr)
        self.assertFalse((self.tree / "calls").exists())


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


if __name__ == "__main__":
    unittest.main()

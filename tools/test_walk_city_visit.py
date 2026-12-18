"""Offline tests of the new Rock City walk's DF adapter contract."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
CITY_SHOTS = (
    "city-opening", "city-opening-names-off", "city-opening-dawn", "city-opening-night",
    "city-opening-original-again", "city-222m", "city-222m-dawn", "city-222m-night",
    "city-222m-original-again", "city-40m", "city-40m-dawn", "city-2400m",
    "city-2400m-districts-off", "city-orbit", "city-orbit-dawn",
)
PREVIEW_SHOTS = (
    "city-preview", "city-preview-222m", "city-preview-40m", "city-preview-2400m",
    "city-preview-orbit",
)
MISSING_SHOTS = ("old-city",)
SHOWN = "New Rock City shown: 190 parts"

FAKE_WALK = r"""
import json
import os
from pathlib import Path
import re
import sys

from PIL import Image

args = sys.argv[1:]
assert args[0] == "-t"
tag = args[1]
tree = Path.cwd()
assert args[2:6] == ["-c", str(tree), "-b", "target/playtest/aetherfall"], args
assert args[6:14] == ["-S", "1280x720", "-T", "600", "-F", "0", "-r", "Home shown after"], args
assert args[14] == "-i"
is_preview = tag.startswith("city-preview")
still = ["--", "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash",
         "--no-sky-flashes", "--no-sound"]
assert args[16:] == still + ([] if is_preview else ["--rock-city"]), args
assert not ({"DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XDG_DATA_HOME", "XDG_CONFIG_HOME"}
            & os.environ.keys())
assert os.environ["ROADSIDE_WALK_OUT"] == ""
out = tree / "target/playtest" / f"walk-{tag}"
start = (out / ".capture-start").stat().st_mtime_ns
mode = os.environ["FAKE_WALK_MODE"]
steps = args[15].split()
with_city = tag.startswith("city-visit") or is_preview
receipt = {
    "tag": tag,
    "steps": steps,
    "city_dir": os.environ.get("AETHERFALL_CITY_DIR"),
}
(out / "fake-adapter.json").write_text(json.dumps(receipt))

log = out / "game.log"
lines = []


def newer(path, index):
    timestamp = start + index * 1_000_000_000
    os.utime(path, ns=(timestamp, timestamp))


def emit(message, level="INFO"):
    lines.append(f"2026-12-18T08:00:00Z  {level} aetherfall::home: {message}")
    log.write_text("\n".join(lines) + "\n")
    newer(log, 1)


# A city picture is one flat colour per F4 light (Original, Dawn, Night), a different one each, so
# the pictures of two lights differ by far more than 5 on the mean. A light that did not take
# leaves the picture of the light before it.
LIGHT_FILL = {"original": (0, 0, 0), "dawn": (90, 40, 20), "night": (10, 20, 60)}
LIGHT_BEFORE = {"dawn": "original", "night": "dawn"}
STUCK_LIGHT_SHOT = {"dawn-stuck": "city-opening-dawn", "night-stuck": "city-222m-night"}


def light_fill(name):
    light = "dawn" if name.endswith("-dawn") else "night" if name.endswith("-night") else "original"
    if name == STUCK_LIGHT_SHOT.get(mode):
        light = LIGHT_BEFORE[light]
    if mode == "dawn-stays" and name.endswith("-original-again"):
        light = "dawn"
    return LIGHT_FILL[light]


# A picture of the original light taken again: a patch of this many levels over this share of the
# picture is a mean difference of level * share / 3 for a patch on one channel.
RESTORE_PATCH = {"restore-noise": (10, 1 / 4), "restore-drift": (20, 1 / 2)}


# A preview picture is one flat colour per view (about 17 on the mean difference between two
# views). A stuck wheel or drag leaves the view, and so the colour, of the picture before.
STUCK_PREVIEW_SHOT = {"wheel-dead": "city-preview-222m", "orbit-dead": "city-preview-orbit"}
view_number = 0


def view_colour(name):
    global view_number
    if name != STUCK_PREVIEW_SHOT.get(mode):
        view_number += 1
    return (50 * view_number % 256, 60, 90)


CHIP_FILL = (33, 42, 52)


def capture(name, index):
    path = out / f"{tag}-{name}.png"
    size = (1920, 1080) if mode == "wrong-size" and name.endswith("40m") else (1280, 720)
    fill = view_colour(name) if is_preview else light_fill(name)
    if mode == "sky-moved" and name == "city-2400m-districts-off":
        fill = (fill[0] + 60, fill[1], fill[2])
    with Image.new("RGB", size, fill) as frame:
        if name.endswith("-original-again") and mode in RESTORE_PATCH:
            level, share = RESTORE_PATCH[mode]
            frame.paste((level, 0, 0), (0, 0, int(size[0] * share * 2), size[1] // 2))
        if not (mode == "blank" and name.endswith("40m")):
            frame.putpixel((10, 10), (1 if mode == "duplicate" else index, 200, 30))
        # The district blocks: flat grey, 60,000 pixels, or the colour the fog gives them. F2 takes
        # them away.
        block = (120, 100, 90) if mode == "fogged-blocks" else (51, 51, 51)
        blocks_shown = {
            "city-2400m": mode != "no-blocks",
            "city-2400m-districts-off": mode == "districts-stay",
        }
        if blocks_shown.get(name):
            frame.paste(block, (100, 100, 400, 300))
        # The name chips: the theme's chip fill, 76x24 px each in a grid, thirteen of them, in every
        # picture of the opening view but the one with L pressed, which takes them away. "The
        # Roots", a district label that L leaves, and the things that are not name chips but have
        # the chip fill in the real pictures (the key hint, the lower edge of the news chip, the
        # rim of the old Library button) stand in all of the opening pictures.
        # F3's picture (city-preview) has no L-off twin: it holds the names and The Roots as well.
        if name.startswith("city-opening") or name == "city-preview":
            for box in ((61, 624, 143, 648), (17, 17, 315, 92), (504, 53, 774, 62), (448, 191, 510, 195)):
                frame.paste(CHIP_FILL, box)
            names_shown = {"no-names": 0, "twelve-names": 12, "one-slab": 0,
                           "fourteen-names": 14}.get(mode, 13)
            if name == "city-preview":
                names_shown = {"preview-no-names": 0, "preview-twelve-names": 12,
                               "preview-fourteen-names": 14}.get(mode, 13)
            if name == "city-opening-names-off":
                names_shown = 13 if mode == "names-stay" else 0
            for slot in range(names_shown):
                left, top = 20 + slot % 7 * 170, 100 + slot // 7 * 80
                frame.paste(CHIP_FILL, (left, top, left + 76, top + 24))
            # One slab of the fill, 500x200 px, in place of the names: its 100,000 pixels would pass
            # a count of pixels, and it is no chip.
            if mode == "one-slab" and name != "city-opening-names-off":
                frame.paste(CHIP_FILL, (500, 300, 1000, 500))
        frame.save(path)
    newer(path, index - 1 if mode == "stale" and name.endswith("40m") else index)


def home_shown(milliseconds):
    emit(f"Home shown after {milliseconds} ms")


emit("Home ready")
if with_city and mode == "not-shown":
    emit("New Rock City unavailable, the old city stays: the city file x.glb has a changed checksum")
    home_shown(3000)
elif is_preview:
    # Live Home's own cover lifts first. F3's cover lifts after the city is shown.
    home_shown(900)
    emit(SHOWN_LINE)
    if mode != "preview-uncovered":
        home_shown(4000)
elif with_city:
    if mode == "cover-lifted-early":
        home_shown(3000)
    emit(SHOWN_LINE)
    if mode == "shown-twice":
        emit(SHOWN_LINE)
    if mode != "cover-lifted-early":
        home_shown(3000)
else:
    if mode != "no-report":
        emit(f"New Rock City unavailable, the old city stays: the city folder {out}/data/aetherfall/city is missing")
    home_shown(3000)
if mode == "cover-expired":
    emit("Home loading cover expired after 10s: 4 frames, waiting for new city", level="WARN")
if mode == "render-error":
    emit("failed to compile shader")
if mode == "error-level":
    emit("something broke", level="ERROR")
shot_count = 0
for step in steps:
    if step.startswith("waitlog:"):
        pattern, timeout = step[len("waitlog:"):].rsplit(":", 1)
        assert float(timeout) > 0
        if not any(re.search(pattern, line) for line in lines):
            sys.exit(f"waitlog timed out waiting for {pattern}")
    elif step.startswith("shot:"):
        shot_count += 1
        capture(step[5:], shot_count)
"""


class NewRockCityWalkTest(unittest.TestCase):
    def setUp(self):
        area = tempfile.TemporaryDirectory()
        self.addCleanup(area.cleanup)
        root = Path(area.name)
        self.tree = root / "pinned checkout"
        self.base = self.tree / "target/playtest"
        self.base.mkdir(parents=True)
        binary = self.base / "aetherfall"
        binary.write_text("#!/bin/sh\nexit 99\n")
        binary.chmod(0o700)
        (self.tree / "tools").mkdir()
        walker = root / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(
            f"#!{sys.executable}\nSHOWN_LINE = {SHOWN!r}\n{FAKE_WALK}"
        )
        walker.chmod(0o700)
        job = root / "job"
        job.mkdir()
        self.city = root / "city"
        self.city.mkdir()
        self.env = os.environ | {
            "PWQ_GPU_TARGET": "90",
            "PWQ_TREE": str(self.tree),
            "PWQ_OUT": str(job),
            "DF_FACTORY": str(root / "factory"),
            "AETHERFALL_CITY_WALK_DIR": str(self.city),
            "AETHERFALL_CITY_DIR": "/owner/own/city",
            "ROADSIDE_WALK_OUT": str(root / "other-walk"),
            "DISPLAY": ":99",
            "WAYLAND_DISPLAY": "wayland-0",
            "WAYLAND_SOCKET": "7",
            "XDG_DATA_HOME": str(root / "owner-data"),
            "XDG_CONFIG_HOME": str(root / "owner-config"),
        }

    def run_walk(self, mode="normal", **overrides):
        return subprocess.run(
            ["sh", str(TOOLS / "walk_city_visit.sh")],
            cwd=self.tree,
            env=self.env | {"FAKE_WALK_MODE": mode} | overrides,
            capture_output=True,
            text=True,
            timeout=30,
        )

    def outputs(self, name):
        found = list(self.base.glob(f"walk-{name}.*"))
        self.assertEqual(len(found), 1, found)
        return found[0], found[0].name.removeprefix("walk-")

    def test_visits_the_city_whole_then_starts_again_without_it(self):
        run = self.run_walk()
        self.assertEqual(run.returncode, 0, run.stderr)
        city, tag = self.outputs("city-visit")
        self.assertEqual(
            {path.name for path in city.glob("*.png")},
            {f"{tag}-{shot}.png" for shot in CITY_SHOTS},
        )
        receipt = json.loads((city / "fake-adapter.json").read_text())
        self.assertEqual(receipt["city_dir"], str(self.city), "the walk names the folder itself")
        self.assertEqual(
            receipt["steps"],
            [
                r"waitlog:(?:^|:\s)New\sRock\sCity\sshown:\s190\sparts$:300",
                "at:640:360", "sleep:1", "shot:city-opening",
                "key:L:0.2", "sleep:1", "shot:city-opening-names-off",
                "key:L:0.2", "sleep:1",
                "key:F4:0.2", "sleep:1", "shot:city-opening-dawn",
                "key:F4:0.2", "sleep:1", "shot:city-opening-night",
                "key:F4:0.2", "sleep:1", "shot:city-opening-original-again",
                "scroll:7", "sleep:1", "shot:city-222m",
                "key:F4:0.2", "sleep:1", "shot:city-222m-dawn",
                "key:F4:0.2", "sleep:1", "shot:city-222m-night",
                "key:F4:0.2", "sleep:1", "shot:city-222m-original-again",
                "at:345:220", "drag:2:295:140:0.5", "at:640:360", "sleep:1",
                "scroll:9", "sleep:1", "shot:city-40m",
                "key:F4:0.2", "sleep:1", "shot:city-40m-dawn",
                "key:F4:0.2", "sleep:1",
                "key:F4:0.2", "sleep:1",
                "scroll:-36", "sleep:1", "at:640:360", "drag:2:-30:-14:0.5", "at:640:360",
                "sleep:1", "shot:city-2400m",
                "key:F2:0.2", "sleep:1", "shot:city-2400m-districts-off",
                "key:F2:0.2", "sleep:1",
                "drag:3:280:0:0.8", "sleep:1", "shot:city-orbit",
                "key:F4:0.2", "sleep:1", "shot:city-orbit-dawn",
            ],
        )

        missing, tag = self.outputs("city-missing")
        self.assertEqual(
            {path.name for path in missing.glob("*.png")},
            {f"{tag}-{shot}.png" for shot in MISSING_SHOTS},
        )
        receipt = json.loads((missing / "fake-adapter.json").read_text())
        self.assertIsNone(receipt["city_dir"], "the second start has no variable")

    def test_f3_from_live_home_shows_the_city_through_the_cover(self):
        run = self.run_walk()
        self.assertEqual(run.returncode, 0, run.stderr)
        preview, tag = self.outputs("city-preview")
        self.assertEqual(
            {path.name for path in preview.glob("*.png")},
            {f"{tag}-{shot}.png" for shot in PREVIEW_SHOTS},
        )
        receipt = json.loads((preview / "fake-adapter.json").read_text())
        self.assertEqual(receipt["city_dir"], str(self.city))
        self.assertEqual(
            receipt["steps"],
            [
                "key:F3:0.2",
                r"waitlog:(?:^|:\s)New\sRock\sCity\sshown:\s190\sparts$:300",
                "sleep:2", "shot:city-preview",
                "at:640:360", "scroll:7", "sleep:1", "shot:city-preview-222m",
                "scroll:9", "sleep:1", "shot:city-preview-40m",
                "scroll:-36", "sleep:1", "at:640:360", "sleep:1", "shot:city-preview-2400m",
                "drag:3:280:0:0.8", "sleep:1", "shot:city-preview-orbit",
            ],
        )

    def test_f3_view_must_change_with_the_wheel_and_the_right_drag(self):
        for mode, stuck in (
            ("wheel-dead", "city-preview-222m"),
            ("orbit-dead", "city-preview-orbit"),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("The view did not change from", run.stderr)
                self.assertRegex(run.stderr, rf" to .*-{stuck}\.png: mean difference")

    def test_f4_is_pressed_three_times_between_original_lights_and_once_for_dawn_alone(self):
        run = self.run_walk()
        self.assertEqual(run.returncode, 0, run.stderr)
        city, _ = self.outputs("city-visit")
        steps = json.loads((city / "fake-adapter.json").read_text())["steps"]
        # Between two Original pictures F4 is pressed a multiple of three times (Original, Dawn,
        # Night), so the walk's later pictures are taken under the light the first ones were.
        presses = 0
        for step in steps:
            if step == "key:F4:0.2":
                presses += 1
            elif step.startswith("shot:") and step.endswith(("-original-again", "40m", "2400m", "orbit")):
                self.assertEqual(presses % 3, 0, step)
            elif step in ("shot:city-40m-dawn", "shot:city-orbit-dawn"):
                self.assertEqual(presses % 3, 1, step)

    def test_fails_unless_each_f4_light_changed_the_picture(self):
        for mode, before, after in (
            ("dawn-stuck", "city-opening", "city-opening-dawn"),
            ("night-stuck", "city-222m-dawn", "city-222m-night"),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("F4 did not change the light from", run.stderr)
                self.assertRegex(
                    run.stderr, rf"-{before}\.png to .*-{after}\.png: mean difference"
                )

    def test_fails_when_the_cover_expired_or_lifted_before_the_city_was_shown(self):
        for mode, diagnostic in (
            ("cover-expired", "The loading cover expired"),
            ("cover-lifted-early", "The loading cover lifted before the new city was shown"),
            ("preview-uncovered", "The loading cover lifted before the new city was shown"),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)

    def test_fails_when_the_log_never_says_the_new_city_is_shown(self):
        run = self.run_walk("not-shown")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("waitlog timed out", run.stderr)
        self.assertIn("The new Rock City walker failed", run.stderr)

    def test_fails_when_the_city_is_shown_twice_or_the_missing_city_is_not_reported(self):
        for mode, diagnostic in (
            ("shown-twice", "was not shown whole once"),
            ("no-report", "waitlog timed out"),
        ):
            with self.subTest(mode=mode):
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)

    def test_rejects_bad_pictures_and_game_errors(self):
        for mode, diagnostic in (
            ("stale", "Stale or out-of-order evidence file"),
            ("wrong-size", "expected 1280x720 PNG, got 1920x1080"),
            ("blank", "Blank new Rock City screenshot"),
            ("duplicate", "Duplicate new Rock City screenshots"),
            ("render-error", "failed to compile shader"),
            ("error-level", "something broke"),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)

    def test_fails_unless_f2_took_the_district_blocks_away(self):
        for mode, diagnostic in (
            ("no-blocks", "F2 did not take the district blocks away"),
            ("districts-stay", "F2 did not take the district blocks away"),
            ("sky-moved", "F2 changed more than the district blocks"),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)

    def test_f2_check_does_not_depend_on_the_colour_of_the_blocks(self):
        # The sunset fog turns the blocks' flat grey (51) into another colour.
        run = self.run_walk("fogged-blocks")
        self.assertEqual(run.returncode, 0, run.stderr)

    def test_fails_unless_f4_gave_the_original_light_back(self):
        for mode, passes in (
            ("restore-noise", True),
            ("restore-drift", False),
            ("dawn-stays", False),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                if passes:
                    self.assertEqual(run.returncode, 0, run.stderr)
                else:
                    self.assertNotEqual(run.returncode, 0)
                    self.assertIn("F4 did not give the original light back from", run.stderr)
                    self.assertRegex(run.stderr, r"-city-(opening|222m)\.png to .*-original-again\.png")

    def test_fails_unless_exactly_the_thirteen_place_names_stand_and_l_took_them_away(self):
        diagnostic = "The place names are not exactly the 13 there should be"
        # The opening picture holds the names and the district label "The Roots" (14 chips), the
        # one with L pressed "The Roots" alone (1): the counts are chips in each, and what is
        # expected of each.
        for mode, counts in (
            ("no-names", r"1 chips in .*-city-opening\.png \(expected 14\), 1 in .*-city-opening-names-off\.png"),
            ("twelve-names", r"13 chips in .*-city-opening\.png \(expected 14\), 1 in .*-city-opening-names-off\.png"),
            ("fourteen-names", r"15 chips in .*-city-opening\.png \(expected 14\), 1 in .*-city-opening-names-off\.png"),
            ("names-stay", r"14 chips in .*-city-opening\.png \(expected 14\), 14 in .*-city-opening-names-off\.png"),
            ("one-slab", r"1 chips in .*-city-opening\.png \(expected 14\), 1 in .*-city-opening-names-off\.png"),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)
                self.assertRegex(run.stderr, counts)

    def test_f3_fails_unless_exactly_the_thirteen_place_names_and_the_district_label_stand(self):
        diagnostic = "F3 does not show exactly the 13 place names and the district label"
        for mode, count in (
            ("preview-no-names", 1),
            ("preview-twelve-names", 13),
            ("preview-fourteen-names", 15),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)
                self.assertRegex(
                    run.stderr, rf"{count} chips in .*-city-preview\.png, expected 14"
                )

    def test_refuses_to_run_without_the_city_or_outside_the_queue(self):
        run = self.run_walk(AETHERFALL_CITY_WALK_DIR=str(self.city / "not-there"))
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("The new Rock City is not at", run.stderr)
        run = self.run_walk(PWQ_GPU_TARGET="")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("Expected grouped DF verify", run.stderr)
        self.assertEqual(list(self.base.glob("walk-*")), [])


if __name__ == "__main__":
    unittest.main()

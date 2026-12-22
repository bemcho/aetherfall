"""Offline tests of the new Rock City walk's DF adapter contract."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
LABEL_SHOTS = ("labels-opening", "labels-topdown", "labels-low", "labels-222m", "labels-2400m")
LABEL_STEPS = [
    "at:640:360", "drag:3:-280:0:0.8", "at:640:360", "scroll:4", "sleep:1", "shot:labels-opening",
    *["at:900:420", "drag:3:0:280:0.3"] * 3, "sleep:1", "shot:labels-topdown",
    *["at:900:420", "drag:3:0:-280:0.3"] * 3, "sleep:1", "shot:labels-low",
    "at:900:420", "drag:3:0:200:0.3", "at:640:360", "scroll:7", "sleep:1", "shot:labels-222m",
    "scroll:-36", "sleep:1", "shot:labels-2400m",
]
CITY_SHOTS = (
    "city-opening", "city-opening-names-off", "city-opening-dawn", "city-opening-night",
    "city-opening-original-again", "city-222m", "city-222m-dawn", "city-222m-night",
    "city-222m-original-again", "city-40m", "city-40m-dawn", "city-5m", "city-2400m",
    "city-2400m-f2", "city-orbit", "city-orbit-dawn",
) + LABEL_SHOTS
PREVIEW_SHOTS = (
    "city-preview", "city-preview-names-off", "city-preview-222m", "city-preview-40m",
    "city-preview-2400m", "city-preview-orbit",
) + LABEL_SHOTS
SHOWN = "New Rock City shown: 191 parts"
MAP_LINE = r"Home\scamera\smap:\s(?:[0-9]+\striangles|not\smade|the\sroof\sboxes\sstay)"
SHOWN_OR_MAP = rf"waitlog:(?:(?:^|:\s)New\sRock\sCity\sshown:\s191\sparts$|{MAP_LINE}):300"
READY_OR_MAP = rf"waitlog:(?:(?:^|:\s)Home:\snew\scity\sready$|{MAP_LINE}):60"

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
is_preview = tag.startswith("city-preview")
missing = tag.startswith("city-missing")
refusal = "Home: city unavailable reason=missing"
ready = refusal if missing else "Home shown after"
assert args[6:15] == ["-S", "1280x720", "-T", "600", "-F", "0", "-r", ready, "-i"], args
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
art = Path(os.environ["AETHERFALL_CITY_DIR"])
layout = Path(os.environ["AETHERFALL_CITY_LAYOUT_DIR"])
if missing:
    assert art == out / "art" and layout == out / "layout"
    assert not art.exists() and not layout.exists()
else:
    assert art == tree / "city" and layout == tree / "layout"
receipt = {
    "tag": tag,
    "steps": steps,
    "city_dir": str(art),
    "layout_dir": str(layout),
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
# The 5 m view is nearer than the 40 m one, so its picture differs from it.
CLOSEST_FILL = (40, 40, 40)
STUCK_LIGHT_SHOT = {"dawn-stuck": "city-opening-dawn", "night-stuck": "city-222m-night"}


def light_fill(name):
    light = "dawn" if name.endswith("-dawn") else "night" if name.endswith("-night") else "original"
    if name == STUCK_LIGHT_SHOT.get(mode):
        light = LIGHT_BEFORE[light]
    if mode == "dawn-stays" and name.endswith("-original-again"):
        light = "dawn"
    if name == "city-5m" and mode != "wheel-stops-at-40m":
        return CLOSEST_FILL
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
    if name != "city-preview-names-off" and name != STUCK_PREVIEW_SHOT.get(mode):
        view_number += 1
    return (50 * view_number % 256, 60, 90)


CHIP_FILL = (33, 42, 52)


def draw_opening(frame, name):
    # Apply each fault to just one pair. The F3 view uses live Table labels.
    fault = mode.removeprefix("city-preview-" if is_preview else "city-opening-")
    hidden = name.endswith("-names-off")
    # The hint, news edge and Library rim share the chip fill but aren't chips.
    for box in ((17, 17, 315, 92), (504, 53, 774, 62), (448, 191, 510, 195)):
        frame.paste(CHIP_FILL, box)
    # Fanned: the bottom edges stand 8 px over the anchors (105, 651) and (640, 619). In F3 The
    # Roots keeps the spot live Home's Docket pushed it to, about 100 px right of its anchor.
    roots = (161, 640, 245, 664) if is_preview else (64, 620, 146, 644)
    stillworks = (585, 588, 695, 612)
    stray = (290, 600, 370, 624)
    if fault != "no-roots":
        frame.paste(CHIP_FILL, stray if fault == "replace-roots" and not hidden else roots)
    if fault != "no-stillworks":
        frame.paste(CHIP_FILL, stray if fault == "replace-stillworks" and hidden else stillworks)
    if fault == "extra-district":
        frame.paste(CHIP_FILL, stray)

    names_shown = {"no-names": 0, "twelve-names": 12, "one-slab": 0,
                   "fourteen-names": 14}.get(fault, 13)
    if hidden:
        names_shown = {"names-stay": 13, "one-stays": 1}.get(fault, 0)
    for slot in range(names_shown):
        left, top = 20 + slot % 7 * 170, 100 + slot // 7 * 80
        frame.paste(CHIP_FILL, (left, top, left + 76, top + 24))
    # A pixel count alone would accept this 100,000-pixel slab.
    if fault == "one-slab" and not hidden:
        frame.paste(CHIP_FILL, (500, 300, 1000, 500))


def capture(name, index):
    path = out / f"{tag}-{name}.png"
    size = (1920, 1080) if mode == "wrong-size" and name.endswith("40m") else (1280, 720)
    fill = view_colour(name) if is_preview else light_fill(name)
    if mode == "sky-moved" and name == "city-2400m-f2":
        fill = (fill[0] + 60, fill[1], fill[2])
    with Image.new("RGB", size, fill) as frame:
        if name.endswith("-original-again") and mode in RESTORE_PATCH:
            level, share = RESTORE_PATCH[mode]
            frame.paste((level, 0, 0), (0, 0, int(size[0] * share * 2), size[1] // 2))
        if not (mode == "blank" and name.endswith("40m")):
            frame.putpixel((10, 10), (1 if mode == "duplicate" else index, 200, 30))
        # The district blocks: flat grey, 60,000 pixels, or the colour the fog gives them. F2
        # switches them.
        block = (120, 100, 90) if mode == "fogged-blocks" else (51, 51, 51)
        blocks_shown = {
            "city-2400m": mode not in ("no-blocks", "hidden-first"),
            "city-2400m-f2": mode in ("districts-stay", "hidden-first"),
        }
        if blocks_shown.get(name):
            frame.paste(block, (100, 100, 400, 300))
        if name.startswith("city-opening") or name in ("city-preview", "city-preview-names-off"):
            draw_opening(frame, name)
        frame.save(path)
    newer(path, index - 1 if mode == "stale" and name.endswith("40m") else index)


lines.append("2026-12-18T08:00:00Z  WARN winit::x11::xdisplay: error setting XSETTINGS")
if mode != "no-f12-" + tag.split(".")[0]:
    emit("Agent playtest quit shortcut: F12")
else:
    emit("Agent playtest quit shortcut: Q")
rock = "Home view: Rock City at tick 0 hash 0123456789abcdef"
live = "Home view: live Home at tick 0 hash 0123456789abcdef"
stopped = "Home: city stopped steps=0 writes=0 renames=0"
loading = "New Rock City checked: 191 parts, loading"
height_map = "Home camera map: 936516 triangles, 800 x 900 cells, read and made in 2.00 s"
no_height_map = {
    "map-not-made": "Home camera map: not made, the eye is held as before: a part cannot be read",
    "map-roof-boxes": "Home camera map: the roof boxes stay, no standing part of the city is solid",
}
if missing:
    emit("Home news: no digest")
    if mode == "reversed":
        emit(stopped)
    if mode != "no-report":
        emit(refusal, level="WARN")
    emit("Rock City unavailable\n\nAETHERFALL_CITY_DIR\n"
         f"the city folder {art} is missing\n\nRestore the matching city files, layout and heights. "
         "Check AETHERFALL_CITY_DIR and AETHERFALL_CITY_LAYOUT_DIR, then restart.\n\nPress F12 to quit.",
         level="WARN")
elif mode == "not-shown":
    emit("Home: city unavailable reason=invalid", level="WARN")
    emit("Home shown after 3000 ms")
else:
    if mode != "no-start":
        emit(loading)
    if mode == "cover-lifted-early":
        emit("Home shown after 3000 ms")
    if mode == "map-first":
        emit(height_map)
    emit(SHOWN_LINE)
    if mode == "shown-twice":
        emit(SHOWN_LINE)
    emit(live if is_preview and mode != "wrong-live-view" else rock)
    emit("Home ready")
    if is_preview and mode == "early-ready":
        emit("Home: new city ready")
    if mode != "cover-lifted-early":
        emit("Home shown after 3000 ms")
    if is_preview and mode not in ("no-live-ready", "early-ready"):
        emit("Home: new city ready")
    if mode in no_height_map:
        emit(no_height_map[mode], level="WARN")
    elif mode not in ("map-first", "no-map"):
        emit(height_map)
    if mode == "fallback":
        emit("New Rock City unavailable, the old city stays: bad layout")
    if mode == "late-refusal":
        emit(refusal)
    if mode == "visit-restart":
        emit(loading)
if not any(ready in line for line in lines):
    sys.exit(f"missing ready marker {ready}")
if mode == "cover-expired":
    emit("Home loading cover expired after 10s: 4 frames, waiting for new city", level="WARN")
if mode == "render-error":
    emit("failed to compile shader")
if mode == "error-level":
    emit("something broke", level="ERROR")
if mode == "xsettings-error":
    emit("error setting XSETTINGS", level="ERROR")
shot_count = 0
offset = 0
for step in steps:
    if step == "key:F3:0.2":
        assert is_preview
        if mode != "no-f3":
            emit(rock)
        if mode == "preview-restart":
            emit(loading)
        if mode == "preview-reload":
            emit(SHOWN_LINE)
            emit("Home shown after 4000 ms")
    elif step.startswith("waitlog:"):
        pattern, timeout = step[len("waitlog:"):].rsplit(":", 1)
        assert float(timeout) > 0
        for index in range(offset, len(lines)):
            if re.search(pattern, lines[index]):
                offset = index + 1
                break
        else:
            sys.exit(f"waitlog timed out waiting for {pattern}")
    elif step.startswith("shot:"):
        shot_count += 1
        capture(step[5:], shot_count)
        if step == "shot:labels-opening" and mode != "no-fan-count":
            emit(f"Labels fanned: shown=15 hidden=0 overlaps={int(mode == 'fan-overlap')} far=0")

# The shared walker sends the advertised quit key only after the last shot.
if missing:
    if mode == "failed-quit":
        sys.exit("game did not quit after F12")
    if mode in ("steps", "writes", "renames"):
        stopped = stopped.replace(mode + "=0", mode + "=1")
    if mode == "malformed":
        stopped += " extra"
    if mode not in ("no-counters", "reversed"):
        emit(stopped)
    extras = {
        "duplicate-stop": stopped,
        "duplicate-refusal": refusal,
        "wrong-reason": "Home: city unavailable reason=invalid",
        "missing-start": loading,
        "missing-shown": SHOWN_LINE,
        "missing-ready": "Home: new city ready",
        "missing-view": rock,
        "missing-cover": "Home shown after 20 ms",
        "missing-save": "Home 0: saved save.ron hash 0123456789abcdef",
        "missing-step": "Home 1 hash 0123456789abcdef",
        "missing-game": "Game ready",
        "missing-fallback": "Falling back to another city",
        "missing-panic": "thread main panicked at shutdown",
    }
    if mode in extras:
        emit(extras[mode])
"""


class NewRockCityWalkTest(unittest.TestCase):
    def setUp(self):
        area = tempfile.TemporaryDirectory()
        self.addCleanup(area.cleanup)
        root = Path(area.name).resolve()
        self.tree = root / "pinned checkout"
        self.base = self.tree / "target/playtest"
        self.base.mkdir(parents=True)
        binary = self.base / "aetherfall"
        binary.write_text("#!/bin/sh\nexit 99\n")
        binary.chmod(0o700)
        walker = root / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(
            f"#!{sys.executable}\nSHOWN_LINE = {SHOWN!r}\n{FAKE_WALK}"
        )
        walker.chmod(0o700)
        job = root / "job"
        job.mkdir()
        self.city = self.tree / "city"
        self.layout = self.tree / "layout"
        for path in (self.city / "threshold/placement.json",
                     self.city / "release-2c4e6706/parts.json",
                     self.layout / "table_city.ron", self.layout / "heights.bin"):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.touch()
        self.env = os.environ | {
            "PWQ_GPU_TARGET": "90",
            "PWQ_TREE": str(self.tree),
            "PWQ_OUT": str(job),
            "DF_FACTORY": str(root / "factory"),
            "AETHERFALL_CITY_WALK_DIR": str(self.city),
            "AETHERFALL_CITY_WALK_LAYOUT_DIR": str(self.layout),
            "AETHERFALL_CITY_DIR": str(root / "owner-art"),
            "AETHERFALL_CITY_LAYOUT_DIR": str(root / "owner-layout"),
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

    def test_visits_the_city_whole_then_refuses_missing_city_through_f12(self):
        run = self.run_walk()
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("zero steps, writes and renames through F12", run.stdout)
        self.assertNotIn("old city", run.stdout)
        city, tag = self.outputs("city-visit")
        self.assertEqual(
            {path.name for path in city.glob("*.png")},
            {f"{tag}-{shot}.png" for shot in CITY_SHOTS},
        )
        receipt = json.loads((city / "fake-adapter.json").read_text())
        self.assertEqual(receipt["city_dir"], str(self.city), "the walk names the folder itself")
        self.assertEqual(receipt["layout_dir"], str(self.layout))
        self.assertEqual(
            receipt["steps"],
            [
                SHOWN_OR_MAP, SHOWN_OR_MAP,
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
                "scroll:8", "sleep:1", "shot:city-40m",
                "key:F4:0.2", "sleep:1", "shot:city-40m-dawn",
                "key:F4:0.2", "sleep:1",
                "key:F4:0.2", "sleep:1",
                "scroll:12", "sleep:1", "shot:city-5m",
                "scroll:-36", "sleep:1", "at:640:360", "drag:2:-30:-14:0.5", "at:640:360",
                "sleep:1", "shot:city-2400m",
                "key:F2:0.2", "sleep:1", "shot:city-2400m-f2",
                "key:F2:0.2", "sleep:1",
                "drag:3:280:0:0.8", "sleep:1", "shot:city-orbit",
                "key:F4:0.2", "sleep:1", "shot:city-orbit-dawn",
                "key:F4:0.2", "sleep:1",
                "key:F4:0.2", "sleep:1",
                *LABEL_STEPS,
            ],
        )

        missing, tag = self.outputs("city-missing")
        self.assertEqual(
            {path.name for path in missing.glob("*.png")},
            {f"{tag}-city-unavailable.png"},
        )
        receipt = json.loads((missing / "fake-adapter.json").read_text())
        self.assertEqual(receipt["city_dir"], str(missing / "art"))
        self.assertEqual(receipt["layout_dir"], str(missing / "layout"))
        self.assertEqual(receipt["steps"], ["sleep:1", "shot:city-unavailable"])

    def test_f3_switches_ready_live_home_to_the_resident_city(self):
        run = self.run_walk()
        self.assertEqual(run.returncode, 0, run.stderr)
        preview, tag = self.outputs("city-preview")
        self.assertEqual(
            {path.name for path in preview.glob("*.png")},
            {f"{tag}-{shot}.png" for shot in PREVIEW_SHOTS},
        )
        receipt = json.loads((preview / "fake-adapter.json").read_text())
        self.assertEqual(receipt["city_dir"], str(self.city))
        self.assertEqual(receipt["layout_dir"], str(self.layout))
        self.assertEqual(
            receipt["steps"],
            [
                READY_OR_MAP, READY_OR_MAP,
                "key:F3:0.2",
                r"waitlog:(?:^|:\s)Home\sview:\sRock\sCity\sat\stick\s[0-9]+\shash\s[0-9a-f]{16}$:60",
                "sleep:2", "shot:city-preview",
                "key:L:0.2", "sleep:1", "shot:city-preview-names-off",
                "key:L:0.2", "sleep:1",
                "at:640:360", "scroll:7", "sleep:1", "shot:city-preview-222m",
                "scroll:8", "sleep:1", "shot:city-preview-40m",
                "scroll:-36", "sleep:1", "at:640:360", "sleep:1", "shot:city-preview-2400m",
                "drag:3:280:0:0.8", "sleep:1", "shot:city-preview-orbit",
                *LABEL_STEPS,
            ],
        )

    def test_the_map_may_be_made_before_the_city_is_shown(self):
        run = self.run_walk("map-first")
        self.assertEqual(run.returncode, 0, run.stderr)

    def test_fails_when_the_game_says_it_has_no_map(self):
        for mode, said in (("map-not-made", "not made"), ("map-roof-boxes", "the roof boxes stay")):
            with self.subTest(mode=mode):
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("The Home camera has no height map", run.stderr)
                self.assertIn(said, run.stderr)

    def test_waits_for_the_map_before_it_pictures_the_city(self):
        run = self.run_walk("no-map")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("waitlog timed out", run.stderr)
        self.assertEqual(list(self.base.glob("walk-city-*/*.png")), [])

    def test_fails_when_the_wheel_stops_at_40_m(self):
        run = self.run_walk("wheel-stops-at-40m")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("The wheel did not go closer than 40 m", run.stderr)
        self.assertRegex(run.stderr, r"-city-40m\.png to .*-city-5m\.png: mean difference")

    def test_f3_view_must_change_with_the_wheel_and_the_right_drag(self):
        for mode, before, stuck in (
            ("wheel-dead", "city-preview", "city-preview-222m"),
            ("orbit-dead", "city-preview-2400m", "city-preview-orbit"),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("The view did not change from", run.stderr)
                self.assertRegex(run.stderr, rf"-{before}\.png to .*-{stuck}\.png: mean difference")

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
            elif step.startswith("shot:") and step.endswith(("-original-again", "40m", "5m", "2400m", "orbit")):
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

    def test_requires_one_complete_boot_and_an_ordered_f3_switch(self):
        for mode, diagnostic in (
            ("cover-expired", "The loading cover expired"),
            ("cover-lifted-early", "Unexpected city boot"),
            ("no-start", "Unexpected city boot"),
            ("visit-restart", "Unexpected city boot"),
            ("shown-twice", "Unexpected city boot"),
            ("wrong-live-view", "Unexpected city boot"),
            ("early-ready", "Unexpected city boot"),
            ("no-live-ready", "waitlog timed out"),
            ("no-f3", "waitlog timed out"),
            ("preview-restart", "Unexpected city boot"),
            ("preview-reload", "Unexpected city boot"),
            ("fallback", "Unexpected city fallback"),
            ("late-refusal", "Unexpected city boot"),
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

    def test_requires_f12_in_each_run(self):
        for visit in ("city-visit", "city-preview", "city-missing"):
            with self.subTest(visit=visit):
                run = self.run_walk("no-f12-" + visit)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("Expected F12 quit contract", run.stderr)
                self.assertIn(f"walk-{visit}.", run.stderr)

    def test_refusal_requires_exact_zero_counters_and_no_activity_through_quit(self):
        for mode in (
            "no-counters", "reversed", "malformed", "steps", "writes", "renames",
            "duplicate-stop", "duplicate-refusal", "wrong-reason", "missing-start", "missing-shown",
            "missing-ready", "missing-view", "missing-cover", "missing-save", "missing-step",
        ):
            with self.subTest(mode=mode):
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn("Expected missing city refusal and zero activity through F12", run.stderr)

    def test_missing_city_rejects_failed_walk_fallback_and_shutdown_errors(self):
        for mode, diagnostic in (
            ("no-report", "missing ready marker Home: city unavailable reason=missing"),
            ("failed-quit", "game did not quit after F12"),
            ("missing-game", "Unexpected activity during refusal"),
            ("missing-fallback", "Unexpected city fallback"),
            ("missing-panic", "panicked at shutdown"),
        ):
            with self.subTest(mode=mode):
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)

    def test_accepts_xsettings_warning_but_rejects_errors_and_bad_pictures(self):
        run = self.run_walk()
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("WARN winit::x11::xdisplay: error setting XSETTINGS",
                      (self.outputs("city-visit")[0] / "game.log").read_text())
        for mode, diagnostic in (
            ("stale", "Stale or out-of-order evidence file"),
            ("wrong-size", "expected 1280x720 PNG, got 1920x1080"),
            ("blank", "Blank new Rock City screenshot"),
            ("duplicate", "Duplicate new Rock City screenshots"),
            ("render-error", "failed to compile shader"),
            ("error-level", "something broke"),
            ("xsettings-error", "error setting XSETTINGS"),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)

    def test_fails_unless_f2_switched_the_district_blocks(self):
        for mode, diagnostic in (
            ("no-blocks", "F2 did not switch the district blocks"),
            ("districts-stay", "F2 did not switch the district blocks"),
            ("sky-moved", "F2 changed more than the district blocks"),
        ):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)

    def test_f2_may_show_the_blocks_as_well_as_hide_them(self):
        run = self.run_walk("hidden-first")
        self.assertEqual(run.returncode, 0, run.stderr)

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

    def test_each_view_requires_thirteen_names_to_disappear_and_two_districts_to_remain(self):
        for view in ("city-opening", "city-preview"):
            for fault, shown, left in (
                ("no-names", 2, 2),
                ("twelve-names", 14, 2),
                ("fourteen-names", 16, 2),
                ("names-stay", 15, 15),
                ("one-stays", 15, 3),
                ("one-slab", 2, 2),
                # A delta of thirteen alone would accept all three of these.
                ("no-roots", 14, 1),
                ("no-stillworks", 14, 1),
                ("extra-district", 16, 3),
            ):
                with self.subTest(view=view, fault=fault):
                    run = self.run_walk(f"{view}-{fault}")
                    self.assertNotEqual(run.returncode, 0)
                    self.assertIn("Expected L to hide exactly 13 place names", run.stderr)
                    self.assertIn(
                        f"{shown} chips in {view} (expected 15), "
                        f"{left} in {view}-names-off (expected 2)", run.stderr,
                    )

    def test_fails_unless_the_game_counts_every_name_placed_and_none_touching(self):
        for mode, message in (("fan-overlap", "overlaps=1"),
                              ("no-fan-count", "no 'Labels fanned' line")):
            with self.subTest(mode=mode):
                for old in self.base.glob("walk-city-*"):
                    subprocess.run(["rm", "-rf", str(old)], check=True)
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(message, run.stderr)
                self.assertIn("The label fan failed its own count in", run.stderr)

    def test_stray_chip_cannot_replace_a_district_even_with_correct_counts(self):
        for view in ("city-opening", "city-preview"):
            for fault, district, shot in (
                ("replace-roots", "The Roots", view),
                ("replace-stillworks", "The Stillworks", view + "-names-off"),
            ):
                with self.subTest(view=view, fault=fault):
                    run = self.run_walk(f"{view}-{fault}")
                    self.assertNotEqual(run.returncode, 0)
                    self.assertIn(f"Expected one chip for {district}", run.stderr)
                    self.assertIn(f"-{shot}.png, found 0", run.stderr)

    def test_art_and_layout_default_to_the_installed_city(self):
        # Check the defaults without depending on the owner's installed files.
        script = (TOOLS / "walk_city_visit.sh").read_text()
        # walk_flags.sh's walk_installed_city: the installed release under the player's HOME.
        installed = "$walk_installed_city"
        self.assertIn("city_dir=${AETHERFALL_CITY_WALK_DIR:-" + installed + "}", script)
        self.assertIn("layout_dir=${AETHERFALL_CITY_WALK_LAYOUT_DIR:-" + installed + "}", script)
        self.assertIn("$city_dir/release-2c4e6706/parts.json", script)
        self.assertNotIn("/home/bemcho", script)

    def test_refuses_to_run_without_the_city_or_outside_the_queue(self):
        run = self.run_walk(AETHERFALL_CITY_WALK_DIR=str(self.city / "not-there"))
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("The new Rock City is not at", run.stderr)
        (self.layout / "heights.bin").unlink()
        run = self.run_walk()
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("Missing city layout or heights", run.stderr)
        run = self.run_walk(PWQ_GPU_TARGET="")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("Expected grouped DF verify", run.stderr)
        self.assertEqual(list(self.base.glob("walk-*")), [])


if __name__ == "__main__":
    unittest.main()

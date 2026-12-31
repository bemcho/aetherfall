import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
SHOTS = ("home-start", "home-mid-1", "home-mid-2", "home-later", "home-pause", "home-pause-later",
         "home-resumed", "home-resumed-mid-1", "home-resumed-mid-2", "home-resumed-later")
REDUCED_SHOTS = ("home-reduced-start", "home-reduced-mid-1", "home-reduced-mid-2", "home-reduced-later")
OWNER_SETTINGS = "display.mode = fullscreen\ndisplay.reduce_motion = on\n"

BINARY = r'''#!/usr/bin/env python3
import os
from pathlib import Path
import sys

assert sys.argv[1:] == ["--no-frame-rate", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--rock-city", "--agent-playtest"]
out = Path(os.environ["AF_ROCK_MOTION_OUT"])
assert os.environ["DISPLAY"] == ":124"
assert "WAYLAND_DISPLAY" not in os.environ and "WAYLAND_SOCKET" not in os.environ
assert Path(os.environ["BEVY_ASSET_ROOT"]) == Path.cwd()
assert Path(os.environ["XAUTHORITY"]) == out / "xauthority"
assert Path(os.environ["XDG_RUNTIME_DIR"]) == out / "runtime"
for name in ("data", "config", "cache", "state"):
    assert Path(os.environ[f"XDG_{name.upper()}_HOME"]) == out / name
settings = out / "data/aetherfall/settings.txt"
motion = settings.read_text().split("display.reduce_motion = ", 1)[1].splitlines()[0]
assert motion in ("on", "off")
assert settings.read_text() == (
    "display.mode = windowed\ndisplay.size = 1280x720\ngame.gfx_aa = smaa\ngame.gardens = off\n"
    f"display.reduce_motion = {motion}\ngame.clouds = off\ngame.tooltips = off\ngame.next_step = off\n"
)
fault = os.environ.get("MOTION_FAULT")
forced = "--reduce-motion" in sys.argv[1:] or fault == "forced"
effective = "on" if forced else motion
(out / "binary-ran").write_text(effective)
print("Guessed window scale factor: 1")
print("Home ready" if fault != "match" else "Game ready")
print("Home shown after 3100 ms: rock-city")
logged = "/owner/settings.txt" if fault == "settings-log" else settings
print(f"Display settings: file={logged} mode=windowed size=1280x720 window=1280x720")
if forced:
    print("ui_feedback: reduce motion forced on")
if fault == "audio-underrun":
    print("2026-12-15T07:35:40Z ERROR rodio::stream: audio stream error: Buffer underrun/overrun occurred.")
if fault == "settings-warning":
    print("WARN gt_settings: settings: display.reduce_motion = on: not a switch; ignored")
if fault == "settings-after":
    other = "off" if motion == "on" else "on"
    settings.write_text(settings.read_text().replace(f" = {motion}", f" = {other}"))
if fault == "binary-exit":
    sys.exit(23)
if fault in {"delayed-startup", "persistent-black"}:
    print("Rock City masonry surface ready")
    print("Rock City metal surface ready")
sys.stdout.flush()
sys.stdin.read(1)  # Keep the fake game in its launch session until the walker quits.
'''

WALKER = r'''#!/usr/bin/env python3
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

from PIL import Image, ImageDraw

args = sys.argv[1:]
assert args.pop(0) == "-W"
assert args.pop(0) == "-A", "Rock City needs the walker's private audio server"
assert len(args) == 12
options = dict(zip(args[::2], args[1::2], strict=True))
assert set(options) == {"-t", "-c", "-b", "-S", "-r", "-i"}
assert options["-S"] == "1280x720" and options["-r"] == "Home shown after"
tree = Path(options["-c"])
assert tree == Path.cwd() == Path(os.environ["PWQ_TREE"])
tag = options["-t"]
assert tag.startswith(("rock-motion.", "rock-motion-reduced."))
reduced = tag.startswith("rock-motion-reduced.")
out = tree / "target/playtest" / ("walk-" + tag)
assert out == Path(os.environ["AF_ROCK_MOTION_OUT"])
assert Path(options["-b"]) == out / "launch-rock-motion"
assert os.environ["ROADSIDE_WALK_OUT"] == ""
assert os.environ["WINIT_X11_SCALE_FACTOR"] == "1"
for key in ("DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XDG_DATA_HOME",
            "XDG_CONFIG_HOME", "XDG_CACHE_HOME"):
    assert key not in os.environ
expected_queue_state = os.environ.get("FAKE_QUEUE_STATE")
if expected_queue_state is not None:
    assert os.environ["DF_RESOURCE_GROUP"] == "rock-motion-fixture"
    assert os.environ["XDG_STATE_HOME"] == expected_queue_state
else:
    assert "XDG_STATE_HOME" not in os.environ
assert Path(os.environ["XAUTHORITY"]) == out / "xauthority"

frame = r"""
    waitlog:^M019\sRock\sCity\sTable\svisible$:30
    key:KP_6:0.2 waitlog:(?:^|:\s)Home\sweather:\sislands\sfar\sout\sShown$:30
    at:1100:600 sleep:0.5 scroll:-56 sleep:1 scroll:1 sleep:1
    key:F2:0.2 waitlog:(?:^|:\s)District\sblocks:\sShown$:30 sleep:1
"""
# All framing is in the prelude. Four samples about a second apart, no input.
captures = """
    shot:home-reduced-start sleep:1 shot:home-reduced-mid-1 sleep:1
    shot:home-reduced-mid-2 sleep:1 shot:home-reduced-later
""" if reduced else """
    shot:home-start sleep:1 shot:home-mid-1 sleep:1 shot:home-mid-2 sleep:1 shot:home-later
    key:Escape:0.2 sleep:1 shot:home-pause sleep:2 shot:home-pause-later
    key:Escape:0.2 sleep:1 shot:home-resumed sleep:1 shot:home-resumed-mid-1 sleep:1
    shot:home-resumed-mid-2 sleep:1 shot:home-resumed-later
"""
quit = r"""
    key:Escape:0.2 sleep:0.5 key:Up:0.2 sleep:0.5 key:Return:0.2
    sleep:0.5 key:Right:0.2 sleep:0.5 key:Return:0.2
    waitlog:^M019\sordinary\sRock\sCity\sprocess\sexited\scleanly$:15
"""
assert options["-i"].split() == (frame + captures + quit).split()

motion = "on" if reduced else "off"
fault = os.environ.get("MOTION_FAULT") if os.environ["MOTION_FAULT_MODE"] == motion else ""
if fault == "walker-exit":
    sys.exit(22)
env = dict(os.environ, MOTION_FAULT=fault, DISPLAY=":9" if fault == "host-display" else ":124",
           BEVY_ASSET_ROOT=str(tree), XDG_DATA_HOME=str(out / "data"),
           XDG_CONFIG_HOME=str(out / "config"))
if fault == "owner-data":
    env["XDG_DATA_HOME"] = os.environ["FAKE_OWNER"]
if fault == "linked-config":
    config = out / "config"
    config.rmdir()
    config.symlink_to(os.environ["FAKE_OWNER"], target_is_directory=True)
launch = [options["-b"], "--agent-playtest"]
if fault == "extra-args":
    launch.append("--reduce-motion")
if fault == "wrong-preference":
    settings = out / "data/aetherfall/settings.txt"
    other = "off" if reduced else "on"
    settings.write_text(settings.read_text().replace(f" = {motion}", f" = {other}"))
if fault.startswith("reused-off-"):
    earlier = max(out.parent.glob("walk-rock-motion.*"), key=lambda path: path.stat().st_mtime_ns)

log = out / "game.log"
marker = "M019 Rock City Table visible\n"


def wait_for(predicate, seconds):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if predicate():
            return True
        if process.poll() is not None:
            sys.exit(process.returncode or 1)
        time.sleep(0.02)
    return False


def publish_watch(color, *, hud=False, seconds_later=0):
    preview = out / "watch.jpg"
    staged = preview.with_suffix(".tmp")
    image = Image.new("RGB", (960, 540), color)
    if hud:
        ImageDraw.Draw(image).rectangle((10, 10, 650, 54), fill="white")
    image.save(staged, format="JPEG")
    stamp = time.time() + seconds_later
    os.utime(staged, (stamp, stamp))
    staged.replace(preview)


with log.open("w") as stream, subprocess.Popen(
    launch, env=env, stdin=subprocess.PIPE, stdout=stream,
) as process:
    ready = options["-r"]
    assert wait_for(lambda: ready in log.read_text(), 4), log.read_text()
    if fault == "lingering-splash":
        publish_watch("#ddb570")
        # Even after half a second the same bright preview is still the splash.
        assert not wait_for(lambda: marker in log.read_text(), 0.9), log.read_text()
    if fault == "delayed-startup":
        for _ in range(3):
            publish_watch("black")
            assert not wait_for(lambda: marker in log.read_text(), 0.3)
        publish_watch("black", hud=True)
        assert not wait_for(lambda: marker in log.read_text(), 0.3)
    if fault == "persistent-black":
        publish_watch("black")
    elif fault == "reused-off-watch":
        shutil.copy2(earlier / "watch.jpg", out / "watch.jpg")
    else:
        # Simulate the next 1 Hz preview without slowing down every fault case.
        publish_watch("#929292", seconds_later=1)
    # Model the walker's bounded waitlog without spending 30 seconds in the fixture.
    visible = wait_for(lambda: marker in log.read_text(), 2)
    if visible:
        # A later walk may reuse this file as stale evidence.
        (out / "watch.jpg").touch()
    process.communicate(b"\n", timeout=4)
if process.returncode:
    sys.exit(process.returncode)
if not visible:
    sys.exit("waitlog timed out waiting for the Rock City Table to become visible")
reduced_motion = (out / "binary-ran").read_text() == "on" and fault != "ignored-preference"
if fault == "no-clean-exit":
    log.write_text(log.read_text().replace("M019 ordinary Rock City process exited cleanly\n", ""))
if fault == "stale-log":
    os.utime(log, (1, 1))
if fault == "reused-off-log":
    shutil.copy2(earlier / "game.log", log)
if fault == "marker-order":
    log.write_text(marker + log.read_text().replace(marker, ""))

# Fault name -> (x, y) px the whole Rock City scene sits from the reference camera probe.
SCENE_SHIFTS = {"scene-shift": (2, 2), "scene-shift-far": (-3, 8)}
unrelated = {
    "walker-only": (625, 112),
    "roof-only": (730, 132),
    "cloud-only": (960, 173),
    "sparse-noise": (940, 95),
    "overlay-only": (620, 38),
}
still_fall = {
    "one-fall-home": {("home", 1)},
    "one-fall-resume": {("home-resumed", 1)},
    "left-fall-reduced": {("home", 1)},
    "right-fall-reduced": {("home", 0)},
    "left-drift": {("home", 0), ("home-resumed", 0)},
    "right-drift": {("home", 1), ("home-resumed", 1)},
}.get(fault, set())
# A drifting fall sits still while the island and cloud around it change with the sample.
drifting = {
    "drift": {0, 1},
    "left-drift": {0},
    "right-drift": {1},
}.get(fault, set())
first, second = ("home-reduced-start", "home-reduced-later") if reduced else ("home-start", "home-later")
samples_seen = {}
for step in options["-i"].split():
    if not step.startswith("shot:"):
        continue
    name = step[5:]
    shot = out / f"{tag}-{name}.png"
    if name in ("home-resumed-later", "home-reduced-later"):
        if fault == "missing":
            continue
        if fault == "invalid":
            shot.write_text("not a PNG")
            continue
    paused = "pause" in name
    # Consecutive samples of a phase alternate between two states of the fall.
    phase_key = "reduced" if "reduced" in name else "pause" if paused else "resumed" if "resumed" in name else "home"
    later = samples_seen.get(phase_key, 0) % 2 == 1
    samples_seen[phase_key] = samples_seen.get(phase_key, 0) + 1
    moves = {
        "home": fault not in ("frozen-home", "changing-flanks"),
        "home-pause": fault == "moving-pause",
        "home-resumed": fault != "frozen-resume",
    }
    phase = "home-pause" if paused else "home-resumed" if "resumed" in name else "home"
    size = (1279, 720) if name == first and fault == "size" else (1280, 720)
    if fault == "blank-home-later" and name == second:
        Image.new("RGB", size, "black").save(shot)
        continue
    image = Image.new("RGB", size, "#161c25")
    draw = ImageDraw.Draw(image)
    fall_fault = fault in ("left-fall-reduced", "right-fall-reduced")
    moved = later and moves[phase] and (not reduced_motion or fall_fault) and fault not in (*unrelated, "drift")
    shift = 3 if fault == "camera" and later else 0
    # The whole scene sits (scene_x, scene_y) px from the projected edges of The Skirts.
    scene_x, scene_y = SCENE_SHIFTS.get(fault, (0, 0))
    if fault != "no-landmark":
        draw.rectangle((146 + shift + scene_x, 180, 315 + shift + scene_x, 452 + scene_y), fill="#735848")
    for fall, (x, y, slope) in enumerate(((379, 103, 0.32), (909, 92, -0.33))):
        if fault == "missing-fall" and fall == 1:
            continue
        count = 32
        x, y = x + scene_x, y + scene_y
        flowing = moved and (phase, fall) not in still_fall
        if fall in drifting and not paused and later:
            tint = 30
            draw.rectangle((x - 18, y, x + 18, y + count - 1), fill=(22 + tint, 28 + tint, 37 + tint))
        for row in range(count):
            column = x + round(row * slope)
            changes = flowing and (fault != "few-rows" or 8 <= row < 12)
            bright = (row % 8 < 4) != changes
            if paused and later and fault == "split-pause-motion" and row == 2:
                bright = not bright
            if fault == "sparse-noise" and later and row % 2 == 0:
                bright = not bright
            draw.point((column, y + row), fill="#8898a0" if bright else "#475258")
            if fault == "changing-flanks" and phase == "home":
                flank = 40 if (row % 8 < 4) != later else 16
                for side in (column - 6, column + 6):
                    draw.point((side, y + row), fill=(flank,) * 3)
    other_regions = (unrelated[fault],) if fault in unrelated else unrelated.values()
    for x, y in other_regions:
        y += 12 if later else 0
        draw.rectangle((x, y, x + 7, y + 9), fill="#a0a9b0")
    show_pause = (paused and fault != "missing-pause") or (phase == "home-resumed" and fault == "stuck-pause")
    if show_pause or fault == "paused-reduced":
        # An opaque panel hides the old wide-view waterfall boxes.
        draw.rectangle((380, 136, 899, 583), fill="#192130")
        draw.rectangle((405, 236, 875, 281), fill="#e5c064")
    image.save(shot)
    if name == second:
        if fault == "stale":
            os.utime(shot, (1, 1))
        if fault == "out-of-order":
            previous = out / f"{tag}-{first}.png"
            timestamp = previous.stat().st_mtime_ns
            os.utime(shot, ns=(timestamp, timestamp))
        if fault == "linked-shot":
            copy = shot.with_suffix(".old")
            shot.rename(copy)
            shot.symlink_to(copy)
        if fault == "reused-off-frame":
            shutil.copy2(next(earlier.glob("rock-motion.*-home-start.png")), shot)
        if fault == "truncated":
            png = shot.read_bytes()
            shot.write_bytes(png[:len(png) // 2])
    time.sleep(0.002)
'''


class RockMotionWalkTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        self.tree = root / "queue checkout"
        self.base = self.tree / "target/playtest"
        self.owner = root / "owner"
        self.owner_settings = self.owner / "aetherfall/settings.txt"
        self.owner_settings.parent.mkdir(parents=True)
        self.owner_settings.write_text(OWNER_SETTINGS)
        self.owner_initial = self.owner_settings.stat()
        job = root / "job output"
        job.mkdir()
        factory = root / "factory"
        (self.tree / "tools").mkdir(parents=True)
        shutil.copyfile(TOOLS / "walk_flags.sh", self.tree / "tools/walk_flags.sh")
        for name in ("walk_rock_banners.sh", "wait_for_rock_table.py"):
            shutil.copyfile(TOOLS / name, self.tree / "tools" / name)
        self.write_executable(factory / "integrations/roadside/walk/walk.sh", WALKER)
        self.write_executable(self.base / "aetherfall", BINARY)
        self.env = dict(os.environ, PWQ_TREE=str(self.tree), PWQ_OUT=str(job),
                        PWQ_GPU_TARGET="90", DF_FACTORY=str(factory), FAKE_OWNER=str(self.owner),
                        DISPLAY="host:9.0", WAYLAND_DISPLAY="wayland-0", WAYLAND_SOCKET="3",
                        ROADSIDE_WALK_OUT=str(self.owner), XDG_RUNTIME_DIR=str(self.owner))
        self.env.pop("DF_RESOURCE_GROUP", None)
        self.env.pop("FAKE_QUEUE_STATE", None)
        for name in ("DATA", "CONFIG", "CACHE", "STATE"):
            self.env[f"XDG_{name}_HOME"] = str(self.owner)

    @staticmethod
    def write_executable(path, content):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content)
        path.chmod(0o700)

    def walk(self, fault="", *, fault_mode="off"):
        before = set(self.base.glob("walk-rock-motion*.*"))
        result = subprocess.run(
            ["sh", str(TOOLS / "walk_rock_motion.sh")], cwd=self.tree,
            env=dict(self.env, MOTION_FAULT=fault, MOTION_FAULT_MODE=fault_mode),
            capture_output=True, text=True, timeout=60,
        )
        outputs = {}
        for out in set(self.base.glob("walk-rock-motion*.*")) - before:
            mode = "on" if out.name.startswith("walk-rock-motion-reduced.") else "off"
            self.assertNotIn(mode, outputs)
            outputs[mode] = out
            self.assertFalse((out / "launch-rock-motion").exists())
            self.assertFalse((out / ".capture-start").exists())
        expected = {"off", "on"} if result.returncode == 0 or fault_mode == "on" else {"off"}
        self.assertEqual(set(outputs), expected, result.stderr)
        owner_stat = self.owner_settings.stat()
        self.assertEqual(owner_stat.st_atime_ns, self.owner_initial.st_atime_ns)
        self.assertEqual(owner_stat.st_mtime_ns, self.owner_initial.st_mtime_ns)
        return result, outputs

    def test_retains_fresh_evidence_in_separate_walk_directories(self):
        for _ in range(2):
            result, outputs = self.walk()
            self.assertEqual(result.returncode, 0, result.stderr)
            for mode, shots in (("off", SHOTS), ("on", REDUCED_SHOTS)):
                out = outputs[mode]
                tag = out.name.removeprefix("walk-")
                self.assertEqual({path.name for path in out.glob("*.png")},
                                 {f"{tag}-{shot}.png" for shot in shots})
                self.assertTrue((out / "watch.jpg").is_file())
                self.assertEqual((out / "binary-ran").read_text(), mode)
                settings = out / "data/aetherfall/settings.txt"
                self.assertIn(f"display.reduce_motion = {mode}\n", settings.read_text())
                log = (out / "game.log").read_text()
                self.assertIn(f"Display settings: file={settings} ", log)
                markers = ("Home ready", "M019 Rock City Table visible",
                           "M019 ordinary Rock City process exited cleanly")
                self.assertEqual([line for line in log.splitlines() if line in markers], list(markers))
                self.assertNotIn("surface ready", log)
            for phase in ("Home", "Pause", "Resumed Home", "Reduced Home"):
                for side in ("left", "right"):
                    self.assertIn(f"{phase} {side} waterfall rows", result.stdout)

    def test_ignores_a_bright_preview_published_just_after_splash_close(self):
        result, _ = self.walk("lingering-splash", fault_mode="on")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_waits_for_a_rendered_table_after_black_startup_frames(self):
        for mode in ("off", "on"):
            with self.subTest(mode=mode):
                result, outputs = self.walk("delayed-startup", fault_mode=mode)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("Rock City metal surface ready\nM019 Rock City Table visible\n",
                              (outputs[mode] / "game.log").read_text())
                self.assertIn("Reduced Home right waterfall pair scores "
                              "['(streak 0.00, flank 0.00, rows 0)'", result.stdout)

    def test_persistent_black_fails_before_taking_motion_samples(self):
        for mode, fault in (("off", "persistent-black"), ("on", "persistent-black"),
                            ("on", "reused-off-watch")):
            with self.subTest(mode=mode, fault=fault):
                result, outputs = self.walk(fault, fault_mode=mode)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("waitlog timed out waiting for the Rock City Table", result.stderr)
                out = outputs[mode]
                log = (out / "game.log").read_text()
                self.assertIn("Home ready", log)
                if fault == "persistent-black":
                    self.assertIn("Rock City metal surface ready", log)
                self.assertNotIn("M019 Rock City Table visible", log)
                self.assertFalse(list(out.glob("*.png")))

    def test_grouped_walker_keeps_queue_state_and_game_uses_private_state(self):
        queue_state = self.owner.with_name("queue state")
        queue_state.mkdir()
        self.env.update(DF_RESOURCE_GROUP="rock-motion-fixture", XDG_STATE_HOME=str(queue_state),
                        FAKE_QUEUE_STATE=str(queue_state))
        result, outputs = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        for out in outputs.values():
            self.assertTrue((out / "binary-ran").is_file())

    def test_rejects_missing_scene_evidence_even_when_reduced(self):
        for fault, message in (("missing-fall", "Missing or clipped right waterfall"),
                               ("no-landmark", "Missing district edge"),
                               ("camera", "District edge changed")):
            for mode in ("on", "off"):
                with self.subTest(fault=fault, mode=mode):
                    result, _ = self.walk(fault, fault_mode=mode)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(message, result.stderr)

    def test_rejects_nonordinary_launch_and_missing_exit(self):
        cases = (
            ("host-display", "Refusing a host display", False),
            ("owner-data", "Expected the private Rock City walker paths", False),
            ("linked-config", "Expected a private walk directory", False),
            ("extra-args", "Expected only the standard walker launch flag", False),
            ("walker-exit", "Rock City motion walker failed", False),
            ("binary-exit", "Rock City motion walker failed", True),
            ("match", "Expected ordinary Home startup and clean exit", True),
            ("no-clean-exit", "Expected ordinary Home startup and clean exit", True),
            ("marker-order", "Expected ordinary Home startup and clean exit", True),
            ("forced", "Reduce Motion was forced on", True),
            ("audio-underrun", "Unexpected game or settings log", True),
            ("settings-log", "Expected isolated windowed 1280x720", True),
            ("settings-after", "Expected private windowed settings with Reduce Motion {mode}", True),
            ("settings-warning", "Unexpected game or settings log", True),
            ("stale-log", "Missing fresh game log", True),
        )
        for mode in ("off", "on"):
            for fault, message, binary_ran in cases:
                with self.subTest(mode=mode, fault=fault):
                    result, outputs = self.walk(fault, fault_mode=mode)
                    out = outputs[mode]
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(message.format(mode=mode), result.stderr)
                    self.assertEqual((out / "binary-ran").exists(), binary_ran)
                    if fault == "binary-exit":
                        self.assertNotIn("process exited cleanly", (out / "game.log").read_text())

    def test_rejects_wrong_private_preference(self):
        for mode in ("off", "on"):
            with self.subTest(mode=mode):
                result, outputs = self.walk("wrong-preference", fault_mode=mode)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"Expected private windowed settings with Reduce Motion {mode}", result.stderr)
                self.assertFalse((outputs[mode] / "binary-ran").exists())

    def test_rejects_waterfall_motion_with_reduce_motion_on(self):
        for fault, side in (("left-fall-reduced", "left"), ("right-fall-reduced", "right"),
                            ("ignored-preference", "left")):
            with self.subTest(fault=fault):
                result, _ = self.walk(fault, fault_mode="on")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"{side} waterfall changed during Reduced Home", result.stderr)

    def test_rejects_bad_reduced_walk_evidence(self):
        for fault, message in (
            ("reused-off-log", "Missing fresh game log"),
            ("reused-off-frame", "Missing, stale or out-of-order screenshot"),
            ("paused-reduced", "Expected closed Pause"),
        ):
            with self.subTest(fault=fault):
                result, _ = self.walk(fault, fault_mode="on")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)

    def test_rejects_bad_screenshots(self):
        cases = (
            ("missing", "Missing, stale or out-of-order screenshot"),
            ("stale", "Missing, stale or out-of-order screenshot"),
            ("out-of-order", "Missing, stale or out-of-order screenshot"),
            ("linked-shot", "Missing, stale or out-of-order screenshot"),
            ("invalid", "cannot decode PNG"),
            ("truncated", "cannot decode PNG"),
            ("size", "expected 1280x720 PNG"),
            ("blank-home-later", "Blank Rock City motion screenshot"),
        )
        for mode in ("off", "on"):
            for fault, message in cases:
                with self.subTest(mode=mode, fault=fault):
                    result, _ = self.walk(fault, fault_mode=mode)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(message, result.stderr)

    def test_scores_all_six_pairs_of_four_samples_per_animated_phase(self):
        result, _ = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        for phase in ("Home", "Resumed Home", "Reduced Home"):
            for side in ("left", "right"):
                line = next(line for line in result.stdout.splitlines()
                            if line.startswith(f"{phase} {side} waterfall pair scores"))
                self.assertEqual(line.count("(streak"), 6, line)
        pause = next(line for line in result.stdout.splitlines()
                     if line.startswith("Pause left waterfall pair scores"))
        self.assertEqual(pause.count("(streak"), 1, pause)

    def test_720p_crops_use_the_closer_view_above_pause(self):
        result, _ = self.walk()
        self.assertIn("Full frame (1280, 720), waterfall crops "
                      "{'left': (361, 103, 397, 135), 'right': (891, 92, 927, 124)}", result.stdout)

    def test_fall_boxes_follow_the_camera_probe_from_its_reference(self):
        result, _ = self.walk("scene-shift")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Full frame (1280, 720), waterfall crops "
                      "{'left': (363, 105, 399, 136), 'right': (893, 94, 929, 126)}", result.stdout)
        self.assertIn("Camera probe [2, 2] against reference [0, 0]", result.stdout)

    def test_shifted_boxes_stay_above_the_pause_dialog(self):
        # The boxes move 3 px left and 8 px down but stop at the Pause top, y=136.
        result, _ = self.walk("scene-shift-far")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("{'left': (358, 111, 394, 136), 'right': (888, 100, 924, 132)}", result.stdout)

    def test_a_fall_that_changes_on_four_rows_together_moves(self):
        # Walk 41 of verify d205e0a8 failed a moving fall whose pairs changed on 4 and 5 rows.
        result, _ = self.walk("few-rows")
        self.assertEqual(result.returncode, 0, result.stderr)
        scores = next(line for line in result.stdout.splitlines()
                      if line.startswith("Home right waterfall pair scores"))
        self.assertIn("rows 4)", scores)

    def test_rejects_drift_that_moves_streak_and_flanks_together(self):
        result, _ = self.walk("drift")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("No visible Home motion in right waterfall", result.stderr)

    def test_right_fall_must_move_even_when_the_left_drifts(self):
        result, _ = self.walk("right-drift")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("No visible Home motion in right waterfall", result.stderr)

    def test_left_fall_is_reported_but_not_required_at_720p(self):
        # Its streak was not separated from flank drift in the retained 720p runs.
        result, _ = self.walk("left-drift")
        self.assertEqual(result.returncode, 0, result.stderr)
        for phase in ("Home", "Resumed Home"):
            self.assertIn(f"{phase} left waterfall did not move by the score (0 of 6 pairs): "
                          "reported, not required at 720p; required in the 4K walk "
                          "tools/walk_rock_banners.sh (scale 3, run by hand, not in pwq.json verify)",
                          result.stdout)
        self.assertNotIn("Home right waterfall did not move", result.stdout)

    def test_every_720p_run_says_whether_the_left_fall_moved(self):
        # A passing walk must never read as both falls proven, moving or not.
        result, _ = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        for phase in ("Home", "Resumed Home"):
            line = next(line for line in result.stdout.splitlines()
                        if line.startswith(f"{phase} left waterfall moved by the score"))
            self.assertIn("(4 of 6 pairs)", line)
            self.assertIn("reported, not required at 720p", line)
            self.assertIn("required in the 4K walk tools/walk_rock_banners.sh", line)
            self.assertIn("not in pwq.json verify", line)
        self.assertNotIn("right waterfall moved by the score", result.stdout)
        self.assertNotIn("Reduced Home left waterfall moved", result.stdout)

    def test_rejects_changing_flanks_with_stationary_waterfalls(self):
        result, _ = self.walk("changing-flanks")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("No visible Home motion in right waterfall", result.stderr)

    def test_rejects_bad_pause_and_motion_with_reduce_motion_off(self):
        for fault, message in (
            ("missing-pause", "Expected visible Pause"),
            ("stuck-pause", "Expected closed Pause"),
            ("moving-pause", "waterfall changed during Pause"),
            ("split-pause-motion", "Waterfalls changed during Pause"),
            ("frozen-home", "No visible Home motion"),
            ("one-fall-home", "No visible Home motion in right waterfall"),
            ("walker-only", "No visible Home motion in right waterfall"),
            ("roof-only", "No visible Home motion"),
            ("cloud-only", "No visible Home motion"),
            ("sparse-noise", "No visible Home motion"),
            ("overlay-only", "No visible Home motion"),
            ("frozen-resume", "No visible Resumed Home motion"),
            ("one-fall-resume", "No visible Resumed Home motion in right waterfall"),
        ):
            with self.subTest(fault=fault):
                result, _ = self.walk(fault)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)


if __name__ == "__main__":
    unittest.main()

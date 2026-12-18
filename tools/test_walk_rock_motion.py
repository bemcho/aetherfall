import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
SHOTS = ("home-start", "home-later", "home-pause", "home-pause-later",
         "home-resumed", "home-resumed-later")
REDUCED_SHOTS = ("home-reduced-start", "home-reduced-later")
OWNER_SETTINGS = "display.mode = fullscreen\ndisplay.reduce_motion = on\n"

BINARY = r'''#!/usr/bin/env python3
import os
from pathlib import Path
import sys

assert sys.argv[1:] == ["--no-frame-rate", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--rock-city"]
out = Path(os.environ["AF_ROCK_MOTION_OUT"])
assert os.environ["DISPLAY"] == ":124"
assert "WAYLAND_DISPLAY" not in os.environ and "WAYLAND_SOCKET" not in os.environ
assert Path(os.environ["BEVY_ASSET_ROOT"]) == Path.cwd()
assert Path(os.environ["XAUTHORITY"]) == out / "xauthority"
assert Path(os.environ["XDG_RUNTIME_DIR"]) == out / "runtime"
for name in ("data", "config", "cache", "state"):
    assert Path(os.environ[f"XDG_{name.upper()}_HOME"]) == out / name
settings = out / "data/aetherfall/settings.txt"
motion = settings.read_text().split("display.reduce_motion = ", 1)[1].strip()
assert motion in ("on", "off")
assert settings.read_text() == (
    f"display.mode = windowed\ndisplay.size = 1280x720\ndisplay.reduce_motion = {motion}\n"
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
if fault == "agent-log":
    print("Agent playtest quit shortcut: F12")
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
    sleep:1 at:1100:600 key:Down:1 scroll:2 sleep:1
"""
# All framing is in the prelude. Each pair waits two seconds with no input.
captures = "shot:home-reduced-start sleep:2 shot:home-reduced-later" if reduced else """
    shot:home-start sleep:2 shot:home-later
    key:Escape:0.2 sleep:1 shot:home-pause sleep:2 shot:home-pause-later
    key:Escape:0.2 sleep:1 shot:home-resumed sleep:2 shot:home-resumed-later
"""
quit = r"""
    key:Escape:0.2 sleep:0.5 key:Up:0.2 key:Return:0.2
    sleep:0.5 key:Right:0.2 sleep:0.25 key:Return:0.2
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

unrelated = {
    "walker-only": (625, 112),
    "banner-only": (730, 132),
    "waterfall-only": (960, 173),
    "overlay-only": (620, 38),
}
still_plume = {
    "one-plume-home": ("home", 1),
    "one-plume-resume": ("home-resumed", 0),
    "left-plume-reduced": ("home", 1),
    "right-plume-reduced": ("home", 0),
}.get(fault)
first, second = ("home-reduced-start", "home-reduced-later") if reduced else ("home-start", "home-later")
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
    later = name.endswith("-later")
    moves = {
        "home": fault != "frozen-home",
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
    plume_fault = fault in ("left-plume-reduced", "right-plume-reduced")
    moved = later and moves[phase] and (not reduced_motion or plume_fault) and fault not in unrelated
    if fault == "clipped-plumes":
        # Recreate the retained walk's faint rising puffs at the closer zoom.
        for x in (604, 887):
            if moved:
                draw.ellipse((x + 14, 115, x + 24, 124), fill="#202630")
                draw.ellipse((x + 6, 137, x + 13, 147), fill="#202630")
            else:
                draw.ellipse((x + 9, 123, x + 17, 132), fill="#202630")
                draw.ellipse((x + 1, 142, x + 7, 150), fill="#202630")
        if moved:
            draw.ellipse((605, 152, 613, 155), fill="#202630")
            # Only the tip of the resumed right plume crosses into the old crop.
            right_tail = 870 if phase == "home" else 877
            draw.ellipse((right_tail, 155, right_tail + 7, 159), fill="#202630")
    else:
        for plume, x in enumerate((614, 880)):
            y = 145 if moved and (phase, plume) != still_plume else 169
            draw.rectangle((x, y, x + 7, y + 9), fill="#a0a9b0")
            if paused and later and fault == "split-pause-motion":
                draw.rectangle((x, 145, x + 3, 146), fill="#a0a9b0")
    other_regions = (unrelated[fault],) if fault in unrelated else unrelated.values()
    for x, y in other_regions:
        y += 12 if later else 0
        draw.rectangle((x, y, x + 7, y + 9), fill="#a0a9b0")
    show_pause = (paused and fault != "missing-pause") or (phase == "home-resumed" and fault == "stuck-pause")
    if show_pause or fault == "paused-reduced":
        draw.rectangle((405, 264, 875, 309), fill="#e5c064")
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
        for name in ("check_rock_preview.py", "wait_for_rock_table.py"):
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
            capture_output=True, text=True, timeout=15,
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
            self.assertIn("Home rooftop plumes: [160, 160] changed pixels", result.stdout)
            self.assertIn("Pause rooftop plumes: [0, 0] changed pixels", result.stdout)
            self.assertIn("Resumed Home rooftop plumes: [160, 160] changed pixels", result.stdout)
            self.assertIn("Reduced Home rooftop plumes: [0, 0] changed pixels", result.stdout)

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
                for evidence in ("Home rooftop plumes: [160, 160]", "Pause rooftop plumes: [0, 0]",
                                 "Resumed Home rooftop plumes: [160, 160]", "Reduced Home rooftop plumes: [0, 0]"):
                    self.assertIn(f"{evidence} changed pixels per plume", result.stdout.splitlines())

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

    def test_accepts_plumes_above_and_right_of_the_old_crops(self):
        result, _ = self.walk("clipped-plumes")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("Pause rooftop plumes: [0, 0] changed pixels", result.stdout)
        self.assertIn("Resumed Home rooftop plumes:", result.stdout)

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
            ("agent-log", "Unexpected game or settings log", True),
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

    def test_rejects_steam_motion_with_reduce_motion_on(self):
        for fault, counts in (("left-plume-reduced", "[160, 0]"),
                              ("right-plume-reduced", "[0, 160]"),
                              ("ignored-preference", "[160, 160]")):
            with self.subTest(fault=fault):
                result, _ = self.walk(fault, fault_mode="on")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"Rooftop region changed during Home with Reduce Motion on ({counts}", result.stderr)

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

    def test_rejects_bad_pause_and_motion_with_reduce_motion_off(self):
        for fault, message in (
            ("missing-pause", "Expected visible Pause"),
            ("stuck-pause", "Expected closed Pause"),
            ("moving-pause", "Rooftop region changed during settled Pause"),
            ("split-pause-motion", "Rooftop region changed during settled Pause ([8, 8] pixels"),
            ("frozen-home", "No visible Home motion"),
            ("one-plume-home", "No visible Home motion in both rooftop plumes ([160, 0] pixels"),
            ("walker-only", "No visible Home motion in both rooftop plumes ([0, 0] pixels"),
            ("banner-only", "No visible Home motion"),
            ("waterfall-only", "No visible Home motion"),
            ("overlay-only", "No visible Home motion"),
            ("frozen-resume", "No visible Resumed Home motion"),
            ("one-plume-resume", "No visible Resumed Home motion in both rooftop plumes ([0, 160] pixels"),
        ):
            with self.subTest(fault=fault):
                result, _ = self.walk(fault)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)


if __name__ == "__main__":
    unittest.main()

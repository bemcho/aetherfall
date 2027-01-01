import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
HOME_SURFACE_WAIT = (
    r"waitlog:Rock\sCity\s(?:masonry\ssurface\sready|surfaces\susing\sgrey\sfallback\swithout\sBC\ssupport)$:30"
)
EXIT_WAIT = r"waitlog:^U025\sordinary\sprocess\sexited\scleanly$:15"
OPEN_QUIT = [
    "at:0:0",
    "key:Escape:0.2",
    "sleep:1",
    "key:Up:0.2",
    "sleep:0.5",
    "key:Return:0.2",
    "sleep:2",
]

MIN_MENU_INPUT_GAP = 0.5


def shortest_gap_between_menu_inputs(steps):
    """Return the least sleep time between two successive key or click steps."""
    gaps = []
    slept = None
    for step in steps:
        if step.startswith(("key:", "click:")):
            if slept is not None:
                gaps.append(slept)
            slept = 0.0
        elif step.startswith("sleep:") and slept is not None:
            slept += float(step[len("sleep:"):])
    return min(gaps)


BINARY = r'''#!/usr/bin/env python3
import json
import os
from pathlib import Path
import sys

assert sys.argv[1:] == ["--no-frame-rate", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--rock-city"]
data = Path(os.environ["XDG_DATA_HOME"])
out = data.parent
assert os.environ["DISPLAY"] == ":124"
assert "WAYLAND_DISPLAY" not in os.environ and "WAYLAND_SOCKET" not in os.environ
for name in ("config", "runtime", "cache", "state"):
    assert Path(os.environ[f"XDG_{name.upper()}_HOME" if name != "runtime" else "XDG_RUNTIME_DIR"]) == out / name
assert Path(os.environ["XAUTHORITY"]) == out / "xauthority"
assert Path(os.environ["BEVY_ASSET_ROOT"]) == Path.cwd()
settings = data / "aetherfall/settings.txt"
assert settings.read_text() == "display.mode = windowed\ndisplay.size = 720x400\ndisplay.reduce_motion = off\ngame.gardens = off\ngame.clouds = off\ngame.tooltips = off\ngame.next_step = off\n"
(out / "binary-argv.json").write_text(json.dumps(sys.argv))
fault = os.environ.get("MOTION_FAULT")
print("Guessed window scale factor:", 2 if fault == "scale" else 1)
print("Home ready" if fault != "match" else "Game ready")
print("Home shown after 3100 ms: rock-city")
path = "/outside/settings.txt" if fault == "settings-log" else settings
print(f"Display settings: file={path} mode=windowed size=720x400 window=720x400")
route = "pointer" if out.name.startswith("walk-dialog-motion-pointer.") else "keyboard"
if fault == "no-bc":
    print(" INFO aetherfall::home::art::surface: Rock City surfaces using grey fallback without BC support")
else:
    if fault != f"no-surface-{route}":
        print(" INFO aetherfall::home::art::surface: Rock City masonry surface ready")
    print(" INFO aetherfall::home::art::surface: Rock City metal surface ready")
if fault == "agent-log":
    print("Agent playtest quit shortcut: F12")
if fault == "forced-motion":
    print("ui_feedback: reduce motion forced on")
if fault == "runtime-error":
    print(" ERROR engine failure")
if fault == "settings-after":
    settings.write_text(settings.read_text().replace(" = off", " = on"))
sys.exit(23 if fault == "binary-exit" else 0)
'''

WALKER = r'''#!/usr/bin/env python3
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

args = sys.argv[1:]
assert len(args) == 12
options = dict(zip(args[::2], args[1::2], strict=True))
assert set(options) == {"-t", "-c", "-b", "-S", "-r", "-i"}
assert options["-S"] == "720x400" and options["-r"] == "Home shown after"
tree = Path(options["-c"])
assert tree == Path.cwd() == Path(os.environ["PWQ_TREE"])
tag = options["-t"]
out = tree / "target/playtest" / ("walk-" + tag)
assert Path(options["-b"]) == out / "launch-dialog-motion"
assert os.environ["ROADSIDE_WALK_OUT"] == ""
assert os.environ["WINIT_X11_SCALE_FACTOR"] == "1"
for key in ("DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XDG_DATA_HOME", "XDG_CONFIG_HOME"):
    assert key not in os.environ
assert Path(os.environ["XAUTHORITY"]) == out / "xauthority"
steps = options["-i"].split()
(out / "steps.json").write_text(json.dumps(steps))
assert steps[-1] == r"waitlog:^U025\sordinary\sprocess\sexited\scleanly$:15"
pointer = tag.startswith("dialog-motion-pointer.")
assert steps[-2] == ("click:1" if pointer else "key:Return:0.2")

fault = os.environ.get("MOTION_FAULT")
if fault == "walker-exit":
    sys.exit(22)
display = {"host-display": ":9", "remote-display": "host:124", "display-suffix": ":124.0"}.get(fault, ":124")
env = dict(os.environ, DISPLAY=display, BEVY_ASSET_ROOT=str(tree),
           XDG_DATA_HOME=str(out / "data"), XDG_CONFIG_HOME=str(out / "config"))
if fault == "external-config":
    env["XDG_CONFIG_HOME"] = str(out.parent)
if fault == "wayland":
    env["WAYLAND_SOCKET"] = "4"
if fault == "linked-config":
    config = out / "config"
    config.rmdir()
    config.symlink_to(out.parent, target_is_directory=True)
if fault == "reduce-on":
    settings = out / "data/aetherfall/settings.txt"
    settings.write_text(settings.read_text().replace(" = off", " = on"))
launch_args = [options["-b"], "--agent-playtest"]
if fault == "extra-args":
    launch_args.extend(["--settings", "/outside/settings.txt"])

log = out / "game.log"
with log.open("w") as stream:
    result = subprocess.run(launch_args, env=env, stdout=stream, text=True)
if result.returncode:
    sys.exit(result.returncode)
if fault == "no-clean-exit":
    log.write_text(log.read_text().replace("U025 ordinary process exited cleanly\n", ""))

# Paint button faces at shifted positions so the pointer steps must derive
# their coordinates from the first two screenshots.
for step in steps:
    if step.startswith("waitlog:") and step != steps[-1]:
        # Model the startup wait without sleeping or requiring an X server.
        pattern, seconds = step[len("waitlog:"):].rsplit(":", 1)
        assert 0 < float(seconds) <= 30
        if not re.search(pattern, log.read_text(), re.MULTILINE):
            sys.exit(f"waitlog timed out waiting for {pattern}")
    if not step.startswith("shot:"):
        continue
    name = step[5:]
    shot = out / f"{tag}-{name}.png"
    if name == "cancel-hover" and fault == "missing":
        continue
    if name == "cancel-hover" and fault == "stale-link":
        shot.symlink_to(next(out.parent.glob("walk-dialog-motion-keyboard.*/*-quit-cancel-focus.png")))
        continue
    cancel = "cancel" in name
    if fault == "swapped-hover" and pointer:
        cancel = not cancel
    x, width = (373, 92) if cancel else (477, 72)
    y = 206 - (2 if pointer else 0)
    draw = f"fill '#e5c064' rectangle {x},{y} {x+width-1},{y+43}"
    if fault != "flat":
        draw += f" fill '#fae39f' rectangle {x},{y} {x+width-1},{y}"
        draw += f" fill '#9c6d2e' rectangle {x},{y+43} {x+width-1},{y+43}"
    subprocess.run(["convert", "-size", "719x400" if fault == "dimensions" else "720x400",
                    "xc:#161c25", "-draw", draw, str(shot)], check=True)
'''


class DialogMotionWalkTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        self.tree = root / "queue checkout"
        self.base = self.tree / "target/playtest"
        self.binary = self.base / "aetherfall"
        factory = root / "factory"
        self.owner = root / "owner"
        self.owner.mkdir()
        self.owner_settings = self.owner / "aetherfall/settings.txt"
        self.owner_settings.parent.mkdir()
        self.owner_settings.write_text("display.reduce_motion = on\n")
        job = root / "job output"
        job.mkdir()
        (self.tree / "tools").mkdir(parents=True)
        shutil.copyfile(TOOLS / "walk_flags.sh", self.tree / "tools/walk_flags.sh")
        shutil.copyfile(TOOLS / "walk_dialogs.sh", self.tree / "tools/walk_dialogs.sh")
        self.executable(factory / "integrations/roadside/walk/walk.sh", WALKER)
        self.executable(self.binary, BINARY)
        self.env = dict(os.environ, PWQ_TREE=str(self.tree), PWQ_OUT=str(job), PWQ_GPU_TARGET="90",
                        DF_FACTORY=str(factory), DISPLAY=":9.0", WAYLAND_DISPLAY="owner-wayland",
                        WAYLAND_SOCKET="4", XDG_DATA_HOME=str(self.owner), XDG_CONFIG_HOME=str(self.owner),
                        ROADSIDE_WALK_OUT=str(self.owner))
        self.env.pop("MOTION_FAULT", None)

    @staticmethod
    def executable(path, script):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(script)
        path.chmod(0o700)

    def walk(self, *args, cwd=None, **overrides):
        env = dict(self.env, **overrides)
        env = {name: value for name, value in env.items() if value is not None}
        return subprocess.run(["sh", TOOLS / "walk_dialog_motion.sh", *args], cwd=cwd or self.tree,
                              env=env, capture_output=True, text=True, timeout=15)

    def outputs(self, route="*"):
        return set(self.base.glob(f"walk-dialog-motion-{route}.*"))

    def test_keyboard_and_pointer_routes_use_fresh_private_settings_and_dynamic_targets(self):
        result = self.walk(DISPLAY=None)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("ordinary keyboard and pointer Quit exits", result.stdout)
        keyboard, = self.outputs("keyboard")
        pointer, = self.outputs("pointer")
        keyboard_steps = json.loads((keyboard / "steps.json").read_text())
        self.assertEqual(keyboard_steps, [
            HOME_SURFACE_WAIT,
            *OPEN_QUIT,
            "shot:quit-cancel-focus",
            "key:Right:0.2",
            "sleep:1",
            "shot:quit-quit-focus",
            "key:Return:0.2",
            EXIT_WAIT,
        ])
        pointer_steps = json.loads((pointer / "steps.json").read_text())
        self.assertEqual(pointer_steps, [
            HOME_SURFACE_WAIT,
            "resize:roadside:720:400",
            *OPEN_QUIT,
            "at:513:228",
            "sleep:1",
            "shot:quit-hover",
            "at:419:228",
            "sleep:1",
            "shot:cancel-hover",
            "at:513:228",
            "sleep:1",
            "click:1",
            EXIT_WAIT,
        ])
        for steps in (keyboard_steps, pointer_steps):
            self.assertGreaterEqual(shortest_gap_between_menu_inputs(steps), MIN_MENU_INPUT_GAP)
        for out in (keyboard, pointer):
            self.assertIn(str(out), result.stdout)
            self.assertEqual(len(list(out.glob("*.png"))), 2)
            self.assertEqual(json.loads((out / "binary-argv.json").read_text()), [str(self.binary), "--no-frame-rate", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--rock-city"])
            self.assertFalse((out / "launch-dialog-motion").exists())
        self.assertEqual(self.owner_settings.read_text(), "display.reduce_motion = on\n")

    def test_gap_check_rejects_menu_inputs_sent_together(self):
        self.assertLess(shortest_gap_between_menu_inputs(["key:Up:0.2", "key:Return:0.2"]), MIN_MENU_INPUT_GAP)
        self.assertLess(shortest_gap_between_menu_inputs(["key:Up:0.2", "sleep:0.2", "click:1"]), MIN_MENU_INPUT_GAP)

    def test_non_bc_fallback_runs_both_quit_routes(self):
        result = self.walk(MOTION_FAULT="no-bc")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("ordinary keyboard and pointer Quit exits", result.stdout)
        for route in ("keyboard", "pointer"):
            out, = self.outputs(route)
            log = (out / "game.log").read_text()
            self.assertIn("Rock City surfaces using grey fallback without BC support", log)
            self.assertNotIn("surface ready", log)
            self.assertEqual(len(list(out.glob("*.png"))), 2)

    def test_missing_masonry_readiness_stops_each_route_before_capture(self):
        for route in ("keyboard", "pointer"):
            with self.subTest(route=route):
                previous = self.outputs(route)
                result = self.walk(MOTION_FAULT=f"no-surface-{route}")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("waitlog timed out", result.stderr)
                self.assertIn("Motion walker failed", result.stderr)
                out, = self.outputs(route) - previous
                self.assertIn("Rock City metal surface ready", (out / "game.log").read_text())
                self.assertFalse(list(out.glob("*.png")))
                self.assertFalse((out / "launch-dialog-motion").exists())

    def test_requires_grouped_queue_context_and_exact_binary(self):
        for kwargs in ({"PWQ_TREE": None}, {"PWQ_OUT": "relative"}, {"PWQ_GPU_TARGET": ""},
                       {"cwd": self.owner}):
            with self.subTest(kwargs=kwargs):
                self.assertNotEqual(self.walk(**kwargs).returncode, 0)
        self.assertNotEqual(self.walk("--settings", str(self.owner_settings)).returncode, 0)
        foreign = self.binary.with_name("other-binary")
        self.binary.rename(foreign)
        result = self.walk()
        self.assertIn("Expected the queued binary", result.stderr)
        self.binary.symlink_to(foreign)
        self.assertIn("Expected the queued binary", self.walk().stderr)
        self.assertFalse(self.outputs())

    def test_launcher_refuses_foreign_paths_displays_settings_and_flags(self):
        cases = {"host-display": "host display", "remote-display": "private Xvfb",
                 "display-suffix": "private Xvfb", "wayland": "host display",
                 "external-config": "private motion walker paths", "linked-config": "private walk directory",
                 "reduce-on": "Reduce motion off", "extra-args": "standard walker launch flag"}
        for fault, error in cases.items():
            with self.subTest(fault=fault):
                previous = self.outputs()
                result = self.walk(MOTION_FAULT=fault)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(error, result.stderr)
                out, = self.outputs() - previous
                self.assertFalse((out / "binary-argv.json").exists())

    def test_stale_evidence_cannot_cover_a_missing_capture(self):
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        old, = self.outputs("pointer")
        stale = next(old.glob("*-cancel-hover.png"))
        old_bytes = stale.read_bytes()
        for fault in ("missing", "stale-link"):
            with self.subTest(fault=fault):
                result = self.walk(MOTION_FAULT=fault)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Expected fresh PNG", result.stderr)
        self.assertEqual(len(self.outputs("pointer")), 3)
        self.assertEqual(stale.read_bytes(), old_bytes)

    def test_log_elevation_and_walker_failures_reject_the_attempt(self):
        cases = {"walker-exit": "Motion walker failed", "binary-exit": "Motion walker failed",
                 "no-clean-exit": "ordinary Home startup and clean exit", "settings-log": "isolated windowed",
                 "settings-after": "Reduce motion off", "scale": "Expected 1x scale",
                 "agent-log": "Unexpected game or settings log", "forced-motion": "Unexpected game or settings log",
                 "runtime-error": "Unexpected game or settings log", "match": "ordinary Home startup and clean exit",
                 "flat": "raised brass bevel", "swapped-hover": "Expected brass focus near",
                 "dimensions": "Expected fresh PNG"}
        for fault, error in cases.items():
            with self.subTest(fault=fault):
                result = self.walk(MOTION_FAULT=fault)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(error, result.stderr)
                self.assertNotIn("Verified settled raised brass choices", result.stdout)


if __name__ == "__main__":
    unittest.main()

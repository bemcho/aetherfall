import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
TAG = "dialogs-720x400-1x"
KEYBOARD_SHOTS = ("resolution-confirm", "settings", "pause", "quit-cancel-focus", "quit-quit-focus")
HOVER_SHOTS = ("quit-hover", "cancel-hover")
CAPTURE_ROOT = os.environ.get("DIALOG_CAPTURE_ROOT")

WALK = r'''#!/usr/bin/env python3
import json, os, struct, sys, zlib
from pathlib import Path

args = sys.argv[1:]
assert args[13:-1] == ["--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people"]
args = args[:13] + args[-1:]
assert len(args) == 14
options = dict(zip(args[::2], args[1::2]))
assert options["--"] == "--rock-city"
assert options["-b"] == "target/playtest/aetherfall"
assert options["-S"] == "720x400"
assert options["-r"] == "Home shown after"
assert os.environ["ROADSIDE_WALK_OUT"] == ""
assert os.environ["WINIT_X11_SCALE_FACTOR"] == "1"
assert "winit::platform_impl::linux::x11::window=info" in os.environ["RUST_LOG"]

tree = Path(options["-c"])
tag = options["-t"]
hover = tag.endswith("-hover")
out = tree / "target/playtest" / ("walk-" + tag)
settings = out / "data/aetherfall/settings.txt"
start = "720x400" if hover else "700x390"
assert settings.read_text() == f"display.mode = windowed\ndisplay.size = {start}\ngame.gardens = off\ngame.clouds = off\ngame.tooltips = off\ngame.next_step = off\n"
steps = options["-i"].split()
(out / "steps.json").write_text(json.dumps(steps))
fault = os.environ.get("DIALOG_FAULT", "")
scale = 2 if fault == "scale" else 1
log = f"Guessed window scale factor: {scale}\nAgent playtest quit shortcut: F12\nHome ready\n"
log += "Home shown after 2500 ms\n"
if fault == "match":
    log += "Game ready\n"
for size in (start, "720x400"):
    path = "some-other-settings.txt" if fault == "settings-path" else settings
    log += f"Display settings: file={path} mode=windowed size={size} window={size}\n"
(out / "game.log").write_text(log)
if fault != "reverted":
    settings.write_text("display.mode = windowed\ndisplay.size = 720x400\n")

def chunk(name, data):
    payload = name + data
    return struct.pack(">I", len(data)) + payload + struct.pack(">I", zlib.crc32(payload))

def screenshot(shot):
    width = 719 if fault == "dimensions" else 720
    rows = [bytearray(1 + width * 3) for _ in range(400)]

    def rect(x, y, w, h, color):
        for row in rows[y:y+h]:
            row[1+x*3:1+(x+w)*3] = bytes(color) * w

    def button(x, y, w):
        rect(x-5, y-5, w+10, 54, (234, 208, 148))  # Focus outline.
        rect(x-3, y-3, w+6, 50, (25, 30, 38))
        surface = fault.removeprefix(f"{shot}-")
        for dy in range(44):
            shade = 0 if surface in ("flat", "uniform-border") else dy
            rect(x, y+dy, w, 1, (229-shade, 192-shade, 100-shade))
        if surface == "uniform-border":
            # Simulate the dark lower line of a flat, uniformly outlined face.
            border = (156, 109, 46)
            rect(x, y, w, 1, border)
            rect(x, y+43, w, 1, border)
            rect(x, y, 1, 44, border)
            rect(x+w-1, y, 1, 44, border)
        elif surface != "flat":
            rect(x, y, w, 1, (250, 227, 159))
            if surface != "no-bottom-bevel":
                rect(x, y+43, w, 1, (156, 109, 46))
        rect(x+10, y+15, w-20, 10, (27, 33, 40))  # Ink across the center.

    shift = int(os.environ.get("DIALOG_SHIFT", "0"))
    cancel, quit, y = 418 + shift, 522 + shift, 202 - shift
    if shot.endswith("-focus"):
        rect(240, 156, 80, 20, (231, 221, 193))  # Light title.
        if shot == "quit-cancel-focus":
            button(quit if fault == "swapped" else cancel, y, 92)
        elif fault != "no-gold":
            left = {"swapped": cancel, "same": cancel, "overlap": cancel + 40}.get(fault, quit)
            button(left, y + (16 if fault == "off-row" else 0), 72)
            if fault == "ambiguous":
                button(140, y, 72)
    elif shot.endswith("-hover"):
        target = shot.removesuffix("-hover")
        other = "cancel" if target == "quit" else "quit"
        shown = {
            "hover-stuck-cancel": ("cancel",),
            "hover-stuck-quit": ("quit",),
            "hover-swapped": (other,),
            f"{shot}-no-gold": (),
            f"{shot}-ambiguous": (target, other),
        }.get(fault, (target,))
        buttons = {"cancel": (cancel, 92), "quit": (quit, 72)}
        lift = 4 if fault == f"{shot}-off-row" else 3
        x_shift = int(fault == f"{shot}-off-column")
        for name in shown:
            left, button_width = buttons[name]
            button(left + x_shift, y - lift, button_width)

    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", width, 400, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(b"".join(rows))) + chunk(b"IEND", b""))

captures = os.environ.get("DIALOG_CAPTURE_ROOT")
for step in steps:
    if step.startswith("shot:") and not (fault == "missing" and step == "shot:cancel-hover"):
        shot = step[5:]
        image = out / f"{tag}-{shot}.png"
        image.write_bytes((Path(captures) / out.name / image.name).read_bytes()
                          if captures else screenshot(shot))
sys.exit(23 if fault == "exit" and hover else 0)
'''


class DialogWalkTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        scratch = Path(directory.name)
        self.tree = scratch / "queue checkout"
        self.directories = self.tree / "target/playtest"
        factory = scratch / "factory"
        self.executable(factory / "integrations/roadside/walk/walk.sh", WALK)
        self.env = dict(os.environ, PWQ_TREE=str(self.tree), DF_FACTORY=str(factory),
                        ROADSIDE_WALK_OUT=str(scratch / "foreign"), DIALOG_CAPTURE_ROOT="")

    @staticmethod
    def executable(path, script):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(script)
        path.chmod(0o755)

    def walk(self, **overrides):
        return subprocess.run(["sh", ROOT / "tools/walk_dialogs.sh"], env=dict(self.env, **overrides),
                              capture_output=True, text=True, timeout=10)

    def test_isolated_group_retains_every_shot(self):
        verify = json.loads((ROOT / "pwq.json").read_text())["phases"]["verify"]
        index = verify["run"].index('sh "$PWQ_TREE/tools/walk_dialogs.sh"')
        self.assertIn([index, index], verify["walk_groups"])
        self.assertIn("target/playtest/walk-*/**", verify["keep"])
        for shift in (0, 36):
            with self.subTest(shift=shift):
                result = self.walk(DIALOG_SHIFT=str(shift))
                self.assertEqual(result.returncode, 0, result.stderr)
                for tag, shots in ((TAG, KEYBOARD_SHOTS), (f"{TAG}-hover", HOVER_SHOTS)):
                    with self.subTest(tag=tag):
                        out = self.directories / f"walk-{tag}"
                        self.assertEqual({p.name for p in out.glob("*.png")},
                                         {f"{tag}-{shot}.png" for shot in shots})
                        steps = json.loads((out / "steps.json").read_text())
                        self.assertEqual([step[5:] for step in steps if step.startswith("shot:")], list(shots))
                        if tag == TAG:
                            self.assertEqual(steps[-4:], ["key:Right:0.2", "sleep:0.5",
                                                          "shot:quit-quit-focus", "key:Return:0.2"])
                            # Two steps up to Settings, and one up from Revert to Keep.
                            self.assertEqual(steps[:7], [
                                "sleep:1", "at:0:0", "key:Escape:0.2", "sleep:0.5",
                                "key:Up:0.2", "key:Up:0.2", "key:Return:0.2"])
                            kept = steps.index("shot:resolution-confirm") + 1
                            self.assertEqual(steps[kept:kept + 2], ["key:Up:0.2", "key:Return:0.2"])
                            self.assertTrue(any(step.startswith("waitlog:Display") for step in steps))
                        else:
                            quit_at = f"at:{558 + shift}:{224 - shift}"
                            cancel_at = f"at:{464 + shift}:{224 - shift}"
                            self.assertEqual(steps[-9:], [quit_at, "sleep:0.5", "shot:quit-hover",
                                                          cancel_at, "sleep:0.5", "shot:cancel-hover",
                                                          quit_at, "sleep:0.3", "click:1"])

    def test_rejects_bad_runtime_evidence(self):
        for fault, message in (("scale", "Expected 1x scale"), ("match", "Unexpected startup sequence"),
                               ("settings-path", "Expected isolated windowed"), ("reverted", "to be kept"),
                               ("dimensions", "Expected fresh PNG")):
            with self.subTest(fault=fault):
                result = self.walk(DIALOG_FAULT=fault)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(message, result.stderr)

    def test_requires_distinct_buttons_in_horizontal_order(self):
        for fault in ("no-gold", "ambiguous", "swapped", "same", "overlap", "off-row"):
            with self.subTest(fault=fault):
                result = self.walk(DIALOG_FAULT=fault)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Could not locate distinct horizontal Cancel and Quit focus buttons", result.stderr)
                self.assertFalse((self.directories / f"walk-{TAG}-hover").exists())

    def test_hover_focus_must_move_between_keyboard_targets(self):
        for fault, shot in (("hover-stuck-cancel", "quit-hover"),
                            ("hover-stuck-quit", "cancel-hover"),
                            ("hover-swapped", "quit-hover")):
            with self.subTest(fault=fault):
                result = self.walk(DIALOG_FAULT=fault)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Expected brass focus near", result.stderr)
                self.assertIn(f"-{shot}.png", result.stderr)

    def test_each_hover_shot_needs_one_brass_face_at_its_target(self):
        for shot in HOVER_SHOTS:
            for fault, message in (("no-gold", "Expected one brass focus button"),
                                   ("ambiguous", "Expected one brass focus button"),
                                   ("off-row", "Expected brass focus near"),
                                   ("off-column", "Expected brass focus near")):
                with self.subTest(shot=shot, fault=fault):
                    result = self.walk(DIALOG_FAULT=f"{shot}-{fault}")
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn(message, result.stderr)
                    self.assertIn(f"-{shot}.png", result.stderr)

    def test_requires_brass_elevation_in_each_focus_and_hover_shot(self):
        for shot in (*KEYBOARD_SHOTS[-2:], *HOVER_SHOTS):
            with self.subTest(shot=shot):
                result = self.walk(DIALOG_FAULT=f"{shot}-flat")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Expected raised brass bevel", result.stderr)
                self.assertIn(f"-{shot}.png", result.stderr)

    def test_rejects_a_uniform_border_or_missing_lower_bevel(self):
        for surface in ("uniform-border", "no-bottom-bevel"):
            with self.subTest(surface=surface):
                result = self.walk(DIALOG_FAULT=f"quit-hover-{surface}")
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Expected raised brass bevel", result.stderr)
                self.assertIn("-quit-hover.png", result.stderr)

    @unittest.skipUnless(CAPTURE_ROOT, "set DIALOG_CAPTURE_ROOT to a retained playtest directory")
    def test_retained_captures(self):
        result = self.walk(DIALOG_CAPTURE_ROOT=CAPTURE_ROOT)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("raised Cancel and Quit on keyboard and hover", result.stdout)

    def test_rejects_nonzero_exit_and_stale_hover_shot(self):
        result = self.walk(DIALOG_FAULT="exit")
        self.assertEqual(result.returncode, 23, result.stderr)
        # The previous invocation wrote every shot but failed to exit cleanly.
        result = self.walk(DIALOG_FAULT="missing")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("cancel-hover.png", result.stderr)


if __name__ == "__main__":
    unittest.main()

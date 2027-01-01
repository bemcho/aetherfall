from io import BytesIO
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
import zlib

from PIL import Image


ADAPTER = Path(__file__).with_name("walk_table_pilot.sh").resolve()
SHOTS = ("opening", "hall-far", "hall-near", "rim-far", "rim-near")
STEPS = r"""
sleep:0.5 shot:opening
scroll:-24 sleep:1 key:Down:1 sleep:0.3 key:Up:0.30 sleep:1 shot:hall-far
scroll:12 sleep:1 shot:hall-near
scroll:-24 sleep:1 key:Down:1 sleep:0.3 key:Left:0.24 sleep:1 shot:rim-far
scroll:12 sleep:1 shot:rim-near
key:Escape:0.2 sleep:0.5 key:Up:0.2 sleep:0.3 key:Return:0.2
sleep:0.5 key:Right:0.2 sleep:0.3 key:Return:0.2
waitlog:^Table\spilot\sHome\sprocess\sexited\scleanly$:15
""".split()

WALKER = r'''
import os
from pathlib import Path
import subprocess
import sys

args = sys.argv[1:]
assert len(args) == 12
options = dict(zip(args[::2], args[1::2]))
assert set(options) == {"-t", "-c", "-b", "-S", "-r", "-i"}
assert options["-S"] == "1280x720" and options["-r"] == "Home shown after"
assert os.environ["ROADSIDE_WALK_OUT"] == ""
assert os.environ["WINIT_X11_SCALE_FACTOR"] == "1"
tree = Path(options["-c"])
assert tree == Path(os.environ["PWQ_TREE"])
tag = options["-t"]
assert tag.startswith("table-pilot.")
out = tree / "target/playtest" / ("walk-" + tag)
assert Path(options["-b"]) == out / "launch-table-pilot"
assert {entry.name for entry in out.iterdir()} == {
    "data", "launch-table-pilot", ".capture-start"
}
assert (out / "data/aetherfall/settings.txt").read_text() == (
    "display.mode = windowed\ndisplay.size = 1280x720\ngame.gardens = off\ngame.clouds = off\ngame.tooltips = off\ngame.next_step = off\n"
)
(out / "steps.txt").write_text(options["-i"])

fault = os.environ.get("PILOT_FAULT")
capture = Path(os.environ["PILOT_FRAME"])
for step in options["-i"].split():
    if not step.startswith("shot:"):
        continue
    name = step.removeprefix("shot:")
    shot = out / f"{tag}-{name}.png"
    if name == "rim-near" and fault == "missing":
        continue
    if name == "rim-near" and fault == "symlink":
        shot.symlink_to(capture)
        continue
    if name == os.environ.get("PILOT_BAD_SHOT"):
        shot.write_bytes(Path(os.environ["PILOT_BAD_FRAME"]).read_bytes())
    elif name == "rim-near" and fault == "empty":
        shot.touch()
    else:
        shot.write_bytes(capture.read_bytes())
    if name == "rim-near" and fault == "stale":
        os.utime(shot, (1, 1))

log = out / "game.log"
with log.open("w") as stream:
    result = subprocess.run([options["-b"], "--agent-playtest"], stdout=stream, cwd=tree)
if fault == "no-clean-exit":
    log.write_text("Home ready\n")
sys.exit(result.returncode)
'''

BINARY = """#!/bin/sh
[ "$*" = "--no-frame-rate --reduce-motion --no-edge-pan --short-splash --no-sky-flashes --no-sound --still-people --rock-city" ] || exit 4
printf '%s\\n' '2026-12-13T12:00:00Z INFO aetherfall::home: Home ready'
echo 'Home shown after 3100 ms: rock-city'
case "$PILOT_FAULT" in
    match) printf '%s\\n' '2026-12-13T12:00:01Z INFO aetherfall: Game ready' ;;
    error) printf '%s\\n' '2026-12-13T12:00:01Z ERROR bevy_render: pipeline failed' ;;
    shader) printf '%s\\n' 'failed to compile shader' ;;
    binary-exit) exit 23 ;;
esac
"""


def capture_bytes(size=(1280, 720), mode="RGB", pixel=(80, 120, 160), image_format="PNG"):
    image = Image.new(mode, size)
    image.putpixel((0, 0), pixel)
    encoded = BytesIO()
    image.save(encoded, format=image_format)
    return encoded.getvalue()


class TablePilotWalkTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        self.tree = root / "checkout"
        self.base = self.tree / "target/playtest"
        self.base.mkdir(parents=True)
        (self.tree / "tools").symlink_to(ADAPTER.parent)
        out = root / "job-output"
        out.mkdir()
        factory = root / "df"
        walker = factory / "integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(f"#!{sys.executable}\n{WALKER}")
        walker.chmod(0o700)
        binary = self.base / "aetherfall"
        binary.write_text(BINARY)
        binary.chmod(0o700)
        capture = root / "capture.png"
        self.capture = capture_bytes()
        capture.write_bytes(self.capture)
        self.bad_capture = root / "bad-capture"
        self.env = dict(os.environ, PWQ_TREE=str(self.tree), PWQ_OUT=str(out),
                        PWQ_GPU_TARGET="90", DF_FACTORY=str(factory),
                        ROADSIDE_WALK_OUT="unused", PILOT_FRAME=str(capture))

    def run_adapter(self, fault="", *args, **env):
        return subprocess.run(
            ["sh", str(ADAPTER), *args], cwd=self.tree, text=True, capture_output=True,
            env=dict(self.env, PILOT_FAULT=fault, **env), timeout=5,
        )

    def test_comparison_reuses_inputs_and_keeps_each_run(self):
        for _ in range(2):
            result = self.run_adapter()
            self.assertEqual(result.returncode, 0, result.stderr)
        walks = list(self.base.glob("walk-table-pilot.*"))
        self.assertEqual(len(walks), 2)
        for walk in walks:
            self.assertEqual((walk / "steps.txt").read_text().split(), STEPS)
            tag = walk.name.removeprefix("walk-")
            self.assertEqual({p.name for p in walk.glob("*.png")},
                             {f"{tag}-{shot}.png" for shot in SHOTS})
            self.assertIn("Table pilot Home process exited cleanly",
                          (walk / "game.log").read_text())

    def test_rejects_missing_empty_stale_or_symlink_picture(self):
        for fault, message in [("missing", "Missing or invalid screenshot"),
                               ("empty", "Missing or invalid screenshot"),
                               ("stale", "Stale screenshot"),
                               ("symlink", "Missing or invalid screenshot")]:
            with self.subTest(fault=fault):
                result = self.run_adapter(fault)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(message, result.stderr)
                self.assertIn("rim-near.png", result.stderr)

    def test_rejects_pngs_with_invalid_format_size_or_encoding(self):
        # Damage the zlib header and repair the IDAT CRC so verify alone passes.
        invalid_pixels = bytearray(self.capture)
        idat = invalid_pixels.index(b"IDAT")
        length = int.from_bytes(invalid_pixels[idat - 4:idat], "big")
        crc = idat + 4 + length
        invalid_pixels[idat + 4] ^= 0xFF
        invalid_crc = bytes(invalid_pixels)
        invalid_pixels[crc:crc + 4] = zlib.crc32(invalid_pixels[idat:crc]).to_bytes(4, "big")
        invalid_end = "cannot decode PNG (missing or damaged IEND chunk)"
        for shot, capture, reason in (
            ("opening", b"stub capture", "cannot decode PNG"),
            ("hall-near", capture_bytes(image_format="GIF"), "cannot decode PNG"),
            ("hall-far", capture_bytes(size=(1279, 720)), "expected 1280x720 PNG, got 1279x720"),
            ("rim-far", self.capture[:-1], invalid_end),
            ("rim-near", self.capture[:-1] + b"\x00", invalid_end),
            ("rim-near", invalid_crc, "cannot decode PNG"),
            ("rim-near", invalid_pixels, "cannot decode PNG"),
        ):
            with self.subTest(shot=shot, reason=reason):
                self.assert_rejected_capture(shot, capture, reason)

    def test_rejects_solid_rgb_even_if_alpha_varies(self):
        self.assert_rejected_capture("opening", capture_bytes(pixel=(0, 0, 0)), "solid RGB frame")
        alpha_only = capture_bytes(mode="RGBA", pixel=(0, 0, 0, 255))
        self.assert_rejected_capture("rim-near", alpha_only, "solid RGB frame")

    def assert_rejected_capture(self, shot, capture, reason):
        self.bad_capture.write_bytes(capture)
        result = self.run_adapter(PILOT_BAD_SHOT=shot, PILOT_BAD_FRAME=str(self.bad_capture))
        self.assertEqual(result.returncode, 1, result.stderr)
        walk = Path(result.stdout.splitlines()[0].removeprefix("Table pilot evidence at "))
        tag = walk.name.removeprefix("walk-")
        path = walk / f"{tag}-{shot}.png"
        self.assertIn(f"{path}: {reason}", result.stderr)
        self.assertEqual(path.read_bytes(), capture)
        self.assertEqual(len(list(walk.glob("*.png"))), len(SHOTS))
        self.assertNotIn("captured five views", result.stdout)

    def test_rejects_game_errors_or_unexpected_lifecycle(self):
        for fault, message in [("error", "game errors"), ("shader", "game errors"),
                               ("match", "Expected ordinary Home"),
                               ("no-clean-exit", "Expected ordinary Home")]:
            with self.subTest(fault=fault):
                result = self.run_adapter(fault)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn(message, result.stderr)

    def test_propagates_walker_failure(self):
        result = self.run_adapter("binary-exit")
        self.assertEqual(result.returncode, 23, result.stderr)
        self.assertIn("walker failed", result.stderr)

    def test_rejects_nonqueued_and_scenario_invocations(self):
        for result in (self.run_adapter(PWQ_GPU_TARGET=""),
                       self.run_adapter("", "--scenario", "test.ron")):
            self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(list(self.base.glob("walk-table-pilot.*")), [])

"""Offline tests of the opt-in Rock City sky walk's DF adapter contract."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
TIMED_SHOT = "zoom-1500-sky-on-timed"
NIGHT_SHOT = "zoom-1500-sky-on-light-night"
SHOTS = (
    "zoom-1500-sky-off",
    "zoom-1500-sky-on",
    TIMED_SHOT,
    "zoom-1500-sky-on-light-dawn",
    NIGHT_SHOT,
    "zoom-1500-sky-on-light-original-restored",
    "zoom-1500-sky-on-panned",
    "zoom-200-sky-off",
    "zoom-200-sky-on",
    "zoom-200-sky-on-panned",
)
STEPS = r"""
waitlog:(?:^|:\s)Agent\splaytest\squit\sshortcut:\sF12$:30 waitlog:(?:^|:\s)Home\sready$:30
at:640:360 sleep:2 scroll:-36 sleep:1 key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\sdisabled$:30 sleep:1
shot:zoom-1500-sky-off key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\senabled$:30 sleep:1
shot:zoom-1500-sky-on sleep:3 shot:zoom-1500-sky-on-timed
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\sdawn$:30 sleep:1 shot:zoom-1500-sky-on-light-dawn
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\snight$:30 sleep:1 shot:zoom-1500-sky-on-light-night
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\soriginal$:30 sleep:1 shot:zoom-1500-sky-on-light-original-restored
key:Right:0.30 sleep:1 shot:zoom-1500-sky-on-panned
key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\sdisabled$:30
key:Right:1.2 key:Up:1.2 scroll:12 sleep:1
shot:zoom-200-sky-off key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\senabled$:30 sleep:1
shot:zoom-200-sky-on key:Left:0.6 sleep:1 shot:zoom-200-sky-on-panned
key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\sdisabled$:30
""".split()

FAKE_WALK = r"""
import json
import os
from pathlib import Path
import re
import struct
import sys
import zlib

from PIL import Image

args = sys.argv[1:]
assert args[0] == "-t"
tag = args[1]
tree = Path.cwd()
assert args[-8:] == ["--", "--no-frame-rate", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--rock-city"], args
assert args[2:-9] == [
    "-c", str(tree), "-b", "target/playtest/aetherfall",
    "-S", "1280x720", "-r", "Home shown after", "-i",
], args
assert os.environ["ROADSIDE_WALK_OUT"] == ""
assert not ({"DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XDG_DATA_HOME",
             "XDG_CONFIG_HOME"} & os.environ.keys())
out = tree / "target/playtest" / f"walk-{tag}"
start = (out / ".capture-start").stat().st_mtime_ns
mode = os.environ["FAKE_WALK_MODE"]
steps = args[-9].split()
receipt = {"steps": steps, "quit": None}


def save_receipt():
    (out / "fake-adapter.json").write_text(json.dumps(receipt))


def newer(path, index):
    timestamp = start + index * 1_000_000_000
    os.utime(path, ns=(timestamp, timestamp))


log = out / "game.log"
lines = []


def emit(message, module="aetherfall::home"):
    lines.append(f"2026-12-14T08:00:00Z  INFO {module}: {message}")
    log.write_text("\n".join(lines) + "\n")
    newer(log, 1)


def png_chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def capture(name, index):
    path = out / f"{tag}-{name}.png"
    target = "zoom-1500-sky-on-timed" if mode.startswith("timed-") else "zoom-1500-sky-on-light-night"
    fault = mode.removeprefix("timed-") if name == target else ""
    if fault == "missing":
        return
    if fault == "symlink":
        path.symlink_to(f"{tag}-zoom-1500-sky-on.png")
        return
    # Lighting samples and a timed repeat can match the baseline.
    color = 2 if name.startswith("zoom-1500-sky-on-light-") or fault == "identical" else index
    size = (640, 360) if fault == "wrong-size" else (1280, 720)
    with Image.new("RGB", size) as frame:
        if fault != "blank":
            frame.putpixel((10, 10), (1 if mode == "duplicate" else color, 200, 30))
        frame.save(path)
    if fault == "undecodable":
        # Valid chunk CRCs with an empty pixel stream. Pillow verify() passes.
        header = struct.pack(">IIBBBBB", 1280, 720, 8, 2, 0, 0, 0)
        path.write_bytes(b"\x89PNG\r\n\x1a\n" + png_chunk(b"IHDR", header)
                         + png_chunk(b"IDAT", zlib.compress(b"")) + png_chunk(b"IEND", b""))
        with Image.open(path) as frame:
            frame.verify()
    newer(path, index - 1 if fault == "stale" else index)


save_receipt()
if mode != "no-f12":
    emit("Agent playtest quit shortcut: F12", module="gt_playtest")
emit("Home ready")
emit("Home shown after 2500 ms")
offset = shot_count = toggles = light_changes = 0
for step in steps:
    if step == "key:F6:0.2":
        toggles += 1
        if toggles != 4 or mode not in {"activation-timeout", "missing-marker"}:
            emit("Home sky disabled" if toggles % 2 else "Home sky enabled")
    elif step == "key:F4:0.2":
        light = ("dawn", "night", "original")[light_changes]
        light_changes += 1
        if light == "dawn" and mode == "wrong-light-order":
            # The Dawn wait can skip the early Night marker.
            emit("Home light night", module="aetherfall::home::preview_light")
        if light != "night" or mode != "light-timeout":
            emit(f"Home light {light}", module="aetherfall::home::preview_light")
    elif step.startswith("waitlog:"):
        pattern, timeout = step[len("waitlog:"):].rsplit(":", 1)
        assert float(timeout) > 0
        for index, line in enumerate(lines[offset:], offset + 1):
            if re.search(pattern, line):
                offset = index
                break
        else:
            if mode != "missing-marker":
                sys.exit(f"waitlog timed out waiting for {pattern}")
    elif step.startswith("shot:"):
        shot_count += 1
        capture(step[5:], shot_count)
if mode == "match":
    emit("Game ready")
if mode == "render-error":
    emit("failed to compile shader")
receipt["quit"] = "F12"
save_receipt()
if mode == "bad-exit":
    sys.exit("game exited 4")
"""


class RockSkyWalkTest(unittest.TestCase):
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
        shutil.copyfile(TOOLS / "check_rock_preview.py", self.tree / "tools/check_rock_preview.py")
        walker = root / "factory/integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(f"#!{sys.executable}\n{FAKE_WALK}")
        walker.chmod(0o700)
        job = root / "job"
        job.mkdir()
        self.env = os.environ | {
            "PWQ_GPU_TARGET": "90",
            "PWQ_TREE": str(self.tree),
            "PWQ_OUT": str(job),
            "DF_FACTORY": str(root / "factory"),
            "ROADSIDE_WALK_OUT": str(root / "other-walk"),
            "DISPLAY": ":99",
            "WAYLAND_DISPLAY": "wayland-0",
            "WAYLAND_SOCKET": "7",
            "XDG_DATA_HOME": str(root / "owner-data"),
            "XDG_CONFIG_HOME": str(root / "owner-config"),
        }

    def run_walk(self, mode="normal", **overrides):
        return subprocess.run(
            ["sh", str(TOOLS / "walk_rock_sky.sh")],
            cwd=self.tree,
            env=self.env | {"FAKE_WALK_MODE": mode} | overrides,
            capture_output=True,
            text=True,
            timeout=10,
        )

    def test_orders_home_inputs_and_retains_two_fresh_runs(self):
        for _ in range(2):
            run = self.run_walk()
            self.assertEqual(run.returncode, 0, run.stderr)
            self.assertIn("exited cleanly via F12", run.stdout)
        outputs = list(self.base.glob("walk-rock-sky.*"))
        self.assertEqual(len(outputs), 2)
        for out in outputs:
            with self.subTest(out=out):
                tag = out.name.removeprefix("walk-")
                self.assertEqual(
                    {path.name for path in out.glob("*.png")},
                    {f"{tag}-{shot}.png" for shot in SHOTS},
                )
                receipt = json.loads((out / "fake-adapter.json").read_text())
                self.assertEqual(receipt, {"steps": STEPS, "quit": "F12"})
                self.assertFalse((out / ".capture-start").exists())

    def test_missing_stale_undecodable_and_reused_frames_fail(self):
        for mode, diagnostic, shot in (
            ("missing", "Missing regular evidence file", NIGHT_SHOT),
            ("stale", "Stale or out-of-order evidence file", NIGHT_SHOT),
            ("undecodable", "cannot decode PNG", NIGHT_SHOT),
            ("duplicate", "Duplicate Rock City sky screenshots", SHOTS[1]),
        ):
            with self.subTest(mode=mode):
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)
                self.assertIn(f"{shot}.png", run.stderr)

    def test_requires_fresh_regular_nonblank_timed_png_at_walk_size(self):
        for fault, diagnostic in (
            ("missing", "Missing regular evidence file"),
            ("symlink", "Missing regular evidence file"),
            ("stale", "Stale or out-of-order evidence file"),
            ("undecodable", "cannot decode PNG"),
            ("wrong-size", "expected 1280x720 PNG, got 640x360"),
            ("blank", "Blank Rock City sky screenshot"),
        ):
            with self.subTest(fault=fault):
                run = self.run_walk(f"timed-{fault}")
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)
                self.assertIn(f"{TIMED_SHOT}.png", run.stderr)

    def test_accepts_fresh_timed_capture_identical_to_first(self):
        run = self.run_walk("timed-identical")
        self.assertEqual(run.returncode, 0, run.stderr)
        out, = self.base.glob("walk-rock-sky.*")
        tag = out.name.removeprefix("walk-")
        self.assertEqual(
            (out / f"{tag}-{TIMED_SHOT}.png").read_bytes(),
            (out / f"{tag}-zoom-1500-sky-on.png").read_bytes(),
        )

    def test_missing_night_marker_stops_before_its_capture_and_pan(self):
        run = self.run_walk("light-timeout")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn(r"waitlog timed out waiting for ^\S+\s+INFO\s+\S+:\sHome\slight\snight$", run.stderr)
        out, = self.base.glob("walk-rock-sky.*")
        tag = out.name.removeprefix("walk-")
        self.assertEqual(
            {path.name for path in out.glob("*.png")},
            {f"{tag}-{shot}.png" for shot in SHOTS[:4]},
        )

    def test_failed_second_activation_stops_before_close_sky_on_shot(self):
        run = self.run_walk("activation-timeout")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn(r"waitlog timed out waiting for (?:^|:\s)Home\ssky\senabled$", run.stderr)
        self.assertIn("Rock City sky walker failed", run.stderr)
        out, = self.base.glob("walk-rock-sky.*")
        tag = out.name.removeprefix("walk-")
        self.assertEqual(
            {path.name for path in out.glob("*.png")},
            {f"{tag}-{shot}.png" for shot in SHOTS[:-2]},
        )

    def test_rejects_bad_markers_errors_and_unclean_exit(self):
        for mode, diagnostic in (
            ("missing-marker", "Unexpected Rock City sky log sequence"),
            ("wrong-light-order", "Unexpected Rock City sky log sequence"),
            ("match", "Game ready"),
            ("no-f12", "waitlog timed out"),
            ("render-error", "failed to compile shader"),
            ("bad-exit", "game exited 4"),
        ):
            with self.subTest(mode=mode):
                run = self.run_walk(mode)
                self.assertNotEqual(run.returncode, 0)
                self.assertIn(diagnostic, run.stderr)
                self.assertNotIn("exited cleanly via F12", run.stdout)

    def test_refuses_to_launch_outside_queue(self):
        run = self.run_walk(PWQ_GPU_TARGET="")
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("Expected grouped DF verify", run.stderr)
        self.assertEqual(list(self.base.glob("walk-*")), [])

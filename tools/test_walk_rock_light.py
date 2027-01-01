"""Exercise the opt-in lighting walk with a synthetic DF walker and the real sheet."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from PIL import Image

from rock_light_sheet import CAPTURES


TOOLS = Path(__file__).resolve().parent
STUB = r"""
import os
from pathlib import Path
import re
import sys

from PIL import Image

tree = Path.cwd()
args = sys.argv[1:]
tag = args[1]
assert tag.startswith("rock-light.")
assert args[-9:] == ["--", "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--rock-city"], args
assert args[:-10] == [
    "-t", tag, "-c", str(tree), "-b", "target/playtest/aetherfall",
    "-S", "1920x1080", "-r", "Home ready", "-i",
], args
out = tree / "target/playtest" / f"walk-{tag}"
assert not os.environ["ROADSIDE_WALK_OUT"]
assert "DISPLAY" not in os.environ and "WAYLAND_DISPLAY" not in os.environ
for variable, folder in (("XDG_DATA_HOME", "data"), ("XDG_CONFIG_HOME", "config")):
    assert Path(os.environ[variable]) == out / folder
    # The data folder already holds the walk's stored settings, and nothing else.
    (out / folder).mkdir(exist_ok=folder == "data")
stored = out / "data/aetherfall/settings.txt"
assert sorted((out / "data").rglob("*")) == [stored.parent, stored]
assert stored.read_text() == "game.clouds = off\ngame.tooltips = off\ngame.next_step = off\n"
start = (out / ".capture-start").stat().st_mtime_ns
mode = os.environ["STUB_MODE"]
steps = iter(args[-10].split())
lines = []


def marker(message):
    line = f"2026-12-14T08:00:00Z  INFO aetherfall::home: {message}"
    pattern, timeout = next(steps).removeprefix("waitlog:").rsplit(":", 1)
    assert float(timeout) > 0 and re.search(pattern, line)
    assert not re.search(pattern, line + " incomplete")
    lines.append(line)


marker("Agent playtest quit shortcut: F12")
marker("Home ready")
assert next(steps) == "resize:roadside:1920:1080"
assert next(steps) == "center:roadside"
size = (1280, 720) if mode == "small" else (1920, 1080)
for index, light in enumerate(("start", "dawn", "night", "original"), 1):
    name = "home-start"
    if index > 1:
        assert next(steps) == "key:F4:0.2"
        marker(f"Home light {light}")
        name = f"home-light-{light}"
    assert next(steps).startswith("sleep:")
    assert next(steps) == f"shot:{name}"
    if light == "night" and mode == "missing":
        continue
    path = out / f"{tag}-{name}.png"
    with Image.new("RGB", size, (index, 20, 30)) as frame:
        frame.putpixel((1, 1), (200, 80, 10))
        frame.save(path)
    stamp = start + index * 1_000_000_000
    if light == "night" and mode == "stale":
        stamp = start
    os.utime(path, ns=(stamp, stamp))
assert not list(steps)
if mode == "bad-marker":
    lines[3] += " incomplete"
log = out / "game.log"
log.write_text("\n".join(lines) + "\n")
if mode == "stale-log":
    os.utime(log, ns=(start, start))
"""


class LightingWalk(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.tree = Path(temp.name).resolve()
        self.base = self.tree / "target/playtest"
        self.base.mkdir(parents=True)
        binary = self.base / "aetherfall"
        binary.write_text("#!/bin/sh\nexit 99\n")
        binary.chmod(0o700)
        (self.tree / "tools").symlink_to(TOOLS)
        walker = self.tree / "integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(f"#!{sys.executable} -B\n{STUB}")
        walker.chmod(0o700)
        (self.tree / "job").mkdir()

    def walk(self, mode):
        before = set(self.base.iterdir())
        result = subprocess.run(
            ["sh", "tools/walk_rock_light.sh"], cwd=self.tree, text=True, capture_output=True,
            env=dict(os.environ, PWQ_TREE=str(self.tree), PWQ_OUT=str(self.tree / "job"),
                     PWQ_GPU_TARGET="90", DF_FACTORY=str(self.tree), STUB_MODE=mode,
                     ROADSIDE_WALK_OUT="/unused", DISPLAY=":99", XDG_DATA_HOME="/unused"),
        )
        created = set(self.base.iterdir()) - before
        self.assertEqual(len(created), 1, result.stderr)
        return result, created.pop()

    def test_native_frames_and_sheet(self):
        result, out = self.walk("success")
        self.assertEqual(result.returncode, 0, result.stderr)
        retained = out / "walk-rock-preview"
        with Image.open(out / "rock-light.png") as sheet:
            self.assertEqual(sheet.info["Walk lighting"], str(retained))
            sheet.load()
        for index, (_, name) in enumerate(CAPTURES, 1):
            with Image.open(retained / name) as frame:
                self.assertEqual(frame.size, (1920, 1080))
                self.assertEqual(frame.getpixel((0, 0)), (index, 20, 30))

    def test_rejects_bad_evidence(self):
        for mode, reason in (
            ("small", "expected 1920x1080"),
            ("missing", "Missing regular evidence"),
            ("stale", "Stale or out-of-order"),
            ("stale-log", "Stale or out-of-order"),
            ("bad-marker", "Unexpected lighting markers"),
        ):
            with self.subTest(mode=mode):
                result, out = self.walk(mode)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)
                self.assertFalse((out / "rock-light.png").exists())


if __name__ == "__main__":
    unittest.main()

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from PIL import Image


SCRIPT = Path(__file__).with_name("verify_resize.sh").resolve()
SAVED = "display.mode = windowed\ndisplay.size = 1920x1080\nvolume.master = 0.5\n"
SHOTS = {
    "resize-before": (1280, 720),
    "resize-after-apply": (1920, 1080),
    "resize-kept": (1920, 1080),
    "resize-resumed": (1920, 1080),
    "restart-match": (1920, 1080),
    "restart-settings": (1920, 1080),
}
STEPS = {
    "resize": (
        "sleep:2 at:0:0 key:Escape:0.1 sleep:0.5 key:Up:0.1 key:Up:0.1 key:Return:0.1 sleep:0.5 shot:before "
        "key:Down:0.1 key:Right:0.1 key:Right:0.1 key:Right:0.1 sleep:0.4 key:Down:0.1 "
        "key:Down:0.1 key:Down:0.1 key:Return:0.1 "
        r"waitlog:Display\ssettings.*mode=windowed\ssize=1920x1080\swindow=1920x1080$:15 "
        "sleep:0.5 shot:after-apply key:Up:0.1 key:Return:0.1 sleep:0.5 shot:kept "
        "key:Escape:0.1 sleep:0.5 key:Escape:0.1 "
        "sleep:0.5 shot:resumed"
    ),
    "restart": (
        "sleep:2 at:0:0 shot:match key:Escape:0.1 sleep:0.5 key:Up:0.1 key:Up:0.1 key:Return:0.1 "
        "sleep:1 shot:settings"
    ),
}
FORWARDED = ("-T", "90", "-e", "a value with spaces", "-g")

WALKER = r'''#!/usr/bin/env python3
import json
import os
from pathlib import Path
import struct
import sys
import zlib

from PIL import Image

args = sys.argv[1:]
tag = args[args.index("-t") + 1]
tree = Path(args[args.index("-c") + 1])
out = tree / "target/playtest" / f"walk-{tag}"
assert not os.environ.get("ROADSIDE_WALK_OUT"), "use the walker's tagged output directories"
assert Path(os.environ["XDG_DATA_HOME"]) == out / "data"
assert Path(os.environ["XDG_CONFIG_HOME"]) == out / "config"
settings = Path(os.environ["XDG_DATA_HOME"]) / "aetherfall/settings.txt"
settings.parent.mkdir(parents=True, exist_ok=True)
assert not (settings.parent / "home/save.ron").exists(), "each walk starts a new Month"
(out / "args.json").write_text(json.dumps(args))
with (tree / "walks.txt").open("a") as calls:
    calls.write(tag + "\n")

saved = os.environ["FAKE_SAVED"]
if tag == "resize":
    assert settings.read_text() == "game.clouds = off\ngame.tooltips = off\ngame.next_step = off\n", "resize must start with default settings but Clouds"
else:
    (out / "settings-on-entry.txt").write_bytes(settings.read_bytes())
    assert settings.read_bytes() == saved.encode(), "restart needs the complete resize settings"

if os.environ["FAKE_SETTINGS_STAGE"] == tag:
    key = os.environ["FAKE_SETTINGS_KEY"]
    saved = "".join(line for line in saved.splitlines(keepends=True) if not line.startswith(key + " = "))

fault = os.environ["FAKE_WALK_FAULT"] if tag == os.environ["FAKE_WALK_STAGE"] else ""
if fault != "missing-save":
    settings.write_text(saved)

def trace(size):
    return f"Display settings: file={settings} mode=windowed size={size} window={size}\n"

log = "INFO Agent playtest quit shortcut: F12\nINFO Home ready\n"
log += "INFO Home view: live Home at tick 0 hash 0123456789abcdef\n"
log += "INFO Home shown after 2500 ms\n"
if fault == "rock-city":
    log = log.replace("live Home", "Rock City")
if fault == "battle":
    log += "INFO Game ready\n"
if tag == "resize":
    log += trace("1280x720")
if fault != "missing-display":
    log += trace("1920x1080")
if fault == "wrong-mode":
    log = log.replace("mode=windowed", "mode=borderless")
if fault == "wrong-size":
    log = log.replace("size=1920x1080", "size=1280x720")
if fault == "wrong-client":
    log = log.replace("window=1920x1080", "window=1280x720")
if fault == "wrong-path":
    log = log.replace(str(settings), "/personal/settings.txt")
if fault == "fallback-then-correct":
    log += trace("1280x720") + trace("1920x1080")
if fault != "missing-log":
    (out / "game.log").write_text(log)
if fault == "exit":
    sys.exit(7)

for step in args[args.index("-i") + 1].split():
    if not step.startswith("shot:"):
        continue
    name = f"{tag}-{step[5:]}"
    path = out / f"{name}.png"
    fault = os.environ["FAKE_SHOT_FAULT"] if name == os.environ["FAKE_SHOT"] else ""
    if fault == "missing":
        continue
    width, height = (1280, 720) if name == "resize-before" else (1920, 1080)
    if fault == "size":
        width -= 1
    Image.new("RGB", (width, height), "navy").save(path, format="GIF" if fault == "format" else "PNG")
    if fault == "header-only":
        path.write_bytes(path.read_bytes()[:24])
    if fault == "short-end":
        path.write_bytes(path.read_bytes()[:-1])
    if fault == "bad-pixels":
        # Keep valid chunk checksums so Pillow must decode IDAT to find the damage.
        png = path.read_bytes()
        data = b"IDATbad zlib data"
        idat = struct.pack(">I", len(data) - 4) + data + struct.pack(">I", zlib.crc32(data))
        path.write_bytes(png[:33] + idat + png[-12:])
'''


class VerifyResizeTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.tree = Path(scratch.name) / "queue checkout"
        self.tree.mkdir()
        factory = Path(scratch.name) / "fake factory"
        walk = factory / "integrations/roadside/walk/walk.sh"
        walk.parent.mkdir(parents=True)
        walk.write_text(WALKER)
        walk.chmod(0o755)
        self.personal_data = Path(scratch.name) / "personal data"
        self.personal_config = Path(scratch.name) / "personal config"
        for folder in (self.personal_data, self.personal_config):
            settings = folder / "aetherfall/settings.txt"
            settings.parent.mkdir(parents=True)
            settings.write_text("personal settings\n")
        self.foreign_walk = Path(scratch.name) / "unrelated walk"
        self.env = dict(
            os.environ, PWQ_TREE=str(self.tree), DF_FACTORY=str(factory), FAKE_SAVED=SAVED,
            ROADSIDE_WALK_OUT=str(self.foreign_walk), XDG_DATA_HOME=str(self.personal_data),
            XDG_CONFIG_HOME=str(self.personal_config), FAKE_WALK_STAGE="", FAKE_WALK_FAULT="",
            FAKE_SHOT="", FAKE_SHOT_FAULT="", FAKE_SETTINGS_STAGE="", FAKE_SETTINGS_KEY="",
        )

    def output(self, tag):
        return self.tree / "target/playtest" / f"walk-{tag}"

    def shot(self, name):
        return self.output(name.split("-", 1)[0]) / f"{name}.png"

    def run_probe(self, *walk_args, **faults):
        return subprocess.run(
            ["bash", SCRIPT, *walk_args], cwd=self.tree, env=self.env | faults,
            capture_output=True, text=True, timeout=15,
        )

    def assert_walk_args(self, *forwarded):
        for tag, steps in STEPS.items():
            with self.subTest(tag=tag):
                out = self.output(tag)
                self.assertEqual(json.loads((out / "args.json").read_text()), [
                    "-t", tag, "-c", str(self.tree), "-b", "target/playtest/aetherfall",
                    "-S", "2560x1440", "-r", "Home shown after", "-i", steps, *forwarded, "--",
                    "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--no-sky",
                ])
        self.assertEqual((self.tree / "walks.txt").read_text(), "resize\nrestart\n")

    def assert_shot_rejected(self, result, name, reason):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(f"{name}.png:", result.stderr)
        self.assertIn(reason, result.stderr)

    def test_accepts_all_six_valid_pngs_and_hands_off_settings(self):
        for tag in STEPS:
            settings = self.output(tag) / "data/aetherfall/settings.txt"
            settings.parent.mkdir(parents=True)
            settings.write_text("old settings\n")
            (self.output(tag) / f"{tag}-extra.png").write_bytes(b"unrelated capture")
            (self.output(tag) / "other.log").write_text("unrelated log\n")

        result = self.run_probe()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assert_walk_args()
        for tag in STEPS:
            with self.subTest(tag=tag):
                out = self.output(tag)
                self.assertEqual((out / "data/aetherfall/settings.txt").read_bytes(), SAVED.encode())
                self.assertEqual((out / f"{tag}-extra.png").read_bytes(), b"unrelated capture")
                self.assertEqual((out / "other.log").read_text(), "unrelated log\n")
        self.assertEqual((self.output("restart") / "settings-on-entry.txt").read_bytes(), SAVED.encode())
        self.assertFalse(self.foreign_walk.exists())
        for folder in (self.personal_data, self.personal_config):
            self.assertEqual((folder / "aetherfall/settings.txt").read_text(), "personal settings\n")
        for name, (width, height) in SHOTS.items():
            self.assertIn(f"{self.shot(name)}: {width}x{height}", result.stdout)

    def test_forwards_walker_options_with_fixed_game_args(self):
        result = self.run_probe(*FORWARDED)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assert_walk_args(*FORWARDED)

    def test_refuses_match_or_launcher_overrides(self):
        for args in (("-f",), ("--", "--skip-menu"), ("-b", "another-binary")):
            with self.subTest(args=args):
                result = self.run_probe(*args)

                self.assertNotEqual(result.returncode, 0)
                self.assertFalse((self.tree / "walks.txt").exists())

    def test_rejects_missing_capture(self):
        name = "resize-after-apply"
        result = self.run_probe(FAKE_SHOT=name, FAKE_SHOT_FAULT="missing")
        self.assert_shot_rejected(result, name, "missing PNG capture")

    def test_rejects_stale_capture_when_walker_skips_replacing_it(self):
        for name, size in SHOTS.items():
            with self.subTest(name=name):
                path = self.shot(name)
                path.parent.mkdir(parents=True, exist_ok=True)
                Image.new("RGB", size).save(path)

                result = self.run_probe(FAKE_SHOT=name, FAKE_SHOT_FAULT="missing")

                self.assert_shot_rejected(result, name, "missing PNG capture")
                self.assertFalse(path.exists())

    def test_rejects_truncation_bad_pixels_and_wrong_format(self):
        for name, fault in (
            ("resize-kept", "header-only"), ("restart-settings", "short-end"),
            ("restart-match", "bad-pixels"), ("resize-resumed", "format"),
        ):
            with self.subTest(fault=fault):
                result = self.run_probe(FAKE_SHOT=name, FAKE_SHOT_FAULT=fault)
                self.assert_shot_rejected(result, name, "cannot decode PNG")

    def test_rejects_decodable_pngs_with_wrong_dimensions(self):
        for name, observed, expected in (
            ("resize-before", "1279x720", "1280x720"),
            ("restart-settings", "1919x1080", "1920x1080"),
        ):
            with self.subTest(name=name):
                result = self.run_probe(FAKE_SHOT=name, FAKE_SHOT_FAULT="size")
                self.assert_shot_rejected(result, name, f"expected {expected}, got {observed}")

    def test_requires_saved_mode_and_size_after_each_walk(self):
        for tag in STEPS:
            for key in ("display.mode", "display.size"):
                with self.subTest(tag=tag, key=key):
                    result = self.run_probe(FAKE_SETTINGS_STAGE=tag, FAKE_SETTINGS_KEY=key)
                    self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                    self.assertNotIn(".png:", result.stdout)
                    if tag == "resize":
                        self.assertFalse((self.output("restart") / "args.json").exists())

    def test_rejects_stale_settings_if_resize_does_not_save(self):
        settings = self.output("resize") / "data/aetherfall/settings.txt"
        settings.parent.mkdir(parents=True)
        settings.write_text(SAVED)

        result = self.run_probe(FAKE_WALK_STAGE="resize", FAKE_WALK_FAULT="missing-save")

        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("Expected saved windowed 1920x1080", result.stderr)
        self.assertEqual(settings.read_text(), "game.clouds = off\ngame.tooltips = off\ngame.next_step = off\n")
        self.assertFalse(self.output("restart").exists())

    def test_requires_fresh_restart_display_trace(self):
        log = self.output("restart") / "game.log"
        log.parent.mkdir(parents=True)
        settings = log.parent / "data/aetherfall/settings.txt"
        log.write_text(
            "INFO Agent playtest quit shortcut: F12\nINFO Home ready\n"
            f"Display settings: file={settings} mode=windowed size=1920x1080 window=1920x1080\n"
        )

        result = self.run_probe(FAKE_WALK_STAGE="restart", FAKE_WALK_FAULT="missing-log")

        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("Missing Home walk log", result.stderr)
        self.assertFalse(log.exists())

        result = self.run_probe(FAKE_WALK_STAGE="restart", FAKE_WALK_FAULT="missing-display")

        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("Missing restart display trace", result.stderr)

    def test_rejects_wrong_restart_display_even_with_correct_saved_values_and_pngs(self):
        for fault in ("wrong-mode", "wrong-size", "wrong-client", "wrong-path", "fallback-then-correct"):
            with self.subTest(fault=fault):
                result = self.run_probe(FAKE_WALK_STAGE="restart", FAKE_WALK_FAULT=fault)

                self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                self.assertIn("observed Display settings:", result.stderr)

    def test_drops_the_month_an_earlier_run_saved(self):
        for tag in ("resize", "restart"):
            save = self.output(tag) / "data/aetherfall/home/save.ron"
            save.parent.mkdir(parents=True)
            save.write_text("an earlier Month")

        result = self.run_probe()

        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_rejects_leaving_home_or_failing_to_exit_cleanly(self):
        result = self.run_probe(FAKE_WALK_STAGE="resize", FAKE_WALK_FAULT="battle")

        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("Expected Home readiness and the F12 quit shortcut", result.stderr)
        self.assertFalse(self.output("restart").exists())

        result = self.run_probe(FAKE_WALK_STAGE="resize", FAKE_WALK_FAULT="rock-city")

        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("Expected the plain launch to open live Home", result.stderr)
        self.assertFalse(self.output("restart").exists())

        result = self.run_probe(FAKE_WALK_STAGE="resize", FAKE_WALK_FAULT="exit")

        self.assertEqual(result.returncode, 7, result.stdout + result.stderr)
        self.assertFalse(self.output("restart").exists())


if __name__ == "__main__":
    unittest.main()

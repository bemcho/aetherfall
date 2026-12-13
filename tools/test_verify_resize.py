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
        "sleep:2 key:Escape:0.1 sleep:0.5 key:Down:0.1 key:Return:0.1 sleep:0.5 shot:before "
        "key:Down:0.1 key:Right:0.1 key:Right:0.1 key:Right:0.1 sleep:0.4 key:Down:0.1 "
        "key:Down:0.1 key:Down:0.1 key:Return:0.1 sleep:1 shot:after-apply key:Up:0.1 "
        "key:Return:0.1 sleep:0.5 shot:kept key:Escape:0.1 sleep:0.5 key:Escape:0.1 "
        "sleep:0.5 shot:resumed"
    ),
    "restart": (
        "sleep:2 shot:match key:Escape:0.1 sleep:0.5 key:Down:0.1 key:Return:0.1 "
        "sleep:1 shot:settings"
    ),
}
FORWARDED = ("-T", "90", "-e", "a value with spaces", "-f")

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
settings = out / "data/aetherfall/settings.txt"
settings.parent.mkdir(parents=True, exist_ok=True)
(out / "args.json").write_text(json.dumps(args))

saved = os.environ["FAKE_SAVED"]
if tag == "resize":
    assert not settings.exists(), "resize must start with default settings"
else:
    (out / "settings-on-entry.txt").write_bytes(settings.read_bytes())
    assert settings.read_bytes() == saved.encode(), "restart needs the complete resize settings"

if os.environ["FAKE_SETTINGS_STAGE"] == tag:
    key = os.environ["FAKE_SETTINGS_KEY"]
    saved = "".join(line for line in saved.splitlines(keepends=True) if not line.startswith(key + " = "))
settings.write_text(saved)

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
        self.env = dict(
            os.environ, PWQ_TREE=str(self.tree), DF_FACTORY=str(factory), FAKE_SAVED=SAVED,
            FAKE_SHOT="", FAKE_SHOT_FAULT="", FAKE_SETTINGS_STAGE="", FAKE_SETTINGS_KEY="",
        )

    def output(self, tag):
        return self.tree / "target/playtest" / f"walk-{tag}"

    def shot(self, name):
        return self.output(name.split("-", 1)[0]) / f"{name}.png"

    def run_probe(self, **faults):
        return subprocess.run(
            ["bash", SCRIPT, *FORWARDED], cwd=self.tree, env=self.env | faults,
            capture_output=True, text=True, timeout=15,
        )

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
        for tag, steps in STEPS.items():
            with self.subTest(tag=tag):
                out = self.output(tag)
                self.assertEqual(json.loads((out / "args.json").read_text()), [
                    "-t", tag, "-c", str(self.tree), "-b", "target/playtest/aetherfall",
                    "-S", "2560x1440", "-r", "Game ready", "-i", steps, *FORWARDED,
                    "--", "--skip-menu", "--scenario", "data/scenarios/skeleton.ron",
                ])
                self.assertEqual((out / "data/aetherfall/settings.txt").read_text(), SAVED)
                self.assertEqual((out / f"{tag}-extra.png").read_bytes(), b"unrelated capture")
                self.assertEqual((out / "other.log").read_text(), "unrelated log\n")
        self.assertEqual((self.output("restart") / "settings-on-entry.txt").read_text(), SAVED)
        for name, (width, height) in SHOTS.items():
            self.assertIn(f"{self.shot(name)}: {width}x{height}", result.stdout)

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


if __name__ == "__main__":
    unittest.main()

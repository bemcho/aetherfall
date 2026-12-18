import os
import subprocess
import sys
import tempfile
import unittest
from datetime import datetime, timezone
from pathlib import Path

from PIL import Image, ImageOps


class SplashTiming(unittest.TestCase):
    def test_skip_and_quit_inputs(self):
        walk = Path(__file__).with_name("walk_splash.sh").read_text()
        self.assertIn("-r 'Splash picture shown after '", walk)
        self.assertIn('-i "sleep:0.5 $steps $quit"', walk)
        self.assertIn('steps="key:Escape:0.1 $home key:F3:', walk)
        self.assertIn('shots="$label-home"', walk)
        self.assertIn("key:Up:0.2 sleep:0.5 key:Return:", walk)
        self.assertIn('-S "$size" -F 0', walk)

    def test_first_shot_must_come_before_the_fade(self):
        walk = Path(__file__).with_name("walk_splash.sh").read_text()
        late_check = walk.split("<<'LATE'\n")[1].split("\nLATE\n")[0]
        fade = "2026-12-18T11:07:31.480452Z DEBUG aetherfall::splash: Splash fading\n"
        fade_at = datetime(2026, 12, 18, 11, 7, 31, 480452, tzinfo=timezone.utc).timestamp()
        with tempfile.TemporaryDirectory() as directory:
            shot, log = Path(directory, "shot.png"), Path(directory, "start.log")
            shot.write_bytes(b"")
            cases = [
                # log, shot written relative to the fade, expected exit status
                (fade, -0.9, 0),
                (fade, 0.6, 1),
                ("Splash picture shown after 172 ms: rock-city\n", -0.9, 2),
            ]
            for text, offset, expected in cases:
                with self.subTest(offset=offset, expected=expected):
                    log.write_text(text)
                    os.utime(shot, (fade_at + offset, fade_at + offset))
                    result = subprocess.run(
                        [sys.executable, "-B", "-", str(shot), str(log)],
                        input=late_check, text=True, capture_output=True,
                    )
                    self.assertEqual(result.returncode, expected, result.stderr)

    def test_skip_waits_for_picture_and_home(self):
        walk = Path(__file__).with_name("walk_splash.sh").read_text()
        checker = walk.split("<<'PY'\n")[-1].split("\nPY\n")[0]
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            for label in ("rock-city", "oriel-lakes", "undercliff", "skip", "small"):
                name = {"skip": "rock-city", "small": "oriel-lakes"}.get(label, label)
                if label != "skip":
                    with Image.open(f"assets/art/splash/{name}.png") as image:
                        ImageOps.fit(image, (320, 180)).save(out / f"test-{label}.png")
                (out / f"{label}.log").write_text(
                    f"Splash picture shown after 200 ms: {name}\n"
                    "Home shown after 1900 ms\nSplash ready after 2000 ms\nSplash fading\n"
                    f"Splash closed after 3200 ms: {name}\n"
                )
            Image.new("RGB", (320, 180)).save(out / "test-skip-home.png")

            # All timestamps use the splash clock.
            cases = [
                # picture, Escape, ready, closed, expected
                (200, 900, 2000, 3200, "ignored"),
                (0, 600, 500, 1000, "skipped"),
                (200, 900, 2000, 2400, "skipped"),
                (0, 750, 1990, 2650, "skipped"),
                (0, 565, 2373, 2825, "inconclusive"),  # 113 ms frames
                (200, 900, 5000, 5400, "inconclusive"),
            ]
            for picture, escape, ready, closed, expected in cases:
                with self.subTest(ready=ready, closed=closed):
                    key = f"Escape at {escape} ms\n"
                    home = f"Home shown after {ready - 100} ms\nSplash ready after {ready} ms\n"
                    events = key + home if escape < ready else home + key
                    (out / "skip.log").write_text(
                        f"Splash picture shown after {picture} ms: rock-city\n"
                        f"{events}"
                        f"Splash closed after {closed} ms: rock-city\n"
                        "Home view: Rock City at tick 1\n"
                    )
                    result = subprocess.run(
                        [sys.executable, "-B", "-", directory, "test"],
                        input=checker, text=True, capture_output=True,
                    )
                    self.assertEqual(result.returncode == 0, expected != "ignored", result.stderr)
                    if expected == "ignored":
                        self.assertIn("Escape left the splash visible for 3000 ms", result.stderr)
                    self.assertEqual(
                        "Skip timing inconclusive" in result.stdout, expected == "inconclusive"
                    )

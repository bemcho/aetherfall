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
        self.assertIn('steps="key:Escape:0.1 $home key:F1:', walk)
        self.assertIn('shots="$label-home"', walk)
        self.assertIn("key:Up:0.2 sleep:0.5 key:Return:", walk)
        self.assertIn('-S "$size" -F 0', walk)

    def test_slow_load_can_finish_before_home_or_a_skipped_splash(self):
        walk = Path(__file__).with_name("walk_splash.sh").read_text()
        self.assertIn(r"waitlog:^Home\scapture\sunlocked$:300 ", walk)
        self.assertIn(r"waitlog:Splash\s(fading|closed\safter):300 ", walk)

    def test_first_shot_must_come_before_the_fade(self):
        walk = Path(__file__).with_name("walk_splash.sh").read_text()
        late_check = walk.split("<<'LATE'\n")[1].split("\nLATE\n")[0]
        fade = "2026-12-18T11:07:31.480452Z DEBUG aetherfall::splash: Splash fading\n"
        fade_at = datetime(2026, 12, 18, 11, 7, 31, 480452, tzinfo=timezone.utc).timestamp()
        with tempfile.TemporaryDirectory() as directory:
            shot, log = Path(directory, "shot.png"), Path(directory, "start.log")
            Image.new("RGB", (2, 2), "white").save(shot)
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

    def test_first_shot_retries_black_once_on_the_same_turn(self):
        walk = Path(__file__).with_name("walk_splash.sh").read_text()
        functions = walk[walk.index("keep_turn() {"):walk.index("start() {")]
        script = """
set -eu
out=$1
tag=test
turn="$out/turn"
kept_turn="$out/kept"
fail() { echo "$*" >&2; exit 1; }
""" + functions + """
start() {
    cat "$turn"
    echo next > "$turn"
    cp "$out/$attempt.png" "$out/$tag-$1.png"
    echo '2099-01-01T00:00:00Z Splash fading' > "$out/$1.log"
}
capture rock-city 1920x1080
"""
        retry = "First rock-city shot was black (window not yet presented); running this start once more"
        for first, second, starts, status in [(0, 9, 2, 0), (8, 0, 2, 1), (9, 0, 1, 0)]:
            with self.subTest(first=first, second=second), tempfile.TemporaryDirectory() as out:
                Path(out, "turn").write_text("rock-city\n")
                for attempt, peak in enumerate((first, second), 1):
                    image = Image.new("RGB", (2, 2))
                    image.putpixel((1, 1), (0, 0, peak))
                    image.save(Path(out, f"{attempt}.png"))
                result = subprocess.run(
                    ["bash", "-c", script, "test", out], text=True, capture_output=True,
                )
                self.assertEqual(result.returncode, status, result.stderr)
                self.assertEqual(result.stdout.splitlines().count("rock-city"), starts)
                self.assertEqual(result.stdout.count(retry), starts - 1)
                if status:
                    self.assertIn("was black (window not yet presented), twice", result.stderr)

    def test_each_start_stores_smaa_and_only_small_limits_the_gpu_preset(self):
        walk = Path(__file__).with_name("walk_splash.sh").read_text()
        start = walk[walk.index("start() {"):walk.index("\ncapture rock-city")]
        script = """
set -eu
. "$2"
out=$1 tag=test settings=$1/settings.txt XAUTHORITY=$1/xauthority
news='game.news_from_web = off' walk=false tree=$1 launcher=launch quit=quit
""" + start + """
start "$3" "$4"
"""
        with tempfile.TemporaryDirectory() as out:
            flags = Path(__file__).with_name("walk_flags.sh")
            for label, size, preset in (("rock-city", "1920x1080", "auto"), ("small", "720x400", "4")):
                with self.subTest(label=label):
                    subprocess.run(["bash", "-c", script, "test", out, flags, label, size],
                                   capture_output=True, check=False)
                    stored = Path(out, "settings.txt").read_text().splitlines()
                    self.assertIn("game.gfx_aa = smaa", stored)
                    self.assertIn("game.clouds = off", stored)
                    self.assertIn(f"game.gfx_memory = {preset}", stored)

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
                        "Home windows: Hidden\n"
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

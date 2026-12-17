import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageOps


class SplashTiming(unittest.TestCase):
    def test_skip_waits_for_picture_and_home(self):
        walk = Path(__file__).with_name("walk_splash.sh").read_text()
        checker = walk.split("<<'PY'\n")[-1].split("\nPY\n")[0]
        with tempfile.TemporaryDirectory() as directory:
            out = Path(directory)
            for label in ("rock-city", "oriel-lakes", "undercliff", "skip", "small"):
                name = {"skip": "rock-city", "small": "oriel-lakes"}.get(label, label)
                with Image.open(f"assets/art/splash/{name}.png") as image:
                    ImageOps.fit(image, (320, 180)).save(out / f"test-{label}.png")
                (out / f"{label}.log").write_text(
                    f"Splash picture shown after 200 ms: {name}\n"
                    "Home shown after 1900 ms\nSplash ready after 2000 ms\nSplash fading\n"
                    f"Splash closed after 2800 ms: {name}\n"
                )
            Image.new("RGB", (320, 180)).save(out / "test-skip-home.png")

            # Escape at 900 ms is remembered until Home is ready at 2000 ms.
            for closed, passes in [(2400, True), (3999, True), (4000, False)]:
                with self.subTest(closed=closed):
                    (out / "skip.log").write_text(
                        "Splash picture shown after 200 ms: rock-city\nEscape at 900 ms\n"
                        "Home shown after 1900 ms\nSplash ready after 2000 ms\n"
                        f"Splash closed after {closed} ms: rock-city\n"
                        "Home view: Rock City at tick 1\n"
                    )
                    result = subprocess.run(
                        [sys.executable, "-B", "-", directory, "test"],
                        input=checker, text=True, capture_output=True,
                    )
                    self.assertEqual(result.returncode == 0, passes, result.stderr)
                    if not passes:
                        self.assertIn("Escape left the splash visible for 2000 ms", result.stderr)

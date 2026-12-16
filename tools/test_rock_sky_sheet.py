"""Synthetic tests of the offline Rock City sky contact sheet."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from PIL import Image, ImageDraw

from test_walk_rock_sky import NIGHT_SHOT, SHOTS, TIMED_SHOT


SCRIPT = Path(__file__).with_name("rock_sky_sheet.py")
SIZE = (1280, 720)
TAG = "rock-sky.ABC123"
BACKGROUND = (23, 27, 32)
ORIGINAL = "zoom-1500-sky-on"
DAWN = "zoom-1500-sky-on-light-dawn"


class RockSkySheetTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.job = self.root / "kept job"
        self.playtest = self.job / "out/target/playtest"
        self.walk = self.playtest / f"walk-{TAG}"
        self.walk.mkdir(parents=True)
        self.captures = {shot: self.walk / f"{TAG}-{shot}.png" for shot in SHOTS}
        for index, path in enumerate(self.captures.values()):
            with Image.new("RGB", SIZE, (15, 30, 45)) as frame:
                draw = ImageDraw.Draw(frame)
                draw.rectangle((0, 0, 63, 63), fill=(40 + index, 80, 120))
                draw.rectangle((1216, 656, 1279, 719), fill=(140 + index, 180, 220))
                frame.save(path)
        self.output = self.root / "sky.png"

    def run_sheet(self, source=None, output=None):
        return subprocess.run(
            [sys.executable, "-B", str(SCRIPT), str(source or self.job),
             "--output", str(output or self.output)],
            capture_output=True,
            text=True,
            timeout=10,
        )

    def assert_rejected(self, result, detail):
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(detail, result.stderr)
        self.assertFalse(self.output.exists())

    def test_orders_all_captures_in_uncropped_rows_and_preserves_sources(self):
        original = [capture.read_bytes() for capture in self.captures.values()]
        result = self.run_sheet()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("for visual inspection", result.stdout)
        with Image.open(self.output) as sheet:
            self.assertEqual(sheet.size, (2644, 1918))
            self.assertEqual(sheet.info["Walk sky"], str(self.walk.resolve()))
            for top, row in (
                (172, ("zoom-1500-sky-off", ORIGINAL, "zoom-1500-sky-on-panned")),
                (626, ("zoom-200-sky-off", "zoom-200-sky-on", "zoom-200-sky-on-panned")),
                (1080, (ORIGINAL, DAWN, NIGHT_SHOT, "zoom-1500-sky-on-light-original-restored")),
                (1534, (ORIGINAL, TIMED_SHOT)),
            ):
                for column, shot in enumerate(row):
                    with self.subTest(top=top, column=column, capture=shot):
                        index = SHOTS.index(shot)
                        left = 24 + column * 652
                        self.assertEqual(sheet.getpixel((left, top)), (40 + index, 80, 120))
                        self.assertEqual(sheet.getpixel((left + 639, top + 359)), (140 + index, 180, 220))
                        self.assertEqual(sheet.getpixel((left + 640, top)), BACKGROUND)
                        self.assertEqual(sheet.getpixel((left, top + 360)), BACKGROUND)
                        label = sheet.crop((left, top - 48, left + 640, top))
                        self.assertTrue(any(low != high for low, high in label.getextrema()))
        self.assertEqual([capture.read_bytes() for capture in self.captures.values()], original)

    def test_legacy_walk_shows_absent_timed_evidence(self):
        self.captures[TIMED_SHOT].unlink()
        result = self.run_sheet()
        self.assertEqual(result.returncode, 0, result.stderr)
        with Image.open(self.output) as sheet:
            self.assertEqual(sheet.getpixel((24, 1534)), (41, 80, 120))
            label = sheet.crop((676, 1486, 1316, 1534))
            self.assertTrue(any(low != high for low, high in label.getextrema()))
            missing = sheet.crop((676, 1534, 1316, 1894))
            self.assertEqual(missing.getextrema(), tuple((value, value) for value in BACKGROUND))

    def test_accepts_out_playtest_and_tagged_paths(self):
        for source in (self.job / "out", self.playtest, self.walk):
            with self.subTest(source=source):
                result = self.run_sheet(source)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.output.unlink()

    def test_accepts_lighting_and_timed_frames_identical_to_original(self):
        original = self.captures[ORIGINAL].read_bytes()
        for shot, capture in self.captures.items():
            if shot == TIMED_SHOT or "-light-" in shot:
                capture.write_bytes(original)
        result = self.run_sheet()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_missing_and_wrong_tagged_captures_fail(self):
        capture = self.captures[NIGHT_SHOT]
        capture.rename(self.walk / f"rock-sky.OTHER1-{NIGHT_SHOT}.png")
        self.assert_rejected(self.run_sheet(), capture.name)

    def test_ambiguous_walk_directories_fail(self):
        (self.playtest / "walk-rock-sky.OTHER1").mkdir()
        self.assert_rejected(self.run_sheet(), "walk-rock-sky.* directory, found 2")

    def test_corrupt_png_and_wrong_dimensions_fail(self):
        capture = self.captures[NIGHT_SHOT]
        original = capture.read_bytes()
        for data, error in (
            (b"invalid image", "cannot identify image file"),
            (original[:-4], "missing or damaged IEND chunk"),
        ):
            with self.subTest(error=error):
                capture.write_bytes(data)
                self.assert_rejected(self.run_sheet(), f"{capture}: {error}")
        Image.new("RGB", (640, 360), "white").save(capture)
        self.assert_rejected(self.run_sheet(), f"{capture}: expected 1280x720 PNG, got 640x360")

    def test_blank_and_reused_sky_frames_fail(self):
        capture = self.captures["zoom-1500-sky-on-panned"]
        Image.new("RGB", SIZE, "white").save(capture)
        self.assert_rejected(self.run_sheet(), "blank Rock City sky screenshot")
        capture.write_bytes(self.captures[ORIGINAL].read_bytes())
        self.assert_rejected(self.run_sheet(), "duplicate Rock City sky screenshots")

    def test_symlinked_capture_fails(self):
        capture = self.captures[NIGHT_SHOT]
        capture.unlink()
        capture.symlink_to(self.captures[DAWN])
        self.assert_rejected(self.run_sheet(), f"{capture}: expected a regular PNG capture")

    def test_present_timed_capture_must_be_a_nonblank_png(self):
        capture = self.captures[TIMED_SHOT]
        Image.new("RGB", SIZE, "white").save(capture)
        self.assert_rejected(self.run_sheet(), f"{capture}: blank Rock City sky screenshot")
        capture.write_bytes(b"corrupt")
        self.assert_rejected(self.run_sheet(), f"{capture}: cannot identify image file")
        capture.unlink()
        capture.symlink_to(self.walk / "missing.png")
        self.assert_rejected(self.run_sheet(), f"{capture}: expected a regular PNG capture")

    def test_output_cannot_replace_source_capture(self):
        capture = self.captures["zoom-1500-sky-off"]
        original = capture.read_bytes()
        self.assert_rejected(self.run_sheet(output=capture), "File exists")
        self.assertEqual(capture.read_bytes(), original)


if __name__ == "__main__":
    unittest.main()

"""Synthetic tests of the offline Rock City lighting contact sheet."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from PIL import Image, ImageChops, ImageDraw


SCRIPT = Path(__file__).with_name("rock_light_sheet.py")
SIZE = (1280, 720)
SHOTS = ("home-start", "home-light-dawn", "home-light-night", "home-light-original")
BACKGROUND = (23, 27, 32)


class RockLightSheetTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.job = self.root / "kept job"
        self.playtest = self.job / "out/target/playtest"
        self.walk = self.playtest / "walk-rock-preview"
        self.walk.mkdir(parents=True)
        self.captures = [self.walk / f"rock-preview-{shot}.png" for shot in SHOTS]
        self.output = self.root / "light.png"
        self.write_captures(SIZE)

    def write_captures(self, size):
        for index, path in enumerate(self.captures):
            with Image.new("RGB", size, (20 + index, 30, 45)) as frame:
                draw = ImageDraw.Draw(frame)
                draw.rectangle((0, 0, 63, 63), fill=(40 + index, 80, 120))
                draw.rectangle(
                    (size[0] - 64, size[1] - 64, size[0] - 1, size[1] - 1),
                    fill=(140 + index, 180, 220),
                )
                # Thin native detail in both crop rows would change if resampled.
                draw.line((size[0] * 2 // 5, 0, size[0] * 2 // 5, size[1] - 1), fill=(255, 252, 240))
                frame.save(path)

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

    def test_orders_full_frames_and_matched_native_crops_at_both_sizes(self):
        for size, sheet_size, shadow, window in (
            (SIZE, (2644, 1048), (320, 310, 852, 452), (348, 180, 726, 342)),
            ((1920, 1080), (3924, 1380), (480, 465, 1278, 678), (522, 270, 1089, 513)),
        ):
            with self.subTest(size=size):
                self.write_captures(size)
                originals = [path.read_bytes() for path in self.captures]
                result = self.run_sheet()
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn("for visual inspection", result.stdout)
                width, height = size[0] // 2, size[1] // 2
                with Image.open(self.output) as sheet:
                    self.assertEqual(sheet.size, sheet_size)
                    self.assertEqual(sheet.info["Walk lighting"], str(self.walk.resolve()))
                    for column, path in enumerate(self.captures):
                        left, top = 24 + column * (width + 12), 172
                        self.assertEqual(sheet.getpixel((left, top)), (40 + column, 80, 120))
                        self.assertEqual(
                            sheet.getpixel((left + width - 1, top + height - 1)),
                            (140 + column, 180, 220),
                        )
                        self.assertEqual(sheet.getpixel((left + width, top)), BACKGROUND)
                        label = sheet.crop((left, top - 48, left + width, top))
                        self.assertTrue(any(low != high for low, high in label.getextrema()))
                        top += height + 94
                        with Image.open(path) as frame:
                            for box in (shadow, window):
                                crop = frame.crop(box)
                                x = left + (width - crop.width) // 2
                                tile = sheet.crop((x, top, x + crop.width, top + crop.height))
                                self.assertIsNone(ImageChops.difference(tile, crop).getbbox())
                                top += crop.height + 94
                self.assertEqual([path.read_bytes() for path in self.captures], originals)
                self.output.unlink()

    def test_accepts_out_playtest_and_walk_paths_and_identical_frames(self):
        baseline = self.captures[0].read_bytes()
        for path in self.captures[1:]:
            path.write_bytes(baseline)
        for source in (self.job / "out", self.playtest, self.walk):
            with self.subTest(source=source):
                result = self.run_sheet(source)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.output.unlink()

    def test_rejects_missing_and_symlinked_captures(self):
        path = self.captures[2]
        path.unlink()
        self.assert_rejected(self.run_sheet(), f"{path}: missing or non-regular PNG capture")
        path.symlink_to(self.captures[0])
        self.assert_rejected(self.run_sheet(), f"{path}: missing or non-regular PNG capture")

    def test_rejects_ambiguous_walk_directories(self):
        (self.job / "target/playtest/walk-rock-preview").mkdir(parents=True)
        self.assert_rejected(self.run_sheet(), "expected one walk-rock-preview directory, found 2")

    def test_rejects_mixed_and_unsupported_dimensions(self):
        with Image.new("RGB", (1920, 1080)) as frame:
            frame.save(self.captures[3])
        self.assert_rejected(self.run_sheet(), f"{self.captures[3]}: expected 1280x720 PNG, got 1920x1080")
        with Image.new("RGB", (640, 360)) as frame:
            frame.save(self.captures[0])
        self.assert_rejected(
            self.run_sheet(), f"{self.captures[0]}: expected 1280x720 or 1920x1080 PNG, got 640x360",
        )

    def test_rejects_wrong_format_and_corrupt_png(self):
        path = self.captures[1]
        original = path.read_bytes()
        with Image.new("RGB", SIZE) as frame:
            frame.save(path, format="JPEG")
        self.assert_rejected(self.run_sheet(), f"{path}: cannot identify image file")
        # A bad IDAT checksum and a damaged IEND both retain readable dimensions.
        damaged = bytearray(original)
        damaged[damaged.index(b"IDAT") + 4] ^= 1
        path.write_bytes(damaged)
        self.assert_rejected(self.run_sheet(), f"{path}: broken PNG file")
        path.write_bytes(original[:-4])
        self.assert_rejected(self.run_sheet(), f"{path}: missing or damaged IEND chunk")

    def test_output_must_be_new(self):
        path = self.captures[0]
        original = path.read_bytes()
        link = self.root / "link.png"
        link.symlink_to(path)
        for existing in (path, link):
            with self.subTest(output=existing):
                self.assert_rejected(self.run_sheet(output=existing), "File exists")
                self.assertEqual(path.read_bytes(), original)


if __name__ == "__main__":
    unittest.main()

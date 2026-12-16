import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageColor, ImageDraw

import rock_framing_sheet as sheet


class RockFramingSheetTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.painting = root / "painting.webp"
        self.capture = root / "capture.png"
        self.output = root / "sheet.png"

    def run_sheet(self):
        return subprocess.run(
            [sys.executable, "-B", sheet.__file__, str(self.painting), str(self.capture),
             "--output", str(self.output)],
            capture_output=True,
            text=True,
            check=False,
        )

    def test_preserves_full_uncropped_images_with_unequal_aspects(self):
        landscape = Image.new("RGB", (1536, 576), (42, 65, 87))
        portrait = Image.new("RGB", (432, 864), (81, 65, 42))
        corner_colors = ((220, 40, 50), (30, 200, 80), (20, 70, 235), (240, 200, 30))
        for image in (landscape, portrait):
            draw = ImageDraw.Draw(image)
            for (x, y), color in zip(
                ((0, 0), (image.width - 16, 0), (0, image.height - 16),
                 (image.width - 16, image.height - 16)),
                corner_colors,
                strict=True,
            ):
                draw.rectangle((x, y, x + 15, y + 15), fill=color)
        landscape.save(self.painting, lossless=True)
        portrait.save(self.capture)

        result = self.run_sheet()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("for visual review", result.stdout)
        landscape_x = sheet.MARGIN
        portrait_x = sheet.MARGIN + sheet.PREVIEW_WIDTH + sheet.GAP + 276
        padding = ImageColor.getrgb(sheet.PREVIEW_BACKGROUND)
        with Image.open(self.output) as image:
            for x, y, width, height in (
                (landscape_x, sheet.ACTUAL_TOP + 72, 768, 288),
                (portrait_x, sheet.ACTUAL_TOP, 216, 432),
            ):
                corners = ((x, y), (x + width - 1, y), (x, y + height - 1),
                           (x + width - 1, y + height - 1))
                self.assertEqual(tuple(image.getpixel(p) for p in corners), corner_colors)
            self.assertEqual(image.getpixel((landscape_x, sheet.ACTUAL_TOP + 71)), padding)
            self.assertEqual(image.getpixel((portrait_x - 1, sheet.ACTUAL_TOP)), padding)

            # The portrait deck guide starts inside its fitted bounds, after the padding.
            deck_x = portrait_x + 11
            self.assertEqual(image.getpixel((deck_x, sheet.GUIDE_TOP + 60)), ImageColor.getrgb(sheet.DECK))
            self.assertEqual(image.getpixel((portrait_x - 1, sheet.GUIDE_TOP + 60)), padding)
            self.assertEqual(image.getpixel((deck_x, sheet.ACTUAL_TOP + 60)), (81, 65, 42))
            self.assertEqual(image.getpixel((landscape_x + 38, sheet.GUIDE_TOP + 71)), padding)
            self.assertEqual(image.getpixel((landscape_x + 38, sheet.GUIDE_TOP + 72)), ImageColor.getrgb(sheet.DECK))

    def test_marks_guide_centres_and_tolerance_extents(self):
        overlay = sheet.guide_overlay((101, 101))
        for point, color in (
            ((5, 50), sheet.DECK), ((95, 50), sheet.DECK),
            ((48, 36), sheet.DOOR), ((41, 29), sheet.DOOR), ((55, 43), sheet.DOOR),
            ((48, 55), sheet.HUB), ((41, 48), sheet.HUB), ((55, 62), sheet.HUB),
            ((48, 2), sheet.APEX),
        ):
            with self.subTest(point=point):
                self.assertEqual(overlay.getpixel(point), (*ImageColor.getrgb(color), 255))
        for x in (0, 11, 89, 100):
            self.assertEqual(overlay.getpixel((x, 50)), (*ImageColor.getrgb(sheet.DECK), 56))
        for point in ((12, 50), (88, 50), (40, 29), (56, 62), (48, 9), (41, 2)):
            self.assertEqual(overlay.getpixel(point)[3], 0)

    def test_invalid_images_fail_without_creating_output(self):
        Image.new("RGB", (30, 20)).save(self.painting)
        for corrupt in (False, True):
            with self.subTest(corrupt=corrupt):
                if corrupt:
                    self.capture.write_bytes(b"not an image")
                result = self.run_sheet()
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn(f"Cannot read image {self.capture}", result.stderr)
                self.assertFalse(self.output.exists())

    def test_existing_output_cannot_overwrite_an_input(self):
        Image.new("RGB", (30, 20)).save(self.painting)
        Image.new("RGB", (30, 20)).save(self.capture)
        original = self.capture.read_bytes()
        self.output = self.capture

        result = self.run_sheet()

        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("File exists", result.stderr)
        self.assertEqual(self.capture.read_bytes(), original)


if __name__ == "__main__":
    unittest.main()

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageColor

import elevation_sheet as sheet


CAPTURE_PATHS = (
    "walk-skeleton/skeleton-start.png",
    "walk-skeleton/skeleton-selected.png",
    "walk-skeleton/skeleton-pause.png",
    "walk-skeleton/skeleton-resumed.png",
    "walk-skeleton/skeleton-quit-confirm-cancel.png",
    "walk-skeleton/skeleton-quit-confirm-quit.png",
    "walk-skeleton/skeleton-settings.png",
    "walk-skeleton/skeleton-settings-apply-focus.png",
    "walk-skeleton/skeleton-controls-first.png",
    "walk-skeleton/skeleton-controls-last.png",
    "walk-skeleton/skeleton-settings-reduce-motion.png",
    "walk-skeleton/skeleton-settings-reduce-motion-toggled.png",
    "walk-rock-preview/rock-preview-home-start.png",
    "walk-rock-preview/rock-preview-battle-1.png",
    "walk-rock-preview/rock-preview-home-return-1.png",
    "walk-rock-preview/rock-preview-battle-2.png",
    "walk-rock-preview/rock-preview-home-return-2.png",
)


def preview_origin(index):
    row, column = divmod(index, sheet.COLUMNS)
    return (
        sheet.MARGIN + column * (sheet.PREVIEW_WIDTH + sheet.GAP),
        sheet.HEADER_HEIGHT
        + row * (sheet.LABEL_HEIGHT + sheet.PREVIEW_HEIGHT + sheet.GAP)
        + sheet.LABEL_HEIGHT,
    )


def capture_pixel(image, index):
    x, y = preview_origin(index)
    return image.getpixel((x + sheet.PREVIEW_WIDTH // 2, y + sheet.PREVIEW_HEIGHT // 2))


class ElevationSheetTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.job = self.root / "verify-job"
        self.playtest = self.job / "out" / "target" / "playtest"
        self.playtest.mkdir(parents=True)
        self.output = self.root / "contact-sheet.png"

    def run_sheet(self, source, *extra, output=None):
        return subprocess.run(
            [
                sys.executable,
                "-B",
                sheet.__file__,
                str(source),
                "--output",
                str(output or self.output),
                *map(str, extra),
            ],
            capture_output=True,
            text=True,
            check=False,
        )

    def write_capture(self, relative_path, color, size=(24, 16)):
        path = self.playtest / relative_path
        path.parent.mkdir(parents=True, exist_ok=True)
        Image.new("RGB", size, color).save(path)

    def assert_labeled_gap(self, image, index):
        x, y = preview_origin(index)
        center = y + sheet.PREVIEW_HEIGHT // 2
        strip = image.crop((x, center - 15, x + sheet.PREVIEW_WIDTH, center + 15))
        colors = {color for _, color in strip.getcolors(strip.width * strip.height)}
        self.assertIn(ImageColor.getrgb(sheet.MISSING), colors)

    def test_uses_each_queued_filename_and_keeps_reference_distinct(self):
        colors = [(20 + i * 10, 70, 180) for i in range(len(CAPTURE_PATHS))]
        for path, color in zip(CAPTURE_PATHS, colors, strict=True):
            self.write_capture(path, color)
        board = self.root / "11. Elevation and motion (proposal).png"
        board_color = (30, 200, 90)
        Image.new("RGB", (20, 20), board_color).save(board)

        result = self.run_sheet(self.job, "--board11", board)

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("18/18 tiles filled", result.stdout)
        self.assertIn(str(self.playtest), result.stdout)
        with Image.open(self.output) as image:
            self.assertEqual(image.info["Capture directory"], str(self.playtest))
            for index, color in enumerate([*colors, board_color]):
                with self.subTest(path=(*CAPTURE_PATHS, board.name)[index]):
                    self.assertEqual(capture_pixel(image, index), color)

    def test_labels_missing_and_unreadable_frames_in_place(self):
        self.write_capture(CAPTURE_PATHS[0], (251, 72, 39))
        corrupt_frame = self.playtest / CAPTURE_PATHS[2]
        corrupt_frame.write_bytes(b"bad capture")
        # A same-named frame from another walk cannot fill the missing slot.
        self.write_capture("walk-firefight/skeleton-selected.png", (50, 230, 99))

        result = self.run_sheet(self.job / "out")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(f"Missing frame: {self.playtest / CAPTURE_PATHS[1]}", result.stdout)
        self.assertIn(f"Unreadable frame: {corrupt_frame}", result.stdout)
        self.assertIn("1/17 tiles filled", result.stdout)
        with Image.open(self.output) as image:
            self.assertEqual(capture_pixel(image, 0), (251, 72, 39))
            self.assert_labeled_gap(image, 1)
            self.assert_labeled_gap(image, 2)
            self.assert_labeled_gap(image, 16)
            self.assertEqual(capture_pixel(image, 17), ImageColor.getrgb(sheet.BACKGROUND))

    def test_preserves_full_aspect_ratio_of_large_vertical_capture(self):
        color = (29, 180, 90)
        self.write_capture(CAPTURE_PATHS[0], color, size=(432, 864))

        result = self.run_sheet(self.playtest)

        self.assertEqual(result.returncode, 0, result.stderr)
        x, y = preview_origin(0)
        left = x + (sheet.PREVIEW_WIDTH - 216) // 2
        with Image.open(self.output) as image:
            self.assertEqual(image.getpixel((left, y)), color)
            self.assertEqual(image.getpixel((left + 215, y + 431)), color)
            self.assertEqual(image.getpixel((left - 1, y)), ImageColor.getrgb(sheet.PREVIEW_BACKGROUND))

    def test_invalid_input_fails_without_writing_sheet(self):
        result = self.run_sheet(self.root / "missing-job")

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not contain a retained playtest directory", result.stderr)
        self.assertFalse(self.output.exists())

    def test_existing_output_cannot_overwrite_a_capture(self):
        self.write_capture(CAPTURE_PATHS[0], (86, 90, 225))
        capture = self.playtest / CAPTURE_PATHS[0]
        original_png = capture.read_bytes()

        result = self.run_sheet(self.playtest, output=capture)

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("File exists", result.stderr)
        self.assertEqual(capture.read_bytes(), original_png)


if __name__ == "__main__":
    unittest.main()

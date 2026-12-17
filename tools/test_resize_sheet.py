import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageDraw

import resize_sheet as sheet


# The walk contract is independent of the sheet's implementation.
CAPTURE_PATHS = (
    "walk-resize/resize-before.png",
    "walk-resize/resize-after-apply.png",
    "walk-resize/resize-kept.png",
    "walk-resize/resize-resumed.png",
    "walk-restart/restart-match.png",
    "walk-restart/restart-settings.png",
)
SETTINGS_INDEXES = (0, 2, 5)
INSET_INDEXES = (1, 3, 4)
INSET_BOX = (1040, 560, 1520, 880)
DEFAULT_BOXES = ((381, 276, 899, 322), (701, 456, 1219, 502), (701, 456, 1219, 502))
MANUAL_BOXES = ((13, 30, 43, 48), (102, 91, 143, 111), (1541, 722, 1597, 784))
EDGE_COLORS = ((255, 0, 0, 255), (0, 255, 0, 255), (0, 0, 255, 255), (255, 255, 0, 255))


def preview_origin(index):
    row, column = divmod(index, 2)
    return (
        sheet.MARGIN + column * (sheet.PREVIEW_WIDTH + sheet.GAP),
        sheet.HEADER_HEIGHT + row * (sheet.LABEL_HEIGHT + sheet.PREVIEW_HEIGHT + sheet.GAP) + sheet.LABEL_HEIGHT,
    )


def capture_color(index):
    return (35 + 25 * index, 65, 80, 255)


class ResizeSheetTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.job = Path(temp.name) / "verify-job"
        self.playtest = self.job / "out" / "target" / "playtest"
        self.output = self.job / "resize.png"

    def run_sheet(self, *extra, output=None):
        return subprocess.run(
            [sys.executable, "-B", sheet.__file__, str(self.job), "--output", str(output or self.output), *map(str, extra)],
            capture_output=True,
            text=True,
            check=False,
        )

    def write_captures(self):
        for index, relative_path in enumerate(CAPTURE_PATHS):
            path = self.playtest / relative_path
            path.parent.mkdir(parents=True, exist_ok=True)
            width, height = (1280, 720) if index == 0 else (1920, 1080)
            frame = Image.new("RGBA", (width, height), capture_color(index))
            draw = ImageDraw.Draw(frame)
            edges = ((0, 0, 23, height - 1), (width - 24, 0, width - 1, height - 1),
                     (0, 0, width - 1, 23), (0, height - 24, width - 1, height - 1))
            for edge, color in zip(edges, EDGE_COLORS, strict=True):
                draw.rectangle(edge, fill=color)
            if index in SETTINGS_INDEXES:
                slot = SETTINGS_INDEXES.index(index)
                for boxes in (DEFAULT_BOXES, MANUAL_BOXES):
                    left, top, right, bottom = boxes[slot]
                    # The 1px alternating pattern detects even small resampling or offsets.
                    for x in range(left, right, 2):
                        draw.line((x, top, x, bottom - 1), fill=(240, 212, 125, 255))
            if index in INSET_INDEXES:
                left, top, right, bottom = INSET_BOX
                # Mark the old viewport edges and the exact first and last crop pixels.
                draw.line((1280, top, 1280, bottom - 1), fill=(255, 0, 100, 96))
                draw.line((left, 720, right - 1, 720), fill=(0, 200, 255, 255))
                corners = ((left, top), (right - 1, top), (left, bottom - 1), (right - 1, bottom - 1))
                for point, color in zip(corners, EDGE_COLORS, strict=True):
                    draw.point(point, fill=color)
            frame.save(path)

    def assert_native_crops(self, image, boxes):
        _, last_preview_y = preview_origin(5)
        x = sheet.MARGIN + sheet.CROP_LABEL_WIDTH
        y = last_preview_y + sheet.PREVIEW_HEIGHT + sheet.GAP + sheet.HEADER_HEIGHT
        for index, box in zip(SETTINGS_INDEXES, boxes, strict=True):
            with self.subTest(path=CAPTURE_PATHS[index]), Image.open(self.playtest / CAPTURE_PATHS[index]) as frame:
                row = frame.crop(box)
                copied = image.crop((x, y, x + row.width, y + row.height))
                self.assertEqual(copied.tobytes(), row.tobytes())
                y += max(sheet.LABEL_HEIGHT, row.height) + sheet.GAP

    def test_orders_all_whole_windows_and_preserves_every_edge(self):
        self.write_captures()

        result = self.run_sheet()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("for visual inspection", result.stdout)
        with Image.open(self.output) as image:
            for index, path in enumerate(CAPTURE_PATHS):
                with self.subTest(path=path):
                    x, y = preview_origin(index)
                    width, height = sheet.PREVIEW_WIDTH, sheet.PREVIEW_HEIGHT
                    self.assertEqual(width * 9, height * 16)
                    self.assertEqual(image.getpixel((x + width // 2, y + height // 2)), capture_color(index))
                    edge_points = ((x, y + height // 2), (x + width - 1, y + height // 2),
                                   (x + width // 2, y), (x + width // 2, y + height - 1))
                    self.assertEqual(tuple(map(image.getpixel, edge_points)), EDGE_COLORS)
            self.assert_native_crops(image, DEFAULT_BOXES)

    def test_accepts_per_stage_coordinates_and_keeps_native_pixels(self):
        self.write_captures()

        result = self.run_sheet("--before-crop", *MANUAL_BOXES[0], "--kept-crop", *MANUAL_BOXES[1],
                                "--restart-crop", *MANUAL_BOXES[2])

        self.assertEqual(result.returncode, 0, result.stderr)
        with Image.open(self.output) as image:
            self.assert_native_crops(image, MANUAL_BOXES)

    def test_inset_crops_append_native_pixels_from_the_three_transition_frames(self):
        self.write_captures()
        captures = [self.playtest / path for path in CAPTURE_PATHS]
        originals = [path.read_bytes() for path in captures]
        inset_output = self.job / "resize-with-inset.png"

        default_result = self.run_sheet()
        inset_result = self.run_sheet("--inset-crops", output=inset_output)

        self.assertEqual(default_result.returncode, 0, default_result.stderr)
        self.assertEqual(inset_result.returncode, 0, inset_result.stderr)
        self.assertIn("for visual inspection", inset_result.stdout)
        with Image.open(self.output) as default, Image.open(inset_output) as image:
            self.assertEqual(image.width, default.width)
            self.assertEqual(image.crop((0, 0, default.width, default.height)).tobytes(), default.tobytes())
            x = sheet.MARGIN
            y = default.height + sheet.HEADER_HEIGHT + sheet.INSET_LABEL_HEIGHT
            for index in INSET_INDEXES:
                with self.subTest(path=CAPTURE_PATHS[index]), Image.open(captures[index]) as frame:
                    crop = frame.crop(INSET_BOX)
                    copied = image.crop((x, y, x + crop.width, y + crop.height))
                    self.assertEqual(copied.tobytes(), crop.tobytes())
                    x += crop.width + sheet.GAP
            self.assertEqual(image.height, y + (INSET_BOX[3] - INSET_BOX[1]) + sheet.MARGIN)
        for path, original in zip(captures, originals, strict=True):
            with self.subTest(path=path):
                self.assertEqual(path.read_bytes(), original)

    def test_accepts_job_out_and_playtest_paths(self):
        self.playtest.mkdir(parents=True)
        for source in (self.job, self.job / "out", self.playtest):
            with self.subTest(source=source):
                self.assertEqual(sheet.playtest_directory(source), self.playtest)

    def test_missing_frame_cannot_be_substituted_from_another_walk(self):
        self.write_captures()
        other_walk = self.playtest / "walk-other"
        other_walk.mkdir()
        path = self.playtest / CAPTURE_PATHS[-1]
        path.rename(other_walk / path.name)

        result = self.run_sheet()

        self.assert_capture_error(result, -1, "missing")

    def test_rejects_wrong_dimensions(self):
        self.write_captures()
        Image.new("RGB", (1280, 720)).save(self.playtest / CAPTURE_PATHS[-1])

        result = self.run_sheet()

        self.assert_capture_error(result, -1, "expected 1920x1080 PNG, got 1280x720")

    def test_rejects_unreadable_pngs_and_failed_checksums(self):
        self.write_captures()
        path = self.playtest / CAPTURE_PATHS[-1]
        original = path.read_bytes()
        bad_idat = bytearray(original)
        idat = original.index(b"IDAT")
        length = int.from_bytes(original[idat - 4:idat], "big")
        bad_idat[idat + 4 + length] ^= 0xFF
        for content, error in (
            (b"bad capture", "cannot identify image file"),
            (bad_idat, "bad header checksum"),
            (original[:-1], "damaged IEND"),
        ):
            with self.subTest(error=error):
                path.write_bytes(content)
                self.assert_capture_error(self.run_sheet(), -1, error)

    def test_rejects_empty_and_out_of_bounds_crops(self):
        self.write_captures()
        for box in ((20, 2, 20, 10), (0, 0, 1921, 1080), (-1, 5, 25, 30)):
            with self.subTest(box=box):
                self.assert_capture_error(self.run_sheet("--restart-crop", *box), -1, "outside the frame or is empty")

    def assert_capture_error(self, result, index, error):
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(CAPTURE_PATHS[index], result.stderr)
        self.assertIn(error, result.stderr)
        self.assertFalse(self.output.exists())

    def test_existing_outputs_and_input_files_are_never_overwritten(self):
        self.write_captures()
        self.output.write_bytes(b"existing sheet")
        capture = self.playtest / CAPTURE_PATHS[0]
        for target in (self.output, capture):
            with self.subTest(path=target):
                original = target.read_bytes()
                result = self.run_sheet(output=target)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("File exists", result.stderr)
                self.assertEqual(target.read_bytes(), original)

        inset_source = self.playtest / CAPTURE_PATHS[INSET_INDEXES[0]]
        original = inset_source.read_bytes()
        result = self.run_sheet("--inset-crops", output=inset_source)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("File exists", result.stderr)
        self.assertEqual(inset_source.read_bytes(), original)


if __name__ == "__main__":
    unittest.main()

import csv
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw


SCRIPT = Path(__file__).with_name("walk_rock_banners.sh").resolve()
SIZE = (3840, 2160)
TAG = "rock-banners.fixture"
START_TIME = 1_700_000_000_000_000_000
CROPS = {"left": (1884, 558, 1944, 627), "right": (2091, 558, 2151, 627)}
TIMELINE = [
    (phase, number, hems)
    for phase, samples in (
        ("home", ((0, 1), (2, 0), (1, 2), (0, 1))),
        ("paused", ((1, 2), (1, 2), (1, 2))),
        ("resumed", ((2, 0), (0, 2), (1, 1), (2, 0))),
    )
    for number, hems in enumerate(samples, 1)
]


def full_frame(directory, phase, number):
    return directory / f"{TAG}-{phase}-{number}.png"


def draw_frame(
    directory, phase, number, hems, *, shift=0, hide=None, clip=False, show_pause=None, shade=0,
):
    paused = phase == "paused"
    if show_pause is None:
        show_pause = paused
    stone = (54, 54, 54) if paused else (92, 92, 92)
    gold = (125, 94, 54) if paused else (198 - shade, 150 - shade, 85 - shade)
    slate = (39, 45, 56) if paused else (62, 70, 86)
    with Image.new("RGB", SIZE, stone) as frame:
        draw = ImageDraw.Draw(frame)
        draw.rectangle((1866 + shift, 538, 2180 + shift, 635), fill=slate)
        # Scene changes outside the evidence crops accompany every capture.
        draw.ellipse((2450, 383 + number * 4, 2550, 434 + number * 4), fill="white")
        draw.rectangle((51, 53, 162 + number * 7, 68), fill=gold)
        if show_pause:
            draw.rectangle((1800, 1026, 2040, 1068), fill=gold)
        for (name, (left, top, _, _)), hem in zip(CROPS.items(), hems, strict=True):
            if name == hide:
                continue
            x = left + (0 if clip and name == "left" else 9) + shift
            y = top + 8
            draw.polygon(
                ((x, y), (x + 42, y), (x + 42, y + 44 + hem),
                 (x + 21, y + 49 + hem), (x, y + 44 + hem)),
                fill=gold,
            )
            draw.polygon(
                ((x + 5, y + 5), (x + 37, y + 5), (x + 37, y + 39 + hem),
                 (x + 21, y + 44 + hem), (x + 5, y + 39 + hem)),
                fill=slate,
            )
        path = full_frame(directory, phase, number)
        frame.save(path, compress_level=1)
    index = next(i for i, sample in enumerate(TIMELINE, 1) if sample[:2] == (phase, number))
    stamp = START_TIME + index * 1_000_000_000
    os.utime(path, ns=(stamp, stamp))


class BannerLaunchTests(unittest.TestCase):
    def test_watch_frames_start_after_the_splash(self):
        self.assertIn("-r 'Splash closed after'", SCRIPT.read_text())
        self.assertIn('tools/wait_for_rock_table.py', SCRIPT.read_text())


class BannerWalkReviewTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temporary = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temporary.cleanup)
        cls.fixture = Path(temporary.name) / f"walk-{TAG}"
        cls.fixture.mkdir()
        start = cls.fixture / "capture-start"
        start.touch()
        os.utime(start, ns=(START_TIME, START_TIME))
        for phase, number, hems in TIMELINE:
            draw_frame(cls.fixture, phase, number, hems)

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name) / self.fixture.name
        shutil.copytree(self.fixture, self.directory)

    def review(self):
        return subprocess.run(
            ["sh", str(SCRIPT), "--review", str(self.directory)],
            capture_output=True, text=True, timeout=30, check=False,
        )

    def assert_rejected(self, reason):
        result = self.review()
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(reason, result.stderr)
        self.assertNotIn("MANUAL VISUAL REVIEW REQUIRED", result.stdout)
        self.assertFalse((self.directory / "banner-evidence.txt").exists())

    def test_valid_capture_retains_crops_and_timestamps_for_manual_review(self):
        result = self.review()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("MANUAL VISUAL REVIEW REQUIRED", result.stdout)
        report = self.directory / "banner-evidence.txt"
        self.assertEqual(report.read_text(), result.stdout)
        with (self.directory / "captures.csv").open(newline="") as timeline:
            rows = list(csv.DictReader(timeline))
        self.assertEqual(len(rows), len(TIMELINE))
        crops = self.directory / "banner-crops"
        self.assertEqual(len(list(crops.glob("*.png"))), 2 * len(TIMELINE))
        for index, (row, (phase, number, _)) in enumerate(zip(rows, TIMELINE, strict=True), 1):
            path = full_frame(self.directory, phase, number)
            self.assertEqual(row["full_frame"], path.name)
            self.assertEqual(row["phase"], phase)
            self.assertEqual(int(row["unix_mtime_ns"]), path.stat().st_mtime_ns)
            self.assertEqual(int(row["elapsed_ns"]), index * 1_000_000_000)
        with Image.open(full_frame(self.directory, "paused", 1)) as frame:
            for name, box in CROPS.items():
                with Image.open(crops / f"paused-1-{name}.png") as crop:
                    self.assertIsNone(ImageChops.difference(frame.crop(box), crop).getbbox())

    def test_missing_frame_invalidates_previous_review(self):
        previous = self.directory / "banner-evidence.txt"
        previous.write_text("Old review")
        full_frame(self.directory, "home", 2).unlink()
        self.assert_rejected("Missing full frame")

    def test_missing_capture_start(self):
        (self.directory / "capture-start").unlink()
        self.assert_rejected("Missing capture start marker")

    def test_stale_or_out_of_order_frame(self):
        path = full_frame(self.directory, "home", 2)
        os.utime(path, ns=(START_TIME, START_TIME))
        self.assert_rejected("Stale, out-of-order or too closely spaced capture")

    def test_corrupt_png(self):
        path = full_frame(self.directory, "home", 1)
        path.write_bytes(b"\x89PNG\r\n\x1a\ntruncated")
        self.assert_rejected("Cannot decode full PNG")

    def test_wrong_resolution(self):
        path = full_frame(self.directory, "home", 1)
        with Image.new("RGB", (1280, 720)) as frame:
            frame.save(path)
        self.assert_rejected("Expected 3840x2160 full frame")

    def test_missing_banner(self):
        draw_frame(self.directory, "home", 1, (0, 1), hide="right")
        self.assert_rejected("No gold trim in home-1 right banner")

    def test_clipped_banner(self):
        draw_frame(self.directory, "home", 1, (0, 1), clip=True)
        self.assert_rejected("Clipped or unresolved cloth in home-1 left banner")

    def test_steam_and_ui_changes_alone_do_not_qualify(self):
        for number in range(1, 5):
            draw_frame(self.directory, "home", number, (0, 1))
        self.assert_rejected("Insufficient hem change during home in left banner")
        self.assertTrue((self.directory / "captures.csv").is_file())
        self.assertTrue((self.directory / "banner-crops" / "resumed-4-right.png").is_file())

    def test_gold_shading_without_boundary_change_does_not_qualify(self):
        for number in range(1, 5):
            draw_frame(self.directory, "home", number, (0, 1), shade=number * 10)
        self.assert_rejected("Insufficient hem change during home in left banner")

    def test_both_banners_must_move_after_resume(self):
        for phase, number, (left, _) in TIMELINE[-4:]:
            draw_frame(self.directory, phase, number, (left, 0))
        self.assert_rejected("Insufficient hem change during resumed in right banner")

    def test_camera_shift_with_visible_cloth_is_rejected(self):
        draw_frame(self.directory, "home", 3, (1, 2), shift=2)
        self.assert_rejected("Static hall edge changed during home")

    def test_cloth_moving_during_pause_is_rejected(self):
        draw_frame(self.directory, "paused", 2, (3, 2))
        self.assert_rejected("Cloth changed during settled Pause in left banner")

    def test_missing_pause_overlay(self):
        draw_frame(self.directory, "paused", 1, (1, 2), show_pause=False)
        self.assert_rejected("Expected visible Pause in paused-1")

    def test_pause_overlay_still_visible_after_resume(self):
        draw_frame(self.directory, "resumed", 1, (2, 0), show_pause=True)
        self.assert_rejected("Expected closed Pause in resumed-1")


if __name__ == "__main__":
    unittest.main()

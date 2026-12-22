import csv
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from typing import NamedTuple

from PIL import Image, ImageChops, ImageDraw


SCRIPT = Path(__file__).with_name("walk_rock_banners.sh").resolve()
SIZE = (3840, 2160)
TAG = "rock-banners.fixture"
START_TIME = 1_700_000_000_000_000_000
CROPS = {"left": (1188, 432, 1296, 528), "right": (2559, 408, 2667, 504)}
# The 720p motion walk crops: same x range and top, bottom above the Pause dialog.
CROPS_720P = {"left": (396, 144, 432, 161), "right": (853, 136, 889, 161)}
TIMELINE = [
    (phase, number, offsets)
    for phase, samples in (
        ("home", ((0, 1), (2, 0), (1, 2), (0, 1))),
        ("paused", ((1, 2), (1, 2), (1, 2))),
        ("resumed", ((2, 0), (0, 2), (1, 1), (2, 0))),
    )
    for number, offsets in enumerate(samples, 1)
]


class Lift(NamedTuple):
    # Raise a band of rows of both falls: the whole streak window (18 px at 4K) by `window`
    # gray levels and, when `flank` is set, the two flank pixels by `flank`.
    rows: range
    window: int = 0
    flank: int = 0


def full_frame(directory, phase, number):
    return directory / f"{TAG}-{phase}-{number}.png"


def draw_frame(
    directory, phase, number, offsets, *, shift=0, hide=None, clip=False, show_pause=None, shade=0,
    changing_flanks=False, scene_tint=0, halo=0, lift=None,
):
    paused = phase == "paused"
    if show_pause is None:
        show_pause = paused
    stone = (54, 54, 54) if paused else (92, 92, 92)
    gold = (213, 168, 71)
    slate = (39, 45, 56) if paused else (62, 70, 86)
    with Image.new("RGB", SIZE, stone) as frame:
        draw = ImageDraw.Draw(frame)
        draw.rectangle((693 + shift, 660, 1110 + shift, 1298), fill=slate)
        # Scene changes outside the evidence crops accompany every capture.
        draw.ellipse((2450, 383 + number * 4, 2550, 434 + number * 4), fill="white")
        draw.rectangle((51, 53, 162 + number * 7, 68), fill=gold)
        if show_pause:
            draw.rectangle((1800, 985, 2040, 1027), fill=gold)
        for (name, (left, top, right, bottom)), offset in zip(CROPS.items(), offsets, strict=True):
            if name == hide:
                continue
            if scene_tint:
                # Island and cloud around the fall change with the sample: flanks and streak alike.
                draw.rectangle((left - 4, top, right + 4, bottom), fill=((92 + scene_tint,) * 3))
            slope = 0.28 if name == "left" else -0.30
            for row in range(96):
                x = left + 54 + round(row * slope) + shift
                if clip and name == "left":
                    x = left
                value = (155 if (row - offset * 8) % 32 < 16 else 119) - shade
                raised = lift.window if lift and row in lift.rows else 0
                if halo or raised:
                    # Brighten the 18 px streak window around the streak line.
                    draw.line((x - 9, top + row, x + 8, top + row), fill=((stone[0] + halo + raised,) * 3))
                draw.line((x - 2, top + row, x + 2, top + row), fill=((value + raised,) * 3))
                if lift and raised and lift.flank:
                    for side in (x - 18, x + 18):
                        draw.point((side, top + row), fill=((stone[0] + lift.flank,) * 3))
                if changing_flanks:
                    flank = 104 if (row // 16 + number) % 2 else 80
                    for side in (x - 18, x + 18):
                        draw.point((side, top + row), fill=(flank,) * 3)
        path = full_frame(directory, phase, number)
        frame.save(path, compress_level=1)
    index = next(i for i, sample in enumerate(TIMELINE, 1) if sample[:2] == (phase, number))
    stamp = START_TIME + index * 1_000_000_000
    os.utime(path, ns=(stamp, stamp))


class BannerLaunchTests(unittest.TestCase):
    def test_watch_frames_start_after_the_splash(self):
        self.assertIn("-r 'Home shown after'", SCRIPT.read_text())
        self.assertIn('tools/wait_for_rock_table.py', SCRIPT.read_text())
        self.assertIn(r"scroll:-56 sleep:1 key:F2:0.2 waitlog:(?:^|:\s)District\sblocks:\sShown$:30 sleep:1", SCRIPT.read_text())
        for key in ("Up", "Right"):
            self.assertIn(f"key:{key}:0.2 sleep:0.5 key:Return", SCRIPT.read_text())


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
        for phase, number, offsets in TIMELINE:
            draw_frame(cls.fixture, phase, number, offsets)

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

    def test_4k_crops_scale_the_720p_crops_and_are_reported(self):
        result = self.review()
        self.assertIn(f"Full frame {SIZE}, waterfall crops {CROPS}", result.stdout)
        for name, (left, top, right, bottom) in CROPS.items():
            small = CROPS_720P[name]
            self.assertEqual((left, top, right), tuple(3 * v for v in small[:3]))
            self.assertEqual(bottom, 3 * (small[1] + 32))

    def test_scores_all_six_pairs_of_a_phase_against_their_flanks(self):
        result = self.review()
        for phase, pairs in (("home", 6), ("resumed", 6)):
            for name in CROPS:
                line = next(line for line in result.stdout.splitlines()
                            if line.startswith(f"{phase} {name} waterfall pair scores"))
                self.assertEqual(line.count("(streak"), pairs, line)
                self.assertIn("flank 0.00", line)

    def test_missing_frame_invalidates_previous_review(self):
        previous = self.directory / "banner-evidence.txt"
        previous.write_text("Old review")
        full_frame(self.directory, "home", 2).unlink()
        self.assert_rejected("Missing, stale or out-of-order screenshot")

    def test_missing_capture_start(self):
        (self.directory / "capture-start").unlink()
        self.assert_rejected("Missing capture start marker")

    def test_stale_or_out_of_order_frame(self):
        path = full_frame(self.directory, "home", 2)
        os.utime(path, ns=(START_TIME, START_TIME))
        self.assert_rejected("too closely spaced capture")

    def test_corrupt_png(self):
        path = full_frame(self.directory, "home", 1)
        path.write_bytes(b"\x89PNG\r\n\x1a\ntruncated")
        self.assert_rejected("cannot decode PNG")

    def test_wrong_resolution(self):
        path = full_frame(self.directory, "home", 1)
        with Image.new("RGB", (1280, 720)) as frame:
            frame.save(path)
        self.assert_rejected("expected 3840x2160 PNG")

    def test_missing_waterfall(self):
        draw_frame(self.directory, "home", 1, (0, 1), hide="right")
        self.assert_rejected("Missing or clipped right waterfall in home-1")

    def test_clipped_waterfall(self):
        draw_frame(self.directory, "home", 1, (0, 1), clip=True)
        self.assert_rejected("Missing or clipped left waterfall in home-1")

    def test_unrelated_scene_and_ui_changes_alone_do_not_qualify(self):
        for number in range(1, 5):
            draw_frame(self.directory, "home", number, (0, 1))
        self.assert_rejected("No visible home motion in left waterfall")
        self.assertTrue((self.directory / "captures.csv").is_file())
        self.assertTrue((self.directory / "banner-crops" / "resumed-4-right.png").is_file())

    def test_changing_flanks_with_stationary_waterfalls_do_not_qualify(self):
        for number in range(1, 5):
            draw_frame(self.directory, "home", number, (0, 1), changing_flanks=True)
        self.assert_rejected("No visible home motion in left waterfall")

    def test_uniform_shading_does_not_qualify(self):
        for number in range(1, 5):
            draw_frame(self.directory, "home", number, (0, 1), shade=number * 10)
        self.assert_rejected("No visible home motion in left waterfall")

    def test_drift_that_moves_streak_and_flanks_together_does_not_qualify(self):
        for number in range(1, 5):
            draw_frame(self.directory, "home", number, (0, 1), scene_tint=30 * (number % 2))
        self.assert_rejected("No visible home motion in left waterfall")

    def test_left_waterfall_must_move_at_4k(self):
        # The 720p walk does not require the left fall. The 4K review does.
        for phase, number, (_, right) in TIMELINE[:4]:
            draw_frame(self.directory, phase, number, (0, right))
        self.assert_rejected("No visible home motion in left waterfall")

    def test_streak_change_below_the_frozen_limit_is_still_a_change_during_pause(self):
        # A faint halo around the streak moves no row by 4 gray levels, so the row count
        # alone misses it. Only FROZEN_MAX_CHANGE rejects its mean change of 1.3.
        draw_frame(self.directory, "paused", 2, (1, 2), halo=2)
        self.assert_rejected("left waterfall changed during paused")

    def draw_home(self, lifted):
        # Constant streaks: only the lift changes between frames, on alternate frames.
        for phase, number, _ in TIMELINE[:4]:
            lift = lifted if number % 2 == 0 else None
            draw_frame(self.directory, phase, number, (0, 0), lift=lift)

    def draw_home_offsets(self, offsets):
        # Both falls at the same offset per frame. Offsets 4 apart are the same picture.
        for phase, number, _ in TIMELINE[:4]:
            offset = offsets[number - 1]
            draw_frame(self.directory, phase, number, (offset, offset))

    def test_three_moving_pairs_of_six_are_not_motion(self):
        # Frames 2 to 4 repeat frame 1's picture: only the three pairs with frame 4 change.
        self.draw_home_offsets((0, 0, 0, 1))
        self.assert_rejected("No visible home motion in left waterfall")

    def test_four_moving_pairs_of_six_are_motion(self):
        self.draw_home_offsets((0, 0, 1, 1))
        result = self.review()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_motion_is_counted_over_all_pairs_not_only_consecutive_ones(self):
        # Consecutive pairs: still, moving, still (one of three). All six pairs: four move.
        self.draw_home_offsets((0, 4, 1, 5))
        result = self.review()
        self.assertEqual(result.returncode, 0, result.stderr)
        line = next(line for line in result.stdout.splitlines()
                    if line.startswith("home left waterfall pair scores"))
        self.assertEqual(line.count("(streak"), 6, line)

    def test_gain_alone_rejects_a_streak_change_under_one_gray_level(self):
        # Flanks still (ratio infinite), 22 coherent rows, but streak change 0.92 < 1.0.
        self.draw_home(Lift(range(10, 32), window=4))
        self.assert_rejected("No visible home motion in left waterfall")

    def test_ratio_alone_rejects_a_streak_that_barely_leads_its_flanks(self):
        # Streak 3.33 against flank 2.08: gain 1.25 and 40 rows clear, ratio 1.6 does not.
        self.draw_home(Lift(range(0, 40), window=8, flank=5))
        self.assert_rejected("No visible home motion in left waterfall")

    def test_streak_only_change_with_still_flanks_counts_as_motion(self):
        # The check reads the fall's own pixels against its flanks, not the direction of flow.
        self.draw_home(Lift(range(0, 40), window=4))
        result = self.review()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("flank 0.00", next(line for line in result.stdout.splitlines()
                                         if line.startswith("home left waterfall pair scores")))

    def test_both_waterfalls_must_move_after_resume(self):
        for phase, number, (left, _) in TIMELINE[-4:]:
            draw_frame(self.directory, phase, number, (left, 0))
        self.assert_rejected("No visible resumed motion in right waterfall")

    def test_camera_shift_with_visible_waterfalls_is_rejected(self):
        draw_frame(self.directory, "home", 3, (1, 2), shift=2)
        self.assert_rejected("District edge changed in home-3")

    def test_waterfall_moving_during_pause_is_rejected(self):
        draw_frame(self.directory, "paused", 2, (3, 2))
        self.assert_rejected("left waterfall changed during paused")

    def test_camera_shift_across_phases_is_rejected(self):
        for phase, number, offsets in TIMELINE[-4:]:
            draw_frame(self.directory, phase, number, offsets, shift=3)
        self.assert_rejected("District edge changed in resumed-1")

    def test_missing_pause_overlay(self):
        draw_frame(self.directory, "paused", 1, (1, 2), show_pause=False)
        self.assert_rejected("Expected visible Pause in paused-1")

    def test_pause_overlay_still_visible_after_resume(self):
        draw_frame(self.directory, "resumed", 1, (2, 0), show_pause=True)
        self.assert_rejected("Expected closed Pause in resumed-1")


if __name__ == "__main__":
    unittest.main()

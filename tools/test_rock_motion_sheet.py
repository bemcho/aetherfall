import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from PIL import Image, ImageDraw


SCRIPT = Path(__file__).with_name("rock_motion_sheet.py")
NORMAL_SHOTS = (
    "home-start", "home-later", "home-pause", "home-pause-later",
    "home-resumed", "home-resumed-later",
)
REDUCED_SHOTS = ("home-reduced-start", "home-reduced-later")


def fixture_walk(playtest, tag, red):
    paths = []
    for mode, shots in (("", NORMAL_SHOTS), ("-reduced", REDUCED_SHOTS)):
        walk_tag = f"rock-motion{mode}.{tag}"
        directory = playtest / f"walk-{walk_tag}"
        directory.mkdir(parents=True)
        for shot in shots:
            index = len(paths)
            path = directory / f"{walk_tag}-{shot}.png"
            frame = Image.new("RGB", (1280, 720), (12, 14, 16))
            draw = ImageDraw.Draw(frame)
            draw.rectangle((597, 104, 643, 187), fill=(red, index, 40))
            draw.rectangle((861, 104, 932, 187), fill=(red, index, 80))
            draw.point((597, 104), fill=(red, index, 41))
            draw.point((861, 104), fill=(red, index, 81))
            frame.save(path)
            paths.append(path)
    return paths


class RockMotionSheetTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.job = self.root / "current"
        self.playtest = self.job / "out/target/playtest"
        self.captures = fixture_walk(self.playtest, "ABC123", 50)
        self.output = self.root / "sheet.png"

    def run_sheet(self, source, *options, output=None):
        return subprocess.run(
            [sys.executable, "-B", str(SCRIPT), str(source), *map(str, options),
             "--output", str(output or self.output)],
            capture_output=True,
            text=True,
            check=False,
        )

    def assert_pair(self, sheet, top, phase, red):
        for shot, positions in enumerate(((232, 385), (625, 778))):
            for left, side, width in zip(positions, (40, 80), (141, 216), strict=True):
                index = 2 * phase + shot
                self.assertEqual(sheet.getpixel((left, top)), (red, index, side + 1))
                self.assertEqual(sheet.getpixel((left + 2, top + 2)), (red, index, side + 1))
                self.assertEqual(sheet.getpixel((left + 3, top)), (red, index, side))
                self.assertEqual(sheet.getpixel((left + width - 1, top + 251)), (red, index, side))
                self.assertEqual(sheet.getpixel((left + width, top + 251)), (23, 27, 32))
                self.assertEqual(sheet.getpixel((left, top + 252)), (23, 27, 32))

    def assert_rejected(self, result, detail):
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(detail, result.stderr)
        self.assertFalse(self.output.exists())

    def test_single_walk_uses_matched_crops_in_walk_order(self):
        original = [capture.read_bytes() for capture in self.captures]
        result = self.run_sheet(self.job)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("for visual inspection", result.stdout)
        with Image.open(self.output) as sheet:
            for phase in range(4):
                self.assert_pair(sheet, 172 + phase * 358, phase, 50)
            self.assertEqual(sheet.info["Walk normal motion"], str(self.captures[0].parent))
            self.assertEqual(sheet.info["Walk reduced motion"], str(self.captures[-1].parent))
        self.assertEqual([capture.read_bytes() for capture in self.captures], original)

    def test_baseline_and_candidate_align_in_each_phase(self):
        baseline = self.root / "older/out"
        shots = fixture_walk(baseline / "target/playtest", "DEF456", 100)
        result = self.run_sheet(self.playtest, "--baseline", baseline)
        self.assertEqual(result.returncode, 0, result.stderr)
        with Image.open(self.output) as sheet:
            for phase in range(4):
                top = 172 + phase * 670
                self.assert_pair(sheet, top, phase, 100)
                self.assert_pair(sheet, top + 312, phase, 50)
            self.assertEqual(sheet.info["Baseline reduced motion"], str(shots[-1].parent))
            self.assertEqual(sheet.info["Candidate reduced motion"], str(self.captures[-1].parent))

    def test_missing_frame_and_missing_reduced_directory_fail(self):
        self.captures[-1].unlink()
        self.assert_rejected(self.run_sheet(self.job), self.captures[-1].name)
        self.captures[-1].parent.rename(self.root / "reduced")
        self.assert_rejected(self.run_sheet(self.job), "walk-rock-motion-reduced.* directory, found 0")

    def test_multiple_walk_directories_are_ambiguous(self):
        (self.playtest / "walk-rock-motion.OTHER1").mkdir()
        self.assert_rejected(self.run_sheet(self.job), "walk-rock-motion.* directory, found 2")

    def test_corrupt_png_wrong_size_and_blank_frame_fail(self):
        capture = self.captures[-1]
        original = capture.read_bytes()
        for data, error in (
            (b"invalid image", "cannot identify image file"),
            (original[:-4], "IEND"),
        ):
            with self.subTest(error=error):
                capture.write_bytes(data)
                self.assert_rejected(self.run_sheet(self.job), error)
        Image.new("RGB", (1279, 720), "white").save(capture)
        self.assert_rejected(self.run_sheet(self.job), "expected 1280x720 PNG, got 1279x720")
        Image.new("RGB", (1280, 720)).save(capture)
        self.assert_rejected(self.run_sheet(self.job), "blank Rock City motion screenshot")

    def test_rejects_symlinked_capture(self):
        capture = self.captures[-1]
        capture.unlink()
        capture.symlink_to(self.captures[-2])
        self.assert_rejected(self.run_sheet(self.job), "expected a regular PNG capture")

    def test_output_cannot_replace_source_capture(self):
        source = self.captures[0]
        original = source.read_bytes()
        self.assert_rejected(self.run_sheet(self.job, output=source), "File exists")
        self.assertEqual(source.read_bytes(), original)


if __name__ == "__main__":
    unittest.main()

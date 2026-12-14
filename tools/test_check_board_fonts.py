from importlib.util import find_spec
from pathlib import Path
from shutil import copyfile
from tempfile import TemporaryDirectory
import unittest

from check_board_fonts import FONT_DIR, check_fonts


@unittest.skipUnless(find_spec("fontTools"), "offline font check requires local fontTools")
class BoardFontTests(unittest.TestCase):
    def setUp(self):
        scratch = TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.font_dir = Path(scratch.name)
        for font in FONT_DIR.glob("*.ttf"):
            copyfile(font, self.font_dir / font.name)

    def test_packaged_faces_cover_board_samples(self):
        report, failed = check_fonts(FONT_DIR)

        self.assertFalse(failed, report)
        self.assertEqual(len(report), 4)

    def test_swapped_inter_weights_fail_even_when_the_family_matches(self):
        regular = "Inter-Regular.ttf"
        medium = "Inter-Medium.ttf"
        copyfile(FONT_DIR / medium, self.font_dir / regular)
        copyfile(FONT_DIR / regular, self.font_dir / medium)

        report, failed = check_fonts(self.font_dir)

        self.assertTrue(failed)
        self.assertIn(f"FAIL body {regular}: expected OS/2 weight 400, found 500", report)
        self.assertIn(f"FAIL body-medium {medium}: expected OS/2 weight 500, found 400", report)

    def test_missing_middle_dot_fails_for_the_actual_board_heading(self):
        from fontTools.ttLib import TTFont

        filename = "SpaceGrotesk-SemiBold.ttf"
        with TTFont(FONT_DIR / filename) as font:
            self.assertIn(ord("·"), font.getBestCmap())
            for table in font["cmap"].tables:
                if table.isUnicode():
                    table.cmap.pop(ord("·"), None)
            font.save(self.font_dir / filename)

        report, failed = check_fonts(self.font_dir)

        self.assertTrue(failed)
        self.assertIn(
            f"FAIL heading {filename}: missing glyphs in '0 · Flush': U+00B7 '·'", report
        )


if __name__ == "__main__":
    unittest.main()

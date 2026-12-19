"""The Rock City key hints stay clear of the Plot names, measured with the game's own font.

The hint stands at the top left of the Rock City view and of F3's view (home/mod.rs), the Plot names
beside the north-west courts (data/home/city_names.ron). At 1280x720 the Plot names' left edge is
346 px (reports/city-names-2-fix-5-layout.py: Plot 1's chip, x 346-401; Plot 2 stands east of its
court); the key hint's box is its widest line plus 12 px padding each side, from x 17. The box must end at least HINT_MARGIN_PX short of the names, past
the model's 4 px gap, so a change to the words that keeps the line count but widens a line fails here.
"""

from pathlib import Path
import re
import unittest

from PIL import ImageFont

ROOT = Path(__file__).resolve().parent.parent
FONT = ROOT / "assets" / "fonts" / "Inter-Medium.ttf"
HUD_SMALL_PX = 13
HINT_LEFT_PX = 17
HINT_PADDING_PX = 12
PLOT_NAMES_LEFT_PX = 346
LAYOUT_GAP_PX = 4
HINT_MARGIN_PX = 20
PLOT_EAST_M = {"places.plot_1": "-366.0", "places.plot_2": "-252.0"}


def hint_lines(constant):
    source = (ROOT / "crates/aetherfall/src/home/mod.rs").read_text(encoding="utf-8")
    match = re.search(rf'const {constant}: &str = "([^"]*)";', source)
    assert match, f"{constant} not found in home/mod.rs"
    return match.group(1).replace("\\n", "\n").splitlines()


def box_right_edge_px(lines):
    font = ImageFont.truetype(str(FONT), HUD_SMALL_PX)
    widest = max(font.getlength(line) for line in lines)
    return HINT_LEFT_PX + HINT_PADDING_PX + widest + HINT_PADDING_PX


class RockCityHintTests(unittest.TestCase):
    def test_each_hint_box_ends_clear_of_the_plot_names(self):
        for constant in ("TO_BATTLE", "PREVIEW_TO_HOME"):
            lines = hint_lines(constant)
            right = box_right_edge_px(lines)
            room = PLOT_NAMES_LEFT_PX - LAYOUT_GAP_PX - right
            self.assertGreaterEqual(
                room, HINT_MARGIN_PX,
                f"{constant}: its box ends at x {right:.1f}, {room:.1f} px short of the Plot names "
                f"(at least {HINT_MARGIN_PX} wanted): {lines}",
            )

    def test_the_hints_have_four_lines(self):
        for constant in ("TO_BATTLE", "PREVIEW_TO_HOME"):
            self.assertEqual(len(hint_lines(constant)), 4, constant)

    def test_l_names_is_on_line_one_where_the_f7_and_f8_windows_do_not_cover_it(self):
        for constant in ("TO_BATTLE", "PREVIEW_TO_HOME"):
            self.assertIn("L Names", hint_lines(constant)[0], constant)

    def test_the_hints_name_the_keys_in_the_expected_lines(self):
        self.assertEqual(hint_lines("TO_BATTLE"), [
            "F2 Districts · F4 Light · F6 Sky · L Names",
            "F7 Home · F8 Science Bench · F9 Battle",
            "Right drag to orbit · Wheel to zoom",
            "F1 Hide UI",
        ])
        self.assertEqual(hint_lines("PREVIEW_TO_HOME"), [
            "L Names · F3 Back to live Home · F6 Sky",
            "F2 Districts · F4 Light · F7 Home · F9 Battle",
            "F8 Science Bench · Right drag to orbit",
            "Wheel to zoom · F1 Hide UI",
        ])

    def test_the_plot_names_still_stand_where_the_hints_were_measured_against(self):
        rows = (ROOT / "data/home/city_names.ron").read_text(encoding="utf-8")
        for plot, east in PLOT_EAST_M.items():
            row = next(line for line in rows.splitlines() if f'text: "{plot}"' in line)
            self.assertIn(f"east: {east}", row, row)

    def test_the_measure_reads_the_widest_line_with_the_real_font(self):
        # 263.9 px for "F2 Districts · F4 Light · F7 Home · F9 Battle", measured on 2026-12-18.
        right = box_right_edge_px(["F2 Districts · F4 Light · F7 Home · F9 Battle"])
        self.assertAlmostEqual(right, 17 + 24 + 263.9, delta=1.0)


if __name__ == "__main__":
    unittest.main()

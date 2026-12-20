"""Each Plot name stands level with its own court at the Rock City opening view.

The two free courts in the north-west (56 x 40 m, east -337 to -281, south -290 to -250 and -248 to
-208, 1.6 m over the city root) are only about 21 px apart on screen at the 970 m opening view of
1280x720, while a name chip is 25.6 px high and needs 29.6 px between two anchors: one column of two
names cannot be level with both courts. So Plot 1 stands west of its court and Plot 2 east of its
court. A name that is one court off reads as the other court's name, so each chip must cover at least
half of its own court's screen rows and fewer rows of the other court than of its own. The game hides
a label that comes within ANCHOR_GAP_PX (widgets.rs) of one placed before it, so the two chips must
keep that gap and a margin.

This historical preview fixture uses a nominal opening focus (0, 1600, 200) rather than the
installed street height used in test_city_label_distribution.py (otherwise the same camera,
970 m, pitch 60 degrees, yaw 0, vertical field of view 45 degrees; a chip stands above its anchor).
The anchors, with the default clearance applied as the game applies it, are read from
data/home/city_names.ron, so a changed row is measured, not remembered. The model was within 1 px of
every chip in the picture of verify 0fe93fa7. It needs Pillow (the chip widths are measured with the
game's font). The pwq gate runs it through tools/run_tool_tests.sh; by hand:
python3 -B tools/test_city_plot_rows.py
"""

import math
from pathlib import Path
import re
import unittest

from PIL import ImageFont

ROOT = Path(__file__).resolve().parent.parent
CITY_ROOT_M = 1600.0
VIEW_PX = (1280, 720)
# A chip (widgets.rs `chip_at`): a 13 px line (line height 1.2), CHIP_PADDING 10 x 4, a 1 px border.
CHIP_TEXT_PX = 13
CHIP_BORDER_PX = 1
CHIP_HEIGHT_PX = CHIP_TEXT_PX * 1.2 + 2 * 4 + 2 * CHIP_BORDER_PX
CHIP_SIDES_PX = 2 * 10 + 2 * CHIP_BORDER_PX
GAP_MARGIN_PX = 4
COURT_GROUND_M = 1.6
COURTS_M = {  # east0, east1, south0, south1
    "places.plot_1": (-337.0, -281.0, -290.0, -250.0),
    "places.plot_2": (-337.0, -281.0, -248.0, -208.0),
}


def subtract(a, b):
    return tuple(x - y for x, y in zip(a, b))


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def unit(a):
    length = math.sqrt(dot(a, a))
    return tuple(x / length for x in a)


def opening_camera(size=VIEW_PX, distance=970, focus=(0, CITY_ROOT_M, 200)):
    """`project(east, up, south)` -> (x px, y px) with the opening orbit angles."""
    pitch = math.radians(60)
    eye = (focus[0], focus[1] + distance * math.sin(pitch), focus[2] + distance * math.cos(pitch))
    forward = unit(subtract(focus, eye))
    right = unit(cross(forward, (0, 1, 0)))
    up = cross(right, forward)
    focal = 1 / math.tan(math.radians(45) / 2)
    width, height = size

    def project(east, height_m, south):
        d = subtract((east, height_m, south), eye)
        depth = dot(d, forward)
        scale = focal * height / 2 / depth
        return (width / 2 + dot(d, right) * scale, height / 2 - dot(d, up) * scale)

    def ray(x, y):
        dx = (x - width / 2) * 2 / (height * focal)
        dy = (height / 2 - y) * 2 / (height * focal)
        return eye, tuple(f + dx * r + dy * u for f, r, u in zip(forward, right, up))

    project.ray = ray
    return project


def plot_anchors_m(ron_text):
    """`text` -> (east, up, south) of each Court row, the default clearance applied as the game does."""
    default = float(re.search(r"default_clearance_m:\s*(-?[\d.]+)", ron_text).group(1))
    anchors = {}
    for row in ron_text.splitlines():
        text = re.search(r'text: "([^"]+)"', row)
        court = re.search(r"Court\(east: (-?[\d.]+), south: (-?[\d.]+), ground_m: (-?[\d.]+)\)", row)
        if not (text and court) or row.lstrip().startswith("//"):
            continue
        clearance = re.search(r"clearance_m: Some\((-?[\d.]+)\)", row)
        east, south, ground = (float(v) for v in court.groups())
        anchors[text.group(1)] = (east, CITY_ROOT_M + ground + (float(clearance.group(1)) if clearance else default), south)
    return anchors


def current_ron():
    return (ROOT / "data/home/city_names.ron").read_text(encoding="utf-8")


# The two Plot rows of e35f9aa, as that file had them: Plot 1 explicit +28 m, Plot 2 with the default.
RON_OF_E35F9AA = """(
    default_clearance_m: 10.0,
    names: [
        (text: "places.plot_1", anchor: Court(east: -366.0, south: -270.0, ground_m: 1.6), clearance_m: Some(28.0)),
        (text: "places.plot_2", anchor: Court(east: -366.0, south: -228.0, ground_m: 1.6)),
    ],
)
"""


# The two Plot rows of 0627707: one column west of the courts. Verify 0fe93fa7 showed Plot 2 only.
RON_OF_0627707 = """(
    default_clearance_m: 10.0,
    names: [
        (text: "places.plot_1", anchor: Court(east: -366.0, south: -254.0, ground_m: 1.6), clearance_m: Some(0.0)),
        (text: "places.plot_2", anchor: Court(east: -366.0, south: -198.0, ground_m: 1.6), clearance_m: Some(0.0)),
    ],
)
"""


def chip_width_px(text):
    words = (ROOT / "data/home/text.ron").read_text(encoding="utf-8")
    label = re.search(rf'"{re.escape(text)}": \(text: "([^"]*)"', words).group(1)
    font = ImageFont.truetype(str(ROOT / "assets/fonts/Inter-Medium.ttf"), CHIP_TEXT_PX)
    return font.getlength(label) + CHIP_SIDES_PX


def chip_box_px(project, ron_text, text):
    """x0, y0, x1, y1 of the chip of `text`, centred over its anchor."""
    anchor = plot_anchors_m(ron_text)[text]
    centre = project(*anchor)[0]
    half = chip_width_px(text) / 2
    top, bottom = chip_rows_px(project, anchor)
    return centre - half, top, centre + half, bottom


def plot_chip_gap_px(project, ron_text):
    """The larger of the two axis gaps between the Plot chips, which is what keeps them apart."""
    first = chip_box_px(project, ron_text, "places.plot_1")
    second = chip_box_px(project, ron_text, "places.plot_2")
    return max(
        second[0] - first[2], first[0] - second[2], second[1] - first[3], first[1] - second[3]
    )


def game_anchor_gap_px():
    widgets = (ROOT / "crates/aetherfall/src/widgets.rs").read_text(encoding="utf-8")
    return float(re.search(r"const ANCHOR_GAP_PX: f32 = ([\d.]+);", widgets).group(1))


def chip_rows_px(project, anchor):
    """The chip stands above its anchor, as `project_anchors` places it."""
    anchor_y = project(*anchor)[1]
    return anchor_y - CHIP_HEIGHT_PX, anchor_y


def court_rows_px(project, text):
    east0, east1, south0, south1 = COURTS_M[text]
    ys = [project(e, CITY_ROOT_M + COURT_GROUND_M, s)[1] for e in (east0, east1) for s in (south0, south1)]
    return min(ys), max(ys)


def overlap_px(a, b):
    return max(0.0, min(a[1], b[1]) - max(a[0], b[0]))


def levelness_problems(project, ron_text):
    """Each way a Plot chip of `ron_text` is not level with its own court; empty when all are."""
    anchors = plot_anchors_m(ron_text)
    other = {"places.plot_1": "places.plot_2", "places.plot_2": "places.plot_1"}
    problems = []
    for text in COURTS_M:
        chip = chip_rows_px(project, anchors[text])
        court = court_rows_px(project, text)
        own = overlap_px(chip, court)
        foreign = overlap_px(chip, court_rows_px(project, other[text]))
        if own < (court[1] - court[0]) / 2:
            problems.append(
                f"{text}: chip rows {chip[0]:.0f}-{chip[1]:.0f} cover {own:.1f} px of its court's "
                f"rows {court[0]:.0f}-{court[1]:.0f}, less than half"
            )
        if foreign >= own:
            problems.append(
                f"{text}: chip rows {chip[0]:.0f}-{chip[1]:.0f} cover {foreign:.1f} px of the other "
                f"court's rows, as many as its own ({own:.1f}): a player reads it one court off"
            )
    return problems


class PlotNamesAreLevelWithTheirCourts(unittest.TestCase):
    def setUp(self):
        self.project = opening_camera()

    def test_the_model_reproduces_the_measured_court_rows(self):
        # Reviewer's projection of review 2: court 1 at y 56-76, court 2 at y 77-98.
        for text, (top, bottom) in (("places.plot_1", (56, 76)), ("places.plot_2", (77, 98))):
            rows = court_rows_px(self.project, text)
            self.assertAlmostEqual(rows[0], top, delta=1.5, msg=text)
            self.assertAlmostEqual(rows[1], bottom, delta=1.5, msg=text)

    def test_each_plot_chip_covers_at_least_half_of_its_own_court_and_more_than_the_others(self):
        self.assertEqual([], levelness_problems(self.project, current_ron()))

    def test_the_plot_rows_name_their_clearance_so_the_default_does_not_lift_them(self):
        # The game draws a row without clearance_m at default_clearance_m (10 m, 4-5 px up the picture).
        rows = [line for line in current_ron().splitlines() if "Court(" in line and "text:" in line]
        self.assertEqual(2, len(rows))
        for row in rows:
            self.assertIn("clearance_m: Some(0.0)", row)

    def test_the_plot_chips_stand_on_the_rows_the_header_of_the_data_file_names(self):
        # Header of city_names.ron: chip rows 48-74 (Plot 1) and 77-103 (Plot 2), to the pixel.
        anchors = plot_anchors_m(current_ron())
        for text, (top, bottom) in (("places.plot_1", (48, 74)), ("places.plot_2", (77, 103))):
            chip = chip_rows_px(self.project, anchors[text])
            self.assertEqual((top, bottom), (round(chip[0]), round(chip[1])), text)

    def test_the_model_reproduces_the_chip_measured_in_the_failed_picture(self):
        # Verify 0fe93fa7: Plot 2's chip, border included, x 339-396, rows 77-102.
        box = chip_box_px(self.project, RON_OF_0627707, "places.plot_2")
        for modelled, measured in zip(box, (339, 77, 396, 102)):
            self.assertAlmostEqual(modelled, measured, delta=1.0, msg=str(box))

    def test_the_two_plot_chips_keep_the_games_gap_and_a_margin(self):
        gap = plot_chip_gap_px(self.project, current_ron())
        self.assertGreaterEqual(gap, game_anchor_gap_px() + GAP_MARGIN_PX)

    def test_the_gap_check_fails_with_the_rows_of_0627707_that_hid_plot_1(self):
        self.assertLess(plot_chip_gap_px(self.project, RON_OF_0627707), game_anchor_gap_px())

    def test_the_check_fails_with_the_rows_of_e35f9aa(self):
        problems = levelness_problems(self.project, RON_OF_E35F9AA)
        self.assertTrue(any("places.plot_1" in p and "less than half" in p for p in problems), problems)
        self.assertTrue(any("places.plot_2" in p and "one court off" in p for p in problems), problems)

    def test_the_check_fails_when_the_plot_rows_fall_back_to_the_default_clearance(self):
        without_clearance = re.sub(r", clearance_m: Some\(0\.0\)", "", current_ron())
        anchors = plot_anchors_m(without_clearance)
        self.assertEqual(CITY_ROOT_M + COURT_GROUND_M + 10.0, anchors["places.plot_1"][1])
        chip = chip_rows_px(self.project, anchors["places.plot_2"])
        self.assertNotEqual(77, round(chip[0]), "the default lifts Plot 2 off the rows the header names")


if __name__ == "__main__":
    unittest.main()

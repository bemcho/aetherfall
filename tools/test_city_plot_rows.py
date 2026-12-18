"""Each Plot name stands level with its own court at the Rock City opening view.

The two free courts in the north-west (56 x 40 m, east -337 to -281, south -290 to -250 and -248 to
-208, 1.6 m over the city root) are only about 21 px apart on screen at the 970 m opening view of
1280x720, while a name chip is 24 px high and needs 28 px between two anchors. A name that is one
court off reads as the other court's name, so each chip must cover at least half of its own court's
screen rows and fewer rows of the other court than of its own.

The model is the layout model of the place names (the camera of the opening: focus (0, 1600, 200),
970 m, pitch 60 degrees, yaw 0, vertical field of view 45 degrees; a chip stands above its anchor).
The anchors, with the default clearance applied as the game applies it, are read from
data/home/city_names.ron, so a changed row is measured, not remembered. The model is good to about
2 px. Nothing in pwq.json runs the tools/test_*.py files; run it by hand:
python3 -B tools/test_city_plot_rows.py
"""

import math
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parent.parent
CITY_ROOT_M = 1600.0
VIEW_PX = (1280, 720)
CHIP_HEIGHT_PX = 24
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


def opening_camera():
    """`project(east, up, south)` -> (x px, y px) for the 970 m opening view."""
    pitch = math.radians(60)
    focus = (0.0, CITY_ROOT_M, 200.0)
    eye = (focus[0], focus[1] + 970 * math.sin(pitch), focus[2] + 970 * math.cos(pitch))
    forward = unit(subtract(focus, eye))
    right = unit(cross(forward, (0, 1, 0)))
    up = cross(right, forward)
    focal = 1 / math.tan(math.radians(45) / 2)
    width, height = VIEW_PX

    def project(east, height_m, south):
        d = subtract((east, height_m, south), eye)
        depth = dot(d, forward)
        scale = focal * height / 2 / depth
        return (width / 2 + dot(d, right) * scale, height / 2 - dot(d, up) * scale)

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
        # Header of city_names.ron: chip rows 50-74 (Plot 1) and 79-103 (Plot 2), to the pixel.
        anchors = plot_anchors_m(current_ron())
        for text, (top, bottom) in (("places.plot_1", (50, 74)), ("places.plot_2", (79, 103))):
            chip = chip_rows_px(self.project, anchors[text])
            self.assertEqual((top, bottom), (round(chip[0]), round(chip[1])), text)

    def test_the_two_plot_chips_do_not_touch_each_other(self):
        anchors = plot_anchors_m(current_ron())
        first = chip_rows_px(self.project, anchors["places.plot_1"])
        second = chip_rows_px(self.project, anchors["places.plot_2"])
        self.assertGreaterEqual(second[0] - first[1], 3, f"{first} {second}")

    def test_the_check_fails_with_the_rows_of_e35f9aa(self):
        problems = levelness_problems(self.project, RON_OF_E35F9AA)
        self.assertTrue(any("places.plot_1" in p and "less than half" in p for p in problems), problems)
        self.assertTrue(any("places.plot_2" in p and "one court off" in p for p in problems), problems)

    def test_the_check_fails_when_the_plot_rows_fall_back_to_the_default_clearance(self):
        without_clearance = re.sub(r", clearance_m: Some\(0\.0\)", "", current_ron())
        anchors = plot_anchors_m(without_clearance)
        self.assertEqual(CITY_ROOT_M + COURT_GROUND_M + 10.0, anchors["places.plot_1"][1])
        chip = chip_rows_px(self.project, anchors["places.plot_2"])
        self.assertNotEqual(79, round(chip[0]), "the default lifts Plot 2 off the rows the header names")


if __name__ == "__main__":
    unittest.main()

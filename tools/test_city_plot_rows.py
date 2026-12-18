"""Each Plot name stands level with its own court at the Rock City opening view.

The two free courts in the north-west (56 x 40 m, east -337 to -281, south -290 to -250 and -248 to
-208, 1.6 m over the city root) are only about 21 px apart on screen at the 970 m opening view of
1280x720, while a name chip is 24 px high and needs 28 px between two anchors. A name that is one
court off reads as the other court's name, so each chip must cover at least half of its own court's
screen rows and fewer rows of the other court than of its own.

The model is the layout model of the place names (the camera of the opening: focus (0, 1600, 200),
970 m, pitch 60 degrees, yaw 0, vertical field of view 45 degrees; a chip stands above its anchor).
The anchors are read from data/home/city_names.ron, so a changed row is measured, not remembered.
The chip widths are those measured on the batch 5 pictures (verify 487517b7). The model is good to
about 2 px.
"""

import math
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parent.parent
CITY_ROOT_M = 1600.0
VIEW_PX = (1280, 720)
CHIP_HEIGHT_PX = 24
CHIP_WIDTH_PX = {"places.plot_1": 52, "places.plot_2": 56}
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


def plot_anchor_m(text):
    rows = (ROOT / "data/home/city_names.ron").read_text(encoding="utf-8")
    row = next(line for line in rows.splitlines() if f'text: "{text}"' in line)
    court = re.search(r"Court\(east: (-?[\d.]+), south: (-?[\d.]+), ground_m: (-?[\d.]+)\)", row)
    assert court, row
    clearance = re.search(r"clearance_m: Some\((-?[\d.]+)\)", row)
    east, south, ground = (float(v) for v in court.groups())
    return east, CITY_ROOT_M + ground + (float(clearance.group(1)) if clearance else 0.0), south


def chip_rows_px(project, text):
    """The chip stands above its anchor, as `project_anchors` places it."""
    _, anchor_y = project(*plot_anchor_m(text))
    return anchor_y - CHIP_HEIGHT_PX, anchor_y


def court_rows_px(project, text):
    east0, east1, south0, south1 = COURTS_M[text]
    ys = [project(e, CITY_ROOT_M + COURT_GROUND_M, s)[1] for e in (east0, east1) for s in (south0, south1)]
    return min(ys), max(ys)


def overlap_px(a, b):
    return max(0.0, min(a[1], b[1]) - max(a[0], b[0]))


def rows_overlap_of(chip_rows, project, text):
    return overlap_px(chip_rows, court_rows_px(project, text))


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
        other = {"places.plot_1": "places.plot_2", "places.plot_2": "places.plot_1"}
        for text in COURTS_M:
            chip = chip_rows_px(self.project, text)
            court = court_rows_px(self.project, text)
            own = rows_overlap_of(chip, self.project, text)
            foreign = rows_overlap_of(chip, self.project, other[text])
            self.assertGreaterEqual(
                own, (court[1] - court[0]) / 2,
                f"{text}: chip rows {chip[0]:.0f}-{chip[1]:.0f} cover {own:.1f} px of its court's "
                f"rows {court[0]:.0f}-{court[1]:.0f}, less than half",
            )
            self.assertLess(
                foreign, own,
                f"{text}: chip rows {chip[0]:.0f}-{chip[1]:.0f} cover {foreign:.1f} px of the other "
                f"court's rows, as many as its own ({own:.1f}): a player reads it one court off",
            )

    def test_the_two_plot_chips_do_not_touch_each_other(self):
        first = chip_rows_px(self.project, "places.plot_1")
        second = chip_rows_px(self.project, "places.plot_2")
        self.assertGreaterEqual(second[0] - first[1], 3, f"{first} {second}")

    def test_the_test_fails_with_the_rows_of_e35f9aa(self):
        # Plot 1 at south -270 and 28 m up, Plot 2 at south -228 (the rows of the round before).
        for text, south, clearance in (("places.plot_1", -270.0, 28.0), ("places.plot_2", -228.0, 0.0)):
            _, anchor_y = self.project(-366.0, CITY_ROOT_M + COURT_GROUND_M + clearance, south)
            chip = (anchor_y - CHIP_HEIGHT_PX, anchor_y)
            other = "places.plot_2" if text == "places.plot_1" else "places.plot_1"
            own = rows_overlap_of(chip, self.project, text)
            court = court_rows_px(self.project, text)
            level = own >= (court[1] - court[0]) / 2 and rows_overlap_of(chip, self.project, other) < own
            self.assertFalse(level, f"{text} was one court off with e35f9aa's rows")


if __name__ == "__main__":
    unittest.main()

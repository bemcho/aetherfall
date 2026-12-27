"""Each Plot name points at the middle of its own court, and the shared camera and chip model.

The two free courts in the north-west are 56 x 40 m each and stand side by side since R13: south
-261 to -221, east -337 to -281 and -279 to -223, 1.6 m over the city root. Since the label fan (design 2026-12-21-city-label-fan) a
name no longer stands level with its court: `data/home/city_names.ron` gives one point per name,
the court's middle for a Plot, and `label_fan.rs` moves the chip off the other names and the HUD
with a line back to that point. So the row must point at its own court, and the point must land
on that court in the picture, not on the other one.

The camera and chip model here is shared with test_city_label_distribution.py. This file's
fixture uses a nominal opening focus (0, 1600, 200) rather than the installed street height
(otherwise the same camera: 970 m, pitch 60 degrees, yaw 0, vertical field of view 45 degrees).
The chip size model was within 1 px of every chip in the picture of verify 0fe93fa7. It needs
Pillow (the chip widths are measured with the game's font). The pwq gate runs it through
tools/run_tool_tests.sh; by hand: python3 -B tools/test_city_plot_rows.py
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
COURT_GROUND_M = 1.6
COURTS_M = {  # east0, east1, south0, south1
    "places.plot_1": (-337.0, -281.0, -261.0, -221.0),
    "places.plot_2": (-279.0, -223.0, -261.0, -221.0),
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
    """`text` -> (east, up, south) of each Court row, as the game places it."""
    anchors = {}
    for row in ron_text.splitlines():
        text = re.search(r'text: "([^"]+)"', row)
        court = re.search(r"Court\(east: (-?[\d.]+), south: (-?[\d.]+), ground_m: (-?[\d.]+)\)", row)
        if not (text and court) or row.lstrip().startswith("//"):
            continue
        east, south, ground = (float(v) for v in court.groups())
        anchors[text.group(1)] = (east, CITY_ROOT_M + ground, south)
    return anchors


def current_ron():
    return (ROOT / "data/home/city_names.ron").read_text(encoding="utf-8")


def chip_width_px(text):
    words = (ROOT / "data/home/text.ron").read_text(encoding="utf-8")
    label = re.search(rf'"{re.escape(text)}": \(text: "([^"]*)"', words).group(1)
    font = ImageFont.truetype(str(ROOT / "assets/fonts/Inter-Medium.ttf"), CHIP_TEXT_PX)
    return font.getlength(label) + CHIP_SIDES_PX


def game_anchor_gap_px():
    widgets = (ROOT / "crates/aetherfall/src/widgets.rs").read_text(encoding="utf-8")
    return float(re.search(r"const ANCHOR_GAP_PX: f32 = ([\d.]+);", widgets).group(1))


def court_box_px(project, court_m):
    """The court's columns and rows in the picture: left, right, top, bottom."""
    east0, east1, south0, south1 = court_m
    corners = [project(e, CITY_ROOT_M + COURT_GROUND_M, s)[:2] for e in (east0, east1) for s in (south0, south1)]
    xs, ys = zip(*corners)
    return min(xs), max(xs), min(ys), max(ys)


class PlotNamesPointAtTheirCourts(unittest.TestCase):
    def setUp(self):
        self.project = opening_camera()

    def test_the_model_reproduces_the_measured_court_rows(self):
        # Reviewer's projection of review 2, of the courts as they stood until R12: rows 56-76 and 77-98.
        for court_m, (top, bottom) in (((-337.0, -281.0, -290.0, -250.0), (56, 76)),
                                       ((-337.0, -281.0, -248.0, -208.0), (77, 98))):
            _, _, *rows = court_box_px(self.project, court_m)
            self.assertAlmostEqual(rows[0], top, delta=1.5, msg=str(court_m))
            self.assertAlmostEqual(rows[1], bottom, delta=1.5, msg=str(court_m))

    def test_the_model_reproduces_the_chip_measured_in_the_failed_picture(self):
        # Verify 0fe93fa7: Plot 2's chip, border included, x 339-396, rows 77-102, standing on
        # the anchor (-366, 1601.6, -198) of the rows of 0627707.
        x, y = self.project(-366.0, CITY_ROOT_M + COURT_GROUND_M, -198.0)
        half = chip_width_px("places.plot_2") / 2
        box = (x - half, y - CHIP_HEIGHT_PX, x + half, y)
        for modelled, measured in zip(box, (339, 77, 396, 102)):
            self.assertAlmostEqual(modelled, measured, delta=1.0, msg=str(box))

    def test_each_plot_row_points_at_the_middle_of_its_own_court(self):
        anchors = plot_anchors_m(current_ron())
        self.assertEqual(set(anchors), set(COURTS_M))
        for text, (east0, east1, south0, south1) in COURTS_M.items():
            self.assertEqual(
                anchors[text],
                ((east0 + east1) / 2, CITY_ROOT_M + COURT_GROUND_M, (south0 + south1) / 2),
                text,
            )

    def test_each_plot_point_lands_on_its_own_court_and_not_on_the_other(self):
        anchors = plot_anchors_m(current_ron())
        for text, anchor in anchors.items():
            x, y = self.project(*anchor)[:2]
            under = set()
            for court, court_m in COURTS_M.items():
                left, right, top, bottom = court_box_px(self.project, court_m)
                if left <= x <= right and top <= y <= bottom:
                    under.add(court)
            self.assertEqual(under, {text}, (x, y))

    def test_the_rows_carry_no_clearance_or_face_offsets(self):
        rows = "\n".join(
            line for line in current_ron().splitlines() if not line.lstrip().startswith("//")
        )
        for offset in ("clearance_m", "SouthFace(", "NorthWest(", "Top("):
            self.assertNotIn(offset, rows)


if __name__ == "__main__":
    unittest.main()

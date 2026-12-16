import unittest

from PIL import Image, ImageDraw

from check_battle_marker_ink import check_image


FIELD = (143, 143, 132)
CHIP = (35, 44, 55)
FIRST = (290, 230)


def scene(first_ink=(232, 225, 209)):
    image = Image.new("RGB", (1280, 720), FIELD)
    draw = ImageDraw.Draw(image)
    for i, (x, y) in enumerate([FIRST, (387, 180), (311, 275), (402, 295),
                                 (690, 180), (640, 275)]):
        draw.rectangle((x - 5, y - 2, x + 56, y + 14), fill=CHIP)
        color = (95, 179, 106) if i < 4 else (210, 86, 75)
        for offset in (0, 8, 16, 25, 33):
            draw.rectangle((x + offset, y, x + offset + 6, y + 4), fill=color)
        # A made-up stroke pattern keeps the fixture independent of fonts.
        ink = first_ink if i == 0 else (232, 225, 209)
        draw.rectangle((x + 46, y + 1, x + 47, y + 9), fill=ink)
        draw.rectangle((x + 48, y + 4, x + 51, y + 5), fill=ink)
    return image


class MarkerInkTests(unittest.TestCase):
    def test_six_intact_badges(self):
        self.assertEqual(check_image(scene()), [])

    def test_absent_badge(self):
        image = scene()
        image.paste(FIELD, (285, 228, 347, 245))
        self.assertEqual(check_image(image), ["expected 4 full green bars, found 3"])

    def test_missing_pip(self):
        image = scene()
        image.paste(CHIP, (306, 230, 313, 235))
        self.assertEqual(check_image(image), ["expected 4 full green bars, found 3"])

    def test_low_contrast_strokes(self):
        errors = check_image(scene(first_ink=(78, 87, 98)))
        self.assertEqual(len(errors), 1)
        self.assertIn("green bar at (290, 230)", errors[0])

    def test_blank_and_obscured_slot(self):
        for label, color, box in (
            ("blank", CHIP, (333, 230, 344, 242)),
            ("partly covered", CHIP, (333, 235, 344, 242)),
            ("bright overlay", (225, 225, 225), (335, 231, 342, 240)),
        ):
            with self.subTest(label=label):
                image = scene()
                image.paste(color, box)
                errors = check_image(image)
                self.assertEqual(len(errors), 1)
                self.assertIn("green bar at (290, 230)", errors[0])

    def test_wrong_resolution(self):
        self.assertEqual(check_image(Image.new("RGB", (640, 360))),
                         ["expected 1280x720, got 640x360"])


if __name__ == "__main__":
    unittest.main()

"""Offline regressions for the Vigil screenshot proof."""

import unittest

from check_vigil_ring import check_rings


BACKGROUND = (136, 143, 169)
MINT = (138, 245, 194)
CROP = 96

# These are the nine in-ring samples shared by the two retained deck frames.
# The failed run (f4b521f) had pale label ink over four of them before selection.
DECK = {
    (-2, -3): (141, 188, 164),
    (-1, -3): (127, 180, 160),
    (0, -3): (130, 169, 163),
    (1, -3): (124, 190, 157),
    (2, -3): (131, 169, 163),
    (-4, -2): (129, 168, 162),
    (2, -2): (127, 180, 160),
    (-4, -1): (125, 179, 158),
    (3, -1): (128, 180, 160),
}
LABEL = {
    (1, -3): (214, 212, 207),
    (2, -3): (199, 198, 198),
    (2, -2): (198, 197, 199),
    (-4, -1): (211, 209, 204),
}


def frame(pixels):
    rgb = bytearray(BACKGROUND * (CROP * CROP))
    for (x, y), color in pixels.items():
        i = 3 * ((y + CROP // 2) * CROP + x + CROP // 2)
        rgb[i:i + 3] = bytes(color)
    return rgb


def annulus(radius_x, radius_y):
    return {
        (x, y): MINT
        for y in range(-radius_y, radius_y)
        for x in range(-radius_x, radius_x)
        if 0.45 <= ((x + 0.5) / radius_x) ** 2 + ((y + 0.5) / radius_y) ** 2 <= 1
    }


class VigilRingTests(unittest.TestCase):
    def check_far(self, before=None, deck=None, compact=None):
        before = {} if before is None else before
        deck = DECK if deck is None else deck
        compact = annulus(8, 8) if compact is None else compact
        return check_rings(frame(before), frame(deck), frame(deck | compact), 720, 400, 1, 1500)

    def test_pale_label_in_unselected_frame_does_not_hide_deck_samples(self):
        for before, recovered in (({}, 0), (LABEL, 4)):
            with self.subTest(recovered=recovered):
                result = self.check_far(before=before)
                self.assertIn("deck ring 8 px", result)
                self.assertIn(f"9 mint samples, {recovered} recovered", result)
                self.assertIn("compact marker 16 px", result)

    def test_wrong_colour_or_obscured_deck_still_fails_coverage(self):
        for ink in ((178, 181, 178), (115, 180, 119)):
            with self.subTest(ink=ink), self.assertRaisesRegex(ValueError, "deck ring must"):
                self.check_far(before=LABEL, deck=DECK | dict.fromkeys(LABEL, ink))

    def test_missing_deck_still_fails(self):
        with self.assertRaisesRegex(ValueError, "deck ring must"):
            self.check_far(before=LABEL, deck={})

    def test_seven_samples_cannot_pass_even_with_right_span(self):
        scant = {pixel: rgb for pixel, rgb in DECK.items() if pixel not in ((1, -3), (2, -3))}
        with self.assertRaisesRegex(ValueError, "deck ring must"):
            self.check_far(before=LABEL, deck=scant)

    def test_green_gain_outside_annulus_cannot_replace_the_deck_ring(self):
        unrelated = dict.fromkeys([(x, 18) for x in range(-4, 4)], MINT)
        with self.assertRaisesRegex(ValueError, "deck ring must"):
            self.check_far(deck=unrelated)

    def test_green_gain_in_annulus_hole_cannot_supply_coverage(self):
        scant = {pixel: rgb for pixel, rgb in DECK.items() if pixel not in ((1, -3), (2, -3))}
        unrelated = dict.fromkeys([(-1, -1), (0, -1)], MINT)
        with self.assertRaisesRegex(ValueError, "deck ring must"):
            self.check_far(deck=scant | unrelated)

    def test_green_gain_outside_annulus_cannot_supply_width(self):
        narrow = {pixel: rgb for pixel, rgb in annulus(4, 3).items() if -2 <= pixel[0] <= 1}
        unrelated = {(-4, 18): MINT, (3, 18): MINT}
        with self.assertRaisesRegex(ValueError, "deck ring 4 px .*deck ring must"):
            self.check_far(deck=narrow | unrelated)

    def test_visible_deck_passes_without_counting_unrelated_mint(self):
        unrelated = {(-1, -1): MINT, (0, 18): MINT}
        result = self.check_far(before=LABEL, deck=DECK | unrelated)
        self.assertIn("deck ring 8 px", result)
        self.assertIn("9 mint samples, 4 recovered", result)

    def test_pale_to_mint_changes_outside_annulus_do_not_supply_coverage(self):
        scant = {pixel: rgb for pixel, rgb in DECK.items() if pixel not in ((1, -3), (2, -3))}
        for pixels in ([(-1, -1), (0, -1)], [(x, 18) for x in range(-4, 4)]):
            before = dict.fromkeys(pixels, (216, 214, 210))
            unrelated = dict.fromkeys(pixels, DECK[(1, -3)])
            with self.subTest(pixels=pixels), self.assertRaisesRegex(ValueError, "deck ring must"):
                self.check_far(before=before, deck=scant | unrelated)

    def test_pale_label_samples_cannot_establish_deck_width(self):
        edges = {pixel: (216, 214, 210) for pixel in DECK if pixel[0] in (-4, 3)}
        with self.assertRaisesRegex(ValueError, "deck ring 5 px .*deck ring must"):
            self.check_far(before=edges)

    def test_incorrect_deck_width_still_fails_with_enough_samples(self):
        for deck in (annulus(2, 2), DECK | {(-7, -1): MINT, (6, -1): MINT}):
            with self.subTest(samples=len(deck)), self.assertRaisesRegex(ValueError, "deck ring must"):
                self.check_far(deck=deck)

    def test_missing_or_incorrect_compact_marker_fails(self):
        scant = dict.fromkeys([(-8, 0), (7, 0), (-1, 7), (0, 7), (1, 7), (-1, -8), (0, -8)], MINT)
        for compact in ({}, scant, annulus(4, 4), annulus(12, 12)):
            with (
                self.subTest(samples=len(compact)),
                self.assertRaisesRegex(ValueError, "compact marker must"),
            ):
                self.check_far(compact=compact)

    def test_compact_marker_must_remain_hidden_when_deck_ring_is_readable(self):
        deck = annulus(10, 9)
        result = check_rings(frame({}), frame(deck), frame(deck), 720, 400, 1, 300)
        self.assertIn("expected hidden", result)
        with self.assertRaisesRegex(ValueError, "compact marker should be hidden"):
            combined = frame(deck | annulus(8, 8))
            check_rings(frame({}), frame(deck), combined, 720, 400, 1, 300)


if __name__ == "__main__":
    unittest.main()

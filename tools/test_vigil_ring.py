"""Offline regressions for the Vigil screenshot proof."""

import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest

from check_vigil_ring import blank_world, check_deck, check_rings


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
# Mirror the retained upper arc for positive cases requiring a complete ring.
FULL_DECK = DECK | {(x, -1 - y): rgb for (x, y), rgb in DECK.items()}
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


def annulus(radius_x, radius_y, inner_fraction=0.45):
    return {
        (x, y): MINT
        for y in range(-radius_y, radius_y)
        for x in range(-radius_x, radius_x)
        if inner_fraction <= ((x + 0.5) / radius_x) ** 2 + ((y + 0.5) / radius_y) ** 2 <= 1
    }


class VigilReadinessTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.tag = "vigil-200-1280x720-1x"
        self.out = self.root / "target/playtest" / f"walk-{self.tag}"
        (self.root / "tools").symlink_to(Path(__file__).resolve().parent)
        # Clear corner, tide clock, island labels and a central squad overlay.
        hud = ["convert", "-size", "1280x720", "xc:#0d0d12", "-fill", "#eeeeee",
               "-draw", "rectangle 450,10 830,40 rectangle 270,360 370,370 rectangle 610,399 670,410"]
        world = hud + ["-fill", "#426b99", "-draw", "rectangle 200,290 1080,670",
                       "-fill", "#888fa9", "-draw", "rectangle 590,315 690,405"]
        ring = world + ["-fill", "none", "-stroke", "#8af5c2", "-strokewidth", "2",
                        "-draw", "ellipse 640,360 13,11 0,360"]
        for name, args in (("blank", hud), ("world", world), ("ring", ring)):
            subprocess.run([*args, self.root / f"{name}.png"], check=True)

    def walk(self, *captures):
        # Feed one image per requested checkpoint. Stop after the first case.
        walker = self.root / "integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text("""#!/bin/sh
set -eu
tag=$2
[ "$tag" = vigil-200-1280x720-1x ] || exit 42
out="$PWQ_TREE/target/playtest/walk-$tag"
while [ "$1" != -i ]; do shift; done
echo "$2" >> "$PWQ_TREE/steps"
echo "Guessed window scale factor: 1" > "$out/game.log"
rm -f "$out"/*.png
for step in $2; do
  case "$step" in
    shot:*)
      name=$(head -1 "$PWQ_TREE/captures")
      sed -i '1d' "$PWQ_TREE/captures"
      cp "$PWQ_TREE/$name.png" "$out/$tag-${step#shot:}.png" ;;
  esac
done
""")
        walker.chmod(0o755)
        (self.root / "captures").write_text("\n".join(captures) + "\n")
        result = subprocess.run(
            ["sh", self.root / "tools/walk_vigil.sh"],
            env=dict(os.environ, PWQ_TREE=str(self.root), DF_FACTORY=str(self.root)),
            text=True, capture_output=True,
        )
        self.steps = (self.root / "steps").read_text().splitlines()
        return result

    def test_hud_only_and_populated_world_without_ring(self):
        self.assertTrue(blank_world(self.root / "blank.png", 1280, 720))
        self.assertFalse(blank_world(self.root / "world.png", 1280, 720))

    def test_persistent_blank_stops_after_one_retry(self):
        result = self.walk("world", "blank", "blank")
        self.assertEqual(result.returncode, 1)
        self.assertIn("persistent blank world in deck", result.stderr)
        self.assertEqual(len(self.steps), 2)
        self.assertNotIn("shot:unselected", self.steps[1])

    def test_populated_missing_ring_never_relaunches(self):
        result = self.walk("world", "world", "world", "ring")
        self.assertEqual(result.returncode, 1)
        self.assertIn("deck ring 0 px", result.stderr)
        self.assertEqual(len(self.steps), 2)

    def test_populated_missing_ring_is_final_even_with_blank_baseline(self):
        result = self.walk("world", "world", "blank", "world", "world")
        self.assertEqual(result.returncode, 1)
        self.assertIn("deck ring 0 px", result.stderr)
        self.assertEqual(len(self.steps), 3)
        self.assertIn("shot:unselected", self.steps[2])
        self.assertNotIn("shot:selected", self.steps[2])

    def test_both_launches_recover_and_preserve_initial_evidence(self):
        result = self.walk("world", "blank", "ring", "blank", "blank", "world", "ring")
        self.assertEqual(result.returncode, 42, result.stderr)
        self.assertIn("expected hidden", result.stdout)
        self.assertEqual(len(self.steps), 4)
        for layer in ("deck", "selected"):
            name = f"{self.tag}-{layer}.png"
            self.assertEqual((self.out / f"initial-{layer}" / name).read_bytes(),
                             (self.root / "blank.png").read_bytes())
            self.assertEqual((self.out / name).read_bytes(), (self.root / "ring.png").read_bytes())


class VigilRingTests(unittest.TestCase):
    def check_old_deck(self, before=None, deck=None):
        # Preserve the original capped 720x400 projection and its sample limits.
        return check_deck(frame(before or {}), frame(FULL_DECK if deck is None else deck), 7.725)

    def check_far(self, compact, scale=1, zoom=1500):
        return check_rings(frame({}), frame({}), frame(compact), 720, 400, scale, zoom)

    def test_pale_label_in_unselected_frame_does_not_hide_deck_samples(self):
        for before, recovered in (({}, 0), (LABEL, 4)):
            with self.subTest(recovered=recovered):
                result = self.check_old_deck(before=before)
                self.assertIn("deck ring 8 px", result)
                self.assertIn(f"18 mint samples, {recovered} recovered", result)

    def test_wrong_colour_or_obscured_deck_still_fails_coverage(self):
        for ink in ((178, 181, 178), (115, 180, 119)):
            with self.subTest(ink=ink), self.assertRaisesRegex(ValueError, "deck ring must"):
                self.check_old_deck(before=LABEL, deck=DECK | dict.fromkeys(LABEL, ink))

    def test_missing_deck_still_fails(self):
        with self.assertRaisesRegex(ValueError, "deck ring must"):
            self.check_old_deck(before=LABEL, deck={})

    def test_seven_samples_cannot_pass_even_with_right_span(self):
        scant = {pixel: rgb for pixel, rgb in DECK.items() if pixel not in ((1, -3), (2, -3))}
        with self.assertRaisesRegex(ValueError, "deck ring must"):
            self.check_old_deck(before=LABEL, deck=scant)

    def test_green_gain_outside_annulus_cannot_replace_the_deck_ring(self):
        unrelated = dict.fromkeys([(x, 18) for x in range(-4, 4)], MINT)
        with self.assertRaisesRegex(ValueError, "deck ring must"):
            self.check_old_deck(deck=unrelated)

    def test_green_gain_in_annulus_hole_cannot_supply_coverage(self):
        scant = {pixel: rgb for pixel, rgb in DECK.items() if pixel not in ((1, -3), (2, -3))}
        unrelated = dict.fromkeys([(-1, -1), (0, -1)], MINT)
        with self.assertRaisesRegex(ValueError, "deck ring must"):
            self.check_old_deck(deck=scant | unrelated)

    def test_green_gain_outside_annulus_cannot_supply_width(self):
        narrow = {pixel: rgb for pixel, rgb in annulus(4, 3).items() if -2 <= pixel[0] <= 1}
        unrelated = {(-4, 18): MINT, (3, 18): MINT}
        with self.assertRaisesRegex(ValueError, "deck ring 4 px .*deck ring must"):
            self.check_old_deck(deck=narrow | unrelated)

    def test_visible_deck_passes_without_counting_unrelated_mint(self):
        unrelated = {(-1, -1): MINT, (0, 18): MINT}
        result = self.check_old_deck(before=LABEL, deck=FULL_DECK | unrelated)
        self.assertIn("deck ring 8 px", result)
        self.assertIn("18 mint samples, 4 recovered", result)

    def test_pale_to_mint_changes_outside_annulus_do_not_supply_coverage(self):
        scant = {pixel: rgb for pixel, rgb in DECK.items() if pixel not in ((1, -3), (2, -3))}
        for pixels in ([(-1, -1), (0, -1)], [(x, 18) for x in range(-4, 4)]):
            before = dict.fromkeys(pixels, (216, 214, 210))
            unrelated = dict.fromkeys(pixels, DECK[(1, -3)])
            with self.subTest(pixels=pixels), self.assertRaisesRegex(ValueError, "deck ring must"):
                self.check_old_deck(before=before, deck=scant | unrelated)

    def test_pale_label_samples_cannot_establish_deck_width(self):
        edges = {pixel: (216, 214, 210) for pixel in DECK if pixel[0] in (-4, 3)}
        with self.assertRaisesRegex(ValueError, "deck ring 5 px .*deck ring must"):
            self.check_old_deck(before=edges, deck=DECK)

    def test_incorrect_deck_width_still_fails_with_enough_samples(self):
        for deck in (annulus(2, 2), DECK | {(-7, -1): MINT, (6, -1): MINT}):
            with self.subTest(samples=len(deck)), self.assertRaisesRegex(ValueError, "deck ring must"):
                self.check_old_deck(deck=deck)

    def test_missing_compact_marker_fails(self):
        with self.assertRaisesRegex(ValueError, "compact marker 0 px .*independent display size"):
            self.check_far(compact={})

    def test_incorrect_compact_width_or_coverage_fails(self):
        scant = dict.fromkeys([(-8, 0), (7, 0), (-1, 7), (0, 7), (1, 7), (-1, -8), (0, -8)], MINT)
        for compact in (scant, annulus(4, 4), annulus(12, 12)):
            with (
                self.subTest(samples=len(compact)),
                self.assertRaisesRegex(ValueError, "compact marker must"),
            ):
                self.check_far(compact=compact)

    def test_compact_annulus_meets_physical_floors_at_both_scales(self):
        for scale, radius_x, radius_y in ((1, 8, 7), (2, 16, 16)):
            with self.subTest(scale=scale):
                compact = annulus(radius_x, radius_y, inner_fraction=((radius_x - 2) / radius_x) ** 2)
                result = self.check_far(compact=compact, scale=scale)
                self.assertIn(f"short diameter {2 * radius_y} px, minimum axial stroke 2 px", result)

    def test_flattened_double_scale_marker_meets_floors_but_fails_scaled_size(self):
        with self.assertRaisesRegex(ValueError, "short diameter 14 px, .*scaled short diameter"):
            self.check_far(annulus(16, 7), scale=2)

    def test_thin_compact_stroke_fails_even_with_right_diameter(self):
        for scale, radius in ((1, 8), (2, 16)):
            compact = annulus(radius, radius, inner_fraction=((radius - 2) / radius) ** 2)
            del compact[(radius - 2, 0)]
            with (
                self.subTest(scale=scale),
                self.assertRaisesRegex(ValueError, "minimum axial stroke 1 px .*2 physical px stroke floor"),
            ):
                self.check_far(compact=compact, scale=scale)

    def test_short_compact_diameter_fails_even_with_enough_stroke(self):
        compact = annulus(8, 6, inner_fraction=0.25)
        with self.assertRaisesRegex(
            ValueError, "short diameter 12 px, minimum axial stroke 3 px .*14 physical px short diameter floor"
        ):
            self.check_far(compact=compact)

    def test_filled_compact_marker_fails_even_with_right_diameter(self):
        with self.assertRaisesRegex(ValueError, "compact marker 16 px .*enclose a clear centre"):
            self.check_far(compact=annulus(8, 8, inner_fraction=0))

    def test_occluded_arc_fails_even_with_readable_centre_scanlines(self):
        compact = annulus(8, 8)
        for x, y in compact:
            if x >= 2 and y <= -3:
                compact[(x, y)] = (214, 212, 207)
        with self.assertRaisesRegex(ValueError, "minimum axial stroke 3 px .*enclose a clear centre"):
            self.check_far(compact=compact)

    def test_figures_require_only_a_complete_selected_overlay(self):
        ring = {(x, y - 1): MINT for x, y in annulus(8, 8)}
        half = {pt: MINT for pt in ring if pt[1] >= 0}
        for zoom in (300, 1500):
            with self.subTest(zoom=zoom):
                self.assertIn("compact marker 16 px", self.check_far(ring, zoom=zoom))
                for bad in ({}, half):
                    with self.assertRaisesRegex(ValueError, "compact marker must"):
                        self.check_far(bad, zoom=zoom)
                with self.assertRaisesRegex(ValueError, "unselected"):
                    check_rings(frame(ring), frame({}), frame(ring), 720, 400, 1, zoom)
                other = {(x + 24, y): MINT for x, y in ring}
                with self.assertRaisesRegex(ValueError, "centre on the selected squad"):
                    self.check_far(other, zoom=zoom)
                with self.assertRaisesRegex(ValueError, "ground ring must be absent"):
                    check_rings(frame({}), frame(DECK), frame(DECK | ring), 720, 400, 1, zoom)

    def test_only_the_capsule_can_hide_the_top_arc(self):
        deck = annulus(14, 12)
        for side in (-1, 1):
            partial = {pt: MINT for pt in deck if abs(pt[0] + 0.5) > 5 or side * (pt[1] + 0.5) < 0}
            if side == -1:
                check_rings(frame({}), frame(partial), frame(partial), 1280, 720, 1, 200)
            else:
                with self.assertRaisesRegex(ValueError, "visible sectors"):
                    check_rings(frame({}), frame(partial), frame(partial), 1280, 720, 1, 200)

    def test_capsule_views_keep_the_projected_ground_limits(self):
        for width, height, scale, zoom, radius, minor, offset in (
            (1280, 720, 1, 200, 14, 12, 0),
            (720, 400, 1, 110, 14, 12, 1),
            (720, 400, 2, 55, 29, 21, 5),
        ):
            with self.subTest(zoom=zoom):
                view = width, height, scale, zoom
                deck = {(x, y + offset): MINT for x, y in annulus(radius, minor)}
                result = check_rings(frame({}), frame(deck), frame(deck), *view)
                self.assertIn("expected hidden", result)
                with self.assertRaisesRegex(ValueError, "deck ring must"):
                    check_rings(frame({}), frame(deck), frame({}), *view)
                for upper in (True, False):
                    half = {pt: MINT for pt in deck if (pt[1] < offset) == upper}
                    with self.assertRaisesRegex(ValueError, "visible sectors"):
                        check_rings(frame({}), frame(half), frame(half), *view)
                for bad in ({}, annulus(radius - 2, minor), annulus(radius + 2, minor)):
                    with self.assertRaisesRegex(ValueError, "deck ring must"):
                        check_rings(frame({}), frame(bad), frame(bad), *view)
                with self.assertRaisesRegex(ValueError, "compact marker should be hidden"):
                    combined = frame(deck | annulus(8, 8))
                    check_rings(frame({}), frame(deck), combined, *view)


if __name__ == "__main__":
    unittest.main()

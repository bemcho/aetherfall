"""Offline regressions for the Vigil screenshot proof."""

from math import atan2, hypot, sqrt, tau
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest

from check_vigil_ring import blank_world, check_deck, check_rings, label_box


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


# Exact 10x7 RGB crops at (340, 199) in the 110 m, 720x400 1x captures.
# Include the complete final glyph so its rendered box can be found independently.
ARC_BEFORE = """
dad7ce 777a8b dad7d0 cdcbc8 8a90a9 8b92aa 8c92ab 8b91ab 8c93ac 8d93ab
767883 7d8295 dedbd3 c6c5c4 8b90aa 8a90a9 8b91a9 8b91aa 8d93ad 8c91aa
666b7f 8c8f9f e5e1d7 b8b9be 8b91a9 8c92ab 8c92ac 8d93ab 8c92aa 8b92ab
848899 c4c3c3 e1ddd5 979bae 8a90a8 8c92aa 8c92aa 8c92ab 8c91aa 8a90a9
dddad3 d3d1cd aaadb7 8c91a9 8b91aa 8b91aa 8c92aa 8c91aa 8c91ab 8b91a9
8b90a9 8c92aa 8b92ab 8c92ab 8d93ad 8c93ac 8d94ad 8d93ac 8b92ab 8c91aa
8e94ae 8f95ae 8d94ad 8c93ab 8e94ae 8d94ac 8d94ad 8d94ad 8c93ac 8d93ac
"""
ARC_SELECTED = """
717177 cdcbc5 c8c6c5 d2d0cc c1c0c3 b7c5bd d7ddcf c4d5c3 7cbe9d 85aba4
787a83 cecbc7 b2b3b9 b2b3ba cccac9 acbfb7 b6d0bb cfdaca 7cbf9d 85a9a4
7d808a cfcdc9 b4b5bb a9acb7 d0cecc b2bbbb a8cbb3 ccd9c8 7cbf9d 80b4a1
878a97 d0cecb b5b6bc a9abb7 d0cecc b2bbbb a8cbb3 cdd9c8 7cbe9d 80b5a0
9093a3 d2cfcc b6b7bd aaacb7 d0cecc b3b4bd a8cbb3 cdd9c8 7dbe9d 7cbf9d
9699a9 d2d0cd b7b8bf abadb9 d1cfcd b4b5be aac5b5 cdd9c8 7cbf9d 7dbe9d
989cad d3d1ce b7b9c0 abadb9 d1cfcd b4b6be aeb9ba cdd9c8 7cbf9d 7cbe9d
"""


def arc_pixels(crop):
    return {(i % 10 - 20, i // 10 - 1): bytes.fromhex(rgb) for i, rgb in enumerate(crop.split())}


def annulus(radius_x, radius_y, inner_fraction=0.45):
    return {
        (x, y): MINT
        for y in range(-radius_y, radius_y)
        for x in range(-radius_x, radius_x)
        if inner_fraction <= ((x + 0.5) / radius_x) ** 2 + ((y + 0.5) / radius_y) ** 2 <= 1
    }


def projected_stroke(radius):
    # Synthetic 60-degree deck projection, indexed by direction and radius.
    stroke = {}
    for y in range(-32, 32):
        for x in range(-32, 32):
            dx, dy = x + 0.5, (y + 0.5) * 2 / sqrt(3)
            distance = hypot(dx, dy)
            if radius * 2.4 / 3.3 <= distance <= radius:
                sector = int(atan2(dy, dx) % tau * 16 / tau)
                stroke[x, y] = sector, distance
    return stroke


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
        # At 200 m the projected radii are 10.4 and 14.3 px along the major axis.
        ring = world + ["-fill", "none", "-stroke", "#8af5c2", "-strokewidth", "3.9",
                        "-draw", "ellipse 639.5,359.5 12.4,10.7 0,360"]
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

    def check_label_arc(self, patch):
        ring = {(x, y + 1): MINT for x, y in annulus(14, 12)}
        shot = frame(ring | patch)
        return check_rings(frame(arc_pixels(ARC_BEFORE)), shot, shot, 720, 400, 1, 110)

    def test_shifted_label_is_excluded_without_adding_mint(self):
        result = self.check_label_arc(arc_pixels(ARC_SELECTED))
        self.assertIn("0 recovered", result)

    def test_rendered_label_box_tracks_movement_and_scale(self):
        for scale in (1, 2):
            for dx, dy in ((0, 0), (-1, 2), (2, -1)):
                patch = {((x + dx) * scale + u, (y + dy) * scale + v): rgb
                         for (x, y), rgb in arc_pixels(ARC_SELECTED).items()
                         for u in range(scale) for v in range(scale)}
                expected = {(48 + x, 48 + y)
                            for x in range((-19 + dx) * scale, (-12 + dx) * scale)
                            for y in range((-1 + dy) * scale, (6 + dy) * scale)}
                self.assertEqual(label_box(frame(patch), scale), expected)

    def test_label_stems_survive_fractional_pixel_blending(self):
        source = arc_pixels(ARC_SELECTED)
        for shift in (0.25, 0.5, 0.75):
            patch = {}
            for (x, y), rgb in source.items():
                neighbour = source.get((x - 1, y), BACKGROUND)
                patch[x, y] = tuple(round(a * (1 - shift) + b * shift)
                                    for a, b in zip(rgb, neighbour))
            with self.subTest(shift=shift):
                box = label_box(frame(patch), 1)
                self.assertIn((48 - 13, 48 + 2), box)
                self.assertNotIn((48 - 11, 48 + 2), box)

    def test_label_cannot_replace_a_gap_in_the_visible_stroke(self):
        patch = arc_pixels(ARC_SELECTED)
        for y in range(4):
            patch[-12, y] = arc_pixels(ARC_BEFORE)[-12, y]
        with self.assertRaisesRegex(ValueError, r"visible sectors, missing \[7\]"):
            self.check_label_arc(patch)

    def test_blended_colour_without_neighbouring_text_is_not_masked(self):
        patch = arc_pixels(ARC_SELECTED)
        for y in range(5):
            patch[-13, y] = arc_pixels(ARC_BEFORE)[-13, y]
        with self.assertRaisesRegex(ValueError, r"visible sectors, missing \[7\]"):
            self.check_label_arc(patch)

    def test_gap_in_retained_arc_fails_sector_seven(self):
        patch = arc_pixels(ARC_SELECTED)
        for point, rgb in arc_pixels(ARC_BEFORE).items():
            if point[0] in (-14, -13):
                patch[point] = rgb
        with self.assertRaisesRegex(ValueError, r"visible sectors, missing \[7\]"):
            self.check_label_arc(patch)

    def test_wrong_colour_and_neutral_shadow_cannot_complete_label_arc(self):
        for ink in ((168, 203, 169), (168, 230, 179), (150, 185, 161), (80, 80, 80)):
            with self.subTest(ink=ink), self.assertRaisesRegex(
                ValueError, r"0 recovered.*visible sectors, missing \[7\]"
            ):
                patch = arc_pixels(ARC_SELECTED)
                for y in range(4):
                    patch[-12, y] = ink
                self.check_label_arc(patch)

    def test_blended_mint_cannot_establish_deck_width(self):
        edges = {point: (168, 203, 179) for point in FULL_DECK if point[0] in (-4, 3)}
        with self.assertRaisesRegex(ValueError, "deck ring 5 px .*0 recovered.*deck ring width must"):
            self.check_old_deck(deck=FULL_DECK | edges)

    def test_pale_label_in_unselected_frame_does_not_hide_deck_samples(self):
        for before, recovered in (({}, 0), (LABEL, 4)):
            with self.subTest(recovered=recovered):
                result = self.check_old_deck(before=before)
                self.assertIn("deck ring 8 px", result)
                self.assertIn(f"18 mint samples, {recovered} recovered", result)

    def test_wrong_colour_or_obscured_deck_still_fails_coverage(self):
        for ink in ((178, 181, 178), (115, 180, 119)):
            with self.subTest(ink=ink), self.assertRaisesRegex(
                ValueError, "0 mint samples, 0 recovered.*at least 8 mint samples"
            ):
                self.check_old_deck(before=LABEL, deck=dict.fromkeys(FULL_DECK, ink))

    def test_wrong_colour_over_pale_labels_cannot_recover_missing_sectors(self):
        for ink in ((178, 181, 178), (115, 180, 119)):
            with self.subTest(ink=ink), self.assertRaisesRegex(
                ValueError, "14 mint samples, 0 recovered.*visible sectors"
            ):
                self.check_old_deck(before=LABEL, deck=FULL_DECK | dict.fromkeys(LABEL, ink))

    def test_missing_deck_still_fails(self):
        with self.assertRaisesRegex(ValueError, "0 mint samples.*at least 8 mint samples"):
            self.check_old_deck(before=LABEL, deck={})

    def test_seven_samples_cannot_pass_even_with_right_span(self):
        scant = {pixel: rgb for pixel, rgb in DECK.items() if pixel not in ((1, -3), (2, -3))}
        with self.assertRaisesRegex(ValueError, "7 mint samples.*at least 8 mint samples"):
            self.check_old_deck(before=LABEL, deck=scant)

    def test_green_gain_outside_annulus_cannot_replace_the_deck_ring(self):
        unrelated = dict.fromkeys([(x, 18) for x in range(-4, 4)], MINT)
        with self.assertRaisesRegex(ValueError, "0 mint samples.*at least 8 mint samples"):
            self.check_old_deck(deck=unrelated)

    def test_green_gain_in_annulus_hole_cannot_supply_coverage(self):
        scant = {pixel: rgb for pixel, rgb in DECK.items() if pixel not in ((1, -3), (2, -3))}
        unrelated = dict.fromkeys([(-1, -1), (0, -1)], MINT)
        with self.assertRaisesRegex(ValueError, "7 mint samples.*at least 8 mint samples"):
            self.check_old_deck(deck=scant | unrelated)

    def test_green_gain_outside_annulus_cannot_supply_width(self):
        narrow = {pixel: rgb for pixel, rgb in annulus(4, 3).items() if -2 <= pixel[0] <= 1}
        unrelated = {(-4, 18): MINT, (3, 18): MINT}
        with self.assertRaisesRegex(ValueError, "deck ring 4 px .*deck ring width must"):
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
            with self.subTest(pixels=pixels), self.assertRaisesRegex(
                ValueError, "7 mint samples, 0 recovered.*at least 8 mint samples"
            ):
                self.check_old_deck(before=before, deck=scant | unrelated)

    def test_pale_label_samples_cannot_establish_deck_width(self):
        edges = {pixel: (216, 214, 210) for pixel in FULL_DECK if pixel[0] in (-4, 3)}
        with self.assertRaisesRegex(ValueError, "deck ring 5 px .*deck ring width must"):
            self.check_old_deck(before=edges, deck=FULL_DECK)

    def test_incorrect_deck_width_still_fails_with_enough_samples(self):
        with self.assertRaisesRegex(ValueError, "0 mint samples.*at least 8 mint samples"):
            self.check_old_deck(deck=annulus(2, 2))
        with self.assertRaisesRegex(ValueError, "full green-gain span 14 px.*exceeds projected width"):
            self.check_old_deck(deck=FULL_DECK | {(-7, -1): MINT, (6, -1): MINT})

    def test_fragmented_and_isolated_samples_fail_at_both_scales(self):
        for scale in (1, 2):
            radius = 14.35 * scale
            stroke = projected_stroke(radius)
            for fraction in (0, 0.25):
                sparse = {}
                for sector in range(16):
                    points = [pt for pt in stroke if stroke[pt][0] == sector]
                    points.sort(key=lambda pt: abs(pt[0] + 0.5), reverse=True)
                    sparse.update(dict.fromkeys(points[:max(1, round(len(points) * fraction))], MINT))
                with self.subTest(scale=scale, fraction=fraction), self.assertRaisesRegex(
                    ValueError, "visible sectors, missing .*0, 1, 2"
                ):
                    check_deck(frame({}), frame(sparse), 2 * radius, pixels_per_m=4.35 * scale)

    def test_thin_arc_fails_on_thick_ring_even_with_full_width(self):
        stroke = projected_stroke(28.7)
        thin = {pt: MINT for pt, (sector, r) in stroke.items() if sector != 2 or r > 27}
        with self.assertRaisesRegex(ValueError, r"visible sectors, missing \[2\]"):
            check_deck(frame({}), frame(thin), 57.4)

    def test_antialiased_edges_can_fade_at_both_scales(self):
        for radius in (14.35, 28.7):
            deck = {pt: MINT if radius * 2.4 / 3.3 + 0.5 < r < radius - 0.5 else (137, 154, 172)
                    for pt, (_, r) in projected_stroke(radius).items()}
            with self.subTest(radius=radius):
                check_deck(frame({}), frame(deck), 2 * radius)

    def test_capsule_only_excuses_covered_parts_of_inner_and_outer_edges(self):
        stroke = projected_stroke(28.7)
        for ppm, sector in ((8.7, 10), (7, 11)):
            # At 7 px/m only a sliver at the outer edge of sector 11 is visible.
            # At 8.7 px/m the capsule clips both edges of sector 10.
            covered = set()
            for x, y in stroke:
                dy = max(0, -y - 0.5 - 2.225 * ppm)
                if y < 0 and hypot(x + 0.5, dy) <= 1.5 * ppm:
                    covered.add((x, y))
            visible = dict.fromkeys(stroke.keys() - covered, MINT)
            with self.subTest(ppm=ppm):
                check_deck(frame({}), frame(visible), 57.4, pixels_per_m=ppm)
                # Even mint under the capsule cannot replace the exposed outer arc.
                gap = {pt: MINT for pt, (i, r) in stroke.items()
                       if pt in covered or i != sector or r < 24.7}
                with self.assertRaisesRegex(ValueError, rf"visible sectors, missing \[{sector}\]"):
                    check_deck(frame({}), frame(gap), 57.4, pixels_per_m=ppm)

    def test_missing_top_quarter_fails_at_200_m(self):
        deck = {pt: MINT for pt, (i, _) in projected_stroke(14.35).items() if not 10 <= i <= 13}
        with self.assertRaisesRegex(ValueError, r"visible sectors, missing \[10, 13\]"):
            check_rings(frame({}), frame(deck), frame(deck), 1280, 720, 1, 200)

    def test_missing_compact_marker_fails(self):
        with self.assertRaisesRegex(ValueError, "compact marker 0 px .*independent display size"):
            self.check_far(compact={})

    def test_incorrect_compact_width_or_coverage_fails(self):
        scant = dict.fromkeys([(-8, 0), (7, 0), (-1, 7), (0, 7), (1, 7), (-1, -8), (0, -8)], MINT)
        for compact in (scant, annulus(4, 4), annulus(12, 12)):
            with (
                self.subTest(samples=len(compact)),
                self.assertRaisesRegex(ValueError, "independent display size"),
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
                for bad, reason in (({}, "independent display size"), (half, "centre on the selected squad")):
                    with self.assertRaisesRegex(ValueError, reason):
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
                with self.assertRaisesRegex(ValueError, "0 mint samples.*at least 8 mint samples"):
                    check_rings(frame({}), frame(deck), frame({}), *view)
                for upper in (True, False):
                    half = {pt: MINT for pt in deck if (pt[1] < offset) == upper}
                    with self.assertRaisesRegex(ValueError, "visible sectors"):
                        check_rings(frame({}), frame(half), frame(half), *view)
                with self.assertRaisesRegex(ValueError, "0 mint samples.*at least 8 mint samples"):
                    check_rings(frame({}), frame({}), frame({}), *view)
                for delta, reason in ((-2, "deck ring width must"), (2, "span exceeds projected width")):
                    bad = {(x, y + offset): MINT for x, y in annulus(radius + delta, minor)}
                    with self.assertRaisesRegex(ValueError, reason):
                        check_rings(frame({}), frame(bad), frame(bad), *view)
                with self.assertRaisesRegex(ValueError, "compact marker should be hidden"):
                    combined = frame(deck | annulus(8, 8))
                    check_rings(frame({}), frame(deck), combined, *view)


class NameOverTheRingTests(unittest.TestCase):
    """The island's name rests on the squad's chip, and may follow it by 5 px when it is selected."""

    VIEW = 720, 400, 2, 55
    RING = {(x, y + 5): MINT for x, y in annulus(29, 21)}
    # The four samples of the failed walk of c488aef6: ring below the name's last letter, whose
    # soft edge makes it a brighter mint than without the letter.
    BARE_RING = {(-27, y): bytes.fromhex(rgb) for y, rgb in ((9, "86bea0"), (10, "7cbe9d"), (11, "7cbe9d"), (12, "7cbf9d"))}
    BELOW_LETTER = {(-27, y): bytes.fromhex(rgb) for y, rgb in ((9, "9cc8ad"), (10, "9cc7ad"), (11, "9cc7ad"), (12, "9cc8ad"))}

    @staticmethod
    def letter(top):
        """The three stems of the name's last letter."""
        columns = (-38, -37, -36, -32, -31, -30, -26, -25)
        return {(x, y): (232, 228, 218) for x in columns for y in range(top, top + 13)}

    def check(self, selected, deck=None):
        deck = self.RING | self.BARE_RING | self.letter(-4) if deck is None else deck
        return check_rings(frame({}), frame(deck), frame(selected), *self.VIEW)

    def moved(self):
        return self.RING | self.BELOW_LETTER | self.letter(1)

    def test_a_name_that_moved_over_the_ring_is_no_marker(self):
        self.assertIn("compact marker expected hidden", self.check(self.moved()))

    def test_the_excused_box_is_the_letters_own(self):
        scale, middle = 2, CROP // 2
        letter = {(middle + x, middle + y) for x in range(-38, -24) for y in range(-4, 9)}

        self.assertEqual(label_box(frame(self.letter(-4)), scale), letter)

    def test_a_marker_beside_the_name_still_fails(self):
        for radius in (8, 16):
            with self.subTest(radius=radius), self.assertRaisesRegex(ValueError, "should be hidden"):
                self.check(self.moved() | annulus(radius, radius))

    def test_a_single_new_mint_sample_beside_the_letter_still_fails(self):
        for beside in ((-24, 0), (-30, 14), (-30, -5)):
            deck = self.RING | self.BARE_RING | self.letter(-4) | {beside: BACKGROUND}
            with self.subTest(beside=beside), self.assertRaisesRegex(ValueError, "should be hidden"):
                self.check(self.moved() | {beside: MINT}, deck)

    def test_the_same_samples_without_a_name_still_fail(self):
        with self.assertRaisesRegex(ValueError, "should be hidden"):
            self.check(self.RING | self.BELOW_LETTER, self.RING | self.BARE_RING)


if __name__ == "__main__":
    unittest.main()

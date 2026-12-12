"""Verify the independently projected Vigil ring sizes from retained PNGs."""

from math import hypot, pi, sin, tan
from pathlib import Path
from subprocess import check_output
import sys


CROP = 96
PITCH_SIN = sin(pi / 3)
DECK_INNER_RADIUS = 2.4
DECK_OUTER_RADIUS = 3.3


def centre_rgb(path, width, height):
    size = check_output(["identify", "-format", "%wx%h", path], text=True)
    if size != f"{width}x{height}":
        raise ValueError(f"{path}: expected {width}x{height}, got {size}")
    geometry = f"{CROP}x{CROP}+{(width - CROP) // 2}+{(height - CROP) // 2}"
    return check_output(["convert", path, "+repage", "-crop", geometry, "-depth", "8", "rgb:-"])


def intersects_deck_annulus(x, y, outer_radius):
    # At yaw zero the projected circle has a horizontal major axis and its
    # minor radius is scaled by the pitch. Lift and perspective are subpixel.
    # Compare the nearest and furthest corners of the pixel's footprint.
    dx = abs(x + 0.5 - CROP / 2)
    dy = abs(y + 0.5 - CROP / 2)
    nearest = hypot(dx - 0.5, (dy - 0.5) / PITCH_SIN)
    furthest = hypot(dx + 0.5, (dy + 0.5) / PITCH_SIN)
    inner_radius = outer_radius * DECK_INNER_RADIUS / DECK_OUTER_RADIUS
    return nearest <= outer_radius and furthest >= inner_radius


def mint_samples(base, shot, deck_radius=None):
    columns = []
    outside_columns = []
    recovered = 0
    for i in range(0, len(shot), 3):
        r, g, b = shot[i:i + 3]
        if g - r < 32 or b - r < 15 or g - b < 5:
            continue
        base_r, base_g, base_b = base[i:i + 3]
        y, x = divmod(i // 3, CROP)
        on_ring = deck_radius is None or intersects_deck_annulus(x, y, deck_radius)
        if g - base_g >= 8:
            (columns if on_ring else outside_columns).append(x)
        elif (
            deck_radius is not None
            and on_ring
            and base_g >= g
            and max(base_r, base_g, base_b) - min(base_r, base_g, base_b) < 15
            and (g - r) - (base_g - base_r) >= 8
            and (b - r) - (base_b - base_r) >= 8
        ):
            # Pale label ink can make the baseline brighter than a visible
            # deck pixel. Require a mint chroma gain at the projected stroke.
            recovered += 1
    return columns, recovered, outside_columns


def span(columns):
    return max(columns) - min(columns) + 1 if columns else 0


def check_rings(before, deck, selected, width, height, scale, zoom):
    # Bevy uses a 45 degree vertical FOV. Aetherfall uses a 60 degree pitch here.
    # The ring targets 16 logical px or a 2.5 px stroke, with a radius cap of 60 m / 5.
    pixels_per_m = height / (2 * tan(pi / 8) * zoom)
    cap_px = 2 * 12 * pixels_per_m
    stroke_px = 2 * DECK_OUTER_RADIUS * 2.5 / (DECK_OUTER_RADIUS - DECK_INNER_RADIUS)
    styled_px = scale * max(16, stroke_px) / PITCH_SIN
    expected_px = min(styled_px, cap_px)
    deck_columns, recovered, outside_columns = mint_samples(before, deck, deck_radius=expected_px / 2)
    compact_columns, _, _ = mint_samples(deck, selected)
    deck_count = len(deck_columns) + recovered
    compact_expected = expected_px + 0.01 < styled_px
    # Measure width from green-gain samples that intersect the projected stroke.
    # Also check the full span so filtering cannot hide an oversized ring.
    deck_width = span(deck_columns)
    full_deck_width = span(deck_columns + outside_columns)
    compact_width = span(compact_columns)
    evidence = (
        f"Vigil squad 1 at {zoom} m, {width}x{height} @ {scale}x: "
        f"deck ring {deck_width} px (projected {expected_px:.2f} px; "
        f"12 m cap {cap_px:.2f} px; {deck_count} mint samples, {recovered} recovered; "
        f"full green-gain span {full_deck_width} px), "
        f"compact marker {compact_width} px "
        f"(expected {'present' if compact_expected else 'hidden'}; {len(compact_columns)} mint samples)"
    )
    if deck_count < 8 or abs(deck_width - expected_px) > 2 or full_deck_width > expected_px + 2:
        raise ValueError(f"{evidence} (deck ring must match its independent projection)")
    if compact_expected and (
        len(compact_columns) < 8 or abs(compact_width - scale * 16) > 4
    ):
        raise ValueError(f"{evidence} (compact marker must meet its independent display size)")
    if not compact_expected and compact_columns:
        raise ValueError(f"{evidence} (compact marker should be hidden while the deck ring is readable)")
    return evidence


def main(out, tag, width, height, scale, zoom):
    try:
        before, deck, selected = (
            centre_rgb(out / f"{tag}-{shot}.png", width, height)
            for shot in ("unselected", "deck", "selected")
        )
        print(check_rings(before, deck, selected, width, height, scale, zoom))
    except ValueError as error:
        sys.exit(str(error))


if __name__ == "__main__":
    main(Path(sys.argv[1]), sys.argv[2], *map(int, sys.argv[3:]))

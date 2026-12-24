"""Verify the independently projected Vigil ring sizes from retained PNGs."""

from math import atan2, cos, hypot, log, pi, radians, sin, tan
from pathlib import Path
from subprocess import check_output
import sys


CROP = 96
PITCH_SIN = sin(pi / 3)
DECK_INNER_RADIUS = 2.4
DECK_OUTER_RADIUS = 3.3
COMPACT_MIN_DIAMETER_PX = 14
COMPACT_MIN_STROKE_PX = 2


def check_size(path, width, height):
    size = check_output(["identify", "-format", "%wx%h", path], text=True)
    if size != f"{width}x{height}":
        raise ValueError(f"{path}: expected {width}x{height}, got {size}")


def blank_world(path, width, height):
    check_size(path, width, height)
    rgb = check_output(["convert", path, "+repage", "-depth", "8", "rgb:-"])
    # Retry only if the entire lower-left world patch matches the clear corner.
    left, right = width // 4, 2 * width // 5
    clear_row = rgb[:3] * (right - left)
    return all(
        rgb[3 * (y * width + left):3 * (y * width + right)] == clear_row
        for y in range(3 * height // 4, 7 * height // 8)
    )


def centre_rgb(path, width, height):
    check_size(path, width, height)
    geometry = f"{CROP}x{CROP}+{(width - CROP) // 2}+{(height - CROP) // 2}"
    return check_output(["convert", path, "+repage", "-crop", geometry, "-depth", "8", "rgb:-"])


def intersects_deck_annulus(x, y, outer_radius, pitch_sin, offset_y):
    # At yaw zero the projected circle has a horizontal major axis and its
    # minor radius is scaled by the pitch. Allow for the lifted camera focus.
    # Compare the nearest and furthest corners of the pixel's footprint.
    dx = abs(x + 0.5 - CROP / 2)
    dy = abs(y + 0.5 - CROP / 2 - offset_y)
    nearest = hypot(dx - 0.5, (dy - 0.5) / pitch_sin)
    furthest = hypot(dx + 0.5, (dy + 0.5) / pitch_sin)
    inner_radius = outer_radius * DECK_INNER_RADIUS / DECK_OUTER_RADIUS
    return nearest <= outer_radius and furthest >= inner_radius


def mint_samples(base, shot, deck_radius=None, pitch_sin=PITCH_SIN, offset_y=0):
    pixels = []
    outside_pixels = []
    recovered = []
    for i in range(0, len(shot), 3):
        r, g, b = shot[i:i + 3]
        if g - r < 32 or b - r < 15 or g - b < 5:
            continue
        base_r, base_g, base_b = base[i:i + 3]
        y, x = divmod(i // 3, CROP)
        on_ring = deck_radius is None or intersects_deck_annulus(x, y, deck_radius, pitch_sin, offset_y)
        if g - base_g >= 8:
            (pixels if on_ring else outside_pixels).append((x, y))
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
            recovered.append((x, y))
    return pixels, recovered, outside_pixels


def span(columns):
    return max(columns) - min(columns) + 1 if columns else 0


def enclosed_centre(pixels, centre, bounds):
    left, top, right, bottom = bounds
    if pixels.intersection(centre):
        return False
    pending = list(centre)
    seen = set(centre)
    while pending:
        x, y = pending.pop()
        if x in (left, right) or y in (top, bottom):
            return False
        # A diagonal gap also lets the centre reach the exterior.
        for ny in range(y - 1, y + 2):
            for nx in range(x - 1, x + 2):
                point = (nx, ny)
                if point not in pixels and point not in seen:
                    seen.add(point)
                    pending.append(point)
    return True


def compact_dimensions(pixels):
    if not pixels:
        return 0, 0, False
    xs, ys = zip(*pixels)
    left, top, right, bottom = min(xs), min(ys), max(xs), max(ys)
    centre_x = range((left + right) // 2, (left + right + 1) // 2 + 1)
    centre_y = range((top + bottom) // 2, (top + bottom + 1) // 2 + 1)
    centre = {(x, y) for x in centre_x for y in centre_y}
    closed = enclosed_centre(pixels, centre, (left, top, right, bottom))

    # Measure edge-to-edge diameter and both solid stroke runs on every
    # centre row and column, in the unscaled PNG pixel grid.
    lines = [sorted(x for x, y in pixels if y == row) for row in centre_y]
    lines += [sorted(y for x, y in pixels if x == col) for col in centre_x]
    diameters = []
    strokes = []
    for line in lines:
        gaps = [i for i, (a, b) in enumerate(zip(line, line[1:]), 1) if b - a > 1]
        if len(gaps) != 1:
            return 0, 0, closed
        diameters.append(line[-1] - line[0] + 1)
        strokes.extend((gaps[0], len(line) - gaps[0]))
    return min(diameters), min(strokes), closed


def label_box(shot, scale):
    """Find the trailing mono 'm' in Vigil's altitude label, left of the squad."""
    # The HUD uses 14 px PRIMARY_TEXT (#e8e4da). Keep the light, nearly
    # neutral glyph cores, allowing for antialiasing over the deck.
    em = 14 * scale
    centre = CROP // 2
    stems = []
    for x in range(centre):
        start = None
        for y in range(centre - em, centre + em):
            i = 3 * (y * CROP + x)
            rgb = shot[i:i + 3]
            if min(rgb) < 184 or max(rgb) - min(rgb) > 32:
                start = None
                continue
            if start is None:
                start = y
            if y - start + 1 >= em / 3:
                if stems and x <= stems[-1][1] + 1:
                    left, _, top, bottom = stems[-1]
                    stems[-1] = (left, x, min(top, start), max(bottom, y))
                else:
                    stems.append((x, x, start, y))

    # Require three separate, aligned stems within one character cell.
    # Mask their measured box, including antialiased gaps between stems.
    if len(stems) < 3:
        return set()
    glyph = stems[-3:]
    left, right = glyph[0][0], glyph[-1][1]
    top = min(s[2] for s in glyph)
    bottom = max(s[3] for s in glyph)
    overlap = min(s[3] for s in glyph) - max(s[2] for s in glyph) + 1
    if not (em / 3 <= right - left + 1 <= em * 0.75
            and overlap >= em / 3 and bottom - top + 1 <= em):
        return set()
    return {(x, y) for x in range(left, right + 1) for y in range(top, bottom + 1)}


def deck_coverage(pixels, expected_px, pitch_sin, offset_y, pixels_per_m, label):
    sectors = 16
    visible = [0] * sectors
    hits = [0] * sectors
    mint = set(pixels)
    outer = expected_px / 2
    inner = outer * DECK_INNER_RADIUS / DECK_OUTER_RADIUS
    lift = pixels_per_m * (1 - pitch_sin ** 2) ** 0.5
    for row in range(CROP):
        y = row + 0.5 - CROP / 2 - offset_y
        # The capsule axis is 1.5 to 4.5 m above the deck, the ring at 0.05 m.
        axis_y = min(-1.45 * lift, max(-4.45 * lift, y))
        for col in range(CROP):
            x = col + 0.5 - CROP / 2
            if (col, row) in label or hypot(x, y - axis_y) <= 1.5 * pixels_per_m:
                continue
            # Count projected pixel centres. For a sub-two-pixel stroke,
            # antialiasing can put the only mint sample just across an edge.
            on_stroke = inner <= hypot(x, y / pitch_sin) <= outer
            sampled = (col, row) in mint
            if not on_stroke and (outer - inner >= 2 or not sampled):
                continue
            angle = atan2(y / pitch_sin, x) % (2 * pi)
            sector = int(angle * sectors / (2 * pi))
            visible[sector] += on_stroke
            hits[sector] += sampled

    return list(zip(hits, visible))


def check_deck(before, deck, expected_px, pitch_sin=PITCH_SIN, offset_y=0, pixels_per_m=0, scale=1):
    deck_pixels, recovered, outside_pixels = mint_samples(before, deck, expected_px / 2, pitch_sin, offset_y)
    deck_count = len(deck_pixels) + len(recovered)
    # Measure width from green-gain samples that intersect the projected stroke.
    # Also check the full span so filtering cannot hide an oversized ring.
    deck_width = span([x for x, _ in deck_pixels])
    full_deck_width = span([x for x, _ in deck_pixels + outside_pixels])
    evidence = (
        f"deck ring {deck_width} px (projected {expected_px:.2f} px; "
        f"{deck_count} mint samples, {len(recovered)} recovered; full green-gain span {full_deck_width} px)"
    )
    if deck_count < 8:
        raise ValueError(f"{evidence} (deck ring must have at least 8 mint samples)")
    if abs(deck_width - expected_px) > 2:
        raise ValueError(f"{evidence} (deck ring width must match its independent projection)")
    if full_deck_width > expected_px + 2:
        raise ValueError(f"{evidence} (full green-gain span exceeds projected width)")
    coverage = deck_coverage(
        deck_pixels + recovered, expected_px, pitch_sin, offset_y, pixels_per_m, label_box(deck, scale)
    )
    missing = [i for i, (hits, visible) in enumerate(coverage) if 2 * hits < visible]
    if missing:
        raise ValueError(f"{evidence} (deck ring must cover all visible sectors, missing {missing})")
    shares = " ".join(f"{hits}/{visible}" if visible else "-" for hits, visible in coverage)
    return f"{evidence}, visible sectors [{shares}]"


def check_rings(before, deck, selected, width, height, scale, zoom):
    # The single squad is centred. A ring already present before selection
    # must fail even if another ring appears in the selected frame.
    baseline, _, _ = mint_samples(bytes(len(before)), before)
    if baseline:
        raise ValueError("mint pixels on unselected squad")
    compact_pixels, _, _ = mint_samples(deck, selected)
    evidence = f"squad 1 at {zoom} m, {width}x{height} @ {scale}x: "
    if zoom < 300:
        # Independent projection of the 45 degree lens and eased orbit pitch.
        t = min(1, log(zoom / 5) / log(200 / 5))
        weight = t * t * (3 - 2 * t)
        pitch = radians(12 + 48 * weight)
        lift = 3 * (1 - weight) - 0.05
        pixels_per_m = height / (2 * tan(pi / 8) * (zoom + lift * sin(pitch)))
        stroke_px = 2 * DECK_OUTER_RADIUS * 2.5 / (DECK_OUTER_RADIUS - DECK_INNER_RADIUS)
        styled_px = scale * max(16, stroke_px) / sin(pitch)
        expected_px = max(2 * DECK_OUTER_RADIUS * pixels_per_m, styled_px)
        cap_px = 24 * pixels_per_m
        if expected_px >= cap_px:
            raise ValueError("near view must clear Vigil's 12 m cap")
        projection = expected_px, sin(pitch), lift * cos(pitch) * pixels_per_m, pixels_per_m, scale
        evidence += check_deck(before, deck, *projection)
        check_deck(before, selected, *projection)
        # The island's name can follow the squad's chip on selection, and the soft edge of its last
        # letter brightens the ring below it. A marker surrounds the squad, so it shows beside the name.
        name = label_box(deck, scale) | label_box(selected, scale)
        if set(compact_pixels) - name:
            raise ValueError(f"{evidence} (compact marker should be hidden)")
        return f"{evidence}, 12 m cap {cap_px:.2f} px, compact marker expected hidden"

    ground, _, _ = mint_samples(bytes(len(deck)), deck)
    if ground:
        raise ValueError(f"{evidence}ground ring must be absent under figures")
    compact_width = span([x for x, _ in compact_pixels])
    evidence += f"deck ring absent, compact marker {compact_width} px ({len(compact_pixels)} mint samples)"
    short_diameter, stroke, closed = compact_dimensions(set(compact_pixels))
    evidence += f", short diameter {short_diameter} px, minimum axial stroke {stroke} px"
    if len(compact_pixels) < 8 or abs(compact_width - scale * 16) > 4:
        raise ValueError(f"{evidence} (compact marker must meet its independent display size)")
    # Reject a readable ring around a different squad in the crop.
    xs, ys = zip(*compact_pixels)
    centre_x = (min(xs) + max(xs) + 1) / 2
    centre_y = (min(ys) + max(ys) + 1) / 2
    # The capsule centre is 3 m above the deck at a 60 degree pitch.
    anchor_y = CROP / 2 - 1.5 * height / (2 * tan(pi / 8) * (zoom - 3 * PITCH_SIN))
    if abs(centre_x - CROP / 2) > 2 or abs(centre_y - anchor_y) > 2:
        raise ValueError(f"{evidence} (compact marker must centre on the selected squad)")
    if not closed:
        raise ValueError(f"{evidence} (compact marker must enclose a clear centre)")
    if abs(short_diameter - scale * 16) > 4:
        raise ValueError(f"{evidence} (compact marker must meet its scaled short diameter)")
    if short_diameter < COMPACT_MIN_DIAMETER_PX:
        raise ValueError(
            f"{evidence} (compact marker must meet the {COMPACT_MIN_DIAMETER_PX} physical px short diameter floor)"
        )
    if stroke < COMPACT_MIN_STROKE_PX:
        raise ValueError(f"{evidence} (compact marker must meet the {COMPACT_MIN_STROKE_PX} physical px stroke floor)")
    return evidence


def main(out, tag, width, height, scale, zoom):
    try:
        before, deck, selected = (
            centre_rgb(out / f"{tag}-{shot}.png", width, height)
            for shot in ("unselected", "deck", "selected")
        )
        print(tag, check_rings(before, deck, selected, width, height, scale, zoom))
    except ValueError as error:
        sys.exit(str(error))


if __name__ == "__main__":
    if sys.argv[1] == "--blank":
        out, tag, width, height, layer = sys.argv[2:]
        print(" ".join(
            shot for shot in ("unselected", layer)
            if blank_world(Path(out) / f"{tag}-{shot}.png", int(width), int(height))
        ))
    else:
        main(Path(sys.argv[1]), sys.argv[2], *map(int, sys.argv[3:]))

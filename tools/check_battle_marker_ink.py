"""Check B035 living-count ink in the ordinary 1280x720 battle captures."""

import argparse
from pathlib import Path

import numpy as np
from PIL import Image


CAPTURES = (
    "walk-rock-preview/rock-preview-battle-1.png",
    "walk-rock-preview/rock-preview-battle-1-selected.png",
    "walk-rock-preview/rock-preview-battle-2.png",
    "walk-firefight/firefight-start.png",
)
TEAMS = (("green", (95, 179, 106), 4), ("red", (210, 86, 75), 2))


def full_bars(mask):
    """Find five filled pips, allowing the 0–2 px gaps from UI rounding."""
    for y in np.flatnonzero(mask.any(axis=1)):
        xs = np.flatnonzero(mask[y])
        for run in np.split(xs, np.flatnonzero(np.diff(xs) > 3) + 1):
            x = run[0]
            width = run[-1] - x + 1
            if not (39 <= width <= 41 and 34 <= len(run) <= 38):
                continue
            # Use just the top edge of each five-pixel-high strength strip.
            if y and mask[y - 1, run].sum() >= 32:
                continue
            strip = mask[y:y + 5, run]
            if strip.shape[0] == 5 and (strip.sum(axis=1) >= 34).all():
                yield x, y


def has_count_ink(gray, x, y):
    # Relative to the first pip, the glyph sits inside this 11x12 window.
    # Compare each row with its own gutter to account for the chip gradient.
    slot = gray[y:y + 12, x + 43:x + 54]
    if slot.shape != (12, 11):
        return False
    gutter = gray[y:y + 12, x + 41:x + 43]
    bright = slot >= np.median(gutter, axis=1, keepdims=True) + 110
    row_widths = bright.sum(axis=1)
    # Strokes occupy several rows and columns, with background between them.
    return (22 <= bright.sum() <= 48
            and 8 <= bright.any(axis=1).sum() <= 10
            and 4 <= bright.any(axis=0).sum() <= 8
            and ((row_widths >= 1) & (row_widths <= 2)).sum() >= 2)


def check_image(image):
    if image.size != (1280, 720):
        return [f"expected 1280x720, got {image.width}x{image.height}"]
    rgb = np.asarray(image.convert("RGB"), dtype=np.int16)
    gray = np.asarray(image.convert("L"))
    errors = []
    for team, color, expected in TEAMS:
        mask = (np.abs(rgb - np.array(color, dtype=np.int16)) <= 12).all(axis=2)
        bars = list(full_bars(mask))
        if len(bars) != expected:
            errors.append(f"expected {expected} full {team} bars, found {len(bars)}")
        for x, y in bars:
            if not has_count_ink(gray, x, y):
                errors.append(f"{team} bar at ({x}, {y}) lacks count-slot ink contrast or shape")
    return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("playtest_root", type=Path)
    root = parser.parse_args().playtest_root
    failed = False
    for name in CAPTURES:
        try:
            with Image.open(root / name) as image:
                errors = check_image(image)
        except OSError as exc:
            errors = [str(exc)]
        if errors:
            failed = True
            print(f"FAIL {name}: {', '.join(errors)}")
        else:
            print(f"PASS {name}: 6 full bars with count-slot ink")
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())

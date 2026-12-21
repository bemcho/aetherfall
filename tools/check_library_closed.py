"""Decide from captures whether the Library is dismissed in the Home question walk.

The game logs nothing when the Library closes, and the walker cannot wait on pixels, so the walk takes
a few captures after the click on Close and this tool reads them. The Library covers the panel region
of the 1280x720 window. Closed, that region shows the board and the Table again, as it did in the
capture taken just before the Library opened (the reference). A capture counts as dismissed when no
more than CLOSED_SHARE of the panel's pixels differ from the reference. Retained captures: closed
against the reference 0.00, the Library open against it 0.58.

    check_library_closed.py REFERENCE CAPTURE...

Exit 0 and the first dismissed capture on stdout; exit 1 when none is dismissed, with the failed step
and the last capture's path on stderr; exit 2 when the verdict cannot be reached: a capture or the reference is missing or unusable, Pillow
is missing, or the tool itself fails. Only a real verdict exits 1.
"""

import argparse
from pathlib import Path
import sys

try:
    from PIL import Image, ImageChops
except ImportError as import_error:
    Image = ImageChops = None
    PILLOW_ERROR = import_error

WINDOW_SIZE = (1280, 720)
# The Library panel: x 431-1229 from library.rs, from the heading's top to near the window's foot.
PANEL_BOX = (431, 75, 1229, 700)
# A channel difference above this counts a pixel as changed, which leaves out dithering and fades.
CHANNEL_STEP = 24
CLOSED_SHARE = 0.20


class EvidenceError(Exception):
    """The captures cannot be read: one is missing, unreadable or not a 1280x720 window picture, or Pillow is missing."""


def panel(path):
    if Image is None:
        raise EvidenceError(f"Pillow is not installed: {PILLOW_ERROR}")
    try:
        with Image.open(path) as image:
            rgb = image.convert("RGB")
    except (OSError, ValueError) as error:
        raise EvidenceError(f"cannot read capture {path}: {error}") from error
    if rgb.size != WINDOW_SIZE:
        raise EvidenceError(f"capture {path} is {rgb.size[0]}x{rgb.size[1]}, expected 1280x720")
    return rgb.crop(PANEL_BOX)


def changed_share(capture, reference):
    """The share of the panel's pixels in `capture` that differ from `reference` by more than a step."""
    captured, expected = panel(capture), panel(reference)
    difference = ImageChops.difference(captured, expected).convert("L")
    histogram = difference.histogram()
    return sum(histogram[CHANNEL_STEP + 1:]) / sum(histogram)


def first_dismissed(reference, captures):
    """The first capture that shows the Library gone, or None; every capture is read, so a missing one fails."""
    shares = [(capture, changed_share(capture, reference)) for capture in captures]
    return next(((capture, share) for capture, share in shares if share <= CLOSED_SHARE), None), shares


def not_dismissed_message(shares):
    last, share = shares[-1]
    return (f"Library close not dismissed: none of {len(shares)} captures after the click on Close shows "
            f"it gone; the last, {last}, still differs from the closed board in {share:.0%} of the panel "
            f"(dismissed at {CLOSED_SHARE:.0%} or less)")


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("reference", type=Path, help="capture of the board before the Library opened")
    parser.add_argument("captures", type=Path, nargs="+", help="captures after Close, in order")
    arguments = parser.parse_args(argv)
    try:
        found, shares = first_dismissed(arguments.reference, arguments.captures)
    except EvidenceError as error:
        print(f"Library close not evaluated: {error}", file=sys.stderr)
        return 2
    except Exception as error:  # noqa: BLE001 - a failure of this tool is no verdict on the Library.
        print(f"Library close not evaluated: unexpected {type(error).__name__}: {error}", file=sys.stderr)
        return 2
    if found is None:
        print(not_dismissed_message(shares), file=sys.stderr)
        return 1
    capture, share = found
    number = arguments.captures.index(capture) + 1
    print(f"Library dismissed in capture {number} of {len(shares)}, {capture} ({share:.0%} of the panel changed)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

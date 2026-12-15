"""Inventory the retained M3 T13 firefight screenshots for human review. Requires Pillow."""

import argparse
from os import SEEK_CUR, SEEK_END
from pathlib import Path
import stat
import struct
import zlib

from PIL import Image


# The fixed T13 capture set, in the order used by walk_firefight.sh.
CAPTURE_SIZE = (1280, 720)
CAPTURE_DIMENSIONS = f"{CAPTURE_SIZE[0]}x{CAPTURE_SIZE[1]}"
PNG_IEND = b"\x00\x00\x00\x00IEND\xae\x42\x60\x82"
# Adam7 pass origins and strides (x, y, dx, dy).
ADAM7_PASSES = (
    (0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4),
    (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2),
)
CAPTURES = (
    "start", "selected", "recalled", "attack_mode",
    "advancing", "contact", "holding", "late",
)
ZOOM_TAGS = ("firefight-200m", "firefight-1500m")
ZOOM_CAPTURES = ("contact", "tracers")

# T13 step 5. Capture labels point to candidate stills for the reviewer.
REVIEW_CHECKLIST = (
    "Use the dedicated tracers frames to check who is shooting whom at 200 m and "
    "1,500 m. Compare each with its contact frame. The standard contact is at 260 m.",
    "Use contact, holding and late to inspect the readouts for squad health, all "
    "five soldier segments and the suppression bar. Check in play that Pinned is obvious. "
    "A capture timed to the Pinned state is missing.",
    "Check that high cover is clear and the H square appears and disappears on "
    "entering and leaving an outcrop. A staged cover transition is missing.",
    "Compare start, advancing and contact for hidden East squads, their "
    "reveal as West closes in, and alignment with the edge of the dark shading.",
    "Use selected, recalled, attack_mode, advancing and holding to review box "
    "selection, group recall, the A hint, attack-move and Hold. Live checks for "
    "double-click and right-click on an enemy are still needed.",
    "Inspect firefight-ping-ping.png for the HUD edge marker and compare it with "
    "the optional firefight-ping-contact.png. The marker may appear in only one frame. "
    "Confirm in live play that the attacked squad is off-screen and the player notices "
    "the under-attack ping.",
    "Use advancing and contact as context for the attack-move halt. Check in "
    "motion that squads settle into separate cells without visible jitter. "
    "Holding is a still after the explicit H order.",
)


def read_png_scanlines(capture, expected_size):
    capture.seek(33)  # First chunk after the PNG signature and IHDR.
    decoder = zlib.decompressobj()
    scanlines = bytearray()
    while True:
        length, kind = struct.unpack(">I4s", capture.read(8))
        if kind == b"IEND":
            break
        if kind == b"IDAT":
            remaining = expected_size - len(scanlines)
            scanlines.extend(decoder.decompress(capture.read(length), remaining + 1))
            if len(scanlines) > expected_size:
                raise ValueError("excess PNG scanline data")
        else:
            capture.seek(length, SEEK_CUR)
        capture.seek(4, SEEK_CUR)  # Pillow already verified the chunk checksum.
    if len(scanlines) != expected_size or not decoder.eof:
        raise ValueError("incomplete PNG scanline data")
    return scanlines


def is_blank_16bit(capture, size, color_type, interlaced):
    # Pillow's RGB and RGBA modes discard the low byte of each 16-bit sample.
    # PNG colour types 0, 2, 4 and 6 are grayscale, RGB, grayscale+alpha and RGBA.
    pixel_size = {0: 2, 2: 6, 4: 4, 6: 8}[color_type]
    width, height = size
    passes = []
    for x, y, dx, dy in ADAM7_PASSES if interlaced else ((0, 0, 1, 1),):
        columns, rows = len(range(x, width, dx)), len(range(y, height, dy))
        if columns and rows:
            passes.append((columns, rows))
    scanlines = read_png_scanlines(
        capture, sum((1 + columns * pixel_size) * rows for columns, rows in passes)
    )

    # Every filter leaves the first pixel of the first row intact. Compare each
    # filtered row to the bytes the same filter would produce for a uniform image.
    pixel = scanlines[1:1 + pixel_size]
    half = bytes((sample + 1) // 2 for sample in pixel)
    uniform = True
    transparent = color_type in (4, 6)
    offset = 0
    for columns, rows in passes:
        flat = pixel * columns
        zero = bytes(len(flat))
        sub = pixel + zero[pixel_size:]
        # Filter order is None, Sub, Up, Average, Paeth. Predictors start fresh per pass.
        first_row = (flat, sub, flat, pixel + half * (columns - 1), sub)
        other_rows = (flat, sub, zero, half + zero[pixel_size:], zero)
        for index in range(rows):
            filter_type = scanlines[offset]
            row = scanlines[offset + 1:offset + 1 + len(flat)]
            offset += 1 + len(flat)
            expected = first_row if index == 0 else other_rows
            if filter_type >= len(expected):
                raise ValueError("unknown PNG row filter")
            uniform = uniform and row == expected[filter_type]
            # Filters predict each byte lane independently, so all-zero alpha
            # decodes to zero exactly when both filtered alpha byte lanes are zero.
            transparent = (transparent and not any(row[pixel_size - 2::pixel_size])
                           and not any(row[pixel_size - 1::pixel_size]))
    return uniform or transparent


def is_blank(image, capture):
    capture.seek(24)  # IHDR fields after width and height.
    depth, color_type, _, _, interlaced = capture.read(5)
    if depth == 16:
        return is_blank_16bit(capture, image.size, color_type, interlaced)

    # Resolve palette entries and PNG transparency before comparing pixels.
    with image.convert("RGBA") as rgba:
        extrema = rgba.getextrema()
    return extrema[-1] == (0, 0) or all(low == high for low, high in extrema)


def capture_status(path, *, reject_blank=False):
    try:
        info = path.stat()
    except (FileNotFoundError, NotADirectoryError):
        return "MISSING"
    except OSError as error:
        return f"UNAVAILABLE ({error.strerror})"
    if not stat.S_ISREG(info.st_mode):
        return "NOT A REGULAR FILE"
    if info.st_size == 0:
        return "EMPTY"

    try:
        with path.open("rb") as capture:
            with Image.open(capture, formats=("PNG",)) as image:
                if image.size != CAPTURE_SIZE:
                    return f"WRONG SIZE ({image.width}x{image.height}, expected {CAPTURE_DIMENSIONS})"
                image.verify()

            # Pillow's verification stops at the IEND header, before its checksum.
            capture.seek(-len(PNG_IEND), SEEK_END)
            if capture.read(len(PNG_IEND)) != PNG_IEND:
                return "INVALID PNG (missing or damaged IEND chunk)"

            # Reopen the image after verify() to decode its pixel data.
            with Image.open(capture, formats=("PNG",)) as image:
                image.load()
                if reject_blank and is_blank(image, capture):
                    return "BLANK"
    except Image.UnidentifiedImageError:
        return "INVALID PNG (unrecognized or damaged file)"
    except (OSError, EOFError, SyntaxError, ValueError, Image.DecompressionBombError,
            struct.error, zlib.error) as error:
        return f"INVALID PNG ({error})"
    return "PRESENT"


def inventory_captures(playtest_dir, tag, labels, *, reject_blank=False, optional_labels=()):
    walk_dir = playtest_dir / f"walk-{tag}"
    print(f"M3 T13 retained captures in {walk_dir}")
    present = 0
    for label in labels + optional_labels:
        path = walk_dir / f"{tag}-{label}.png"
        status = capture_status(path, reject_blank=reject_blank)
        print(f"  {status}  {path.name}")
        present += status == "PRESENT" and label in labels
    return present


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=f"Checks for decodable {CAPTURE_DIMENSIONS} PNGs. Human visual review is required.",
    )
    parser.add_argument(
        "job_dir", type=Path, help="retained Roadside Queue job directory containing out/"
    )
    parser.add_argument(
        "--require-zoom", action="store_true",
        help="also require contact and tracers frames from both dedicated zoom walks",
    )
    parser.add_argument(
        "--require-ping", action="store_true",
        help="also require the ping still from the dedicated off-screen ping walk",
    )
    parser.add_argument(
        "--reject-blank", action="store_true",
        help="report single-colour and entirely transparent stills, failing for required ones",
    )
    args = parser.parse_args()
    playtest_dir = args.job_dir / "out/target/playtest"

    present = inventory_captures(playtest_dir, "firefight", CAPTURES, reject_blank=args.reject_blank)
    zoom_present = sum(
        inventory_captures(playtest_dir, tag, ZOOM_CAPTURES, reject_blank=args.reject_blank)
        for tag in ZOOM_TAGS
    )
    ping_present = inventory_captures(
        playtest_dir, "firefight-ping", ("ping",),
        reject_blank=args.reject_blank, optional_labels=("contact",),
    )

    complete = present == len(CAPTURES)
    summary = "complete" if complete else "incomplete"
    print(f"\nCapture inventory {summary} ({present}/{len(CAPTURES)} required stills present).")
    zoom_total = len(ZOOM_TAGS) * len(ZOOM_CAPTURES)
    zoom_complete = zoom_present == zoom_total
    zoom_summary = "complete" if zoom_complete else "incomplete"
    zoom_requirement = "required" if args.require_zoom else "optional"
    print(
        f"Zoom capture inventory {zoom_summary} "
        f"({zoom_present}/{zoom_total} zoom stills present, {zoom_requirement})."
    )
    ping_summary = "complete" if ping_present else "incomplete"
    ping_requirement = "required" if args.require_ping else "optional"
    print(
        f"Ping capture inventory {ping_summary} "
        f"({ping_present}/1 ping stills present, {ping_requirement})."
    )
    print(f"Inventory checks for decodable {CAPTURE_DIMENSIONS} PNGs.")
    if args.reject_blank:
        print("Blank screening checks for single-colour and entirely transparent stills.")
    print("Human review pending for all T13 checks in stills and live play.")
    for number, item in enumerate(REVIEW_CHECKLIST, start=1):
        print(f"  {number}. {item}")
    all_required_present = (
        complete
        and (not args.require_zoom or zoom_complete)
        and (not args.require_ping or ping_present)
    )
    return 0 if all_required_present else 1


if __name__ == "__main__":
    raise SystemExit(main())

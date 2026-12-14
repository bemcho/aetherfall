"""Inventory the retained M3 T13 firefight screenshots for human review. Requires Pillow."""

import argparse
from os import SEEK_END
from pathlib import Path
import stat

from PIL import Image


# The fixed T13 capture set, in the order used by walk_firefight.sh.
CAPTURE_SIZE = (1280, 720)
CAPTURE_DIMENSIONS = f"{CAPTURE_SIZE[0]}x{CAPTURE_SIZE[1]}"
PNG_IEND = b"\x00\x00\x00\x00IEND\xae\x42\x60\x82"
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


def is_blank(image):
    if image.mode in ("I", "I;16"):
        # Converting 16-bit grayscale to RGBA would clip distinct values.
        low, high = image.getextrema()
        return low == high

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
                if reject_blank and is_blank(image):
                    return "BLANK"
    except Image.UnidentifiedImageError:
        return "INVALID PNG (unrecognized or damaged file)"
    except (OSError, EOFError, SyntaxError, ValueError, Image.DecompressionBombError) as error:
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

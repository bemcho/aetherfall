"""Inventory the retained M3 T13 firefight screenshots for human review."""

import argparse
from pathlib import Path
import stat


# The fixed T13 capture set, in the order used by walk_firefight.sh.
CAPTURES = (
    "start", "selected", "recalled", "attack_mode",
    "advancing", "contact", "holding", "late",
)

# T13 step 5. Capture labels point to candidate stills for the reviewer.
REVIEW_CHECKLIST = (
    "Use contact to check whether tracers show who is shooting whom. The walk uses "
    "260 m. Dedicated captures at 200 m and 1,500 m are missing.",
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
    "Check in play whether the player notices the under-attack ping with the attacked "
    "squad off-screen. Contact follows the ping log. A staged off-screen attack is missing.",
    "Use advancing and contact as context for the attack-move halt. Check in "
    "motion that squads settle into separate cells without visible jitter. "
    "Holding is a still after the explicit H order.",
)


def capture_status(path):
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
    return "PRESENT"


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="Checks file presence and size only. Human visual review is required.",
    )
    parser.add_argument(
        "job_dir", type=Path, help="retained Roadside Queue job directory containing out/"
    )
    args = parser.parse_args()
    walk_dir = args.job_dir / "out/target/playtest/walk-firefight"

    print(f"M3 T13 retained captures in {walk_dir}")
    present = 0
    for label in CAPTURES:
        path = walk_dir / f"firefight-{label}.png"
        status = capture_status(path)
        print(f"  {status}  {path.name}")
        present += status == "PRESENT"

    complete = present == len(CAPTURES)
    summary = "complete" if complete else "incomplete"
    print(f"\nCapture inventory {summary} ({present}/{len(CAPTURES)} required stills present).")
    print("Human review pending for all T13 checks in stills and live play.")
    for number, item in enumerate(REVIEW_CHECKLIST, start=1):
        print(f"  {number}. {item}")
    return 0 if complete else 1


if __name__ == "__main__":
    raise SystemExit(main())

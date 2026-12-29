#!/usr/bin/env python3
"""Judge the logs and pictures of tools/walk_home_waterfall.sh, one game per case.

python3 -B tools/check_home_waterfall.py PLAYTEST_DIR CASE...

PLAYTEST_DIR holds walk-home-waterfall-CASE/ with game.log and home-waterfall-CASE-SHOT.png.

Two boxes of the 1280x720 view at the fall are compared by their mean difference a channel (0 to 255):
the fall under the lip, and the city west of the canal, where nothing moves and no spray comes. The
second is the control: where it differs, the two cameras differ and the fall is not judged.

  rows          On, Off and On again reach the game; On differs from Off at the fall; Reduce Motion
                holds the water; On again is the first picture again.
  changes       the real fall never gave way to today's while the player was at Home, and stands at
                the end; the sky off and on again gives the first picture back.
  zoom          an unknown value on 4 GB starts Off and warns once. Choosing On makes the water move.
  without-maps  the log says that the maps are missing, no row is offered and no fall reported; beside
                `rows`, the fall is the one that Off shows.

rows and changes also: Home's loading cover waited, so the fall first stood before Home was
first shown.

Every case: no error, no panic, and the waterfall was not given up. The peak of the graphics memory is
printed and not judged. How the water looks no number here tells: open the pictures and the film. The
limits are first guesses, set before any walk ran, and so are the boxes, whose places are calculated.
"""

import argparse
from pathlib import Path
import re
import sys
from typing import NamedTuple

from PIL import Image, ImageChops, ImageStat

SIZE = (1280, 720)
FALL = (510, 430, 690, 620)
CITY_BESIDE = (60, 200, 380, 330)

# At most this between two pictures of one camera, in the city beside the fall.
SAME_CAMERA_MAX = 1.0
# At most this between two pictures of the same water.
SAME_WATER_MAX = 0.5
# At least this between the real fall and today's, and between two moments of moving water.
OTHER_WATER_MIN = 4.0
MOVING_WATER_MIN = 1.0

STANDS = "Home waterfall: stands"
GAP = "Home waterfall: today's fall, until the real one can be drawn again"
TODAYS_FALL = "Home waterfall: today's fall, for "
NO_MAPS = "Home waterfall: today's fall, for the real one has no maps: "
ROW = "Home real waterfall: "
UNKNOWN_VALUE = 'the Real waterfall value "wild" is not on or off; it counts as off'
BATTLE = "Battle shown after "
HOME_SHOWN = "Home shown after "
CITY_READY = "Home: new city ready"
PEAK = re.compile(r"graphics memory moment=quit peak_mib=(\d+)")
# The level is in capitals: window systems warn of an "error" that harms nothing.
BROKEN = re.compile(
    r"(?-i:\bERROR\b)|panicked at|device lost|wgpu (?:validation )?error|loading cover expired", re.IGNORECASE)


class WaterfallCheckFailed(Exception):
    pass


class Difference(NamedTuple):
    """The mean difference of two pictures at the fall and in the city beside it."""

    fall: float
    beside: float


def require(holds, message):
    if not holds:
        raise WaterfallCheckFailed(message)


class Run:
    """The evidence of one case."""

    def __init__(self, playtest, case):
        self.case = case
        self.folder = playtest / f"walk-home-waterfall-{case}"
        self.lines = (self.folder / "game.log").read_text(encoding="utf-8", errors="replace").splitlines()

    def having(self, text):
        return [line for line in self.lines if text in line]

    def picture(self, shot):
        path = self.folder / f"home-waterfall-{self.case}-{shot}.png"
        with Image.open(path, formats=("PNG",)) as image:
            rgb = image.convert("RGB")
        require(rgb.size == SIZE, f"{path} is {rgb.size}, not {SIZE}")
        require(not rgb.getcolors(1), f"{path} is blank")
        return rgb


def mean_difference(first, second, box):
    difference = ImageChops.difference(first.crop(box), second.crop(box))
    return sum(ImageStat.Stat(difference).mean) / 3


def compared(first_run, first_shot, second_run, second_shot):
    """The difference of two pictures that one camera took."""
    first, second = first_run.picture(first_shot), second_run.picture(second_shot)
    difference = Difference(*(mean_difference(first, second, box) for box in (FALL, CITY_BESIDE)))
    names = f"{first_run.case}/{first_shot} and {second_run.case}/{second_shot}"
    print(f"home-waterfall: {names} differ by {difference.fall:.2f} at the fall"
          f" and {difference.beside:.2f} beside it")
    require(difference.beside <= SAME_CAMERA_MAX, f"HOLD: the two cameras of {names} differ")
    return difference


def check_sound(run):
    broken = [line for line in run.lines if BROKEN.search(line)]
    require(not broken, f"an error in the log: {broken[:1]}")
    given_up = [line for line in run.having(TODAYS_FALL) if NO_MAPS not in line]
    require(not given_up, f"the waterfall was given up: {given_up[:1]}")
    require(run.having(CITY_READY), "the city never stood")


def report_memory(run):
    peaks = [int(found[1]) for found in map(PEAK.search, run.lines) if found]
    print(f"home-waterfall: {run.case}: peak graphics memory {peaks[-1] if peaks else 'not logged'} MiB")


def check_the_cover_waited(run):
    first = next((line for line in run.lines if STANDS in line or HOME_SHOWN in line), "")
    require(STANDS in first, "Home was shown before the real fall stood")


def check_choices(run, expected):
    choices = [line.partition(ROW)[2] for line in run.having(ROW)]
    require(choices == expected, f"expected the row to go {expected}, saw {choices}")


def check_rows(run, _others):
    check_choices(run, ["On", "Off", "On"])
    require(len(run.having(STANDS)) == 2, "the fall did not stand once for each On")
    require(not run.having(GAP), "the fall gave way while the row was On")
    check_the_cover_waited(run)
    held = compared(run, "on", run, "held")
    require(held.fall <= SAME_WATER_MAX, "the water moved under Reduce Motion")
    switched = compared(run, "on", run, "off")
    require(switched.fall >= OTHER_WATER_MIN, "Off shows the same fall as On")
    again = compared(run, "on", run, "on-again")
    require(again.fall <= SAME_WATER_MAX, "On again is not On as before")


def check_changes(run, _others):
    check_choices(run, ["On"])
    battle = next((at for at, line in enumerate(run.lines) if BATTLE in line), None)
    require(battle is not None, "the battle was never shown")
    at_home = run.lines[:battle]
    require(not any(GAP in line for line in at_home), "the real fall gave way before the battle")
    told = run.having(STANDS) + run.having(GAP)
    require(told, "the fall never stood")
    last = next(line for line in reversed(run.lines) if line in told)
    require(STANDS in last, "the real fall did not come back")
    check_the_cover_waited(run)
    for shot in ("sky-off", "ultra", "taa", "scaled", "home-again"):
        run.picture(shot)
    back = compared(run, "before", run, "sky-back")
    require(back.fall <= SAME_WATER_MAX, "the fall is not the same after the sky came back")


def check_zoom(run, _others):
    warnings = len(run.having(UNKNOWN_VALUE))
    require(warnings == 1, f"expected one warning of the unknown value, saw {warnings}")
    require(len(run.having(STANDS)) == 1 and not run.having(GAP), "the fall did not stand throughout")
    check_choices(run, ["Off", "On"])
    order = [token for line in run.lines for token in (ROW + "Off", HOME_SHOWN, ROW + "On", STANDS)
             if token in line]
    require(order == [ROW + "Off", HOME_SHOWN, ROW + "On", STANDS],
            "the 4 GB fall did not wait until On was applied")
    moments = compared(run, "at93-a", run, "at93-b")
    require(moments.fall >= MOVING_WATER_MIN, "the water does not move")
    for shot in ("at75", "at21", "at17", "at5"):
        run.picture(shot)


def check_without_maps(run, others):
    require(len(run.having(NO_MAPS)) == 1, "the log does not say once that the maps are missing")
    require(not run.having(ROW), "the row was offered without maps")
    require(not run.having(STANDS), "the real fall stood without maps")
    run.picture("no-row")
    if "rows" in others:
        same = compared(others["rows"], "off", run, "today")
        require(same.fall <= SAME_WATER_MAX, "Off is not the fall of a city without the maps")
    else:
        run.picture("today")


CHECKS = {"rows": check_rows, "changes": check_changes, "zoom": check_zoom, "without-maps": check_without_maps}


def failures(playtest, cases):
    """What is wrong with the cases, a line each. Prints every number on the way."""
    found, runs = [], {}
    for case in cases:
        try:
            runs[case] = Run(playtest, case)
            report_memory(runs[case])
            check_sound(runs[case])
        except (OSError, WaterfallCheckFailed) as error:
            found.append(f"{case}: {error}")
    for case, run in runs.items():
        try:
            CHECKS[case](run, runs)
        except (OSError, WaterfallCheckFailed) as error:
            found.append(f"{case}: {error}")
    return found


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("playtest", type=Path)
    parser.add_argument("cases", nargs="+", choices=CHECKS, metavar="CASE")
    args = parser.parse_args(argv)
    found = failures(args.playtest, args.cases)
    if found:
        sys.exit("\n".join(f"home-waterfall: {line}" for line in found))
    print(f"home-waterfall: {', '.join(args.cases)} passed. Look at the pictures.")


if __name__ == "__main__":
    main(sys.argv[1:])

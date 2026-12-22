"""Check a walk's game log for the label fan's own count (design 2026-12-21-city-label-fan).

With --agent-playtest the game logs one line each time the fan's count changes:
    Labels fanned: shown=<n> hidden=<n> overlaps=<n> far=<n>
`shown` chips found a spot, `hidden` labels had an anchor in the picture but no free spot,
`overlaps` counts shown chips overlapping another chip or a kept-off HUD rectangle (zero unless the
fan is wrong), and `far` counts chips the fallback put past the 160 px travel cap.

The check fails unless the log has such a line, every line says hidden=0 and overlaps=0, and at
least one line shows EXPECT_SHOWN names or more: the walk's widest view must show them all. It
reports the most chips past the cap, which the design allows when nothing nearer is free.
With --after TEXT only the fan lines after the last log line ending in TEXT are judged, for a
walk whose earlier steps leave a window over the Table on purpose.
It reads the game's own count at the fan's targets, so it does not see what a picture shows, a
gliding chip included. Live Home's F1 hides the names after the fan has counted them, and `shown`
includes the district names that F2 has not brought yet. Look at the pictures.

python3 -B tools/check_label_fan.py GAME_LOG --expect-shown N [--after TEXT]
"""

import argparse
from pathlib import Path
import re
import sys

LINE = re.compile(r"Labels fanned: shown=(\d+) hidden=(\d+) overlaps=(\d+) far=(\d+)$")


class FanCheckFailed(Exception):
    pass


def counts(log_text):
    """(shown, hidden, overlaps, far) of every fan line, in log order."""
    return [tuple(map(int, match.groups()))
            for match in map(LINE.search, log_text.splitlines()) if match]


def after(log_text, marker):
    """The log after its last line that ends in `marker`."""
    lines = log_text.splitlines()
    marks = [index for index, line in enumerate(lines) if line.endswith(marker)]
    if not marks:
        raise FanCheckFailed(f"no line ending in {marker!r}")
    return "\n".join(lines[marks[-1] + 1:])


def check(log_text, expect_shown, marker=None):
    lines = counts(log_text if marker is None else after(log_text, marker))
    if not lines:
        raise FanCheckFailed("no 'Labels fanned' line: was the walk run with --agent-playtest?")
    for shown, hidden, overlaps, _ in lines:
        if hidden or overlaps:
            raise FanCheckFailed(
                f"the fan left labels without a spot or chips overlapping: "
                f"shown={shown} hidden={hidden} overlaps={overlaps}"
            )
    most = max(shown for shown, _, _, _ in lines)
    if most < expect_shown:
        raise FanCheckFailed(f"at most {most} labels shown, expected at least {expect_shown}")
    far = max(far for _, _, _, far in lines)
    return (f"label fan: {len(lines)} counts, at most {most} shown, none hidden or overlapping, "
            f"at most {far} past the travel cap")


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("log", type=Path)
    parser.add_argument("--expect-shown", type=int, required=True)
    parser.add_argument("--after", metavar="TEXT")
    args = parser.parse_args(argv)
    try:
        print(check(args.log.read_text(errors="replace"), args.expect_shown, args.after))
    except (OSError, FanCheckFailed) as error:
        sys.exit(f"{args.log}: {error}")


if __name__ == "__main__":
    main(sys.argv[1:])

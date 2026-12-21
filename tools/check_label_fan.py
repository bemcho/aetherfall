"""Check a walk's game log for the label fan's own count (design 2026-12-21-city-label-fan).

With --agent-playtest the game logs one line each time the fan's count changes:
    Labels fanned: shown=<n> hidden=<n> overlaps=<n>
`shown` chips found a spot, `hidden` labels had an anchor in the picture but no free spot, and
`overlaps` counts shown chips touching another chip or a HUD window (zero unless the fan is wrong).

The check fails unless the log has such a line, every line says hidden=0 and overlaps=0, and at
least one line shows EXPECT_SHOWN names or more: the walk's widest view must show them all.
It reads the game's own count, so it does not see what a picture shows; look at the pictures.

python3 -B tools/check_label_fan.py GAME_LOG --expect-shown N
"""

import argparse
from pathlib import Path
import re
import sys

LINE = re.compile(r"Labels fanned: shown=(\d+) hidden=(\d+) overlaps=(\d+)$")


class FanCheckFailed(Exception):
    pass


def counts(log_text):
    """(shown, hidden, overlaps) of every fan line, in log order."""
    return [tuple(map(int, match.groups()))
            for match in map(LINE.search, log_text.splitlines()) if match]


def check(log_text, expect_shown):
    lines = counts(log_text)
    if not lines:
        raise FanCheckFailed("no 'Labels fanned' line: was the walk run with --agent-playtest?")
    for shown, hidden, overlaps in lines:
        if hidden or overlaps:
            raise FanCheckFailed(
                f"the fan left labels without a spot or chips touching: "
                f"shown={shown} hidden={hidden} overlaps={overlaps}"
            )
    most = max(shown for shown, _, _ in lines)
    if most < expect_shown:
        raise FanCheckFailed(f"at most {most} labels shown, expected at least {expect_shown}")
    return f"label fan: {len(lines)} counts, at most {most} shown, none hidden or touching"


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("log", type=Path)
    parser.add_argument("--expect-shown", type=int, required=True)
    args = parser.parse_args(argv)
    try:
        print(check(args.log.read_text(errors="replace"), args.expect_shown))
    except (OSError, FanCheckFailed) as error:
        sys.exit(f"{args.log}: {error}")


if __name__ == "__main__":
    main(sys.argv[1:])

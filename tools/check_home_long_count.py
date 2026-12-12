"""Check the M10 Long Count walk events and final hash against its fixture."""

import argparse
from pathlib import Path
import re
import sys


END_TICK = 2400
REQUIRED_MESSAGES = (
    "Home 960: TrialHeld { project: ProjectId(2) }",
    "Home 2340: ProjectDone { project: ProjectId(1), job: MendingNets }",
    'Home 2340: ProjectDone { project: ProjectId(2), job: Research { discovery: "PLA-2c" } }',
    f"Home replay done {END_TICK}",
)
TICK = r"([1-9][0-9]*)"
DIGEST = r"([0-9a-f]{16})"
FIXTURE_HASH = re.compile(rf"{TICK} {DIGEST}")
LOG_HASH = re.compile(rf"Home {TICK} hash {DIGEST}")
ANSI_COLOR = re.compile(r"\x1b\[[0-9;]*m")

# Locate evidence after an optional logging prefix. Recognize incomplete records
# too, so a valid record elsewhere cannot hide a malformed one.
EVIDENCE_START = re.compile(
    r"\bHome[ \t]+(?:replay[ \t]+done"
    r"|[^ \t:]*[ \t:]*\b(?:TrialHeld|ProjectDone|(?P<hash>hash)))\b"
)


def expected_hash(path):
    with path.open(encoding="utf-8") as fixture:
        if not re.fullmatch(r"layout [1-9][0-9]*", fixture.readline().rstrip("\n")):
            raise ValueError(f"{path}:1: expected layout <version>")

        last_tick = 0
        digest = None
        for number, line in enumerate(fixture, start=2):
            row = FIXTURE_HASH.fullmatch(line.rstrip("\n"))
            if row is None:
                raise ValueError(f"{path}:{number}: expected <tick> <16 lowercase hex digits>")
            tick = int(row[1])
            if tick <= last_tick:
                raise ValueError(f"{path}:{number}: duplicate or out-of-order hash tick {tick}")
            last_tick, digest = tick, row[2]

    if last_tick != END_TICK:
        raise ValueError(f"{path}: expected the final hash at tick {END_TICK}")
    return digest


def check_log(path, expected):
    seen = set()
    last_tick = 0
    digest = None
    with path.open(encoding="utf-8") as log:
        for number, line in enumerate(log, start=1):
            line = ANSI_COLOR.sub("", line.rstrip("\n"))
            start = EVIDENCE_START.search(line)
            if start is None:
                continue
            message = line[start.start():]
            if start["hash"] is not None:
                row = LOG_HASH.fullmatch(message)
                if row is None:
                    raise ValueError(f"{path}:{number}: malformed Home hash: {message!r}")
                tick = int(row[1])
                if tick <= last_tick:
                    raise ValueError(f"{path}:{number}: duplicate or out-of-order hash tick {tick}")
                last_tick, digest = tick, row[2]
                continue
            if message not in REQUIRED_MESSAGES:
                raise ValueError(f"{path}:{number}: unexpected Home evidence: {message!r}")
            if message in seen:
                raise ValueError(f"{path}:{number}: duplicate Home evidence: {message}")
            seen.add(message)

    for message in REQUIRED_MESSAGES:
        if message not in seen:
            raise ValueError(f"{path}: missing Home evidence: {message}")
    if last_tick != END_TICK:
        raise ValueError(f"{path}: expected the final Home hash at tick {END_TICK}")
    if digest != expected:
        raise ValueError(f"{path}: tick {END_TICK} hash mismatch (expected {expected}, got {digest})")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("game_log", metavar="GAME_LOG", type=Path)
    parser.add_argument("hashes", metavar="HASHES", type=Path)
    args = parser.parse_args()
    try:
        digest = expected_hash(args.hashes)
        check_log(args.game_log, digest)
    except (OSError, ValueError) as error:
        print(f"home-long-count: {error}", file=sys.stderr)
        return 1
    print(f"home-long-count: replay evidence OK (tick {END_TICK}, hash {digest})")
    return 0


if __name__ == "__main__":
    sys.exit(main())

r"""Compare saved Shell-mode replay hashes offline.

First verify the reference with
`af-headless replay fight.log --hashes fight.hashes --until TICK`.
Compare the verified companion with independent captures of that log from
the same game and data revision.

    python3 tools/check_soldier_replay.py --end-tick TICK fight.hashes \
        full.hashes animated.hashes capsule.hashes

For files retained by the Shell fight workflow, use
`sh tools/walk_shell_fight.sh compare TICK` in the queue environment. It
verifies the shots take with af-headless and requires all three mode companions
under the snapshot's target/playtest directory.

Set TICK to the intended last completed checkpoint, after the final loss.
Set it independently of the files so a common truncated prefix fails.
The default window starts at tick 0 and uses battle's 40-tick cadence.
Pass --start-tick and --cadence for a different recorded setup.

The reference and per-mode --record companions use `layout N` followed by
one `<tick> <16 hex digits>` row per checkpoint. Hash text must match exactly.
Replay with --record pointed at a fresh log path for each mode.
Each input must be a separate file. Aliases of the same file are rejected.

A capture with a .csv suffix may use the game's --trace-frames output.
The tick and state_hash columns supply the hashes, and the other columns
are ignored. Every checkpoint must be present, including the end tick.
Repeated render samples at any tick must agree and ticks may never go back.
CSV captures may sample different ticks between checkpoints. Their hashes
must match at every tick they share.
The CSV carries no layout ID, so use the same build. Prefer the --record
companion for full sequences when several sim steps can land in one frame.
The companion records cadence ticks only. A CSV can also detect steps past
the end tick between checkpoints.
"""

import argparse
import csv
import re
from itertools import zip_longest
from os import fstat
from pathlib import Path


def u32(text):
    if not re.fullmatch(r"[0-9]{1,10}", text) or int(text) > 2**32 - 1:
        raise ValueError(f"expected an unsigned 32-bit integer, got {text!r}")
    return int(text)


def hash_row(tick, hash_text):
    if not re.fullmatch(r"[0-9a-fA-F]{16}", hash_text):
        raise ValueError("expected 16 hex digits for the hash")
    return u32(tick), hash_text


def read_layout(source):
    heading, _, version = source.readline().rstrip("\r\n").partition(" ")
    if heading == "layout":
        try:
            return u32(version)
        except ValueError:
            pass
    raise ValueError("line 1: expected layout <version>")


def hash_rows(source):
    for line_number, line in enumerate(source, start=2):
        tick, _, hash_text = line.rstrip("\r\n").partition(" ")
        try:
            yield hash_row(tick, hash_text)
        except ValueError as error:
            raise ValueError(
                f"line {line_number}: expected <tick> <16 hex digits>"
            ) from error


def frame_checkpoints(source, start, end, cadence, non_checkpoints):
    reader = csv.reader(source, strict=True)
    header = next(reader, [])
    if len(set(header)) != len(header):
        raise ValueError("CSV header has a duplicate column")
    if "tick" not in header or "state_hash" not in header:
        raise ValueError("CSV header must contain tick and state_hash columns")
    tick_column, hash_column = header.index("tick"), header.index("state_hash")
    previous_tick, previous_hash = None, None
    for row in reader:
        try:
            if len(row) != len(header):
                raise ValueError("wrong number of columns")
            tick, hash_text = hash_row(row[tick_column], row[hash_column])
            if not start <= tick <= end:
                raise ValueError(f"tick {tick} is outside replay window {start}..{end}")
            if previous_tick is not None and tick < previous_tick:
                raise ValueError(f"tick {tick} follows tick {previous_tick}")
            if tick == previous_tick:
                if hash_text != previous_hash:
                    raise ValueError(f"conflicting hashes at tick {tick}")
                continue
        except ValueError as error:
            raise ValueError(f"CSV line {reader.line_num}: {error}") from error
        previous_tick, previous_hash = tick, hash_text
        if tick > start and tick % cadence == 0:
            yield tick, hash_text
        else:
            non_checkpoints[tick] = hash_text


def read_capture(path, start, end, cadence, *, seen_files, expected_layout=None):
    non_checkpoints = {}
    try:
        with path.open(encoding="utf-8", newline="") as source:
            metadata = fstat(source.fileno())
            identity = (metadata.st_dev, metadata.st_ino)
            if identity in seen_files:
                raise ValueError(f"reuses the same file as {seen_files[identity]}")
            seen_files[identity] = path

            if expected_layout is not None and path.suffix == ".csv":
                layout = expected_layout
                rows = frame_checkpoints(source, start, end, cadence, non_checkpoints)
            else:
                layout = read_layout(source)
                if expected_layout is not None and layout != expected_layout:
                    raise ValueError(f"layout mismatch: expected {expected_layout}, got {layout}")
                rows = hash_rows(source)

            first = (start // cadence + 1) * cadence
            hashes = []
            for expected, row in zip_longest(range(first, end + 1, cadence), rows):
                if row is None:
                    raise ValueError(f"missing hash at tick {expected} (capture ended early)")
                tick, hash_text = row
                if expected is None or tick < expected:
                    raise ValueError(f"unexpected hash at tick {tick}")
                if tick > expected:
                    raise ValueError(f"missing hash at tick {expected} (next tick is {tick})")
                hashes.append((tick, hash_text))
    except (OSError, ValueError, csv.Error) as error:
        raise ValueError(f"{path}: {error}") from error
    return layout, hashes, non_checkpoints


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("--start-tick", type=u32, default=0, help="recorded scenario start tick")
    parser.add_argument(
        "--end-tick", type=u32, required=True, help="intended final checkpoint tick"
    )
    parser.add_argument("--cadence", type=u32, default=40, help="hash interval in simulation ticks")
    parser.add_argument("reference", type=Path, help="headless-verified .hashes companion")
    parser.add_argument("capture", type=Path, nargs="+", help="per-mode .hashes or .csv captures")
    args = parser.parse_args()
    if not args.cadence:
        parser.error("--cadence must be positive")
    if args.end_tick <= args.start_tick or args.end_tick % args.cadence:
        parser.error("--end-tick must follow --start-tick and be a multiple of --cadence")

    window = (args.start_tick, args.end_tick, args.cadence)
    seen_files = {}
    seen_samples = {}
    try:
        layout, reference, _ = read_capture(args.reference, *window, seen_files=seen_files)
        for path in args.capture:
            _, capture, non_checkpoints = read_capture(
                path, *window, seen_files=seen_files, expected_layout=layout
            )
            for (tick, expected), (_, actual) in zip(reference, capture, strict=True):
                if actual != expected:
                    raise ValueError(
                        f"{path}: hash mismatch at tick {tick}: expected {expected}, got {actual}"
                    )
            for tick, actual in non_checkpoints.items():
                expected, earlier_path = seen_samples.setdefault(tick, (actual, path))
                if actual != expected:
                    raise ValueError(
                        f"{path}: hash mismatch at tick {tick}: "
                        f"expected {expected} from {earlier_path}, got {actual}"
                    )
    except ValueError as error:
        parser.exit(1, f"{error}\n")
    print(
        f"Replay hashes match across {len(args.capture)} captures "
        f"({len(reference)} checkpoints through tick {args.end_tick}, layout {layout})."
    )


if __name__ == "__main__":
    main()

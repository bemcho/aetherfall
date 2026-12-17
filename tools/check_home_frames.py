"""Check that a --trace-frames file holds a played Home Month, and print its frame and GPU times."""

import argparse
import csv
import math
from pathlib import Path
from statistics import median
import sys


# About five seconds of play in the queue, where a frame takes about 50 ms.
MIN_ROWS = 100
# The start card holds the clock at tick 1 until Begin, so only a later tick shows a running Month.
START_CARD_TICK = 1


def read_rows(path):
    with path.open(encoding="utf-8", newline="") as trace:
        return list(csv.DictReader(trace))


def check_rows(rows):
    if len(rows) < MIN_ROWS:
        raise ValueError(f"{len(rows)} rows, expected at least {MIN_ROWS}")
    if not any(row["gpu_ms"] for row in rows):
        raise ValueError("no row has a graphics time")
    last_tick = int(rows[-1]["tick"])
    if last_tick <= START_CARD_TICK:
        raise ValueError(f"the Month did not run: the last tick is {last_tick}")


def frame_times_ms(rows):
    """The trace has no frame-time column: a frame lasts from its row to the next one."""
    elapsed = [float(row["elapsed_s"]) for row in rows]
    return [(after - before) * 1000 for before, after in zip(elapsed, elapsed[1:])]


def gpu_times_ms(rows):
    return [float(row["gpu_ms"]) for row in rows if row["gpu_ms"]]


def percentile_95(values):
    return sorted(values)[math.ceil(len(values) * 95 / 100) - 1]


def describe(name, values):
    return f"{name} ms median {median(values):.2f} p95 {percentile_95(values):.2f}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trace", metavar="FRAMES_CSV", type=Path)
    path = parser.parse_args().trace
    try:
        rows = read_rows(path)
        check_rows(rows)
        frame = describe("frame", frame_times_ms(rows))
        gpu = describe("gpu", gpu_times_ms(rows))
    except KeyError as error:
        print(f"home-frames: {path}: no column {error}", file=sys.stderr)
        return 1
    except (OSError, ValueError) as error:
        print(f"home-frames: {path}: {error}", file=sys.stderr)
        return 1
    print(f"home-frames: rows {len(rows)}, {frame}, {gpu}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

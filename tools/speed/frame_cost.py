"""Join opt-in CPU-side timings to the main trace by source frame number.

Rendering overlaps the next game update. Neither the order nor the timestamp
of messages in game.log identifies the matching row in frames.csv.
"""

import csv
import re
from statistics import median

from check_home_frames import describe


STAGES = ("update", "post", "handoff", "extract", "prepare", "window", "queue",
          "graph", "submit", "tail")
LINE = re.compile(r"frame_cost: Frame (\d+) ns: " + " ".join(
    rf"{stage}=(\d+)" for stage in STAGES
) + r"\s*$")


def read_costs(log):
    """Elapsed milliseconds between consecutive markers, indexed by source frame."""
    costs = {}
    for line in log:
        match = LINE.search(line)
        if not match:
            continue
        frame = int(match[1])
        if frame in costs:
            raise ValueError(f"duplicate stage timing for frame {frame}")
        stages = dict(zip(STAGES, (int(ns) / 1e6 for ns in match.groups()[1:])))
        stages["main"] = stages["update"] + stages["post"]
        stages["render_to_submit"] = sum(stages[name] for name in
                                         ("prepare", "window", "queue", "graph", "submit"))
        stages["start_to_submit"] = sum(stages[name] for name in STAGES if name != "tail")
        costs[frame] = stages
    return costs


def joined_frames(folder):
    with (folder / "game.log").open(encoding="utf-8") as log:
        costs = read_costs(log)
    with (folder / "frames.csv").open(newline="", encoding="utf-8") as frames:
        for row in csv.DictReader(frames):
            frame = int(row["frame_index"])
            yield frame, float(row["elapsed_s"]), costs.get(frame)


def print_costs(label, frames, trace, scene):
    samples = []
    for frame, elapsed, cost in frames:
        if scene.first_s <= trace.start_s + elapsed <= scene.last_s:
            if cost is None:
                raise SystemExit(f"{label}: missing stage timing for frame {frame} in {scene.name}")
            samples.append(cost)
    if not samples:
        raise SystemExit(f"{label}: no frames in {scene.name}")
    print(f"{label}: {scene.name} CPU-side elapsed time over {len(samples)} frames")
    for name in ("main", "handoff", "extract", "render_to_submit", "start_to_submit", "tail"):
        print(f"  {describe(name, [row[name] for row in samples])}")
    breakdown = " ".join(f"{key}={median(s[key] for s in samples):.2f}" for key in STAGES)
    print(f"  stage medians (ms) {breakdown}")


def write_csv(frames, output):
    """Keep the original trace schema. A frame missing its render sample has blank costs."""
    columns = (*STAGES, "main", "render_to_submit", "start_to_submit")
    writer = csv.writer(output)
    writer.writerow(["frame_index", "elapsed_s", *(f"{name}_ms" for name in columns)])
    for frame, elapsed, cost in frames:
        values = [f"{cost[name]:.6f}" if cost else "" for name in columns]
        writer.writerow([frame, elapsed, *values])


if __name__ == "__main__":
    import argparse
    from pathlib import Path
    import sys

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="folder containing frames.csv and game.log")
    args = parser.parse_args()
    try:
        frames = list(joined_frames(args.folder))
        if not any(cost for _, _, cost in frames):
            parser.error("no timings found, run with NO_COLOR=1 RUST_LOG=frame_cost=debug and --trace-frames")
        write_csv(frames, sys.stdout)
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))

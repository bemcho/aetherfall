"""What a measurement without a budget prints for one scene of a traced run: the median gpu_ms,
the card's graphics clock and its memory. None of the figures is judged."""

import csv
import sys
from statistics import median
from typing import NamedTuple

from card import between, card_samples


class Trace(NamedTuple):
    """The frames of a run, placed in wall clock time."""
    start_s: float
    end_s: float
    gpu_times: list  # (taken_s, gpu_ms) of each frame that has a graphics time


class Scene(NamedTuple):
    name: str
    first_s: float
    last_s: float


def read_trace(label, folder):
    """The game writes the trace's last row as it quits, so the file's time is the game's end.
    Before the game starts, the walker may wait for the card."""
    path = folder / "frames.csv"
    if not path.is_file():
        sys.exit(f"{label}: no frame trace at {path}")
    with path.open(encoding="utf-8", newline="") as rows:
        frames = list(csv.DictReader(rows))
    if not frames:
        sys.exit(f"{label}: no frames in {path}")
    end_s = path.stat().st_mtime
    start_s = end_s - float(frames[-1]["elapsed_s"])
    gpu_times = [(start_s + float(row["elapsed_s"]), float(row["gpu_ms"]))
                 for row in frames if row["gpu_ms"]]
    return Trace(start_s, end_s, gpu_times)


def print_scene(label, folder, trace, scene):
    times = [gpu_ms for taken_s, gpu_ms in trace.gpu_times
             if scene.first_s <= taken_s <= scene.last_s]
    if not times:
        sys.exit(f"{label}: no gpu_ms in {scene.name}")
    samples = card_samples(folder / "card.csv")
    clocks = [sample.graphics_mhz for sample in between(samples, scene.first_s, scene.last_s)]
    if not clocks:
        sys.exit(f"{label}: no graphics clock in {scene.name}")
    before = [sample.used_mib for sample in samples if sample.taken_s < trace.start_s]
    during = [sample.used_mib for sample in between(samples, trace.start_s, trace.end_s)]
    print(f"{label}: median gpu_ms {median(times):.2f} over {len(times)} frames of {scene.name}")
    print(f"{label}: graphics clock {min(clocks)} to {max(clocks)} MHz, "
          f"median {median(clocks):.0f}, over {len(clocks)} samples of {scene.name}")
    print(f"{label}: memory of the whole card at most {max(during)} MiB, "
          f"{before[-1] if before else 'unknown'} before the game (other programs included)")

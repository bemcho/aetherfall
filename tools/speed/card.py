"""The log of the card's clocks and memory that speed.sh records: one line a sample, without a
header, as timestamp, graphics clock, memory clock, memory used. Run with a log's path, it
prints what the log says of the whole run."""

from datetime import datetime
from pathlib import Path
from statistics import median
import sys
from typing import NamedTuple


class CardSample(NamedTuple):
    taken_s: float
    graphics_mhz: int
    memory_mhz: int
    used_mib: int


def card_samples(path):
    """Each whole line of the log; a line that is cut short or holds no numbers is left out. Empty
    without the file."""
    if not path.is_file():
        return []
    samples = []
    for line in path.read_text().splitlines(keepends=True):
        fields = [field.strip() for field in line.split(",")]
        if len(fields) == 4 and line.endswith("\n") and all(field.isdigit() for field in fields[1:]):
            taken = datetime.strptime(fields[0], "%Y/%m/%d %H:%M:%S.%f").timestamp()
            samples.append(CardSample(taken, *map(int, fields[1:])))
    return samples


def between(samples, first_s, last_s):
    return [sample for sample in samples if first_s <= sample.taken_s <= last_s]


def clock_range(samples):
    """The graphics clock as lowest/median/highest."""
    if not samples:
        return "not sampled"
    clocks = [sample.graphics_mhz for sample in samples]
    return f"{min(clocks)}/{median(clocks):.0f}/{max(clocks)}"


def describe(samples):
    """The clock and the memory of a whole run, to stand beside its GPU times."""
    if not samples:
        return "card not sampled"
    return (f"graphics clock MHz lowest/median/highest {clock_range(samples)}, card memory median"
            f" {median(sample.used_mib for sample in samples):.0f} MiB (whole card, other programs included)")


if __name__ == "__main__":
    print(describe(card_samples(Path(sys.argv[1]))))

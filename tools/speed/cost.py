"""Report what a feature costs, from timed runs on live Home at 2560x1440.

A cost is reported and never judged (owner, 22/12/2026). A measurement still fails when a run is
broken or is not what it says, since a cost from such a run would be a lie, whoever reads it.

A view's times are those of the frames before its still, taken after the view has been held."""

import csv
import math
import re
import sys
from statistics import StatisticsError, correlation, fmean, median
from typing import NamedTuple

from PIL import Image, ImageChops, ImageFilter

from card import between, card_samples, clock_range

NOMINAL_BOOST_MHZ = 2572  # the card's nominal boost, the clock the converted cost is at
CLOCK_SPREAD_MAX = 0.03
OFF_DIFFERENCE_MAX_MS = 0.3
MIN_FRAMES = 20
WINDOW_SIZE = "2560x1440"
# A run's camera is told by the picture's fine detail: the picture less its blur, which drops
# brightness, haze and soft smoke. In the weather walk's kept stills, one camera shares 0.98 to
# 1.00 of it, another distance under 0.05, and one camera under two lights 0.31 to 0.82. Both bars
# are lower than that walk's, as a feature that redraws surfaces or fills the screen takes detail
# away: they are not yet measured on these views.
DETAIL_WIDTH = 1280
DETAIL_BLUR_PX = 4
SAME_CAMERA_MIN = 0.3
SAME_CAMERA_ACROSS_LIGHTS_MIN = 0.15
# A feature that is drawn changes this share of a still's pixels by more than these levels.
DRAWN_SHARE_MIN = 0.01
DRAWN_LEVELS = 4

GAME_ERROR = re.compile(
    r"(?-i:\bERROR\b)|panicked at|device lost|wgpu (?:validation )?error|out ?of ?memory"
    r"|loading cover expired|city unavailable", re.I)


class BrokenRun(ValueError):
    """A run that is broken or is not what it says."""


class Window(NamedTuple):
    """The span of a view's timed frames, which ends shortly before its still."""

    length_s: float
    end_before_still_s: float


class Timed(NamedTuple):
    median_ms: float
    card: list  # the card's samples over the view's frames


class Cost(NamedTuple):
    """One line a view: what a quality costs over the runs with the feature off."""

    title: str
    quality: str
    run: str
    off_runs: tuple


def check_log(path, golden_light):
    """What every timed run's log must say: no fault, the window's size, the light it was timed in."""
    text = path.read_text(encoding="utf-8", errors="replace")
    fault = GAME_ERROR.search(text)
    if fault:
        raise BrokenRun(f"unexpected {fault[0]} in the game log")
    if not re.search(r"Agent playtest quit shortcut: F12$", text, re.M):
        raise BrokenRun("no F12 quit contract in the game log")
    if f"window={WINDOW_SIZE}" not in text:
        raise BrokenRun(f"no {WINDOW_SIZE} window")
    if golden_light:
        required = ("Home golden light: On", "City look antialiasing: Taa", "City look TAA pass drawn")
        forbidden = ("Home golden light: Off",)
    else:
        required = ("Home golden light: Off",)
        forbidden = ("Home golden light: On", "City look antialiasing:", "City look TAA pass drawn")
    for line in required:
        if line not in text:
            raise BrokenRun(f"no '{line}' line in the game log")
    for line in forbidden:
        if line in text:
            raise BrokenRun(f"a '{line}' line in the game log")


def traced_frames(path):
    """The wall-clock time and GPU time of each frame that has one. The game writes the trace's last
    row as it quits, so the file's time places its seconds."""
    with path.open(encoding="utf-8", newline="") as trace:
        rows = list(csv.DictReader(trace))
    if not rows:
        raise BrokenRun(f"no frames in {path}")
    start_s = path.stat().st_mtime - float(rows[-1]["elapsed_s"])
    return [(start_s + float(row["elapsed_s"]), float(row["gpu_ms"])) for row in rows if row["gpu_ms"]]


def timed_view(folder, still, window):
    """The GPU time and the card's samples of the frames before `still` in the run of `folder`."""
    last_s = still.stat().st_mtime - window.end_before_still_s
    first_s = last_s - window.length_s
    times = [ms for taken_s, ms in traced_frames(folder / "frames.csv") if first_s <= taken_s <= last_s]
    if len(times) < MIN_FRAMES:
        raise BrokenRun(f"{still.name}: {len(times)} frames with a GPU time, fewer than {MIN_FRAMES}")
    return Timed(median(times), between(card_samples(folder / "card.csv"), first_s, last_s))


def fine_detail(path):
    with Image.open(path) as image:
        grey = image.convert("L")
    grey = grey.reduce(grey.width // DETAIL_WIDTH) if grey.width >= DETAIL_WIDTH else grey
    return ImageChops.subtract(grey, grey.filter(ImageFilter.BoxBlur(DETAIL_BLUR_PX)), 1.0, 128).tobytes()


def check_same_camera(first, second, least):
    try:
        shared = correlation(fine_detail(first), fine_detail(second))
    except StatisticsError:
        raise BrokenRun(f"{first.name} or {second.name} holds no detail to tell the camera by") from None
    if shared < least:
        raise BrokenRun(f"{first.name} and {second.name} are not one camera: they share"
                        f" {shared:.2f} of their detail, under {least}")


def check_drawn(off, on):
    """The feature shows: the still with it differs from the still without it."""
    with Image.open(off) as without, Image.open(on) as with_it:
        difference = ImageChops.difference(without.convert("L"), with_it.convert("L"))
    changed = sum(difference.histogram()[DRAWN_LEVELS + 1:])
    if changed < DRAWN_SHARE_MIN * difference.width * difference.height:
        raise BrokenRun(f"{on.name} is not drawn: only {changed} pixels differ from {off.name}")


def card_clock(samples, window):
    """The median clocks of the window's samples; None with fewer than a sample a second."""
    if len(samples) < max(1, math.floor(window.length_s)):
        return None
    return (median(sample.graphics_mhz for sample in samples),
            median(sample.memory_mhz for sample in samples))


def unlike_clocks(clocks):
    """Why times taken at these clocks, by run name, cannot be compared; None when they can."""
    missing = [name for name, clock in clocks.items() if clock is None]
    if missing:
        return f"fewer than one clock sample a second in {', '.join(missing)}"
    graphics = [clock[0] for clock in clocks.values()]
    if round(max(graphics) / min(graphics) - 1, 6) > CLOCK_SPREAD_MAX:
        listed = ", ".join(f"{name} {clock[0]:.0f} MHz" for name, clock in clocks.items())
        return f"the graphics clocks lie more than {CLOCK_SPREAD_MAX:.0%} apart: {listed}"
    if len({clock[1] for clock in clocks.values()}) > 1:
        listed = ", ".join(f"{name} {clock[1]:.0f} MHz" for name, clock in clocks.items())
        return f"the memory clock changed its step: {listed}"
    return None


def over_off(value, off_values):
    # Rounded so that a value on a limit is not moved past it by float arithmetic.
    return round(value - fmean(off_values), 6) + 0.0


def card_memory(quality, samples, off_samples):
    if not samples or not off_samples:
        return "card memory not sampled"
    used, off_used = (median(sample.used_mib for sample in found) for found in (samples, off_samples))
    return (f"card memory Off {off_used:.0f} MiB, {quality} {used:.0f} MiB, difference"
            f" {used - off_used:+.0f} MiB (whole card, other programs included)")


def cost_line(quality, on, offs, window):
    """One view's cost of a quality over its Off runs, which are by run name."""
    off_ms = [off.median_ms for off in offs.values()]
    clocks = {name: card_clock(timed.card, window) for name, timed in {**offs, quality: on}.items()}
    reasons = [reason] if (reason := unlike_clocks(clocks)) else []
    apart = round(max(off_ms) - min(off_ms), 6)
    if apart > OFF_DIFFERENCE_MAX_MS:
        reasons.append(f"the two Off runs are {apart:.2f} ms apart, more than {OFF_DIFFERENCE_MAX_MS} ms")
    word = f"estimate ({'; '.join(reasons)})" if reasons else "measured"
    at_one_clock = "no cost at one clock"
    if None not in clocks.values():
        at_nominal = {name: timed.median_ms * clocks[name][0] / NOMINAL_BOOST_MHZ
                      for name, timed in {**offs, quality: on}.items()}
        converted = over_off(at_nominal[quality], [at_nominal[name] for name in offs])
        at_one_clock = f"cost at {NOMINAL_BOOST_MHZ} MHz {converted:.2f} ms"
    off_card = [sample for off in offs.values() for sample in off.card]
    return (f"Off {fmean(off_ms):.2f} ms, {quality} {on.median_ms:.2f} ms,"
            f" cost {over_off(on.median_ms, off_ms):.2f} ms, {word}; graphics clock MHz"
            f" lowest/median/highest: Off {clock_range(off_card)}, {quality} {clock_range(on.card)};"
            f" {at_one_clock}; {card_memory(quality, on.card, off_card)}")


class CostReport:
    """What a measurement found out about its runs, and then one line per view and cost."""

    def __init__(self, subject, window):
        self.subject = subject
        self.window = window
        self.failures = []
        self.broken = set()
        self.timed = {}

    def checking(self, run, check, *arguments):
        """Runs one check of `run`; a failed one spoils every cost that the run is part of."""
        self.checking_all((run,), check, *arguments)

    def checking_all(self, runs, check, *arguments):
        """Runs one check of what all of `runs` rest on, such as their one launch's log."""
        try:
            check(*arguments)
        except (BrokenRun, OSError, ValueError, KeyError) as error:
            self.broken.update(runs)
            self.failures.append(f"{', '.join(runs)}: {error}")

    def time(self, run, folder, stills):
        """Times `run`: `stills` holds the still of each view, by view."""
        for view, still in stills.items():
            self.checking(run, self._time_view, run, view, folder, still)

    def _time_view(self, run, view, folder, still):
        self.timed[run, view] = timed_view(folder, still, self.window)

    def finish(self, views, costs):
        """Prints the cost lines, then fails the measurement if any run was not what it says."""
        for cost in costs:
            spoilt = [run for run in (cost.run, *cost.off_runs) if run in self.broken]
            if spoilt:
                print(f"{self.subject}: cost of {cost.title} not printed: {', '.join(spoilt)} broken")
                continue
            for view in views:
                offs = {run: self.timed[run, view] for run in cost.off_runs}
                line = cost_line(cost.quality, self.timed[cost.run, view], offs, self.window)
                print(f"{self.subject}: cost {view}, {cost.title}: {line}")
        if self.failures:
            sys.exit("\n".join(f"{self.subject}: {failure}" for failure in self.failures))

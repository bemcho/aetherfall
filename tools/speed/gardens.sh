#!/usr/bin/env bash
set -eu
export LC_ALL=C
# What the Home gardens (veg-01) cost: gpu_ms, graphics memory and the loading cover's time. The
# cost is reported and never judged (owner, 22/12/2026): the measurement fails only for a run that is
# broken or is not what it says. It is no part of the playtest; run it with pwq speed.
# It sources tools/walk_home_gardens.sh for the steps, the runs and the judging code.
# The cover's time with High and with Off, at launch and on a return from battle, comes from two
# 1280x720 runs. Every timed run has a 2560x1440 window and measures the opening view (970 m) and
# the view two wheel notches nearer (636 m), windows and names hidden: Off, Low, High and Off again
# in Home's plain light, then Off and High under the golden light with TAA. A view's frames are
# those between two marks in the log, made with L while the picture stands still.
# speed.sh records the graphics clock, the memory clock and the card's memory in use twice a second.
# For each view and quality one line gives the Off time (the mean of the Off runs' medians), the
# quality's median, the cost, the graphics clocks and the cost at one clock, and ends in "measured",
# or in "estimate" with the reason; a second line gives the graphics memory. Beside each median
# stand the p10 and p90 of its run's frames, which show a second group of frames that a median
# hides. Under the golden light there is one Off run, and the line says so. A lightly loaded card
# clocks down and then needs more ms for the same work, so a cost is measured only where the
# graphics clocks lie within 3 % and the memory clock is one step.
# A timed run proves its camera and its plants by the walk's checks of its large runs, against short
# 1280x720 runs of the same quality that are made here first; those of Low and High have to show
# plants. The two plain Off runs also have to reach the same nearer view.

speed=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
. "$speed/speed.sh"
speed_require_the_card
. "$speed/../walk_home_gardens.sh"

# The 1280x720 runs that show what a timed run of each quality has to show, with the opening alone.
reference_runs() {
    local opening="$clear_table settle:opening"
    visit off "$city" off "$opening"
    visit low "$city" low "$opening"
    visit high "$city" high "$opening"
    visit bare "$releases/bare/city" high "$opening"
}

# Home's loading cover with and without the gardens, at launch and on a return from battle.
cover_runs() {
    visit off-return "$city" off "$clear_table $round_trip"
    visit high-return "$city" high "$clear_table $round_trip"
}

# A mark in the log, without a lasting change: the names come up and go again.
mark='key:L:0.1 waitlog:City\snames:\sShown:10 key:L:0.1 waitlog:City\snames:\sHidden:10'

# The seconds each view is timed. Kept runs of the large size take 54 to 88 ms a frame (median per
# run) on the private display, and a view needs MIN_FRAMES frames: about 24 of the 25 s are counted,
# which is enough up to 120 ms a frame.
view_seconds=25

# The steps that time the two views. $1 and $2 bring the opening and the nearer view to a stand and
# photograph it; each view is then timed between two marks.
timed_steps() {
    local timed="sleep:$view_seconds"
    printf '%s' "$clear_table at:$large_centre $1 $mark $timed $mark scroll:2 $2 $mark $timed $mark"
}

# A timed run: its name, the stored Gardens value and golden light, and the two views' steps. The
# walker traces every frame into frames.csv.
time_run() {
    local name=$1 stored=$2 light=$3
    local out="$base/walk-home-gardens-$name"
    local walker_options=(-f)
    mkdir -p -- "$out"
    rm -f -- "$out/frames.csv"
    speed_record_card "$out/card.csv"
    play "$name" "$city" "$stored" "$light" "$(timed_steps "$4" "$5")" "$large_size"
    speed_stop_card_log
}

# A run in plain light: its name and the stored Gardens value. The game has only just loaded when
# the opening view stands, so it warms up before it is counted.
time_plain() {
    time_run "$1" "$2" off 'settle:opening sleep:4' 'settle:nearer'
}

# The same under the golden light, where nothing settles: the waits let the camera arrive and TAA's
# history fill, and each still is taken a second before the mark, so that the capture is not timed.
time_golden() {
    time_run "$1" "$2" on 'sleep:4 shot:opening sleep:1' 'sleep:4 shot:nearer sleep:1'
}

timed_runs() {
    time_plain gpu-off off
    time_plain gpu-low low
    time_plain gpu-high high
    time_plain gpu-off-again off
    time_golden gpu-off-golden off
    time_golden gpu-high-golden high
}

main() {
    [ "$#" -eq 0 ] || fail 'the gardens measurement takes no arguments'
    enter_tree
    stage_stand_ins
    trap 'speed_stop_card_log; remove_stand_ins' EXIT
    reference_runs
    cover_runs
    timed_runs
    judge_gardens <<'PY'
import csv
from datetime import datetime
from itertools import groupby
from statistics import fmean, median, quantiles
from typing import NamedTuple

# The views a timed run measures, and the timed runs in plain and in golden light. A light's cost is
# the time of each of its other runs less the mean of its Off runs.
TIMED_VIEWS = LARGE_VIEWS
PLAIN_RUNS = {"Off": "gpu-off", "Low": "gpu-low", "High": "gpu-high", "Off again": "gpu-off-again"}
GOLDEN_RUNS = {"Off": "gpu-off-golden", "High": "gpu-high-golden"}
# The timed runs with Gardens Off; every other one is played with the gardens.
OFF_RUNS = ("Off", "Off again")
# The stored Gardens value of each timed run, which also names its 1280x720 run.
QUALITIES = {"Off": "off", "Low": "low", "High": "high", "Off again": "off"}
# Two Off runs further apart than this make a cost an estimate.
OFF_DIFFERENCE_MAX_MS = 0.3
# A timed run's "City names" lines: the table cleared, then a mark (on and off) before and after
# each view, and where among them each view's opening mark ends.
MARKS = ("Hidden",) + ("Shown", "Hidden") * 4
VIEW_OPENS_AT = {"opening": 2, "nearer": 6}
# Frames left out after the mark that opens a view and before the one that closes it.
AFTER_MARK_S = 0.5
BEFORE_MARK_S = 0.25
# A median of fewer frames is not trusted.
MIN_FRAMES = 200
# The game traces the last GPU time again while no new one comes, so one value in more frames than
# this in a row means that the timing stopped. The 1097 traces of all walks kept on 22/12/2026 hold a
# value for 31 frames at most (the gardens' timed ones for 11); 60 is under a third of MIN_FRAMES.
HELD_FRAMES_MAX = 60
# The trace's clock is tied to the log's by its first and its last frame; both have to agree.
CLOCKS_AGREE_S = 0.2


# The card's nominal boost clock: a time is converted to it to estimate across clocks.
NOMINAL_BOOST_MHZ = 2572
# Graphics clocks further apart than this give times that are only estimates of a cost.
CLOCK_SPREAD_MAX = 0.03
# A counted span with a longer stretch without a sample, at its ends too, has no known clock.
SAMPLE_GAP_MAX_S = 1.0


class CardSample(NamedTuple):
    at: float
    graphics_mhz: int
    memory_mhz: int
    used_mib: int


class CardClock(NamedTuple):
    graphics_mhz: float
    memory_mhz: float


def card_samples(path):
    """Each line that `nvidia-smi --query-gpu=timestamp,clocks.gr,clocks.mem,memory.used
    --format=csv,noheader,nounits` wrote, in the machine's local time; a line cut short or without
    numbers is left out."""
    if not path.is_file():
        return []
    samples = []
    for line in path.read_text().splitlines(keepends=True):
        cells = [cell.strip() for cell in line.split(",")]
        if line.endswith("\n") and len(cells) == 4 and all(cell.isdigit() for cell in cells[1:]):
            taken = datetime.strptime(cells[0], "%Y/%m/%d %H:%M:%S.%f").timestamp()
            samples.append(CardSample(taken, *map(int, cells[1:])))
    return samples


def samples_between(samples, first, last):
    return tuple(sample for sample in samples if first <= sample.at <= last)


def covers(samples, first, last):
    """Whether these samples of the span from first to last stand all over it."""
    times = [first, *(sample.at for sample in samples), last]
    return all(round(later - earlier, 3) <= SAMPLE_GAP_MAX_S
               for earlier, later in zip(times, times[1:]))


def clock_over(samples, first, last):
    """The median clocks from first to last; None where the samples do not cover that span."""
    inside = samples_between(samples, first, last)
    if not covers(inside, first, last):
        return None
    return CardClock(median(sample.graphics_mhz for sample in inside),
                     median(sample.memory_mhz for sample in inside))


def at_nominal_ms(timed):
    return timed.median_ms * timed.clock.graphics_mhz / NOMINAL_BOOST_MHZ


def clock_doubt(clocks):
    """Why times taken at these clocks give no measured cost; None where they do."""
    if None in clocks:
        return "a run has too few clock samples"
    graphics = [clock.graphics_mhz for clock in clocks]
    if max(graphics) > min(graphics) * (1 + CLOCK_SPREAD_MAX):
        return (f"the graphics clocks' medians, {min(graphics):.0f} to {max(graphics):.0f} MHz, are "
                f"more than {CLOCK_SPREAD_MAX:.0%} apart")
    memory = sorted({clock.memory_mhz for clock in clocks})
    if len(memory) > 1:
        return f"the memory clocks, {' and '.join(f'{mhz:.0f}' for mhz in memory)} MHz, differ"
    return None


class ViewTime(NamedTuple):
    median_ms: float
    p10_ms: float
    p90_ms: float
    clock: CardClock | None
    samples: tuple[CardSample, ...]


def check_reference_runs():
    require_no_gardens("off")
    for run in ("low", "high", "bare"):
        require_fitted_gardens(run, 1)
    # A timed run is compared with these, so a fit line is not enough: both could lack the plants.
    for run in ("low", "high"):
        require_other((run, "opening"), ("bare", "opening"), f"no new plant shows in run {run}")


def cover_times_ms(run):
    """How long each loading cover of Home stood: at launch, then on the return from battle."""
    times = [int(ms) for ms in re.findall(r"Home shown after (\d+) ms", log_of(run))]
    if len(times) != 2:
        fail(f"run {run} did not log the cover of its launch and of its return")
    return times


def report_cover_times():
    require_no_gardens("off-return")
    require_fitted_gardens("high-return", 2)
    off, high = cover_times_ms("off-return"), cover_times_ms("high-return")
    for moment, without, with_gardens in zip(("launch", "return from battle"), off, high):
        print(f"home-gardens: cover at {moment}: Off {without} ms, High {with_gardens} ms")


def logged(text, pattern):
    """The wall-clock second and the match of each log line that holds the pattern."""
    return [(datetime.fromisoformat(line["at"]).timestamp(), line)
            for line in re.finditer(rf"(?m)^(?P<at>\S+Z) .*?{pattern}", text)]


def trace_start_s(run, text, rows):
    """The wall-clock second at which the trace's elapsed_s was 0.

    The first traced frame is the one Home opened in, which the log names, and the last is the one
    the game saved and quit in."""
    opened = logged(text, r"Home view: ")
    saved = logged(text, r"Home \d+: saved ")
    if not (opened and saved and rows):
        fail(f"cannot tie the trace to the log in run {run}: a line or every frame is missing")
    start, end = opened[0][0] - rows[0][0], saved[-1][0] - rows[-1][0]
    if abs(end - start) > CLOCKS_AGREE_S:
        fail(f"cannot tie the trace to the log in run {run}: its first and last frame disagree "
             f"by {end - start:.2f} s")
    return start


def view_spans(run, text):
    """The wall-clock seconds between which each view stood still."""
    marks = logged(text, r"City names: (?P<names>Shown|Hidden)")
    seen = tuple(line["names"] for _, line in marks)
    if seen != MARKS:
        fail(f"run {run} cannot tell its views apart: its City names lines are {', '.join(seen)}")
    return {view: (marks[at][0] + AFTER_MARK_S, marks[at + 1][0] - BEFORE_MARK_S)
            for view, at in VIEW_OPENS_AT.items()}


def view_frames(spans, start_s, rows):
    """The GPU times of each view's own frames, from rows of (elapsed_s, gpu_ms or None) of a
    trace that started at start_s."""
    return {view: [gpu for elapsed, gpu in rows
                   if gpu is not None and first <= start_s + elapsed <= last]
            for view, (first, last) in spans.items()}


def traced_rows(run):
    with (run_folder(run) / "frames.csv").open(newline="") as trace:
        return [(float(row["elapsed_s"]), float(row["gpu_ms"]) if row["gpu_ms"] else None)
                for row in csv.DictReader(trace)]


def require_new_gpu_times(run, view, gpu):
    held = max(sum(1 for _ in equal) for _, equal in groupby(gpu))
    if held > HELD_FRAMES_MAX:
        fail(f"run {run} held one gpu_ms for {held} frames in the {view} view, more than "
             f"{HELD_FRAMES_MAX}: no new GPU time came")


def view_times(run):
    """The time of each view of a timed run, with the card beside it."""
    text, rows = log_of(run), traced_rows(run)
    start = trace_start_s(run, text, rows)
    spans, samples = view_spans(run, text), card_samples(run_folder(run) / "card.csv")
    times = {}
    for view, gpu in view_frames(spans, start, rows).items():
        if len(gpu) < MIN_FRAMES:
            fail(f"run {run} has only {len(gpu)} frames in the {view} view, fewer than {MIN_FRAMES}")
        require_new_gpu_times(run, view, gpu)
        deciles = quantiles(gpu, n=10, method="inclusive")
        times[view] = ViewTime(median(gpu), deciles[0], deciles[-1],
                               clock_over(samples, *spans[view]),
                               samples_between(samples, *spans[view]))
    return times


def cost_ms(off_ms, quality_ms):
    """The quality's time less the mean of the Off times."""
    # Adding zero turns a rounded -0.0 into 0.0.
    return round(quality_ms - fmean(off_ms), 6) + 0.0


def estimate_reasons(offs, quality):
    """Why the cost of these times is only an estimate; nothing where it is measured."""
    doubt = clock_doubt([timed.clock for timed in (*offs, quality)])
    reasons = [doubt] if doubt else []
    off_ms = [timed.median_ms for timed in offs]
    apart = round(max(off_ms) - min(off_ms), 6)
    if apart > OFF_DIFFERENCE_MAX_MS:
        reasons.append(f"the two Off runs are {apart:.2f} ms apart, more than "
                       f"{OFF_DIFFERENCE_MAX_MS} ms")
    return reasons


def graphics_words(times):
    """The graphics clock's lowest, median and highest over all samples of these times."""
    mhz = [sample.graphics_mhz for timed in times for sample in timed.samples]
    return f"{min(mhz)}/{median(mhz):.0f}/{max(mhz)}" if mhz else "none"


def spread_words(times):
    """The p10 and p90 of each of these times' frames."""
    return "p10/p90 " + " and ".join(f"{timed.p10_ms:.2f}/{timed.p90_ms:.2f}" for timed in times)


def cost_words(name, offs, quality):
    off_ms = [timed.median_ms for timed in offs]
    if any(timed.clock is None for timed in (*offs, quality)):
        at_one_clock = "not known"
    else:
        converted = cost_ms([at_nominal_ms(timed) for timed in offs], at_nominal_ms(quality))
        at_one_clock = f"{converted:.2f} ms"
    reasons = estimate_reasons(offs, quality)
    off_runs = "one Off run, " if len(offs) == 1 else ""
    return (f"Off {fmean(off_ms):.2f} ms ({off_runs}{spread_words(offs)}), "
            f"{name} {quality.median_ms:.2f} ms ({spread_words([quality])}), "
            f"cost {cost_ms(off_ms, quality.median_ms):.2f} ms; graphics MHz lowest/median/highest: "
            f"Off {graphics_words(offs)}, {name} {graphics_words([quality])}; "
            f"cost at {NOMINAL_BOOST_MHZ} MHz {at_one_clock}; "
            + (f"estimate: {'; '.join(reasons)}" if reasons else "measured"))


def used_mib(times):
    used = [sample.used_mib for timed in times for sample in timed.samples]
    return median(used) if used else None


def memory_words(name, offs, quality):
    off, with_quality = used_mib(offs), used_mib([quality])
    if off is None or with_quality is None:
        used = "not known"
    else:
        used = (f"Off {off:.0f} MiB, {name} {with_quality:.0f} MiB, "
                f"difference {with_quality - off:.0f} MiB")
    return f"graphics memory {used} (whole card, other programs included)"


def print_costs(light, times):
    """A cost line and a memory line for each view and quality of one light's runs."""
    for view in TIMED_VIEWS:
        offs = [views[view] for name, views in times.items() if name in OFF_RUNS]
        for name, views in times.items():
            if name not in OFF_RUNS:
                label = f"{large_size} {light} light {view} {name}"
                print(f"home-gardens: cost {label}: {cost_words(name, offs, views[view])}")
                print(f"home-gardens: memory {label}: {memory_words(name, offs, views[view])}")


def require_walkers_finished(runs):
    for run in runs:
        failed = run_folder(run) / "walker-failed"
        if failed.exists():
            fail(failed.read_text().strip())


def times_of(runs):
    return {name: view_times(run) for name, run in runs.items()}


def report_plain_light():
    require_walkers_finished(PLAIN_RUNS.values())
    runs = {run: QUALITIES[name] for name, run in PLAIN_RUNS.items()}
    check_plain_runs(runs)
    require_same((PLAIN_RUNS["Off"], "nearer"), (PLAIN_RUNS["Off again"], "nearer"),
                 "the two Off runs did not reach the same nearer view")
    require_new_plants_nearer(PLAIN_RUNS["Off"], runs)
    print_costs("plain", times_of(PLAIN_RUNS))


def report_golden_light():
    require_walkers_finished(GOLDEN_RUNS.values())
    check_golden_runs(GOLDEN_RUNS["Off"], GOLDEN_RUNS["High"], PLAIN_RUNS["Off"])
    print_costs("golden", times_of(GOLDEN_RUNS))


def report_speed():
    check_reference_runs()
    report_cover_times()
    report_plain_light()
    report_golden_light()
    print(f"home-gardens: measured. The stills are in {base}/walk-home-gardens-gpu-*.")


if __name__ == "__main__":
    judge(report_speed)
PY
}

main "$@"

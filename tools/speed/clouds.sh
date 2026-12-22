#!/usr/bin/env bash
# What the Home weather (FX-06: the Settings row "Clouds") costs. Part of the speed suite: it runs
# only when the owner asks, and only with the graphics card to itself (speed.sh). The pictures,
# behaviour and faults of the clouds are tools/walk_home_weather.sh's, whose launches, steps and
# checks this script takes by sourcing it.
#
# Six launches, at 2560x1440 with Workshop steam High, the owner's defaults, and vsync off (a
# held-back frame rate would idle the card): gpu-off, gpu-low, gpu-high, gpu-off-again,
# gpu-off-golden, gpu-high-golden. Each takes the walk's five views (weather_view_path), with each
# view held while --trace-frames (-f) runs. Clouds Off, Low and High, Off again; then Off and High
# with the golden light on, at that light's noon. With the steam High, Low marches at half
# resolution. Their settings and pictures stand in target/playtest/walk-home-weather-gpu-*.
#
# The costs. Nothing is judged: a cost is reported for the owner to decide from. One line per view
# and quality (Low, High, and High under the golden light, counted from its own Off): the medians of
# gpu_ms of Off and of the quality over each view's last VIEW_WINDOW_S, their difference, the
# graphics clock's lowest, median and highest of both, the difference at one clock (ms * MHz /
# 2572), and the card's used memory, the whole card's, other programs included. It ends in
# "measured", or in "estimate" with why: median graphics clocks more than 3 % apart, another memory
# clock step, fewer than a clock sample a second, or the view's two Off runs more than 0.3 ms apart.
# The golden line has one Off run, so nothing shows whether that one drifted: it says "one Off run".
# The card is sampled twice a second (card.csv); the stills' file times place the views in the trace.
# A wheel notch can be lost, so each view's still proves its camera: see CAMERA_PARTNERS. A golden
# run proves its light in its log and its stills. A run that fails either fails the measurement, and
# no cost that counts on it is printed.
set -eu
export LC_ALL=C
clouds_folder=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
. "$clouds_folder/speed.sh"
. "$clouds_folder/../walk_home_weather.sh"

# The timed runs, in launch order: the two Off runs stand around Low and High; then Off and High
# with the golden light on.
CLOUDS_RUNS=(gpu-off gpu-low gpu-high gpu-off-again gpu-off-golden gpu-high-golden)
# How long a timed view is held before its still. Its frames are timed inside the hold.
CLOUDS_VIEW_HOLD='sleep:5'

clouds_quality() {
    case $1 in
        gpu-low) printf 'low\n' ;;
        gpu-high | gpu-high-golden) printf 'high\n' ;;
        gpu-off | gpu-off-again | gpu-off-golden) printf 'off\n' ;;
        *) speed_fail "no run named $1" ;;
    esac
}

clouds_settings() {
    local quality
    quality=$(clouds_quality "$1")
    weather_settings_of "$quality" high "$(weather_antialiasing "$1")" "$(weather_home_light "$1")" \
        "$WEATHER_LARGE_SIZE"
    printf 'display.vsync = off\n'
}

clouds_steps() {
    weather_views_steps "$1" "$(weather_centre_of "$WEATHER_LARGE_SIZE")" "$CLOUDS_VIEW_HOLD"
}

# One timed launch: the frames traced by the game and the card's clocks sampled beside it.
clouds_launch() {
    local tree=$1 walk=$2 run=$3 out settings steps flags=() view=()
    out=$(weather_out "$tree" "$run")
    settings=$(clouds_settings "$run")
    steps=$(clouds_steps "$run")
    mapfile -t flags < <(weather_flags "$run")
    mapfile -t view < <(weather_view_flags "$run" "$out/save.ron")
    mkdir -p -- "$out"
    rm -f -- "$out/frames.csv" "$out/card.csv"
    printf 'speed-clouds: %s in %s\n' "$run" "$out"
    speed_record_card "$out/card.csv"
    weather_play "$tree" "$walk" "$run" "$WEATHER_LARGE_SIZE" "$settings" \
        -f -i "$steps" -- "${flags[@]}" "${view[@]}"
    speed_stop_card_log
}

# The check of a frame trace: in this folder once the frame times' measurement has moved it here,
# until then beside the walks.
clouds_frames_check() {
    local check="$clouds_folder/check_home_frames.py"
    [[ -f $check ]] || check="$clouds_folder/../check_home_frames.py"
    printf '%s\n' "$check"
}

clouds_cost_py() {
    cat <<'PY'
import csv
import math
import subprocess
from datetime import datetime
from statistics import fmean, median
from typing import NamedTuple

PLAIN_TIMED_RUNS = ("gpu-off", "gpu-low", "gpu-high", "gpu-off-again")
GOLDEN_RUNS = ("gpu-off-golden", "gpu-high-golden")
expect_golden_light(PLAIN_TIMED_RUNS, GOLDEN_RUNS)
# Each timed run's partner, and the least detail their stills of one view may share.
CAMERA_PARTNERS = {
    "gpu-low": ("gpu-off", SAME_CAMERA_MIN),
    "gpu-high": ("gpu-off", SAME_CAMERA_MIN),
    "gpu-off-again": ("gpu-off", SAME_CAMERA_MIN),
    "gpu-off-golden": ("gpu-off", SAME_CAMERA_ACROSS_LIGHTS_MIN),
    "gpu-high-golden": ("gpu-off-golden", SAME_CAMERA_MIN),
}
# The runs the others are compared with: their own views must differ, or a wheel that did nothing in
# every run would pass.
REFERENCE_RUNS = ("gpu-off", "gpu-off-golden")
# A timed view's frames are those of the VIEW_WINDOW_S that end VIEW_END_BEFORE_STILL_S before its
# still was written: after the camera has come to rest, and before the capture can stall the game.
VIEW_WINDOW_S = 2.5
VIEW_END_BEFORE_STILL_S = 2.0
VIEW_MIN_FRAMES = 20
# A cost is an estimate when the two Off runs of a view are farther apart than this.
OFF_DIFFERENCE_MAX_MS = 0.3
PLAIN_OFF_RUNS = ("gpu-off", "gpu-off-again")


class Cost(NamedTuple):
    """A cost line of each view: what it is of, and the runs it is counted from."""

    title: str
    quality_name: str
    run: str
    off_runs: tuple


COSTS = (
    Cost("Low", "Low", "gpu-low", PLAIN_OFF_RUNS),
    Cost("High", "High", "gpu-high", PLAIN_OFF_RUNS),
    Cost("High, golden light", "High", "gpu-high-golden", ("gpu-off-golden",)),
)


# The card's clock, which follows the load. Nothing from here to TimedView knows the clouds: a
# shared module can take it as it stands.
NOMINAL_BOOST_MHZ = 2572  # the card's nominal boost, the one clock times are converted to
CLOCK_SPREAD_MAX = 0.03


class CardSample(NamedTuple):
    taken_s: float
    graphics_mhz: int
    memory_mhz: int
    used_mib: int


class CardClock(NamedTuple):
    graphics_mhz: float
    memory_mhz: float


def card_samples(path):
    """Each whole line that nvidia-smi wrote for timestamp,clocks.gr,clocks.mem,memory.used as
    csv,noheader,nounits; none without the file."""
    if not path.is_file():
        return []
    samples = []
    for line in path.read_text().splitlines(keepends=True):
        fields = [field.strip() for field in line.split(",")]
        if len(fields) == 4 and line.endswith("\n") and all(field.isdigit() for field in fields[1:]):
            taken = datetime.strptime(fields[0], "%Y/%m/%d %H:%M:%S.%f").timestamp()
            samples.append(CardSample(taken, *map(int, fields[1:])))
    return samples


def card_clock(samples, seconds):
    """The median clocks of the samples of a span; None with fewer than a sample a second."""
    if len(samples) < max(1, math.floor(seconds)):
        return None
    return CardClock(median(s.graphics_mhz for s in samples), median(s.memory_mhz for s in samples))


def at_nominal_clock(ms, clock):
    return ms * clock.graphics_mhz / NOMINAL_BOOST_MHZ


def unlike_clocks(clocks):
    """Why times taken at these clocks, by run name, cannot be compared; None when they can."""
    missing = [name for name, clock in clocks.items() if clock is None]
    if missing:
        return f"fewer than one clock sample a second in {', '.join(missing)}"
    graphics = [clock.graphics_mhz for clock in clocks.values()]
    if round(max(graphics) / min(graphics) - 1, 6) > CLOCK_SPREAD_MAX:
        listed = ", ".join(f"{name} {clock.graphics_mhz:.0f} MHz" for name, clock in clocks.items())
        return f"the graphics clocks lie more than {CLOCK_SPREAD_MAX:.0%} apart: {listed}"
    if len({clock.memory_mhz for clock in clocks.values()}) > 1:
        listed = ", ".join(f"{name} {clock.memory_mhz:.0f} MHz" for name, clock in clocks.items())
        return f"the memory clock changed its step: {listed}"
    return None


class TimedView(NamedTuple):
    median_ms: float
    card: list  # the card's samples over the view's frames


def timed_views(run, views):
    """Each view's GPU time and card samples, by view; a view with too few frames is left out."""
    path = out(run) / "frames.csv"
    report = subprocess.run([sys.executable, "-B", frames_check, str(path)], capture_output=True, text=True)
    print((report.stdout or report.stderr).strip())
    if report.returncode != 0:
        failures.append(f"{run}: the frame trace {path} failed its check")
        return {}
    with path.open(encoding="utf-8", newline="") as trace:
        rows = list(csv.DictReader(trace))
    # The game writes the trace's last row as it quits, so the file's time places its seconds.
    start_s = path.stat().st_mtime - float(rows[-1]["elapsed_s"])
    frames = [(start_s + float(row["elapsed_s"]), float(row["gpu_ms"])) for row in rows if row["gpu_ms"]]
    samples = card_samples(out(run) / "card.csv")
    found = {}
    for view in views:
        last_s = still(run, view).stat().st_mtime - VIEW_END_BEFORE_STILL_S
        first_s = last_s - VIEW_WINDOW_S
        times = [ms for taken_s, ms in frames if first_s <= taken_s <= last_s]
        if len(times) < VIEW_MIN_FRAMES:
            failures.append(f"{run}: {view} has {len(times)} frames with a GPU time, fewer than {VIEW_MIN_FRAMES}")
            continue
        found[view] = TimedView(median(times), [s for s in samples if first_s <= s.taken_s <= last_s])
    return found


def over_off(value, off_values):
    # Rounded so that a value on a limit is not moved past it by float arithmetic.
    return round(value - fmean(off_values), 6) + 0.0


def clock_range(samples):
    if not samples:
        return "not sampled"
    graphics = [s.graphics_mhz for s in samples]
    return f"{min(graphics)}/{median(graphics):.0f}/{max(graphics)}"


def card_memory(quality_name, samples, off_samples):
    if not samples or not off_samples:
        return "card memory not sampled"
    used, off_used = (median(s.used_mib for s in found) for found in (samples, off_samples))
    return (f"card memory Off {off_used:.0f} MiB, {quality_name} {used:.0f} MiB, difference {used - off_used:+.0f} MiB"
            " (whole card, other programs included)")


def cost_line(cost, view, offs):
    """One view's cost of a quality over the Off runs, which are by run name."""
    off_ms = [off.median_ms for off in offs.values()]
    clocks = {run: card_clock(found.card, VIEW_WINDOW_S) for run, found in {**offs, cost.run: view}.items()}
    reasons = [reason] if (reason := unlike_clocks(clocks)) else []
    apart = round(max(off_ms) - min(off_ms), 6)
    if apart > OFF_DIFFERENCE_MAX_MS:
        reasons.append(f"the two Off runs are {apart:.2f} ms apart, more than {OFF_DIFFERENCE_MAX_MS} ms")
    word = f"estimate ({'; '.join(reasons)})" if reasons else "measured"
    if len(offs) == 1:
        word += ", one Off run"
    if None in clocks.values():
        at_one_clock = "no cost at one clock"
    else:
        converted = over_off(at_nominal_clock(view.median_ms, clocks[cost.run]),
                             [at_nominal_clock(off.median_ms, clocks[run]) for run, off in offs.items()])
        at_one_clock = f"cost at {NOMINAL_BOOST_MHZ} MHz {converted:.2f} ms"
    off_samples = [sample for off in offs.values() for sample in off.card]
    return (f"Off {fmean(off_ms):.2f} ms, {cost.quality_name} {view.median_ms:.2f} ms,"
            f" cost {over_off(view.median_ms, off_ms):.2f} ms, {word}; graphics clock MHz lowest/median/highest:"
            f" Off {clock_range(off_samples)}, {cost.quality_name} {clock_range(view.card)}; {at_one_clock};"
            f" {card_memory(cost.quality_name, view.card, off_samples)}")


def broken(runs):
    """Those of the runs that have a failure."""
    return [run for run in runs if any(failure.startswith(f"{run}: ") for failure in failures)]


def print_costs(views):
    """A line for each view and quality. A cost from a broken run would be a lie: none is printed."""
    timed_runs = dict.fromkeys(run for cost in COSTS for run in (*cost.off_runs, cost.run))
    timed = {run: timed_views(run, views) for run in timed_runs}
    for cost in COSTS:
        spoilt = broken((cost.run, *cost.off_runs))
        if spoilt:
            print(f"home-weather: cost of {cost.title} not printed: {', '.join(spoilt)} broken")
            continue
        for view in views:
            line = cost_line(cost, timed[cost.run][view], {run: timed[run][view] for run in cost.off_runs})
            print(f"home-weather: cost {view}, {cost.title}: {line}")


try:
    tree, frames_check, *entries = sys.argv[1:]
    read_runs(entries)
    pictures = read_pictures()
    read_logs()
    check_cameras(pictures, REFERENCE_RUNS, CAMERA_PARTNERS)
    check_golden_light(pictures, "gpu-off", "gpu-off-golden", "gpu-high", "gpu-high-golden")
    print_costs(shots["gpu-off"])
except (OSError, ValueError, KeyError) as error:
    failures.append(str(error))

exit_with_failures()
PY
}

# The stills and logs of the timed runs checked, then their costs.
clouds_judge() {
    local tree=$1 run quality steps entries=()
    for run in "${CLOUDS_RUNS[@]}"; do
        quality=$(clouds_quality "$run")
        steps=$(clouds_steps "$run")
        entries+=("$(weather_entry "$run" "$WEATHER_LARGE_SIZE" "$quality" high "$steps")")
    done
    python3 -B - "$tree" "$(clouds_frames_check)" "${entries[@]}" < <(weather_checks_py && clouds_cost_py)
}

clouds_main() {
    speed_require_the_card
    [ "$#" -eq 0 ] || speed_fail 'the clouds measurement takes no arguments'
    local tree walk run
    tree=$(weather_tree)
    walk=$(weather_walker)
    cd "$tree"
    trap speed_stop_card_log EXIT
    for run in "${CLOUDS_RUNS[@]}"; do
        clouds_launch "$tree" "$walk" "$run"
    done
    clouds_judge "$tree"
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    clouds_main "$@"
fi

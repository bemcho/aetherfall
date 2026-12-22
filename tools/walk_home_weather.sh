#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# FX-06: the owner's fog and clouds in live Home (the Settings row "Clouds": Off, Low, High).
# Launches at 1280x720, each with its own settings file under its own walk directory (the walker
# gives each its own XDG data): live Home with its own save, and one of the Rock City preview.
# The sky stays on: no --no-sky. Workshop steam and Gardens are Off in every run, so neither moves
# in a compared picture or sits in a measured time. Twelve launches when the walk has the GPU to
# itself (PWQ_GPU_EXCLUSIVE=1, from gpu_exclusive in pwq.json, or PWQ_WALK_SLOTS=1), else eight:
# the four gpu-* runs and the budget are skipped and reported as NOT MEASURED.
#
#  tour      Clouds High, the clock running. On the start card (the Month held at tick 1) two
#            pictures 2 s apart (opening, opening-later); Begin; a middle-drag pan, 222 m, the 40 m
#            close zoom, an orbit and back, F6 off and on, the low view (low), then F9 to the
#            battle and F9 back to Home (home-again), which opens on the opening view again. The
#            two opening pictures must differ in the cloud regions (something drifts: the sky's
#            own layers move too), and the weather clock in the second visit's first drawn line
#            must be at least 5 s past the first visit's: the weather clock itself ran.
#  rock      Clouds High under Reduce Motion in the Rock City preview (--rock-city, a sample
#            Month with no save): F4 works only there, live Home's clock owns the light. Pictures
#            under Original, Dawn, Night and Original again, then the low view under Original
#            (low). Each F4 and the low view must change the picture. The city alone passes those
#            limits, so a march that draws nothing here still passes: open the pictures.
#  stills    Clouds High under Reduce Motion: two start-card pictures 3 s apart (still-a,
#            still-b) must be identical in the cloud regions: the weather clock holds.
#  stills-low
#            Clouds Low under Reduce Motion: its still-a must differ from the stills run's in the
#            cloud regions. Both frames are HDR, so only the march can make them differ.
#  look-off  Clouds Off under Reduce Motion, and
#  baseline  no Clouds line at all: their start-card pictures (still-a) must match (Off changes
#            nothing), and the stills run's still-a must differ from look-off's (High changes
#            the picture; with Off the frame is not HDR either, so this alone does not prove the
#            march drew).
#  day-off, day-high
#            Clouds Off and High under Reduce Motion, with the same input: Begin, wait for the
#            hash line of tick 60 (light.rs DAWN_TICKS: full daylight), then the opening view
#            (day-opening) and rock's low view (day-low). These are the pairs to compare the
#            clouds' look on. More than the clouds can differ: High also turns HDR on, which
#            recolours the sky and the city water, and the two day-low pictures can be a few
#            pixels apart (the low view, below). Each High picture must differ from Off's. That
#            bar proves only that the two differ: HDR alone may pass it, and on day-low a shift
#            alone can. day-high's first drawn frame, in its log, is what shows the march drew.
#  gpu-off, gpu-high, gpu-low, gpu-off-again
#            the same camera path and settings after Begin with --trace-frames (-f). Printed: the
#            median and p90 gpu_ms of each and the difference of the two Off medians. High's and
#            Low's cost, their median over the mean of the two Off medians, is held to 1.5 ms and
#            0.8 ms (1280x720) as PASS or FAIL. Only when the walk has the GPU to itself: beside
#            other walks the times mean nothing. One walk slot limits this job only: another
#            lane's job or another program may use the GPU beside these. So the whole result is
#            HOLD: inconclusive, and the walk fails, when the two Off medians differ by more than
#            0.3 ms or High or Low costs less than -0.3 ms: repeat the walk alone. A disturbance
#            inside High or Low alone still reads as a higher cost.
#
# Every log must hold no error, no panic, no shader or pipeline failure and no weather warning
# (an unknown Clouds value, or weather that cannot draw). Each visit to Home with Clouds Low or
# High must log the render world's first drawn frame of that quality, and Off none. The runs that
# picture Clouds Low or High wait for that line before their first picture, and the tour again
# after F9 brings it back to Home. Nothing here judges the look of the clouds: open the
# pictures.
#
# Each wheel notch is two lines at 0.9 each. The Table opens at 970 m: 7 notches in end at 222 m,
# 9 more reach the 40 m stop, where the zoom clamps, so 16 out end at about 1,164 m. A right-drag
# turns 0.004 rad a pixel; dragging up tilts towards the horizon.
#
# The low view looks along the clouds, as the owner's study does: their tops turn warm on view
# rays less than about 20 degrees down. The tour is 3 notches in from 1,164 m (619 m), rock 2 in
# from 970 m (636 m). The low view turns 76 degrees, so the eye stands about 600 m east and
# 350 m south of the city root, 140 m over it, looking west towards the weather's sun past the
# city's south edge. The city's parts reach 494 m east, so the eye is outside it, and within
# 711 m of the root, where the weather keeps its rim ring whole.
#
# It takes two right-drags (weather_low_view). The tilt goes first and alone: 280 px up is 64 degrees,
# past the 48 from the opening's 60 to the 12-degree limit, so it clamps there. The turn follows
# alone: 330 px in 5.5 s, which xinput.py sends as 330 motions of 1 px, 60 a second. The game
# drops the motion of the frame that presses the button (gt_camera) and of the frame that
# releases it (camera.rs end_rotation), so a launch turns a little short of 330 px, and two
# launches can stop apart. Each lost motion is 0.23 degrees of yaw, about 3.5 px at the
# picture's centre in the far sky and clouds. At the 21 ms frames of job 26f79a8c a launch loses 1 to
# 3, so two launches end up to 2 apart: 0.46 degrees, 7 px. Longer frames lose more, about one
# motion for every 17 ms of frame at each end. This is arithmetic, not measured on pictures.
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
set -eu
export LC_ALL=C

WEATHER_SIZE=1280x720
WEATHER_LOOK_RUNS=(tour rock stills stills-low look-off baseline day-off day-high)
WEATHER_RUNS=("${WEATHER_LOOK_RUNS[@]}" gpu-off gpu-high gpu-low gpu-off-again)
# The low view's two right-drags, in the order weather_low_view makes them.
WEATHER_LOW_TILT='drag:3:0:-280:0.8'
WEATHER_LOW_TURN='drag:3:-330:0:5.5'

fail() {
    printf 'home-weather: %s\n' "$*" >&2
    exit 1
}

# The queue sets the first for a walk listed in gpu_exclusive, and one walk slot for a focused
# run. Neither proves the GPU free (see the gpu-* runs above).
weather_has_the_gpu_alone() {
    [[ ${PWQ_GPU_EXCLUSIVE:-} == 1 || ${PWQ_WALK_SLOTS:-} == 1 ]]
}

# The runs this walk launches, one per line.
weather_selected_runs() {
    if weather_has_the_gpu_alone; then
        printf '%s\n' "${WEATHER_RUNS[@]}"
    else
        printf '%s\n' "${WEATHER_LOOK_RUNS[@]}"
    fi
}

# The Clouds line of a run's settings file; the baseline has none.
weather_clouds() {
    case $1 in
        tour | rock | stills | day-high | gpu-high) printf 'high\n' ;;
        stills-low | gpu-low) printf 'low\n' ;;
        look-off | day-off | gpu-off | gpu-off-again) printf 'off\n' ;;
        baseline) ;;
        *) fail "no run named $1" ;;
    esac
}

# A run's settings file. The steam (High by default) and the gardens' plants both move, so both
# are Off; the baseline has no Clouds line.
weather_settings() {
    local clouds
    clouds=$(weather_clouds "$1")
    printf 'game.steam = off\ngame.gardens = off\n'
    [[ -z $clouds ]] || printf 'game.clouds = %s\n' "$clouds"
}

# The runs that hold the clouds still use the walk's still flags; the others let them drift.
weather_flags() {
    case $1 in
        rock | stills | stills-low | look-off | baseline | day-*) printf '%s\n' "${walk_still_flags[@]}" ;;
        *)
            local flag
            for flag in "${walk_still_flags[@]}"; do
                [[ $flag == --reduce-motion ]] || printf '%s\n' "$flag"
            done
            ;;
    esac
}

# What a run opens: live Home with its own save, or the Rock City preview, which refuses the
# live Home flags.
weather_view_flags() {
    local run=$1 save=$2
    case $run in
        rock) printf '%s\n' --rock-city ;;
        *) printf '%s\n' --home --new --age-seed 1 --home-save "$save" ;;
    esac
}

weather_traces_frames() {
    [[ $1 == gpu-* ]]
}

# The render world's line for a visit's first drawn frame, as a walker regex.
WEATHER_FIRST_DRAWN='Home\sweather:\sfirst\sframe\sdrawn'

# The runs that wait on the start card for Clouds Low or High to draw before their pictures. rock
# pictures the clouds too, but has no start card and waits for their first frame in its own steps;
# the GPU runs take no pictures and keep one camera path with Off.
weather_pictures_clouds() {
    case $1 in
        tour | stills | stills-low | day-high) return 0 ;;
        *) return 1 ;;
    esac
}

# The live Home start card, held at tick 1. A run that pictures the clouds also waits for their
# first drawn frame. That line and the card's prompt both come as the loading cover lifts, in
# either order, and the walker's log cursor only moves forward, so it waits twice for either line:
# both waits pass once both lines are logged.
weather_start_card() {
    local view='waitlog:Home\sview:\slive\sHome\sat\stick\s:60'
    local card='Home\s0:\sPromptOpened\(StartCard\)'
    if weather_pictures_clouds "$1"; then
        local either="waitlog:$WEATHER_FIRST_DRAWN|$card:60"
        printf '%s' "$view $either $either"
    else
        printf '%s' "$view waitlog:$card:60"
    fi
}

# The low view and its picture: NOTCHES of the wheel in, the tilt alone, then the turn alone.
weather_low_view() {
    local notches=$1 shot=$2
    printf '%s' "at:640:360 scroll:$notches $WEATHER_LOW_TILT" \
        " at:640:360 $WEATHER_LOW_TURN sleep:1 shot:$shot"
}

weather_steps() {
    local start_card
    start_card=$(weather_start_card "$1")
    local begin='key:Return:0.1 waitlog:Home\s60\shash\s:45'
    case $1 in
        tour)
            printf '%s' "$start_card sleep:2 shot:opening sleep:2 shot:opening-later $begin" \
                ' at:640:360 drag:2:-240:0:0.5 at:640:360 sleep:1 shot:pan' \
                ' drag:2:240:0:0.5 at:640:360 scroll:7 sleep:1 shot:at-222m' \
                ' scroll:9 sleep:1 shot:at-40m' \
                ' scroll:-16 sleep:1 drag:3:280:0:0.8 sleep:1 shot:orbit' \
                ' at:640:360 drag:3:-280:0:0.8 sleep:1 shot:orbit-back' \
                ' key:F6:0.2 waitlog:Home\ssky\sdisabled:15 sleep:1 shot:weather-off' \
                ' key:F6:0.2 waitlog:Home\ssky\senabled:15 sleep:1 shot:weather-on' \
                " $(weather_low_view 3 low)" \
                ' key:F9:0.2 waitlog:Game\sready:60 sleep:1' \
                " key:F9:0.2 waitlog:Home\\sview:\\s:60 waitlog:$WEATHER_FIRST_DRAWN:60 sleep:2 shot:home-again"
            ;;
        rock)
            printf '%s' 'waitlog:Home\sview:\sRock\sCity\sat\stick\s:60' \
                " waitlog:$WEATHER_FIRST_DRAWN:60 sleep:2 shot:original" \
                ' key:F4:0.2 waitlog:Home\slight\sdawn$:15 sleep:1 shot:dawn' \
                ' key:F4:0.2 waitlog:Home\slight\snight$:15 sleep:1 shot:night' \
                ' key:F4:0.2 waitlog:Home\slight\soriginal$:15 sleep:1 shot:original-again' \
                " $(weather_low_view 2 low)"
            ;;
        stills) printf '%s' "$start_card sleep:2 shot:still-a sleep:3 shot:still-b" ;;
        stills-low | look-off | baseline) printf '%s' "$start_card sleep:2 shot:still-a" ;;
        day-off | day-high)
            printf '%s' "$start_card $begin sleep:1 shot:day-opening" \
                " $(weather_low_view 2 day-low)"
            ;;
        gpu-*)
            printf '%s' "$start_card sleep:1 $begin sleep:3 at:640:360 scroll:7 sleep:3 scroll:9 sleep:3" \
                ' scroll:-16 sleep:3 drag:3:280:0:2.0 sleep:3 drag:3:-280:0:2.0 sleep:3'
            ;;
        *) fail "no run named $1" ;;
    esac
}

# The pictures a run's steps take, one per line, in order.
weather_shots() {
    local step
    for step in $(weather_steps "$1"); do
        [[ $step == shot:* ]] && printf '%s\n' "${step#shot:}"
    done
    return 0
}

weather_out() {
    printf '%s/target/playtest/walk-home-weather-%s\n' "$1" "$2"
}

# One launch with this run's settings file, and its own save where the run plays live Home.
weather_launch() {
    local tree=$1 walk=$2 run=$3 out clouds flags=() view=() frames=()
    out=$(weather_out "$tree" "$run")
    local settings="$out/data/aetherfall/settings.txt" save="$out/save.ron"
    rm -f -- "$settings" "$save" "$out/game.log" "$out/frames.csv" "$out/home-weather-$run"-*.png
    mkdir -p -- "$(dirname -- "$settings")"
    clouds=$(weather_clouds "$run")
    (umask 077 && weather_settings "$run" > "$settings")
    mapfile -t flags < <(weather_flags "$run")
    mapfile -t view < <(weather_view_flags "$run" "$save")
    if weather_traces_frames "$run"; then
        frames=(-f)
    fi
    printf 'home-weather: %s (Clouds %s) in %s\n' "$run" "${clouds:-unset}" "$out"
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "home-weather-$run" -c "$tree" -b target/playtest/aetherfall -S "$WEATHER_SIZE" \
        -r 'Home shown after' "${frames[@]}" -i "$(weather_steps "$run")" \
        -- "${flags[@]}" "${view[@]}" ||
        fail "the walker failed for $run in $out"
}

# The pictures and logs of the launched runs, judged together; with the gpu-* runs, the budget too.
weather_judge() {
    local tree=$1 run shots=()
    shift
    for run in "$@"; do
        shots+=("$run=$(weather_shots "$run" | paste -sd, -)")
    done
    python3 -B - "$tree" "$(dirname "${BASH_SOURCE[0]}")/check_home_frames.py" "${shots[@]}" <<'PY'
import csv
import math
import re
import subprocess
import sys
from pathlib import Path
from statistics import median

from PIL import Image, ImageChops, ImageStat

tree, frames_check, *run_shots = sys.argv[1:]
SIZE = (1280, 720)
# The start card covers the middle of the picture; the clouds around it are these boxes.
CLOUD_REGIONS = ((0, 0, 1280, 180), (0, 180, 260, 720), (1020, 180, 1280, 720))
# Identical: no pixel of a cloud region differs by more than this on any channel (PNG is
# lossless; the margin covers the tonemapper's dither, which does not change between frames).
STILL_CHANNEL_NOISE = 2
# A view or light that moved, as walk_city_visit.sh measures it (mean absolute difference over
# the three channels): its bar for a view, and its bar for a light. Not measured on these runs.
VIEW_CHANGE_MEAN_MIN = 5.0
LIGHT_CHANGE_MEAN_MIN = 4.0
# Clouds Off must look like no Clouds line at all: within twice walk_city_visit.sh's still noise
# between two runs (0.73 to 0.80); the news panel may differ between launches.
OFF_LOOK_MEAN_MAX = 1.6
# High must change the held start-card picture somewhere in the cloud regions. A guess, to be
# raised from the first run: the weather is soft, and part of it may lie under the card.
WEATHER_SHOWS_MEAN_MIN = 0.5
# High and Low march the same clouds at other resolutions and step counts, so they differ only
# where the march draws. A guess, to be raised from the first run.
HIGH_LOW_MEAN_MIN = 0.2
# The render world's line for each visit's first drawn frame, with the weather clock's time then,
# and what each run must log: the quality and the number of Home visits (the tour leaves for the
# battle and comes back).
FIRST_DRAWN = re.compile(r"Home weather: first frame drawn quality=(\w+) clock=([0-9.]+)s")
EXPECTED_DRAWN = {
    "tour": ("High", 2), "rock": ("High", 1), "stills": ("High", 1), "stills-low": ("Low", 1),
    "day-high": ("High", 1), "gpu-high": ("High", 1), "gpu-low": ("Low", 1),
}
# The pictures day-off and day-high both take, in full daylight.
DAY_SHOTS = ("day-opening", "day-low")
BUDGET_MS = {"High": 1.5, "Low": 0.8}
# One rule for the GPU budget of all walks: Off is measured before and after.
OFF_DIFFERENCE_MAX_MS = 0.3
COST_MIN_MS = -0.3
# In launch order: the two Off runs stand around High and Low.
GPU_RUNS = ("gpu-off", "gpu-high", "gpu-low", "gpu-off-again")
# How far the weather clock must run between the tour's two first drawn frames. The tour's sleeps
# alone between them pass 15 s, so 5 s shows the clock ran without depending on frame timing.
TOUR_CLOCK_MIN_S = 5.0
VIEW_PAIRS = (
    ("opening-later", "pan"), ("pan", "at-222m"), ("at-222m", "at-40m"), ("at-40m", "orbit"), ("orbit", "orbit-back"),
    ("weather-on", "low"),
)
ROCK_VIEW_PAIRS = (("original-again", "low"),)
LIGHT_PAIRS = (("original", "dawn"), ("dawn", "night"), ("night", "original-again"))
SKY_PAIRS = (("orbit-back", "weather-off"), ("weather-off", "weather-on"))
error_level = re.compile(r"(^|\s)ERROR\s")
game_error = re.compile(
    r"panicked at|wgpu (error|validation error)|device lost|shadererror|rendererror"
    r"|(shader|render(er| pipeline)?)[^:]* (error|failed|failure)"
    r"|(error (processing|compiling|loading)|failed to (process|compile|load)) shader"
    r"|billows volume",
    re.IGNORECASE,
)
# The weather's own warnings: an unknown Clouds value, or weather that cannot draw.
weather_warning = re.compile(r"Home weather: .*(cannot draw|nothing can draw|falls back)")

failures = []


def out(run):
    return Path(tree) / "target/playtest" / f"walk-home-weather-{run}"


def picture(run, shot):
    path = out(run) / f"home-weather-{run}-{shot}.png"
    with Image.open(path, formats=("PNG",)) as image:
        if image.size != SIZE:
            raise ValueError(f"{path}: expected 1280x720, got {image.size}")
        return image.convert("RGB")


def mean_difference(before, after):
    return sum(ImageStat.Stat(ImageChops.difference(before, after)).mean) / 3


def regions(image):
    return [image.crop(box) for box in CLOUD_REGIONS]


def changed_cloud_pixels(before, after):
    total = 0
    for a, b in zip(regions(before), regions(after)):
        red, green, blue = ImageChops.difference(a, b).split()
        largest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
        total += sum(largest.histogram()[STILL_CHANNEL_NOISE + 1:])
    return total


def cloud_mean_difference(before, after):
    pairs = list(zip(regions(before), regions(after)))
    weights = [a.width * a.height for a, _ in pairs]
    means = [mean_difference(a, b) for a, b in pairs]
    return sum(m * w for m, w in zip(means, weights)) / sum(weights)


def check_log(run):
    log = out(run) / "game.log"
    lines = log.read_text(encoding="utf-8").splitlines()
    for line in lines:
        if error_level.search(line) or game_error.search(line):
            failures.append(f"{run}: an error in {log}: {line}")
        if weather_warning.search(line):
            failures.append(f"{run}: a weather warning in {log}: {line}")
    guard = [line for line in lines if "Home weather: the camera left the clear centre" in line]
    print(f"home-weather: {run}: {len(guard)} region-guard line(s)" + (f": {guard[0]}" if guard else ""))
    return lines


def first_drawn(lines):
    """Each first drawn frame's quality and weather clock, in log order."""
    return [(found[1], float(found[2])) for found in map(FIRST_DRAWN.search, lines) if found]


def check_first_drawn(run, lines):
    drawn = first_drawn(lines)
    qualities = [quality for quality, _ in drawn]
    print(f"home-weather: {run}: first drawn frames {qualities} at clock {[clock for _, clock in drawn]}")
    quality, visits = EXPECTED_DRAWN.get(run, (None, 0))
    if qualities != [quality] * visits:
        expected = f"{visits} of quality {quality}" if quality else "none (Clouds Off)"
        failures.append(f"{run}: expected {expected} '{FIRST_DRAWN.pattern}' line(s), saw {qualities}")


def check_tour_clock(lines):
    clocks = [clock for _, clock in first_drawn(lines)]
    if len(clocks) != 2:
        return
    ran = clocks[1] - clocks[0]
    print(f"home-weather: tour: the weather clock ran {ran:.2f} s between the two visits' first frames")
    if ran < TOUR_CLOCK_MIN_S:
        failures.append(f"tour: the weather clock did not run: {ran:.2f} s < {TOUR_CLOCK_MIN_S} s between the visits")


def check_pairs(run, frames, pairs, minimum, what):
    for before, after in pairs:
        change = mean_difference(frames[before], frames[after])
        print(f"home-weather: {run}: {before} -> {after} mean difference {change:.2f}")
        if change < minimum:
            failures.append(f"{run}: {what} from {before} to {after}: {change:.2f} < {minimum}")


def steady_gpu_ms(run):
    """The median and the 90th percentile of a run's GPU times; None when its trace failed."""
    path = out(run) / "frames.csv"
    report = subprocess.run([sys.executable, "-B", frames_check, str(path)], capture_output=True, text=True)
    print((report.stdout or report.stderr).strip())
    if report.returncode != 0:
        failures.append(f"{run}: the frame trace {path} failed its check")
        return None
    with path.open(encoding="utf-8", newline="") as trace:
        times = sorted(float(row["gpu_ms"]) for row in csv.DictReader(trace) if row["gpu_ms"])
    return median(times), times[math.ceil(len(times) * 90 / 100) - 1]


def disturbances(off, off_again, costs):
    """Why the times cannot be judged; none when the machine held still."""
    # Rounded so that a value on a limit is not moved past it by float arithmetic.
    difference = round(abs(off_again - off), 6)
    reasons = []
    if difference > OFF_DIFFERENCE_MAX_MS:
        reasons.append(f"the two Off medians differ by {difference:.2f} ms, more than {OFF_DIFFERENCE_MAX_MS} ms")
    reasons += [f"{quality} measured {cost:.2f} ms against Off, below {COST_MIN_MS} ms"
                for quality, cost in costs.items() if cost < COST_MIN_MS]
    return reasons


def budget_verdict(cost, budget):
    if cost > budget:
        return f"FAIL: the clouds cost {cost:.2f} ms, over the {budget} ms budget"
    return f"PASS: the clouds cost {cost:.2f} ms of the {budget} ms budget"


def report_verdict(subject, verdict):
    line = f"{subject}: {verdict}"
    print(f"home-weather: {line}")
    if not verdict.startswith("PASS"):
        failures.append(line)


def check_gpu_budget():
    measured = [steady_gpu_ms(run) for run in GPU_RUNS]
    if None in measured:
        return
    (off, off_p90), (high, high_p90), (low, low_p90), (again, again_p90) = measured
    print(f"home-weather: gpu medians: Off {off:.2f} ms (p90 {off_p90:.2f}), High {high:.2f} ms (p90 {high_p90:.2f}),"
          f" Low {low:.2f} ms (p90 {low_p90:.2f}), Off again {again:.2f} ms (p90 {again_p90:.2f}),"
          f" Off difference {abs(again - off):.2f} ms")
    costs = {quality: round(time - (off + again) / 2, 6) for quality, time in (("High", high), ("Low", low))}
    disturbed = disturbances(off, again, costs)
    if disturbed:
        report_verdict("Clouds budget", f"HOLD: inconclusive, {'; '.join(disturbed)};"
                       " the machine was disturbed, repeat this walk alone")
        return
    for quality, budget in BUDGET_MS.items():
        report_verdict(f"Clouds budget, {quality}", budget_verdict(costs[quality], budget))


try:
    shots = dict(entry.split("=", 1) for entry in run_shots)
    pictures = {run: {shot: picture(run, shot) for shot in names.split(",") if shot} for run, names in shots.items()}
    logs = {run: check_log(run) for run in shots}
    for run, lines in logs.items():
        check_first_drawn(run, lines)

    tour = pictures["tour"]
    check_pairs("tour", tour, VIEW_PAIRS, VIEW_CHANGE_MEAN_MIN, "the view did not move")
    check_pairs("tour", tour, SKY_PAIRS, LIGHT_CHANGE_MEAN_MIN, "F6 did not change the sky")
    drift = changed_cloud_pixels(tour["opening"], tour["opening-later"])
    print(f"home-weather: tour: the clouds drifted over {drift} cloud-region pixels in 2 s on the start card")
    if not drift:
        failures.append("tour: the clouds did not drift in 2 s while the clock ran")
    check_tour_clock(logs["tour"])
    check_pairs("rock", pictures["rock"], LIGHT_PAIRS, LIGHT_CHANGE_MEAN_MIN, "F4 did not change the light")
    check_pairs("rock", pictures["rock"], ROCK_VIEW_PAIRS, VIEW_CHANGE_MEAN_MIN, "the view did not move")
    views = [line for line in logs["tour"] if re.search(r"Home view: .* at tick \d+", line)]
    if (len(views) != 2 or "Home view: live Home" not in views[0]
            or not any("Game ready" in line for line in logs["tour"])):
        failures.append(f"tour: expected live Home, the battle and Home again, saw {views}")

    held = changed_cloud_pixels(pictures["stills"]["still-a"], pictures["stills"]["still-b"])
    print(f"home-weather: stills: {held} cloud-region pixels changed in 3 s under Reduce Motion")
    if held:
        failures.append(f"stills: Reduce Motion did not hold the clouds: {held} pixels changed")

    off_look = mean_difference(pictures["look-off"]["still-a"], pictures["baseline"]["still-a"])
    print(f"home-weather: Clouds Off against no Clouds line: mean difference {off_look:.2f}")
    if off_look > OFF_LOOK_MEAN_MAX:
        failures.append(f"look-off: Clouds Off changed the picture: {off_look:.2f} > {OFF_LOOK_MEAN_MAX}")
    shows = cloud_mean_difference(pictures["stills"]["still-a"], pictures["look-off"]["still-a"])
    print(f"home-weather: Clouds High against Off in the cloud regions: mean difference {shows:.2f}")
    if shows < WEATHER_SHOWS_MEAN_MIN:
        failures.append(f"stills: Clouds High drew nothing visible: {shows:.2f} < {WEATHER_SHOWS_MEAN_MIN}")
    march = cloud_mean_difference(pictures["stills"]["still-a"], pictures["stills-low"]["still-a"])
    print(f"home-weather: Clouds High against Low in the cloud regions: mean difference {march:.2f}")
    if march < HIGH_LOW_MEAN_MIN:
        failures.append(f"stills-low: High and Low look alike (a march that draws nothing is one possible cause):"
                        f" {march:.2f} < {HIGH_LOW_MEAN_MIN}")

    for shot in DAY_SHOTS:
        shows = cloud_mean_difference(pictures["day-off"][shot], pictures["day-high"][shot])
        print(f"home-weather: {shot}: Clouds High against Off in the cloud regions: mean difference {shows:.2f}")
        if shows < WEATHER_SHOWS_MEAN_MIN:
            failures.append(f"day-high: Clouds High drew nothing visible in {shot}:"
                            f" {shows:.2f} < {WEATHER_SHOWS_MEAN_MIN}")

    if "gpu-off" in shots:
        check_gpu_budget()
except (OSError, ValueError, KeyError) as error:
    failures.append(str(error))

if failures:
    sys.exit("home-weather: " + "\nhome-weather: ".join(failures))
PY
}

main() {
    [ "$#" -eq 0 ] || fail 'the weather walk takes no arguments'
    local tree walk run runs=()
    tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
    [ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -n "${PWQ_OUT:-}" ] || fail 'run this walk grouped, through pwq verify'
    cd "$tree"
    [ -x "$tree/target/playtest/aetherfall" ] || fail "expected the queued binary at $tree/target/playtest/aetherfall"
    walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    [ -x "$walk" ] || fail "the DF walker is unavailable at $walk"
    mapfile -t runs < <(weather_selected_runs)
    if ! weather_has_the_gpu_alone; then
        printf 'home-weather: GPU budget NOT MEASURED, other walks may share the GPU (PWQ_WALK_SLOTS=%s); measure it by running this walk alone\n' \
            "${PWQ_WALK_SLOTS:-unset}"
    fi
    for run in "${runs[@]}"; do
        weather_launch "$tree" "$walk" "$run"
    done
    weather_judge "$tree" "${runs[@]}"
    printf '%s\n' 'home-weather: live Home ran with Clouds High, Low and Off; F6, the zooms, the orbit and F9 out and back held.' \
        'home-weather: F4 changed the light in the Rock City preview; that does not show the march drew there.' \
        'home-weather: the march drew (first frames logged, High differs from Low); the clouds drifted, Reduce Motion held them;' \
        'home-weather: Off matched no Clouds line. Open the tour and rock pictures to judge the look: opening and' \
        'home-weather: the stills are at night light; pan, orbit, orbit-back, low and rock original are in daylight.' \
        'home-weather: Compare day-off and day-high for the clouds in full daylight (day-opening, day-low).' \
        'home-weather: High also turns HDR on, which recolours the sky and water; day-low may be a few px apart.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

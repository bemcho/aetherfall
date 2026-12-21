#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# FX-07: the workshop vats' steam (the Settings row "Steam": Off, Low, High).
# Launches at 1280x720, each with its own settings file and walk directory (the walker gives each
# its own XDG data): live Home with its own save, and one of the Rock City preview. Clouds stay
# Off in every run (no line), and the sky stays on. Six launches when the walk has the GPU to
# itself (PWQ_WALK_SLOTS=1, a focused run), else four: the two gpu-* runs and the budget are
# skipped and reported as NOT MEASURED.
#
#  high      Steam High, the clock running. After Begin and full daylight the Month is paused
#            (Space: the steam's clock is not the Month's) and the windows hidden (F1). Two
#            pictures 4 s apart at 222 m (at222-a, at222-b) and two at 146 m (close-a, close-b),
#            then F6 takes the sky away (sky-off).
#  off       the same input with Steam Off: the pictures High is compared with.
#  still     Steam High under Reduce Motion: the same two pairs, which must hold.
#  rock      Steam High under Reduce Motion in the Rock City preview (--rock-city): F4 works
#            only there, live Home's clock owns the light. Original, Dawn, Night, Original.
#  gpu-high, gpu-off
#            the close view, the costly one, held for 20 s with --trace-frames (-f): the median
#            gpu_ms of the last 12 s of each, and High's share over Off held to 0.6 ms. It holds
#            the HDR target and its tonemapping pass too. Only when the walk has the GPU to
#            itself. One walk slot limits this job only: another lane's job may start a walk
#            beside these, so rerun a surprising number before you believe it.
#
# The camera (gt_camera, home/art). The Table opens at 970 m and 60 degrees down, looking north,
# its focus 200 m south of the city root. The vats stand 305 to 320 m east, two 67 to 72 m south
# and two 38 to 43 m north, their mouths 44 to 48 m over the root.
#  - A middle-drag moves the focus 0.001 x the distance a pixel, 0.97 m at 970 m: drag:2:-323:175
#    puts it 313 m east and 30 m south.
#  - A wheel notch is two lines at 0.9 each: 7 notches give 970 x 0.9^14 = 222 m, 2 more 146 m.
#  - A right-drag turns 0.004 rad a pixel: 87 px up tilts from 60 to 40 degrees.
#  - The eye is then 313 m east, 200 m south and 148 m up at 222 m, and 141 m south and 99 m up
#    at 146 m: at least 69 m from the nearest plume's axis, whose bound is at most 36 m wide.
#  - At 222 m the south mouths project to (611,333) and (678,326), the north ones to (614,82) and
#    (659,84); at 146 m the south mouths to (585,309) and (710,297). The steam rises from there
#    and leans up and to the right, downwind.
# The drags move 1 px a motion or so, because the game drops the motion of the frame that presses
# a button and of the one that releases it. All this is arithmetic: open the pictures to check
# the framing.
#
# Judged, in the plume region of each picture: High differs from Off (more than a control region
# left of the vats, which shows what the HDR target alone changes), also with F6 off; High moves
# between the two pictures of a pair; under Reduce Motion it holds; F4 changes the preview (the
# city alone passes that, so it does not prove the steam's light). Logs: High says once that the
# steam is on with 4 vents and that it hid vent cards; Off says neither; no run draws clouds; no
# error, panic, shader failure, weather warning or missing card. The thresholds are first guesses.
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
set -eu
export LC_ALL=C

STEAM_SIZE=1280x720
STEAM_LOOK_RUNS=(high off still rock)
STEAM_RUNS=("${STEAM_LOOK_RUNS[@]}" gpu-high gpu-off)
# This walk's command in pwq.json's verify phase, counted from zero.
STEAM_RUN_INDEX=60
STEAM_PAN='drag:2:-323:175:6.0'
STEAM_TILT='drag:3:0:-87:1.5'

fail() {
    printf 'home-steam: %s\n' "$*" >&2
    exit 1
}

steam_has_the_gpu_alone() {
    [[ ${PWQ_WALK_SLOTS:-} == 1 ]]
}

# The runs this walk launches, one per line.
steam_selected_runs() {
    if steam_has_the_gpu_alone; then
        printf '%s\n' "${STEAM_RUNS[@]}"
    else
        printf '%s\n' "${STEAM_LOOK_RUNS[@]}"
    fi
}

# The Steam value of a run's settings file.
steam_quality() {
    case $1 in
        high | still | rock | gpu-high) printf 'high\n' ;;
        off | gpu-off) printf 'off\n' ;;
        *) fail "no run named $1" ;;
    esac
}

# The runs that hold the steam still use the walk's still flags; the others let it move.
steam_flags() {
    case $1 in
        still | rock) printf '%s\n' "${walk_still_flags[@]}" ;;
        *)
            local flag
            for flag in "${walk_still_flags[@]}"; do
                [[ $flag == --reduce-motion ]] || printf '%s\n' "$flag"
            done
            ;;
    esac
}

# Live Home with its own save, or the Rock City preview, which refuses the live Home flags.
steam_view_flags() {
    local run=$1 save=$2
    case $run in
        rock) printf '%s\n' --rock-city ;;
        *) printf '%s\n' --home --new --age-seed 1 --home-save "$save" ;;
    esac
}

# The render world's line for a visit's first frame with steam, as a walker regex.
STEAM_ON='Home\ssteam:\son'

# Up to the pictures' camera moves. Live Home: the start card (with Steam High also the steam's
# first frame; the two lines come in either order and the walker's log cursor only moves forward,
# so it waits twice for either), Begin, full daylight, the Month paused. The preview has no start
# card. Both then hide the windows.
steam_start() {
    local run=$1 card='Home\s0:\sPromptOpened\(StartCard\)'
    if [[ $run == rock ]]; then
        printf '%s' 'waitlog:Home\sview:\sRock\sCity\sat\stick\s:60' " waitlog:$STEAM_ON:60"
    else
        printf '%s' 'waitlog:Home\sview:\slive\sHome\sat\stick\s:60'
        if [[ $(steam_quality "$run") == high ]]; then
            local either="waitlog:$STEAM_ON|$card:60"
            printf ' %s %s' "$either" "$either"
        else
            printf ' waitlog:%s:60' "$card"
        fi
        printf '%s' ' key:Return:0.1 waitlog:Home\s60\shash\s:45' \
            ' key:space:0.1 waitlog:Home\sspeed:\spaused:15'
    fi
    printf '%s' ' key:F1:0.2 sleep:0.5'
}

# From the opening to the vats at 222 m.
steam_at_222() {
    printf '%s' "at:640:360 $STEAM_PAN at:640:360 scroll:7 at:640:360 $STEAM_TILT at:640:360"
}

steam_steps() {
    local start
    start="$(steam_start "$1") $(steam_at_222)"
    local pairs='sleep:2 shot:at222-a sleep:4 shot:at222-b scroll:2 sleep:2 shot:close-a sleep:4 shot:close-b'
    case $1 in
        high | off)
            printf '%s' "$start $pairs" \
                ' key:F6:0.2 waitlog:Home\ssky\sdisabled:15 sleep:2 shot:sky-off'
            ;;
        still) printf '%s' "$start $pairs" ;;
        rock)
            printf '%s' "$start sleep:2 shot:original" \
                ' key:F4:0.2 waitlog:Home\slight\sdawn$:15 sleep:1 shot:dawn' \
                ' key:F4:0.2 waitlog:Home\slight\snight$:15 sleep:1 shot:night' \
                ' key:F4:0.2 waitlog:Home\slight\soriginal$:15 sleep:1 shot:original-again'
            ;;
        gpu-*) printf '%s' "$start scroll:2 sleep:20" ;;
        *) fail "no run named $1" ;;
    esac
}

# The pictures a run's steps take, one per line, in order.
steam_shots() {
    local step
    for step in $(steam_steps "$1"); do
        [[ $step == shot:* ]] && printf '%s\n' "${step#shot:}"
    done
    return 0
}

steam_out() {
    printf '%s/target/playtest/walk-home-steam-%s\n' "$1" "$2"
}

steam_launch() {
    local tree=$1 walk=$2 run=$3 out quality flags=() view=() frames=()
    out=$(steam_out "$tree" "$run")
    local settings="$out/data/aetherfall/settings.txt" save="$out/save.ron"
    rm -f -- "$settings" "$save" "$out/game.log" "$out/frames.csv" "$out/home-steam-$run"-*.png
    mkdir -p -- "$(dirname -- "$settings")"
    quality=$(steam_quality "$run")
    (umask 077 && printf 'game.steam = %s\n' "$quality" > "$settings")
    mapfile -t flags < <(steam_flags "$run")
    mapfile -t view < <(steam_view_flags "$run" "$save")
    if [[ $run == gpu-* ]]; then
        frames=(-f)
    fi
    printf 'home-steam: %s (Steam %s) in %s\n' "$run" "$quality" "$out"
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "home-steam-$run" -c "$tree" -b target/playtest/aetherfall -S "$STEAM_SIZE" \
        -r 'Home shown after' "${frames[@]}" -i "$(steam_steps "$run")" \
        -- "${flags[@]}" "${view[@]}" ||
        fail "the walker failed for $run in $out"
}

# The pictures and logs of the launched runs, judged together; with the gpu-* runs, the budget too.
steam_judge() {
    local tree=$1 run shots=()
    shift
    for run in "$@"; do
        shots+=("$run=$(steam_shots "$run" | paste -sd, -)")
    done
    python3 -B - "$tree" "$(dirname "${BASH_SOURCE[0]}")/check_home_frames.py" "${shots[@]}" <<'PY'
import csv
import re
import subprocess
import sys
from pathlib import Path
from statistics import median

from PIL import Image, ImageChops, ImageStat

tree, frames_check, *run_shots = sys.argv[1:]
SIZE = (1280, 720)
# Where the steam of the south vats rises at each distance (the header's arithmetic), and a part
# of the city left of the vats that no plume reaches.
PLUME_REGION = {"at222": (580, 80, 760, 340), "close": (540, 60, 860, 330)}
CONTROL_REGION = (40, 380, 300, 640)
# Mean absolute difference over the three channels. First guesses, to be raised or lowered from
# the first run's printed values and pictures.
SHOWS_MEAN_MIN = 4.0
MOVES_MEAN_MIN = 1.5
HELD_MEAN_MAX = 0.6
LIGHT_CHANGE_MEAN_MIN = 4.0
BUDGET_MS = 0.6
TRACE_TAIL_S = 12.0
SHOWN_SHOTS = ("at222-a", "close-a", "sky-off")
MOVING_PAIRS = (("at222-a", "at222-b"), ("close-a", "close-b"))
LIGHT_PAIRS = (("original", "dawn"), ("dawn", "night"), ("night", "original-again"))
HIGH_RUNS = ("high", "still", "rock", "gpu-high")
STEAM_ON = "Home steam: on quality=High vents=4"
CARDS_HID = re.compile(r"Home steam: hid ([0-9]+) vent cards")
error_level = re.compile(r"(^|\s)ERROR\s")
game_error = re.compile(
    r"panicked at|wgpu (error|validation error)|device lost|shadererror|rendererror"
    r"|(shader|render(er| pipeline)?)[^:]* (error|failed|failure)"
    r"|(error (processing|compiling|loading)|failed to (process|compile|load)) shader"
    r"|billows volume",
    re.IGNORECASE,
)
pass_warning = re.compile(r"Home weather: .*(cannot draw|nothing can draw|falls back)|Home steam: no vent card")

failures = []


def out(run):
    return Path(tree) / "target/playtest" / f"walk-home-steam-{run}"


def picture(run, shot):
    path = out(run) / f"home-steam-{run}-{shot}.png"
    with Image.open(path, formats=("PNG",)) as image:
        if image.size != SIZE:
            raise ValueError(f"{path}: expected 1280x720, got {image.size}")
        return image.convert("RGB")


def region_of(shot):
    return PLUME_REGION["at222" if shot not in ("close-a", "close-b", "sky-off") else "close"]


def mean_difference(before, after, box):
    difference = ImageChops.difference(before.crop(box), after.crop(box))
    return sum(ImageStat.Stat(difference).mean) / 3


def check_log(run):
    log = out(run) / "game.log"
    lines = log.read_text(encoding="utf-8").splitlines()
    for line in lines:
        if error_level.search(line) or game_error.search(line):
            failures.append(f"{run}: an error in {log}: {line}")
        if pass_warning.search(line):
            failures.append(f"{run}: a steam warning in {log}: {line}")
        if "Home weather: first frame drawn" in line:
            failures.append(f"{run}: clouds were drawn with the Clouds row off: {line}")
    on = sum(STEAM_ON in line for line in lines)
    hidden = [int(found[1]) for found in map(CARDS_HID.search, lines) if found]
    print(f"home-steam: {run}: {on} 'steam on' line(s), vent cards hidden {hidden}")
    if run in HIGH_RUNS:
        if on != 1:
            failures.append(f"{run}: expected one '{STEAM_ON}' line, saw {on}")
        if len(hidden) != 1 or hidden[0] <= 0:
            failures.append(f"{run}: expected one line hiding vent cards, saw {hidden}")
    elif any("Home steam:" in line for line in lines):
        failures.append(f"{run}: Steam Off logged steam")


def check_steam_shows(pictures):
    for shot in SHOWN_SHOTS:
        high, off = pictures["high"][shot], pictures["off"][shot]
        shows = mean_difference(high, off, region_of(shot))
        control = mean_difference(high, off, CONTROL_REGION)
        print(f"home-steam: {shot}: High against Off: plume region {shows:.2f}, control region {control:.2f}")
        if shows < SHOWS_MEAN_MIN or shows <= control:
            failures.append(f"high: the steam does not show in {shot}: {shows:.2f} (needs {SHOWS_MEAN_MIN}"
                            f" and more than the control's {control:.2f})")


def check_motion(pictures):
    for before, after in MOVING_PAIRS:
        moved = mean_difference(pictures["high"][before], pictures["high"][after], region_of(before))
        held = mean_difference(pictures["still"][before], pictures["still"][after], region_of(before))
        print(f"home-steam: {before} -> {after}: moved {moved:.2f}, under Reduce Motion {held:.2f}")
        if moved < MOVES_MEAN_MIN:
            failures.append(f"high: the steam did not move from {before} to {after}: {moved:.2f} < {MOVES_MEAN_MIN}")
        if held > HELD_MEAN_MAX:
            failures.append(f"still: Reduce Motion did not hold the steam from {before} to {after}:"
                            f" {held:.2f} > {HELD_MEAN_MAX}")


def check_light(frames):
    for before, after in LIGHT_PAIRS:
        change = mean_difference(frames[before], frames[after], region_of(before))
        print(f"home-steam: rock: {before} -> {after} mean difference {change:.2f}")
        if change < LIGHT_CHANGE_MEAN_MIN:
            failures.append(f"rock: F4 did not change the light from {before} to {after}:"
                            f" {change:.2f} < {LIGHT_CHANGE_MEAN_MIN}")


def median_gpu_ms(run):
    path = out(run) / "frames.csv"
    report = subprocess.run([sys.executable, "-B", frames_check, str(path)], capture_output=True, text=True)
    print((report.stdout or report.stderr).strip())
    if report.returncode != 0:
        failures.append(f"{run}: the frame trace {path} failed its check")
        return None
    with path.open(encoding="utf-8", newline="") as trace:
        rows = [(float(row["elapsed_s"]), float(row["gpu_ms"])) for row in csv.DictReader(trace) if row["gpu_ms"]]
    end = rows[-1][0]
    return median(gpu for elapsed, gpu in rows if elapsed >= end - TRACE_TAIL_S)


def check_gpu_budget():
    high, off = median_gpu_ms("gpu-high"), median_gpu_ms("gpu-off")
    if high is None or off is None:
        return
    share = high - off
    verdict = "within" if share <= BUDGET_MS else "OVER"
    print(f"home-steam: gpu-high: median gpu {high:.2f} ms, Off {off:.2f} ms, steam {share:.2f} ms,"
          f" {verdict} the {BUDGET_MS} ms budget")
    if share > BUDGET_MS:
        failures.append(f"gpu-high: the steam costs {share:.2f} ms, over the {BUDGET_MS} ms budget")


try:
    shots = dict(entry.split("=", 1) for entry in run_shots)
    pictures = {run: {shot: picture(run, shot) for shot in names.split(",") if shot} for run, names in shots.items()}
    for run in shots:
        check_log(run)
    check_steam_shows(pictures)
    check_motion(pictures)
    check_light(pictures["rock"])
    if "gpu-off" in shots:
        check_gpu_budget()
except (OSError, ValueError, KeyError, IndexError) as error:
    failures.append(str(error))

if failures:
    sys.exit("home-steam: " + "\nhome-steam: ".join(failures))
PY
}

main() {
    [ "$#" -eq 0 ] || fail 'the steam walk takes no arguments'
    local tree walk run runs=()
    tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
    [ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -n "${PWQ_OUT:-}" ] || fail 'run this walk grouped, through pwq verify'
    cd "$tree"
    [ -x "$tree/target/playtest/aetherfall" ] || fail "expected the queued binary at $tree/target/playtest/aetherfall"
    walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    [ -x "$walk" ] || fail "the DF walker is unavailable at $walk"
    mapfile -t runs < <(steam_selected_runs)
    if ! steam_has_the_gpu_alone; then
        printf 'home-steam: GPU budget NOT MEASURED, other walks may share the GPU (PWQ_WALK_SLOTS=%s); measure it with: pwq focused-verify --run-indices %s\n' \
            "${PWQ_WALK_SLOTS:-unset}" "$STEAM_RUN_INDEX"
    fi
    for run in "${runs[@]}"; do
        steam_launch "$tree" "$walk" "$run"
    done
    steam_judge "$tree" "${runs[@]}"
    printf '%s\n' 'home-steam: the steam shows with Clouds Off and with F6 off, moves, and holds under Reduce Motion.' \
        'home-steam: open the at222, close, sky-off and rock pictures to judge the look and the framing.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

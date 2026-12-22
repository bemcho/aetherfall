#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# What the workshop vats' steam costs, reported and never judged (cost.py). Six runs of live Home at
# 2560x1440 with vsync off and the clock paused, about 7 minutes: Steam Off, Low, High and Off again
# in the plain light, then Off and High with the golden light on. Each run holds three views of the
# vats for 16 s with --trace-frames: present (146 m, 21 degrees down), steep (146 m, 86 degrees) and
# closest (95 m, 86 degrees, where the plumes fill the screen). The camera moves are the steam
# walk's (tools/walk_home_steam.sh), which says where they end.
set -eu
export LC_ALL=C
speed_dir=$(cd "$(dirname "$0")" && pwd -P)
. "$speed_dir/speed.sh"
speed_require_the_card
. "$speed_dir/../walk_home_steam.sh"

SPEED_STEAM_SIZE=2560x1440
SPEED_STEAM_CENTRE=1280:720
SPEED_STEAM_HOLD_S=16
SPEED_STEAM_RUNS=(gpu-off gpu-low gpu-high gpu-off-again gpu-off-golden gpu-high-golden)

speed_steam_quality() {
    case $1 in
        gpu-off | gpu-off-again | gpu-off-golden) printf 'off\n' ;;
        gpu-low) printf 'low\n' ;;
        gpu-high | gpu-high-golden) printf 'high\n' ;;
        *) speed_fail "no steam run named $1" ;;
    esac
}

speed_steam_settings() {
    local quality
    quality=$(speed_steam_quality "$1")
    printf '%s\n' "game.steam = $quality" 'display.mode = windowed' "display.size = $SPEED_STEAM_SIZE" \
        'display.vsync = off'
    case $1 in
        *-golden) printf '%s\n' 'game.gfx_home_look = on' 'game.gfx_aa = taa' ;;
        *) printf 'game.gfx_home_look = off\n' ;;
    esac
}

speed_steam_view() {
    printf '%s' "sleep:$SPEED_STEAM_HOLD_S shot:$1"
}

speed_steam_steps() {
    local quality centre=$SPEED_STEAM_CENTRE
    quality=$(speed_steam_quality "$1")
    printf '%s' "$(steam_live_start "$quality") $(steam_to_the_vats "$centre")" \
        " scroll:4 $(speed_steam_view present)" \
        " $(steam_to_the_steep_view "$centre") $(speed_steam_view steep)" \
        " $(steam_to_the_closest_view "$centre") $(speed_steam_view closest)"
}

speed_steam_time() {
    local tree=$1 walker=$2 run=$3 out
    out=$(steam_prepare "$tree" "$run")
    rm -f -- "$out/frames.csv" "$out/card.csv"
    (umask 077 && speed_steam_settings "$run" >"$out/data/aetherfall/settings.txt")
    printf 'speed steam: %s in %s\n' "$run" "$out"
    speed_record_card "$out/card.csv"
    steam_play "$tree" "$walker" "$run" "$SPEED_STEAM_SIZE" "$(speed_steam_steps "$run")" -f
    speed_stop_card_log
}

# speed_steam_report TREE [RUN whose log failed the steam walk's check...]
speed_steam_report() {
    PYTHONPATH="$speed_dir" python3 -B - "$@" <<'PY'
import sys
from pathlib import Path

from cost import (SAME_CAMERA_ACROSS_LIGHTS_MIN, SAME_CAMERA_MIN, Cost, CostReport, Window,
                  check_drawn, check_log, check_same_camera)

tree, *failed_logs = sys.argv[1:]
VIEWS = ("present", "steep", "closest")
# Each run, the run its camera must be that of, and how alike their stills must be.
CAMERA_PARTNERS = {
    "gpu-low": ("gpu-off", SAME_CAMERA_MIN),
    "gpu-high": ("gpu-off", SAME_CAMERA_MIN),
    "gpu-off-again": ("gpu-off", SAME_CAMERA_MIN),
    "gpu-off-golden": ("gpu-off", SAME_CAMERA_ACROSS_LIGHTS_MIN),
    "gpu-high-golden": ("gpu-off-golden", SAME_CAMERA_MIN),
}
# Each run that draws more than another and that one, which its stills must differ from: the steam
# over Off, and the golden light over the plain one.
DRAWN_OVER = {"gpu-low": "gpu-off", "gpu-high": "gpu-off", "gpu-off-golden": "gpu-off",
              "gpu-high-golden": "gpu-off-golden"}
RUNS = ("gpu-off", *CAMERA_PARTNERS)
PLAIN_OFF = ("gpu-off", "gpu-off-again")
COSTS = (
    Cost("Low", "Low", "gpu-low", PLAIN_OFF),
    Cost("High", "High", "gpu-high", PLAIN_OFF),
    Cost("High, golden light", "High", "gpu-high-golden", ("gpu-off-golden",)),
)


def folder(run):
    return Path(tree) / "target/playtest" / f"walk-home-steam-{run}"


def still(run, view):
    return folder(run) / f"home-steam-{run}-{view}.png"


report = CostReport("speed steam", Window(length_s=12.0, end_before_still_s=2.0))
report.broken.update(failed_logs)
report.failures.extend(f"{run}: its log failed the steam walk's check" for run in failed_logs)
for run in RUNS:
    report.checking(run, check_log, folder(run) / "game.log", run.endswith("-golden"))
    report.time(run, folder(run), {view: still(run, view) for view in VIEWS})
for view in VIEWS:
    for run, (partner, least) in CAMERA_PARTNERS.items():
        report.checking(run, check_same_camera, still(partner, view), still(run, view), least)
    for run, without in DRAWN_OVER.items():
        report.checking(run, check_drawn, still(without, view), still(run, view))
report.finish(VIEWS, COSTS)
PY
}

speed_steam_main() {
    [ "$#" -eq 0 ] || speed_fail 'the steam measurement takes no arguments'
    local run failed_logs=()
    trap speed_stop_card_log EXIT
    steam_setup
    for run in "${SPEED_STEAM_RUNS[@]}"; do
        speed_steam_time "$steam_tree" "$steam_walker" "$run"
    done
    for run in "${SPEED_STEAM_RUNS[@]}"; do
        steam_check_logs "$steam_tree" "$run:$(speed_steam_quality "$run"):0" || failed_logs+=("$run")
    done
    speed_steam_report "$steam_tree" "${failed_logs[@]}"
}

speed_steam_main "$@"

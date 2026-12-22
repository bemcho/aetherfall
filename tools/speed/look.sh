#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# What the golden light in Home costs: the look walk's four launches (tools/walk_home_look.sh) at
# 2560x1440 with --trace-frames, with the setting on and off. Each prints the median gpu_ms of the
# whole run, pauses and F3 included, with no limit, and the card's clock and memory over the run.
# The walk's judgement of the logs and pictures follows: times of a run that is not what it says
# would tell of something else.
set -eu
export LC_ALL=C
speed_dir=$(cd "$(dirname "$0")" && pwd -P)
. "$speed_dir/speed.sh"
speed_require_the_card
. "$speed_dir/../walk_home_look.sh"

speed_look_figures() {
    printf '%s: ' "$tag"
    python3 -B "$speed_dir/check_home_frames.py" "$out/frames.csv" || speed_fail "no frame times in $out"
    printf '%s: ' "$tag"
    python3 -B "$speed_dir/card.py" "$out/card.csv"
}

speed_look_main() {
    [ "$#" -eq 0 ] || speed_fail 'the look measurement takes no arguments'
    local visit run golden_light
    trap speed_stop_card_log EXIT
    look_setup
    for visit in "${look_visits[@]}"; do
        read -r run golden_light <<<"$visit"
        prepare_visit "home-look-speed-$run-$golden_light" "$golden_light"
        rm -f -- "$out/frames.csv" "$out/card.csv"
        speed_record_card "$out/card.csv"
        play_visit "${!run}" -f
        speed_stop_card_log
        speed_look_figures
    done
    look_judge home-look-speed
}

speed_look_main "$@"

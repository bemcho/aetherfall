#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# Home frame times: the home frames walk (tools/walk_home_frames.sh) with --trace-frames, at
# 1920x1080 with vsync off, since vsync would hide every change below 16.7 ms. It prints the frame
# and GPU times of the trace and the card's clock and memory. None of the figures is judged.
# Compare the GPU time: the frame time in the queue also holds waits outside the game.
set -eu
export LC_ALL=C
speed_dir=$(cd "$(dirname "$0")" && pwd -P)
. "$speed_dir/speed.sh"
speed_require_the_card
. "$speed_dir/../walk_home_frames.sh"

trap speed_stop_card_log EXIT
home_frames_prepare home-frames-speed
rm -f -- "$out/frames.csv"
speed_record_card "$out/card.csv"
home_frames_play -f "$@"
speed_stop_card_log
home_frames_check
python3 -B "$speed_dir/check_home_frames.py" "$out/frames.csv"
python3 -B "$speed_dir/card.py" "$out/card.csv"

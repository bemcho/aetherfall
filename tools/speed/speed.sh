#!/usr/bin/env bash
# Shared by the speed measurements in this folder: source it, then call speed_require_the_card
# before anything else. Not a measurement of its own.

speed_fail() {
    printf 'speed: %s\n' "$*" >&2
    exit 1
}

# With PWQ_GPU_TARGET=90 and PWQ_GPU_EXCLUSIVE=1 Dark Factory's walker starts a game only while no
# other game of the queue runs, and lets none start beside it. It ignores the second without the first. Without it a figure would tell of the other games too.
speed_require_the_card() {
    [[ -n ${PWQ_TREE:-} && -n ${PWQ_OUT:-} && ${PWQ_GPU_TARGET:-} == 90 && ${PWQ_GPU_EXCLUSIVE:-} == 1 ]] ||
        speed_fail 'a measurement needs the graphics card to itself: run it with pwq speed'
}

# The card's clocks and the memory in use on it, by any program, twice a second until stopped:
# timestamp, graphics clock, memory clock, memory used, without a header or units.
speed_card_log=''
speed_record_card() {
    local file=$1
    nvidia-smi -i 0 --query-gpu=timestamp,clocks.gr,clocks.mem,memory.used \
        --format=csv,noheader,nounits -lms 500 >"$file" &
    speed_card_log=$!
}

# For the end of a run, and for the script's EXIT trap.
speed_stop_card_log() {
    [[ -n $speed_card_log ]] || return 0
    kill "$speed_card_log" 2>/dev/null || true
    wait "$speed_card_log" 2>/dev/null || true
    speed_card_log=''
}

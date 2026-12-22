#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# Home frame-time walk. pwq verify supplies the playtest binary. A new Month runs at 1920x1080 with
# vsync off, since vsync would hide every change below 16.7 ms, and is seen from the opening view,
# close up and far out. The walk judges no speed: it prints the frame and GPU times of the trace.
# Compare the GPU time. The frame time in the queue also holds waits outside the game.
set -eu
export LC_ALL=C

fail() {
    printf 'home-frames: %s\n' "$*" >&2
    exit 1
}

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
tag=home-frames
out="$tree/target/playtest/walk-$tag"
log="$out/game.log"
save="$out/save.ron"
# The walker sets XDG_DATA_HOME to <out>/data.
settings="$out/data/aetherfall/settings.txt"

rm -f -- "$settings" "$save" "$log" "$out/frames.csv" "$out/$tag"-*.png
mkdir -p -- "$(dirname -- "$settings")"
printf '%s\n' 'display.mode = windowed' 'display.size = 1920x1080' 'display.vsync = off' > "$settings"

# Return presses Begin on the start card. Each wheel notch is two winit lines of a factor 0.9, so
# scroll:14 goes from the opening 970 m to 51 m, and scroll:-20 stops at the 2,400 m limit.
steps='waitlog:Home\sview:\slive\sHome\sat\stick\s:30'
steps="$steps waitlog:Home\s0:\sPromptOpened\(StartCard\):30 sleep:1 key:Return:0.1"
steps="$steps sleep:10 shot:opening"
steps="$steps scroll:14 sleep:10 shot:close-up"
steps="$steps scroll:-20 sleep:10 shot:far-out"
steps="$steps waitlog:Home\s60\shash\s:45"

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1920x1080 \
    -r 'Home shown after' -f -i "$steps" "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --new --age-seed 1 --home-save "$save" || fail 'Dark Factory walk failed'

grep -Fq 'Home view: live Home at tick ' "$log" || fail "live Home was not shown in $log"
grep -Fq 'mode=windowed size=1920x1080 window=1920x1080' "$log" || fail "no 1920x1080 window in $log"
if grep -Eq '(^|[[:space:]])ERROR[[:space:]]|panicked at' "$log"; then
    fail "an error or a panic in $log"
fi
for shot in opening close-up far-out; do
    [ -s "$out/$tag-$shot.png" ] || fail "missing $out/$tag-$shot.png"
done
python3 tools/speed/check_home_frames.py "$out/frames.csv"

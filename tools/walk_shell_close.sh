#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# B037 M3R T7. Keep standalone until the full soldier walk is calibrated.
set -eu
export LC_ALL=C

usage() {
    printf 'Usage: %s shots\n' "$0"
    printf '%s\n' \
        'Run after the soldier modes land. PWQ_TREE must point to a built snapshot.' \
        'Retain the close-view captures for click calibration and visual review before enabling verify.'
}

require_file() {
    if [ ! -f "$1" ] || [ ! -s "$1" ]; then
        printf 'shell-close: missing or empty %s\n' "$1" >&2
        exit 1
    fi
}

case "${1:-}:$#" in
    --help:1) usage; exit 0 ;;
    shots:1) ;;
    *) usage >&2; exit 2 ;;
esac

cd "${PWQ_TREE:?use a built PWQ snapshot after the soldier modes land}"
tree=$PWD
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
tag=shell-close
out="$tree/target/playtest/walk-$tag"
scenario=data/scenarios/shell_close.ron

require_file "$scenario"
if [ -e "$out" ] || [ -L "$out" ]; then
    printf 'shell-close: output already exists: %s\n' "$out" >&2
    exit 1
fi

# The outer Shell and exposed deck coordinates are estimates. Check the kept
# turned/free shots before verify. Clear with an empty box so the outer click
# must restore selection and F after Move can reattach the camera.
# From the planned 8 m follow distance, the two outward wheel steps target
# roughly 39 m and 189 m. Inspect the actual tiers and readouts in the shots.
steps='
    resize:roadside:1280:720 sleep:2 shot:start
    at:640:360 sleep:0.1 drag:1:0:0:0.2
    waitlog:Selected\s1\ssquads:15
    key:f:0.1 waitlog:Following\ssquad\s1\sat\s8\.0\sm:15 sleep:0.5 shot:hand
    scroll:8 sleep:0.5 shot:minimum
    at:640:360 down:Shift_L sleep:0.2 drag:3:120:0:0.8 up:Shift_L sleep:0.5 shot:turned
    at:1000:500 sleep:0.1 drag:1:80:50:0.4
    waitlog:Box\sselected\s0\ssquads:15 sleep:0.5 shot:free
    at:740:398 sleep:0.1 drag:1:0:0:0.2
    waitlog:Selected\s1\ssquads:15 sleep:0.5 shot:outer-selected
    at:920:550 sleep:0.1 drag:3:0:0:0.2
    waitlog:Ordered\s1\ssquads\sto\sStillhold\s[0-9]+,[0-9]+:15
    key:f:0.1 waitlog:Following\ssquad\s1\sat\s8\.0\sm:15 sleep:0.5 shot:refollowed
    key:s:0.2 waitlog:Stopped\s1\ssquads:15 sleep:0.5 shot:stopped
    key:Right:0.2 sleep:0.5 shot:panned
    scroll:-15 sleep:0.5 shot:medium
    scroll:-15 sleep:0.5 shot:wide
'

ROADSIDE_WALK_OUT="$out" WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Game ready' -f -i "$steps" -- "${walk_still_flags[@]}" --skip-menu --seat west --seed 1 --speed 1 \
    --scenario "$scenario" --soldiers full --record "$out/close.log"

for file in game.log close.log close.hashes frames.csv; do
    require_file "$out/$file"
done
for step in $steps; do
    case "$step" in
        shot:*) require_file "$out/$tag-${step#shot:}.png" ;;
    esac
done

if ! grep -Fq 'Agent playtest quit shortcut: F12' "$out/game.log"; then
    printf 'shell-close: missing F12 quit marker in %s\n' "$out/game.log" >&2
    exit 1
fi
if grep -Eq 'Sim [0-9]+: Refused' "$out/game.log"; then
    printf 'shell-close: refused order in %s\n' "$out/game.log" >&2
    exit 1
fi

# The recording includes every submitted command. Any order from the orbit
# adds an extra command. The only Move must target Stillhold deck off spawn.
if ! awk '
    /^\(tick:/ {
        tick = substr($0, 7) + 0
        if ($0 !~ /^\(tick:[0-9]+,seat:West,action:/ || tick <= previous) bad = 1
        previous = tick
        if (++orders == 1) {
            if ($0 !~ /action:Move\(squads:\[1\],to:\(island:0,layer:Deck,cell:\(col:[0-9]+,row:[0-9]+\)\),attack:false\)\)$/ ||
                $0 ~ /cell:\(col:64,row:64\)/) bad = 1
        } else if ($0 !~ /action:Stop\(squads:\[1\]\)\)$/) {
            bad = 1
        }
    }
    END { exit (bad || orders != 2) }
' "$out/close.log"; then
    printf 'shell-close: expected only West Hand 1 Move to Stillhold deck off spawn, then Stop, in %s\n' \
        "$out/close.log" >&2
    exit 1
fi

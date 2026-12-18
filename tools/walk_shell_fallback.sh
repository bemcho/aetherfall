#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# B037 M3R T7. Standalone until B031 and the full soldier runtime are available.
set -efu
export LC_ALL=C

usage() {
    printf 'Usage: %s shots missing|pointer\n' "$0"
    printf '%s\n' \
        'Run each case after B031 and the full soldier runtime land. PWQ_TREE must point to a built snapshot.' \
        'Review the retained captures for click calibration, the friendly capsule and ring, loss, and enemy fog before enabling verify.'
}

fail() {
    printf 'shell-fallback: %s\n' "$*" >&2
    exit 1
}

require_file() {
    [ -f "$1" ] && [ -s "$1" ] || fail "missing or empty $1"
}

case "${1:-}:${2:-}:$#" in
    --help::1) usage; exit 0 ;;
    shots:missing:2|shots:pointer:2) fault=$2 ;;
    *) usage >&2; exit 2 ;;
esac

cd -P -- "${PWQ_TREE:?set PWQ_TREE to the built snapshot after B031 and the full soldier runtime land}"
tree=$PWD
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
tag="shell-fallback-$fault"
binary=target/playtest/aetherfall
scenario=data/scenarios/shell_fallback.ron
tiers='models/shells/high.glb models/shells/medium.glb'
out="$tree/target/playtest/walk-$tag"

[ -f "$walk" ] && [ -x "$walk" ] || fail "no executable walker at $walk"
for path in target target/playtest "$binary"; do
    [ ! -L "$path" ] || fail "source path is a symlink: $tree/$path"
done
[ -f "$binary" ] && [ -x "$binary" ] || fail "no executable playtest binary at $tree/$binary"
if [ "${PWQ_GPU_TARGET:-}" = 90 ]; then
    case "${PWQ_OUT:-}" in
        /*) [ -d "$PWQ_OUT" ] || fail 'parallel walk requires an existing PWQ_OUT' ;;
        *) fail 'parallel walk requires an absolute PWQ_OUT' ;;
    esac
fi
for path in assets data; do
    [ -d "$path" ] || fail "missing $tree/$path"
done
special=$(find assets data ! -type d ! -type f -print -quit)
[ -z "$special" ] || fail "source tree contains a symlink or special file: $special"
require_file data/scenarios/shell_edge.ron
for tier in $tiers; do
    require_file "assets/$tier"
    [ "$(head -c 4 "assets/$tier")" = glTF ] || fail "source GLB needs hydration: $tier"
done

mkdir -- "$out" || fail "cannot create fresh evidence directory: $out"
fixture=$(mktemp -d "$out/.fixture.XXXXXX")
walk_out="$fixture/target/playtest/walk-$tag"
evidence="$out/evidence"
cleanup() {
    status=$?
    trap - EXIT
    if [ -d "$walk_out" ]; then
        mv -T -- "$walk_out" "$evidence" || fail "cannot retain evidence from $walk_out"
    fi
    rm -rf -- "$fixture" || fail "cannot remove private fixture $fixture"
    printf 'shell-fallback: retained artifacts in %s\n' "$out"
    exit "$status"
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM

mkdir -p -- "$fixture/target/playtest" "$fixture/xdg"
cp -R -- assets data "$fixture/"
cp -- "$binary" "$fixture/$binary"
special=$(find "$fixture/assets" "$fixture/data" ! -type d ! -type f -print -quit)
[ -z "$special" ] || fail "copied tree contains a symlink or special file: $special"
# Keep the edge walk's timed loss. Put East #3 on the standing north section,
# outside friendly sight, so it remains a fog control throughout the walk.
awk '
    /seat: East, unit: "Tideline Skirmishers".*col: 0, row: 40/ {
        sub(/col: 0, row: 40/, "col: 0, row: 5")
        changed++
    }
    { print }
    END { exit (changed != 1) }
' data/scenarios/shell_edge.ron > "$fixture/$scenario" || fail 'unsupported shell_edge scenario'

printf 'fault=%s\nscenario=%s\n' "$fault" "$scenario" > "$out/fixture.txt"
for tier in $tiers; do
    model="$fixture/assets/$tier"
    digest=$(sha256sum < "$model")
    digest=${digest%% *}
    size=$(stat -c %s -- "$model")
    printf '%s sha256:%s size:%s\n' "$tier" "$digest" "$size" >> "$out/fixture.txt"
    case "$fault" in
        missing) rm -- "$model" ;;
        pointer)
            printf 'version https://git-lfs.github.com/spec/v1\noid sha256:%s\nsize %s\n' \
                "$digest" "$size" > "$model"
            ;;
    esac
done

# Both LOD failures must be observed before any input. The script stages only
# camera looks. Calibrate the 1280x720 click and move against the kept shots.
warning='\bWARN\b.*Shell\sasset\smodels/shells/(high|medium)\.glb\sfailed\x3a\sFile\('
steps="resize:roadside:1280:720 waitlog:$warning:15 waitlog:$warning:15"
steps="$steps"'
    sleep:0.5 shot:start
    at:640:360 sleep:0.1 drag:1:0:0:0.2
    waitlog:Selected\s1\ssquads:15
    key:f:0.1 waitlog:Following\ssquad\s1\sat\s8\.0\sm:15 sleep:0.5 shot:selected-fallback
    at:930:430 sleep:0.1 drag:3:0:0:0.2
    waitlog:Ordered\s1\ssquads\sto\sThe\sSink\s[0-9]+,[0-9]+:15
    sleep:2 shot:moved
    waitlog:Sim\s[0-9]+\x3a\sCountdownStarted.*SectionId\(13\):55 sleep:0.5 shot:before-loss
    waitlog:Sim\s[0-9]+\x3a\sSquadLost.*SquadId\(2\),\sseat\x3a\sWest,\scause\x3a\sFall:35 shot:fall-loss
    sleep:2 shot:after-loss
    waitlog:Sim\s[0-9]+\x3a\sSectionGone.*SectionId\(13\):30 sleep:0.5 shot:fog
'

# In parallel, an empty ROADSIDE_WALK_OUT selects DF's command walker, which
# accepts a recording inside the tag directory of the supplied PWQ_TREE.
if PWQ_TREE="$fixture" BEVY_ASSET_ROOT="$fixture" ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 NO_COLOR=1 \
    XDG_DATA_HOME="$fixture/xdg/data" XDG_CONFIG_HOME="$fixture/xdg/config" \
    XDG_CACHE_HOME="$fixture/xdg/cache" XDG_STATE_HOME="$fixture/xdg/state" \
    RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$fixture" -b "$binary" -S 1280x720 \
    -r 'Game ready' -f -i "$steps" -- "${walk_still_flags[@]}" --skip-menu --seat west --seed 1 --speed 1 \
    --scenario "$scenario" --soldiers full --record "$walk_out/fallback.log" \
    --script '0 look -28 201 40; 900 look -74 271 40; 1250 look -74 141 40'; then
    :
else
    status=$?
    printf 'shell-fallback: walker exited %s\n' "$status" >&2
    exit "$status"
fi

mv -T -- "$walk_out" "$evidence" || fail "missing walk evidence at $walk_out"
for file in game.log fallback.log fallback.hashes frames.csv; do
    require_file "$evidence/$file"
done
for step in $steps; do
    case "$step" in
        shot:*) require_file "$evidence/$tag-${step#shot:}.png" ;;
    esac
done

move_tick=$(awk '
    NR == 1 { if ($0 !~ /^aetherfall-log 1 data=[0-9a-f]+$/) bad = 1; next }
    NR == 2 { if ($0 !~ /^\(seed:1,scenario:\(/) bad = 1; next }
    {
        tick = substr($0, 7) + 0
        if ($0 !~ /^\(tick:[0-9]+,seat:West,action:Move\(squads:\[1\],to:\(island:6,layer:Deck,cell:\(col:[0-9]+,row:[0-9]+\)\),attack:false\)\)$/) bad = 1
        sub(/^.*cell:\(col:/, "")
        split($0, cell, ",row:")
        if (cell[1] + 0 <= 23 || cell[1] + 0 >= 75 || cell[2] + 0 >= 38) bad = 1
    }
    END { if (bad || NR != 3 || !tick) exit 1; print tick }
' "$evidence/fallback.log") || fail 'expected exactly one West #1 Move east of spawn on The Sink north deck'

ticks=$(awk -v move="$move_tick" '
    /Game ready/ { ready = 1 }
    /Agent playtest quit shortcut: F12/ { quit = 1 }
    match($0, /Shell asset models\/shells\/(high|medium)\.glb failed: /) {
        tier = substr($0, RSTART, RLENGTH)
        if (substr($0, 1, RSTART - 1) !~ /(^|[^[:alnum:]_])WARN([^[:alnum:]_]|$)/ ||
            substr($0, RSTART + RLENGTH) !~ /^File\(/ || ++warnings[tier] != 1) bad = 1
        faults++
    }
    /Selected 1 squads$/ && ready && faults == 2 { selected = 1 }
    /Following squad 1 at 8\.0 m$/ && selected { following = 1 }
    /Ordered 1 squads to The Sink [0-9]+,[0-9]+$/ && following { ordered = 1 }
    match($0, /Sim [0-9]+: /) {
        tick = substr($0, RSTART + 4, RLENGTH - 6) + 0
        event = substr($0, RSTART + RLENGTH)
        if (event ~ /^Refused /) bad = 1
        if (event == "CountdownStarted { section: SectionId(13), by: Some(West) }") {
            if (countdown || !ordered || tick <= move) bad = 1
            countdown = tick
        }
        if (event == "SectionDetached { section: SectionId(13) }") {
            if (detach || !countdown || tick <= countdown) bad = 1
            detach = tick
        }
        if (event ~ /^SquadLost /) {
            if (event != "SquadLost { squad: SquadId(2), seat: West, cause: Fall }" ||
                fall || !detach || tick != detach + 1) bad = 1
            fall = tick
        }
        if (event == "SectionGone { section: SectionId(13) }") {
            if (gone || !fall || tick <= fall) bad = 1
            gone = tick
        }
    }
    END {
        if (bad || faults != 2 || !ready || !quit || !gone) exit 1
        print fall, gone
    }
' "$evidence/game.log") || fail 'expected one file warning per tier, ready and F12 markers, click and move, and only the staged West #2 fall'

if ! awk -F, -v move="$move_tick" -v fall="${ticks% *}" -v gone="${ticks#* }" '
    NR == 1 {
        for (i = 1; i <= NF; i++) {
            if ($i == "tick") tick = i
            if ($i == "squads") squads = i
            if ($i == "seen") seen = i
        }
        next
    }
    {
        if (!tick || !squads || !seen || $tick !~ /^[0-9]+$/ || $seen !~ /^0$/ ||
            $tick + 0 < previous) bad = 1
        previous = $tick + 0
        if (previous < fall) {
            if ($squads !~ /^3$/) bad = 1
            if (previous <= move) before = 1
        } else {
            if ($squads !~ /^2$/) bad = 1
            if (previous > gone) after = 1
        }
    }
    END { exit (bad || !before || !after) }
' "$evidence/frames.csv"; then
    fail 'expected frames through section removal with three squads before loss, two after, and zero visible enemies'
fi

printf 'shell-fallback: captured %s case for visual review\n' "$fault"

#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# B037 M3R T7. Activate in verify only after the soldier modes land.
set -eu
export LC_ALL=C

usage() {
    printf 'Usage: %s shots|motion\n' "$0"
    printf '       %s compare END_TICK\n' "$0"
    printf 'Run each take separately after the soldier modes land. PWQ_TREE must point to a built snapshot.\n'
    printf '%s\n' \
        'Compare the shots take with independent replays of its fight.log through END_TICK, after the final loss.' \
        'Keep each replay companion at target/playtest/walk-shell-fight-replay-MODE/fight.hashes' \
        'with MODE set to full, animated or capsule.'
}

require_file() {
    if [ ! -f "$1" ] || [ ! -s "$1" ]; then
        printf 'shell-fight: missing or empty %s\n' "$1" >&2
        exit 1
    fi
}

last_combat_loss() {
    awk '
        /Sim [0-9]+: SquadLost .*cause: Combat/ {
            match($0, /Sim [0-9]+:/)
            tick = substr($0, RSTART + 4, RLENGTH - 5) + 0
            if (tick > last) last = tick
        }
        END { print last + 0 }
    ' "$1"
}

compare_replays() {
    end_tick=$1
    shift
    reference="$playtest/walk-shell-fight"
    require_file "$reference/game.log"
    require_file "$reference/fight.log"
    require_file "$reference/fight.hashes"
    for mode in full animated capsule; do
        capture="$playtest/walk-shell-fight-replay-$mode/fight.hashes"
        require_file "$capture"
        set -- "$@" "$capture"
    done

    last_loss=$(last_combat_loss "$reference/game.log")
    if ! awk -v end="$end_tick" -v loss="$last_loss" 'BEGIN { exit !(loss > 0 && end + 0 > loss) }'; then
        printf 'shell-fight: END_TICK must follow the last logged combat loss in %s\n' "$reference/game.log" >&2
        exit 1
    fi

    "$playtest/af-headless" replay "$reference/fight.log" --hashes "$reference/fight.hashes" --until "$end_tick"
    exec python3 -B "$tree/tools/check_soldier_replay.py" --end-tick "$end_tick" "$reference/fight.hashes" "$@"
}

take=${1:-}
case "$take:$#" in
    --help:1) usage; exit 0 ;;
    shots:1) tag=shell-fight; set -- ;;
    motion:1) walk_omit_flag --reduce-motion; tag=shell-fight-motion; set -- -V ;;
    compare:2)
        case "$2" in
            ''|*[!0-9]*) usage >&2; exit 2 ;;
        esac
        ;;
    *) usage >&2; exit 2 ;;
esac

cd "${PWQ_TREE:?run this walk through pwq verify after the soldier modes land}"
tree=$PWD
playtest="$tree/target/playtest"
if [ "$take" = compare ]; then
    compare_replays "$2"
fi

walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$playtest/walk-$tag"
scenario=data/scenarios/plateau_firefight.ron

require_file "$scenario"
# Reusing a path would mix evidence and settings. The walker creates the take's
# directory and scratch XDG data. Keep it even if the walk or a check fails.
if [ -e "$out" ]; then
    printf 'shell-fight: output already exists: %s\n' "$out" >&2
    exit 1
fi

# Use the kept 1280x720 M3 start shot for the West #2 selection. F brings
# the camera to 8 m. Wheel back to about 210 m while following so East #6,
# 68 m east of West #2 at spawn, fits in view for the smart right-click.
# The attack points are projection estimates, with the second allowing for
# West #2's advance before Hold. Confirm against the full-mode start,
# targeting and holding shots before enabling this in verify.
steps='
    resize:roadside:1280:720 sleep:0.5 shot:start
    at:525:335 sleep:0.1 drag:1:0:0:0.2
    waitlog:Selected\s1\ssquads:15 shot:selected
    key:f:0.2 waitlog:Following\ssquad\s2\sat\s8\.0\sm:15 sleep:0.5 shot:followed
    scroll:-31 sleep:0.5 shot:targeting
    at:922:360 sleep:0.1 drag:3:0:0:0.2
    sleep:0.5 key:h:0.2 sleep:0.5 shot:holding
    at:911:360 sleep:0.1 drag:3:0:0:0.2
    scroll:11 sleep:0.5 shot:before
    waitlog:Sim\s[0-9]+\x3a\sVolleyFired.*SquadId\(6\):45 shot:volley
    waitlog:Sim\s[0-9]+\x3a\sSquadLost.*SquadId\(6\).*cause\x3a\sCombat:90 shot:loss
    sleep:50 shot:late
'

# Delay the first East wave so East #6 stays at the calibrated click point.
# Keep the second wave from walk_firefight.sh. Only the window can order West.
opponent='0 look -291 0 260;
    240 cmd east Move(squads:[6,7],to:(island:1,layer:Deck,cell:(col:44,row:37)),attack:true);
    900 cmd east Move(squads:[5,8],to:(island:1,layer:Deck,cell:(col:40,row:37)),attack:true)'
ROADSIDE_WALK_OUT="$out" WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Game ready' -f -i "$steps" "$@" -- "${walk_still_flags[@]}" --skip-menu --seat west --seed 1 --speed 1 \
    --scenario "$scenario" --soldiers full --record "$out/fight.log" --script "$opponent"

for file in game.log fight.log fight.hashes frames.csv; do
    require_file "$out/$file"
done
for step in $steps; do
    case "$step" in
        shot:*) require_file "$out/$tag-${step#shot:}.png" ;;
    esac
done
if [ "$take" = motion ]; then
    require_file "$out/$tag.mp4"
fi

# Ground clicks and attack-move produce Move, so they cannot stand in for
# either smart attack. Check the entire sequence of West's recorded orders.
if ! awk '
    BEGIN {
        expected[1] = "Attack(squads:[2],target:Squad(6)))"
        expected[2] = "Hold(squads:[2]))"
        expected[3] = expected[1]
    }
    /^\(tick:[0-9]+,seat:West,action:/ {
        tick = substr($0, 7) + 0
        sub(/^\(tick:[0-9]+,seat:West,action:/, "")
        if ($0 != expected[++orders] || tick <= previous) bad = 1
        previous = tick
    }
    /^\(tick:901,seat:East,action:Move\(squads:\[5,8\],/ { second_wave = 1 }
    END { exit (bad || orders != 3 || !second_wave) }
' "$out/fight.log"; then
    printf 'shell-fight: expected West Attack(2 -> 6), Hold(2), Attack(2 -> 6) and the second East wave in %s\n' \
        "$out/fight.log" >&2
    exit 1
fi

# Keep the raw film, tick/elapsed trace and game log for alignment and frame
# extraction. The named shots are checkpoints, with pose, timing and fog
# review deferred until the full-mode walk can be run.
last_loss=$(last_combat_loss "$out/game.log")
if [ "$last_loss" -eq 0 ] || ! awk -F, -v last_loss="$last_loss" '
    NR == 1 {
        for (i = 1; i <= NF; i++) {
            if ($i == "tick") tick = i
            if ($i == "elapsed_s") elapsed = i
        }
        next
    }
    tick && elapsed && $tick ~ /^[0-9]+$/ && $elapsed + 0 > 0 {
        if ($tick + 0 <= last_loss) before = 1
        # Leave 13 seconds at 20 Hz for the planned 12-second cap and fade.
        if ($tick + 0 >= last_loss + 260 && $tick + 0 >= 901) after = 1
    }
    END { exit !(before && after) }
' "$out/frames.csv"; then
    printf 'shell-fight: expected frames through the second wave and 13 seconds after the last logged combat loss in %s\n' \
        "$out/frames.csv" >&2
    exit 1
fi

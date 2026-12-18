#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# B037 M3R T7. Calibrate the live takes before adding them to verify.
set -eu
export LC_ALL=C

usage() {
    printf 'Usage: %s cluster|pressure|restart\n' "$0"
    printf '%s\n' \
        'Use a built PWQ_TREE snapshot with --soldiers full support.' \
        'Run cluster, then pressure, then restart as separate takes.' \
        'The restart take starts a fresh process for a baseline capture.' \
        'In-match cleanup and the capture-free load matrix need separate verification.'
}

fail() {
    printf 'shell-load: %s\n' "$*" >&2
    exit 1
}

require_file() {
    [ -f "$1" ] && [ -s "$1" ] || fail "missing or empty $1"
}

take=${1:-}
case "$take:$#" in
    --help:1) usage; exit 0 ;;
    cluster:1) tag=shell-load; groups=1 ;;
    pressure:1) tag=shell-load-pressure; groups=5 ;;
    restart:1) tag=shell-load-restart; groups=0 ;;
    *) usage >&2; exit 2 ;;
esac

cd -P "${PWQ_TREE:?run this walk through the queue after the soldier modes land}"
tree=$PWD
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-$tag"
scenario=data/scenarios/shell_load.ron
require_file "$scenario"

stage_tick=240
east_move() {
    printf '; %s cmd east Move(squads:[%s],to:(island:1,layer:Deck,cell:(col:24,row:%s)),attack:false)' \
        "$stage_tick" "$1" "$2"
}

staging='0 look -291 0 260'
steps='resize:roadside:1280:720 sleep:0.5 shot:wide'
case "$take" in
    cluster)
        # One five-member Tideline Hand approaches the central West file.
        staging="$staging$(east_move 29 37)"
        subject='.*SquadId\(29\)'
        ;;
    pressure)
        # All five East files advance on the same tick to load the line.
        staging=$(printf '%s' "$staging" \
            "$(east_move 21,22,23,24 29)" "$(east_move 25,26,27,28 33)" \
            "$(east_move 29,30,31,32 37)" "$(east_move 33,34,35,36 41)" \
            "$(east_move 37,38,39,40 45)")
        subject=''
        ;;
    restart)
        steps="$steps sleep:2.5 shot:baseline"
        ;;
esac
if [ "$take" != restart ]; then
    volley="Sim\s[0-9]+\x3a\sVolleyFired${subject}"
    loss="Sim\s[0-9]+\x3a\sSquadLost${subject}.*cause\x3a\sCombat"
    # West #12 is 30 m west of centre. This is its estimated 1x click
    # point at 260 m. Calibrate against the wide and selected captures.
    # Follow the central file, then use a real middle drag to pan back.
    steps="$steps
        at:540:360 sleep:0.1 drag:1:0:0:0.2
        waitlog:Selected\s1\ssquads:15 shot:selected
        key:f:0.2 waitlog:Following\ssquad\s12\sat\s:15 shot:followed
        scroll:29 sleep:0.5 shot:foreground
        waitlog:$volley:45 shot:volley
        waitlog:$loss:90 shot:loss
        scroll:-29 sleep:0.5 at:640:360 drag:2:-100:0:0.4 sleep:0.5 shot:wide-return"
fi

# Reserve the tag before invoking the walker and retain partial evidence.
# The queue command-walk path allows --record inside the default tag
# directory when ROADSIDE_WALK_OUT is empty.
if [ -e "$out" ] || [ -L "$out" ]; then
    fail "output already exists: $out"
fi
mkdir -p -- "${out%/*}"
mkdir -- "$out"
ROADSIDE_WALK_OUT= XDG_CONFIG_HOME="$out/config" XDG_DATA_HOME="$out/data" \
    WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Game ready' -f -i "$steps" -- "${walk_still_flags[@]}" --skip-menu --seat west --seed 1 --speed 1 \
    --scenario "$scenario" --soldiers full --record "$out/load.log" --script "$staging"

log="$out/game.log"
record="$out/load.log"
frames="$out/frames.csv"
for file in "$log" "$record" "$out/load.hashes" "$frames"; do
    require_file "$file"
done
for step in $steps; do
    case "$step" in
        shot:*) require_file "$out/$tag-${step#shot:}.png" ;;
    esac
done
grep -Fq 'Game ready' "$log" && grep -Fq 'Agent playtest quit shortcut: F12' "$log" ||
    fail "expected readiness and quit markers in $log"

# Camera input should issue no orders. The only recorded commands are the
# staged East moves, stamped by the driver one tick after the script.
if ! awk -v groups="$groups" -v stamp="$((stage_tick + 1))" '
    /^\(tick:/ {
        if ($0 !~ ("^\\(tick:" stamp ",seat:East,action:Move\\(") ||
            $0 !~ /,attack:false\)\)$/) bad = 1
        orders++
    }
    END { exit (bad || orders + 0 != groups) }
' "$record"; then
    fail "expected only $groups staged East moves in $record"
fi

# Squad events and population anchor the captures. They do not measure
# individual Shell falls, solver capacity, rendering cost or cleanup.
loss_tick=0
if [ "$take" != restart ]; then
    grep -Fq 'Selected 1 squads' "$log" && grep -Fq 'Following squad 12 at ' "$log" ||
        fail "expected selection and follow of West Hand 12 in $log"
    loss_tick=$(awk -v after="$stage_tick" -v take="$take" '
        match($0, /Sim [0-9]+:/) {
            tick = substr($0, RSTART + 4, RLENGTH - 5) + 0
            if (tick <= after || (take == "cluster" && $0 !~ /SquadId\(29\)/)) next
            if ($0 ~ /: VolleyFired / && !volley) volley = tick
            if ($0 ~ /: SquadLost .*cause: Combat/ && volley && tick >= volley) {
                print tick
                exit
            }
        }
    ' "$log")
    [ -n "$loss_tick" ] || fail "expected a staged volley followed by a combat loss in $log"
elif grep -Eq 'Sim [0-9]+: (VolleyFired|SquadLost) ' "$log"; then
    fail "unexpected combat event in the fresh-start log $log"
fi

if ! awk -F, -v loss="$loss_tick" '
    NR == 1 {
        for (i = 1; i <= NF; i++) {
            if ($i == "tick") tick = i
            if ($i == "elapsed_s") elapsed = i
            if ($i == "squads") squads = i
        }
        next
    }
    tick && elapsed && squads && $tick ~ /^[0-9]+$/ && $tick + 0 > 0 &&
        $elapsed + 0 > 0 && $squads ~ /^[0-9]+$/ {
        if ($squads + 0 == 40 && (!loss || $tick + 0 < loss)) baseline = 1
        if ($squads + 0 != 40) changed = 1
        if ($squads + 0 < 40 && $tick + 0 > loss) after = 1
    }
    END { exit !(baseline && (loss ? after : !changed)) }
' "$frames"; then
    fail "expected a 40-Hand baseline and the $take population in $frames"
fi

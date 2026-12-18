#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# B037 M3R T7. Standalone until the full-mode inputs and motion are reviewed.
set -efu
export LC_ALL=C

usage() {
    printf 'Usage: %s shots|motion\n' "$0"
    printf 'Run each take separately after the soldier modes land. PWQ_TREE must point to a built snapshot.\n'
}

fail() {
    printf 'shell-edge: %s\n' "$*" >&2
    exit 1
}

require_file() {
    if [ ! -f "$1" ] || [ ! -s "$1" ]; then
        fail "missing or empty $1"
    fi
}

take=${1:-}
case "$take:$#" in
    --help:1) usage; exit 0 ;;
    shots:1) tag=shell-edge; set -- ;;
    motion:1) walk_omit_flag --reduce-motion; tag=shell-edge-motion; set -- -V ;;
    *) usage >&2; exit 2 ;;
esac

cd "${PWQ_TREE:?set PWQ_TREE to the built snapshot after the soldier modes land}"
tree=$PWD
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-$tag"
scenario=data/scenarios/shell_edge.ron
require_file "$scenario"
# The walker creates fresh XDG paths. Keep each take even on failure.
if [ -e "$out" ] || [ -L "$out" ]; then
    fail "output already exists: $out"
fi

# The 1280x720 points are projection estimates. Calibrate them against the
# retained start, approach and side-on shots before adding this walk to verify.
# Move West #1 to the north deck, 16 m inboard of East #3. Follow the control,
# wheel in and Shift-right-drag for a view from over the west rim. The smart
# right-click engages #3. The second turn keeps both decks in the wider view.
# Core 15 starts the countdown for section 13 with West #2 still on its slab.
steps='
    resize:roadside:1280:720 sleep:1 shot:start
    at:640:360 sleep:0.1 drag:1:0:0:0.2
    waitlog:Selected\s1\ssquads:15 shot:selected
    at:491:360 sleep:0.1 drag:3:0:0:0.2
    sleep:9 key:f:0.2 waitlog:Following\ssquad\s1\sat\s:15 sleep:0.5 shot:approach
    scroll:12 sleep:0.5
    at:640:360 down:Shift_L sleep:0.2 drag:3:390:-120:0.8 up:Shift_L
    sleep:0.5 shot:side-on
    at:890:506 sleep:0.1 drag:3:0:0:0.2
    waitlog:Sim\s[0-9]+\x3a\sVolleyFired.*squad\x3a\sSquadId\(1\),\starget\x3a\sSquad\(SquadId\(3\)\):20 shot:rim-volley
    sleep:6 shot:rim-followup sleep:10
    scroll:-15 sleep:0.5
    at:640:360 down:Shift_L sleep:0.2 drag:3:0:-120:0.8 up:Shift_L
    sleep:0.5 shot:section-view
    waitlog:Sim\s[0-9]+\x3a\sCountdownStarted.*SectionId\(13\):60 shot:lean
    waitlog:Sim\s[0-9]+\x3a\sSectionDetached.*SectionId\(13\):45 shot:detached
    waitlog:Sim\s[0-9]+\x3a\sSquadLost.*SquadId\(2\),\sseat\x3a\sWest,\scause\x3a\sFall:15 shot:fall-loss
    sleep:2 shot:descent sleep:4 shot:late-descent
    waitlog:Sim\s[0-9]+\x3a\sSectionGone.*SectionId\(13\):30 sleep:0.5 shot:gap sleep:2
'

# The script only stages the camera. All selection, movement and attack input
# goes through the window. Keep raw logs, hashes, frame timing and motion for
# later frame extraction and review of rim clearance, slab contact and tide.
walk_out=$out
if [ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -n "${PWQ_OUT:-}" ]; then
    # DF's parallel command-walk path derives the same tag directory and
    # allows --record inside it. A nonempty override selects the other path.
    walk_out=
fi
ROADSIDE_WALK_OUT="$walk_out" WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Game ready' -f -i "$steps" "$@" -- "${walk_still_flags[@]}" --skip-menu --seat west --seed 1 --speed 1 \
    --scenario "$scenario" --soldiers full --record "$out/edge.log" --script '0 look -28 201 175'

for file in game.log edge.log edge.hashes frames.csv; do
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

# Check every recorded order, including any accidental order from either turn.
attack_tick=$(awk '
    BEGIN {
        expected[1] = "Move(squads:[1],to:(island:6,layer:Deck,cell:(col:8,row:35)),attack:false))"
        expected[2] = "Attack(squads:[1],target:Squad(3)))"
    }
    NR == 1 { if ($0 !~ /^aetherfall-log 1 data=[0-9a-f]+$/) bad = 1; next }
    NR == 2 { if ($0 !~ /^\(seed:1,scenario:\(/) bad = 1; next }
    {
        tick = substr($0, 7) + 0
        if (!sub(/^\(tick:[0-9]+,seat:West,action:/, "") ||
            $0 != expected[++orders] || tick <= previous) bad = 1
        previous = tick
    }
    END {
        if (bad || orders != 2) exit 1
        print previous
    }
' "$out/edge.log") || fail "expected only West Move(1 to deck 6 cell 8,35) then Attack(1 -> 3) in $out/edge.log"

# Section events are separate simulation ticks even if adjacent screenshots
# land on the same render frame. Leave sub-frame offsets to film review.
gone_tick=$(awk -v attack="$attack_tick" '
    /Selected 1 squads$/ { selected = 1 }
    /Following squad 1 at / && selected { following = 1 }
    match($0, /Sim [0-9]+: /) {
        tick = substr($0, RSTART + 4, RLENGTH - 6) + 0
        event = substr($0, RSTART + RLENGTH)
        if (event ~ /^Refused \{ seat: West,/) bad = 1
        if (event == "VolleyFired { squad: SquadId(1), target: Squad(SquadId(3)) }" &&
            following && tick >= attack && !volley) volley = tick
        if (event == "CountdownStarted { section: SectionId(13), by: Some(West) }") {
            if (countdown || !volley || tick <= volley) bad = 1
            countdown = tick
        }
        if (event == "SectionDetached { section: SectionId(13) }") {
            if (detach || !countdown || tick <= countdown) bad = 1
            detach = tick
        }
        if (event == "SquadLost { squad: SquadId(1), seat: West, cause: Fall }") bad = 1
        if (event == "SquadLost { squad: SquadId(2), seat: West, cause: Fall }") {
            if (fall || !detach || tick != detach + 1) bad = 1
            fall = tick
        }
        if (event == "SectionGone { section: SectionId(13) }") {
            if (gone || !fall || tick <= fall) bad = 1
            gone = tick
        }
    }
    END {
        if (bad || !gone) exit 1
        print gone
    }
' "$out/game.log") || fail "expected selection and follow, rim volley, section 13 countdown and detach, West #2 Fall next tick, and section 13 gone in $out/game.log"

if ! awk -F, -v attack="$attack_tick" -v gone="$gone_tick" '
    NR == 1 {
        for (i = 1; i <= NF; i++) {
            if ($i == "tick") tick = i
            if ($i == "elapsed_s") elapsed = i
        }
        next
    }
    tick && elapsed && $tick ~ /^[0-9]+$/ && $elapsed ~ /^[0-9]+([.][0-9]+)?$/ && $elapsed + 0 > 0 {
        if (!before && $tick + 0 <= attack) before = $elapsed + 0
        if (before && $tick + 0 > gone && $elapsed + 0 > before) after = 1
    }
    END { exit !(before && after) }
' "$out/frames.csv"; then
    fail "expected timed frames before or at the attack and after SectionGone in $out/frames.csv"
fi

#!/bin/sh
# M3 acceptance walk. pwq verify supplies the existing playtest binaries.
# For tracer review, queue this script with --contact-zoom 200 or --contact-zoom 1500.
set -eu
export LC_ALL=C

tag=firefight
contact_zoom=
contact_look_tick=0
if [ "${1:-}" = --contact-zoom ]; then
    case ${2:-} in
        200|1500) contact_zoom=$2 ;;
        *) printf 'firefight: --contact-zoom requires 200 or 1500 metres\n' >&2; exit 2 ;;
    esac
    shift 2
    tag="firefight-${contact_zoom}m"
    # Leave the 260 m view in place through selection, recall and attack-move.
    contact_look_tick=320
fi

tree=${PWQ_TREE:?run this walk through pwq verify}
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-$tag"
scenario=data/scenarios/plateau_firefight.ron
fixture=crates/af_sim/tests/fixtures/plateau_firefight
for file in "$scenario" "$fixture.log" "$fixture.hashes"; do
    if [ ! -s "$file" ]; then
        printf 'firefight: missing scenario or golden fixture from B025: %s\n' "$file" >&2
        exit 1
    fi
done

# Use the queue's output for this tag and require fresh evidence for every shot.
artifacts="game.log frames.csv firefight.log firefight.hashes
    $tag-start.png $tag-selected.png $tag-recalled.png
    $tag-attack_mode.png $tag-advancing.png $tag-contact.png
    $tag-holding.png $tag-late.png"
if [ -n "$contact_zoom" ]; then
    artifacts="$artifacts $tag-tracers.png"
fi
rm -f -- "$out/data/aetherfall/settings.txt"
for artifact in $artifacts; do
    rm -f -- "$out/$artifact"
done

# Clear the selection after storing group 1 so the recall must restore all four squads.
steps='
    resize:roadside:1280:720 sleep:0.5 shot:start
    at:60:80 sleep:0.2 drag:1:1160:600:0.6
    waitlog:Box\sselected\s4\ssquads:15 shot:selected
    down:Control_L sleep:0.1 key:1:0.2 up:Control_L
    at:1030:140 sleep:0.2 drag:1:100:60:0.4
    waitlog:Box\sselected\s0\ssquads:15
    key:1:0.2 waitlog:Selected\s4\ssquads:15 shot:recalled
    at:640:360 sleep:0.2 key:a:0.2 shot:attack_mode
    drag:1:0:0:0.2 sleep:1 shot:advancing
    waitlog:Ping\x3a\sunder\sattack:45 shot:contact
'
if [ -n "$contact_zoom" ]; then
    # Give the look time to reach the camera, then catch a volley at ticks 330–399.
    steps="$steps"'    waitlog:Sim\s3[3-9][0-9]\x3a\sVolleyFired:15 shot:tracers
'
fi
steps="$steps"'    sleep:8 key:h:0.2 sleep:0.5 shot:holding
    waitlog:Sim\s[0-9]+\x3a\sSquadLost.*cause\x3a\sCombat:90
    sleep:24 shot:late
'

# East's two waves are tick-scripted. West acts through the window.
first_wave='Move(squads:[6,7],to:(island:1,layer:Deck,cell:(col:44,row:37)),attack:true)'
second_wave='Move(squads:[5,8],to:(island:1,layer:Deck,cell:(col:40,row:37)),attack:true)'
script="0 look -291 0 260; 100 cmd east $first_wave"
if [ -n "$contact_zoom" ]; then
    script="$script; $contact_look_tick look -291 0 $contact_zoom"
fi
script="$script; 900 cmd east $second_wave"
ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Game ready' -f -i "$steps" "$@" -- --skip-menu --seat west --seed 1 --speed 2 \
    --scenario "$scenario" --record "$out/firefight.log" --script "$script"

for artifact in $artifacts; do
    if [ ! -f "$out/$artifact" ] || [ ! -s "$out/$artifact" ]; then
        printf 'firefight: missing or empty evidence: %s\n' "$out/$artifact" >&2
        exit 1
    fi
done

require_match() {
    if ! grep -m 1 -E -- "$1" "$2"; then
        printf 'firefight: missing %s in %s\n' "$3" "$2" >&2
        exit 1
    fi
}

# The log prefix can have ANSI colour codes between the module colon and space.
require_match '(^|:[^ ]* )Game ready$' "$out/game.log" 'ready marker'
require_match '(^|:[^ ]* )Agent playtest quit shortcut: F12$' "$out/game.log" 'quit shortcut marker'
require_match '(^|:[^ ]* )Sim [0-9]+: VolleyFired \{' "$out/game.log" 'volley'
require_match '(^|:[^ ]* )Sim [0-9]+: SquadLost \{.*cause: Combat \}$' "$out/game.log" 'combat loss'
require_match '(^|:[^ ]* )Ping: under attack ' "$out/game.log" 'under-attack ping'

# The initial box select also logs "Selected 4 squads". Recall must follow the
# empty box and cannot be supplied by another box selection.
if ! awk '
    /(^|:[^ ]* )Box selected [0-9]+ squads$/ {
        boxes++
        if (boxes == 1 && /Box selected 4 squads$/) next
        if (boxes == 2 && /Box selected 0 squads$/) next
        bad = 1
    }
    boxes == 2 && /(^|:[^ ]* )Selected [0-9]+ squads$/ && !recalled {
        if (/Selected 4 squads$/) recalled = 1
        else bad = 1
    }
    END { exit !(boxes == 2 && recalled && !bad) }
' "$out/game.log"; then
    printf 'firefight: expected box select 4, clear to 0, then recall 4 in %s\n' "$out/game.log" >&2
    exit 1
fi

# Get an independent replay endpoint. Window recordings publish on the
# 40-tick cadence from data/balance.ron, so the final frame can be between hashes.
replay_until=$(awk -F, '
    NR == 1 {
        for (i = 1; i <= NF; i++) {
            if ($i == "tick") tick_col = i
            if ($i == "seen") seen_col = i
        }
        next
    }
    tick_col && seen_col {
        if ($tick_col !~ /^[0-9]+$/ || $tick_col + 0 < last_tick) {
            bad = 1
            next
        }
        last_tick = $tick_col + 0
        if (!first_tick && last_tick > 0) {
            first_tick = last_tick
            seen = $seen_col
        }
    }
    END {
        if (bad || !first_tick || seen !~ /^2$/) exit 1
        print last_tick - last_tick % 40
    }
' "$out/frames.csv") || {
    printf 'firefight: expected ordered frame ticks and 2 seen at the first positive tick in %s\n' "$out/frames.csv" >&2
    exit 1
}

# West uses only the window inputs. East uses only the two staged commands,
# stamped one tick after the script times. Their order relative to West can vary.
if ! awk -F, -v first="$first_wave" -v second="$second_wave" -v until="$replay_until" \
    -v look_tick="$contact_look_tick" '
    /^\(tick:/ {
        tick = substr($1, 7) + 0
        if ($1 !~ /^\(tick:[1-9][0-9]*$/ || tick < last_tick) bad = 1
        last_tick = tick
        if ($2 == "seat:West") {
            west++
            if (west == 1 && /,action:Move\(squads:\[1,2,3,4\],to:\(island:1,layer:Deck,cell:\(col:37,row:37\)\),attack:true\)\)$/) {
                move_tick = tick
                next
            }
            if (west == 2 && tick > move_tick && /,action:Hold\(squads:\[[1-4](,[1-4])*\]\)\)$/) next
        } else if ($2 == "seat:East") {
            east++
            if (east == 1 && $0 == "(tick:101,seat:East,action:" first ")") next
            if (east == 2 && $0 == "(tick:901,seat:East,action:" second ")") next
        }
        bad = 1
    }
    END {
        if (look_tick && move_tick > look_tick) exit 1
        exit !(west == 2 && east == 2 && !bad && last_tick < until)
    }
' "$out/firefight.log"; then
    printf 'firefight: expected West deck-centre attack-move then Hold and both scripted East waves covered by the frame trace in %s\n' "$out/firefight.log" >&2
    if [ -n "$contact_zoom" ]; then
        printf 'firefight: the attack-move must be stamped by the contact look at tick %s\n' "$contact_look_tick" >&2
    fi
    exit 1
fi

headless=target/playtest/af-headless
"$headless" replay "$out/firefight.log" --hashes "$out/firefight.hashes" --until "$replay_until"
"$headless" replay "$fixture.log" --hashes "$fixture.hashes" --until 3600

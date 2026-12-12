#!/bin/sh
# M3 acceptance walk. pwq verify supplies the existing playtest binaries.
set -eu
export LC_ALL=C

tree=${PWQ_TREE:?run this walk through pwq verify}
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-firefight"
scenario=data/scenarios/plateau_firefight.ron
fixture=crates/af_sim/tests/fixtures/plateau_firefight
for file in "$scenario" "$fixture.log" "$fixture.hashes"; do
    if [ ! -s "$file" ]; then
        printf 'firefight: missing scenario or golden fixture from B025: %s\n' "$file" >&2
        exit 1
    fi
done

rm -f -- "$out/data/aetherfall/settings.txt" "$out/firefight.log" "$out/firefight.hashes"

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
    sleep:8 key:h:0.2 sleep:0.5 shot:holding
    waitlog:Sim\s[0-9]+\x3a\sSquadLost.*cause\x3a\sCombat:90
    sleep:24 shot:late
'

# East's two waves are tick-scripted. West acts through the window.
opponent='0 look -291 0 260;
    100 cmd east Move(squads:[6,7],to:(island:1,layer:Deck,cell:(col:44,row:37)),attack:true);
    900 cmd east Move(squads:[5,8],to:(island:1,layer:Deck,cell:(col:40,row:37)),attack:true)'
ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t firefight -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Game ready' -f -i "$steps" "$@" -- --skip-menu --seat west --seed 1 --speed 2 \
    --scenario "$scenario" --record "$out/firefight.log" --script "$opponent"

require_match() {
    if ! grep -m 1 -E -- "$1" "$2"; then
        printf 'firefight: missing %s in %s\n' "$3" "$2" >&2
        exit 1
    fi
}

require_match 'Box selected 4 squads' "$out/game.log" 'four-squad box selection'
require_match 'Sim [0-9]+: VolleyFired' "$out/game.log" 'volley'
require_match 'Sim [0-9]+: SquadLost \{.*cause: Combat' "$out/game.log" 'combat loss'
require_match 'Ping: under attack' "$out/game.log" 'under-attack ping'

# The centre ray hits Bellwether's Deck cell (37, 37). Human input is stamped at tick + 1.
require_match '^\(tick:[0-9]+,seat:West,action:Move\(squads:\[1,2,3,4\],to:\(island:1,layer:Deck,cell:\(col:37,row:37\)\),attack:true\)\)$' \
    "$out/firefight.log" 'West attack-move to the deck centre'
require_match '^\(tick:[0-9]+,seat:West,action:Hold\(squads:\[[1-4](,[1-4])*\]\)\)$' \
    "$out/firefight.log" 'West Hold'
require_match '^\(tick:901,seat:East,action:Move\(squads:\[5,8\],' \
    "$out/firefight.log" 'second East wave stamped at tick 901'

awk -F, '
    NR == 1 {
        for (i = 1; i <= NF; i++) {
            if ($i == "tick") tick_col = i
            if ($i == "seen") seen_col = i
        }
        next
    }
    tick_col && seen_col && $tick_col + 0 > 0 {
        tick = $tick_col
        seen = $seen_col
        exit
    }
    END {
        if (!tick) {
            print "firefight: no positive-tick frame with tick and seen columns"
            exit 1
        }
        printf "firefight: tick %s saw %s enemy squads (expected 2)\n", tick, seen
        exit !(seen == 2)
    }
' "$out/frames.csv"

headless=target/playtest/af-headless
"$headless" replay "$out/firefight.log" --hashes "$out/firefight.hashes"
"$headless" replay "$fixture.log" --hashes "$fixture.hashes" --until 3600

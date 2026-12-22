#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# What the weathered city stone costs, reported and never judged (cost.py): the stone walk's house
# street view and canal stop (tools/walk_city_stone.sh) at 2560x1440 with vsync off and motion on,
# about 3 minutes. One launch in the plain light holds each view off, medium, strong and off again
# for 8 s; one with the golden light on holds it off and strong. KP_1 switches the stone within the
# launch, so every time of a view is from one camera.
set -eu
export LC_ALL=C
speed_dir=$(cd "$(dirname "$0")" && pwd -P)
. "$speed_dir/speed.sh"
speed_require_the_card
. "$speed_dir/../walk_city_stone.sh"

SPEED_STONE_HOLD_S=8

# speed_stone_hold VIEW STATE: the stone as it stands, held and pictured as VIEW-STATE.
speed_stone_hold() {
    steps+=" sleep:$SPEED_STONE_HOLD_S shot:$1-$2"
}

# speed_stone_view VIEW LIGHT: LIGHT is plain or golden. The stone is off before and after.
speed_stone_view() {
    speed_stone_hold "$1" off
    stone KP_1 medium
    [[ $2 != plain ]] || speed_stone_hold "$1" medium
    stone KP_1 strong
    speed_stone_hold "$1" strong
    stone KP_1 off
    [[ $2 != plain ]] || speed_stone_hold "$1" off-again
}

speed_stone_steps() {
    start_steps 1280:720
    go_to_street_ne
    go_to_the_weigh_house
    go_to_street_e
    speed_stone_view street-e "$1"
    go_to_the_canal
    speed_stone_view canal "$1"
}

# speed_stone_time LIGHT: one launch; its folder is left in `out`.
speed_stone_time() {
    speed_stone_steps "$1"
    new_run "walk-city-stone-speed-$1"
    mkdir -p -- "$out/data/aetherfall"
    { speed_timed_settings "$1" && printf '%s\n' "$stored_off"; } >"$out/data/aetherfall/settings.txt"
    speed_record_card "$out/card.csv"
    play 2560x1440 -f || speed_fail "the walker failed in $out"
    speed_stop_card_log
}

# speed_stone_report PLAIN_FOLDER GOLDEN_FOLDER
speed_stone_report() {
    PYTHONPATH="$speed_dir" python3 -B - "$@" <<'PY'
import re
import sys
from pathlib import Path

from cost import (SAME_CAMERA_ACROSS_LIGHTS_MIN, BrokenRun, Cost, CostReport, Window, check_drawn,
                  check_log, check_same_camera)

VIEWS = ("street-e", "canal")
# Each launch: its folder, whether the golden light is on, and each state it holds with its still.
PLAIN = (("off", "off"), ("medium", "medium"), ("strong", "strong"), ("off-again", "off-again"))
GOLDEN = (("off-golden", "off"), ("strong-golden", "strong"))
LAUNCHES = ((Path(sys.argv[1]), False, PLAIN), (Path(sys.argv[2]), True, GOLDEN))
# What KP_1 makes of the stone at each view, from off.
SWITCHES = ["medium", "strong", "off"] * len(VIEWS)


def check_stone(log):
    text = log.read_text(errors="replace")
    stored = re.findall(r"City stone: stored choice (.*)$", text, re.M)
    if stored != ["off"]:
        raise BrokenRun(f"expected 'City stone: stored choice off', saw {stored}")
    switched = re.findall(r"City stone: (off|medium|strong) at frame \d+$", text, re.M)
    if switched != SWITCHES:
        raise BrokenRun(f"expected the stone switched {SWITCHES}, saw {switched}")


report = CostReport("speed stone", Window(length_s=5.0, end_before_still_s=1.0))
stills = {}
for folder, golden_light, states in LAUNCHES:
    log, names = folder / "game.log", [state for state, _ in states]
    report.checking_all(names, check_log, log, golden_light)
    report.checking_all(names, check_stone, log)
    for state, shot in states:
        tag = folder.name.removeprefix("walk-")
        stills[state] = {view: folder / f"{tag}-{view}-{shot}.png" for view in VIEWS}
        report.time(state, folder, stills[state])
# The canal's water moves between any two stills, so only the street tells whether the stone shows.
report.checking("strong", check_drawn, stills["off"]["street-e"], stills["strong"]["street-e"])
report.checking("strong-golden", check_drawn, stills["off-golden"]["street-e"],
                stills["strong-golden"]["street-e"])
for view in VIEWS:
    report.checking("off-golden", check_same_camera, stills["off"][view], stills["off-golden"][view],
                    SAME_CAMERA_ACROSS_LIGHTS_MIN)
report.finish(VIEWS, (
    Cost("Medium", "Medium", "medium", ("off", "off-again")),
    Cost("Strong", "Strong", "strong", ("off", "off-again")),
    Cost("Strong, golden light", "Strong", "strong-golden", ("off-golden",)),
))
PY
}

speed_stone_main() {
    [ "$#" -eq 0 ] || speed_fail 'the stone measurement takes no arguments'
    local plain golden
    trap speed_stop_card_log EXIT
    stone_setup
    speed_stone_time plain
    plain=$out
    speed_stone_time golden
    golden=$out
    speed_stone_report "$plain" "$golden"
}

speed_stone_main "$@"

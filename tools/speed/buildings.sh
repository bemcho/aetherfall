#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# What the city's flowing water costs, reported and never judged (cost.py): the canal stop of the
# buildings walk (tools/walk_city_buildings.sh) at 2560x1440 with vsync off and motion on, about 2
# minutes. One launch in the plain light holds the water hidden, shown and hidden again for 8 s
# each; one with the golden light on holds it hidden and shown. KP_0 switches it within the launch,
# so every time of a launch is from one camera.
set -eu
export LC_ALL=C
speed_dir=$(cd "$(dirname "$0")" && pwd -P)
. "$speed_dir/speed.sh"
speed_require_the_card
. "$speed_dir/../walk_city_buildings.sh"

SPEED_WATER_SIZE=2560x1440
SPEED_WATER_HOLD_S=8

# speed_water_hold STATE NAME: the water switched to STATE, held and pictured as NAME.
speed_water_hold() {
    toggle_water "$1"
    steps+=" sleep:$SPEED_WATER_HOLD_S shot:$2"
}

# speed_water_steps LIGHT: LIGHT is plain or golden.
speed_water_steps() {
    steps=''
    expected=()
    load_the_month
    hide_the_windows
    go_to_the_canal
    speed_water_hold Hidden off
    speed_water_hold Shown water
    [[ $1 != plain ]] || speed_water_hold Hidden off-again
}

speed_water_settings() {
    printf '%s\n' 'display.mode = windowed' "display.size = $SPEED_WATER_SIZE" 'display.vsync = off'
    case $1 in
        plain) printf 'game.gfx_home_look = off\n' ;;
        golden) printf '%s\n' 'game.gfx_home_look = on' 'game.gfx_aa = taa' ;;
        *) speed_fail "no light named $1" ;;
    esac
}

# speed_water_time LIGHT: one launch; its folder is left in `out`.
speed_water_time() {
    speed_water_steps "$1"
    prepare_launch
    mkdir -p -- "$out/data/aetherfall"
    speed_water_settings "$1" >"$out/data/aetherfall/settings.txt"
    speed_record_card "$out/card.csv"
    play_launch "$SPEED_WATER_SIZE" -f || speed_fail "the walker failed in $out"
    speed_stop_card_log
}

# speed_water_report PLAIN_FOLDER GOLDEN_FOLDER
speed_water_report() {
    PYTHONPATH="$speed_dir" python3 -B - "$@" <<'PY'
import re
import sys
from pathlib import Path

from cost import (SAME_CAMERA_ACROSS_LIGHTS_MIN, BrokenRun, Cost, CostReport, Window, check_drawn,
                  check_log, check_same_camera)

VIEW = "canal"
# Each launch: its folder, whether the golden light is on, and the states it holds with each one's
# still and water switch.
PLAIN = (("off", "off", "Hidden"), ("water", "water", "Shown"), ("off-again", "off-again", "Hidden"))
GOLDEN = (("off-golden", "off", "Hidden"), ("water-golden", "water", "Shown"))
LAUNCHES = ((Path(sys.argv[1]), False, PLAIN), (Path(sys.argv[2]), True, GOLDEN))


def still(folder, shot):
    return folder / f"{folder.name.removeprefix('walk-')}-{shot}.png"


def check_switches(log, switches):
    seen = re.findall(r"City water: (Hidden|Shown) at frame \d+$", log.read_text(errors="replace"), re.M)
    if seen != switches:
        raise BrokenRun(f"expected the water switched {switches}, saw {seen}")


report = CostReport("speed buildings", Window(length_s=5.0, end_before_still_s=1.0))
stills = {}
for folder, golden_light, states in LAUNCHES:
    log, names = folder / "game.log", [state for state, _, _ in states]
    report.checking_all(names, check_log, log, golden_light)
    report.checking_all(names, check_switches, log, [switch for _, _, switch in states])
    for state, shot, _ in states:
        stills[state] = still(folder, shot)
        report.time(state, folder, {VIEW: stills[state]})
report.checking("water", check_drawn, stills["off"], stills["water"])
report.checking("water-golden", check_drawn, stills["off-golden"], stills["water-golden"])
report.checking("off-golden", check_same_camera, stills["off"], stills["off-golden"],
                SAME_CAMERA_ACROSS_LIGHTS_MIN)
report.finish((VIEW,), (
    Cost("Water", "Water", "water", ("off", "off-again")),
    Cost("Water, golden light", "Water", "water-golden", ("off-golden",)),
))
PY
}

speed_water_main() {
    [ "$#" -eq 0 ] || speed_fail 'the buildings measurement takes no arguments'
    local plain golden
    trap speed_stop_card_log EXIT
    buildings_setup
    speed_water_time plain
    plain=$out
    speed_water_time golden
    golden=$out
    speed_water_report "$plain" "$golden"
}

speed_water_main "$@"

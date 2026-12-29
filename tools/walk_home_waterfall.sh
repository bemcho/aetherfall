#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# The real waterfall in live Home (the Game tab's row "Real waterfall"). Four games at 1280x720, each
# with its own settings file and its own copy of a save that loads paused at noon.
#
#  rows          Reduce Motion. At the fall from 75 m: On (on), 4 s later (held), the row in Settings
#                (row, to look at), Off by keys (off) and On again by keys (on-again).
#  changes       Reduce Motion. Everything that takes the picture apart while the fall stands: the sky
#                off and on (F6), Clouds Ultra, TAA and Render scale 1.5x by keys in Settings, then the
#                battle and back (F9). After each a picture of the fall, to look at.
#  zoom          The water moves, and the walk films it. The settings file holds the unknown value
#                "wild" on 4 GB. Check the Off fallback and turn the fall On through Settings.
#                Two pictures 1 s apart from 93 m, then notch by notch to
#                the 5 m limit with stops at 75, 21, 17 and 5 m.
#  without-maps  Reduce Motion. A city without water/fall: no row (no-row, to look at), and the fall
#                the city always had (today) from the camera of `rows`.
#
# A city without the waterfall's maps, as every release before R8c, has nothing for the first three:
# then the walk runs `without-maps` alone and says so. AETHERFALL_CITY_WALK_DIR names another city.
#
# tools/check_home_waterfall.py judges the logs and the pictures and says what it cannot judge. How
# the water looks is judged by eye, against the owner's sheet; what it costs is not measured here.
#
# The camera, calculated and not yet seen: numpad 5 flies to the canal (185 E, 165 S) at 40 m and 30
# degrees. Seven notches out are 175 m, where a pixel of a middle drag moves the ground 0.175 m; the
# two drags go 27 m east and 122 m south, to (212 E, 287 S) before the lip. The right drag passes
# the tilt's lower limit, 12 degrees, so the limit sets the tilt; `zoom` keeps the 30 degrees, which
# hold the lip near the middle of the picture down to 5 m. A notch is 0.81 of the distance.
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
set -eu
export LC_ALL=C

WATERFALL_SIZE=1280x720
WATERFALL_CENTRE=640:360
# The game drops the motion of a drag's first and last frame: the pointer rests at both ends.
WATERFALL_DRAG_HOLD_S=0.2
# How long a changed picture gets before it is taken: pipelines compile and TAA gathers its frames.
WATERFALL_SETTLE='sleep:4'

fail() {
    printf 'home-waterfall: %s\n' "$*" >&2
    exit 1
}

waterfall_out() {
    printf '%s/target/playtest/walk-home-waterfall-%s\n' "$1" "$2"
}

# Whether the folder of a city holds the waterfall's maps.
waterfall_has_maps() {
    [[ -d $1/water/fall ]]
}

# The cases a city can show, one per line.
waterfall_cases() {
    if waterfall_has_maps "$1"; then
        printf '%s\n' rows changes zoom
    fi
    printf 'without-maps\n'
}

# A case's settings. What sways, drifts or gathers frames is off, so that two pictures of one camera
# can be compared; `changes` switches some of it on itself.
waterfall_settings() {
    local rows=('display.mode = windowed' "display.size = $WATERFALL_SIZE" 'game.gardens = off'
        'game.clouds = off' 'game.gfx_aa = smaa' 'game.gfx_scale = 1' 'game.gfx_home_look = off')
    case $1 in
        rows) rows+=('game.steam = off' 'game.real_waterfall = on') ;;
        without-maps) rows+=('game.steam = off') ;;
        changes) rows+=('game.steam = high' 'game.real_waterfall = on') ;;
        zoom) rows+=('game.steam = off' 'game.gfx_memory = 4' 'game.real_waterfall = wild') ;;
        *) fail "no case named $1" ;;
    esac
    walk_settings "${rows[@]}"
}

# The water of `zoom` moves; Reduce Motion holds it in the others.
waterfall_flags() {
    local flag
    for flag in "${walk_still_flags[@]}"; do
        [[ $1 == zoom && $flag == --reduce-motion ]] || printf '%s\n' "$flag"
    done
}

# Waits for a whole game line, given as a regular expression in which spaces stand for themselves.
waterfall_wait() {
    printf ' waitlog:(?:^|:\\s)%s$:%s' "${1// /\\s}" "${2:-60}"
}

# The city, and in a city with maps also the fall. The fall comes first, unless Home's loading cover
# gave up on it. The walker reads the log only forward, so it waits twice for either.
waterfall_wait_for_the_city() {
    local city='Home: new city ready'
    if [[ $1 == without-maps || $1 == zoom ]]; then
        waterfall_wait "$city" 300
        return
    fi
    local either="(?:$city|Home waterfall: stands)"
    waterfall_wait "$either" 300
    waterfall_wait "$either" 300
}

# F1 and L take the windows and the names off the city.
waterfall_bare_the_table() {
    printf ' at:%s key:F1:0.2' "$WATERFALL_CENTRE"
    waterfall_wait 'Home windows: Hidden'
    printf ' key:L:0.2'
    waterfall_wait 'City names: Hidden'
}

# To the fall from 175 m.
waterfall_fly() {
    local pan="drag:2:-77:-349:2.0:$WATERFALL_DRAG_HOLD_S"
    printf ' at:%s key:KP_5:0.2' "$WATERFALL_CENTRE"
    waterfall_wait 'Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40'
    printf ' scroll:-7 sleep:1 %s at:%s %s at:%s' "$pan" "$WATERFALL_CENTRE" "$pan" "$WATERFALL_CENTRE"
}

# The level view from 75 m whose two boxes the checker compares.
waterfall_fly_to_the_measured_view() {
    waterfall_fly
    printf ' drag:3:0:-80:1.5:%s at:%s sleep:1' "$WATERFALL_DRAG_HOLD_S" "$WATERFALL_CENTRE"
    printf ' scroll:4 %s' "$WATERFALL_SETTLE"
}

waterfall_press() {
    local key
    for key in "$@"; do
        printf ' key:%s:0.2 sleep:0.3' "$key"
    done
}

# Pause, and in it Settings, two rows up from the first; then TABS tabs on. The pointer waits in a
# corner, where no row takes the focus from the keys and no tooltip shows.
waterfall_open_settings() {
    local tabs=$1 presses=(Escape Up Up Return)
    while ((tabs-- > 0)); do
        presses+=(Tab)
    done
    printf ' at:4:4'
    waterfall_press "${presses[@]}"
}

waterfall_close_settings() {
    waterfall_press Escape Escape
    printf ' at:%s' "$WATERFALL_CENTRE"
}

# Steps row ROW of the open tab (the first is 0) with the keys PRESS and applies. Up from the first
# row are Back and Apply, so rows that join a tab below ROW move nothing here.
waterfall_step_a_row() {
    local row=$1 down up=(Up Up) presses=()
    shift
    for ((down = 0; down < row; down++)); do
        presses+=(Down)
        up+=(Up)
    done
    waterfall_press "${presses[@]}" "$@" "${up[@]}" Return
}

# The Game tab is the fifth and Real waterfall its last row: up from the first past Back and Apply.
waterfall_open_the_row() {
    waterfall_open_settings 4
    waterfall_press Up Up Up
}

# Steps the lit Real waterfall row to its other choice and applies. $1: On or Off, as then logged.
waterfall_switch_to() {
    waterfall_press Right Down Return
    waterfall_wait "Home real waterfall: $1"
}

waterfall_rows_steps() {
    waterfall_fly_to_the_measured_view
    printf ' shot:on sleep:4 shot:held'
    waterfall_open_the_row
    printf ' shot:row'
    waterfall_switch_to Off
    waterfall_close_settings
    printf ' %s shot:off' "$WATERFALL_SETTLE"
    waterfall_open_the_row
    waterfall_switch_to On
    waterfall_wait 'Home waterfall: stands'
    waterfall_close_settings
    printf ' %s shot:on-again' "$WATERFALL_SETTLE"
}

waterfall_changes_steps() {
    waterfall_fly_to_the_measured_view
    printf ' shot:before key:F6:0.2'
    waterfall_wait 'Home sky disabled'
    printf ' %s shot:sky-off key:F6:0.2' "$WATERFALL_SETTLE"
    waterfall_wait 'Home sky enabled'
    printf ' %s shot:sky-back' "$WATERFALL_SETTLE"
    # Clouds is the Game tab's third row. Left from Off is its last choice.
    waterfall_open_settings 4
    waterfall_step_a_row 2 Left
    waterfall_wait 'Home weather: first frame drawn quality=Ultra clock=[0-9.]+s'
    waterfall_close_settings
    printf ' %s shot:ultra' "$WATERFALL_SETTLE"
    # Graphics is the third tab: Antialiasing its third row, Render scale its second.
    waterfall_open_settings 2
    waterfall_step_a_row 2 Right
    waterfall_wait 'City look antialiasing: Taa'
    waterfall_close_settings
    printf ' %s shot:taa' "$WATERFALL_SETTLE"
    waterfall_open_settings 2
    waterfall_step_a_row 1 Right
    waterfall_wait 'Render scale: 1.5x, picture 1920x1080, window 1280x720'
    waterfall_close_settings
    printf ' %s shot:scaled key:F9:0.2' "$WATERFALL_SETTLE"
    waterfall_wait 'Battle shown after [0-9]+ ms'
    printf ' sleep:2 key:F9:0.2'
    waterfall_wait 'Home shown after [0-9]+ ms'
    printf ' sleep:1'
    waterfall_fly_to_the_measured_view
    printf ' shot:home-again'
}

waterfall_notches() {
    local notch
    for ((notch = 0; notch < $1; notch++)); do
        printf ' scroll:1 sleep:0.3'
    done
}

waterfall_zoom_steps() {
    waterfall_open_the_row
    waterfall_switch_to On
    waterfall_wait 'Home waterfall: stands'
    waterfall_close_settings
    waterfall_fly
    printf ' scroll:3 %s shot:at93-a sleep:1 shot:at93-b' "$WATERFALL_SETTLE"
    waterfall_notches 1
    printf ' sleep:2 shot:at75'
    waterfall_notches 6
    printf ' sleep:2 shot:at21'
    waterfall_notches 1
    printf ' sleep:2 shot:at17'
    waterfall_notches 7
    printf ' sleep:2 shot:at5'
}

waterfall_without_maps_steps() {
    waterfall_fly_to_the_measured_view
    printf ' shot:today'
    waterfall_open_the_row
    printf ' shot:no-row'
    waterfall_close_settings
}

# The input of one case, on one line.
waterfall_steps() {
    local steps
    steps=$(
        waterfall_wait_for_the_city "$1"
        waterfall_bare_the_table
        case $1 in
            rows) waterfall_rows_steps ;;
            changes) waterfall_changes_steps ;;
            zoom) waterfall_zoom_steps ;;
            without-maps) waterfall_without_maps_steps ;;
            *) fail "no case named $1" ;;
        esac
    ) || return
    printf '%s' "${steps# }"
}

# A folder that shows the city CITY without the waterfall's maps, made of links in the empty FOLDER.
waterfall_hide_the_maps() {
    local city=$1 folder=$2 entry
    mkdir -- "$folder/water"
    for entry in "$city"/*; do
        [[ ${entry##*/} == water ]] || ln -s -- "$entry" "$folder/${entry##*/}"
    done
    for entry in "$city/water"/*; do
        [[ ${entry##*/} == fall ]] || ln -s -- "$entry" "$folder/water/${entry##*/}"
    done
}

# Removes the links alone; a folder that holds anything else stays.
waterfall_remove_the_links() {
    find "$1" -type l -delete
    rmdir -- "$1/water" "$1"
}

# waterfall_play TREE WALKER CASE CITY: one game.
waterfall_play() {
    local tree=$1 walk=$2 name=$3 city=$4 out steps flags=() recording=()
    out=$(waterfall_out "$tree" "$name")
    steps=$(waterfall_steps "$name")
    mapfile -t flags < <(waterfall_flags "$name")
    [[ $name != zoom ]] || recording=(-V)
    mkdir -p -- "$out/data/aetherfall"
    rm -f -- "$out/game.log" "$out/home-waterfall-$name"-*.png
    waterfall_settings "$name" >"$out/data/aetherfall/settings.txt"
    cp -- "$tree/data/home/saves/board_day8.ron" "$out/save.ron"
    printf 'home-waterfall: %s in %s\n' "$name" "$out"
    AETHERFALL_CITY_DIR=$city ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 \
        RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "home-waterfall-$name" -c "$tree" -b target/playtest/aetherfall -S "$WATERFALL_SIZE" \
        -T 600 -F 0 -r 'Home shown after' "${recording[@]}" -i "$steps" \
        -- "${flags[@]}" --home --continue --home-save "$out/save.ron" ||
        fail "the walker failed for $name in $out"
}

waterfall_play_without_maps() {
    local tree=$1 walk=$2 city=$3 bare
    if ! waterfall_has_maps "$city"; then
        waterfall_play "$tree" "$walk" without-maps "$city"
        return
    fi
    bare=$(mktemp -d "$tree/target/playtest/city-without-fall.XXXXXX")
    waterfall_hide_the_maps "$city" "$bare"
    # A walk that fails ends the script, so the links go at its end whatever happened.
    # shellcheck disable=SC2064
    trap "$(printf 'waterfall_remove_the_links %q' "$bare")" EXIT
    waterfall_play "$tree" "$walk" without-maps "$bare"
}

main() {
    local tree walk city name cases=()
    tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
    [[ ${PWQ_GPU_TARGET:-} == 90 && -n ${PWQ_OUT:-} ]] || fail 'run this walk grouped, through pwq verify'
    walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    [[ -x $walk ]] || fail "DF walker unavailable at $walk"
    city=$AETHERFALL_CITY_DIR
    [[ -d $city ]] || fail "no city at $city"
    umask 077
    cd "$tree"

    mapfile -t cases < <(waterfall_cases "$city")
    for name in "${cases[@]}"; do
        case $name in
            without-maps) waterfall_play_without_maps "$tree" "$walk" "$city" ;;
            *) waterfall_play "$tree" "$walk" "$name" "$city" ;;
        esac
    done
    python3 -B "$tree/tools/check_home_waterfall.py" "$tree/target/playtest" "${cases[@]}"
    if ! waterfall_has_maps "$city"; then
        printf 'home-waterfall: NOT PROVEN: %s has no water/fall, so no game drew the real waterfall\n' "$city"
    fi
}

[[ ${BASH_SOURCE[0]} != "$0" ]] || main "$@"

#!/usr/bin/env bash
# Keep city inputs independent of the walk's scratch XDG roots and the caller's
# game settings. Offline walkers can substitute either fixture directory.
# The installed release's own folder in the player's data, as city.rs INSTALLED.folder_in_data
# names it; never the retired city folder of release 51e4bd78.
# Isolated PWQ walks place a private home beside the staged tree. Resolve only
# the read-only installation from the account home. Saves stay in the sandbox.
walk_city_home=$HOME
if [[ -n ${PWQ_TREE:-} && ${BEVY_ASSET_ROOT:-} == "$PWQ_TREE" &&
      $HOME == "${PWQ_TREE%/*}/home" &&
      ( -z ${AETHERFALL_CITY_WALK_DIR:-} || -z ${AETHERFALL_CITY_WALK_LAYOUT_DIR:-} ) ]]; then
    walk_city_home=$(getent passwd "$UID" | cut -d: -f6)
    [[ $walk_city_home == /* ]] || { echo "Cannot locate the installed city home" >&2; exit 1; }
fi
walk_installed_city="$walk_city_home/.local/share/aetherfall/release-2c4e6706-r26/city"
export AETHERFALL_CITY_DIR="${AETHERFALL_CITY_WALK_DIR:-$walk_installed_city}"
export AETHERFALL_CITY_LAYOUT_DIR="${AETHERFALL_CITY_WALK_LAYOUT_DIR:-$walk_installed_city}"

# Keep pictures stable across frame rates, pointer positions and capture times.
# Skip the splash hold and mute audio during unattended runs. The people of the city stand still too:
# a walk that films or times them walking takes --still-people out.
walk_still_flags=(--no-frame-rate --reduce-motion --no-edge-pan --short-splash --no-sky-flashes --no-sound --still-people)
# Keep the sky cards out of live Home pictures, for one plain background. A walk calibrated on live
# Home's plain daylight also stores game.gfx_home_look = off.
walk_live_home_flags=(--no-sky)

walk_omit_flag() {
    local index
    for index in "${!walk_still_flags[@]}"; do
        if [[ ${walk_still_flags[index]} == "$1" ]]; then
            unset 'walk_still_flags[index]'
        fi
    done
}

# Prints a walk's settings file: the walk's own lines, one an argument, and Clouds, Tooltips and the
# hint line off unless one of them names a value. A new player starts with preset clouds and with
# both of the others; the walks keep their pictures and times under today's sky, with no box where
# the pointer rests, and click the News row at the place it has without the hint line. A walk
# with Clouds Ultra has the same sun every day unless it names Clouds over the city, which need Ultra.
walk_settings() {
    local line todays_sky=('game.clouds = off') no_boxes=('game.tooltips = off')
    local no_hint=('game.next_step = off')
    local sunny_days=()
    for line; do
        [[ $line != 'game.clouds = '* ]] || todays_sky=()
        [[ $line != 'game.clouds = ultra' ]] || sunny_days=('game.gfx_city_clouds = off')
    done
    for line; do
        [[ $line != 'game.gfx_city_clouds = '* ]] || sunny_days=()
        [[ $line != 'game.tooltips = '* ]] || no_boxes=()
        [[ $line != 'game.next_step = '* ]] || no_hint=()
    done
    printf '%s\n' "$@" "${todays_sky[@]}" "${sunny_days[@]}" "${no_boxes[@]}" "${no_hint[@]}"
}

# Turns the tooltips off for the walk whose output folder is $1, before the walker starts: a box
# would stand in the pictures wherever the pointer rests on a sign of the battle.
walk_without_tooltips() {
    mkdir -p -- "$1/data/aetherfall"
    walk_settings > "$1/data/aetherfall/settings.txt"
}

# Python launchers read one argument per line.
if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    printf '%s\n' "${walk_still_flags[@]}"
    if [[ ${1:-} == --live-home ]]; then
        printf '%s\n' "${walk_live_home_flags[@]}"
    fi
fi

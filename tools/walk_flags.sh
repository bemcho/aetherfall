#!/usr/bin/env bash
# Keep city inputs independent of the walk's scratch XDG roots and the caller's
# game settings. Offline walkers can substitute either fixture directory.
export AETHERFALL_CITY_DIR="${AETHERFALL_CITY_WALK_DIR:-/home/bemcho/.local/share/aetherfall/city}"
export AETHERFALL_CITY_LAYOUT_DIR="${AETHERFALL_CITY_WALK_LAYOUT_DIR:-/home/bemcho/.local/share/aetherfall/city}"

# Keep pictures stable across frame rates, pointer positions and capture times.
# Skip the splash hold and mute audio during unattended runs.
walk_still_flags=(--no-frame-rate --reduce-motion --no-edge-pan --short-splash --no-sky-flashes --no-sound)
# Preserve the plain background in existing live Home reference pictures.
walk_live_home_flags=(--no-sky)

walk_omit_flag() {
    local index
    for index in "${!walk_still_flags[@]}"; do
        if [[ ${walk_still_flags[index]} == "$1" ]]; then
            unset 'walk_still_flags[index]'
        fi
    done
}

# Python launchers read one argument per line.
if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    printf '%s\n' "${walk_still_flags[@]}"
    if [[ ${1:-} == --live-home ]]; then
        printf '%s\n' "${walk_live_home_flags[@]}"
    fi
fi

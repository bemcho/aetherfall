#!/bin/sh
# Start the game that install.sh has built, without building again. Windows has aether.ps1.
#   sh aether.sh [OPTIONS OF THE GAME]
set -eu
unset CDPATH

say() {
    printf 'aether: %s\n' "$1" >&2
}

stop() {
    say "$1"
    exit 1
}

# The installer notes first which version it has built. A copy without git has no version to ask for.
warn_if_from_another_version() {
    wanted=$(git rev-parse HEAD 2> /dev/null) || return 0
    built=
    [ ! -f target/release/.install-sh ] || read -r built _ < target/release/.install-sh
    [ "$built" = "$wanted" ] ||
        say 'the built game may be from another version than the files here. sh install.sh brings it up to date.'
}

cd "$(dirname "$0")"
[ -x target/release/aetherfall ] || stop 'the game is not built yet. Run sh install.sh first.'
warn_if_from_another_version
export BEVY_ASSET_ROOT="$PWD"
exec ./target/release/aetherfall "$@"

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

# The installer's note begins with the version it has built. There is none after a build of changed
# files, and a copy without git has no version to compare.
warn_if_from_another_version() {
    [ -e .git ] && wanted=$(git rev-parse HEAD 2> /dev/null) || return 0
    built=$(cut -d ' ' -f 1 target/release/.install-sh 2> /dev/null) || return 0
    [ -z "$built" ] || [ "$built" = "$wanted" ] ||
        say 'the built game may be from another version than the files here. sh install.sh brings it up to date.'
}

cd "$(dirname "$0")"
[ -x target/release/aetherfall ] || stop 'the game is not built yet. Run sh install.sh first.'
warn_if_from_another_version
export BEVY_ASSET_ROOT="$PWD"
exec ./target/release/aetherfall "$@"

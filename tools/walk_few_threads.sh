#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
# Live Home on a computer with 4 and with 8 processor threads. Each is one launch held to that many
# threads by taskset, with its own data folder and its own copy of a save, and F12 ends it.
# Bevy's glTF loader starts the next queued file on the stack of the one that waits, so with few IO
# threads the city once overflowed the stack within 4 s. The gardens are on Ultra, which loads the
# most files.
# Every load that waits so keeps its file open, and macOS starts a program with room for 256. Each
# game starts under that soft limit and must raise it itself; the walker and its tools keep theirs.
# The game's own log proves how many threads it had and how many files it could open. The walk
# judges no speed and no picture. So it accepts "the city waits no longer for its first picture":
# that is a timer on the shaders' compiling, which empty shader caches or a busy computer can run
# out in a good run. The gardens must still be fitted, and a file that fails to load still fails.
set -eu

fail() {
    printf 'few-threads: %s\n' "$*" >&2
    exit 1
}

tree=${PWQ_TREE:-$PWD}
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'

# The numbers of the first $1 processor threads this walk may use, for taskset.
first_threads() {
    python3 -c 'import os, sys
print(*sorted(os.sched_getaffinity(0))[:int(sys.argv[1])], sep=",")' "$1"
}

check_no_failure() {
    local failure
    failure=$(grep -m 1 -E \
        '(^|[[:space:]])ERROR[[:space:]]|panicked at|overflowed its stack|fatal runtime error|loading cover expired' \
        "$1") || return 0
    fail "$1: $failure"
}

require_line() {
    grep -Eq "(^|: )$2\$" "$1" || fail "$1: no line '$2'"
}

# play THREADS POOLS: one launch on THREADS processor threads, which the game splits into POOLS.
play() {
    local threads=$1 pools=$2 tag="few-threads-$1" out log picture save game walker_status=0
    out="$tree/target/playtest/walk-$tag"
    log="$out/game.log"
    picture="$out/$tag-home.png"
    save="$out/scratch/board_day8.ron"
    # The walker knows a game by its file's name.
    game="$out/launch/aetherfall"
    mkdir -p -- "$out/data/aetherfall" "$out/scratch" "$out/launch"
    printf '#!/usr/bin/env bash\nulimit -Sn 256 && exec %q "$@"\n' \
        "$tree/target/playtest/aetherfall" > "$game"
    chmod +x -- "$game"
    rm -f -- "${log:?}" "${picture:?}"
    printf '%s\n' 'display.mode = windowed' 'display.size = 1280x720' 'game.gardens = ultra' \
        > "$out/data/aetherfall/settings.txt"
    cp -- "$tree/data/home/saves/board_day8.ron" "$save"

    taskset -c "$(first_threads "$threads")" \
        "$walk" -t "$tag" -c "$tree" -b "$game" -S 1280x720 -T 300 \
        -r 'Home shown after' -i 'waitlog:Home\sgardens:\sfitted\s:180 sleep:5 shot:home' \
        -- "${walk_still_flags[@]}" --home --continue --home-save "$save" || walker_status=$?

    [ -f "$log" ] || fail "no game log at $log (DF walker status $walker_status)"
    # The log goes first: the walker's status does not say why the game ended.
    check_no_failure "$log"
    [ "$walker_status" -eq 0 ] ||
        fail "$log: the game did not open Home and end by its own quit (DF walker status $walker_status)"
    require_line "$log" "Task pool threads: $pools"
    require_line "$log" 'Open files limit: 4096 \(was 256\)'
    require_line "$log" 'Agent playtest quit shortcut: F12'
    require_line "$log" 'Home shown after [0-9]+ ms'
    [ -s "$picture" ] || fail "missing $picture"
}

[ -x "$walk" ] || fail "DF walker unavailable at $walk"
command -v taskset > /dev/null || fail 'taskset is not installed'
usable=$(python3 -c 'import os; print(len(os.sched_getaffinity(0)))')
[ "$usable" -ge 8 ] || fail "needs 8 processor threads, this walk may use $usable"

play 4 'io 1, async compute 2, compute 2'
play 8 'io 2, async compute 4, compute 4'

printf '%s\n' 'few-threads: live Home opened with the city and its gardens on 4 and on 8 processor threads,' \
    'each under a starting limit of 256 open files'

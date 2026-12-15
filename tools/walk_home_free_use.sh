#!/bin/sh
# M14 free-use and close walk, and the closed reload (R090, M14 Task 10). pwq verify supplies the
# playtest binary. Loads a scratch copy of the staged save free_use_d46 (the dawn of day 46, the
# lamp out, Season Board readied, "Close the Month" waiting, clock paused), shoots the close
# dialog, builds Season Board (free) and Fallow Trim (100 Aether) from its first row, presses
# "Close the Month" and shoots the plain summary. The close queues the closed save and logs the
# summary. A second run continues from that save, which must start a new Month at day 1.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-home-free-use"
reload_out="$tree/target/playtest/walk-home-free-use-reload"
staged=data/home/saves/free_use_d46.ron
# Both runs use this copy; the committed save is never written.
save="$out/home-free-use.ron"
if [ ! -s "$staged" ]; then
    printf 'home-free-use: missing or empty staged save: %s\n' "$staged" >&2
    exit 1
fi

# The walker gives each run a private XDG_DATA_HOME at <out>/data. A save the game could not load
# would be renamed to home-free-use.bad*.ron, so old ones go too.
rm -f -- "$out/data/aetherfall/settings.txt" "$out/game.log" "$out/frames.csv" \
    "$out/home-free-use-close_open.png" "$out/home-free-use-board_free.png" \
    "$out/home-free-use-trim_paid.png" "$out/home-free-use-summary.png" \
    "$save" "$out"/home-free-use.bad*.ron \
    "$reload_out/data/aetherfall/settings.txt" "$reload_out/game.log" "$reload_out/frames.csv" \
    "$reload_out/home-free-use-reload-new-month.png"
mkdir -p -- "$out"
cp -- "$staged" "$save"

# The save opens paused at tick 10801 on the close dialog (cards.rs show_the_close_dialog). At
# 1280x720 its first row's button is centred at (640, 300) and "Close the Month" at (640, 460)
# once no row is left. Both builds click the first row: after Season Board, Fallow Trim moves up.
# The paused Home applies each click at once at the held tick.
steps='waitlog:Home\s10801:\sloaded\s.*home-free-use\.ron\shash\s[0-9a-f]{16}:60'
steps="$steps sleep:1 shot:close_open"
steps="$steps at:640:300 drag:1:0:0:0.1"
steps="$steps waitlog:Home\s10801:\sUseBuilt\s.*PLA-2c\.People.*Button:15 sleep:0.5 shot:board_free"
steps="$steps at:640:300 drag:1:0:0:0.1"
steps="$steps waitlog:Home\s10801:\sUseBuilt\s.*PLA-2c\.Planet.*Button:15 sleep:0.5 shot:trim_paid"
steps="$steps at:640:460 drag:1:0:0:0.1"
steps="$steps waitlog:Home\s10801:\sMonthClosed:15 sleep:0.5 shot:summary"

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-free-use -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home ready' -f -i "$steps" "$@" -- \
    --home --continue --home-save "$save" --no-sound

# Fails the walk unless game log $1 has a line containing the fixed text $2.
require_text() {
    if ! grep -Fq -- "$2" "$1"; then
        printf 'home-free-use: no line containing %s in %s\n' "$2" "$1" >&2
        exit 1
    fi
}

# Fails the walk unless game log $1 has a line matching the extended regular expression $2.
require_line() {
    if ! grep -Eq -- "$2" "$1"; then
        printf 'home-free-use: no line matching %s in %s\n' "$2" "$1" >&2
        exit 1
    fi
}

# Fails the walk if game log $1 shows a panic.
refuse_panics() {
    if grep -Fq 'panicked' "$1"; then
        printf 'home-free-use: a panic in %s\n' "$1" >&2
        exit 1
    fi
}

log="$out/game.log"
require_text "$log" 'Home ready'
require_text "$log" "Home 10801: loaded $save hash "
require_line "$log" 'Home [0-9]+: UseBuilt.*PLA-2c\.People.*Button'
require_line "$log" 'Home [0-9]+: UseBuilt.*PLA-2c\.Planet.*Button'
require_line "$log" 'Home [0-9]+: MonthClosed'
# saved_line: "Home <tick>: saved <path> hash <16 hex>"; the close's save and the F12 quit's.
require_line "$log" 'Home [0-9]+: saved .*home-free-use\.ron hash [0-9a-f]{16}'
require_text "$log" 'Home summary: aether 965'
require_text "$log" 'Home summary: aim hearth 57 of 58 missed'
require_text "$log" 'Home summary: aim guard 61 of 60 met'
require_text "$log" 'Home summary: aim purse 965 of 300 met'
refuse_panics "$log"
printf 'home-free-use: close dialog, Season Board free, Fallow Trim 100, the Month closed and saved\n'

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-free-use-reload -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home ready' -f \
    -i 'waitlog:Home:\sthe\ssaved\sMonth\swas\sclosed:60 sleep:2 shot:new-month' "$@" -- \
    --home --continue --home-save "$save" --no-sound

# The closed save starts a new Month: the line from opening it, then the dawn of day 1.
reload_log="$reload_out/game.log"
require_text "$reload_log" 'Home: the saved Month was closed; a new Month begins'
require_text "$reload_log" 'Home 0: DayBegan { day: 1 }'
if ! awk '/Home: the saved Month was closed; a new Month begins/ { closed = 1 }
    closed && /Home 0: DayBegan \{ day: 1 \}/ { found = 1 }
    END { exit !found }' "$reload_log"; then
    printf 'home-free-use-reload: day 1 did not follow the closed line in %s\n' "$reload_log" >&2
    exit 1
fi
refuse_panics "$reload_log"
printf 'home-free-use-reload: the closed save started a new Month at day 1\n'

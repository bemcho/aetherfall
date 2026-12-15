#!/bin/sh
# M11 board walk (R051, M11 Task 12). pwq verify supplies the playtest binary.
# Replays the staged save board_day8.log and shoots the HUD on day 8, the alert Tab flies to,
# the Watch Stair with V held, and the Table again once V is released.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-home-board"
save=data/home/saves/board_day8.log
if [ ! -s "$save" ]; then
    printf 'home-board: missing or empty staged save: %s\n' "$save" >&2
    exit 1
fi

# The walker gives the game a private XDG_DATA_HOME at $out/data.
rm -f -- "$out/data/aetherfall/settings.txt" "$out/game.log" "$out/frames.csv" \
    "$out/home-board-hud_day8.png" "$out/home-board-tab_alert.png" \
    "$out/home-board-watch_stair.png" "$out/home-board-back_on_table.png"

# board_day8.log has no .hashes beside it, so the replay never pauses: after its last command the
# clock runs on. At --speed 8 a Home day takes 7.5 s. The shelf placed on day 1 is built at the
# dawn of day 5; the day-8 shot waits for the dawn of day 8 and then 4 s more, into the Commons
# the save was staged at (tick 1800). No card is open on day 8 (the first one, the Tender card,
# opens at the dawn of day 11), so no Escape is pressed: on a bare Table it would open Pause.
steps='waitlog:Home\s[0-9]+:\sShelfBuilt:90'
steps="$steps waitlog:Home\s[0-9]+:\sDayBegan\s.\sday:\s8\s:60 sleep:4 shot:hud_day8"
steps="$steps key:Tab:0.1 sleep:1 shot:tab_alert"
steps="$steps down:v sleep:1.5 shot:watch_stair up:v sleep:1.5 shot:back_on_table"

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-board -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home ready' -f -i "$steps" "$@" -- \
    --home-replay "$save" --speed 8 --no-sound

log="$out/game.log"

# Fails the walk unless a game.log line matches the extended regex $1, naming the regex.
require_line() {
    if ! grep -Eq -- "$1" "$log"; then
        printf 'home-board: no line matching %s in %s\n' "$1" "$log" >&2
        exit 1
    fi
}

require_line 'Home [0-9]+: ShelfBuilt'
# The alert's log line names its kind as AlertKind::name() does (hud_alerts.rs collect_alerts).
require_line 'Home alert shelf_built: '
require_line 'Home watch stair on'
require_line 'Home watch stair off'
printf 'home-board: ShelfBuilt event and alert, Watch Stair on and off\n'

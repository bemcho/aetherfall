#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# M13 Say walk and reload (R080, M13 Task 14). pwq verify supplies the playtest binary.
# Loads a scratch copy of the staged save say_people_win (day 16, the Say waiting, clock paused),
# shoots the Say card and the Bench panel, hides every window with F1 and shows them back, sets 3x,
# waits for the lamp's rings to burn at the dawns of days 17 and 18 and shoots the Table. The
# walker's F12 quit writes the save. A second run loads that save and must log the quit save's tick
# and hash, still paused.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-home-say"
reload_out="$tree/target/playtest/walk-home-say-reload"
staged=data/home/saves/say_people_win.ron
# Both runs use this copy; the committed save is never written.
save="$out/home-say-save.ron"
if [ ! -s "$staged" ]; then
    printf 'home-say: missing or empty staged save: %s\n' "$staged" >&2
    exit 1
fi

# The walker gives each run a private XDG_DATA_HOME at <out>/data. A save the game could not load
# would be renamed to home-say-save.bad*.ron, so old ones go too.
rm -f -- "$out/data/aetherfall/settings.txt" "$out/game.log" "$out/frames.csv" \
    "$out/home-say-say-card.png" "$out/home-say-bench-panel.png" \
    "$out/home-say-ui-hidden.png" "$out/home-say-ui-shown.png" \
    "$out/home-say-lamp-and-board.png" "$save" "$out"/home-say-save.bad*.ron \
    "$reload_out/data/aetherfall/settings.txt" "$reload_out/game.log" "$reload_out/frames.csv" \
    "$reload_out/home-say-reload-reloaded.png"
for settings_dir in "$out/data/aetherfall" "$reload_out/data/aetherfall"; do
    mkdir -p -- "$settings_dir"
    walk_settings >"$settings_dir/settings.txt"
done
mkdir -p -- "$out"
cp -- "$staged" "$save"

# The save opens paused at tick 3601 with the Say card on top (cards.rs open_say_card). Enter
# (Return) presses Continue: it dismisses the Say and opens the Bench panel, paused. A free Bench
# opens on its first job that costs nothing, so a click leaves Bench 1 idle before Enter, which then
# closes the panel with no command. `=` sets 3x, allowed from day 16. At --speed 4 and
# 3x a Home day lasts 5 s; the rings burn at the dawns of days 17 and 18 (ticks 3840 and 4080).
# PLACE TO CHECK: shot bench-panel. Storm Salt's row now stands under this one; the panel was at its
# full height before, so its first option should not have moved.
bench_1_idle=640:219 # the first option of the panel
steps='waitlog:Home\s3601:\sloaded\s.*home-say-save\.ron\shash\s[0-9a-f]{16}:60'
steps="$steps sleep:2 shot:say-card"
steps="$steps key:Return:0.1 sleep:1 shot:bench-panel"
steps="$steps key:F1:0.1 sleep:1 shot:ui-hidden key:F1:0.1 sleep:1 shot:ui-shown"
steps="$steps at:$bench_1_idle drag:1:0:0:0.1 sleep:0.5 key:Return:0.1 sleep:1 key:equal:0.1"
steps="$steps waitlog:Home\s3840:\sRingBurned\s\{\sleft:\s29\s\}:30"
steps="$steps waitlog:Home\s4080:\sRingBurned\s\{\sleft:\s28\s\}:30"
steps="$steps sleep:1 shot:lamp-and-board"

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-say -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' -i "$steps" "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --continue --home-save "$save" --speed 4

# Fails the walk unless game log $1 has a line containing the fixed text $2.
require_text() {
    if ! grep -Fq -- "$2" "$1"; then
        printf 'home-say: no line containing %s in %s\n' "$2" "$1" >&2
        exit 1
    fi
}

# "<tick> <hash>" of the last "Home <tick>: saved <save> hash <16 hex>" line in game log $1.
last_save() {
    sed -n "s|^.*Home \([0-9][0-9]*\): saved $save hash \([0-9a-f]\{16\}\).*\$|\1 \2|p" "$1" | tail -n 1
}

log="$out/game.log"
require_text "$log" "Home 3601: loaded $save hash "
require_text "$log" 'Home speed: 3x'
if grep -Fq 'Home speed: 3x is locked' "$log"; then
    printf 'home-say: 3x was refused as locked in %s\n' "$log" >&2
    exit 1
fi
require_text "$log" 'Home 3840: RingBurned { left: 29 }'
require_text "$log" 'Home 4080: RingBurned { left: 28 }'
# The F12 quit flushes the save last (driver.rs save_on_quit), so the last saved line is the quit save.
quit_save=$(last_save "$log")
if [ -z "$quit_save" ]; then
    printf 'home-say: no "saved %s" line in %s\n' "$save" "$log" >&2
    exit 1
fi
tick=${quit_save% *}
hash=${quit_save#* }
printf 'home-say: Say card, Bench panel, 3x, rings 29 and 28; quit save tick %s hash %s\n' "$tick" "$hash"

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-say-reload -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' -i 'waitlog:Home\s[0-9]+:\sloaded\s:60 sleep:2 shot:reloaded' "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --continue --home-save "$save"

# The reload opens the quit save's exact state, paused, so its own quit save names the same state.
reload_log="$reload_out/game.log"
require_text "$reload_log" "Home $tick: loaded $save hash $hash"
if [ "$(last_save "$reload_log")" != "$tick $hash" ]; then
    printf 'home-say-reload: the quit save after the reload is not tick %s hash %s in %s\n' \
        "$tick" "$hash" "$reload_log" >&2
    exit 1
fi
printf 'home-say-reload: loaded tick %s hash %s and quit paused on it\n' "$tick" "$hash"

#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# M10 Long Count replay walk. pwq verify supplies the playtest binary.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-home-long-count"
fixture=crates/af_home/tests/fixtures/long_count_day10
for file in "$fixture.log" "$fixture.hashes"; do
    if [ ! -s "$file" ]; then
        printf 'home-long-count: missing or empty fixture: %s\n' "$file" >&2
        exit 1
    fi
done

# The walker gives the game a private XDG_DATA_HOME at $out/data.
rm -f -- "$out/data/aetherfall/settings.txt" "$out/game.log" "$out/frames.csv" \
    "$out/home-long-count-tender_open.png" "$out/home-long-count-day10_dusk.png"
mkdir -p -- "$out/data/aetherfall"
walk_settings >"$out/data/aetherfall/settings.txt"

# The replay pauses at tick 2400, dawn of day 11, where the Tender card opens over the Table.
# Escape puts the card away without a home action (cards.rs close_card_on_escape), so the
# day10_dusk shot shows the Table as the replay left it.
steps='waitlog:Home\sreplay\sdone\s2400:90 sleep:1 shot:tender_open'
steps="$steps key:Escape:0.1 sleep:1 shot:day10_dusk"

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-long-count -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home ready' -i "$steps" "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home-replay "$fixture.log" --speed 16

exec python3 tools/check_home_long_count.py "$out/game.log" "$tree/$fixture.hashes"

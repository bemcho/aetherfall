#!/bin/sh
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
    "$out/home-long-count-day10_dusk.png"

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-long-count -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home ready' -f -i 'sleep:45 shot:day10_dusk' "$@" -- \
    --home-replay "$fixture.log" --speed 16

exec python3 tools/check_home_long_count.py "$out/game.log" "$tree/$fixture.hashes"

#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
set -euo pipefail

tree=${PWQ_TREE:-$(pwd)}
tag=saved-display
out="$tree/target/playtest/walk-$tag"
settings="$out/data/aetherfall/settings.txt"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"

mkdir -p "$(dirname "$settings")"
cat > "$settings" <<'SETTINGS'
display.mode = windowed
display.size = 1920x1080
display.vsync = on
SETTINGS

"$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 2560x1440 \
  -r 'Game ready' -f \
  -i 'sleep:2 shot:match key:Escape:0.2 sleep:0.5 key:Up:0.1 key:Up:0.1 key:Return:0.1 sleep:1 shot:settings' \
  "$@" -- "${walk_still_flags[@]}" --skip-menu --scenario data/scenarios/skeleton.ron

grep -F 'Game ready' "$out/game.log"
printf 'seeded settings: %s\n' "$settings"
identify -format 'captured client dimensions: %wx%h\n' "$out/$tag-settings.png"

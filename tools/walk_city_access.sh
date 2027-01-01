#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# One short Home launch for the paired entrances, lift, residents and the walking rig.
set -euo pipefail
tree=$(cd "${PWQ_TREE:?run the city access walk through pwq focused-verify}" && pwd -P)
cd "$tree"
. "$tree/tools/walk_flags.sh"
walk_omit_flag --still-people
tag=city-access
out="$tree/target/playtest/walk-$tag"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
mkdir -p "$out/data/aetherfall"
cp "$tree/data/home/saves/board_day8.ron" "$out/month.ron"
walk_settings 'display.mode = windowed' 'display.size = 1280x720' 'game.gardens = high' \
    > "$out/data/aetherfall/settings.txt"

# The same paving used by the walker controls. Let the independent ground and skin loads finish.
steps='sleep:1 shot:home key:F1:0.2 waitlog:Home\swindows:\sHidden:10'
steps+=' key:L:0.2 waitlog:City\snames:\sHidden:10 key:g:0.2 at:604:270'
steps+=' waitlog:The\sway\sunder\sthe\scity:\sthe\slift\sis\sin\sservice:45 sleep:1 shot:ground'
steps+=' drag:1:0:0:0.2 waitlog:Walk\sfigure:\sactive\sragdoll\sready:45 sleep:1 shot:standing'
steps+=' down:w down:space sleep:0.34 shot:jump sleep:0.65 up:space up:w sleep:1 shot:landing'
steps+=' key:g:0.2 sleep:0.5 shot:return'
ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 -T 180 \
    -r 'Home shown after' -i "$steps" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --continue --home-save "$out/month.ron"

log="$out/game.log"
for text in 'Agent playtest quit shortcut: F12' 'Home ready' 'City doors: 77 paired entrances ready' \
    'The way under the city: the lift is in service' 'Walk figure: walk-trial://Tidewarden-Bevy.glb,' \
    'Walk figure: ClimbUp ready' 'Walk figure: active ragdoll ready'; do
    grep -Fq "$text" "$log" || { echo "Missing city access evidence for $text" >&2; exit 1; }
done
grep -Eq 'Game: aetherfall .+, revision [0-9a-f]{40}, profile playtest, .+, walk-ragdoll on' "$log"
grep -Fq "City release $(basename "$(dirname "$walk_installed_city")"): loaded" "$log"
grep -Eq 'Home life: people [1-9][0-9]+ dogs [1-9][0-9]* groups [1-9][0-9]*' "$log"
if grep -E 'panicked|incomplete or misaligned leaves|only the square can be walked|Play pieces: .*stands elsewhere|the city lacks|Walk could not use' "$log"; then
    exit 1
fi
for moment in home ground standing jump landing return; do
    test -s "$out/$tag-$moment.png" || { echo "Missing $moment picture" >&2; exit 1; }
done
printf 'City access smoke passed. Check the standing, jump and landing pictures.\n'

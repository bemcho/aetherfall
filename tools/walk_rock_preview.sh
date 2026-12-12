#!/bin/sh
set -eu

tree=${PWQ_TREE:-$PWD}
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
tag=rock-preview
out="$tree/target/playtest/walk-$tag"
log="$out/game.log"

steps='waitlog:Home\sready:30 sleep:1 shot:home-start
key:F9:0.2 waitlog:Game\sready:30 sleep:1 shot:battle-1
key:F9:0.2 waitlog:Home\sready:30 sleep:1 shot:home-return-1
key:F9:0.2 waitlog:Game\sready:30 sleep:1 shot:battle-2
key:F9:0.2 waitlog:Home\sready:30 sleep:1 shot:home-return-2'
# F12 is active in battle. Quit from the final Rock City view via Pause.
steps="$steps
key:Escape:0.2 sleep:0.5 key:Down:0.2 sleep:0.3 key:Down:0.2 sleep:0.3 key:Return:0.2
sleep:0.5 key:Right:0.2 sleep:0.3 key:Return:0.2"

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home ready' -i "$steps"

expected='Agent playtest quit shortcut: F12
Home ready
Game ready
Home ready
Game ready
Home ready'
actual=$(sed -nE 's/.*(Agent playtest quit shortcut: F12|Home ready|Game ready)$/\1/p' "$log")
if [ "$actual" != "$expected" ]; then
    printf '%s\n' "Unexpected Rock City preview log sequence in $log" "$actual" >&2
    exit 1
fi

for shot in home-start battle-1 home-return-1 battle-2 home-return-2; do
    path="$out/$tag-$shot.png"
    if [ ! -s "$path" ]; then
        printf '%s\n' "Missing Rock City preview screenshot $path" >&2
        exit 1
    fi
done

printf '%s\n' "$actual" 'Rock City preview completed two round trips and exited cleanly.'

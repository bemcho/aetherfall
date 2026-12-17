#!/bin/sh
# Five ordinary launches on private displays, sharing only this walk's saved settings and turn.
set -eu
export LC_ALL=C

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

tree=${PWQ_TREE:?Run in grouped DF verify}
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -d "${PWQ_OUT:?}" ] && [ "$(pwd -P)" = "$tree" ] ||
    fail 'Expected grouped DF verify in its pinned checkout'
base="$tree/target/playtest"
news='game.news_from_web = off'

# The walker always supplies the playtest flag. Consume it here and keep the game
# in the same session so window discovery and cleanup still work.
if [ "${0##*/}" = launch-splash ]; then
    out=${0%/*}
    [ "$#" -eq 1 ] && [ "$1" = --agent-playtest ] &&
        [ "$XDG_DATA_HOME" = "$out/data" ] && [ "$XDG_CONFIG_HOME" = "$out/config" ] &&
        [ "$XAUTHORITY" = "$out/xauthority" ] && [ -n "$DISPLAY" ] &&
        [ -z "${WAYLAND_DISPLAY+x}${WAYLAND_SOCKET+x}" ] ||
        fail 'Expected the isolated walker launch'
    data="$XDG_DATA_HOME/aetherfall"
    [ "$(grep '^game\.news_from_web' "$data/settings.txt")" = "$news" ] ||
        fail 'Web news must be disabled before launch'
    export XDG_RUNTIME_DIR="$out/runtime" XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state"
    "$base/aetherfall" --no-sound --home --new --age-seed 1 --home-save "$data/month.ron"
    echo 'Splash walk clean exit'
    exit 0
fi

walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,aetherfall::splash=debug,gt_playtest=info'
umask 077
out=$(mktemp -d "$base/walk-splash.XXXXXX")
echo "Splash evidence in $out"
tag=${out##*/walk-}
settings="$out/data/aetherfall/settings.txt"
mkdir -p "${settings%/*}" "$out/config" "$out/runtime"
export XAUTHORITY="$out/xauthority"
launcher="$out/launch-splash"
install -m 700 -- "$0" "$launcher"
trap 'rm -f -- "$launcher"' EXIT

quit='sleep:1 at:0:0 key:Escape:0.2 sleep:1 key:Down:0.2 key:Down:0.2 key:Return:0.2 sleep:2 key:Right:0.2 sleep:1 key:Return:0.2 waitlog:^Splash\swalk\sclean\sexit$:30'

capture() {
    label=$1
    size=$2
    : > "$XAUTHORITY"
    printf '%s\n' 'display.mode = windowed' "display.size = $size" \
        'display.reduce_motion = off' "$news" > "$settings"
    home="waitlog:Splash\sclosed\safter:30 sleep:0.5 shot:$label-home"
    shots="$label $label-home"
    if [ "$label" = skip ]; then
        # F3 changes views only when Pause is closed.
        steps="sleep:0.3 shot:skip key:Escape:0.1 $home key:F3:0.15 waitlog:Home\sview:\sRock\sCity\sat\stick:30"
    else
        steps="sleep:1.1 shot:$label waitlog:Splash\sfading:30 sleep:0.1 shot:$label-fade $home"
        shots="$shots $label-fade"
    fi
    "$walk" -t "$tag" -c "$tree" -b "$launcher" -S "$size" \
        -r 'Home view: live Home' -i "$steps $quit"
    log="$out/$label.log"
    cp "$out/game.log" "$log"
    grep -Fq "Display settings: file=$settings mode=windowed size=$size window=$size" "$log" &&
        grep -Fq 'Home news: source set' "$log" && grep -Fxq 'Splash walk clean exit' "$log" ||
        fail "Missing startup or exit evidence in $log"
    if grep -Eq 'Home news: fetch|Agent playtest quit shortcut|reduce motion forced on|no fetch under --agent-playtest| ERROR|panicked at|Splash picture .*failed|Splash picture .*still loading' "$log"; then
        fail "Unexpected fetch, playtest or load error in $log"
    fi
    for shot in $shots; do
        path="$out/$tag-$shot.png"
        [ "$(identify -format '%m %wx%h' "$path")" = "PNG $size" ] || fail "Invalid shot at $path"
    done
}

capture rock-city 1920x1080
capture oriel-lakes 1920x1080
capture undercliff 1920x1080
capture skip 1920x1080
capture small 720x400

python3 - "$out" <<'PY'
from pathlib import Path
import re
import sys

normal = []
for label, picture in [('rock-city', 'rock-city'), ('oriel-lakes', 'oriel-lakes'),
                       ('undercliff', 'undercliff'), ('skip', 'rock-city'), ('small', 'oriel-lakes')]:
    path = Path(sys.argv[1]) / f'{label}.log'
    log = path.read_text()
    shown, = re.finditer(r'Home shown after (\d+) ms', log)
    closed, = re.finditer(r'Splash closed after (\d+) ms: ([\w-]+)', log)
    if shown.start() >= closed.start() or closed[2] != picture:
        sys.exit(f'Expected Home followed by {picture} closing in {path}')
    elapsed = int(closed[1])
    if label == 'skip':
        if elapsed >= min(normal) or 'Home view: Rock City at tick' not in log[closed.end():]:
            sys.exit(f'Escape did not reveal unpaused Home early in {path}')
    elif elapsed < 3000 or 'Splash fading' not in log[shown.end():closed.start()]:
        sys.exit(f'Missing hold or fade in {path}')
    else:
        normal.append(elapsed)
    print(f'{label} Home shown at {shown[1]} ms, {picture} closed at {elapsed} ms')
PY

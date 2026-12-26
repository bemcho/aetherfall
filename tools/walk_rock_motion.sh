#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$PWQ_TREE/tools/walk_flags.sh"
walk_omit_flag --reduce-motion
# Standalone grouped DF verify walk for the ordinary Rock City preview.
set -eu

size=1280x720
visual_ready='M019 Rock City Table visible'
clean_exit='M019 ordinary Rock City process exited cleanly'

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

check_settings() {
    [ -f "$settings" ] && [ ! -L "$settings" ] &&
        grep -Fxq 'display.mode = windowed' "$settings" &&
        grep -Fxq "display.size = $size" "$settings" &&
        grep -Fxq 'game.gfx_aa = smaa' "$settings" &&
        [ "$(grep '^display\.reduce_motion' "$settings")" = "display.reduce_motion = $motion" ] ||
        fail "Expected private windowed settings with Reduce Motion $motion in $settings"
}

tree=${PWQ_TREE:?Run this adapter in grouped DF verify}
for path in "$tree" "${PWQ_OUT:-}"; do
    case "$path" in
        /*) ;;
        *) fail 'Expected absolute PWQ_TREE and PWQ_OUT' ;;
    esac
done
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -d "$PWQ_OUT" ] && [ "$(pwd -P)" = "$tree" ] ||
    fail 'Expected grouped DF verify in its pinned checkout'
base="$tree/target/playtest"
binary="$base/aetherfall"
[ ! -L "$tree/target" ] && [ ! -L "$base" ] &&
    [ -f "$binary" ] && [ -x "$binary" ] && [ ! -L "$binary" ] ||
    fail "Expected the queued binary at $binary"

if [ "${0##*/}" = launch-rock-motion ]; then
    out=${AF_ROCK_MOTION_OUT:?Launch must come from the Rock City motion walk}
    case "$out" in
        "$base"/walk-rock-motion.*) motion=off ;;
        "$base"/walk-rock-motion-reduced.*) motion=on ;;
        *) fail 'Invalid Rock City motion walk output directory' ;;
    esac
    [ "$0" = "$out/launch-rock-motion" ] && [ "$(realpath -e -- "$out")" = "$out" ] &&
        [ "${XDG_DATA_HOME:-}" = "$out/data" ] && [ "${XDG_CONFIG_HOME:-}" = "$out/config" ] &&
        [ "${BEVY_ASSET_ROOT:-}" = "$tree" ] && [ "${XAUTHORITY:-}" = "$out/xauthority" ] ||
        fail 'Expected the private Rock City walker paths'
    case ${DISPLAY:-} in
        :[0-9]*) number=${DISPLAY#:} ;;
        *) fail 'Expected a private Xvfb display' ;;
    esac
    case "$number" in
        *[!0-9]*) fail 'Expected a private Xvfb display' ;;
    esac
    [ "$number" != "${AF_ROCK_MOTION_HOST_DISPLAY:?Missing inherited display guard}" ] &&
        [ -z "${WAYLAND_DISPLAY+x}${WAYLAND_SOCKET+x}" ] ||
        fail 'Refusing a host display'
    # Each private Settings file controls Reduce Motion.
    [ "$#" -eq 1 ] && [ "$1" = --agent-playtest ] ||
        fail 'Expected only the standard walker launch flag'
    for path in "$out/data" "$out/data/aetherfall" "$out/config" "$out/runtime" "$out/cache" "$out/state"; do
        [ -d "$path" ] && [ ! -L "$path" ] || fail "Expected a private walk directory at $path"
    done
    [ -f "$XAUTHORITY" ] && [ ! -L "$XAUTHORITY" ] || fail 'Expected private Xauthority'
    settings="$out/data/aetherfall/settings.txt"
    check_settings
    export XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state" XDG_RUNTIME_DIR="$out/runtime"
    printf '%s\n' "M019 ordinary Rock City launch on $DISPLAY with $settings"

    # The walker's waitlog bounds the probe and fails on a blank window.
    python3 -B "$tree/tools/wait_for_rock_table.py" "$out" "$visual_ready" &
    probe=$!
    trap 'kill "$probe" 2>/dev/null || true; wait "$probe" 2>/dev/null || true' 0
    # Keep the child in the walker's session and launch the preview alone.
    "$binary" "${walk_still_flags[@]}" --rock-city "$@" || exit "$?"
    printf '%s\n' "$clean_exit"
    exit 0
fi

[ "$#" -eq 0 ] || fail 'The Rock City motion walk takes no arguments'
script=$(realpath -e -- "$0")
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"

host_display=${DISPLAY:-unset}
host_display=${host_display##*:}
export AF_ROCK_MOTION_HOST_DISPLAY="${host_display%%.*}"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME
# Grouped GPU admission reads the queue's budget ledger from this state home.
if [ -z "${DF_RESOURCE_GROUP:-}" ] || [ -z "${XDG_STATE_HOME:-}" ]; then
    unset XDG_STATE_HOME
fi
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info,winit::platform_impl::linux::x11::window=info'
umask 077

# One wheel step (two lines) in from the 2400 m limit puts the falls above the taller Pause panel at 720p.
wait_for_table='waitlog:^M019\sRock\sCity\sTable\svisible$:30'
# Home hides the painted islands, whose falls prove the motion here: Numpad 6 of an agent playtest
# shows them.
islands='key:KP_6:0.2 waitlog:(?:^|:\s)Home\sweather:\sislands\sfar\sout\sShown$:30'
# F2 shows the districts: the camera check reads two edges of The Skirts block.
frame='at:1100:600 sleep:0.5 scroll:-56 sleep:1 scroll:1 sleep:1 key:F2:0.2 waitlog:(?:^|:\s)District\sblocks:\sShown$:30 sleep:1'
# Four Home samples about 1 s apart give six pairs. Pause has just one pair.
home='shot:home-start sleep:1 shot:home-mid-1 sleep:1 shot:home-mid-2 sleep:1 shot:home-later'
pause='key:Escape:0.2 sleep:1 shot:home-pause sleep:2 shot:home-pause-later'
resume='key:Escape:0.2 sleep:1 shot:home-resumed sleep:1 shot:home-resumed-mid-1 sleep:1 shot:home-resumed-mid-2 sleep:1 shot:home-resumed-later'
# The Reduced run is the zero control: the falls must not move here.
reduced='shot:home-reduced-start sleep:1 shot:home-reduced-mid-1 sleep:1 shot:home-reduced-mid-2 sleep:1 shot:home-reduced-later'
quit='key:Escape:0.2 sleep:0.5 key:Up:0.2 sleep:0.5 key:Return:0.2 sleep:0.5 key:Right:0.2 sleep:0.5 key:Return:0.2'
# Observe the UI-driven exit before walk.sh can send its fallback quit key.
wait_for_exit='waitlog:^M019\sordinary\sRock\sCity\sprocess\sexited\scleanly$:15'
run_walk() (
    motion=$1
    out=$(mktemp -d "$base/walk-rock-motion$2.XXXXXX")
    captures=$3
    tag=${out##*/walk-}
    settings="$out/data/aetherfall/settings.txt"
    launcher="$out/launch-rock-motion"
    started="$out/.capture-start"
    trap 'rm -f -- "$launcher" "$started"' 0
    mkdir -p -- "${settings%/*}" "$out/config" "$out/runtime" "$out/cache" "$out/state"
    # The walk stores SMAA itself, so the default does not matter: TAA moves the picture a little
    # every frame, and this walk judges stillness. Gardens Off: Ultra, the default, plants swaying
    # leaves.
    walk_settings 'display.mode = windowed' "display.size = $size" 'game.gfx_aa = smaa' \
        'game.gardens = off' "display.reduce_motion = $motion" > "$settings"
    : > "$out/xauthority"
    install -m 700 -- "$script" "$launcher"
    export AF_ROCK_MOTION_OUT="$out" XAUTHORITY="$out/xauthority"
    printf '%s\n' "Retained Rock City motion evidence (Reduce Motion $motion) at $out"

    : > "$started"
    # The game's private XDG runtime has no desktop audio socket. Give each
    # launch its own playback server and require a connected stream via -A.
    "$walk" -W -A -t "$tag" -c "$tree" -b "$launcher" -S "$size" -r 'Home shown after' \
        -i "$wait_for_table $islands $frame $captures $quit $wait_for_exit" ||
        fail "Rock City motion walker failed in $out"

    log="$out/game.log"
    [ -f "$log" ] && [ ! -L "$log" ] && [ "$log" -nt "$started" ] ||
        fail "Missing fresh game log at $log"
    if grep -Fq 'reduce motion forced on' "$log"; then
        fail "Reduce Motion was forced on in $log"
    fi
    markers=$(sed -nE 's/.*(Home ready|Game ready|M019 Rock City Table visible|M019 ordinary Rock City process exited cleanly)$/\1/p' "$log")
    [ "$markers" = "Home ready
$visual_ready
$clean_exit" ] || fail "Expected ordinary Home startup and clean exit in $log"
    if grep -Eq ' ERROR|panicked at|Settings not saved|Settings cannot be read|settings: display\.reduce_motion' "$log"; then
        fail "Unexpected game or settings log in $log"
    fi
    grep -Eq 'Guessed window scale factor: 1$' "$log" || fail "Expected 1x scale in $log"
    display=$(sed -n 's/^.*Display settings: file=/file=/p' "$log")
    [ "$display" = "file=$settings mode=windowed size=$size window=$size" ] ||
        fail "Expected isolated windowed $size in $log"
    check_settings
    # DisplayTrace identifies the loaded file. The timed images verify the effect.
    bash "$tree/tools/walk_rock_banners.sh" --review-motion "$out" "$motion"
)

run_walk off '' "$home $pause $resume"
run_walk on -reduced "$reduced"

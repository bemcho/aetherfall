#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$PWQ_TREE/tools/walk_flags.sh"
walk_omit_flag --reduce-motion
# Opt-in grouped DF verify command: sh "$PWQ_TREE/tools/walk_dialog_motion.sh"
set -eu

size=720x400
motion_setting='display.reduce_motion = off'
clean_exit='U025 ordinary process exited cleanly'

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

check_settings() {
    [ -f "$settings" ] && [ ! -L "$settings" ] &&
        grep -Fxq 'display.mode = windowed' "$settings" &&
        grep -Fxq "display.size = $size" "$settings" &&
        [ "$(grep '^display\.reduce_motion' "$settings")" = "$motion_setting" ] ||
        fail "Expected private windowed settings with Reduce motion off in $settings"
}

# Only grouped command walks stage both XDG directories and select fresh Xvfb.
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

if [ "${0##*/}" = launch-dialog-motion ]; then
    out=${AF_DIALOG_MOTION_OUT:?Launch must come from the motion walk}
    case "$out" in
        "$base"/walk-dialog-motion-keyboard.*|"$base"/walk-dialog-motion-pointer.*) ;;
        *) fail 'Invalid motion walk output directory' ;;
    esac
    [ "$0" = "$out/launch-dialog-motion" ] && [ "$(realpath -e -- "$out")" = "$out" ] &&
        [ "${XDG_DATA_HOME:-}" = "$out/data" ] && [ "${XDG_CONFIG_HOME:-}" = "$out/config" ] &&
        [ "${BEVY_ASSET_ROOT:-}" = "$tree" ] && [ "${XAUTHORITY:-}" = "$out/xauthority" ] ||
        fail 'Expected the private motion walker paths'
    case ${DISPLAY:-} in
        :[0-9]*) number=${DISPLAY#:} ;;
        *) fail 'Expected a private Xvfb display' ;;
    esac
    case "$number" in
        *[!0-9]*) fail 'Expected a private Xvfb display' ;;
    esac
    [ "$number" != "${AF_DIALOG_HOST_DISPLAY:?Missing inherited display guard}" ] &&
        [ -z "${WAYLAND_DISPLAY+x}${WAYLAND_SOCKET+x}" ] ||
        fail 'Refusing a host display'
    [ "$#" -eq 1 ] && [ "$1" = --agent-playtest ] ||
        fail 'Expected only the standard walker launch flag'
    for path in "$out/data" "$out/data/aetherfall" "$out/config" "$out/runtime"; do
        [ -d "$path" ] && [ ! -L "$path" ] || fail "Expected a private walk directory at $path"
    done
    [ -f "$XAUTHORITY" ] && [ ! -L "$XAUTHORITY" ] || fail 'Expected private Xauthority'
    settings="$out/data/aetherfall/settings.txt"
    check_settings
    export XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state"
    export XDG_RUNTIME_DIR="$out/runtime"
    printf '%s\n' "U025 ordinary launch on $DISPLAY with $settings"
    # Keep the child in the walker's session for window discovery and cleanup.
    "$binary" "${walk_still_flags[@]}" --rock-city || exit "$?"
    printf '%s\n' "$clean_exit"
    exit 0
fi

[ "$#" -eq 0 ] || fail 'The motion walk takes no arguments'
script=$(realpath -e -- "$0")
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"

# Import only the existing evidence function definitions from the pinned tree.
checks=$(sed -n \
    -e '/^focused_button() {$/,/^}$/p' \
    -e '/^quit_targets() {$/,/^}$/p' \
    -e '/^check_button_elevation() {$/,/^}$/p' \
    -e '/^check_hover_focus() {$/,/^}$/p' "$tree/tools/walk_dialogs.sh")
eval "$checks"
for check in focused_button quit_targets check_button_elevation check_hover_focus; do
    command -v "$check" >/dev/null || fail "Missing dialog evidence function $check"
done

host_display=${DISPLAY:-unset}
host_display=${host_display##*:}
export AF_DIALOG_HOST_DISPLAY="${host_display%%.*}"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info,winit::platform_impl::linux::x11::window=info'
umask 077

prepare() {
    out=$(mktemp -d "$base/walk-dialog-motion-$1.XXXXXX")
    tag=${out##*/walk-}
    settings="$out/data/aetherfall/settings.txt"
    mkdir -p -- "${settings%/*}" "$out/config" "$out/runtime"
    # Gardens Off: brass is counted over the city, where Ultra, the default, plants swaying leaves.
    printf '%s\n' 'display.mode = windowed' "display.size = $size" "$motion_setting" \
        'game.gardens = off' > "$settings"
    : > "$out/xauthority"
    printf '%s\n' "Retained motion dialog evidence at $out"
}

capture() {
    steps=$1
    shift
    (
        launcher="$out/launch-dialog-motion"
        install -m 700 -- "$script" "$launcher" || exit "$?"
        trap 'rm -f -- "$launcher"' 0
        export AF_DIALOG_MOTION_OUT="$out" XAUTHORITY="$out/xauthority"
        "$walk" -t "$tag" -c "$tree" -b "$launcher" -S "$size" \
            -r 'Home shown after' -i "$wait_for_surface $steps $wait_for_exit"
    ) || {
        status=$?
        printf '%s\n' "Motion walker failed ($status) in $out" >&2
        return "$status"
    }

    log="$out/game.log"
    [ -f "$log" ] && [ ! -L "$log" ] || fail "Missing fresh game log at $log"
    markers=$(sed -nE 's/.*(Home ready|Game ready|U025 ordinary process exited cleanly)$/\1/p' "$log")
    [ "$markers" = "Home ready
$clean_exit" ] || fail "Expected ordinary Home startup and clean exit in $log"
    if grep -Eq 'Agent playtest quit shortcut|reduce motion forced on| ERROR|panicked at|Settings not saved' "$log"; then
        fail "Unexpected game or settings log in $log"
    fi
    grep -Eq 'Guessed window scale factor: 1$' "$log" || fail "Expected 1x scale in $log"
    display=$(sed -n 's/^.*Display settings: file=/file=/p' "$log")
    [ "$display" = "file=$settings mode=windowed size=$size window=$size" ] ||
        fail "Expected isolated windowed $size in $log"
    check_settings
    for shot do
        path="$out/$tag-$shot.png"
        [ -f "$path" ] && [ ! -L "$path" ] &&
            [ "$(identify -format '%m %wx%h' "$path")" = "PNG $size" ] ||
            fail "Expected fresh PNG at $size in $path"
    done
}

# Wait for the masonry atlas or the renderer's explicit non-BC fallback.
# The first visible frame can follow several seconds later under GPU load.
wait_for_surface='waitlog:Rock\sCity\s(?:masonry\ssurface\sready|surfaces\susing\sgrey\sfallback\swithout\sBC\ssupport)$:30'
motion_settle='sleep:1'
# A slow frame can process two menu inputs together, so leave 0.5 s between them.
menu_gap='sleep:0.5'
open_quit="at:0:0 key:Escape:0.2 $motion_settle key:Up:0.2 $menu_gap key:Return:0.2 sleep:2"
# Require process exit inside the input script, before walk.sh's fallback key.
wait_for_exit='waitlog:^U025\sordinary\sprocess\sexited\scleanly$:15'
prepare keyboard
capture "$open_quit shot:quit-cancel-focus key:Right:0.2 $motion_settle shot:quit-quit-focus key:Return:0.2" \
    quit-cancel-focus quit-quit-focus
cancel_shot="$out/$tag-quit-cancel-focus.png"
quit_shot="$out/$tag-quit-quit-focus.png"
if ! cancel_focus=$(focused_button "$cancel_shot") ||
    ! quit_focus=$(focused_button "$quit_shot") ||
    ! points=$(quit_targets "$cancel_focus" "$quit_focus"); then
    fail "Could not locate distinct horizontal Cancel and Quit focus buttons in $out"
fi
check_button_elevation "$cancel_shot" "$cancel_focus"
check_button_elevation "$quit_shot" "$quit_focus"
quit_at=${points% *}
cancel_at=${points#* }

prepare pointer
# Anchor the window to the private screen before using the keyboard shot centers.
capture "resize:roadside:720:400 $open_quit $quit_at $motion_settle shot:quit-hover
$cancel_at $motion_settle shot:cancel-hover $quit_at $motion_settle click:1" quit-hover cancel-hover
check_hover_focus "$out/$tag-quit-hover.png" "$quit_at"
check_hover_focus "$out/$tag-cancel-hover.png" "$cancel_at"
printf '%s\n' 'Verified settled raised brass choices and ordinary keyboard and pointer Quit exits with Reduce motion off.'

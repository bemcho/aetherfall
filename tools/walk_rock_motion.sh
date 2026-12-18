#!/bin/sh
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
    # DF adds this to the adapter invocation. Consume it so that the game's
    # Reduce Motion resource follows the private Settings file in both walks.
    [ "$#" -eq 1 ] && [ "$1" = --agent-playtest ] ||
        fail 'Expected only the standard walker launch flag'
    shift
    for path in "$out/data" "$out/data/aetherfall" "$out/config" "$out/runtime" "$out/cache" "$out/state"; do
        [ -d "$path" ] && [ ! -L "$path" ] || fail "Expected a private walk directory at $path"
    done
    [ -f "$XAUTHORITY" ] && [ ! -L "$XAUTHORITY" ] || fail 'Expected private Xauthority'
    settings="$out/data/aetherfall/settings.txt"
    check_settings
    export XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state" XDG_RUNTIME_DIR="$out/runtime"
    printf '%s\n' "M019 ordinary Rock City launch on $DISPLAY with $settings"

    # The walker publishes watch.jpg atomically from the same private window as
    # the timed PNGs. Its waitlog step bounds this probe and stops the walk on a
    # blank window. The probe exits as soon as the Table is visible.
    python3 -B - "$out/watch.jpg" "$out/.capture-start" "$visual_ready" <<'PY' &
import sys
import time
from pathlib import Path

from PIL import Image

preview_name, started, marker = sys.argv[1:]
preview = Path(preview_name)
started_at = Path(started).stat().st_mtime_ns
while True:
    try:
        if not preview.is_symlink() and preview.stat().st_mtime_ns > started_at:
            with Image.open(preview, formats=("JPEG",)) as frame:
                width, height = frame.size
                # Sample the starting Table between the HUD and the foreground.
                # A broad swath of geometry passes even with grey fallback surfaces.
                table = frame.crop((width // 4, height // 5, 3 * width // 4, 3 * height // 5))
                lit_pixels = sum(table.convert("L").histogram()[64:])
                if lit_pixels * 20 >= table.width * table.height:  # At least 5% of the crop.
                    print(marker)
                    break
    except FileNotFoundError:
        pass  # The walker starts publishing after Home ready and X11 discovery.
    time.sleep(0.25)
PY
    probe=$!
    trap 'kill "$probe" 2>/dev/null || true; wait "$probe" 2>/dev/null || true' 0
    # Keep the child in the walker's session and launch the preview alone.
    "$binary" --rock-city "$@" || exit "$?"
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

# Pan to the south limit at 970 m. Each X11 wheel notch produces a winit line
# for its press and another for its release, so scroll:2 zooms to 636.417 m.
wait_for_table='waitlog:^M019\sRock\sCity\sTable\svisible$:30'
frame='sleep:1 at:1100:600 key:Down:1 scroll:2 sleep:1'
home='shot:home-start sleep:2 shot:home-later'
pause='key:Escape:0.2 sleep:1 shot:home-pause sleep:2 shot:home-pause-later'
resume='key:Escape:0.2 sleep:1 shot:home-resumed sleep:2 shot:home-resumed-later'
reduced='shot:home-reduced-start sleep:2 shot:home-reduced-later'
quit='key:Escape:0.2 sleep:0.5 key:Up:0.2 key:Return:0.2 sleep:0.5 key:Right:0.2 sleep:0.25 key:Return:0.2'
# Observe the UI-driven exit before walk.sh can send its fallback quit key.
wait_for_exit='waitlog:^M019\sordinary\sRock\sCity\sprocess\sexited\scleanly$:15'
check_frames() {
    python3 -B - "$tree/tools" "$out" "$tag" "$started" "$motion" <<'PY'
import sys
from pathlib import Path

from PIL import ImageChops

tools, directory, tag, started, motion = sys.argv[1:]
sys.path.insert(0, tools)
from check_rock_preview import brass_pixels, decode_png

# Score the left plume's core. The full projected card extends to x=644,
# but pedestrians behind it can move from x=625 even with Reduce Motion on.
plumes = ((597, 104, 622, 188), (861, 104, 933, 188))
# The Pause menu's first row: y 267-311 in the middle of the window, under the hint on its two
# rows that are off here.
resume_fill = (530, 271, 750, 302)
min_visible_pixels = 16


def changed_pixels(before, after, crop):
    red, green, blue = ImageChops.difference(before.crop(crop), after.crop(crop)).split()
    largest_delta = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    return sum(largest_delta.histogram()[5:])


try:
    last_capture = Path(started).stat().st_mtime_ns
    if motion == "on":
        phases = (("Reduced Home", "home-reduced-start", "home-reduced-later"),)
    else:
        phases = (
            ("Home", "home-start", "home-later"),
            ("Pause", "home-pause", "home-pause-later"),
            ("Resumed Home", "home-resumed", "home-resumed-later"),
        )
    for phase, first, second in phases:
        frames = []
        for shot in (first, second):
            path = Path(directory) / f"{tag}-{shot}.png"
            if path.is_symlink() or not path.is_file() or path.stat().st_mtime_ns <= last_capture:
                raise ValueError(f"Missing, stale or out-of-order screenshot at {path}")
            last_capture = path.stat().st_mtime_ns
            frame = decode_png(path)
            if frame.getbbox() is None:
                raise ValueError(f"Blank Rock City motion screenshot at {path}")
            frames.append(frame)
        for shot, frame in zip((first, second), frames, strict=True):
            has_pause = brass_pixels(frame, resume_fill) >= 3410  # Half the sampled fill.
            if has_pause != (phase == "Pause"):
                raise ValueError(f"Expected {'visible' if phase == 'Pause' else 'closed'} Pause in {shot}")
        changed = [changed_pixels(*frames, crop) for crop in plumes]
        if phase in ("Pause", "Reduced Home"):
            if sum(changed) >= min_visible_pixels:
                context = "settled Pause" if phase == "Pause" else "Home with Reduce Motion on"
                raise ValueError(f"Rooftop region changed during {context} ({changed} pixels per plume)")
        elif min(changed) < min_visible_pixels:
            raise ValueError(f"No visible {phase} motion in both rooftop plumes ({changed} pixels per plume)")
        print(f"{phase} rooftop plumes: {changed} changed pixels per plume")
except (OSError, ValueError) as error:
    sys.exit(str(error))
PY
}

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
    printf '%s\n' 'display.mode = windowed' "display.size = $size" "display.reduce_motion = $motion" > "$settings"
    : > "$out/xauthority"
    install -m 700 -- "$script" "$launcher"
    export AF_ROCK_MOTION_OUT="$out" XAUTHORITY="$out/xauthority"
    printf '%s\n' "Retained Rock City motion evidence (Reduce Motion $motion) at $out"

    : > "$started"
    # The game's private XDG runtime has no desktop audio socket. Give each
    # launch its own playback server and require a connected stream via -A.
    "$walk" -W -A -t "$tag" -c "$tree" -b "$launcher" -S "$size" -r 'Home ready' \
        -i "$wait_for_table $frame $captures $quit $wait_for_exit" ||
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
    if grep -Eq 'Agent playtest quit shortcut| ERROR|panicked at|Settings not saved|Settings cannot be read|settings: display\.reduce_motion' "$log"; then
        fail "Unexpected game or settings log in $log"
    fi
    grep -Eq 'Guessed window scale factor: 1$' "$log" || fail "Expected 1x scale in $log"
    display=$(sed -n 's/^.*Display settings: file=/file=/p' "$log")
    [ "$display" = "file=$settings mode=windowed size=$size window=$size" ] ||
        fail "Expected isolated windowed $size in $log"
    check_settings
    # DisplayTrace identifies the loaded file. The timed images verify the effect.
    check_frames
)

run_walk off '' "$home $pause $resume"
run_walk on -reduced "$reduced"

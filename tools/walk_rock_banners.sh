#!/bin/sh
# In grouped DF integration verify, add this as its own run and walk_groups
# entry after the queued build. Use a revision carrying the verified Weigh
# House banners (integration baseline 44de5b6a7748f51ca0d98d727d1edd5143aa5905).
#   sh "$PWQ_TREE/tools/walk_rock_banners.sh"
# Retain target/playtest/walk-rock-banners.*/**. The private walk opens ordinary
# Home at the default camera pose with Reduce Motion off.
#
# Regenerate crops and the evidence summary offline from the retained PNGs:
#   sh tools/walk_rock_banners.sh --review /absolute/walk-rock-banners.TAG
# Preserve capture-start and the PNG modification times when copying a run.
# Review both hems against their pinned tops and the hall edge in the full
# frames and crops. Check for cloth deformation in Home and Resumed Home and
# stillness in settled Pause. Pixel checks only qualify evidence for review.
set -eu

size=3840x2160
motion_setting='display.reduce_motion = off'
visual_ready='M019 Rock City Table visible'
clean_exit='M019 ordinary Rock City process exited cleanly'

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

review_captures() {
    python3 -B - "$1" "$size" <<'PY'
import csv
import sys
from itertools import combinations
from pathlib import Path

from PIL import Image, ImageChops

directory = Path(sys.argv[1])
size = tuple(map(int, sys.argv[2].split("x")))
# The opening view in the retained Rock City preview at 1280x720 places the
# two flags above the pause dialog. Project those same bounds onto the 4K view.
banners = {
    "left": (1884, 558, 1944, 627),
    "right": (2091, 558, 2151, 627),
}
hall_edge = (1836, 507, 1884, 636)
# The 1x UI stays centered at logical size when the window grows.
resume_face = (size[0] // 2 - 110, size[1] // 2 - 48,
               size[0] // 2 + 110, size[1] // 2 - 17)
phases = {"home": 4, "paused": 3, "resumed": 4}
manual_review = "MANUAL VISUAL REVIEW REQUIRED"


def gold_mask(crop):
    return {
        (i % crop.width, i // crop.width)
        for i, (red, green, blue) in enumerate(crop.getdata())
        if red >= 95 and red - green >= 18 and green - blue >= 22
    }


def cloth_edges(crop, context):
    gold = gold_mask(crop)
    if not gold:
        raise ValueError(f"No gold trim in {context}")
    left = min(x for x, _ in gold)
    right = max(x for x, _ in gold)
    top = min(y for _, y in gold)
    bottom = max(y for _, y in gold)
    slate = sum(
        blue - red >= 12 and blue - green >= 8
        for red, green, blue in crop.crop((left, top, right + 1, bottom + 1)).getdata()
    )
    pin = {(x, y) for x, y in gold if y < top + 5}
    hem = {}
    for x, y in gold:
        if y >= top + 27:
            hem[x] = max(y, hem.get(x, y))
    if (left == 0 or right == crop.width - 1 or top == 0 or bottom == crop.height - 1
            or right - left < 24 or bottom - top < 25 or slate < 120
            or len(pin) < 12 or len(hem) < 12):
        raise ValueError(f"Clipped or unresolved cloth in {context}")
    return pin, hem


def changed_pixels(before, after):
    red, green, blue = ImageChops.difference(before, after).split()
    largest_delta = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    return sum(largest_delta.histogram()[8:])


def max_change(samples, difference):
    return max(difference(a, b) for a, b in combinations(samples, 2))


def mask_change(before, after):
    return len(before ^ after)


def hem_change_columns(before, after):
    return sum(before[x] != after[x] for x in before.keys() & after.keys())


def read_frame(path):
    try:
        with Image.open(path, formats=("PNG",)) as image:
            if image.size != size:
                raise ValueError(f"Expected {size[0]}x{size[1]} full frame at {path}")
            image.verify()
        with Image.open(path, formats=("PNG",)) as image:
            return image.convert("RGB")
    except (OSError, SyntaxError, Image.DecompressionBombError) as error:
        raise ValueError(f"Cannot decode full PNG at {path}: {error}") from error


def review():
    if not directory.is_absolute() or not directory.name.startswith("walk-rock-banners."):
        raise ValueError("Expected an absolute walk-rock-banners output directory")
    tag = directory.name.removeprefix("walk-")
    summary = directory / "banner-evidence.txt"
    timeline = directory / "captures.csv"
    summary.unlink(missing_ok=True)
    timeline.unlink(missing_ok=True)
    started = directory / "capture-start"
    if started.is_symlink() or not started.is_file():
        raise ValueError(f"Missing capture start marker at {started}")
    start_time = last_capture = started.stat().st_mtime_ns
    rows = []
    messages = [f"Full frame {size[0]}x{size[1]}, crop boxes (left, top, right, bottom): {banners}",
                f"Static hall edge {hall_edge}, Pause button face {resume_face}."]
    captures = {}
    crop_dir = directory / "banner-crops"
    crop_dir.mkdir(exist_ok=True)
    for phase, count in phases.items():
        captures[phase] = []
        for number in range(1, count + 1):
            shot = f"{phase}-{number}"
            path = directory / f"{tag}-{shot}.png"
            if path.is_symlink() or not path.is_file():
                raise ValueError(f"Missing full frame at {path}")
            captured = path.stat().st_mtime_ns
            if captured - last_capture < 500_000_000:
                raise ValueError(f"Stale, out-of-order or too closely spaced capture at {path}")
            last_capture = captured
            rows.append((phase, path.name, captured, captured - start_time))
            frame = read_frame(path)
            face = frame.crop(resume_face)
            has_pause = len(gold_mask(face)) * 2 >= face.width * face.height
            crops = {name: frame.crop(box) for name, box in banners.items()}
            for name, crop in crops.items():
                crop.save(crop_dir / f"{shot}-{name}.png")
            captures[phase].append((shot, has_pause, frame.crop(hall_edge), crops))

    with timeline.open("w", newline="") as output:
        writer = csv.writer(output)
        writer.writerow(("phase", "full_frame", "unix_mtime_ns", "elapsed_ns"))
        writer.writerows(rows)

    active_edges = []
    cloth_pins = {name: [] for name in banners}
    for phase, frames in captures.items():
        edges = []
        samples = {name: [] for name in banners}
        for shot, has_pause, edge, crops in frames:
            if has_pause != (phase == "paused"):
                raise ValueError(f"Expected {'visible' if phase == 'paused' else 'closed'} Pause in {shot}")
            edges.append(edge)
            if phase != "paused":
                active_edges.append(edge)
            for name, crop in crops.items():
                pin, hem = cloth_edges(crop, f"{shot} {name} banner")
                samples[name].append((crop, pin, hem))
                cloth_pins[name].append(pin)
        if max_change(edges, changed_pixels) > 8:
            raise ValueError(f"Static hall edge changed during {phase}; check camera or occlusion")
        for name, banner in samples.items():
            images, pins, hems = zip(*banner)
            if max_change(pins, mask_change) > 8:
                raise ValueError(f"Pinned top changed during {phase} in {name} banner")
            hem_change = max_change(hems, hem_change_columns)
            if phase == "paused":
                if max_change(images, changed_pixels) > 4 or hem_change > 4:
                    raise ValueError(f"Cloth changed during settled Pause in {name} banner")
            elif hem_change < 8:
                raise ValueError(f"Insufficient hem change during {phase} in {name} banner")
            messages.append(f"{phase} {name} banner maximum gold hem boundary change: {hem_change} columns.")

    if max_change(active_edges, changed_pixels) > 8:
        raise ValueError("Static hall edge changed between Home and resumed Home")
    for name, pins in cloth_pins.items():
        # Pause dims the scene. The brightest parts of the trim should still
        # intersect the same pinned top before, during and after Pause.
        if len(set.intersection(*pins)) < 12:
            raise ValueError(f"Pinned top lost alignment across phases in {name} banner")

    messages.extend((
        manual_review,
        "Use captures.csv and the lossless banner-crops to compare each hem against its attachment.",
        "Confirm visible cloth deformation in Home and resumed Home, and stillness during Pause.",
        "Use the full frames to check the camera and Pause overlay. Discard lighting or unrelated changes.",
    ))
    report = "\n".join(messages) + "\n"
    summary.write_text(report, encoding="utf-8")
    print(report, end="")


try:
    review()
except (OSError, ValueError) as error:
    sys.exit(str(error))
PY
}

if [ "${1:-}" = --review ]; then
    [ "$#" -eq 2 ] || fail 'Usage: walk_rock_banners.sh --review /absolute/walk-rock-banners.TAG'
    review_captures "$2"
    exit 0
fi

check_settings() {
    [ -f "$settings" ] && [ ! -L "$settings" ] &&
        grep -Fxq 'display.mode = windowed' "$settings" &&
        grep -Fxq "display.size = $size" "$settings" &&
        [ "$(grep '^display\.reduce_motion' "$settings")" = "$motion_setting" ] ||
        fail "Expected private windowed settings with Reduce Motion off in $settings"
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

if [ "${0##*/}" = launch-rock-banners ]; then
    out=${AF_ROCK_BANNERS_OUT:?Launch must come from the Rock City banner walk}
    case "$out" in
        "$base"/walk-rock-banners.*) ;;
        *) fail 'Invalid Rock City banner walk output directory' ;;
    esac
    [ "$0" = "$out/launch-rock-banners" ] && [ "$(realpath -e -- "$out")" = "$out" ] &&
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
    [ "$number" != "${AF_ROCK_BANNERS_HOST_DISPLAY:?Missing inherited display guard}" ] &&
        [ -z "${WAYLAND_DISPLAY+x}${WAYLAND_SOCKET+x}" ] ||
        fail 'Refusing a host display'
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

    # The walker publishes watch.jpg atomically from the same private window as
    # the timed PNGs. Its waitlog step bounds this probe and stops the walk on a
    # blank window. The probe exits as soon as the Table is visible.
    python3 -u -B - "$out/watch.jpg" "$visual_ready" <<'PY' &
import sys
import time

from PIL import Image

preview, marker = sys.argv[1:]
while True:
    try:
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
        pass  # The walker starts publishing after splash closure and X11 discovery.
    time.sleep(0.25)
PY
    probe=$!
    trap 'kill "$probe" 2>/dev/null || true; wait "$probe" 2>/dev/null || true' 0
    # Keep the child in the walker's session and launch the preview alone.
    "$binary" --rock-city || exit "$?"
    printf '%s\n' "$clean_exit"
    exit 0
fi

[ "$#" -eq 0 ] || fail 'The Rock City banner walk takes no launch arguments'
script=$(realpath -e -- "$0")
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"

host_display=${DISPLAY:-unset}
host_display=${host_display##*:}
export AF_ROCK_BANNERS_HOST_DISPLAY="${host_display%%.*}"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME
# Grouped GPU admission reads the queue's budget ledger from this state home.
if [ -z "${DF_RESOURCE_GROUP:-}" ] || [ -z "${XDG_STATE_HOME:-}" ]; then
    unset XDG_STATE_HOME
fi
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info,winit::platform_impl::linux::x11::window=info'
umask 077

out=$(mktemp -d "$base/walk-rock-banners.XXXXXX")
tag=${out##*/walk-}
settings="$out/data/aetherfall/settings.txt"
launcher="$out/launch-rock-banners"
started="$out/capture-start"
trap 'rm -f -- "$launcher"' 0
mkdir -p -- "${settings%/*}" "$out/config" "$out/runtime" "$out/cache" "$out/state"
printf '%s\n' 'display.mode = windowed' "display.size = $size" "$motion_setting" > "$settings"
: > "$out/xauthority"
install -m 700 -- "$script" "$launcher"
export AF_ROCK_BANNERS_OUT="$out" XAUTHORITY="$out/xauthority"
printf '%s\n' "Retained Rock City banner frames at $out"

# Keep the opening camera and park the pointer beyond the evidence regions.
# Uneven shot intervals span the 0.3 Hz cloth cycle without sampling one phase.
wait_for_table='waitlog:^M019\sRock\sCity\sTable\svisible$:30'
frame='at:3200:1400 sleep:1'
home='shot:home-1 sleep:0.8 shot:home-2 sleep:1.1 shot:home-3 sleep:1.3 shot:home-4'
pause='key:Escape:0.2 sleep:1 shot:paused-1 sleep:1 shot:paused-2 sleep:1 shot:paused-3'
resume='key:Escape:0.2 sleep:1 shot:resumed-1 sleep:0.8 shot:resumed-2 sleep:1.1 shot:resumed-3 sleep:1.3 shot:resumed-4'
quit='key:Escape:0.2 sleep:0.5 key:Down:0.2 key:Down:0.2 key:Return:0.2 sleep:0.5 key:Right:0.2 sleep:0.25 key:Return:0.2'
# Observe the UI-driven exit before walk.sh can send its fallback quit key.
wait_for_exit='waitlog:^M019\sordinary\sRock\sCity\sprocess\sexited\scleanly$:15'
: > "$started"
"$walk" -W -t "$tag" -c "$tree" -b "$launcher" -S "$size" -r 'Splash closed after' \
    -i "$wait_for_table $frame $home $pause $resume $quit $wait_for_exit" ||
    fail "Rock City banner walker failed in $out"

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
if grep -Eq 'Agent playtest quit shortcut| ERROR|panicked at|Settings not saved' "$log"; then
    fail "Unexpected game or settings log in $log"
fi
grep -Eq 'Guessed window scale factor: 1$' "$log" || fail "Expected 1x scale in $log"
display=$(sed -n 's/^.*Display settings: file=/file=/p' "$log")
[ "$display" = "file=$settings mode=windowed size=$size window=$size" ] ||
    fail "Expected isolated windowed $size in $log"
check_settings

review_captures "$out"

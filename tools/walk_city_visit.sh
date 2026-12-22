#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# Step 2a of the Rock City plan: the new city can be visited.
# Step 2d.2 (the light) adds F4's four lights to run 1: the opening and the 222 m view are taken
# under Original (city-opening, city-222m), F4 to Dawn (-dawn), F4 to Night (-night) and F4 back to
# Original (-original-again); the 40 m view and the orbit are taken once more under Dawn
# (city-40m-dawn, city-orbit-dawn). Run 1 fails unless each light's picture differs from the one
# before it in the cycle (LIGHT_CHANGE_MEAN_MIN below), and the "-original-again" pictures differ from
# their Original picture by no more than still noise and a margin (LIGHT_RETURN_MEAN_MAX below).
# Step 2c adds the place names over the new city (L shows and hides them, owner decision 2026-12-18).
# Run 1 starts with --rock-city on the owner's local city folder and fails unless the log says
# "New Rock City shown: 191 parts". It takes sixteen pictures at 1280x720, the game window's settings
# default (the walker's -S sizes the display, not the window, as in walk_rock_preview.sh): the opening
# view (970 m) with the names, the opening view with L pressed (the names off; L is pressed again before
# the next picture) and the three lights of the opening view (-dawn, -night, -original-again), 222 m
# and its three lights, 40 m and its Dawn, 5 m (city-5m), 2,400 m, the 2,400 m view again with F2
# pressed (the six district blocks and their labels shown in one of the two pictures and gone in the
# other; F2 is pressed again before the next), one orbit and its Dawn.
# Look at them: the new city stands under the same sky, the old slab, boxes, labels and people are
# gone, the thirteen names stand over their buildings, and nothing of it is half drawn.
# Run 2 starts on live Home with the same city and layout, without --rock-city. F3 switches
# to the Rock City view of the already resident city (city-preview), without a second load.
# Then, as in run 1 (pointer at 640:360, same scroll counts from the 970 m start), the wheel goes in
# to 222 m and on to 40 m, out to the 2,400 m stop, and a right-drag orbits (city-preview-222m,
# -40m, -2400m, -orbit). Run 2 fails unless each of those pictures differs clearly from the one
# before it: the wheel and the right-drag must work in the F3 view from live Home.
# The change is the mean absolute pixel difference over the three channels (see
# VIEW_CHANGE_MEAN_MIN below for how the threshold was measured).
# Run 3 starts --rock-city with absent art and layout under its own output directory.
# Capture the refusal and require zero Month steps, writes and renames through F12.
# Runs 1 and 2 fail when the log says "loading cover expired", and when the cover lifted before
# the new city was shown: "New Rock City shown" must come before the "Home shown after" line.
# Run 1 also fails unless the 5 m picture differs clearly from the 40 m one: the wheel must go on
# past 40 m.
# Run 1 also fails unless F2 switched the district blocks, whichever way round: the camera stands still between the
# 2,400 m picture and the F2 picture, so the blocks are the pixels that changed strongly (the
# district blocks fill about 87,000 pixels at 1280x720). The check counts them (DISTRICT_* below),
# and does not depend on the colour of the blocks, which the sunset fog changes.
# Both runs capture their own opening view with names shown and hidden, then restore them.
# A name is a chip: a rectangle of the Chip surface of the game's theme (a fill from 26303b at
# the top to 1d252e at the bottom, the district blocks are grey, blue = red), so the walk counts the
# chip-sized connected blobs of that fill in the whole picture (CHIP_* below) and wants the picture
# with the names to hold exactly thirteen more of them than the picture with L pressed, and
# exactly fifteen in all. Only The Roots and The Stillworks should remain at their district
# anchors with L pressed. A pixel count passed batch 5 with
# six names missing (seven chips clear 8,000 pixels). The blobs count chips, so one missing name
# fails it whatever the others cover. It does not see which building a name stands over, nor a
# name's words: look at the picture.
# Measured in the 1280x720 pictures of batch 5 (verify 487517b7, walk-city-visit.LFHqEW,
# walk-city-preview.E91hAK and walk-city-missing.8KsJuv): the opening picture holds eight chip blobs
# (seven names and the district label "The Roots"), the L picture one (The Roots), F3's picture
# eight (seven names and The Roots). A chip is 52 to 114 px wide and 24 or 25 high, 957 to 2,045 px of
# fill. The blobs that are no chip: the key hint (a four-line chip about 298 x 75 px, wider than a
# chip; the batch 5 two-line one was 490x41), the news chip's lower edge (270x9) and the rim of the
# old Library button (62x4). So a chip blob is 44 to 130 px wide and 20 to 30 px high. The model of
# reports/city-names-2-fix-5-layout.py puts all thirteen names on screen at the opening view, each of
# them 55 to 116 px wide and 26 high with its border (the fill inside is 2 px less each way).
# The label fan (design 2026-12-21-city-label-fan): each name points at its building with a line
# and the chips keep off each other and the HUD. After their own steps runs 1 and 2 walk five poses
# for the names: labels-opening (yaw 0, about 1,030 m: four notches in from the 2,400 m stop),
# labels-topdown (right-drags down to the 86 degree limit), labels-low (up to the 12 degree limit),
# labels-222m (back to about 58 degrees, seven notches in: about 236 m) and labels-2400m. A right-drag
# turns 0.004 rad a pixel (gt_camera), so 280 px passes either limit; three drags make sure of it.
# They come last, so the earlier pictures keep their framing. tools/check_label_fan.py then reads
# the game's own count: every name in the picture had a spot and no chip overlapped another or the HUD.
# The two district chips in the opening stay within the fan's reach of their anchors, with the
# names shown and with L pressed.
# The folder is read-only. Nothing of the city enters Git or the walk's output.
set -eu

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'The new Rock City walk takes no arguments'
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
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"

# Only the offline fake walker supplies the WALK overrides. The game checks the release pins.
city_dir=${AETHERFALL_CITY_WALK_DIR:-$walk_installed_city}
layout_dir=${AETHERFALL_CITY_WALK_LAYOUT_DIR:-$walk_installed_city}
[[ $city_dir = /* && -f $city_dir/threshold/placement.json && -f $city_dir/release-2c4e6706/parts.json ]] ||
    fail "The new Rock City is not at $city_dir"
[[ $layout_dir = /* && -f $layout_dir/table_city.ron && -f $layout_dir/heights.bin ]] ||
    fail "Missing city layout or heights at $layout_dir"

unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
umask 077
size=1280x720

# Each wheel notch is two lines at 0.9 each, 0.81 a notch. The Table opens at 970 m: 7 notches in
# end at 222 m and 8 more at 41.1 m, the closest that whole notches come to 40 m (970 * 0.81^15; a
# ninth would give 33 m). From there 12 notches pass the 5 m stop (10 would reach it), and 36 out
# reach the 2,400 m stop, wherever the camera was.
# The Table opens over the central stairs, whose plain surface alone fills a 40 m picture. So after
# the 222 m picture a middle drag takes the ground under the pointer, the roof of the big building
# at the upper left of that picture (345, 220), to the middle of the window (640, 360); the 40 m
# picture then looks at that building. A middle drag grabs the ground under the pointer, and its
# reach grows with the distance, so the pan is undone at 2,400 m with the same pull scaled by
# 222/2400 (about 30 and 14 pixels), which leaves the 2,400 m and orbit pictures on the stairs.
# The Home camera keeps over a height map of the city, read beside the loading, and the close
# pictures need it. Its line may come before or after the city's, and the walker's log cursor
# only moves forward, so one wait for either stands twice. It also ends on the two warnings that
# there is no map; check_evidence fails on them.
map_line='Home\scamera\smap:\s(?:[0-9]+\striangles|not\smade|the\sroof\sboxes\sstay)'
shown_or_map='waitlog:(?:(?:^|:\s)New\sRock\sCity\sshown:\s191\sparts$|'"$map_line"'):300'
ready_or_map='waitlog:(?:(?:^|:\s)Home:\snew\scity\sready$|'"$map_line"'):60'
city_steps="$shown_or_map $shown_or_map"'
at:640:360 sleep:1 shot:city-opening
key:L:0.2 sleep:1 shot:city-opening-names-off
key:L:0.2 sleep:1
key:F4:0.2 sleep:1 shot:city-opening-dawn
key:F4:0.2 sleep:1 shot:city-opening-night
key:F4:0.2 sleep:1 shot:city-opening-original-again
scroll:7 sleep:1 shot:city-222m
key:F4:0.2 sleep:1 shot:city-222m-dawn
key:F4:0.2 sleep:1 shot:city-222m-night
key:F4:0.2 sleep:1 shot:city-222m-original-again
at:345:220 drag:2:295:140:0.5 at:640:360 sleep:1
scroll:8 sleep:1 shot:city-40m
key:F4:0.2 sleep:1 shot:city-40m-dawn
key:F4:0.2 sleep:1
key:F4:0.2 sleep:1
scroll:12 sleep:1 shot:city-5m
scroll:-36 sleep:1 at:640:360 drag:2:-30:-14:0.5 at:640:360 sleep:1 shot:city-2400m
key:F2:0.2 sleep:1 shot:city-2400m-f2
key:F2:0.2 sleep:1
drag:3:280:0:0.8 sleep:1 shot:city-orbit
key:F4:0.2 sleep:1 shot:city-orbit-dawn
key:F4:0.2 sleep:1
key:F4:0.2 sleep:1
at:640:360 drag:3:-280:0:0.8 at:640:360 scroll:4 sleep:1 shot:labels-opening
at:900:420 drag:3:0:280:0.3 at:900:420 drag:3:0:280:0.3 at:900:420 drag:3:0:280:0.3 sleep:1 shot:labels-topdown
at:900:420 drag:3:0:-280:0.3 at:900:420 drag:3:0:-280:0.3 at:900:420 drag:3:0:-280:0.3 sleep:1 shot:labels-low
at:900:420 drag:3:0:200:0.3 at:640:360 scroll:7 sleep:1 shot:labels-222m
scroll:-36 sleep:1 shot:labels-2400m'
preview_steps="$ready_or_map $ready_or_map"'
key:F3:0.2 waitlog:(?:^|:\s)Home\sview:\sRock\sCity\sat\stick\s[0-9]+\shash\s[0-9a-f]{16}$:60
sleep:2 shot:city-preview
key:L:0.2 sleep:1 shot:city-preview-names-off
key:L:0.2 sleep:1
at:640:360 scroll:7 sleep:1 shot:city-preview-222m
scroll:8 sleep:1 shot:city-preview-40m
scroll:-36 sleep:1 at:640:360 sleep:1 shot:city-preview-2400m
drag:3:280:0:0.8 sleep:1 shot:city-preview-orbit
at:640:360 drag:3:-280:0:0.8 at:640:360 scroll:4 sleep:1 shot:labels-opening
at:900:420 drag:3:0:280:0.3 at:900:420 drag:3:0:280:0.3 at:900:420 drag:3:0:280:0.3 sleep:1 shot:labels-topdown
at:900:420 drag:3:0:-280:0.3 at:900:420 drag:3:0:-280:0.3 at:900:420 drag:3:0:-280:0.3 sleep:1 shot:labels-low
at:900:420 drag:3:0:200:0.3 at:640:360 scroll:7 sleep:1 shot:labels-222m
scroll:-36 sleep:1 shot:labels-2400m'
missing_steps='sleep:1 shot:city-unavailable'

# The shared walker sends the advertised F12 after the steps and waits for clean exit.
visit() {
    local name=$1 steps=$2 out tag started ready='Home shown after'
    local art=$city_dir layout=$layout_dir
    shift 2
    out=$(mktemp -d "$base/walk-$name.XXXXXX")
    tag=${out##*/walk-}
    if [[ $name == city-missing ]]; then
        art="$out/art"
        layout="$out/layout"
        ready='Home: city unavailable reason=missing'
    fi
    started="$out/.capture-start"
    : > "$started"
    printf '%s\n' "Retained new Rock City evidence at $out"
    AETHERFALL_CITY_DIR="$art" AETHERFALL_CITY_LAYOUT_DIR="$layout" \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
        -S "$size" -T 600 -F 0 -r "$ready" -i "$steps" \
        -- "${walk_still_flags[@]}" "$@" || fail "The new Rock City walker failed in $out"
    check_evidence "$out" "$tag" "$started" "$steps" "$name"
    if [[ $name != city-missing ]]; then
        python3 -B "$(dirname "$0")/check_label_fan.py" "$out/game.log" --expect-shown 15 ||
            fail "The label fan failed its own count in $out"
    fi
}

# The log must say what the run is for, hold no error, and every picture must be fresh, whole
# and at the walk size; the pictures of one run must differ from each other.
check_evidence() {
    python3 -B - "$@" <<'PY'
import hashlib
import math
import re
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

directory, tag, started, steps, name = sys.argv[1:]
SIZE = (1280, 720)
# F2's pair of pictures (city-2400m and city-2400m-f2) is one still view: what F2
# switched is the pixels whose largest channel difference exceeds DISTRICT_CHANNEL_CHANGE_MIN, and the
# rest of the picture must change little. Measured on the batch 5 pair (walk-city-visit.LFHqEW and
# walk-city-visit.pNMEqT, 1280x720): 107,977 and 107,821 pixels changed by more than 12 (the blocks
# 86,973 and the labels and sky edge behind them), the rest differed by a mean of 0.021, and outside
# the blocks the 99th percentile of the difference was 3 (the still noise). The bars: a change of
# more than 12 is four times that noise; at least 40,000 pixels is 37% of the measured count (a
# block grey the fog turned to any other colour still counts), at most 200,000 is 1.85 times it
# (a moved sky would exceed it), and the unchanged rest must differ by a mean of at most 1.0.
DISTRICT_CHANNEL_CHANGE_MIN = 12
DISTRICT_PIXELS_CHANGED_MIN = 40_000
DISTRICT_PIXELS_CHANGED_MAX = 200_000
DISTRICT_REST_CHANGE_MEAN_MAX = 1.0
# The Chip surface of the theme, as the game draws it (see the header): the pixels inside these
# bands are chip fill, and a chip is a blob of them of this size. Measured, see the header.
CHIP_RED = (26, 40)
CHIP_GREEN = (35, 49)
CHIP_BLUE = (44, 60)
CHIP_BLUE_OVER_RED = (14, 24)
CHIP_WIDTH_PX = (44, 130)
CHIP_HEIGHT_PX = (20, 30)
# At 970 m only two of the six district tops project into the 1280x720 opening.
# Focus at (0, 200) on the 7.58 m stair, pitch 60 degrees, vertical FOV 45.
# Each district's chip is fanned: it stands over its anchor when nothing is in the way, and keeps
# its last spot while that stays free. In F3 The Roots keeps the spot live Home's Docket pushed
# it to, about 100 px right. So each anchor needs one chip within the fan's reach of it
# (TRAVEL_CAP_PX of label_fan.rs); a stray chip in a district's place stands further off.
DISTRICT_ANCHORS = {"The Roots": (105, 651), "The Stillworks": (640, 619)}
DISTRICT_REACH_PX = 160
PLACE_NAMES = 13
RC_CHIPS_WITH_NAMES = PLACE_NAMES + len(DISTRICT_ANCHORS)
# A view that moved: the mean absolute difference of two pictures, over all pixels and the three
# channels (0..255). Measured on run 1's pictures at 1280x720 in walk-city-visit.NEuI4s and
# walk-city-visit.pNMEqT: opening to 222 m 53.2 and 53.1, 2,400 m to orbit 36.2 and 36.3 (222 m to
# 40 m 23.9 and 29.6, with the pan). The same view in two different runs (opening, 222 m) differs by
# 0.73 and 0.80, which is the noise between two stills. The walk wants at least 5.0: about a seventh
# of the smallest real change, and six times the noise.
VIEW_CHANGE_MEAN_MIN = 5.0
# A light that changed: the same measure for two pictures of one view under two of F4's lights.
# No F4 picture has been taken yet, so the bar comes from the batch 5 pictures: five times the
# still noise (0.73 and 0.80 for the same view in two runs), under the F2 pair's 10.5 (blocks
# alone, 12% of the picture), which a light change over the whole city must exceed, and far
# under the view changes (23.9 at the smallest). Dawn and night change the sun's height, tint and
# strength, the sky fill and the sky colour over the whole picture. Re-measure from the first
# run's F4 pictures and raise it to about half the smallest real change.
LIGHT_CHANGE_MEAN_MIN = 4.0
# A light that came back: Original after Dawn and Night is the Original picture again, within
# the still noise (0.73 to 0.80 in batch 5) and a margin for SSAO's noise (no temporal filter).
# Not measured on F4 pictures: lower it from the first run.
LIGHT_RETURN_MEAN_MAX = 2.5
LIGHT_RETURNS = (
    ("city-opening", "city-opening-original-again"),
    ("city-222m", "city-222m-original-again"),
)
# These pictures may equal their Original picture byte for byte: that is the proof.
LIGHT_RETURN_SHOTS = {after for _, after in LIGHT_RETURNS}
# F4's lights in the order of the presses, for each view taken under more than one of them.
LIGHT_PICTURES = (
    ("city-opening", "city-opening-dawn", "city-opening-night", "city-opening-original-again"),
    ("city-222m", "city-222m-dawn", "city-222m-night", "city-222m-original-again"),
    ("city-40m", "city-40m-dawn"),
    ("city-orbit", "city-orbit-dawn"),
)
LOADING = "New Rock City checked: 191 parts, loading"
SHOWN = "New Rock City shown: 191 parts"
HOME_SHOWN = r"Home shown after \d+ ms"
LIVE_VIEW = r"Home view: live Home at tick \d+ hash [0-9a-f]{16}"
ROCK_VIEW = r"Home view: Rock City at tick \d+ hash [0-9a-f]{16}"
LIVE_READY = "Home: new city ready"
REFUSED = "Home: city unavailable reason=missing"
STOPPED = "Home: city stopped steps=0 writes=0 renames=0"
QUIT = "Agent playtest quit shortcut: F12"
NO_HEIGHT_MAP = ("Home camera map: not made", "Home camera map: the roof boxes stay")
TRACE_PREFIX = re.compile(r"^(?:\S+\s+)?(?:TRACE|DEBUG|INFO|WARN|ERROR)\s+\S+:\s+")
FALLBACK = re.compile(
    r"\b(?:old|legacy)[ -](?:rock )?city\b"
    r"|city.*\bfall(?:s|ing)?[ -]?back\b|\bfall(?:s|ing)?[ -]?back\b.*city", re.I
)
# winit can log "error setting XSETTINGS" at WARN. Keep ERROR levels distinct
# from that message, and still catch render failures without a tracing level.
error_level = re.compile(r"\bERROR\b")
game_error = re.compile(
    r"panicked at|wgpu (error|validation error)|device lost|shadererror|rendererror"
    r"|(shader|render(er| pipeline)?)[^:]* (error|failed|failure)"
    r"|(error (processing|compiling|loading)|failed to (process|compile|load)) shader",
    re.IGNORECASE,
)


def check_boot(log, name):
    raw = log.read_text(encoding="utf-8").splitlines()
    errors = [line for line in raw if error_level.search(line) or game_error.search(line)]
    if errors:
        raise ValueError(f"New Rock City game errors in {log}:\n" + "\n".join(errors))
    lines = [TRACE_PREFIX.sub("", line) for line in raw]
    shortcuts = [line for line in lines if line.startswith("Agent playtest quit shortcut")]
    if shortcuts != [QUIT]:
        raise ValueError(f"Expected F12 quit contract in {log}, saw {shortcuts}")
    for line in lines:
        if FALLBACK.search(line):
            raise ValueError(f"Unexpected city fallback in {log}: {line}")
        if "loading cover expired" in line.lower():
            raise ValueError(f"The loading cover expired in {log}: {line}")
        if line.startswith(NO_HEIGHT_MAP):
            raise ValueError(f"The Home camera has no height map in {log}: {line}")

    if name == "city-missing":
        # Check the final log after the walker has sent F12. The recovery screen
        # also logs its multiline instructions, which aren't Home activity.
        events = [line for line in lines if line.startswith(("Home ", "Home:", "New Rock City"))
                  and not line.startswith("Home news: ")]
        if events != [REFUSED, STOPPED] or lines.index(QUIT) > lines.index(STOPPED):
            raise ValueError(f"Expected missing city refusal and zero activity through F12 in {log}: {events}")
        for line in lines:
            if re.search(r"Game ready|city ready|live Home|set[ -]aside|kept as |save failed"
                         r"|\b(?:saved|saving|renamed|slot|stepped)\b", line, re.I):
                raise ValueError(f"Unexpected activity during refusal in {log}: {line}")
        return

    # Both launches load the city once, before entering Home. Only live Home
    # emits LIVE_READY, after its cover lifts. F3 then changes just the view.
    events = [line for line in lines if line.startswith(
        ("New Rock City checked", "New Rock City shown", "Home view", "Home shown",
         "Home: new city", "Home: city")
    )]
    expected = [LOADING, SHOWN, ROCK_VIEW, HOME_SHOWN] if name == "city-visit" else [
        LOADING, SHOWN, LIVE_VIEW, HOME_SHOWN, LIVE_READY, ROCK_VIEW,
    ]
    if (any("city unavailable" in line.lower() for line in lines)
            or len(events) != len(expected)
            or any(not re.fullmatch(pattern, line) for pattern, line in zip(expected, events))):
        raise ValueError(f"Unexpected city boot or view sequence in {log}: {events}")


def fresh_file(path, after):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Missing regular evidence file at {path}")
    mtime = path.stat().st_mtime_ns
    if mtime <= after:
        raise ValueError(f"Stale or out-of-order evidence file at {path}")
    return mtime


def decoded(path):
    try:
        with Image.open(path, formats=("PNG",)) as image:
            if image.size != SIZE:
                raise ValueError(
                    f"{path}: expected {SIZE[0]}x{SIZE[1]} PNG, got {image.size[0]}x{image.size[1]}"
                )
            image.verify()
        with Image.open(path, formats=("PNG",)) as image:
            return image.convert("RGB")
    except (OSError, SyntaxError, Image.DecompressionBombError) as error:
        raise ValueError(f"{path}: cannot decode PNG ({error})") from error


def strongly_changed_pixels(before, after):
    """How many pixels differ by more than DISTRICT_CHANNEL_CHANGE_MIN on some channel, and the
    mean difference of the others (None when every pixel changed)."""
    red, green, blue = ImageChops.difference(before, after).split()
    largest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    changed = sum(largest.histogram()[DISTRICT_CHANNEL_CHANGE_MIN + 1:])
    if changed == SIZE[0] * SIZE[1]:
        return changed, None
    unchanged = largest.point(lambda value: 255 if value <= DISTRICT_CHANNEL_CHANGE_MIN else 0)
    return changed, ImageStat.Stat(largest, mask=unchanged).mean[0]


def check_f2_switched_the_districts(directory, tag, frames):
    changed, rest = strongly_changed_pixels(
        frames["city-2400m"], frames["city-2400m-f2"]
    )
    path = directory / f"{tag}-city-2400m-f2.png"
    if changed < DISTRICT_PIXELS_CHANGED_MIN:
        raise ValueError(
            f"F2 did not switch the district blocks in {path}: {changed} pixels changed "
            f"from the 2,400 m picture, expected at least {DISTRICT_PIXELS_CHANGED_MIN}"
        )
    if changed > DISTRICT_PIXELS_CHANGED_MAX or rest > DISTRICT_REST_CHANGE_MEAN_MAX:
        raise ValueError(
            f"F2 changed more than the district blocks in {path}: {changed} pixels changed "
            f"(at most {DISTRICT_PIXELS_CHANGED_MAX}), the rest by a mean of {rest}"
            f" (at most {DISTRICT_REST_CHANGE_MEAN_MAX})"
        )


def within(band, low_high):
    low, high = low_high
    return band.point(lambda value: 255 if low <= value <= high else 0)


def chip_fill(frame):
    red, green, blue = frame.split()
    inside = ImageChops.multiply(within(red, CHIP_RED), within(green, CHIP_GREEN))
    inside = ImageChops.multiply(inside, within(blue, CHIP_BLUE))
    return ImageChops.multiply(
        inside, within(ImageChops.subtract(blue, red), CHIP_BLUE_OVER_RED)
    )


def chip_blobs(frame):
    """Bottom centres of connected blobs of chip fill with the size of a chip."""
    width = SIZE[0]
    fill = chip_fill(frame).tobytes()
    unvisited = {index for index, value in enumerate(fill) if value}
    chips = []
    while unvisited:
        stack = [unvisited.pop()]
        low_x = high_x = stack[0] % width
        low_y = high_y = stack[0] // width
        while stack:
            index = stack.pop()
            x, y = index % width, index // width
            low_x, high_x = min(low_x, x), max(high_x, x)
            low_y, high_y = min(low_y, y), max(high_y, y)
            for neighbour in (index - 1, index + 1, index - width, index + width):
                # A step left from column 0 or right from the last column lands in the next row.
                if neighbour in unvisited and abs(neighbour % width - x) <= 1:
                    unvisited.remove(neighbour)
                    stack.append(neighbour)
        columns, rows = high_x - low_x + 1, high_y - low_y + 1
        if (CHIP_WIDTH_PX[0] <= columns <= CHIP_WIDTH_PX[1]
                and CHIP_HEIGHT_PX[0] <= rows <= CHIP_HEIGHT_PX[1]):
            chips.append(((low_x + high_x) / 2, high_y))
    return chips


def check_names_went(directory, tag, frames, opening):
    hidden = opening + "-names-off"
    shown = chip_blobs(frames[opening])
    left = chip_blobs(frames[hidden])
    if len(shown) != RC_CHIPS_WITH_NAMES or len(shown) - len(left) != PLACE_NAMES:
        raise ValueError(
            f"Expected L to hide exactly {PLACE_NAMES} place names in {directory}: "
            f"{len(shown)} chips in {opening} (expected {RC_CHIPS_WITH_NAMES}), "
            f"{len(left)} in {hidden} (expected {len(DISTRICT_ANCHORS)})"
        )
    for shot, chips in ((opening, shown), (hidden, left)):
        for district, (x, y) in DISTRICT_ANCHORS.items():
            matches = sum(math.dist((cx, cy), (x, y)) <= DISTRICT_REACH_PX for cx, cy in chips)
            if matches != 1:
                raise ValueError(
                    f"Expected one chip for {district} near {(x, y)} in "
                    f"{directory / f'{tag}-{shot}.png'}, found {matches}"
                )


def mean_difference(before, after):
    return sum(ImageStat.Stat(ImageChops.difference(before, after)).mean) / 3


def check_pictures_differ(directory, tag, frames, pairs, minimum, failure):
    for before, after in pairs:
        change = mean_difference(frames[before], frames[after])
        if change < minimum:
            raise ValueError(
                f"{failure} from {directory / f'{tag}-{before}.png'} to "
                f"{directory / f'{tag}-{after}.png'}: mean difference {change:.2f}, "
                f"expected at least {minimum}"
            )


def check_the_wheel_passed_40_m(directory, tag, frames):
    check_pictures_differ(
        directory, tag, frames, [("city-40m", "city-5m")], VIEW_CHANGE_MEAN_MIN,
        "The wheel did not go closer than 40 m",
    )


def check_every_view_moved(directory, tag, frames):
    # Compare the first zoom with the original F3 shot, before L hid the names.
    names = [shot for shot in frames if shot != "city-preview-names-off"]
    check_pictures_differ(
        directory, tag, frames, zip(names, names[1:]), VIEW_CHANGE_MEAN_MIN,
        "The view did not change",
    )


def check_every_light_returned(directory, tag, frames):
    for before, after in LIGHT_RETURNS:
        change = mean_difference(frames[before], frames[after])
        if change > LIGHT_RETURN_MEAN_MAX:
            raise ValueError(
                f"F4 did not give the original light back from {directory / f'{tag}-{before}.png'} "
                f"to {directory / f'{tag}-{after}.png'}: mean difference {change:.2f}, "
                f"expected at most {LIGHT_RETURN_MEAN_MAX}"
            )


def check_every_light_changed(directory, tag, frames):
    pairs = [
        pair for lights in LIGHT_PICTURES for pair in zip(lights, lights[1:])
    ]
    check_pictures_differ(
        directory, tag, frames, pairs, LIGHT_CHANGE_MEAN_MIN, "F4 did not change the light",
    )


try:
    directory = Path(directory)
    last_capture = Path(started).stat().st_mtime_ns
    log = directory / "game.log"
    fresh_file(log, last_capture)
    check_boot(log, name)

    seen = {}
    frames = {}
    for step in steps.split():
        if not step.startswith("shot:"):
            continue
        path = directory / f"{tag}-{step[5:]}.png"
        last_capture = fresh_file(path, last_capture)
        frame = decoded(path)
        if all(low == high for low, high in frame.getextrema()):
            raise ValueError(f"Blank new Rock City screenshot at {path}")
        digest = hashlib.sha256(frame.tobytes()).digest()
        if digest in seen and step[5:] not in LIGHT_RETURN_SHOTS:
            raise ValueError(f"Duplicate new Rock City screenshots at {seen[digest]} and {path}")
        seen.setdefault(digest, path)
        frames[step[5:]] = frame
    if name == "city-visit":
        check_f2_switched_the_districts(directory, tag, frames)
        check_the_wheel_passed_40_m(directory, tag, frames)
        check_names_went(directory, tag, frames, "city-opening")
        check_every_light_changed(directory, tag, frames)
        check_every_light_returned(directory, tag, frames)
    if name == "city-preview":
        check_names_went(directory, tag, frames, "city-preview")
        check_every_view_moved(directory, tag, frames)
except (OSError, ValueError) as error:
    sys.exit(str(error))
PY
}

visit city-visit "$city_steps" --rock-city
visit city-preview "$preview_steps"
visit city-missing "$missing_steps" --rock-city

printf '%s\n' 'Rock City opened with 191 parts. F2 switched the district blocks and F4 cycled the light.' \
    'In both the opening preview and F3, L hid thirteen names and left The Roots and The Stillworks.' \
    'Both walked the names at five poses (labels-*); the game counted every name in the picture placed, none overlapping. Check the labels-* pictures.' \
    'F3 switched live Home to Rock City. The wheel and right-drag moved the view through 222 m, 40 m, 2,400 m and orbit.' \
    'The wheel went on to 5 m. Check in city-5m that the eye is over the ground and outside every building.' \
    'Missing city refused with zero steps, writes and renames through F12.' \
    'Inspect the pictures for name placement, districts and lighting. Check that city-unavailable shows recovery instructions and no city.'

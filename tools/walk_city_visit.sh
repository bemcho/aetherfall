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
# "New Rock City shown: 190 parts". It takes fifteen pictures at 1280x720, the game window's settings
# default (the walker's -S sizes the display, not the window, as in walk_rock_preview.sh): the opening
# view (970 m) with the names, the opening view with L pressed (the names off; L is pressed again before
# the next picture) and the three lights of the opening view (-dawn, -night, -original-again), 222 m
# and its three lights, 40 m and its Dawn, 2,400 m, the 2,400 m view again with F2 pressed (the five
# district blocks and their labels off; F2 is pressed again before the next), one orbit and its Dawn.
# Look at them: the new city stands under the same sky, the old slab, boxes, labels and people are
# gone, the thirteen names stand over their buildings, and nothing of it is half drawn.
# Run 2 starts on live Home with the city folder, without --rock-city, and presses F3: the Home
# loading cover goes up for the preview and must stay until the new city is shown (city-preview).
# Then, as in run 1 (pointer at 640:360, same scroll counts from the 970 m start), the wheel goes in
# to 222 m and on to 40 m, out to the 2,400 m stop, and a right-drag orbits (city-preview-222m,
# -40m, -2400m, -orbit). Run 2 fails unless each of those pictures differs clearly from the one
# before it: the wheel and the right-drag must work in the F3 view from live Home.
# The change is the mean absolute pixel difference over the three channels (see
# VIEW_CHANGE_MEAN_MIN below for how the threshold was measured).
# Run 3 starts the same way as run 1 without the variable, with the walk's own empty data folder:
# the log must say the city is missing, and the picture shows the old city.
# Runs 1 and 2 fail when the log says "loading cover expired", and when the cover lifted before
# the new city was shown: "New Rock City shown" must come before the "Home shown after" line.
# Run 1 also fails unless F2 took the district blocks away: the camera stands still between the
# 2,400 m picture and the F2 picture, so the blocks are the pixels that changed strongly (the
# district blocks fill about 87,000 pixels at 1280x720). The check counts them (DISTRICT_* below),
# and does not depend on the colour of the blocks, which the sunset fog changes.
# Run 1 also fails unless all thirteen place names stand in the opening picture and L took them
# away. A name is a chip: a rectangle of the Chip surface of the game's theme (a fill from 26303b at
# the top to 1d252e at the bottom, the district blocks are grey, blue = red), so the walk counts the
# chip-sized connected blobs of that fill in the whole picture (CHIP_* below) and wants the picture
# with the names to hold exactly thirteen more of them than the picture with L pressed, and
# exactly fourteen in all (the names and the district label "The Roots"). Exactly, so a name that
# stands twice or a stray chip fails it as a missing one does. Run 2 has no picture with L pressed,
# so it counts F3's picture (city-preview) absolutely: fourteen. A pixel count passed batch 5 with
# six names missing (seven chips clear 8,000 pixels). The blobs count chips, so one missing name
# fails it whatever the others cover. It does not see which building a name stands over, nor a
# name's words: look at the picture.
# Measured in the 1280x720 pictures of batch 5 (verify 487517b7, walk-city-visit.LFHqEW,
# walk-city-preview.E91hAK and walk-city-missing.8KsJuv): the opening picture holds eight chip blobs
# (seven names and the district label "The Roots"), the L picture one (The Roots), F3's picture
# eight (seven names and The Roots), the old-city picture thirteen (the old labels; the Library there
# is a button with another fill). A chip is 52 to 114 px wide and 24 or 25 high, 957 to 2,045 px of
# fill. The blobs that are no chip: the key hint (a four-line chip about 298 x 75 px, wider than a
# chip; the batch 5 two-line one was 490x41), the news chip's lower edge (270x9) and the rim of the
# old Library button (62x4). So a chip blob is 44 to 130 px wide and 20 to 30 px high. The model of
# reports/city-names-2-fix-5-layout.py puts all thirteen names on screen at the opening view, each of
# them 55 to 116 px wide and 26 high with its border (the fill inside is 2 px less each way).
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

# The queue drops variables given from outside, so the walk names the folder itself.
# AETHERFALL_CITY_WALK_DIR is test-only: tools/test_walk_city_visit.py points it at a made-up
# folder. The queue never sets it.
city_dir=${AETHERFALL_CITY_WALK_DIR:-/home/bemcho/.local/share/aetherfall/city}
[ -d "$city_dir" ] || fail "The new Rock City is not at $city_dir"

unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME AETHERFALL_CITY_DIR
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
umask 077
size=1280x720

# Each wheel notch is two lines at 0.9 each. The Table opens at 970 m: 7 notches in end at 222 m,
# 9 more reach the 40 m stop, and 36 out reach the 2,400 m stop, wherever the camera was.
# The Table opens over the central stairs, whose plain surface alone fills a 40 m picture. So after
# the 222 m picture a middle drag takes the ground under the pointer, the roof of the big building
# at the upper left of that picture (345, 220), to the middle of the window (640, 360); the 40 m
# picture then looks at that building. A middle drag grabs the ground under the pointer, and its
# reach grows with the distance, so the pan is undone at 2,400 m with the same pull scaled by
# 222/2400 (about 30 and 14 pixels), which leaves the 2,400 m and orbit pictures on the stairs.
city_steps='waitlog:(?:^|:\s)New\sRock\sCity\sshown:\s190\sparts$:300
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
scroll:9 sleep:1 shot:city-40m
key:F4:0.2 sleep:1 shot:city-40m-dawn
key:F4:0.2 sleep:1
key:F4:0.2 sleep:1
scroll:-36 sleep:1 at:640:360 drag:2:-30:-14:0.5 at:640:360 sleep:1 shot:city-2400m
key:F2:0.2 sleep:1 shot:city-2400m-districts-off
key:F2:0.2 sleep:1
drag:3:280:0:0.8 sleep:1 shot:city-orbit
key:F4:0.2 sleep:1 shot:city-orbit-dawn'
preview_steps='key:F3:0.2 waitlog:(?:^|:\s)New\sRock\sCity\sshown:\s190\sparts$:300
sleep:2 shot:city-preview
at:640:360 scroll:7 sleep:1 shot:city-preview-222m
scroll:9 sleep:1 shot:city-preview-40m
scroll:-36 sleep:1 at:640:360 sleep:1 shot:city-preview-2400m
drag:3:280:0:0.8 sleep:1 shot:city-preview-orbit'
missing_steps='waitlog:(?:^|:\s)New\sRock\sCity\sunavailable,\sthe\sold\scity\sstays:\sthe\scity\sfolder\s.*\sis\smissing$:60
at:640:360 sleep:1 shot:old-city'

# Starts the game with the flags after the third argument, with the city folder $2 (empty: none),
# and keeps the evidence in a folder of its own. The shared walker sends the advertised F12 after
# the steps.
visit() {
    name=$1 folder=$2 steps=$3
    shift 3
    out=$(mktemp -d "$base/walk-$name.XXXXXX")
    tag=${out##*/walk-}
    started="$out/.capture-start"
    : > "$started"
    printf '%s\n' "Retained new Rock City evidence at $out"
    if [ -n "$folder" ]; then
        env AETHERFALL_CITY_DIR="$folder" "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
            -S "$size" -T 600 -F 0 -r 'Home shown after' -i "$steps" \
            -- "${walk_still_flags[@]}" "$@" || fail "The new Rock City walker failed in $out"
    else
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
            -S "$size" -T 600 -F 0 -r 'Home shown after' -i "$steps" \
            -- "${walk_still_flags[@]}" "$@" || fail "The old Rock City walker failed in $out"
    fi
    check_evidence "$out" "$tag" "$started" "$steps" "$name"
}

# The log must say what the run is for, hold no error, and every picture must be fresh, whole
# and at the walk size; the pictures of one run must differ from each other.
check_evidence() {
    python3 -B - "$@" <<'PY'
import hashlib
import re
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

directory, tag, started, steps, name = sys.argv[1:]
SIZE = (1280, 720)
# F2's pair of pictures (city-2400m and city-2400m-districts-off) is one still view: what F2 took
# away is the pixels whose largest channel difference exceeds DISTRICT_CHANNEL_CHANGE_MIN, and the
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
# The names of the plan: the picture with them holds exactly this many chips more than the one
# without, and a Rock City picture with the district labels shown holds exactly this many chips in
# all: the names and "The Roots" (the one district label that stands in view; F2 hides the others).
PLACE_NAMES = 13
DISTRICT_LABEL_CHIPS = 1
RC_CHIPS_WITH_NAMES = PLACE_NAMES + DISTRICT_LABEL_CHIPS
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
SHOWN = re.compile(r"New Rock City shown: 190 parts$")
HOME_SHOWN = re.compile(r"Home shown after \d+ ms")
EXPIRED = re.compile(r"loading cover expired")
UNAVAILABLE = re.compile(
    r"New Rock City unavailable, the old city stays: the city folder .* is missing$"
)
error_level = re.compile(r"(?:^|\s)ERROR(?:\s|:)")
game_error = re.compile(
    r"panicked at|wgpu (error|validation error)|device lost|shadererror|rendererror"
    r"|(shader|render(er| pipeline)?)[^:]* (error|failed|failure)"
    r"|(error (processing|compiling|loading)|failed to (process|compile|load)) shader",
    re.IGNORECASE,
)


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


def check_districts_went(directory, tag, frames):
    changed, rest = strongly_changed_pixels(
        frames["city-2400m"], frames["city-2400m-districts-off"]
    )
    path = directory / f"{tag}-city-2400m-districts-off.png"
    if changed < DISTRICT_PIXELS_CHANGED_MIN:
        raise ValueError(
            f"F2 did not take the district blocks away in {path}: {changed} pixels changed "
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
    """How many connected blobs of chip fill have the size of a chip."""
    width = SIZE[0]
    fill = chip_fill(frame).tobytes()
    unvisited = {index for index, value in enumerate(fill) if value}
    chips = 0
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
            chips += 1
    return chips


def check_names_went(directory, tag, frames):
    shown = chip_blobs(frames["city-opening"])
    left = chip_blobs(frames["city-opening-names-off"])
    if shown - left != PLACE_NAMES or shown != RC_CHIPS_WITH_NAMES:
        raise ValueError(
            f"The place names are not exactly the {PLACE_NAMES} there should be, or L did not take "
            f"them all away: {shown} chips in {directory / f'{tag}-city-opening.png'} (expected "
            f"{RC_CHIPS_WITH_NAMES}), {left} in "
            f"{directory / f'{tag}-city-opening-names-off.png'} (expected {DISTRICT_LABEL_CHIPS}), "
            f"expected the {PLACE_NAMES} place names to be the difference"
        )


def check_names_in_preview(directory, tag, frames):
    """F3 has no picture with the names off, so the count is absolute."""
    shown = chip_blobs(frames["city-preview"])
    if shown != RC_CHIPS_WITH_NAMES:
        raise ValueError(
            f"F3 does not show exactly the {PLACE_NAMES} place names and the district label: "
            f"{shown} chips in {directory / f'{tag}-city-preview.png'}, expected {RC_CHIPS_WITH_NAMES}"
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


def check_every_view_moved(directory, tag, frames):
    names = list(frames)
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
    raw = log.read_text(encoding="utf-8", errors="replace").splitlines()
    lines = [re.sub(r"^\S+\s+\w+\s+\S+:\s+", "", line) for line in raw]
    errors = [line for line in raw if error_level.search(line) or game_error.search(line)]
    if errors:
        raise ValueError(f"New Rock City game errors in {log}:\n" + "\n".join(errors))
    expired = [line for line in raw if EXPIRED.search(line)]
    if expired:
        raise ValueError(f"The loading cover expired in {log}:\n" + "\n".join(expired))
    shown = [line for line in lines if SHOWN.search(line)]
    unavailable = [line for line in lines if UNAVAILABLE.search(line)]
    if name in ("city-visit", "city-preview") and (len(shown) != 1 or unavailable):
        raise ValueError(f"New Rock City was not shown whole once in {log}: {shown!r} {unavailable!r}")
    if name in ("city-visit", "city-preview"):
        # The cover that waits for the city lifts after it: the first one at the start of the
        # Rock City launch, the second one (F3's) after live Home's own.
        shown_at = next(index for index, line in enumerate(lines) if SHOWN.search(line))
        covers = [index for index, line in enumerate(lines) if HOME_SHOWN.search(line)]
        lifted = covers[0 if name == "city-visit" else 1:][:1]
        if not lifted or lifted[0] < shown_at:
            raise ValueError(f"The loading cover lifted before the new city was shown in {log}: {covers!r} {shown_at!r}")
    if name == "city-missing" and (shown or len(unavailable) != 1):
        raise ValueError(f"The missing city was not reported once in {log}: {shown!r} {unavailable!r}")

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
        check_districts_went(directory, tag, frames)
        check_names_went(directory, tag, frames)
        check_every_light_changed(directory, tag, frames)
        check_every_light_returned(directory, tag, frames)
    if name == "city-preview":
        check_names_in_preview(directory, tag, frames)
        check_every_view_moved(directory, tag, frames)
except (OSError, ValueError) as error:
    sys.exit(str(error))
PY
}

visit city-visit "$city_dir" "$city_steps" --rock-city
visit city-preview "$city_dir" "$preview_steps"
visit city-missing '' "$missing_steps" --rock-city

printf '%s\n' 'The new Rock City was shown whole (opening, opening with L, 222 m, 40 m, 2,400 m, 2,400 m with F2, orbit), F2 took the district blocks away, all thirteen place names stood and L took them away, F4 changed the light (the opening and 222 m under Original, Dawn, Night and Original again; the 40 m view and the orbit under Dawn), F3 showed it through the cover and the wheel and right-drag moved its view (222 m, 40 m, 2,400 m, orbit), and a run without it showed the old city.' \
    'Look at the pictures: the old slab, boxes, labels and people must be gone under the new city, the thirteen names over their buildings and the five district blocks with their labels shown except in the L and F2 pictures, and under each of the four lights the warm gold lit side, the cool shade, the glow and the sunset haze must look like the painting.'

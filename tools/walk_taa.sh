#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# GFX-01 slice 4: SMAA against TAA in Rock City. Two runs at 2560x1440, first `game.gfx_aa = smaa`,
# then `taa`, from the same start with the same input, each as video and as stills at the same steps,
# with frames.csv. It prints the median gpu_ms of both and judges neither: look at the pictures.
# The input is the same in both runs; the phase of the clouds, water and wind is not: their clocks
# start before the city is shown, and a screenshot takes a varying time.
# Run it in grouped DF verify, which the walker needs to start --rock-city.
#
# - The setting. Settings has no row for it yet, so each run writes it into its own private
#   settings.txt. The log must say which antialiasing Rock City chose, and under taa also that
#   TAA's render pass ran; under smaa it must not have.
# - Motion is on: of the walk flags that hold the picture still, --reduce-motion is left out (it
#   holds the flowing water, the clouds, the falls and the wind). --no-sky-flashes stays, so that a
#   random lightning flash does not differ between the runs.
# - Clouds and Gardens are High in every scene: the gardens' wind stands still without the weather.
# - The gardens. The game reads them from <city>/gardens, and the installed release keeps them
#   beside its city folder, so each run gets a private city folder of links, removed afterwards.
# - No walking people: home/mod.rs keeps them hidden in Rock City. No steam until FX-07 is in.
#
# Stills: the camera has stopped by the time a picture is taken, except *-moving, taken while an
# arrow key still pans. Only the video shows edges crawling and trails behind a moving camera. How
# long the key is then held varies, so those pans come last, and the two *-moving pictures need not
# stand at the same place in both runs.
#
# Each pair of SMAA stills must differ somewhere in its subject's part, and the walk prints how much
# of the part changed. Other things move there too (plants by the water, weather clouds beside the
# cloud sea), so a pair that passes does not show that its subject moved: until a real run has given
# the numbers, judge the pairs by eye.
walk_omit_flag --reduce-motion
set -eu
export LC_ALL=C

size=2560x1440

fail() {
    printf 'walk-taa: %s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'the walk takes no arguments'
tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -d "${PWQ_OUT:-}" ] && [ "$(pwd -P)" = "$tree" ] ||
    fail 'expected grouped DF verify in its pinned checkout'
binary="$tree/target/playtest/aetherfall"
[ -x "$binary" ] || fail "expected the queued binary at $binary"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"
city=$AETHERFALL_CITY_DIR
[ -d "$city" ] || fail "no city release at $city"
gardens="$city/gardens"
[ -d "$gardens" ] || gardens="${city%/*}/gardens"
[ -f "$gardens/garden-layout.json" ] || fail "no gardens release at $gardens"

unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
umask 077

# The view opens 970 m from the central stair, looking north, tilted 60 degrees; a picture is
# 2560x1440 and its middle is 1280:720. One wheel notch multiplies the distance by 0.81. A right
# drag turns or tilts by 0.004 rad a pixel (131 px are 30 degrees). A middle drag pans by 0.001 of
# the camera's distance a pixel, whatever the window's size: at 2560x1440 the ground goes about 1.7
# times as far as the pointer, so the drags below are not the pixels between two points of a
# picture. The distances below are about right; both runs get the same input.
#
# F1 hides the windows and L the names, so that only the city is in the pictures.
start='waitlog:New\sRock\sCity\sshown:\s191\sparts$:300
key:L:0.2 sleep:0.5 key:F1:0.2 at:1280:720 sleep:5'
# The cloud sea, the islands' waterfalls and the weather clouds, from the 2,400 m limit and then
# from about 1,030 m, both tilted to 30 degrees.
sky='scroll:-20 sleep:1 drag:3:0:-131:0.5 at:1280:720 sleep:4
shot:cloud-sea-1 sleep:3 shot:cloud-sea-2
scroll:4 sleep:4 shot:weather-clouds-1 sleep:3 shot:weather-clouds-2'
# The canals east of the stair, from about 235 m and 125 m, tilted to 45 degrees.
water='at:1280:720 drag:3:0:131:0.5 sleep:0.5
at:1600:720 drag:2:-184:0:0.5 at:1280:720 scroll:7 sleep:0.5 drag:3:0:-65:0.5 at:1280:720 sleep:4
shot:water-1 sleep:2 shot:water-2
scroll:3 sleep:4 shot:water-near-1 sleep:2 shot:water-near-2'
# A planted block west and north of the stair, from about 55 m.
garden='scroll:-10 sleep:0.5 drag:3:0:65:0.5 sleep:0.5
at:875:608 drag:2:250:89:0.5 at:1280:720 scroll:14 sleep:0.5 drag:3:0:-65:0.5 at:1280:720 sleep:4
shot:garden-wind-1 sleep:2 shot:garden-wind-2'
# The slow camera moves, over the roofs and paving near (about 235 m down to 55 m) and then far.
# Back to the opening view first. The arrow keys pan one distance a second, so the slow moves are
# middle drags and a right-drag orbit, and the short key pans are the fast case.
near='scroll:-14 sleep:0.5 drag:3:0:65:0.5 sleep:0.5
at:1385:841 drag:2:-77:-95:0.5 at:1280:720 scroll:7 sleep:0.5
at:690:440 drag:2:339:161:0.5 at:1280:720 scroll:7 sleep:4
shot:move-near-start
drag:2:-600:0:8 at:1280:720 shot:move-near-panned
drag:3:250:0:6 at:1280:720 shot:move-near-orbited sleep:2'
far='scroll:-14 sleep:4 shot:move-far-start
drag:2:-300:0:8 at:1280:720 shot:move-far-panned
drag:3:250:0:8 at:1280:720 shot:move-far-orbited sleep:2'
# The far key stays held until the pan has stopped at the map's corner, however long the picture
# takes, so that in both runs the short key back leaves the near pan at one place.
key_pans='down:Left sleep:0.3 shot:move-far-moving sleep:2 up:Left sleep:2
down:Right sleep:0.3 up:Right scroll:14 sleep:4
down:Left sleep:0.5 shot:move-near-moving up:Left sleep:2'
steps="$start $sky $water $garden $near $far $key_pans"
# Each pair of stills, with the part of the picture its subject fills: the cloud sea and the falls
# lie at the sides, around the city; the canals and the planted block were dragged to the middle.
still_pairs='cloud-sea:sides weather-clouds:sides water:middle water-near:middle garden-wind:middle'

# A city folder of links to the release, with the gardens where the game looks for them.
link_the_city() {
    local folder=$1 entry
    mkdir -- "$folder"
    for entry in "$city"/*; do
        ln -s -- "$entry" "$folder/"
    done
    [ -e "$folder/gardens" ] || ln -s -- "$gardens" "$folder/gardens"
}

# Removes the links alone, so that nothing keeping the evidence follows them into the release.
unlink_the_city() {
    find "$1" -maxdepth 1 -type l -delete
    rmdir -- "$1"
}

check_log() {
    local log=$1 settings=$2 antialiasing=$3
    [ -f "$log" ] || fail "no game log at $log"
    grep -Fq "Display settings: file=$settings mode=windowed size=$size window=$size" "$log" ||
        fail "not the private settings at $size in $log"
    grep -Fq 'Home weather: first frame drawn quality=High' "$log" ||
        fail "the weather clouds were not drawn in $log"
    grep -Fq "Rock City antialiasing: $antialiasing" "$log" ||
        fail "Rock City did not draw with $antialiasing in $log"
    if grep -F 'Rock City antialiasing: ' "$log" | grep -Fqv "Rock City antialiasing: $antialiasing"; then
        fail "Rock City also drew with another antialiasing in $log"
    fi
    check_taa_pass "$log" "$antialiasing"
    if grep -Eq 'gardens unavailable|cannot draw|loading cover expired|requires MSAA to be disabled|(^|[[:space:]])ERROR[[:space:]]|panicked at' "$log"; then
        fail "a refusal, an error or a panic in $log"
    fi
}

# The line above says what was asked for. The game writes this one once TAA's render pass ran.
check_taa_pass() {
    local log=$1 antialiasing=$2 line='Rock City TAA pass drawn'
    case $antialiasing in
        Taa) grep -Fq "$line" "$log" || fail "TAA never drew in $log" ;;
        Smaa) ! grep -Fq "$line" "$log" || fail "TAA drew in the SMAA run in $log" ;;
    esac
}

check_pictures() {
    local out=$1 tag=$2 step
    [ -s "$out/$tag.mp4" ] || fail "no video in $out"
    for step in $steps; do
        case $step in
            shot:*) [ -s "$out/$tag-${step#shot:}.png" ] || fail "missing picture ${step#shot:} in $out" ;;
        esac
    done
}

# Under SMAA a held scene gives the same pixels twice; TAA's jitter would hide that, so its stills
# are not compared. Only the subject's part counts: clouds or banners elsewhere on the screen move
# too, and would vouch for still water.
check_motion() {
    local out=$1 tag=$2
    # shellcheck disable=SC2086 # one argument a pair
    python3 -B - "$out" "$tag" $still_pairs <<'PY' || fail "a scene stood still in $out"
import sys

from PIL import Image, ImageChops

# Boxes of left, top, right and bottom, as shares of the picture.
PARTS = {
    "sides": [(0, 0, 0.25, 1), (0.75, 0, 1, 1)],
    "middle": [(0.25, 0.25, 0.75, 0.75)],
}


def subject(path, part):
    picture = Image.open(path).convert("RGB")
    width, height = picture.size
    return [
        picture.crop((round(left * width), round(top * height), round(right * width), round(bottom * height)))
        for left, top, right, bottom in PARTS[part]
    ]


def changed_pixels(first, second):
    red, green, blue = ImageChops.difference(first, second).split()
    largest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    return largest.width * largest.height - largest.histogram()[0]


WHERE = {"sides": "at its sides", "middle": "in its middle"}

out, tag, *pairs = sys.argv[1:]
still = []
for pair in pairs:
    scene, part = pair.split(":")
    first, second = (subject(f"{out}/{tag}-{scene}-{number}.png", part) for number in (1, 2))
    changed = sum(changed_pixels(a, b) for a, b in zip(first, second))
    pixels = sum(box.width * box.height for box in first)
    print(f"walk-taa: {scene} changed {changed} of {pixels} pixels ({changed / pixels:.3%}) {WHERE[part]}")
    if not changed:
        still.append(scene)
if still:
    sys.exit(f"walk-taa: {', '.join(still)} did not move")
PY
}

median_gpu_ms() {
    python3 -B - "$1" <<'PY'
import csv
import sys
from statistics import median

with open(sys.argv[1], encoding="utf-8", newline="") as trace:
    times = [float(row["gpu_ms"]) for row in csv.DictReader(trace) if row.get("gpu_ms")]
if not times:
    sys.exit(f"walk-taa: no gpu_ms in {sys.argv[1]}")
print(f"{median(times):.2f} over {len(times)} frames")
PY
}

# Runs one antialiasing and leaves its median in `measured`.
run_walk() {
    local choice=$1 drawn=$2 out tag settings status=0
    out=$(mktemp -d "$tree/target/playtest/walk-taa-$choice.XXXXXX")
    tag=${out##*/walk-}
    settings="$out/data/aetherfall/settings.txt"
    mkdir -p -- "${settings%/*}"
    printf '%s\n' 'display.mode = windowed' "display.size = $size" \
        "game.gfx_aa = $choice" 'game.clouds = high' 'game.gardens = high' > "$settings"
    link_the_city "$out/city"
    printf 'walk-taa: %s evidence at %s\n' "$choice" "$out"

    AETHERFALL_CITY_DIR="$out/city" "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
        -S "$size" -T 900 -F 0 -r 'Home shown after' -V -f -i "$steps" \
        -- "${walk_still_flags[@]}" --rock-city || status=$?
    unlink_the_city "$out/city"
    [ "$status" -eq 0 ] || fail "the walker failed in $out"

    check_log "$out/game.log" "$settings" "$drawn"
    check_pictures "$out" "$tag"
    [ "$choice" != smaa ] || check_motion "$out" "$tag"
    measured=$(median_gpu_ms "$out/frames.csv")
}

run_walk smaa Smaa
smaa_ms=$measured
run_walk taa Taa
taa_ms=$measured
printf 'walk-taa: median gpu_ms smaa %s\n' "$smaa_ms"
printf 'walk-taa: median gpu_ms taa %s\n' "$taa_ms"

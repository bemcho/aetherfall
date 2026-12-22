#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# GFX-01 slice 4: SMAA against TAA in the Rock City view. Three runs at 2560x1440: `smaa` at 1x,
# `taa` at 1x and `taa` at Render scale 1.5x. Each takes the owner's way there: live Home on its own
# copy of a saved Month, then F3 (the game refuses --trace-frames with --rock-city). Each takes the
# same input, as video and as stills at the same steps, with frames.csv.
#
# Look first at the owner-* stills and the video up to owner-end: the scene of the owner's recording,
# low over the front of the city towards the Weigh House, a slow approach by wheel, a slow orbit and
# down to the stair. For that part alone each run prints its median gpu_ms, the card's clock and the
# card's peak memory. None of the figures is judged. A lightly loaded card clocks down and then
# needs more ms for the same work, so read gpu_ms with the clock beside it.
#
# - The settings. Each run writes game.gfx_aa and game.gfx_scale into its own private settings.txt.
#   The log must say which antialiasing Rock City chose, and under taa also that TAA's render pass
#   ran; under smaa it must not have.
# - Motion is on: of the walk flags that hold the picture still, --reduce-motion is left out (it
#   holds the water, the clouds, the falls, the steam and the wind). --no-sky-flashes stays, so that
#   a random lightning flash does not differ between the runs. The sky is shown, as to the owner.
# - Clouds, Gardens and Workshop steam are High.
# - The gardens. The game reads them from <city>/gardens, and the installed release keeps them
#   beside its city folder, so each run gets a private city folder of links, removed afterwards.
#
# The input is the same in all runs; the phase of the clouds, water, steam and wind is not, and no
# pixel of one run can be compared with another's. The walk draws far fewer frames a second than the
# owner's screen shows, so TAA's trails here are not quite those the owner sees: that stays for the
# owner to judge.
#
# Each pair of smaa stills must differ somewhere in its subject's part, and the walk prints how much
# of the part changed. Other things move there too, so a pair that passes does not show that its
# subject moved: judge the pairs by eye.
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
command -v nvidia-smi >/dev/null || fail 'the walk records clock and memory with nvidia-smi'
city=$AETHERFALL_CITY_DIR
[ -d "$city" ] || fail "no city release at $city"
gardens="$city/gardens"
[ -d "$gardens" ] || gardens="${city%/*}/gardens"
[ -f "$gardens/garden-layout.json" ] || fail "no gardens release at $gardens"
fixture="$tree/data/home/saves/board_day8.ron"

unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
umask 077

# Live Home opens, and F3 shows, the view 970 m from the central stair, looking north, tilted 60
# degrees; a picture is 2560x1440 and its middle is 1280:720. One wheel notch multiplies the
# distance by 0.81. A right drag turns or tilts by 0.004 rad a pixel (131 px are 30 degrees). A
# middle drag pans by 0.001 of the camera's distance a pixel, whatever the window's size. The
# distances below are about right; every run gets the same input.
# Each drag holds still for 0.2 s after the press and before the release (xinput.py), so that at a
# low frame rate no run loses part of it.
#
# F1 hides the windows and L the names, so that only the city is in the pictures.
start='waitlog:(?:^|:\s)Home:\snew\scity\sready$:300 at:1280:720 sleep:1
key:F3:0.2 waitlog:(?:^|:\s)Home\sview:\sRock\sCity\sat\stick\s[0-9]+\shash\s[0-9a-f]{16}$:60
key:F1:0.2 waitlog:(?:^|:\s)Home\swindows:\sHidden$:30
key:L:0.2 waitlog:(?:^|:\s)City\snames:\sHidden$:30 sleep:3'
# The owner's scene. Tilt down to 22 degrees at about 515 m, come in by single notches to about
# 275 m, orbit 18 degrees and back, tilt to 55 degrees and come down to about 63 m beside the stair,
# then turn there and back. Camera moves are short drags and notches, never keys.
owner='drag:3:0:-166:1:0.2 scroll:3 sleep:2 shot:owner-start
scroll:1 sleep:1 scroll:1 sleep:1 scroll:1 sleep:2 shot:owner-front
drag:3:40:0:4:0.2 drag:3:40:0:4:0.2 sleep:0.5 shot:owner-orbit
drag:3:-80:0:6:0.2 sleep:0.5
drag:3:0:144:1:0.2 scroll:2 sleep:1 scroll:2 sleep:1 scroll:2 sleep:1 scroll:1 sleep:1
at:1280:720 drag:2:-250:0:2:0.2 at:1280:720 sleep:2 shot:owner-stair
drag:3:40:0:4:0.2 drag:3:-40:0:4:0.2 sleep:0.5 shot:owner-end'
# The four vats of the two workshops in their steam, from about 340 m, tilted to 25 degrees.
steam='scroll:-13 sleep:0.5 at:1280:720 drag:2:-305:188:0.5:0.2 scroll:5 sleep:0.5
at:1280:720 drag:3:0:-131:0.5:0.2 sleep:4 shot:steam-1 sleep:3 shot:steam-2'
# The canal east of the stair from about 120 m, tilted to 45 degrees.
water='at:1280:720 drag:2:362:-538:0.5:0.2 scroll:5 sleep:0.5 at:1280:720 drag:3:0:87:0.5:0.2 sleep:4
shot:water-near-1 sleep:2 shot:water-near-2'
# A planted block west and north of the stair, from about 50 m.
garden='scroll:-5 sleep:0.5 at:1280:720 drag:2:759:271:0.5:0.2 scroll:9 sleep:4
shot:garden-wind-1 sleep:2 shot:garden-wind-2'
# The cloud sea and the islands' waterfalls from the 2,400 m limit, tilted to 30 degrees.
sky='scroll:-30 sleep:0.5 at:1280:720 drag:3:0:-65:0.5:0.2 sleep:4
shot:cloud-sea-1 sleep:3 shot:cloud-sea-2'
# Last, the fast case: a short key pan, pictured while the key is held.
pan='scroll:8 sleep:2 down:Left sleep:1 shot:pan-moving up:Left sleep:1'
steps="$start $owner $steam $water $garden $sky $pan"
# Each pair of stills, with the part of the picture its subject fills: the cloud sea and the falls
# lie at the sides, around the city; the other subjects were dragged to the middle.
still_pairs='steam:middle water-near:middle garden-wind:middle cloud-sea:sides'

# The card's clock and the memory in use on it, by any program, twice a second until stopped.
card_log=''
record_card() {
    nvidia-smi -i 0 --query-gpu=timestamp,clocks.gr,memory.used --format=csv,noheader,nounits \
        -lms 500 > "$1/card.csv" &
    card_log=$!
}
stop_card_log() {
    [ -n "$card_log" ] || return 0
    kill "$card_log" 2>/dev/null || true
    wait "$card_log" 2>/dev/null || true
    card_log=''
}
trap stop_card_log EXIT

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
    grep -Fq 'Home steam: on quality=High vents=4' "$log" ||
        fail "the steam was not drawn in $log"
    grep -Fq "Rock City antialiasing: $antialiasing" "$log" ||
        fail "Rock City did not draw with $antialiasing in $log"
    if grep -F 'Rock City antialiasing: ' "$log" | grep -Fqv "Rock City antialiasing: $antialiasing"; then
        fail "Rock City also drew with another antialiasing in $log"
    fi
    check_taa_pass "$log" "$antialiasing"
    if grep -Eq 'city unavailable|gardens unavailable|cannot draw|loading cover expired|requires MSAA to be disabled|(^|[[:space:]])ERROR[[:space:]]|panicked at' "$log" ||
        grep -Eiq 'device lost|wgpu (validation )?error|out ?of ?memory' "$log"; then
        fail "a refusal, an error or a panic in $log"
    fi
}

# An empty SCALE_LINE means the run stays at 1x, where the game logs no size.
check_scale() {
    local log=$1 scale_line=$2 last
    last=$(grep -Eo 'Render scale: [0-9].*$' "$log" | tail -n 1 || true)
    [ "$last" = "$scale_line" ] || fail "not the render scale of this run in $log: '$last'"
}

# The antialiasing line says what was asked for. The game writes this one once TAA's pass ran.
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

# The median gpu_ms, the card's clock and its peak memory for the owner's scene, which lies between
# the pictures owner-start and owner-end. card_samples and the card figures follow
# tools/walk_render_scale.sh.
print_owner_scene_figures() {
    local out=$1 tag=$2 name=$3
    python3 -B - "$out" "$tag" "$name" <<'PY' || fail "no figures for the owner's scene in $out"
import csv
import sys
from datetime import datetime
from pathlib import Path
from statistics import median


def fail(message):
    sys.exit(f"walk-taa: {message}")


def card_samples(path):
    """Time, clock in MHz and memory in MiB of each sample, without lines that are cut short or
    hold no numbers."""
    samples = []
    for line in path.read_text().splitlines(keepends=True):
        fields = line.split(",")
        numbers = all(field.strip().isdigit() for field in fields[1:])
        if len(fields) == 3 and line.endswith("\n") and numbers:
            taken = datetime.strptime(fields[0], "%Y/%m/%d %H:%M:%S.%f").timestamp()
            samples.append((taken, int(fields[1]), int(fields[2])))
    return samples


directory, tag, name = sys.argv[1:]
directory = Path(directory)
trace = directory / "frames.csv"
with trace.open(encoding="utf-8", newline="") as rows:
    frames = list(csv.DictReader(rows))
if not frames:
    fail(f"{trace}: no frames")
# The game writes the trace's last row as it quits. Before it starts, the walker may wait for the
# card while another game runs on it.
game_end = trace.stat().st_mtime
game_start = game_end - float(frames[-1]["elapsed_s"])
first, last = (
    (directory / f"{tag}-{shot}.png").stat().st_mtime for shot in ("owner-start", "owner-end")
)

times = [float(row["gpu_ms"]) for row in frames
         if row["gpu_ms"] and first <= game_start + float(row["elapsed_s"]) <= last]
if not times:
    fail(f"{trace}: no gpu_ms in the owner's scene")
print(f"walk-taa: {name}: median gpu_ms {median(times):.2f} "
      f"over {len(times)} frames of the owner's scene")

samples = card_samples(directory / "card.csv")
clocks = [clock for taken, clock, _ in samples if first <= taken <= last]
if not clocks:
    fail(f"{directory / 'card.csv'}: no graphics clock in the owner's scene")
print(f"walk-taa: {name}: graphics clock {min(clocks)} to {max(clocks)} MHz, "
      f"median {median(clocks):.0f}, over {len(clocks)} samples of the owner's scene")
before = [memory for taken, _, memory in samples if taken < game_start]
during = [memory for taken, _, memory in samples if game_start <= taken <= game_end]
print(f"walk-taa: {name}: memory of the whole card at most {max(during)} MiB, "
      f"{before[-1] if before else 'unknown'} before the game")
PY
}

# run_walk NAME CHOICE DRAWN SCALE PICTURE: one antialiasing at one render scale. PICTURE is the
# scaled picture's size, empty at 1x.
run_walk() {
    local name=$1 choice=$2 drawn=$3 scale=$4 picture=$5
    local out tag settings save line='' wait_for_scale='' status=0
    if [ -n "$picture" ]; then
        line="Render scale: ${scale}x, picture $picture, window $size"
        wait_for_scale="waitlog:${line// /\\s}\$:300"
    fi
    out=$(mktemp -d "$tree/target/playtest/walk-taa-$name.XXXXXX")
    tag=${out##*/walk-}
    settings="$out/data/aetherfall/settings.txt"
    save="$out/scratch/board_day8.ron"
    mkdir -p -- "${settings%/*}" "${save%/*}"
    printf '%s\n' 'display.mode = windowed' "display.size = $size" 'display.vsync = off' \
        "game.gfx_aa = $choice" "game.gfx_scale = $scale" \
        'game.clouds = high' 'game.gardens = high' 'game.steam = high' > "$settings"
    cp -- "$fixture" "$save"
    link_the_city "$out/city"
    printf 'walk-taa: %s evidence at %s\n' "$name" "$out"

    record_card "$out"
    AETHERFALL_CITY_DIR="$out/city" "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
        -S "$size" -T 600 -F 0 -r 'Home shown after' -V -f -i "$wait_for_scale $steps" \
        -- "${walk_still_flags[@]}" --home --continue --home-save "$save" || status=$?
    stop_card_log
    unlink_the_city "$out/city"
    [ "$status" -eq 0 ] || fail "the walker failed in $out"

    check_log "$out/game.log" "$settings" "$drawn"
    check_scale "$out/game.log" "$line"
    check_pictures "$out" "$tag"
    [ "$name" != smaa-1x ] || check_motion "$out" "$tag"
    print_owner_scene_figures "$out" "$tag" "$name"
}

run_walk smaa-1x smaa Smaa 1 ''
run_walk taa-1x taa Taa 1 ''
run_walk taa-15x taa Taa 1.5 3840x2160
printf '%s\n' 'walk-taa: compare the owner-* stills and the videos up to owner-end first, by eye.'

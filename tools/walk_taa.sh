#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
# GFX-01 slice 4: SMAA against TAA in the Rock City view. Three runs at 2560x1440: `smaa` at 1x,
# `taa` at 1x and `taa` at Render scale 1.5x. Each takes the owner's way there: live Home on its own
# copy of a saved Month, then F3. Each takes the same input, as video and as stills at the same
# steps.
#
# Look first at the owner-* stills and the video up to owner-end: the scene of the owner's recording,
# low over the front of the city towards the Weigh House, a slow approach by wheel, a slow orbit and
# down to the stair. What that part costs is measured by tools/speed/taa.sh.
#
# The walk has the card to itself (gpu_exclusive in pwq.json): TAA builds a picture from the frames
# before it, so beside other games, at fewer frames a second, the trails and the softness in the
# videos and in the pan-moving still would differ from run to run.
#
# - The settings. Each run writes game.gfx_aa and game.gfx_scale into its own private settings.txt.
#   The log must say which antialiasing the city look chose, and under taa also that TAA's render
#   pass ran; under smaa it must not have.
# - Live Home's golden light is off. With it on, live Home draws with the chosen antialiasing
#   before F3, and neither line would tell of the Rock City view.
# - Motion is on: of the walk flags that hold the picture still, --reduce-motion is left out (it
#   holds the water, the clouds, the falls, the steam and the wind). --no-sky-flashes stays, so that
#   a random lightning flash does not differ between the runs. The sky is shown, as to the owner.
# - Clouds, Gardens and Workshop steam are High. The log's "fitted" line is live Home's: F3 fits the
#   gardens again without a line of its own, so judge the plants after F3 by the garden-wind stills.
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

# Checks the grouped verify and sets the checkout, the walker and the save's source.
taa_setup() {
    tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
    [ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -d "${PWQ_OUT:-}" ] && [ "$(pwd -P)" = "$tree" ] ||
        fail 'expected grouped DF verify in its pinned checkout'
    binary="$tree/target/playtest/aetherfall"
    [ -x "$binary" ] || fail "expected the queued binary at $binary"
    walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    [ -x "$walk" ] || fail "DF walker unavailable at $walk"
    city=$AETHERFALL_CITY_DIR
    [ -d "$city" ] || fail "no city release at $city"
    fixture="$tree/data/home/saves/board_day8.ron"

    unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
    export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
    export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
    umask 077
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
    grep -Fq 'Home gardens: fitted ' "$log" ||
        fail "the gardens were not drawn in $log"
    grep -Fq "City look antialiasing: $antialiasing" "$log" ||
        fail "Rock City did not draw with $antialiasing in $log"
    if grep -F 'City look antialiasing: ' "$log" | grep -Fqv "City look antialiasing: $antialiasing"; then
        fail "Rock City also drew with another antialiasing in $log"
    fi
    check_taa_pass "$log" "$antialiasing"
    if grep -Eq 'city unavailable|gardens unavailable|cannot draw|loading cover expired|still compiling|requires MSAA to be disabled|(^|[[:space:]])ERROR[[:space:]]|panicked at' "$log" ||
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
    local log=$1 antialiasing=$2 line='City look TAA pass drawn'
    case $antialiasing in
        Taa) grep -Fq "$line" "$log" || fail "TAA never drew in $log" ;;
        Smaa) ! grep -Fq "$line" "$log" || fail "TAA drew in the SMAA run in $log" ;;
    esac
}

check_video() {
    [ -s "$out/$tag.mp4" ] || fail "no video in $out"
}

# check_stills STEPS
check_stills() {
    local step
    for step in $1; do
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

# Each run as NAME CHOICE DRAWN SCALE PICTURE: one antialiasing at one render scale, the line its
# log names it by, and at a scale over 1x the scaled picture's size.
taa_runs=('smaa-1x smaa Smaa 1' 'taa-1x taa Taa 1' 'taa-15x taa Taa 1.5 3840x2160')

# The line the game logs for a saved SCALE with its PICTURE size; none without one.
taa_scale_line() {
    [ -z "${2:-}" ] || printf 'Render scale: %sx, picture %s, window %s' "$1" "$2" "$size"
}

# A fresh folder with the run's settings and its own copy of the save.
prepare_run() {
    local name=$1 choice=$2 scale=$3
    out=$(mktemp -d "$tree/target/playtest/walk-taa-$name.XXXXXX")
    tag=${out##*/walk-}
    settings="$out/data/aetherfall/settings.txt"
    save="$out/scratch/board_day8.ron"
    mkdir -p -- "${settings%/*}" "${save%/*}"
    printf '%s\n' 'display.mode = windowed' "display.size = $size" 'display.vsync = off' \
        "game.gfx_aa = $choice" "game.gfx_scale = $scale" 'game.gfx_home_look = off' \
        'game.clouds = high' 'game.gardens = high' 'game.steam = high' > "$settings"
    cp -- "$fixture" "$save"
    printf 'walk-taa: %s evidence at %s\n' "$name" "$out"
}

# play_run DRAWN SCALE_LINE STEPS WALKER_OPTION...: the prepared run, its log and its stills.
play_run() {
    local drawn=$1 line=$2 run_steps=$3 wait_for_scale='' status=0
    shift 3
    [ -z "$line" ] || wait_for_scale="waitlog:${line// /\\s}\$:300"
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
        -S "$size" -T 600 -F 0 -r 'Home shown after' "$@" -i "$wait_for_scale $run_steps" \
        -- "${walk_still_flags[@]}" --home --continue --home-save "$save" || status=$?
    [ "$status" -eq 0 ] || fail "the walker failed in $out"

    check_log "$out/game.log" "$settings" "$drawn"
    check_scale "$out/game.log" "$line"
    check_stills "$run_steps"
}

main() {
    [ "$#" -eq 0 ] || fail 'the walk takes no arguments'
    local entry name choice drawn scale picture
    taa_setup
    for entry in "${taa_runs[@]}"; do
        read -r name choice drawn scale picture <<<"$entry"
        prepare_run "$name" "$choice" "$scale"
        play_run "$drawn" "$(taa_scale_line "$scale" "$picture")" "$steps" -V
        check_video
        [ "$name" != smaa-1x ] || check_motion "$out" "$tag"
    done
    printf '%s\n' 'walk-taa: compare the owner-* stills and the videos up to owner-end first, by eye.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

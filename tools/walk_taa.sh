#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
# GFX-01 slice 4: SMAA against TAA, at 2560x1440, in the Rock City view and in live Home. Pictures
# only: what TAA costs is tools/speed/taa.sh's to measure.
#
# The Rock City view: three runs, `smaa` at 1x, `taa` at 1x and `taa` at Render scale 1.5x. Each
# takes the owner's way there: live Home on its own copy of a saved Month, then F3. Each takes the
# same input, as video and as stills at the same steps.
#
# Look first at the owner-* stills and the video up to owner-end: the scene of the owner's recording,
# low over the front of the city towards the Weigh House, a slow approach by wheel, a slow orbit and
# down to the stair.
#
# The walk has the card to itself (gpu_exclusive in pwq.json): TAA builds a picture from the frames
# before it, so beside other games, at fewer frames a second, the trails and the softness in the
# videos and in the pan-moving still would differ from run to run.
#
# - The settings. Each run writes game.gfx_aa and game.gfx_scale into its own private settings.txt.
#   The log must say which antialiasing was chosen, and under taa also that TAA's render pass ran;
#   under smaa it must not have.
# - Live Home smooths by the Antialiasing row from its first frame and F3 keeps it, so both lines
#   are logged in live Home: they do not tell that a TAA pass ran in the Rock City view itself.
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
#
# Live Home in today's light (golden light off), Gardens and Workshop steam High, four runs:
#   live-smaa, live-taa: Reduce Motion, so that both see the same scene. Four stills of the opening
#       view, then 222 m, the canal and 40 m, and a slow pan and orbit at the canal, each pictured as
#       the drag ends, again once settled and once more. Judged, and each number printed:
#       - colour: the mean of an even box of sand, stone and water differs by 1 level at most, and
#         that of the sky, in the two lower corners of the opening view, by 2 levels a channel.
#       - sharpness: every TAA still holds more fine detail than SMAA's still blurred by 1 px.
#       - the pan and the orbit changed the view: under SMAA by a real amount, and under TAA by half
#         as much or more.
#       - smear: under TAA, the picture as a move ends is no further from the settled one than
#         SMAA's two are apart plus TAA's own two settled ones are, but for a small allowance, over
#         the whole picture and in the worst of its tiles.
#       - shimmer: under TAA, at most 0.5 % of the pixels swing by more than 8 levels across the
#         four stills of the held opening view. SMAA's share is printed beside it.
#     Printed and not judged: how much the four stills differ, under TAA and under SMAA, over the
#     picture and in the worst tile (a flickering roof edge shows there), and the mean colour of
#     the sky and of the city in the opening view, under both (only the sky's difference is judged).
#   live-moving: TAA, motion on: the canal's water and the plants in the wind as pairs, a pan under
#       way. A pair that is pixel for pixel the same fails. TAA's jitter alone makes two pictures
#       differ, so a passing pair does not show that water or plants moved: judge them by eye.
#   live-clouds: TAA with Clouds High: the opening view and 222 m, to look at.
# With Clouds Off live Home draws into 16 bits a colour under TAA and into 8 under SMAA, with HDR
# under neither: nothing tonemaps the sky cards in either. With HDR under TAA the sky was 5 to 15
# levels off (reports/taa-todays-light/colours, 22/12/2026), which the sky's limit is there to see.
# Each must log its antialiasing, TAA its pass, and every live run must be in today's light.
# Every limit needs a first real run: the colour one (in the moving Rock City stills of walk
# f5193099 water and paving differed by up to 1.3 levels, and on a build of a5af7795, 16 bits
# without HDR, a city box of another view by up to 1.7), the sharpness one (taken from the f5193099
# stills, in the golden light: TAA held 1.29 times the blurred still's detail or more), the sky's
# (set by the lead; that build's sky differed by 0.3 levels a channel at most, at noon, dusk and
# night), and the moves' and smear's (no run has pictured a move's end). The walk prints so beside
# each number.
# The shimmer limit comes from 24 filmed frames of a held view with drift taken out
# (reports/taa-todays-light/flicker, 22/12/2026, other views than this one): TAA with 8 bits a
# colour swung 4.9 to 5.9 % of the pixels, TAA with HDR, and so 16 bits, 0.15 % and SMAA 0.07 % or
# less. On a build of a5af7795, 16 bits without HDR swung 0.11 % at 222 m and 0.10 % at 60 m. Four
# stills give a pixel fewer chances to swing, so passing does not prove a calm picture.
# Trails, crawl and the orbit itself are for people, in the videos: the walk does not judge them.
walk_omit_flag --reduce-motion
set -eu
export LC_ALL=C

size=2560x1440
# What the next run passes to the game before its own flags.
run_flags=("${walk_still_flags[@]}")

fail() {
    printf 'walk-taa: %s\n' "$*" >&2
    exit 1
}

# Live Home opens, and F3 shows, the view 970 m from the central stair, looking north, tilted 60
# degrees; a picture is 2560x1440 and its middle is 1280:720. One wheel notch multiplies the
# distance by 0.81. A right drag turns or tilts by 0.008 rad a pixel (65 px are 30 degrees): twice
# gt_camera's rate, as kept pictures show. A middle drag pans by 0.001 of the camera's distance a
# pixel, whatever the window's size. The distances below are about right; every run gets the same
# input.
# Each drag holds still for 0.2 s after the press and before the release (xinput.py), so that at a
# low frame rate no run loses part of it.
#
# F1 hides the windows and L the names, so that only the city is in the pictures.
start='waitlog:(?:^|:\s)Home:\snew\scity\sready$:300 at:1280:720 sleep:1
key:F3:0.2 waitlog:(?:^|:\s)Home\sview:\sRock\sCity\sat\stick\s[0-9]+\shash\s[0-9a-f]{16}$:60
key:F1:0.2 waitlog:(?:^|:\s)Home\swindows:\sHidden$:30
key:L:0.2 waitlog:(?:^|:\s)City\snames:\sHidden$:30 sleep:3'
# The owner's scene. Tilt down to 12 degrees, the tilt's limit, at about 515 m, come in by single
# notches to about 275 m, orbit 37 degrees and back, tilt to 78 degrees and come down to about 63 m
# beside the stair, then turn there and back. Camera moves are short drags and notches, never keys.
owner='drag:3:0:-166:1:0.2 scroll:3 sleep:2 shot:owner-start
scroll:1 sleep:1 scroll:1 sleep:1 scroll:1 sleep:2 shot:owner-front
drag:3:40:0:4:0.2 drag:3:40:0:4:0.2 sleep:0.5 shot:owner-orbit
drag:3:-80:0:6:0.2 sleep:0.5
drag:3:0:144:1:0.2 scroll:2 sleep:1 scroll:2 sleep:1 scroll:2 sleep:1 scroll:1 sleep:1
at:1280:720 drag:2:-250:0:2:0.2 at:1280:720 sleep:2 shot:owner-stair
drag:3:40:0:4:0.2 drag:3:-40:0:4:0.2 sleep:0.5 shot:owner-end'
# The four vats of the two workshops in their steam, from about 340 m, tilted to 18 degrees.
steam='scroll:-13 sleep:0.5 at:1280:720 drag:2:-305:188:0.5:0.2 scroll:5 sleep:0.5
at:1280:720 drag:3:0:-131:0.5:0.2 sleep:4 shot:steam-1 sleep:3 shot:steam-2'
# The canal east of the stair from about 120 m, tilted to 58 degrees.
water='at:1280:720 drag:2:362:-538:0.5:0.2 scroll:5 sleep:0.5 at:1280:720 drag:3:0:87:0.5:0.2 sleep:4
shot:water-near-1 sleep:2 shot:water-near-2'
# A planted block west and north of the stair, from about 50 m.
garden='scroll:-5 sleep:0.5 at:1280:720 drag:2:759:271:0.5:0.2 scroll:9 sleep:4
shot:garden-wind-1 sleep:2 shot:garden-wind-2'
# The cloud sea and the islands' waterfalls from the 2,400 m limit, tilted to 28 degrees.
sky='scroll:-30 sleep:0.5 at:1280:720 drag:3:0:-65:0.5:0.2 sleep:4
shot:cloud-sea-1 sleep:3 shot:cloud-sea-2'
# Last, the fast case: a short key pan, pictured while the key is held.
pan='scroll:8 sleep:2 down:Left sleep:1 shot:pan-moving up:Left sleep:1'
steps="$start $owner $steam $water $garden $sky $pan"
# Each pair of stills, with the part of the picture its subject fills: the cloud sea and the falls
# lie at the sides, around the city; the other subjects were dragged to the middle.
still_pairs='steam:middle water-near:middle garden-wind:middle cloud-sea:sides'
# Live Home. Its antialiasing and TAA's first pass are logged as Home opens, so the walk waits for
# them, then hides the windows and the names.
live_clear='key:F1:0.2 waitlog:(?:^|:\s)Home\swindows:\sHidden$:30
key:L:0.2 waitlog:(?:^|:\s)City\snames:\sHidden$:30 sleep:3'
# From the opening view (970 m, 60 degrees) to 222 m, and from there to the canal east of the stair
# at 118 m, tilted 45 degrees: the place of the Rock City runs' water-near view, seen flatter. From
# here $garden follows, which keeps the tilt.
live_to_222='scroll:7 sleep:3'
live_to_canal='at:1280:720 drag:2:-851:0:0.5:0.2 scroll:3 sleep:0.5
at:1280:720 drag:3:0:-33:0.5:0.2 sleep:4'
# Four stills of one view held still: how much they differ is the picture's own shimmer.
held_stills='shot:opening sleep:0.7 shot:opening-2 sleep:0.7 shot:opening-3 sleep:0.7 shot:opening-4'
# A slow pan and a slow orbit of 30 degrees, each pictured as the drag ends, again once the picture
# settled and once more, so that a move's smear is told from TAA's shimmer.
live_orbit='at:1280:720 drag:3:65:0:3:0.2'
live_moves="at:1280:720 drag:2:-200:0:3:0.2 shot:pan-after sleep:3 shot:pan-settled
sleep:0.7 shot:pan-still
$live_orbit shot:orbit-after sleep:3 shot:orbit-settled sleep:0.7 shot:orbit-still"
declare -A live_steps=(
    [held]="$held_stills $live_to_222 shot:at-222 $live_to_canal shot:canal $live_moves
        scroll:9 sleep:3 shot:at-40"
    [moving]="$live_to_222 $live_to_canal shot:water-near-1 sleep:2 shot:water-near-2 $garden $pan
        $live_orbit sleep:1"
    [clouds]="shot:opening $live_to_222 shot:at-222"
)
# Each as NAME CHOICE DRAWN CLOUDS SCENE: the run's antialiasing, the line its log names it by, its
# Clouds row and the steps it plays. Only the held runs take --reduce-motion.
live_runs=('live-smaa smaa Smaa off held' 'live-taa taa Taa off held'
    'live-moving taa Taa off moving' 'live-clouds taa Taa high clouds')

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
    if grep -Fxq 'game.clouds = high' "$settings"; then
        grep -Fq 'Home weather: first frame drawn quality=High' "$log" ||
            fail "the weather clouds were not drawn in $log"
    fi
    grep -Fq 'Home steam: on quality=High vents=4' "$log" ||
        fail "the steam was not drawn in $log"
    grep -Fq 'Home gardens: fitted ' "$log" ||
        fail "the gardens were not drawn in $log"
    grep -Fq "City look antialiasing: $antialiasing" "$log" ||
        fail "the view did not draw with $antialiasing in $log"
    if grep -F 'City look antialiasing: ' "$log" | grep -Fqv "City look antialiasing: $antialiasing"; then
        fail "the view also drew with another antialiasing in $log"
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
    print(f"walk-taa: {scene} changed {changed} of {pixels} pixels ({changed / pixels:.3%}) {WHERE[part]}; "
          "other things move there too, so this does not prove its motion")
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
# prepare_run NAME CHOICE SCALE [CLOUDS]
prepare_run() {
    local name=$1 choice=$2 scale=$3 clouds=${4:-high}
    out=$(mktemp -d "$tree/target/playtest/walk-taa-$name.XXXXXX")
    tag=${out##*/walk-}
    settings="$out/data/aetherfall/settings.txt"
    save="$out/scratch/board_day8.ron"
    mkdir -p -- "${settings%/*}" "${save%/*}"
    printf '%s\n' 'display.mode = windowed' "display.size = $size" 'display.vsync = off' \
        "game.gfx_aa = $choice" "game.gfx_scale = $scale" 'game.gfx_home_look = off' \
        "game.clouds = $clouds" 'game.gardens = high' 'game.steam = high' > "$settings"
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
        -- "${run_flags[@]}" --home --continue --home-save "$save" || status=$?
    [ "$status" -eq 0 ] || fail "the walker failed in $out"

    check_log "$out/game.log" "$settings" "$drawn"
    check_scale "$out/game.log" "$line"
    check_stills "$run_steps"
}

# The steps until Home's camera is drawn with DRAWN: the antialiasing line, and TAA's first pass.
drawn_steps() {
    printf '%s' "waitlog:(?:^|:\\s)City\\slook\\santialiasing:\\s$1\$:60"
    [ "$1" != Taa ] || printf ' %s' 'waitlog:(?:^|:\s)City\slook\sTAA\spass\sdrawn$:60'
}

# play_live_run NAME CHOICE DRAWN CLOUDS SCENE
play_live_run() {
    local name=$1 choice=$2 drawn=$3 clouds=$4 scene=$5
    prepare_run "$name" "$choice" 1 "$clouds"
    run_flags=("${walk_still_flags[@]}")
    [ "$scene" != held ] || run_flags+=(--reduce-motion)
    play_run "$drawn" '' "$(drawn_steps "$drawn") $live_clear ${live_steps[$scene]}" -V
    grep -Fq 'Home golden light: Off' "$out/game.log" || fail "live Home was not in today's light in $out"
    check_video
}

# judge_live_pictures SMAA TAA MOVING: each the folder and file name prefix of a run's pictures.
judge_live_pictures() {
    python3 -B - "$@" <<'PY' || fail 'live Home under TAA did not pass its pictures'
import itertools
import sys

from PIL import Image, ImageChops, ImageFilter, ImageStat

# An even surface of one still each, as left, top, right and bottom of a 2560x1440 picture. The
# sky is judged by APART's boxes.
EVEN_BOXES = {
    "sand": ("at-222", (2340, 1220, 2540, 1340)),
    "stone": ("at-222", (1225, 1000, 1375, 1150)),
    "water": ("canal", (1700, 1000, 1900, 1200)),
}
STILLS = ("opening", "at-222", "canal", "at-40")
HELD_STILLS = ("opening", "opening-2", "opening-3", "opening-4")
MOVING_PAIRS = ("water-near", "garden-wind")
COLOUR_LEVELS_MAX = 1.0
SKY_LEVELS_MAX = 2.0
SOFT_BLUR_PX = 1.0
# Across and down: tiles of 80 px in a 2560x1440 picture.
TILES = (32, 18)
# A ghost of a tenth everywhere adds 1.5 levels or more to a city view, a full one in a tile 14.
WHOLE_SMEAR_LEVELS_MAX = 0.75
TILE_SMEAR_LEVELS_MAX = 3.0
VIEW_MOVED_LEVELS_MIN = 5.0
TAA_MOVED_SHARE_MIN = 0.5
SWING_LEVELS = 8
SWINGING_SHARE_MAX = 0.005
# Of the opening view, as left, top, right and bottom of a 2560x1440 picture: the sky in the two
# lower corners, beside the grey district blocks, and the middle of the city.
APART = {
    "sky": ((40, 1090, 340, 1230), (2260, 1100, 2540, 1400)),
    "city": ((700, 150, 1900, 850),),
}
UNPROVEN = "unproven until a first real run"

smaa, taa, moving = sys.argv[1:]
failures = []


def picture(run, shot):
    return Image.open(f"{run}-{shot}.png").convert("RGB")


def blurred(image):
    return image.filter(ImageFilter.GaussianBlur(SOFT_BLUR_PX))


def difference(first, second):
    """The mean difference over pixels and channels."""
    return sum(ImageStat.Stat(ImageChops.difference(first, second)).mean) / 3


def tile_differences(first, second):
    """The mean difference over channels in each tile, row by row."""
    channels = ImageChops.difference(first, second).split()
    small = [channel.convert("F").resize(TILES, Image.Resampling.BOX) for channel in channels]
    across, down = TILES
    return [sum(channel.getpixel((x, y)) for channel in small) / 3 for y in range(down) for x in range(across)]


def detail(image):
    """The mean difference of neighbouring pixels, across and down."""
    width, height = image.size
    across = difference(image.crop((0, 0, width - 1, height)), image.crop((1, 0, width, height)))
    down = difference(image.crop((0, 0, width, height - 1)), image.crop((0, 1, width, height)))
    return (across + down) / 2


def even_mean(run, shot, box):
    image = picture(run, shot)
    across, down = image.width / 2560, image.height / 1440
    left, top, right, bottom = box
    crop = image.crop((round(left * across), round(top * down), round(right * across), round(bottom * down)))
    return ImageStat.Stat(crop).mean


def mean_colour(run, shot, boxes):
    """The mean of each channel over the boxes of one still, each pixel counting once."""
    means = [even_mean(run, shot, box) for box in boxes]
    areas = [(right - left) * (bottom - top) for left, top, right, bottom in boxes]
    return [sum(mean[channel] * area for mean, area in zip(means, areas)) / sum(areas) for channel in range(3)]


def judge_colour(surface, shot, boxes, levels_max):
    """The channel furthest apart between SMAA's mean colour of the boxes and TAA's."""
    apart = max(abs(a - b) for a, b in zip(mean_colour(smaa, shot, boxes), mean_colour(taa, shot, boxes)))
    print(f"walk-taa: {surface} differs by {apart:.2f} levels between SMAA and TAA "
          f"(limit {levels_max:.2f}, {UNPROVEN})")
    if apart > levels_max:
        failures.append(f"{surface} differs by {apart:.2f} levels")


def judge_colours():
    judge_colour("sky", "opening", APART["sky"], SKY_LEVELS_MAX)
    for surface, (shot, box) in EVEN_BOXES.items():
        judge_colour(surface, shot, [box], COLOUR_LEVELS_MAX)


def judge_sharpness():
    for shot in STILLS:
        sharp, under_taa = picture(smaa, shot), detail(picture(taa, shot))
        print(f"walk-taa: {shot} holds {under_taa / detail(sharp):.2f} of SMAA's fine detail under TAA, "
              f"{detail(blurred(sharp)) / detail(sharp):.2f} when SMAA's is blurred (the limit, {UNPROVEN}; "
              "a flickering edge counts as detail here)")
        if under_taa <= detail(blurred(sharp)):
            failures.append(f"{shot} is softer than SMAA's blurred still")


def furthest_apart(run):
    """Over the picture and in the worst tile, the largest difference of any two held stills."""
    pairs = list(itertools.combinations([picture(run, shot) for shot in HELD_STILLS], 2))
    return (max(difference(a, b) for a, b in pairs),
            max(max(tile_differences(a, b)) for a, b in pairs))


def report_held_view():
    (over_taa, tile_taa), (over_smaa, tile_smaa) = furthest_apart(taa), furthest_apart(smaa)
    print(f"walk-taa: {len(HELD_STILLS)} stills of the held opening view, the two furthest apart: over the "
          f"picture TAA {over_taa:.2f}, SMAA {over_smaa:.2f} levels; in the worst tile TAA {tile_taa:.2f}, "
          f"SMAA {tile_smaa:.2f} levels (no limit yet: nothing fails on these)")


def swinging_share(run):
    """The share of the pixels whose brightness spans over SWING_LEVELS across the held stills."""
    lightest, *others = (picture(run, shot).convert("L") for shot in HELD_STILLS)
    darkest = lightest
    for still in others:
        lightest, darkest = ImageChops.lighter(lightest, still), ImageChops.darker(darkest, still)
    spans = ImageChops.subtract(lightest, darkest).histogram()
    return sum(spans[SWING_LEVELS + 1:]) / sum(spans)


def judge_held_view_swing():
    under_taa, under_smaa = swinging_share(taa), swinging_share(smaa)
    print(f"walk-taa: the held opening view: {under_taa:.3%} of the pixels swing by more than "
          f"{SWING_LEVELS} levels under TAA across its stills (limit {SWINGING_SHARE_MAX:.3%}) and "
          f"{under_smaa:.3%} under SMAA; the limit comes from 24 filmed frames, so passing does not "
          "prove a calm picture")
    if under_taa > SWINGING_SHARE_MAX:
        failures.append(f"the held view flickers under TAA: {under_taa:.3%} over {SWINGING_SHARE_MAX:.3%}")


def report_sky_and_city():
    for part, boxes in APART.items():
        under_taa, under_smaa = ("/".join(f"{level:.1f}" for level in mean_colour(run, "opening", boxes))
                                 for run in (taa, smaa))
        print(f"walk-taa: opening {part}: mean colour, red/green/blue, under TAA {under_taa}, under SMAA "
              f"{under_smaa} (the sky's difference is judged, the city's has no limit yet; the boxes "
              "are placed by one kept picture)")


def judge_view_moved(move, before):
    """A drag that the game lost leaves the view as it was, which would also pass for no smear."""
    under_smaa, under_taa = (difference(picture(run, before), picture(run, f"{move}-settled"))
                             for run in (smaa, taa))
    taa_least = TAA_MOVED_SHARE_MIN * under_smaa
    print(f"walk-taa: {move}: moved the view by {under_smaa:.2f} levels under SMAA (at least "
          f"{VIEW_MOVED_LEVELS_MIN:.2f}) and {under_taa:.2f} under TAA (at least {taa_least:.2f}); "
          f"limits {UNPROVEN}")
    if under_smaa < VIEW_MOVED_LEVELS_MIN:
        failures.append(f"the {move} did not move the view under SMAA")
    if under_taa < taa_least:
        failures.append(f"the {move} left the TAA picture as it was")


def judge_smear(move):
    """What is left of the change after a move once SMAA's and TAA's own shimmer are taken off."""
    after, settled, still = (picture(taa, f"{move}-{moment}") for moment in ("after", "settled", "still"))
    smaa_pair = [picture(smaa, f"{move}-{moment}") for moment in ("after", "settled")]
    moved, smaa_moved, shimmer = (difference(after, settled), difference(*smaa_pair),
                                  difference(settled, still))
    whole = moved - smaa_moved - shimmer
    tiles = [a - b - c for a, b, c in zip(tile_differences(after, settled), tile_differences(*smaa_pair),
                                          tile_differences(settled, still))]
    worst = max(tiles)
    row, column = divmod(tiles.index(worst), TILES[0])
    at = f"{column * 2560 // TILES[0]}:{row * 1440 // TILES[1]}"
    print(f"walk-taa: {move}: as it ends, the TAA picture is {moved:.2f} from the settled one (SMAA's two "
          f"{smaa_moved:.2f}, TAA's shimmer {shimmer:.2f}): {whole:.2f} beyond them over the picture (limit "
          f"{WHOLE_SMEAR_LEVELS_MAX:.2f}) and {worst:.2f} in the worst tile, at {at} (limit "
          f"{TILE_SMEAR_LEVELS_MAX:.2f}); limits {UNPROVEN}; a trail that fades before the picture, "
          "0.2 s or more after the move, is not seen")
    if whole > WHOLE_SMEAR_LEVELS_MAX:
        failures.append(f"the {move} smears over the picture: {whole:.2f} over {WHOLE_SMEAR_LEVELS_MAX:.2f}")
    if worst > TILE_SMEAR_LEVELS_MAX:
        failures.append(f"the {move} smears in a tile: {worst:.2f} over {TILE_SMEAR_LEVELS_MAX:.2f} at {at}")


def judge_moves():
    before = "canal"
    for move in ("pan", "orbit"):
        judge_view_moved(move, before)
        judge_smear(move)
        before = f"{move}-settled"


def judge_life():
    for scene in MOVING_PAIRS:
        first, second = (picture(moving, f"{scene}-{number}") for number in (1, 2))
        print(f"walk-taa: live {scene}: the two TAA pictures differ by {difference(first, second):.2f} "
              "levels; TAA's jitter alone does that, so this does not prove motion")
        if ImageChops.difference(first, second).getbbox() is None:
            failures.append(f"{scene} stood still")


judge_colours()
judge_sharpness()
report_held_view()
judge_held_view_swing()
report_sky_and_city()
judge_moves()
judge_life()
if failures:
    sys.exit("walk-taa: " + "; ".join(failures))
PY
}

main() {
    [ "$#" -eq 0 ] || fail 'the walk takes no arguments'
    local entry name choice drawn scale picture clouds scene
    taa_setup
    for entry in "${taa_runs[@]}"; do
        read -r name choice drawn scale picture <<<"$entry"
        prepare_run "$name" "$choice" "$scale"
        play_run "$drawn" "$(taa_scale_line "$scale" "$picture")" "$steps" -V
        check_video
        [ "$name" != smaa-1x ] || check_motion "$out" "$tag"
        [ "$drawn" != Taa ] || printf 'walk-taa: %s: %s\n' "$name" \
            'its TAA line is logged in live Home and does not prove a TAA pass in the Rock City view'
    done
    local -A pictures
    for entry in "${live_runs[@]}"; do
        read -r name choice drawn clouds scene <<<"$entry"
        play_live_run "$name" "$choice" "$drawn" "$clouds" "$scene"
        pictures[$name]="$out/$tag"
    done
    judge_live_pictures "${pictures[live-smaa]}" "${pictures[live-taa]}" "${pictures[live-moving]}"
    printf '%s\n' 'walk-taa: compare the owner-* stills and the videos up to owner-end first, by eye.' \
        'walk-taa: then the live-* videos, for trails behind the moves, water, plants and clouds.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

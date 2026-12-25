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
# Live Home in today's light (golden light off), Gardens and Workshop steam High, five runs:
#   live-smaa, live-taa: Reduce Motion, so that both see the same scene. Twelve stills of the opening
#       view, the last eight for the hall stairs alone, then 222 m, the canal and 40 m, and a slow pan
#       and orbit at the canal, each followed by four stills 0.5 s apart, then the settled picture and
#       one more. Judged by the rules below.
#   live-truth: SMAA at Render scale 2, where the game shows the mean of each four pixels, taken in
#       linear light: what SMAA and TAA at 1x are both held to be near. The same canal, pan, orbit and
#       40 m, each once settled, and no video.
#   live-moving: TAA, motion on: the canal's water and the plants in the wind as pairs, a pan under
#       way. A pair that is pixel for pixel the same fails. TAA's jitter alone makes two pictures
#       differ, so a passing pair does not show that water or plants moved: judge them by eye.
#   live-clouds: TAA with Clouds High: the opening view and 222 m, to look at.
#
# RULES of the live runs, each with how its limit was set. "The run" is job d5247f83 (22/12/2026), the
# one set of stills most were read on. Job d6d8645e passed with the rules before the repairs; no walk
# has run with these. Readings and history: aetherfall.worktrees/reports/taa-todays-light/WALK-LIMITS.md
# SMAA against TAA:
#   - stone and water boxes: 1 level. Set from walk f5193099 (moving stills differed by 1.3 at most).
#     The stone lay on a roof until release r8b made that roof a garden (3.02 levels in job 9bf75b45).
#     Now it is two boxes of bare paving left and right of the great stair, their mean as one: 0.31 in
#     job 9bf75b45, 0.57 in 8d8a787f, and in the hard shadows of older games 0.69 in d5247f83 and 0.83 in
#     d6d8645e. TAA draws all paving a little darker, there by 0.7 to 1.4: read a new box on the kept jobs
#     first. The walk fails if over 1 % of a box is greener or bluer than red, as plants and deep shade
#     are and this stone in the sun is not.
#   - sky, in the two lower corners of the opening view: 2 levels a channel. Set by the lead.
#   - mean colour of each 80 px tile of opening, at-222, canal and at-40: 5 levels. The run read 3.46,
#     3.28 and 3.90 in opening, canal and at-40; job 9bf75b45 reads 4.61 in opening's tile 1120:1040,
#     of the same fine edges as the next rule's, and 4.77 in at-40's 2240:240.
#   - a tile over that in canal, at-40 or a move's settled pictures passes when it is at most 3 levels
#     from live-truth. Added 24/12/2026, after job 1e7d24b9 read 5.90, 6.67, 6.59 and 5.62 there, all on
#     the new city's paving. The 5 levels were set on the old city's flat stone. The new stone has grain,
#     which SMAA at 1x loses and draws up to 3.2 % too light, while TAA reads its textures one level finer:
#     those tiles were 4.2 to 5.9 levels from the truth under SMAA and 0.8 to 1.6 under TAA. Laid on those
#     stills, 2 % darker fails in 32 tiles or more of each view, 3 % in 184, a ghost of a tenth in 139;
#     2 % warmer fails in only 3 to 9. The truth fails the walk when it is missing, was not drawn by SMAA
#     at 2x or shows another camera. Readings: aetherfall.worktrees/reports/taa-new-stone/READING.md
#     Both TAA and the picture at 2x could miss the same thing. So such a tile passes at most 8 levels from
#     SMAA, where those four read up to 6.67, and the truth as a whole is at most 1 level from SMAA, where
#     it read 0.10 to 0.27.
#   - one tile of the opening view, 1200:1040, is held to 8 levels, and its smooth pixels, those that
#     differ by at most 24 levels from every neighbour in both pictures, to 2. At least 10 % of the tile
#     must be smooth. Thin brass rings, bright windows and blossoms before the cliff fill it, which TAA
#     draws darker than SMAA: as a whole it read 5.18 in job 9bf75b45 and 3.90 in 8d8a787f, its smooth
#     28 % read 1.38 and 1.25.
#   - at-222 has a cap of 12.5 while TAA is not the default, then 5: the run read 8.17 there (plants;
#     7.9 at the side stairs and window bars). There TAA is nearer the truth than SMAA pixel by pixel,
#     so before TAA becomes the default this limit is measured again, against a truth picture.
#   - mean colour of each of those four stills as a whole: 2 levels. The run read 1.24 at most.
#   - every TAA still holds more fine detail than SMAA's blurred by 1 px. Set on walk f5193099,
#     in the golden light.
# The held opening view (970 m) under TAA:
#   - no two of its first four stills are pixel for pixel the same: TAA's jitter alone makes them differ.
#   - outside the four stair boxes at most 1.0 % of the pixels swing by more than 8 levels. Set AFTER
#     the run read 0.505 % over the 0.5 % the walk had then (0.494 % with today's four boxes).
#   - there at most 0.1 % swing by more than 20. Set AFTER the run read 0.027 %.
#   - in each 80 px tile, counted by its pixels outside the boxes: 8 % over 8 levels and 3 % over 20.
#     The run's worst read 3.69 and 0.95 %. A tile with under a quarter outside is left out.
# A move (the pan, the orbit):
#   - it changes the view: by 5 levels under SMAA, and by half of SMAA's or more under TAA. Against a
#     lost drag.
#   - the judged still is taken 0.5 s or more after the camera came to rest: of the four after the drag,
#     the first that shows the settled picture's camera when the one before does too, at most the third
#     (1 s after the drag). Else it fails as still moving, or smeared. Set after a hitch in the run held
#     the drag's last steps back.
#   - one camera: eight patches, in the corners and the middle of each edge, fit best where they are and
#     are at most 12 levels off, in full and at a quarter of the size, trying 2 px each way. Set on the
#     run's stills: 1.4 levels apart fits unmoved, a turn of 1 px at the side edges moves six of eight.
#   - smear: the judged still, and each after it up to the fourth, is no further from the settled one than
#     SMAA's two are apart plus TAA's two settled ones are, by 2.0 levels over the picture and 7.0 in the
#     worst tile. Set on the run's videos.
#   - SMAA's two are at most 0.3 levels apart, as they are taken off. The run read 0.00.
#   - TAA's settled picture shows SMAA's camera and is at most 5 levels from it. The run read 2.74 and
#     2.84, and a ghost of a tenth laid on it 7.06.
#   - TAA's two settled pictures: at most 0.5 % of the pixels over 8 levels and 0.1 % over 20. The run's
#     worst read 0.036 and 0.005 %.
#   - in each 80 px tile: both settled pictures are at most 5 levels of mean colour from SMAA's or 3 from
#     live-truth's (above), and TAA's two swing over 8 levels in at most 8 % of it, over 20 in 3 %. Set
#     22/12/2026, AFTER d5247f83 and d6d8645e read at most 2.98 levels, 0.59 and 0.31 %.
#   - no two of TAA's six stills of a move are pixel for pixel the same.
# live-moving: the two pictures of a pair are not pixel for pixel the same, and none of its five
# pictures is of one colour, black or another.
#
# KNOWN STAIRS FAULT, judged apart and printed every run: TAA draws the stairs worse than SMAA.
#   - flicker: in the held view short dark bars appear and vanish on the hall stairs and the side
#     flights west and east, and far less on the great stair. Each has its own box.
#   - too bright: at 222 m TAA swallows the thin dark risers of the main stair.
# It is tolerated under caps while TAA is not the default, and only then. The walk reads the default
# from the checkout's antialiasing.rs, the variant marked #[default].
#   - the caps, in % of a box's pixels. Which bars four stills catch is chance, so "untouched" is the
#     highest of all sets of four frames, 0.7 to 0.87 s apart, from the videos of d5247f83 and d6d8645e.
#     "Fault" is the least that a fault laid on their stills reads (reports/taa-todays-light/repair5).
#                     over 8 levels       over 20                    over 60
#                     untouched  cap      untouched  cap  fault      untouched  cap  fault
#       hall stairs        37.3   45           24.4   30   20.1            1.3    2   14.2
#       west flights       22.7   27            8.5   11   12.5            0.4    1    6.8
#       east flights       20.9   25            8.9   11   11.6            0.3    1    6.8
#       great stair         5.8    7            0.4    1    2.8            0.0    1    2.8
#     Fault: the pixels that swing by over 8 levels (over 60, the flights: by over 20) go black in one
#     still and white in the next. It adds no pixel over 8, so nothing laid tests those caps; the hall
#     stairs' cap over 20 lets it pass, and the one over 60 catches it.
#   - the hall stairs over 60 levels are judged by twelve stills, not four: which dark step edges four
#     catch is chance, and an untouched run went red (26616fdb, 2.188 %). Of all 495 sets of four out of
#     the twelve the median is held to the old cap of 2 % and the worst set to 4 %. No walk had twelve
#     stills yet: measured on four from each of walks 1e7d24b9, 53af6bc1 and 26616fdb together, median
#     1.45 %, worst set 2.27 %. On the same stills as many dark bars again read 2.9 %, every swing doubled
#     13.9 %, the laid fault 37 %. The worst set is there for a flash in one still, which the median
#     misses (reports/taa-hall-stairs).
#   - with TAA as the default 0.5 % over 8 levels and 0.1 % over 20; over 60 the caps stay.
#   - the main stair's stone: 4.5 levels, 0.8 over the run. With TAA as the default 1 level.
# The boxes and the 1.0 % are measured again before TAA may become the default.
#
# Printed and not judged: how far apart the held view's stills are, and the mean colour of two boxes of
# the sky and one of the city.
#
# WHAT IT MISSES. Passing does not prove a calm or a right picture.
#   - A smear in the first still after a drag, and with it one of up to about 13 % in the second; one
#     that fades within 0.5 s of rest.
#   - Smear: a ghost of a tenth up to 4 px off, of a quarter at 1 px; a trail much smaller than a tile;
#     noise under 8 levels between TAA's settled pictures, and a difference in one tile between SMAA's
#     two, both taken off; a turn of half a pixel.
#   - A ghost that never fades and stays, in every tile, within 5 levels of SMAA's picture, or within 3 of
#     the truth and 8 of SMAA's.
#   - Something missing both under TAA and at Render scale 2 that changes no tile by over 8 levels, nor the
#     view by over 1.
#   - A flicker in a patch under 8 % of a tile (3 % over 20 levels), or four times that where four tiles
#     meet; one inside the stair caps; one that four stills do not catch.
#   - On the hall stairs, a flash over 60 levels of up to 4 % in one still of the twelve; a picture that
#     freezes after the first four stills, which lowers their median.
#   - In the opening view's tile 1200:1040, a fault of its fine edges, 72 % of it, under 8 levels.
#   - A shift of colour within the limits; a patch smaller than a tile counts only by its share.
#   - A stale picture that differs from the last by a single pixel.
#   - live-clouds and the Rock City TAA stills are only checked for being there. Trails, crawl and the
#     orbit itself are for people, in the videos.
#   - In live-moving, a picture partly black, or of a wrong colour or view.
#
# To judge kept pictures again, each of the first four a run's folder and file name prefix
# (walks before 25/12/2026 lack the opening's stills 5 to 12):
#   bash -c '. tools/walk_taa.sh; judge_live_pictures SMAA TAA TRUTH MOVING Smaa'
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
# The cloud sea from the 2,400 m limit, tilted to 28 degrees.
sky='scroll:-30 sleep:0.5 at:1280:720 drag:3:0:-65:0.5:0.2 sleep:4
shot:cloud-sea-1 sleep:3 shot:cloud-sea-2'
# Last, the fast case: a short key pan, pictured while the key is held.
key_pan='sleep:2 down:Left sleep:1 shot:pan-moving up:Left sleep:1'
pan="scroll:8 $key_pan"
steps="$start $owner $steam $water $garden $sky $pan"
# Each pair of stills, with the part of the picture its subject fills: the cloud sea
# lies at the sides, around the city; the other subjects were dragged to the middle.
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
# More of them for the hall stairs alone, whose flashing four stills judge by chance.
for still in {5..12}; do held_stills+=" sleep:0.7 shot:opening-$still"; done
# A slow pan and a slow orbit of 30 degrees, each followed by four stills 0.5 s apart, among which
# the judge finds the camera at rest, then by the settled picture and one more, so that a move's
# smear is told from TAA's shimmer.
live_pan='at:1280:720 drag:2:-200:0:3:0.2'
live_orbit='at:1280:720 drag:3:65:0:3:0.2'
live_to_40='scroll:5 sleep:3'
live_moves="$live_pan
shot:pan-after-1 sleep:0.5 shot:pan-after-2 sleep:0.5 shot:pan-after-3 sleep:0.5 shot:pan-after-4
sleep:3 shot:pan-settled sleep:0.7 shot:pan-still
$live_orbit
shot:orbit-after-1 sleep:0.5 shot:orbit-after-2 sleep:0.5 shot:orbit-after-3 sleep:0.5 shot:orbit-after-4
sleep:3 shot:orbit-settled sleep:0.7 shot:orbit-still"
declare -A live_steps=(
    [held]="$held_stills $live_to_222 shot:at-222 $live_to_canal shot:canal $live_moves
        $live_to_40 shot:at-40"
    [truth]="$live_to_222 $live_to_canal shot:canal $live_pan sleep:5 shot:pan-settled
        $live_orbit sleep:5 shot:orbit-settled $live_to_40 shot:at-40"
    [moving]="$live_to_222 $live_to_canal shot:water-near-1 sleep:2 shot:water-near-2 $garden scroll:1 $key_pan
        $live_orbit sleep:1"
    [clouds]="shot:opening $live_to_222 shot:at-222"
)
# Each as NAME CHOICE DRAWN CLOUDS SCENE SCALE PICTURE: the run's antialiasing, the line its log names
# it by, its Clouds row, the steps it plays, and over 1x its Render scale with the scaled picture's
# size. Only the held runs and the truth take --reduce-motion.
live_runs=('live-smaa smaa Smaa off held' 'live-taa taa Taa off held'
    'live-truth smaa Smaa off truth 2 5120x2880'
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

# The antialiasing that a game built from this checkout draws with when none is stored: the
# variant its source marks as the default.
default_antialiasing() {
    local source="$tree/crates/aetherfall/src/graphics/antialiasing.rs" variant
    [ -f "$source" ] || fail "no antialiasing source at $source"
    variant=$(awk '/enum Antialiasing \{/ { inside = 1 }
        inside && /\}/ { exit }
        inside && marked { gsub(/[[:space:],]/, ""); print; exit }
        inside && /#\[default\]/ { marked = 1 }' "$source")
    case $variant in
        Smaa | Taa) printf '%s' "$variant" ;;
        *) fail "no default antialiasing in $source" ;;
    esac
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
    walk_settings 'display.mode = windowed' "display.size = $size" 'display.vsync = off' \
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

# play_live_run NAME CHOICE DRAWN CLOUDS SCENE [SCALE PICTURE]
play_live_run() {
    local name=$1 choice=$2 drawn=$3 clouds=$4 scene=$5 scale=${6:-1} picture=${7:-} video=(-V)
    prepare_run "$name" "$choice" "$scale" "$clouds"
    run_flags=("${walk_still_flags[@]}")
    case $scene in held | truth) run_flags+=(--reduce-motion) ;; esac
    [ "$scene" != truth ] || video=()
    play_run "$drawn" "$(taa_scale_line "$scale" "$picture")" \
        "$(drawn_steps "$drawn") $live_clear ${live_steps[$scene]}" "${video[@]}"
    grep -Fq 'Home golden light: Off' "$out/game.log" || fail "live Home was not in today's light in $out"
    [ "$scene" = truth ] || check_video
}

# judge_live_pictures SMAA TAA TRUTH MOVING DEFAULT: the first four each the folder and file name prefix
# of a run's pictures, DEFAULT as default_antialiasing names it.
judge_live_pictures() {
    python3 -B - "$@" <<'PY' || fail 'live Home under TAA did not pass its pictures'
import itertools
import statistics
import sys

from PIL import Image, ImageChops, ImageFilter, ImageStat

# An even surface of one still each, as left, top, right and bottom of a 2560x1440 picture. The
# sky is judged by APART's boxes.
EVEN_BOXES = {
    "stone": ("at-222", [(600, 1320, 800, 1440), (1490, 1330, 1690, 1430)]),
    "water": ("canal", [(1700, 1000, 1900, 1200)]),
}
STILLS = ("opening", "at-222", "canal", "at-40")
HELD_STILLS = ("opening", "opening-2", "opening-3", "opening-4")
HALL_STAIRS_STILLS = (*HELD_STILLS, *(f"opening-{number}" for number in range(5, 13)))
MOVING_PAIRS = ("water-near", "garden-wind")
MOVING_STILLS = (*(f"{scene}-{number}" for scene in MOVING_PAIRS for number in (1, 2)), "pan-moving")
# A move's two pictures once settled.
SETTLED_MOMENTS = ("settled", "still")
# Of the bare stone, the share that may be greener or bluer than red.
PLANTS_SHARE_MAX = 0.01
COLOUR_LEVELS_MAX = 1.0
SKY_LEVELS_MAX = 2.0
SOFT_BLUR_PX = 1.0
# Across and down: tiles of 80 px in a 2560x1440 picture.
TILES = (32, 18)
WHOLE_SMEAR_LEVELS_MAX = 2.0
TILE_SMEAR_LEVELS_MAX = 7.0
# The stills after a move's drag, and the last of them whose picture may be judged: 1 s after the
# drag. A later one has had time to lose a strong smear.
AFTER_STILLS = 4
LATEST_JUDGED_STILL = 3
# Over the picture: a move's settled picture under TAA from SMAA's, and SMAA's own picture at rest
# from its settled one.
SETTLED_APART_LEVELS_MAX = 5.0
SMAA_OWN_LEVELS_MAX = 0.3
# The patches that tell whether two stills show one camera: each this share of the width and height,
# this far inside the picture, which is more than a patch is tried off its place.
PATCHES_ACROSS, PATCHES_DOWN = 10, 9
PATCH_INSET_PX = 8
REACH_PX = 2
# Two stills are compared as they are, where 1 px shows, and reduced, where the same reach spans this
# many times as far.
SCALES = (1, 4)
# A patch moved when it fits elsewhere with less than this share of the difference it has in place, or
# differs in place by more levels than TAA's settling does.
FITS_ELSEWHERE_SHARE = 0.8
FAR_LEVELS = 12.0
VIEW_MOVED_LEVELS_MIN = 5.0
TAA_MOVED_SHARE_MIN = 0.5
SWING_LEVELS = 8
GLARING_SWING_LEVELS = 20
FLASHING_SWING_LEVELS = 60
# Of one stair box, once TAA is the default.
STAIR_SWINGING_SHARE_MAX = 0.005
# Of the held opening view outside the stair boxes (the walk's header): the shares of its pixels that
# may swing by more than SWING_LEVELS and by more than GLARING_SWING_LEVELS.
HELD_VIEW_SWINGING_SHARE_MAX = 0.01
HELD_VIEW_GLARING_SHARE_MAX = 0.001
# Of each tile of the held view, by its pixels outside the stair boxes, and of each tile between a
# move's two settled pictures.
TILE_SWINGING_SHARE_MAX = 0.08
TILE_GLARING_SHARE_MAX = 0.03
# A tile with less of it outside the boxes than this share is left out: too few pixels for a share.
TILE_OUTSIDE_SHARE_MIN = 0.25
# Between a move's two settled pictures under TAA.
SETTLED_SWINGING_SHARE_MAX = 0.005
SETTLED_GLARING_SHARE_MAX = 0.001
# Mean colour, SMAA against TAA: of each tile, and of each still as a whole.
TILE_COLOUR_LEVELS_MAX = 5.0
# A tile further than that from SMAA passes at most so far from the truth, in the stills that have one.
TRUE_TILE_LEVELS_MAX = 3.0
# Nor may that tile be further than so from SMAA, or the whole truth further than so: what both TAA and the
# truth lack would pass.
TRUE_TILE_FROM_SMAA_MAX = 8.0
TRUTH_VIEW_LEVELS_MAX = 1.0
TRUTH_OF = {
    "canal": "canal",
    "at-40": "at-40",
    **{f"{move}-{moment}": f"{move}-settled" for move in ("pan", "orbit") for moment in SETTLED_MOMENTS},
}
# The tile of fine bright edges (the walk's header): its smooth pixels differ from every neighbour by at
# most so many levels.
FINE_EDGED_TILE = ("opening", (1200, 1040, 1280, 1120))
SMOOTH_LEVELS = 24
SMOOTH_SHARE_MIN = 0.1
SMOOTH_COLOUR_LEVELS_MAX = 2.0
FINE_EDGED_LEVELS_MAX = 8.0
FAR_VIEW = "at-222"
FAR_VIEW_TILE_COLOUR_CAP = 12.5
VIEW_COLOUR_LEVELS_MAX = 2.0
# The known stairs fault (the walk's header): each flight of the held opening view and the great stair
# with the shares of its pixels that may swing by more than SWING_LEVELS, GLARING_SWING_LEVELS and
# FLASHING_SWING_LEVELS, and the stone of the main stair with the levels it may be off.
STAIR_BOXES = {
    "hall stairs": ((1240, 400, 1330, 465), 0.45, 0.30, 0.02),
    "west side flights": ((1195, 600, 1230, 745), 0.27, 0.11, 0.01),
    "east side flights": ((1340, 600, 1375, 745), 0.25, 0.11, 0.01),
    "great stair": ((1258, 540, 1312, 845), 0.07, 0.01, 0.01),
}
HALL_STAIRS = "hall stairs"
# Of the hall stairs over FLASHING_SWING_LEVELS, in the one set of stills with the most.
HALL_STAIRS_WORST_SET_SHARE_MAX = 0.04
# Of one stair box over GLARING_SWING_LEVELS, once TAA is the default.
STAIR_GLARING_SHARE_MAX = 0.001
STAIR_STONE = ("at-222", (1225, 1000, 1375, 1150))
STAIR_STONE_LEVELS_MAX = 4.5
# Of the opening view, as left, top, right and bottom of a 2560x1440 picture: the sky in the two
# lower corners and the middle of the city.
APART = {
    "sky": ((40, 1090, 340, 1230), (2260, 1100, 2540, 1400)),
    "city": ((700, 150, 1900, 850),),
}
UNPROVEN = "unproven: no walk has run with these rules"

smaa, taa, truth, moving, default = sys.argv[1:]
stairs_tolerated = default != "Taa"
failures = []


def picture(run, shot):
    return Image.open(f"{run}-{shot}.png").convert("RGB")


def blurred(image):
    return image.filter(ImageFilter.GaussianBlur(SOFT_BLUR_PX))


def difference(first, second):
    """The mean difference over pixels and channels."""
    return sum(ImageStat.Stat(ImageChops.difference(first, second)).mean) / 3


def tile_boxes():
    """The box of each tile of a 2560x1440 picture, row by row."""
    across, down = TILES
    width, height = 2560 // across, 1440 // down
    return [(x * width, y * height, (x + 1) * width, (y + 1) * height) for y in range(down) for x in range(across)]


def place(box):
    """Where a box begins, as the walk prints it."""
    return f"{box[0]}:{box[1]}"


def tile_means(image):
    """The mean of each channel in each tile, row by row."""
    small = [channel.convert("F").resize(TILES, Image.Resampling.BOX) for channel in image.split()]
    across, down = TILES
    return [[channel.getpixel((x, y)) for channel in small] for y in range(down) for x in range(across)]


def tile_differences(first, second):
    """The mean difference over channels in each tile, row by row."""
    return [sum(channels) / 3 for channels in tile_means(ImageChops.difference(first, second))]


def detail(image):
    """The mean difference of neighbouring pixels, across and down."""
    width, height = image.size
    across = difference(image.crop((0, 0, width - 1, height)), image.crop((1, 0, width, height)))
    down = difference(image.crop((0, 0, width, height - 1)), image.crop((0, 1, width, height)))
    return (across + down) / 2


def scaled(box, image):
    """Where a box of a 2560x1440 picture lies in a picture of any size."""
    across, down = image.width / 2560, image.height / 1440
    left, top, right, bottom = box
    return (round(left * across), round(top * down), round(right * across), round(bottom * down))


def cut(image, box):
    """The part of a picture of any size that the box marks on a 2560x1440 one."""
    return image.crop(scaled(box, image))


def even_mean(run, shot, box):
    return ImageStat.Stat(cut(picture(run, shot), box)).mean


def mean_colour(run, shot, boxes):
    """The mean of each channel over the boxes of one still, each pixel counting once."""
    means = [even_mean(run, shot, box) for box in boxes]
    areas = [(right - left) * (bottom - top) for left, top, right, bottom in boxes]
    return [sum(mean[channel] * area for mean, area in zip(means, areas)) / sum(areas) for channel in range(3)]


def colour_apart(shot, boxes):
    """The channel furthest apart between SMAA's mean colour of the boxes and TAA's."""
    return max(abs(a - b) for a, b in zip(mean_colour(smaa, shot, boxes), mean_colour(taa, shot, boxes)))


def judge_colour(surface, shot, boxes, levels_max):
    apart = colour_apart(shot, boxes)
    print(f"walk-taa: {surface} differs by {apart:.2f} levels between SMAA and TAA "
          f"(limit {levels_max:.2f}, {UNPROVEN})")
    if apart > levels_max:
        failures.append(f"{surface} differs by {apart:.2f} levels")


def planted_share(image):
    """The share of an image that is greener or bluer than red."""
    red, green, blue = image.split()
    above_red = ImageChops.subtract(ImageChops.lighter(green, blue), red)
    return share(above_red.point(lambda level: 255 if level else 0))


def judge_bare_stone():
    """Plants in a box would be judged as stone."""
    shot, boxes = EVEN_BOXES["stone"]
    for box in boxes:
        planted = max(planted_share(cut(picture(run, shot), box)) for run in (smaa, taa))
        if planted > PLANTS_SHARE_MAX:
            failures.append(f"plants or deep shade on the bare stone of {shot}: {planted:.1%} of the box at "
                            f"{place(box)} is greener or bluer than red, over {PLANTS_SHARE_MAX:.0%}: choose "
                            "another box")


def judge_colours():
    judge_bare_stone()
    judge_colour("sky", "opening", APART["sky"], SKY_LEVELS_MAX)
    for surface, (shot, boxes) in EVEN_BOXES.items():
        judge_colour(surface, shot, boxes, COLOUR_LEVELS_MAX)


def tile_colour_limit(shot):
    return FAR_VIEW_TILE_COLOUR_CAP if shot == FAR_VIEW and stairs_tolerated else TILE_COLOUR_LEVELS_MAX


def smooth_pixels(image):
    """White where a pixel is within SMOOTH_LEVELS of each of its neighbours in every channel."""
    spread = ImageChops.difference(image.filter(ImageFilter.MaxFilter(3)), image.filter(ImageFilter.MinFilter(3)))
    red, green, blue = spread.split()
    return ImageChops.lighter(ImageChops.lighter(red, green), blue).point(
        lambda level: 255 if level <= SMOOTH_LEVELS else 0)


def judge_fine_edged_tile():
    """TAA draws thin bright edges darker, so this tile's mean tells of them, not of its colour: the
    smooth pixels tell of that."""
    shot, box = FINE_EDGED_TILE
    whole = colour_apart(shot, [box])
    if whole > FINE_EDGED_LEVELS_MAX:
        failures.append(f"{shot}: the fine-edged tile at {place(box)} differs by {whole:.2f} levels, over "
                        f"{FINE_EDGED_LEVELS_MAX:.2f}")
    stills = [picture(run, shot) for run in (smaa, taa)]
    smooth = ImageChops.darker(*(cut(smooth_pixels(still), box) for still in stills))
    found = share(smooth)
    if found < SMOOTH_SHARE_MIN:
        failures.append(f"{shot}: only {found:.1%} of the tile at {place(box)} is smooth, under "
                        f"{SMOOTH_SHARE_MIN:.0%}: too little to judge its colour")
        return
    under_smaa, under_taa = (ImageStat.Stat(cut(still, box), smooth).mean for still in stills)
    apart = max(abs(a - b) for a, b in zip(under_smaa, under_taa))
    print(f"walk-taa: {shot}: the smooth {found:.1%} of the fine-edged tile at {place(box)} differ by {apart:.2f} "
          f"levels between SMAA and TAA (limit {SMOOTH_COLOUR_LEVELS_MAX:.2f}) and all of it by {whole:.2f} "
          f"(limit {FINE_EDGED_LEVELS_MAX:.2f}; {UNPROVEN})")
    if apart > SMOOTH_COLOUR_LEVELS_MAX:
        failures.append(f"{shot}: the smooth pixels of the tile at {place(box)} differ by {apart:.2f} levels, over "
                        f"{SMOOTH_COLOUR_LEVELS_MAX:.2f}")


def tile_colours_apart(first, second):
    """How far apart the mean colour of each tile of two pictures is, by the tile's box."""
    return {box: max(abs(a - b) for a, b in zip(*pair))
            for box, *pair in zip(tile_boxes(), tile_means(first), tile_means(second))}


def near_the_truth(shot, from_smaa):
    """Those of the tiles whose colour under TAA is right though SMAA's differs."""
    in_doubt = [box for box, levels in from_smaa.items() if TILE_COLOUR_LEVELS_MAX < levels <= TRUE_TILE_FROM_SMAA_MAX]
    if not in_doubt or shot not in TRUTH_OF:
        return []
    from_truth = tile_colours_apart(picture(truth, TRUTH_OF[shot]), picture(taa, shot))
    return [box for box in in_doubt if from_truth[box] <= TRUE_TILE_LEVELS_MAX]


def worst_tile_colour(shot):
    """How far apart the mean colour of the worst tile of a still is between SMAA and TAA, where that
    tile begins, and a note on the tiles left out as near the truth. The fine-edged tile has a rule of
    its own."""
    apart = tile_colours_apart(*(picture(run, shot) for run in (smaa, taa)))
    apart.pop(FINE_EDGED_TILE[1] if shot == FINE_EDGED_TILE[0] else None, None)
    right = near_the_truth(shot, apart)
    note = ""
    if right:
        furthest = max(apart[box] for box in right)
        note = (f"; {len(right)} more tile{'s' if len(right) > 1 else ''} up to {furthest:.2f} from SMAA and at "
                f"most {TRUE_TILE_LEVELS_MAX:.2f} from the truth")
    judged = {box: levels for box, levels in apart.items() if box not in right}
    worst = max(judged, key=judged.get)
    return judged[worst], place(worst), note


def limit_reason(shot, levels):
    if shot not in TRUTH_OF:
        return ""
    if levels > TRUE_TILE_FROM_SMAA_MAX:
        return f" and over {TRUE_TILE_FROM_SMAA_MAX:.2f}, where the truth no longer counts"
    return f" and over {TRUE_TILE_LEVELS_MAX:.2f} from the truth"


def judge_the_truth():
    """Beside a truth of another view, or of another scene, a tile could pass by chance."""
    for shot in dict.fromkeys(TRUTH_OF.values()):
        under_smaa, true_picture = picture(smaa, shot), picture(truth, shot)
        if not same_camera(under_smaa, true_picture):
            failures.append(f"the truth of {shot} shows another camera than SMAA's")
        means = (ImageStat.Stat(under_smaa).mean, ImageStat.Stat(true_picture).mean)
        apart = max(abs(a - b) for a, b in zip(*means))
        if apart > TRUTH_VIEW_LEVELS_MAX:
            failures.append(f"the truth of {shot} differs by {apart:.2f} levels from SMAA's over the view, over "
                            f"{TRUTH_VIEW_LEVELS_MAX:.2f}")


def judge_view_colour(shot):
    """Each tile's mean colour and the whole still's, SMAA against TAA."""
    worst, at, note = worst_tile_colour(shot)
    whole = colour_apart(shot, [(0, 0, 2560, 1440)])
    limit = tile_colour_limit(shot)
    print(f"walk-taa: {shot}: mean colour differs by {whole:.2f} levels over the view (limit "
          f"{VIEW_COLOUR_LEVELS_MAX:.2f}) and by {worst:.2f} in the worst tile, at {at} (limit {limit:.2f}), "
          f"between SMAA and TAA{note}; {UNPROVEN}")
    if whole > VIEW_COLOUR_LEVELS_MAX:
        failures.append(f"{shot}: mean colour differs by {whole:.2f} levels over the view, over "
                        f"{VIEW_COLOUR_LEVELS_MAX:.2f}")
    if worst > limit:
        failures.append(f"{shot}: mean colour differs by {worst:.2f} levels in the tile at {at}, over {limit:.2f}"
                        f"{limit_reason(shot, worst)}")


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


def judge_no_repeats(shots):
    """TAA's jitter makes every picture differ: two that do not are one stale or frozen picture."""
    for first, second in itertools.combinations(shots, 2):
        if ImageChops.difference(picture(taa, first), picture(taa, second)).getbbox() is None:
            failures.append(f"TAA's {first} and {second} are pixel for pixel the same: a stale picture, or a "
                            "freeze of over half a second between them")


def report_held_view():
    (over_taa, tile_taa), (over_smaa, tile_smaa) = furthest_apart(taa), furthest_apart(smaa)
    print(f"walk-taa: {len(HELD_STILLS)} stills of the held opening view, the two furthest apart: over the "
          f"picture TAA {over_taa:.2f}, SMAA {over_smaa:.2f} levels; in the worst tile TAA {tile_taa:.2f}, "
          f"SMAA {tile_smaa:.2f} levels (no limit yet: nothing fails on these)")


def held_stills(run):
    return [picture(run, shot) for shot in HELD_STILLS]


def swinging_pixels(stills, levels):
    """White where a pixel's brightness spans over `levels` across the stills."""
    lightest, *others = (still.convert("L") for still in stills)
    darkest = lightest
    for still in others:
        lightest, darkest = ImageChops.lighter(lightest, still), ImageChops.darker(darkest, still)
    spans = ImageChops.subtract(lightest, darkest)
    return spans.point(lambda span: 255 if span > levels else 0)


def white_and_all(mask):
    return mask.histogram()[255], mask.width * mask.height


def share(mask):
    white, pixels = white_and_all(mask)
    return white / pixels


def share_outside(mask, boxes):
    """The white share of the pixels in none of the boxes, which do not overlap."""
    white, pixels = white_and_all(mask)
    for box in boxes:
        white_inside, inside = white_and_all(cut(mask, box))
        white, pixels = white - white_inside, pixels - inside
    return white / pixels


def stair_boxes():
    return [box for box, *_ in STAIR_BOXES.values()]


def judge_held_view_swing(levels, share_max):
    under_taa, under_smaa = (share_outside(swinging_pixels(held_stills(run), levels), stair_boxes())
                             for run in (taa, smaa))
    print(f"walk-taa: the held opening view outside the stair boxes: {under_taa:.3%} of the pixels "
          f"swing by more than {levels} levels under TAA across its stills (limit {share_max:.3%}) and "
          f"{under_smaa:.3%} under SMAA; four stills give few chances to swing, so passing does not "
          "prove a calm picture")
    if under_taa > share_max:
        failures.append(f"the held view flickers under TAA outside the stair boxes: {under_taa:.3%} of "
                        f"the pixels swing by more than {levels} levels, over {share_max:.3%}")


def outside_the_boxes(image, boxes):
    """White outside the boxes."""
    mask = Image.new("L", image.size, 255)
    for box in boxes:
        mask.paste(0, scaled(box, image))
    return mask


def tile_shares(mask, outside):
    """The white share of each tile's pixels outside the boxes, with the tile's box. A tile with too
    little outside is left out."""
    white = ImageChops.darker(mask, outside)
    for box in tile_boxes():
        counted, pixels = white_and_all(cut(outside, box))
        if counted >= TILE_OUTSIDE_SHARE_MIN * pixels:
            yield white_and_all(cut(white, box))[0] / counted, box


def worst_tile(mask, boxes):
    """The largest white share of any tile's pixels outside the boxes, with the tile's box."""
    return max(tile_shares(mask, outside_the_boxes(mask, boxes)), key=lambda tile: tile[0])


def judge_held_view_tiles(levels, share_max):
    worst, box = worst_tile(swinging_pixels(held_stills(taa), levels), stair_boxes())
    print(f"walk-taa: the held opening view's worst tile outside the stair boxes, at {place(box)}: {worst:.3%} "
          f"of its pixels swing by more than {levels} levels under TAA across its stills (limit "
          f"{share_max:.3%}; {UNPROVEN})")
    if worst > share_max:
        failures.append(f"the held view flickers under TAA in a tile, at {place(box)}: {worst:.3%} of its "
                        f"pixels swing by more than {levels} levels, over {share_max:.3%}")


def judge_stairs(found, value, cap, ordinary, written):
    """One number of the known stairs fault: held to its cap while the fault is tolerated, else to
    the walk's ordinary limit."""
    limit = cap if stairs_tolerated else ordinary
    rule = (f"cap {written.format(cap)}, tolerated while TAA is not the default" if stairs_tolerated
            else f"limit {written.format(ordinary)}: TAA is the default, so the fault is not tolerated")
    print(f"walk-taa: KNOWN STAIRS FAULT, {found} ({rule}; {UNPROVEN})")
    if value > limit:
        failures.append(f"known stairs fault: {found}, over {written.format(limit)}")


def flashing_shares_of_the_hall_stairs(run):
    """The flashing share of the hall stairs in each set of as many stills as the held view has."""
    box = STAIR_BOXES[HALL_STAIRS][0]
    stills = [cut(picture(run, shot), box) for shot in HALL_STAIRS_STILLS]
    return [share(swinging_pixels(chosen, FLASHING_SWING_LEVELS))
            for chosen in itertools.combinations(stills, len(HELD_STILLS))]


def judge_flashing_hall_stairs(median_max):
    under_taa, under_smaa = (flashing_shares_of_the_hall_stairs(run) for run in (taa, smaa))
    for measure, summary, share_max in (("the median", statistics.median, median_max),
                                        ("the worst", max, HALL_STAIRS_WORST_SET_SHARE_MAX)):
        flashing = summary(under_taa)
        judge_stairs(f"{HALL_STAIRS}: {flashing:.3%} of its pixels swing by more than {FLASHING_SWING_LEVELS} "
                     f"levels under TAA in {measure} of the {len(under_taa)} sets of {len(HELD_STILLS)} out of "
                     f"{len(HALL_STAIRS_STILLS)} stills, {summary(under_smaa):.3%} under SMAA",
                     flashing, share_max, share_max, "{:.3%}")


def judge_stair_swing(levels, caps, limits):
    """The cap of each box and its limit once TAA is the default, by the names of STAIR_BOXES."""
    under_taa, under_smaa = (swinging_pixels(held_stills(run), levels) for run in (taa, smaa))
    for name, cap in caps.items():
        box, ordinary = STAIR_BOXES[name][0], limits[name]
        flickering = share(cut(under_taa, box))
        judge_stairs(f"{name}: {flickering:.3%} of its pixels swing by more than {levels} levels "
                     f"under TAA across the held stills, {share(cut(under_smaa, box)):.3%} under SMAA",
                     flickering, cap, ordinary, "{:.3%}")


def judge_known_stairs_fault():
    caps, glaring_caps, flashing_caps = (
        {name: limits[place] for name, (_, *limits) in STAIR_BOXES.items()} for place in range(3))
    judge_stair_swing(SWING_LEVELS, caps, dict.fromkeys(caps, STAIR_SWINGING_SHARE_MAX))
    judge_stair_swing(GLARING_SWING_LEVELS, glaring_caps, dict.fromkeys(glaring_caps, STAIR_GLARING_SHARE_MAX))
    hall_stairs_cap = flashing_caps.pop(HALL_STAIRS)
    judge_flashing_hall_stairs(hall_stairs_cap)
    judge_stair_swing(FLASHING_SWING_LEVELS, flashing_caps, flashing_caps)
    shot, box = STAIR_STONE
    apart = colour_apart(shot, [box])
    judge_stairs(f"main stair stone: differs by {apart:.2f} levels between SMAA and TAA",
                 apart, STAIR_STONE_LEVELS_MAX, COLOUR_LEVELS_MAX, "{:.2f} levels")


def report_sky_and_city():
    for part, boxes in APART.items():
        under_taa, under_smaa = ("/".join(f"{level:.1f}" for level in mean_colour(run, "opening", boxes))
                                 for run in (taa, smaa))
        print(f"walk-taa: opening {part}: mean colour, red/green/blue, under TAA {under_taa}, under SMAA "
              f"{under_smaa} (the sky's difference is judged above, the city's by tile; the boxes are placed "
              f"by one kept picture; {UNPROVEN})")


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


def edge_patches(width, height):
    """The boxes in the corners and in the middle of each edge, where a turn moves a picture most."""
    across, down = width // PATCHES_ACROSS, height // PATCHES_DOWN
    lefts = (PATCH_INSET_PX, (width - across) // 2, width - across - PATCH_INSET_PX)
    tops = (PATCH_INSET_PX, (height - down) // 2, height - down - PATCH_INSET_PX)
    return [(left, top, left + across, top + down) for top in tops for left in lefts
            if (left, top) != (lefts[1], tops[1])]


def patch_moved(first, second, box):
    """Whether the first still's patch lies elsewhere in the second, or is not there at all."""
    patch = first.crop(box)
    left, top, right, bottom = box

    def apart(x, y):
        return difference(patch, second.crop((left + x, top + y, right + x, bottom + y)))

    in_place = apart(0, 0)
    reach = range(-REACH_PX, REACH_PX + 1)
    return (in_place > FAR_LEVELS
            or min(apart(x, y) for x in reach for y in reach) < FITS_ELSEWHERE_SHARE * in_place)


def same_camera(first, second):
    boxes = edge_patches(*first.size)
    for scale in SCALES:
        reduced = first.reduce(scale), second.reduce(scale)
        if any(patch_moved(*reduced, tuple(edge // scale for edge in box)) for box in boxes):
            return False
    return True


class NotAtRest(Exception):
    """A move's stills show no moment from which its camera can be judged."""


def rested_still(run, antialiasing, move):
    """The number and picture of the move's still taken 0.5 s or more after the camera came to rest:
    the first that shows the settled camera when the still before it does too."""
    settled = picture(run, f"{move}-settled")
    if not same_camera(settled, picture(run, f"{move}-still")):
        raise NotAtRest(f"the camera still moved under {antialiasing} when the {move}'s settled pictures were taken")
    was_at_rest = False
    for number in range(1, LATEST_JUDGED_STILL + 1):
        still = picture(run, f"{move}-after-{number}")
        at_rest = same_camera(still, settled)
        if was_at_rest and at_rest:
            return number, still
        was_at_rest = at_rest
    raise NotAtRest(f"the camera never came to rest after the {move} under {antialiasing}: still moving, or "
                    f"smeared, no two of its first {LATEST_JUDGED_STILL} stills in a row show the settled camera")


def judge_smaa_own(move, apart):
    """SMAA's difference is taken off TAA's, so a large one would make room for a smear."""
    if apart > SMAA_OWN_LEVELS_MAX:
        failures.append(f"SMAA's own pictures after the {move} differ by {apart:.2f} levels, over "
                        f"{SMAA_OWN_LEVELS_MAX:.2f}")


def judge_settled_against_smaa(move):
    """A fault that stays after a move cancels out between TAA's own pictures."""
    under_smaa, under_taa = (picture(run, f"{move}-settled") for run in (smaa, taa))
    apart = difference(under_smaa, under_taa)
    print(f"walk-taa: {move}: the settled picture under TAA differs by {apart:.2f} levels from SMAA's (limit "
          f"{SETTLED_APART_LEVELS_MAX:.2f}, and it must show SMAA's camera; {UNPROVEN})")
    if apart > SETTLED_APART_LEVELS_MAX:
        failures.append(f"the {move}'s settled picture under TAA is {apart:.2f} levels from SMAA's, over "
                        f"{SETTLED_APART_LEVELS_MAX:.2f}")
    if not same_camera(under_smaa, under_taa):
        failures.append(f"the {move}'s settled picture under TAA shows another camera than SMAA's")


def judge_settled_tile_colour(shot):
    """A hole that stays is small in a mean over the whole picture, and not in its tile's."""
    worst, at, note = worst_tile_colour(shot)
    print(f"walk-taa: {shot}: mean colour differs by {worst:.2f} levels in the worst tile, at {at} (limit "
          f"{TILE_COLOUR_LEVELS_MAX:.2f}), between SMAA and TAA{note}; {UNPROVEN}")
    if worst > TILE_COLOUR_LEVELS_MAX:
        failures.append(f"{shot}: mean colour differs by {worst:.2f} levels in the tile at {at}, over "
                        f"{TILE_COLOUR_LEVELS_MAX:.2f}{limit_reason(shot, worst)}")


def settled_pair(move):
    """TAA's two settled pictures of a move."""
    return [picture(taa, f"{move}-{moment}") for moment in SETTLED_MOMENTS]


def judge_settled_pair_tiles(move, levels, share_max):
    """A patch that flashes is small in a share of the whole picture, and not in its tile's."""
    # No box is left out: after a move the stairs are no longer where the held view has them.
    worst, box = worst_tile(swinging_pixels(settled_pair(move), levels), [])
    print(f"walk-taa: {move}: in the worst tile, at {place(box)}, {worst:.3%} of the pixels swing by more than "
          f"{levels} levels between TAA's two settled pictures (limit {share_max:.3%}; {UNPROVEN})")
    if worst > share_max:
        failures.append(f"the {move}'s two settled pictures under TAA differ in a tile, at {place(box)}: "
                        f"{worst:.3%} of its pixels by more than {levels} levels, over {share_max:.3%}")


def judge_settled_pair(move, levels, share_max):
    found = share(swinging_pixels(settled_pair(move), levels))
    print(f"walk-taa: {move}: {found:.3%} of the pixels swing by more than {levels} levels between TAA's two "
          f"settled pictures (limit {share_max:.3%}; {UNPROVEN})")
    if found > share_max:
        failures.append(f"the {move}'s two settled pictures under TAA differ: {found:.3%} of the pixels by more "
                        f"than {levels} levels, over {share_max:.3%}")


def judge_still_smear(move, number, smaa_pair, judged_on):
    """What is left of the change in one of TAA's stills after a move once SMAA's and TAA's own
    shimmer are taken off."""
    after = picture(taa, f"{move}-after-{number}")
    settled, still = settled_pair(move)
    moved, smaa_moved, shimmer = (difference(after, settled), difference(*smaa_pair),
                                  difference(settled, still))
    whole = moved - smaa_moved - shimmer
    tiles = [a - b - c for a, b, c in zip(tile_differences(after, settled), tile_differences(*smaa_pair),
                                          tile_differences(settled, still))]
    worst = max(tiles)
    at = place(tile_boxes()[tiles.index(worst)])
    print(f"walk-taa: {move}: at rest, still {number} of {AFTER_STILLS}: the TAA picture is {moved:.2f} from "
          f"the settled one (SMAA's two {smaa_moved:.2f}, TAA's shimmer {shimmer:.2f}): {whole:.2f} beyond them "
          f"over the picture (limit {WHOLE_SMEAR_LEVELS_MAX:.2f}) and {worst:.2f} in the worst tile, at {at} "
          f"(limit {TILE_SMEAR_LEVELS_MAX:.2f}); limits {UNPROVEN}; {judged_on}; a trail that fades within "
          "0.5 s of rest is not seen")
    if whole > WHOLE_SMEAR_LEVELS_MAX:
        failures.append(f"the {move} smears over the picture on still {number}: {whole:.2f} over "
                        f"{WHOLE_SMEAR_LEVELS_MAX:.2f}")
    if worst > TILE_SMEAR_LEVELS_MAX:
        failures.append(f"the {move} smears in a tile on still {number}: {worst:.2f} over "
                        f"{TILE_SMEAR_LEVELS_MAX:.2f} at {at}")


def judge_smear(move):
    """Every TAA still from the one judged at rest to the last is held to the smear limits."""
    rested, _ = rested_still(taa, "TAA", move)
    smaa_rested, smaa_after = rested_still(smaa, "SMAA", move)
    smaa_pair = [smaa_after, picture(smaa, f"{move}-settled")]
    judge_smaa_own(move, difference(*smaa_pair))
    judged_on = (f"judged on still {rested} of the first {LATEST_JUDGED_STILL} under TAA and {smaa_rested} "
                 "under SMAA")
    for number in range(rested, AFTER_STILLS + 1):
        judge_still_smear(move, number, smaa_pair, judged_on)


def judge_moves():
    before = "canal"
    for move in ("pan", "orbit"):
        judge_view_moved(move, before)
        judge_no_repeats([*(f"{move}-after-{number}" for number in range(1, AFTER_STILLS + 1)),
                          f"{move}-settled", f"{move}-still"])
        judge_settled_against_smaa(move)
        judge_settled_pair(move, SWING_LEVELS, SETTLED_SWINGING_SHARE_MAX)
        judge_settled_pair(move, GLARING_SWING_LEVELS, SETTLED_GLARING_SHARE_MAX)
        for moment in SETTLED_MOMENTS:
            judge_settled_tile_colour(f"{move}-{moment}")
        judge_settled_pair_tiles(move, SWING_LEVELS, TILE_SWINGING_SHARE_MAX)
        judge_settled_pair_tiles(move, GLARING_SWING_LEVELS, TILE_GLARING_SHARE_MAX)
        try:
            judge_smear(move)
        except NotAtRest as problem:
            failures.append(str(problem))
        before = f"{move}-settled"


def is_one_colour(image):
    return all(low == high for low, high in image.getextrema())


def judge_life():
    # A black picture differs from the other of its pair too, and a real one is never of one colour.
    for shot in MOVING_STILLS:
        if is_one_colour(picture(moving, shot)):
            failures.append(f"live {shot} is one colour, black or another")
    for scene in MOVING_PAIRS:
        first, second = (picture(moving, f"{scene}-{number}") for number in (1, 2))
        print(f"walk-taa: live {scene}: the two TAA pictures differ by {difference(first, second):.2f} "
              "levels; TAA's jitter alone does that, so this does not prove motion")
        if ImageChops.difference(first, second).getbbox() is None:
            failures.append(f"{scene} stood still")


judge_the_truth()
judge_colours()
for shot in STILLS:
    judge_view_colour(shot)
judge_fine_edged_tile()
judge_sharpness()
judge_no_repeats(HELD_STILLS)
report_held_view()
judge_held_view_swing(SWING_LEVELS, HELD_VIEW_SWINGING_SHARE_MAX)
judge_held_view_swing(GLARING_SWING_LEVELS, HELD_VIEW_GLARING_SHARE_MAX)
judge_held_view_tiles(SWING_LEVELS, TILE_SWINGING_SHARE_MAX)
judge_held_view_tiles(GLARING_SWING_LEVELS, TILE_GLARING_SHARE_MAX)
judge_known_stairs_fault()
report_sky_and_city()
judge_moves()
judge_life()
if failures:
    sys.exit("walk-taa: " + "; ".join(failures))
PY
}

main() {
    [ "$#" -eq 0 ] || fail 'the walk takes no arguments'
    local entry name choice drawn scale picture clouds scene default
    taa_setup
    default=$(default_antialiasing)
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
        read -r name choice drawn clouds scene scale picture <<<"$entry"
        play_live_run "$name" "$choice" "$drawn" "$clouds" "$scene" "$scale" "$picture"
        pictures[$name]="$out/$tag"
    done
    judge_live_pictures "${pictures[live-smaa]}" "${pictures[live-taa]}" "${pictures[live-truth]}" \
        "${pictures[live-moving]}" \
        "$default"
    printf '%s\n' 'walk-taa: compare the owner-* stills and the videos up to owner-end first, by eye.' \
        'walk-taa: then the live-* videos, for trails behind the moves, water, plants and clouds.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# FX-07: the workshop vats' steam (the Settings row "Workshop steam": Off, Low, High).
# Launches at 1280x720, each with its own settings file and walk directory (the walker gives each
# its own XDG data): live Home with its own save, and one of the Rock City preview. The sky stays
# on. Clouds stay Off (no line) in every run but `clouds`. Nine launches when the walk has the GPU
# to itself (PWQ_GPU_EXCLUSIVE=1, from gpu_exclusive in pwq.json, or PWQ_WALK_SLOTS=1), about 10
# minutes; else six, about 6 minutes: the three gpu-* runs and the budget are skipped and reported
# as NOT MEASURED. (Walk b51507f4 took 341 s for seven launches, with shorter tilts and no third
# view.)
# Live Home's golden light is off in every run, so nothing here tells of the steam under it.
#
#  high      Steam High, the clock running. After Begin and full daylight the Month is paused
#            (Space: the steam's clock is not the Month's) and the windows hidden (F1). Two
#            pictures 8 s apart at 338 m (whole-a, whole-b), one from 418 m (tops: the plumes to
#            their tops, to look at), two 4 s apart at 222 m (at222-a, at222-b) and at 146 m
#            (close-a, close-b: to look at), then back at 222 m F6 takes the sky away (sky-off).
#  off       the same input with Steam Off: the pictures High is compared with. The whole-a
#            pictures of off and high are the before and after, from one camera.
#  still     Steam High under Reduce Motion: the same three pairs; the two judged ones must hold.
#            Then, back at 222 m, F3 to the Rock City preview and back (back).
#  rock      Steam High under Reduce Motion in the Rock City preview (--rock-city): F4 works
#            only there, live Home's clock owns the light. Original, Dawn, Night, Original.
#  clouds    Steam High with Clouds High under Reduce Motion: the steam on the HDR path, one
#            picture at 222 m to compare with `still`, which draws it without HDR.
#  clip      Steam High, the clock running, recorded and not judged by pictures. -V records the
#            game's window at 30 frames a second into walk-home-steam-clip/home-steam-clip.mp4,
#            the last 10 s at 338 m. It needs ffmpeg with libx264, and the walker fails on an
#            empty file. A run of its own: recording can slow the game's frames, and no judged
#            run should carry that.
#  gpu-off, gpu-high, gpu-off-again
#            three views in turn with --trace-frames (-f), each pictured (present, steep, closest: to
#            see the framing) and then held for 16 s:
#              present  146 m, 20 degrees down, as the close pictures: the plumes take little of the
#                       screen (2.5 M taps)
#              steep    146 m, 86 degrees down, the tilt's limit, over the south vats: the plumes
#                       cover most of the screen (24 M taps; 45 M before the
#                       steam thinned from above)
#              closest  95 m, 86 degrees down, the dearest pose the review found: the plumes fill the
#                       screen (35 M taps; 60 M before)
#            The taps are offline estimates of the noise taps a frame at High.
#            Each view is judged on the last 12 s of its own hold, counted back from the trace's end
#            by the steps' sleeps and drags, with 2 s more for each later picture, its tool starts and
#            pointer settles; a trace too short for the views fails. Printed per view: the median and
#            p90 gpu_ms, and High's cost, its median over the mean of the two Off medians, held to
#            0.6 ms, as PASS, FAIL or HOLD; a PASS above 0.46 ms says so, because it leaves little
#            room for a closer camera. The walk fails unless every view passes. Only when the walk has
#            the GPU to itself. One walk slot limits this job only: another lane's job or another
#            program may use the GPU beside these. So a view is HOLD: inconclusive, when its two Off
#            medians differ by more than 0.3 ms or High costs less than -0.3 ms: repeat the walk
#            alone. A disturbance inside High alone still reads as a higher cost. A view is also HOLD
#            when the pictures' file times show that its window left its hold: the steps after it
#            took longer than the 2 s for each later picture.
#
# The camera (gt_camera, home/art). The Table opens at 970 m and 60 degrees down, looking north,
# its focus 200 m south of the city root. The focus stands on the ground under it (camera.rs,
# TableGround): 19.95 m over the root at the opening and 5.39 m at the vats, by the installed
# heights.bin. It eases there at 4 a second and is within 0.01 m at the latest 1.9 s after the
# pan ends; the wheel, the two tilts and the sleep before whole-a take over 8 s. The vats stand
# 305 to 320 m east, two 67 to 72 m south and two 38 to 43 m north, their mouths 44 to 48 m over
# the root.
#  - A middle-drag moves the focus 0.001 x the distance a pixel, 0.97 m at 970 m: drag:2:-323:175
#    puts it 313 m east and 30 m south.
#  - A wheel notch is two lines at 0.9 each: 5 notches give 970 x 0.9^10 = 338 m, 4 give 418 m,
#    7 give 222 m, 9 give 146 m.
#  - A right-drag turns 0.008 rad a walk pixel (two device counts a pixel at 0.004 each, as walk
#    b51507f4's pictures show). The game drops the motion of the frame that releases a drag's
#    button, and for a right-drag also of the frame that presses it. So every drag holds still for
#    STEAM_DRAG_HOLD_S after the press and before the release, and keeps every step. The tilt goes through a limit: 150 px up stops at 12 degrees
#    with 45 px to spare, then 19 px down turn to 20.7 degrees, where walk c6fc9318's still
#    pictures stood.
#  - The eye is then 313 m east: 347 m south and 125 m up at 338 m, 238 and 84 m at 222 m, 166
#    and 57 m at 146 m, at least 95 m from the nearest mouth.
#  - The steep view tilts on to 86 degrees with a drag of 170 px down (142 px reach the limit), then
#    drag:2:-46:-201 moves the focus 7 m east and 29 m south, to 320 m east and 60 m south. The eye
#    is then 152 m up, over the south plumes' tops (145 m).
#  - The closest view zooms two notches, to 95 m, and drag:2:-63:-21 moves the focus to 326 m east
#    and 62 m south. The eye is then 101 m up, inside the south works' big plume.
#  - The south mouths project to (621,292) and (660,292) at 338 m, (607,246) and (673,247) at
#    222 m. The steam bends up and to the right, downwind; its tops are over the screen's top at
#    338 m and on screen at 418 m.
# The old vent cards, over their whole loop (the bounds of the installed plume modules), cover on
# screen, as left,top,right,bottom, south pair then north pair:
#    338 m  (594,170,714,321) (642,207,726,312)  (602,128,690,235) (638,155,700,231)
#    222 m  (556,45,774,292)  (644,106,790,278)  (584,30,714,179)  (636,70,727,176)
# The boxes, 338 m and 222 m:
#    steam      (650,30,700,110) and (660,2,740,30), above the cards: a plume is over its centre
#               at every time
#    placement  (805,30,845,130) and (850,30,890,130), just east of the plumes: at their widest
#               and farthest sway they stay 1.4 of their radius off
#    horizon    (1000,30,1240,130), the same rows far east of any steam: the sky's band over the
#               horizon drifts, and stands still under Reduce Motion, so `still` differs from Off
#               along all of it
#    sky        (400,20,540,110) and (380,10,520,90), west of the plumes, 1.7 radii off
#    control    (40,240,290,350) and (40,380,300,640), the city left of the vats: no steam, no
#               moving water (which shows from y 360 down in the 338 m view)
#    colour     222 m (590,190,625,230), in the plume over the south mouths, the city behind it
#    cards      222 m (555,28,792,294), everything the cards covered
# The moving plume changes its steam box by 4 to 7 between the two pictures of a pair (offline).
# At 146 m the south cards reach over the top of the screen and no box there is judged.
# All this is arithmetic: open the pictures to check the framing.
#
# First, the cameras. Every two pictures that are compared must agree in the control box, to 0.5
# on one drawing path and to 3 across the two (HDR tonemaps the city after its edges are smoothed).
# Else the walk ends in "HOLD: the two cameras differ" and judges no picture. Then, every number
# printed on every walk:
#  - the steam box of High differs from Off by 28 (338 m) or 14 (222 m) more than the control box,
#    at 222 m also with F6 off, and so does `still` after F3 back;
#  - the sky box of High differs from Off by at most 1.5;
#  - High changes its steam box between the two pictures of a pair by 1.5 more than Off does; under
#    Reduce Motion it holds;
#  - in the placement box High differs from Off by at most 1.5 more than in the horizon box, so
#    steam drawn east of its plumes fails (steam drawn well west or high leaves the 222 m steam box
#    empty; a shift north or south may pass: see the pictures);
#  - after F3 there and back the cards box is as before: the cards do not show beside the steam;
#  - the colour box of `clouds` (HDR) differs from `still` (no HDR) by at most 6, while `still`
#    differs there from Off by 30 or more.
# F4 changes the preview (the city alone passes that, so it does not prove the steam's light).
# Logs: a High run says once that the steam is on with 4 vents and that it hid vent cards; Off
# says neither; only `clouds` draws clouds; no error, panic, shader failure, weather warning or
# missing card. A High run hides 46 vent cards, the installed modules' count (23 in each of the two
# workshop plume modules, as walk b51507f4 logged).
# The bars of 28, 14 and 30 stand between the rejected steam (walk b51507f4: 20, 8 and 25) and this
# one (offline, at the least: 34, 20 and 37); the other thresholds are first guesses. Only the clip
# shows that the outline moves: a box changes between two pictures when its inside alone does.
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
set -eu
export LC_ALL=C

STEAM_SIZE=1280x720
STEAM_LOOK_RUNS=(high off still rock clouds clip)
STEAM_RUNS=("${STEAM_LOOK_RUNS[@]}" gpu-off gpu-high gpu-off-again)
# This walk's command in pwq.json's verify phase, counted from zero.
STEAM_RUN_INDEX=60
# A drag holds the pointer still this long after the press and again before the release: the game
# drops the motion of the release frame, and for a right-drag also of the press frame.
STEAM_DRAG_HOLD_S=0.2
STEAM_PAN="drag:2:-323:175:6.0:$STEAM_DRAG_HOLD_S"
# Down past the tilt's lower limit, then up from it: the limit, not the first drag, sets the tilt.
STEAM_TILT="drag:3:0:-150:1.5:$STEAM_DRAG_HOLD_S"
STEAM_TILT_BACK="drag:3:0:19:4.0:$STEAM_DRAG_HOLD_S"
# From the present view to the steep one: on to the tilt's limit, then over the south vats.
STEAM_STEEP_TILT="drag:3:0:170:2.0:$STEAM_DRAG_HOLD_S"
STEAM_STEEP_PAN="drag:2:-46:-201:3.0:$STEAM_DRAG_HOLD_S"
# From the steep view to the closest one, after two notches in.
STEAM_CLOSEST_PAN="drag:2:-63:-21:2.0:$STEAM_DRAG_HOLD_S"
# How long a gpu run holds each of its views.
STEAM_VIEW_HOLD_S=16

fail() {
    printf 'home-steam: %s\n' "$*" >&2
    exit 1
}

steam_has_the_gpu_alone() {
    [[ ${PWQ_GPU_EXCLUSIVE:-} == 1 || ${PWQ_WALK_SLOTS:-} == 1 ]]
}

# The runs this walk launches, one per line.
steam_selected_runs() {
    if steam_has_the_gpu_alone; then
        printf '%s\n' "${STEAM_RUNS[@]}"
    else
        printf '%s\n' "${STEAM_LOOK_RUNS[@]}"
    fi
}

# The Steam value of a run's settings file.
steam_quality() {
    case $1 in
        high | still | rock | clouds | clip | gpu-high) printf 'high\n' ;;
        off | gpu-off | gpu-off-again) printf 'off\n' ;;
        *) fail "no run named $1" ;;
    esac
}

# A run's settings file: its Steam row, live Home's golden light off, and for `clouds` the Clouds
# row. The boxes and limits were calibrated on live Home's plain daylight, and `still` is the path
# without HDR: the golden light would tint the one and add HDR to the other.
steam_settings() {
    local quality
    quality=$(steam_quality "$1")
    printf 'game.steam = %s\n' "$quality"
    printf 'game.gfx_home_look = off\n'
    if [[ $1 == clouds ]]; then
        printf 'game.clouds = high\n'
    fi
}

# The runs that hold the steam still use the walk's still flags; the others let it move.
steam_flags() {
    case $1 in
        still | rock | clouds) printf '%s\n' "${walk_still_flags[@]}" ;;
        *)
            local flag
            for flag in "${walk_still_flags[@]}"; do
                [[ $flag == --reduce-motion ]] || printf '%s\n' "$flag"
            done
            ;;
    esac
}

# Live Home with its own save, or the Rock City preview, which refuses the live Home flags.
steam_view_flags() {
    local run=$1 save=$2
    case $run in
        rock) printf '%s\n' --rock-city ;;
        *) printf '%s\n' --home --new --age-seed 1 --home-save "$save" ;;
    esac
}

# The render world's line for a visit's first frame with steam, as a walker regex.
STEAM_ON='Home\ssteam:\son'

# Up to the pictures' camera moves. Live Home: the start card (with Steam High also the steam's
# first frame; the two lines come in either order and the walker's log cursor only moves forward,
# so it waits twice for either), Begin, full daylight, the Month paused. The preview has no start
# card. Both then hide the windows.
steam_start() {
    local run=$1 card='Home\s0:\sPromptOpened\(StartCard\)'
    if [[ $run == rock ]]; then
        printf '%s' 'waitlog:Home\sview:\sRock\sCity\sat\stick\s:60' " waitlog:$STEAM_ON:60"
    else
        printf '%s' 'waitlog:Home\sview:\slive\sHome\sat\stick\s:60'
        if [[ $(steam_quality "$run") == high ]]; then
            local either="waitlog:$STEAM_ON|$card:60"
            printf ' %s %s' "$either" "$either"
        else
            printf ' waitlog:%s:60' "$card"
        fi
        printf '%s' ' key:Return:0.1 waitlog:Home\s60\shash\s:45' \
            ' key:space:0.1 waitlog:Home\sspeed:\spaused:15'
    fi
    printf '%s' ' key:F1:0.2 sleep:0.5'
}

# From the opening to the vats at 338 m, where the south plumes are whole.
steam_to_the_vats() {
    printf '%s' "at:640:360 $STEAM_PAN at:640:360 scroll:5" \
        " at:640:360 $STEAM_TILT at:640:360 $STEAM_TILT_BACK at:640:360"
}

# From 222 m: F3 to the Rock City preview, which draws the steam on the look's HDR, and back.
steam_there_and_back() {
    printf '%s' 'key:F3:0.2 waitlog:Home\sview:\sRock\sCity\sat:15 sleep:2' \
        ' key:F3:0.2 waitlog:Home\sview:\slive\sHome\sat:15 sleep:2 shot:back'
}

steam_steps() {
    local start
    start="$(steam_start "$1") $(steam_to_the_vats)"
    local pairs='sleep:2 shot:whole-a sleep:8 shot:whole-b scroll:-1 sleep:2 shot:tops'
    pairs+=' scroll:3 sleep:2 shot:at222-a sleep:4 shot:at222-b'
    pairs+=' scroll:2 sleep:2 shot:close-a sleep:4 shot:close-b scroll:-2'
    case $1 in
        high | off)
            printf '%s' "$start $pairs" \
                ' key:F6:0.2 waitlog:Home\ssky\sdisabled:15 sleep:2 shot:sky-off'
            ;;
        still) printf '%s' "$start $pairs $(steam_there_and_back)" ;;
        rock)
            printf '%s' "$start scroll:2 sleep:2 shot:original" \
                ' key:F4:0.2 waitlog:Home\slight\sdawn$:15 sleep:1 shot:dawn' \
                ' key:F4:0.2 waitlog:Home\slight\snight$:15 sleep:1 shot:night' \
                ' key:F4:0.2 waitlog:Home\slight\soriginal$:15 sleep:1 shot:original-again'
            ;;
        clouds) printf '%s' "$start scroll:2 sleep:2 shot:at222-a" ;;
        clip) printf '%s' "$start sleep:10" ;;
        gpu-*)
            printf '%s' "$start scroll:4 sleep:2 shot:present sleep:$STEAM_VIEW_HOLD_S" \
                " at:640:360 $STEAM_STEEP_TILT at:640:360 $STEAM_STEEP_PAN at:640:360" \
                " sleep:2 shot:steep sleep:$STEAM_VIEW_HOLD_S" \
                " at:640:360 scroll:2 at:640:360 $STEAM_CLOSEST_PAN at:640:360" \
                " sleep:2 shot:closest sleep:$STEAM_VIEW_HOLD_S"
            ;;
        *) fail "no run named $1" ;;
    esac
}

# The pictures a run's steps take, one per line, in order.
steam_shots() {
    local step
    for step in $(steam_steps "$1"); do
        [[ $step == shot:* ]] && printf '%s\n' "${step#shot:}"
    done
    return 0
}

steam_out() {
    printf '%s/target/playtest/walk-home-steam-%s\n' "$1" "$2"
}

# What the walker records besides the pictures: a clip of the drift, or a frame trace.
steam_recording() {
    case $1 in
        clip) printf '%s\n' -V ;;
        gpu-*) printf '%s\n' -f ;;
    esac
}

steam_launch() {
    local tree=$1 walk=$2 run=$3 out quality flags=() view=() recording=()
    out=$(steam_out "$tree" "$run")
    local settings="$out/data/aetherfall/settings.txt" save="$out/save.ron"
    rm -f -- "$settings" "$save" "$out/game.log" "$out/frames.csv" "$out/home-steam-$run"-*.png
    mkdir -p -- "$(dirname -- "$settings")"
    quality=$(steam_quality "$run")
    (umask 077 && steam_settings "$run" > "$settings")
    mapfile -t flags < <(steam_flags "$run")
    mapfile -t view < <(steam_view_flags "$run" "$save")
    mapfile -t recording < <(steam_recording "$run")
    printf 'home-steam: %s (Steam %s) in %s\n' "$run" "$quality" "$out"
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "home-steam-$run" -c "$tree" -b target/playtest/aetherfall -S "$STEAM_SIZE" \
        -r 'Home shown after' "${recording[@]}" -i "$(steam_steps "$run")" \
        -- "${flags[@]}" "${view[@]}" ||
        fail "the walker failed for $run in $out"
}

# The pictures and logs of the launched runs, judged together; with the gpu-* runs, the budget too.
steam_judge() {
    local tree=$1 run shots=()
    shift
    for run in "$@"; do
        shots+=("$run=$(steam_shots "$run" | paste -sd, -)")
    done
    python3 -B - "$tree" "$(dirname "${BASH_SOURCE[0]}")/speed/check_home_frames.py" \
        "$(steam_steps gpu-high)" "${shots[@]}" <<'PY'
import csv
import math
import re
import subprocess
import sys
from pathlib import Path
from statistics import median

from PIL import Image, ImageChops, ImageStat

tree, frames_check, gpu_steps, *run_shots = sys.argv[1:]
SIZE = (1280, 720)
# The boxes of the two judged views (the header's arithmetic).
PLUME_REGION = {"whole": (650, 30, 700, 110), "at222": (660, 2, 740, 30)}
PLACEMENT_REGION = {"whole": (805, 30, 845, 130), "at222": (850, 30, 890, 130)}
HORIZON_REGION = {"whole": (1000, 30, 1240, 130), "at222": (1000, 30, 1240, 130)}
SKY_REGION = {"whole": (400, 20, 540, 110), "at222": (380, 10, 520, 90)}
CONTROL_REGION = {"whole": (40, 240, 290, 350), "at222": (40, 380, 300, 640)}
COLOUR_REGION = {"at222": (590, 190, 625, 230)}
CARDS_REGION = {"at222": (555, 28, 792, 294)}
VIEW_OF = {"whole-a": "whole", "whole-b": "whole", "at222-a": "at222", "at222-b": "at222",
           "sky-off": "at222", "back": "at222", "original": "at222", "dawn": "at222",
           "night": "at222", "original-again": "at222"}
# Mean absolute difference over the three channels. The header says what SHOWS_MEAN_MIN and
# PATHS_TELL_MIN stand between; the others are first guesses, to be raised or lowered from the walk's
# printed values and pictures.
CAMERA_CONTROL_MAX = 0.5
CAMERA_ACROSS_PATHS_MAX = 3.0
SHOWS_MEAN_MIN = {"whole": 28.0, "at222": 14.0}
SKY_MEAN_MAX = 1.5
MOVES_OVER_OFF_MIN = 1.5
HELD_MEAN_MAX = 0.6
MISPLACED_OVER_HORIZON_MAX = 1.5
PATHS_MEAN_MAX = 6.0
PATHS_TELL_MIN = 30.0
LIGHT_CHANGE_MEAN_MIN = 4.0
BUDGET_MS = 0.6
# A cost above this passes, and says so.
BUDGET_CLOSE_MS = 0.46
# The two Off runs bracket High. Medians further apart than this, or High this far below them,
# mean something else used the machine: the numbers then say nothing about the steam.
OFF_DIFFERENCE_MAX_MS = 0.3
COST_MIN_MS = -0.3
TRACE_TAIL_S = 12.0
# Between two holds pass the drags and sleeps of the steps, and also tool starts, pointer settles and
# the next picture, which have no known length: the windows allow this much for each.
GAP_MARGIN_S = 2.0
VIEWS = ("present", "steep", "closest")
GPU_RUNS = ("gpu-off", "gpu-high", "gpu-off-again")
# Every two pictures the walk compares across a run or an F3: (run, shot, run, shot, control max).
CAMERA_PAIRS = (
    ("high", "whole-a", "off", "whole-a", CAMERA_CONTROL_MAX),
    ("high", "at222-a", "off", "at222-a", CAMERA_CONTROL_MAX),
    ("high", "sky-off", "off", "sky-off", CAMERA_CONTROL_MAX),
    ("still", "whole-a", "off", "whole-a", CAMERA_CONTROL_MAX),
    ("still", "at222-a", "off", "at222-a", CAMERA_CONTROL_MAX),
    ("still", "back", "still", "at222-a", CAMERA_CONTROL_MAX),
    ("clouds", "at222-a", "still", "at222-a", CAMERA_ACROSS_PATHS_MAX),
)
# (run, shot, the Off shot it must differ from)
SHOWN_SHOTS = (("high", "whole-a", "whole-a"), ("high", "at222-a", "at222-a"),
               ("high", "sky-off", "sky-off"), ("still", "back", "at222-a"))
SKY_SHOTS = ("whole-a", "at222-a")
MOVING_PAIRS = (("whole-a", "whole-b"), ("at222-a", "at222-b"))
LIGHT_PAIRS = (("original", "dawn"), ("dawn", "night"), ("night", "original-again"))
HIGH_RUNS = ("high", "still", "rock", "clouds", "clip", "gpu-high")
CLOUD_RUNS = ("clouds",)
STEAM_ON = "Home steam: on quality=High vents=4"
# The installed modules' card wisps: 23 in each of the two workshop plume modules.
INSTALLED_VENT_CARDS = 46
CLOUDS_ON = "Home weather: first frame drawn"
CARDS_HID = re.compile(r"Home steam: hid ([0-9]+) vent cards")
error_level = re.compile(r"(^|\s)ERROR\s")
game_error = re.compile(
    r"panicked at|wgpu (error|validation error)|device lost|shadererror|rendererror"
    r"|(shader|render(er| pipeline)?)[^:]* (error|failed|failure)"
    r"|(error (processing|compiling|loading)|failed to (process|compile|load)) shader"
    r"|billows volume",
    re.IGNORECASE,
)
pass_warning = re.compile(r"Home weather: .*(cannot draw|nothing can draw|falls back)|Home steam: no vent card")

failures = []


def out(run):
    return Path(tree) / "target/playtest" / f"walk-home-steam-{run}"


def picture(run, shot):
    path = out(run) / f"home-steam-{run}-{shot}.png"
    with Image.open(path, formats=("PNG",)) as image:
        if image.size != SIZE:
            raise ValueError(f"{path}: expected 1280x720, got {image.size}")
        return image.convert("RGB")


def mean_difference(before, after, box):
    difference = ImageChops.difference(before.crop(box), after.crop(box))
    return sum(ImageStat.Stat(difference).mean) / 3


def check_log(run):
    log = out(run) / "game.log"
    lines = log.read_text(encoding="utf-8").splitlines()
    for line in lines:
        if error_level.search(line) or game_error.search(line):
            failures.append(f"{run}: an error in {log}: {line}")
        if pass_warning.search(line):
            failures.append(f"{run}: a steam warning in {log}: {line}")
    clouds = sum(CLOUDS_ON in line for line in lines)
    if run in CLOUD_RUNS and clouds != 1:
        failures.append(f"{run}: expected one '{CLOUDS_ON}' line, saw {clouds}")
    if run not in CLOUD_RUNS and clouds:
        failures.append(f"{run}: clouds were drawn with the Clouds row off")
    on = sum(STEAM_ON in line for line in lines)
    hidden = [int(found[1]) for found in map(CARDS_HID.search, lines) if found]
    print(f"home-steam: {run}: {on} 'steam on' line(s), vent cards hidden {hidden}")
    if run in HIGH_RUNS:
        if on != 1:
            failures.append(f"{run}: expected one '{STEAM_ON}' line, saw {on}")
        if hidden != [INSTALLED_VENT_CARDS]:
            failures.append(f"{run}: expected one line hiding the installed modules' {INSTALLED_VENT_CARDS}"
                            f" vent cards, saw {hidden}")
    elif any("Home steam:" in line for line in lines):
        failures.append(f"{run}: Steam Off logged steam")


def difference_in(pictures, region, first, second):
    """The mean difference of two (run, shot) pictures in the first's box of `region`."""
    (run, shot), (other, other_shot) = first, second
    return mean_difference(pictures[run][shot], pictures[other][other_shot], region[VIEW_OF[shot]])


def cameras_agree(pictures):
    """Whether every compared pair stands on one camera; else each that does not is reported."""
    apart = []
    for run, shot, other, other_shot, limit in CAMERA_PAIRS:
        control = difference_in(pictures, CONTROL_REGION, (run, shot), (other, other_shot))
        print(f"home-steam: camera: {run} {shot} against {other} {other_shot}: control box {control:.2f}")
        if control > limit:
            apart.append(f"{run} {shot} against {other} {other_shot}: control box {control:.2f} > {limit}")
    if apart:
        failures.append(f"HOLD: the two cameras differ ({'; '.join(apart)}); no picture was judged")
    return not apart


def check_steam_shows(pictures):
    for run, shot, off_shot in SHOWN_SHOTS:
        pair = (run, shot), ("off", off_shot)
        shows, control, misplaced, horizon = (
            difference_in(pictures, region, *pair)
            for region in (PLUME_REGION, CONTROL_REGION, PLACEMENT_REGION, HORIZON_REGION))
        print(f"home-steam: {shot}: {run} against Off: plume box {shows:.2f}, control box {control:.2f},"
              f" placement box {misplaced:.2f}, horizon box {horizon:.2f}")
        needed = SHOWS_MEAN_MIN[VIEW_OF[shot]]
        if shows - control < needed:
            failures.append(f"{run}: the steam does not show in {shot}: {shows:.2f} (needs {needed}"
                            f" over the control's {control:.2f})")
        if misplaced - horizon > MISPLACED_OVER_HORIZON_MAX:
            failures.append(f"{run}: the steam is in the wrong place in {shot}: {misplaced:.2f} east of the"
                            f" plumes (at most {MISPLACED_OVER_HORIZON_MAX} over the horizon's {horizon:.2f})")


def check_sky(pictures):
    for shot in SKY_SHOTS:
        sky = difference_in(pictures, SKY_REGION, ("high", shot), ("off", shot))
        print(f"home-steam: {shot}: sky box, High against Off {sky:.2f}")
        if sky > SKY_MEAN_MAX:
            failures.append(f"high: the sky is not as with Steam Off in {shot}: {sky:.2f} > {SKY_MEAN_MAX}")


def check_motion(pictures):
    for before, after in MOVING_PAIRS:
        moved, without, held = (difference_in(pictures, PLUME_REGION, (run, before), (run, after))
                                for run in ("high", "off", "still"))
        print(f"home-steam: {before} -> {after}: moved {moved:.2f}, Off {without:.2f}, under Reduce Motion {held:.2f}")
        if moved - without < MOVES_OVER_OFF_MIN:
            failures.append(f"high: the steam did not move from {before} to {after}: {moved:.2f} (needs"
                            f" {MOVES_OVER_OFF_MIN} over Off's {without:.2f})")
        if held > HELD_MEAN_MAX:
            failures.append(f"still: Reduce Motion did not hold the steam from {before} to {after}:"
                            f" {held:.2f} > {HELD_MEAN_MAX}")


def check_back(pictures):
    """F3 there and back under Reduce Motion: the picture is the one from before."""
    changed = difference_in(pictures, CARDS_REGION, ("still", "back"), ("still", "at222-a"))
    print(f"home-steam: F3 there and back: cards box {changed:.2f}")
    if changed > HELD_MEAN_MAX:
        failures.append(f"still: the vats are not as before F3 there and back (do cards show beside the"
                        f" steam?): {changed:.2f} > {HELD_MEAN_MAX}")


def check_paths(pictures):
    """The steam's colour with HDR (`clouds`) and without (`still`), measured in the plume."""
    told = difference_in(pictures, COLOUR_REGION, ("still", "at222-a"), ("off", "at222-a"))
    apart = difference_in(pictures, COLOUR_REGION, ("clouds", "at222-a"), ("still", "at222-a"))
    print(f"home-steam: colour box: the two paths differ by {apart:.2f}, steam from Off by {told:.2f}")
    if told < PATHS_TELL_MIN:
        failures.append(f"still: the colour box does not tell steam from the city: {told:.2f} < {PATHS_TELL_MIN}")
    if apart > PATHS_MEAN_MAX:
        failures.append(f"clouds: the steam's colour differs between the two drawing paths:"
                        f" {apart:.2f} > {PATHS_MEAN_MAX}")


def check_light(pictures):
    for before, after in LIGHT_PAIRS:
        change = difference_in(pictures, PLUME_REGION, ("rock", before), ("rock", after))
        print(f"home-steam: rock: {before} -> {after} mean difference {change:.2f}")
        if change < LIGHT_CHANGE_MEAN_MIN:
            failures.append(f"rock: F4 did not change the light from {before} to {after}:"
                            f" {change:.2f} < {LIGHT_CHANGE_MEAN_MIN}")


def seconds(step):
    """How long a sleep or a drag takes; the other steps have no known length."""
    kind, *fields = step.split(":")
    if kind == "sleep":
        return float(fields[0])
    if kind == "drag":
        # drag:BUTTON:DX:DY:SECONDS[:HOLD_S], still for HOLD_S before and after it moves.
        moving_s = float(fields[3])
        hold_s = float(fields[4]) if len(fields) > 4 else 0.0
        return moving_s + 2 * hold_s
    return 0.0


def step_seconds(start, end):
    """The known seconds of the gpu runs' steps from the step `start` to before the step `end`."""
    return sum(map(seconds, gpu_steps.split()[start:end]))


def picture_step(view):
    return gpu_steps.split().index(f"shot:{view}")


def window_ends_s():
    """How long before the trace's end each view's judged window ends, from the gpu runs' steps."""
    ends = {VIEWS[-1]: 0.0}
    for view, later in reversed(list(zip(VIEWS, VIEWS[1:]))):
        hold, shot = picture_step(view) + 1, picture_step(later)
        later_hold = step_seconds(shot + 1, shot + 2)
        ends[view] = ends[later] + later_hold + step_seconds(hold + 1, shot) + GAP_MARGIN_S
    return ends


def left_holds(run):
    """The views whose window in `run` ran past their hold, each with the reason: by the pictures'
    file times, what followed them took longer than the steps and the margins."""
    taken = [(out(run) / f"home-steam-{run}-{view}.png").stat().st_mtime for view in VIEWS]
    late_by_gap = [then - at - step_seconds(picture_step(view), picture_step(later)) - GAP_MARGIN_S
                   for view, later, at, then in zip(VIEWS, VIEWS[1:], taken, taken[1:])]
    late = {view: round(sum(late_by_gap[index:]), 6) for index, view in enumerate(VIEWS[:-1])}
    return {view: f"the pictures' file times show that {run} left this view's hold: what followed took"
                  f" {over:.1f} s longer than its window allows"
            for view, over in late.items() if over > 0}


def median_and_p90(times):
    ordered = sorted(times)
    return median(ordered), ordered[math.ceil(len(ordered) * 90 / 100) - 1]


def steady_gpu_ms(run):
    """Each view's median and p90 gpu_ms over its own last seconds, or None where the trace fails."""
    path = out(run) / "frames.csv"
    report = subprocess.run([sys.executable, "-B", frames_check, str(path)], capture_output=True, text=True)
    print((report.stdout or report.stderr).strip())
    if report.returncode != 0:
        failures.append(f"{run}: the frame trace {path} failed its check")
        return None
    with path.open(encoding="utf-8", newline="") as trace:
        rows = [(float(row["elapsed_s"]), row["gpu_ms"]) for row in csv.DictReader(trace)]
    end = rows[-1][0]
    ends = window_ends_s()
    needed = max(ends.values()) + TRACE_TAIL_S
    if end - rows[0][0] < needed:
        failures.append(f"{run}: the frame trace is too short for its views: {end - rows[0][0]:.1f} s,"
                        f" needs {needed:.1f} s")
        return None
    return {view: median_and_p90([float(gpu) for at, gpu in rows
                                  if gpu and end - before - TRACE_TAIL_S <= at <= end - before])
            for view, before in ends.items()}


def budget_verdict(off, high, off_again, left):
    """PASS, FAIL or HOLD with its reason, from the three median gpu_ms and the holds `left`."""
    # Rounded so that a value on a limit is not moved past it by float arithmetic.
    difference = round(abs(off_again - off), 6)
    cost = round(high - (off + off_again) / 2, 6)
    disturbed = list(left)
    if difference > OFF_DIFFERENCE_MAX_MS:
        disturbed.append(f"the two Off medians differ by {difference:.2f} ms, more than {OFF_DIFFERENCE_MAX_MS} ms")
    if cost < COST_MIN_MS:
        disturbed.append(f"High measured {cost:.2f} ms against Off, below {COST_MIN_MS} ms")
    if disturbed:
        return f"HOLD: inconclusive, {'; '.join(disturbed)}; the machine was disturbed, repeat this walk alone"
    if cost > BUDGET_MS:
        return f"FAIL: the steam costs {cost:.2f} ms, over the {BUDGET_MS} ms budget"
    passed = f"PASS, but over {BUDGET_CLOSE_MS} ms" if cost > BUDGET_CLOSE_MS else "PASS"
    return f"{passed}: the steam costs {cost:.2f} ms of the {BUDGET_MS} ms budget"


def check_view_budget(view, left, off_run, high_run, again_run):
    (off, off_p90), (high, high_p90), (again, again_p90) = off_run, high_run, again_run
    print(f"home-steam: gpu medians, {view} view: Off {off:.2f} ms (p90 {off_p90:.2f}), High {high:.2f} ms"
          f" (p90 {high_p90:.2f}), Off again {again:.2f} ms (p90 {again_p90:.2f}),"
          f" Off difference {abs(again - off):.2f} ms")
    verdict = budget_verdict(off, high, again, left)
    line = f"Steam budget, {view} view: {verdict}"
    print(f"home-steam: {line}")
    if not verdict.startswith("PASS"):
        failures.append(line)


def check_gpu_budget():
    measured = [steady_gpu_ms(run) for run in GPU_RUNS]
    if None in measured:
        return
    left = [left_holds(run) for run in GPU_RUNS]
    for view in VIEWS:
        reasons = [holds[view] for holds in left if view in holds]
        check_view_budget(view, reasons, *(views[view] for views in measured))


try:
    shots = dict(entry.split("=", 1) for entry in run_shots)
    pictures = {run: {shot: picture(run, shot) for shot in names.split(",") if shot} for run, names in shots.items()}
    for run in shots:
        check_log(run)
    if cameras_agree(pictures):
        for check in (check_steam_shows, check_sky, check_motion, check_back, check_paths, check_light):
            check(pictures)
    if "gpu-off" in shots:
        check_gpu_budget()
except (OSError, ValueError, KeyError, IndexError) as error:
    failures.append(str(error))

if failures:
    sys.exit("home-steam: " + "\nhome-steam: ".join(failures))
PY
}

main() {
    [ "$#" -eq 0 ] || fail 'the steam walk takes no arguments'
    local tree walk run runs=()
    tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
    [ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -n "${PWQ_OUT:-}" ] || fail 'run this walk grouped, through pwq verify'
    cd "$tree"
    [ -x "$tree/target/playtest/aetherfall" ] || fail "expected the queued binary at $tree/target/playtest/aetherfall"
    walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    [ -x "$walk" ] || fail "the DF walker is unavailable at $walk"
    mapfile -t runs < <(steam_selected_runs)
    if ! steam_has_the_gpu_alone; then
        printf 'home-steam: GPU budget NOT MEASURED, other walks may share the GPU (PWQ_WALK_SLOTS=%s); measure it with: pwq focused-verify --run-indices %s\n' \
            "${PWQ_WALK_SLOTS:-unset}" "$STEAM_RUN_INDEX"
    fi
    for run in "${runs[@]}"; do
        steam_launch "$tree" "$walk" "$run"
    done
    steam_judge "$tree" "${runs[@]}"
    printf '%s\n' 'home-steam: the steam shows with and without HDR, leaves the sky alone, changes in its box and holds under Reduce Motion. Only the clip shows that the outline moves.' \
        'home-steam: before and after: whole-a of off and of high. The drift: walk-home-steam-clip/home-steam-clip.mp4.' \
        'home-steam: open the whole, tops, at222, close, sky-off, back and rock pictures to judge the look; a walk alone on the GPU adds the present, steep and closest pictures of its timed views.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# FX-07: the workshop chimneys' steam (the Settings row "Workshop steam": Off, Low, High).
# Six launches at 1280x720, about 6 minutes, each with its own settings file and walk directory
# (the walker gives each its own XDG data): live Home with its own save, and one of the Rock City
# preview. The sky stays on. Clouds stay Off (no line) in every run but `clouds`. The walk pictures
# the steam and times nothing: what it costs is measured by tools/speed/steam.sh.
# Every run stores Live Home's golden light off, SMAA antialiasing and the gardens off itself, so
# the defaults do not matter: TAA keeps two captures from being alike, and plants sway. So nothing
# here tells of the steam under the golden light, TAA or beside the gardens.
#
#  high      Steam High, the clock running. After Begin and full daylight the Month is paused
#            (Space: the steam's clock is not the Month's) and the windows hidden (F1). Two
#            pictures 8 s apart at 338 m (whole-a, whole-b), one from 418 m (tops: the plumes to
#            their tops, all in the picture, to look at), two 4 s apart at 222 m (at222-a,
#            at222-b) and at 146 m (close-a, close-b: to look at), then back at 222 m F6 takes the
#            sky away (sky-off).
#            With the sky back, two looks down on the south chimneys from above, to look at: steep
#            (146 m, 86 degrees down, the tilt's limit) and closest (95 m, 86 degrees down). Both
#            still aim where the south vats stood, 16 to 22 m east of the chimneys, which stand
#            left of the middle (tools/speed/test_steam.py pins the two places). The closest
#            view's eye stands inside the south plumes.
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
#
# The camera (gt_camera, home/art). The Table opens at 970 m and 60 degrees down, looking north,
# its focus 200 m south of the city root. The focus stands on the ground under it (camera.rs,
# TableGround): 19.95 m over the root at the opening and 5.39 m at the chimneys, by the installed
# heights.bin. It eases there at 4 a second and is within 0.01 m at the latest 1.9 s after the
# pan ends; the wheel, the two tilts and the sleep before whole-a take over 8 s. The chimneys stand
# 299 to 306 m east, two 69 to 75 m south and two 35 to 41 m north, their mouths 39.8 to 40.5 m
# over the root, and their plumes 90 and 84 m tall (data/home/steam.ron), each growing to 8
# times its mouth's radius: 11.7 m at the top.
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
#    and 57 m at 146 m, at least 90 m from the nearest mouth.
#  - The steep view tilts on to 86 degrees with a drag of 170 px down (142 px reach the limit), then
#    drag:2:-46:-201 moves the focus 7 m east and 29 m south, to 320 m east and 60 m south. The eye
#    is then 152 m up.
#  - The closest view zooms two notches, to 95 m, and drag:2:-63:-21 moves the focus to 326 m east
#    and 62 m south. The eye is then 101 m up.
#  - The south mouths project to (603,303) and (618,310) at 338 m, (578,265) and (603,276) at
#    222 m; the north ones to (608,232) and (620,236), (595,177) and (611,183). The steam bends
#    up and to the right, downwind.
# Which tops are in the picture. At 418 m every plume is whole. At 338 m every axis ends on screen
# (rows 12 to 36), but the faint outline of the top tenth can pass the top edge. At 222 m every
# top is cut: the south plumes above about half their height, the north ones above about 0.6. At
# 146 m they are cut from about a fifth (south) and a quarter (north) of their height up.
# The north hall's flywheel turns behind the south mouths: (606,275,636,306) at 338 m and
# (590,237,634,282) at 222 m. So the judged boxes stand above it, where the north chimneys' steam
# rises past the tops of the south plumes.
# The boxes, 338 m and 222 m, calculated. All but the tall and chimneys boxes were checked on
# pictures of the 30 m steam; none has been checked on the 90 m steam:
#    steam      (616,214,626,224) and (616,134,626,146): a plume is over its centre at every time
#    tall       (646,130,656,140) and (648,32,660,44): above everything the 30 m and 28 m plumes
#               could reach (more than twice their radius off), and a plume is over its centre at
#               every time, about 55 m and 47 m over the mouths
#    placement  (688,210,708,230) and (712,108,736,132), just east of the plumes: at their widest
#               and farthest sway they stay 1.2 of their radius off
#    far        (1000,210,1240,230) and (1000,108,1240,132), the same rows far east of any steam:
#               what changes there without steam, such as the drifting sky
#    sky        (400,20,540,110) and (380,10,520,90), west of the plumes
#    control    (40,240,290,350) and (40,440,300,640), the city left of the chimneys: no steam, no
#               turning part, no moving water (which shows from y 360 down in the 338 m view)
#    colour     222 m (618,136,624,144), in the plume over the north chimneys
#    chimneys   222 m (555,0,792,294), all four chimneys and what of their plumes is on screen
# The walk's own drags have not been run over these chimneys: open its pictures to check the framing.
# At 146 m no box is judged.
#
# First, the cameras. Every two pictures that are compared must agree in the control box, to 0.5
# on one drawing path and to 3 across the two (HDR tonemaps the city after its edges are smoothed).
# Else the walk ends in "HOLD: the two cameras differ" and judges no picture. Then, every number
# printed on every walk:
#  - the steam box of High differs from Off by 4 (338 m) or 20 (222 m) more than the control box,
#    at 222 m also with F6 off, and so does `still` after F3 back;
#  - in the same pictures the tall box of High differs from Off by 4 more than the control box:
#    the steam reaches its height;
#  - the sky box of High differs from Off by at most 1.5;
#  - High changes its steam box between the two pictures of a pair by 1.5 more than Off does; under
#    Reduce Motion it holds;
#  - in the placement box High differs from Off by at most 1.5 more than in the far box, so
#    steam drawn east of its plumes fails (steam drawn well west or low leaves the steam box
#    empty; a shift north or south may pass: see the pictures);
#  - after F3 there and back the chimneys box is as before;
#  - the colour box of `clouds` (HDR) differs from `still` (no HDR) by at most 6, while `still`
#    differs there from Off by 30 or more. Without HDR the march hands the blend what shows the
#    steam as HDR does (`steam_for_display`): over the box's dark roofs the two should differ by
#    about 2 to 4, calculated from pictures of the 30 m steam. Those differed by 10.5 when each
#    sample was tonemapped alone.
#  - F4 in the preview changes the steam box: by 4 from Original to Dawn, and by 20 from Original
#    to Night and back. Dawn is not compared with Night: the log says each light was reached.
#    What the 20 proves: steam that keeps its day light into the night fails (calculated for High:
#    the box changes by 63 at least, and by 4.1 at most with such steam). It does not prove that
#    the preview draws steam: the city alone changes by 70 there. The log and the pictures do.
# Logs: a High run says once that the steam is on with 4 vents, Off does not; only `clouds` draws
# clouds; no error, panic, shader failure or weather warning. Every run, Off too, hides 46 vent
# cards, the installed modules' count (23 in each of the two workshop plume modules); the game logs
# a count as each module arrives.
# The bars of 4, 20 and 30 stand between no steam (0 in every box) and the 30 m steam at its
# weakest in 20 s of capture film (22/12/2026): 10 at 338 m, 40 at 222 m, 55 in the colour box, and
# 7, 31 and 27 with the camera 2 px off. The 90 m steam has not been measured, and the tall boxes
# never were: they take the bar of 4. The 338 m view only tells whether steam is there; 222 m
# judges how thick it is.
# Night's 20 is from that calculation; the other thresholds are first guesses. Only the clip shows
# that the outline moves: a box changes between two pictures when its inside alone does. No picture
# judges that no card of the old vats shows: the logged count of hidden cards does, and the off
# pictures to look at.
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
set -eu
export LC_ALL=C

STEAM_SIZE=1280x720
STEAM_RUNS=(high off still rock clouds clip)
# A drag holds the pointer still this long after the press and again before the release: the game
# drops the motion of the release frame, and for a right-drag also of the press frame.
STEAM_DRAG_HOLD_S=0.2
STEAM_PAN="drag:2:-323:175:6.0:$STEAM_DRAG_HOLD_S"
# Down past the tilt's lower limit, then up from it: the limit, not the first drag, sets the tilt.
STEAM_TILT="drag:3:0:-150:1.5:$STEAM_DRAG_HOLD_S"
STEAM_TILT_BACK="drag:3:0:19:4.0:$STEAM_DRAG_HOLD_S"
# From the present view to the steep one: on to the tilt's limit, then over where the south vats
# stood, just east of the south chimneys.
STEAM_STEEP_TILT="drag:3:0:170:2.0:$STEAM_DRAG_HOLD_S"
STEAM_STEEP_PAN="drag:2:-46:-201:3.0:$STEAM_DRAG_HOLD_S"
# From the steep view to the closest one, after two notches in.
STEAM_CLOSEST_PAN="drag:2:-63:-21:2.0:$STEAM_DRAG_HOLD_S"

fail() {
    printf 'home-steam: %s\n' "$*" >&2
    exit 1
}

# The Steam value of a run's settings file.
steam_quality() {
    case $1 in
        high | still | rock | clouds | clip) printf 'high\n' ;;
        off) printf 'off\n' ;;
        *) fail "no run named $1" ;;
    esac
}

# A run's settings file: its Steam row, live Home's golden light off, SMAA, the gardens off, and
# the Clouds row, High for `clouds` and Off for the others. The limits were calibrated on live Home's plain daylight, and `still`
# is the path without HDR: the golden light would tint the one and add HDR to the other.
steam_settings() {
    local quality rows
    quality=$(steam_quality "$1")
    rows=("game.steam = $quality" 'game.gfx_home_look = off' 'game.gfx_aa = smaa'
        'game.gardens = off')
    [[ $1 != clouds ]] || rows+=('game.clouds = high')
    walk_settings "${rows[@]}"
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

# Up to the pictures' camera moves. Live Home with the Steam value QUALITY: the start card (with
# steam also its first frame; the two lines come in either order and the walker's log cursor only
# moves forward, so it waits twice for either), Begin, full daylight, the Month paused, the windows
# hidden.
steam_live_start() {
    local quality=$1 card='Home\s0:\sPromptOpened\(StartCard\)'
    printf '%s' 'waitlog:Home\sview:\slive\sHome\sat\stick\s:60'
    if [[ $quality == off ]]; then
        printf ' waitlog:%s:60' "$card"
    else
        local either="waitlog:$STEAM_ON|$card:60"
        printf ' %s %s' "$either" "$either"
    fi
    printf '%s' ' key:Return:0.1 waitlog:Home\s60\shash\s:45' \
        ' key:space:0.1 waitlog:Home\sspeed:\spaused:15 key:F1:0.2 sleep:0.5'
}

# The preview has no start card.
steam_preview_start() {
    printf '%s' 'waitlog:Home\sview:\sRock\sCity\sat\stick\s:60' " waitlog:$STEAM_ON:60" \
        ' key:F1:0.2 sleep:0.5'
}

# From the opening to the chimneys at 338 m, where the plumes are whole. CENTRE is the middle of
# the window.
steam_to_the_vats() {
    local centre=$1
    printf '%s' "at:$centre $STEAM_PAN at:$centre scroll:5" \
        " at:$centre $STEAM_TILT at:$centre $STEAM_TILT_BACK at:$centre"
}

# From 146 m over the chimneys to the steep view, and from that to the closest one.
steam_to_the_steep_view() {
    local centre=$1
    printf '%s' "at:$centre $STEAM_STEEP_TILT at:$centre $STEAM_STEEP_PAN at:$centre"
}

steam_to_the_closest_view() {
    local centre=$1
    printf '%s' "at:$centre scroll:2 at:$centre $STEAM_CLOSEST_PAN at:$centre"
}

# From 222 m: F3 to the Rock City preview, which draws the steam on the look's HDR, and back.
steam_there_and_back() {
    printf '%s' 'key:F3:0.2 waitlog:Home\sview:\sRock\sCity\sat:15 sleep:2' \
        ' key:F3:0.2 waitlog:Home\sview:\slive\sHome\sat:15 sleep:2 shot:back'
}

steam_steps() {
    local start centre=640:360
    if [[ $1 == rock ]]; then
        start=$(steam_preview_start)
    else
        start=$(steam_live_start "$(steam_quality "$1")")
    fi
    start+=" $(steam_to_the_vats "$centre")"
    local pairs='sleep:2 shot:whole-a sleep:8 shot:whole-b scroll:-1 sleep:2 shot:tops'
    pairs+=' scroll:3 sleep:2 shot:at222-a sleep:4 shot:at222-b'
    pairs+=' scroll:2 sleep:2 shot:close-a sleep:4 shot:close-b scroll:-2'
    case $1 in
        high | off)
            printf '%s' "$start $pairs" \
                ' key:F6:0.2 waitlog:Home\ssky\sdisabled:15 sleep:2 shot:sky-off' \
                ' key:F6:0.2 waitlog:Home\ssky\senabled:15 scroll:2' \
                " $(steam_to_the_steep_view "$centre") sleep:2 shot:steep" \
                " $(steam_to_the_closest_view "$centre") sleep:2 shot:closest"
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

# Empties the run's folder of the last launch's pictures, settings, save and log, and prints it.
steam_prepare() {
    local tree=$1 run=$2 out
    out=$(steam_out "$tree" "$run")
    rm -f -- "$out/data/aetherfall/settings.txt" "$out/save.ron" "$out/game.log" "$out/home-steam-$run"-*.png
    mkdir -p -- "$out/data/aetherfall"
    printf '%s\n' "$out"
}

# One game of the run at SIZE with its STEPS; the settings stand in the run's folder already.
# steam_play TREE WALKER RUN SIZE STEPS [WALKER OPTION...]
steam_play() {
    local tree=$1 walk=$2 run=$3 size=$4 steps=$5 out flags=() view=()
    shift 5
    out=$(steam_out "$tree" "$run")
    mapfile -t flags < <(steam_flags "$run")
    mapfile -t view < <(steam_view_flags "$run" "$out/save.ron")
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "home-steam-$run" -c "$tree" -b target/playtest/aetherfall -S "$size" \
        -r 'Home shown after' "$@" -i "$steps" \
        -- "${flags[@]}" "${view[@]}" ||
        fail "the walker failed for $run in $out"
}

steam_launch() {
    local tree=$1 walk=$2 run=$3 out recording=()
    out=$(steam_prepare "$tree" "$run")
    (umask 077 && steam_settings "$run" >"$out/data/aetherfall/settings.txt")
    # A clip of the drift.
    [[ $run != clip ]] || recording=(-V)
    printf 'home-steam: %s (Steam %s) in %s\n' "$run" "$(steam_quality "$run")" "$out"
    steam_play "$tree" "$walk" "$run" "$STEAM_SIZE" "$(steam_steps "$run")" "${recording[@]}"
}

# What a run's log must say of the steam and the clouds, as RUN:QUALITY:CLOUDS.
steam_log_expectation() {
    local run=$1 clouds=0
    [[ $run != clouds ]] || clouds=1
    printf '%s:%s:%s\n' "$run" "$(steam_quality "$run")" "$clouds"
}

# steam_check_logs TREE RUN:QUALITY:CLOUDS...
steam_check_logs() {
    python3 -B - "$@" <<'PY'
import re
import sys
from pathlib import Path

tree, *expectations = sys.argv[1:]
STEAM_ON = "Home steam: on quality={} vents=4"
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
pass_warning = re.compile(r"Home weather: .*(cannot draw|nothing can draw|falls back)")

failures = []


def check_log(run, quality, cloudy):
    log = Path(tree) / "target/playtest" / f"walk-home-steam-{run}" / "game.log"
    lines = log.read_text(encoding="utf-8").splitlines()
    for line in lines:
        if error_level.search(line) or game_error.search(line):
            failures.append(f"{run}: an error in {log}: {line}")
        if pass_warning.search(line):
            failures.append(f"{run}: a steam warning in {log}: {line}")
    clouds = sum(CLOUDS_ON in line for line in lines)
    if cloudy and clouds != 1:
        failures.append(f"{run}: expected one '{CLOUDS_ON}' line, saw {clouds}")
    if not cloudy and clouds:
        failures.append(f"{run}: clouds were drawn with the Clouds row off")
    drawn = STEAM_ON.format(quality.title())
    on = sum(drawn in line for line in lines)
    hidden = [int(found[1]) for found in map(CARDS_HID.search, lines) if found]
    print(f"home-steam: {run}: {on} 'steam on' line(s), vent cards hidden {hidden}")
    if sum(hidden) != INSTALLED_VENT_CARDS:
        failures.append(f"{run}: expected the installed modules' {INSTALLED_VENT_CARDS} vent cards hidden,"
                        f" saw {hidden}")
    if quality != "off":
        if on != 1:
            failures.append(f"{run}: expected one '{drawn}' line, saw {on}")
    elif any("Home steam: on" in line for line in lines):
        failures.append(f"{run}: Steam Off logged steam")


for expectation in expectations:
    run, quality, cloudy = expectation.split(":")
    try:
        check_log(run, quality, cloudy == "1")
    except OSError as error:
        failures.append(f"{run}: {error}")

if failures:
    sys.exit("home-steam: " + "\nhome-steam: ".join(failures))
PY
}

# The pictures of the launched runs, judged together.
steam_judge_pictures() {
    local tree=$1 run shots=()
    shift
    for run in "$@"; do
        shots+=("$run=$(steam_shots "$run" | paste -sd, -)")
    done
    python3 -B - "$tree" "${shots[@]}" <<'PY'
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

tree, *run_shots = sys.argv[1:]
SIZE = (1280, 720)
# The boxes of the two judged views (the header's arithmetic).
PLUME_REGION = {"whole": (616, 214, 626, 224), "at222": (616, 134, 626, 146)}
TALL_REGION = {"whole": (646, 130, 656, 140), "at222": (648, 32, 660, 44)}
PLACEMENT_REGION = {"whole": (688, 210, 708, 230), "at222": (712, 108, 736, 132)}
FAR_REGION = {"whole": (1000, 210, 1240, 230), "at222": (1000, 108, 1240, 132)}
SKY_REGION = {"whole": (400, 20, 540, 110), "at222": (380, 10, 520, 90)}
CONTROL_REGION = {"whole": (40, 240, 290, 350), "at222": (40, 440, 300, 640)}
COLOUR_REGION = {"at222": (618, 136, 624, 144)}
CHIMNEYS_REGION = {"at222": (555, 0, 792, 294)}
VIEW_OF = {"whole-a": "whole", "whole-b": "whole", "at222-a": "at222", "at222-b": "at222",
           "sky-off": "at222", "back": "at222", "original": "at222", "dawn": "at222",
           "night": "at222", "original-again": "at222"}
# Mean absolute difference over the three channels. The header says what SHOWS_MEAN_MIN,
# PATHS_TELL_MIN and NIGHT_CHANGE_MEAN_MIN stand between; the others are first guesses, to be raised
# or lowered from the walk's printed values and pictures.
CAMERA_CONTROL_MAX = 0.5
CAMERA_ACROSS_PATHS_MAX = 3.0
SHOWS_MEAN_MIN = {"whole": 4.0, "at222": 20.0}
# High above the mouths the steam is thin: this only tells that it is there.
REACHES_MEAN_MIN = SHOWS_MEAN_MIN["whole"]
SKY_MEAN_MAX = 1.5
MOVES_OVER_OFF_MIN = 1.5
HELD_MEAN_MAX = 0.6
MISPLACED_OVER_FAR_MAX = 1.5
PATHS_MEAN_MAX = 6.0
PATHS_TELL_MIN = 30.0
DAWN_CHANGE_MEAN_MIN = 4.0
NIGHT_CHANGE_MEAN_MIN = 20.0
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
# (before, after, the least the steam box changes)
LIGHT_PAIRS = (("original", "dawn", DAWN_CHANGE_MEAN_MIN), ("original", "night", NIGHT_CHANGE_MEAN_MIN),
               ("night", "original-again", NIGHT_CHANGE_MEAN_MIN))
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
        shows, control, misplaced, far, tall = (
            difference_in(pictures, region, *pair)
            for region in (PLUME_REGION, CONTROL_REGION, PLACEMENT_REGION, FAR_REGION, TALL_REGION))
        print(f"home-steam: {shot}: {run} against Off: plume box {shows:.2f}, control box {control:.2f},"
              f" placement box {misplaced:.2f}, far box {far:.2f}, tall box {tall:.2f}")
        if tall - control < REACHES_MEAN_MIN:
            failures.append(f"{run}: the steam does not reach its height in {shot}: {tall:.2f} (needs"
                            f" {REACHES_MEAN_MIN} over the control's {control:.2f})")
        needed = SHOWS_MEAN_MIN[VIEW_OF[shot]]
        if shows - control < needed:
            failures.append(f"{run}: the steam does not show in {shot}: {shows:.2f} (needs {needed}"
                            f" over the control's {control:.2f})")
        if misplaced - far > MISPLACED_OVER_FAR_MAX:
            failures.append(f"{run}: the steam is in the wrong place in {shot}: {misplaced:.2f} east of the"
                            f" plumes (at most {MISPLACED_OVER_FAR_MAX} over the far box's {far:.2f})")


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
    changed = difference_in(pictures, CHIMNEYS_REGION, ("still", "back"), ("still", "at222-a"))
    print(f"home-steam: F3 there and back: chimneys box {changed:.2f}")
    if changed > HELD_MEAN_MAX:
        failures.append(f"still: the chimneys are not as before F3 there and back:"
                        f" {changed:.2f} > {HELD_MEAN_MAX}")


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
    for before, after, needed in LIGHT_PAIRS:
        change = difference_in(pictures, PLUME_REGION, ("rock", before), ("rock", after))
        print(f"home-steam: rock: {before} -> {after} mean difference {change:.2f}")
        if change < needed:
            failures.append(f"rock: F4 did not change the light from {before} to {after}:"
                            f" {change:.2f} < {needed}")


try:
    shots = dict(entry.split("=", 1) for entry in run_shots)
    pictures = {run: {shot: picture(run, shot) for shot in names.split(",") if shot} for run, names in shots.items()}
    if cameras_agree(pictures):
        for check in (check_steam_shows, check_sky, check_motion, check_back, check_paths, check_light):
            check(pictures)
except (OSError, ValueError, KeyError, IndexError) as error:
    failures.append(str(error))

if failures:
    sys.exit("home-steam: " + "\nhome-steam: ".join(failures))
PY
}

# The logs and pictures of the launched runs.
steam_judge() {
    local tree=$1 run status=0 expectations=()
    shift
    for run in "$@"; do
        expectations+=("$(steam_log_expectation "$run")")
    done
    steam_check_logs "$tree" "${expectations[@]}" || status=1
    steam_judge_pictures "$tree" "$@" || status=1
    return "$status"
}

# Sets the checkout and the walker, and goes there.
steam_setup() {
    steam_tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
    [ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -n "${PWQ_OUT:-}" ] || fail 'run this walk grouped, through pwq verify'
    cd "$steam_tree"
    [ -x "$steam_tree/target/playtest/aetherfall" ] ||
        fail "expected the queued binary at $steam_tree/target/playtest/aetherfall"
    steam_walker="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    [ -x "$steam_walker" ] || fail "the DF walker is unavailable at $steam_walker"
}

main() {
    [ "$#" -eq 0 ] || fail 'the steam walk takes no arguments'
    local run
    steam_setup
    for run in "${STEAM_RUNS[@]}"; do
        steam_launch "$steam_tree" "$steam_walker" "$run"
    done
    steam_judge "$steam_tree" "${STEAM_RUNS[@]}"
    printf '%s\n' 'home-steam: the steam shows with and without HDR, leaves the sky alone, changes in its box and holds under Reduce Motion. Only the clip shows that the outline moves.' \
        'home-steam: before and after: whole-a of off and of high. The drift: walk-home-steam-clip/home-steam-clip.mp4.' \
        'home-steam: open the whole, tops, at222, close, sky-off, back, rock, steep and closest pictures to judge the look.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

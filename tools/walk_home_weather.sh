#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# FX-06: the owner's fog and clouds in live Home (the Settings row "Clouds": Off, Low, High).
# Each launch has its own settings file under its own walk directory (the walker gives each its own
# XDG data): live Home with its own save, and two of the Rock City preview. The sky stays on: no
# --no-sky. Every settings file names Workshop steam, Gardens (Off: they move), the antialiasing and
# the golden light in Home (game.gfx_home_look). The golden light is Off, the game's default, in
# every run but the two *-golden ones, which name TAA too. The antialiasing counts only where the
# city's look is on, in Rock City and in the golden runs (TAA in rock-taa and those, else SMAA);
# live Home with the golden light off draws with MSAA whatever it says. City stone and the render
# scale are left at the game's defaults (Strong, 1x).
# Eighteen launches when the walk has the GPU to itself (PWQ_GPU_EXCLUSIVE=1, from gpu_exclusive
# in pwq.json, or PWQ_WALK_SLOTS=1), else twelve: the six timed gpu-* runs are skipped, and no cost
# is reported. 1280x720, except the runs named *-1440, clip and gpu-*, at 2560x1440.
#
#  tour      Clouds High, the clock running. On the start card (the Month held at tick 1) two
#            pictures 2 s apart (opening, opening-later); Begin; a middle-drag pan, 222 m, the 40 m
#            close zoom, an orbit and back, F6 off and on, the low view (low), then F9 to the
#            battle and F9 back to Home (home-again), which opens on the opening view again. The
#            two opening pictures must differ in the cloud regions (something drifts: the sky's
#            own layers move too), and the weather clock in the second visit's first drawn line
#            must be at least 5 s past the first visit's: the weather clock itself ran.
#  rock      Clouds High under Reduce Motion in the Rock City preview (--rock-city, a sample
#            Month with no save): F4 works only there, live Home's clock owns the light. Pictures
#            under Original, Dawn, Night and Original again, then the low view under Original
#            (low). Each F4 and the low view must change the picture. The city alone passes those
#            limits, so a march that draws nothing here still passes: open the pictures.
#  rock-taa  rock's opening view (original) and low view (low) again with TAA, to set beside rock's.
#  day-off, day-clouds-low, day-high
#            Clouds Off, Low and High under Reduce Motion, with the same input: Begin, wait for the
#            hash line of tick 60 (light.rs DAWN_TICKS: full daylight), hold the Home clock there
#            (below), then the opening view down on the clouds below (day-opening), rock's low view
#            up at the clouds above (day-low), and, after F1 has hidden the windows, that view again
#            (day-edge): the roofs and the Weigh House's thin rings before the clouds. These are the
#            stills to compare the clouds' look on. More than the clouds can differ: Low and High
#            also turn HDR on, which recolours the sky and the city water, and two low pictures can
#            be a few pixels apart (the low view, below). Each Low and High picture must differ from
#            Off's in the sky and cloud boxes. That bar proves only that the two differ: HDR alone
#            may pass it, and on day-low a shift alone can. The first drawn frame in the log is what
#            shows the march drew. High's and Low's day-opening must differ too: both are HDR, so
#            only the march can make them.
#            - day-off has no Clouds line: its log shows that the default draws no clouds (Off
#              against no line read 0.00 on walk d5c0d48).
#            - day-high first takes two pictures 3 s apart on the held start card (held-a,
#              held-b), which must be identical around the card: the weather clock holds.
#            - day-off and day-high have Workshop steam High and take the plume last: turned back
#              from the low view, out to 970 m, a middle-drag to the vats (walk_home_steam.sh's),
#              5 notches in (338 m) at the 12-degree tilt: the plumes against the clouds over the
#              horizon (plume). The framing is arithmetic: open the pictures. day-clouds-low has
#              the steam Off, which High would march at its own, finer scale.
#  plume-clouds-low
#            the plume alone with Clouds Low and Workshop steam High, from the opening. With that
#            steam the march is at half resolution.
#  *-1440    the three day runs and plume-clouds-low again at 2560x1440 (day-high-1440 holds nothing).
#  clip      Clouds High at 2560x1440, the clock running, recorded at 30 frames a second
#            (walk-home-weather-clip/home-weather-clip.mp4, needs ffmpeg with libx264): the low
#            view, windows hidden, then a slow turn of 55 degrees in 8 s and back.
#
# The woven dots. A march texel starts its steps where its place says, so a composite that shows a
# texel's own pixel alone, between pixels that blend it with its neighbours, leaves dots on every
# second column and row (every fourth at Low). In boxes of sky and cloud of day-opening and
# day-low, the second difference of luminance on the march's own columns and rows less that
# between them, over the mean of all, mean of both axes, must be at most 0.25 in every Low and High
# run. Read on pictures: the clouds before the tile filter +0.55 to +1.08 (walks d5c0d48, c84c0a9);
# Clouds Off -0.01 at High's scale and up to +0.08 at Low's; the study's converged march within
# 0.03, its tile filter -0.8 to -1.9 (a blend that bends between texels). No smooth picture of the
# game has been read yet.
#
# The check sees one fault only: dots on the march's own columns and rows. The same jagged picture
# moved by one pixel reads -1.09 and -0.49 and passes, and ripples, ragged edges and halos are
# nothing to it. So the walk also prints, for Off, Low and High and without judging, the study's
# speckle number: how far a pixel of those boxes lies from the median of a square about it, which
# needs no phase. On the old pictures day-opening read 0.44 Off and 1.01 to 1.66 High. On day-low
# the sky's own detail reads about 1.5 with Off too, so that one tells little.
#
# The darker sky. With clouds the frame is HDR, which dulls the sky a little. Printed, not judged:
# over the 16 px blocks of day-edge's top band where Low or High keeps Off's structure (correlation
# 0.95, so clear sky), how much darker the mean luminance is than Off's.
#
#  gpu-off, gpu-low, gpu-high, gpu-off-again, gpu-off-golden, gpu-high-golden
#            the costs, at 2560x1440 with Workshop steam High, the owner's defaults, and vsync off:
#            after Begin, full daylight and the clock held there, F1 hides windows and names, and
#            five views are each held and then pictured while --trace-frames (-f) runs: opening (970
#            m), at-222m, at-40m, far (1,164 m) and low (619 m, tilted to the 12-degree limit).
#            Clouds Off, Low and High, Off again; then Off and High with the golden light on. With
#            the steam High, Low marches at half resolution.
#
# The held daylight. Full daylight lasts 30 s from tick 60 (light.rs), and under the golden light
# the colour already moves from tick 60 to 90 and again from tick 150. So every run whose pictures
# or costs are set beside another's (day-*, plume-*, gpu-*) presses Space after tick 60: the Month
# stands, and the light with it, so the golden runs stand in the dawn's gold, not in that light's
# noon. Only the start card's held-a and held-b come before that, at tick 1, where the card holds
# the Month. The pause holds the Home clock, and the walkers, whose pace follows its speed; the
# weather, the steam, the wind, the sky and the water run on app time (Reduce Motion holds some of
# them in the day and plume runs).
#
# The costs. Nothing is judged: a cost is reported for the owner to decide from. One line per view
# and quality (Low, High, and High under the golden light, counted from its own Off): the medians of
# gpu_ms of Off and of the quality over each view's last VIEW_WINDOW_S, their difference, the
# graphics clock's lowest, median and highest of both, the difference at one clock (ms * MHz /
# 2572), and the card's used memory, the whole card's, other programs included. It ends in
# "measured", or in "estimate" with why: median graphics clocks more than 3 % apart, another memory
# clock step, fewer than a clock sample a second, or the view's two Off runs more than 0.3 ms apart.
# The golden line has one Off run, so nothing shows whether that one drifted: it says "one Off run".
# The card is sampled twice a second (card.csv); the stills' file times place the views in the trace.
# A wheel notch can be lost, so each view's still proves its camera: see CAMERA_PARTNERS. A golden run
# proves its light in its log and its stills: see check_golden_light. A run that fails either fails
# the walk, and no cost that counts on it is printed.
# One walk slot limits this job only: another lane's job or another program may use the GPU beside
# these.
#
# Every log must hold no error, no panic, no shader or pipeline failure and no weather warning
# (an unknown Clouds value, or weather that cannot draw). Each visit to Home with Clouds Low or
# High must log the render world's first drawn frame of that quality, and Off none. A plume run must
# log its steam, and each Rock City run its antialiasing (rock-taa also that TAA's pass ran). The
# runs that picture Clouds Low or High wait for that line before their first picture, and the tour again
# after F9 brings it back to Home. Nothing here judges the look of the clouds: open the
# pictures.
#
# Each wheel notch is two lines at 0.9 each. The Table opens at 970 m: 7 notches in end at 222 m,
# 9 more reach the 40 m stop, where the zoom clamps, so 16 out end at about 1,164 m. A right-drag
# turns 0.008 rad a walk pixel (below); dragging up tilts towards the horizon.
#
# The low view looks along the clouds, as the owner's study does: their tops turn warm on view
# rays less than about 20 degrees down. The tour is 3 notches in from 1,164 m (619 m), rock 2 in
# from 970 m (636 m). A right-drag turns 0.008 rad a walk pixel (two device counts a pixel at
# 0.004 each, walk_home_steam.sh), so the low view turns 151 degrees: the eye stands about 300 m
# east and 350 m north of the city root, 150 m over it, looking south-south-west across the city,
# and within 711 m of the root, where the weather keeps its rim ring whole. The workshop vats
# stand at the left of the picture.
#
# It takes two right-drags (weather_low_view). The tilt goes first and alone: 280 px up is far
# past the 48 degrees from the opening's 60 to the 12-degree limit, so it clamps there. The turn follows
# alone: 330 px in 5.5 s, which xinput.py sends as 330 motions of 1 px, 60 a second.
#
# Every drag holds the pointer still for 0.2 s after the press and again before the release
# (xinput.py's last field), as walk_home_steam.sh does. The game drops the motion of the frame that
# presses the button (gt_camera) and of the frame that releases it (camera.rs end_rotation), and
# those frames then carry none: two launches turn alike unless a frame runs past 0.2 s. Without the
# holds each end of a turn lost about one motion (0.46 degrees of yaw, 7 px at the picture's centre
# in the far sky) for every 17 ms of frame: two kept Clouds Off pictures of one low view shared 0.19
# of their city detail, the opening's 1.00.
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
set -eu
export LC_ALL=C

WEATHER_SIZE=1280x720
# The comparison stills are taken again at this size, and the clip is recorded at it.
WEATHER_LARGE_SIZE=2560x1440
# Clouds Off, Low and High on the two cloud views, and the steam's plumes.
WEATHER_STILL_RUNS=(day-off day-clouds-low day-high plume-clouds-low)
WEATHER_LOOK_RUNS=(tour rock rock-taa "${WEATHER_STILL_RUNS[@]}" "${WEATHER_STILL_RUNS[@]/%/-1440}" clip)
# The timed runs, in launch order: the two Off runs stand around Low and High; then Off and High
# with the golden light on.
WEATHER_TIMED_RUNS=(gpu-off gpu-low gpu-high gpu-off-again gpu-off-golden gpu-high-golden)
WEATHER_RUNS=("${WEATHER_LOOK_RUNS[@]}" "${WEATHER_TIMED_RUNS[@]}")
# How long every drag holds the pointer still after the press and again before the release (above).
WEATHER_DRAG_HOLD_S=0.2
# The low view's two right-drags, in the order weather_low_view makes them.
WEATHER_LOW_TILT="drag:3:0:-280:0.8:$WEATHER_DRAG_HOLD_S"
WEATHER_LOW_TURN="drag:3:-330:0:5.5:$WEATHER_DRAG_HOLD_S"
WEATHER_LOW_TURN_BACK="drag:3:330:0:5.5:$WEATHER_DRAG_HOLD_S"
# The focus from the opening to the vats (walk_home_steam.sh).
WEATHER_PLUME_PAN="drag:2:-323:175:6.0:$WEATHER_DRAG_HOLD_S"
# How long a timed view is held before its still. Its frames are timed inside the hold.
WEATHER_VIEW_HOLD='sleep:5'
# The clip's slow turn and back.
WEATHER_CLIP_TURN="drag:3:-120:0:8.0:$WEATHER_DRAG_HOLD_S"
WEATHER_CLIP_TURN_BACK="drag:3:120:0:8.0:$WEATHER_DRAG_HOLD_S"

fail() {
    printf 'home-weather: %s\n' "$*" >&2
    exit 1
}

# The queue sets the first for a walk listed in gpu_exclusive, and one walk slot for a focused
# run. Neither proves the GPU free (see the gpu-* runs above).
weather_has_the_gpu_alone() {
    [[ ${PWQ_GPU_EXCLUSIVE:-} == 1 || ${PWQ_WALK_SLOTS:-} == 1 ]]
}

# The runs this walk launches, one per line.
weather_selected_runs() {
    if weather_has_the_gpu_alone; then
        printf '%s\n' "${WEATHER_RUNS[@]}"
    else
        printf '%s\n' "${WEATHER_LOOK_RUNS[@]}"
    fi
}

# The window's size in this run.
weather_size() {
    case $1 in
        *-1440 | clip | gpu-*) printf '%s\n' "$WEATHER_LARGE_SIZE" ;;
        *) printf '%s\n' "$WEATHER_SIZE" ;;
    esac
}

# The middle of the run's window, where the pointer stands for a wheel or a drag.
weather_centre() {
    local size
    size=$(weather_size "$1")
    printf '%d:%d\n' "$((${size%x*} / 2))" "$((${size#*x} / 2))"
}

# The Clouds line of a run's settings file; the day-off runs have none.
weather_clouds() {
    case ${1%-1440} in
        tour | rock | rock-taa | day-high | clip | gpu-high | gpu-high-golden) printf 'high\n' ;;
        day-clouds-low | plume-clouds-low | gpu-low) printf 'low\n' ;;
        gpu-off | gpu-off-again | gpu-off-golden) printf 'off\n' ;;
        day-off) ;;
        *) fail "no run named $1" ;;
    esac
}

weather_steam() {
    case $1 in
        day-off | day-off-1440 | day-high | day-high-1440 | plume-* | gpu-*) printf 'high\n' ;;
        *) printf 'off\n' ;;
    esac
}

weather_antialiasing() {
    case $1 in
        rock-taa | gpu-*-golden) printf 'taa\n' ;;
        *) printf 'smaa\n' ;;
    esac
}

# The golden light in Home, which is Off unless the player turns it on.
weather_home_light() {
    case $1 in
        gpu-*-golden) printf 'on\n' ;;
        *) printf 'off\n' ;;
    esac
}

# A run's settings file. The gardens' plants move, so they are Off; the steam moves too, and is On
# only where a run pictures the plumes or is timed. The day-off runs have no Clouds line. The timed
# runs turn vsync off, as the other timing walks do: a held-back frame rate would idle the card.
weather_settings() {
    local clouds size
    clouds=$(weather_clouds "$1")
    size=$(weather_size "$1")
    printf 'game.steam = %s\ngame.gardens = off\ngame.gfx_aa = %s\ngame.gfx_home_look = %s\n' \
        "$(weather_steam "$1")" "$(weather_antialiasing "$1")" "$(weather_home_light "$1")"
    [[ -z $clouds ]] || printf 'game.clouds = %s\n' "$clouds"
    [[ $size == "$WEATHER_SIZE" ]] || printf 'display.mode = windowed\ndisplay.size = %s\n' "$size"
    ! weather_traces_frames "$1" || printf 'display.vsync = off\n'
}

# The runs that hold the clouds still use the walk's still flags; the others let them drift.
weather_flags() {
    case $1 in
        rock | rock-taa | day-* | plume-*)
            printf '%s\n' "${walk_still_flags[@]}"
            ;;
        *)
            local flag
            for flag in "${walk_still_flags[@]}"; do
                [[ $flag == --reduce-motion ]] || printf '%s\n' "$flag"
            done
            ;;
    esac
}

# What a run opens: live Home with its own save, or the Rock City preview, which refuses the
# live Home flags.
weather_view_flags() {
    local run=$1 save=$2
    case $run in
        rock | rock-taa) printf '%s\n' --rock-city ;;
        *) printf '%s\n' --home --new --age-seed 1 --home-save "$save" ;;
    esac
}

weather_traces_frames() {
    [[ $1 == gpu-* ]]
}

# The render world's line for a visit's first drawn frame, as a walker regex.
WEATHER_FIRST_DRAWN='Home\sweather:\sfirst\sframe\sdrawn'

# The runs that wait on the start card for Clouds Low or High to draw before their pictures. The
# rock runs picture the clouds too, but have no start card and wait for their first frame in their
# own steps; the timed runs' first picture comes some 20 s later, and they keep one camera path with
# Off.
weather_pictures_clouds() {
    case ${1%-1440} in
        tour | day-clouds-low | day-high | plume-clouds-low | clip)
            return 0
            ;;
        *) return 1 ;;
    esac
}

# The live Home start card, held at tick 1. A run that pictures the clouds also waits for their
# first drawn frame. That line and the card's prompt both come as the loading cover lifts, in
# either order, and the walker's log cursor only moves forward, so it waits twice for either line:
# both waits pass once both lines are logged.
weather_start_card() {
    local view='waitlog:Home\sview:\slive\sHome\sat\stick\s:60'
    local card='Home\s0:\sPromptOpened\(StartCard\)'
    if weather_pictures_clouds "$1"; then
        local either="waitlog:$WEATHER_FIRST_DRAWN|$card:60"
        printf '%s' "$view $either $either"
    else
        printf '%s' "$view waitlog:$card:60"
    fi
}

# The low view and its picture: NOTCHES of the wheel in, the tilt alone, then the turn alone, with
# the pointer at CENTRE.
weather_low_view() {
    local centre=$1 notches=$2 shot=$3
    printf '%s' "at:$centre scroll:$notches $WEATHER_LOW_TILT" \
        " at:$centre $WEATHER_LOW_TURN sleep:1 shot:$shot"
}

# The timed path, windows and names hidden, with the pointer at CENTRE: each view is held and then
# pictured. Every input is a wheel step or a tilt that stops at its limit, so two runs stand in the
# same places even if a frame outlasts a drag's hold; a turn might not (see the low view above).
weather_timed_views() {
    local centre=$1 hold=$WEATHER_VIEW_HOLD
    printf '%s' "at:$centre $hold shot:opening" \
        " scroll:7 $hold shot:at-222m" \
        " scroll:9 $hold shot:at-40m" \
        " scroll:-16 $hold shot:far" \
        " scroll:3 $WEATHER_LOW_TILT $hold shot:low"
}

# From the opening, windows hidden, to the plume and its picture, with the pointer at CENTRE.
weather_plume_view() {
    local centre=$1
    printf '%s' "at:$centre $WEATHER_PLUME_PAN at:$centre scroll:5 $WEATHER_LOW_TILT sleep:4 shot:plume"
}

# The plume from the low view: turned back and out to 970 m, the camera stands over the opening's
# focus again.
weather_plume_after_low_view() {
    local centre=$1
    printf '%s' "at:$centre $WEATHER_LOW_TURN_BACK scroll:-2 $(weather_plume_view "$centre")"
}

weather_steps() {
    local start_card centre hold=$WEATHER_DRAG_HOLD_S
    start_card=$(weather_start_card "$1")
    centre=$(weather_centre "$1")
    local begin='key:Return:0.1 waitlog:Home\s60\shash\s:45'
    local hide_windows='key:F1:0.2 waitlog:Home\swindows:\sHidden$:30'
    # Full daylight, held there for the runs that are set beside each other (above).
    local hold_the_daylight="$begin key:space:0.1 waitlog:Home\\sspeed:\\spaused\$:15"
    local preview='waitlog:Home\sview:\sRock\sCity\sat\stick\s:60'
    case ${1%-1440} in
        tour)
            printf '%s' "$start_card sleep:2 shot:opening sleep:2 shot:opening-later $begin" \
                " at:640:360 drag:2:-240:0:0.5:$hold at:640:360 sleep:1 shot:pan" \
                " drag:2:240:0:0.5:$hold at:640:360 scroll:7 sleep:1 shot:at-222m" \
                ' scroll:9 sleep:1 shot:at-40m' \
                " scroll:-16 sleep:1 drag:3:280:0:0.8:$hold sleep:1 shot:orbit" \
                " at:640:360 drag:3:-280:0:0.8:$hold sleep:1 shot:orbit-back" \
                ' key:F6:0.2 waitlog:Home\ssky\sdisabled:15 sleep:1 shot:weather-off' \
                ' key:F6:0.2 waitlog:Home\ssky\senabled:15 sleep:1 shot:weather-on' \
                " $(weather_low_view "$centre" 3 low)" \
                ' key:F9:0.2 waitlog:Game\sready:60 sleep:1' \
                " key:F9:0.2 waitlog:Home\\sview:\\s:60 waitlog:$WEATHER_FIRST_DRAWN:60 sleep:2 shot:home-again"
            ;;
        rock)
            printf '%s' "$preview waitlog:$WEATHER_FIRST_DRAWN:60 sleep:2 shot:original" \
                ' key:F4:0.2 waitlog:Home\slight\sdawn$:15 sleep:1 shot:dawn' \
                ' key:F4:0.2 waitlog:Home\slight\snight$:15 sleep:1 shot:night' \
                ' key:F4:0.2 waitlog:Home\slight\soriginal$:15 sleep:1 shot:original-again' \
                " $(weather_low_view "$centre" 2 low)"
            ;;
        rock-taa)
            printf '%s' "$preview waitlog:$WEATHER_FIRST_DRAWN:60 sleep:2 shot:original" \
                " $(weather_low_view "$centre" 2 low)"
            ;;
        day-off | day-clouds-low | day-high)
            local held=''
            [[ $1 != day-high ]] || held=' sleep:2 shot:held-a sleep:3 shot:held-b'
            printf '%s' "$start_card$held $hold_the_daylight sleep:1 shot:day-opening" \
                " $(weather_low_view "$centre" 2 day-low) $hide_windows sleep:1 shot:day-edge"
            [[ $(weather_steam "$1") == off ]] || printf ' %s' "$(weather_plume_after_low_view "$centre")"
            ;;
        plume-clouds-low)
            printf '%s' "$start_card $hold_the_daylight $hide_windows $(weather_plume_view "$centre")"
            ;;
        clip)
            printf '%s' "$start_card $begin $(weather_low_view "$centre" 2 clip-start)" \
                " $hide_windows at:$centre $WEATHER_CLIP_TURN at:$centre $WEATHER_CLIP_TURN_BACK" \
                ' sleep:1 shot:clip-end'
            ;;
        gpu-*)
            printf '%s' "$start_card $hold_the_daylight $hide_windows $(weather_timed_views "$centre")"
            ;;
        *) fail "no run named $1" ;;
    esac
}

# The pictures a run's steps take, one per line, in order.
weather_shots() {
    local step
    for step in $(weather_steps "$1"); do
        [[ $step == shot:* ]] && printf '%s\n' "${step#shot:}"
    done
    return 0
}

# The card's graphics and memory clock and its used memory into FILE, twice a second until
# stopped.
weather_card_log=''
weather_record_card() {
    nvidia-smi -i 0 --query-gpu=timestamp,clocks.gr,clocks.mem,memory.used --format=csv,noheader,nounits \
        -lms 500 > "$1" &
    weather_card_log=$!
}

weather_stop_card_log() {
    [ -n "$weather_card_log" ] || return 0
    kill "$weather_card_log" 2>/dev/null || true
    wait "$weather_card_log" 2>/dev/null || true
    weather_card_log=''
}

weather_out() {
    printf '%s/target/playtest/walk-home-weather-%s\n' "$1" "$2"
}

# One launch with this run's settings file, and its own save where the run plays live Home.
weather_launch() {
    local tree=$1 walk=$2 run=$3 out clouds flags=() view=() records=()
    out=$(weather_out "$tree" "$run")
    local settings="$out/data/aetherfall/settings.txt" save="$out/save.ron"
    rm -f -- "$settings" "$save" "$out/game.log" "$out/frames.csv" "$out/card.csv" \
        "$out/home-weather-$run.mp4" "$out/home-weather-$run"-*.png
    mkdir -p -- "$(dirname -- "$settings")"
    clouds=$(weather_clouds "$run")
    (umask 077 && weather_settings "$run" > "$settings")
    mapfile -t flags < <(weather_flags "$run")
    mapfile -t view < <(weather_view_flags "$run" "$save")
    if weather_traces_frames "$run"; then
        records=(-f)
        weather_record_card "$out/card.csv"
    elif [[ $run == clip ]]; then
        records=(-V)
    fi
    printf 'home-weather: %s (Clouds %s) in %s\n' "$run" "${clouds:-unset}" "$out"
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "home-weather-$run" -c "$tree" -b target/playtest/aetherfall -S "$(weather_size "$run")" \
        -r 'Home shown after' "${records[@]}" -i "$(weather_steps "$run")" \
        -- "${flags[@]}" "${view[@]}" ||
        fail "the walker failed for $run in $out"
    weather_stop_card_log
}

# The pictures and logs of the launched runs, judged together; with the gpu-* runs, their costs.
weather_judge() {
    local tree=$1 run shots=()
    shift
    for run in "$@"; do
        shots+=("$run:$(weather_size "$run"):$(weather_clouds "$run"):$(weather_steam "$run")=$(weather_shots "$run" | paste -sd, -)")
    done
    python3 -B - "$tree" "$(dirname "${BASH_SOURCE[0]}")/check_home_frames.py" "${shots[@]}" <<'PY'
import csv
import math
import re
import subprocess
import sys
from datetime import datetime
from pathlib import Path
from statistics import StatisticsError, correlation, fmean, median, pstdev
from typing import NamedTuple

from PIL import Image, ImageChops, ImageFilter, ImageStat

tree, frames_check, *run_shots = sys.argv[1:]
# Every box below is in the pixels of a picture this wide; a larger picture scales it.
BOX_WIDTH = 1280
# The start card covers the middle of the picture; the clouds around it are these boxes.
CLOUD_REGIONS = ((0, 0, 1280, 180), (0, 180, 260, 720), (1020, 180, 1280, 720))
# Identical: no pixel of a cloud region differs by more than this on any channel (PNG is
# lossless; the margin covers the tonemapper's dither, which does not change between frames).
STILL_CHANNEL_NOISE = 2
# A view or light that moved, as walk_city_visit.sh measures it (mean absolute difference over
# the three channels): its bar for a view, and its bar for a light. Not measured on these runs.
VIEW_CHANGE_MEAN_MIN = 5.0
LIGHT_CHANGE_MEAN_MIN = 4.0
# Low and High must change each day picture from Off's in the sky and cloud boxes. A guess, to be
# raised from the first run: the weather is soft.
WEATHER_SHOWS_MEAN_MIN = 0.5
# High and Low march the same clouds at other resolutions and step counts, so they differ only
# where the march draws. A guess, to be raised from the first run.
HIGH_LOW_MEAN_MIN = 0.2
# The render world's line for each visit's first drawn frame, with the weather clock's time then.
# A run with Clouds Low or High logs one a Home visit, of that quality; the tour leaves for the
# battle and comes back.
FIRST_DRAWN = re.compile(r"Home weather: first frame drawn quality=(\w+) clock=([0-9.]+)s")
QUALITY = {"high": "High", "low": "Low"}
HOME_VISITS = {"tour": 2}
# The runs compared with day-off's.
CLOUDY_DAY_RUNS = ("day-clouds-low", "day-high")
SIZE_SUFFIXES = ("", "-1440")
# The march's texel i starts on full pixel scale * i + scale // 2 (home_weather.wesl).
TEXEL_SCALE = {"High": 2, "Low": 4}
# Sky and cloud in the two day views, clear of the windows, the city and the steam's plumes, so
# that the runs with and without the steam can be set side by side there. From the vents and the
# wind, the plumes come no nearer than 189 px (day-opening) and 92 px (day-low).
DOTS_BOXES = {
    "day-opening": ((160, 230, 230, 580), (1180, 210, 1280, 560)),
    "day-low": ((290, 110, 470, 300), (290, 0, 470, 110), (820, 0, 1030, 130), (500, 130, 690, 290)),
}
# day-edge is day-low's view with the windows hidden.
DAY_BOXES = {**DOTS_BOXES, "day-edge": DOTS_BOXES["day-low"]}
DOTS_MAX = 0.25
# The speckle number's square, by the picture's width: as wide on the screen at both sizes, as in
# the study (reports/clouds-smooth-study/study.py).
SPECKLE_WINDOW_PX = {1280: 5, 2560: 9}
# The sky above the city with the windows hidden, in blocks: a block holds clear sky where Off's
# picture and the clouds' share its structure.
SKY_BAND = (0, 0, 1280, 128)
SKY_BLOCK = 16
SKY_SHARED_STRUCTURE_MIN = 0.95
SKY_STRUCTURE_DEVIATION_MIN = 3.0
# What each run must log beside its first frames, and what it must not.
STEAM_DRAWN = "Home steam: on quality=High vents=4"
TAA_DRAWN = "City look TAA pass drawn"
REQUIRED_LINES = {
    "rock": ("City look antialiasing: Smaa",),
    "rock-taa": ("City look antialiasing: Taa", TAA_DRAWN),
}
FORBIDDEN_LINES = {"rock": (TAA_DRAWN,)}
PLAIN_TIMED_RUNS = ("gpu-off", "gpu-low", "gpu-high", "gpu-off-again")
GOLDEN_RUNS = ("gpu-off-golden", "gpu-high-golden")
# A timed run says which light it was timed in: live Home has the city's look, with its TAA, only
# under the golden light.
for run in PLAIN_TIMED_RUNS:
    REQUIRED_LINES[run] = ("Home golden light: Off",)
    FORBIDDEN_LINES[run] = ("Home golden light: On", "City look antialiasing:", TAA_DRAWN)
for run in GOLDEN_RUNS:
    REQUIRED_LINES[run] = ("Home golden light: On", "City look antialiasing: Taa", TAA_DRAWN)
    FORBIDDEN_LINES[run] = ("Home golden light: Off",)
# Where the city is in every timed view, in a picture BOX_WIDTH wide.
CITY_BOX = (320, 280, 960, 520)
# The least mean difference the golden light makes in the city, as walk_home_look.sh holds it. Kept
# stills at noon differ by 26 to 88 of 255 with it on and off, and by 1 to 7 with High clouds alone.
GOLDEN_SHOWS_MEAN_MIN = 3.0
# A still's camera is told by the city's fine detail: the city less its blur, which drops brightness,
# haze and soft cloud. Kept stills of the game share (correlation) 0.98 to 1.00 of it at one camera,
# with clouds drifting and between Clouds Off and High, under 0.05 at another distance (zoom 0.9,
# 0.81 or 1.11), and 0.31 to 0.82 at one camera with the golden light on and off, which turns the
# shadows. The name chips would move it between runs, so F1 hides them.
DETAIL_BLUR_PX = 4
SAME_CAMERA_MIN = 0.6
SAME_CAMERA_ACROSS_LIGHTS_MIN = 0.15
# Each timed run's partner, and the least detail their stills of one view may share.
CAMERA_PARTNERS = {
    "gpu-low": ("gpu-off", SAME_CAMERA_MIN),
    "gpu-high": ("gpu-off", SAME_CAMERA_MIN),
    "gpu-off-again": ("gpu-off", SAME_CAMERA_MIN),
    "gpu-off-golden": ("gpu-off", SAME_CAMERA_ACROSS_LIGHTS_MIN),
    "gpu-high-golden": ("gpu-off-golden", SAME_CAMERA_MIN),
}
# The runs the others are compared with: their own views must differ, or a wheel that did nothing in
# every run would pass.
REFERENCE_RUNS = ("gpu-off", "gpu-off-golden")
# A timed view's frames are those of the VIEW_WINDOW_S that end VIEW_END_BEFORE_STILL_S before its
# still was written: after the camera has come to rest, and before the capture can stall the game.
VIEW_WINDOW_S = 2.5
VIEW_END_BEFORE_STILL_S = 2.0
VIEW_MIN_FRAMES = 20
# A cost is an estimate when the two Off runs of a view are farther apart than this.
OFF_DIFFERENCE_MAX_MS = 0.3
PLAIN_OFF_RUNS = ("gpu-off", "gpu-off-again")


class Cost(NamedTuple):
    """A cost line of each view: what it is of, and the runs it is counted from."""

    title: str
    quality_name: str
    run: str
    off_runs: tuple


COSTS = (
    Cost("Low", "Low", "gpu-low", PLAIN_OFF_RUNS),
    Cost("High", "High", "gpu-high", PLAIN_OFF_RUNS),
    Cost("High, golden light", "High", "gpu-high-golden", ("gpu-off-golden",)),
)
# How far the weather clock must run between the tour's two first drawn frames. The tour's sleeps
# alone between them pass 15 s, so 5 s shows the clock ran without depending on frame timing.
TOUR_CLOCK_MIN_S = 5.0
VIEW_PAIRS = (
    ("opening-later", "pan"), ("pan", "at-222m"), ("at-222m", "at-40m"), ("at-40m", "orbit"), ("orbit", "orbit-back"),
    ("weather-on", "low"),
)
ROCK_VIEW_PAIRS = (("original-again", "low"),)
TAA_VIEW_PAIRS = (("original", "low"),)
LIGHT_PAIRS = (("original", "dawn"), ("dawn", "night"), ("night", "original-again"))
SKY_PAIRS = (("orbit-back", "weather-off"), ("weather-off", "weather-on"))
error_level = re.compile(r"(^|\s)ERROR\s")
game_error = re.compile(
    r"panicked at|wgpu (error|validation error)|device lost|shadererror|rendererror"
    r"|(shader|render(er| pipeline)?)[^:]* (error|failed|failure)"
    r"|(error (processing|compiling|loading)|failed to (process|compile|load)) shader"
    r"|billows volume",
    re.IGNORECASE,
)
# The weather's own warnings: an unknown Clouds value, or weather that cannot draw.
weather_warning = re.compile(r"Home weather: .*(cannot draw|nothing can draw|falls back)")

failures = []


def out(run):
    return Path(tree) / "target/playtest" / f"walk-home-weather-{run}"


def still(run, shot):
    return out(run) / f"home-weather-{run}-{shot}.png"


def picture(run, shot):
    path = still(run, shot)
    with Image.open(path, formats=("PNG",)) as image:
        if image.size != sizes[run]:
            raise ValueError(f"{path}: expected {sizes[run][0]}x{sizes[run][1]}, got {image.size}")
        return image.convert("RGB")


def scaled(box, image):
    factor = image.width // BOX_WIDTH
    return tuple(side * factor for side in box)


def mean_difference(before, after):
    return sum(ImageStat.Stat(ImageChops.difference(before, after)).mean) / 3


def regions(image, boxes=CLOUD_REGIONS):
    return [image.crop(scaled(box, image)) for box in boxes]


def changed_cloud_pixels(before, after):
    total = 0
    for a, b in zip(regions(before), regions(after)):
        red, green, blue = ImageChops.difference(a, b).split()
        largest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
        total += sum(largest.histogram()[STILL_CHANNEL_NOISE + 1:])
    return total


def mean_difference_in(before, after, boxes):
    pairs = list(zip(regions(before, boxes), regions(after, boxes)))
    weights = [a.width * a.height for a, _ in pairs]
    means = [mean_difference(a, b) for a, b in pairs]
    return sum(m * w for m, w in zip(means, weights)) / sum(weights)


def check_log(run):
    log = out(run) / "game.log"
    lines = log.read_text(encoding="utf-8").splitlines()
    for line in lines:
        if error_level.search(line) or game_error.search(line):
            failures.append(f"{run}: an error in {log}: {line}")
        if weather_warning.search(line):
            failures.append(f"{run}: a weather warning in {log}: {line}")
    guard = [line for line in lines if "Home weather: the camera left the clear centre" in line]
    print(f"home-weather: {run}: {len(guard)} region-guard line(s)" + (f": {guard[0]}" if guard else ""))
    return lines


def first_drawn(lines):
    """Each first drawn frame's quality and weather clock, in log order."""
    return [(found[1], float(found[2])) for found in map(FIRST_DRAWN.search, lines) if found]


def check_first_drawn(run, lines):
    drawn = first_drawn(lines)
    qualities = [quality for quality, _ in drawn]
    print(f"home-weather: {run}: first drawn frames {qualities} at clock {[clock for _, clock in drawn]}")
    quality = QUALITY.get(clouds[run])
    visits = HOME_VISITS.get(run, 1) if quality else 0
    if qualities != [quality] * visits:
        expected = f"{visits} of quality {quality}" if quality else "none (Clouds Off)"
        failures.append(f"{run}: expected {expected} '{FIRST_DRAWN.pattern}' line(s), saw {qualities}")


def check_tour_clock(lines):
    clocks = [clock for _, clock in first_drawn(lines)]
    if len(clocks) != 2:
        return
    ran = clocks[1] - clocks[0]
    print(f"home-weather: tour: the weather clock ran {ran:.2f} s between the two visits' first frames")
    if ran < TOUR_CLOCK_MIN_S:
        failures.append(f"tour: the weather clock did not run: {ran:.2f} s < {TOUR_CLOCK_MIN_S} s between the visits")


def check_pairs(run, frames, pairs, minimum, what):
    for before, after in pairs:
        change = mean_difference(frames[before], frames[after])
        print(f"home-weather: {run}: {before} -> {after} mean difference {change:.2f}")
        if change < minimum:
            failures.append(f"{run}: {what} from {before} to {after}: {change:.2f} < {minimum}")


def check_required_lines(run, lines):
    text = "\n".join(lines)
    required = REQUIRED_LINES.get(run, ()) + ((STEAM_DRAWN,) if steam[run] == "high" else ())
    failures.extend(f"{run}: no '{line}' line in its log" for line in required if line not in text)
    failures.extend(f"{run}: a '{line}' line in its log" for line in FORBIDDEN_LINES.get(run, ()) if line in text)


def city(image):
    return image.reduce(image.width // BOX_WIDTH).crop(CITY_BOX)


def city_difference(first, second):
    return mean_difference(city(first), city(second))


def fine_detail(image):
    grey = city(image).convert("L")
    return ImageChops.subtract(grey, grey.filter(ImageFilter.BoxBlur(DETAIL_BLUR_PX)), 1.0, 128).tobytes()


def shared_detail(first, second):
    """The correlation of two stills' fine detail in the city; 0 when one of them has none."""
    try:
        return correlation(fine_detail(first), fine_detail(second))
    except StatisticsError:
        return 0.0


def check_views_differ(pictures, run):
    views = list(pictures[run])
    for before, after in zip(views, views[1:]):
        share = shared_detail(pictures[run][before], pictures[run][after])
        if share >= SAME_CAMERA_MIN:
            failures.append(f"{run}: the camera did not move from {before} to {after}: their city detail shares"
                            f" {share:.2f}")


def check_same_camera(pictures, run, partner, least):
    shares = {view: shared_detail(pictures[partner][view], taken) for view, taken in pictures[run].items()}
    listed = ", ".join(f"{view} {share:.2f}" for view, share in shares.items())
    print(f"home-weather: {run} against {partner}, city detail shared: {listed}")
    for view, share in shares.items():
        if share < least:
            failures.append(f"{run}: {view} is not from {partner}'s camera: their city detail shares"
                            f" {share:.2f} < {least}")


def check_cameras(pictures):
    for run in REFERENCE_RUNS:
        check_views_differ(pictures, run)
    for run, (partner, least) in CAMERA_PARTNERS.items():
        check_same_camera(pictures, run, partner, least)


def check_golden_light(pictures):
    """The log says what was asked for; the stills show that the light was drawn. Off's golden still
    differs from Off's, and High's golden still is nearer to that than to High's."""
    for view, off_golden in pictures["gpu-off-golden"].items():
        lit = city_difference(pictures["gpu-off"][view], off_golden)
        high, high_golden = pictures["gpu-high"][view], pictures["gpu-high-golden"][view]
        to_off, to_high = city_difference(off_golden, high_golden), city_difference(high, high_golden)
        print(f"home-weather: {view}: the golden light changes Off's city by {lit:.2f}; High's golden city"
              f" differs from Off's golden one by {to_off:.2f}, from High's by {to_high:.2f}")
        if lit < GOLDEN_SHOWS_MEAN_MIN:
            failures.append(f"gpu-off-golden: {view} shows no golden light: its city differs from gpu-off's"
                            f" by {lit:.2f} < {GOLDEN_SHOWS_MEAN_MIN}")
        if to_high <= to_off:
            failures.append(f"gpu-high-golden: {view} shows no golden light: its city is no nearer to"
                            f" gpu-off-golden's ({to_off:.2f}) than to gpu-high's ({to_high:.2f})")


def check_day_shows_clouds(pictures, run, off_run):
    for shot, boxes in DAY_BOXES.items():
        shows = mean_difference_in(pictures[off_run][shot], pictures[run][shot], boxes)
        print(f"home-weather: {run}: {shot} against Off in the sky and cloud boxes: mean difference {shows:.2f}")
        if shows < WEATHER_SHOWS_MEAN_MIN:
            failures.append(f"{run}: Clouds {QUALITY[clouds[run]]} drew nothing visible in {shot}:"
                            f" {shows:.2f} < {WEATHER_SHOWS_MEAN_MIN}")


def column_bends(grey):
    """Per inner column, the summed |second difference| along its rows."""
    width, height = grey.size
    pixels = grey.tobytes()
    totals = [0] * (width - 2)
    for start in range(0, width * height, width):
        row = pixels[start : start + width]
        totals = [total + abs(2 * here - left - right)
                  for total, left, here, right in zip(totals, row, row[1:], row[2:])]
    return totals


def woven_along(grey, boxes, scale):
    """How much more the march's own columns bend than the columns between them, as a share of the
    mean bend over the boxes."""
    sums = {True: [0, 0], False: [0, 0]}
    for box in boxes:
        for column, total in enumerate(column_bends(grey.crop(box)), box[0] + 1):
            group = sums[column % scale == scale // 2]
            group[0] += total
            group[1] += box[3] - box[1]
    (own, own_count), (rest, rest_count) = sums[True], sums[False]
    mean = (own + rest) / (own_count + rest_count)
    return (own / own_count - rest / rest_count) / mean if mean else 0.0


def woven_dots(image, boxes, scale):
    """The woven dots of the march in the boxes: the mean of columns and rows."""
    grey = image.convert("L")
    boxes = [scaled(box, image) for box in boxes]
    turned = [(top, left, bottom, right) for left, top, right, bottom in boxes]
    return fmean((woven_along(grey, boxes, scale),
                  woven_along(grey.transpose(Image.Transpose.TRANSPOSE), turned, scale)))


def speckle(image, boxes):
    """The mean distance of the boxes' pixels from the median of the square about each."""
    grey = image.convert("L")
    window = SPECKLE_WINDOW_PX[grey.width]
    reach = window // 2
    total = pixels = 0
    for left, top, right, bottom in (scaled(box, image) for box in boxes):
        wide = (max(left - reach, 0), max(top - reach, 0),
                min(right + reach, grey.width), min(bottom + reach, grey.height))
        around = grey.crop(wide)
        away = ImageChops.difference(around, around.filter(ImageFilter.MedianFilter(window)))
        inner = away.crop((left - wide[0], top - wide[1], right - wide[0], bottom - wide[1]))
        total += ImageStat.Stat(inner).sum[0]
        pixels += inner.width * inner.height
    return total / pixels


def print_speckle(pictures, run):
    for shot, boxes in DOTS_BOXES.items():
        print(f"home-weather: {run}: {shot} speckle {speckle(pictures[run][shot], boxes):.2f}"
              f" (Clouds {QUALITY.get(clouds[run], 'Off')})")


def check_woven_dots(pictures, run):
    for shot, boxes in DOTS_BOXES.items():
        dots = woven_dots(pictures[run][shot], boxes, TEXEL_SCALE[QUALITY[clouds[run]]])
        print(f"home-weather: {run}: {shot} woven dots {dots:+.2f}, at most {DOTS_MAX:+.2f}")
        if dots > DOTS_MAX:
            failures.append(f"{run}: the clouds show woven dots in {shot}: {dots:+.2f} > {DOTS_MAX:+.2f}")


def clear_sky_darkening(off, clouded):
    """For each block of clear sky, how much darker it is than with Clouds Off."""
    off, clouded = off.convert("L"), clouded.convert("L")
    left, top, right, bottom = SKY_BAND
    found = []
    for y in range(top, bottom, SKY_BLOCK):
        for x in range(left, right, SKY_BLOCK):
            box = (x, y, x + SKY_BLOCK, y + SKY_BLOCK)
            plain, behind = (list(image.crop(box).tobytes()) for image in (off, clouded))
            if min(pstdev(plain), pstdev(behind)) < SKY_STRUCTURE_DEVIATION_MIN:
                continue
            if correlation(plain, behind) >= SKY_SHARED_STRUCTURE_MIN:
                found.append(fmean(plain) - fmean(behind))
    return found


def print_sky_darkening(pictures, run):
    found = clear_sky_darkening(pictures["day-off"]["day-edge"], pictures[run]["day-edge"])
    if not found:
        print(f"home-weather: {run}: the sky's darkening is unknown, no clear sky found")
        return
    print(f"home-weather: {run}: the clear sky is {fmean(found):.1f} of 255 darker than with Clouds Off"
          f" (mean over {len(found)} blocks)")


def check_clip():
    path = out("clip") / "home-weather-clip.mp4"
    if not path.is_file() or not path.stat().st_size:
        failures.append(f"clip: no video at {path}")


# The card's clock, which follows the load. Nothing from here to the next run of this walk's own
# names knows the walk: a shared tools/gpu_timing.py can take it as it stands.
NOMINAL_BOOST_MHZ = 2572  # the card's nominal boost, the one clock times are converted to
CLOCK_SPREAD_MAX = 0.03


class CardSample(NamedTuple):
    taken_s: float
    graphics_mhz: int
    memory_mhz: int
    used_mib: int


class CardClock(NamedTuple):
    graphics_mhz: float
    memory_mhz: float


def card_samples(path):
    """Each whole line that nvidia-smi wrote for timestamp,clocks.gr,clocks.mem,memory.used as
    csv,noheader,nounits; none without the file."""
    if not path.is_file():
        return []
    samples = []
    for line in path.read_text().splitlines(keepends=True):
        fields = [field.strip() for field in line.split(",")]
        if len(fields) == 4 and line.endswith("\n") and all(field.isdigit() for field in fields[1:]):
            taken = datetime.strptime(fields[0], "%Y/%m/%d %H:%M:%S.%f").timestamp()
            samples.append(CardSample(taken, *map(int, fields[1:])))
    return samples


def card_clock(samples, seconds):
    """The median clocks of the samples of a span; None with fewer than a sample a second."""
    if len(samples) < max(1, math.floor(seconds)):
        return None
    return CardClock(median(s.graphics_mhz for s in samples), median(s.memory_mhz for s in samples))


def at_nominal_clock(ms, clock):
    return ms * clock.graphics_mhz / NOMINAL_BOOST_MHZ


def unlike_clocks(clocks):
    """Why times taken at these clocks, by run name, cannot be compared; None when they can."""
    missing = [name for name, clock in clocks.items() if clock is None]
    if missing:
        return f"fewer than one clock sample a second in {', '.join(missing)}"
    graphics = [clock.graphics_mhz for clock in clocks.values()]
    if round(max(graphics) / min(graphics) - 1, 6) > CLOCK_SPREAD_MAX:
        listed = ", ".join(f"{name} {clock.graphics_mhz:.0f} MHz" for name, clock in clocks.items())
        return f"the graphics clocks lie more than {CLOCK_SPREAD_MAX:.0%} apart: {listed}"
    if len({clock.memory_mhz for clock in clocks.values()}) > 1:
        listed = ", ".join(f"{name} {clock.memory_mhz:.0f} MHz" for name, clock in clocks.items())
        return f"the memory clock changed its step: {listed}"
    return None


# This walk's own again.
class TimedView(NamedTuple):
    median_ms: float
    card: list  # the card's samples over the view's frames


def timed_views(run, views):
    """Each view's GPU time and card samples, by view; a view with too few frames is left out."""
    path = out(run) / "frames.csv"
    report = subprocess.run([sys.executable, "-B", frames_check, str(path)], capture_output=True, text=True)
    print((report.stdout or report.stderr).strip())
    if report.returncode != 0:
        failures.append(f"{run}: the frame trace {path} failed its check")
        return {}
    with path.open(encoding="utf-8", newline="") as trace:
        rows = list(csv.DictReader(trace))
    # The game writes the trace's last row as it quits, so the file's time places its seconds.
    start_s = path.stat().st_mtime - float(rows[-1]["elapsed_s"])
    frames = [(start_s + float(row["elapsed_s"]), float(row["gpu_ms"])) for row in rows if row["gpu_ms"]]
    samples = card_samples(out(run) / "card.csv")
    found = {}
    for view in views:
        last_s = still(run, view).stat().st_mtime - VIEW_END_BEFORE_STILL_S
        first_s = last_s - VIEW_WINDOW_S
        times = [ms for taken_s, ms in frames if first_s <= taken_s <= last_s]
        if len(times) < VIEW_MIN_FRAMES:
            failures.append(f"{run}: {view} has {len(times)} frames with a GPU time, fewer than {VIEW_MIN_FRAMES}")
            continue
        found[view] = TimedView(median(times), [s for s in samples if first_s <= s.taken_s <= last_s])
    return found


def over_off(value, off_values):
    # Rounded so that a value on a limit is not moved past it by float arithmetic.
    return round(value - fmean(off_values), 6) + 0.0


def clock_range(samples):
    if not samples:
        return "not sampled"
    graphics = [s.graphics_mhz for s in samples]
    return f"{min(graphics)}/{median(graphics):.0f}/{max(graphics)}"


def card_memory(quality_name, samples, off_samples):
    if not samples or not off_samples:
        return "card memory not sampled"
    used, off_used = (median(s.used_mib for s in found) for found in (samples, off_samples))
    return (f"card memory Off {off_used:.0f} MiB, {quality_name} {used:.0f} MiB, difference {used - off_used:+.0f} MiB"
            " (whole card, other programs included)")


def cost_line(cost, view, offs):
    """One view's cost of a quality over the Off runs, which are by run name."""
    off_ms = [off.median_ms for off in offs.values()]
    clocks = {run: card_clock(found.card, VIEW_WINDOW_S) for run, found in {**offs, cost.run: view}.items()}
    reasons = [reason] if (reason := unlike_clocks(clocks)) else []
    apart = round(max(off_ms) - min(off_ms), 6)
    if apart > OFF_DIFFERENCE_MAX_MS:
        reasons.append(f"the two Off runs are {apart:.2f} ms apart, more than {OFF_DIFFERENCE_MAX_MS} ms")
    word = f"estimate ({'; '.join(reasons)})" if reasons else "measured"
    if len(offs) == 1:
        word += ", one Off run"
    if None in clocks.values():
        at_one_clock = "no cost at one clock"
    else:
        converted = over_off(at_nominal_clock(view.median_ms, clocks[cost.run]),
                             [at_nominal_clock(off.median_ms, clocks[run]) for run, off in offs.items()])
        at_one_clock = f"cost at {NOMINAL_BOOST_MHZ} MHz {converted:.2f} ms"
    off_samples = [sample for off in offs.values() for sample in off.card]
    return (f"Off {fmean(off_ms):.2f} ms, {cost.quality_name} {view.median_ms:.2f} ms,"
            f" cost {over_off(view.median_ms, off_ms):.2f} ms, {word}; graphics clock MHz lowest/median/highest:"
            f" Off {clock_range(off_samples)}, {cost.quality_name} {clock_range(view.card)}; {at_one_clock};"
            f" {card_memory(cost.quality_name, view.card, off_samples)}")


def broken(runs):
    """Those of the runs that the walk has a failure for."""
    return [run for run in runs if any(failure.startswith(f"{run}: ") for failure in failures)]


def print_costs(views):
    """A line for each view and quality. A cost from a broken run would be a lie: none is printed."""
    timed_runs = dict.fromkeys(run for cost in COSTS for run in (*cost.off_runs, cost.run))
    timed = {run: timed_views(run, views) for run in timed_runs}
    for cost in COSTS:
        spoilt = broken((cost.run, *cost.off_runs))
        if spoilt:
            print(f"home-weather: cost of {cost.title} not printed: {', '.join(spoilt)} broken")
            continue
        for view in views:
            line = cost_line(cost, timed[cost.run][view], {run: timed[run][view] for run in cost.off_runs})
            print(f"home-weather: cost {view}, {cost.title}: {line}")


try:
    shots, sizes, clouds, steam = {}, {}, {}, {}
    for entry in run_shots:
        head, names = entry.split("=", 1)
        run, size, setting, steam[run] = head.split(":")
        clouds[run] = setting
        sizes[run] = tuple(int(side) for side in size.split("x"))
        shots[run] = names
    pictures = {run: {shot: picture(run, shot) for shot in names.split(",") if shot} for run, names in shots.items()}
    logs = {run: check_log(run) for run in shots}
    for run, lines in logs.items():
        check_first_drawn(run, lines)
        check_required_lines(run, lines)

    tour = pictures["tour"]
    check_pairs("tour", tour, VIEW_PAIRS, VIEW_CHANGE_MEAN_MIN, "the view did not move")
    check_pairs("tour", tour, SKY_PAIRS, LIGHT_CHANGE_MEAN_MIN, "F6 did not change the sky")
    drift = changed_cloud_pixels(tour["opening"], tour["opening-later"])
    print(f"home-weather: tour: the clouds drifted over {drift} cloud-region pixels in 2 s on the start card")
    if not drift:
        failures.append("tour: the clouds did not drift in 2 s while the clock ran")
    check_tour_clock(logs["tour"])
    check_pairs("rock", pictures["rock"], LIGHT_PAIRS, LIGHT_CHANGE_MEAN_MIN, "F4 did not change the light")
    check_pairs("rock", pictures["rock"], ROCK_VIEW_PAIRS, VIEW_CHANGE_MEAN_MIN, "the view did not move")
    check_pairs("rock-taa", pictures["rock-taa"], TAA_VIEW_PAIRS, VIEW_CHANGE_MEAN_MIN, "the view did not move")
    views = [line for line in logs["tour"] if re.search(r"Home view: .* at tick \d+", line)]
    if (len(views) != 2 or "Home view: live Home" not in views[0]
            or not any("Game ready" in line for line in logs["tour"])):
        failures.append(f"tour: expected live Home, the battle and Home again, saw {views}")

    held = changed_cloud_pixels(pictures["day-high"]["held-a"], pictures["day-high"]["held-b"])
    print(f"home-weather: day-high: {held} pixels changed around the start card in 3 s under Reduce Motion")
    if held:
        failures.append(f"day-high: Reduce Motion did not hold the clouds: {held} pixels changed")

    high, low = (pictures[run]["day-opening"] for run in ("day-high", "day-clouds-low"))
    march = mean_difference_in(high, low, DOTS_BOXES["day-opening"])
    print(f"home-weather: Clouds High against Low in day-opening's boxes: mean difference {march:.2f}")
    if march < HIGH_LOW_MEAN_MIN:
        failures.append(f"day-clouds-low: High and Low look alike (a march that draws nothing is one possible cause):"
                        f" {march:.2f} < {HIGH_LOW_MEAN_MIN}")

    for suffix in SIZE_SUFFIXES:
        for run in ("day-off", *CLOUDY_DAY_RUNS):
            print_speckle(pictures, run + suffix)
        for run in CLOUDY_DAY_RUNS:
            check_day_shows_clouds(pictures, run + suffix, "day-off" + suffix)
            check_woven_dots(pictures, run + suffix)
    for run in CLOUDY_DAY_RUNS:
        print_sky_darkening(pictures, run)
    check_clip()

    if "gpu-off" in shots:
        check_cameras(pictures)
        check_golden_light(pictures)
        print_costs(shots["gpu-off"].split(","))
except (OSError, ValueError, KeyError) as error:
    failures.append(str(error))

if failures:
    sys.exit("home-weather: " + "\nhome-weather: ".join(failures))
PY
}

main() {
    [ "$#" -eq 0 ] || fail 'the weather walk takes no arguments'
    local tree walk run runs=()
    tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
    [ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -n "${PWQ_OUT:-}" ] || fail 'run this walk grouped, through pwq verify'
    cd "$tree"
    [ -x "$tree/target/playtest/aetherfall" ] || fail "expected the queued binary at $tree/target/playtest/aetherfall"
    walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    [ -x "$walk" ] || fail "the DF walker is unavailable at $walk"
    trap weather_stop_card_log EXIT
    mapfile -t runs < <(weather_selected_runs)
    if ! weather_has_the_gpu_alone; then
        printf 'home-weather: no costs, other walks may share the GPU (PWQ_WALK_SLOTS=%s); run this walk alone to have them\n' \
            "${PWQ_WALK_SLOTS:-unset}"
    fi
    for run in "${runs[@]}"; do
        weather_launch "$tree" "$walk" "$run"
    done
    weather_judge "$tree" "${runs[@]}"
    printf '%s\n' 'home-weather: live Home ran with Clouds High, Low and Off; F6, the zooms, the orbit and F9 out and back held.' \
        'home-weather: F4 changed the light in the Rock City preview; that does not show the march drew there.' \
        'home-weather: the march drew (first frames logged, High differs from Low); the clouds drifted, Reduce Motion held them;' \
        'home-weather: the default drew no clouds; no woven dots in the day pictures of Low and High. That check sees one' \
        'home-weather: fault only, dots on the march'\''s own columns and rows: the speckle numbers are printed, not judged.' \
        'home-weather: Open the pictures to judge the look. Compare day-off, day-clouds-low and day-high (day-opening,' \
        'home-weather: day-low, day-edge) and the plumes (plume in day-off, plume-clouds-low and day-high), each also at' \
        'home-weather: 2560x1440 (*-1440); rock and rock-taa set SMAA beside TAA; the clip shows the clouds in motion' \
        'home-weather: (walk-home-weather-clip/home-weather-clip.mp4).' \
        'home-weather: Clouds also turn HDR on, which recolours the sky and water; the low views may be a few px apart.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# Live Home look walk (LOOK-02 step 1): live Home with its sky at 2560x1440, the owner's size, once
# with game.gfx_home_look on and once with it off, under the same names for comparison. The views run
# shoots six views at noon, windows and names hidden, then runs the clock and shoots the street and
# the canal again at dusk and at night. The hours run shoots the opening view at noon, dusk and night,
# and goes to Rock City with F3 and back. pwq verify supplies the playtest binary and runs this walk
# grouped. The pictures are judged by eye: the walk proves only where, when and with which setting
# each was taken, that the setting clearly changes every live Home picture and leaves Rock City the
# same with it on and off (not the same as in an earlier build), and that Rock City is not live
# Home's noon. What the look costs is measured by tools/speed/look.sh.
#
# The two drags to the Weigh House rest 0.2 s after the press and before the release: the game drops
# the motion of the frame that presses or releases a button, and beside other games a frame is long.
# So the pictures with the setting on and off share a camera without the card to the walk alone.
set -eu
export LC_ALL=C
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"

fail() {
    printf 'home-look: %s\n' "$*" >&2
    exit 1
}

# The hash of the saved Month the walk loads.
digest=43696610d6c33818

# Checks the grouped verify and sets the checkout, the walker and the saved Month.
look_setup() {
    tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
    # An ungrouped walker would add a --continue and a save of its own.
    [ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -n "${PWQ_OUT:-}" ] || fail 'run this walk grouped, through pwq verify'
    cd "$tree"
    walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    # Noon of day 8 (tick 1800) with no prompt open. It loads paused.
    fixture="$tree/data/home/saves/board_day8.ron"
}

# Waits for a whole game line. A step cannot hold a space.
wait_for() {
    steps+=" waitlog:(?:^|:\s)${1// /\\s}\$:60"
}

# The loaded Month with its city, then F1 and L: the windows and the names away.
open_the_bare_table() {
    steps=''
    wait_for "Home view: live Home at tick 1800 hash $digest"
    wait_for 'Home: new city ready'
    steps+=' at:960:540 key:F1:0.2'
    wait_for 'Home windows: Hidden'
    steps+=' key:L:0.2'
    wait_for 'City names: Hidden'
}

run_the_clock() {
    steps+=' key:minus:0.1'
    wait_for 'Home speed: 1x'
}

pause_the_clock() {
    steps+=' key:space:0.1'
    wait_for 'Home speed: paused'
}

# F3 logs the tick it was pressed at, which dates the shot before it.
to_rock_city() {
    steps+=' key:F3:0.2 waitlog:Home\sview:\sRock\sCity\sat\stick\s:15'
}

to_live_home() {
    steps+=' key:F3:0.2 waitlog:Home\sview:\slive\sHome\sat\stick\s:15'
}

# Tick 1860 is dusk's first (tick of day 180); 2 s on, at 4 ticks a second, the sun is fading.
run_to_dusk() {
    run_the_clock
    steps+=' waitlog:Home\s1860\shash\s:60 sleep:2'
    pause_the_clock
}

# 24 more ticks: past tick of day 200, from where the night stands still.
run_to_night() {
    run_the_clock
    steps+=' sleep:6'
    pause_the_clock
}

# F3 and straight back, only so that the log dates the pictures before it.
date_the_pictures() {
    to_rock_city
    to_live_home
}

fly_to_the_canal() {
    steps+=' key:KP_5:0.2'
    wait_for 'Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40'
    steps+=' sleep:2'
}

# The House street stop keeps the tilt it is flown to with: the canal's 30 degrees, at every hour.
fly_to_the_house_street() {
    steps+=' key:KP_Multiply:0.2'
    wait_for 'Home arrived street_e x=138 y=-183 distance=40'
    steps+=' sleep:2'
}

open_the_bare_table
# Paving: the street_ne stop, 40 m at the zoom's own 60 degrees.
steps+=' key:KP_Divide:0.2'
wait_for 'Home arrived street_ne x=120 y=-223 distance=40'
steps+=' sleep:2 shot:paving'
# The Weigh House's south front, up its great stair to the doors: Table (0, 30) at 61 m and 25
# degrees. From the street_ne stop: 14 notches out (764 m), a middle drag that lays the focus there
# (0.001 of the distance a pixel), 12 notches in, and a right drag 35 degrees down (0.004 rad a
# pixel).
steps+=' at:1280:720 scroll:-14 sleep:1 drag:2:157:-331:1:0.2 at:1280:720 scroll:12 sleep:1'
steps+=' drag:3:0:-153:0.5:0.2 sleep:2 shot:weigh-house'
steps+=' key:semicolon:0.2'
wait_for 'Home arrived building id=site-18-east-exchange tier=detail yaw=0 pitch=50 x=368 y=31 distance=40'
steps+=' sleep:2 shot:roof key:apostrophe:0.2'
wait_for 'Home arrived building id=garden-04-south-loggia tier=detail yaw=0 pitch=35 x=-90 y=314 distance=40'
steps+=' sleep:2 shot:garden'
fly_to_the_canal
steps+=' shot:canal-edge'
fly_to_the_house_street
steps+=' shot:house-street'
run_to_dusk
steps+=' sleep:1 shot:house-street-dusk'
fly_to_the_canal
steps+=' shot:canal-edge-dusk'
date_the_pictures
run_to_night
steps+=' sleep:1 shot:canal-edge-night'
fly_to_the_house_street
steps+=' shot:house-street-night'
date_the_pictures
views=$steps

open_the_bare_table
steps+=' sleep:2 shot:noon'
run_to_dusk
steps+=' sleep:1 shot:dusk'
date_the_pictures
run_to_night
steps+=' sleep:1 shot:night'
to_rock_city
steps+=' sleep:2 shot:rock-city'
to_live_home
steps+=' sleep:1 shot:night-again'
hours=$steps

# A launch's folder with its settings and its own copy of the saved Month. SMAA with the golden
# light on and off, stored here, so the default does not matter: under TAA no two stills of one
# view are alike. Gardens Off: Ultra, the default, plants over the stone whose light is compared.
prepare_visit() {
    local golden_light=$2
    tag=$1
    out="$tree/target/playtest/walk-$tag"
    save="$out/scratch/board_day8.ron"
    mkdir -p -- "$out/scratch" "$out/data/aetherfall"
    rm -f -- "$out/game.log" "$out/$tag"-*.png
    cp -- "$fixture" "$save"
    printf '%s\n' 'display.mode = windowed' 'display.size = 2560x1440' 'display.vsync = off' \
        'game.gfx_aa = smaa' "game.gfx_home_look = $golden_light" 'game.gardens = off' \
        >"$out/data/aetherfall/settings.txt"
}

# play_visit INPUTS [WALKER OPTION...]: the prepared launch.
play_visit() {
    local inputs=$1
    shift
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 2560x1440 -T 600 "$@" \
        -r 'Home shown after' -i "$inputs" \
        -- "${walk_still_flags[@]}" --home --continue --home-save "$save" || fail 'Dark Factory walk failed'
}

# look_judge NAME: the logs and the pictures of the four launches, in the folders walk-NAME-*.
look_judge() {
    python3 -B - "$tree/target/playtest" "$1" <<'PY' || fail 'unexpected evidence'
from pathlib import Path
import re
from statistics import mean
import sys

from PIL import Image, ImageChops, ImageStat

TICKS_PER_DAY = 240
DUSK_FADING = range(181, 200)
NIGHT = range(200, TICKS_PER_DAY)
# Mean channel difference, of 255, from which two pictures count as differently lit. Not yet
# measured at night: by an offline estimate the lit and shaded surfaces differ by 15 to 30 there,
# as the moonlight is blue and the plain sun white.
LIT_DIFFERENTLY = 3.0
NOON_VIEWS = ("paving", "weigh-house", "roof", "garden", "canal-edge", "house-street")
DUSK_VIEWS = ("house-street-dusk", "canal-edge-dusk")
NIGHT_VIEWS = ("canal-edge-night", "house-street-night")


def read_log(out):
    log = out / "game.log"
    text = log.read_text(errors="replace")
    bad = re.search(r"(?-i:\bERROR\b)|panicked at", text)
    if bad:
        sys.exit(f"{log}: unexpected {bad[0]}")
    if not re.search(r"(?:^|: )Agent playtest quit shortcut: F12$", text, re.M):
        sys.exit(f"{log}: missing F12 quit contract")
    return text


def check_pictures(out, tag, shots):
    """The pictures of one launch by name, each there, 2560x1440, not blank and not repeated."""
    pictures = {}
    for shot in shots:
        path = out / f"{tag}-{shot}.png"
        if not path.is_file():
            sys.exit(f"Missing picture {path}")
        with Image.open(path, formats=("PNG",)) as image:
            if image.size != (2560, 1440):
                sys.exit(f"Wrong picture size at {path}")
            rgb = image.convert("RGB")
        if rgb.getcolors(1) or rgb in pictures.values():
            sys.exit(f"Blank or repeated picture at {path}")
        pictures[shot] = rgb
    return pictures


def read_run(playtest, run, setting):
    tag = f"{name}-{run}-{setting}"
    out = playtest / f"walk-{tag}"
    text = read_log(out)
    if not re.search(rf"(?:^|: )Home golden light: {setting.title()}$", text, re.M):
        sys.exit(f"{out}: the game did not read the setting {setting}")
    return out, tag, text


def check_hour_ticks(out, text):
    """The ticks F3 was pressed at after the dusk and after the night pictures."""
    ticks = [int(tick) for tick in re.findall(r"Home view: Rock City at tick (\d+) hash", text)]
    if len(ticks) != 2:
        sys.exit(f"{out}: expected F3 at dusk and at night, saw ticks {ticks}")
    dusk, night = ticks
    if dusk % TICKS_PER_DAY not in DUSK_FADING:
        sys.exit(f"The dusk picture was taken at tick {dusk}, outside the fade of dusk")
    if night % TICKS_PER_DAY not in NIGHT:
        sys.exit(f"The night picture was taken at tick {night}, outside the night")
    return dusk, night


def check_views(playtest, setting):
    out, tag, text = read_run(playtest, "views", setting)
    check_hour_ticks(out, text)
    return check_pictures(out, tag, NOON_VIEWS + DUSK_VIEWS + NIGHT_VIEWS)


def check_hours(playtest, setting):
    out, tag, text = read_run(playtest, "hours", setting)
    dusk, night = check_hour_ticks(out, text)
    pictures = check_pictures(out, tag, ("noon", "dusk", "night", "rock-city"))
    # The night-again picture repeats the night picture after F3, pixel for pixel or nearly.
    pictures.update(check_pictures(out, tag, ("night-again",)))
    check_rock_city_is_not_noon(pictures, setting)
    print(f"home-look {setting}: dusk at tick {dusk}, night at tick {night}")
    return pictures


def difference_of(first, second):
    return mean(ImageStat.Stat(ImageChops.difference(first, second)).mean)


def check_rock_city_is_not_noon(pictures, setting):
    if difference_of(pictures["rock-city"], pictures["noon"]) < LIT_DIFFERENTLY:
        sys.exit(f"Rock City looks like live Home's noon with the setting {setting}")


def check_the_setting_shows(run, on, off):
    for shot in on:
        difference = difference_of(on[shot], off[shot])
        print(f"home-look {run} {shot}: on and off differ by {difference:.2f}")
        is_lit_differently = difference >= LIT_DIFFERENTLY
        # The Rock City view carries the look with either setting.
        if shot == "rock-city" and is_lit_differently:
            sys.exit(f"The setting changes the {run} picture {shot}")
        if shot != "rock-city" and not is_lit_differently:
            sys.exit(f"The {run} picture {shot} looks the same with the setting on and off")


playtest, name = Path(sys.argv[1]), sys.argv[2]
for run, check in (("views", check_views), ("hours", check_hours)):
    check_the_setting_shows(run, check(playtest, "on"), check(playtest, "off"))
print(f"home-look: judge the pictures by eye in the walk-{name}-* folders of {playtest}. "
      "Compare each on picture with its off picture; night-again must look like night.")
PY
}

# The launches, each as RUN SETTING: RUN names its inputs, views or hours.
look_visits=('views on' 'hours on' 'views off' 'hours off')

main() {
    [ "$#" -eq 0 ] || fail 'the look walk takes no arguments'
    local visit run golden_light
    look_setup
    for visit in "${look_visits[@]}"; do
        read -r run golden_light <<<"$visit"
        prepare_visit "home-look-$run-$golden_light" "$golden_light"
        play_visit "${!run}"
    done
    look_judge home-look
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

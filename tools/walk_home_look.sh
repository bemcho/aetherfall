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
# A fifth visit, golden light off, proves the Sun shadows row: it shoots the opening view and the
# House street at noon and at night, switching the row by keys in Settings between them. The walk
# proves that the row changes each view and darkens part of it, that Off after On is Off as before and
# that Off is stored. It shows Settings before the first Apply. How the shadows look is judged by eye.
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
digest=ff1ac78a6bc92b18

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
    steps+=' key:0:0.1'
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

click_at() {
    steps+=" at:$1 drag:1:0:0:0.1 sleep:0.5"
}

# Settings' places at 2560x1440, computed and not seen at this size; the walks that click here were
# measured at 1280x720. The Pause menu is centred and Settings, its fifth row, is about 107 px under
# the middle (walk_home_news_europe.sh). Settings' window is 560 px wide and starts 73 px down
# (ui_theme/template_surfaces.rs): the tabs are centred at 114, the Game tab 150 px right of the
# middle.
pause_settings=1280:827
game_tab=1430:114
# The Game tab opens on its first row. Sun shadows is this many rows under it.
sun_shadows_row=1

# press_in_settings KEY TIMES
press_in_settings() {
    local press
    for ((press = 0; press < $2; press++)); do
        steps+=" key:$1:0.1 sleep:0.2"
    done
}

# step_the_sun_shadows_row_to CHOICE: opens Pause's Settings and steps the Sun shadows row from the
# other one of On and Off to CHOICE. The row is Recorded, Live (which the game logs as On), Off:
# Right steps from Live to Off and Left steps back. Right from Off would come round to Recorded.
step_the_sun_shadows_row_to() {
    local key
    case $1 in
        On) key=Left ;;
        Off) key=Right ;;
        *) fail "the walk does not step Sun shadows to $1" ;;
    esac
    steps+=' key:Escape:0.1 sleep:0.5'
    click_at "$pause_settings"
    click_at "$game_tab"
    press_in_settings Down "$sun_shadows_row"
    press_in_settings "$key" 1
}

# Applies the stepped row and returns to the game. $1 is the choice the game must then log, On or Off.
apply_the_sun_shadows() {
    # Up past the rows above wraps to Back and reaches Apply, however many rows stand below.
    press_in_settings Up $((sun_shadows_row + 2))
    steps+=' key:Return:0.1 sleep:0.5'
    wait_for "Home sun shadows: $1"
    steps+=' key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5'
}

switch_the_sun_shadows_to() {
    step_the_sun_shadows_row_to "$1"
    apply_the_sun_shadows "$1"
}

# A picture with the pointer in a corner, away from anything that could light or explain itself,
# and after time for a switched light to be drawn in full.
shoot_with_the_pointer_away() {
    steps+=" at:0:0 sleep:4 shot:$1"
}

# No key flies back to the opening view. F9 to the battle and back spawns Home anew on it, with the
# Month, its clock and the hidden windows and names as they were.
return_to_the_opening_view() {
    steps+=' key:F9:0.2 waitlog:(?:^|:\s)Battle\sshown\safter\s[0-9]+\sms$:60 sleep:1'
    steps+=' key:F9:0.2 waitlog:(?:^|:\s)Home\sshown\safter\s[0-9]+\sms$:60 sleep:2'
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
# Like walk_city_visit.sh, allow the uncovered F3 preview to finish drawing roofs.
steps+=' sleep:8 shot:rock-city'
to_live_home
steps+=' sleep:1 shot:night-again'
hours=$steps

# The row is stored Off and each switch is waited for, so every picture's setting is known.
open_the_bare_table
shoot_with_the_pointer_away opening-off
# A wrong row logs nothing: this picture of Settings, before Apply, shows the row the keys stepped.
step_the_sun_shadows_row_to On
steps+=' shot:settings-row'
apply_the_sun_shadows On
shoot_with_the_pointer_away opening-on
fly_to_the_house_street
shoot_with_the_pointer_away close-on
switch_the_sun_shadows_to Off
shoot_with_the_pointer_away close-off
switch_the_sun_shadows_to On
run_to_dusk
run_to_night
date_the_pictures
shoot_with_the_pointer_away close-on-night
switch_the_sun_shadows_to Off
shoot_with_the_pointer_away close-off-night
switch_the_sun_shadows_to On
switch_the_sun_shadows_to Off
shoot_with_the_pointer_away close-off-again-night
return_to_the_opening_view
shoot_with_the_pointer_away opening-off-night
switch_the_sun_shadows_to On
shoot_with_the_pointer_away opening-on-night
switch_the_sun_shadows_to Off
shoot_with_the_pointer_away opening-off-again-night
# The same tick as before the first night picture: the clock stood still through all of them.
date_the_pictures
shadows=$steps

# A launch's folder with its settings and its own copy of the saved Month. SMAA with the golden
# light on and off, stored here, so the default does not matter: under TAA no two stills of one
# view are alike. Gardens Off, whatever the default: plants would cover the stone.
# Sun shadows Off: the views and hours runs compare golden light with the flat light they were
# written for, and the shadows run switches the row itself. tools/speed/look.sh launches through
# here too, so its figures are against that flat light.
prepare_visit() {
    local golden_light=$2
    tag=$1
    out="$tree/target/playtest/walk-$tag"
    save="$out/scratch/board_day8.ron"
    mkdir -p -- "$out/scratch" "$out/data/aetherfall"
    rm -f -- "$out/game.log" "$out/$tag"-*.png
    cp -- "$fixture" "$save"
    walk_settings 'display.mode = windowed' 'display.size = 2560x1440' 'display.vsync = off' \
        'game.gfx_aa = smaa' "game.gfx_home_look = $golden_light" 'game.gardens = off' \
        'game.gfx_sun_shadows = off' >"$out/data/aetherfall/settings.txt"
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

# look_judge NAME: the logs and the pictures of the four golden light launches, in walk-NAME-*.
look_judge() {
    judge_evidence "$1" golden-light
}

# shadows_judge NAME: the log, the settings file and the pictures in walk-NAME-shadows-off.
shadows_judge() {
    judge_evidence "$1" sun-shadows
}

judge_evidence() {
    python3 -B - "$tree/target/playtest" "$1" "$2" <<'PY' || fail 'unexpected evidence'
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
SHADOW_VIEWS = ("opening-off", "opening-on", "close-on", "close-off", "close-on-night",
                "close-off-night", "opening-off-night", "opening-on-night")
SHADOW_VIEWS_AGAIN = ("close-off-again-night", "opening-off-again-night")
OFF_AND_ON = (("opening-off", "opening-on"), ("close-off", "close-on"),
              ("opening-off-night", "opening-on-night"), ("close-off-night", "close-on-night"))
OFF_BEFORE_AND_AFTER = (("close-off-night", "close-off-again-night"),
                        ("opening-off-night", "opening-off-again-night"))
# Mean channel difference, of 255, from which the Sun shadows row shows. It proves no shadow: the row
# also raises the fill light in the shade, and more fill alone exceeds this.
SHADOWS_SHOW = 1.0
# More fill only lightens, so a shadow is what is darker with On: SHADOWED_PERCENT of the pixels, each
# by DARKER_BY grey levels or more. Measured on 2560x1440 film pictures of reports/sun-shadows,
# 22/12/2026:
#   more fill alone, 7 pairs (night 80 to 128 cd/m2, noon 80 to 400): 0.00 % (mean 1.69 to 13.81)
#   finished shadows, noon, dusk and night at 60, 170 and 970 m:       7.85 to 13.38 %
#   lowest of any shadow pair (trials, a garden bed at noon, 40 m):    0.90 %
# The House street at 40 m, which the walk shoots, is not measured.
DARKER_BY = 4
SHADOWED_PERCENT = 0.5
# The most two stills may differ and be the same: one camera, a held clock and Reduce Motion, the
# bar of walk_home_steam.sh. LIT_DIFFERENTLY would let half a shadow pass.
SAME_PICTURE = 0.5
# The stored Off at the start, then every switch of the shadows run.
SHADOW_SWITCHES = ["Off"] + ["On", "Off"] * 4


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
    if not re.search(r"(?:^|: )Home sun shadows: Off$", text, re.M):
        sys.exit(f"{out}: the game did not read the sun shadows Off")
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


def darker_percent(off, on):
    """The share of the pixels, in percent, that On darkens by DARKER_BY grey levels or more."""
    darkening = ImageChops.subtract(off.convert("L"), on.convert("L")).histogram()
    return 100 * sum(darkening[DARKER_BY:]) / sum(darkening)


def check_shadow_switches(out, text):
    switches = re.findall(r"Home sun shadows: (Recorded|On|Off)$", text, re.M)
    if switches != SHADOW_SWITCHES:
        sys.exit(f"{out}: the Sun shadows row did not switch as asked: {switches}")
    settings = (out / "data/aetherfall/settings.txt").read_text().splitlines()
    if "game.gfx_sun_shadows = off" not in settings:
        sys.exit(f"{out}: Settings did not store Sun shadows off after the last click")


def check_the_night_stood(out, text):
    """The ticks F3 was pressed at before the first and after the last night picture."""
    ticks = [int(tick) for tick in re.findall(r"Home view: Rock City at tick (\d+) hash", text)]
    if len(ticks) != 2 or ticks[0] != ticks[1] or ticks[0] % TICKS_PER_DAY not in NIGHT:
        sys.exit(f"{out}: the clock did not stand still in the night, saw F3 at ticks {ticks}")


def check_the_camera_returned(pictures):
    if difference_of(pictures["opening-off-night"], pictures["close-off-night"]) <= SAME_PICTURE:
        sys.exit("F9 left the camera at the House street: opening-off-night looks like close-off-night")


def check_the_row_shows(pictures):
    for off, on in OFF_AND_ON:
        difference = difference_of(pictures[off], pictures[on])
        darker = darker_percent(pictures[off], pictures[on])
        print(f"home-look shadows: {on} against {off} differs by {difference:.2f}, "
              f"{darker:.2f} % of the pixels darker")
        if difference < SHADOWS_SHOW:
            sys.exit(f"The Sun shadows row changes nothing in {on}: {difference:.2f} < {SHADOWS_SHOW}")
        if darker < SHADOWED_PERCENT:
            sys.exit(f"The Sun shadows row draws no shadow in {on}: {darker:.2f} % of the pixels "
                     f"darker < {SHADOWED_PERCENT} %")


def check_off_is_off_again(pictures):
    for before, after in OFF_BEFORE_AND_AFTER:
        difference = difference_of(pictures[before], pictures[after])
        print(f"home-look shadows: {after} against {before} differs by {difference:.2f}")
        if difference > SAME_PICTURE:
            sys.exit(f"Off after On is not like Off before in {after}: {difference:.2f} > {SAME_PICTURE}")


def judge_golden_light():
    for run, check in (("views", check_views), ("hours", check_hours)):
        check_the_setting_shows(run, check(playtest, "on"), check(playtest, "off"))
    print(f"home-look: judge the pictures by eye in the walk-{name}-* folders of {playtest}. "
          "Compare each on picture with its off picture; night-again must look like night.")


def judge_sun_shadows():
    out, tag, text = read_run(playtest, "shadows", "off")
    check_shadow_switches(out, text)
    check_the_night_stood(out, text)
    pictures = check_pictures(out, tag, SHADOW_VIEWS)
    # The pictures of Off again repeat the first Off ones, pixel for pixel or nearly.
    pictures.update(check_pictures(out, tag, SHADOW_VIEWS_AGAIN))
    check_pictures(out, tag, ("settings-row",))
    check_the_camera_returned(pictures)
    check_the_row_shows(pictures)
    check_off_is_off_again(pictures)
    print(f"home-look: judge the shadows by eye in {out}. {tag}-settings-row must show the Sun shadows "
          "row just stepped; no other picture may show a window or a tooltip.")


playtest, name = Path(sys.argv[1]), sys.argv[2]
{"golden-light": judge_golden_light, "sun-shadows": judge_sun_shadows}[sys.argv[3]]()
PY
}

# The golden light launches, each as RUN SETTING: RUN names its inputs, views or hours.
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
    prepare_visit home-look-shadows-off off
    play_visit "$shadows"
    look_judge home-look
    shadows_judge home-look
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

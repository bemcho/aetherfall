#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# Live Home look walk (LOOK-02 step 1): live Home with its sky at 1920x1080, as the player sees it,
# once with game.gfx_home_look on and once with it off, under the same names for comparison. The
# views run shoots the six views of the look-02 report at noon, windows and names hidden. The hours
# run shoots the opening view at noon, runs the clock to dusk and to night, shooting each, and goes
# to Rock City with F3 and back. pwq verify supplies the playtest binary and runs this walk grouped.
# The pictures are judged by eye: the walk proves only where, when and with which setting each was
# taken, that the setting clearly changes every live Home picture and leaves Rock City as it was, and
# prints the median gpu_ms of each run with no limit.
set -eu
export LC_ALL=C
. "$(dirname "$0")/walk_flags.sh"

fail() {
    printf 'home-look: %s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'the look walk takes no arguments'
tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
# An ungrouped walker would add a --continue and a save of its own.
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -n "${PWQ_OUT:-}" ] || fail 'run this walk grouped, through pwq verify'
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
# Noon of day 8 (tick 1800) with no prompt open. It loads paused.
fixture="$tree/data/home/saves/board_day8.ron"
digest=43696610d6c33818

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

open_the_bare_table
# Paving: the street_ne stop, 40 m at the zoom's own 60 degrees.
steps+=' key:KP_Divide:0.2'
wait_for 'Home arrived street_ne x=120 y=-223 distance=40'
steps+=' sleep:2 shot:paving'
# The Weigh House's south front, up its great stair to the doors: Table (0, 30) at 61 m and 25
# degrees. From the street_ne stop: 14 notches out (764 m), a middle drag that lays the focus there
# (0.001 of the distance a pixel), 12 notches in, and a right drag 35 degrees down (0.004 rad a
# pixel).
steps+=' at:960:540 scroll:-14 sleep:1 drag:2:157:-331:1 at:960:540 scroll:12 sleep:1'
steps+=' drag:3:0:-153:0.5 sleep:2 shot:weigh-house'
# The House street stop keeps those 25 degrees.
steps+=' key:KP_Multiply:0.2'
wait_for 'Home arrived street_e x=138 y=-183 distance=40'
steps+=' sleep:2 shot:house-street key:semicolon:0.2'
wait_for 'Home arrived building id=site-18-east-exchange tier=detail yaw=0 pitch=50 x=368 y=31 distance=40'
steps+=' sleep:2 shot:roof key:apostrophe:0.2'
wait_for 'Home arrived building id=garden-04-south-loggia tier=detail yaw=0 pitch=35 x=-90 y=314 distance=40'
steps+=' sleep:2 shot:garden key:KP_5:0.2'
wait_for 'Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40'
steps+=' sleep:2 shot:canal-edge'
views=$steps

open_the_bare_table
steps+=' sleep:2 shot:noon'
run_the_clock
# Tick 1860 is dusk's first (tick of day 180); 2 s on, at 4 ticks a second, the sun is fading.
steps+=' waitlog:Home\s1860\shash\s:60 sleep:2'
pause_the_clock
steps+=' sleep:1 shot:dusk'
to_rock_city
to_live_home
run_the_clock
# 24 more ticks: past tick of day 200, from where the night stands still.
steps+=' sleep:6'
pause_the_clock
steps+=' sleep:1 shot:night'
to_rock_city
steps+=' sleep:2 shot:rock-city'
to_live_home
steps+=' sleep:1 shot:night-again'
hours=$steps

# One launch on its own copy of the saved Month, with the frame trace.
visit() {
    local tag=$1 golden_light=$2 inputs=$3 out save
    out="$tree/target/playtest/walk-$tag"
    save="$out/scratch/board_day8.ron"
    mkdir -p -- "$out/scratch" "$out/data/aetherfall"
    rm -f -- "$out/game.log" "$out/frames.csv" "$out/$tag"-*.png
    cp -- "$fixture" "$save"
    printf '%s\n' 'display.mode = windowed' 'display.size = 1920x1080' 'display.vsync = off' \
        "game.gfx_home_look = $golden_light" >"$out/data/aetherfall/settings.txt"
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1920x1080 -T 600 -f \
        -r 'Home shown after' -i "$inputs" \
        -- "${walk_still_flags[@]}" --home --continue --home-save "$save" || fail 'Dark Factory walk failed'
    printf '%s: ' "$tag"
    python3 -B "$(dirname "$0")/check_home_frames.py" "$out/frames.csv" || fail "no frame times in $out"
}

for golden_light in on off; do
    visit "home-look-views-$golden_light" "$golden_light" "$views"
    visit "home-look-hours-$golden_light" "$golden_light" "$hours"
done

python3 -B - "$tree/target/playtest" <<'PY' || fail 'unexpected evidence'
from pathlib import Path
import re
from statistics import mean
import sys

from PIL import Image, ImageChops, ImageStat

TICKS_PER_DAY = 240
DUSK_FADING = range(181, 200)
NIGHT = range(200, TICKS_PER_DAY)
# Mean channel difference, of 255, from which two pictures count as differently lit.
LIT_DIFFERENTLY = 3.0
VIEWS = ("paving", "weigh-house", "house-street", "roof", "garden", "canal-edge")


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
    """The pictures of one launch by name, each there, 1920x1080, not blank and not repeated."""
    pictures = {}
    for shot in shots:
        path = out / f"{tag}-{shot}.png"
        if not path.is_file():
            sys.exit(f"Missing picture {path}")
        with Image.open(path, formats=("PNG",)) as image:
            if image.size != (1920, 1080):
                sys.exit(f"Wrong picture size at {path}")
            rgb = image.convert("RGB")
        if rgb.getcolors(1) or rgb in pictures.values():
            sys.exit(f"Blank or repeated picture at {path}")
        pictures[shot] = rgb
    return pictures


def read_run(playtest, run, setting):
    tag = f"home-look-{run}-{setting}"
    out = playtest / f"walk-{tag}"
    text = read_log(out)
    if not re.search(rf"(?:^|: )Home golden light: {setting.title()}$", text, re.M):
        sys.exit(f"{out}: the game did not read the setting {setting}")
    return out, tag, text


def check_views(playtest, setting):
    out, tag, _ = read_run(playtest, "views", setting)
    return check_pictures(out, tag, VIEWS)


def check_hours(playtest, setting):
    out, tag, text = read_run(playtest, "hours", setting)
    ticks = [int(tick) for tick in re.findall(r"Home view: Rock City at tick (\d+) hash", text)]
    if len(ticks) != 2:
        sys.exit(f"Expected F3 at dusk and at night, saw ticks {ticks}")
    dusk, night = ticks
    if dusk % TICKS_PER_DAY not in DUSK_FADING:
        sys.exit(f"The dusk picture was taken at tick {dusk}, outside the fade of dusk")
    if night % TICKS_PER_DAY not in NIGHT:
        sys.exit(f"The night picture was taken at tick {night}, outside the night")
    pictures = check_pictures(out, tag, ("noon", "dusk", "night"))
    # Each may match one of these pixel for pixel: night-again repeats the night picture after F3,
    # and Rock City is live Home at noon with the light on.
    pictures.update(check_pictures(out, tag, ("night-again",)))
    pictures.update(check_pictures(out, tag, ("rock-city",)))
    print(f"home-look {setting}: dusk at tick {dusk}, night at tick {night}")
    return pictures


def check_the_setting_shows(run, on, off):
    for shot in on:
        difference = mean(ImageStat.Stat(ImageChops.difference(on[shot], off[shot])).mean)
        print(f"home-look {run} {shot}: on and off differ by {difference:.2f}")
        is_lit_differently = difference >= LIT_DIFFERENTLY
        # The Rock City view carries the look with either setting.
        if shot == "rock-city" and is_lit_differently:
            sys.exit(f"The setting changes the {run} picture {shot}")
        if shot != "rock-city" and not is_lit_differently:
            sys.exit(f"The {run} picture {shot} looks the same with the setting on and off")


playtest = Path(sys.argv[1])
for run, check in (("views", check_views), ("hours", check_hours)):
    check_the_setting_shows(run, check(playtest, "on"), check(playtest, "off"))
print(f"home-look: judge the pictures by eye in the walk-home-look-* folders of {playtest}. "
      "Compare each on picture with its off picture; night-again must look like night.")
PY

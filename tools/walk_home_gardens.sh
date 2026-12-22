#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -eu
export LC_ALL=C
. "$(dirname "$0")/walk_flags.sh"
# Home gardens walk (veg-01). pwq verify supplies the playtest binary.
# It turns Gardens to Low and High through Settings, and looks from one set of cameras at the
# Table with Gardens Off, Low and High, with a gardens release whose plants are sunk to nothing
# ("bare": the old plants gone and no new one in sight) and with no gardens folder at all.
# Bare must differ from Off (the old plants are gone), Low and High from Off (the city was taken
# over) and from bare (the new plants show), and High from bare where the release's layout puts
# the plants. With High stored the gardens are in Home's first picture, at launch and on a return
# from battle: the log fits them before the loading cover lifts, and the first picture after the
# return is the one taken before leaving. The loading cover's times with High and with Off are
# printed side by side. Workshop steam is Off in every run, so no plume moves in a compared
# picture.
# The GPU is timed only when the walk has it to itself (PWQ_GPU_EXCLUSIVE=1, from gpu_exclusive in
# pwq.json, or PWQ_WALK_SLOTS=1). Each timed run measures the opening view (970 m) and the view two
# wheel notches nearer (636 m), windows and names hidden. Off, High and Off again run at 1280x720
# and at 2560x1440, and "bare" at 1280x720: bare less Off is the new geometry less the old plants
# (the new meshes in every pass, less the old plants' geometry and pixels), High less bare the
# drawing of the new plants' surfaces (overdraw included, and what only a plant of full size costs
# to set up and to shadow). A view's frames are those between two marks in the log, made with
# L while the picture stands still. The budget counts in Home's plain light, today's default: it is
# judged for each view at 1280x720; 2560x1440 is reported and not judged, but a broken run there
# still fails the walk, after 1280x720's lines. Off and High run once more at 2560x1440 with the
# golden light on: their times are printed with their clocks and never judged, but a broken run, or
# one that did not draw the light, fails the walk.
# A lightly loaded card clocks down and then needs more ms for the same work. So nvidia-smi records
# the graphics and memory clock twice a second, and each time is printed with the median clocks of
# its own counted seconds and converted to one clock. Times are compared, and the budget judged, only
# where the graphics clocks lie within 3 % and the memory clock is one step; otherwise the line is a
# HOLD, with an estimate from the converted times where every clock is known.
# AETHERFALL_GARDENS_BUDGET says what an unmeasured budget does to the walk. Not set, as in an
# ordinary verify, which cannot fix the clock: after a HOLD for the clock, or on a shared GPU, the
# walk exits 0 and its last line says that the budget was NOT MEASURED. "required", for a measuring
# window: both fail the walk. Any other value is refused. In both, a FAIL at matching clocks, a
# broken or disturbed run and a run without clock samples fail the walk. A queued walk does not
# receive the variable yet (todo-issues.md).
# Every run but the two golden ones stores the golden light off (game.gfx_home_look), so a still is
# taken by the walker's settle step, once two captures are alike. Under the golden light's TAA no two
# captures are alike, so those two take their stills after fixed waits. The game's window and the
# stills of a timed run have its size, and the two Off runs of a size reach the same nearer view, so
# a wheel notch lost in one of them fails.
# The placement check is coarse: a shift of the plants of up to about 5 m passes it and is
# judged by eye.

fail() {
    printf 'home-gardens: %s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'the gardens walk takes no arguments'
if [[ -n ${AETHERFALL_GARDENS_BUDGET+set} && $AETHERFALL_GARDENS_BUDGET != required ]]; then
    fail "AETHERFALL_GARDENS_BUDGET is '$AETHERFALL_GARDENS_BUDGET': set it to 'required' or not at all"
fi
budget=${AETHERFALL_GARDENS_BUDGET:-optional}
tools=$(cd "$(dirname "$0")" && pwd -P)
tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
base="$tree/target/playtest"
releases="$base/walk-home-gardens-releases"
fixture="$tree/data/home/saves/board_day8.ron"
city=$AETHERFALL_CITY_DIR
gardens="$(dirname -- "$city")/gardens"

python3 -B "$tools/check_garden_layout.py" "$gardens" "$city" ||
    fail "the gardens release at $gardens does not fit the city at $city"
printf 'home-gardens: release %s, SHA256SUMS %s\n' "$gardens" \
    "$(sha256sum "$gardens/SHA256SUMS" | cut -d' ' -f1)"

# The two stand-in releases lie in the walk's own folder; the installed one is only read.
# "bare" is the installed release with every plant scaled to a tenth of a millimetre.
# They link to the installed city, so they go when the walk ends: whoever keeps the walk's folder
# must not follow the links and copy the city.
stage_stand_ins() {
    rm -rf -- "$releases"
    trap clean_up EXIT
    mkdir -p -- "$releases/bare/gardens" "$releases/absent"
    ln -s -- "$city" "$releases/bare/city"
    ln -s -- "$city" "$releases/absent/city"
    python3 -B - "$gardens" "$releases/bare/gardens" <<'PY'
import hashlib
import json
from pathlib import Path
import sys

installed, bare = map(Path, sys.argv[1:])
layout_name, sums_name = "garden-layout.json", "SHA256SUMS"
for entry in installed.iterdir():
    if entry.name not in (layout_name, sums_name):
        (bare / entry.name).symlink_to(entry.resolve())
layout = json.loads((installed / layout_name).read_bytes())
for plant in layout["plants"]:
    plant["scale"] = {tier: [0.0001, 0.0001] for tier in plant["scale"]}
data = json.dumps(layout).encode()
(bare / layout_name).write_bytes(data)
sums = [line for line in (installed / sums_name).read_text().splitlines()
        if not line.rstrip().endswith(layout_name)]
sums.append(f"{hashlib.sha256(data).hexdigest()}  {layout_name}")
(bare / sums_name).write_text("\n".join(sums) + "\n")
PY
}

# The card's graphics and memory clock, twice a second into the file $1 until stopped.
card_log=''
record_card() {
    nvidia-smi -i 0 --query-gpu=timestamp,clocks.gr,clocks.mem --format=csv,noheader,nounits \
        -lms 500 > "$1" &
    card_log=$!
}
stop_card_log() {
    [ -n "$card_log" ] || return 0
    kill "$card_log" 2>/dev/null || true
    wait "$card_log" 2>/dev/null || true
    card_log=''
}
clean_up() {
    stop_card_log
    rm -rf -- "$releases"
}

# Steps. Every wheel notch is two winit lines of a factor 0.9: scroll:7 goes from the opening
# 970 m to 222 m and scroll:-7 comes back to it.
city_ready='waitlog:Home:\snew\scity\sready:180'
fitted='waitlog:Home\sgardens:\sfitted\s:180'
# The windows and the name chips would cover the plants.
clear_table='key:F1:0.2 waitlog:Home\swindows:\sHidden:10 key:L:0.2 waitlog:City\snames:\sHidden:10'
overview='settle:opening scroll:7 settle:at222 scroll:-7 sleep:1'
# Ivory and Wisteria flower over the Tally Wall (a pick from 2,400 m, at the pixel that
# test_walk_home_gardens.py projects, then 40 m), Grove Wisteria at the North Row stop, a grove by the west edge lodge and an orchard from the north rotunda,
# six notches out (about 141 m).
ivory='at:640:360 sleep:0.3 scroll:-36 sleep:1 at:618:341 sleep:0.3 drag:1:0:0:0.2'
ivory+=' waitlog:Home\sarrived\stally_wall\s:30 at:640:360 scroll:10 settle:ivory'
wisteria='key:KP_Add:0.2 waitlog:Home\sarrived\snorth_row\s:30 settle:wisteria'
grove='key:grave:0.2 waitlog:Home\sarrived\sbuilding\sid=rc-80-west-edge-lodge\s:30'
orchard='key:period:0.2 waitlog:Home\sarrived\sbuilding\sid=site-21-north-rotunda\s:30'
orchard+=' at:640:360 scroll:-6 settle:orchard'
tour="$overview $ivory $wisteria $grove settle:grove"
# F9 to battle and back. The Home camera opens at the same view again; the picture is taken as
# soon as the loading cover is gone, without waiting for it to settle.
round_trip='settle:before key:F9:0.2 waitlog:Battle\sshown\safter:30 sleep:1'
round_trip+=' key:F9:0.2 waitlog:Home\sshown\safter:60 shot:return'

# $2 presses of the key $1.
press() {
    local count
    for ((count = 0; count < $2; count++)); do
        printf ' key:%s:0.1 sleep:0.2' "$1"
    done
}

# Pause, the Settings row and the Game tab, at the places walk_home_news_europe.sh measured. The
# tab opens on its first row and Gardens is the fourth; Workshop steam stands under it. Three
# presses of Up lead back to the first row, a fourth wraps to Back and a fifth reaches Apply, so
# rows added after Gardens change nothing. $1 presses of Right move Off to Low or High.
choose_gardens() {
    printf '%s' 'key:Escape:0.1 sleep:0.5 at:640:442 drag:1:0:0:0.1 sleep:0.5'
    printf '%s' ' at:790:48 drag:1:0:0:0.1 sleep:0.5'
    press Down 3
    press Right "$1"
    printf '%s' ' shot:settings'
    press Up 5
    printf ' key:Return:0.1 %s' "$fitted"
    printf '%s' ' sleep:0.5 key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5'
}

# One run of the game: its name, the city folder, the stored Gardens value (empty: no line at
# all), the stored Home light (on or off), the steps after the city is ready and the window's size.
# A walker that fails leaves the file walker-failed in the run's folder, for whoever judges the run.
play() {
    local name=$1 city_dir=$2 stored=$3 light=$4 steps="$city_ready $5" size=$6
    local tag="home-gardens-$name"
    local out="$base/walk-$tag"
    local settings="$out/data/aetherfall/settings.txt" save="$out/save.ron"

    rm -rf -- "$out/data"
    rm -f -- "$out/game.log" "$out/frames.csv" "$out/walker-failed" "$out/$tag"-*.png
    mkdir -p -- "$(dirname -- "$settings")"
    cp -- "$fixture" "$save"
    printf '%s\n' 'display.mode = windowed' "display.size = $size" 'display.vsync = off' \
        'game.steam = off' "game.gfx_home_look = $light" > "$settings"
    [ -z "$stored" ] || printf 'game.gardens = %s\n' "$stored" >> "$settings"

    AETHERFALL_CITY_DIR="$city_dir" ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 \
        RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "$size" -T 600 \
        -r 'Home shown after' -f -i "$steps" -- "${walk_still_flags[@]}" \
        "${walk_live_home_flags[@]}" --home --continue --home-save "$save" --agent-playtest ||
        : > "$out/walker-failed"
}

# An untimed run, at the default size: its failure ends the walk at once.
visit() {
    play "$1" "$2" "$3" off "$4" 1280x720
    [ ! -e "$base/walk-home-gardens-$1/walker-failed" ] || fail "Dark Factory walk $1 failed"
}

# A mark in the log, without a lasting change: the names come up and go again.
mark='key:L:0.1 waitlog:City\snames:\sShown:10 key:L:0.1 waitlog:City\snames:\sHidden:10'

# Seconds each view is timed, by window size. The private display draws a 2560x1440 frame every 54
# to 72 ms (1280x720: about 17 ms), and a median takes MIN_FRAMES of them.
declare -A view_seconds=([1280x720]=9 [2560x1440]=18)

# The steps that time the two views in a window of size $1. $2 and $3 bring the opening and the
# nearer view to a stand and photograph it; each view is then timed between two marks.
timed_steps() {
    local centre="$((${1%x*} / 2)):$((${1#*x} / 2))" timed="sleep:${view_seconds[$1]}"
    printf '%s' "$clear_table at:$centre $2 $mark $timed $mark scroll:2 $3 $mark $timed $mark"
}

# A timed run: its name, the city folder, the stored Gardens value and golden light, the window's
# size and the two views' steps.
time_run() {
    local name=$1 city_dir=$2 stored=$3 light=$4 size=$5
    local out="$base/walk-home-gardens-$name"
    mkdir -p -- "$out"
    record_card "$out/card.csv"
    play "$name" "$city_dir" "$stored" "$light" "$(timed_steps "$size" "$6" "$7")" "$size"
    stop_card_log
}

# A run in plain light: its name, the city folder, the stored Gardens value and the window's size.
# The game has only just loaded when the opening view stands, so it warms up before it is counted.
time_views() {
    time_run "$1" "$2" "$3" off "$4" 'settle:opening sleep:4' 'settle:nearer'
}

# The same under the golden light, where nothing settles: the waits let the camera arrive and TAA's
# history fill, and each still is taken a second before the mark, so that the capture is not timed.
time_golden_views() {
    time_run "$1" "$2" "$3" on "$4" 'sleep:4 shot:opening sleep:1' 'sleep:4 shot:nearer sleep:1'
}

gardens_has_the_gpu_alone() {
    [[ ${PWQ_GPU_EXCLUSIVE:-} == 1 || ${PWQ_WALK_SLOTS:-} == 1 ]]
}

stage_stand_ins

visit off "$city" '' "$clear_table $tour $orchard"
visit off-line "$city" off "$clear_table $overview"
visit low "$city" '' "$(choose_gardens 1) $clear_table $tour $orchard"
visit high "$city" '' "$(choose_gardens 2) $clear_table $tour sleep:2 shot:grove-still $orchard"
visit high-return "$city" high "$clear_table $round_trip"
# The same trip without the gardens, for the cover's time beside High's.
visit off-return "$city" off "$clear_table $round_trip"
# A stored quality is fitted before the city is ready, so these runs have no fit to wait for.
visit bare "$releases/bare/city" high "$clear_table $tour $orchard"
# The message the player gets, then the city without the windows that carry it.
visit absent "$releases/absent/city" high "shot:message $clear_table settle:opening"

# Motion, with Clouds Off as they are by default. Only these two runs let things move.
moving="$clear_table $grove sleep:2 shot:move-a sleep:1 shot:move-b"
(
    walk_omit_flag --reduce-motion
    visit off-motion "$city" '' "$moving"
    visit high-motion "$city" high "$moving"
)

# GPU times are comparable only when no other walk draws at the same time.
gpu=shared
if gardens_has_the_gpu_alone; then
    gpu=alone
    time_views gpu-off "$city" '' 1280x720
    time_views gpu-high "$city" high 1280x720
    time_views gpu-bare "$releases/bare/city" high 1280x720
    time_views gpu-off-again "$city" '' 1280x720
    time_views gpu-off-1440 "$city" '' 2560x1440
    time_views gpu-high-1440 "$city" high 2560x1440
    time_views gpu-off-again-1440 "$city" '' 2560x1440
    time_golden_views gpu-off-golden-1440 "$city" '' 2560x1440
    time_golden_views gpu-high-golden-1440 "$city" high 2560x1440
fi

PYTHONPATH="$tools" python3 -B - "$base" "$gardens" "$AETHERFALL_CITY_LAYOUT_DIR" "$gpu" "$budget" <<'PY'
import csv
from datetime import datetime
import json
import math
from pathlib import Path
import re
from statistics import median
import sys
from typing import NamedTuple

from PIL import Image, ImageChops

import home_city_projection as projection

# A pixel has changed when one of its channels moved by more than this.
CHANNEL = 24
# The share of changed pixels that two pictures of one scene stay under, and that a scene with
# other plants passes.
SAME = 0.001
OTHER = 0.005
# The share by which High must move more than Off between two pictures of the same camera.
SWAY = 0.002
CLOSE = ("ivory", "wisteria", "grove", "orchard")

# The views whose plants are looked for where the layout puts them: the focus (east, south), the
# yaw and pitch in degrees and the metres from the focus, as home/input.rs flies there.
VIEWS = {
    "grove": ((-431, -172), -90, 30, 40.0),
    "orchard": ((80, -306), -20, 32, 40.0 / 0.9 ** 12),
}
# camera.rs: the eye clears the roofs by this, and starts to rise this far outside a building.
ROOF_CLEARANCE_M = 2.0
ROOF_APPROACH_M = 15.0
# The plants looked at in a view, the half side in pixels of the square around each (half the
# plant's radius on screen, within these), and how far the square stays off the frame's edge.
PLACED_PLANTS = 12
WINDOW_HALF_PX = (6, 40)
FRAME_EDGE_PX = 40
# The share of a square's pixels that a plant changes, and the share of squares that must have one.
PLANT_SHARE = 0.25
SHOWING_SHARE = 0.5

# One rule for the GPU budget of all walks: Off is measured before and after High.
BUDGET_MS = 1.5
OFF_DIFFERENCE_MAX_MS = 0.3
COST_MIN_MS = -0.3
# The views a timed run measures, and the timed runs of each window size. The budget is judged at
# the first size; the other is reported.
TIMED_VIEWS = ("opening", "nearer")
JUDGED_SIZE = "1280x720"
TIMED_RUNS = {
    JUDGED_SIZE: {"Off": "gpu-off", "High": "gpu-high", "bare": "gpu-bare",
                  "Off again": "gpu-off-again"},
    "2560x1440": {"Off": "gpu-off-1440", "High": "gpu-high-1440",
                  "Off again": "gpu-off-again-1440"},
}
# The runs under the golden light, whose times are printed and never judged.
GOLDEN_SIZE = "2560x1440"
GOLDEN_RUNS = {"Off": "gpu-off-golden-1440", "High": "gpu-high-golden-1440"}
# The share of a golden run's pixels that the wheel has to change. TAA makes its held picture
# crawl, so OTHER is too little there. Measured with CHANNEL on kept pictures of walk_taa
# (22/12/2026, 2560x1440, the same TAA, SSAO and bloom): a held view changes 0.4 %, a moving subject
# up to 1.8 %, one wheel notch 54 to 59 %. The walk's own opening still of 1280x720, zoomed by one
# notch, changes 67 %.
GOLDEN_WHEEL_SHARE_MIN = 0.1
# The timed runs with Gardens Off; every other one is played with the gardens.
TIMED_WITHOUT_GARDENS = ("Off", "Off again")
# A timed run's "City names" lines: the table cleared, then a mark (on and off) before and after
# each view, and where among them each view's opening mark ends.
MARKS = ("Hidden",) + ("Shown", "Hidden") * 4
VIEW_OPENS_AT = {"opening": 2, "nearer": 6}
# Frames left out after the mark that opens a view and before the one that closes it.
AFTER_MARK_S = 0.5
BEFORE_MARK_S = 0.25
# A median of fewer frames is not trusted.
MIN_FRAMES = 200
# The trace's clock is tied to the log's by its first and its last frame; both have to agree.
CLOCKS_AGREE_S = 0.2


# The card's clock beside a GPU time. Nothing from here to the end of converted_ms knows the gardens,
# so that it can move to tools/gpu_timing.py as it stands (todo-issues.md).

# The card's nominal boost clock: a time is converted to it to estimate across clocks.
NOMINAL_BOOST_MHZ = 2572
# Graphics clocks further apart than this give times that are not compared.
CLOCK_SPREAD_MAX = 0.03
# With fewer samples in a counted span its clock is not known.
SAMPLES_PER_SECOND_MIN = 1


class CardClock(NamedTuple):
    graphics_mhz: float
    memory_mhz: float


def card_samples(path):
    """(wall-clock second, graphics MHz, memory MHz) of each line that `nvidia-smi
    --query-gpu=timestamp,clocks.gr,clocks.mem --format=csv,noheader,nounits` wrote, in the
    machine's local time; a line cut short or without numbers is left out."""
    if not path.is_file():
        return []
    samples = []
    for line in path.read_text().splitlines(keepends=True):
        cells = [cell.strip() for cell in line.split(",")]
        if line.endswith("\n") and len(cells) == 3 and cells[1].isdigit() and cells[2].isdigit():
            taken = datetime.strptime(cells[0], "%Y/%m/%d %H:%M:%S.%f").timestamp()
            samples.append((taken, int(cells[1]), int(cells[2])))
    return samples


def clock_over(samples, first, last):
    """The median clocks from first to last; None with fewer than a sample a second."""
    inside = [(graphics, memory) for at, graphics, memory in samples if first <= at <= last]
    if not inside or len(inside) < math.floor((last - first) * SAMPLES_PER_SECOND_MIN):
        return None
    graphics, memory = zip(*inside)
    return CardClock(median(graphics), median(memory))


def at_nominal_ms(ms, clock):
    return ms * clock.graphics_mhz / NOMINAL_BOOST_MHZ


def clock_doubt(clocks):
    """Why times taken at these clocks are not compared; None where they can be."""
    if None in clocks:
        return "a run has no clock samples, or fewer than one a second"
    graphics = [clock.graphics_mhz for clock in clocks]
    if max(graphics) > min(graphics) * (1 + CLOCK_SPREAD_MAX):
        return (f"the graphics clocks, {min(graphics):.0f} to {max(graphics):.0f} MHz, are more "
                f"than {CLOCK_SPREAD_MAX:.0%} apart")
    memory = sorted({clock.memory_mhz for clock in clocks})
    if len(memory) > 1:
        return f"the memory clocks, {' and '.join(f'{mhz:.0f}' for mhz in memory)} MHz, differ"
    return None


class ViewTime(NamedTuple):
    median_ms: float
    p90_ms: float
    frames: int
    clock: CardClock | None


def converted_ms(timed):
    """The medians at the one clock, to estimate with; None where a clock is unknown."""
    if any(time.clock is None for time in timed):
        return None
    return [at_nominal_ms(time.median_ms, time.clock) for time in timed]


class WalkFailure(Exception):
    """Why the walk fails."""


def fail(message):
    raise WalkFailure(message)


def run_folder(run):
    return base / f"walk-home-gardens-{run}"


def picture(run, shot):
    path = run_folder(run) / f"home-gardens-{run}-{shot}.png"
    if not path.is_file():
        fail(f"missing {path}")
    with Image.open(path) as image:
        return image.convert("RGB")


def changed_pixels(first, second):
    """A black picture with the pixels that differ between two pictures in white."""
    red, green, blue = ImageChops.difference(picture(*first), picture(*second)).split()
    largest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    return largest.point(lambda value: 255 if value > CHANNEL else 0)


def share_of(moved):
    return moved.histogram()[255] / (moved.width * moved.height)


def changed(first, second):
    """The share of pixels that differ between two pictures."""
    return share_of(changed_pixels(first, second))


def require_same(first, second, meaning):
    share = changed(first, second)
    if share > SAME:
        fail(f"{meaning}: {'-'.join(first)} and {'-'.join(second)} differ in {share:.2%}")


def require_other(first, second, meaning, share_min=OTHER):
    share = changed(first, second)
    if share < share_min:
        fail(f"{meaning}: {'-'.join(first)} and {'-'.join(second)} differ in only {share:.2%}")


def log_of(run):
    path = run_folder(run) / "game.log"
    text = path.read_text(errors="replace")
    bad = re.search(r"(?m)(?:^|\s)ERROR\s|panicked at", text)
    if bad:
        fail(f"an error or a panic in {path}")
    return text


def fit_line():
    """What the game logs once the whole release is in."""
    layout = json.loads((gardens / "garden-layout.json").read_bytes())
    detail = json.loads((gardens / "subtractions.json").read_bytes())["detail"]
    omitted = sum(entry["action"] == "omit" for entry in detail)
    return (f"Home gardens: fitted plants={len(layout['plants'])} "
            f"replaced={len(detail) - omitted} omitted={omitted} mesh_bytes=")


def require_no_gardens(run):
    text = log_of(run)
    if "Home gardens: fitted" in text or "gardens unavailable" in text:
        fail(f"the gardens were touched with Gardens Off in run {run}")


def require_fitted_gardens(run, visits):
    text = log_of(run)
    if "gardens unavailable" in text:
        fail(f"the gardens were refused in run {run}")
    if text.count(fit_line()) != visits:
        fail(f"run {run} did not log exactly once a visit to Home: {fit_line()}")


def check_logs():
    for run in ("off", "off-line", "off-return", "off-motion"):
        require_no_gardens(run)
    for run, visits in (("low", 1), ("high", 1), ("high-return", 2), ("bare", 1), ("high-motion", 1)):
        require_fitted_gardens(run, visits)
    text = log_of("absent")
    if "Home: gardens unavailable reason=missing" not in text or "gardens: fitted" in text:
        fail("the absent folder was not reported as missing")
    if "Home alert prompt: Garden files are missing" not in text:
        fail("the player was not told that the garden files are missing")
    for run in ("low", "high"):
        settings = (run_folder(run) / "data/aetherfall/settings.txt").read_text()
        if f"game.gardens = {run}" not in settings.splitlines():
            fail(f"Settings did not store Gardens {run}")
    print(re.search(re.escape(fit_line()) + r".*", log_of("high"))[0])


def check_first_pictures():
    """With a quality stored, each of Home's loading covers lifts over fitted gardens."""
    for run, visits in (("high-return", 2), ("bare", 1), ("high-motion", 1)):
        marks = re.findall(r"Home (gardens: fitted|shown after)", log_of(run))
        if marks != ["gardens: fitted", "shown after"] * visits:
            fail(f"the gardens were not in the first picture of run {run}: {', '.join(marks)}")


def check_return():
    returned = ("high-return", "return")
    require_other(returned, ("off", "opening"), "the return shows the old plants")
    require_same(returned, ("high-return", "before"),
                 "the first picture after the return is not the one from before it")


def cover_times_ms(run):
    """How long each loading cover of Home stood: at launch, then on the return from battle."""
    times = [int(ms) for ms in re.findall(r"Home shown after (\d+) ms", log_of(run))]
    if len(times) != 2:
        fail(f"run {run} did not log the cover of its launch and of its return")
    return times


def report_cover_times():
    off, high = cover_times_ms("off-return"), cover_times_ms("high-return")
    for moment, without, with_gardens in zip(("launch", "return from battle"), off, high):
        print(f"home-gardens: cover at {moment}: Off {without} ms, High {with_gardens} ms")


def check_pictures():
    for shot in ("opening", "at222"):
        require_same(("off-line", shot), ("off", shot), "a stored Off is not today's picture")
    require_same(("absent", "opening"), ("off", "opening"),
                 "with no gardens folder the picture is not today's")
    for run in ("low", "high"):
        require_other((run, "opening"), ("off", "opening"), "the opening did not change")
    for shot in CLOSE:
        require_other(("bare", shot), ("off", shot), "the old plants still show")
        for run in ("low", "high"):
            require_other((run, shot), ("off", shot), "the city was not taken over")
            require_other((run, shot), ("bare", shot), "no plant shows where the old ones stood")
    require_same(("high", "grove-still"), ("high", "grove"), "something moves under Reduce Motion")
    still = changed(("off-motion", "move-a"), ("off-motion", "move-b"))
    moving = changed(("high-motion", "move-a"), ("high-motion", "move-b"))
    if moving < still + SWAY:
        fail(f"the plants do not sway with Clouds Off: {moving:.2%} of the picture moves, "
             f"{still:.2%} without them")


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def roof_floor_m(roofs, east, south):
    """camera.rs roof_floor: the height the eye has to clear there; none away from buildings."""
    floor = -math.inf
    for roof in roofs:
        outside = math.hypot(max(roof.low[0] - east, east - roof.high[0], 0),
                             max(roof.low[2] - south, south - roof.high[2], 0))
        nearness = 1 - outside / ROOF_APPROACH_M
        if nearness > 0:
            eased = nearness * nearness * (3 - 2 * nearness)
            floor = max(floor, roof.low[1] + (roof.high[1] - roof.low[1]) * eased)
    return floor


def view_camera(layout, view):
    """The camera of a view, its eye lifted over the roofs as camera.rs clear_roofs does."""
    (east, south), yaw, pitch, distance = VIEWS[view]
    focus = (east, projection.street_height_m(layout, east, south), south)
    yaw, pitch = math.radians(yaw), math.radians(pitch)
    back = (math.cos(pitch) * math.sin(yaw), math.sin(pitch), math.cos(pitch) * math.cos(yaw))
    x, y, z = (f + distance * b for f, b in zip(focus, back))
    floor = roof_floor_m(projection.roofs(layout.table), x, z)
    eye = (x, max(y, floor + ROOF_CLEARANCE_M), z)
    forward = projection.unit(projection.sub(focus, eye))
    right = projection.unit(cross(forward, (0, 1, 0)))
    focal = 1 / math.tan(math.radians(projection.FOV_DEGREES) / 2)
    return projection.Camera(eye, forward, right, cross(right, forward), focal)


def middle_of(plant):
    """Where the middle of a plant stands in the world."""
    height = projection.CITY_ROOT_M + plant["elevation"]["detail"] + plant["height"] / 2
    return plant["east"], height, plant["south"]


def window_of(camera, plant):
    """The square around the middle of a plant on screen; None when it does not fit the frame."""
    middle = middle_of(plant)
    depth = projection.dot(projection.sub(middle, camera.eye), camera.forward)
    if depth <= 0:
        return None
    width, height = projection.SIZE
    x, y = projection.project(camera, *middle)
    radius_px = plant["radius"] * camera.focal * height / 2 / depth
    half = round(min(max(radius_px / 2, WINDOW_HALF_PX[0]), WINDOW_HALF_PX[1]))
    left, top, right, bottom = box = (round(x) - half, round(y) - half,
                                      round(x) + half, round(y) + half)
    fits = (FRAME_EDGE_PX <= left and right <= width - FRAME_EDGE_PX
            and FRAME_EDGE_PX <= top and bottom <= height - FRAME_EDGE_PX)
    return box if fits else None


def behind_a_building(camera, roofs, point):
    towards = projection.sub(point, camera.eye)
    return any((at := projection.entry(camera, roof.low, roof.high, towards)) is not None and at < 1
               for roof in roofs)


def windows_of(camera, roofs, plants):
    """The squares of the plants in clear view that are nearest the middle of the picture."""
    middle = (projection.SIZE[0] / 2, projection.SIZE[1] / 2)
    framed = [(box, plant) for plant in plants if (box := window_of(camera, plant))]
    framed.sort(key=lambda seen: math.dist(middle, ((seen[0][0] + seen[0][2]) / 2,
                                                    (seen[0][1] + seen[0][3]) / 2)))
    windows = []
    for box, plant in framed:
        if len(windows) == PLACED_PLANTS:
            break
        if not behind_a_building(camera, roofs, middle_of(plant)):
            windows.append(box)
    return windows


def check_placement():
    """High differs from bare where the release's layout puts the plants."""
    layout = projection.read_layout(city_layout)
    plants = json.loads((gardens / "garden-layout.json").read_bytes())["plants"]
    roofs = projection.roofs(layout.table)
    for view in VIEWS:
        windows = windows_of(view_camera(layout, view), roofs, plants)
        if not windows:
            fail(f"no plant of the layout can be looked for in {view}")
        moved = changed_pixels(("high", view), ("bare", view))
        showing = sum(share_of(moved.crop(box)) >= PLANT_SHARE for box in windows)
        print(f"home-gardens: placement {view}: {showing} of {len(windows)} projected plants show")
        if showing < len(windows) * SHOWING_SHARE:
            fail(f"the new plants do not stand where the layout puts them in {view}")


def cost_ms(off, high, off_again):
    """High less the mean of the two Off times."""
    # Rounded so that a value on a limit is not moved past it by float arithmetic; adding zero
    # turns a rounded -0.0 into 0.0.
    return round(high - (off + off_again) / 2, 6) + 0.0


def budget_verdict(off, high, off_again):
    """PASS, FAIL or HOLD with its reason, from the three median gpu_ms."""
    difference = round(abs(off_again - off), 6)
    cost = cost_ms(off, high, off_again)
    disturbed = []
    if difference > OFF_DIFFERENCE_MAX_MS:
        disturbed.append(f"the two Off medians differ by {difference:.2f} ms, more than {OFF_DIFFERENCE_MAX_MS} ms")
    if cost < COST_MIN_MS:
        disturbed.append(f"High measured {cost:.2f} ms against Off, below {COST_MIN_MS} ms")
    if disturbed:
        return f"HOLD: inconclusive, {'; '.join(disturbed)}; the machine was disturbed, repeat this walk alone"
    if cost > BUDGET_MS:
        return f"FAIL: the gardens cost {cost:.2f} ms, over the {BUDGET_MS} ms budget"
    return f"PASS: the gardens cost {cost:.2f} ms of the {BUDGET_MS} ms budget"


def logged(text, pattern):
    """The wall-clock second and the match of each log line that holds the pattern."""
    return [(datetime.fromisoformat(line["at"]).timestamp(), line)
            for line in re.finditer(rf"(?m)^(?P<at>\S+Z) .*?{pattern}", text)]


def trace_start_s(run, text, rows):
    """The wall-clock second at which the trace's elapsed_s was 0.

    The first traced frame is the one Home opened in, which the log names, and the last is the one
    the game saved and quit in."""
    opened = logged(text, r"Home view: ")
    saved = logged(text, r"Home \d+: saved ")
    if not (opened and saved and rows):
        fail(f"cannot tie the trace to the log in run {run}: a line or every frame is missing")
    start, end = opened[0][0] - rows[0][0], saved[-1][0] - rows[-1][0]
    if abs(end - start) > CLOCKS_AGREE_S:
        fail(f"cannot tie the trace to the log in run {run}: its first and last frame disagree "
             f"by {end - start:.2f} s")
    return start


def view_spans(run, text):
    """The wall-clock seconds between which each view stood still."""
    marks = logged(text, r"City names: (?P<names>Shown|Hidden)")
    seen = tuple(line["names"] for _, line in marks)
    if seen != MARKS:
        fail(f"run {run} cannot tell its views apart: its City names lines are {', '.join(seen)}")
    return {view: (marks[at][0] + AFTER_MARK_S, marks[at + 1][0] - BEFORE_MARK_S)
            for view, at in VIEW_OPENS_AT.items()}


def view_frames(spans, start_s, rows):
    """The GPU times of each view's own frames, from rows of (elapsed_s, gpu_ms or None) of a
    trace that started at start_s."""
    return {view: [gpu for elapsed, gpu in rows
                   if gpu is not None and first <= start_s + elapsed <= last]
            for view, (first, last) in spans.items()}


def traced_rows(run):
    with (run_folder(run) / "frames.csv").open(newline="") as trace:
        return [(float(row["elapsed_s"]), float(row["gpu_ms"]) if row["gpu_ms"] else None)
                for row in csv.DictReader(trace)]


def view_times(run):
    """What each view of a timed run cost."""
    text, rows = log_of(run), traced_rows(run)
    start = trace_start_s(run, text, rows)
    spans, samples = view_spans(run, text), card_samples(run_folder(run) / "card.csv")
    times = {}
    for view, gpu in view_frames(spans, start, rows).items():
        if not gpu:
            fail(f"no GPU time was traced in the {view} view of run {run}")
        ordered = sorted(gpu)
        times[view] = ViewTime(median(ordered), ordered[math.ceil(len(ordered) * 90 / 100) - 1],
                               len(ordered), clock_over(samples, *spans[view]))
    return times


def compared_ms(timed):
    """The times to compare and the mark their result carries: the measured ones where their clocks
    allow it, else the converted ones, as an estimate; none where a clock is unknown."""
    doubt = clock_doubt([time.clock for time in timed])
    if doubt is None:
        return [time.median_ms for time in timed], ""
    estimate = converted_ms(timed)
    if estimate is None:
        return None, f"HOLD: {doubt}"
    return estimate, f" (HOLD: estimate at {NOMINAL_BOOST_MHZ} MHz)"


def difference_words(timed, difference):
    times, mark = compared_ms(timed)
    return mark if times is None else f"{difference(*times):.2f} ms{mark}"


def split_words(off, bare, high, again):
    times, mark = compared_ms([off, bare, high, again])
    if times is None:
        return mark
    off_ms, bare_ms, high_ms, again_ms = times
    return (f"new geometry less the old plants {cost_ms(off_ms, bare_ms, again_ms):.2f} ms "
            f"(bare less Off), drawing the new plants' surfaces {high_ms - bare_ms:.2f} ms "
            f"(High less bare){mark}")


def run_words(name, timed):
    if timed.clock is None:
        clock = "clock not recorded"
    else:
        clock = (f"{timed.clock.graphics_mhz:.0f}/{timed.clock.memory_mhz:.0f} MHz, "
                 f"{at_nominal_ms(timed.median_ms, timed.clock):.2f} ms at {NOMINAL_BOOST_MHZ} MHz")
    return f"{name} {timed.median_ms:.2f} ms (p90 {timed.p90_ms:.2f}, {timed.frames} frames, {clock})"


def print_times(size, view, runs):
    """One view's numbers at one size, and the split where the geometry-only run was timed."""
    parts = ", ".join(run_words(name, times[view]) for name, times in runs.items())
    off, high, again = (runs[name][view] for name in ("Off", "High", "Off again"))
    off_difference = difference_words([off, again], lambda first, second: abs(second - first))
    cost = difference_words([off, high, again], cost_ms)
    print(f"home-gardens: gpu {size} {view}: {parts}, Off difference {off_difference}, "
          f"High less Off {cost}")
    if "bare" in runs:
        print(f"home-gardens: gpu {size} {view} split: "
              f"{split_words(off, runs['bare'][view], high, again)}")


def view_verdict(off, high, off_again):
    timed = (off, high, off_again)
    fewest = min(time.frames for time in timed)
    if fewest < MIN_FRAMES:
        return f"HOLD: inconclusive, a run has only {fewest} frames in this view, fewer than {MIN_FRAMES}"
    doubt = clock_doubt([time.clock for time in timed])
    if doubt is None:
        return budget_verdict(*(time.median_ms for time in timed))
    held = f"HOLD: inconclusive, {doubt}"
    estimate = converted_ms(timed)
    if estimate is None:
        return held
    return (f"{held}; estimate at {NOMINAL_BOOST_MHZ} MHz: the gardens cost "
            f"{cost_ms(*estimate):.2f} ms of the {BUDGET_MS} ms budget; fix the card's clock and repeat")


def golden_light_logged(run):
    """The golden light choice the game logged last ("On" or "Off", None without one), and whether
    it was drawn: TAA's first pass is logged only under it."""
    text = log_of(run)
    chosen = re.findall(r"(?m)Home golden light: (On|Off)$", text)
    return (chosen[-1] if chosen else None), "City look TAA pass drawn" in text


def require_plain_light(run):
    if golden_light_logged(run) != ("Off", False):
        fail(f"run {run} was not drawn in plain light, which the budget counts with")


def require_golden_light(run):
    if golden_light_logged(run) != ("On", True):
        fail(f"run {run} did not draw the golden light")


def check_timed_run(name, run):
    """A timed run ran to its end, with the gardens it should have: times are compared."""
    if (run_folder(run) / "walker-failed").exists():
        fail(f"Dark Factory walk {run} failed")
    if name in TIMED_WITHOUT_GARDENS:
        require_no_gardens(run)
    else:
        require_fitted_gardens(run, 1)


def check_window(run, size):
    """The game's own last word on its window."""
    windows = re.findall(r"(?m)Display settings: .* window=(\d+x\d+)$", log_of(run))
    if windows[-1:] != [size]:
        fail(f"run {run} did not run in a {size} window: the game logged {', '.join(windows) or 'none'}")


def check_stills(run, size):
    for view in TIMED_VIEWS:
        width, height = picture(run, view).size
        if f"{width}x{height}" != size:
            fail(f"the {view} still of run {run} is {width}x{height}, not {size}")


def require_wheel(run, share_min):
    require_other((run, "nearer"), (run, "opening"), "the wheel did not reach the Table", share_min)


def check_runs(size, runs, require_light):
    for name, run in runs.items():
        check_timed_run(name, run)
        require_light(run)
        check_window(run, size)
        check_stills(run, size)


def times_of(runs):
    return {name: view_times(run) for name, run in runs.items()}


def measure(size, runs):
    """What the views of one size's runs in plain light cost, once every run is checked: the wheel
    reached the Table in every run, and by as much in both Off runs."""
    check_runs(size, runs, require_plain_light)
    for run in runs.values():
        require_wheel(run, OTHER)
    require_same((runs["Off"], "nearer"), (runs["Off again"], "nearer"),
                 "the two Off runs did not reach the same nearer view")
    return times_of(runs)


def held_by_the_clock(off, high, off_again):
    """Whether only the card's clock keeps a view from being judged: the runs are whole and their
    clocks known, but too far apart to compare."""
    timed = (off, high, off_again)
    clocks = [time.clock for time in timed]
    return (min(time.frames for time in timed) >= MIN_FRAMES and None not in clocks
            and clock_doubt(clocks) is not None)


def judge_size(size, runs):
    """Prints one size's numbers and verdicts. Returns the judged lines that fail any walk, and by
    view those that only the card's clock holds."""
    times = measure(size, runs)
    print(f"home-gardens: gpu {size}: plain light, the golden light off in every run")
    for view in TIMED_VIEWS:
        print_times(size, view, times)
    failed, held = [], {}
    for view in TIMED_VIEWS:
        timed = tuple(times[name][view] for name in ("Off", "High", "Off again"))
        verdict = view_verdict(*timed)
        line = f"Gardens budget {size} {view} {verdict}"
        if size != JUDGED_SIZE:
            print(f"home-gardens: {line} (reported, not judged)")
            continue
        print(f"home-gardens: {line}")
        if held_by_the_clock(*timed):
            held[view] = line
        elif not verdict.startswith("PASS"):
            failed.append(line)
    return failed, held


def report_golden_light():
    """Prints what the gardens cost under the golden light, once both runs are checked."""
    check_runs(GOLDEN_SIZE, GOLDEN_RUNS, require_golden_light)
    for run in GOLDEN_RUNS.values():
        require_wheel(run, GOLDEN_WHEEL_SHARE_MIN)
    times = times_of(GOLDEN_RUNS)
    for view in TIMED_VIEWS:
        off, high = times["Off"][view], times["High"][view]
        cost = difference_words([off, high], lambda without, gardens_on: gardens_on - without)
        print(f"home-gardens: golden light {GOLDEN_SIZE} {view}: {run_words('Off', off)}, "
              f"{run_words('High', high)}, High less Off {cost} (reported, not judged)")


def time_the_gpu():
    """Times every size, then the golden light. Returns what judge_size does, for all sizes; a
    broken run fails the walk with the judged lines that came before it."""
    failed, held = [], {}
    # The judged size comes first in TIMED_RUNS, so a broken run later on cannot hide it.
    try:
        for size, runs in TIMED_RUNS.items():
            part = f"at {size}"
            size_failed, size_held = judge_size(size, runs)
            failed += size_failed
            held |= size_held
        part = "under the golden light"
        report_golden_light()
    except WalkFailure as broken:
        fail("; ".join([*failed, *held.values(), f"{part}: {broken}"]))
    return failed, held


def check_gpu():
    """Why the budget was not measured, where the walk may still pass; None where it was."""
    if gpu_share != "alone":
        unmeasured = "the walk does not have the GPU to itself"
        print("home-gardens: GPU not measured, the walk does not have it to itself")
        if budget_mode == "required":
            fail(f"the budget is required, and {unmeasured}")
        return unmeasured
    failed, held = time_the_gpu()
    if budget_mode == "required":
        failed += held.values()
    if failed:
        fail("; ".join(failed))
    if held:
        return f"HOLD for the card's clock at {JUDGED_SIZE}, view {' and '.join(held)}"
    return None


if __name__ == "__main__":
    base, gardens, city_layout = map(Path, sys.argv[1:4])
    gpu_share, budget_mode = sys.argv[4:6]
    try:
        check_logs()
        check_pictures()
        check_return()
        check_first_pictures()
        report_cover_times()
        check_placement()
        unmeasured = check_gpu()
    except WalkFailure as failure:
        # The numbers already printed come before the reason in a shared log.
        sys.stdout.flush()
        sys.exit(f"home-gardens: {failure}")
    print(f"home-gardens: the pictures and logs passed. Judge by eye in {base}/walk-home-gardens-*: "
          "ivory, wisteria, grove and orchard of off and high from the same camera, the opening, at222 "
          "and grove (close) of off, low and high, and the timed opening and nearer of gpu-high, "
          "gpu-high-1440 and gpu-high-golden-1440.")
    if unmeasured:
        print(f"home-gardens: THE GARDENS BUDGET WAS NOT MEASURED ({unmeasured}); this is no pass of it.")
PY

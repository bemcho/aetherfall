#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# The weathered stone (LOOK-02 step 4b, on and Strong unless the player chose otherwise), off, medium
# and strong from the same camera. Built from walk_city_buildings.sh's parts. It is not in pwq.json:
# run it by hand, from a checkout whose target/playtest/aetherfall is built, or as a grouped verify
# command.
# Four runs, each on live Home with its own copy of the save, windows and names hidden, noon. The
# first three store game.gfx_city_stone = off, so that KP_1 steps on from off:
#  - views, 1280x720: the opening (970 m) and the six fixed views of reports/look-02-scope.md, each
#    off, medium and strong. At the house street view and the canal stop six adjacent strong/off
#    pairs are timed against a 0.5 ms budget. nvidia-smi samples the whole GPU's memory and its
#    clocks. The card clocks down under a light load, so a pair whose graphics or memory clocks differ
#    by more than 3 percent, or a window of it without a sample, is a HOLD.
#  - large, 1920x1080: the same pictures.
#  - orbit, 1280x720, recorded: two slow sweeps around the terrace_ne stop at 40 m, clear of trees and
#    bushes, each forth and back: with the stone strong, then with its fade by pixel width dropped
#    (the shimmer control). This is half an orbit, over the east and north of the stop: to the south
#    and west the camera would be lifted over the Weigh House terraces. The Table camera comes no
#    closer than 40 m, so there is no nearer orbit.
#  - default, 1920x1080, stores no stone value: before any stone key, the settled opening has the
#    strong stone. That picture, opening-first, differs from the stone off in at least 1% of its
#    pixels and from strong switched on again in less. At 1280x720 two pictures of the opening differ
#    by as much as the stone changes it. opening-shown is taken as soon as the cover has gone, with
#    the windows and names still up. No limit reads it: look whether the stone is already there.
# A picture or a timing that misses its limit does not stop the walk: every picture is taken, the
# orbit too, and the walk fails at the end with the list. At the opening the 1280x720 run only
# records how many pixels changed, as the city fills too little of that picture for a limit.
# Off is the plain city: no mesh wears the stone material. After a switch on, the walk waits for
# the game's "City stone: ready" line before it takes a picture, times a window or orbits.
# KP_1 steps off, medium, strong, off; KP_2 drops the fade (home/art/stone.rs). A picture cannot say
# whether the blocks look like old stone, and the walk does not judge swimming or seams: look.
# Every run stores game.gfx_home_look = off, a live Home without screen-space occlusion or TAA: these
# pictures show no damp, and a standing camera gives the same picture twice.
# The Weigh House's south front has no preset. The walk reaches it from street_ne by wheel, middle
# drag and right drag, from the layout's numbers (centre 9,-108, size 209x227 m: the front is near
# 9,5). Check that picture's framing.
# A city that marks a border between rock and paving (R7) gets two more views in both picture runs,
# border-near and border-far. Every run's last "City border: meshes with the border material=N"
# must count exactly the marked primitives of the detail tier, which is the one the game loads, and
# there may be no other "City border:" line. The pictures are only recorded: whether the seam looks
# soft is for the eye. An unmarked city (R6) is walked as before and must log no "City border:" line
# at all.
set -eu
. "$(dirname "$0")/walk_flags.sh"
# Use the live camera path with motion enabled.
walk_omit_flag --reduce-motion

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'The stone walk takes no arguments'
tree=${PWQ_TREE:-$(cd "$(dirname "$0")/.." && pwd -P)}
base="$tree/target/playtest"
binary="$base/aetherfall"
[[ $tree = /* && ! -L $tree/target && ! -L $base && ! -L $binary && -f $binary && -x $binary ]] ||
    fail "Expected a built binary at $binary"
# The DF walker takes these three to keep its output in this checkout.
export PWQ_TREE="$tree" PWQ_OUT="${PWQ_OUT:-$base}" PWQ_GPU_TARGET="${PWQ_GPU_TARGET:-90}"
[[ $PWQ_OUT = /* && -d $PWQ_OUT && $PWQ_GPU_TARGET = 90 ]] || fail 'Expected a PWQ_OUT folder and PWQ_GPU_TARGET=90'
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"
command -v nvidia-smi >/dev/null || fail 'The stone walk records GPU memory with nvidia-smi'
# Keep both inputs independent of scratch XDG roots and each other's WALK override.
export AETHERFALL_CITY_DIR="${AETHERFALL_CITY_WALK_DIR:-$walk_installed_city}"
export AETHERFALL_CITY_LAYOUT_DIR="${AETHERFALL_CITY_WALK_LAYOUT_DIR:-$walk_installed_city}"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
# The primitives of the detail tier that wear a material marked for city_border.wesl to mix.
marked_primitives() {
    python3 -B - "$AETHERFALL_CITY_DIR" <<'PYTHON'
import json
from pathlib import Path
import struct
import sys

# The marked materials of home/art/stone/border.rs, by module file and exact name.
MARKS = [
    ("island.glb", "Warm paving | bank"),
    ("street-slopes-and-retaining-edges.glb", "Warm paving | bank"),
    ("island.glb", "Sunwarmed rift | bank"),
]


def primitive_materials(path):
    """The material name of each primitive of a glTF binary, from its JSON chunk alone."""
    with path.open("rb") as model:
        *_, length, _ = struct.unpack("<4sIII4s", model.read(20))
        doc = json.loads(model.read(length))
    materials = doc.get("materials", [])
    return [materials[primitive["material"]].get("name")
            for mesh in doc.get("meshes", [])
            for primitive in mesh["primitives"] if "material" in primitive]


city = Path(sys.argv[1])
try:
    print(sum((file, name) in MARKS
              for file in {file for file, _ in MARKS}
              for name in primitive_materials(city / "modules/detail" / file)))
except (OSError, ValueError, LookupError, struct.error) as error:
    sys.exit(f"Cannot read the city's models at {city}: {error}")
PYTHON
}
marked=$(marked_primitives)
umask 077
cd "$tree"
fixture="$tree/data/home/saves/board_day8.ron"
# walk_city_buildings.sh's pinned fixture. Neither value comes from the game under test.
fixture_sha=7d1a3448cc91c7b563f78a0ba809211ce2f920f737e26cc41c069a2ca0534621
digest=43696610d6c33818

# The steps of one run, the events it must log in order, its views and the timed ones.
wait_for() {
    steps+=" waitlog:(?:^|:\s)${1// /\\s}\$:60"
}
expect_event() {
    expected+=("$1")
    wait_for "$1"
}
# $1 = the key, $2 = the state the game then logs with its frame. A switch on is complete once the
# stone's pipelines are ready.
stone() {
    steps+=" key:$1:0.2 waitlog:(?:^|:\s)City\sstone:\s${2// /\\s}\sat\sframe\s[0-9]+\$:15"
    [[ $2 = off ]] || steps+=" waitlog:(?:^|:\s)City\sstone:\sready\sat\sframe\s[0-9]+\$:60"
}
# Live Home with the windows and the city's names hidden. $1 = the middle of the window.
start_steps() {
    centre=$1 steps='' views=() timed=() expected=()
    expect_event "Home view: live Home at tick 1800 hash $digest"
    expect_event 'Home: new city ready'
    steps+=" at:$centre sleep:1 key:F1:0.2"
    expect_event 'Home windows: Hidden'
    steps+=' key:L:0.2'
    wait_for 'City names: Hidden'
}
# One view off, medium and strong from the standing camera. The stone is left off. The first view is
# taken once more after that, to show that switching off leaves nothing behind.
capture() {
    local state
    views+=("$1")
    steps+=" sleep:3 shot:$1-off"
    for state in medium strong; do
        stone KP_1 "$state"
        steps+=" shot:$1-$state"
    done
    stone KP_1 off
    (( ${#views[@]} > 1 )) || steps+=" sleep:3 shot:$1-off-again"
}
# Six adjacent strong/off pairs from the standing camera, in the water's order: S H S H S H H S H S
# H S with S the stone strong. It starts off. An 8 s first strong stretch holds a discarded warm-up
# and strong 1, the 8 s off stretch in the middle holds off 3 and off 4, and a last switch off closes
# on strong 6. Strong is reached through medium, which no window counts.
timing() {
    local holds=(8 4 4 4 4 8 4 4 4 4 4) index
    timed+=("${views[-1]}")
    for index in {0..11}; do
        if (( index % 2 == 0 )); then
            stone KP_1 medium
            stone KP_1 strong
        else
            stone KP_1 off
        fi
        (( index >= ${#holds[@]} )) || steps+=" sleep:${holds[index]}"
    done
}
# $1 = the key of a preset, $2 = the arrival it must log.
preset() {
    steps+=" key:$1:0.2"
    expect_event "Home arrived $2"
}
building() {
    preset "$1" "building id=$2 tier=detail yaw=$3 pitch=$4 x=$5 y=$6 distance=40"
}
# The border between rock and paving at the south loggia, the camera stop that shows the most of
# it straight down: near (40 m), then out to about 175 m.
border_views() {
    building apostrophe garden-04-south-loggia 0 35 -90 314
    capture border-near
    steps+=" at:$centre scroll:-7"
    capture border-far
}
# $1 = the middle of the window, $2 = the views to time (0 for none).
view_steps() {
    local time_them=$2
    start_steps "$1"
    capture opening
    preset KP_Divide 'street_ne x=120 y=-223 distance=40'
    capture street-ne
    # Out to about 400 m, two ground drags from 120,-223 to the south front, in to about 60 m and
    # down to a 25 degree tilt.
    steps+=" scroll:-11 at:$centre drag:2:137:-282:0.5 at:$centre drag:2:137:-282:0.5"
    steps+=" at:$centre scroll:9 at:$centre drag:3:0:-153:0.5"
    capture weigh-house
    # The street preset keeps that low tilt.
    preset KP_Multiply 'street_e x=138 y=-183 distance=40'
    capture street-e
    (( time_them == 0 )) || timing
    building semicolon site-18-east-exchange 0 50 368 31
    capture roof
    building apostrophe garden-04-south-loggia 0 35 -90 314
    capture garden
    preset KP_5 'canal yaw=0 pitch=30 x=185 y=165 distance=40'
    capture canal
    (( time_them == 0 )) || timing
    (( marked == 0 )) || border_views
}
# The opening as a launch that stores nothing shows it, then off, then strong again.
default_steps() {
    start_steps 960:540
    steps="shot:opening-shown $steps sleep:3 shot:opening-first"
    stone KP_1 off
    steps+=' sleep:3 shot:opening-off'
    stone KP_1 medium
    stone KP_1 strong
    steps+=' sleep:3 shot:opening-strong'
}
# A slow sweep from yaw 40 to 220 and back, on a right drag across the window: a pixel turns the
# camera 0.004 radians. At a 25 degree tilt the layout's roofs leave it on its orbit from yaw 28 to
# 236 around terrace_ne.
sweep() {
    steps+=' at:1030:360 drag:3:-785:0:13 at:245:360 drag:3:785:0:13'
}
orbit_steps() {
    start_steps 640:360
    preset bracketleft 'terrace_ne x=101 y=-210 distance=40'
    steps+=' at:640:360 drag:3:0:-153:0.5'
    # From the yaw of 0 the game starts with to the sweep's 40.
    steps+=' at:640:360 drag:3:-175:0:1'
    stone KP_1 medium
    stone KP_1 strong
    sweep
    stone KP_2 'strong unfiltered'
    sweep
}

# A new evidence folder named $1 with its own copy of the save.
new_run() {
    out=$(mktemp -d "$base/$1.XXXXXX")
    tag=${out##*/walk-}
    mkdir "$out/scratch"
    save="$out/scratch/board_day8.ron"
    cp "$fixture" "$save"
    printf '%s  %s\n' "$fixture_sha" "$save" | sha256sum --check --status ||
        fail 'Unexpected board_day8 fixture'
    : > "$out/.capture-start"
}
# The run's settings file, a line an argument. The walker sets XDG_DATA_HOME to <out>/data; the game
# reads its settings there.
store_settings() {
    mkdir -p "$out/data/aetherfall"
    printf '%s\n' 'game.gfx_home_look = off' "$@" > "$out/data/aetherfall/settings.txt"
}
# What the comparing runs start from: KP_1 steps on from the state the stone is in.
stored_off='game.gfx_city_stone = off'
large_window=('display.mode = windowed' 'display.size = 1920x1080')
# $1 = window size, rest = walker options. The DF walker sends F12 and checks shutdown.
play() {
    local size=$1
    shift
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
        -S "$size" -T 600 -F 0 -r 'Home shown after' "$@" -i "$steps" \
        -- "${walk_still_flags[@]}" --no-sky --home --continue --home-save "$save"
}
# The time, the whole GPU's memory in use and its graphics and memory clocks.
card_sample() {
    printf '%s,%s\n' "$(date +%s.%N)" \
        "$(nvidia-smi --query-gpu=memory.used,clocks.gr,clocks.mem --format=csv,noheader,nounits -i 0)"
}

# $1 = the kind of run: views, large, orbit or default.
check_run() {
    python3 -B - "$1" "$out" "$save" "$digest" "${views[*]}" "${timed[*]}" "$missed_limits" \
        "$marked" "${expected[@]}" <<'PYTHON'
import csv
from datetime import datetime
from decimal import Decimal, InvalidOperation
from pathlib import Path
import re
from statistics import median
import sys

from PIL import Image, ImageChops, ImageStat

BUDGET_MS = Decimal("0.50")
# GPU times trail the switch by a few frames; the first second of each window is dropped.
SETTLE_S = 1.0
MIN_ROWS = 30
# With a stable off baseline use the highest cost. Otherwise require consistent paired deltas.
STABLE_OFF_MS = Decimal("0.05")
SPREAD_MS = Decimal("0.25")
# The two windows of a pair compare only when their clocks are this close, as a share of the lower.
CLOCK_TOLERANCE = 0.03
TIMING = ["medium", "strong", "off"] * 6
# Each window: label, index of the strong or off switch that opens its interval (medium not
# counted), which part of that interval, how many parts. The two 8 s intervals are cut at their
# middle by elapsed time.
WINDOWS = [
    ("warm-up strong", 0, 0, 2), ("strong 1", 0, 1, 2), ("off 1", 1, 0, 1), ("strong 2", 2, 0, 1),
    ("off 2", 3, 0, 1), ("strong 3", 4, 0, 1), ("off 3", 5, 0, 2), ("off 4", 5, 1, 2),
    ("strong 4", 6, 0, 1), ("off 5", 7, 0, 1), ("strong 5", 8, 0, 1), ("off 6", 9, 0, 1),
    ("strong 6", 10, 0, 1),
]
# A pixel counts as changed when its luminance moves by more than LEVELS. With the stone strong at
# least 1% of a view changes, and more than with it medium; the 1280x720 opening is only recorded
# for this. A near view gets both lighter and darker pixels, block by block. At the opening, the
# whole city, the average brightness moves by at most MEAN_SHIFT levels. The canal's water flows
# between the pictures, and a border is judged by eye: these views are only recorded.
# Off again, the first view is still its first picture: under 1% of it moves.
LEVELS = 4
MEAN_SHIFT = 3
RECORDED_VIEWS = {"canal", "border-near", "border-far"}
OPENING_VIEW = "opening"

kind, out, save, digest = sys.argv[1], Path(sys.argv[2]), sys.argv[3], sys.argv[4]
views, timed = sys.argv[5].split(), sys.argv[6].split()
missed_limits, marked, events_wanted = Path(sys.argv[7]), int(sys.argv[8]), sys.argv[9:]
is_large = kind in ("large", "default")
size = (1920, 1080) if is_large else (1280, 720)
name = out.name.removeprefix("walk-")


def fresh(path, after):
    if path.is_symlink() or not path.is_file() or path.stat().st_mtime_ns <= after:
        sys.exit(f"Missing, stale or out-of-order evidence at {path}")
    return path.stat().st_mtime_ns


start = (out / ".capture-start").stat().st_mtime_ns
log = out / "game.log"
fresh(log, start)
text = log.read_text(errors="replace")
bad = re.search(
    r"(?-i:\bERROR\b)|panicked at|device lost|wgpu (?:validation )?error|loading cover expired"
    r"|City stone: the shader|city.*fall(?:back|ing back)|fall(?:back|ing back).*city"
    r"|city unavailable|set[ -]aside|kept as |save failed|\ufffd", text, re.I,
)
if bad:
    sys.exit(f"{log}: unexpected {bad[0]}")
if not re.search(r"(?:^|: )Agent playtest quit shortcut: F12$", text, re.M):
    sys.exit(f"{log}: missing F12 quit contract")
lines = re.findall(r"(?:^|: )(Home\b.*)$", text, re.M)
load = f"Home 1800: loaded {save} hash {digest}"
records = [line for line in lines if re.match(r"Home \d", line)]
if records not in ([load], [load, f"Home 1800: saved {save} hash {digest}"]):
    sys.exit(f"{log}: expected pinned load and optional matching quit save, saw {records}")
events = [line for line in lines if line.startswith(
    ("Home view", "Home:", "Home windows", "Home picked", "Home fly", "Home arrived")
)]
if events != events_wanted:
    sys.exit(f"{log}: expected ordered live view and arrivals, saw {events}")
if is_large and f"window={size[0]}x{size[1]}" not in text:
    sys.exit(f"{log}: no {size[0]}x{size[1]} window")
# A marked city counts the meshes with the border material and says nothing else of borders; any
# other says nothing.
borders = re.findall(r"(?:^|: )City border: (.*)$", text, re.M)
counts = [line for line in borders
          if marked and re.fullmatch(r"meshes with the border material=\d+", line)]
other = [line for line in borders if line not in counts]
if other:
    sys.exit(f"{log}: unexpected City border: {other[0]}")
if marked:
    wanted = f"meshes with the border material={marked}"
    seen = f"'{counts[-1]}'" if counts else "no count"
    if not counts or counts[-1] != wanted:
        sys.exit(f"{log}: expected '{wanted}', one for each marked primitive, saw {seen}")
    print(f"City border: {wanted}")

choice = "strong" if kind == "default" else "off"
stored = re.findall(r"(?:^|: )City stone: stored choice (.*)$", text, re.M)
if stored != [choice]:
    sys.exit(f"{log}: expected 'City stone: stored choice {choice}', saw {stored}")

marks = [(m[1], int(m[2]))
         for m in re.finditer(r"(?:^|: )City stone: ([a-z ]+) at frame (\d+)$", text, re.M)]
if kind == "orbit":
    switched = ["medium", "strong", "strong unfiltered"]
elif kind == "default":
    # The key's next step is off only from strong.
    switched = ["off", "medium", "strong"]
else:
    switched = []
    opening_of = {}
    for view in views:
        switched += ["medium", "strong", "off"]
        if view in timed:
            opening_of[view] = len(switched)
            switched += TIMING
wanted = [mark for state in switched for mark in ([state] if state == "off" else [state, "ready"])]
if [state for state, _ in marks] != wanted or [f for _, f in marks] != sorted({f for _, f in marks}):
    sys.exit(f"{log}: Expected the stone switches {wanted}, saw {marks}")
# Of each switch: its frame, and the frame its window starts, which for a switch on is the ready one.
switches = []
for state, frame in marks:
    if state == "ready":
        switches[-1][1] = frame
    else:
        switches.append([frame, frame])

if kind == "orbit":
    video = out / f"{name}.mp4"
    fresh(video, start)
    print(f"orbit: {video}")
    print("Manual review: no swimming, shimmer or seams between parts, on and against the unfiltered control.")
    sys.exit()


def picture(view, state):
    with Image.open(out / f"{name}-{view}-{state}.png") as image:
        return image.convert("RGB")


def moved(before, after):
    """Pixels of `after` that are more than LEVELS darker than in `before`."""
    return ImageChops.subtract(before, after).point(lambda v: 255 if v > LEVELS else 0).histogram()[255]


def changed(before, after):
    """Pixels whose luminance differs by more than LEVELS between the two."""
    before, after = before.convert("L"), after.convert("L")
    return moved(before, after) + moved(after, before)


def check_shot(view, state, after):
    """The picture's time, once it is this run's next one, of the window's size and not blank."""
    path = out / f"{name}-{view}-{state}.png"
    taken = fresh(path, after)
    with Image.open(path, formats=("PNG",)) as image:
        if image.size != size:
            sys.exit(f"Wrong picture size at {path}")
        if image.convert("RGB").getcolors(1):
            sys.exit(f"Blank picture at {path}")
    print(f"{view} {state}: {path}")
    return taken


def mean_grey(image):
    return ImageStat.Stat(image.convert("L")).mean[0]


def check_first_picture():
    """The report line of the launch that stores nothing, and the limits it misses."""
    after = start
    for state in ("first", "off", "strong"):
        after = check_shot(OPENING_VIEW, state, after)
    first = picture(OPENING_VIEW, "first")
    from_off, from_strong = (changed(first, picture(OPENING_VIEW, state)) for state in ("off", "strong"))
    limit = size[0] * size[1] // 100
    missed = []
    if from_off < limit:
        missed.append(f"opening: the first picture has no stone, off differs in only {from_off} pixels")
    if from_strong >= limit:
        missed.append(f"opening: the first picture differs from the strong stone in {from_strong} pixels")
    line = f"opening: the first picture differs from off in {from_off} pixels, from strong in {from_strong}"
    return line, missed


def read_frames(path):
    """frame_index, elapsed_s and gpu_ms (None when blank) of every row, in file order."""
    try:
        with path.open(newline="") as trace:
            rows = [(int(r["frame_index"]), float(r["elapsed_s"]), Decimal(r["gpu_ms"]) if r["gpu_ms"] else None)
                    for r in csv.DictReader(trace)]
    except (OSError, KeyError, TypeError, ValueError, InvalidOperation) as error:
        sys.exit(f"Malformed frames.csv at {path}: {error!r}")
    if any(ms is not None and not ms.is_finite() for _, _, ms in rows):
        sys.exit(f"Malformed frames.csv at {path}: non-finite GPU time")
    for (before, seen, _), (next_frame, later, _) in zip(rows, rows[1:]):
        if next_frame <= before or later < seen:
            sys.exit(f"Malformed frames.csv at {path}: frame {next_frame} follows frame {before}")
    return rows


def window(rows, first_frame, end_frame, part, parts):
    """Rows of the frames from first_frame to before end_frame in the given part of the interval, cut by
    elapsed time, and those of them whose GPU time counts."""
    inside = [r for r in rows if first_frame <= r[0] < end_frame]
    if not inside:
        return [], []
    first, last = inside[0][1], inside[-1][1]
    low = first + (last - first) * part / parts
    high = first + (last - first) * (part + 1) / parts
    mine = [r for r in inside if low <= r[1] and (r[1] < high or part == parts - 1)]
    if not mine:
        return [], []
    settled = mine[0][1] + SETTLE_S
    return mine, [r for r in mine if r[2] is not None and r[1] >= settled]


def read_card(path):
    """Time, MiB in use, graphics and memory clock in MHz of each sample written whole."""
    samples = []
    for line in path.read_text().splitlines(keepends=True):
        fields = line.split(",")
        if line.endswith("\n") and len(fields) == 4 and all(f.strip().isdigit() for f in fields[1:]):
            samples.append((float(fields[0]), *map(int, fields[1:])))
    if not samples:
        sys.exit(f"No GPU memory and clock samples in {path}")
    return samples


def trace_zero(rows):
    """The wall-clock time of the trace's second zero, by the log's time of the first stone switch."""
    switch = re.search(r"^(\S+Z) .*City stone: [a-z ]+ at frame (\d+)$", text, re.M)
    from_switch = [r[1] for r in rows if r[0] >= int(switch[2])] if switch else []
    if not from_switch:
        sys.exit(f"{log}: no stamped stone switch within {out / 'frames.csv'}")
    return datetime.fromisoformat(switch[1]).timestamp() - from_switch[0]


def clocks_of(timed_rows):
    """The median graphics and memory clock of the seconds the rows cover, None without a sample."""
    if not timed_rows:
        return None
    first, last = (zero + timed_rows[at][1] for at in (0, -1))
    inside = [sample for sample in card if first <= sample[0] <= last]
    return tuple(median(sample[at] for sample in inside) for at in (2, 3)) if inside else None


def describe(clocks):
    if clocks is None:
        return "no clock sample"
    graphics, memory = clocks
    return f"graphics {graphics:.0f} MHz memory {memory:.0f} MHz"


def comparable(one, other):
    return None not in (one, other) and all(
        abs(a - b) <= CLOCK_TOLERANCE * min(a, b) for a, b in zip(one, other))


def budget(rows, view, opening):
    """The verdict of one view's six pairs, whose first switch is switches[opening]."""
    medians, clocks, held, deltas = {}, {}, [], []
    for label, index, part, parts in WINDOWS:
        # Every strong switch has a medium one before it.
        at = opening + index + index // 2 + 1
        first_frame, end_frame = switches[at][1], switches[at + 1][0]
        mine, timed_rows = window(rows, first_frame, end_frame, part, parts)
        span = f"frames {mine[0][0]}-{mine[-1][0]}" if mine else "no frames"
        line = f"{view} {label} {span}: {len(timed_rows)} timed of {len(mine)}"
        if len(timed_rows) < MIN_ROWS:
            held.append(f"{label} has {len(timed_rows)} timed frames, needs {MIN_ROWS}")
        else:
            medians[label] = median(r[2] for r in timed_rows)
            clocks[label] = clocks_of(timed_rows)
            line += f", median {medians[label]:.2f} ms at {describe(clocks[label])}"
        report.append(line)
    for pair in range(1, 7):
        on, off = medians.get(f"strong {pair}"), medians.get(f"off {pair}")
        if on is None or off is None:
            report.append(f"{view} pair {pair}: incomplete")
        else:
            deltas.append(on - off)
            report.append(f"{view} pair {pair}: strong {on:.2f} ms - off {off:.2f} ms = {on - off:+.2f} ms")
            on_clocks, off_clocks = clocks[f"strong {pair}"], clocks[f"off {pair}"]
            if not comparable(on_clocks, off_clocks):
                held.append(f"pair {pair} does not compare, strong at {describe(on_clocks)}, "
                            f"off at {describe(off_clocks)}")
    cost = None
    if len(deltas) == 6:
        offs = [medians[f"off {pair}"] for pair in range(1, 7)]
        off_spread, spread = max(offs) - min(offs), max(deltas) - min(deltas)
        report.append(f"{view}: off windows spread {off_spread:.3f} ms, paired deltas spread {spread:.2f} ms")
        if off_spread <= STABLE_OFF_MS:
            cost = max(deltas)
        else:
            cost = median(deltas)
            if spread > SPREAD_MS:
                held.append(f"paired deltas spread {spread:.2f} ms, over {SPREAD_MS:.2f} ms")
    if held:
        return f"HOLD: at {view} inconclusive, " + "; ".join(held)
    state = "PASS" if cost <= BUDGET_MS else "FAIL"
    return f"{state}: at {view} the strong stone costs {cost:.2f} ms of the {BUDGET_MS:.2f} ms budget"


def write_report():
    (out / f"stone-{'budget' if timed else 'views'}.txt").write_text("\n".join(report) + "\n")


def finish(missed):
    """Writes and prints the report, and notes the missed limits for the walk's end."""
    report.extend(f"MISSED {miss}" for miss in missed)
    write_report()
    print("\n".join(report))
    with missed_limits.open("a") as file:
        file.writelines(f"{kind} run: {miss}\n" for miss in missed)


report = []
verdicts = []
if timed:
    rows = read_frames(out / "frames.csv")
    card = read_card(out / "vram.csv")
    zero = trace_zero(rows)
    verdicts = [f"Stone budget {budget(rows, view, opening_of[view])}" for view in timed]
    report += verdicts
    # Written before any picture test can stop the walk.
    write_report()

if kind == "default":
    line, first_missed = check_first_picture()
    report.append(line)
    finish(first_missed)
    sys.exit()


def check_change(view, off, pictures):
    """A view's report line, and the limits its pictures miss."""
    total = size[0] * size[1]
    counts = {
        state: (moved(off.convert("L"), image.convert("L")), moved(image.convert("L"), off.convert("L")))
        for state, image in pictures.items()
    }
    darker, lighter = counts["strong"]
    missed = []
    limited = view not in RECORDED_VIEWS and not (kind == "views" and view == OPENING_VIEW)
    if limited:
        if darker + lighter < total // 100:
            missed.append(f"{view}: the strong stone did not change the picture ({darker + lighter} pixels)")
        elif darker + lighter <= sum(counts["medium"]):
            missed.append(f"{view}: strong changes no more than medium")
    if view == OPENING_VIEW:
        for state, image in pictures.items():
            shift = mean_grey(image) - mean_grey(off)
            if abs(shift) > MEAN_SHIFT:
                missed.append(f"{view}: the average brightness moved by {shift:+.1f} levels with {state}")
    elif limited and min(darker, lighter) < total // 100:
        missed.append(f"{view}: the blocks did not go both ways ({darker} pixels darker, {lighter} lighter)")
    mean = lambda image: ", ".join(f"{level:.0f}" for level in ImageStat.Stat(image).mean)
    states = "; ".join(
        f"{state} ({mean(pictures[state])}), {darker} pixels darker, {lighter} lighter"
        for state, (darker, lighter) in counts.items()
    )
    return f"{view}: mean colour off ({mean(off)}); {states}", missed


missed = [verdict for verdict in verdicts if not verdict.startswith("Stone budget PASS")]
after = start
for view in views:
    states = ("off", "medium", "strong") + (("off-again",) if view == views[0] else ())
    for state in states:
        after = check_shot(view, state, after)
    off = picture(view, "off")
    line, view_missed = check_change(view, off, {state: picture(view, state) for state in ("medium", "strong")})
    report.append(line)
    missed += view_missed
    if view == views[0]:
        total = size[0] * size[1]
        left = changed(off, picture(view, "off-again"))
        if left >= total // 100:
            missed.append(f"{view}: off again differs from the first off picture in {left} pixels")
        report.append(f"{view}: off again, {left} pixels differ from the first off picture")

if timed:
    def memory_at(view, state):
        taken = (out / f"{name}-{view}-{state}.png").stat().st_mtime
        return min(card, key=lambda sample: abs(sample[0] - taken))[1]

    report += [f"GPU memory at {view}: off {memory_at(view, 'off')} MiB, strong {memory_at(view, 'strong')} MiB"
               for view in views]
    used = [sample[1] for sample in card]
    report.append(f"GPU memory over the run: {min(used)} to {max(used)} MiB "
                  "(whole GPU, other programs included)")
finish(missed)
PYTHON
}

# The limits missed by any run, one a line. They fail the walk at its end.
missed_limits=$(mktemp "$base/stone-missed-limits.XXXXXX")

view_steps 640:360 1
new_run walk-city-stone
printf 'Retained stone evidence at %s\n' "$out"
store_settings "$stored_off"
card_sample > "$out/vram.csv"
(while sleep 1; do card_sample; done) >> "$out/vram.csv" &
sampler=$!
trap 'kill "$sampler" 2>/dev/null || true' EXIT
play 1280x720 -f
kill "$sampler" 2>/dev/null || true
wait "$sampler" 2>/dev/null || true
trap - EXIT
check_run views

view_steps 960:540 0
new_run walk-city-stone-large
printf 'Retained large-window evidence at %s\n' "$out"
store_settings "${large_window[@]}" "$stored_off"
play 1920x1080
check_run large

orbit_steps
new_run walk-city-stone-orbit
printf 'Retained orbit evidence at %s\n' "$out"
store_settings "$stored_off"
play 1280x720 -V
check_run orbit

default_steps
new_run walk-city-stone-default
printf 'Retained default-launch evidence at %s\n' "$out"
store_settings "${large_window[@]}"
play 1920x1080
check_run default
if [ -s "$missed_limits" ]; then
    printf 'The stone walk missed these limits:\n' >&2
    cat "$missed_limits" >&2
    exit 1
fi

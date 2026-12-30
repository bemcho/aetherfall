#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# The weathered stone (LOOK-02 step 4b, on and Strong unless the player chose otherwise), off, medium
# and strong from the same camera. Built from walk_city_buildings.sh's parts. It is not in pwq.json:
# run it by hand, from a checkout whose target/playtest/aetherfall is built, or as a grouped verify
# command.
# Four runs, each on live Home with its own copy of the save, windows and names hidden, noon. The
# first three store game.gfx_city_stone = off, so that KP_1 steps on from off:
#  - views, 1280x720: the opening (970 m) and the six fixed views of reports/look-02-scope.md, each
#    off, medium and strong. What the stone costs is measured by tools/speed/stone.sh.
#  - large, 1920x1080: the same pictures.
#  - orbit, 1280x720, recorded: two slow sweeps around the terrace_ne stop at 40 m, clear of trees and
#    bushes, each forth and back: with the stone strong, then with its fade by pixel width dropped
#    (the shimmer control). This is half an orbit, over the east and north of the stop: to the south
#    and west the camera would be lifted over the Weigh House terraces. The orbit stays at the
#    stop's own 40 m.
#  - default, 1920x1080, stores no stone value: before any stone key, the settled opening has the
#    strong stone. That picture, opening-first, differs from the stone off in at least 1% of its
#    pixels and from strong switched on again in less. At 1280x720 two pictures of the opening differ
#    by as much as the stone changes it. opening-shown is taken as soon as the cover has gone, with
#    the windows and names still up. No limit reads it: look whether the stone is already there.
# A picture that misses its limit does not stop the walk: every picture is taken, the
# orbit too, and the walk fails at the end with the list. At the opening the 1280x720 run only
# records how many pixels changed, as the city fills too little of that picture for a limit.
# Off is the plain city: no mesh wears the stone material. After a switch on, the walk waits for
# the game's "City stone: ready" line before it takes a picture or orbits.
# KP_1 steps off, medium, strong, off; KP_2 drops the fade (home/art/stone.rs). A picture cannot say
# whether the blocks look like old stone, and the walk does not judge swimming or seams: look.
# Every run stores game.gfx_home_look = off, a live Home without screen-space occlusion, and
# game.gfx_aa = smaa itself, so the default does not matter and TAA plays no part: these pictures
# show no damp, and nothing of the look changes between two of them. The water and the steam still
# move, so two pictures from a standing camera can differ in a few pixels. Every run also stores
# game.gardens = off: Ultra, the default, plants over the stone and its plants sway.
# The Weigh House's south front has no preset. The walk reaches it from street_ne by wheel, middle
# drag and right drag, from the layout's numbers (centre 9,-108, size 209x227 m: the front is near
# 9,5). Check that picture's framing.
# A city that marks a border between rock and paving (R7) gets two more views in both picture runs,
# border-near and border-far. Every run's last "City border: meshes with the border material=N"
# must count exactly the marked primitives of the detail tier, which is the one the game loads, those
# of the seams part (island-seams.glb) included where the city's register names it, and there may be
# no other "City border:" line. The pictures are only recorded: whether the seam looks
# soft is for the eye. An unmarked city (R6) is walked as before and must log no "City border:" line
# at all.
set -eu
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
# Use the live camera path with motion enabled.
walk_omit_flag --reduce-motion

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

# The primitives of the detail tier that wear a material marked for city_border.wesl to mix. A model
# that is missing, broken or not in the city's register ends the walk.
marked_primitives() {
    python3 -B - "$AETHERFALL_CITY_DIR" <<'PYTHON'
import json
from pathlib import Path
import struct
import sys

# The marked materials of home/art/stone/border.rs, by module file and exact name.
MARKS = {
    "island.glb": ["Warm paving | bank", "Sunwarmed rift | bank", "Basalt | sand"],
    "street-slopes-and-retaining-edges.glb": [
        "Warm paving | bank",
        "Sunwarmed rift | to rock-floor",
        "Sandstone courses | to bank-rock",
    ],
    "island-seams.glb": [
        "Rock floor | to bank-rock",
        "Warm paving | to bank-rock",
        "Rock floor | to rift",
        "Warm paving | to rift",
        "Sunwarmed rift | to rock-floor",
        "Sunwarmed rift | to flags",
        "Basalt | to flags",
        "Basalt | to rock-floor",
        "Basalt | sand | to flags",
        "Basalt | sand | to rock-floor",
    ],
}
# A city from before the seams part (r17 and older) has none, on disk or in its register.
SEAMS_PART = "island-seams.glb"
HEADER = struct.Struct("<4sIII4s")


def registered_models(city):
    """The file names of the detail models the city's register names: the game loads no others."""
    registers = list(city.glob("release-*/parts.json"))
    if len(registers) != 1:
        raise ValueError(f"expected one register, found {len(registers)}")
    try:
        parts = json.loads(registers[0].read_bytes())["parts"]
        return {Path(part["detail"]["file"]).name for part in parts}
    except (ValueError, LookupError, TypeError) as error:
        raise ValueError(f"{registers[0]}: {error!r}") from error


def primitive_materials(path):
    """The material name of each primitive of a glTF binary, from its JSON chunk alone."""
    try:
        with path.open("rb") as model:
            magic, version, size, length, kind = HEADER.unpack(model.read(HEADER.size))
            if (magic, version, kind) != (b"glTF", 2, b"JSON"):
                raise ValueError("no glTF 2.0 binary")
            if size != path.stat().st_size or HEADER.size + length > size:
                raise ValueError("not as long as its header says")
            document = json.loads(model.read(length))
        names = dict(enumerate(material.get("name") for material in document.get("materials", [])))
        return [names[primitive["material"]]
                for mesh in document["meshes"]
                for primitive in mesh["primitives"] if "material" in primitive]
    except (ValueError, LookupError, TypeError, AttributeError, struct.error) as error:
        raise ValueError(f"{path}: {error!r}") from error


def count_marked(city):
    registered = registered_models(city)
    count = 0
    for file, materials in MARKS.items():
        path = city / "modules/detail" / file
        if file not in registered:
            if file == SEAMS_PART and not path.exists():
                continue
            raise ValueError(f"the register does not name {file}")
        count += sum(name in materials for name in primitive_materials(path))
    return count


city = Path(sys.argv[1])
try:
    print(count_marked(city))
except (OSError, ValueError) as error:
    sys.exit(f"Cannot read the city's models at {city}: {error}")
PYTHON
}

# Sets the checkout, the walker, the saved Month and the game's inputs.
stone_setup() {
    tree=${PWQ_TREE:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)}
    base="$tree/target/playtest"
    binary="$base/aetherfall"
    [[ $tree = /* && ! -L $tree/target && ! -L $base && ! -L $binary && -f $binary && -x $binary ]] ||
        fail "Expected a built binary at $binary"
    # The DF walker takes these three to keep its output in this checkout.
    export PWQ_TREE="$tree" PWQ_OUT="${PWQ_OUT:-$base}" PWQ_GPU_TARGET="${PWQ_GPU_TARGET:-90}"
    [[ $PWQ_OUT = /* && -d $PWQ_OUT && $PWQ_GPU_TARGET = 90 ]] || fail 'Expected a PWQ_OUT folder and PWQ_GPU_TARGET=90'
    walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    [ -x "$walk" ] || fail "DF walker unavailable at $walk"
    # Keep both inputs independent of scratch XDG roots and each other's WALK override.
    export AETHERFALL_CITY_DIR="${AETHERFALL_CITY_WALK_DIR:-$walk_installed_city}"
    export AETHERFALL_CITY_LAYOUT_DIR="${AETHERFALL_CITY_WALK_LAYOUT_DIR:-$walk_installed_city}"
    unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
    export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
    export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
    umask 077
    cd "$tree"
    fixture="$tree/data/home/saves/board_day8.ron"
}

# walk_city_buildings.sh's pinned fixture. Neither value comes from the game under test.
fixture_sha=7417d753713bad9c0adbaf2d5b387002ed2f573dd52c47d111a82c426fd56a73
digest=fc46364c22de369c

# The steps of one run, the events it must log in order and its views.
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
    centre=$1 steps='' views=() expected=()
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
# The two preset stops the measurement shares with the views.
go_to_street_ne() {
    preset KP_Divide 'street_ne x=120 y=-223 distance=40'
}

go_to_the_canal() {
    preset KP_5 'canal yaw=0 pitch=30 x=185 y=165 distance=40'
}

# From street_ne: out to about 400 m, two ground drags to the south front, in to about 60 m and down
# to a 25 degree tilt.
go_to_the_weigh_house() {
    steps+=" scroll:-11 at:$centre drag:2:137:-282:0.5:0.2 at:$centre drag:2:137:-282:0.5:0.2"
    steps+=" at:$centre scroll:9 at:$centre drag:3:0:-153:0.5:0.2"
}

# The street preset keeps the low tilt of the view before it.
go_to_street_e() {
    preset KP_Multiply 'street_e x=138 y=-183 distance=40'
}

# $1 = the middle of the window.
view_steps() {
    start_steps "$1"
    capture opening
    go_to_street_ne
    capture street-ne
    go_to_the_weigh_house
    capture weigh-house
    go_to_street_e
    capture street-e
    building semicolon site-18-east-exchange 0 50 368 31
    capture roof
    building apostrophe garden-04-south-loggia 0 35 -90 314
    capture garden
    go_to_the_canal
    capture canal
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
    steps+=' at:640:360 drag:3:0:-153:0.5:0.2'
    # From the yaw of 0 the game starts with to the sweep's 40.
    steps+=' at:640:360 drag:3:-175:0:1:0.2'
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
    walk_settings 'game.gfx_home_look = off' 'game.gfx_aa = smaa' 'game.gardens = off' "$@" \
        > "$out/data/aetherfall/settings.txt"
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
# $1 = the kind of run: views, large, orbit or default.
check_run() {
    python3 -B - "$1" "$out" "$save" "$digest" "${views[*]}" "$missed_limits" \
        "$marked" "${expected[@]}" <<'PYTHON'
from pathlib import Path
import re
import sys

from PIL import Image, ImageChops, ImageStat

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
views = sys.argv[5].split()
missed_limits, marked, events_wanted = Path(sys.argv[6]), int(sys.argv[7]), sys.argv[8:]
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
# The game's graphics memory lines, written when the city shows and at quit. Their figures differ
# from run to run, so a line of exactly one of these two forms is no event of this walk.
MEMORY_LINE = re.compile(
    r"Home: graphics memory moment="
    r"(?:home-shown use_mib=[0-9]+ first_budget_mib=[0-9]+ card_mib=[0-9]+"
    r"(?: reading=may-be-before-the-moment)?"
    r"|quit peak_mib=[0-9]+ first_budget_mib=[0-9]+ card_mib=[0-9]+)"
)
events = [line for line in lines if line.startswith(
    ("Home view", "Home:", "Home windows", "Home picked", "Home fly", "Home arrived")
) and not MEMORY_LINE.fullmatch(line)]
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
    switched = ["medium", "strong", "off"] * len(views)
wanted = [mark for state in switched for mark in ([state] if state == "off" else [state, "ready"])]
if [state for state, _ in marks] != wanted or [f for _, f in marks] != sorted({f for _, f in marks}):
    sys.exit(f"{log}: Expected the stone switches {wanted}, saw {marks}")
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


def finish(missed):
    """Writes and prints the report, and notes the missed limits for the walk's end."""
    report.extend(f"MISSED {miss}" for miss in missed)
    (out / "stone-views.txt").write_text("\n".join(report) + "\n")
    print("\n".join(report))
    with missed_limits.open("a") as file:
        file.writelines(f"{kind} run: {miss}\n" for miss in missed)


report = []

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


missed = []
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

finish(missed)
PYTHON
}

main() {
    [ "$#" -eq 0 ] || fail 'The stone walk takes no arguments'
    stone_setup
    marked=$(marked_primitives)
    # The limits missed by any run, one a line. They fail the walk at its end.
    missed_limits=$(mktemp "$base/stone-missed-limits.XXXXXX")

    view_steps 640:360
    new_run walk-city-stone
    printf 'Retained stone evidence at %s\n' "$out"
    store_settings "$stored_off"
    play 1280x720
    check_run views

    view_steps 960:540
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
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

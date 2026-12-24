#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -eu
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
# Seven buildings of the city and the canal, each flown to with its preset key in live Home at
# 1280x720. At the canal KP_0 (water.rs WATER_TIMING_KEY) hides the water, shows it and hides it
# again, and the hidden picture must differ from the shown one. What the water costs is measured by
# tools/speed/buildings.sh.
# Use the live camera path with motion enabled.
walk_omit_flag --reduce-motion

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

# From `af-headless home-rerecord --all` at home layout 9, whose Months were compared with the old
# rules' day by day. Neither value comes from the game under test.
fixture_sha=46eb34aa4328e60f5627aa066a3c52bc740d3ed51cc9f80c2b618bb7c96540c6
digest=ff1ac78a6bc92b18

# Checks the grouped verify and sets the checkout, the walker and the game's inputs.
buildings_setup() {
    tree=${PWQ_TREE:?Run in grouped DF verify}
    [[ $tree = /* && ${PWQ_OUT:-} = /* && -d $PWQ_OUT && $(pwd -P) = "$tree" &&
        ${PWQ_GPU_TARGET:-} = 90 ]] || fail 'Expected grouped DF verify in its pinned checkout'
    base="$tree/target/playtest"
    binary="$base/aetherfall"
    [[ ! -L $tree/target && ! -L $base && ! -L $binary && -f $binary && -x $binary ]] ||
        fail "Expected queued binary at $binary"
    walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
    [ -x "$walk" ] || fail "DF walker unavailable at $walk"
    # Keep both inputs independent of scratch XDG roots and each other's WALK override.
    export AETHERFALL_CITY_DIR="${AETHERFALL_CITY_WALK_DIR:-$walk_installed_city}"
    export AETHERFALL_CITY_LAYOUT_DIR="${AETHERFALL_CITY_WALK_LAYOUT_DIR:-$walk_installed_city}"
    unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
    export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
    export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
    umask 077
    fixture="$tree/data/home/saves/board_day8.ron"
}

# The steps of a launch and the events its log must hold, built by the functions below.
steps=''
expected=()
# waitlog advances through the log. Also compare the entire event sequence below
# so a skipped, repeated or incorrect stop cannot be hidden by a later match.
expect_event() {
    expected+=("$1")
    steps+=" waitlog:(?:^|:\s)${1// /\\s}\$:60"
}

load_the_month() {
    expect_event "Home view: live Home at tick 1800 hash $digest"
    expect_event 'Home: new city ready'
    steps+=' at:640:360 sleep:1'
}

hide_the_windows() {
    steps+=' key:F1:0.2'
    expect_event 'Home windows: Hidden'
}

# The canal stop (input.rs CANAL_STOP): 40 m from the flowing water.
go_to_the_canal() {
    steps+=' key:KP_5:0.2'
    expect_event 'Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40'
    steps+=' sleep:2'
}

# toggle_water STATE: KP_0 and the line that says the water is now STATE.
toggle_water() {
    steps+=" key:KP_0:0.2 waitlog:(?:^|:\s)City\swater:\s$1\sat\sframe\s[0-9]+\$:15"
}

walk_steps() {
    local key id x y yaw pitch
    load_the_month
    steps+=' shot:opening'
    hide_the_windows
    # The arrival is emitted after OrbitCameraSystems, never by the preset key.
    while read -r key id x y yaw pitch; do
        steps+=" key:$key:0.2"
        expect_event "Home arrived building id=$id tier=detail yaw=$yaw pitch=$pitch x=$x y=$y distance=40"
        steps+=" sleep:2 shot:$id"
    done <<'STOPS'
comma south-works 298 39 180 35
period site-21-north-rotunda 80 -306 -20 32
slash north-works 292 -5 0 35
semicolon site-18-east-exchange 368 31 0 50
apostrophe garden-04-south-loggia -90 314 0 35
backslash rc-26-west-terrace-corner -92 -173 -90 60
grave rc-80-west-edge-lodge -431 -172 -90 30
STOPS
    go_to_the_canal
    steps+=' shot:canal'
    toggle_water Hidden
    steps+=' sleep:1'
    toggle_water Shown
    steps+=' sleep:1'
    toggle_water Hidden
    steps+=' sleep:1 shot:canal-hidden'
}

# prepare_launch NAME: a fresh output folder walk-NAME.* with its own copy of the pinned save, and
# SMAA antialiasing, stored here, so the default does not matter: under TAA no two pictures of
# one view are alike. Gardens Off: Ultra, the default, plants over what these pictures compare.
prepare_launch() {
    out=$(mktemp -d "$base/walk-$1.XXXXXX")
    tag=${out##*/walk-}
    mkdir "$out/scratch"
    mkdir -p "$out/data/aetherfall"
    walk_settings 'game.gfx_aa = smaa' 'game.gardens = off' > "$out/data/aetherfall/settings.txt"
    save="$out/scratch/board_day8.ron"
    cp "$fixture" "$save"
    printf '%s  %s\n' "$fixture_sha" "$save" | sha256sum --check --status ||
        fail 'Unexpected board_day8 fixture'
    printf 'Retained building evidence at %s\n' "$out"
    : > "$out/.capture-start"
}

# play_launch SIZE [WALKER OPTION...]: the built steps. The DF walker sends F12 and checks shutdown.
play_launch() {
    local size=$1
    shift
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
        -S "$size" -T 600 -F 0 -r 'Home shown after' "$@" -i "$steps" \
        -- "${walk_still_flags[@]}" --no-sky --home --continue --home-save "$save"
}

# The log and the pictures of the walk's launch.
buildings_judge() {
    python3 -B - "$out" "$save" "$digest" "${expected[@]}" <<'PYTHON'
from pathlib import Path
import re
import sys


def fresh(path, after):
    if path.is_symlink() or not path.is_file() or path.stat().st_mtime_ns <= after:
        sys.exit(f"Missing, stale or out-of-order evidence at {path}")
    return path.stat().st_mtime_ns


new = Path(sys.argv[1])
save, digest = sys.argv[2:4]
log = new / "game.log"
fresh(log, (new / ".capture-start").stat().st_mtime_ns)
text = log.read_text(errors="replace")
bad = re.search(
    r"(?-i:\bERROR\b)|panicked at|device lost|wgpu (?:validation )?error|loading cover expired"
    r"|old city|legacy city|city.*fall(?:back|ing back)|fall(?:back|ing back).*city"
    r"|set[ -]aside|kept as |save failed"
    r"|Home speed: [123]x|\ufffd", text, re.I,
)
if bad:
    sys.exit(f"{log}: unexpected {bad[0]}")
if not re.search(r"(?:^|: )Agent playtest quit shortcut: F12$", text, re.M):
    sys.exit(f"{log}: missing F12 quit contract")

# Accept plain lines or tracing prefixes. Keep the whole event, including
# trailing junk, so a second malformed record cannot hide beside a valid one.
lines = re.findall(r"(?:^|: )(Home\b.*)$", text, re.M)
load = f"Home 1800: loaded {save} hash {digest}"
if re.search("city unavailable", text, re.I):
    sys.exit(f"{log}: city unavailable")
from PIL import Image

records = [line for line in lines if re.match(r"Home \d", line)]
saved = f"Home 1800: saved {save} hash {digest}"
if records not in ([load], [load, saved]):
    sys.exit(f"{log}: expected pinned load and optional matching quit save, saw {records}")
shown = [line for line in lines if line.startswith("Home shown")]
if len(shown) != 1 or not re.fullmatch(r"Home shown after \d+ ms", shown[0]):
    sys.exit(f"{log}: expected one Home opening")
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
if events != sys.argv[4:] or lines.index(load) > lines.index("Home windows: Hidden"):
    sys.exit(f"{log}: expected ordered live view and building arrivals, saw {events}")
print(f"Loaded and live Home at tick 1800 hash {digest}")

after = (new / ".capture-start").stat().st_mtime_ns
pictures = set()
buildings = [event for event in events if event.startswith("Home arrived building ")]
shots = ["opening"] + [event.split()[3].removeprefix("id=") for event in buildings]
if len(shots) != 8 or len(set(shots)) != 8:
    sys.exit("Expected seven distinct buildings")
shots += ["canal", "canal-hidden"]
for shot in shots:
    path = new / f"{new.name.removeprefix('walk-')}-{shot}.png"
    after = fresh(path, after)
    with Image.open(path, formats=("PNG",)) as image:
        if image.size != (1280, 720):
            sys.exit(f"Wrong picture size at {path}")
        image.verify()
    with Image.open(path) as image:
        rgb = image.convert("RGB")
        pixels = rgb.tobytes()
        if rgb.getcolors(1) or pixels in pictures:
            sys.exit(f"Blank or repeated picture at {path}")
        pictures.add(pixels)
    print(f"{shot}: {path}")
print("Manual review required for each detail view. Record terrain, foliage, stone, "
      "door obstruction and missing art. No distance tier is shown.")


def picture(shot):
    with Image.open(new / f"{new.name.removeprefix('walk-')}-{shot}.png") as image:
        return image.convert("RGB")


# Hiding the water must change the canal picture: at least 1% of it by more than 12 levels.
shown, hidden = picture("canal").tobytes(), picture("canal-hidden").tobytes()
changed = sum(1 for i in range(0, len(shown), 3)
              if max(abs(shown[i + c] - hidden[i + c]) for c in range(3)) > 12)
if changed < 1280 * 720 // 100:
    sys.exit(f"Hiding the water did not change the canal picture ({changed} pixels)")
print(f"canal: hiding the water changed {changed} pixels. Manual review: static canal bed and "
      "flow sheet overlap (no flicker or stripes where they meet), canal-hidden shows the bed.")

marks = [(m[1], int(m[2])) for m in re.finditer(r"(?:^|: )City water: (Hidden|Shown) at frame (\d+)$", text, re.M)]
if [state for state, _ in marks] != ["Hidden", "Shown", "Hidden"] or [f for _, f in marks] != sorted({f for _, f in marks}):
    sys.exit(f"{log}: Expected the water hidden, shown and hidden again, saw {marks}")
PYTHON
}

main() {
    [ "$#" -eq 0 ] || fail 'The building walk takes no arguments'
    buildings_setup
    walk_steps
    prepare_launch city-buildings
    play_launch 1280x720
    buildings_judge
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -eu
. "$(dirname "$0")/walk_flags.sh"
# Step 7a needs the actual trips, including their end positions.
walk_omit_flag --reduce-motion

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'The live city walk takes no arguments'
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
# From `af-headless home-rerecord --all` at home layout 9, whose Months were compared with the old
# rules' day by day. Neither value comes from the game under test.
fixture_sha=46eb34aa4328e60f5627aa066a3c52bc740d3ed51cc9f80c2b618bb7c96540c6
digest=ff1ac78a6bc92b18
# waitlog advances through the log. Also compare the entire event sequence below
# so a skipped, repeated or incorrect stop cannot be hidden by a later match.
steps=''
expected=()
# Wait for a game line. Home events also join the ordered list check_run compares.
wait_for() {
    steps+=" waitlog:(?:^|:\s)${1// /\\s}\$:60"
}

expect_event() {
    expected+=("$1")
    wait_for "$1"
}

expect_event "Home view: live Home at tick 1800 hash $digest"
expect_event 'Home: new city ready'
steps+=' at:640:360 sleep:1 shot:opening key:F1:0.2'
expect_event 'Home windows: Hidden'
# Live name chips take clicks (the label fan, 2026-12-21): L takes them away while the walk clicks
# roofs, so a chip fanned over a roof cannot take the click meant for the roof.
steps+=' key:L:0.2'
wait_for 'City names: Hidden'
# Projected roof pixels at the zoom-out stop, then the step 6b centre in metres.
# The next projection starts at the preceding arrival, with Tree Wall last. Re-measured on
# release 2c4e6706-r9 with test_city_label_distribution.py's first-hit mirror: each pixel and the
# pixels 2 px around it hit only its place. The Tally Wall's slab and the Covenant Lamp's tower are
# too small for more.
while read -r place px py x y; do
    steps+=" at:640:360 sleep:0.3 scroll:-36 sleep:1 at:$px:$py sleep:0.3 drag:1:0:0:0.2"
    expect_event "Home picked $place"
    expect_event "Home fly to $place"
    expect_event "Home arrived $place x=$x y=$y distance=300"
done <<'PLACES'
bench_hall_1 588 386 -141 279
bench_hall_2 596 344 -263 235
covenant_lamp 723 360 -34 244
tally_wall 630 324 -62 141
plot_2 577 256 -251 -241
plot_1 619 360 -309 -241
weigh_house 763 403 9 -108
vault 709 342 203 -175
watch_stair 718 336 420 -240
cradle 581 462 271 73
tree_wall 644 406 283 222
PLACES

# Agent playtest LookAt presets, yaw 0 and pitch 60 degrees. Keep the two
# roof stress shots, then take the clear street views from the asset ray audit.
steps+=' at:640:360 key:bracketleft:0.2'
expect_event 'Home arrived terrace_ne x=101 y=-210 distance=40'
steps+=' sleep:1 shot:terrace-ne key:bracketright:0.2'
expect_event 'Home arrived terrace_e x=100 y=-183 distance=40'
steps+=' sleep:1 shot:terrace-e key:KP_Divide:0.2'
expect_event 'Home arrived street_ne x=120 y=-223 distance=40'
steps+=' sleep:1 shot:street-ne key:KP_Multiply:0.2'
expect_event 'Home arrived street_e x=138 y=-183 distance=40'
steps+=' sleep:1 shot:street-e key:KP_Add:0.2'
expect_event 'Home arrived north_row x=175 y=-235 distance=40'
steps+=' sleep:1 shot:north-row key:KP_Subtract:0.2'
expect_event 'Home arrived compass_vault x=205 y=-132 distance=40'
steps+=' sleep:1 shot:compass-vault'

# The label fan at five poses (design 2026-12-21-city-label-fan). A pick on the Tally Wall's roof
# from the Compass Vault stop brings the focus back next to the opening's
# (tools/test_city_label_distribution.py projects the pixel), and six notches out from the 300 m
# arrival stand about 1,060 m off, zoomed while the windows are hidden: a shown window takes the
# wheel. A click on the sky (60:400, no place under it at that pose) clears the selection, so
# the picked place's window does not come back in full and leave the names no room. F1 shows
# the windows and with them the tree wall board the tree_wall stop opened, over most of the
# Table; a click on its Close (280:146 at 1280x720) shuts it while L still hides the names. L
# then shows them, and check_label_fan judges the fan from that line on: if the Close missed,
# the names under the board find no spot and it fails on hidden= (verify 75b41704 logged
# hidden=6 at this pose). The windows stay for all five poses: F1 hides the Table names with
# them, and the names must keep off every window. 640:360 and 900:420 stand clear of the
# windows, so the wheel and the right-drags reach the camera. The right-drags turn 0.004 rad a
# pixel (gt_camera), so three of 280 px pass the 86 degree limit (labels-topdown) and three back
# pass the 12 degree one (labels-low); 200 px down then stands at about 58 degrees for
# labels-222m (seven notches in: about 245 m) and labels-2400m.
steps+=' at:640:360 sleep:0.3 scroll:-36 sleep:1 at:537:448 sleep:0.3 drag:1:0:0:0.2'
expect_event 'Home picked tally_wall'
expect_event 'Home fly to tally_wall'
expect_event 'Home arrived tally_wall x=-62 y=141 distance=300'
steps+=' at:640:360 scroll:-6 sleep:1 at:60:400 sleep:0.3 drag:1:0:0:0.2 sleep:0.5 key:F1:0.2'
expect_event 'Home windows: Shown'
steps+=' at:280:146 sleep:0.3 drag:1:0:0:0.2 sleep:0.5 key:L:0.2'
wait_for 'City names: Shown'
steps+=' sleep:1 shot:labels-opening'
steps+=' at:900:420 drag:3:0:280:0.3 at:900:420 drag:3:0:280:0.3 at:900:420 drag:3:0:280:0.3'
steps+=' sleep:1 shot:labels-topdown'
steps+=' at:900:420 drag:3:0:-280:0.3 at:900:420 drag:3:0:-280:0.3 at:900:420 drag:3:0:-280:0.3'
steps+=' sleep:1 shot:labels-low'
steps+=' at:900:420 drag:3:0:200:0.3 at:640:360 scroll:7 sleep:1 shot:labels-222m'
steps+=' scroll:-36 sleep:1 shot:labels-2400m'

# The walker gives each run private XDG roots, sends F12 and waits for clean
# shutdown. Keep saves and their sibling slots separate from walker artifacts.
visit() {
    local kind=$1 out tag save ready inputs
    out=$(mktemp -d "$base/walk-home-city-$kind.XXXXXX")
    tag=${out##*/walk-}
    mkdir "$out/scratch"
    # SMAA, stored by the walk itself, so the default does not matter: under TAA no two pictures of
    # one view are alike. Gardens Off: Ultra, the default, plants over the roofs that are clicked.
    mkdir -p "$out/data/aetherfall"
    walk_settings 'game.gfx_aa = smaa' 'game.gardens = off' > "$out/data/aetherfall/settings.txt"
    save="$out/scratch/board_day8.ron"
    cp "$fixture" "$save"
    printf '%s  %s\n' "$fixture_sha" "$save" | sha256sum --check --status ||
        fail 'Unexpected board_day8 fixture'
    local AETHERFALL_CITY_DIR=$AETHERFALL_CITY_DIR
    local AETHERFALL_CITY_LAYOUT_DIR=$AETHERFALL_CITY_LAYOUT_DIR
    if [[ $kind == live ]]; then
        ready='Home shown after'
        inputs=$steps
    else
        AETHERFALL_CITY_DIR="$out/art"
        AETHERFALL_CITY_LAYOUT_DIR="$out/layout"
        if [[ $kind == invalid ]]; then
            mkdir -p "$out/art/threshold" "$out/art/release-2c4e6706" "$out/layout"
            printf 'invalid\n' > "$out/art/threshold/placement.json"
            printf 'invalid\n' > "$out/art/release-2c4e6706/parts.json"
            printf 'invalid\n' > "$out/layout/table_city.ron"
            printf 'invalid\n' > "$out/layout/heights.bin"
        fi
        ready="Home: city unavailable reason=$kind"
        inputs='sleep:1'
        snapshot "$out/scratch" > "$out/before"
    fi
    printf 'Retained Home %s evidence at %s\n' "$kind" "$out"
    : > "$out/.capture-start"
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
        -S 1280x720 -T 600 -F 0 -r "$ready" -i "$inputs" \
        -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" --home --continue --home-save "$save"
    if [[ $kind != live ]]; then
        snapshot "$out/scratch" > "$out/after"
        cmp "$out/before" "$out/after" || fail "Changed scratch tree in $out"
    fi
    check_run "$out" "$kind" "$save" "$digest" "${expected[@]}"
    if [[ $kind == live ]]; then
        # The districts in view (hidden, but they keep their room in the fan), the place names, the
        # Library and the nine names on the Tally Wall.
        python3 -B "$(dirname "$0")/check_label_fan.py" "$out/game.log" --expect-shown 20 \
            --after 'City names: Shown' ||
            fail "The label fan failed its own count in $out"
    fi
}

snapshot() {
    # Include the directory itself for transient creations, and ctime/inode
    # for same-byte rewrites or replacement. Reading may change atime.
    find "$1" -printf '%p\0%y %D %i %n %m %U %G %s %T@ %C@\0'
    [[ -f $1/board_day8.ron && ! -L $1/board_day8.ron ]] || fail 'Lost scratch save'
    sha256sum "$1/board_day8.ron"
}

check_run() {
python3 -B - "$@" <<'PY'
from pathlib import Path
import re
import sys


def fresh(path, after):
    if path.is_symlink() or not path.is_file() or path.stat().st_mtime_ns <= after:
        sys.exit(f"Missing, stale or out-of-order evidence at {path}")
    return path.stat().st_mtime_ns


new = Path(sys.argv[1])
kind, save, digest = sys.argv[2:5]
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
if kind == "live" and re.search("city unavailable", text, re.I):
    sys.exit(f"{log}: city unavailable")
if kind != "live":
    # Runtime must count actual steps and filesystem operations through quit.
    refusal = f"Home: city unavailable reason={kind}"
    stopped = "Home: city stopped steps=0 writes=0 renames=0"
    lines = [line for line in lines if not line.startswith("Home news: ")]
    if lines not in ([refusal, stopped], [load, refusal, stopped]):
        sys.exit(f"{log}: expected city refusal and zero activity through quit, saw {lines}")
    if re.search(r"Game ready|city ready|live Home|\b(?:saved|saving|renamed|slot|stepped)\b",
                 text, re.I):
        sys.exit(f"{log}: unexpected activity during refusal")
    sys.exit(0)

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
if events != sys.argv[5:] or lines.index(load) > lines.index("Home windows: Hidden"):
    sys.exit(f"{log}: expected ordered live view, picks, flights and arrivals, saw {events}")
print(f"Loaded and live Home at tick 1800 hash {digest}")

after = (new / ".capture-start").stat().st_mtime_ns
pictures = set()
for shot in ("opening", "terrace-ne", "terrace-e", "street-ne", "street-e",
             "north-row", "compass-vault", "labels-opening", "labels-topdown", "labels-low",
             "labels-222m", "labels-2400m"):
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
print(f"Manual review required in {new}. Check framing and missing art in all twelve shots "
      "(L hides the names from terrace-ne to compass-vault), "
      "roof clipping at both terraces, clear street sightlines at NE and E, "
      "building visibility at North Row and Compass Vault (40 m), and in the five labels-* "
      "shots that every name points at its own building, clear of the windows and of each other.")
PY

}

visit live
visit missing
visit invalid

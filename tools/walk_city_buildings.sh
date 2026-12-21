#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -eu
. "$(dirname "$0")/walk_flags.sh"
# Use the live camera path with motion enabled.
walk_omit_flag --reduce-motion

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'The building walk takes no arguments'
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
export AETHERFALL_CITY_DIR="${AETHERFALL_CITY_WALK_DIR:-/home/bemcho/.local/share/aetherfall/city}"
export AETHERFALL_CITY_LAYOUT_DIR="${AETHERFALL_CITY_WALK_LAYOUT_DIR:-/home/bemcho/.local/share/aetherfall/city}"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
umask 077
fixture="$tree/data/home/saves/board_day8.ron"
# Pre-cutover verify f030ceb87dea45e68833d29ea0bd9ff5 on 6e234db1,
# group 27 lines 17, 34 and 52. Neither value comes from the game under test.
fixture_sha=7d1a3448cc91c7b563f78a0ba809211ce2f920f737e26cc41c069a2ca0534621
digest=43696610d6c33818
# waitlog advances through the log. Also compare the entire event sequence below
# so a skipped, repeated or incorrect stop cannot be hidden by a later match.
steps=''
expected=()
expect_event() {
    expected+=("$1")
    steps+=" waitlog:(?:^|:\s)${1// /\\s}\$:60"
}

expect_event "Home view: live Home at tick 1800 hash $digest"
expect_event 'Home: new city ready'
steps+=' at:640:360 sleep:1 shot:opening key:F1:0.2'
expect_event 'Home windows: Hidden'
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

out=$(mktemp -d "$base/walk-city-buildings.XXXXXX")
tag=${out##*/walk-}
mkdir "$out/scratch"
save="$out/scratch/board_day8.ron"
cp "$fixture" "$save"
printf '%s  %s\n' "$fixture_sha" "$save" | sha256sum --check --status ||
    fail 'Unexpected board_day8 fixture'
printf 'Retained building evidence at %s\n' "$out"
: > "$out/.capture-start"
# The DF walker sends F12 and checks shutdown.
"$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
    -S 1280x720 -T 600 -F 0 -r 'Home shown after' -i "$steps" \
    -- "${walk_still_flags[@]}" --no-sky --home --continue --home-save "$save"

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
    r"|Home speed: [13]x|\ufffd", text, re.I,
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
events = [line for line in lines if line.startswith(
    ("Home view", "Home:", "Home windows", "Home picked", "Home fly", "Home arrived")
)]
if events != sys.argv[4:] or lines.index(load) > lines.index("Home windows: Hidden"):
    sys.exit(f"{log}: expected ordered live view and building arrivals, saw {events}")
print(f"Loaded and live Home at tick 1800 hash {digest}")

after = (new / ".capture-start").stat().st_mtime_ns
pictures = set()
shots = ["opening"] + [event.split()[3].removeprefix("id=") for event in events[3:]]
if len(shots) != 8 or len(set(shots)) != 8:
    sys.exit("Expected seven distinct buildings")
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
PYTHON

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
# Only the offline fake walker supplies the WALK overrides.
export AETHERFALL_CITY_DIR=${AETHERFALL_CITY_WALK_DIR:-/home/bemcho/.local/share/aetherfall/city}
export AETHERFALL_CITY_LAYOUT_DIR=${AETHERFALL_CITY_WALK_LAYOUT_DIR:-/home/bemcho/Projects/RustWorld/aetherfall.worktrees/reports/city-step6b-layout-07f1325}
[[ -d $AETHERFALL_CITY_DIR && -f $AETHERFALL_CITY_LAYOUT_DIR/table_city.ron &&
    -f $AETHERFALL_CITY_LAYOUT_DIR/heights.bin ]] || fail 'Missing city art or layout bundle'

unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
umask 077
fixture="$tree/data/home/saves/board_day8.ron"
old=$(mktemp -d "$base/walk-home-old-city.XXXXXX")
new=$(mktemp -d "$base/walk-home-new-city.XXXXXX")
for out in "$old" "$new"; do
    cp "$fixture" "$out/board_day8.ron"
done

visit() {
    local out=$1 steps=$2
    shift 2
    local save="$out/board_day8.ron" tag=${out##*/walk-}
    cmp "$fixture" "$save" || fail "Changed scratch save at $save"
    printf 'Retained live Home evidence at %s\n' "$out"
    : > "$out/.capture-start"
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
        -S 1280x720 -T 600 -F 0 -r 'Home shown after' -i "$steps" \
        -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" --home --continue --home-save "$save" "$@"
}

live='waitlog:Home\sview:\slive\sHome\sat\stick\s1800\shash\s[0-9a-f]{16}$:60'
visit "$old" "$live"
# waitlog advances through the log. Also compare the entire event sequence below
# so a skipped, repeated or incorrect stop cannot be hidden by a later match.
steps=$live
expected=()
expect_event() {
    expected+=("$1")
    steps+=" waitlog:(?:^|:\s)${1// /\\s}\$:60"
}

expect_event 'Home: new city ready'
steps+=' at:640:360 sleep:1 shot:opening key:F1:0.2'
expect_event 'Home windows: Hidden'
# Projected roof pixels at the zoom-out stop, then the step 6b centre in metres.
# The next projection starts at the preceding arrival, with Tree Wall last.
while read -r place px py x y; do
    steps+=" at:640:360 sleep:0.3 scroll:-36 sleep:1 at:$px:$py sleep:0.3 drag:1:0:0:0.2"
    expect_event "Home picked $place"
    expect_event "Home fly to $place"
    expect_event "Home arrived $place x=$x y=$y distance=300"
done <<'PLACES'
bench_hall_1 588 382 -141 279
bench_hall_2 596 341 -263 235
covenant_lamp 724 355 -34 244
tally_wall 626 325 -71 172
plot_2 561 242 -309 -228
plot_1 640 347 -309 -270
weigh_house 764 386 9 -108
vault 710 332 203 -175
watch_stair 719 333 420 -240
cradle 581 459 271 73
tree_wall 645 403 283 222
PLACES

# Agent playtest LookAt presets, yaw 0 and pitch 60 degrees.
steps+=' at:640:360 key:bracketleft:0.2'
expect_event 'Home arrived terrace_ne x=101 y=-210 distance=40'
steps+=' sleep:1 shot:terrace-ne key:bracketright:0.2'
expect_event 'Home arrived terrace_e x=100 y=-183 distance=40'
steps+=' sleep:1 shot:terrace-e'
visit "$new" "$steps" --new-city

python3 -B - "$old" "$new" "${expected[@]}" <<'PY'
from pathlib import Path
import re
import sys

from PIL import Image


def fresh(path, after):
    if path.is_symlink() or not path.is_file() or path.stat().st_mtime_ns <= after:
        sys.exit(f"Missing, stale or out-of-order evidence at {path}")
    return path.stat().st_mtime_ns


def check_run(out, new_city):
    log = out / "game.log"
    fresh(log, (out / ".capture-start").stat().st_mtime_ns)
    text = log.read_text()
    bad = re.search(
        r"\bERROR\b|panicked at|device lost|wgpu (?:validation )?error|loading cover expired"
        r"|city unavailable|old city stays|city.*fall(?:back|ing back)|falling back to .*city|Home speed: [13]x"
        r"|Home (?!1800\b)\d+ hash |Home \d+: failed",
        text, re.I,
    )
    if bad:
        sys.exit(f"{log}: unexpected {bad[0]}")

    # Accept plain lines and the game's tracing prefix. Reject extra loads and view switches.
    def events(pattern):
        return re.findall(r"(?:^|: )(" + pattern + r")$", text, re.M)

    loads = events(r"Home \d+: loaded .*")
    save = out / "board_day8.ron"
    match = re.fullmatch(rf"Home 1800: loaded {re.escape(str(save))} hash ([0-9a-f]{{16}})",
                         loads[0]) if len(loads) == 1 else None
    if not match:
        sys.exit(f"{log}: expected one tick 1800 load of {save}")
    digest = match[1]
    view = f"Home view: live Home at tick 1800 hash {digest}"
    if events(r"Home view: .*") != [view]:
        sys.exit(f"{log}: expected only {view}")
    if not events(r"Home shown after \d+ ms"):
        sys.exit(f"{log}: Home never shown")
    if events(r"Home: new city ready.*") != (["Home: new city ready"] if new_city else []):
        sys.exit(f"{log}: unexpected live city readiness")
    for line in events(r"Home \d+: saved .*"):
        if line != f"Home 1800: saved {save} hash {digest}":
            sys.exit(f"{log}: unexpected save {line}")
    return digest, text


old, new = map(Path, sys.argv[1:3])
baseline, _ = check_run(old, False)
digest, text = check_run(new, True)
if baseline != digest:
    sys.exit(f"Home tick 1800 hash mismatch: {baseline} vs {digest}")
print(f"Both saves loaded in live Home at tick 1800 hash {digest}")

events = re.findall(
    r"(?:^|: )(Home(?:: new city ready| windows:| picked| fly to| arrived).*)$", text, re.M
)
if events != sys.argv[3:]:
    sys.exit(f"{new}/game.log: expected ordered picks, flights and arrivals, saw {events}")

after = (new / ".capture-start").stat().st_mtime_ns
pictures = set()
for shot in ("opening", "terrace-ne", "terrace-e"):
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
print(f"Manual review required in {new}: check the live opening and both 40 m views "
      "for correct framing, missing art, roof clipping and obstructions.")
PY

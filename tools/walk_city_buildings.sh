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
export AETHERFALL_CITY_DIR="${AETHERFALL_CITY_WALK_DIR:-$walk_installed_city}"
export AETHERFALL_CITY_LAYOUT_DIR="${AETHERFALL_CITY_WALK_LAYOUT_DIR:-$walk_installed_city}"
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

# The canal stop (input.rs CANAL_STOP): 40 m from the flowing water, for the static canal and flow
# overlap picture and the water's GPU cost. The camera then holds still while KP_0
# (water.rs WATER_TIMING_KEY) hides and shows the water: hidden 1, shown 1, ... hidden 3, shown 3,
# each 4 s, and a last hide closes shown 3. Each toggle logs its frame, which cuts frames.csv into
# the matched windows. The hidden picture comes after the timing, so no capture falls inside it.
steps+=' key:KP_5:0.2'
expect_event 'Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40'
steps+=' sleep:2 shot:canal'
water_toggles=(Hidden Shown Hidden Shown Hidden Shown Hidden)
for index in "${!water_toggles[@]}"; do
    steps+=" key:KP_0:0.2 waitlog:(?:^|:\s)City\swater:\s${water_toggles[index]}\sat\sframe\s[0-9]+\$:15"
    if (( index < ${#water_toggles[@]} - 1 )); then
        steps+=' sleep:4'
    fi
done
steps+=' sleep:1 shot:canal-hidden'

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
    -S 1280x720 -T 600 -F 0 -r 'Home shown after' -f -i "$steps" \
    -- "${walk_still_flags[@]}" --no-sky --home --continue --home-save "$save"

python3 -B - "$out" "$save" "$digest" "${expected[@]}" <<'PYTHON'
import csv
from pathlib import Path
import re
from statistics import median
import sys

# The water's budget at 1280x720, and what makes matched windows evidence (todo-issues: 1.0 ms).
BUDGET_MS = 1.0
# GPU times trail the toggle by a few frames; the first second of each window is dropped.
SETTLE_S = 1.0
MIN_ROWS = 30
# Windows of the same state further apart than this say the machine, not the water, moved.
SPREAD_MS = 0.5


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
expected_marks = ["Hidden", "Shown"] * 3 + ["Hidden"]
if [state for state, _ in marks] != expected_marks or [f for _, f in marks] != sorted({f for _, f in marks}):
    sys.exit(f"{log}: Expected seven alternating water toggles, saw {marks}")
with (new / "frames.csv").open(newline="") as trace:
    rows = list(csv.DictReader(trace))


def window(start, end):
    """GPU times of frames start..end-1, after the settle time."""
    inside = [r for r in rows if start <= int(r["frame_index"]) < end]
    if not inside:
        return [], inside
    settled = float(inside[0]["elapsed_s"]) + SETTLE_S
    return [float(r["gpu_ms"]) for r in inside if r["gpu_ms"] and float(r["elapsed_s"]) >= settled], inside


report = [f"Water budget at 1280x720, camera at the canal stop; median gpu_ms per window, "
          f"first {SETTLE_S:.1f} s of each dropped, budget {BUDGET_MS:.2f} ms"]
medians = {"Hidden": [], "Shown": []}
held = []
for index, ((state, start), (_, end)) in enumerate(zip(marks, marks[1:])):
    times, inside = window(start, end)
    number = index // 2 + 1
    line = f"{state.lower()} {number} frames {start}-{end - 1}: {len(times)} timed of {len(inside)}"
    if len(times) < MIN_ROWS:
        held.append(f"{state.lower()} {number} has {len(times)} timed frames, needs {MIN_ROWS}")
    else:
        medians[state].append(median(times))
        line += f", median {medians[state][-1]:.2f} ms"
    report.append(line)
for state, values in medians.items():
    if len(values) == 3 and max(values) - min(values) > SPREAD_MS:
        held.append(f"{state.lower()} windows spread {max(values) - min(values):.2f} ms, over {SPREAD_MS:.2f} ms")
if held:
    verdict = "HOLD: inconclusive, " + "; ".join(held)
else:
    cost = median(s - h for h, s in zip(medians["Hidden"], medians["Shown"]))
    state = "PASS" if cost <= BUDGET_MS else "FAIL"
    verdict = f"{state}: the water costs {cost:.2f} ms of the {BUDGET_MS:.2f} ms budget"
report.append(f"Water budget {verdict}")
(new / "water-budget.txt").write_text("\n".join(report) + "\n")
print("\n".join(report))
print(f"Evidence: {new / 'water-budget.txt'} and {new / 'frames.csv'}")
if not verdict.startswith("PASS"):
    sys.exit(f"Water budget {verdict}")
PYTHON

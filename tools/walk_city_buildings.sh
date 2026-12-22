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
# (water.rs WATER_TIMING_KEY) hides and shows the water. The water starts shown. A one second hidden
# gap (unscored) marks the start of an 8 s shown stretch: a discarded warm-up window, then shown 1.
# Hidden 1 and the 4 s windows that follow give six adjacent pairs in the order S H S H S H H S H S H S.
# The middle hidden stretch is 8 s long (hidden 3, then hidden 4), so no toggle splits it: the check
# cuts it in half by elapsed time. A last hide closes shown 6. Each toggle logs its frame, which cuts
# frames.csv into the windows. The hidden picture comes after the timing, so no capture falls inside it.
steps+=' key:KP_5:0.2'
expect_event 'Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40'
steps+=' sleep:2 shot:canal'
water_toggles=(Hidden Shown Hidden Shown Hidden Shown Hidden Shown Hidden Shown Hidden Shown Hidden)
water_holds=(1 8 4 4 4 4 8 4 4 4 4 4)
for index in "${!water_toggles[@]}"; do
    steps+=" key:KP_0:0.2 waitlog:(?:^|:\s)City\swater:\s${water_toggles[index]}\sat\sframe\s[0-9]+\$:15"
    if (( index < ${#water_holds[@]} )); then
        steps+=" sleep:${water_holds[index]}"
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
from decimal import Decimal, InvalidOperation
from pathlib import Path
import re
from statistics import median
import sys

# The water's budget at 1280x720, and what makes paired windows evidence (todo-issues: 1.0 ms).
BUDGET_MS = Decimal("1.00")
# GPU times trail the toggle by a few frames; the first second of each window is dropped.
SETTLE_S = 1.0
MIN_ROWS = 30
# With a stable hidden baseline use the highest cost. Otherwise require consistent paired deltas.
STABLE_HIDDEN_MS = Decimal("0.05")
SPREAD_MS = Decimal("0.50")
# One discarded warm-up window, then six measured pairs in the order S H S H S H H S H S H S.
# Each window: label, index of the toggle that opens its interval, which part of that interval, how many parts.
# An interval cut in two (the 8 s ones) splits at its middle by elapsed time.
WINDOWS = [
    ("warm-up shown", 1, 0, 2), ("shown 1", 1, 1, 2), ("hidden 1", 2, 0, 1), ("shown 2", 3, 0, 1),
    ("hidden 2", 4, 0, 1), ("shown 3", 5, 0, 1), ("hidden 3", 6, 0, 2), ("hidden 4", 6, 1, 2),
    ("shown 4", 7, 0, 1), ("hidden 5", 8, 0, 1), ("shown 5", 9, 0, 1), ("hidden 6", 10, 0, 1),
    ("shown 6", 11, 0, 1),
]
WARM_UP = WINDOWS[0][0]
PAIRS = [(f"shown {n}", f"hidden {n}") for n in range(1, 7)]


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
expected_marks = ["Hidden", "Shown"] * 6 + ["Hidden"]
if [state for state, _ in marks] != expected_marks or [f for _, f in marks] != sorted({f for _, f in marks}):
    sys.exit(f"{log}: Expected thirteen alternating water toggles, saw {marks}")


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
    for (before, seen, _), (after, later, _) in zip(rows, rows[1:]):
        if after <= before or later < seen:
            sys.exit(f"Malformed frames.csv at {path}: frame {after} follows frame {before}")
    return rows


def window(rows, start, end, part, parts):
    """Rows of frames start..end-1 in the given part of the interval, cut by elapsed time, and the timed GPU times."""
    inside = [r for r in rows if start <= r[0] < end]
    if not inside:
        return [], []
    first, last = inside[0][1], inside[-1][1]
    low = first + (last - first) * part / parts
    high = first + (last - first) * (part + 1) / parts
    mine = [r for r in inside if low <= r[1] and (r[1] < high or part == parts - 1)]
    if not mine:
        return [], []
    settled = mine[0][1] + SETTLE_S
    return mine, [r[2] for r in mine if r[2] is not None and r[1] >= settled]


frames = read_frames(new / "frames.csv")
report = [f"Water budget at 1280x720, camera at the canal stop; median gpu_ms per window, first {SETTLE_S:.1f} s of "
          f"each window dropped, budget {BUDGET_MS:.2f} ms, six adjacent shown/hidden pairs "
          f"(S H S H S H H S H S H S)"]
medians = {}
held = []
for label, opening, part, parts in WINDOWS:
    (_, start), (_, end) = marks[opening], marks[opening + 1]
    mine, times = window(frames, start, end, part, parts)
    span = f"frames {mine[0][0]}-{mine[-1][0]}" if mine else "no frames"
    line = f"{label} {span}: {len(times)} timed of {len(mine)}"
    if len(times) < MIN_ROWS:
        held.append(f"{label} has {len(times)} timed frames, needs {MIN_ROWS}")
    else:
        medians[label] = median(times)
        line += f", median {medians[label]:.2f} ms"
    if label == WARM_UP:
        line += ", discarded"
    report.append(line)
deltas = []
for shown_label, hidden_label in PAIRS:
    number = shown_label.split()[1]
    if shown_label in medians and hidden_label in medians:
        deltas.append(medians[shown_label] - medians[hidden_label])
        report.append(f"pair {number}: shown {medians[shown_label]:.2f} ms - hidden {medians[hidden_label]:.2f} ms "
                      f"= {deltas[-1]:+.2f} ms")
    else:
        report.append(f"pair {number}: incomplete")
if len(deltas) == len(PAIRS):
    hidden = [medians[label] for _, label in PAIRS]
    hidden_spread = max(hidden) - min(hidden)
    spread = max(deltas) - min(deltas)
    report.append(f"hidden windows spread {hidden_spread:.3f} ms (stable through {STABLE_HIDDEN_MS:.2f} ms)")
    report.append(f"paired deltas spread {spread:.2f} ms, median {median(deltas):.2f} ms")
    if hidden_spread <= STABLE_HIDDEN_MS:
        cost = max(deltas)
        report.append(f"stable hidden windows, maximum paired cost {cost:.2f} ms")
    else:
        cost = median(deltas)
        if spread > SPREAD_MS:
            held.append(f"paired deltas spread {spread:.2f} ms, over {SPREAD_MS:.2f} ms")
if held:
    verdict = "HOLD: inconclusive, " + "; ".join(held)
else:
    state = "PASS" if cost <= BUDGET_MS else "FAIL"
    verdict = f"{state}: the water costs {cost:.2f} ms of the {BUDGET_MS:.2f} ms budget"
report.append(f"Water budget {verdict}")
(new / "water-budget.txt").write_text("\n".join(report) + "\n")
print("\n".join(report))
print(f"Evidence: {new / 'water-budget.txt'} and {new / 'frames.csv'}")
if not verdict.startswith("PASS"):
    sys.exit(f"Water budget {verdict}")
PYTHON

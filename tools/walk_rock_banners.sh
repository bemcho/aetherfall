#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# Run by hand: it is not in pwq.json.
# Keep the retained artifact paths. Review the two distant
# waterfalls at maximum Table zoom. Preserve PNG mtimes and capture-start.
#   sh tools/walk_rock_banners.sh --review /absolute/walk-rock-banners.TAG
# The 720p motion walk uses the same scene checks with private settings.
set -eu

size=3840x2160
motion_setting='display.reduce_motion = off'
visual_ready='M019 Rock City Table visible'
clean_exit='M019 ordinary Rock City process exited cleanly'

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

review_captures() {
    python3 -B - "$@" <<'PY'
import csv
import sys
from itertools import combinations
from pathlib import Path
from statistics import mean, median
from typing import NamedTuple

from PIL import Image

directory = Path(sys.argv[1])
motion = sys.argv[2] if len(sys.argv) == 3 else None
scale = 1 if motion else 3
size = (1280 * scale, 720 * scale)
# The UI stays at logical size. At 720p Pause starts at y=164.
resume_face = (size[0] // 2 - 110, size[1] // 2 - 89,
               size[0] // 2 + 110, size[1] // 2 - 58)
# Projected near island strips in rock-preview-vista-wide, above the dialog.
# The two camera-facing cards slope inward in opposite directions.
falls = {"left": (414, 144, 0.28), "right": (871, 136, -0.30)}
# The 4K boxes are the 720p ones scaled by 3 in x and at the top. They run 32
# source rows down. At 720p the reference crop ends at 161 and follows the probe.
# The 720p boxes above were placed for the camera probe reading [4, 1] in the retained
# integration runs. Another reading moves them by the difference, x with x and y with y
# (see fall_boxes). The 4K probe is not measured, so the 4K boxes never move.
PROBE_REFERENCE_720P = (4, 1)
PAUSE_TOP = 164         # the Pause dialog starts at this row at 720p: a box ends above it

# Waterfall motion score. Each animated phase has four frames. All six unordered pairs are
# scored with one rule, and a phase moves when a strict majority of its pairs do (four of
# six), so one weak sample of the fall's non-repeating streak cannot decide a phase. A pair
# of frames is scored per fall as the mean change of the streak (the six-pixel window)
# against the mean change of its own flank average, in gray levels per row. Island, cloud
# and light drift moves streak and flank alike, so a fall moves only when its streak
# changes more than its flanks.
# Measured on the retained 1280x720 runs, consecutive pairs 1 s apart, when only those three
# pairs were scored: verify e39c1a66f71c477c8be8bf99508f4b59 (Reduce Motion off, then on in
# its own walk).
#   right fall, Home          streak 2.35 / 7.60 / 6.71, flank 0.24 / 0.36 / 0.32,
#                             rows 6 / 21 / 19
#   right fall, Resumed Home  streak 4.98 / 4.91 / 4.88, flank 0.20 / 0.24 / 0.24,
#                             rows 18 / 16 / 16
#     weakest moving pair: gain 2.1, ratio 9.8, rows 6 (Home pair 1, at the limit)
#   left fall, Home           streak 3.02 / 3.21 / 5.59, flank 2.12 / 2.18 / 2.06,
#                             rows 5 / 14 / 6
#   left fall, Resumed Home   streak 3.28 / 3.52 / 2.35, flank 1.65 / 1.41 / 1.35,
#                             rows 9 / 7 / 8
#     streak above flank in all six pairs (ratio 1.4-2.7), but only one pair per
#     phase clears gain, ratio and rows together: borderline, not separated
#   Pause and Reduced Home (the Reduced run is its own walk): streak 0.00, flank 0.00
#     on both falls in every pair, so the zero control is measured at 720p
# Walk 41 (retained run bL5VkE) failed the three-pair score in Resumed Home with 4 and 5
# rows although the fall moved at the normal rate: its streak is noise that does not repeat,
# the box holds only a few cells of it, and the camera probe read [6, 3] where the other
# integration runs read [4, 1], which put the fall top two rows into the box. Scored on all
# six pairs with the box placed from the probe and the limits below unchanged, the 11 retained
# complete runs pass, the right fall moving in 4 to 6 of 6 pairs per phase (bL5VkE: Home 6,
# Resumed 4). The single Pause pair and all six pairs in each of the nine complete Reduced
# runs stay at 0.00. The left fall moved in 0 to 3 of 6 pairs and stays unseparated at 720p.
# The 2 s runs c35ad83e, a95ded4f and 51815f43 showed the same split (right fall
# gain 2.2-4.9, ratio 5.2-10; left fall gain <= -0.07 in Home). Still unmeasured:
# any 4K frame, the 4K Reduced and Pause control, the 4K spread of either fall. The
# first live 4K run must record the pair scores printed below and calibrate from them.
# Run d205e0a8 (walk 41, 23/12/2026) failed Home with 2 of 6 pairs although the fall moved: three
# pairs had gains of 1.5 to 1.6 and ratios of 5 to 6, but only 4 or 5 rows. MOTION_ROWS was 6, on
# the weakest moving pair itself. Over the 35 retained complete runs a limit of 3 gives the right
# fall at least 5 of 6 moving pairs in every phase (6 gave 2 to 6), and all pairs in the 136 still
# phases of both falls stay at 0.00 and no row.
# Each limit sits between the weakest moving right-fall pair and the largest still pair.
MOTION_GAIN = 1.0       # streak change minus flank change (weakest moving 2.1, still 0.0)
MOTION_RATIO = 2.0      # streak change over flank change (weakest moving 9.8, still 0.0)
ROW_CHANGE = 3          # contrast change that marks a row as changed
MOTION_ROWS = 3         # rows in runs of 2+ changed rows, per scale (still 0); flecks do not count
FROZEN_MAX_CHANGE = 1.0  # streak change allowed when motion must be off (measured 0.00)
# A streak that changes against still flanks counts as motion: the check reads the
# fall's own pixels, not the direction of flow, so the manual review judges the flow.
# The left fall is required to move at 4K only: at 720p its streak is not separated
# from its flank drift, so it is reported and left to the 4K review.
UNSEPARATED_AT_720P = ("left",)
FOUR_K_WALK = "tools/walk_rock_banners.sh"


def camera_position(frame):
    # Locate two perpendicular edges of The Skirts outside the menu.
    # Median edge positions survive cloud drift behind the district and Pause dimming.
    gray = frame.convert("L")

    def edge(x, y, dx, dy):
        def sample(i):
            return gray.getpixel((x * scale + dx * i, y * scale + dy * i))
        return max((abs(sample(i) - sample(i - 1)), i)
                   for i in range(-10 * scale, 10 * scale))

    positions = []
    for samples in ([edge(231, y, 1, 0) for y in range(354, 367)],
                    [edge(x, 433, 0, 1) for x in range(260, 331, 5)]):
        if median(delta for delta, _ in samples) < 5:
            raise ValueError("Missing district edge for camera check")
        positions.append(median(i for _, i in samples))
    return positions


def fall_boxes(position):
    # Crop boxes for both falls. At 720p the scene sits (dx, dy) from the reference probe
    # reading, and the boxes sit with it: x with the first reading, y with the second.
    # Every box keeps its height until the Pause dialog caps its bottom.
    if scale > 1:
        return {name: tuple(v * scale for v in (x - 18, y, x + 18, y + 32))
                for name, (x, y, _) in falls.items()}
    dx, dy = (found - wanted for found, wanted in zip(position, PROBE_REFERENCE_720P))
    return {name: (x - 18 + dx, y + dy, x + 18 + dx, min(161 + dy, PAUSE_TOP))
            for name, (x, y, _) in falls.items()}


def strip(crop, name, shot):
    # Sample the narrow bright streak against its local island flanks.
    # Subtracting the flanks suppresses common changes in illumination.
    gray = crop.convert("L")
    rows = []
    for y in range(gray.height):
        center = round(18 * scale + falls[name][2] * y)
        sides = (gray.getpixel((center - 6 * scale, y)) +
                 gray.getpixel((center + 6 * scale, y))) // 2
        pixels = [gray.getpixel((x, y)) for x in range(center - 3 * scale, center + 3 * scale)]
        rows.append([(raw, raw - sides) for raw in pixels])
    if sum(any(contrast >= 5 for _, contrast in row) for row in rows) < 6 * scale:
        raise ValueError(f"Missing or clipped {name} waterfall in {shot}")
    return rows


def changes(a, b, *, frozen):
    # Count rows with a brighter or darker streak pixel. Freeze checks use the
    # counts: a still fall changes on no row.
    gains = losses = 0
    for before, after in zip(a, b, strict=True):
        brighter = darker = False
        for (raw_a, contrast_a), (raw_b, contrast_b) in zip(before, after, strict=True):
            if max(contrast_a, contrast_b) < 5:
                continue
            raw = raw_b - raw_a
            relative = contrast_b - contrast_a
            # Contrast alone still flags a freeze violation. Active motion
            # needs the same pixel to change in the same direction.
            if relative >= 4 and (frozen or raw >= 4):
                brighter = True
            if relative <= -4 and (frozen or raw <= -4):
                darker = True
        gains += brighter
        losses += darker
    return gains, losses


def streak_and_flank(rows):
    # Per row: the mean of the streak window and the flank average it is read against.
    streak = [sum(raw for raw, _ in row) / len(row) for row in rows]
    flank = [row[0][0] - row[0][1] for row in rows]
    return streak, flank


def adjacent_rows(flags):
    # Rows that sit in runs of two or more flagged rows.
    total = run = 0
    for flag in [*flags, False]:
        if flag:
            run += 1
            continue
        total += run if run >= 2 else 0
        run = 0
    return total


class FallChange(NamedTuple):
    streak: float  # mean change of the streak window, gray levels per row
    flank: float   # mean change of its flank average
    rows: int      # rows in runs of 2+ whose streak-minus-flank contrast changed

    def moving(self):
        return (self.streak - self.flank >= MOTION_GAIN
                and self.streak >= MOTION_RATIO * self.flank
                and self.rows >= MOTION_ROWS * scale)

    def __str__(self):
        return f"(streak {self.streak:.2f}, flank {self.flank:.2f}, rows {self.rows})"


def fall_change(before, after):
    streak_a, flank_a = streak_and_flank(before)
    streak_b, flank_b = streak_and_flank(after)
    streak = [b - a for a, b in zip(streak_a, streak_b, strict=True)]
    flank = [b - a for a, b in zip(flank_a, flank_b, strict=True)]
    contrast = [s - f for s, f in zip(streak, flank, strict=True)]
    return FallChange(mean(map(abs, streak)), mean(map(abs, flank)),
                      adjacent_rows([abs(c) >= ROW_CHANGE for c in contrast]))


def unrequired_report(phase, name, moved, moving, pairs):
    # A pass at 720p must never read as proof of both falls.
    verdict = "moved" if moved else "did not move"
    return (f"{phase} {name} waterfall {verdict} by the score ({moving} of {pairs} pairs): "
            f"reported, not required at 720p; required in the 4K walk {FOUR_K_WALK} "
            "(scale 3, run by hand, not in pwq.json verify)")


def placement_report(position):
    if scale > 1:
        return []
    return [f"Camera probe {list(position)} against reference {list(PROBE_REFERENCE_720P)}: "
            "waterfall crops follow it"]


def read_frame(path):
    try:
        with Image.open(path, formats=("PNG",)) as image:
            if image.size != size:
                raise ValueError(f"expected {size[0]}x{size[1]} PNG at {path}")
            image.verify()
        with Image.open(path, formats=("PNG",)) as image:
            frame = image.convert("RGB")
            if all(low == high for low, high in frame.getextrema()):
                raise ValueError(f"Blank Rock City motion screenshot at {path}")
            return frame
    except (OSError, SyntaxError, Image.DecompressionBombError) as error:
        raise ValueError(f"cannot decode PNG at {path}: {error}") from error


def review():
    if motion == "on":
        prefix = "walk-rock-motion-reduced."
        phases = {"Reduced Home": ["home-reduced-start", "home-reduced-mid-1",
                                   "home-reduced-mid-2", "home-reduced-later"]}
    elif motion == "off":
        prefix = "walk-rock-motion."
        phases = {"Home": ["home-start", "home-mid-1", "home-mid-2", "home-later"],
                  "Pause": ["home-pause", "home-pause-later"],
                  "Resumed Home": ["home-resumed", "home-resumed-mid-1",
                                   "home-resumed-mid-2", "home-resumed-later"]}
    else:
        prefix = "walk-rock-banners."
        phases = {phase: [f"{phase}-{i+1}" for i in range(count)]
                  for phase, count in (("home", 4), ("paused", 3), ("resumed", 4))}
    if not directory.is_absolute() or not directory.name.startswith(prefix):
        raise ValueError(f"Expected an absolute {prefix} output directory")
    tag = directory.name.removeprefix("walk-")
    summary = directory / "banner-evidence.txt"
    timeline = directory / "captures.csv"
    if not motion:
        summary.unlink(missing_ok=True)
        timeline.unlink(missing_ok=True)
    started = directory / (".capture-start" if motion else "capture-start")
    if started.is_symlink() or not started.is_file():
        raise ValueError(f"Missing capture start marker at {started}")
    start_time = last_capture = started.stat().st_mtime_ns
    rows = []
    boxes = None
    captures = {}
    crop_dir = directory / "banner-crops"
    if not motion:
        crop_dir.mkdir(exist_ok=True)
    for phase, shots in phases.items():
        captures[phase] = []
        for shot in shots:
            path = directory / f"{tag}-{shot}.png"
            if path.is_symlink() or not path.is_file():
                raise ValueError(f"Missing, stale or out-of-order screenshot at {path}")
            captured = path.stat().st_mtime_ns
            if captured <= last_capture or (not motion and captured - last_capture < 500_000_000):
                raise ValueError(f"Missing, stale or out-of-order screenshot or too closely spaced capture at {path}")
            last_capture = captured
            rows.append((phase, path.name, captured, captured - start_time))
            frame = read_frame(path)
            face = frame.crop(resume_face)
            gold = sum(r >= 120 and r - g >= 20 and g - b >= 60 for r, g, b in face.getdata())
            paused = phase in ("Pause", "paused")
            if (gold * 2 >= face.width * face.height) != paused:
                raise ValueError(f"Expected {'visible' if paused else 'closed'} Pause in {shot}")
            position = camera_position(frame)
            if boxes is None:
                # The first frame fixes the run's boxes: the camera holds within a pixel.
                boxes = fall_boxes(position)
                messages = [f"Full frame {size}, waterfall crops {boxes}", *placement_report(position)]
            crops = {name: frame.crop(box) for name, box in boxes.items()}
            if not motion:
                for name, crop in crops.items():
                    crop.save(crop_dir / f"{shot}-{name}.png")
            captures[phase].append((shot, position, crops))

    if not motion:
        with timeline.open("w", newline="") as output:
            writer = csv.writer(output)
            writer.writerow(("phase", "full_frame", "unix_mtime_ns", "elapsed_ns"))
            writer.writerows(rows)

    required = [name for name in falls if scale > 1 or name not in UNSEPARATED_AT_720P]
    reference = None
    for phase, frames in captures.items():
        for shot, position, _ in frames:
            if reference is None:
                reference = position
            if any(abs(a - b) > 1 for a, b in zip(reference, position)):
                raise ValueError(f"District edge changed in {shot}, check camera")
        still_rows = 0
        frozen = phase in ("Pause", "paused", "Reduced Home")
        for name in falls:
            samples = [strip(crops[name], name, shot) for shot, _, crops in frames]
            counts = [changes(a, b, frozen=frozen) for a, b in combinations(samples, 2)]
            scores = [fall_change(a, b) for a, b in combinations(samples, 2)]
            if frozen:
                peak = max(max(pair) for pair in counts)
                still_rows += peak
                if peak >= 2 * scale or max(score.streak for score in scores) >= FROZEN_MAX_CHANGE:
                    raise ValueError(f"{name} waterfall changed during {phase}")
            else:
                moving = sum(score.moving() for score in scores)
                moved = 2 * moving > len(scores)
                messages.append(f"{phase} {name} waterfall moving pairs {moving} of {len(scores)}")
                if name in required:
                    if not moved:
                        raise ValueError(f"No visible {phase} motion in {name} waterfall")
                else:
                    messages.append(unrequired_report(phase, name, moved, moving, len(scores)))
            messages.append(f"{phase} {name} waterfall rows (brighter, darker) {counts}")
            messages.append(f"{phase} {name} waterfall pair scores {[str(score) for score in scores]}")
        if still_rows >= 2 * scale:
            raise ValueError(f"Waterfalls changed during {phase}")
    if not motion:
        messages.extend(("MANUAL VISUAL REVIEW REQUIRED",
                         "Compare both waterfall streaks in banner-crops with captures.csv and full frames.",
                         "Confirm movement before and after Pause, stillness during Pause and a fixed camera.",
                         "Judge the left waterfall's own streak against its flanks in the pair scores above."))
        summary.write_text("\n".join(messages) + "\n", encoding="utf-8")
    print("\n".join(messages))


try:
    review()
except (OSError, ValueError) as error:
    sys.exit(str(error))
PY
}

if [ "${1:-}" = --review-motion ]; then
    [ "$#" -eq 3 ] && { [ "$3" = on ] || [ "$3" = off ]; } || fail 'Expected motion directory and on/off'
    review_captures "$2" "$3"
    exit 0
fi

if [ "${1:-}" = --review ]; then
    [ "$#" -eq 2 ] || fail 'Usage: walk_rock_banners.sh --review /absolute/walk-rock-banners.TAG'
    review_captures "$2"
    exit 0
fi

check_settings() {
    [ -f "$settings" ] && [ ! -L "$settings" ] &&
        grep -Fxq 'display.mode = windowed' "$settings" &&
        grep -Fxq "display.size = $size" "$settings" &&
        grep -Fxq 'game.gfx_aa = smaa' "$settings" &&
        [ "$(grep '^display\.reduce_motion' "$settings")" = "$motion_setting" ] ||
        fail "Expected private windowed settings with Reduce Motion off in $settings"
}

tree=${PWQ_TREE:?Run this adapter in grouped DF verify}
for path in "$tree" "${PWQ_OUT:-}"; do
    case "$path" in
        /*) ;;
        *) fail 'Expected absolute PWQ_TREE and PWQ_OUT' ;;
    esac
done
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -d "$PWQ_OUT" ] && [ "$(pwd -P)" = "$tree" ] ||
    fail 'Expected grouped DF verify in its pinned checkout'
base="$tree/target/playtest"
binary="$base/aetherfall"
[ ! -L "$tree/target" ] && [ ! -L "$base" ] &&
    [ -f "$binary" ] && [ -x "$binary" ] && [ ! -L "$binary" ] ||
    fail "Expected the queued binary at $binary"

if [ "${0##*/}" = launch-rock-banners ]; then
    out=${AF_ROCK_BANNERS_OUT:?Launch must come from the Rock City banner walk}
    case "$out" in
        "$base"/walk-rock-banners.*) ;;
        *) fail 'Invalid Rock City banner walk output directory' ;;
    esac
    [ "$0" = "$out/launch-rock-banners" ] && [ "$(realpath -e -- "$out")" = "$out" ] &&
        [ "${XDG_DATA_HOME:-}" = "$out/data" ] && [ "${XDG_CONFIG_HOME:-}" = "$out/config" ] &&
        [ "${BEVY_ASSET_ROOT:-}" = "$tree" ] && [ "${XAUTHORITY:-}" = "$out/xauthority" ] ||
        fail 'Expected the private Rock City walker paths'
    case ${DISPLAY:-} in
        :[0-9]*) number=${DISPLAY#:} ;;
        *) fail 'Expected a private Xvfb display' ;;
    esac
    case "$number" in
        *[!0-9]*) fail 'Expected a private Xvfb display' ;;
    esac
    [ "$number" != "${AF_ROCK_BANNERS_HOST_DISPLAY:?Missing inherited display guard}" ] &&
        [ -z "${WAYLAND_DISPLAY+x}${WAYLAND_SOCKET+x}" ] ||
        fail 'Refusing a host display'
    [ "$#" -eq 1 ] && [ "$1" = --agent-playtest ] ||
        fail 'Expected only the standard walker launch flag'
    for path in "$out/data" "$out/data/aetherfall" "$out/config" "$out/runtime" "$out/cache" "$out/state"; do
        [ -d "$path" ] && [ ! -L "$path" ] || fail "Expected a private walk directory at $path"
    done
    [ -f "$XAUTHORITY" ] && [ ! -L "$XAUTHORITY" ] || fail 'Expected private Xauthority'
    settings="$out/data/aetherfall/settings.txt"
    check_settings
    export XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state" XDG_RUNTIME_DIR="$out/runtime"
    printf '%s\n' "M019 ordinary Rock City launch on $DISPLAY with $settings"

    # The walker's waitlog bounds the probe and fails on a blank window.
    python3 -B "$tree/tools/wait_for_rock_table.py" "$out" "$visual_ready" &
    probe=$!
    trap 'kill "$probe" 2>/dev/null || true; wait "$probe" 2>/dev/null || true' 0
    # Keep the child in the walker's session and launch the preview alone.
    . "$tree/tools/walk_flags.sh"
    walk_omit_flag --reduce-motion
    "$binary" "${walk_still_flags[@]}" --rock-city "$@" || exit "$?"
    printf '%s\n' "$clean_exit"
    exit 0
fi

[ "$#" -eq 0 ] || fail 'The Rock City banner walk takes no launch arguments'
. "$(dirname "$0")/walk_flags.sh"
script=$(realpath -e -- "$0")
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"

host_display=${DISPLAY:-unset}
host_display=${host_display##*:}
export AF_ROCK_BANNERS_HOST_DISPLAY="${host_display%%.*}"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME XDG_CACHE_HOME
# Grouped GPU admission reads the queue's budget ledger from this state home.
if [ -z "${DF_RESOURCE_GROUP:-}" ] || [ -z "${XDG_STATE_HOME:-}" ]; then
    unset XDG_STATE_HOME
fi
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info,winit::platform_impl::linux::x11::window=info'
umask 077

out=$(mktemp -d "$base/walk-rock-banners.XXXXXX")
tag=${out##*/walk-}
settings="$out/data/aetherfall/settings.txt"
launcher="$out/launch-rock-banners"
started="$out/capture-start"
trap 'rm -f -- "$launcher"' 0
mkdir -p -- "${settings%/*}" "$out/config" "$out/runtime" "$out/cache" "$out/state"
# The walk stores SMAA itself, so the default does not matter: TAA moves the picture a little
# every frame, and this walk judges stillness. Gardens Off: Ultra, the default, plants swaying
# leaves.
walk_settings 'display.mode = windowed' "display.size = $size" 'game.gfx_aa = smaa' \
    'game.gardens = off' "$motion_setting" > "$settings"
: > "$out/xauthority"
install -m 700 -- "$script" "$launcher"
export AF_ROCK_BANNERS_OUT="$out" XAUTHORITY="$out/xauthority"
printf '%s\n' "Retained Rock City banner frames at $out"

# Park the pointer outside both waterfall crops and zoom to the Table limit.
wait_for_table='waitlog:^M019\sRock\sCity\sTable\svisible$:30'
# Home hides the painted islands, whose falls prove the motion here: Numpad 6 of an agent playtest
# shows them.
islands='key:KP_6:0.2 waitlog:(?:^|:\s)Home\sweather:\sislands\sfar\sout\sShown$:30'
# F2 shows the districts: the camera check reads two edges of The Skirts block.
frame='at:3200:1400 sleep:0.5 scroll:-56 sleep:1 key:F2:0.2 waitlog:(?:^|:\s)District\sblocks:\sShown$:30 sleep:1'
home='shot:home-1 sleep:0.8 shot:home-2 sleep:1.1 shot:home-3 sleep:1.3 shot:home-4'
pause='key:Escape:0.2 sleep:1 shot:paused-1 sleep:1 shot:paused-2 sleep:1 shot:paused-3'
resume='key:Escape:0.2 sleep:1 shot:resumed-1 sleep:0.8 shot:resumed-2 sleep:1.1 shot:resumed-3 sleep:1.3 shot:resumed-4'
quit='key:Escape:0.2 sleep:0.5 key:Up:0.2 sleep:0.5 key:Return:0.2 sleep:0.5 key:Right:0.2 sleep:0.5 key:Return:0.2'
# Observe the UI-driven exit before walk.sh can send its fallback quit key.
wait_for_exit='waitlog:^M019\sordinary\sRock\sCity\sprocess\sexited\scleanly$:15'
: > "$started"
"$walk" -W -t "$tag" -c "$tree" -b "$launcher" -S "$size" -r 'Home shown after' \
    -i "$wait_for_table $islands $frame $home $pause $resume $quit $wait_for_exit" ||
    fail "Rock City banner walker failed in $out"

log="$out/game.log"
[ -f "$log" ] && [ ! -L "$log" ] && [ "$log" -nt "$started" ] ||
    fail "Missing fresh game log at $log"
if grep -Fq 'reduce motion forced on' "$log"; then
    fail "Reduce Motion was forced on in $log"
fi
markers=$(sed -nE 's/.*(Home ready|Game ready|M019 Rock City Table visible|M019 ordinary Rock City process exited cleanly)$/\1/p' "$log")
[ "$markers" = "Home ready
$visual_ready
$clean_exit" ] || fail "Expected ordinary Home startup and clean exit in $log"
if grep -Eq ' ERROR|panicked at|Settings not saved|Settings cannot be read|settings: display\.reduce_motion' "$log"; then
    fail "Unexpected game or settings log in $log"
fi
grep -Eq 'Guessed window scale factor: 1$' "$log" || fail "Expected 1x scale in $log"
display=$(sed -n 's/^.*Display settings: file=/file=/p' "$log")
[ "$display" = "file=$settings mode=windowed size=$size window=$size" ] ||
    fail "Expected isolated windowed $size in $log"
check_settings

review_captures "$out"

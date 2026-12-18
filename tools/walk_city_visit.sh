#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# Step 2a of the Rock City plan: the new city can be visited.
# Run 1 starts with --rock-city on the owner's local city folder and fails unless the log says
# "New Rock City shown: 190 parts". Its five pictures are the opening view (970 m), 222 m, 40 m,
# 2,400 m and one orbit, at 1920x1080. Look at them: the new city stands under the same sky, the
# old slab, boxes, labels and people are gone, and nothing of it is half drawn.
# Run 2 starts the same way without the variable, with the walk's own empty data folder: the log
# must say the city is missing, and the picture shows the old city.
# The folder is read-only. Nothing of the city enters Git or the walk's output.
set -eu

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'The new Rock City walk takes no arguments'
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
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"

# The queue drops variables given from outside, so the walk names the folder itself. Its test
# points AETHERFALL_CITY_WALK_DIR at a made-up folder.
city_dir=${AETHERFALL_CITY_WALK_DIR:-/home/bemcho/.local/share/aetherfall/city}
[ -d "$city_dir" ] || fail "The new Rock City is not at $city_dir"

unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME AETHERFALL_CITY_DIR
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
umask 077
size=1920x1080

# Each wheel notch is two lines at 0.9 each. The Table opens at 970 m: 7 notches in end at 222 m,
# 9 more reach the 40 m stop, and 36 out reach the 2,400 m stop, wherever the camera was.
city_steps='waitlog:(?:^|:\s)New\sRock\sCity\sshown:\s190\sparts$:300
at:960:540 sleep:1 shot:city-opening
scroll:7 sleep:1 shot:city-222m
scroll:9 sleep:1 shot:city-40m
scroll:-36 sleep:1 shot:city-2400m
drag:3:280:0:0.8 sleep:1 shot:city-orbit'
missing_steps='waitlog:(?:^|:\s)New\sRock\sCity\sunavailable,\sthe\sold\scity\sstays:\sthe\scity\sfolder\s.*\sis\smissing$:60
at:960:540 sleep:1 shot:old-city'

# Starts the game on the Rock City view, with the city folder $1 (empty: none), and keeps the
# evidence in a folder of its own. The shared walker sends the advertised F12 after the steps.
visit() {
    name=$1 folder=$2 steps=$3
    out=$(mktemp -d "$base/walk-$name.XXXXXX")
    tag=${out##*/walk-}
    started="$out/.capture-start"
    : > "$started"
    printf '%s\n' "Retained new Rock City evidence at $out"
    if [ -n "$folder" ]; then
        env AETHERFALL_CITY_DIR="$folder" "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
            -S "$size" -T 600 -F 0 -r 'Home shown after' -i "$steps" \
            -- "${walk_still_flags[@]}" --rock-city || fail "The new Rock City walker failed in $out"
    else
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall \
            -S "$size" -T 600 -F 0 -r 'Home shown after' -i "$steps" \
            -- "${walk_still_flags[@]}" --rock-city || fail "The old Rock City walker failed in $out"
    fi
    check_evidence "$out" "$tag" "$started" "$steps" "$name"
}

# The log must say what the run is for, hold no error, and every picture must be fresh, whole
# and at the walk size; the pictures of one run must differ from each other.
check_evidence() {
    python3 -B - "$@" <<'PY'
import hashlib
import re
import sys
from pathlib import Path

from PIL import Image

directory, tag, started, steps, name = sys.argv[1:]
SIZE = (1920, 1080)
SHOWN = re.compile(r"New Rock City shown: 190 parts$")
UNAVAILABLE = re.compile(
    r"New Rock City unavailable, the old city stays: the city folder .* is missing$"
)
error_level = re.compile(r"(?:^|\s)ERROR(?:\s|:)")
game_error = re.compile(
    r"panicked at|wgpu (error|validation error)|device lost|shadererror|rendererror"
    r"|(shader|render(er| pipeline)?)[^:]* (error|failed|failure)"
    r"|(error (processing|compiling|loading)|failed to (process|compile|load)) shader",
    re.IGNORECASE,
)


def fresh_file(path, after):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"Missing regular evidence file at {path}")
    mtime = path.stat().st_mtime_ns
    if mtime <= after:
        raise ValueError(f"Stale or out-of-order evidence file at {path}")
    return mtime


def decoded(path):
    try:
        with Image.open(path, formats=("PNG",)) as image:
            if image.size != SIZE:
                raise ValueError(f"{path}: expected 1920x1080 PNG, got {image.size[0]}x{image.size[1]}")
            image.verify()
        with Image.open(path, formats=("PNG",)) as image:
            return image.convert("RGB")
    except (OSError, SyntaxError, Image.DecompressionBombError) as error:
        raise ValueError(f"{path}: cannot decode PNG ({error})") from error


try:
    directory = Path(directory)
    last_capture = Path(started).stat().st_mtime_ns
    log = directory / "game.log"
    fresh_file(log, last_capture)
    raw = log.read_text(encoding="utf-8", errors="replace").splitlines()
    lines = [re.sub(r"^\S+\s+\w+\s+\S+:\s+", "", line) for line in raw]
    errors = [line for line in raw if error_level.search(line) or game_error.search(line)]
    if errors:
        raise ValueError(f"New Rock City game errors in {log}:\n" + "\n".join(errors))
    shown = [line for line in lines if SHOWN.search(line)]
    unavailable = [line for line in lines if UNAVAILABLE.search(line)]
    if name == "city-visit" and (len(shown) != 1 or unavailable):
        raise ValueError(f"New Rock City was not shown whole once in {log}: {shown!r} {unavailable!r}")
    if name == "city-missing" and (shown or len(unavailable) != 1):
        raise ValueError(f"The missing city was not reported once in {log}: {shown!r} {unavailable!r}")

    seen = {}
    for step in steps.split():
        if not step.startswith("shot:"):
            continue
        path = directory / f"{tag}-{step[5:]}.png"
        last_capture = fresh_file(path, last_capture)
        frame = decoded(path)
        if all(low == high for low, high in frame.getextrema()):
            raise ValueError(f"Blank new Rock City screenshot at {path}")
        digest = hashlib.sha256(frame.tobytes()).digest()
        if digest in seen:
            raise ValueError(f"Duplicate new Rock City screenshots at {seen[digest]} and {path}")
        seen[digest] = path
except (OSError, ValueError) as error:
    sys.exit(str(error))
PY
}

visit city-visit "$city_dir" "$city_steps"
visit city-missing '' "$missing_steps"

printf '%s\n' 'The new Rock City was shown whole (opening, 222 m, 40 m, 2,400 m, orbit), and a run without it showed the old city.' \
    'Look at the pictures: the old slab, boxes, labels and people must be gone under the new city, and the sky unchanged.'

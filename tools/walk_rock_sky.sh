#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
walk_omit_flag --reduce-motion
# Opt in from grouped DF integration verify with sh tools/walk_rock_sky.sh.
# Review the ten retained PNGs in target/playtest/walk-rock-sky.*/.
# Use rock_sky_sheet.py to compare zoom-1500-sky-on and zoom-1500-sky-on-timed.
# Both use F6 sky on and Original daylight, with a 3 s scripted wait and
# no camera input between them. The elapsed capture time includes capture
# overhead. Confirm Table and island landmarks align, then track water
# streaks below the island lips and cloud features below the rim. Use the
# full-size PNGs for fine features. Leave motion unverified if details
# cannot be tracked. Pixel differences alone cannot establish motion.
# For the lighting comparison, use the unpanned zoom-1500-sky-on shot as
# Original, followed by Dawn, Night and restored Original. With the sky on,
# compare landmark alignment, sky and cloud colour, and visibility of the
# islands and Table in all four frames. Check the return to Original by eye.
#
# At each distance, check that the Table landmarks align in sky-off and
# sky-on. Compare the grey background to the islands and falls in sky-on.
# Look for fog softening the lower cliffs while the rim and districts remain
# readable. Check that the Watch Stair to Fallow approach stays clear in the
# wide views. In each sky-on pan pair, track the same near and distant island
# edges against the storm backdrop. The near edges should shift farther than
# the distant edges, opposite the pan. Mark relative movement unproven where
# both depths cannot be tracked, especially in the tight view. The wide clamp
# and the wheel steps in from it determine the requested distances. The game
# log has no camera pose telemetry.
set -eu

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'The Rock City sky walk takes no arguments'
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

unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
umask 077
out=$(mktemp -d "$base/walk-rock-sky.XXXXXX")
tag=${out##*/walk-}
started="$out/.capture-start"
trap 'rm -f -- "$started"' 0
printf '%s\n' "Retained Rock City sky evidence at $out"

ready='waitlog:(?:^|:\s)Agent\splaytest\squit\sshortcut:\sF12$:30 waitlog:(?:^|:\s)Home\sready$:30'
sky_on='key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\senabled$:30 sleep:1'
sky_off='key:F6:0.2 waitlog:(?:^|:\s)Home\ssky\sdisabled$:30'

# Keep edge pan inactive. Send 36 notches out to reach the 2,400 m hard stop.
# Each notch is two lines at the Home wheel factor of 0.9, so 12 notches in
# from there end at 191 m, far short of the 5 m stop.
# Capture the timed pair before cycling the lighting and panning east.
# At the wide clamp push north and east before zooming in, then pan west.
# The wide shots keep their existing zoom-1500 names for the comparison sheet.
steps="$ready at:640:360 sleep:2 scroll:-36 sleep:1 $sky_off sleep:1
shot:zoom-1500-sky-off $sky_on shot:zoom-1500-sky-on
sleep:3 shot:zoom-1500-sky-on-timed
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\sdawn$:30 sleep:1 shot:zoom-1500-sky-on-light-dawn
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\snight$:30 sleep:1 shot:zoom-1500-sky-on-light-night
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\soriginal$:30 sleep:1 shot:zoom-1500-sky-on-light-original-restored
key:Right:0.30 sleep:1 shot:zoom-1500-sky-on-panned $sky_off
key:Right:1.2 key:Up:1.2 scroll:12 sleep:1
shot:zoom-200-sky-off $sky_on shot:zoom-200-sky-on
key:Left:0.6 sleep:1 shot:zoom-200-sky-on-panned $sky_off"

# Gardens Off: the timed pair is compared for motion, and Ultra, the default, plants leaves that
# sway. The walker sets XDG_DATA_HOME to <out>/data.
mkdir -p -- "$out/data/aetherfall"
walk_settings 'game.gardens = off' > "$out/data/aetherfall/settings.txt"

# The shared walker sends the advertised F12 after these steps and waits for
# a successful process exit. Leave it in charge of the private display.
: > "$started"
"$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' -i "$steps" -- "${walk_still_flags[@]}" --rock-city || fail "Rock City sky walker failed in $out"

python3 -B - "$tree/tools" "$out" "$tag" "$started" "$steps" <<'PY'
import hashlib
import re
import sys
from pathlib import Path

tools, directory, tag, started, steps = sys.argv[1:]
sys.path.insert(0, tools)
from check_rock_preview import decode_png

expected = [
    "Agent playtest quit shortcut: F12",
    "Home ready",
    "Home sky disabled",
    "Home sky enabled",
    "Home light dawn",
    "Home light night",
    "Home light original",
    "Home sky disabled",
    "Home sky enabled",
    "Home sky disabled",
]
markers = set(expected) | {"Game ready"}
prefix = re.compile(r"^\S+\s+INFO\s+\S+:\s+")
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


try:
    directory = Path(directory)
    last_capture = Path(started).stat().st_mtime_ns
    log = directory / "game.log"
    fresh_file(log, last_capture)
    lines = log.read_text(encoding="utf-8", errors="replace").splitlines()
    errors = [line for line in lines if error_level.search(line) or game_error.search(line)]
    if errors:
        raise ValueError(f"Rock City sky game errors in {log}:\n" + "\n".join(errors))
    actual = [line for line in (prefix.sub("", line) for line in lines) if line in markers]
    if actual != expected:
        raise ValueError(f"Unexpected Rock City sky log sequence in {log}: {actual!r}")

    seen = {}
    for step in steps.split():
        if not step.startswith("shot:"):
            continue
        shot = step[5:]
        path = directory / f"{tag}-{shot}.png"
        last_capture = fresh_file(path, last_capture)
        frame = decode_png(path)
        # Lighting samples may match the baseline or each other. Review them visually.
        if shot.startswith("zoom-1500-sky-on-light-"):
            continue
        if all(low == high for low, high in frame.getextrema()):
            raise ValueError(f"Blank Rock City sky screenshot at {path}")
        # A fresh timed capture may have the same pixels as the first frame.
        if shot == "zoom-1500-sky-on-timed":
            continue
        # Reject reused F6 comparison images. Parallax requires visual review.
        digest = hashlib.sha256(frame.tobytes()).digest()
        if digest in seen:
            raise ValueError(f"Duplicate Rock City sky screenshots at {seen[digest]} and {path}")
        seen[digest] = path
except (OSError, ValueError) as error:
    sys.exit(str(error))
PY

printf '%s\n' 'Rock City sky captured at the wide zoom clamp and near 200 m, then exited cleanly via F12.' \
    'Inspect falling water and drifting clouds in the unpanned wide Original pair with a 3 s wait.' \
    'Compare the fixed wide sky-on frames at Original, Dawn, Night and restored Original by eye.' \
    'Camera framing, relative island motion, falls, fog and the east approach require rendered review.'

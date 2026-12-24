#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# Opt in from grouped DF integration verify with sh tools/walk_rock_light.sh.
# Inspect shadows, highlights and label contrast by eye in the retained frames.
set -eu

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'The Rock City lighting walk takes no arguments'
tree=${PWQ_TREE:?Run this adapter in grouped DF verify}
case ${PWQ_OUT:-} in
    /*) ;;
    *) fail 'Expected an absolute PWQ_OUT' ;;
esac
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -d "$PWQ_OUT" ] && [ "$(pwd -P)" = "$tree" ] ||
    fail 'Expected grouped DF verify in its pinned checkout'
base="$tree/target/playtest"
binary="$base/aetherfall"
[ ! -L "$tree/target" ] && [ ! -L "$base" ] &&
    [ -f "$binary" ] && [ -x "$binary" ] && [ ! -L "$binary" ] ||
    fail "Expected the queued binary at $binary"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"

umask 077
out=$(mktemp -d "$base/walk-rock-light.XXXXXX")
tag=${out##*/walk-}
printf '%s\n' "Retained Rock City lighting evidence at $out"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export XDG_DATA_HOME="$out/data" XDG_CONFIG_HOME="$out/config"
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'

# -S sizes the private display. Resize the selected client once, then leave
# the pointer in the interior and the camera at its ordinary startup framing.
steps='waitlog:(?:^|:\s)Agent\splaytest\squit\sshortcut:\sF12$:30 waitlog:(?:^|:\s)Home\sready$:30
resize:roadside:1920:1080 center:roadside sleep:5 shot:home-start
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\sdawn$:30 sleep:1 shot:home-light-dawn
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\snight$:30 sleep:1 shot:home-light-night
key:F4:0.2 waitlog:^\S+\s+INFO\s+\S+:\sHome\slight\soriginal$:30 sleep:1 shot:home-light-original'

mkdir -p -- "$XDG_DATA_HOME/aetherfall"
walk_settings >"$out/data/aetherfall/settings.txt"
: > "$out/.capture-start"
"$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1920x1080 \
    -r 'Home ready' -i "$steps" -- "${walk_still_flags[@]}" --rock-city || fail "Rock City lighting walker failed in $out"

# Keep the unique DF tag outside the sheet's fixed walk directory. Rename
# the original PNGs without resampling. The sheet verifies and decodes each.
python3 -B - "$out" "$tag" <<'PY'
import re
import sys
from pathlib import Path

from PIL import Image

sys.path.insert(0, "tools")
from rock_light_sheet import CAPTURES, WALK

out = Path(sys.argv[1])
tag = sys.argv[2]
start = (out / ".capture-start").stat().st_mtime_ns


def fresh(path, after):
    if path.is_symlink() or not path.is_file():
        sys.exit(f"Missing regular evidence file at {path}")
    modified = path.stat().st_mtime_ns
    if modified <= after:
        sys.exit(f"Stale or out-of-order evidence at {path}")
    return modified


log = out / "game.log"
fresh(log, start)
expected = ["Agent playtest quit shortcut: F12", "Home ready",
            "Home light dawn", "Home light night", "Home light original"]
actual = []
for line in log.read_text(errors="replace").splitlines():
    if re.search(r"\bERROR\b|panicked at|wgpu error|device lost", line, re.I):
        sys.exit(f"Game error in {log}: {line}")
    message = re.sub(r"^\S+\s+INFO\s+\S+:\s+", "", line)
    if message in expected or message == "Game ready" or message.startswith("Home light "):
        actual.append(message)
if actual != expected:
    sys.exit(f"Unexpected lighting markers in {log}: {actual!r}")

directory = out / WALK
directory.mkdir()
previous = start
for _, name in CAPTURES:
    source = out / name.replace("rock-preview-", f"{tag}-", 1)
    previous = fresh(source, previous)
    with Image.open(source, formats=("PNG",)) as image:
        if image.size != (1920, 1080):
            sys.exit(f"{source}: expected 1920x1080, got {image.width}x{image.height}")
    source.rename(directory / name)
PY

python3 -B tools/rock_light_sheet.py "$out/walk-rock-preview" --output "$out/rock-light.png"

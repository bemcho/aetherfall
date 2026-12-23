#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# Run the same grouped DF verify command on the grey and dressed revisions.
set -eu

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'The Table pilot walk takes no arguments'
tree=${PWQ_TREE:-}
case "$tree" in /*) ;; *) fail 'Expected an absolute PWQ_TREE' ;; esac
case ${PWQ_OUT:-} in /*) ;; *) fail 'Expected an absolute PWQ_OUT' ;; esac
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -d "$PWQ_OUT" ] ||
    fail 'Run the Table pilot walk in grouped DF verify'

walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"
base="$tree/target/playtest"
[ ! -L "$tree/target" ] && [ ! -L "$base" ] && [ -x "$base/aetherfall" ] ||
    fail "Expected the queued binary at $base/aetherfall"

size=1280x720
out=$(mktemp -d "$base/walk-table-pilot.XXXXXX")
tag=${out##*/walk-}
settings="$out/data/aetherfall/settings.txt"
launcher="$out/launch-table-pilot"
started="$out/.capture-start"
trap 'rm -f -- "$launcher" "$started"' 0
mkdir -p -- "${settings%/*}"
# Gardens Off: these pictures are compared with those of earlier revisions, and Ultra, the default,
# plants over the Table.
walk_settings 'display.mode = windowed' "display.size = $size" 'game.gardens = off' > "$settings"

# The walker supplies one flag. Start the game itself on the Rock City preview and
# log its exit so the input script can wait before any walker fallback key.
cat > "$launcher" <<'SH'
#!/usr/bin/env bash
set -eu
. "$PWQ_TREE/tools/walk_flags.sh"
if [ "$#" -ne 1 ] || [ "$1" != --agent-playtest ]; then
    printf '%s\n' 'Expected only the standard walker launch flag' >&2
    exit 2
fi
"$PWQ_TREE/target/playtest/aetherfall" "${walk_still_flags[@]}" --rock-city
printf '%s\n' 'Table pilot Home process exited cleanly'
SH
chmod 700 "$launcher"

# At far zoom, the south pan reaches the rim
# limit. Pan back to the WeighHouse for one pair, then return to the tank's rim.
# Ordinary Home has fixed yaw and pitch and no under-deck view. The deck can
# occlude the tank. The zoom samples are framing evidence only. The near ones
# are 12 wheel notches in from the 2,400 m stop, at 191 m.
# The closure log comes one presented frame early. 0.5 s covers frames up to 250 ms.
steps='sleep:0.5 shot:opening
scroll:-24 sleep:1 key:Down:1 sleep:0.3 key:Up:0.30 sleep:1 shot:hall-far
scroll:12 sleep:1 shot:hall-near
scroll:-24 sleep:1 key:Down:1 sleep:0.3 key:Left:0.24 sleep:1 shot:rim-far
scroll:12 sleep:1 shot:rim-near
key:Escape:0.2 sleep:0.5 key:Up:0.2 sleep:0.3 key:Return:0.2
sleep:0.5 key:Right:0.2 sleep:0.3 key:Return:0.2
waitlog:^Table\spilot\sHome\sprocess\sexited\scleanly$:15'

printf '%s\n' "Table pilot evidence at $out"
: > "$started"
ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info' \
    "$walk" -t "$tag" -c "$tree" -b "$launcher" -S "$size" -r 'Home shown after' -i "$steps" || {
    status=$?
    printf '%s\n' "Table pilot walker failed in $out" >&2
    exit "$status"
}

check_fresh() {
    [ -f "$1" ] && [ ! -L "$1" ] && [ -s "$1" ] || fail "Missing or invalid $2 at $1"
    [ "$1" -nt "$started" ] || fail "Stale $2 at $1"
}

log="$out/game.log"
check_fresh "$log" 'game log'
if ! awk '
    { line = tolower($0) }
    /(^|[[:space:]])ERROR([[:space:]]|:)/ ||
    line ~ /panicked at|wgpu (error|validation error)|shadererror|rendererror/ ||
    line ~ /(shader|render(er| pipeline)?)[^:]* (error|failed|failure)/ ||
    line ~ /(error (processing|compiling|loading)|failed to (process|compile|load)) shader/ {
        print
        failed = 1
    }
    END { exit failed }
' "$log" >&2; then
    fail "Table pilot game errors in $log"
fi
markers=$(sed -nE 's/.*(Home ready|Game ready|Agent playtest quit shortcut: F12|Table pilot Home process exited cleanly)$/\1/p' "$log")
[ "$markers" = 'Home ready
Table pilot Home process exited cleanly' ] || fail "Expected ordinary Home startup and clean exit in $log"

for shot in opening hall-far hall-near rim-far rim-near; do
    path="$out/$tag-$shot.png"
    check_fresh "$path" 'screenshot'
    set -- "$@" "$path"
done

python3 -B - "$size" "$@" <<'PY'
from os import SEEK_END
from pathlib import Path
import sys

from PIL import Image

size, *paths = sys.argv[1:]
expected = tuple(map(int, size.split("x")))
png_iend = b"\x00\x00\x00\x00IEND\xae\x42\x60\x82"

for path in map(Path, paths):
    try:
        with path.open("rb") as capture:
            with Image.open(capture, formats=("PNG",)) as image:
                if image.size != expected:
                    width, height = image.size
                    sys.exit(f"{path}: expected {size} PNG, got {width}x{height}")
                image.verify()

            # Pillow's verify stops before the IEND checksum.
            capture.seek(-len(png_iend), SEEK_END)
            if capture.read(len(png_iend)) != png_iend:
                raise ValueError("missing or damaged IEND chunk")
            with Image.open(capture, formats=("PNG",)) as image:
                extrema = image.convert("RGB").getextrema()
    except (OSError, EOFError, SyntaxError, ValueError, Image.DecompressionBombError) as error:
        sys.exit(f"{path}: cannot decode PNG ({error})")
    if all(low == high for low, high in extrema):
        sys.exit(f"{path}: solid RGB frame")
PY

printf '%s\n' 'Table pilot captured five views for visual comparison.'

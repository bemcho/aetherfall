#!/bin/sh
set -eu
export LC_ALL=C

fail() {
    printf 'frame-rate: %s\n' "$*" >&2
    exit 1
}

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
tag=frame-rate
out="$tree/target/playtest/walk-$tag"
log="$out/game.log"
save="$out/save.ron"
settings="$out/data/aetherfall/settings.txt"

rm -f -- "$settings" "$save" "$log" "$out/$tag"-*.png
mkdir -p -- "$(dirname -- "$settings")"
printf '%s\n' 'display.mode = windowed' 'display.size = 1920x1080' 'display.vsync = off' > "$settings"

steps='waitlog:Home\sview:\slive\sHome\sat\stick\s:30'
steps="$steps waitlog:Home\s0:\sPromptOpened\(StartCard\):30 sleep:1 key:Return:0.1"
steps="$steps sleep:2 shot:first sleep:1 shot:second"

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1920x1080 \
    -r 'Home shown after' -f -i "$steps" "$@" -- \
    --home --new --age-seed 1 --home-save "$save" --show-frame-rate || fail 'Dark Factory walk failed'

grep -Fq 'mode=windowed size=1920x1080 window=1920x1080' "$log" || fail "no 1920x1080 window in $log"
if grep -Eq '(^|[[:space:]])ERROR[[:space:]]|panicked at' "$log"; then
    fail "an error or a panic in $log"
fi

python3 - "$out/$tag-first.png" "$out/$tag-second.png" <<'PY'
from pathlib import Path
import sys
from PIL import Image


def readout(path):
    frame = Image.open(path).convert("RGB")
    if frame.size != (1920, 1080):
        raise SystemExit(f"unexpected picture size {frame.size} in {path}")
    corner = frame.crop((1784, 8, 1912, 24))
    corner.save(path.with_stem(path.stem + "-corner"))

    # Sample the solid part of the secondary text, ignoring the scene behind it.
    ink = (169, 176, 184)
    pixels = {(x, y) for y in range(16) for x in range(128)
              if max(abs(a - b) for a, b in zip(corner.getpixel((x, y)), ink)) <= 18}
    suffix = {(x, y) for x, y in pixels if x >= 113}
    values = pixels - suffix
    if len(suffix) < 8 or len(values) < 40:
        raise SystemExit(f"missing frame rate in {path}")
    return suffix, values


first_suffix, first = readout(Path(sys.argv[1]))
second_suffix, second = readout(Path(sys.argv[2]))
if len(first_suffix & second_suffix) < 8:
    raise SystemExit("missing fixed ms suffix")
if len(first ^ second) < 5:
    raise SystemExit("frame rate did not change")
PY

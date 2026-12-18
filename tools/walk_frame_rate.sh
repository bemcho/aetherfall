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
reading='waitlog:Frame\srate\sreadout\x3a\s\d+\sfps\s{2}\d+\.\d\sms:10'
steps="$steps sleep:2 $reading $reading shot:first sleep:1 shot:second"

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1920x1080 \
    -r 'Home shown after' -f -i "$steps" "$@" -- \
    --home --new --age-seed 1 --home-save "$save" --show-frame-rate || fail 'Dark Factory walk failed'

grep -Fq 'mode=windowed size=1920x1080 window=1920x1080' "$log" || fail "no 1920x1080 window in $log"
if grep -Eq '(^|[[:space:]])ERROR[[:space:]]|panicked at' "$log"; then
    fail "an error or a panic in $log"
fi

python3 - "$log" "$out/$tag-first.png" "$out/$tag-second.png" <<'PY'
from pathlib import Path
import re
import sys
from PIL import Image


def readout(path):
    frame = Image.open(path).convert("RGB")
    if frame.size != (1920, 1080):
        raise SystemExit(f"unexpected picture size {frame.size} in {path}")
    # The rightmost 100 px fit even the shortest 14-character line at 7.2 px per cell.
    corner = frame.crop((1812, 8, 1912, 21))
    corner.save(path.with_stem(path.stem + "-corner"))

    def stroke(x, y):
        pixel = corner.getpixel((x, y))
        if max(abs(a - b) for a, b in zip(pixel, (169, 176, 184))) > 18:
            return False
        return any(max(corner.getpixel((near, y))) < 110
                   for near in (x - 2, x + 2) if 0 <= near < corner.width)

    # Retained Home corners have zero ink matches. Require several thin strokes
    # across both numbers and the fixed "ms", excluding flat grey-blue patches.
    for left, right, minimum in [(0, 46, 12), (46, 85, 12), (85, 100, 5)]:
        count = sum(stroke(x, y) for y in range(corner.height) for x in range(left, right))
        if count < minimum:
            raise SystemExit(f"missing frame rate in {path} at columns {left}:{right} ({count} pixels)")


log, first, second = map(Path, sys.argv[1:])
readings = re.findall(r"Frame rate readout: (\d+ fps  \d+\.\d ms)", log.read_text())
if len(set(readings)) < 2:
    raise SystemExit("frame rate did not change")
readout(first)
readout(second)
PY

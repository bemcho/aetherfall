#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
walk_omit_flag --no-frame-rate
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
# SMAA, stored by the walk itself, so the default does not matter: under TAA no two captures of
# one view are alike. Gardens Off: the figures' limits were set without the plants that Ultra, the
# default, now draws.
printf '%s\n' 'display.mode = windowed' 'display.size = 1920x1080' 'display.vsync = off' \
    'game.gfx_aa = smaa' 'game.gardens = off' > "$settings"

steps='waitlog:Home\sview:\slive\sHome\sat\stick\s:30'
steps="$steps waitlog:Home\s0:\sPromptOpened\(StartCard\):30 sleep:1 key:Return:0.1"
reading='waitlog:Frame\srate\sreadout\x3a\s\d+\sfps\s{2}\d+\.\d\sms:10'
steps="$steps sleep:2 $reading $reading shot:first sleep:1 shot:second"

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1920x1080 \
    -r 'Home shown after' -i "$steps" "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --new --age-seed 1 --home-save "$save" || fail 'Dark Factory walk failed'

grep -Fq 'mode=windowed size=1920x1080 window=1920x1080' "$log" || fail "no 1920x1080 window in $log"
if grep -Eq '(^|[[:space:]])ERROR[[:space:]]|panicked at' "$log"; then
    fail "an error or a panic in $log"
fi

python3 - "$log" "$out/$tag-first.png" "$out/$tag-second.png" <<'PY'
from pathlib import Path
import re
import sys
from statistics import correlation, pstdev
from PIL import Image, ImageDraw, ImageFont


def suffix_mask():
    font = ImageFont.truetype("assets/fonts/IBMPlexMono-Medium.ttf", 12)
    width, height = font.getbbox("ms", anchor="lt")[2:]
    mask = Image.new("L", (width, height + 2))
    ImageDraw.Draw(mask).text((0, 1), "ms", font=font, anchor="lt", fill=255)
    return mask


def shows_suffix(corner, mask):
    grey = corner.convert("L")
    shape = mask.tobytes()
    # Flat patches lack contrast. Thin lines cannot match both the strokes and
    # gaps of "ms" across the box, whether the letters are lighter or darker.
    for right in range(grey.width - 2, grey.width + 1):
        for top in range(grey.height - mask.height + 1):
            box = (right - mask.width, top, right, top + mask.height)
            pixels = grey.crop(box).tobytes()
            if pstdev(pixels) >= 3 and abs(correlation(shape, pixels)) >= 0.65:
                return True
    return False


def readout(path, mask):
    frame = Image.open(path).convert("RGB")
    if frame.size != (1920, 1080):
        raise SystemExit(f"unexpected picture size {frame.size} in {path}")
    # The rightmost 100 px fit even the shortest 14-character line at 7.2 px per cell.
    corner = frame.crop((1812, 8, 1912, 21))
    corner.save(path.with_stem(path.stem + "-corner"))

    if not shows_suffix(corner, mask):
        raise SystemExit(f"missing frame rate suffix in {path}")


log, first, second = map(Path, sys.argv[1:])
readings = re.findall(r"Frame rate readout: (\d+ fps  \d+\.\d ms)", log.read_text())
if len(set(readings)) < 2:
    raise SystemExit("frame rate did not change")
mask = suffix_mask()
readout(first, mask)
readout(second, mask)
PY

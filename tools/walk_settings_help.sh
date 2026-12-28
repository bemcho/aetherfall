#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
# Settings tooltips by real pointer and keys, at 1920x1080 and 2560x1440. Each size is one live Home
# launch with its own data folder and its own copy of a save.
#   city-2x        in the city, before Settings: the pointer rests on 2x and its box shows. A click there,
#                  with the box open, sets the speed.
#   city-value     the pointer rests on Headroom, a value that lets the pointer through: its box shows,
#                  and the wheel there still zooms the city, as city-zoomed shows.
#   display-keys   Settings as it opens: the selected row speaks, its box right of the row.
#   display, audio, graphics, controls, game   the pointer rests on one row of each tab.
#   last-row-keys, last-row   the lowest row that has a tooltip (Hold to crouch, Controls).
#   choice-off, choice-low   the pointer rests on the right arrow of Clouds (Game tab) and clicks it:
#                  the box stays and its second line follows the new choice.
#   *-away         the pointer has left the rows: the box is gone.
# A box is proven by the pixels where it belongs that differ from an -away picture of the same page, so
# a box that never shows and one that never leaves both fail. The walk cannot read the text: read
# every picture. Neither size is small enough for a box to flip at the window's edge.
set -eu

fail() {
    printf 'settings-help: %s\n' "$*" >&2
    exit 1
}

tree=${PWQ_TREE:-$PWD}
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'

# The Settings window of these two sizes, in pixels: 560 wide in the middle, rows 25 inside its
# edges, its top 1% down a window too low for the whole Controls page and centred on that page's
# 1390 otherwise. Value rows are 50 apart, binding rows 48.
layout() {
    local width=${1%x*} height=${1#*x}
    content_left=$(((width - 560) / 2 + 25))
    top=$((height > 1390 ? (height - 1390) / 2 : height / 100))
    name_x=$((content_left + 80))
    arrow_x=$((content_left + 483))
    keys_box_x=$((content_left + 524))
    double_x=$((width / 2 + 176))
    # Hold to crouch once the keys have revealed Reset all: scrolled up in the low window only.
    case $1 in
        1920x1080) last_row_y=830 ;;
        2560x1440) last_row_y=$((top + 99 + 48 * 22)) ;;
        *) fail "no layout for $1" ;;
    esac
}

# The middle of the time buttons beside the date.
time_buttons_y=28

value_row() { printf '%s' $((top + 100 + 50 * $1)); }
binding_row() { printf '%s' $((top + 99 + 48 * $1)); }

# The rows the pointer rests on, counted from 0 at the top of their page: Antialiasing on Graphics,
# City stone and Clouds on Game.
antialiasing_row=2
city_stone_row=5
clouds_row=2

# A slow game, two others beside it, needed up to 2 s to show a box (23/12/2026).
box_wait='sleep:2.5'
# A box leaving needs a slow game's frames too; one that never leaves fails after any wait.
away="at:100:100 $box_wait"

# rest X Y NAME: the pointer rests there for NAME, then leaves for NAME-away.
rest() {
    printf 'at:%s:%s %s shot:%s %s shot:%s-away' "$1" "$2" "$box_wait" "$3" "$away" "$3"
}

next_tab='key:Tab:0.2 sleep:0.5'
# From Stop, the row the pointer left selected: past the first row to Back, Apply, Reset all and the
# last action.
to_last_row='key:Up:0.2 sleep:0.3 key:Up:0.2 sleep:0.3 key:Up:0.2 sleep:0.3 key:Up:0.2 sleep:0.3
key:Up:0.2'
# Headroom in the purse, top left at every size.
headroom=80:67

# Rests on 2x for its box, then clicks it with the box open, and stops the clock again. Then rests on
# Headroom for its box, and turns the wheel there: in, and out again.
city_steps() {
    printf '%s' "$(rest "$double_x" "$time_buttons_y" city-2x) at:$double_x:$time_buttons_y $box_wait" \
        ' drag:1:0:0:0.1 waitlog:(?:^|:\s)Home\sspeed:\s2x$:15' \
        ' key:space:0.1 waitlog:(?:^|:\s)Home\sspeed:\spaused$:15' \
        " at:$headroom $box_wait shot:city-value scroll:4 $box_wait shot:city-zoomed scroll:-4 sleep:1"
}

city_ready='waitlog:(?:^|:\s)Home:\snew\scity\sready$:300 sleep:1'
# F1 and L take the windows and name chips off the city. Settings is the row before Quit, two steps
# up from a fresh Pause menu.
open_settings='key:F1:0.2 waitlog:(?:^|:\s)Home\swindows:\sHidden$:30
key:L:0.2 waitlog:(?:^|:\s)City\snames:\sHidden$:30
at:0:0 key:Escape:0.2 sleep:0.5 key:Up:0.2 sleep:0.3 key:Up:0.2 sleep:0.3 key:Return:0.2'

# The steps of one size; layout must have run. Tabs: Display, Audio, Graphics, Controls, Game.
walk_steps() {
    printf '%s ' "$city_ready" "$(city_steps)" "$open_settings $box_wait shot:display-keys" \
        "$(rest "$name_x" "$(value_row 2)" display)" \
        "$next_tab $(rest "$name_x" "$(value_row 1)" audio)" \
        "$next_tab $(rest "$name_x" "$(value_row $antialiasing_row)" graphics)" \
        "$next_tab $(rest "$name_x" "$(binding_row 1)" controls)" \
        "$to_last_row $box_wait shot:last-row-keys $(rest "$name_x" "$last_row_y" last-row)" \
        "$next_tab $(rest "$name_x" "$(value_row $city_stone_row)" game)" \
        "at:$arrow_x:$(value_row $clouds_row) $box_wait shot:choice-off" \
        "drag:1:0:0:0.1 $box_wait shot:choice-low $away shot:choice-away"
}

# box SHOT OTHER X Y [HEIGHT LEAST]: at least LEAST of the pixels of that strip differ.
box() {
    printf '%s:%s:%s:%s:%s:%s\n' "$1" "$2" "$3" "$4" "${5:-40}" "${6:-0.03}"
}

# Where each box belongs: under the pointer's row, or right of the keys' row.
boxes() {
    local under=$((name_x + 14)) under_arrow=$((arrow_x + 14))
    # The living city also moves behind this one, so most of the strip must be the box.
    box city-2x city-2x-away $((double_x + 14)) $((time_buttons_y + 38)) 16 0.5
    box city-value city-2x-away 94 105 16 0.5
    # The middle of the city, far from any box and window.
    box city-zoomed city-value "$((content_left + 60))" "$((top + 300))" 150 0.3
    box display-keys display-away "$keys_box_x" $(($(value_row 0) - 15))
    box display display-away "$under" $(($(value_row 2) + 30))
    box audio audio-away "$under" $(($(value_row 1) + 30))
    box graphics graphics-away "$under" $(($(value_row $antialiasing_row) + 30))
    box controls controls-away "$under" $(($(binding_row 1) + 30))
    box last-row-keys controls-away "$keys_box_x" $((last_row_y - 14))
    box last-row last-row-away "$under" $((last_row_y + 30))
    box game game-away "$under" $(($(value_row $city_stone_row) + 30))
    box choice-off choice-away "$under_arrow" $(($(value_row $clouds_row) + 30))
    box choice-low choice-away "$under_arrow" $(($(value_row $clouds_row) + 30))
    box choice-low choice-off "$under_arrow" $(($(value_row $clouds_row) + 30)) 150 0.02
}

# check_run SIZE CHECK...: the log, and that each box is where it belongs.
check_run() {
    python3 -B - "$out" "$tag" "$@" <<'PY'
import re
import sys
from pathlib import Path

from PIL import Image, ImageChops

STRIP_WIDTH = 390


def fail(message):
    sys.exit(f"settings-help: {message}")


def check_log(log, size):
    text = log.read_text(errors="replace")
    bad = re.search(
        r"\bERROR\b|panicked at|Settings not saved|Settings help:|settings: .* is described", text
    )
    if bad:
        fail(f"{log}: unexpected {bad[0]}")
    if f"window={size}" not in text:
        fail(f"{log}: no {size} window")


def picture(path, size, after):
    if not path.is_file() or path.stat().st_mtime_ns <= after:
        fail(f"missing or stale picture {path}")
    with Image.open(path, formats=("PNG",)) as image:
        rgb = image.convert("RGB")
    if f"{rgb.width}x{rgb.height}" != size:
        fail(f"{path}: expected {size}, got {rgb.size}")
    return rgb


def changed_share(first, second, strip):
    difference = ImageChops.difference(first.crop(strip), second.crop(strip)).convert("L")
    return sum(difference.histogram()[11:]) / (difference.width * difference.height)


directory, tag, size, *checks = sys.argv[1:]
directory = Path(directory)
after = (directory / ".capture-start").stat().st_mtime_ns
check_log(directory / "game.log", size)
for check in checks:
    shot, other, left, top, height, least = check.split(":")
    first, second = (picture(directory / f"{tag}-{name}.png", size, after) for name in (shot, other))
    left, top = int(left), int(top)
    share = changed_share(first, second, (left, top, left + STRIP_WIDTH, top + int(height)))
    if share < float(least):
        fail(f"no tooltip change at {left},{top} between {shot} and {other}: {share:.3f}")
PY
}

capture() {
    local size=$1 save checks
    tag=settings-help-$size
    out="$tree/target/playtest/walk-$tag"
    save="$out/scratch/board_day8.ron"
    layout "$size"
    mkdir -p -- "$out/data/aetherfall" "$out/scratch"
    rm -f -- "$out/game.log" "$out"/*.png
    walk_settings 'display.mode = windowed' "display.size = $size" 'game.clouds = off' \
        'game.gfx_aa = smaa' 'game.gfx_home_look = off' 'game.tooltips = on' > "$out/data/aetherfall/settings.txt"
    cp -- "$tree/data/home/saves/board_day8.ron" "$save"
    : > "$out/.capture-start"

    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "$size" -T 600 -F 0 \
        -r 'Home shown after' -i "$(walk_steps)" -- "${walk_still_flags[@]}" \
        --home --continue --home-save "$save" || fail "DF walker failed in $out"

    mapfile -t checks < <(boxes)
    check_run "$size" "${checks[@]}"
}

[ -x "$walk" ] || fail "DF walker unavailable at $walk"
capture 1920x1080
capture 2560x1440

printf '%s\n' 'Tooltips came and went on 2x and Headroom in the city, where a click and the wheel still worked, and beside one row of each Settings tab at 1920x1080 and 2560x1440.' \
    'Read every picture: the text belongs to the row, the box covers no value and stays in the window,' \
    'and choice-low says what Low does where choice-off said what Off does.'

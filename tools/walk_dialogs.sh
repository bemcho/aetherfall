#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
set -eu

tree=${PWQ_TREE:-$PWD}
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
size=720x400
initial_size=700x390
keyboard=dialogs-720x400-1x
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info,winit::platform_impl::linux::x11::window=info'

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

capture() {
    tag=$1 start=$2 steps=$3
    shift 3
    out="$tree/target/playtest/walk-$tag"
    settings="$out/data/aetherfall/settings.txt"
    log="$out/game.log"
    mkdir -p "$(dirname "$settings")"
    rm -f "$settings" "$log"
    # Gardens Off: brass is counted over the city, where Ultra, the default, plants leaves.
    walk_settings 'display.mode = windowed' "display.size = $start" 'game.gardens = off' > "$settings"
    for shot do rm -f "$out/$tag-$shot.png"; done

    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "$size" \
        -r 'Home shown after' -i "$steps" -- "${walk_still_flags[@]}" --rock-city

    # F12 only exits a Match. A successful wait in Home requires ordinary Quit.
    markers=$(sed -nE 's/.*(Agent playtest quit shortcut: F12|Home ready|Game ready)$/\1/p' "$log")
    [ "$markers" = 'Agent playtest quit shortcut: F12
Home ready' ] || fail "Unexpected startup sequence in $log"
    grep -Eq 'Guessed window scale factor: 1$' "$log" || fail "Expected 1x scale in $log"
    if grep -Eq ' ERROR |panicked at|Settings not saved' "$log"; then
        fail "Game or settings error in $log"
    fi
    for observed in "$start" "$size"; do
        grep -Fq "Display settings: file=$settings mode=windowed size=$observed window=$observed" "$log" \
            || fail "Expected isolated windowed ${observed} in $log"
    done
    grep -Fxq 'display.mode = windowed' "$settings" && grep -Fxq "display.size = $size" "$settings" \
        || fail "Expected $size to be kept in $settings"
    for shot do
        path="$out/$tag-$shot.png"
        [ "$(identify -format '%m %wx%h' "$path")" = "PNG $size" ] || fail "Expected fresh PNG at $size in $path"
    done
}

focused_button() {
    # Mask the brass gradient in sRGB. Require one dense, button-sized region
    # so the thin focus outline and small scene highlights do not count.
    components=$(convert "$1" -colorspace sRGB \
        -fx 'r >= 0.60 && r-g >= 0.06 && g-b >= 0.15 ? 1 : 0' \
        -depth 8 -colorspace gray -define connected-components:verbose=true \
        -connected-components 8 null:) || return 1
    printf '%s\n' "$components" | awk '
        $5 == "gray(255)" && $2 ~ /^[0-9]+x[0-9]+\+[0-9]+\+[0-9]+$/ {
            split($2, box, /[x+]/)
            w = box[1]; h = box[2]; left = box[3]; top = box[4]
            if (w >= 44 && h >= 35 && h <= 55 && $4 >= 0.65 * w * h) {
                x = int(left + w / 2)
                y = int(top + h / 2)
                first = left
                past_last = left + w
                first_row = top
                past_last_row = top + h
                count++
            }
        }
        END {
            if (count != 1) exit 1
            print x, y, first, past_last, first_row, past_last_row
        }'
}

check_button_elevation() {
    python3 - "$1" "$2" <<'PY' || fail "Expected raised brass bevel in $1"
from statistics import median
import subprocess
import sys

path, bounds = sys.argv[1:]
_, _, left, right, top, bottom = map(int, bounds.split())
# Use the middle half of the button to stay clear of rounded corners.
inset = (right - left) // 4
width = right - left - 2 * inset
first_row = top - 2
height = bottom + 3 - first_row
rgb = subprocess.check_output([
    "convert", path, "-colorspace", "sRGB",
    "-crop", f"{width}x{height}+{left + inset}+{first_row}",
    "-depth", "8", "rgb:-",
])
if len(rgb) != 3 * width * height:
    sys.exit(1)


def row(y):
    offset = (y - first_row) * width * 3
    pixels = rgb[offset:offset + width * 3]
    return zip(pixels[::3], pixels[1::3], pixels[2::3])


def luma(red, green, blue):
    return 0.2126 * red + 0.7152 * green + 0.0722 * blue


def bevel(edge, inboard, direction):
    fill = median(luma(*pixel) for y in inboard for pixel in row(y))
    # Allow for rasterization and the darker bevel falling outside the brass
    # mask. Stop before the separate focus outline, which has a 3 px offset.
    for y in range(edge - 2, edge + 3):
        # Require warm pixels with visible contrast across two thirds of the strip.
        hits = sum(
            red - green >= 12 and green - blue >= 24
            and direction * (luma(red, green, blue) - fill) >= 18
            for red, green, blue in row(y)
        )
        if hits * 3 >= width * 2:
            return True
    return False


# Board 11 lights the upper brass edge and darkens the lower one. Requiring
# both directions distinguishes the bevel from a uniform border or fill ramp.
sys.exit(not (bevel(top, range(top + 4, top + 8), 1)
              and bevel(bottom, range(bottom - 8, bottom - 4), -1)))
PY
}

quit_targets() {
    printf '%s\n' "$1" "$2" | awk '
        NR == 1 { cx = $1; cy = $2; right = $4 }
        NR == 2 && $3 >= right && $2 >= cy - 8 && $2 <= cy + 8 {
            printf "at:%d:%d at:%d:%d\n", $1, $2, cx, cy
            found = 1
        }
        END { if (!found) exit 1 }'
}

check_hover_focus() {
    focus=$(focused_button "$1") || fail "Expected one brass focus button in $1"
    IFS=' ' read -r hover_x hover_y _ <<EOF
$focus
EOF
    keyboard_y=${2##*:}
    delta_y=$((hover_y - keyboard_y))
    # Hover can lift the face 2 px. Allow one more vertical pixel for rounding.
    if [ "at:$hover_x" != "${2%:*}" ] || [ "$delta_y" -lt -3 ] || [ "$delta_y" -gt 3 ]; then
        fail "Expected brass focus near $2 in $1, found at:$hover_x:$hover_y"
    fi
    check_button_elevation "$1" "$focus"
}

open_pause='key:Escape:0.2 sleep:0.5'
# Quit is the last row of the Pause menu and Settings the one before it: one and two steps up from a
# fresh menu, whatever rows come before them.
open_quit='key:Up:0.2 key:Return:0.2 sleep:0.5'

# The private display offers 720x400. Start smaller so Apply opens Keep/Revert.
capture "$keyboard" "$initial_size" "sleep:1 at:0:0 $open_pause
key:Up:0.2 key:Up:0.2 key:Return:0.2 sleep:0.5 key:Down:0.2 key:Right:0.2
key:Down:0.2 key:Down:0.2 key:Down:0.2 key:Return:0.2
waitlog:Display\ssettings.*mode=windowed\ssize=${size}\swindow=${size}\$:15 sleep:0.5 shot:resolution-confirm
key:Up:0.2 key:Return:0.2 sleep:0.5 shot:settings
key:Escape:0.2 sleep:0.5 key:Escape:0.2 sleep:0.5 $open_pause shot:pause
$open_quit shot:quit-cancel-focus key:Right:0.2 sleep:0.5 shot:quit-quit-focus
key:Return:0.2" resolution-confirm settings pause quit-cancel-focus quit-quit-focus

cancel_shot="$out/$keyboard-quit-cancel-focus.png"
quit_shot="$out/$keyboard-quit-quit-focus.png"
if ! cancel_focus=$(focused_button "$cancel_shot") ||
    ! quit_focus=$(focused_button "$quit_shot") ||
    ! points=$(quit_targets "$cancel_focus" "$quit_focus"); then
    fail "Could not locate distinct horizontal Cancel and Quit focus buttons in $out"
fi
check_button_elevation "$cancel_shot" "$cancel_focus"
check_button_elevation "$quit_shot" "$quit_focus"
quit_at=${points% *}
cancel_at=${points#* }

# Anchor the already full-size window to the private screen for X11 input.
capture "$keyboard-hover" "$size" "sleep:1 resize:roadside:${size%x*}:${size#*x} at:0:0 $open_pause $open_quit
$quit_at sleep:0.5 shot:quit-hover $cancel_at sleep:0.5 shot:cancel-hover
$quit_at sleep:0.3 click:1" quit-hover cancel-hover

check_hover_focus "$out/$keyboard-hover-quit-hover.png" "$quit_at"
check_hover_focus "$out/$keyboard-hover-cancel-hover.png" "$cancel_at"

printf '%s\n' 'Verified 720x400 1x dialog evidence and raised Cancel and Quit on keyboard and hover from two clean Home exits.'

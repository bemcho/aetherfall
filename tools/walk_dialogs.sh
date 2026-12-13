#!/bin/sh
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
    printf '%s\n' 'display.mode = windowed' "display.size = $start" > "$settings"
    for shot do rm -f "$out/$tag-$shot.png"; done

    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "$size" \
        -r 'Home ready' -i "$steps"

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

open_pause='key:Escape:0.2 sleep:0.5'
open_quit='key:Down:0.2 key:Down:0.2 key:Return:0.2 sleep:0.5'

# The private display offers 720x400. Start smaller so Apply opens Keep/Revert.
capture "$keyboard" "$initial_size" "sleep:1 at:0:0 $open_pause
key:Down:0.2 key:Return:0.2 sleep:0.5 key:Down:0.2 key:Right:0.2
key:Down:0.2 key:Down:0.2 key:Down:0.2 key:Return:0.2
waitlog:Display\ssettings.*mode=windowed\ssize=${size}\swindow=${size}\$:15 sleep:0.5 shot:resolution-confirm
key:Up:0.2 key:Return:0.2 sleep:0.5 shot:settings
key:Escape:0.2 sleep:0.5 key:Escape:0.2 sleep:0.5 $open_pause shot:pause
$open_quit shot:quit-cancel-focus key:Right:0.2 sleep:0.5 shot:quit-quit-focus
key:Return:0.2" resolution-confirm settings pause quit-cancel-focus quit-quit-focus

read_labels() {
    # Enlarge glyphs and isolate local contrast for the small button labels.
    convert "$1" -resize 200% -colorspace gray -lat 55x55+10% png:- |
        tesseract stdin stdout -l eng --psm 11 tsv
}

# Read each label from the shot where it is idle. Match the horizontal row to
# distinguish the Quit button from the dialog heading. Halve OCR coordinates.
cancel_labels=$(read_labels "$out/$keyboard-quit-quit-focus.png")
quit_labels=$(read_labels "$out/$keyboard-quit-cancel-focus.png")
points=$(printf '%s\n' "$cancel_labels" separator "$quit_labels" | awk -F '\t' '
    $0 == "separator" { right = 1 }
    $1 == 5 && !right && $12 == "Cancel" {
        cx = int(($7 + $9 / 2) / 2)
        cy = int(($8 + $10 / 2) / 2)
        cancel_count++
    }
    $1 == 5 && right && $12 == "Quit" {
        x = int(($7 + $9 / 2) / 2)
        y = int(($8 + $10 / 2) / 2)
        if (x > cx && y >= cy - 8 && y <= cy + 8) {
            qx = x; qy = y; quit_count++
        }
    }
    END {
        if (cancel_count != 1 || quit_count != 1) exit 1
        printf "at:%d:%d at:%d:%d\n", qx, qy, cx, cy
    }
') || fail "Could not locate horizontal Cancel and Quit labels in $out"
quit_at=${points% *}
cancel_at=${points#* }

# Anchor the already full-size window to the private screen for X11 input.
capture "$keyboard-hover" "$size" "sleep:1 resize:roadside:${size%x*}:${size#*x} at:0:0 $open_pause $open_quit
$quit_at sleep:0.5 shot:quit-hover $cancel_at sleep:0.5 shot:cancel-hover
$quit_at sleep:0.3 click:1" quit-hover cancel-hover

printf '%s\n' 'Captured 720x400 1x dialog evidence from two clean Home exits.'

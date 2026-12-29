#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "${BASH_SOURCE[0]}")/walk_flags.sh"
# Settings, Graphics, Render scale (GFX-01 slice 5). Needs the installed Rock City.
#   settings (--rock-city, 1280x720): opens the Graphics tab by keys, chooses 2x and applies, with a
#     picture of the tab and of the city before and after. Their mean difference is printed.
#   small (--rock-city, 720x400): the same tab in the small window.
#   pick-1x, pick-15x, pick-2x (live Home, 1280x720): one click on one roof picks the same building
#     at 1x, at a saved 1.5x and after applying 2x. Only live Home logs the pick. Then 2x goes
#     through F9 to the battle and back, and through a smaller window and back.
#   move-1x, move-15x, move-2x (live Home, 2560x1440, vsync off): with windows and names hidden,
#     the wheel takes the opening view of the main stair in to 77 m, clear of the roof lift, and
#     three short right-drags turn it slowly over roofs and stairs. The same start and steps at
#     each scale, as video and stills. What each scale costs is measured by
#     tools/speed/render_scale.sh, which plays these moves.
# Each live Home run works on its own copy of a save. All runs use the game's default
# antialiasing (currently SMAA). Check the antialiasing line in the game log.
# Look at the pictures and videos: edges must crawl less above 1x, colours must stay the same and
# no UI may be scaled. The move's stills are not taken at the same frame in every run, so compare by
# eye. The walk can miss a single wrong frame when the scale changes.
set -eu

fail() {
    printf 'render-scale: %s\n' "$*" >&2
    exit 1
}

city_shown='waitlog:(?:^|:\s)New\sRock\sCity\sshown:\s206\sparts$:300'
# The pointer waits in a corner, so no menu row takes the focus from the keys. Settings is the row
# before Quit, two steps up from a fresh Pause menu, and Graphics is two tabs after Display.
open_graphics_tab='at:0:0 key:Escape:0.2 sleep:0.5 key:Up:0.2 sleep:0.3 key:Up:0.2 sleep:0.3
key:Return:0.2 sleep:0.5 key:Tab:0.2 sleep:0.3 key:Tab:0.2 sleep:0.5'
# Down to Render scale, two steps to 2x, then up past Preset and Back to Apply, however many rows
# stand under Render scale.
apply_2x='key:Down:0.2 sleep:0.3 key:Right:0.2 sleep:0.3 key:Right:0.2 sleep:0.3
key:Up:0.2 sleep:0.3 key:Up:0.2 sleep:0.3 key:Up:0.2 sleep:0.3 key:Return:0.2
waitlog:Render\sscale:\s2x,\spicture\s2560x1440,\swindow\s1280x720$:30 sleep:1'
# Off every row, so that no tooltip covers the picture. The keys keep their row.
no_tooltip='at:4:4 sleep:0.2'
close_settings='key:Escape:0.2 sleep:0.5 key:Escape:0.2 sleep:1'

settings_steps="$city_shown at:0:0 sleep:2 shot:city-1x
$open_graphics_tab $no_tooltip shot:graphics-tab $apply_2x shot:graphics-tab-2x $close_settings shot:city-2x"
small_steps="$city_shown sleep:1 resize:roadside:720:400
$open_graphics_tab $no_tooltip shot:graphics-tab-small $close_settings"

live_city='waitlog:(?:^|:\s)Home:\snew\scity\sready$:300'
# F1 and L take the windows and name chips off the city.
hide_windows_and_names='key:F1:0.2 waitlog:(?:^|:\s)Home\swindows:\sHidden$:30
key:L:0.2 waitlog:(?:^|:\s)City\snames:\sHidden$:30'
# The pixel is the first pick of walk_home_new_city.sh, from the same camera.
hide_ui="$live_city at:640:360 sleep:1 $hide_windows_and_names"
click_roof='at:640:360 sleep:0.3 scroll:-36 sleep:1 at:588:386 sleep:0.3 drag:1:0:0:0.2
waitlog:(?:^|:\s)Home\spicked\sbench_hall_1$:30 sleep:2 shot:picked'
saved_pick_steps="$hide_ui $click_roof"
# F9 to the battle and back, then a smaller window and back, all at 2x.
battle_and_back='key:F9:0.2 waitlog:(?:^|:\s)Battle\sshown\safter\s[0-9]+\sms$:30 sleep:1 shot:battle-2x
key:F9:0.2 waitlog:(?:^|:\s)Home\sshown\safter\s[0-9]+\sms$:60 sleep:1 shot:home-again-2x'
smaller_and_back='resize:roadside:960:540
waitlog:Render\sscale:\s2x,\spicture\s1920x1080,\swindow\s960x540$:30 sleep:2
resize:roadside:1280:720
waitlog:Render\sscale:\s2x,\spicture\s2560x1440,\swindow\s1280x720$:30 sleep:2 shot:resized-2x'
pick_2x_steps="$hide_ui $open_graphics_tab $apply_2x $close_settings $click_roof
$battle_and_back $smaller_and_back"

# Twelve wheel notches go from 970 m to 77 m over the main stair, where the eye stays far above
# every roof box. Then three equal short right-drags, with a still before and after each.
# Each rests 0.2 s at both ends, where the game drops the motion of a frame, so none is lost.
orbit='scroll:12 sleep:5 shot:move-0
at:1280:720 drag:3:60:0:4:0.2 sleep:0.5 shot:move-1
at:1280:720 drag:3:60:0:4:0.2 sleep:0.5 shot:move-2
at:1280:720 drag:3:60:0:4:0.2 sleep:0.5 shot:move-3'

# A fresh output folder with its own settings file, so no run sees another's Render scale. Gardens
# Off: Ultra, the default, plants over the roof that is clicked and the pictures that are compared.
new_run() {
    local name=$1 size=$2 scale=$3
    out=$(mktemp -d "$base/walk-render-scale-$name.XXXXXX")
    tag=${out##*/walk-}
    mkdir -p -- "$out/data/aetherfall" "$out/scratch"
    walk_settings 'display.mode = windowed' "display.size = $size" 'display.vsync = off' \
        'game.gardens = off' 'game.clouds = off' "game.gfx_scale = $scale" \
        > "$out/data/aetherfall/settings.txt"
    : > "$out/.capture-start"
    printf 'Retained render scale evidence at %s\n' "$out"
}

# Checks the grouped verify and sets the checkout, the walker and the game's inputs.
render_scale_setup() {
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

    # Only the offline fake walker supplies the WALK overrides. The game checks the release pins.
    export AETHERFALL_CITY_DIR="${AETHERFALL_CITY_WALK_DIR:-$walk_installed_city}"
    export AETHERFALL_CITY_LAYOUT_DIR="${AETHERFALL_CITY_WALK_LAYOUT_DIR:-$walk_installed_city}"
    [ -f "$AETHERFALL_CITY_DIR/threshold/placement.json" ] ||
        fail "The new Rock City is not at $AETHERFALL_CITY_DIR"
    [ -f "$AETHERFALL_CITY_LAYOUT_DIR/table_city.ron" ] ||
        fail "Missing city layout at $AETHERFALL_CITY_LAYOUT_DIR"

    unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
    export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
    export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
    umask 077
    fixture="$tree/data/home/saves/board_day8.ron"
}

# walk_game SIZE STEPS [WALKER OPTION...] -- GAME FLAG...
walk_game() {
    local size=$1 steps=$2
    shift 2
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "$size" -T 600 -F 0 \
        -r 'Home shown after' -i "$steps" "$@" || fail "DF walker failed in $out"
}

# check_run KIND SIZE STEPS SCALE_LINE: the log, the pictures and what this kind of run proves.
# An empty SCALE_LINE means the run stays at 1x and logs no size.
check_run() {
    python3 -B - "$out" "$tag" "$@" <<'PY'
import re
import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageStat

PICKED = "Home picked bench_hall_1"


def fail(message):
    sys.exit(f"render-scale: {message}")


def fresh(path, after):
    if path.is_symlink() or not path.is_file() or path.stat().st_mtime_ns <= after:
        fail(f"missing or stale evidence at {path}")


def check_log(log, size, scale_line):
    text = log.read_text(errors="replace")
    bad = re.search(r"\bERROR\b", text) or re.search(
        r"panicked at|device lost|wgpu (?:validation )?error|out ?of ?memory|loading cover expired",
        text, re.I,
    )
    if bad:
        fail(f"{log}: unexpected {bad[0]}")
    if not re.search(r"Agent playtest quit shortcut: F12$", text, re.M):
        fail(f"{log}: missing F12 quit contract")
    if f"window={size}" not in text:
        fail(f"{log}: no {size} window")
    lines = re.findall(r"Render scale: \d.*$", text, re.M)
    if (lines[-1:] != [scale_line]) if scale_line else lines:
        fail(f"{log}: expected scale line {scale_line!r}, saw {lines}")
    return text


def picture(path, size, after):
    fresh(path, after)
    with Image.open(path, formats=("PNG",)) as image:
        rgb = image.convert("RGB")
    if "x".join(map(str, rgb.size)) != size:
        fail(f"{path}: expected {size}, got {rgb.size}")
    if rgb.getcolors(1):
        fail(f"{path}: blank picture")
    return rgb


def check_settings(directory, pictures):
    settings = directory / "data/aetherfall/settings.txt"
    if "game.gfx_scale = 2" not in settings.read_text().splitlines():
        fail(f"Apply did not save 2x in {settings}")
    difference = ImageChops.difference(pictures["city-1x"], pictures["city-2x"])
    mean = sum(ImageStat.Stat(difference).mean) / 3
    print(f"render-scale: mean difference of the city at 1x and 2x: {mean:.2f} of 255")


def check_pick(log, text, scale_line):
    picked = re.findall(r"Home picked \S+$", text, re.M)
    if picked != [PICKED]:
        fail(f"{log}: expected only {PICKED!r}, saw {picked}")
    if scale_line and scale_line not in text.partition(PICKED)[0]:
        fail(f"{log}: expected {scale_line!r} before the pick")


directory, tag, kind, size, steps, scale_line = sys.argv[1:]
directory = Path(directory)
after = (directory / ".capture-start").stat().st_mtime_ns
log = directory / "game.log"
fresh(log, after)
text = check_log(log, size, scale_line)
pictures = {
    shot: picture(directory / f"{tag}-{shot}.png", size, after)
    for shot in (step[5:] for step in steps.split() if step.startswith("shot:"))
}
if kind == "settings":
    check_settings(directory, pictures)
elif kind == "pick":
    check_pick(log, text, scale_line)
PY
}

applied_line='Render scale: 2x, picture 2560x1440, window 1280x720'

# walk_live_home SIZE STEPS [WALKER OPTION...]: live Home on this run's own copy of the save.
walk_live_home() {
    local size=$1 steps=$2 save="$out/scratch/board_day8.ron"
    shift 2
    cp -- "$fixture" "$save"
    walk_game "$size" "$steps" "$@" -- "${walk_still_flags[@]}" --home --continue --home-save "$save"
}

pick() {
    local name=$1 scale=$2 steps=$3 scale_line=$4
    new_run "$name" 1280x720 "$scale"
    walk_live_home 1280x720 "$steps"
    check_run pick 1280x720 "$steps" "$scale_line"
}

# Each move as NAME SCALE PICTURE; at 1x the picture has no size of its own.
render_scale_moves=('move-1x 1' 'move-15x 1.5 3840x2160' 'move-2x 2 5120x2880')

# The line the game logs for a saved SCALE with its PICTURE size; none without one.
move_scale_line() {
    [ -z "${2:-}" ] || printf 'Render scale: %sx, picture %s, window 2560x1440' "$1" "$2"
}

# move_steps SCALE [PICTURE]: the orbit at one saved scale.
move_steps() {
    local line wait_for_scale=''
    line=$(move_scale_line "$@")
    [ -z "$line" ] || wait_for_scale="waitlog:${line// /\\s}\$:300"
    printf '%s' "$wait_for_scale $live_city at:1280:720 sleep:1 $hide_windows_and_names $orbit"
}

prepare_move() {
    local name=$1 scale=$2
    new_run "$name" 2560x1440 "$scale"
}

# play_move SCALE PICTURE WALKER_OPTION...: the prepared move, with what the walker records.
play_move() {
    local scale=$1 image=$2 steps
    shift 2
    steps=$(move_steps "$scale" "$image")
    walk_live_home 2560x1440 "$steps" "$@"
    check_run move 2560x1440 "$steps" "$(move_scale_line "$scale" "$image")"
}

check_video() {
    local video="$out/$tag.mp4"
    [ ! -L "$video" ] && [ -f "$video" ] && [ "$video" -nt "$out/.capture-start" ] ||
        fail "missing or stale evidence at $video"
    [ -s "$video" ] || fail "empty video at $video"
}

main() {
    [ "$#" -eq 0 ] || fail 'The render scale walk takes no arguments'
    local entry name scale image
    render_scale_setup

    new_run settings 1280x720 1
    walk_game 1280x720 "$settings_steps" -- "${walk_still_flags[@]}" --rock-city
    check_run settings 1280x720 "$settings_steps" "$applied_line"

    new_run small 720x400 1
    walk_game 720x400 "$small_steps" -- "${walk_still_flags[@]}" --rock-city
    check_run small 720x400 "$small_steps" ''

    pick pick-1x 1 "$saved_pick_steps" ''
    pick pick-15x 1.5 "$saved_pick_steps" 'Render scale: 1.5x, picture 1920x1080, window 1280x720'
    pick pick-2x 1 "$pick_2x_steps" "$applied_line"

    for entry in "${render_scale_moves[@]}"; do
        read -r name scale image <<<"$entry"
        prepare_move "$name" "$scale"
        play_move "$scale" "$image" -V
        check_video
    done

    printf '%s\n' 'Render scale applied from Settings, and the same click picked bench_hall_1 at 1x, 1.5x and 2x.' \
        'Check the graphics-tab pictures at 1280x720 and 720x400, and city-1x against city-2x.' \
        'Check battle-2x, home-again-2x and resized-2x: the whole window filled, sharp UI, no stretched picture.' \
        'Compare the move-* videos and stills by eye: less edge crawl above 1x and the same colours.'
}

if [[ ${BASH_SOURCE[0]} == "$0" ]]; then
    main "$@"
fi

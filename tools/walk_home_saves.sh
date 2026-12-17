#!/bin/sh
# Saved games walk (save, load and delete from Pause). pwq verify supplies the playtest binary. Three
# runs, at 1920x1080, 1280x720 and 720x400, each continue a scratch copy of the staged save board_day8
# (day 8, tick 1800, paused) and drive every window with real clicks:
#   - Save game puts the Month in Slot 1. The Month then runs past the dawn of day 9, and a second save
#     over Slot 1 is refused: the file must stay as it was. A click on Back then leads to Pause, where
#     the next step begins.
#   - Load game brings Slot 1 back. Its tick and state hash must be the saved ones, and F3 reads them
#     again more than 3 s later: Home is live and paused. The Month then runs on.
#   - Load game deletes Slot 1. The autosave must stay, still of the dawn of day 9.
# Before each run the old output is removed by name. All evidence stays in the run's output folder.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
staged=data/home/saves/board_day8.ron
every_size_shots='pause save-empty slot-saved ask-save load-list ask-load loaded-at-once loaded-3s ask-delete deleted'

fail() {
    printf 'home-saves: %s\n' "$*" >&2
    exit 1
}

# Fails the walk unless game log $1 has a line containing the fixed text $2.
require_text() {
    grep -Fq -- "$2" "$1" || fail "expected a line containing $2 in $1"
}

# The state hash at the end of game log $1's first line that matches the basic regular expression $2.
hash_on_line() {
    sed -n "s|^.*$2 hash \([0-9a-f]\{16\}\).*\$|\1|p" "$1" | head -n 1
}

# Every y below is measured from the middle of the window, where each dialog is centred, and every
# dialog has a border of 1 (gt_settings dialog.rs, ui_theme/dialogs.rs).
#
# The title's line of 30 has 6 px above its capitals, so the padding over it is 24 - 6 = 18.
#
# The Pause menu of live Home has no hint. From its top edge: border 1, padding 18, the title 30,
# gap 22, then five rows of 44 with gaps of 12 (268), padding 24, border 1: 364 px, so it starts 182
# above the middle. Row k, from 0, is centred 71 + 56k + 22 below the top edge, at -89 + 56k.
pause_save_dy=-33
pause_load_dy=23
#
# A slot window is 660 px wide (saved_games.rs WINDOW_WIDTH_PX). From its top edge: border 1, padding
# 18, the title 30, gap 8, the hint 21, gap 12, then rows of 38 with gaps of 12. So the first row is
# centred 109 below the top edge and the next one 50 further. Under the rows come a gap of 44, the
# buttons of 44, padding 24 and border 1. With n rows in view it is 191 + 50n high, so Slot 1 or the
# autosave on top is at 13.5 - 25n and the buttons are at 48.5 + 25n.
#   Save game: see place_the_save_window.
#   Load game, the autosave and Slot 1: n = 2, the autosave at -36.5, Slot 1 at 13.5.
load_slot_1_dy=13
load_buttons_dy=98
# A question has no rows: 78 to the end of a hint of one line, then the same 113 under it, 191 high.
# Its buttons are centred 47 above the lower edge, at 48.5. The hint of the load question takes two
# lines, so that window is 212 high and its buttons are at 59.
ask_buttons_dy=48
ask_load_buttons_dy=59
# The buttons are right-aligned: their right edge is 660 / 2 - 25 = 305 from the middle. Each is its
# text with 42 of padding and border: Cancel 92, Delete 88, Save, Load and Back 78. They stand 12 apart.
#   Right: Delete from 217 to 305 in the list and as an answer, Load as an answer from 227.
right_button_dx=261
#   Left: Back from 127 to 205, Cancel from 123 to 215 beside Save or Load and from 113 to 205
#   beside Delete.
left_button_dx=166
# Cancel is lit, so brass, from the moment a question is asked: only an arrow key or a moving pointer
# lights the action (gt_settings dialog.rs ask, plugin/dialog.rs hover_answer). It is proven on two
# columns of the padding right of its word, which ends at 194. They lie on Cancel in every question.
# They are also right of an action that stands left and is lit first: that one ends at
# 305 - 92 - 12 = 201, and its focus ring begins at 204. On Back they are padding too, and Back is
# never brass.
cancel_padding_left=202
cancel_padding_right=204
# The lit button is 44 high and 2 px lifted: from 24 above its centre to 20 below. So 12 px on either
# side of the centre lie on it, clear of its round corners.
cancel_padding_reach=12

# Sets how many of its six slots the Save window shows at $height, and where Slot 1 and its buttons
# are. It may fill 98% of the height, at 400 px 392: that is room for four slots, and the list scrolls.
place_the_save_window() {
    case $height in
    400) save_rows=4 ;;
    *) save_rows=6 ;;
    esac
    save_slot_1_dy=$((13 - 25 * save_rows))
    save_buttons_dy=$((48 + 25 * save_rows))
}

# Sets $shots, the pictures of this run, and the steps to the one that only a scrolling Save window
# has: save-last-slot, the end of the list. There save-empty shows the sign that more lie below.
choose_the_pictures() {
    shots=$every_size_shots show_the_last_slot=
    [ "$save_rows" -lt 6 ] || return 0
    shots="$shots save-last-slot"
    # Slot 1 is lit and the list wraps, so one step up lights Slot 6. Several steps down could be lost:
    # the game counts two presses within one slow frame as one.
    show_the_last_slot=' key:Up:0.1 sleep:0.5 shot:save-last-slot'
}

# The steps of a real click $1 px right of the middle of the window and $2 px below it.
press_at() {
    printf ' at:%s:%s drag:1:0:0:0.1' "$((width / 2 + $1))" "$((height / 2 + $2))"
}

# The same, and a pause in which the window answers, also at slow frames of 130 ms.
click_at() {
    press_at "$@"
    printf ' sleep:1'
}

# Sleeps a moment for keep_copies, which ends with this script even if the script was killed.
wait_a_moment() {
    kill -0 "$$" 2>/dev/null || exit 1
    sleep 0.1
}

# Copies the slot to $2 once the game log has a line containing the fixed text $1.
copy_slot_on() {
    until grep -Fqs -- "$1" "$log"; do wait_a_moment; done
    cp -- "$slot" "$2"
}

# Runs beside the walk and keeps what later steps change: the slot as it was saved and as it was
# loaded, and the autosave at the moment the slot is gone, before the save on quitting replaces it.
# The checks after the walk report a copy that is missing.
keep_copies() {
    copy_slot_on "saved $slot hash " "$slot_saved"
    copy_slot_on "loaded $slot hash " "$slot_loaded"
    while [ -e "$slot" ]; do wait_a_moment; done
    cp -- "$save" "$autosave_kept" 2>/dev/null
}

copier=
stop_copier() {
    [ -z "$copier" ] || kill "$copier" 2>/dev/null || :
    copier=
}
trap stop_copier EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Sets $steps for a window of $width x $height.
list_steps() {
    slot_hash='-slots/save-1\.txt\shash\s[0-9a-f]{16}'
    steps='waitlog:Home\s1800:\sloaded\s.*\.ron\shash\s[0-9a-f]{16}:60'
    steps="$steps resize:roadside:$width:$height sleep:2 key:Escape:0.1 sleep:1 shot:pause"
    # Save into an empty slot: no question.
    steps="$steps$(click_at 0 "$pause_save_dy") shot:save-empty$(click_at 0 "$save_slot_1_dy")"
    steps="$steps waitlog:Home\s1800:\ssaved\s.*$slot_hash:15 sleep:0.5 shot:slot-saved$show_the_last_slot"
    # Close the window, then Pause. At --speed 4 and 1x the dawn of day 9 comes after 7.5 s.
    steps="$steps key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5 key:minus:0.1"
    steps="$steps waitlog:Home\sspeed:\s1x\$:15 waitlog:Home\s1921:\ssaved\s.*\.ron\shash\s:60"
    # Save over Slot 1, and answer no. Back must lead to Pause: the next click opens the Load window
    # from there. On a Save window that stayed open it would save into another slot, and with Pause
    # closed too it would open nothing; both fail the walk.
    steps="$steps key:Escape:0.1 sleep:0.5$(click_at 0 "$pause_save_dy")$(click_at 0 "$save_slot_1_dy")"
    steps="$steps shot:ask-save$(click_at "$left_button_dx" "$ask_buttons_dy")"
    steps="$steps$(click_at "$left_button_dx" "$save_buttons_dy")"
    # Load Slot 1, and answer yes.
    steps="$steps$(click_at 0 "$pause_load_dy") shot:load-list$(click_at 0 "$load_slot_1_dy") shot:ask-load"
    # The log line comes before the loaded Month is on screen, so loaded-at-once waits for its frames.
    # The Month is paused: the picture still shows tick 1800.
    steps="$steps$(press_at "$right_button_dx" "$ask_load_buttons_dy")"
    steps="$steps waitlog:Home\s1800:\sloaded\s.*$slot_hash:15 sleep:0.5 shot:loaded-at-once"
    steps="$steps sleep:3 shot:loaded-3s"
    # F3 logs the tick and the hash, and goes back. The clock ran at 1x before the load.
    steps="$steps key:F3:0.2 waitlog:Home\sview:\sRock\sCity\sat\stick\s1800\shash\s:15 sleep:1"
    steps="$steps key:F3:0.2 waitlog:Home\sview:\slive\sHome\sat\stick\s1800\shash\s:15 sleep:1"
    steps="$steps key:minus:0.1 waitlog:Home\sspeed:\s1x\$:15 waitlog:Home\s1860\shash\s:30"
    # Delete is for the lit row, so the pointer lights Slot 1 first. The answer is yes.
    steps="$steps key:Escape:0.1 sleep:0.5$(click_at 0 "$pause_load_dy")"
    steps="$steps at:$((width / 2)):$((height / 2 + load_slot_1_dy)) sleep:0.5"
    steps="$steps$(click_at "$right_button_dx" "$load_buttons_dy") shot:ask-delete"
    steps="$steps$(click_at "$right_button_dx" "$ask_buttons_dy") sleep:1 shot:deleted"
}

check_the_refused_save() {
    [ "$(grep -Fc -- "saved $slot hash " "$log")" = 1 ] || fail "expected one save of $slot in $log"
    [ -s "$slot_saved" ] || fail "expected a saved slot, copied to $slot_saved"
    cmp -s -- "$slot_saved" "$slot_loaded" ||
        fail "expected Slot 1 unchanged by the refused save, so $slot_loaded equal to $slot_saved"
}

check_the_load() {
    saved_hash=$(hash_on_line "$log" "Home 1800: saved $slot")
    loaded_hash=$(hash_on_line "$log" "Home 1800: loaded $slot")
    [ -n "$saved_hash" ] || fail "expected a save of $slot at tick 1800 in $log"
    [ "$loaded_hash" = "$saved_hash" ] ||
        fail "expected the load of $slot at tick 1800 with hash $saved_hash, got ${loaded_hash:-none} in $log"

    sed -n "\|Home 1800: loaded $slot hash |,\$p" "$log" >"$after_load"
    # Home's first view after the load, Rock City and Home again: all of the saved Month.
    views=$(sed -n 's/^.*Home view: .* at tick \([0-9]* hash [0-9a-f]\{16\}\).*$/\1/p' "$after_load" |
        sort -u | paste -sd , -)
    [ "$views" = "1800 hash $saved_hash" ] ||
        fail "expected the loaded Month to stand at tick 1800 hash $saved_hash, got ${views:-no reading} in $after_load"
    # The loaded Month runs on as the saved one did.
    ran_hash=$(hash_on_line "$log" 'Home 1860')
    reran_hash=$(hash_on_line "$after_load" 'Home 1860')
    [ -n "$reran_hash" ] && [ "$reran_hash" = "$ran_hash" ] ||
        fail "expected tick 1860 again with hash ${ran_hash:-none}, got ${reran_hash:-none} in $after_load"
}

check_the_delete() {
    [ ! -e "$slot" ] || fail "expected the deleted slot's file to be gone: $slot"
    [ -s "$autosave_kept" ] || fail "expected the autosave beside the deleted slot, copied to $autosave_kept"
    # Tick 1921 is the dawn's save. The save on quitting is of the loaded Month, at an earlier tick.
    [ "$(grep -o -m 1 'tick: [0-9]*' "$autosave_kept")" = 'tick: 1921' ] ||
        fail "expected the autosave of tick 1921 after the delete in $autosave_kept"
}

check_where_it_saved() {
    sed -n 's/^.*Home [0-9]*: saved \(.*\) hash [0-9a-f]\{16\}.*$/\1/p' "$log" | sort -u |
        while IFS= read -r path; do
            [ "$path" = "$save" ] || [ "$path" = "$slot" ] || fail "expected no save outside $out, got $path"
        done
    # The walker's data folder is the player's folder to the game: a save there ignored --home-save.
    strays=$(find "$out/data" "$slots" "$tree/data/home" -newer "$started" \
        \( -name '*.ron' -o -name 'save-*' -o -name 'autosave*' -o -name '*.tmp' \) -print)
    [ -z "$strays" ] || fail "expected no other save file, found $strays"
}

check_pictures() {
    for shot in $shots; do
        picture="$out/$tag-$shot.png"
        [ "$(identify -format '%wx%h' "$picture" 2>/dev/null)" = "${width}x${height}" ] ||
            fail "expected a ${width}x${height} picture in $picture"
    done
}

# Each question shows Cancel lit. In the list it was asked from the same place is dark, and so is Back,
# which stands at the same columns in the list's own row of buttons.
check_questions() {
    python3 -B - "$tree/tools" "$out/$tag" "$cancel_padding_left" "$cancel_padding_right" "$cancel_padding_reach" \
        "$save_buttons_dy" "$load_buttons_dy" "$ask_buttons_dy" "$ask_load_buttons_dy" <<'PY'
import sys

from PIL import Image

tools, pictures = sys.argv[1:3]
left, right, reach, save_dy, load_dy, ask_dy, ask_load_dy = map(int, sys.argv[3:])
sys.path.insert(0, tools)
from check_rock_preview import brass_pixels

area = (right - left) * 2 * reach
lit = area * 3 // 4


def path_of(shot):
    return f"{pictures}-{shot}.png"


def brass_at(shot, dy):
    with Image.open(path_of(shot)) as picture:
        image = picture.convert("RGB")
    x, y = image.width // 2, image.height // 2 + dy
    return brass_pixels(image, (x + left, y - reach, x + right, y + reach))


def fail(shot, expected, brass):
    sys.exit(f"home-saves: expected {expected} in {path_of(shot)}, got {brass} of {area} pixels brass")


def expect_lit(shot, dy, expected):
    brass = brass_at(shot, dy)
    if brass < lit:
        fail(shot, expected, brass)


def expect_dark(shot, dy, expected):
    brass = brass_at(shot, dy)
    if brass >= lit:
        fail(shot, expected, brass)


for before, back_dy, question, cancel_dy in (
    ("slot-saved", save_dy, "ask-save", ask_dy),
    ("load-list", load_dy, "ask-load", ask_load_dy),
    ("load-list", load_dy, "ask-delete", ask_dy),
):
    expect_dark(before, back_dy, "Back not lit")
    expect_dark(before, cancel_dy, "no question yet")
    expect_lit(question, cancel_dy, "Cancel lit")
PY
}

# Plays and checks one run with tag $1 in a window of $2x$3.
play() {
    tag=$1 width=$2 height=$3
    out="$tree/target/playtest/walk-$tag"
    log="$out/game.log"
    settings="$out/data/aetherfall/settings.txt"
    save="$out/$tag.ron" # this copy is played; the committed save is never written
    slots="$out/$tag-slots"
    slot="$slots/save-1.txt"
    slot_saved="$out/slot-1-saved.txt"
    slot_loaded="$out/slot-1-loaded.txt"
    autosave_kept="$out/autosave-after-delete.ron"
    after_load="$out/after-load.log"
    started="$out/started"
    # A save the game could not load would be renamed to <tag>.bad*.ron, so old ones go too.
    rm -f -- "$settings" "$log" "$out/frames.csv" "$save" "$out/$tag".bad*.ron "$slots"/save-* \
        "$slot_saved" "$slot_loaded" "$autosave_kept" "$after_load" "$started" "$out/$tag"-*.png
    mkdir -p -- "$(dirname -- "$settings")" "$slots"
    cp -- "$staged" "$save"
    printf '%s\n' 'display.mode = windowed' "display.size = ${width}x${height}" >"$settings"
    : >"$started"

    place_the_save_window
    choose_the_pictures
    list_steps
    keep_copies &
    copier=$!
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "${width}x${height}" \
        -r 'Home shown after' -f -i "$steps" -- \
        --home --continue --home-save "$save" --speed 4 --no-sound ||
        fail "expected the walk to reach its end; the walker's last line names the step, the game log is $log"
    stop_copier

    if grep -Eq ' ERROR |panicked' "$log"; then
        fail "expected no error and no panic in $log"
    fi
    require_text "$log" "Home 1800: loaded $save hash "
    require_text "$log" "mode=windowed size=${width}x${height} window=${width}x${height}"
    check_the_load
    check_the_refused_save
    check_the_delete
    check_where_it_saved
    check_pictures
    check_questions
    printf '%s: Slot 1 saved and loaded tick 1800 at hash %s, a refused save left it alone, and it was deleted\n' \
        "$tag" "$saved_hash"
}

[ -s "$staged" ] || fail "missing or empty staged save: $staged"
play home-saves-large 1920 1080
play home-saves 1280 720
play home-saves-small 720 400

#!/bin/sh
# Saved games walk (save, load and delete from Pause). pwq verify supplies the playtest binary. Three
# runs, at 1920x1080, 1280x720 and 720x400, each continue a scratch copy of the staged save board_day8
# (day 8, tick 1800, paused) and drive every window with real clicks:
#   - Save game puts the Month in Slot 1. The Month then runs past the dawn of day 9, and a second save
#     over Slot 1 is refused: the file must stay as it was.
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
shots='pause save-empty slot-saved ask-save load-list ask-load loaded-at-once loaded-3s ask-delete deleted'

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
# The Pause menu of live Home has no hint. From its top edge: border 1, padding 24, the title 30,
# gap 22, then five rows of 44 with gaps of 12 (268), padding 24, border 1: 370 px, so it starts 185
# above the middle. Row k, from 0, is centred 77 + 56k + 22 below the top edge, at -86 + 56k.
pause_save_dy=-30
pause_load_dy=26
#
# A slot window is 660 px wide (saved_games.rs window_style). From its top edge: border 1, padding 12,
# the title 28.8 and the hint 16.8 (24 and 14 px at Bevy's line height of 1.2), gap 8, then rows of 30
# with gaps of 4. So the first row is centred 81.6 below the top edge and the next one 34 further.
# Under the rows come a gap of 8, the buttons of 44 (when a slot is used, or a question is asked), then
# padding 12 and border 1.
#   Save game, six empty slots: 287.6 high, Slot 1 at 81.6 - 143.8.
empty_slot_1_dy=-62
#   Save game, Slot 1 used: 331.6 high, Slot 1 at 81.6 - 165.8, the buttons'
#   centre 35 above the lower edge.
used_slot_1_dy=-84
save_buttons_dy=131
#   Load game, the autosave and Slot 1: 195.6 high, the autosave at -16 and
#   Slot 1 at 81.6 + 34 - 97.8, the buttons' centre 35 above the lower edge.
#   The load question's hint takes two lines, so its window is 212.4 high and
#   its buttons are centred at 71. The same click is 8 px above that, on them.
load_slot_1_dy=18
load_buttons_dy=63
# The buttons are right-aligned: their right edge is 660 / 2 - 25 = 305 from the middle. Each is its
# text, 35 to 50 px, with 42 of padding and border. So the rightmost one (Cancel in a question, Delete
# in the list) is centred about 260 from the middle, and the one before it (the yes of a question),
# a gap of 12 further left, about 170.
right_button_dx=260
left_button_dx=170
# The yes of a question is lit, so brass, from the moment it is asked: only an arrow key or a moving
# pointer lights Cancel (gt_settings dialog.rs ask, plugin/dialog.rs hover_answer). It is proven on
# the 20 px of padding right of its word. Cancel is 50 + 42 = 92 wide, so the yes ends at
# 305 - 92 - 12 = 201, and inside its border of 1 the padding is 180 to 200. Without a question
# nothing stands there: the list's one button, Delete, begins at 305 - 88 = 217.
yes_padding_left=183
yes_padding_right=197
# The lit button is 44 high and 2 px lifted: from 24 above its centre to 20 below. So 12 px on either
# side of the click lie on it, also in the load question, where it goes from 47 to 91.
yes_padding_reach=12

# The steps of a real click $1 px right of the middle of the window and $2 px below it.
press_at() {
    printf ' at:%s:%s drag:1:0:0:0.1' "$((width / 2 + $1))" "$((height / 2 + $2))"
}

# The same, and a pause in which the window answers.
click_at() {
    press_at "$@"
    printf ' sleep:0.5'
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
    steps="$steps$(click_at 0 "$pause_save_dy") shot:save-empty$(click_at 0 "$empty_slot_1_dy")"
    steps="$steps waitlog:Home\s1800:\ssaved\s.*$slot_hash:15 sleep:0.5 shot:slot-saved"
    # Close the window, then Pause. At --speed 4 and 1x the dawn of day 9 comes after 7.5 s.
    steps="$steps key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5 key:minus:0.1"
    steps="$steps waitlog:Home\sspeed:\s1x\$:15 waitlog:Home\s1921:\ssaved\s.*\.ron\shash\s:60"
    # Save over Slot 1, and answer no.
    steps="$steps key:Escape:0.1 sleep:0.5$(click_at 0 "$pause_save_dy")$(click_at 0 "$used_slot_1_dy")"
    steps="$steps shot:ask-save$(click_at "$right_button_dx" "$save_buttons_dy") key:Escape:0.1 sleep:0.5"
    # Load Slot 1, and answer yes.
    steps="$steps$(click_at 0 "$pause_load_dy") shot:load-list$(click_at 0 "$load_slot_1_dy") shot:ask-load"
    # No pause after this click: loaded-at-once must show the first moment of the loaded Month.
    steps="$steps$(press_at "$left_button_dx" "$load_buttons_dy")"
    steps="$steps waitlog:Home\s1800:\sloaded\s.*$slot_hash:15 shot:loaded-at-once sleep:3 shot:loaded-3s"
    # F3 logs the tick and the hash, and goes back. The clock ran at 1x before the load.
    steps="$steps key:F3:0.2 waitlog:Home\sview:\sRock\sCity\sat\stick\s1800\shash\s:15 sleep:1"
    steps="$steps key:F3:0.2 waitlog:Home\sview:\slive\sHome\sat\stick\s1800\shash\s:15 sleep:1"
    steps="$steps key:minus:0.1 waitlog:Home\sspeed:\s1x\$:15 waitlog:Home\s1860\shash\s:30"
    # Delete is for the lit row, so the pointer lights Slot 1 first. The answer is yes.
    steps="$steps key:Escape:0.1 sleep:0.5$(click_at 0 "$pause_load_dy")"
    steps="$steps at:$((width / 2)):$((height / 2 + load_slot_1_dy)) sleep:0.5"
    steps="$steps$(click_at "$right_button_dx" "$load_buttons_dy") shot:ask-delete"
    steps="$steps$(click_at "$left_button_dx" "$load_buttons_dy") sleep:1 shot:deleted"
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

# Each question shows its lit yes button, at a place that is dark in the list it was asked from.
check_questions() {
    python3 -B - "$tree/tools" "$out/$tag" "$yes_padding_left" "$yes_padding_right" "$yes_padding_reach" \
        "$save_buttons_dy" "$load_buttons_dy" <<'PY'
import sys

from PIL import Image

tools, pictures = sys.argv[1:3]
left, right, reach, save_dy, load_dy = map(int, sys.argv[3:])
sys.path.insert(0, tools)
from check_rock_preview import brass_pixels

area = (right - left) * 2 * reach
lit = area * 3 // 4


def brass_at(shot, dy):
    path = f"{pictures}-{shot}.png"
    with Image.open(path) as picture:
        image = picture.convert("RGB")
    x, y = image.width // 2, image.height // 2 + dy
    return path, brass_pixels(image, (x + left, y - reach, x + right, y + reach))


for before, question, dy in (
    ("slot-saved", "ask-save", save_dy), ("load-list", "ask-load", load_dy), ("load-list", "ask-delete", load_dy),
):
    path, brass = brass_at(before, dy)
    if brass >= lit:
        sys.exit(f"home-saves: expected no question yet in {path}, got {brass} of {area} pixels brass")
    path, brass = brass_at(question, dy)
    if brass < lit:
        sys.exit(f"home-saves: expected a lit yes button in {path}, got {brass} of {area} pixels brass")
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

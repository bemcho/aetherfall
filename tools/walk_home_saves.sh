#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# Saved games walk (save, load and delete from Pause). pwq verify supplies the playtest binary. Three
# runs, at 1920x1080, 1280x720 and 720x400, each continue a scratch copy of the staged save board_day8
# (day 8, tick 1800, paused) and drive every window with real clicks:
#   - Save game puts the Month in Slots 1, 2 and 3. The Month then runs past the dawn of day 9, and a
#     second save over Slot 1 is refused: the file must stay as it was. A click on Back then leads to
#     Pause, where the next step begins.
#   - Load game brings Slot 1 back. Its tick and state hash must be the saved ones, and F3 reads them
#     again more than 3 s later: Home is live and paused. The Month then runs on.
#   - Load game, the pointer on Slot 3's row lights it and shows its Delete; a click 1 px left of that
#     Delete asks to load Slot 3, not to delete it, and is refused. The pointer then goes like a hand
#     from Slot 3 over Slot 2 to the Delete on Slot 1's row, and deletes Slot 1. Slots 2 and 3 must
#     stay byte for byte, and the autosave of the dawn of day 9 too.
# Before each run the old output is removed by name. All evidence stays in the run's output folder.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
staged=data/home/saves/board_day8.ron
every_size_shots='pause save-empty slot-saved ask-save load-list ask-load loaded-at-once loaded-3s
beside-lit beside-delete lit-row-delete ask-delete deleted'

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

# Every place below is measured from the middle of the window, where each dialog is centred, and
# every dialog has a border of 1 (gt_settings dialog.rs, ui_theme/dialogs.rs). Bevy lays out in whole
# pixels, so a middle at .5 is taken 0.5 px higher or further left.
#
# The title's line of 30 has 6 px above its capitals, so the padding over it is 24 - 6 = 18.
#
# The Pause menu of live Home has no hint. From its top edge: border 1, padding 18, the title 30,
# gap 22, then five rows of 44 with gaps of 12 (268), padding 24, border 1: 364 px, so it starts 182
# above the middle. Row k, from 0, is centred 71 + 56k + 22 below the top edge, at -89 + 56k.
pause_save_dy=-33
pause_load_dy=23
#
# A slot window, from its top edge: border 1, padding 18, the title 30, gap 8, the hint of one line
# 21, gap 12, then rows of 38 with gaps of 12. So the first row is centred 109 below the top edge and
# the next one 50 further. Under the rows come a gap of 44, Back 44 high, padding 24 and border 1.
# With n rows in view it is 191 + 50n high: row k, from 0, is at 13.5 - 25n + 50k and Back at
# 48.5 + 25n (saved_games.rs ListFit, ROW_HEIGHT_PX).
#   Save game: six slots, see place_the_windows.
#   Load game, from the first load on: the autosave, Slots 1, 2 and 3, so n = 4.
load_rows=4
# A question has no rows: 78 to the end of a hint of one line, then the same 113 under it, 191 high.
# Its answers are centred 47 above the lower edge, at 48.5. The hint of the load question takes two
# lines, so that window is 212 high and its answers are at 59.
ask_buttons_dy=48
ask_load_buttons_dy=59
#
# Sideways every place is counted back from the right edge of the window's content, R: the window is
# 720 wide (WINDOW_WIDTH_PX) and at most 96% of the screen (ui_theme/dialogs.rs PANEL_MAX_WIDTH), less
# its border and padding, 25. At 1920 and 1280: R = 360 - 25 = 335. At 720: the window is 691.2 wide,
# its content ends at 360 + 345.6 - 25 = 680.6, which Bevy rounds to 681, so R = 321.
#
# A button is its word, rounded up to whole pixels, with 42 of padding and border: Back, Save and
# Load 78, Delete 89, Cancel 92. They stand 12 apart, the last at R.
#   Back, Save or Load as the answer: from R - 78, the middle at R - 39.
#   Delete as the answer: from R - 89, the middle at R - 44.5.
#   Cancel beside Save or Load: from R - 182 to R - 90, the middle at R - 136. Beside Delete: from
#   R - 193 to R - 101.
# The Delete on a row is its word at 14 px, 43, with 18 of padding and border: 61 wide, 28 high
# (ROW_DELETE_HEIGHT_PX). It ends where the row's border and padding of 21 begin, so it runs from
# R - 82 to R - 21, its middle at R - 51.5 and at the row's height (2 px higher while the lit row
# lifts). R - 83 is 1 px left of it, on the row.
#
# A hand moves the pointer in steps of at most 20 px, with this pause after each.
hand_pause=0.15
#
# Cancel is lit, so brass, from the moment a question is asked: only an arrow key or a moving pointer
# lights the action (gt_settings dialog.rs ask, plugin/dialog.rs hover_answer). It is proven on two
# columns of its padding, from R - 104 to R - 102: right of its word, which ends at R - 111 beside Save
# or Load and at R - 122 beside Delete, and left of its border at R - 91 or R - 102. They are also
# right of an action that would stand left and be lit first: that one ends at R - 92 - 12 = R - 104,
# and its focus ring begins at R - 101.
cancel_patch='-104 -102'
# The load question's Cancel ends at R - 90, the delete question's at R - 101 (its focus ring at
# R - 98 to R - 96) and its Delete begins at R - 89. So these columns are brass in the load question
# alone.
load_cancel_patch='-95 -91'
# Back's padding, left of its word, which begins at R - 57.
back_patch='-76 -74'
# A lit button is 44 high and 2 px lifted: from 24 above its middle to 20 below. So 12 px on either
# side of the middle lie on it, clear of its round corners.
button_reach=12
# A row's padding left of its name, from its left edge at -R: R - 8 to R - 4 left of the middle. A
# row is 38 high, so 8 px on either side of its middle lie on it, lifted or not.
row_patch='4 8'
row_reach=8
# The Delete's own face, in its padding left of its word: its border is R - 82, its word begins at
# R - 73. A stock Delete is never brass, lit or not (gt_settings draw.rs: only rows and answers take
# the selected look; the pointer only lifts it), while a hidden Delete leaves the lit row's brass
# there. It is 28 high, so row_reach (8) lies on it, also lifted 2 px more under the pointer.
row_delete_patch='-80 -76'

# Sets the places that depend on the size of the window, $width x $height.
place_the_windows() {
    # In tenths of a pixel: the window's width, and its content's right edge from the screen's left
    # edge, rounded to whole pixels as Bevy does.
    panel=$((width * 96 / 10))
    [ "$panel" -le 7200 ] || panel=7200
    right=$(((width * 5 + panel / 2 - 250 + 5) / 10 - width / 2))
    back_dx=$((right - 39))
    answer_dx=$((right - 39))
    delete_answer_dx=$((right - 45))
    refuse_dx=$((right - 136))
    row_delete_dx=$((right - 52))
    beside_row_delete_dx=$((right - 83))
    # The Save window may fill 98% of the height, at 400 px 392: that is room for four of its six
    # slots, and the list scrolls.
    case $height in
    400) save_rows=4 ;;
    *) save_rows=6 ;;
    esac
    save_back_dy=$((48 + 25 * save_rows))
    load_back_dy=$((48 + 25 * load_rows))
}

# The middle of Slot $1's row in the Save window, from the top of the list.
save_slot_dy() {
    printf %s "$((13 - 25 * save_rows + 50 * ($1 - 1)))"
}

# The middle of Slot $1's row in the Load window, under the autosave.
load_slot_dy() {
    printf %s "$((13 - 25 * load_rows + 50 * $1))"
}

# Sets $shots, the pictures of this run, and the steps to the one that only a scrolling Save window
# has: save-last-slot, the end of the list. There save-empty shows the sign that more lie below.
choose_the_pictures() {
    shots=$every_size_shots show_the_last_slot=
    [ "$save_rows" -lt 6 ] || return 0
    shots="$shots save-last-slot"
    # Slot 3 is lit, and three steps down light Slot 6. One at a time: the game counts two presses
    # within one slow frame as one.
    show_the_last_slot=' key:Down:0.1 sleep:0.5 key:Down:0.1 sleep:0.5 key:Down:0.1 sleep:0.5'
    show_the_last_slot="$show_the_last_slot shot:save-last-slot"
}

# The step that puts the pointer $1 px right of the middle of the window and $2 px below it.
point_at() {
    printf ' at:%s:%s' "$((width / 2 + $1))" "$((height / 2 + $2))"
}

# The steps of a real click there.
press_at() {
    point_at "$@"
    printf ' drag:1:0:0:0.1'
}

# The same, and a pause in which the window answers, also at slow frames of 130 ms.
click_at() {
    press_at "$@"
    printf ' sleep:1'
}

# The steps of a hand that moves the pointer straight from ($1, $2) to ($3, $4). Each step goes at
# most 18 px along both axes together, and rounding adds at most 1 px to each: never more than 20 px.
move_like_a_hand() {
    dx=$(($3 - $1)) dy=$(($4 - $2))
    count=$(((${dx#-} + ${dy#-} + 17) / 18))
    step=1
    while [ "$step" -le "$count" ]; do
        point_at "$(($1 + dx * step / count))" "$(($2 + dy * step / count))"
        printf ' sleep:%s' "$hand_pause"
        step=$((step + 1))
    done
}

# The pattern of the game log's line for the save ($2 = saved) or the load ($2 = loaded) of Slot $1
# at tick 1800.
slot_line() {
    printf 'Home\\s1800:\\s%s\\s.*-slots/save-%s\\.txt\\shash\\s[0-9a-f]{16}' "$2" "$1"
}

# Sleeps a moment for keep_copies, which ends with this script even if the script was killed.
wait_a_moment() {
    kill -0 "$$" 2>/dev/null || exit 1
    sleep 0.1
}

# Copies file $2 to $3 once the game log has a line containing the fixed text $1.
copy_on() {
    until grep -Fqs -- "$1" "$log"; do wait_a_moment; done
    cp -- "$2" "$3"
}

# Runs beside the walk and keeps what later steps change: each slot as it was saved, Slot 1 as it was
# loaded, and the autosave at the moment Slot 1 is gone, before the save on quitting replaces it. The
# checks after the walk report a copy that is missing.
keep_copies() {
    for n in 1 2 3; do
        copy_on "saved $slots/save-$n.txt hash " "$slots/save-$n.txt" "$out/slot-$n-saved.txt"
    done
    copy_on "loaded $slot hash " "$slot" "$slot_loaded"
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
    steps='waitlog:Home\s1800:\sloaded\s.*\.ron\shash\s[0-9a-f]{16}:60'
    steps="$steps resize:roadside:$width:$height sleep:2 key:Escape:0.1 sleep:1 shot:pause"
    # Save into three empty slots: no question.
    steps="$steps$(click_at 0 "$pause_save_dy") shot:save-empty"
    for n in 1 2 3; do
        steps="$steps$(click_at 0 "$(save_slot_dy "$n")") waitlog:$(slot_line "$n" saved):15"
    done
    steps="$steps sleep:0.5 shot:slot-saved$show_the_last_slot"
    # Close the window, then Pause. At --speed 4 and 1x the dawn of day 9 comes after 7.5 s.
    steps="$steps key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5 key:minus:0.1"
    steps="$steps waitlog:Home\sspeed:\s1x\$:15 waitlog:Home\s1921:\ssaved\s.*\.ron\shash\s:60"
    # Save over Slot 1, and answer no. Back must lead to Pause: the next click opens the Load window
    # from there. On a Save window that stayed open it would save into another slot, and with Pause
    # closed too it would open nothing; both fail the walk.
    steps="$steps key:Escape:0.1 sleep:0.5$(click_at 0 "$pause_save_dy")$(click_at 0 "$(save_slot_dy 1)")"
    steps="$steps shot:ask-save$(click_at "$refuse_dx" "$ask_buttons_dy")"
    steps="$steps$(click_at "$back_dx" "$save_back_dy")"
    # Load Slot 1, and answer yes.
    steps="$steps$(click_at 0 "$pause_load_dy") shot:load-list$(click_at 0 "$(load_slot_dy 1)") shot:ask-load"
    # The log line comes before the loaded Month is on screen, so loaded-at-once waits for its frames.
    # The Month is paused: the picture still shows tick 1800.
    steps="$steps$(press_at "$answer_dx" "$ask_load_buttons_dy")"
    steps="$steps waitlog:$(slot_line 1 loaded):15 sleep:0.5 shot:loaded-at-once"
    steps="$steps sleep:3 shot:loaded-3s"
    # F3 logs the tick and the hash, and goes back. The clock ran at 1x before the load.
    steps="$steps key:F3:0.2 waitlog:Home\sview:\sRock\sCity\sat\stick\s1800\shash\s:15 sleep:1"
    steps="$steps key:F3:0.2 waitlog:Home\sview:\slive\sHome\sat\stick\s1800\shash\s:15 sleep:1"
    steps="$steps key:minus:0.1 waitlog:Home\sspeed:\s1x\$:15 waitlog:Home\s1860\shash\s:30"
    # The pointer 1 px left of Slot 3's Delete lights the row and shows the Delete, at slow frames too.
    # The click there picks the row: the load question, refused with Escape.
    steps="$steps key:Escape:0.1 sleep:0.5$(click_at 0 "$pause_load_dy")"
    steps="$steps$(point_at "$beside_row_delete_dx" "$(load_slot_dy 3)") sleep:0.5 shot:beside-lit"
    steps="$steps$(click_at "$beside_row_delete_dx" "$(load_slot_dy 3)") shot:beside-delete"
    steps="$steps key:Escape:0.1 sleep:0.5"
    # The hand goes from there over Slot 2 to the Delete on Slot 1's row, which it lights on the way.
    steps="$steps$(move_like_a_hand "$beside_row_delete_dx" "$(load_slot_dy 3)" \
        "$row_delete_dx" "$(load_slot_dy 1)") sleep:0.5 shot:lit-row-delete"
    steps="$steps$(click_at "$row_delete_dx" "$(load_slot_dy 1)") shot:ask-delete"
    steps="$steps$(click_at "$delete_answer_dx" "$ask_buttons_dy") sleep:1 shot:deleted"
}

check_the_saves() {
    for n in 1 2 3; do
        [ "$(grep -Fc -- "saved $slots/save-$n.txt hash " "$log")" = 1 ] ||
            fail "expected one save of $slots/save-$n.txt in $log"
    done
}

check_the_refused_save() {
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

# The click beside Slot 3's Delete asked to load it, and the answer was no. That it did not delete
# Slot 3 is checked with the delete.
check_the_click_beside_the_delete() {
    if grep -Fq -- "loaded $slot_3 hash " "$log"; then
        fail "expected the click beside the Delete of Slot 3 to load nothing, but $log has a load of $slot_3"
    fi
}

# Exactly the first slot is gone.
check_the_delete() {
    [ ! -e "$slot" ] || fail "expected the deleted slot's file to be gone: $slot"
    for n in 2 3; do
        cmp -s -- "$out/slot-$n-saved.txt" "$slots/save-$n.txt" ||
            fail "expected Slot $n kept byte for byte beside the deleted Slot 1: $slots/save-$n.txt as $out/slot-$n-saved.txt"
    done
    [ -s "$autosave_kept" ] || fail "expected the autosave beside the deleted slot, copied to $autosave_kept"
    # Tick 1921 is the dawn's save. The save on quitting is of the loaded Month, at an earlier tick.
    [ "$(grep -o -m 1 'tick: [0-9]*' "$autosave_kept")" = 'tick: 1921' ] ||
        fail "expected the autosave of tick 1921 after the delete in $autosave_kept"
}

check_where_it_saved() {
    sed -n 's/^.*Home [0-9]*: saved \(.*\) hash [0-9a-f]\{16\}.*$/\1/p' "$log" | sort -u |
        while IFS= read -r path; do
            case $path in
            "$save" | "$slot" | "$slot_2" | "$slot_3") ;;
            *) fail "expected no save outside $out, got $path" ;;
            esac
        done
    # The walker's data folder is the player's folder to the game: a save there ignored --home-save.
    # Slots 2 and 3 are the walk's own and stay.
    strays=$(find "$out/data" "$slots" "$tree/data/home" -newer "$started" \
        \( -name '*.ron' -o -name 'save-*' -o -name 'autosave*' -o -name '*.tmp' \) \
        ! -path "$slot_2" ! -path "$slot_3" -print)
    [ -z "$strays" ] || fail "expected no other save file, found $strays"
}

check_pictures() {
    for shot in $shots; do
        picture="$out/$tag-$shot.png"
        [ "$(identify -format '%wx%h' "$picture" 2>/dev/null)" = "${width}x${height}" ] ||
            fail "expected a ${width}x${height} picture in $picture"
    done
}

# Reads the lit buttons and rows from the pictures by their brass. Each question shows Cancel lit;
# in the list it was asked from the same place is dark, and so is Back. Before the click beside a
# Delete its row is lit with the Delete drawn; the click shows the load question, with no list under
# it. Before the click on a row's Delete, its row alone is lit, with the Delete drawn.
check_the_light() {
    python3 -B - "$tree/tools" "$out/$tag" "right=$right" "button_reach=$button_reach" \
        "row_reach=$row_reach" "cancel=$cancel_patch" "load_cancel=$load_cancel_patch" \
        "back=$back_patch" "row=$row_patch" "row_delete=$row_delete_patch" "save_back_dy=$save_back_dy" \
        "load_back_dy=$load_back_dy" "ask_dy=$ask_buttons_dy" "ask_load_dy=$ask_load_buttons_dy" \
        "rows_dy=$(load_slot_dy 0) $(load_slot_dy 1) $(load_slot_dy 2) $(load_slot_dy 3)" <<'PY'
import sys

from PIL import Image

tools, pictures = sys.argv[1:3]
places = {name: [int(number) for number in value.split()]
          for name, value in (arg.split("=", 1) for arg in sys.argv[3:])}
sys.path.insert(0, tools)
from check_rock_preview import brass_pixels

[right], [button_reach], [row_reach] = places["right"], places["button_reach"], places["row_reach"]
rows_dy = places["rows_dy"]


def from_the_right(name, dy, reach=button_reach):
    """Columns counted back from the right edge of the content, at a button's height."""
    left, end = places[name]
    return right + left, right + end, dy, reach


def from_the_left(name, dy):
    """Columns counted on from the left edge of the content, at a row's height."""
    left, end = places[name]
    return left - right, end - right, dy, row_reach


def path_of(shot):
    return f"{pictures}-{shot}.png"


def brass_in(shot, patch):
    left, end, dy, reach = patch
    with Image.open(path_of(shot)) as picture:
        image = picture.convert("RGB")
    x, y = image.width // 2, image.height // 2 + dy
    area = (end - left) * 2 * reach
    return brass_pixels(image, (x + left, y - reach, x + end, y + reach)), area


def expect(shot, patch, lit, expected):
    brass, area = brass_in(shot, patch)
    if (brass >= area * 3 // 4) != lit:
        sys.exit(f"home-saves: expected {expected} in {path_of(shot)}, got {brass} of {area} pixels brass")


for before, back_dy, question, answers_dy in (
    ("slot-saved", places["save_back_dy"][0], "ask-save", places["ask_dy"][0]),
    ("load-list", places["load_back_dy"][0], "ask-load", places["ask_load_dy"][0]),
    ("lit-row-delete", places["load_back_dy"][0], "ask-delete", places["ask_dy"][0]),
):
    expect(before, from_the_right("back", back_dy), False, "Back not lit")
    expect(before, from_the_right("cancel", answers_dy), False, "no question yet")
    expect(question, from_the_right("cancel", answers_dy), True, "Cancel lit")

autosave, slot_1, slot_2, slot_3 = rows_dy
# A lit row lifts 2 px, and its Delete with it.
expect("beside-lit", from_the_left("row", slot_3 - 2), True, "Slot 3 lit")
expect("beside-lit", from_the_right("row_delete", slot_3 - 2, row_reach), False, "Slot 3's Delete drawn")

expect("beside-delete", from_the_right("load_cancel", places["ask_load_dy"][0]), True,
       "the load question, not the delete question,")
# A list with Slot 3 lit and no question would be brass under that Cancel too.
expect("beside-delete", from_the_left("row", slot_3), False, "no list under the load question")

expect("lit-row-delete", from_the_left("row", slot_1 - 2), True, "Slot 1 lit")
expect("lit-row-delete", from_the_right("row_delete", slot_1 - 2, row_reach), False,
       "Slot 1's Delete drawn")
for name, dy in (("the autosave", autosave), ("Slot 2", slot_2), ("Slot 3", slot_3)):
    expect("lit-row-delete", from_the_left("row", dy), False, f"{name} not lit")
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
    slot_2="$slots/save-2.txt"
    slot_3="$slots/save-3.txt"
    slot_saved="$out/slot-1-saved.txt"
    slot_loaded="$out/slot-1-loaded.txt"
    autosave_kept="$out/autosave-after-delete.ron"
    after_load="$out/after-load.log"
    started="$out/started"
    # A save the game could not load would be renamed to <tag>.bad*.ron, so old ones go too.
    rm -f -- "$settings" "$log" "$out/frames.csv" "$save" "$out/$tag".bad*.ron "$slots"/save-* \
        "$out"/slot-*-saved.txt "$slot_loaded" "$autosave_kept" "$after_load" "$started" "$out/$tag"-*.png
    mkdir -p -- "$(dirname -- "$settings")" "$slots"
    cp -- "$staged" "$save"
    # SMAA, stored by the walk itself, so the default does not matter: under TAA no two captures of
    # one view are alike. Gardens Off: brass is counted over live Home, where Ultra, the default,
    # plants leaves.
    walk_settings 'display.mode = windowed' "display.size = ${width}x${height}" 'game.gfx_aa = smaa' \
        'game.gardens = off' >"$settings"
    : >"$started"

    place_the_windows
    choose_the_pictures
    list_steps
    keep_copies &
    copier=$!
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "${width}x${height}" \
        -r 'Home shown after' -i "$steps" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
        --home --continue --home-save "$save" --speed 4 ||
        fail "expected the walk to reach its end; the walker's last line names the step, the game log is $log"
    stop_copier

    if grep -Eq ' ERROR |panicked' "$log"; then
        fail "expected no error and no panic in $log"
    fi
    require_text "$log" "Home 1800: loaded $save hash "
    require_text "$log" "mode=windowed size=${width}x${height} window=${width}x${height}"
    check_the_load
    check_the_saves
    check_the_refused_save
    check_the_click_beside_the_delete
    check_the_delete
    check_where_it_saved
    check_pictures
    check_the_light
    printf '%s: Slots 1 to 3 saved, Slot 1 loaded tick 1800 at hash %s, a refused save and a click beside a Delete changed nothing, and the hand deleted Slot 1 alone\n' \
        "$tag" "$saved_hash"
}

[ -s "$staged" ] || fail "missing or empty staged save: $staged"
play home-saves-large 1920 1080
play home-saves 1280 720
play home-saves-small 720 400

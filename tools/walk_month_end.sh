#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# The end of the Month walk (A4). pwq verify supplies the playtest binary. A player with a Month saved
# at the Call plays it to its close by real clicks and keys at 1280x720, with no script in the game:
#   - continues a scratch copy of the staged save call_planet (day 15, paused, the Call open), passes
#     Nadia's box and the Sealing banner, and the battle opens from Home;
#   - surrenders from the Pause menu, the shortest end the game offers, and goes home by one click on
#     the result card;
#   - passes the Say of day 16, leaves the Benches idle, presses 2x, pause and 3x, and runs to the
#     close, answering the card of each event by its button. Idle Benches open no panel on the way;
#   - runs at --speed 8, eight times a player's pace, so the last 30 days take 75 s;
#   - closes the Month and presses the button of the closing page, which opens day 1 of a new Month
#     at once, presses Begin and lets that Month run; the closed Month lies kept in the slots' folder.
# A second start on the same save must find that new Month running: the game never opens a closed
# Month again (home architecture H15).
# An ERROR line, a panic, or a game that stops before a run's last picture ends the walk at once.
# The walk reads pictures only for brass and for change: their words are for the reviewer's eye.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
staged=data/home/saves/call_planet.ron
game_binary=$(realpath -m -- target/playtest/aetherfall)
month_out="$tree/target/playtest/walk-month-end"
reload_out="$tree/target/playtest/walk-month-end-reload"
# A scratch save: the player's own save is never written.
save="$month_out/month-end.ron"
# The slots' folder of that save, where a finished Month is kept.
slots="$month_out/month-end-slots"
# A line of the game log that ends the walk.
trouble=' ERROR |panicked'
# How many half seconds the walker has to end by itself once the game is gone.
gone_polls=10

# Places in a window of 1280x720, x:y, from the layout code and the pictures of earlier walks.
nadia_continue=640:406
pause_surrender=640:451
confirm_surrender=850:408
back_to_the_table=800:450
say_continue=478:618
# PLACE TO CHECK: walk_home_say.sh's shot bench-panel shows the same panel of day 16. Storm Salt's
# row now stands under this one.
bench_1_idle=640:219
# Bench 2's first option once its list is scrolled to the end.
bench_2_idle=640:214
assign_benches=640:619
pause=759:28
two_times=827:28
three_times=873:28
close_the_month=640:517
# The lit button at the foot of the closing page.
start_a_new_month=640:549
# The start card of a Month after a finished one names the findings kept and the uses that stand.
begin=640:406

fail() {
    printf 'month-end: %s\n' "$*" >&2
    exit 1
}

# The walker's steps of the run being planned, and the event answers its log must show.
steps=
answers=()

add_steps() { steps="$steps${steps:+ }$*"; }

# Waits at most $2 seconds for a log line matching $1, a pattern with no space.
await_line() { add_steps "waitlog:$1:$2"; }

press() { add_steps "at:$1 drag:1:0:0:0.1"; }

press_key() { add_steps "key:$1:0.1"; }

# A still named $2, after $1 seconds for the window to draw.
take_picture() { add_steps "sleep:$1 shot:$2"; }

# Presses the time button at $1 and waits until Home says it runs at $2.
choose_speed() {
    press "$1"
    await_line "Home\\sspeed:\\s$2\$" 15
}

# Waits for the Bench panel, which pauses Home as it opens. A free Bench opens on its first job that
# costs nothing, so the walk clicks Idle for each: the panel then opens only on the days this walk
# expects it.
await_the_bench_panel() {
    await_line 'Home\sspeed:\spaused' 15
    add_steps sleep:1
    press "$bench_1_idle"
    add_steps sleep:0.5
}

leave_the_benches_idle() {
    press "$assign_benches"
    add_steps sleep:1
}

# Waits for the card of event $1 and answers it by the button of choice $2, at $3.
answer_card() {
    await_line "EventOpened\\s.*$1" 60
    take_picture 1 "card-$1"
    press "$3"
    await_line "EventAnswered\\s.*$1.*$2" 15
    answers+=("EventAnswered { id: \"$1\", choice: \"$2\" }")
}

plan_the_battle() {
    await_line 'Home\s3361:\sloaded\s.*\.ron\shash\s' 60
    take_picture 1 call
    press "$nadia_continue"
    take_picture 1 call-banner
    # Return presses "Go to the Cradle": the banner stands where the camera puts the Cradle.
    press_key Return
    await_line 'Home:\sto\sthe\sWeighing' 15
    await_line 'Game\sready' 60
    take_picture 2 battle-start
    press_key Escape
    add_steps sleep:1
    press "$pause_surrender"
    take_picture 1 surrender-question
    press "$confirm_surrender"
    await_line 'Home:\sthe\sWeighing\sis\srecorded' 20
    take_picture 2 result
}

plan_the_return() {
    press "$back_to_the_table"
    await_line 'Home\s3600:\sDayBegan\s\{\sday:\s16\s\}' 30
    await_line 'PromptOpened\(Say\)' 15
    take_picture 2 home-after
    press "$say_continue"
    await_the_bench_panel
    leave_the_benches_idle
    take_picture 1 stores
}

plan_the_rest_of_the_month() {
    choose_speed "$two_times" 2x
    choose_speed "$pause" paused
    choose_speed "$three_times" 3x
    answer_card proof-hall-failure pay 640:360
    # Bench 2's nets are done on day 20, and the panel opens again for both.
    await_line 'Bench\spanel\sreopened' 60
    await_the_bench_panel
    add_steps "scroll:-30 sleep:0.5"
    press "$bench_2_idle"
    take_picture 0.5 benches-idle
    leave_the_benches_idle
    choose_speed "$three_times" 3x
    answer_card fever-on-a-terrace courier 640:259
    answer_card mist-net-tear mend 640:314
    answer_card lantern-bloom nets 640:314
    answer_card old-script-found give 640:405
    await_line 'PromptOpened\(Close\)' 60
    take_picture 2 close
    press "$close_the_month"
    await_line ':\sMonthClosed' 15
    take_picture 2 closed
}

# The first day's log line comes under the loading picture, which lifts after it.
plan_the_new_month() {
    press "$start_a_new_month"
    await_line 'Home\s0:\sDayBegan\s\{\sday:\s1\s\}' 30
    await_line 'Home\sshown\safter' 60
    take_picture 2 new-month
    press "$begin"
    await_line 'Home\s60\shash\s' 45
    take_picture 1 new-month-runs
}

plan_the_second_start() {
    await_line 'Home\s[0-9]+:\sloaded\s.*\.ron\shash\s' 60
    take_picture 2 second-start
}

# The names of the pictures the planned steps take, in their order.
planned_pictures() {
    local step
    for step in $steps; do
        case $step in
        shot:*) printf '%s\n' "${step#shot:}" ;;
        esac
    done
}

walker=
stop_walker() {
    [ -z "$walker" ] || {
        kill -TERM "$walker" 2>/dev/null || :
        wait "$walker" 2>/dev/null || :
    }
    walker=
}
trap stop_walker EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Whether the walker's child that runs the game is alive.
game_runs() {
    local child
    for child in $(pgrep -P "$walker" 2>/dev/null); do
        [ "$(readlink "/proc/$child/exe" 2>/dev/null)" != "$game_binary" ] || return 0
    done
    return 1
}

# Follows the walker on game log $1 until it ends. The walker's own waits would only time out after
# an error, or after a game that stopped before the run's last picture $2.
watch_the_run() {
    local seen='' gone=0
    while kill -0 "$walker" 2>/dev/null; do
        ! grep -Eqs -- "$trouble" "$1" || fail "expected no error and no panic in $1"
        if game_runs; then
            seen=1
        elif [ -n "$seen" ] && [ ! -e "$2" ]; then
            gone=$((gone + 1))
            [ "$gone" -lt "$gone_polls" ] || fail "the game stopped before the walk was done; see $1"
        fi
        sleep 0.5
    done
}

# Starts the game on the scratch save and plays the planned steps, as the walk tagged $1.
play_run() {
    local tag=$1 out="$tree/target/playtest/walk-$1" log picture last
    log="$out/game.log"
    for picture in $(planned_pictures); do
        rm -f -- "$out/$tag-$picture.png"
        last="$out/$tag-$picture.png"
    done
    rm -f -- "$log" "$out/frames.csv" "$out/data/aetherfall/settings.txt"
    mkdir -p -- "$out/data/aetherfall"
    # Gardens and news Off, plain light and SMAA: the pictures are compared and counted.
    walk_settings 'game.gardens = off' 'game.news_from_web = off' 'game.gfx_home_look = off' \
        'game.gfx_aa = smaa' >"$out/data/aetherfall/settings.txt"

    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 -T 90 \
        -r 'Home shown after' -i "$steps" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
        --home --continue --home-save "$save" --speed 8 &
    walker=$!
    watch_the_run "$log" "$last"
    wait "$walker" || fail "expected the walk $tag to reach its end; the walker's last line names the step, the game log is $log"
    walker=
    ! grep -Eq -- "$trouble" "$log" || fail "expected no error and no panic in $log"
}

# Fails the walk unless exactly one line of game log $1 contains the fixed text $2.
require_once() {
    local count
    count=$(grep -Fc -- "$2" "$1" || true)
    [ "$count" = 1 ] || fail "expected one line containing $2 in $1, got $count"
}

check_the_month() {
    local log="$month_out/game.log" line
    for line in "Home 3361: loaded $save hash " 'Home: to the Weighing, seed 1' 'Game ready' \
        'Home: the Weighing is recorded' 'Home 3600: DayBegan { day: 16 }' 'PromptOpened(Say)' \
        'Bench panel reopened' "${answers[@]}" 'PromptOpened(Close)' ': MonthClosed' \
        'Home: the finished Month was kept as ' 'Home 0: DayBegan { day: 1 }'; do
        require_once "$log" "$line"
    done
    ! grep -Fq -- 'the saved Month was closed' "$log" ||
        fail "expected no word of a closed save after the button in $log"
}

# Both Benches were left idle on day 20, so none works a day after the panel opened for them.
check_the_idle_benches() {
    local log="$month_out/game.log"
    ! sed '1,/Bench panel reopened/d' "$log" | grep -Fq -- ': BenchDay {' ||
        fail "expected both Benches idle after day 20 in $log"
}

check_the_kept_month() {
    local kept field
    kept=("$slots"/finished-*.ron)
    [ "${#kept[@]}" = 1 ] && [ -f "${kept[0]}" ] ||
        fail "expected one finished Month kept in $slots, got ${kept[*]}"
    for field in 'closed: true' 'result: Some(SetDown)'; do
        grep -Fqs -- "$field" "${kept[0]}" || fail "expected $field in the kept Month ${kept[0]}"
    done
}

check_the_second_start() {
    local log="$reload_out/game.log"
    require_once "$log" ": loaded $save hash "
    ! grep -Fq -- 'the saved Month was closed' "$log" ||
        fail "expected the new Month in the save, not a closed one, in $log"
}

# Every save either run wrote is the scratch save.
check_where_it_saved() {
    local strays
    strays=$(sed -n 's/^.*Home [0-9]*: saved \(.*\) hash [0-9a-f]\{16\}.*$/\1/p' \
        "$month_out/game.log" "$reload_out/game.log" | grep -Fvx -- "$save" || true)
    [ -z "$strays" ] || fail "expected no save but $save, got $strays"
}

# Every planned picture of the run tagged $1, each the size of the window.
check_the_pictures() {
    local tag=$1
    python3 -B - "$tree/target/playtest/walk-$tag/$tag" $(planned_pictures) <<'PY'
import sys

from PIL import Image

run, *shots = sys.argv[1:]
for shot in shots:
    path = f"{run}-{shot}.png"
    try:
        with Image.open(path) as picture:
            picture.load()
            size = picture.size
    except OSError as error:
        sys.exit(f"month-end: expected a picture in {path}: {error}")
    if size != (1280, 720):
        sys.exit(f"month-end: expected a 1280x720 picture in {path}, got {size[0]}x{size[1]}")
PY
}

# What the player sees: the result card's lit button, the day and the stores after the return, the
# closing page's lit button, and after it day 1 with the start card in the summary's place.
check_what_is_seen() {
    python3 -B - "$tree/tools" "$month_out/month-end" <<'PY'
import sys

from PIL import Image, ImageChops

tools, run = sys.argv[1:]
sys.path.insert(0, tools)
from check_rock_preview import brass_pixels


def seen(shot):
    with Image.open(f"{run}-{shot}.png") as picture:
        return picture.convert("RGB")


def expect_brass(shot, box, least, what):
    brass = brass_pixels(seen(shot), box)
    if brass < least:
        sys.exit(f"month-end: expected {what} in {run}-{shot}.png, got {brass} brass pixels of {least}")


def expect_no_brass(shot, box, most, what):
    brass = brass_pixels(seen(shot), box)
    if brass > most:
        sys.exit(f"month-end: expected no {what} in {run}-{shot}.png, got {brass} brass pixels of {most}")


def expect_change(before, after, box, what):
    difference = ImageChops.difference(seen(before).crop(box), seen(after).crop(box))
    if difference.getbbox() is None:
        sys.exit(f"month-end: expected {what} to change from {run}-{before}.png to {run}-{after}.png")


expect_brass("result", (720, 435, 870, 465), 2000, "the result card's Back to the Table")
expect_change("call", "stores", (480, 20, 720, 36), "the day on the date line")
expect_change("call", "stores", (16, 16, 193, 87), "the stores")
expect_brass("closed", (440, 440, 840, 720), 1000, "the closing page's button")
expect_no_brass("new-month", (405, 527, 875, 571), 1000, "closing page's button")
expect_brass("new-month", (598, 384, 684, 430), 2000, "the start card's Begin")
expect_change("closed", "new-month", (480, 20, 720, 36), "the day on the date line")
expect_no_brass("new-month-runs", (598, 384, 684, 430), 1000, "start card's Begin")
PY
}

[ -s "$staged" ] || fail "missing or empty staged save: $staged"
mkdir -p -- "$month_out"
# A save the game could not load would be renamed to month-end.bad*.ron, so old ones go too.
rm -f -- "$save" "$slots"/finished-*.ron "$month_out"/month-end.bad*.ron
cp -- "$staged" "$save"

plan_the_battle
plan_the_return
plan_the_rest_of_the_month
plan_the_new_month
play_run month-end
check_the_month
check_the_idle_benches
check_the_pictures month-end
check_what_is_seen
check_the_kept_month

steps=
plan_the_second_start
play_run month-end-reload
check_the_second_start
check_the_pictures month-end-reload
check_where_it_saved

printf 'month-end: the Call, a surrendered Weighing, day 16 at Home, %s cards and the close; the new Month from the closing page, found again by a second start; %s s\n' \
    "${#answers[@]}" "$SECONDS"

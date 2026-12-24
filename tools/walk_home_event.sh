#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# M17 event walk (R118, M17 Task 5). pwq verify supplies the playtest binary. Two runs, at 1280x720
# and at 720x400, each continue a scratch copy of the staged save say_people_win (day 16, the Say
# waiting) and play at 3x to the dawn of day 19, which opens the Proof Hall's card. The card must hold
# the clock: the tick and the state hash are read when it opens and again more than 5 s later, a whole
# Home day at this speed. Escape opens and closes the pause menu and must leave the card. A real click
# on a choice answers the event, and the clock must run on. The first run pays for the repair, the
# second lets the job take the loss.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
staged=data/home/saves/say_people_win.ron
event=proof-hall-failure

fail() {
    printf 'home-event: %s\n' "$*" >&2
    exit 1
}

# Fails the walk unless game log $1 has a line containing the fixed text $2.
require_text() {
    grep -Fq -- "$2" "$1" || fail "no line containing $2 in $1"
}

# The state hash at the end of game log $1's first line that matches the basic regular expression $2.
hash_on_line() {
    sed -n "s|^.*$2 hash \([0-9a-f]\{16\}\).*\$|\1|p" "$1" | head -n 1
}

# The 520 px Proof Hall card is centred. From the top to the first button centre,
# allow 1 border, 19 above the title box (24 to ink), 28.8 title, 12 gap, 33.6 body,
# 44 to the first button including its rule, and half the button (22). The card
# is about 322 px tall, so aim at mid-height. The next centre is 44 + 6 + 16.8
# + 12 + 1 + 12 lower. Both rows fit at 720x400 and extend 235 px each side.
pay_dy=0
lose_days_dy=92
button_dx=-200

# Plays run $1 in a window of $2x$3 and answers with choice $4, whose button is $5 px below the middle.
# $6 is the height of Bench 1's Idle, the Bench panel's first option, in that window.
play() {
    tag=$1 width=$2 height=$3 choice=$4 button_dy=$5 idle_y=$6
    out="$tree/target/playtest/walk-$tag"
    log="$out/game.log"
    settings="$out/data/aetherfall/settings.txt"
    save="$out/$tag.ron" # this copy is played; the committed save is never written
    # A save the game could not load would be renamed to <tag>.bad*.ron, so old ones go too.
    rm -f -- "$settings" "$log" "$out/frames.csv" "$save" "$out/$tag".bad*.ron "$out/$tag"-*.png
    mkdir -p -- "$(dirname -- "$settings")"
    cp -- "$staged" "$save"
    walk_settings 'display.mode = windowed' "display.size = ${width}x${height}" >"$settings"

    # Return closes the Say card. A free Bench opens on its first job that costs nothing, so a click
    # leaves Bench 1 idle (cards.rs tests the point); Return then closes the panel with no command.
    # At --speed 4 and 3x a Home day lasts 5 s.
    steps='waitlog:Home\s3601:\sloaded\s.*\.ron\shash\s[0-9a-f]{16}:60'
    steps="$steps resize:roadside:$width:$height sleep:2 key:Return:0.1 sleep:1"
    steps="$steps at:$((width / 2)):$idle_y drag:1:0:0:0.1 sleep:0.5 key:Return:0.1 sleep:1"
    steps="$steps key:equal:0.1 waitlog:Home\sspeed:\s3x\$:15"
    # The first reading: the save of the dawn that opened the card.
    steps="$steps waitlog:Home\s4320:\sEventOpened\s:60 waitlog:Home\s4321:\ssaved\s:15"
    steps="$steps sleep:1 shot:card sleep:5"
    # The second reading: F3 logs the tick and the hash, and goes back.
    steps="$steps key:F3:0.2 waitlog:Home\sview:\sRock\sCity\sat\stick\s4321\shash\s:15 sleep:1"
    steps="$steps key:F3:0.2 waitlog:Home\sview:\slive\sHome\sat\stick\s4321\shash\s:15 sleep:1"
    steps="$steps key:Escape:0.1 sleep:1 shot:escape key:Escape:0.1 sleep:1 shot:card-after-escape"
    steps="$steps at:$((width / 2 + button_dx)):$((height / 2 + button_dy)) drag:1:0:0:0.1"
    steps="$steps waitlog:Home\s4321:\sEventAnswered\s:15"
    steps="$steps waitlog:Home\s4380\shash\s:15 shot:answered"

    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "${width}x${height}" \
        -r 'Home shown after' -i "$steps" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
        --home --continue --home-save "$save" --speed 4

    require_text "$log" "Home 3601: loaded $save hash "
    require_text "$log" "Home 4320: EventOpened { id: \"$event\" }"
    require_text "$log" "Home 4321: EventAnswered { id: \"$event\", choice: \"$choice\" }"
    opened_hash=$(hash_on_line "$log" "Home 4321: saved $save")
    held_hash=$(hash_on_line "$log" 'Home view: Rock City at tick 4321')
    [ -n "$opened_hash" ] || fail "no save of the card's dawn in $log"
    [ "$held_hash" = "$opened_hash" ] ||
        fail "the Month moved under the card: $opened_hash, then ${held_hash:-no reading} in $log"
    # No later tick is logged until the answer.
    awk '/Home 4321: EventAnswered/ { answered = 1 }
        /Home 4380 hash / { ran_on = 1; if (!answered) early = 1 }
        END { exit !(ran_on && !early) }' "$log" || fail "the clock did not wait for the answer in $log"
    if grep -Eq ' ERROR |panicked' "$log"; then
        fail "an error or a panic in $log"
    fi
    require_text "$log" "mode=windowed size=${width}x${height} window=${width}x${height}"
    for shot in card escape card-after-escape answered; do
        picture="$out/$tag-$shot.png"
        [ "$(identify -format '%wx%h' "$picture")" = "${width}x${height}" ] ||
            fail "expected a ${width}x${height} picture in $picture"
    done
    printf '%s: the card held tick 4321 at hash %s, "%s" answered it and the clock ran on\n' \
        "$tag" "$opened_hash" "$choice"
}

[ -s "$staged" ] || fail "missing or empty staged save: $staged"
play home-event 1280 720 pay "$pay_dy" 219
play home-event-small 720 400 lose-days "$lose_days_dy" 194

#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
. "$(dirname "$0")/home_world_pick.sh"
# H2 walk, the second topic (receipt 12d03ff3). pwq verify supplies the playtest binary. Its pictures
# go to the owner. Both choices of day 1 are made by real clicks on the Tree wall:
#   1. Long Count first: a new Month, the Start card, the wall with both cards and their gains, the
#      drag onto Bench 1, and the Tender card of day 10.
#   2. Storm Salt first: the same, then its Tender is filed and Long Count is dragged onto Bench 1.
#   3. The second finding: from a scratch copy of say_people_win (day 16, Long Count's Say waiting)
#      Bench 1 takes Storm Salt, and the Quiet Say of day 26 is moved by the arrows and named by Enter.
# The click places marked PLACE TO CHECK were worked out from the layout code and have not been seen.
# Each names the picture that settles it, and every click has a log line that fails a miss.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
staged=data/home/saves/say_people_win.ron
long_run=home-second-long
salt_run=home-second-salt
quiet_run=home-second-quiet

# Screen points at 1280x720, as X:Y.
# PLACE TO CHECK: shot choice. Long Count and Storm Salt are the third and fourth cards of the tier 2
# row (tree_wall.rs: cards 150 px wide, 12 px apart, from x 78); y is inside a card, below the heading.
long_count_card=477:340
storm_salt_card=639:340
# PLACE TO CHECK: shot choice. walk_home_question.sh drops its tile on this point of the wall's header.
bench_1_target=220:207
# PLACE TO CHECK: shot tender of run 2. The middle seal and Confirm of walk_home_call.sh's Tender card;
# Storm Salt's longer columns may move the seal. Its middle area is Science.
middle_seal=640:412
tender_confirm=1100:616
# PLACE TO CHECK: shot bench-panel. Bench 1's second option, under Idle (walk_home_say.sh).
bench_1_storm_salt=640:296
pay_for_the_repair=640:360 # walk_home_free_use.sh
send_the_courier=640:255   # walk_home_free_use.sh

fail() {
    printf 'home-second-topic: %s\n' "$*" >&2
    exit 1
}

# Fails the walk unless game log $1 has a line containing the fixed text $2.
require_text() {
    grep -Fq -- "$2" "$1" || fail "no line containing $2 in $1"
}

# Fails the walk if game log $1 shows a panic.
refuse_panics() {
    if grep -Fq 'panicked' "$1"; then
        fail "a panic in $1"
    fi
}

run_folder() { printf '%s' "$tree/target/playtest/walk-$1"; }

# Empties run $1's folder of what an earlier walk left and stores its settings. Gardens Off: the
# runs click the Tree wall on the Table, and Ultra plants over it.
prepare() {
    out=$(run_folder "$1")
    rm -f -- "$out/data/aetherfall/settings.txt" "$out/game.log" "$out/frames.csv" \
        "$out/$1"-*.png "$out/$1.ron" "$out/$1".bad*.ron
    mkdir -p -- "$out/data/aetherfall"
    walk_settings 'game.gardens = off' >"$out/data/aetherfall/settings.txt"
}

# Plays run $1 with the input steps $2; the other arguments are the game's own.
play() {
    tag=$1
    run_steps=$2
    shift 2
    ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
        -r 'Home shown after' -i "$run_steps" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
        --home --speed 16 --home-save "$(run_folder "$tag")/$tag.ron" "$@"
}

# The steps that drag the open Tree wall's card at $1 onto Bench 1's target.
pick_up() {
    from_x=${1%:*}
    from_y=${1#*:}
    to_x=${bench_1_target%:*}
    to_y=${bench_1_target#*:}
    printf 'at:%s sleep:0.5 drag:1:%d:%d:0.8 sleep:0.5' \
        "$1" $((to_x - from_x)) $((to_y - from_y))
}

# A new Month up to the choice: the Start card, Return for Begin, and the open Tree wall.
choice_steps='waitlog:Home\s0:\sPromptOpened\(StartCard\):30 sleep:1 shot:start-card'
choice_steps="$choice_steps key:Return:0.1 sleep:1 $(tree_wall_pick_steps) sleep:0.5 shot:choice"
bench_1_works='BenchDay\s\{\sbench:\sBenchId\(0\)'

prepare "$long_run"
long_steps="$choice_steps $(pick_up "$long_count_card")"
long_steps="$long_steps waitlog:$bench_1_works:20 shot:picked"
long_steps="$long_steps waitlog:ProjectDone\s.*PLA-2c:90 sleep:1 shot:tender"
play "$long_run" "$long_steps" --new

log="$(run_folder "$long_run")/game.log"
require_text "$log" 'Research { discovery: "PLA-2c" }'
refuse_panics "$log"
printf '%s: Long Count taken first, proved and at the Tender card\n' "$long_run"

prepare "$salt_run"
salt_steps="$choice_steps $(pick_up "$storm_salt_card")"
salt_steps="$salt_steps waitlog:$bench_1_works:20 shot:picked"
salt_steps="$salt_steps waitlog:ProjectDone\s.*PLA-2d:90 sleep:1 shot:tender"
salt_steps="$salt_steps at:$middle_seal drag:1:0:0:0.1 sleep:0.5 shot:sealed"
salt_steps="$salt_steps at:$tender_confirm drag:1:0:0:0.1"
salt_steps="$salt_steps waitlog:TenderFiled\s\{\sfaction:\sTidewardens:15 sleep:1 shot:filed"
# The proof paused Home, so Long Count is given at the held tick; 0 then runs on to day 11's dusk.
salt_steps="$salt_steps $(pick_up "$long_count_card") key:0:0.1"
salt_steps="$salt_steps waitlog:Home\s2580:\s$bench_1_works:30 shot:second-topic"
play "$salt_run" "$salt_steps" --new

log="$(run_folder "$salt_run")/game.log"
require_text "$log" 'Research { discovery: "PLA-2d" }'
require_text "$log" 'TenderFiled { faction: Tidewardens, area: '
refuse_panics "$log"
printf '%s: Storm Salt taken first and filed, Long Count taken second\n' "$salt_run"

[ -s "$staged" ] || fail "missing or empty staged save: $staged"
prepare "$quiet_run"
cp -- "$staged" "$(run_folder "$quiet_run")/$quiet_run.ron"
# Return closes Long Count's Say. The Bench panel marks only a job that costs nothing, so a click
# picks Storm Salt for Bench 1 before Return. When Bench 2's nets end on day 20, Bench 2 opens
# marked on Mending nets, which costs nothing, and Return gives it. Storm Salt is proved at the dusk
# of day 25 (tick 5940); Escape closes the panel there, and the Quiet Say opens at the next dawn.
quiet_steps='waitlog:Home\s3601:\sloaded\s.*\.ron\shash\s[0-9a-f]{16}:60 sleep:2'
quiet_steps="$quiet_steps key:Return:0.1 sleep:1 shot:bench-panel"
quiet_steps="$quiet_steps at:$bench_1_storm_salt drag:1:0:0:0.1 sleep:0.5 shot:storm-salt-picked"
quiet_steps="$quiet_steps key:Return:0.1 sleep:1 key:equal:0.1 waitlog:Home\sspeed:\s3x\$:15"
quiet_steps="$quiet_steps waitlog:Home\s4320:\sEventOpened\s:60 sleep:1"
quiet_steps="$quiet_steps at:$pay_for_the_repair drag:1:0:0:0.1 waitlog:Home\s4321:\sEventAnswered\s:15"
quiet_steps="$quiet_steps waitlog:Home\s4740:\sBench\spanel\sreopened:60 sleep:1"
quiet_steps="$quiet_steps key:Return:0.1 sleep:1 key:equal:0.1"
quiet_steps="$quiet_steps waitlog:Home\s5520:\sEventOpened\s:60 sleep:1"
quiet_steps="$quiet_steps at:$send_the_courier drag:1:0:0:0.1 waitlog:Home\s5521:\sEventAnswered\s:15"
quiet_steps="$quiet_steps waitlog:Home\s5940:\sBench\spanel\sreopened:60 sleep:1"
quiet_steps="$quiet_steps key:Escape:0.1 sleep:0.5 key:equal:0.1"
quiet_steps="$quiet_steps waitlog:PromptOpened\(QuietSay:60 sleep:1 shot:quiet-card"
quiet_steps="$quiet_steps key:Right:0.1 sleep:0.5 shot:quiet-war"
quiet_steps="$quiet_steps key:Right:0.1 sleep:0.5 shot:quiet-science"
quiet_steps="$quiet_steps key:Left:0.1 sleep:0.5 key:Return:0.1"
quiet_steps="$quiet_steps waitlog:QuietSayNamed:15 sleep:1 shot:war-built"
play "$quiet_run" "$quiet_steps" --continue

log="$(run_folder "$quiet_run")/game.log"
require_text "$log" 'Home 3601: loaded '
require_text "$log" 'PromptOpened(QuietSay { discovery: "PLA-2d" })'
require_text "$log" 'QuietSayNamed { discovery: "PLA-2d", area: War }'
refuse_panics "$log"
printf '%s: Storm Salt proved second, the Quiet Say opened and named War\n' "$quiet_run"

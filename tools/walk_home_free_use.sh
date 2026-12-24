#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# M14 free-use and close walk, and the closed reload (R090, M14 Task 10). pwq verify supplies the
# playtest binary. The first run readies a use in both Bench halls (R-HALL, owner decision
# 2026-12-15): from a scratch copy of the staged save say_people_win (day 16, the Say waiting) it
# pays for the Proof Hall's repair on day 19, waits for the Bench panel to reopen when Bench 2's nets
# round ends, puts Ready a use on each Bench there, sends the courier to the fever of day 24 and waits
# until both uses are readied. The next run loads a scratch copy of the staged save
# free_use_d46 (the dawn of day 46, the lamp out, Season Board readied on Bench 1 from day 16,
# "Close the Month" waiting, clock paused), shoots the close dialog, builds Season Board (free) and
# Fallow Trim (100 Aether) from its first row, presses "Close the Month" and shoots the plain
# summary. The close queues the closed save and logs the summary. A third run continues from that
# save, which must start a new Month at day 1.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
ready_out="$tree/target/playtest/walk-home-free-use-ready"
out="$tree/target/playtest/walk-home-free-use"
reload_out="$tree/target/playtest/walk-home-free-use-reload"
ready_staged=data/home/saves/say_people_win.ron
staged=data/home/saves/free_use_d46.ron
# The runs use these copies; the committed saves are never written.
ready_save="$ready_out/home-free-use-ready.ron"
save="$out/home-free-use.ron"
for file in "$ready_staged" "$staged"; do
    if [ ! -s "$file" ]; then
        printf 'home-free-use: missing or empty staged save: %s\n' "$file" >&2
        exit 1
    fi
done

# The walker gives each run a private XDG_DATA_HOME at <out>/data. A save the game could not load
# would be renamed to home-free-use.bad*.ron, so old ones go too.
rm -f -- "$ready_out/data/aetherfall/settings.txt" "$ready_out/game.log" "$ready_out/frames.csv" \
    "$ready_out"/home-free-use-ready-*.png "$ready_save" "$ready_out"/home-free-use-ready.bad*.ron \
    "$out/data/aetherfall/settings.txt" "$out/game.log" "$out/frames.csv" \
    "$out/home-free-use-close_open.png" "$out/home-free-use-board_free.png" \
    "$out/home-free-use-trim_paid.png" "$out/home-free-use-summary.png" \
    "$save" "$out"/home-free-use.bad*.ron \
    "$reload_out/data/aetherfall/settings.txt" "$reload_out/game.log" "$reload_out/frames.csv" \
    "$reload_out/home-free-use-reload-new-month.png"
for settings_dir in "$ready_out/data/aetherfall" "$out/data/aetherfall" \
    "$reload_out/data/aetherfall"; do
    mkdir -p -- "$settings_dir"
    walk_settings >"$settings_dir/settings.txt"
done
mkdir -p -- "$ready_out" "$out"
cp -- "$ready_staged" "$ready_save"
cp -- "$staged" "$save"

# Fails the walk unless game log $1 has a line containing the fixed text $2.
require_text() {
    if ! grep -Fq -- "$2" "$1"; then
        printf 'home-free-use: no line containing %s in %s\n' "$2" "$1" >&2
        exit 1
    fi
}

# Fails the walk unless game log $1 has a line matching the extended regular expression $2.
require_line() {
    if ! grep -Eq -- "$2" "$1"; then
        printf 'home-free-use: no line matching %s in %s\n' "$2" "$1" >&2
        exit 1
    fi
}

# Fails the walk if game log $1 shows a panic.
refuse_panics() {
    if grep -Fq 'panicked' "$1"; then
        printf 'home-free-use: a panic in %s\n' "$1" >&2
        exit 1
    fi
}

# Return closes the Say card. A free Bench opens on its first job that costs nothing, so a click
# leaves Bench 1 idle before Return, which then sends nothing. Bench 2's nets round ends at the dusk
# of day 20 (tick 4740), where the panel reopens and pauses Home (cards.rs
# reopen_the_bench_panel_when_a_job_ends). Both Benches are idle and the shipped pack has no
# question, so Bench 1 lists Idle, Storm Salt, Ready Fallow Trim and Ready Season Tables, and
# Bench 2 Idle, Mending nets, Ready Fallow Trim and Ready Season Tables. The three points come from
# the layout in cards.rs spawn_bench_panel at 1280x720. Each use takes 5 bench-days under a People
# Say: the dusk of day 25 (tick 5940), where the panel reopens once for both. At --speed 4 and 3x a
# Home day lasts 5 s. The event cards of days 19 and 24 hold the clock until a click on their first choice.
# The Proof Hall's first button straddles mid-height. Fever has four choices;
# aim near the first centre allowing for wrapping of the explanatory lines.
bench_1_idle=640:219           # Bench 1's first option in the unscrolled column
# PLACE TO CHECK: shot panel-reopened. Worked out, not seen: Storm Salt's two-line row (200 Aether)
# now stands second, so the trim moved one two-line row and one gap down from 640:294.
bench_1_fallow_trim=640:383    # Bench 1's third option in the unscrolled column
bench_2_season_tables=640:453  # Bench 2's fourth option after scrolling to the end
assign_button=640:619          # 54 px outer margin, 25 border and inset, 22 half-height
pay_for_the_repair=640:360     # the Proof Hall card's first choice
send_the_courier=640:255       # the Fever card's first choice
ready_steps='waitlog:Home\s3601:\sloaded\s.*home-free-use-ready\.ron\shash\s[0-9a-f]{16}:60'
ready_steps="$ready_steps sleep:2 key:Return:0.1 sleep:1"
ready_steps="$ready_steps at:$bench_1_idle drag:1:0:0:0.1 sleep:0.5 key:Return:0.1 sleep:1"
ready_steps="$ready_steps key:equal:0.1 waitlog:Home\sspeed:\s3x\$:15"
ready_steps="$ready_steps waitlog:Home\s4320:\sEventOpened\s:60 sleep:1"
ready_steps="$ready_steps at:$pay_for_the_repair drag:1:0:0:0.1 waitlog:Home\s4321:\sEventAnswered\s:15"
ready_steps="$ready_steps waitlog:Home\s4740:\sBench\spanel\sreopened:60 sleep:1 shot:panel-reopened"
ready_steps="$ready_steps at:$bench_1_fallow_trim drag:1:0:0:0.1 sleep:0.5 scroll:-30 sleep:0.5"
ready_steps="$ready_steps at:$bench_2_season_tables drag:1:0:0:0.1 sleep:0.5 shot:ready-picked"
ready_steps="$ready_steps at:$assign_button drag:1:0:0:0.1 sleep:0.5 shot:readying"
ready_steps="$ready_steps key:equal:0.1 waitlog:Home\sspeed:\s3x\$:15"
ready_steps="$ready_steps waitlog:Home\s5520:\sEventOpened\s:60 sleep:1 shot:fever"
ready_steps="$ready_steps at:$send_the_courier drag:1:0:0:0.1 waitlog:Home\s5521:\sEventAnswered\s:15"
ready_steps="$ready_steps waitlog:Home\s5940:\sBench\spanel\sreopened:60 sleep:1 shot:readied"

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-free-use-ready -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' -i "$ready_steps" "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --continue --home-save "$ready_save" --speed 4

ready_log="$ready_out/game.log"
require_text "$ready_log" "Home 3601: loaded $ready_save hash "
require_text "$ready_log" \
    'Home 4321: EventAnswered { id: "proof-hall-failure", choice: "pay" }'
require_text "$ready_log" 'Home 4740: Bench panel reopened'
require_text "$ready_log" \
    'Home 5521: EventAnswered { id: "fever-on-a-terrace", choice: "courier" }'
# Bench 1's pick is assigned first, so its project has the lower id.
require_text "$ready_log" \
    'Home 5940: ProjectDone { project: ProjectId(4), job: ReadyUse { use_id: "PLA-2c.Planet" } }'
require_text "$ready_log" \
    'Home 5940: ProjectDone { project: ProjectId(5), job: ReadyUse { use_id: "PLA-2c.Science" } }'
refuse_panics "$ready_log"
printf 'home-free-use-ready: the Bench panel reopened on day 20 and both Benches readied a use\n'

# The save opens paused at tick 10801 on the close dialog (cards.rs show_the_close_dialog). At
# 1280x720 the centred card shrinks after each build. Aim at y 256 then 318, and y 395 for Close
# once no row is left. Both builds click the first row: after Season Board, Fallow Trim remains.
# The paused Home applies each click at once at the held tick.
steps='waitlog:Home\s10801:\sloaded\s.*home-free-use\.ron\shash\s[0-9a-f]{16}:60'
steps="$steps sleep:1 shot:close_open"
steps="$steps at:640:256 drag:1:0:0:0.1"
steps="$steps waitlog:Home\s10801:\sUseBuilt\s.*PLA-2c\.People.*Button:15 sleep:0.5 shot:board_free"
steps="$steps at:640:318 drag:1:0:0:0.1"
steps="$steps waitlog:Home\s10801:\sUseBuilt\s.*PLA-2c\.Planet.*Button:15 sleep:0.5 shot:trim_paid"
steps="$steps at:640:395 drag:1:0:0:0.1"
steps="$steps waitlog:Home\s10801:\sMonthClosed:15 sleep:0.5 shot:summary"

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-free-use -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' -i "$steps" "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --continue --home-save "$save"

log="$out/game.log"
require_text "$log" 'Home ready'
require_text "$log" "Home 10801: loaded $save hash "
require_line "$log" 'Home [0-9]+: UseBuilt.*PLA-2c\.People.*Button'
require_line "$log" 'Home [0-9]+: UseBuilt.*PLA-2c\.Planet.*Button'
require_line "$log" 'Home [0-9]+: MonthClosed'
# saved_line: "Home <tick>: saved <path> hash <16 hex>"; the close's save and the F12 quit's.
require_line "$log" 'Home [0-9]+: saved .*home-free-use\.ron hash [0-9a-f]{16}'
# The staged save has paid the 120 Aether of the five events' quiet answers (V2 L1570 to L1576).
require_text "$log" 'Home summary: aether 845'
require_text "$log" 'Home summary: aim hearth 57 of 58 missed'
require_text "$log" 'Home summary: aim guard 61 of 60 met'
require_text "$log" 'Home summary: aim purse 845 of 800 met'
refuse_panics "$log"
printf 'home-free-use: close dialog, Season Board free, Fallow Trim 100, the Month closed and saved\n'

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-free-use-reload -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' \
    -i 'waitlog:Home:\sthe\ssaved\sMonth\swas\sclosed:60 sleep:2 shot:new-month' "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --continue --home-save "$save"

# The closed save starts a new Month: the line from opening it, then the dawn of day 1.
reload_log="$reload_out/game.log"
require_text "$reload_log" 'Home: the saved Month was closed; a new Month begins'
require_text "$reload_log" 'Home 0: DayBegan { day: 1 }'
if ! awk '/Home: the saved Month was closed; a new Month begins/ { closed = 1 }
    closed && /Home 0: DayBegan \{ day: 1 \}/ { found = 1 }
    END { exit !found }' "$reload_log"; then
    printf 'home-free-use-reload: day 1 did not follow the closed line in %s\n' "$reload_log" >&2
    exit 1
fi
refuse_panics "$reload_log"
printf 'home-free-use-reload: the closed save started a new Month at day 1\n'

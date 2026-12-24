#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
. "$(dirname "$0")/walk_home_news.sh"
# M16 question walk and reload (R103c, M16 Task 13 Step 6). pwq verify supplies the playtest
# binaries. Both runs play on af_cards' test_pack() until M15 Task 16 ships cards (M15 N6).
# The first run continues a scratch copy of the staged save say_people_win_test_pack (day 16, the
# Say waiting), funds the weather question on Bench 1, pays for the Proof Hall's repair on day 19 and
# quits on the leads card. The second run must show the same leads, picks Lead 2, sends the courier to
# the fever of day 24, waits for the proof and opens the Library twice: from the board's proved line,
# where it follows the source link, and from the Table's Library marker.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
check_tree_wall_shots
headless="$tree/target/playtest/af-headless"
out="$tree/target/playtest/walk-home-question-fund"
reload_out="$tree/target/playtest/walk-home-question-reload"
staged=data/home/saves/say_people_win_test_pack.ron
staged_log=data/home/saves/say_people_win_test_pack.log
pack="$out/test-pack"
# Both runs use this copy; the committed save is never written.
save="$out/home-question-save.ron"

# Screen points at 1280x720, as X:Y. The Tree wall pick is shared (home_world_pick.sh).
# The Library chip has no point here. The game logs where each name chip rests (widgets.rs
# name_chip_lines), and atlog puts the pointer at the newest such line. The fan keeps a chip where
# the modals pushed it, so the walk takes the names away and back (L twice): every chip starts over.

# UI controls and drag endpoints at 1280x720.
# PLACE TO CHECK: shot tree-wall. The planetary column under Storm Salt and the Long Count is taller
# now; the two points on the question tile stay only if its column is still top aligned.
weather_tag=898:307       # First tag below the question title at 1280x720.
tile_x=898 tile_y=268     # Drag from the title, clear of the tag buttons.
target_x=220 target_y=207 # Bench 1 PANEL header target below Close.
lead_2_pick=873:500       # library.rs spawn_lead: right Pick, x 667-1078, y 478-522
leads_close=640:560       # Full-width Close, 44 px below the picked lead notice.
proved_line=1100:222      # 44 px Board header, 12 px after the last line, then a 44 px hit
abstract_button=830:544   # library.rs spawn_folded_abstract: test:c1's page, x 431-1229, y 522-566
source_link=465:380       # library.rs spawn_source_link: at the end of test:c1's page, x 431-699, y about 372-388
library_close=1188:97     # library.rs spawn_library_heading: top right Close, x 1147-1229, y 75-119
# The event cards' first choices; walk_home_event.sh and walk_home_free_use.sh tell how they come to y.
# A free Bench opens on its first job that costs nothing, so the walk clicks Idle before each Enter
# that is to assign nothing.
# PLACE TO CHECK: shot bench-panel. Storm Salt's row now stands under Bench 1's Idle; the panel was
# at its full height before, so the first option should not have moved.
bench_1_idle=640:219          # the Bench panel's first option
bench_2_idle=640:386          # Bench 2's Idle while Bench 1 keeps its question
bench_2_idle_at_the_end=640:214 # Bench 2's Idle with both free, the panel scrolled to the end
pay_for_the_repair=640:360 # Proof Hall, first choice at mid-height
send_the_courier=640:255   # Fever, first of four choices with wrapping details

# test_pack()'s draw on the save's age seed 1 (af_home tests/question.rs), and Lead 2's page.
leads='test:w2 test:c1'
picked=test:c1
picked_url=https://arxiv.org/abs/2401.00003
first_classic=test:p1

fail() {
    printf 'home-question: %s\n' "$*" >&2
    exit 1
}

# Fails the walk unless file $1 has a line containing the fixed text $2.
require_text() {
    grep -Fq -- "$2" "$1" || fail "no line containing $2 in $1"
}

# Fails the walk unless file $1 has a line matching the extended regular expression $2.
require_line() {
    grep -Eq -- "$2" "$1" || fail "no line matching $2 in $1"
}

# Fails the walk if file $1 has a line containing the fixed text $2.
refuse_text() {
    if grep -Fq -- "$2" "$1"; then
        fail "a line containing $2 in $1"
    fi
}

require_file() {
    [ -s "$1" ] || fail "missing or empty $1"
}

# Fails the walk, naming the failed step and its capture, unless one capture after the click on Close
# shows the Library gone. Evidence that is missing is no verdict when walk status $1 is already a
# failure: the checker's "not evaluated" is printed, and library_close_evaluated is set to no.
library_close_evaluated=yes
require_library_dismissed() {
    walk_failed=$1
    set --
    for n in $(seq 1 "$library_close_captures"); do
        set -- "$@" "$reload_out/home-question-reload-library-closed-$n.png"
    done
    verdict_status=0
    verdict=$(python3 -B "$tree/tools/check_library_closed.py" \
        "$reload_out/home-question-reload-proved.png" "$@" 2>&1) || verdict_status=$?
    case $verdict_status in
    0) printf 'home-question-reload: %s\n' "$verdict" ;;
    1) fail "$verdict" ;;
    *)
        [ "$walk_failed" -ne 0 ] || fail "$verdict"
        printf 'home-question-reload: %s\n' "$verdict" >&2
        library_close_evaluated=no
        ;;
    esac
}

# "<tick> <hash>" of the last "Home <tick>: saved <save> hash <16 hex>" line in game log $1.
last_save() {
    sed -n "s|^.*Home \([0-9][0-9]*\): saved $save hash \([0-9a-f]\{16\}\).*\$|\1 \2|p" "$1" | tail -n 1
}

# The card ids of the first "Home leads: <id> <id>" line in game log $1.
first_leads() {
    sed -n 's/^.*Home leads: \(.*\)$/\1/p' "$1" | head -n 1
}

# The card ids of game log $1's "Home library: opened <id>" lines, in order, on one line.
library_pages() {
    sed -n 's/^.*Home library: opened \(.*\)$/\1/p' "$1" | paste -s -d ' ' -
}

# Writes the test pack and fails unless it is the pack the staged save was recorded on.
write_test_pack() {
    rm -rf -- "$pack"
    written=$("$headless" test-pack --out "$pack") || fail "af-headless test-pack failed"
    pack_hash=$(printf '%s\n' "$written" | sed -n 's/^test-pack: .* pack=\([^ ]*\)$/\1/p')
    saved_hash=$(sed -n '1s/^.* pack=\([^ ]*\)$/\1/p' "$staged_log")
    [ -n "$pack_hash" ] || fail "af-headless test-pack printed no pack hash: $written"
    [ "$pack_hash" = "$saved_hash" ] ||
        fail "the test pack is $pack_hash, but $staged_log was recorded on ${saved_hash:-no pack}"
}

# Plays walk $1 with the input steps $2 on the shared save and the test pack.
play() {
    tag=$1
    steps=$2
    ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
        -r 'Home shown after' -i "$steps" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
        --home --continue --home-save "$save" --pack "$pack" --agent-playtest --speed 16
}

require_file "$staged"
require_file "$staged_log"

# The walker gives each run a private XDG_DATA_HOME at <out>/data. A save the game could not load
# would be renamed to home-question-save.bad*.ron, so old ones go too.
rm -f -- "$out/data/aetherfall/settings.txt" "$out/game.log" "$out/frames.csv" \
    "$out"/home-question-fund-*.png "$save" "$out"/home-question-save.bad*.ron \
    "$reload_out/data/aetherfall/settings.txt" "$reload_out/game.log" "$reload_out/frames.csv" \
    "$reload_out"/home-question-reload-*.png
mkdir -p -- "$out"
cp -- "$staged" "$save"
# SMAA, stored by the walk itself, so the default does not matter: under TAA no two captures of
# one view are alike. Gardens Off: Ultra, the default, plants over the Table, where the walk clicks
# the Tree wall and compares captures.
for settings_dir in "$out/data/aetherfall" "$reload_out/data/aetherfall"; do
    mkdir -p -- "$settings_dir"
    walk_settings 'game.gfx_aa = smaa' 'game.gardens = off' > "$settings_dir/settings.txt"
done
write_test_pack

# Return closes the Say card. A click picks Idle for Bench 1 and Return then sends nothing, so
# Bench 1 stays idle. The wall covers Bench 1's hall, so drop the tile on its header target.
# At --speed 16 and 3x a Home day takes 1.25 s. The Proof Hall's
# card opens at the dawn of day 19 (tick 4320) and holds the clock at tick 4321 until the click on its
# first choice. The Trial is at the dawn of day 20 (tick 4560), where Home pauses on the leads card.
fund_steps='waitlog:Home\s3601:\sloaded\s.*home-question-save\.ron\shash\s[0-9a-f]{16}:60'
fund_steps="$fund_steps sleep:2 shot:say"
fund_steps="$fund_steps key:Return:0.1 sleep:1 shot:bench-panel"
fund_steps="$fund_steps at:$bench_1_idle drag:1:0:0:0.1 sleep:0.5"
fund_steps="$fund_steps key:Return:0.1 sleep:1 shot:day16"
fund_steps="$fund_steps $(tree_wall_pick_steps) sleep:0.5 shot:tree-wall"
fund_steps="$fund_steps at:$weather_tag drag:1:0:0:0.1 sleep:0.5 shot:weather-pressed"
fund_steps="$fund_steps at:$tile_x:$tile_y sleep:0.5 shot:target-in-view"
fund_steps="$fund_steps drag:1:$((target_x - tile_x)):$((target_y - tile_y)):0.8 sleep:0.5 shot:funded"
fund_steps="$fund_steps key:equal:0.1 waitlog:Home\sspeed:\s3x\$:15"
fund_steps="$fund_steps waitlog:Home\s4320:\sEventOpened\s:60 sleep:1 shot:proof-hall"
fund_steps="$fund_steps at:$pay_for_the_repair drag:1:0:0:0.1"
fund_steps="$fund_steps waitlog:Home\s4321:\sEventAnswered\s:15"
fund_steps="$fund_steps waitlog:Home\s4560:\sLeadsDrawn\s:60 sleep:1 shot:leads"
play home-question-fund "$fund_steps"

log="$out/game.log"
require_text "$log" "Home 3601: loaded $save hash "
require_text "$log" 'Home 4321: EventAnswered { id: "proof-hall-failure", choice: "pay" }'
require_text "$log" 'Home 4560: LeadsDrawn { project: ProjectId(4), leads: ["test:w2", "test:c1"] }'
refuse_text "$log" 'LeadPicked'
refuse_text "$log" 'panicked'
[ "$(first_leads "$log")" = "$leads" ] || fail "the leads are not $leads in $log"
# The F12 quit flushes the save last (driver.rs save_on_quit), so the last saved line is the quit save.
quit_save=$(last_save "$log")
[ -n "$quit_save" ] || fail "no saved $save line in $log"
quit_tick=${quit_save% *}
quit_hash=${quit_save#* }
printf 'home-question-fund: weather funded, leads %s; quit save tick %s hash %s\n' \
    "$leads" "$quit_tick" "$quit_hash"

# The wall stays open behind the leads until quit. Check it is gone on reload before Pick.
# The save opens paused on the leads card. The Bench panel reopens and pauses Home when Bench 2's
# nets round ends at the dusk of day 20 (tick 4740) and again at the proof, the dusk of day 25 (tick
# 5940); each free Bench is picked Idle, so Return sends nothing and closes it, and Home stays
# paused for the board's click. Between the two, the Fever's card opens at the dawn of day 24 (tick
# 5520) and holds the clock at tick 5521 until the click on its first choice. The Library opened from
# the marker shows the first classic, which tells that opening from the proved line's.
#
# The game logs nothing when the Library closes and the walker cannot wait on pixels. So after the
# link the walk sends center:roadside, which the walker turns into centring the pointer on the game
# window and focusing it (a browser stand-in may have taken both), settles 0.3 s, clicks Close and
# takes library_close_captures captures library_close_interval seconds apart: the Library has to be gone within about 2 s of the click, which is the bound, before
# the click on the marker. check_library_closed.py reads them against the capture of the board taken
# just before the Library opened.
library_close_captures=4
library_close_interval=0.5
reload_steps='waitlog:Home\s[0-9]+:\sloaded\s.*home-question-save\.ron\shash\s[0-9a-f]{16}:60'
reload_steps="$reload_steps sleep:2 shot:trial"
reload_steps="$reload_steps at:$lead_2_pick drag:1:0:0:0.1"
reload_steps="$reload_steps waitlog:Home\s[0-9]+:\sLeadPicked\s:15 sleep:0.5 shot:picked"
reload_steps="$reload_steps at:$leads_close drag:1:0:0:0.1 sleep:0.5 shot:leads-closed"
reload_steps="$reload_steps key:equal:0.1 waitlog:Home\sspeed:\s3x\$:15"
reload_steps="$reload_steps waitlog:Home\s4740:\sBench\spanel\sreopened:60 sleep:1 shot:bench-2-free"
reload_steps="$reload_steps at:$bench_2_idle drag:1:0:0:0.1 sleep:0.5"
reload_steps="$reload_steps key:Return:0.1 sleep:1 key:equal:0.1 waitlog:Home\sspeed:\s3x\$:15"
reload_steps="$reload_steps waitlog:Home\s5520:\sEventOpened\s:60 sleep:1 shot:fever"
reload_steps="$reload_steps at:$send_the_courier drag:1:0:0:0.1"
reload_steps="$reload_steps waitlog:Home\s5521:\sEventAnswered\s:15"
reload_steps="$reload_steps waitlog:Home\s5940:\sBench\spanel\sreopened:60 sleep:1"
reload_steps="$reload_steps at:$bench_1_idle drag:1:0:0:0.1 sleep:0.5 scroll:-30 sleep:0.5"
reload_steps="$reload_steps at:$bench_2_idle_at_the_end drag:1:0:0:0.1 sleep:0.5"
reload_steps="$reload_steps key:Return:0.1 sleep:1 shot:proved"
reload_steps="$reload_steps at:$proved_line drag:1:0:0:0.1"
# Capture the preprint's author and review status before scrolling. The marker opens a classic.
reload_steps="$reload_steps waitlog:Home\slibrary:\sopened\s:15 sleep:2 shot:library-from-board"
reload_steps="$reload_steps at:$abstract_button drag:1:0:0:0.1 sleep:0.5 shot:abstract-open"
reload_steps="$reload_steps scroll:-20 sleep:0.5"
reload_steps="$reload_steps at:$source_link drag:1:0:0:0.1"
reload_steps="$reload_steps waitlog:Home\slink:\s:15 sleep:0.5 shot:link-followed"
reload_steps="$reload_steps center:roadside sleep:0.3 at:$library_close drag:1:0:0:0.1"
for n in $(seq 1 "$library_close_captures"); do
    reload_steps="$reload_steps sleep:$library_close_interval shot:library-closed-$n"
done
reload_steps="$reload_steps key:L:0.2 waitlog:City\snames:\sHidden\$:15"
reload_steps="$reload_steps key:L:0.2 waitlog:City\snames:\sShown\$:15 sleep:1 shot:library-chip"
reload_steps="$reload_steps atlog:Name\schip:\sLibrary\s:15 drag:1:0:0:0.1"
reload_steps="$reload_steps waitlog:Home\slibrary:\sopened\s:15 sleep:0.5 shot:library-from-marker"
# A marker click on a Library that stayed open ends in a reopen timeout, so a failed walk is first
# judged by the captures and reported as a missed close when that is what they show.
walk_status=0
play home-question-reload "$reload_steps" || walk_status=$?
require_library_dismissed "$walk_status"
if [ "$walk_status" -ne 0 ]; then
    if [ "$library_close_evaluated" = yes ]; then
        fail "the reload walk failed with status $walk_status after the Library closed"
    fi
    fail "the reload walk failed with status $walk_status before the Library close was evaluated"
fi

reload_log="$reload_out/game.log"
require_text "$reload_log" "Home $quit_tick: loaded $save hash $quit_hash"
[ "$(first_leads "$reload_log")" = "$leads" ] || fail "the reload's leads are not $leads in $reload_log"
require_text "$reload_log" \
    "Home $quit_tick: LeadPicked { project: ProjectId(4), card: \"$picked\", by_default: false }"
# The quit save holds the answer of day 19, so that card does not open again.
refuse_text "$reload_log" 'proof-hall-failure'
require_text "$reload_log" \
    'Home 5521: EventAnswered { id: "fever-on-a-terrace", choice: "courier" }'
require_text "$reload_log" 'Home 5940: ProjectDone { project: ProjectId(4), job: AskQuestion }'
# Only the board's proved line opens the Library on the proved card, so the first page also proves
# that the board shows that line.
pages=$(library_pages "$reload_log")
[ "$pages" = "$picked $first_classic" ] ||
    fail "the Library opened on '$pages', expected '$picked $first_classic' in $reload_log"
require_line "$reload_log" "Home link: $picked_url\$"
refuse_text "$reload_log" 'panicked'
printf 'home-question-reload: same leads, %s picked and proved, Library from the board and the marker\n' \
    "$picked"

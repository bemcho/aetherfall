#!/bin/sh
# M22 news sources walk (R113, M22 Task 9 Step 1). pwq verify supplies the playtest binaries.
# A new Month opens on one staged cache of World and European feeds. The walk changes "Science news
# sources" on the Settings Game tab from World to Europe and then to Both, and after each change
# reopens the panel, scrolls to its credits and closes it. It fails if anything is fetched.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
af_news="$tree/target/playtest/af-news"
out="$tree/target/playtest/walk-home-news-europe"
# The walker sets XDG_DATA_HOME to $out/data. The cache lies beside the default Home save there
# (news.rs default_cache_path), and the chosen set is stored in the settings file.
cache="$out/data/aetherfall/home/news-cache.ron"
settings="$out/data/aetherfall/settings.txt"
log="$out/game.log"

# M22 Task 9 names physorg-engineering, a feed the owner removed on 2026-12-14 (feeds.ron).
# physorg-materials stands in: a World-only Phys.org category feed with the same credit.
fixtures=crates/af_news/tests/fixtures
set -- "$fixtures/physorg-materials.xml" "$fixtures/arxiv-quant-ph.xml" \
    "$fixtures/eso-press.xml" "$fixtures/horizon.xml" "$fixtures/cordis.xml" "$fixtures/jrc.xml"
# What each set shows of that cache under select.rs, at most two rows a field: World two Phys.org
# and two arXiv rows; Europe two arXiv and six European rows; Both swaps one JRC row for Phys.org.
digests='4 rows (2 fields), age 0 days, quiet
8 rows (6 fields), age 0 days
8 rows (6 fields), age 0 days'
source_sets='world
europe
both'

# Screen points at 1280x720, as X:Y, derived from the layout code. To confirm on the first queued
# run. The news panel is 600 px wide and 40% of the window high, 16 px above its bottom edge
# (news_panel.rs panel_node): x 340-940, y 416-704.
tree_wall=930:400       # table.ron TreeWall's footprint at the opening camera, as in walk_home_question.sh
news_button=501:75      # news_panel.rs spawn_slot: the title row's left button, x 406-597, y 53-97
panel_close=874:451     # news_panel.rs spawn_panel: the fixed title row's last node, x 833-916, y 429-473
panel_column=640:584    # news_panel.rs NewsScroll: the scrolling column, x 353-927, y 477-691
pause_settings=640:386  # pause.rs MENU: the second row, y 364-408 in skeleton-pause.png
# gt_settings screen.rs: Settings always opens on Display, whose panel is y 170-550; the Game tab's
# panel is y 68-652, its rows and buttons each 78 px clear of their column's ends (scroll_clearance).
game_tab=797:204        # spawn_tabs: the fifth tab, x 765-830, y 187-221 on the Display page
next_source=876:232     # spawn_row: the first row's right arrow, x 864-889, y 219-245
apply=640:483           # spawn_scrollable_rows: the full-width button, y 461-505

# Wheel notches of 40 px (news_panel.rs SCROLL_LINE_PX): past the end of the digest, where the
# scroll stops at the footer.
scroll_to_credits=-30

fail() {
    printf 'home-news-europe: %s\n' "$*" >&2
    exit 1
}

# Fails the walk unless the game log has a line containing the fixed text $1.
require_text() {
    grep -Fq -- "$1" "$log" || fail "no line containing $1 in $log"
}

# Fails the walk if the game log has a line containing the fixed text $1.
refuse_text() {
    if grep -Fq -- "$1" "$log"; then
        fail "a line containing $1 in $log"
    fi
}

# What follows the fixed prefix $1 in each game log line that has it, in order.
logged() {
    sed -n "s|^.*$1||p" "$log"
}

# The steps from Home with no news panel to the Settings Game tab. The Settings row is clicked: the
# pointer may rest on another row of the Pause menu, where the arrow keys and hovering would compete.
open_game_tab() {
    printf '%s' "key:Escape:0.1 sleep:0.5 at:$pause_settings drag:1:0:0:0.1 sleep:0.5" \
        " at:$game_tab drag:1:0:0:0.1 sleep:0.5"
}

# The steps that choose the next source set, $1, on the Game tab, apply it and return to Home.
# Escape leaves Settings for the Pause menu, and a second one resumes Home.
apply_next_set() {
    printf '%s' "at:$next_source drag:1:0:0:0.1 sleep:0.5 shot:settings-$1" \
        " at:$apply drag:1:0:0:0.1 waitlog:Home\\snews:\\ssource\\sset\\s$1\$:15 sleep:0.5" \
        " key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5"
}

# The steps that reopen the panel on the set $1, scroll to its credits and close it.
read_panel() {
    printf '%s' "at:$news_button drag:1:0:0:0.1 waitlog:Home\\snews:\\sshown\\s:15 sleep:0.5 shot:$1" \
        " at:$panel_column scroll:$scroll_to_credits sleep:0.5 shot:$1-credits-close" \
        " at:$panel_close drag:1:0:0:0.1 sleep:0.5 shot:$1-closed"
}

[ -x "$af_news" ] || fail "missing executable $af_news"
rm -rf -- "$out/data"
rm -f -- "$log" "$out/frames.csv" "$out"/home-news-europe-*.png
"$af_news" stage --out "$cache" "$@" || fail "af-news stage failed"

# Home opens the World panel as it is entered, and logs it before the start card. Escape closes it,
# so the next Escape reaches the Pause menu.
steps='waitlog:Home\snews:\sshown\s:60 waitlog:Home\s0:\sPromptOpened\(StartCard\):15'
steps="$steps sleep:2 key:Return:0.1 sleep:1 at:$tree_wall drag:1:0:0:0.1 sleep:0.5"
steps="$steps key:Escape:0.1 sleep:0.5"
steps="$steps $(open_game_tab) shot:settings-world $(apply_next_set europe) $(read_panel europe)"
steps="$steps $(open_game_tab) $(apply_next_set both) $(read_panel both)"

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-news-europe -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home ready' -f -i "$steps" -- \
    --home --new --agent-playtest --no-sound

require_text 'Home news: no fetch under --agent-playtest'
refuse_text 'Home news: fetch'
refuse_text 'Home news: cache unreadable'
refuse_text 'panicked'
[ "$(logged 'Home news: source set ')" = "$source_sets" ] ||
    fail "the source sets are not world, europe, both in $log"
[ "$(logged 'Home news: shown ')" = "$digests" ] ||
    fail "the panels shown are not the World, Europe and Both digests in $log"
grep -Fxq 'game.source_set = both' "$settings" || fail "no stored source set both in $settings"
printf 'home-news-europe: World, Europe and Both digests shown, both stored, nothing fetched\n'

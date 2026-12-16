#!/bin/sh
# M22 news digest walk (R113, M22 Task 9 Step 1). pwq verify supplies the playtest binaries.
# A new Month opens on a staged World digest: the panel opens by itself on the first Home visit,
# closes on Escape, reopens from its button, follows a Phys.org link (an agent playtest only logs
# it), closes on Close and goes away with the switch. The walk fails if anything is fetched.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
af_news="$tree/target/playtest/af-news"
out="$tree/target/playtest/walk-home-news"
# The walker sets XDG_DATA_HOME to $out/data, and the cache lies beside the default Home save
# there (news.rs default_cache_path).
cache="$out/data/aetherfall/home/news-cache.ron"
log="$out/game.log"

# The seven World feeds of crates/af_news/tests/walk_fixtures.rs, which pins their digest at 8 rows
# over 6 fields. Without Hacker News no row would be Engineering or Computation.
fixtures=crates/af_news/tests/fixtures
set -- "$fixtures/physorg-materials.xml" "$fixtures/physorg-physics.xml" \
    "$fixtures/physorg-biology.xml" "$fixtures/physorg-space.xml" \
    "$fixtures/arxiv-quant-ph.xml" "$fixtures/nasa-science.xml" "$fixtures/hackernews.xml"
digest='8 rows (6 fields), age 0 days'
# The digest's third row and its first from Phys.org, after Hacker News (ENG) and arXiv (PHY): the
# newest day in Field order (select.rs row_key).
physorg_link=https://phys.org/news/2026-12-fixture-18.html

# Screen points at 1280x720, as X:Y, derived from the layout code and checked against the shots of
# the first queued run. The news panel is 600 px wide and 40% of the window high, 16 px above its
# bottom edge (news_panel.rs panel_node): x 340-940, y 416-704.
tree_wall=930:400       # table.ron TreeWall's footprint at the opening camera, as in walk_home_question.sh
news_button=501:75      # news_panel.rs spawn_slot: the title row's left button, x 406-597, y 53-97
news_switch=739:75      # news_panel.rs spawn_slot: the title row's right button, x 605-874, y 53-97
panel_close=874:451     # news_panel.rs spawn_panel: the fixed title row's last node, x 833-916, y 429-473
panel_column=640:584    # news_panel.rs NewsScroll: the scrolling column, x 353-927, y 477-691
physorg_open=640:588    # news_panel.rs spawn_row: the third row's full-width Open, y 566-610 after scroll_to_physorg

# Wheel notches of 80 px: winit reads an X11 notch's press and its release as a line each, and a line
# is 40 px (news_panel.rs SCROLL_LINE_PX). The 44 px Open buttons start at y 522 and 633 unscrolled,
# the second row being 18 px taller for its arXiv sentence, and then every 93 px: the third is at
# y 726-770. Two notches bring that whole row into the column, its Open 81 px clear of the bottom;
# thirty pass the end of the digest, where the scroll stops at the footer.
scroll_to_physorg=-2
scroll_to_credits=-30

fail() {
    printf 'home-news: %s\n' "$*" >&2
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

[ -x "$af_news" ] || fail "missing executable $af_news"
rm -rf -- "$out/data"
rm -f -- "$log" "$out/frames.csv" "$out"/home-news-*.png
"$af_news" stage --out "$cache" "$@" || fail "af-news stage failed"

# Home opens the panel as it is entered, behind the start card, and logs it before the card. The
# click on the tree wall opens the wall's own panel, so the shots show both.
steps='waitlog:Home\snews:\sshown\s:60 waitlog:Home\s0:\sPromptOpened\(StartCard\):15'
steps="$steps sleep:2 shot:start key:Return:0.1 sleep:1"
steps="$steps at:$tree_wall drag:1:0:0:0.1 sleep:0.5 shot:panel"
steps="$steps key:Escape:0.1 sleep:0.5 shot:closed"
steps="$steps at:$news_button drag:1:0:0:0.1 waitlog:Home\snews:\sshown\s:15 sleep:0.5 shot:reopened"
steps="$steps at:$panel_column scroll:$scroll_to_physorg sleep:0.5 shot:physorg-row"
steps="$steps at:$physorg_open drag:1:0:0:0.1 waitlog:Home\slink:\s:15"
steps="$steps at:$panel_column scroll:$scroll_to_credits sleep:0.5 shot:world-credits"
steps="$steps at:$panel_close drag:1:0:0:0.1 sleep:0.5"
steps="$steps at:$news_switch drag:1:0:0:0.1 waitlog:Home\snews:\sswitched\soff\$:15 sleep:0.5 shot:off"

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-news -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home ready' -f -i "$steps" -- \
    --home --new --agent-playtest --no-sound

require_text 'Home news: source set world'
require_text 'Home news: no fetch under --agent-playtest'
refuse_text 'Home news: fetch'
refuse_text 'Home news: cache unreadable'
refuse_text 'panicked'
[ "$(logged 'Home news: shown ')" = "$digest
$digest" ] || fail "the panel did not show '$digest' exactly twice in $log"
[ "$(logged 'Home link: ')" = "$physorg_link" ] ||
    fail "the one link followed is not $physorg_link in $log"
require_text 'Home news: switched off'
printf 'home-news: %s shown twice, %s followed, switched off, nothing fetched\n' \
    "$digest" "$physorg_link"

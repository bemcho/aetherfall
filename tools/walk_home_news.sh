#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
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

# At 1280x720 the 720x288 panel spans x 280-1000, y 378-666 above the live hint.
# Dismiss the digest before picking the wall behind it.
tree_wall=930:400       # TreeWall behind the digest
wall_close=280:147      # Restore the News controls after dismissing the digest.
news_button=501:75      # news_panel.rs spawn_slot: the title row's left button, x 406-597, y 53-97
news_switch=739:75      # news_panel.rs spawn_slot: the title row's right button, x 605-874, y 53-97
panel_close=934:425     # Close spans about x 892-975, y 403-447
panel_column=640:552    # NewsScroll spans x 281-999, y 447-641
physorg_open=918:568    # third card's Open, x 877-958, centred near y 728 before scrolling

# X11 sends two lines per notch at 40 px per line. Two notches lift the third card
# by 160 px. Twenty exceed the full digest's scroll limit and stop at the footer.
scroll_to_physorg=-2
scroll_to_credits=-20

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
steps="$steps shot:panel"
steps="$steps key:Escape:0.1 sleep:0.5 shot:closed"
steps="$steps at:$tree_wall drag:1:0:0:0.1 sleep:0.5"
steps="$steps at:$wall_close drag:1:0:0:0.1 sleep:0.5"
steps="$steps at:$news_button drag:1:0:0:0.1 waitlog:Home\snews:\sshown\s:15 sleep:0.5 shot:reopened"
steps="$steps at:$panel_column scroll:$scroll_to_physorg sleep:0.5 shot:physorg-row"
steps="$steps at:$physorg_open drag:1:0:0:0.1 waitlog:Home\slink:\s:15"
steps="$steps at:$panel_column scroll:$scroll_to_credits sleep:0.5 shot:world-credits"
steps="$steps at:$panel_close drag:1:0:0:0.1 sleep:0.5"
steps="$steps at:$news_switch drag:1:0:0:0.1 waitlog:Home\snews:\sswitched\soff\$:15 sleep:0.5 shot:off"

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-news -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' -f -i "$steps" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --new --agent-playtest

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

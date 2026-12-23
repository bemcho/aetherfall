#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
. "$(dirname "$0")/walk_home_news.sh"
# M22 news sources walk (R113, M22 Task 9 Step 1). pwq verify supplies the playtest binaries.
# A new Month opens on one staged cache of World and European feeds. The walk changes "Science news
# sources" on the Settings Game tab from World to Europe and then to Both, and after each change
# reopens the panel, scrolls to its credits and closes it. It fails if anything is fetched.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
check_tree_wall_shots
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

# UI controls at 1280x720. The digest spans x 280-1000, y 378-666; Escape dismisses it before the Tree
# wall pick (home_world_pick.sh).
wall_close=280:147      # Restore the News controls after dismissing the digest.
news_button=501:75      # news_panel.rs spawn_slot: the title row's left button, x 406-597, y 53-97
panel_close=934:425     # Close spans about x 892-975, y 403-447
panel_column=640:552    # NewsScroll spans x 281-999, y 447-641
# The Pause menu is centred in the window (gt_settings dialog.rs). From its top edge: border 1, padding
# 24, the title 30, gap 22, then five rows of 44 with gaps of 12 (268), and the lower edge's 25. That is
# 370 px, so it starts 185 above the middle. Settings, the fourth row, is centred 77 + 3 * 56 + 22 = 267
# below the top edge: 82 px below the middle, 360 + 82 = 442.
pause_settings=640:442
# The Settings window, measured at 1280x720 in pictures of these very clicks. It opens on Display and
# keeps its top edge and its tabs in place on every page.
game_tab=790:48         # the fifth tab, x 758-822, y 32-64
# The rows of a page are 50 px apart from 107, where the first row's right arrow was measured at
# x 856-881, y 94-119. "Science news sources" has this many rows above it on the Game tab; its
# place is computed and not seen.
rows_above_sources=6
next_source=868:$((107 + 50 * rows_above_sources))

# X11 sends two 40 px lines per notch. Twenty notches exceed both scroll limits.
scroll_to_credits=-20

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

# The keys from the sources row to Apply: up past the rows above it wraps to Back, the last row,
# and reaches Apply above that. That holds however many rows stand below. The resting pointer takes
# no selection from the keys: only a move does.
apply_from_sources_row() {
    local press
    for ((press = 0; press < rows_above_sources + 2; press++)); do
        printf ' key:Up:0.1 sleep:0.2'
    done
    printf ' key:Return:0.1'
}

# The steps that choose the next source set, $1, on the Game tab, apply it and return to Home. The
# click on the arrow also selects its row, from which the keys reach Apply.
# Escape leaves Settings for the Pause menu, and a second one resumes Home.
apply_next_set() {
    printf '%s' "at:$next_source drag:1:0:0:0.1 sleep:0.5 shot:settings-$1" \
        "$(apply_from_sources_row) waitlog:Home\\snews:\\ssource\\sset\\s$1\$:15 sleep:0.5" \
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
# SMAA, stored by the walk itself, so the default does not matter: under TAA no two captures of
# one view are alike. Gardens Off: Ultra, the default, plants over the Table, where the walk clicks
# the Tree wall and counts the board's ink.
mkdir -p -- "$(dirname -- "$settings")"
printf '%s\n' 'game.gfx_aa = smaa' 'game.gardens = off' > "$settings"
"$af_news" stage --out "$cache" "$@" || fail "af-news stage failed"

# Home opens the World panel as it is entered, and logs it before the start card. Escape closes it,
# so the next Escape reaches the Pause menu.
steps='waitlog:Home\snews:\sshown\s:60 waitlog:Home\s0:\sPromptOpened\(StartCard\):15'
steps="$steps sleep:2 key:Return:0.1 sleep:1"
steps="$steps key:Escape:0.1 sleep:0.5 shot:wall-closed"
steps="$steps $(tree_wall_pick_steps) sleep:0.5 shot:tree-wall"
steps="$steps at:$wall_close drag:1:0:0:0.1 sleep:0.5 shot:after-wall-closed"
steps="$steps $(open_game_tab) shot:settings-world $(apply_next_set europe) $(read_panel europe)"
steps="$steps $(open_game_tab) $(apply_next_set both) $(read_panel both)"

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-news-europe -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' -i "$steps" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --new --agent-playtest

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

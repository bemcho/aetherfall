#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "${BASH_SOURCE[0]}")/home_world_pick.sh"
# Shared with the Europe and question walks. TreeWallOpen has no log event.
# steps.py waits for capture.sh to succeed before sending the next input.
# Keep the selected X11 helpers and check the fresh PNG inside that boundary.
check_tree_wall_shots() {
    local helpers
    helpers=$(python3 "$(dirname "$walk")/x11_tools.py")
    wall_helpers=$(mktemp -d)
    trap 'rm -rf -- "$wall_helpers"' EXIT
    ln -s "$helpers/xinput.py" "$wall_helpers/xinput.py"
    export HOME_WALK_CAPTURE="$helpers/capture.sh" HOME_WALK_TREE_WALL_PICK="$world_tree_wall"
    cat > "$wall_helpers/capture.sh" <<'CAPTURE'
#!/usr/bin/env bash
set -eu
"$HOME_WALK_CAPTURE" "$@"
shot=${!#}
case ${shot##*/} in
    *-tree-wall.png|home-question-fund-funded.png) expected=open ;;
    home-question-fund-leads.png) expected=behind-trial ;;
    *-wall-closed.png|home-news-closed.png|home-question-fund-day16.png|home-question-reload-trial.png) expected=closed ;;
    *) exit 0 ;;
esac
python3 - "$shot" "$expected" <<'PY'
import os
import sys
from pathlib import Path
from PIL import Image

path, expected = sys.argv[1:]
image = Image.open(path).convert("L")
if image.size != (1280, 720):
    sys.exit(f"tree wall: expected 1280x720, got {image.size} in {path}")

# At 1280x720 the open title has about 267/168/333 bright pixels and Close 168.
# The Trial covers the title from x=160 onward. The first letters of
# "The tree wall" remain visible over the otherwise empty Docket margin.
def ink(left, right):
    histogram = image.crop((left, 134, right, 161)).histogram()
    return sum(histogram[155:])

title = ink(78, 121), ink(127, 155), ink(170, 226)
close = ink(254, 306)
# hide_news_controls restores the slate switch when the wall goes away.
# Expect about 4800 dark background and 800 bright text pixels.
# With no digest (question), the switch is centred without the News button.
x = 530 if Path(path).name.startswith("home-question-") else 629
switch = image.crop((x, 62, x + 220, 89)).histogram()
slate, label = sum(switch[:90]), sum(switch[155:])
if expected == "closed":
    ok = max(title[:2]) < 30 and slate > 4000 and 450 < label < 1300
else:
    ok = 160 < title[0] < 380 and 80 < title[1] < 250
    if expected == "open":
        ok = ok and 220 < title[2] < 470 and 90 < close < 260
if not ok:
    sys.exit(f"tree wall: expected {expected} in {path}, check pick {os.environ['HOME_WALK_TREE_WALL_PICK']}, Close 280:147 or reload "
             f"(title ink {title}, Close {close}, News switch slate/ink {slate}/{label})")
PY
CAPTURE
    chmod +x "$wall_helpers/capture.sh"
    export X11_APP_SCREENSHOT="$wall_helpers"
}

[[ ${BASH_SOURCE[0]} == "$0" ]] || return 0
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
check_tree_wall_shots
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

# UI controls at 1280x720. The digest spans x 280-1000, y 378-666; Escape dismisses it before the Tree
# wall pick (home_world_pick.sh).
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
# SMAA, stored by the walk itself, so the default does not matter: under TAA no two captures of
# one view are alike. Gardens Off: Ultra, the default, plants over the Table, where the walk clicks
# the Tree wall and counts the board's ink.
mkdir -p -- "$out/data/aetherfall"
printf '%s\n' 'game.gfx_aa = smaa' 'game.gardens = off' > "$out/data/aetherfall/settings.txt"
"$af_news" stage --out "$cache" "$@" || fail "af-news stage failed"

# Home opens the panel as it is entered, behind the start card, and logs it before the card. The
# wall must open and close after Escape before the News button can be used.
steps='waitlog:Home\snews:\sshown\s:60 waitlog:Home\s0:\sPromptOpened\(StartCard\):15'
steps="$steps sleep:2 shot:start key:Return:0.1 sleep:1"
steps="$steps shot:panel"
steps="$steps key:Escape:0.1 sleep:0.5 shot:closed"
steps="$steps $(tree_wall_pick_steps) sleep:0.5 shot:tree-wall"
steps="$steps at:$wall_close drag:1:0:0:0.1 sleep:0.5 shot:after-wall-closed"
steps="$steps at:$news_button drag:1:0:0:0.1 waitlog:Home\snews:\sshown\s:15 sleep:0.5 shot:reopened"
steps="$steps at:$panel_column scroll:$scroll_to_physorg sleep:0.5 shot:physorg-row"
steps="$steps at:$physorg_open drag:1:0:0:0.1 waitlog:Home\slink:\s:15"
steps="$steps at:$panel_column scroll:$scroll_to_credits sleep:0.5 shot:world-credits"
steps="$steps at:$panel_close drag:1:0:0:0.1 sleep:0.5"
steps="$steps at:$news_switch drag:1:0:0:0.1 waitlog:Home\snews:\sswitched\soff\$:15 sleep:0.5 shot:off"

ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-news -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home shown after' -i "$steps" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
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

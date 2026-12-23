#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# M11 board walk (R051, M11 Task 12). pwq verify supplies the playtest binary.
# Replays the staged save board_day8.log and shoots the HUD on day 8, the alert Tab flies to,
# the Watch Stair with V held, the Table again once V is released, and the Aether panel dragged by
# its header over a camera that stays put, then minimized, restored, hidden and brought back.
set -eu
export LC_ALL=C

tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
out="$tree/target/playtest/walk-home-board"
save=data/home/saves/board_day8.log
if [ ! -s "$save" ]; then
    printf 'home-board: missing or empty staged save: %s\n' "$save" >&2
    exit 1
fi

# The walker gives the game a private XDG_DATA_HOME at $out/data.
rm -f -- "$out/data/aetherfall/settings.txt" "$out/game.log" "$out/frames.csv" \
    "$out/home-board-hud_day8.png" "$out/home-board-tab_alert.png" \
    "$out/home-board-watch_stair.png" "$out/home-board-back_on_table.png" \
    "$out/home-board-board-window-dragged.png" \
    "$out/home-board-board-window-minimized.png" \
    "$out/home-board-board-window-hidden.png" \
    "$out/home-board-board-window-restored.png"
# SMAA, stored by the walk itself, so the default does not matter: under TAA no two captures of
# one view are alike. Gardens Off: Ultra, the default, plants leaves behind the shelf label that
# is compared byte for byte.
mkdir -p -- "$out/data/aetherfall"
walk_settings 'game.gfx_aa = smaa' 'game.gardens = off' > "$out/data/aetherfall/settings.txt"

# board_day8.log has no .hashes beside it, so the replay never pauses: after its last command the
# clock runs on. At --speed 8 a Home day takes 7.5 s. The shelf placed on day 1 is built at the
# dawn of day 5; the day-8 shot waits for the dawn of day 8 and then 4 s more, into the Commons
# the save was staged at (tick 1800). No card is open on day 8 (the first one, the Tender card,
# opens at the dawn of day 11), so no Escape is pressed: on a bare Table it would open Pause.
steps='waitlog:Home\s[0-9]+:\sShelfBuilt:90'
steps="$steps waitlog:Home\s[0-9]+:\sDayBegan\s.\sday:\s8\s:60 sleep:4 shot:hud_day8"
steps="$steps key:Tab:0.1 sleep:1 shot:tab_alert"
steps="$steps down:v sleep:1.5 shot:watch_stair up:v sleep:1.5 shot:back_on_table"
# hud.rs spawn_purse: the Aether row is the panel's header, x 33-219, y 28-42.
aether_header=80:35
steps="$steps at:$aether_header sleep:0.2 drag:1:200:100:0.6 sleep:0.5 shot:board-window-dragged"
# ui_toggle/windows.rs: the buttons hang beside the dragged panel's top right corner, 436, 116. Each
# is 44 px wide, Restore takes Minimize's place, and the chip stands in the tray at 220, 660. The
# sleeps are short: the Tender card opens over the panel at the dawn of day 11.
aether_minimize=469:139
aether_hide=525:139
aether_chip=255:682
click='drag:1:0:0:0.1 sleep:0.4'
steps="$steps at:$aether_minimize $click shot:board-window-minimized"
steps="$steps at:$aether_minimize $click at:$aether_hide $click shot:board-window-hidden"
steps="$steps at:$aether_chip $click shot:board-window-restored"

ROADSIDE_WALK_OUT= WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
    "$walk" -t home-board -c "$tree" -b target/playtest/aetherfall -S 1280x720 \
    -r 'Home ready' -i "$steps" "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home-replay "$save" --speed 8

log="$out/game.log"

# Fails the walk unless a game.log line matches the extended regex $1, naming the regex.
require_line() {
    if ! grep -Eq -- "$1" "$log"; then
        printf 'home-board: no line matching %s in %s\n' "$1" "$log" >&2
        exit 1
    fi
}

require_line 'Home [0-9]+: ShelfBuilt'
# The alert's log line names its kind as AlertKind::name() does (hud_alerts.rs collect_alerts).
require_line 'Home alert shelf_built: '
require_line 'Home watch stair on'
require_line 'Home watch stair off'
# The panel's corner starts at 16, 16; the pointer may end a few pixels off the step's 200 by 100.
require_line 'Home window aether moved to 2[01][0-9](\.[0-9]+)?, 1[12][0-9](\.[0-9]+)?'
# One line for each press, so a lost click fails the walk.
require_line 'Home window aether minimized$'
require_line 'Home window aether restored$'
require_line 'Home window aether hidden$'
require_line 'Home window aether shown$'

# Table labels are placed by the camera, so the shelf's label holds its pixels only if it held still.
python3 - "$out/home-board-back_on_table.png" "$out/home-board-board-window-dragged.png" <<'PY'
import sys

from PIL import Image

GARDEN_SHELF_LABEL = (598, 274, 682, 292)

before, after = (Image.open(path).convert("RGB").crop(GARDEN_SHELF_LABEL) for path in sys.argv[1:])
if len(before.getcolors(maxcolors=before.width * before.height)) < 8:
    raise SystemExit("home-board: no Garden shelf label where the camera check reads it")
if before.tobytes() != after.tobytes():
    raise SystemExit("home-board: the camera moved while the Aether panel was dragged")
PY
printf 'home-board: the Aether panel moved by its header and the camera did not\n'
printf 'home-board: the Aether panel minimized, restored, hidden and shown again\n'
printf 'home-board: ShelfBuilt event and alert, Watch Stair on and off\n'

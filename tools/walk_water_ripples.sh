#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# Water ripple walk: live Home at 1920x1080, windows and names hidden, the canal far (the opening
# distance) and near (40 m) and the lip with its falls, each also as the Rock City view (F3) shows
# it from the same camera. The near canal is shot three times about half a second apart, so motion
# runs: --reduce-motion, which holds the flow, is left out. pwq verify supplies the playtest binary
# and runs this walk in a group of its own.
# The walk takes the two water shaders as they stand in the tree and names their SHA-256. For
# pictures of another version of a shader, patch a throwaway tree and walk that: the prepass shader
# is compiled into the game, so the binary must be built from that tree.
# WATER_WALK_HOME_LOOK=both walks twice, with game.gfx_home_look stored on and off. Unset, the walk
# stores no such setting.
# The pictures are judged by eye. The walk proves only that each is there, fresh and not blank, that
# no two pictures of one view are the same, and that the water moved between the three near ones.
set -eu
export LC_ALL=C
. "$(dirname "$0")/walk_flags.sh"
walk_omit_flag --reduce-motion

fail() {
    printf 'water-ripples: %s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'the water walk takes no arguments'
case ${WATER_WALK_HOME_LOOK:-} in
    '') looks=(as-is) ;;
    both) looks=(on off) ;;
    *) fail "WATER_WALK_HOME_LOOK is 'both' or unset, not '$WATER_WALK_HOME_LOOK'" ;;
esac
tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
# An ungrouped walker would add a --continue and a save of its own.
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -n "${PWQ_OUT:-}" ] || fail 'run this walk grouped, through pwq verify'
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
# Noon of day 8 (tick 1800) with no prompt open. It loads paused.
fixture="$tree/data/home/saves/board_day8.ron"
digest=43696610d6c33818

# One line per water shader, as sha256sum writes it.
hash_shaders() {
    (cd "$tree/assets/shaders" && sha256sum city_flow.wesl city_flow_prepass.wesl) ||
        fail "a water shader is missing from $tree/assets/shaders"
}
shader_hashes=$(hash_shaders)
while read -r sha name; do
    printf 'water-ripples: shader assets/shaders/%s sha256 %s\n' "$name" "$sha"
done <<<"$shader_hashes"
echo 'water-ripples: the hashes are of the files in this tree; the game holds the prepass shader it was built with'

if ! grep -rqw gfx_home_look "$tree/crates"; then
    [ -z "${WATER_WALK_HOME_LOOK:-}" ] || fail 'this tree has no game.gfx_home_look to switch'
    printf '%s\n' 'water-ripples: live Home has no golden light in this tree yet (game.gfx_home_look)'
fi

# Waits for a whole game line. A step cannot hold a space.
wait_for() {
    steps+=" waitlog:(?:^|:\s)${1// /\\s}\$:60"
}

# F3 keeps the camera. The clock stands, so both views stay at the save's tick.
show_view() {
    steps+=' key:F3:0.2'
    wait_for "Home view: $1 at tick 1800 hash $digest"
    steps+=' sleep:2'
}

shoot_once() {
    steps+=" shot:$1"
}

shoot_in_motion() {
    steps+=" shot:$1-1 sleep:0.5 shot:$1-2 sleep:0.5 shot:$1-3"
}

# $1 shoots the camera's place, $2 names it: once in live Home and once in the Rock City view.
in_both_views() {
    "$1" "$2"
    show_view 'Rock City'
    "$1" "rock-$2"
    show_view 'live Home'
}

steps=''
wait_for "Home view: live Home at tick 1800 hash $digest"
wait_for 'Home: new city ready'
steps+=' at:960:540 key:F1:0.2'
wait_for 'Home windows: Hidden'
steps+=' key:L:0.2'
wait_for 'City names: Hidden'
# Far: the opening, 970 m.
steps+=' sleep:2'
in_both_views shoot_once canal-far
# Near: the building walk's canal stop, 40 m.
steps+=' key:KP_5:0.2'
wait_for 'Home arrived canal yaw=0 pitch=30 x=185 y=165 distance=40'
steps+=' sleep:2'
in_both_views shoot_in_motion canal-near
# The lip has no camera stop. From the canal stop: 14 notches out (764 m), a middle drag that takes
# the focus from (185, 165) to (222, 281), the lip between the two sheets (0.001 of the distance a
# pixel), and 10 notches in (93 m), still looking north at 30 degrees, so the falls face the camera.
steps+=' at:960:540 scroll:-14 sleep:1 drag:2:-48:-152:1 at:960:540 scroll:10 sleep:2'
in_both_views shoot_once lip

# One launch on its own copy of the saved Month.
visit() {
    local look=$1 tag=water-ripples golden_light='' out save
    [ "$look" = as-is ] || tag="water-ripples-look-$look"
    out="$tree/target/playtest/walk-$tag"
    save="$out/scratch/board_day8.ron"
    mkdir -p -- "$out/scratch" "$out/data/aetherfall"
    rm -f -- "$out/game.log" "$out/shader.sha256" "$out/$tag"-*.png
    cp -- "$fixture" "$save"
    # The walk stores SMAA itself, so the default does not matter: TAA moves the picture a little
    # every frame, so still water would pass as rippling.
    # With vsync off a picture of moving water can hold two frames, split by a line across the window.
    # Gardens Off: Ultra, the default, plants swaying leaves, so still water would pass as rippling.
    walk_settings 'display.mode = windowed' 'display.size = 1920x1080' 'display.vsync = on' 'game.gfx_aa = smaa' \
        'game.gardens = off' >"$out/data/aetherfall/settings.txt"
    if [ "$look" != as-is ]; then
        printf 'game.gfx_home_look = %s\n' "$look" >>"$out/data/aetherfall/settings.txt"
        golden_light=$look
    fi
    : >"$out/.walk-start"
    ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1920x1080 -T 600 \
        -r 'Home shown after' -i "$steps" \
        -- "${walk_still_flags[@]}" --home --continue --home-save "$save" || fail 'Dark Factory walk failed'
    printf '%s\n' "$shader_hashes" >"$out/shader.sha256"
    check_evidence "$out" "$tag" "$golden_light"
}

check_evidence() {
    python3 -B - "$@" <<'PY' || fail "unexpected evidence in $1"
import itertools
import re
import sys
from pathlib import Path

from PIL import Image, ImageChops

SIZE = (1920, 1080)
# A rectangle of water alone at the canal stop: clear of the bridge, the banks and the residents,
# so only the flow changes it.
WATER_AT_CANAL_STOP = (630, 255, 930, 600)
MOVED_PIXELS_MIN = 0.01
# A loading cover or an empty window has fewer colours than this; a view of the city has thousands.
COLOURS_MIN = 256
VIEWS = ("", "rock-")
NEAR = ("canal-near-1", "canal-near-2", "canal-near-3")
SHOTS = ("canal-far", *NEAR, "lip")


def check_log(out, golden_light):
    log = out / "game.log"
    text = log.read_text(errors="replace")
    bad = re.search(r"(?-i:\bERROR\b)|panicked at", text)
    if bad:
        sys.exit(f"{log}: unexpected {bad[0]}")
    if not re.search(r"(?:^|: )Agent playtest quit shortcut: F12$", text, re.M):
        sys.exit(f"{log}: missing F12 quit contract")
    if golden_light and not re.search(rf"(?:^|: )Home golden light: {golden_light.title()}$", text, re.M):
        sys.exit(f"{out}: the game did not read the setting {golden_light}")


def picture(out, tag, shot, start):
    path = out / f"{tag}-{shot}.png"
    if not path.is_file():
        sys.exit(f"Missing picture {path}")
    if path.stat().st_mtime_ns < start:
        sys.exit(f"Stale picture {path}")
    with Image.open(path, formats=("PNG",)) as image:
        if image.size != SIZE:
            sys.exit(f"Wrong picture size at {path}")
        rgb = image.convert("RGB")
    if rgb.getcolors(COLOURS_MIN - 1) is not None:
        sys.exit(f"Blank picture at {path}")
    return rgb


def moved_share(before, after):
    difference = ImageChops.difference(before.crop(WATER_AT_CANAL_STOP), after.crop(WATER_AT_CANAL_STOP))
    red, green, blue = difference.split()
    largest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    return 1 - largest.histogram()[0] / (largest.width * largest.height)


def check_view(out, tag, view, start):
    pictures = {shot: picture(out, tag, view + shot, start) for shot in SHOTS}
    for (first, one), (second, other) in itertools.combinations(pictures.items(), 2):
        if one == other:
            sys.exit(f"{out}: repeated picture, {view}{second} is {view}{first}")
    for first, second in itertools.combinations(NEAR, 2):
        share = moved_share(pictures[first], pictures[second])
        print(f"water-ripples: {view}{first} to {view}{second}: {share:.0%} of the water changed")
        if share < MOVED_PIXELS_MIN:
            sys.exit(f"{out}: the water did not move between {view}{first} and {view}{second}")


out, tag, golden_light = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
start = (out / ".walk-start").stat().st_mtime_ns
check_log(out, golden_light)
for view in VIEWS:
    check_view(out, tag, view, start)
PY
}

for look in "${looks[@]}"; do
    visit "$look"
done

[ "$(hash_shaders)" = "$shader_hashes" ] || fail 'a water shader changed during the walk'
printf 'water-ripples: judge the pictures by eye in the walk-water-ripples* folders of %s (shader.sha256 there names the shaders). A lost drag passes unseen: the lip pictures must show the falls.\n' \
    "$tree/target/playtest"

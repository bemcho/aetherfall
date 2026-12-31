#!/usr/bin/env bash
# pwq speed -- walker_m04 walker   (fixed crowd for mesh comparisons)
# pwq speed -- walker_crowd        (moving residents for avoidance)
# pwq speed -- walker_4gb          (Minimum preset with Auto gardens)
# Same starting point and camera on the square, with active ragdoll on both rigs.
set -eu
export LC_ALL=C
here=$(cd "$(dirname "$0")" && pwd -P)
. "$here/speed.sh"
speed_require_the_card
. "$here/../walk_flags.sh"

graphics=('game.gardens = off')
case ${1:-surveyor} in
    surveyor|crowd|4gb)
        unset AETHERFALL_WALKER
        model=walk-trial://Tidewarden-Bevy.glb
        if [[ ${1:-surveyor} == crowd ]]; then
            walk_omit_flag --still-people
        elif [[ ${1:-surveyor} == 4gb ]]; then
            graphics=('game.gfx_memory = 4' 'game.gardens = auto')
        fi
        ;;
    m04) export AETHERFALL_WALKER=m04; model=figures://m04-moves.glb ;;
    *) speed_fail "Unknown walker: $1" ;;
esac
tag="speed-walker-${1:-surveyor}"
tree=$PWQ_TREE
out="$tree/target/playtest/walk-$tag"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
mkdir -p "$out/data/aetherfall"
rm -f -- "$out"/"$tag"-*.png "$out/game.log" "$out/frames.csv"
cp "$tree/data/home/saves/board_day8.ron" "$out/save.ron"
walk_settings 'display.mode = windowed' 'display.size = 1280x720' 'display.vsync = off' \
    "${graphics[@]}" 'game.steam = off' 'game.gfx_sun_shadows = off' >"$out/data/aetherfall/settings.txt"
# Keep a cold camera map build out of the walking samples.
steps='waitlog:Home\scamera\smap:\s[0-9]+\striangles:150'
steps+=' sleep:1 key:F1:0.2 waitlog:Home\swindows:\sHidden:10 key:L:0.2 waitlog:City\snames:\sHidden:10'
steps+=' key:g:0.2 at:604:270 sleep:3 shot:paving drag:1:0:0:0.2'
steps+=' waitlog:Walk\sfigure:\sactive\sragdoll\sready:30 sleep:6 shot:standing sleep:4 shot:still'
steps+=' down:w sleep:0.6 shot:walking sleep:4 shot:end up:w sleep:0.5'
trap speed_stop_card_log EXIT
speed_record_card "$out/card.csv"
ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 RUST_LOG='warn,aetherfall=info,gt_playtest=info,stone_range=debug,frame_cost=debug,walk_memory=debug' \
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 -T 300 -f \
    -r 'Home shown after' -i "$steps" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" \
    --home --continue --home-save "$out/save.ron" --agent-playtest
speed_stop_card_log
grep -Fq "Walk figure: $model," "$out/game.log" || speed_fail "Did not bind $model"
grep -Fq 'Walk figure: ClimbUp ready' "$out/game.log" || speed_fail 'Missing climb animation'
if [[ ${1:-surveyor} == 4gb ]]; then
    grep -Fq 'profile=Minimum' "$out/game.log" || speed_fail 'Wrong GPU preset'
    grep -Fq 'Home gardens: Auto fitted 4 GB' "$out/game.log" || speed_fail 'Expected Auto gardens'
    grep -Fq 'Walk on foot: the Weigh House is open' "$out/game.log" || speed_fail 'House did not load'
    if grep -E 'Home: city unavailable|panicked| ERROR ' "$out/game.log"; then
        speed_fail 'Loading or rendering failed'
    fi
    grep -E 'Walk textures: saved|graphics memory moment=(home-shown|quit)' "$out/game.log" || true
fi
PYTHONPATH="$here" python3 -B - "$out" "$tag" <<'PY'
from datetime import datetime
from pathlib import Path
import re
from statistics import median
import sys
from scene_figures import Scene, print_scene, read_trace
from frame_cost import joined_frames, print_costs, write_csv

folder, tag = Path(sys.argv[1]), sys.argv[2]
trace = read_trace(tag, folder)
frames = list(joined_frames(folder))
with (folder / "frame_cost.csv").open("w", newline="") as output:
    write_csv(frames, output)
# Match the timed system to the movement window, excluding startup and still frames.
updates = []
for line in (folder / "game.log").read_text().splitlines():
    match = re.search(r"Stone detail: (\d+) meshes in (\d+) ns", line)
    if match:
        updates.append((datetime.fromisoformat(line.split()[0]).timestamp(), int(match[1]), int(match[2])))
for start, stop in [('standing', 'still'), ('walking', 'end')]:
    first, last = [(folder / f'{tag}-{key}.png').stat().st_mtime for key in (start, stop)]
    scene = Scene(start, first + 0.25, last - 0.1)
    print_scene(tag, folder, trace, scene)
    print_costs(tag, frames, trace, scene)
    if start == 'walking':
        samples = [(meshes, ns) for t, meshes, ns in updates if scene.first_s <= t <= scene.last_s]
        if not samples:
            sys.exit(f"{tag}: no moving stone detail samples")
        meshes, times = zip(*samples)
        print(f"{tag}: stone detail median {median(times)/1000:.1f} us, "
              f"mean {sum(times)/len(times)/1000:.1f} us, {median(meshes):.0f} median meshes "
              f"over {len(samples)} updates")
PY

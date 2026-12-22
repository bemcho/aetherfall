#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# What Settings, Graphics, Render scale costs: the render scale walk's three slow turns over the
# main stair (tools/walk_render_scale.sh), live Home at 2560x1440 with vsync off, at 1x, 1.5x and
# 2x, with --trace-frames and no video. The median gpu_ms of each is printed for comparison and is
# not judged. A lightly loaded card clocks down and then needs more ms for the same work, so the
# clock during the move stands beside it, with the card's peak memory.
set -eu
export LC_ALL=C
speed_dir=$(cd "$(dirname "$0")" && pwd -P)
. "$speed_dir/speed.sh"
speed_require_the_card
. "$speed_dir/../walk_render_scale.sh"

speed_render_scale_figures() {
    PYTHONPATH="$speed_dir" python3 -B - "$out" "$tag" <<'PY'
import sys
from pathlib import Path

from scene_figures import Scene, print_scene, read_trace

# The end of each move trace: most of the three drags, with their pauses and stills, and the stop.
MOVE_SECONDS = 15

folder = Path(sys.argv[1])
label = f"speed render-scale: {sys.argv[2].split('.')[0]}"
trace = read_trace(label, folder)
print_scene(label, folder, trace, Scene("the move", trace.end_s - MOVE_SECONDS, trace.end_s))
PY
}

speed_render_scale_main() {
    [ "$#" -eq 0 ] || speed_fail 'the render scale measurement takes no arguments'
    local entry name scale image
    trap speed_stop_card_log EXIT
    render_scale_setup
    for entry in "${render_scale_moves[@]}"; do
        read -r name scale image <<<"$entry"
        prepare_move "speed-$name" "$scale"
        speed_record_card "$out/card.csv"
        play_move "$scale" "$image" -f
        speed_stop_card_log
        speed_render_scale_figures
    done
}

speed_render_scale_main "$@"

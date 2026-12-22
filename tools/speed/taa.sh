#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
# SMAA against TAA in the Rock City view: the TAA walk's three runs (tools/walk_taa.sh) up to the
# end of the owner's scene, at 2560x1440 with --trace-frames and no video. For that scene each run
# prints its median gpu_ms, the card's clock and the card's peak memory. None of the figures is
# judged. A lightly loaded card clocks down and then needs more ms for the same work, so read
# gpu_ms with the clock beside it.
set -eu
export LC_ALL=C
speed_dir=$(cd "$(dirname "$0")" && pwd -P)
. "$speed_dir/speed.sh"
speed_require_the_card
. "$speed_dir/../walk_taa.sh"

# The median gpu_ms, the card's clock and its peak memory between the pictures owner-start and
# owner-end.
speed_taa_figures() {
    PYTHONPATH="$speed_dir" python3 -B - "$out" "$tag" "$1" <<'PY'
import sys
from pathlib import Path

from scene_figures import Scene, print_scene, read_trace

directory, tag, name = sys.argv[1:]
folder = Path(directory)
label = f"speed taa: {name}"
trace = read_trace(label, folder)
first_s, last_s = (
    (folder / f"{tag}-{shot}.png").stat().st_mtime for shot in ("owner-start", "owner-end")
)
print_scene(label, folder, trace, Scene("the owner's scene", first_s, last_s))
PY
}

speed_taa_main() {
    [ "$#" -eq 0 ] || speed_fail 'the TAA measurement takes no arguments'
    local entry name choice drawn scale picture owner_scene="$start $owner"
    trap speed_stop_card_log EXIT
    taa_setup
    for entry in "${taa_runs[@]}"; do
        read -r name choice drawn scale picture <<<"$entry"
        prepare_run "speed-$name" "$choice" "$scale"
        speed_record_card "$out/card.csv"
        play_run "$drawn" "$(taa_scale_line "$scale" "$picture")" "$owner_scene" -f
        speed_stop_card_log
        speed_taa_figures "$name"
    done
}

speed_taa_main "$@"

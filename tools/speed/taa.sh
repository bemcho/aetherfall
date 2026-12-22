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
import csv
import sys
from pathlib import Path
from statistics import median

from card import between, card_samples


def fail(message):
    sys.exit(f"speed taa: {message}")


directory, tag, name = sys.argv[1:]
directory = Path(directory)
trace = directory / "frames.csv"
if not trace.is_file():
    fail(f"no frame trace at {trace}")
with trace.open(encoding="utf-8", newline="") as rows:
    frames = list(csv.DictReader(rows))
if not frames:
    fail(f"{trace}: no frames")
# The game writes the trace's last row as it quits. Before it starts, the walker may wait for the
# card.
game_end = trace.stat().st_mtime
game_start = game_end - float(frames[-1]["elapsed_s"])
first, last = (
    (directory / f"{tag}-{shot}.png").stat().st_mtime for shot in ("owner-start", "owner-end")
)

times = [float(row["gpu_ms"]) for row in frames
         if row["gpu_ms"] and first <= game_start + float(row["elapsed_s"]) <= last]
if not times:
    fail(f"{trace}: no gpu_ms in the owner's scene")
print(f"speed taa: {name}: median gpu_ms {median(times):.2f} "
      f"over {len(times)} frames of the owner's scene")

samples = card_samples(directory / "card.csv")
clocks = [sample.graphics_mhz for sample in between(samples, first, last)]
if not clocks:
    fail(f"{directory / 'card.csv'}: no graphics clock in the owner's scene")
print(f"speed taa: {name}: graphics clock {min(clocks)} to {max(clocks)} MHz, "
      f"median {median(clocks):.0f}, over {len(clocks)} samples of the owner's scene")
before = [sample.used_mib for sample in samples if sample.taken_s < game_start]
during = [sample.used_mib for sample in between(samples, game_start, game_end)]
print(f"speed taa: {name}: memory of the whole card at most {max(during)} MiB, "
      f"{before[-1] if before else 'unknown'} before the game (other programs included)")
PY
}

speed_taa_main() {
    [ "$#" -eq 0 ] || speed_fail 'the TAA measurement takes no arguments'
    local entry name choice drawn scale picture owner_scene="$start $owner"
    trap speed_stop_card_log EXIT
    taa_setup
    for entry in "${taa_runs[@]}"; do
        read -r name choice drawn scale picture <<<"$entry"
        prepare_run "$name" "$choice" "$scale"
        speed_record_card "$out/card.csv"
        play_run "$drawn" "$(taa_scale_line "$scale" "$picture")" "$owner_scene" -f
        speed_stop_card_log
        speed_taa_figures "$name"
    done
}

speed_taa_main "$@"

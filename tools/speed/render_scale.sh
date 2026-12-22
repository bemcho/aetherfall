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
import csv
import sys
from pathlib import Path
from statistics import median

from card import between, card_samples

# The end of each move trace: most of the three drags, with their pauses and stills, and the stop.
MOVE_SECONDS = 15


def fail(message):
    sys.exit(f"speed render-scale: {message}")


def trace_rows(trace):
    if not trace.is_file():
        fail(f"no frame trace at {trace}")
    with trace.open(encoding="utf-8", newline="") as rows:
        frames = list(csv.DictReader(rows))
    if not frames:
        fail(f"{trace}: no frames")
    return frames


def move_gpu_times(trace, frames):
    start = float(frames[-1]["elapsed_s"]) - MOVE_SECONDS
    times = [float(row["gpu_ms"]) for row in frames
             if row["gpu_ms"] and float(row["elapsed_s"]) >= start]
    if not times:
        fail(f"{trace}: no graphics time in the last {MOVE_SECONDS} s")
    return times


def print_card(name, path, trace, game_seconds):
    samples = card_samples(path)
    # The game writes the trace's last row as it quits. Before it starts, the walker may wait for
    # the card.
    end = trace.stat().st_mtime
    start = end - game_seconds
    clocks = [sample.graphics_mhz for sample in between(samples, end - MOVE_SECONDS, end)]
    if not clocks:
        fail(f"{path}: no graphics clock in the last {MOVE_SECONDS} s of the trace")
    print(f"speed render-scale: {name}: graphics clock {min(clocks)} to {max(clocks)} MHz, "
          f"median {median(clocks):.0f}, over {len(clocks)} samples of the move")
    before = [sample.used_mib for sample in samples if sample.taken_s < start]
    during = [sample.used_mib for sample in between(samples, start, end)]
    print(f"speed render-scale: {name}: memory of the whole card at most {max(during)} MiB, "
          f"{before[-1] if before else 'unknown'} before the game (other programs included)")


directory, tag = Path(sys.argv[1]), sys.argv[2]
name = tag.split(".")[0]
trace = directory / "frames.csv"
frames = trace_rows(trace)
times = move_gpu_times(trace, frames)
print(f"speed render-scale: {name}: median gpu_ms {median(times):.2f} "
      f"over {len(times)} frames of the move")
print_card(name, directory / "card.csv", trace, float(frames[-1]["elapsed_s"]))
PY
}

speed_render_scale_main() {
    [ "$#" -eq 0 ] || speed_fail 'the render scale measurement takes no arguments'
    local entry name scale image
    trap speed_stop_card_log EXIT
    render_scale_setup
    for entry in "${render_scale_moves[@]}"; do
        read -r name scale image <<<"$entry"
        prepare_move "$name" "$scale"
        speed_record_card "$out/card.csv"
        play_move "$scale" "$image" -f
        speed_stop_card_log
        speed_render_scale_figures
    done
}

speed_render_scale_main "$@"

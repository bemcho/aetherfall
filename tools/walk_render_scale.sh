#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
# Settings, Graphics, Render scale (GFX-01 slice 5). Needs the installed Rock City.
#   settings (--rock-city, 1280x720): opens the Graphics tab by keys, chooses 2x and applies, with a
#     picture of the tab and of the city before and after. Their mean difference is printed.
#   small (--rock-city, 720x400): the same tab in the small window.
#   pick-1x, pick-2x (live Home, 1280x720): one click on one roof picks the same building at 1x and
#     after 2x is applied. This runs in live Home because --rock-city logs no pick. Then 2x goes
#     through F9 to the battle and back, and through a smaller window and back.
#   move-1x, move-15x, move-2x (live Home, 2560x1440, vsync off): with windows and names hidden,
#     the wheel takes the opening view of the main stair in to 77 m, clear of the roof lift, and
#     three short right-drags turn it slowly over roofs and stairs. The same start and steps at
#     each scale, as video and stills, with frames.csv. The median gpu_ms of each is printed for
#     comparison and is not judged. A lightly loaded card clocks down and then needs more ms for
#     the same work, so the clock during the move stands beside it, with the card's peak memory.
# Each live Home run works on its own copy of a save. The moves run there too, as the game refuses
# --trace-frames with --rock-city. Live Home, with its golden light off as by default, smooths edges
# with 4x MSAA and Rock City with TAA unless SMAA is chosen, so the moves and picks compare the
# player's own view.
# Look at the pictures and videos: edges must crawl less above 1x, colours must stay the same and
# no UI may be scaled. Drags do not land alike in every run, so compare by eye: a pixel comparison
# between runs is not possible. The walk does not prove a pick at 1.5x, nor that no single frame is
# wrong when the scale changes.
set -eu

fail() {
    printf 'render-scale: %s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'The render scale walk takes no arguments'
tree=${PWQ_TREE:?Run this adapter in grouped DF verify}
for path in "$tree" "${PWQ_OUT:-}"; do
    case "$path" in
        /*) ;;
        *) fail 'Expected absolute PWQ_TREE and PWQ_OUT' ;;
    esac
done
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -d "$PWQ_OUT" ] && [ "$(pwd -P)" = "$tree" ] ||
    fail 'Expected grouped DF verify in its pinned checkout'
base="$tree/target/playtest"
binary="$base/aetherfall"
[ ! -L "$tree/target" ] && [ ! -L "$base" ] &&
    [ -f "$binary" ] && [ -x "$binary" ] && [ ! -L "$binary" ] ||
    fail "Expected the queued binary at $binary"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
[ -x "$walk" ] || fail "DF walker unavailable at $walk"
command -v nvidia-smi >/dev/null || fail 'The render scale walk records clock and memory with nvidia-smi'

# Only the offline fake walker supplies the WALK overrides. The game checks the release pins.
export AETHERFALL_CITY_DIR="${AETHERFALL_CITY_WALK_DIR:-$walk_installed_city}"
export AETHERFALL_CITY_LAYOUT_DIR="${AETHERFALL_CITY_WALK_LAYOUT_DIR:-$walk_installed_city}"
[ -f "$AETHERFALL_CITY_DIR/threshold/placement.json" ] ||
    fail "The new Rock City is not at $AETHERFALL_CITY_DIR"
[ -f "$AETHERFALL_CITY_LAYOUT_DIR/table_city.ron" ] ||
    fail "Missing city layout at $AETHERFALL_CITY_LAYOUT_DIR"

unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'
umask 077
fixture="$tree/data/home/saves/board_day8.ron"

city_shown='waitlog:(?:^|:\s)New\sRock\sCity\sshown:\s191\sparts$:300'
# The pointer waits in a corner, so no menu row takes the focus from the keys. Settings is the row
# before Quit, two steps up from a fresh Pause menu, and Graphics is two tabs after Display.
open_graphics_tab='at:0:0 key:Escape:0.2 sleep:0.5 key:Up:0.2 sleep:0.3 key:Up:0.2 sleep:0.3
key:Return:0.2 sleep:0.5 key:Tab:0.2 sleep:0.3 key:Tab:0.2 sleep:0.5'
# Down to Render scale, two steps to 2x, down past Antialiasing, Golden light and City stone to Apply.
apply_2x='key:Down:0.2 sleep:0.3 key:Right:0.2 sleep:0.3 key:Right:0.2 sleep:0.3
key:Down:0.2 sleep:0.3 key:Down:0.2 sleep:0.3 key:Down:0.2 sleep:0.3
key:Down:0.2 sleep:0.3 key:Return:0.2
waitlog:Render\sscale:\s2x,\spicture\s2560x1440,\swindow\s1280x720$:30 sleep:1'
close_settings='key:Escape:0.2 sleep:0.5 key:Escape:0.2 sleep:1'

settings_steps="$city_shown at:0:0 sleep:2 shot:city-1x
$open_graphics_tab shot:graphics-tab $apply_2x shot:graphics-tab-2x $close_settings shot:city-2x"
small_steps="$city_shown sleep:1 resize:roadside:720:400
$open_graphics_tab shot:graphics-tab-small $close_settings"

live_city='waitlog:(?:^|:\s)Home:\snew\scity\sready$:300'
# F1 and L take the windows and name chips off the city.
hide_windows_and_names='key:F1:0.2 waitlog:(?:^|:\s)Home\swindows:\sHidden$:30
key:L:0.2 waitlog:(?:^|:\s)City\snames:\sHidden$:30'
# The pixel is the first pick of walk_home_new_city.sh, from the same camera.
hide_ui="$live_city at:640:360 sleep:1 $hide_windows_and_names"
click_roof='at:640:360 sleep:0.3 scroll:-36 sleep:1 at:588:386 sleep:0.3 drag:1:0:0:0.2
waitlog:(?:^|:\s)Home\spicked\sbench_hall_1$:30 sleep:2 shot:picked'
pick_1x_steps="$hide_ui $click_roof"
# F9 to the battle and back, then a smaller window and back, all at 2x.
battle_and_back='key:F9:0.2 waitlog:(?:^|:\s)Battle\sshown\safter\s[0-9]+\sms$:30 sleep:1 shot:battle-2x
key:F9:0.2 waitlog:(?:^|:\s)Home\sshown\safter\s[0-9]+\sms$:60 sleep:1 shot:home-again-2x'
smaller_and_back='resize:roadside:960:540
waitlog:Render\sscale:\s2x,\spicture\s1920x1080,\swindow\s960x540$:30 sleep:2
resize:roadside:1280:720
waitlog:Render\sscale:\s2x,\spicture\s2560x1440,\swindow\s1280x720$:30 sleep:2 shot:resized-2x'
pick_2x_steps="$hide_ui $open_graphics_tab $apply_2x $close_settings $click_roof
$battle_and_back $smaller_and_back"

# Twelve wheel notches go from 970 m to 77 m over the main stair, where the eye stays far above
# every roof box. Then three equal short right-drags, with a still before and after each.
orbit='scroll:12 sleep:5 shot:move-0
at:1280:720 drag:3:60:0:4 sleep:0.5 shot:move-1
at:1280:720 drag:3:60:0:4 sleep:0.5 shot:move-2
at:1280:720 drag:3:60:0:4 sleep:0.5 shot:move-3'

# A fresh output folder with its own settings file, so no run sees another's Render scale.
new_run() {
    local name=$1 size=$2 scale=$3
    out=$(mktemp -d "$base/walk-render-scale-$name.XXXXXX")
    tag=${out##*/walk-}
    mkdir -p -- "$out/data/aetherfall" "$out/scratch"
    printf '%s\n' 'display.mode = windowed' "display.size = $size" 'display.vsync = off' \
        "game.gfx_scale = $scale" > "$out/data/aetherfall/settings.txt"
    : > "$out/.capture-start"
    printf 'Retained render scale evidence at %s\n' "$out"
}

# The card's clock and the memory in use on it, by any program, twice a second until stopped.
card_log=''
record_card() {
    nvidia-smi -i 0 --query-gpu=timestamp,clocks.gr,memory.used --format=csv,noheader,nounits \
        -lms 500 > "$out/card.csv" &
    card_log=$!
}
stop_card_log() {
    [ -n "$card_log" ] || return 0
    kill "$card_log" 2>/dev/null || true
    wait "$card_log" 2>/dev/null || true
    card_log=''
}
trap stop_card_log EXIT

# walk_game SIZE STEPS [WALKER OPTION...] -- GAME FLAG...
walk_game() {
    local size=$1 steps=$2
    shift 2
    "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S "$size" -T 600 -F 0 \
        -r 'Home shown after' -i "$steps" "$@" || fail "DF walker failed in $out"
}

# check_run KIND SIZE STEPS SCALE_LINE: the log, the pictures and what this kind of run proves.
# An empty SCALE_LINE means the run stays at 1x and logs no size.
check_run() {
    python3 -B - "$out" "$tag" "$@" <<'PY'
import csv
import re
import sys
from datetime import datetime
from pathlib import Path
from statistics import median

from PIL import Image, ImageChops, ImageStat

# The end of each move trace: most of the three drags, with their pauses and stills, and the stop.
MOVE_SECONDS = 15
PICKED = "Home picked bench_hall_1"


def fail(message):
    sys.exit(f"render-scale: {message}")


def fresh(path, after):
    if path.is_symlink() or not path.is_file() or path.stat().st_mtime_ns <= after:
        fail(f"missing or stale evidence at {path}")


def check_log(log, size, scale_line):
    text = log.read_text(errors="replace")
    bad = re.search(r"\bERROR\b", text) or re.search(
        r"panicked at|device lost|wgpu (?:validation )?error|out ?of ?memory|loading cover expired",
        text, re.I,
    )
    if bad:
        fail(f"{log}: unexpected {bad[0]}")
    if not re.search(r"Agent playtest quit shortcut: F12$", text, re.M):
        fail(f"{log}: missing F12 quit contract")
    if f"window={size}" not in text:
        fail(f"{log}: no {size} window")
    lines = re.findall(r"Render scale: \d.*$", text, re.M)
    if (lines[-1:] != [scale_line]) if scale_line else lines:
        fail(f"{log}: expected scale line {scale_line!r}, saw {lines}")
    return text


def picture(path, size, after):
    fresh(path, after)
    with Image.open(path, formats=("PNG",)) as image:
        rgb = image.convert("RGB")
    if "x".join(map(str, rgb.size)) != size:
        fail(f"{path}: expected {size}, got {rgb.size}")
    if rgb.getcolors(1):
        fail(f"{path}: blank picture")
    return rgb


def check_settings(directory, pictures):
    settings = directory / "data/aetherfall/settings.txt"
    if "game.gfx_scale = 2" not in settings.read_text().splitlines():
        fail(f"Apply did not save 2x in {settings}")
    difference = ImageChops.difference(pictures["city-1x"], pictures["city-2x"])
    mean = sum(ImageStat.Stat(difference).mean) / 3
    print(f"render-scale: mean difference of the city at 1x and 2x: {mean:.2f} of 255")


def check_pick(log, text):
    picked = re.findall(r"Home picked \S+$", text, re.M)
    if picked != [PICKED]:
        fail(f"{log}: expected only {PICKED!r}, saw {picked}")


def trace_rows(trace):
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


def card_samples(path):
    """Time, clock in MHz and memory in MiB of each sample, without lines that are cut short or
    hold no numbers."""
    samples = []
    for line in path.read_text().splitlines(keepends=True):
        fields = line.split(",")
        numbers = all(field.strip().isdigit() for field in fields[1:])
        if len(fields) == 3 and line.endswith("\n") and numbers:
            taken = datetime.strptime(fields[0], "%Y/%m/%d %H:%M:%S.%f").timestamp()
            samples.append((taken, int(fields[1]), int(fields[2])))
    return samples


def print_card(name, path, trace, game_seconds):
    samples = card_samples(path)
    # The game writes the trace's last row as it quits. Before it starts, the walker may wait for
    # the card while another game runs on it.
    end = trace.stat().st_mtime
    start = end - game_seconds
    clocks = [clock for taken, clock, _ in samples if end - MOVE_SECONDS <= taken <= end]
    if not clocks:
        fail(f"{path}: no graphics clock in the last {MOVE_SECONDS} s of the trace")
    print(f"render-scale: {name}: graphics clock {min(clocks)} to {max(clocks)} MHz, "
          f"median {median(clocks):.0f}, over {len(clocks)} samples of the move")
    before = [memory for taken, _, memory in samples if taken < start]
    during = [memory for taken, _, memory in samples if start <= taken <= end]
    print(f"render-scale: {name}: memory of the whole card at most {max(during)} MiB, "
          f"{before[-1] if before else 'unknown'} before the game")


def check_move(directory, tag, after):
    video = directory / f"{tag}.mp4"
    fresh(video, after)
    if not video.stat().st_size:
        fail(f"empty video at {video}")
    trace = directory / "frames.csv"
    fresh(trace, after)
    frames = trace_rows(trace)
    times = move_gpu_times(trace, frames)
    name = tag.split(".")[0]
    print(f"render-scale: {name}: median gpu_ms {median(times):.2f} "
          f"over {len(times)} frames of the move")
    print_card(name, directory / "card.csv", trace, float(frames[-1]["elapsed_s"]))


directory, tag, kind, size, steps, scale_line = sys.argv[1:]
directory = Path(directory)
after = (directory / ".capture-start").stat().st_mtime_ns
log = directory / "game.log"
fresh(log, after)
text = check_log(log, size, scale_line)
pictures = {
    shot: picture(directory / f"{tag}-{shot}.png", size, after)
    for shot in (step[5:] for step in steps.split() if step.startswith("shot:"))
}
if kind == "settings":
    check_settings(directory, pictures)
elif kind == "pick":
    check_pick(log, text)
elif kind == "move":
    check_move(directory, tag, after)
PY
}

applied_line='Render scale: 2x, picture 2560x1440, window 1280x720'

new_run settings 1280x720 1
walk_game 1280x720 "$settings_steps" -- "${walk_still_flags[@]}" --rock-city
check_run settings 1280x720 "$settings_steps" "$applied_line"

new_run small 720x400 1
walk_game 720x400 "$small_steps" -- "${walk_still_flags[@]}" --rock-city
check_run small 720x400 "$small_steps" ''

# walk_live_home SIZE STEPS [WALKER OPTION...]: live Home on this run's own copy of the save.
walk_live_home() {
    local size=$1 steps=$2 save="$out/scratch/board_day8.ron"
    shift 2
    cp -- "$fixture" "$save"
    walk_game "$size" "$steps" "$@" -- "${walk_still_flags[@]}" --home --continue --home-save "$save"
}

pick() {
    local name=$1 steps=$2 scale_line=$3
    new_run "$name" 1280x720 1
    walk_live_home 1280x720 "$steps"
    check_run pick 1280x720 "$steps" "$scale_line"
}

pick pick-1x "$pick_1x_steps" ''
pick pick-2x "$pick_2x_steps" "$applied_line"

# move NAME SCALE PICTURE: the orbit at one saved scale. PICTURE is empty at 1x.
move() {
    local name=$1 scale=$2 image=$3 line='' wait_for_scale=''
    if [ -n "$image" ]; then
        line="Render scale: ${scale}x, picture $image, window 2560x1440"
        wait_for_scale="waitlog:${line// /\\s}\$:300"
    fi
    local steps="$wait_for_scale $live_city at:1280:720 sleep:1 $hide_windows_and_names $orbit"
    new_run "$name" 2560x1440 "$scale"
    record_card
    walk_live_home 2560x1440 "$steps" -f -V
    stop_card_log
    check_run move 2560x1440 "$steps" "$line"
}

move move-1x 1 ''
move move-15x 1.5 3840x2160
move move-2x 2 5120x2880

printf '%s\n' 'Render scale applied from Settings, and the same click picked bench_hall_1 at 1x and 2x.' \
    'Check the graphics-tab pictures at 1280x720 and 720x400, and city-1x against city-2x.' \
    'Check battle-2x, home-again-2x and resized-2x: the whole window filled, sharp UI, no stretched picture.' \
    'Compare the move-* videos and stills by eye: less edge crawl above 1x and the same colours.'

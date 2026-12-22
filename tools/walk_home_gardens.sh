#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
set -eu
export LC_ALL=C
. "$(dirname "$0")/walk_flags.sh"
# Home gardens walk (veg-01). pwq verify supplies the playtest binary. Not yet in pwq.json.
# It turns Gardens to Low and High through Settings, and looks from one set of cameras at the
# Table with Gardens Off, Low and High, with a gardens release whose plants are sunk to nothing
# ("bare": the old plants gone and no new one in sight) and with no gardens folder at all.
# A picture of Low or High must differ from Off (the city was taken over) and from bare (the
# plants show). The GPU is measured only when the walk has the queue to itself.

fail() {
    printf 'home-gardens: %s\n' "$*" >&2
    exit 1
}

[ "$#" -eq 0 ] || fail 'the gardens walk takes no arguments'
tools=$(cd "$(dirname "$0")" && pwd -P)
tree=$(cd "${PWQ_TREE:?run this walk through pwq verify}" && pwd -P)
cd "$tree"
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
base="$tree/target/playtest"
releases="$base/walk-home-gardens-releases"
fixture="$tree/data/home/saves/board_day8.ron"
city=$AETHERFALL_CITY_DIR
gardens="$(dirname -- "$city")/gardens"

python3 -B "$tools/check_garden_layout.py" "$gardens" "$city" ||
    fail "the gardens release at $gardens does not fit the city at $city"

# The two stand-in releases lie in the walk's own folder; the installed one is only read.
# "bare" is the installed release with every plant scaled to a tenth of a millimetre.
# They link to the installed city, so they go when the walk ends: whoever keeps the walk's folder
# must not follow the links and copy the city.
stage_stand_ins() {
    rm -rf -- "$releases"
    trap 'rm -rf -- "$releases"' EXIT
    mkdir -p -- "$releases/bare/gardens" "$releases/absent"
    ln -s -- "$city" "$releases/bare/city"
    ln -s -- "$city" "$releases/absent/city"
    python3 -B - "$gardens" "$releases/bare/gardens" <<'PY'
import hashlib
import json
from pathlib import Path
import sys

installed, bare = map(Path, sys.argv[1:])
layout_name, sums_name = "garden-layout.json", "SHA256SUMS"
for entry in installed.iterdir():
    if entry.name not in (layout_name, sums_name):
        (bare / entry.name).symlink_to(entry.resolve())
layout = json.loads((installed / layout_name).read_bytes())
for plant in layout["plants"]:
    plant["scale"] = {tier: [0.0001, 0.0001] for tier in plant["scale"]}
data = json.dumps(layout).encode()
(bare / layout_name).write_bytes(data)
sums = [line for line in (installed / sums_name).read_text().splitlines()
        if not line.rstrip().endswith(layout_name)]
sums.append(f"{hashlib.sha256(data).hexdigest()}  {layout_name}")
(bare / sums_name).write_text("\n".join(sums) + "\n")
PY
}

# Steps. Every wheel notch is two winit lines of a factor 0.9: scroll:7 goes from the opening
# 970 m to 222 m and scroll:-7 comes back to it.
city_ready='waitlog:Home:\snew\scity\sready:180'
fitted='waitlog:Home\sgardens:\sfitted\s:180'
# The windows and the name chips would cover the plants.
clear_table='key:F1:0.2 waitlog:Home\swindows:\sHidden:10 key:L:0.2 waitlog:City\snames:\sHidden:10 sleep:3'
overview='shot:opening scroll:7 sleep:2 shot:mid scroll:-7 sleep:1'
# Ivory and Wisteria flower over the Tally Wall (a pick from 2,400 m, at the pixel that
# test_walk_home_gardens.py projects, then 40 m), Grove Wisteria at the North Row stop, a grove by the west edge lodge and an orchard from the north rotunda,
# six notches out (about 141 m).
ivory='at:640:360 sleep:0.3 scroll:-36 sleep:1 at:618:341 sleep:0.3 drag:1:0:0:0.2'
ivory+=' waitlog:Home\sarrived\stally_wall\s:30 at:640:360 scroll:10 sleep:2 shot:ivory'
wisteria='key:KP_Add:0.2 waitlog:Home\sarrived\snorth_row\s:30 sleep:2 shot:wisteria'
grove='key:grave:0.2 waitlog:Home\sarrived\sbuilding\sid=rc-80-west-edge-lodge\s:30 sleep:2 shot:grove'
orchard='key:period:0.2 waitlog:Home\sarrived\sbuilding\sid=site-21-north-rotunda\s:30'
orchard+=' at:640:360 scroll:-6 sleep:2 shot:orchard'
tour="$overview $ivory $wisteria $grove"

# Pause, the Settings row and the Game tab, at the places walk_home_news_europe.sh measured. The
# tab opens on its first row. From there Up wraps to Back, then reaches Apply, then Gardens, the
# last game row however many rows stand above it. $1 presses of Right move Off to Low or High.
choose_gardens() {
    local press
    printf '%s' 'key:Escape:0.1 sleep:0.5 at:640:442 drag:1:0:0:0.1 sleep:0.5'
    printf '%s' ' at:790:48 drag:1:0:0:0.1 sleep:0.5'
    printf '%s' ' key:Up:0.1 sleep:0.2 key:Up:0.1 sleep:0.2 key:Up:0.1 sleep:0.2'
    for ((press = 0; press < $1; press++)); do
        printf '%s' ' key:Right:0.1 sleep:0.2'
    done
    printf ' shot:settings key:Down:0.1 sleep:0.2 key:Return:0.1 %s' "$fitted"
    printf '%s' ' sleep:0.5 key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5'
}

# One run of the game: its name, the city folder, the stored Gardens value (empty: no line at
# all) and the steps after the city is ready.
visit() {
    local name=$1 city_dir=$2 stored=$3 steps="$city_ready $4"
    local tag="home-gardens-$name"
    local out="$base/walk-$tag"
    local settings="$out/data/aetherfall/settings.txt" save="$out/save.ron"

    rm -rf -- "$out/data"
    rm -f -- "$out/game.log" "$out/frames.csv" "$out/$tag"-*.png
    mkdir -p -- "$(dirname -- "$settings")"
    cp -- "$fixture" "$save"
    printf '%s\n' 'display.mode = windowed' 'display.size = 1280x720' 'display.vsync = off' \
        > "$settings"
    [ -z "$stored" ] || printf 'game.gardens = %s\n' "$stored" >> "$settings"

    AETHERFALL_CITY_DIR="$city_dir" ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1 \
        RUST_LOG='warn,aetherfall=info,gt_playtest=info' \
        "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 1280x720 -T 600 \
        -r 'Home shown after' -f -i "$steps" -- "${walk_still_flags[@]}" \
        "${walk_live_home_flags[@]}" --home --continue --home-save "$save" --agent-playtest ||
        fail "Dark Factory walk $name failed"
}

stage_stand_ins

visit off "$city" '' "$clear_table $tour $orchard"
visit off-line "$city" off "$clear_table $overview"
visit low "$city" '' "$(choose_gardens 1) $clear_table $tour $orchard"
visit high "$city" '' "$(choose_gardens 2) $clear_table $tour sleep:2 shot:grove-still $orchard"
visit bare "$releases/bare/city" high "$fitted $clear_table $tour $orchard"
visit absent "$releases/absent/city" high "$clear_table shot:opening"

# Motion, with Clouds Off as they are by default. Only these two runs let things move.
moving="$clear_table $grove shot:move-a sleep:1 shot:move-b"
(
    walk_omit_flag --reduce-motion
    visit off-motion "$city" '' "$moving"
    visit high-motion "$city" high "$fitted $moving"
)

# GPU times are comparable only when no other walk draws at the same time.
if [ "${PWQ_WALK_SLOTS:-}" = 1 ]; then
    visit gpu-off "$city" '' 'sleep:20 shot:gpu'
    visit gpu-high "$city" high "$fitted sleep:20 shot:gpu"
fi

python3 -B - "$base" "$gardens" "${PWQ_WALK_SLOTS:-unset}" <<'PY'
import csv
import json
from pathlib import Path
import re
from statistics import median
import sys

from PIL import Image, ImageChops

base, gardens = Path(sys.argv[1]), Path(sys.argv[2])
slots = sys.argv[3]

# A pixel has changed when one of its channels moved by more than this.
CHANNEL = 24
# The share of changed pixels that two pictures of one scene stay under, and that a scene with
# other plants passes.
SAME = 0.001
OTHER = 0.005
# The share by which High must move more than Off between two pictures of the same camera.
SWAY = 0.002
GPU_MARGIN_MS = 1.5
# The GPU times of the last seconds of a run, when the opening view has settled.
GPU_WINDOW_S = 10.0
CLOSE = ("ivory", "wisteria", "grove", "orchard")


def fail(message):
    sys.exit(f"home-gardens: {message}")


def run_folder(run):
    return base / f"walk-home-gardens-{run}"


def picture(run, shot):
    path = run_folder(run) / f"home-gardens-{run}-{shot}.png"
    if not path.is_file():
        fail(f"missing {path}")
    with Image.open(path) as image:
        return image.convert("RGB")


def changed(first, second):
    """The share of pixels that differ between two pictures."""
    red, green, blue = ImageChops.difference(picture(*first), picture(*second)).split()
    largest = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    return sum(largest.histogram()[CHANNEL + 1:]) / (largest.width * largest.height)


def require_same(first, second, meaning):
    share = changed(first, second)
    if share > SAME:
        fail(f"{meaning}: {'-'.join(first)} and {'-'.join(second)} differ in {share:.2%}")


def require_other(first, second, meaning):
    share = changed(first, second)
    if share < OTHER:
        fail(f"{meaning}: {'-'.join(first)} and {'-'.join(second)} differ in only {share:.2%}")


def log_of(run):
    path = run_folder(run) / "game.log"
    text = path.read_text(errors="replace")
    bad = re.search(r"(?m)(?:^|\s)ERROR\s|panicked at", text)
    if bad:
        fail(f"an error or a panic in {path}")
    return text


def fit_line():
    """What the game logs once the whole release is in."""
    layout = json.loads((gardens / "garden-layout.json").read_bytes())
    detail = json.loads((gardens / "subtractions.json").read_bytes())["detail"]
    omitted = sum(entry["action"] == "omit" for entry in detail)
    return (f"Home gardens: fitted plants={len(layout['plants'])} "
            f"replaced={len(detail) - omitted} omitted={omitted} mesh_bytes=")


def check_logs():
    expected = fit_line()
    for run in ("off", "off-line", "off-motion"):
        text = log_of(run)
        if "Home gardens: fitted" in text or "gardens unavailable" in text:
            fail(f"the gardens were touched with Gardens Off in run {run}")
    for run in ("low", "high", "bare", "high-motion"):
        text = log_of(run)
        if "gardens unavailable" in text:
            fail(f"the gardens were refused in run {run}")
        if text.count(expected) != 1:
            fail(f"run {run} did not log exactly once: {expected}")
    text = log_of("absent")
    if "Home: gardens unavailable reason=missing" not in text or "gardens: fitted" in text:
        fail("the absent folder was not reported as missing")
    for run in ("low", "high"):
        settings = (run_folder(run) / "data/aetherfall/settings.txt").read_text()
        if f"game.gardens = {run}" not in settings.splitlines():
            fail(f"Settings did not store Gardens {run}")
    print(re.search(re.escape(expected) + r".*", log_of("high"))[0])


def check_pictures():
    for shot in ("opening", "mid"):
        require_same(("off-line", shot), ("off", shot), "a stored Off is not today's picture")
    require_same(("absent", "opening"), ("off", "opening"),
                 "with no gardens folder the picture is not today's")
    for run in ("low", "high"):
        require_other((run, "opening"), ("off", "opening"), "the opening did not change")
        for shot in CLOSE:
            require_other((run, shot), ("off", shot), "the city was not taken over")
            require_other((run, shot), ("bare", shot), "no plant shows where the old ones stood")
    require_same(("high", "grove-still"), ("high", "grove"), "something moves under Reduce Motion")
    still = changed(("off-motion", "move-a"), ("off-motion", "move-b"))
    moving = changed(("high-motion", "move-a"), ("high-motion", "move-b"))
    if moving < still + SWAY:
        fail(f"the plants do not sway with Clouds Off: {moving:.2%} of the picture moves, "
             f"{still:.2%} without them")


def gpu_ms(run):
    with (run_folder(run) / "frames.csv").open(newline="") as trace:
        rows = list(csv.DictReader(trace))
    if not rows:
        fail(f"no frames were traced in run {run}")
    end = float(rows[-1]["elapsed_s"])
    times = [float(row["gpu_ms"]) for row in rows
             if row["gpu_ms"] and float(row["elapsed_s"]) >= end - GPU_WINDOW_S]
    if not times:
        fail(f"no GPU time was traced in run {run}")
    return median(times)


def check_gpu():
    if slots != "1":
        print(f"home-gardens: GPU not measured, walk slots are {slots}, not 1")
        return
    off, high = gpu_ms("gpu-off"), gpu_ms("gpu-high")
    print(f"home-gardens: GPU median at the opening: Off {off:.2f} ms, High {high:.2f} ms")
    if high - off > GPU_MARGIN_MS:
        fail(f"High costs {high - off:.2f} ms over Off, more than {GPU_MARGIN_MS} ms")


check_logs()
check_pictures()
check_gpu()
print(f"home-gardens: passed. Judge by eye in {base}/walk-home-gardens-*: ivory, wisteria, grove "
      "and orchard of off and high from the same camera, and the opening and mid of off, low and "
      "high.")
PY

#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$PWQ_TREE/tools/walk_flags.sh"
# Exercise the real hold and fade, including the saved Reduce Motion setting.
walk_omit_flag --reduce-motion
walk_omit_flag --short-splash
# Five ordinary launches on private displays, sharing only this walk's saved settings and turn.
set -eu
export LC_ALL=C

fail() {
    printf '%s\n' "$*" >&2
    exit 1
}

tree=${PWQ_TREE:?Run in grouped DF verify}
[ "${PWQ_GPU_TARGET:-}" = 90 ] && [ -d "${PWQ_OUT:?}" ] && [ "$(pwd -P)" = "$tree" ] ||
    fail 'Expected grouped DF verify in its pinned checkout'
base="$tree/target/playtest"
news='game.news_from_web = off'

# The walker always supplies the playtest flag. Consume it here and keep the game
# in the same session so window discovery and cleanup still work.
if [ "${0##*/}" = launch-splash ]; then
    set -o pipefail
    out=${0%/*}
    [ "$#" -eq 1 ] && [ "$1" = --agent-playtest ] &&
        [ "$XDG_DATA_HOME" = "$out/data" ] && [ "$XDG_CONFIG_HOME" = "$out/config" ] &&
        [ "$XAUTHORITY" = "$out/xauthority" ] && [ -n "$DISPLAY" ] &&
        [ -z "${WAYLAND_DISPLAY+x}${WAYLAND_SOCKET+x}" ] ||
        fail 'Expected the isolated walker launch'
    data="$XDG_DATA_HOME/aetherfall"
    [ "$(grep '^game\.news_from_web' "$data/settings.txt")" = "$news" ] ||
        fail 'Web news must be disabled before launch'
    export XDG_RUNTIME_DIR="$out/runtime" XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state"
    # DF resumes each wait after its match. A long frame can consume the close
    # line in the fade wait, so give the Home shot its own marker just after it.
    "$base/aetherfall" "${walk_still_flags[@]}" "${walk_live_home_flags[@]}" --home --new --age-seed 1 --home-save "$data/month.ron" 2>&1 |
        sed -u '/Splash closed after/a Home capture unlocked'
    echo 'Splash walk clean exit'
    exit 0
fi

walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET XDG_DATA_HOME XDG_CONFIG_HOME
export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,aetherfall::splash=debug,gt_playtest=info'
umask 077
out=$(mktemp -d "$base/walk-splash.XXXXXX")
echo "Splash evidence in $out"
tag=${out##*/walk-}
settings="$out/data/aetherfall/settings.txt"
mkdir -p "${settings%/*}" "$out/config" "$out/runtime"
export XAUTHORITY="$out/xauthority"
launcher="$out/launch-splash"
install -m 700 -- "$0" "$launcher"
trap 'rm -f -- "$launcher"' EXIT

quit='sleep:1 at:0:0 key:Escape:0.2 sleep:1 key:Up:0.2 sleep:0.5 key:Return:0.2 sleep:2 key:Right:0.2 sleep:1 key:Return:0.2 waitlog:^Splash\swalk\sclean\sexit$:30'

turn="$out/data/aetherfall/splash.txt"
kept_turn="$out/splash.txt.kept"

keep_turn() {
    rm -f -- "$kept_turn"
    [ ! -f "$turn" ] || cp -p -- "$turn" "$kept_turn"
}

restore_turn() {
    if [ -f "$kept_turn" ]; then cp -p -- "$kept_turn" "$turn"; else rm -f -- "$turn"; fi
}

# Exit 0 when the first shot was written before the splash began to fade, 1 when after,
# 2 for missing timing, 3 for a black shot. The write comes after the capture, so a
# shot taken just before the fade can read as late; that costs one retry, never a pass.
shot_before_fade() {
    python3 -B - "$out/$tag-$1.png" "$out/$1.log" <<'LATE'
import os
import sys
from datetime import datetime, timezone

from PIL import Image

shot, log = sys.argv[1:]
with open(log, errors="replace") as lines:
    for line in lines:
        if "Splash fading" in line or "Splash closed after" in line:
            stamp = datetime.fromisoformat(line.split()[0].rstrip("Z")).replace(tzinfo=timezone.utc)
            if os.path.getmtime(shot) >= stamp.timestamp():
                sys.exit(1)
            with Image.open(shot) as image:
                if all(high <= 8 for _, high in image.convert("RGB").getextrema()):
                    sys.exit(3)
            sys.exit(0)
sys.exit(2)
LATE
}

# Under load the first shot can precede presentation or miss the hold entirely.
capture() {
    local attempt status reason
    keep_turn
    for attempt in 1 2; do
        start "$@"
        [ "$1" != skip ] || return 0
        status=0
        shot_before_fade "$1" || status=$?
        case "$status" in
            0) return 0 ;;
            1) reason="came after the splash began to fade" ;;
            2) fail "No splash fade or close time in $out/$1.log" ;;
            3) reason="was black (window not yet presented)" ;;
            *) fail "Cannot check first $1 shot" ;;
        esac
        [ "$attempt" -eq 1 ] || fail "First $1 shot $reason, twice; see $out/$1.log"
        echo "First $1 shot $reason; running this start once more"
        restore_turn
    done
}

start() {
    label=$1
    size=$2
    : > "$XAUTHORITY"
    # Show a manual ceiling alongside the detected card on the narrowest screen.
    local preset=auto
    if [ "$label" = small ]; then preset=4; fi
    # Keep the picture and the brass count repeatable across graphics profiles.
    walk_settings 'display.mode = windowed' "display.size = $size" \
        'display.reduce_motion = off' "$news" 'game.gfx_aa = smaa' 'game.gardens = off' \
        "game.gfx_memory = $preset" > "$settings"
    # The closure log comes one presented frame early. 0.5 s covers frames up to 250 ms.
    # Allow a cold city load even when the picture was skipped. Check the fade separately.
    home="waitlog:^Home\scapture\sunlocked$:300 sleep:0.5 shot:$label-home"
    if [ "$label" = skip ]; then
        # Keep synchronous capture out of the Escape delay. F1 only works with Pause closed.
        shots="$label-home"
        steps="key:Escape:0.1 $home key:F1:0.15 waitlog:Home\swindows:\sHidden:30"
    else
        steps="shot:$label waitlog:Splash\s(fading|closed\safter):300 shot:$label-fade $home"
        shots="$label $label-fade $label-home"
    fi
    # The picture log comes one presented frame early. 0.5 s covers frames up to 250 ms.
    # Wait for the picture log and skip the walker's startup frame
    # probe (-F 0): under load it delayed the first shot past the fade.
    "$walk" -t "$tag" -c "$tree" -b "$launcher" -S "$size" -F 0 \
        -r 'Splash picture shown after ' -i "sleep:0.5 $steps $quit"
    log="$out/$label.log"
    cp "$out/game.log" "$log"
    if [ "$label" = small ]; then
        grep -Eq 'Startup graphics: .* requested=4 detected_gb=(4|6|8|12|16) active_gb=4([[:space:]]|$)' "$log" ||
            fail "Small splash did not apply the 4 GB GPU preset in $log"
    fi
    grep -Fq "Display settings: file=$settings mode=windowed size=$size window=$size" "$log" &&
        grep -Fq 'Home view: live Home' "$log" &&
        grep -Fq 'Home news: source set' "$log" && grep -Fxq 'Splash walk clean exit' "$log" ||
        fail "Missing startup or exit evidence in $log"
    if grep -Eq 'Home news: fetch|Agent playtest quit shortcut|ui_feedback: reduce motion forced on|no fetch under --agent-playtest| ERROR|panicked at|Splash picture .*failed|Splash picture .*still loading' "$log"; then
        fail "Unexpected fetch, playtest or load error in $log"
    fi
    for shot in $shots; do
        path="$out/$tag-$shot.png"
        [ "$(identify -format '%m %wx%h' "$path")" = "PNG $size" ] || fail "Invalid shot at $path"
    done
}

capture rock-city 1920x1080
capture oriel-lakes 1920x1080
capture undercliff 1920x1080
capture skip 1920x1080
capture small 720x400

python3 -B - "$out" "$tag" <<'PY'
from pathlib import Path
import re
import sys

from PIL import Image, ImageChops, ImageOps, ImageStat

from tools.check_rock_preview import brass_pixels

out = Path(sys.argv[1])
tag = sys.argv[2]
pictures = ("rock-city", "oriel-lakes", "undercliff")


def check_picture(label, expected):
    path = out / f"{tag}-{label}.png"
    with Image.open(path) as shot:
        w, h = shot.size
        # The lower-left caption and its gradient stay outside this crop.
        region = (w // 2, h // 10, 9 * w // 10, h // 2)
        sample = shot.crop(region).convert("RGB")
        errors = {}
        for name in pictures:
            with Image.open(f"assets/art/splash/{name}.png") as source:
                reference = ImageOps.fit(source.convert("RGB"), shot.size).crop(region)
            diff = ImageChops.difference(sample, reference)
            errors[name] = sum(ImageStat.Stat(diff).mean) / 3
    # Mean channel error on a 0–255 scale. The sources differ by at least 51.
    nearest_other = min(error for name, error in errors.items() if name != expected)
    if errors[expected] > 18 or nearest_other - errors[expected] < 15:
        sys.exit(f"Expected {expected} in {path}, mean errors {errors}")


def check_skip(duration, ready_delay, after_close):
    # Allow 400 ms for the fade and 250 ms for one frame after readiness or Escape.
    if ready_delay >= 2000:
        print("Skip timing inconclusive: Home was ready too late to distinguish Escape "
              "from a natural close. Checking order and Pause.")
    elif duration >= 2800:
        sys.exit(f"Escape left the splash visible for {duration} ms")
    if 'Home windows: Hidden' not in after_close:
        sys.exit("F1 did not hide the windows after Escape")
    with Image.open(out / f"{tag}-skip-home.png") as home:
        x, y = home.width // 2, home.height // 2
        # Same centred Resume button as the Rock City motion walk.
        if brass_pixels(home.convert("RGB"), (x - 110, y - 48, x + 110, y - 17)) >= 3410:
            sys.exit("Pause visible after Escape")


saw_fade = False
for label, picture in [('rock-city', 'rock-city'), ('oriel-lakes', 'oriel-lakes'),
                       ('undercliff', 'undercliff'), ('skip', 'rock-city'), ('small', 'oriel-lakes')]:
    path = out / f'{label}.log'
    log = path.read_text()
    picture_shown, = re.finditer(r'Splash picture shown after (\d+) ms: ([\w-]+)', log)
    ready, = re.finditer(r'Splash ready after (\d+) ms', log)
    shown, = re.finditer(r'Home shown after (\d+) ms', log)
    closed, = re.finditer(r'Splash closed after (\d+) ms: ([\w-]+)', log)
    if picture_shown[2] != picture or picture_shown.start() >= closed.start():
        sys.exit(f'Expected {picture} before splash closure in {path}')
    if shown.start() >= closed.start() or closed[2] != picture:
        sys.exit(f'Expected Home followed by {picture} closing in {path}')
    duration = int(closed[1]) - int(picture_shown[1])
    if label == 'skip':
        check_skip(duration, int(ready[1]) - int(picture_shown[1]), log[closed.end():])
    else:
        check_picture(label, picture)
        if duration < 3000:
            sys.exit(f'Missing hold or fade in {path}')
        saw_fade |= 'Splash fading' in log[shown.end():closed.start()]
    print(f'{label} Home shown at {shown[1]} ms, {picture} closed {duration} ms after appearing')
if not saw_fade:
    sys.exit('No ordinary start logged a fade')
PY

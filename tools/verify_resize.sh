#!/usr/bin/env bash
[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"
. "$(dirname "$0")/walk_flags.sh"
set -euo pipefail

tree=${PWQ_TREE:-$(pwd)}
factory=${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}
walk="$factory/integrations/roadside/walk/walk.sh"
resize_out="$tree/target/playtest/walk-resize"
resize_settings="$resize_out/data/aetherfall/settings.txt"
restart_out="$tree/target/playtest/walk-restart"
restart_settings="$restart_out/data/aetherfall/settings.txt"
resize_shots=("$resize_out"/resize-{before,after-apply,kept,resumed}.png)
restart_shots=("$restart_out"/restart-{match,settings}.png)

fail() {
  printf '%s\n' "$*" >&2
  exit 1
}

# Keep the launch and Xvfb options fixed. The walker's -f injects --trace-frames,
# which requests a battle in Aetherfall.
while getopts ':x:y:z:k:H:e:s:AVWgT:' option; do
  case $option in
    \?|:) fail "Unsupported or incomplete resize walk option: -$OPTARG" ;;
  esac
done
((OPTIND == $# + 1)) || fail 'The resize walks take no game arguments'
[[ ${!#} != -- ]] || fail 'The resize walks take no game arguments'

export ROADSIDE_WALK_OUT= NO_COLOR=1 WINIT_X11_SCALE_FACTOR=1
export RUST_LOG='warn,aetherfall=info,gt_playtest=info'

walk_home() (
  local tag=$1 steps=$2 out="$tree/target/playtest/walk-$1"
  local log="$out/game.log" markers
  shift 2
  # A plain launch saves the Month. Start each walk on a new one, not on an earlier run's.
  rm -f -- "$out/data/aetherfall/home/save.ron"
  # Also isolate the walker's scratch seed read when used outside a queue job.
  export XDG_DATA_HOME="$out/data" XDG_CONFIG_HOME="$out/config"
  # The walker sends the advertised F12 after the final shot and waits for a clean exit.
  "$walk" -t "$tag" -c "$tree" -b target/playtest/aetherfall -S 2560x1440 \
    -r 'Home shown after' -i "$steps" "$@" -- "${walk_still_flags[@]}" "${walk_live_home_flags[@]}"

  [[ -f $log ]] || fail "Missing Home walk log at $log"
  markers=$(sed -nE 's/.*(Agent playtest quit shortcut: F12|Home ready|Game ready)$/\1/p' "$log")
  [[ $markers == $'Agent playtest quit shortcut: F12\nHome ready' ]] \
    || fail "Expected Home readiness and the F12 quit shortcut in $log"
  grep -Eq 'Home view: live Home at tick [0-9]+ hash [0-9a-f]{16}$' "$log" \
    || fail "Expected the plain launch to open live Home in $log"
)

check_saved_display() {
  local settings=$1
  grep -Fxq 'display.mode = windowed' "$settings" && grep -Fxq 'display.size = 1920x1080' "$settings" \
    || fail "Expected saved windowed 1920x1080 in $settings"
}

# Settings is the Pause menu's last row but one.
open_settings='key:Escape:0.1 sleep:0.5 key:Up:0.1 key:Up:0.1 key:Return:0.1'
resize_steps="sleep:2 at:0:0 $open_settings sleep:0.5 shot:before"
resize_steps+=' key:Down:0.1 key:Right:0.1 key:Right:0.1 key:Right:0.1 sleep:0.4'
resize_steps+=' key:Down:0.1 key:Down:0.1 key:Down:0.1 key:Return:0.1'
resize_steps+=' waitlog:Display\ssettings.*mode=windowed\ssize=1920x1080\swindow=1920x1080$:15 sleep:0.5 shot:after-apply'
resize_steps+=' key:Up:0.1 key:Return:0.1 sleep:0.5 shot:kept'
resize_steps+=' key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5 shot:resumed'

rm -f -- "$resize_settings" "$resize_out/game.log" "${resize_shots[@]}"
mkdir -p -- "${resize_settings%/*}"
walk_settings > "$resize_settings"
walk_home resize "$resize_steps" "$@"
check_saved_display "$resize_settings"
for size in 1280x720 1920x1080; do
  grep -Fq "Display settings: file=$resize_settings mode=windowed size=$size window=$size" "$resize_out/game.log" \
    || fail "Expected windowed $size in $resize_out/game.log"
done

mkdir -p "$(dirname "$restart_settings")"
rm -f -- "$restart_settings" "$restart_out/game.log" "${restart_shots[@]}"
cp -- "$resize_settings" "$restart_settings"
# Keep the historical restart-match.png filename for the initial Home shot.
walk_home restart "sleep:2 at:0:0 shot:match $open_settings sleep:1 shot:settings" "$@"
check_saved_display "$restart_settings"

restart_log="$restart_out/game.log"
expected="Display settings: file=$restart_settings mode=windowed size=1920x1080 window=1920x1080"
traces=$(sed -n 's/^.*Display settings: /Display settings: /p' "$restart_log")
[[ -n $traces ]] || fail "Missing restart display trace in $restart_log"
while IFS= read -r trace; do
  [[ $trace == "$expected" ]] || fail "Expected $expected in $restart_log; observed $trace"
done <<< "$traces"

python3 - "${resize_shots[@]}" "${restart_shots[@]}" <<'PY'
from os import SEEK_END
import sys
from pathlib import Path

from PIL import Image

PNG_IEND = b"\x00\x00\x00\x00IEND\xae\x42\x60\x82"

for index, path in enumerate(map(Path, sys.argv[1:])):
    expected = (1280, 720) if index == 0 else (1920, 1080)
    try:
        with path.open("rb") as capture:
            with Image.open(capture, formats=("PNG",)) as image:
                width, height = image.size
                if image.size != expected:
                    raise SystemExit(f"{path}: expected {expected[0]}x{expected[1]}, got {width}x{height}")
                image.verify()

            # Pillow's verify stops before the IEND checksum. Check it, then decode the pixels.
            capture.seek(-len(PNG_IEND), SEEK_END)
            if capture.read(len(PNG_IEND)) != PNG_IEND:
                raise ValueError("missing or damaged IEND chunk")
            with Image.open(capture, formats=("PNG",)) as image:
                image.load()
    except FileNotFoundError:
        raise SystemExit(f"{path}: missing PNG capture") from None
    except (OSError, EOFError, SyntaxError, ValueError, Image.DecompressionBombError) as error:
        raise SystemExit(f"{path}: cannot decode PNG ({error})") from None
    print(f"{path}: {width}x{height}")
PY

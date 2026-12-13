#!/usr/bin/env bash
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

# Clear only the expected captures so a skipped shot cannot reuse old evidence.
rm -f -- "$resize_settings" "${resize_shots[@]}"
"$walk" -t resize -c "$tree" -b target/playtest/aetherfall -S 2560x1440 \
  -r 'Game ready' \
  -i 'sleep:2 key:Escape:0.1 sleep:0.5 key:Down:0.1 key:Return:0.1 sleep:0.5 shot:before key:Down:0.1 key:Right:0.1 key:Right:0.1 key:Right:0.1 sleep:0.4 key:Down:0.1 key:Down:0.1 key:Down:0.1 key:Return:0.1 sleep:1 shot:after-apply key:Up:0.1 key:Return:0.1 sleep:0.5 shot:kept key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5 shot:resumed' \
  "$@" -- --skip-menu --scenario data/scenarios/skeleton.ron

grep -Fxq 'display.mode = windowed' "$resize_settings"
grep -Fxq 'display.size = 1920x1080' "$resize_settings"

mkdir -p "$(dirname "$restart_settings")"
cp "$resize_settings" "$restart_settings"
rm -f -- "${restart_shots[@]}"
"$walk" -t restart -c "$tree" -b target/playtest/aetherfall -S 2560x1440 \
  -r 'Game ready' \
  -i 'sleep:2 shot:match key:Escape:0.1 sleep:0.5 key:Down:0.1 key:Return:0.1 sleep:1 shot:settings' \
  "$@" -- --skip-menu --scenario data/scenarios/skeleton.ron

grep -Fxq 'display.mode = windowed' "$restart_settings"
grep -Fxq 'display.size = 1920x1080' "$restart_settings"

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

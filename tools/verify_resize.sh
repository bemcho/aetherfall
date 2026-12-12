#!/usr/bin/env bash
set -euo pipefail

tree=${PWQ_TREE:-$(pwd)}
factory=${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}
walk="$factory/integrations/roadside/walk/walk.sh"
resize_out="$tree/target/playtest/walk-resize"
resize_settings="$resize_out/data/aetherfall/settings.txt"
restart_out="$tree/target/playtest/walk-restart"
restart_settings="$restart_out/data/aetherfall/settings.txt"

rm -f "$resize_settings"
"$walk" -t resize -c "$tree" -b target/playtest/aetherfall -S 2560x1440 \
  -r 'Game ready' \
  -i 'sleep:2 key:Escape:0.1 sleep:0.5 key:Down:0.1 key:Return:0.1 sleep:0.5 shot:before key:Down:0.1 key:Right:0.1 key:Right:0.1 key:Right:0.1 sleep:0.4 key:Down:0.1 key:Down:0.1 key:Down:0.1 key:Return:0.1 sleep:1 shot:after-apply key:Up:0.1 key:Return:0.1 sleep:0.5 shot:kept key:Escape:0.1 sleep:0.5 key:Escape:0.1 sleep:0.5 shot:resumed' \
  "$@" -- --skip-menu --scenario data/scenarios/skeleton.ron

grep -Fxq 'display.mode = windowed' "$resize_settings"
grep -Fxq 'display.size = 1920x1080' "$resize_settings"

mkdir -p "$(dirname "$restart_settings")"
cp "$resize_settings" "$restart_settings"
"$walk" -t restart -c "$tree" -b target/playtest/aetherfall -S 2560x1440 \
  -r 'Game ready' \
  -i 'sleep:2 shot:match key:Escape:0.1 sleep:0.5 key:Down:0.1 key:Return:0.1 sleep:1 shot:settings' \
  "$@" -- --skip-menu --scenario data/scenarios/skeleton.ron

grep -Fxq 'display.mode = windowed' "$restart_settings"
grep -Fxq 'display.size = 1920x1080' "$restart_settings"

python3 - "$resize_out" "$restart_out" <<'PY'
import struct
import sys
from pathlib import Path


def dimensions(path: Path) -> tuple[int, int]:
    with path.open("rb") as image:
        header = image.read(24)
    if header[:8] != b"\x89PNG\r\n\x1a\n" or header[12:16] != b"IHDR":
        raise SystemExit(f"{path}: not a PNG image")
    return struct.unpack(">II", header[16:24])


resize, restart = map(Path, sys.argv[1:])
expected = {
    resize / "resize-before.png": (1280, 720),
    resize / "resize-after-apply.png": (1920, 1080),
    resize / "resize-kept.png": (1920, 1080),
    resize / "resize-resumed.png": (1920, 1080),
    restart / "restart-match.png": (1920, 1080),
    restart / "restart-settings.png": (1920, 1080),
}
for path, size in expected.items():
    actual = dimensions(path)
    print(f"{path}: {actual[0]}x{actual[1]}")
    if actual != size:
        raise SystemExit(f"expected {size[0]}x{size[1]}")
PY

#!/bin/sh
# Usage: tools/pack_figure.sh IN.glb OUT.glb
set -eu
exec python3 -B "$(dirname "$0")/pack_figure.py" "$@"

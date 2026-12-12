#!/bin/sh
set -eu
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"
for viewport in 1280x720:1 720x400:1 720x400:2; do
  size=${viewport%:*}
  scale=${viewport#*:}
  width=${size%x*}
  height=${size#*x}
  for zoom in 300 1500; do
    tag="vigil-$zoom-$size-${scale}x"
    out="$PWQ_TREE/target/playtest/walk-$tag"
    mkdir -p "$out"
    rm -f "$out/data/aetherfall/settings.txt"
    # Vigil's 2 m deck grid puts cell (18, 7) at world XZ (-75, -15), clear of the HUD label.
    printf '%s\n' '(squads: [(seat: West, unit: "Bulwark Squad", at: (island: 2, layer: Deck, cell: (col: 18, row: 7)))])' > "$out/vigil.ron"
    # Resize the actual X11 client to physical pixels. F reports the selected squad and zoom.
    # Capture the same selection with and without the UI border. At high DPI
    # the two mint rings overlap, so a radial split cannot measure either one.
    for layer in deck selected; do
      if [ "$layer" = deck ]; then export AF_DECK_RING_ONLY=1; else unset AF_DECK_RING_ONLY; fi
      steps="resize:roadside:$width:$height sleep:1 center:roadside shot:unselected drag:1:0:0:0.15 waitlog:Selected\s1\ssquads:15 key:f:0.15 waitlog:Following\ssquad\s1\sat\s$zoom[.]0\sm:15 sleep:0.5 shot:$layer"
      WINIT_X11_SCALE_FACTOR="$scale" RUST_LOG='warn,aetherfall=info,gt_playtest=info,winit::platform_impl::linux::x11::window=info' \
      "$walk" -t "$tag" -c "$PWQ_TREE" -b target/playtest/aetherfall -S "$size" -r 'Game ready' -f -i "$steps" "$@" -- --skip-menu --scenario "$out/vigil.ron" --script "0 look -75 -15 $zoom"
      if [ "$layer" = deck ]; then mv "$out/$tag-deck.png" "$out/../"; fi
    done
    mv "$out/../$tag-deck.png" "$out/"
    grep -E "Guessed window scale factor: $scale$" "$out/game.log"
    python3 - "$out" "$tag" "$width" "$height" "$scale" "$zoom" > "$out/ring-evidence.txt" <<'PY'
from math import pi, sin, tan
from pathlib import Path
from subprocess import check_output
import sys

out, tag = Path(sys.argv[1]), sys.argv[2]
width, height, scale, zoom = map(int, sys.argv[3:])
# At yaw zero the horizontal ring span is its major diameter. The lift and
# perspective across the deck are subpixel here. Allow two pixels for rasterization.
# Bevy uses a 45 degree vertical FOV. Aetherfall uses a 60 degree pitch here.
# The ring targets 16 logical px or a 2.5 px stroke, with a radius cap of 60 m / 5.
pixels_per_m = height / (2 * tan(pi / 8) * zoom)
cap_px = 2 * 12 * pixels_per_m
styled_px = scale * max(16, 2 * 3.3 * 2.5 / (3.3 - 2.4)) / sin(pi / 3)
expected_px = min(styled_px, cap_px)
crop = 96

def centre_rgb(shot):
    path = out / f"{tag}-{shot}.png"
    size = check_output(["identify", "-format", "%wx%h", path], text=True)
    if size != f"{width}x{height}":
        sys.exit(f"{path}: expected {width}x{height}, got {size}")
    geometry = f"{crop}x{crop}+{(width - crop) // 2}+{(height - crop) // 2}"
    return check_output(["convert", path, "+repage", "-crop", geometry, "-depth", "8", "rgb:-"])

before, deck, selected = map(centre_rgb, ("unselected", "deck", "selected"))

def mint_columns(base, shot):
    columns = []
    for i in range(0, len(shot), 3):
        r, g, b = shot[i:i + 3]
        if g - r >= 32 and b - r >= 15 and g - b >= 10 and g - base[i + 1] >= 8:
            columns.append(i // 3 % crop)
    return columns

def span(columns):
    return max(columns) - min(columns) + 1 if columns else 0

deck_pixels = mint_columns(before, deck)
compact_pixels = mint_columns(deck, selected)
compact_expected = expected_px + 0.01 < styled_px
deck_width = span(deck_pixels)
compact_width = span(compact_pixels)
evidence = (
    f"Vigil squad 1 at {zoom} m, {width}x{height} @ {scale}x: "
    f"deck ring {deck_width} px (projected {expected_px:.2f} px; "
    f"12 m cap {cap_px:.2f} px), compact marker {compact_width} px "
    f"(expected {'present' if compact_expected else 'hidden'})"
)
if len(deck_pixels) < min(8, int(expected_px)) or abs(deck_width - expected_px) > 2:
    sys.exit(f"{evidence} (deck ring must match its independent projection)")
if compact_expected and (
    len(compact_pixels) < 8 or abs(compact_width - scale * 16) > 4
):
    sys.exit(f"{evidence} (compact marker must meet its independent display size)")
if not compact_expected and compact_pixels:
    sys.exit(f"{evidence} (compact marker should be hidden while the deck ring is readable)")
print(evidence)
PY
    cat "$out/ring-evidence.txt"
  done
done

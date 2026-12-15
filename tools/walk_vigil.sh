#!/bin/sh
set -eu
walk="${DF_FACTORY:-$HOME/Projects/agentic/XPerimental/dark-factory}/integrations/roadside/walk/walk.sh"

capture() {
  WINIT_X11_SCALE_FACTOR="$scale" RUST_LOG='warn,aetherfall=info,gt_playtest=info,winit::platform_impl::linux::x11::window=info' \
  "$walk" -t "$tag" -c "$PWQ_TREE" -b target/playtest/aetherfall -S "$size" -r 'Game ready' -f -i "$steps" "$@" -- --skip-menu --scenario "$out/vigil.ron" --script "0 look -75 -15 $zoom"
  grep -E "Guessed window scale factor: $scale$" "$out/game.log"
}

blank_shots() {
  python3 "$PWQ_TREE/tools/check_vigil_ring.py" --blank "$out" "$tag" "$width" "$height" "$layer"
}

for viewport in 1280x720:1 720x400:1 720x400:2; do
  size=${viewport%:*}
  scale=${viewport#*:}
  width=${size%x*}
  height=${size#*x}
  for zoom in 300 1500; do
    tag="vigil-$zoom-$size-${scale}x"
    out="$PWQ_TREE/target/playtest/walk-$tag"
    mkdir -p "$out"
    rm -f "$out/data/aetherfall/settings.txt" "$out/deck-game.log" "$out/ring-evidence.txt" \
      "$out/$tag-unselected.png" "$out/$tag-deck.png" "$out/$tag-selected.png" "$out/$tag-deck.png.pending"
    # Vigil's 2 m deck grid puts cell (18, 7) at world XZ (-75, -15), clear of the HUD label.
    printf '%s\n' '(squads: [(seat: West, unit: "Bulwark Squad", at: (island: 2, layer: Deck, cell: (col: 18, row: 7)))])' > "$out/vigil.ron"
    # Resize the X11 client to physical pixels and keep the scripted camera distance.
    # Capture the same selection with and without the UI border. At high DPI
    # the two mint rings overlap, so a radial split cannot measure either one.
    for layer in deck selected; do
      if [ "$layer" = deck ]; then export AF_DECK_RING_ONLY=1; else unset AF_DECK_RING_ONLY; fi
      setup="resize:roadside:$width:$height sleep:1 center:roadside"
      select_squad="drag:1:0:0:0.15 waitlog:Selected\s1\ssquads$:15 sleep:0.5"
      steps="$setup shot:unselected $select_squad shot:$layer"
      capture "$@"
      blank=$(blank_shots)
      if [ -n "$blank" ]; then
        echo "$tag $layer: blank world in $blank, allowing one later capture" >&2
        initial="$out/initial-$layer"
        mkdir -p "$initial"
        cp "$out/game.log" "$initial/"
        if [ -f "$out/frames.csv" ]; then cp "$out/frames.csv" "$initial/"; fi
        # The walker has a fixed step list. Relaunch with extra settling time
        # and request only blank shots, never a second chance at a visible ring.
        steps="$setup sleep:3"
        for shot in $blank; do
          if [ "$shot" = "$layer" ]; then
            steps="$steps $select_squad"
          fi
          steps="$steps shot:$shot"
        done
        mv "$out/$tag-unselected.png" "$out/$tag-$layer.png" "$initial/"
        capture "$@"
        # Restore the populated companion if only one shot needed replacing.
        case "$blank" in
          unselected) cp "$initial/$tag-$layer.png" "$out/" ;;
          "$layer") cp "$initial/$tag-unselected.png" "$out/" ;;
        esac
        blank=$(blank_shots)
        if [ -n "$blank" ]; then
          echo "$tag $layer: persistent blank world in $blank" >&2
          exit 1
        fi
      fi
      if [ "$layer" = deck ]; then
        cp "$out/game.log" "$out/deck-game.log"
        # The second launch can clear PNGs from this directory.
        mv "$out/$tag-deck.png" "$out/$tag-deck.png.pending"
      fi
    done
    mv "$out/$tag-deck.png.pending" "$out/$tag-deck.png"
    python3 "$PWQ_TREE/tools/check_vigil_ring.py" "$out" "$tag" "$width" "$height" "$scale" "$zoom" \
      > "$out/ring-evidence.txt"
    cat "$out/ring-evidence.txt"
  done
done

# The game's icon

A brass compass on slate, drawn for Aetherfall as vector shapes in `aetherfall.svg` on
31/12/2026 and chosen by the owner the same day. It is covered by
[LICENSE-ASSETS.md](../../LICENSE-ASSETS.md).

`aetherfall.png` is the same picture at 64 x 64, with 8 bits each of red, green, blue and
alpha. The program carries it for the window. Draw it again after a change to the SVG:

```sh
rsvg-convert --width 64 --height 64 aetherfall.svg --output aetherfall.png
```

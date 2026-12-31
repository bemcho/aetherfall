# The game's icon

The brass dome over the Weigh House, cut from the project's own picture of Rock City
("The Table", 1672 x 941) and chosen by the owner on 31/12/2026. It is covered by
[LICENSE-ASSETS.md](../../LICENSE-ASSETS.md).

- `aetherfall-256.png` is for the menu of applications and the shortcut on the desktop.
- `aetherfall.png` is the same at 64 x 64. The program carries it for its window, so it keeps
  8 bits each of red, green, blue and alpha.

`draw.py` makes both from the picture, which is not in this repository. It needs Pillow:

```sh
python3 draw.py "Rock City - The Table.png"
```

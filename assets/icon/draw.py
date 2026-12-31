#!/usr/bin/env python3
"""Draw the game's icon from the picture of Rock City: draw.py PICTURE.

The dome over the Weigh House, lit in front of a darker city, so that it can still be told apart at
16 x 16.
"""

import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageEnhance, ImageFilter

PICTURE_SIZE = (1672, 941)
DOME = (683, 62, 908, 287)
SIZE = 256
LIT = (28, 10, 228, 205)
CORNER = SIZE * 45 // 256
SMOOTHING = 4
# aetherfall.png is the one that the program carries for its window.
FILES = {"aetherfall-256.png": 256, "aetherfall.png": 64}


def lit_dome(picture: Image.Image) -> Image.Image:
    dome = picture.crop(DOME).resize((SIZE, SIZE), Image.Resampling.LANCZOS)
    bright = ImageEnhance.Color(dome).enhance(1.25)
    bright = ImageEnhance.Brightness(bright).enhance(1.25)
    bright = ImageEnhance.Contrast(bright).enhance(1.15)
    dark = ImageEnhance.Brightness(dome).enhance(0.42)
    light = Image.new("L", dome.size, 0)
    ImageDraw.Draw(light).ellipse(LIT, fill=255)
    return Image.composite(bright, dark, light.filter(ImageFilter.GaussianBlur(20)))


def with_round_corners(square: Image.Image) -> Image.Image:
    side = SIZE * SMOOTHING
    shape = Image.new("L", (side, side), 0)
    ImageDraw.Draw(shape).rounded_rectangle((0, 0, side - 1, side - 1), CORNER * SMOOTHING, fill=255)
    icon = square.convert("RGBA")
    icon.putalpha(shape.resize(square.size, Image.Resampling.LANCZOS))
    return icon


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit("usage: draw.py PICTURE")
    picture = Image.open(sys.argv[1]).convert("RGB")
    if picture.size != PICTURE_SIZE:
        sys.exit(f"{sys.argv[1]} is {picture.size}, but the dome's place is known for {PICTURE_SIZE}")
    icon = with_round_corners(lit_dome(picture))
    for name, side in FILES.items():
        small = icon.resize((side, side), Image.Resampling.LANCZOS)
        small.save(Path(__file__).with_name(name), optimize=True)


if __name__ == "__main__":
    main()

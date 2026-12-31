#!/usr/bin/env python3
"""Draw the game's icon from the picture of Rock City: draw.py PICTURE.

The dome over the Weigh House, lit in front of a darker city, so that it can still be told apart at
16 x 16.
"""

import hashlib
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageEnhance, ImageFilter

PICTURE_SHA256 = "fa70d3197add02ce78acc5a83e3d3ac76a8f37a54c4bc70ecea973af07c9c26c"
DOME = (683, 62, 908, 287)
SIZE = 256

LIT = (28, 10, 228, 205)
LIT_EDGE_BLUR = 20
LIT_COLOUR = 1.25
LIT_BRIGHTNESS = 1.25
LIT_CONTRAST = 1.15
CITY_BRIGHTNESS = 0.42

CORNER = 45
SMOOTHING = 4

# aetherfall.png is the one that the program carries for its window.
FILES = {"aetherfall-256.png": 256, "aetherfall.png": 64}
WINDOWS_FILE = "aetherfall.ico"
WINDOWS_SIDES = (16, 24, 32, 48, 64, 256)


def lit_dome(picture: Image.Image) -> Image.Image:
    dome = picture.crop(DOME).resize((SIZE, SIZE), Image.Resampling.LANCZOS)
    bright = ImageEnhance.Color(dome).enhance(LIT_COLOUR)
    bright = ImageEnhance.Brightness(bright).enhance(LIT_BRIGHTNESS)
    bright = ImageEnhance.Contrast(bright).enhance(LIT_CONTRAST)
    dark = ImageEnhance.Brightness(dome).enhance(CITY_BRIGHTNESS)
    light = Image.new("L", dome.size, 0)
    ImageDraw.Draw(light).ellipse(LIT, fill=255)
    return Image.composite(bright, dark, light.filter(ImageFilter.GaussianBlur(LIT_EDGE_BLUR)))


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
    source = Path(sys.argv[1])
    if hashlib.sha256(source.read_bytes()).hexdigest() != PICTURE_SHA256:
        sys.exit(f"{source} is not the picture that the dome's place was measured in")
    picture = Image.open(source).convert("RGB")
    icon = with_round_corners(lit_dome(picture))
    here = Path(__file__).parent
    for name, side in FILES.items():
        small = icon.resize((side, side), Image.Resampling.LANCZOS)
        small.save(here / name, optimize=True)
    # Some Windows programs read small pictures only as bitmaps.
    sizes = [(side, side) for side in WINDOWS_SIDES]
    icon.save(here / WINDOWS_FILE, sizes=sizes, bitmap_format="bmp")


if __name__ == "__main__":
    main()

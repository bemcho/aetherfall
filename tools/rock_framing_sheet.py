#!/usr/bin/env python3
"""Make a private, offline Rock City framing comparison. Requires Pillow 10.1+."""

import argparse
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont


PREVIEW_WIDTH, PREVIEW_HEIGHT = 768, 432
MARGIN, GAP = 24, 16
ACTUAL_TOP = 120
GUIDE_TOP = ACTUAL_TOP + PREVIEW_HEIGHT + 104
BACKGROUND, PREVIEW_BACKGROUND = "#171b20", "#252c34"
TEXT, DETAIL = "#f3f5f7", "#b8c5d0"
DECK, DOOR, HUB, APEX = "#65d8ff", "#ffca73", "#a5e79e", "#e9adff"


def load_preview(source):
    try:
        with Image.open(source, formats=["PNG", "WEBP"]) as image:
            size = image.size
            preview = image.convert("RGBA")
    except (OSError, SyntaxError, Image.DecompressionBombError) as error:
        raise ValueError(f"Cannot read image {source}: {error}") from error
    preview.thumbnail((PREVIEW_WIDTH, PREVIEW_HEIGHT), Image.Resampling.LANCZOS)
    return preview, size


def guide_overlay(size):
    """Draw targets in percentages of the fitted image from its top left."""
    width, height = size
    overlay = Image.new("RGBA", size)
    draw = ImageDraw.Draw(overlay)

    def point(x, y):
        return round(x * (width - 1) / 100), round(y * (height - 1) / 100)

    for target in (5, 95):
        left, top = point(max(0, target - 6), 0)
        right, bottom = point(min(100, target + 6), 100)
        draw.rectangle((left, top, right, bottom), fill=(101, 216, 255, 56))
        x, _ = point(target, 0)
        draw.line((x, top, x, bottom), fill=DECK, width=2)

    for target_y, color in ((36, DOOR), (55, HUB)):
        draw.rectangle(
            (*point(48 - 7, target_y - 7), *point(48 + 7, target_y + 7)),
            outline=color,
            width=2,
        )
        x, y = point(48, target_y)
        draw.line((x - 6, y, x + 6, y), fill=color, width=2)
        draw.line((x, y - 6, x, y + 6), fill=color, width=2)

    x, y = point(48, 9)
    draw.polygon(((x, y - 7), (x + 7, y), (x, y + 7), (x - 7, y)), outline=APEX, width=2)
    return overlay


def draw_sheet(painting, capture):
    width = 2 * MARGIN + 2 * PREVIEW_WIDTH + GAP
    height = GUIDE_TOP + PREVIEW_HEIGHT + MARGIN
    sheet = Image.new("RGB", (width, height), BACKGROUND)
    draw = ImageDraw.Draw(sheet)
    title = ImageFont.load_default(size=30)
    label = ImageFont.load_default(size=21)
    detail = ImageFont.load_default(size=16)
    draw.text((MARGIN, 15), "Rock City framing", font=title, fill=TEXT)
    draw.text((MARGIN, 52), "Actual views · private diagnostic · visual review only", font=detail, fill=DETAIL)

    guide_heading = ACTUAL_TOP + PREVIEW_HEIGHT + 16
    draw.text((MARGIN, guide_heading), "Normalized target guides", font=label, fill=TEXT)
    draw.text(
        (MARGIN, guide_heading + 27),
        "Percentages from each image's top left. Tolerances are in percentage points.",
        font=detail,
        fill=DETAIL,
    )
    for x, caption, color in (
        (24, "Deck x 5% / 95% ±6", DECK),
        (254, "Door (48%, 36%) ±7 per axis", DOOR),
        (524, "Hub (48%, 55%) ±7 per axis", HUB),
        (784, "Apex (48%, 9%) · judge separately", APEX),
    ):
        draw.text((x, guide_heading + 52), caption, font=detail, fill=color)

    for column, (caption, source) in enumerate((
        ("Private painting", painting),
        ("Ordinary Rock City capture", capture),
    )):
        preview, (source_width, source_height) = load_preview(source)
        left = MARGIN + column * (PREVIEW_WIDTH + GAP)
        draw.text(
            (left, ACTUAL_TOP - 31),
            f"{caption} · {source_width} x {source_height}",
            font=label,
            fill=TEXT,
        )
        inset_x = (PREVIEW_WIDTH - preview.width) // 2
        inset_y = (PREVIEW_HEIGHT - preview.height) // 2
        for top in (ACTUAL_TOP, GUIDE_TOP):
            draw.rectangle(
                (left, top, left + PREVIEW_WIDTH - 1, top + PREVIEW_HEIGHT - 1),
                fill=PREVIEW_BACKGROUND,
            )
            sheet.paste(preview, (left + inset_x, top + inset_y), preview)
        overlay = guide_overlay(preview.size)
        sheet.paste(overlay, (left + inset_x, GUIDE_TOP + inset_y), overlay)
    return sheet


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("painting", type=Path, help="private reference image (PNG or WebP)")
    parser.add_argument("capture", type=Path, help="retained ordinary Rock City frame (PNG or WebP)")
    parser.add_argument("--output", type=Path, required=True, help="path for the new private PNG sheet")
    args = parser.parse_args(argv)
    try:
        sheet = draw_sheet(args.painting, args.capture)
        with args.output.open("xb") as output:
            sheet.save(output, format="PNG")
    except (OSError, ValueError) as error:
        parser.error(str(error))

    print(f"Wrote {args.output} for visual review")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Make an offline comparison sheet from one retained DF resize verify job."""

import argparse
from os import SEEK_END
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont, ImageOps

from elevation_sheet import (
    BACKGROUND,
    DETAIL,
    GAP,
    HEADER_HEIGHT,
    LABEL_HEIGHT,
    MARGIN,
    PREVIEW_HEIGHT,
    PREVIEW_WIDTH,
    TEXT,
)


# Keep the paths, sizes and order in sync with tools/verify_resize.sh. Older
# runs start in battle, while Home runs keep the historical restart-match name.
CAPTURES = (
    ("Settings before Apply", "walk-resize/resize-before.png", (1280, 720), "before"),
    ("After Apply · confirmation", "walk-resize/resize-after-apply.png", (1920, 1080), None),
    ("Settings after Keep", "walk-resize/resize-kept.png", (1920, 1080), "kept"),
    ("Resumed", "walk-resize/resize-resumed.png", (1920, 1080), None),
    ("Cold restart", "walk-restart/restart-match.png", (1920, 1080), None),
    ("Settings after restart", "walk-restart/restart-settings.png", (1920, 1080), "restart"),
)
PNG_IEND = b"\x00\x00\x00\x00IEND\xae\x42\x60\x82"
CROP_LABEL_WIDTH = 300
# Include pixels on both sides of each edge of the old 1280x720 viewport.
INSET_BOX = (1040, 560, 1520, 880)
INSET_LABEL_HEIGHT = LABEL_HEIGHT + 22


def playtest_directory(path):
    for candidate in (path / "out/target/playtest", path / "target/playtest"):
        if candidate.is_dir():
            return candidate
    walks = ("walk-resize", "walk-restart")
    if path.name == "playtest" or any((path / walk).is_dir() for walk in walks):
        return path
    raise ValueError(f"{path} does not contain a retained playtest directory")


def read_capture(path, expected):
    try:
        if not path.is_file():
            raise ValueError("missing or non-regular PNG capture")
        with path.open("rb") as capture:
            with Image.open(capture, formats=("PNG",)) as frame:
                if frame.size != expected:
                    width, height = expected
                    raise ValueError(f"expected {width}x{height} PNG, got {frame.width}x{frame.height}")
                frame.verify()

            # As in the walk, check IEND (skipped by Pillow's verify) and decode the pixels.
            capture.seek(-len(PNG_IEND), SEEK_END)
            if capture.read(len(PNG_IEND)) != PNG_IEND:
                raise ValueError("missing or damaged IEND chunk")
            capture.seek(0)
            with Image.open(capture, formats=("PNG",)) as frame:
                frame.load()
                return frame.convert("RGBA")
    except (OSError, EOFError, SyntaxError, ValueError, Image.DecompressionBombError) as error:
        raise ValueError(f"{path}: {error}") from error


def resolution_crop(frame, path, override):
    # Measured in the three Settings captures from kept Home verify job
    # 59aed9f2816b454c90ed3853b40b8bf4. At 1x the row is centered horizontally
    # and keeps the same pixel offset from the center at both window sizes.
    center_x, center_y = frame.width // 2, frame.height // 2
    box = override or (center_x - 272, center_y - 79, center_x + 272, center_y - 33)
    left, top, right, bottom = box
    if not (0 <= left < right <= frame.width and 0 <= top < bottom <= frame.height):
        raise ValueError(f"{path}: crop {tuple(box)} lies outside the frame or is empty")
    return frame.crop(box), tuple(box)


def draw_sheet(playtest, overrides, *, include_inset=False):
    previews = []
    crops = []
    inset_crops = []
    for label, path, expected, stage in CAPTURES:
        frame = read_capture(playtest / path, expected)
        preview = ImageOps.contain(frame, (PREVIEW_WIDTH, PREVIEW_HEIGHT), Image.Resampling.LANCZOS)
        previews.append((label, f"{path}  ·  Frame {frame.width} x {frame.height} px", preview))
        if stage is not None:
            override = overrides.get(stage)
            row, box = resolution_crop(frame, path, override)
            source = "Manual crop" if override else "Default crop"
            crops.append((label, f"{source}  {', '.join(map(str, box))}", row))
        elif include_inset:
            inset_crops.append((label, path, frame.crop(INSET_BOX)))

    tile_height = LABEL_HEIGHT + PREVIEW_HEIGHT
    grid_height = 3 * tile_height + 2 * GAP
    crop_header = HEADER_HEIGHT + grid_height + GAP
    crop_width = CROP_LABEL_WIDTH + max(row.width for _, _, row in crops)
    crop_height = sum(max(LABEL_HEIGHT, row.height) + GAP for _, _, row in crops)
    width = 2 * MARGIN + max(2 * PREVIEW_WIDTH + GAP, crop_width)
    height = crop_header + HEADER_HEIGHT + crop_height + MARGIN
    inset_header = height
    if inset_crops:
        inset_width = sum(crop.width for _, _, crop in inset_crops) + (len(inset_crops) - 1) * GAP
        inset_height = max(crop.height for _, _, crop in inset_crops)
        width = max(width, 2 * MARGIN + inset_width)
        height += HEADER_HEIGHT + INSET_LABEL_HEIGHT + inset_height + MARGIN
    sheet = Image.new("RGBA", (width, height), BACKGROUND)
    draw = ImageDraw.Draw(sheet)
    header_font = ImageFont.load_default(size=34)
    title_font = ImageFont.load_default(size=23)
    detail_font = ImageFont.load_default(size=16)
    draw.text((MARGIN, 15), "Aetherfall resize and restart", font=header_font, fill=TEXT)
    draw.text((MARGIN, 55), "Whole-window previews · inspect for inset rendering", font=detail_font, fill=DETAIL)

    for index, (label, caption, preview) in enumerate(previews):
        row, column = divmod(index, 2)
        x = MARGIN + column * (PREVIEW_WIDTH + GAP)
        y = HEADER_HEIGHT + row * (tile_height + GAP)
        draw.text((x, y + 3), label, font=title_font, fill=TEXT)
        draw.text((x, y + 32), caption, font=detail_font, fill=DETAIL)
        top = y + LABEL_HEIGHT
        # Outline the frame from outside so even its outermost pixels are visible.
        draw.rectangle((x - 1, top - 1, x + preview.width, top + preview.height), outline=DETAIL)
        sheet.paste(preview, (x, top))

    draw.text((MARGIN, crop_header + 12), "Settings resolution row · native pixels (1:1)", font=title_font, fill=TEXT)
    draw.text(
        (MARGIN, crop_header + 43),
        "Read the text from the captures. The default crop follows the walk layout at scale 1.0 and may miss a shifted row.",
        font=detail_font,
        fill=DETAIL,
    )
    y = crop_header + HEADER_HEIGHT
    for label, caption, row in crops:
        draw.text((MARGIN, y + 3), label, font=title_font, fill=TEXT)
        draw.text((MARGIN, y + 32), caption, font=detail_font, fill=DETAIL)
        sheet.paste(row, (MARGIN + CROP_LABEL_WIDTH, y))
        y += max(LABEL_HEIGHT, row.height) + GAP

    if inset_crops:
        draw.text(
            (MARGIN, inset_header + 12),
            "Former viewport corner (1280, 720) · native pixels (1:1)",
            font=title_font,
            fill=TEXT,
        )
        draw.text(
            (MARGIN, inset_header + 43),
            "Inspect the center of each crop. Coordinates start at the upper left and exclude the right and bottom bounds.",
            font=detail_font,
            fill=DETAIL,
        )
        y = inset_header + HEADER_HEIGHT
        x = MARGIN
        for label, path, crop in inset_crops:
            draw.text((x, y + 3), label, font=title_font, fill=TEXT)
            draw.text((x, y + 32), path, font=detail_font, fill=DETAIL)
            draw.text((x, y + 52), f"Source box {INSET_BOX}", font=detail_font, fill=DETAIL)
            sheet.paste(crop, (x, y + INSET_LABEL_HEIGHT))
            x += crop.width + GAP
    return sheet


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=(
            "Run python3 tools/resize_sheet.py /path/to/kept-job --output resize.png. "
            "Requires the existing Pillow 10.1+ dependency. The sheet validates PNGs and frame sizes. "
            "Read the Settings text and inspect the window edges visually. Default crops follow the "
            "retained 1x layout. Supply a crop box if a row moves, for example --restart-crop 688 461 1232 507. "
            "Crop coordinates are source pixels from the top left, with right and bottom exclusive."
        ),
        allow_abbrev=False,
    )
    parser.add_argument("verify_output", type=Path, help="retained verify job, out, or playtest path")
    parser.add_argument("--output", type=Path, required=True, help="path for a new PNG (must not exist)")
    parser.add_argument(
        "--inset-crops",
        action="store_true",
        help="compare native pixel crops around (1280, 720) in After Apply, Resumed and Cold restart",
    )
    stages = ("before", "kept", "restart")
    for stage in stages:
        parser.add_argument(
            f"--{stage}-crop",
            nargs=4,
            type=int,
            metavar=("LEFT", "TOP", "RIGHT", "BOTTOM"),
            help=f"override the Settings crop for the {stage} capture",
        )
    args = parser.parse_args(argv)
    try:
        playtest = playtest_directory(args.verify_output)
        overrides = {stage: getattr(args, f"{stage}_crop") for stage in stages}
        sheet = draw_sheet(playtest, overrides, include_inset=args.inset_crops)
        with args.output.open("xb") as output:
            sheet.save(output, format="PNG")
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(f"Wrote {args.output} for visual inspection")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

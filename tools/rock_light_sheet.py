#!/usr/bin/env python3
"""Compare ordinary Rock City lighting using retained walk_rock_preview.sh PNGs."""

import argparse
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from PIL.PngImagePlugin import PngInfo

from resize_sheet import read_capture
from rock_sky_sheet import BACKGROUND, DETAIL, GAP, GROUP_HEADING, HEADER, LABELS, MARGIN, TEXT


WALK = "walk-rock-preview"
CAPTURES = (
    ("Startup", "rock-preview-home-start.png"),
    ("Dawn", "rock-preview-home-light-dawn.png"),
    ("Night", "rock-preview-home-light-night.png"),
    ("Original (F4)", "rock-preview-home-light-original.png"),
)
SIZE_720P = (1280, 720)
SIZES = (SIZE_720P, (1920, 1080))
# Cover the subjects in both retained 720p startup framings (d2c01cb2 and 8d998907).
# Scale the boxes with the viewport, then crop at 1:1.
CROPS_720P = (
    ("Shadow readability · Bench halls and masonry", (320, 310, 852, 452)),
    ("Window highlight clipping · Covenant lamp and center windows", (348, 180, 726, 342)),
)


def walk_directory(path):
    if path.name == WALK:
        directory = path
    else:
        candidates = (
            path / "out/target/playtest" / WALK,
            path / "target/playtest" / WALK,
            path / WALK,
        )
        matches = [candidate for candidate in candidates if candidate.is_dir() or candidate.is_symlink()]
        if len(matches) != 1:
            raise ValueError(f"{path}: expected one {WALK} directory, found {len(matches)}")
        directory = matches[0]
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError(f"{directory}: expected a regular walk directory")
    return directory.resolve()


def read_frames(directory):
    paths = [directory / filename for _, filename in CAPTURES]
    for path in paths:
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"{path}: missing or non-regular PNG capture")

    # Read the baseline dimensions, then validate the format, pixels and size of every frame.
    baseline = paths[0]
    try:
        with Image.open(baseline, formats=("PNG",)) as frame:
            size = frame.size
    except (OSError, EOFError, SyntaxError, ValueError, Image.DecompressionBombError) as error:
        raise ValueError(f"{baseline}: {error}") from error
    if size not in SIZES:
        raise ValueError(f"{baseline}: expected 1280x720 or 1920x1080 PNG, got {size[0]}x{size[1]}")
    return size, [read_capture(path, size).convert("RGB") for path in paths]


def draw_sheet(size, frames):
    width, height = size
    preview = (width // 2, height // 2)
    previews = [frame.resize(preview, Image.Resampling.LANCZOS) for frame in frames]
    rows = [("Whole window · half scale", previews)]
    for heading, bounds in CROPS_720P:
        box = tuple(edge * width // SIZE_720P[0] for edge in bounds)
        rows.append((f"{heading} · native pixels (1:1) · {box}", [frame.crop(box) for frame in frames]))

    sheet_width = 2 * MARGIN + len(CAPTURES) * preview[0] + (len(CAPTURES) - 1) * GAP
    row_labels = GROUP_HEADING + LABELS
    rows_height = sum(row_labels + tiles[0].height for _, tiles in rows) + (len(rows) - 1) * GAP
    sheet_height = HEADER + rows_height + MARGIN
    sheet = Image.new("RGB", (sheet_width, sheet_height), BACKGROUND)
    draw = ImageDraw.Draw(sheet)
    title = ImageFont.load_default(size=30)
    heading_font = ImageFont.load_default(size=21)
    detail = ImageFont.load_default(size=16)
    draw.text((MARGIN, 15), "Rock City lighting", font=title, fill=TEXT)
    draw.text((MARGIN, 55), f"{width}x{height} captures · Visual inspection only", font=detail, fill=DETAIL)

    y = HEADER
    for heading, tiles in rows:
        draw.text((MARGIN, y), heading, font=heading_font, fill=TEXT)
        label_y = y + GROUP_HEADING
        for column, ((label, filename), tile) in enumerate(zip(CAPTURES, tiles, strict=True)):
            x = MARGIN + column * (preview[0] + GAP) + (preview[0] - tile.width) // 2
            draw.text((x, label_y), label, font=detail, fill=TEXT)
            draw.text((x, label_y + 22), filename, font=detail, fill=DETAIL)
            sheet.paste(tile, (x, label_y + LABELS))
        y += row_labels + tiles[0].height + GAP
    return sheet


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=(
            "Requires Pillow 10.1+. Pass a kept verify job, its out or playtest directory, "
            "or walk-rock-preview itself. Use captures from one unmoved startup view. "
            "Example: python3 -B tools/rock_light_sheet.py /path/to/kept-job --output light.png."
        ),
        allow_abbrev=False,
    )
    parser.add_argument("walk_output", type=Path, help="retained output from one ordinary Rock City walk")
    parser.add_argument("--output", type=Path, required=True, help="path for a new PNG sheet")
    args = parser.parse_args(argv)
    try:
        directory = walk_directory(args.walk_output)
        size, frames = read_frames(directory)
        sheet = draw_sheet(size, frames)
        sources = PngInfo()
        sources.add_text("Walk lighting", str(directory))
        with args.output.open("xb") as output:
            sheet.save(output, format="PNG", pnginfo=sources)
    except (OSError, ValueError) as error:
        parser.error(str(error))

    print(f"Wrote {args.output.absolute()} for visual inspection")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

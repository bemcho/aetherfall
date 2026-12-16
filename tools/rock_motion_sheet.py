#!/usr/bin/env python3
"""Make an offline steam contact sheet from retained walk_rock_motion.sh PNGs."""

import argparse
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from PIL.PngImagePlugin import PngInfo

from check_rock_preview import SIZE
from resize_sheet import read_capture


WALK = "walk-rock-motion."
REDUCED_WALK = "walk-rock-motion-reduced."
# Match the timed shots and source pixel boxes in walk_rock_motion.sh.
PHASES = (
    ("Running", WALK, ("home-start", "home-later")),
    ("Pause", WALK, ("home-pause", "home-pause-later")),
    ("Resume", WALK, ("home-resumed", "home-resumed-later")),
    ("Reduce Motion", REDUCED_WALK, ("home-reduced-start", "home-reduced-later")),
)
FLUES = (
    ("Left flue", (597, 104, 644, 188)),
    ("Right flue", (861, 104, 933, 188)),
)

SCALE = 3
MARGIN, GAP, SIDEBAR = 24, 12, 208
HEADER, PHASE_HEADING, LABELS = 90, 34, 48
BACKGROUND, TEXT, DETAIL = "#171b20", "#f3f5f7", "#b8c5d0"


def walk_directories(path):
    playtest = next(
        (
            directory
            for directory in (path / "out/target/playtest", path / "target/playtest")
            if directory.is_dir()
        ),
        path,
    )
    if not playtest.is_dir():
        raise ValueError(f"{playtest}: expected a retained walk output directory")

    directories = {}
    for prefix in (WALK, REDUCED_WALK):
        matches = list(playtest.glob(f"{prefix}*"))
        if len(matches) != 1:
            raise ValueError(f"{playtest}: expected one {prefix}* directory, found {len(matches)}")
        directory = matches[0]
        if directory.is_symlink() or not directory.is_dir():
            raise ValueError(f"{directory}: expected a regular walk directory")
        directories[prefix] = directory.resolve()
    return directories


def steam_frame(path):
    if path.is_symlink():
        raise ValueError(f"{path}: expected a regular PNG capture")
    frame = read_capture(path, SIZE).convert("RGB")
    if frame.getbbox() is None:
        raise ValueError(f"{path}: blank Rock City motion screenshot")
    return frame


def draw_sheet(walks):
    shot_width = sum(box[2] - box[0] for _, box in FLUES) * SCALE + GAP
    crop_height = max(box[3] - box[1] for _, box in FLUES) * SCALE
    row_height = LABELS + crop_height + GAP
    width = 2 * MARGIN + SIDEBAR + 2 * shot_width + 2 * GAP
    height = HEADER + len(PHASES) * (PHASE_HEADING + len(walks) * row_height + GAP) + MARGIN
    sheet = Image.new("RGB", (width, height), BACKGROUND)
    draw = ImageDraw.Draw(sheet)
    title = ImageFont.load_default(size=30)
    heading = ImageFont.load_default(size=21)
    detail = ImageFont.load_default(size=16)
    draw.text((MARGIN, 15), "Rock City steam crops", font=title, fill=TEXT)
    draw.text(
        (MARGIN, 55),
        f"{SIZE[0]}x{SIZE[1]} captures · {SCALE}x nearest-neighbor · Visual inspection only",
        font=detail,
        fill=DETAIL,
    )

    y = HEADER
    for phase, prefix, shots in PHASES:
        draw.text((MARGIN, y), phase, font=heading, fill=TEXT)
        y += PHASE_HEADING
        for label, directories in walks:
            directory = directories[prefix]
            tag = directory.name.removeprefix("walk-")
            draw.text((MARGIN, y), label, font=detail, fill=TEXT)
            draw.text((MARGIN, y + 24), tag, font=detail, fill=DETAIL)
            x = MARGIN + SIDEBAR
            for shot in shots:
                frame = steam_frame(directory / f"{tag}-{shot}.png")
                draw.text((x, y), f"{shot}.png", font=detail, fill=TEXT)
                for side, box in FLUES:
                    crop = frame.crop(box)
                    size = (crop.width * SCALE, crop.height * SCALE)
                    draw.text((x, y + 24), side, font=detail, fill=DETAIL)
                    sheet.paste(crop.resize(size, Image.Resampling.NEAREST), (x, y + LABELS))
                    x += size[0] + GAP
                x += GAP
            y += row_height
        y += GAP
    return sheet


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=(
            "Requires Pillow 10.1+. Pass a kept verify job, its out directory, or the "
            "directory containing its two tagged walk directories. Example: "
            "python3 -B tools/rock_motion_sheet.py /path/to/kept-job "
            "--baseline /path/to/older-job --output steam.png. Omit --baseline for a single walk. "
            "Use the same walk framing in both outputs. The sheet is for visual inspection."
        ),
        allow_abbrev=False,
    )
    parser.add_argument("walk_output", type=Path, help="retained output containing the two walk directories")
    parser.add_argument("--baseline", type=Path, help="optional second retained output")
    parser.add_argument("--output", type=Path, required=True, help="path for a new PNG sheet")
    args = parser.parse_args(argv)
    try:
        if args.baseline is None:
            walks = [("Walk", walk_directories(args.walk_output))]
        else:
            walks = [
                ("Baseline", walk_directories(args.baseline)),
                ("Candidate", walk_directories(args.walk_output)),
            ]
        sheet = draw_sheet(walks)
        sources = PngInfo()
        for label, directories in walks:
            sources.add_text(f"{label} normal motion", str(directories[WALK]))
            sources.add_text(f"{label} reduced motion", str(directories[REDUCED_WALK]))
        with args.output.open("xb") as output:
            sheet.save(output, format="PNG", pnginfo=sources)
    except (OSError, ValueError) as error:
        parser.error(str(error))

    print(f"Wrote {args.output.absolute()} for visual inspection")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

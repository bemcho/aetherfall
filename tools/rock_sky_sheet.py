#!/usr/bin/env python3
"""Make an offline Rock City sky contact sheet from retained walk_rock_sky.sh PNGs."""

import argparse
from hashlib import sha256
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from PIL.PngImagePlugin import PngInfo

from check_rock_preview import SIZE
from resize_sheet import read_capture


WALK = "walk-rock-sky."
WIDE_ORIGINAL = "zoom-1500-sky-on"
WIDE_TIMED = "zoom-1500-sky-on-timed"
# Match walk_rock_sky.sh. The lighting and motion rows reuse the wide sky-on frame.
GROUPS = (
    ("1500 m · F6 sky comparison", (
        ("Sky off", "zoom-1500-sky-off"),
        ("Sky on", WIDE_ORIGINAL),
        ("Sky on, panned right", "zoom-1500-sky-on-panned"),
    )),
    ("200 m · F6 sky comparison", (
        ("Sky off", "zoom-200-sky-off"),
        ("Sky on", "zoom-200-sky-on"),
        ("Sky on, panned left", "zoom-200-sky-on-panned"),
    )),
    ("1500 m · F4 lighting with sky on", (
        ("Original", WIDE_ORIGINAL),
        ("Dawn", "zoom-1500-sky-on-light-dawn"),
        ("Night", "zoom-1500-sky-on-light-night"),
        ("Original restored", "zoom-1500-sky-on-light-original-restored"),
    )),
    ("1500 m · F6 sky on, same camera · water and cloud drift", (
        ("Original · first capture", WIDE_ORIGINAL),
        ("Original · after 3 s wait", WIDE_TIMED),
    )),
)

PREVIEW = (SIZE[0] // 2, SIZE[1] // 2)
MARGIN, GAP = 24, 12
HEADER, GROUP_HEADING, LABELS = 90, 34, 48
BACKGROUND, TEXT, DETAIL = "#171b20", "#f3f5f7", "#b8c5d0"


def walk_directory(path):
    if path.name.startswith(WALK):
        directory = path
    else:
        playtest = next(
            (
                candidate
                for candidate in (path / "out/target/playtest", path / "target/playtest")
                if candidate.is_dir()
            ),
            path,
        )
        if not playtest.is_dir():
            raise ValueError(f"{playtest}: expected a retained walk output directory")
        matches = list(playtest.glob(f"{WALK}*"))
        if len(matches) != 1:
            raise ValueError(f"{playtest}: expected one {WALK}* directory, found {len(matches)}")
        directory = matches[0]
    if directory.is_symlink() or not directory.is_dir() or directory.name == WALK:
        raise ValueError(f"{directory}: expected a regular tagged walk directory")
    return directory.resolve()


def read_previews(directory, tag):
    shots = dict.fromkeys(shot for _, group in GROUPS for _, shot in group)
    previews = {}
    seen = {}
    for shot in shots:
        path = directory / f"{tag}-{shot}.png"
        if path.is_symlink():
            raise ValueError(f"{path}: expected a regular PNG capture")
        if shot == WIDE_TIMED and not path.exists():
            continue  # Older nine-shot walks have no timed capture.
        frame = read_capture(path, SIZE).convert("RGB")
        # Match the walk checks. Lighting and timed captures may match Original.
        if "-light-" not in shot:
            if all(low == high for low, high in frame.getextrema()):
                raise ValueError(f"{path}: blank Rock City sky screenshot")
        if "-light-" not in shot and shot != WIDE_TIMED:
            digest = sha256(frame.tobytes()).digest()
            if digest in seen:
                raise ValueError(f"duplicate Rock City sky screenshots at {seen[digest]} and {path}")
            seen[digest] = path
        previews[shot] = frame.resize(PREVIEW, Image.Resampling.LANCZOS)
    return previews


def draw_sheet(tag, previews):
    columns = max(len(group) for _, group in GROUPS)
    row_height = GROUP_HEADING + LABELS + PREVIEW[1]
    width = 2 * MARGIN + columns * PREVIEW[0] + (columns - 1) * GAP
    height = HEADER + len(GROUPS) * row_height + (len(GROUPS) - 1) * GAP + MARGIN
    sheet = Image.new("RGB", (width, height), BACKGROUND)
    draw = ImageDraw.Draw(sheet)
    title = ImageFont.load_default(size=30)
    heading = ImageFont.load_default(size=21)
    detail = ImageFont.load_default(size=16)
    draw.text((MARGIN, 15), "Rock City sky and lighting", font=title, fill=TEXT)
    draw.text(
        (MARGIN, 55),
        f"{tag} · {SIZE[0]}x{SIZE[1]} captures at half scale · Requested zooms · Visual inspection only",
        font=detail,
        fill=DETAIL,
    )

    y = HEADER
    for name, group in GROUPS:
        draw.text((MARGIN, y), name, font=heading, fill=TEXT)
        label_y = y + GROUP_HEADING
        for column, (label, shot) in enumerate(group):
            x = MARGIN + column * (PREVIEW[0] + GAP)
            if shot not in previews:
                draw.text((x, label_y), "Timed evidence absent", font=detail, fill=DETAIL)
                continue
            draw.text((x, label_y), label, font=detail, fill=TEXT)
            draw.text((x, label_y + 22), f"{shot}.png", font=detail, fill=DETAIL)
            sheet.paste(previews[shot], (x, label_y + LABELS))
        y += row_height + GAP
    return sheet


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=(
            "Requires Pillow 10.1+. Pass a kept verify job, its out or playtest directory, "
            "or the tagged walk directory itself. Example: "
            "python3 -B tools/rock_sky_sheet.py /path/to/kept-job --output sky.png."
        ),
        allow_abbrev=False,
    )
    parser.add_argument("walk_output", type=Path, help="retained output from one Rock City sky walk")
    parser.add_argument("--output", type=Path, required=True, help="path for a new PNG sheet")
    args = parser.parse_args(argv)
    try:
        directory = walk_directory(args.walk_output)
        tag = directory.name.removeprefix("walk-")
        sheet = draw_sheet(tag, read_previews(directory, tag))
        sources = PngInfo()
        sources.add_text("Walk sky", str(directory))
        with args.output.open("xb") as output:
            sheet.save(output, format="PNG", pnginfo=sources)
    except (OSError, ValueError) as error:
        parser.error(str(error))

    print(f"Wrote {args.output.absolute()} for visual inspection")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
"""Make an offline contact sheet of retained verify captures. Requires Pillow 10.1+."""

import argparse
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont
from PIL.PngImagePlugin import PngInfo


SKELETON = "walk-skeleton"
ROCK_PREVIEW = "walk-rock-preview"
CAPTURES = (
    ("Battle status", SKELETON, "skeleton-start.png"),
    ("Battle status with selection", SKELETON, "skeleton-selected.png"),
    ("Pause menu", SKELETON, "skeleton-pause.png"),
    ("Battle resumed", SKELETON, "skeleton-resumed.png"),
    ("Exit confirmation · Cancel focused", SKELETON, "skeleton-quit-confirm-cancel.png"),
    ("Exit confirmation · Quit focused", SKELETON, "skeleton-quit-confirm-quit.png"),
    ("Settings", SKELETON, "skeleton-settings.png"),
    ("Settings · Apply focused", SKELETON, "skeleton-settings-apply-focus.png"),
    ("Settings · Controls top of list", SKELETON, "skeleton-controls-first.png"),
    ("Settings · Controls bottom of list", SKELETON, "skeleton-controls-last.png"),
    ("Settings · Reduce Motion", SKELETON, "skeleton-settings-reduce-motion.png"),
    ("Settings · Reduce Motion toggled", SKELETON, "skeleton-settings-reduce-motion-toggled.png"),
    ("Rock City · Home before launch", ROCK_PREVIEW, "rock-preview-home-start.png"),
    ("Rock City · First battle", ROCK_PREVIEW, "rock-preview-battle-1.png"),
    ("Rock City · First return home", ROCK_PREVIEW, "rock-preview-home-return-1.png"),
    ("Rock City · Second battle", ROCK_PREVIEW, "rock-preview-battle-2.png"),
    ("Rock City · Second return home", ROCK_PREVIEW, "rock-preview-home-return-2.png"),
)

COLUMNS = 2
PREVIEW_WIDTH, PREVIEW_HEIGHT = 768, 432
LABEL_HEIGHT = 58
MARGIN, GAP, HEADER_HEIGHT = 24, 16, 86
BACKGROUND, PREVIEW_BACKGROUND = "#171b20", "#252c34"
TEXT, DETAIL, MISSING = "#f3f5f7", "#b8c5d0", "#ffcb98"


def playtest_directory(path):
    """Resolve the retained job, its out directory, or the playtest directory."""
    for candidate in (path / "out/target/playtest", path / "target/playtest"):
        if candidate.is_dir():
            return candidate
    if path.is_dir() and (
        path.name == "playtest"
        or (path / SKELETON).is_dir()
        or (path / ROCK_PREVIEW).is_dir()
    ):
        return path
    raise ValueError(f"{path} does not contain a retained playtest directory")


def draw_sheet(slots):
    rows = (len(slots) + COLUMNS - 1) // COLUMNS
    tile_height = LABEL_HEIGHT + PREVIEW_HEIGHT
    width = 2 * MARGIN + COLUMNS * PREVIEW_WIDTH + (COLUMNS - 1) * GAP
    height = HEADER_HEIGHT + rows * tile_height + (rows - 1) * GAP + MARGIN
    sheet = Image.new("RGB", (width, height), BACKGROUND)
    draw = ImageDraw.Draw(sheet)
    header_font = ImageFont.load_default(size=34)
    title_font = ImageFont.load_default(size=23)
    detail_font = ImageFont.load_default(size=16)
    draw.text((MARGIN, 15), "Aetherfall visual evidence", font=header_font, fill=TEXT)
    draw.text((MARGIN, 55), "Retained verify captures", font=detail_font, fill=DETAIL)

    gaps = []
    for index, (label, source, caption) in enumerate(slots):
        row, column = divmod(index, COLUMNS)
        x = MARGIN + column * (PREVIEW_WIDTH + GAP)
        y = HEADER_HEIGHT + row * (tile_height + GAP)
        top = y + LABEL_HEIGHT
        draw.text((x, y + 3), label, font=title_font, fill=TEXT)
        draw.text((x, y + 32), caption, font=detail_font, fill=DETAIL)
        draw.rectangle(
            (x, top, x + PREVIEW_WIDTH - 1, top + PREVIEW_HEIGHT - 1),
            fill=PREVIEW_BACKGROUND,
        )
        try:
            with Image.open(source, formats=["PNG"]) as frame:
                # Load the whole PNG so a truncated capture gets a labeled tile.
                frame.load()
                thumbnail = frame.convert("RGBA")
                thumbnail.thumbnail((PREVIEW_WIDTH, PREVIEW_HEIGHT), Image.Resampling.LANCZOS)
        except FileNotFoundError:
            gap = "Missing frame"
        except (OSError, SyntaxError, Image.DecompressionBombError):
            gap = "Unreadable frame"
        else:
            left = x + (PREVIEW_WIDTH - thumbnail.width) // 2
            centered_top = top + (PREVIEW_HEIGHT - thumbnail.height) // 2
            sheet.paste(thumbnail, (left, centered_top), thumbnail)
            continue
        gaps.append((gap, source))
        draw.text(
            (x + PREVIEW_WIDTH // 2, top + PREVIEW_HEIGHT // 2),
            gap,
            font=title_font,
            fill=MISSING,
            anchor="mm",
        )
    return sheet, gaps


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("verify_output", type=Path, help="retained verify job, out, or playtest path")
    parser.add_argument("--output", type=Path, required=True, help="path for the new PNG contact sheet")
    parser.add_argument("--board11", type=Path, metavar="PNG", help="optional Board 11 style reference")
    args = parser.parse_args(argv)
    try:
        playtest = playtest_directory(args.verify_output).resolve()
        slots = [
            (label, playtest / directory / filename, f"{directory}/{filename}")
            for label, directory, filename in CAPTURES
        ]
        if args.board11 is not None:
            slots.append(("Board 11 · Style reference", args.board11, args.board11.name))
        sheet, gaps = draw_sheet(slots)
        metadata = PngInfo()
        metadata.add_text("Capture directory", str(playtest))
        with args.output.open("xb") as output:
            sheet.save(output, format="PNG", pnginfo=metadata)
    except (OSError, ValueError) as error:
        parser.error(str(error))

    print(f"Capture directory: {playtest}")
    for gap, source in gaps:
        print(f"{gap}: {source}")
    print(f"Wrote {args.output} ({len(slots) - len(gaps)}/{len(slots)} tiles filled)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

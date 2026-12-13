"""Check decoded screenshots from one 1280x720 ordinary Rock City walk."""

import argparse
from pathlib import Path

from PIL import Image, ImageChops


SIZE = (1280, 720)
SHOTS = (
    "home-start", "home-light-dawn", "home-light-night", "home-light-original",
    "sky-on", "sky-off", "home-overview", "bench-open", "bench-progress", "home-closed",
    "home-light-night-before-battle", "battle-1", "home-return-1", "battle-2", "home-return-2",
    "bench-reset",
)
PAUSE_SHOTS = ("home-start-later", "home-pause", "home-pause-later", "home-resumed")

# Regions of the ordinary startup camera and overlay at 1280x720.
TABLE = (300, 60, 950, 460)
SKY = (1024, 520, 1248, 704)
BENCH = (16, 48, 480, 216)  # preview.rs panel, 464 px wide
# Crop the 8 px tracks at the bottom of the cards, below the project labels.
BENCH_BARS = ((44, 179, 231, 187), (265, 179, 452, 187))
# Sample the shared body area below the key hint, titles and date row.
PANEL_BODY = (32, 118, 464, 213)
# The centered Pause dialog opens with Resume focused. Sample inside its brass face.
PAUSE_RESUME_FACE = (500, 314, 780, 342)
MIN_RESUME_BRASS = 5_880  # 75% of the sampled face.

# Ignore small RGB drift and allow sparse moving detail in restored views.
CHANNEL_DELTA = 12
MIN_CHANGED = 25.0
MIN_PANEL_BODY_DIFFERENCE = 8.0  # Home and Bench share most of their slate surface.
MAX_RESTORED = 2.0
MAX_PROGRESS_PANEL_CHANGE = 5.0
MIN_BRASS_GAIN = 32  # About four columns of an eight-pixel-high fill.


def decode_png(path):
    try:
        with Image.open(path, formats=("PNG",)) as image:
            if image.size != SIZE:
                width, height = image.size
                raise ValueError(f"{path}: expected 1280x720 PNG, got {width}x{height}")
            image.verify()
        with Image.open(path, formats=("PNG",)) as image:
            return image.convert("RGB")
    except (OSError, SyntaxError, Image.DecompressionBombError) as error:
        raise ValueError(f"{path}: cannot decode PNG ({error})") from error


def changed_percent(before, after, region=None):
    if region is not None:
        before, after = before.crop(region), after.crop(region)
    red, green, blue = ImageChops.difference(before, after).split()
    largest_delta = ImageChops.lighter(ImageChops.lighter(red, green), blue)
    changed = sum(largest_delta.histogram()[CHANNEL_DELTA:])
    return 100 * changed / (before.width * before.height)


def brass_pixels(image, region):
    # The preview uses the brass accent for the fill and slate for the track.
    channels = [channel.tobytes() for channel in image.crop(region).split()]
    return sum(
        red >= 120 and red - green >= 20 and green - blue >= 25
        for red, green, blue in zip(*channels, strict=True)
    )


def check_walk(directory):
    frames = {shot: decode_png(directory / f"rock-preview-{shot}.png") for shot in SHOTS}
    pause_paths = {shot: directory / f"rock-preview-{shot}.png" for shot in PAUSE_SHOTS}
    # Older walks have none of the timed samples. Once one is present, require all four.
    has_pause_samples = any(path.exists() or path.is_symlink() for path in pause_paths.values())
    if has_pause_samples:
        frames.update({shot: decode_png(path) for shot, path in pause_paths.items()})

    def compare(before, after, label, *, region=None, minimum=0.0, maximum=100.0):
        changed = changed_percent(frames[before], frames[after], region)
        result = f"{label} ({before} -> {after}): {changed:.2f}% changed"
        if not minimum <= changed <= maximum:
            raise ValueError(f"{result}, expected {minimum:g}% to {maximum:g}%")
        return result

    report = [
        compare("home-start", "home-light-dawn", "F4 dawn on Table", region=TABLE, minimum=MIN_CHANGED),
        compare("home-light-dawn", "home-light-night", "F4 night on Table", region=TABLE, minimum=MIN_CHANGED),
        compare("home-start", "home-light-night", "F4 night versus startup", region=TABLE, minimum=MIN_CHANGED),
        compare("home-start", "home-light-original", "F4 reset", maximum=MAX_RESTORED),
        compare("home-light-original", "sky-on", "F6 sky", region=SKY, minimum=MIN_CHANGED),
        compare("home-light-original", "sky-off", "F6 restores sky", region=SKY, maximum=MAX_RESTORED),
        compare("sky-off", "home-overview", "F7 Home opening", region=PANEL_BODY, minimum=MIN_CHANGED),
        compare("home-light-original", "bench-open", "F8 Bench opening", region=BENCH, minimum=MIN_CHANGED),
        compare(
            "home-overview", "bench-open", "F7 Home differs from F8 Bench",
            region=PANEL_BODY, minimum=MIN_PANEL_BODY_DIFFERENCE,
        ),
        compare(
            "bench-open", "bench-progress", "F5 Bench panel stays open",
            region=BENCH, maximum=MAX_PROGRESS_PANEL_CHANGE,
        ),
    ]
    for hall, region in enumerate(BENCH_BARS, 1):
        before = brass_pixels(frames["bench-open"], region)
        after = brass_pixels(frames["bench-progress"], region)
        result = f"F5 Bench {hall} progress (bench-open -> bench-progress): {before} -> {after} brass pixels"
        if after - before < MIN_BRASS_GAIN:
            raise ValueError(f"{result}, expected a gain of at least {MIN_BRASS_GAIN}")
        report.append(result)

        reset = brass_pixels(frames["bench-reset"], region)
        result = (
            f"F9 Bench {hall} reset (bench-open -> bench-progress -> bench-reset): "
            f"{before} -> {after} -> {reset} brass pixels"
        )
        # F5 already proved the advanced fill differs from the original.
        if not 0 < reset == before:
            raise ValueError(f"{result}, expected a visible fill matching bench-open")
        report.append(result)

    report.extend([
        compare("home-start", "home-closed", "F8 after closing Bench", maximum=MAX_RESTORED),
        compare(
            "home-light-night", "home-light-night-before-battle", "F4 night before battle",
            region=TABLE, maximum=MAX_RESTORED,
        ),
    ])
    for number in (1, 2):
        home = f"home-return-{number}"
        report.append(compare(f"battle-{number}", home, f"F9 leaves battle {number}", minimum=MIN_CHANGED))
        report.append(compare("home-start", home, f"F9 restores Home {number}", maximum=MAX_RESTORED))

    # Check the panel body so motion in the rest of Rock City cannot mask the result.
    report.append(compare(
        "bench-open", "bench-reset", "F8 restores Bench panel", region=PANEL_BODY, maximum=MAX_RESTORED,
    ))

    if has_pause_samples:
        report.append(compare("home-start", "home-start-later", "Home before Pause", maximum=MAX_RESTORED))
        before = brass_pixels(frames["home-start-later"], PAUSE_RESUME_FACE)
        opened = brass_pixels(frames["home-pause"], PAUSE_RESUME_FACE)
        result = f"Escape opens Pause (home-start-later -> home-pause): {before} -> {opened} Resume-face brass pixels"
        if not before < MIN_RESUME_BRASS <= opened:
            raise ValueError(f"{result}, expected to reach at least {MIN_RESUME_BRASS} from below")
        report.append(result)
        # Compare the entire settled frame so a fixed menu cannot hide changes in the visible Table.
        report.append(compare("home-pause", "home-pause-later", "Pause stays stable", maximum=0.0))
        report.append(compare("home-start", "home-resumed", "Escape restores Home", maximum=MAX_RESTORED))
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    try:
        for line in check_walk(args.directory):
            print(f"Rock City pixels: {line}")
    except ValueError as error:
        parser.exit(1, f"Rock City pixels: {error}\n")


if __name__ == "__main__":
    main()

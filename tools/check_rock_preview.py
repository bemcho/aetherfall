"""Check decoded screenshots from one 1280x720 ordinary Rock City walk.

The walk also judges its log with `check_bench_clock`. The command line reads screenshots only.
"""

import argparse
from pathlib import Path
import re

from PIL import Image, ImageChops


SIZE = (1280, 720)
VISTA_SHOTS = ("vista-start", "vista-wide", "vista-low", "vista-orbit")
SHOTS = (
    "home-start", "home-light-dawn", "home-light-night", "home-light-original",
    "sky-off", "sky-on", "home-overview", "bench-open", "bench-progress", "home-closed",
    "home-light-night-before-battle", "battle-1", "home-return-1", "battle-2", "home-return-2",
    "bench-return", *VISTA_SHOTS,
)
PAUSE_SHOTS = ("home-start-later", "home-pause", "home-pause-later", "home-resumed")
# A shot the walk takes as a burst has these further captures, a fixed gap apart.
SETTLE_SUFFIXES = ("-settle-1", "-settle-2")

# Regions of the ordinary startup camera and overlay at 1280x720.
TABLE = (300, 60, 950, 460)
SKY = (1024, 520, 1248, 704)
VISTA = (240, 48, 1040, 680)
BENCH = (16, 48, 480, 220)  # preview.rs panel, 464 px wide
# Crop the 8 px tracks below the brass days-left captions.
BENCH_BARS = ((50, 212, 225, 220), (271, 212, 446, 220))
# Sample the shared body area below the key hint, titles and date row.
PANEL_BODY = (32, 118, 464, 220)
# The centered Pause dialog opens with Resume focused. Sample inside its brass face.
PAUSE_RESUME_FACE = (500, 273, 780, 301)
MIN_RESUME_BRASS = 5_880  # 75% of the sampled face.

# Ignore small RGB drift and allow sparse moving detail in restored views.
CHANNEL_DELTA = 12
MIN_CHANGED = 25.0
MIN_PANEL_BODY_DIFFERENCE = 8.0  # Home and Bench share most of their slate surface.
MAX_RESTORED = 2.0
MAX_SKY_RESTORED = 20.0
MAX_HOME_RESTORED = 5.0
MIN_VISTA_CHANGE = 15.0
MAX_PROGRESS_PANEL_CHANGE = 5.0
MIN_BRASS_GAIN = 32  # About four columns of an eight-pixel-high fill.
MIN_BRASS_GREEN_OVER_BLUE = 60  # See `brass_pixels`.

# A bench day falls every 240 ticks of clock time, and F5 steps as far, so its bench day keeps
# the clock's rhythm. The walk starts the Bench shots just after a day of the clock's own.
TICKS_PER_DAY = 240
BENCH_IDS = range(len(BENCH_BARS))  # `BenchId(0)` fills the Bench 1 track.
BENCH_OPENED = "Science Bench opened"
BENCH_ADVANCED = "Science Bench advanced"
BENCH_CLOSED = "Science Bench closed"
INFO_MESSAGE = re.compile(r"^\S+\s+INFO\s+\S+: (.*)$")
BENCH_DAY_MESSAGE = re.compile(r"Home (\d+): BenchDay \{ bench: BenchId\((\d+)\), .+")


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


def percent_text(percent):
    # A change under 0.005% must never print as 0.00%: it still fails a zero limit.
    if percent == 0 or percent >= 0.01:
        return f"{percent:.2f}%"
    return f"{percent:.6f}%"


def settled_frame(directory, shot):
    """Return the first frame of the shot's burst that equals its successor.

    Shadows and lighting can still move a second after a scene change, so the walk
    takes a burst per compared shot. A walk from before bursts has the single frame.
    """
    first = directory / f"rock-preview-{shot}.png"
    later = [directory / f"rock-preview-{shot}{suffix}.png" for suffix in SETTLE_SUFFIXES]
    if not any(path.exists() or path.is_symlink() for path in later):
        return decode_png(first)
    burst = [decode_png(path) for path in (first, *later)]
    smallest_difference = None
    for frame, successor in zip(burst, burst[1:]):
        difference = changed_percent(frame, successor)
        if difference == 0:
            return frame
        if smallest_difference is None or difference < smallest_difference:
            smallest_difference = difference
    raise ValueError(
        f"{shot} never settled: consecutive frames differ by {percent_text(smallest_difference)} at least"
    )


def table_coverage(frame, region=TABLE, minimum=55):
    # Daylight stone is warm or neutral. The cool distant backdrop alone
    # cannot count as a rendered deck during startup.
    crop = frame.crop(region)
    channels = [channel.tobytes() for channel in crop.split()]
    stone = sum(
        min(red, green, blue) >= minimum and red >= blue - 2
        for red, green, blue in zip(*channels, strict=True)
    )
    return 100 * stone / (crop.width * crop.height)


def brass_pixels(image, region):
    # The preview uses the brass accent for the fill and slate for the track.
    # Green over blue sets brass apart from the Table's sand under the warm Rock City sun.
    # Measured in the closed and open Resume face of verify 0fe93fa7: sand about
    # (186, 153, 118), green - blue 35 (99th percentile 38); brass about (213, 168, 71),
    # green - blue 94 (at least 89). The theme's brass stops give 84 or more.
    channels = [channel.tobytes() for channel in image.crop(region).split()]
    return sum(
        red >= 120 and red - green >= 20 and green - blue >= MIN_BRASS_GREEN_OVER_BLUE
        for red, green, blue in zip(*channels, strict=True)
    )


def info_messages(log_text):
    return [match[1] for line in log_text.splitlines() if (match := INFO_MESSAGE.match(line))]


def bench_days(messages):
    """The (tick, bench) of each bench day in `messages`, in log order."""
    return [
        (int(match[1]), int(match[2])) for message in messages
        if (match := BENCH_DAY_MESSAGE.fullmatch(message))
    ]


def split_at_the_bench_shots(messages):
    """The lines before the Bench first opened, and those from then to its last close."""
    try:
        opened = messages.index(BENCH_OPENED)
        closed = len(messages) - 1 - messages[::-1].index(BENCH_CLOSED)
    except ValueError:
        raise ValueError("the Science Bench did not both open and close") from None
    return messages[:opened], messages[opened + 1:closed]


def last_clock_day_tick(before_the_bench):
    days = bench_days(before_the_bench)
    if not days:
        raise ValueError("no natural bench day before the Science Bench opened")
    tick, _ = days[-1]
    return tick


def too_slow(when, tick):
    return ValueError(
        f"the walk was too slow: the clock's own day fell among the Bench shots, {when}, at tick {tick}"
    )


def only_day_after_f5(shots):
    """The bench days among the Bench shots, once none of them can be the clock's own."""
    if BENCH_ADVANCED not in shots:
        raise ValueError("F5 did not advance the Science Bench")
    advanced = shots.index(BENCH_ADVANCED)
    if early := bench_days(shots[:advanced]):
        raise too_slow("between opening and F5", early[0][0])
    days = bench_days(shots[advanced + 1:])
    ticks = list(dict.fromkeys(tick for tick, _ in days))
    if len(ticks) > 1:
        raise too_slow("after F5's", ticks[1])
    return days


def bench_names(benches):
    return ", ".join(f"Bench {bench + 1}" for bench in benches) or "none"


def f5_day_tick(days):
    benches = sorted(bench for _, bench in days)
    if benches != list(BENCH_IDS):
        raise ValueError(
            f"wrong number of bench days from F5: expected one for each of {bench_names(BENCH_IDS)}; "
            f"got {bench_names(benches)}"
        )
    tick, _ = days[0]
    return tick


def check_bench_clock(log_text):
    """Check that F5 alone moved the Bench: its day is the only one from opening to the last close."""
    before_the_bench, shots = split_at_the_bench_shots(info_messages(log_text))
    clock_tick = last_clock_day_tick(before_the_bench)
    tick = f5_day_tick(only_day_after_f5(shots))
    if tick != clock_tick + TICKS_PER_DAY:
        raise ValueError(
            f"F5's bench day is at tick {tick}, expected tick {clock_tick + TICKS_PER_DAY}, "
            f"one day after the clock's at tick {clock_tick}"
        )
    return [f"F5 gave every Bench its own day at tick {tick}, one day after the clock's at tick {clock_tick}"]


def check_walk(directory):
    frames = {shot: settled_frame(directory, shot) for shot in SHOTS}
    pause_paths = [directory / f"rock-preview-{shot}.png" for shot in PAUSE_SHOTS]
    # Older walks have none of the timed samples. Once one is present, require all four.
    has_pause_samples = any(path.exists() or path.is_symlink() for path in pause_paths)
    if has_pause_samples:
        frames.update({shot: settled_frame(directory, shot) for shot in PAUSE_SHOTS})

    def compare(before, after, label, *, region=None, minimum=0.0, maximum=100.0):
        changed = changed_percent(frames[before], frames[after], region)
        result = f"{label} ({before} -> {after}): {percent_text(changed)} changed"
        if not minimum <= changed <= maximum:
            raise ValueError(f"{result}, expected {minimum:g}% to {maximum:g}%")
        return result

    def restore_home(before, after, label):
        return [
            compare(before, after, label, region=TABLE, maximum=MAX_RESTORED),
            compare(before, after, f"{label} across view", maximum=MAX_HOME_RESTORED),
            compare(before, after, f"{label} sky", region=SKY, maximum=MAX_SKY_RESTORED),
        ]

    report = [
        compare("home-start", "home-light-dawn", "F4 dawn on Table", region=TABLE, minimum=MIN_CHANGED),
        compare("home-light-dawn", "home-light-night", "F4 night on Table", region=TABLE, minimum=MIN_CHANGED),
        compare("home-start", "home-light-night", "F4 night versus startup", region=TABLE, minimum=MIN_CHANGED),
        *restore_home("home-start", "home-light-original", "F4 reset"),
        compare("home-light-original", "sky-off", "F6 sky off", region=SKY, minimum=MIN_CHANGED),
        compare("home-light-original", "sky-off", "F6 keeps Table with sky off", region=TABLE, maximum=MAX_RESTORED),
        compare("sky-off", "sky-on", "F6 sky on", region=SKY, minimum=MIN_CHANGED),
        *restore_home("home-light-original", "sky-on", "F6 restores sky"),
        compare("sky-on", "home-overview", "F7 Home opening", region=PANEL_BODY, minimum=MIN_CHANGED),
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

        restored = brass_pixels(frames["bench-return"], region)
        result = (
            f"F9 Bench {hall} retains progress (bench-open -> bench-progress -> bench-return): "
            f"{before} -> {after} -> {restored} brass pixels"
        )
        if before <= 0 or restored != after:
            raise ValueError(f"{result}, expected a visible initial fill and a return matching bench-progress")
        report.append(result)

    report.extend([
        *restore_home("home-start", "home-closed", "F8 after closing Bench"),
        compare(
            "home-light-night", "home-light-night-before-battle", "F4 night before battle",
            region=TABLE, maximum=MAX_RESTORED,
        ),
    ])
    for number in (1, 2):
        home = f"home-return-{number}"
        report.append(compare(f"battle-{number}", home, f"F9 leaves battle {number}", minimum=MIN_CHANGED))
        report.extend(restore_home("home-start", home, f"F9 restores Home {number}"))

    # Check the panel body so motion in the rest of Rock City cannot mask the result.
    report.append(compare(
        "bench-progress", "bench-return", "F8 restores Bench panel", region=PANEL_BODY, maximum=MAX_RESTORED,
    ))

    if has_pause_samples:
        report.extend(restore_home("home-start", "home-start-later", "Home before Pause"))
        before = brass_pixels(frames["home-start-later"], PAUSE_RESUME_FACE)
        opened = brass_pixels(frames["home-pause"], PAUSE_RESUME_FACE)
        result = f"Escape opens Pause (home-start-later -> home-pause): {before} -> {opened} Resume-face brass pixels"
        if not before < MIN_RESUME_BRASS <= opened:
            raise ValueError(f"{result}, expected to reach at least {MIN_RESUME_BRASS} from below")
        report.append(result)
        # Compare the entire settled frame so a fixed menu cannot hide changes in the visible Table.
        report.append(compare("home-pause", "home-pause-later", "Pause stays stable", maximum=0.0))
        report.extend(restore_home("home-start", "home-resumed", "Escape restores Home"))

    report.extend(restore_home("home-start", "vista-start", "Bench closes before vista"))
    for before, after, label in zip(
        VISTA_SHOTS[:-1], VISTA_SHOTS[1:], ("Wheel zooms out", "RMB lowers pitch", "RMB changes heading"), strict=True,
    ):
        # Reject empty captures even when their pixels differ from the prior view.
        sample = frames[after].crop(VISTA).resize((16, 9))
        if all(high - low < 24 for low, high in sample.getextrema()):
            raise ValueError(f"{label} ({after}): expected visible landscape detail")
        report.append(compare(before, after, label, region=VISTA, minimum=MIN_VISTA_CHANGE))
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

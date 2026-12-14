r"""Extract evidence stills from a retained shell-fight-motion or shell-edge-motion MP4.

    python3 -B tools/shell_motion_frames.py retained/shell-fight-motion.mp4 review-stills \
        activation=12.41 contact=12.57 immersion=13.08 handoff=12.40 \
        handoff-plus-0_10=12.50 handoff-plus-0_25=12.65 \
        handoff-plus-0_50=12.90 handoff-plus-1_0=13.40

These are example times. For each take, independently align the event
evidence to that MP4 using a shared timestamp reference or visible sync
marker. Use the retained logs, frame trace and footage to establish that
correspondence. Supply activation, contact, immersion and handoff times in
seconds relative to the first presented frame of that MP4. Supply each
handoff offset as a separate NAME=SECONDS argument, adding 0.10, 0.25, 0.50
and 1.0 to the aligned handoff time before invoking this tool. Include only
events you can locate on the video timeline. Keep the alignment evidence
with the take. Tick rate, average FPS, sleeps and shot order cannot establish
the alignment.

Use local ffprobe and ffmpeg on PATH and an output directory that does not
exist yet. Labels start with an ASCII letter or digit and use at most 64
letters, digits, hyphens or underscores. Labels are unique ignoring case.
Use decimal seconds between zero and the last frame's relative timestamp.

Each label gets a PNG, even if several requests choose the same frame.
The first video stream supplies the presentation timestamps. A tie goes
to the earlier frame. frames.csv lists the PNG, requested and actual
relative seconds, signed error (actual minus requested), and zero-based
decoded frame index in the first video stream.
"""

import argparse
from bisect import bisect_left
import csv
from decimal import Decimal
from fractions import Fraction
import json
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory


def parse_events(arguments):
    events = []
    seen = set()
    for argument in arguments:
        label, _, seconds = argument.partition("=")
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}", label):
            raise ValueError(f"unsafe event label {label!r}")
        if label.lower() in seen:
            raise ValueError(f"duplicate event label {label!r}")
        if not re.fullmatch(r"[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)", seconds):
            raise ValueError(f"{label}: expected NAME=SECONDS with finite decimal seconds")
        seen.add(label.lower())
        events.append((label, Decimal(seconds)))
    return events


def run_media(command, *, cwd=None):
    result = subprocess.run(
        command, cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True,
        encoding="utf-8", errors="replace",
    )
    # Both tools run at error log level. ffprobe can log decode errors
    # and still return success with an incomplete frame list.
    if result.returncode or result.stderr.strip():
        reason = result.stderr.strip() or f"exit status {result.returncode}"
        raise ValueError(f"{command[0]}: {reason}")
    return result.stdout


def relative_times(probe):
    try:
        (stream,) = probe["streams"]
        ratio = stream["time_base"]
        if not re.fullmatch(r"[0-9]+/[0-9]+", ratio):
            raise ValueError("expected an integer time base ratio")
        time_base = Fraction(ratio)
        frames = probe["frames"]
    except (KeyError, TypeError, ValueError, ZeroDivisionError) as error:
        raise ValueError("invalid first video stream timeline") from error
    if time_base <= 0 or not isinstance(frames, list) or not frames:
        raise ValueError("expected a positive video time base and at least one frame")

    timestamps = []
    for index, frame in enumerate(frames):
        pts = frame.get("pts") if isinstance(frame, dict) else None
        if type(pts) is not int:
            raise ValueError(f"frame {index}: missing or invalid presentation timestamp")
        if timestamps and pts <= timestamps[-1]:
            raise ValueError(f"frame {index}: presentation timestamps must strictly increase")
        timestamps.append(pts)
    return [(pts - timestamps[0]) * time_base for pts in timestamps]


def nearest_frame(times, requested):
    if requested < 0 or requested > times[-1]:
        raise ValueError(f"time is outside the presented range 0..{decimal_seconds(times[-1])} s")
    right = bisect_left(times, requested)
    if right and requested - times[right - 1] <= times[right] - requested:
        return right - 1
    return right


def decimal_seconds(value):
    return Decimal(value.numerator) / Decimal(value.denominator)


def decode_frames(source, scratch, indices):
    # Filter by decoded index, with no seeking or frame-rate conversion.
    # Select once in presentation order, including when labels share a frame.
    select = "+".join(f"eq(n\\,{index})" for index in indices)
    run_media(
        [
            "ffmpeg", "-v", "error", "-nostdin", "-n", "-xerror",
            "-protocol_whitelist", "file", "-err_detect", "explode",
            "-reinit_filter", "0", "-i", str(source), "-map", "0:v:0",
            "-vf", f"select={select}", "-fps_mode", "passthrough",
            "-c:v", "png", "-threads", "1", "-f", "image2", "-start_number", "0",
            "frame-%d.png",
        ],
        cwd=scratch,
    )
    decoded = {}
    for number, index in enumerate(indices):
        png = scratch / f"frame-{number}.png"
        if not png.is_file() or png.stat().st_size == 0:
            raise ValueError(f"missing or empty PNG for decoded frame {index}")
        decoded[index] = png
    return decoded


def extract(source, output, events):
    source = source.resolve(strict=True)
    if not source.is_file():
        raise ValueError(f"expected a local video file: {source}")
    output.mkdir()

    probe = run_media(
        [
            "ffprobe", "-v", "error", "-protocol_whitelist", "file",
            "-select_streams", "v:0", "-show_frames", "-show_streams",
            "-show_entries", "stream=time_base:frame=pts", "-of", "json", str(source),
        ]
    )
    times = relative_times(json.loads(probe))
    picks = []
    for label, requested in events:
        requested_fraction = Fraction(requested)
        try:
            index = nearest_frame(times, requested_fraction)
        except ValueError as error:
            raise ValueError(f"{label}={requested}: {error}") from error
        actual = times[index]
        error = decimal_seconds(actual - requested_fraction)
        picks.append(
            (f"{label}.png", requested, decimal_seconds(actual), f"{error:+f}", index)
        )

    with TemporaryDirectory(dir=output) as temp:
        decoded = decode_frames(source, Path(temp), sorted({pick[-1] for pick in picks}))
        for png, _, _, _, index in picks:
            shutil.copyfile(decoded[index], output / png)
    report = output / "frames.csv"
    with report.open("x", encoding="utf-8", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(["png", "requested_s", "actual_s", "error_s", "frame_index"])
        writer.writerows(picks)
    return report


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("video", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("events", nargs="+", metavar="NAME=SECONDS")
    args = parser.parse_args()
    try:
        report = extract(args.video, args.output, parse_events(args.events))
    except (OSError, ValueError) as error:
        parser.exit(1, f"{parser.prog}: {error}\n")
    print(report)


if __name__ == "__main__":
    main()

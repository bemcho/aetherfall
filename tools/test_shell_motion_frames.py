import csv
from fractions import Fraction
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import shell_motion_frames as motion


def probe_data(*timestamps, time_base="1/100"):
    return {
        "streams": [{"time_base": time_base}],
        "frames": [{"pts": pts} for pts in timestamps],
    }


class TimelineTests(unittest.TestCase):
    def test_nonzero_start_variable_spacing_and_exact_midpoint(self):
        start = 2**53
        times = motion.relative_times(probe_data(start, start + 10, start + 40))
        self.assertEqual(times, [Fraction(0), Fraction("0.10"), Fraction("0.40")])
        for request, index in (
            ("0", 0), ("0.24", 1), ("0.25", 1), ("0.25000000000000000001", 2),
            ("0.40", 2),
        ):
            with self.subTest(request=request):
                self.assertEqual(motion.nearest_frame(times, Fraction(request)), index)

    def test_one_frame_and_negative_origin(self):
        times = motion.relative_times(probe_data(-5))
        self.assertEqual(motion.nearest_frame(times, Fraction(0)), 0)
        with self.assertRaises(ValueError):
            motion.nearest_frame(times, Fraction("0.01"))

    def test_rejects_invalid_timeline_without_skipping_or_sorting(self):
        for data in (
            {}, probe_data(), probe_data(10, None), probe_data(10, "NaN"),
            probe_data(10, 10), probe_data(10, 9), probe_data(10, 10.1),
            probe_data(10, time_base="0/1"), probe_data(10, time_base="1/0"),
            probe_data(10, time_base=0.01), probe_data(10, time_base=float("inf")),
            {"streams": [{"time_base": "1/100"}], "frames": [{"pts_time": "1.0"}]},
        ):
            with self.subTest(data=data), self.assertRaises(ValueError):
                motion.relative_times(data)

    def test_rejects_requests_outside_presented_frames(self):
        times = motion.relative_times(probe_data(20, 70))
        for time in ("-0.001", "0.501"):
            with self.subTest(time=time), self.assertRaises(ValueError):
                motion.nearest_frame(times, Fraction(time))


class InputTests(unittest.TestCase):
    def test_rejects_unsafe_labels_duplicates_and_nonfinite_times(self):
        for events in (
            ["../contact=0"], ["foo/bar=0"], ["-contact=0"], ["contact.png=0"],
            ["=0"], ["contact"], ["contact="], ["contact=0", "contact=1"],
            ["Contact=0", "contact=1"], ["contact=NaN"], ["contact=Infinity"],
            ["contact=-Infinity"], ["contact=1/10"],
        ):
            with self.subTest(events=events), self.assertRaises(ValueError):
                motion.parse_events(events)

    def test_does_not_reuse_an_existing_directory(self):
        with TemporaryDirectory() as temp:
            path = Path(temp)
            source = path / "shell-edge-motion.mp4"
            source.write_bytes(b"retained")
            with self.assertRaises(FileExistsError):
                motion.extract(source, path, motion.parse_events(["contact=0"]))
            self.assertEqual(list(path.iterdir()), [source])
            self.assertEqual(source.read_bytes(), b"retained")

    def test_rejects_decoder_failure_and_missing_images(self):
        probe = subprocess.CompletedProcess(
            ["ffprobe"], 0, stdout=json.dumps(probe_data(100)), stderr=""
        )
        for status, diagnostic, error in (
            (1, "decoding failed", "decoding failed"),
            (0, "corrupt packet", "corrupt packet"),
            (0, "", "missing or empty"),
        ):
            with self.subTest(status=status, diagnostic=diagnostic), TemporaryDirectory() as temp:
                root = Path(temp)
                source = root / "shell-fight-motion.mp4"
                source.write_bytes(b"retained")
                output = root / "stills"
                decode = subprocess.CompletedProcess(
                    ["ffmpeg"], status, stdout="", stderr=diagnostic
                )
                with patch.object(motion.subprocess, "run", side_effect=[probe, decode]):
                    with self.assertRaisesRegex(ValueError, error):
                        motion.extract(source, output, motion.parse_events(["handoff=0"]))
                self.assertEqual(source.read_bytes(), b"retained")
                self.assertEqual(list(output.glob("*")), [])


class VideoTests(unittest.TestCase):
    def test_extracts_first_stream_pixels_and_reports_relative_offsets(self):
        with TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / "shell-edge-motion.mp4"
            output = root / "motion review %03d"
            colors = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 0)]
            raw_frames = b"".join(bytes(color) * (16 * 16) for color in colors)
            # First stream presents at 2.0, 2.1, 2.4 and 2.9 s. The second
            # stream has different colors and is marked as the default.
            subprocess.run(
                [
                    "ffmpeg", "-v", "error", "-f", "rawvideo", "-pixel_format", "rgb24",
                    "-video_size", "16x16", "-framerate", "10", "-i", "pipe:0",
                    "-map", "0:v", "-map", "0:v", "-filter:v:0", "setpts=20+N*N",
                    "-filter:v:1", "negate", "-disposition:v:0", "0",
                    "-disposition:v:1", "default", "-fps_mode", "passthrough",
                    "-pix_fmt", "yuv420p", "-c:v", "mpeg4", "-bf:v:0", "1",
                    "-q:v", "1", "-threads", "1", str(source),
                ],
                input=raw_frames, capture_output=True, check=True,
            )
            timestamps = subprocess.run(
                [
                    "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_frames",
                    "-show_entries", "frame=pts_time", "-of", "csv=p=0", str(source),
                ],
                capture_output=True, text=True, check=True,
            )
            self.assertEqual(
                [Fraction(line) for line in timestamps.stdout.splitlines()],
                [Fraction("2.0"), Fraction("2.1"), Fraction("2.4"), Fraction("2.9")],
            )
            video_bytes = source.read_bytes()
            trace = root / "frames.csv"
            trace.write_text("retained frame trace\n")

            result = subprocess.run(
                [
                    sys.executable, "-B", str(Path(motion.__file__).resolve()),
                    str(source), str(output), "immersion=0.82", "activation=0",
                    "handoff-plus-0_10=0.25", "handoff-plus-0_25=0.40", "contact=0.13",
                ],
                capture_output=True, text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            with (output / "frames.csv").open(newline="") as report:
                rows = list(csv.DictReader(report))
            expected = [
                ("immersion.png", "0.82", "0.9", "0.08", 3),
                ("activation.png", "0", "0", "0", 0),
                ("handoff-plus-0_10.png", "0.25", "0.1", "-0.15", 1),
                ("handoff-plus-0_25.png", "0.40", "0.4", "0", 2),
                ("contact.png", "0.13", "0.1", "-0.03", 1),
            ]
            self.assertEqual(
                [
                    (
                        row["png"], Fraction(row["requested_s"]), Fraction(row["actual_s"]),
                        Fraction(row["error_s"]), int(row["frame_index"]),
                    )
                    for row in rows
                ],
                [
                    (png, Fraction(requested), Fraction(actual), Fraction(error), index)
                    for png, requested, actual, error, index in expected
                ],
            )
            self.assertEqual(
                {path.name for path in output.iterdir()},
                {"frames.csv", *(row[0] for row in expected)},
            )
            for png, _, _, _, index in expected:
                with self.subTest(png=png):
                    result = subprocess.run(
                        [
                            "ffmpeg", "-v", "error", "-pattern_type", "none",
                            "-i", str(output / png),
                            "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24",
                            "-threads", "1", "pipe:1",
                        ],
                        capture_output=True,
                    )
                    self.assertEqual(result.returncode, 0, result.stderr.decode())
                    target = bytes(colors[index]) * (16 * 16)
                    self.assertEqual(len(result.stdout), len(target))
                    self.assertLessEqual(max(abs(a - b) for a, b in zip(result.stdout, target)), 4)
            self.assertEqual(
                (output / "contact.png").read_bytes(),
                (output / "handoff-plus-0_10.png").read_bytes(),
            )
            self.assertEqual(source.read_bytes(), video_bytes)
            self.assertEqual(trace.read_text(), "retained frame trace\n")

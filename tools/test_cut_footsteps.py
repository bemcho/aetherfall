"""Footstep recipe and delivered clips. The private raw library is not needed."""
from collections import Counter
import json
from pathlib import Path
import tempfile
import unittest

import numpy as np

from cut_footsteps import (FRAMES, MS, RATE, SOURCE_HASHES, TAKES, append_credits,
                           cut, ffmpeg, loudness, onset_ms)


ROOT = Path(__file__).resolve().parents[1]
AUDIO = ROOT / "assets/audio"
COUNTS = dict(paving=6, stairs=8, gravel=8, earth=8, grass=6, planks=6)


class Footsteps(unittest.TestCase):
    def test_selection_and_windows(self):
        numbers = [22, 23, 24, 25, 26, 27, 28, 30, 31]
        ends = [3500, 22000, 2700, 22000, 22000, 22000, 22000, 4352, 2500]
        self.assertEqual([row[0] for row in TAKES], numbers)
        self.assertEqual(set(SOURCE_HASHES), set(numbers))
        counts = Counter()
        for (_, group, source, _, starts, length), end in zip(TAKES, ends):
            self.assertNotIn(source, ("dirt-one", "leaves-in-wind"))
            counts[group] += len(starts)
            self.assertGreaterEqual(starts[0], 0)
            for a, b in zip(starts, starts[1:]):
                self.assertLessEqual(a + length, b)
            self.assertGreaterEqual(end - starts[-1], 200)
        self.assertEqual(counts, COUNTS)

    def test_end_of_excerpt_and_fades(self):
        source = np.ones(2500 * MS, dtype="<f4")
        clip, end = cut(source, 2263, 335)
        self.assertEqual(end, len(source))
        self.assertEqual(len(clip), FRAMES)
        self.assertEqual(clip[0], 0.)
        self.assertEqual(clip[MS], 1.)
        self.assertFalse(clip[237 * MS - 1:].any())
        self.assertTrue((source == 1.).all())
        for start in [-1, 2400, 2500]:
            with self.assertRaises(ValueError):
                cut(source, start, 335)

    def test_detect_delayed_or_missing_strike(self):
        delayed = np.zeros(FRAMES, dtype="<f4")
        with self.assertRaises(ValueError):
            onset_ms(delayed)
        delayed[7 * MS] = .9
        self.assertEqual(onset_ms(delayed), 7)

    def test_credit_rows_preserved_on_rerun(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "credits.ron"
            path.write_text('[\n    ("original",),\n]\n')
            for _ in range(2):
                append_credits(path, ['    ("step",),'])
            self.assertEqual(path.read_text(), '[\n    ("original",),\n    ("step",),\n]\n')

    def test_each_recording_has_attribution(self):
        credits = (ROOT / "data/home/credits.ron").read_text().splitlines()
        notes = (AUDIO / "SOURCES.md").read_text()
        for number, _, _, title, _, _ in TAKES:
            line, = [s for s in credits if s.startswith(f'    ("{title}",')]
            name, author, licence, url, page, edits = json.loads("[" + line.strip()[1:-2] + "]")
            self.assertEqual(licence, "CC BY 4.0" if number == 28 else "CC0")
            for value in (name, author, page, url):
                self.assertIn(value, notes)
            self.assertIn("cut", edits)

    def test_delivered_contacts(self):
        paths = sorted((AUDIO / "footsteps").glob("*.ogg"))
        expected = {f"{group}-{i}.ogg" for group, n in COUNTS.items() for i in range(1, n + 1)}
        self.assertEqual({p.name for p in paths}, expected)
        levels, waveforms = [], []
        for path in paths:
            with self.subTest(path=path.name):
                result = ffmpeg("-i", path, "-f", "f32le", "-")
                self.assertIn(b"Audio: vorbis, 48000 Hz, mono", result.stderr)
                samples = np.frombuffer(result.stdout, dtype="<f4")
                self.assertTrue(.4 <= len(samples) / RATE <= .7)
                self.assertLessEqual(onset_ms(samples), 5)
                self.assertLess(np.max(np.abs(samples[-5 * MS:])), .001)
                level, peak = loudness(samples)
                self.assertLessEqual(peak, -3.)
                self.assertAlmostEqual(level, -31., delta=.5)
                levels.append(level)
                # Compare normalized attack waveforms, independent of tags or gain.
                hit = samples[:200 * MS]
                waveforms.append(hit / np.linalg.norm(hit))
        self.assertLessEqual(max(levels) - min(levels), 1.5)
        similarities = np.array(waveforms) @ np.array(waveforms).T
        np.fill_diagonal(similarities, 0)
        self.assertLess(np.abs(similarities).max(), .99)

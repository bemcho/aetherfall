from pathlib import Path
import tempfile
import unittest

import numpy as np

from cut_nature_sounds import RATE, TITLES, cuts_for, fade


class TestCuts(unittest.TestCase):
    def test_recut_preserves_every_other_credit(self):
        from cut_nature_sounds import append_credits
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "credits.ron"
            voice = '    ("Field cricket",),'
            steps = '    ("Boots",),'
            append_credits(path, [steps])
            append_credits(path, [voice])
            append_credits(path, [voice])
            self.assertEqual(path.read_text().splitlines(), ["[", steps, voice, "]"])
            path.write_text("bad list")
            with self.assertRaises(ValueError):
                append_credits(path, [voice])
            self.assertEqual(path.read_text(), "bad list")

    @classmethod
    def setUpClass(cls):
        cls.samples = np.sin(np.arange(22 * RATE) * 0.1).astype("float32")

    def test_only_the_heard_stretch(self):
        for name in TITLES:
            for a, b in cuts_for(name, self.samples):
                self.assertTrue(0 <= a < b <= len(self.samples))
        with self.assertRaises(ValueError):
            cuts_for("blackbird", self.samples[:RATE])

    def test_fades_at_both_ends(self):
        for a, b in cuts_for("field-cricket", self.samples):
            samples = fade(self.samples[a:b])
            self.assertLess(max(abs(samples[0]), abs(samples[-1])), 0.01)
            self.assertGreater(np.max(np.abs(samples)), 0.9)

    def test_water_uses_two_disjoint_halves_of_each_approved_excerpt(self):
        for name in ("brook", "waterfall-small"):
            self.assertEqual(cuts_for(name, self.samples),
                             [(0, 11 * RATE), (11 * RATE, 22 * RATE)])
            with self.assertRaises(ValueError):
                cuts_for(name, self.samples[:-1])

    def test_refused_recordings(self):
        for name in ("leaves-in-wind", "step-dirt-one", "step-grass"):
            with self.assertRaises(ValueError):
                cuts_for(name, self.samples)

    def test_same_samples_same_cuts(self):
        self.assertEqual(cuts_for("blackbird", self.samples),
                         cuts_for("blackbird", self.samples.copy()))

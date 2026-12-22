"""The frame of the speed suite: it refuses without the card to itself, and runs what it is asked."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


SPEED = Path(__file__).resolve().parent
FRAME = ("speed.sh", "run_all.sh")
MEASUREMENTS = sorted(path for path in SPEED.glob("*.sh") if path.name not in FRAME)


ALONE = {"PWQ_GPU_TARGET": "90", "PWQ_GPU_EXCLUSIVE": "1"}


def environment(folder, claim):
    env = {name: value for name, value in os.environ.items() if not name.startswith("PWQ_")}
    env.update(PWQ_TREE=str(folder), PWQ_OUT=str(folder))
    return env | claim


def run(script, *names, folder, claim):
    return subprocess.run(["bash", script, *names], env=environment(folder, claim), cwd=folder,
                          capture_output=True, text=True, timeout=30)


class SpeedSuite(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        for name in FRAME:
            shutil.copy(SPEED / name, self.folder)
        self.ran = self.folder / "ran.txt"

    def measurement(self, name, code=0):
        (self.folder / f"{name}.sh").write_text(f"echo {name} >> '{self.ran}'\nexit {code}\n")

    def suite(self, *names, claim=ALONE):
        return run(self.folder / "run_all.sh", *names, folder=self.folder, claim=claim)

    def names_run(self):
        return self.ran.read_text().split() if self.ran.exists() else []

    def test_runs_every_measurement_in_the_folder(self):
        self.measurement("steam")
        self.measurement("clouds")
        result = self.suite()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.names_run(), ["clouds", "steam"])

    def test_runs_only_the_named_measurements(self):
        self.measurement("steam")
        self.measurement("clouds")
        self.assertEqual(self.suite("steam").returncode, 0)
        self.assertEqual(self.names_run(), ["steam"])

    def test_refuses_an_unknown_name_before_it_runs_any(self):
        self.measurement("steam")
        result = self.suite("steam", "stem")
        self.assertEqual(result.returncode, 1)
        self.assertIn("no measurement named stem", result.stderr)
        self.assertEqual(self.names_run(), [])

    def test_a_failure_stops_no_other_and_fails_the_suite(self):
        self.measurement("clouds", code=1)
        self.measurement("steam")
        result = self.suite()
        self.assertEqual(result.returncode, 1)
        self.assertIn("failed: clouds", result.stderr)
        self.assertEqual(self.names_run(), ["clouds", "steam"])

    def test_an_empty_folder_is_no_success(self):
        self.assertEqual(self.suite().returncode, 1)

    def test_refuses_without_the_card_to_itself(self):
        self.measurement("steam")
        for missing in ALONE:
            with self.subTest(missing=missing):
                claim = {name: value for name, value in ALONE.items() if name != missing}
                result = self.suite(claim=claim)
                self.assertEqual(result.returncode, 1)
                self.assertIn("needs the graphics card to itself", result.stderr)
                self.assertEqual(self.names_run(), [])

    def test_every_measurement_refuses_on_its_own_too(self):
        for script in MEASUREMENTS:
            with self.subTest(script.name):
                result = run(script, folder=self.folder, claim={})
                self.assertEqual(result.returncode, 1)
                self.assertIn("needs the graphics card to itself", result.stderr)

    def test_the_card_log_ends_with_its_run(self):
        fake = self.folder / "bin"
        fake.mkdir()
        (fake / "nvidia-smi").write_text("#!/bin/sh\necho sample\nexec sleep 30\n")
        (fake / "nvidia-smi").chmod(0o755)
        script = self.folder / "card.sh"
        script.write_text(
            f"set -eu\n. '{self.folder}/speed.sh'\nPATH='{fake}':$PATH\n"
            "speed_record_card card.csv\npid=$speed_card_log\n"
            "until [ -s card.csv ]; do sleep 0.05; done\n"
            "speed_stop_card_log\nspeed_stop_card_log\n! kill -0 $pid 2>/dev/null\n")
        result = run(script, folder=self.folder, claim=ALONE)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.folder / "card.csv").read_text(), "sample\n")


if __name__ == "__main__":
    unittest.main()

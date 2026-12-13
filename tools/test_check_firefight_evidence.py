"""Test the offline inventory against temporary retained job directories."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).with_name("check_firefight_evidence.py").resolve()
REQUIRED = (
    "firefight-start.png",
    "firefight-selected.png",
    "firefight-recalled.png",
    "firefight-attack_mode.png",
    "firefight-advancing.png",
    "firefight-contact.png",
    "firefight-holding.png",
    "firefight-late.png",
)


class FirefightEvidenceTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.job = Path(scratch.name) / "retained job"
        self.walk = self.job / "out/target/playtest/walk-firefight"

    def inventory(self):
        return subprocess.run(
            [sys.executable, str(SCRIPT), str(self.job)], capture_output=True, text=True
        )

    def write_captures(self):
        self.walk.mkdir(parents=True)
        for name in REQUIRED:
            (self.walk / name).write_bytes(b"nonempty capture stand-in")

    def test_complete_inventory_still_requires_human_review(self):
        self.write_captures()

        result = self.inventory()

        self.assertEqual(result.returncode, 0, result.stderr)
        for name in REQUIRED:
            self.assertIn(f"PRESENT  {name}", result.stdout)
        self.assertIn("Capture inventory complete (8/8 required stills present)", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)
        for item in (
            "tracers", "readouts", "high cover", "hidden East squads", "box selection",
            "under-attack ping", "attack-move halt",
        ):
            self.assertIn(item, result.stdout)
        self.assertIn("Dedicated captures at 200 m and 1,500 m are missing", result.stdout)
        self.assertIn("A staged off-screen attack is missing", result.stdout)

    def test_incomplete_inventory_reports_all_unusable_captures(self):
        self.write_captures()
        (self.walk / "firefight-contact.png").unlink()
        (self.walk / "firefight-holding.png").write_bytes(b"")
        late = self.walk / "firefight-late.png"
        late.unlink()
        late.mkdir()
        (self.walk / "firefight-other.png").write_bytes(b"extra capture")

        result = self.inventory()

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("MISSING  firefight-contact.png", result.stdout)
        self.assertIn("EMPTY  firefight-holding.png", result.stdout)
        self.assertIn("NOT A REGULAR FILE  firefight-late.png", result.stdout)
        self.assertIn("Capture inventory incomplete (5/8 required stills present)", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)

    def test_absent_retained_directory_lists_every_missing_capture(self):
        result = self.inventory()

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(str(self.walk), result.stdout)
        for name in REQUIRED:
            self.assertIn(f"MISSING  {name}", result.stdout)
        self.assertIn("Capture inventory incomplete (0/8 required stills present)", result.stdout)


if __name__ == "__main__":
    unittest.main()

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
ZOOM_FRAMES = {
    "firefight-200m": ("firefight-200m-contact.png", "firefight-200m-tracers.png"),
    "firefight-1500m": ("firefight-1500m-contact.png", "firefight-1500m-tracers.png"),
}


class FirefightEvidenceTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.job = Path(scratch.name) / "retained job"
        self.playtest = self.job / "out/target/playtest"
        self.walk = self.playtest / "walk-firefight"
        self.ping = self.playtest / "walk-firefight-ping" / "firefight-ping-ping.png"

    def inventory(self, *options):
        return subprocess.run(
            [sys.executable, str(SCRIPT), str(self.job), *options],
            capture_output=True, text=True,
        )

    def write_captures(self):
        for name in REQUIRED:
            self.write_capture(self.walk / name)

    def write_zoom_captures(self):
        for tag, names in ZOOM_FRAMES.items():
            for name in names:
                self.write_capture(self.playtest / f"walk-{tag}" / name)

    def write_capture(self, path):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"nonempty capture stand-in")

    def test_historical_inventory_succeeds_by_default_and_reports_missing_optional_stills(self):
        self.write_captures()

        result = self.inventory()

        self.assertEqual(result.returncode, 0, result.stderr)
        for name in REQUIRED:
            self.assertIn(f"PRESENT  {name}", result.stdout)
        self.assertIn("Capture inventory complete (8/8 required stills present)", result.stdout)
        self.assertIn("0/4 zoom stills present, optional", result.stdout)
        for tag, names in ZOOM_FRAMES.items():
            self.assertIn(str(self.playtest / f"walk-{tag}"), result.stdout)
            for name in names:
                self.assertIn(f"MISSING  {name}", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)
        for item in (
            "tracers", "readouts", "high cover", "hidden East squads", "box selection",
            "under-attack ping", "attack-move halt",
        ):
            self.assertIn(item, result.stdout)
        self.assertIn(str(self.ping.parent), result.stdout)
        self.assertIn(f"MISSING  {self.ping.name}", result.stdout)
        self.assertIn("0/1 ping stills present, optional", result.stdout)

        strict = self.inventory("--require-zoom")

        self.assertEqual(strict.returncode, 1, strict.stderr)
        self.assertIn("0/4 zoom stills present, required", strict.stdout)

    def test_required_ping_uses_the_dedicated_ping_still(self):
        self.write_captures()
        self.write_capture(self.walk / "firefight-ping.png")
        self.write_capture(self.ping.with_name("firefight-ping-contact.png"))

        result = self.inventory("--require-ping")

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn(f"MISSING  {self.ping.name}", result.stdout)
        self.assertIn("0/1 ping stills present, required", result.stdout)

    def test_broken_ping_still_fails_only_when_required(self):
        self.write_captures()
        self.ping.parent.mkdir(parents=True)
        for status in ("EMPTY", "NOT A REGULAR FILE"):
            if status == "EMPTY":
                self.ping.touch()
            else:
                self.ping.unlink()
                self.ping.mkdir()
            for options, returncode, requirement in (
                ((), 0, "optional"), (("--require-ping",), 1, "required"),
            ):
                with self.subTest(status=status, options=options):
                    result = self.inventory(*options)

                    self.assertEqual(result.returncode, returncode, result.stderr)
                    self.assertIn(f"{status}  {self.ping.name}", result.stdout)
                    self.assertIn(f"0/1 ping stills present, {requirement}", result.stdout)

    def test_zoom_and_ping_requirements_are_independent(self):
        self.write_captures()
        self.write_capture(self.ping)

        for options, returncode, requirement in (
            ((), 0, "optional"),
            (("--require-ping",), 0, "required"),
            (("--require-zoom", "--require-ping"), 1, "required"),
        ):
            with self.subTest(options=options):
                result = self.inventory(*options)

                self.assertEqual(result.returncode, returncode, result.stderr)
                self.assertIn(f"PRESENT  {self.ping.name}", result.stdout)
                self.assertIn(f"1/1 ping stills present, {requirement}", result.stdout)

        self.write_zoom_captures()
        result = self.inventory("--require-zoom", "--require-ping")

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("4/4 zoom stills present, required", result.stdout)
        self.assertIn("1/1 ping stills present, required", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)
        self.assertIn("Confirm in live play", result.stdout)
        self.assertNotIn("A staged off-screen attack is missing", result.stdout)

        self.ping.unlink()
        result = self.inventory("--require-zoom", "--require-ping")

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("4/4 zoom stills present, required", result.stdout)
        self.assertIn("0/1 ping stills present, required", result.stdout)

    def test_complete_strict_inventory_still_requires_human_review(self):
        self.write_captures()
        self.write_zoom_captures()

        result = self.inventory("--require-zoom")

        self.assertEqual(result.returncode, 0, result.stderr)
        for names in ZOOM_FRAMES.values():
            for name in names:
                self.assertIn(f"PRESENT  {name}", result.stdout)
        self.assertIn("4/4 zoom stills present, required", result.stdout)
        self.assertIn("nonempty regular files only", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)
        self.assertNotIn("Dedicated captures at 200 m and 1,500 m are missing", result.stdout)

    def test_partial_zoom_set_fails_only_in_strict_mode(self):
        self.write_captures()
        near = self.playtest / "walk-firefight-200m"
        far = self.playtest / "walk-firefight-1500m"
        self.write_capture(near / "firefight-200m-contact.png")
        self.write_capture(far / "firefight-1500m-tracers.png")

        for options, returncode, requirement in (
            ((), 0, "optional"), (("--require-zoom",), 1, "required"),
        ):
            with self.subTest(options=options):
                result = self.inventory(*options)

                self.assertEqual(result.returncode, returncode, result.stderr)
                self.assertIn("PRESENT  firefight-200m-contact.png", result.stdout)
                self.assertIn("MISSING  firefight-200m-tracers.png", result.stdout)
                self.assertIn("MISSING  firefight-1500m-contact.png", result.stdout)
                self.assertIn("PRESENT  firefight-1500m-tracers.png", result.stdout)
                self.assertIn(f"2/4 zoom stills present, {requirement}", result.stdout)

    def test_broken_zoom_files_fail_strict_inventory(self):
        self.write_captures()
        self.write_zoom_captures()
        near = self.playtest / "walk-firefight-200m"
        (near / "firefight-200m-contact.png").write_bytes(b"")
        tracers = near / "firefight-200m-tracers.png"
        tracers.unlink()
        tracers.mkdir()

        result = self.inventory("--require-zoom")

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("EMPTY  firefight-200m-contact.png", result.stdout)
        self.assertIn("NOT A REGULAR FILE  firefight-200m-tracers.png", result.stdout)
        self.assertIn("2/4 zoom stills present, required", result.stdout)
        self.assertIn("Human review pending for all T13 checks", result.stdout)

    def test_incomplete_inventory_reports_all_unusable_captures(self):
        self.write_captures()
        self.write_zoom_captures()
        (self.walk / "firefight-contact.png").unlink()
        (self.walk / "firefight-holding.png").write_bytes(b"")
        late = self.walk / "firefight-late.png"
        late.unlink()
        late.mkdir()
        (self.walk / "firefight-other.png").write_bytes(b"extra capture")
        self.write_capture(self.ping)

        result = self.inventory("--require-zoom", "--require-ping")

        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("MISSING  firefight-contact.png", result.stdout)
        self.assertIn("EMPTY  firefight-holding.png", result.stdout)
        self.assertIn("NOT A REGULAR FILE  firefight-late.png", result.stdout)
        self.assertIn("Capture inventory incomplete (5/8 required stills present)", result.stdout)
        self.assertIn("4/4 zoom stills present, required", result.stdout)
        self.assertIn("1/1 ping stills present, required", result.stdout)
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

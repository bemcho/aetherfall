"""Exercise the offline CLI with synthetic shapes from the runtime log format."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


SCRIPT = Path(__file__).with_name("check_font_audit.py").resolve()
COMPLETE = (
    '\x1b[32m INFO\x1b[0m aetherfall::ui_theme::font_audit: '
    'Font audit run entity=1v0 line=0 run=0 face="Space Grotesk" weight=600 index=0\n'
    'Font audit run entity=2v0 line=0 run=0 face="Inter" weight=400 index=0\n'
    'Font audit run entity=2v0 line=1 run=0 face="Inter" weight=400 index=0\n'
    'Font audit run entity=3v0 line=0 run=0 face="IBM Plex Mono" weight=500 index=0\n'
    'Font audit run entity=4v0 line=0 run=0 face="Inter" weight=500 index=0\n'
)


class FontAuditTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.log = Path(scratch.name) / "game.log"
        self.report = self.log.with_name("font-audit.txt")

    def audit(self, log=None):
        if log is not None:
            self.log.write_text(log, encoding="utf-8")
        result = subprocess.run(
            [sys.executable, str(SCRIPT), str(self.log), "--report", str(self.report)],
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.stderr, "")
        self.assertEqual(self.report.read_text(encoding="utf-8"), result.stdout)
        return result

    def test_complete_skeleton_counts_actual_faces_and_weights(self):
        result = self.audit(COMPLETE)

        self.assertEqual(result.returncode, 0)
        self.assertIn("coverage=complete fallback=none-observed", result.stdout)
        self.assertIn('OBSERVED heading face="Space Grotesk" weight=600 index=0 runs=1', result.stdout)
        self.assertIn('OBSERVED body face="Inter" weight=400 index=0 runs=2', result.stdout)
        self.assertIn('OBSERVED body-medium face="Inter" weight=500 index=0 runs=1', result.stdout)
        self.assertIn('OBSERVED mono face="IBM Plex Mono" weight=500 index=0 runs=1', result.stdout)
        self.assertIn("Board 11 font evidence remains pending", result.stdout)

    def test_incomplete_coverage_names_missing_role_without_claiming_fallback(self):
        result = self.audit("\n".join(COMPLETE.splitlines()[:-1]))

        self.assertEqual(result.returncode, 1)
        self.assertIn("coverage=incomplete fallback=none-observed", result.stdout)
        self.assertIn('MISSING body-medium face="Inter" weight=500 index=0 runs=0', result.stdout)
        self.assertIn('OBSERVED body face="Inter" weight=400', result.stdout)

    def test_fallback_fails_even_with_complete_bundled_coverage(self):
        result = self.audit(
            COMPLETE
            + "\x1b[33m WARN\x1b[0m aetherfall::ui_theme::font_audit: "
            "Font audit run entity=4v0 line=0 run=1 face=unknown-fallback blob=29 index=2\n"
            "Font audit run entity=5v0 line=0 run=0 face=unknown-fallback blob=29 index=2\n"
        )

        self.assertEqual(result.returncode, 1)
        self.assertIn("coverage=complete fallback=observed", result.stdout)
        self.assertIn("FALLBACK face=unknown-fallback blob=29 index=2 runs=2", result.stdout)

    def test_fallback_alone_is_evidence_with_incomplete_coverage(self):
        result = self.audit(
            "Font audit run entity=7v0 line=0 run=0 face=unknown-fallback blob=31 index=0\n"
        )

        self.assertEqual(result.returncode, 1)
        self.assertIn("coverage=incomplete fallback=observed", result.stdout)
        self.assertIn("FALLBACK face=unknown-fallback blob=31 index=0 runs=1", result.stdout)
        self.assertEqual(result.stdout.count("MISSING "), 4)

    def test_absent_evidence_covers_missing_empty_and_unrelated_logs(self):
        for log in (None, "", 'Font audit enabled\nGame ready\nUnrelated face="Inter" weight=400\n'):
            with self.subTest(log=log):
                result = self.audit(log)

                self.assertEqual(result.returncode, 1)
                self.assertIn("coverage=absent fallback=unassessed", result.stdout)
                self.assertIn("Cannot read game.log" if log is None else "No shaped-run evidence", result.stdout)
                for role in ("heading", "body", "body-medium", "mono"):
                    self.assertIn(f"MISSING {role} ", result.stdout)

    def test_unexpected_weight_fails_even_with_complete_bundled_coverage(self):
        result = self.audit(
            COMPLETE
            + 'Font audit run entity=5v0 line=0 run=0 face="Inter" weight=600 index=0\n'
        )

        self.assertEqual(result.returncode, 1)
        self.assertIn('UNEXPECTED face="Inter" weight=600 index=0 runs=1', result.stdout)

    def test_malformed_records_fail_even_with_complete_bundled_coverage(self):
        result = self.audit(COMPLETE + 'Font audit run entity=6v0 line=0 run=0 face="Inter"\n')

        self.assertEqual(result.returncode, 1)
        self.assertIn("MALFORMED audit records=1", result.stdout)


if __name__ == "__main__":
    unittest.main()

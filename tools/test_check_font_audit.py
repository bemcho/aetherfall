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
HOME_READY = "2026-12-13T10:00:00Z  INFO aetherfall::home: Home ready\n"
GAME_READY = "2026-12-13T10:00:01Z  INFO gt_playtest::plugin: Game ready\n"
FALLBACK = "Font audit run entity=7v0 line=0 run=0 face=unknown-fallback blob=31 index=0\n"


class FontAuditTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.log = Path(scratch.name) / "game.log"
        self.report = self.log.with_name("font-audit.txt")

    def audit(self, log=None, *, retained=False, home=False, home_strict=False):
        if log is not None:
            self.log.write_text(log, encoding="utf-8")
        command = [sys.executable, "-B", str(SCRIPT), str(self.log), "--report", str(self.report)]
        if retained:
            command.append("--retained")
        if home:
            command.append("--home")
        if home_strict:
            command.append("--home-strict")
        result = subprocess.run(
            command,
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

    def test_retained_requires_body_and_mono_and_allows_other_bundled_roles(self):
        heading, body, _, mono, medium = COMPLETE.splitlines()
        hud = "\n".join((body, mono))
        default = self.audit(hud)
        self.assertEqual(default.returncode, 1)
        self.assertIn("MISSING heading ", default.stdout)
        self.assertIn("MISSING body-medium ", default.stdout)

        for log in (hud, COMPLETE):
            with self.subTest(log=log):
                result = self.audit(log, retained=True)
                self.assertEqual(result.returncode, 0)
                self.assertIn("Retained example font audit coverage=complete fallback=none-observed", result.stdout)
                self.assertIn("OBSERVED body ", result.stdout)
                self.assertIn("OBSERVED mono ", result.stdout)
                self.assertNotIn("MISSING ", result.stdout)
                if log == COMPLETE:
                    self.assertIn("OBSERVED heading ", result.stdout)
                    self.assertIn("OBSERVED body-medium ", result.stdout)

        for record, missing in ((mono, "body"), (body, "mono")):
            with self.subTest(missing=missing):
                result = self.audit("\n".join((heading, record, medium)), retained=True)
                self.assertEqual(result.returncode, 1)
                self.assertIn(f"MISSING {missing} ", result.stdout)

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
        result = self.audit(FALLBACK)

        self.assertEqual(result.returncode, 1)
        self.assertIn("coverage=incomplete fallback=observed", result.stdout)
        self.assertIn("FALLBACK face=unknown-fallback blob=31 index=0 runs=1", result.stdout)
        self.assertEqual(result.stdout.count("MISSING "), 4)

    def test_home_reports_only_first_pre_battle_interval_and_allows_missing_roles(self):
        heading, body, second_body, mono, medium = COMPLETE.splitlines(keepends=True)
        lookalike = "2026-12-13T10:00:00Z  INFO gt_playtest::plugin: Game ready soon\n"
        result = self.audit(
            body + HOME_READY + lookalike + second_body
            + "\x1b[32m" + GAME_READY.rstrip("\n") + "\x1b[0m\n"
            + heading + FALLBACK + HOME_READY + mono + medium + GAME_READY,
            home=True,
        )

        self.assertEqual(result.returncode, 0)
        self.assertIn("Rock City startup font audit coverage=incomplete fallback=none-observed", result.stdout)
        self.assertIn('OBSERVED body face="Inter" weight=400 index=0 runs=2', result.stdout)
        self.assertIn('MISSING heading face="Space Grotesk" weight=600 index=0 runs=0', result.stdout)
        self.assertIn('MISSING body-medium face="Inter" weight=500 index=0 runs=0', result.stdout)
        self.assertIn('MISSING mono face="IBM Plex Mono" weight=500 index=0 runs=0', result.stdout)
        self.assertNotIn("FALLBACK ", result.stdout)
        self.assertIn("once per process", result.stdout)
        self.assertIn("Board 11 font evidence remains pending", result.stdout)

    def test_home_requires_match_boundary_and_prior_home_entry(self):
        for log, message in (
            (HOME_READY + COMPLETE + FALLBACK, "Missing first Game ready boundary"),
            (COMPLETE + GAME_READY + HOME_READY, "Missing Home ready before first Game ready boundary"),
        ):
            for mode in ("home", "home_strict"):
                with self.subTest(message=message, mode=mode):
                    result = self.audit(log, **{mode: True})
                    self.assertEqual(result.returncode, 1)
                    self.assertIn("coverage=absent fallback=unassessed", result.stdout)
                    self.assertIn(message, result.stdout)
                    self.assertNotIn("OBSERVED ", result.stdout)
                    self.assertNotIn("FALLBACK ", result.stdout)

    def test_home_fails_on_fallback_before_match(self):
        for mode in ("home", "home_strict"):
            with self.subTest(mode=mode):
                result = self.audit(HOME_READY + COMPLETE + FALLBACK + GAME_READY, **{mode: True})
                self.assertEqual(result.returncode, 1)
                self.assertIn("coverage=complete fallback=observed", result.stdout)
                self.assertIn("FALLBACK face=unknown-fallback blob=31 index=0 runs=1", result.stdout)

    def test_strict_home_passes_with_all_four_roles_before_match(self):
        result = self.audit(
            HOME_READY + COMPLETE + GAME_READY + COMPLETE + FALLBACK, home_strict=True,
        )

        self.assertEqual(result.returncode, 0)
        self.assertIn("Rock City startup font audit coverage=complete fallback=none-observed", result.stdout)
        self.assertIn('OBSERVED body face="Inter" weight=400 index=0 runs=2', result.stdout)
        self.assertNotIn("MISSING ", result.stdout)
        self.assertNotIn("FALLBACK ", result.stdout)
        self.assertIn("Board 11 font evidence remains pending", result.stdout)

    def test_strict_home_fails_when_each_role_only_appears_after_first_match(self):
        runs = COMPLETE.splitlines(keepends=True)
        heading, body, second_body, mono, medium = runs
        for role, after_match in (
            ("heading", (heading,)),
            ("body", (body, second_body)),
            ("body-medium", (medium,)),
            ("mono", (mono,)),
        ):
            with self.subTest(role=role):
                before_match = "".join(run for run in runs if run not in after_match)
                result = self.audit(
                    HOME_READY + before_match + GAME_READY
                    + HOME_READY + "".join(after_match) + GAME_READY,
                    home_strict=True,
                )

                self.assertEqual(result.returncode, 1)
                self.assertIn("coverage=incomplete fallback=none-observed", result.stdout)
                self.assertIn(f"MISSING {role} ", result.stdout)
                self.assertEqual(result.stdout.count("MISSING "), 1)

    def test_home_fails_when_all_shaped_evidence_is_in_battle(self):
        result = self.audit(HOME_READY + GAME_READY + COMPLETE + FALLBACK, home=True)

        self.assertEqual(result.returncode, 1)
        self.assertIn("coverage=absent fallback=unassessed", result.stdout)
        self.assertIn("No shaped-run evidence in game.log", result.stdout)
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
        for record in (
            'Font audit run entity=6v0 line=0 run=0 face="Inter"',
            "Font audit run",
            'Font audit run\tentity=6v0 line=0 run=0 face="Inter" weight=400 index=0',
            'Font audit run entity=invalid line=0 run=0 face="Inter" weight=400 index=0',
            'Font audit run entity=PLACEHOLDER line=0 run=0 face="Inter" weight=400 index=0',
            'Font audit run entity=6v0 line=0 run=0 face="Inter" weight=400 index=0 extra',
            'Font audit run entity=6v0 line=0 run=0 face="Inter" weight=0400 index=0',
            'Font audit run entity=6v0 line=0 run=0 face="Inter" weight=400 index=' + "9" * 5000,
            "Font audit run entity=6v0 line=0 run=0 face=unknown-fallback index=0",
        ):
            for mode in ({}, {"retained": True}, {"home": True}):
                with self.subTest(record=record[:100], mode=mode):
                    log = COMPLETE + record + "\n"
                    if mode.get("home"):
                        log = HOME_READY + log + GAME_READY
                    result = self.audit(log, **mode)
                    self.assertEqual(result.returncode, 1)
                    self.assertIn("MALFORMED audit records=1", result.stdout)


if __name__ == "__main__":
    unittest.main()

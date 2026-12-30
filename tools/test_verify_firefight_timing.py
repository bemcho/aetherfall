"""Exercise the pwq test dispatcher and timing evidence with fake Cargo."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
DISPATCH, = json.loads((TOOLS.parent / "pwq.json").read_text())["phases"]["test"]["run"]
TEST_FLAG = "--firefight-timing"
TEST_NAME = "twenty_a_side_step_time"
TIMING_ARGS = [
    "test", "-p", "af_sim", "--release", "--test", "plateau_firefight", "--",
    "--ignored", "--nocapture", "--format=pretty", "--exact", TEST_NAME,
]
TIMING = "TIMING twenty_a_side mean_us 999 max_us 1512 lost 8"
NAMED_PASS = f"test {TEST_NAME} ... ok"
SUMMARY = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out"
PASS = f"\nrunning 1 test\n{TIMING}\n{NAMED_PASS}\n\n{SUMMARY}; finished in 2.40s\n"
QUIET_PASS = f"\nrunning 1 test\n{TIMING}\n.\n{SUMMARY}; finished in 0.02s\n"


class VerifyFirefightTiming(unittest.TestCase):
    def setUp(self):
        tree = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.tree = tree
        tools = tree / "tools"
        tools.mkdir()
        shutil.copyfile(TOOLS / "verify_firefight_timing.sh", tools / "verify_firefight_timing.sh")
        (tools / "verify_cargo_startup.sh").write_text("printf 'startup stub\\n'\n")
        (tools / "verify_native_install.sh").write_text("printf 'native stub%s\\n' \"$*\"\n")

        bin_dir = tree / "bin"
        bin_dir.mkdir()
        for program in ("bash", "awk"):
            (bin_dir / program).symlink_to(shutil.which(program))
        cargo = bin_dir / "cargo"
        cargo.write_text(
            f"#!{sys.executable}\n"
            "import json, os, sys\n"
            "with open('cargo.calls', 'a') as calls:\n"
            "    print(json.dumps(sys.argv[1:]), file=calls)\n"
            "stdout = os.environ['FAKE_STDOUT']\n"
            "if '--format=pretty' not in sys.argv[1:]:\n"
            "    stdout = os.environ.get('FAKE_QUIET_STDOUT', stdout)\n"
            "sys.stdout.write(stdout)\n"
            "sys.stderr.write(os.environ['FAKE_STDERR'])\n"
            "sys.exit(int(os.environ['FAKE_STATUS']))\n"
        )
        cargo.chmod(0o700)
        self.path = str(bin_dir)

    def dispatch(self, *args, stdout="", stderr="", status=0, quiet_stdout=None):
        calls = self.tree / "cargo.calls"
        calls.unlink(missing_ok=True)
        env = {
            "PATH": self.path,
            "FAKE_STDOUT": stdout,
            "FAKE_STDERR": stderr,
            "FAKE_STATUS": str(status),
        }
        if quiet_stdout is not None:
            env["FAKE_QUIET_STDOUT"] = quiet_stdout
        result = subprocess.run(
            ["/bin/sh", "-c", DISPATCH, "pwq", *args],
            cwd=self.tree,
            env=env,
            capture_output=True,
            text=True,
            timeout=10,
        )
        argv = [json.loads(line) for line in calls.read_text().splitlines()] if calls.exists() else []
        return result, argv

    def check_timing(self, stdout, *, stderr="", status=0):
        result, calls = self.dispatch(TEST_FLAG, stdout=stdout, stderr=stderr, status=status)
        self.assertEqual(calls, [TIMING_ARGS])
        return result

    def test_workspace_dispatch_preserves_arguments_and_status(self):
        for args in (
            (),
            ("--unknown",),
            ("-p", "af_sim", "--", "two words", "*", ""),
            (TEST_FLAG, "--nocapture"),
            ("--cargo-startup", TEST_FLAG),
        ):
            with self.subTest(args=args):
                result, calls = self.dispatch(*args, status=23)
                self.assertEqual(result.returncode, 23)
                self.assertEqual(calls, [["test", "--workspace", *args]])

    def test_lone_startup_flag_dispatches_existing_probe(self):
        result, calls = self.dispatch("--cargo-startup")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout, "startup stub\n")
        self.assertEqual(calls, [])

    def test_native_install_and_mac_cross_check_are_opt_in(self):
        result, calls = self.dispatch("--native-install")
        self.assertEqual((result.returncode, result.stdout, calls), (0, "native stub\n", []))
        result, calls = self.dispatch("--native-install-build")
        self.assertEqual((result.returncode, result.stdout, calls), (0, "native stub--no-launch\n", []))
        result, calls = self.dispatch("--check-mac", "--config", "my compiler.toml")
        self.assertEqual(result.returncode, 0)
        self.assertEqual(calls, [[
            "check", "-p", "aetherfall", "--all-targets",
            "--target", "aarch64-apple-darwin", "--target", "x86_64-apple-darwin",
            "--config", "my compiler.toml",
        ]])

    def test_timing_passes_with_separate_or_inline_libtest_output(self):
        inline = f"\nrunning 1 test\ntest {TEST_NAME} ... {TIMING}\nok\n\n{SUMMARY}\n"
        for output in (PASS, inline):
            with self.subTest(output=output):
                result = self.check_timing(output)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(TIMING, result.stdout)

    def test_timing_requests_named_output_under_quiet_cargo(self):
        result, calls = self.dispatch(TEST_FLAG, stdout=PASS, quiet_stdout=QUIET_PASS)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(NAMED_PASS, result.stdout)
        self.assertEqual(calls, [TIMING_ARGS])

    def test_dot_output_cannot_prove_the_timing_test_passed(self):
        result = self.check_timing(QUIET_PASS)
        self.assertEqual(result.returncode, 1)
        self.assertIn("Expected exactly one successful test named twenty_a_side_step_time.", result.stderr)

    def test_zero_matches_fails_even_with_cargo_success(self):
        output = f"\nrunning 0 tests\n\n{SUMMARY.replace('1 passed', '0 passed')}\n"
        result = self.check_timing(output)
        self.assertEqual(result.returncode, 1)
        self.assertIn("exactly one successful test", result.stderr)

    def test_requires_one_success_of_the_exact_test(self):
        for output in (
            PASS.replace(TEST_NAME, f"renamed_{TEST_NAME}"),
            PASS.replace(NAMED_PASS, f"test {TEST_NAME} ... ignored"),
            PASS.replace(NAMED_PASS, f"{NAMED_PASS}\n{NAMED_PASS}"),
            PASS.replace(SUMMARY, SUMMARY.replace("1 passed", "2 passed")),
            PASS.replace(SUMMARY, SUMMARY.replace("0 ignored", "1 ignored")),
            PASS.replace(SUMMARY, f"{SUMMARY}\n{SUMMARY}"),
        ):
            with self.subTest(output=output):
                result = self.check_timing(output)
                self.assertEqual(result.returncode, 1)
                self.assertIn("exactly one successful test", result.stderr)

    def test_requires_one_complete_numeric_timing_record(self):
        for record in (
            "",
            TIMING.replace("twenty_a_side", "another_case"),
            TIMING.replace("999", "999junk"),
            TIMING.replace("1512", "NaN"),
            TIMING.replace("lost 8", "lost -1"),
            TIMING.removesuffix(" lost 8"),
            f"{TIMING}\n{TIMING}",
        ):
            with self.subTest(record=record):
                result = self.check_timing(PASS.replace(TIMING, record))
                self.assertEqual(result.returncode, 1)
                self.assertIn("exactly one valid TIMING", result.stderr)

    def test_mean_must_be_strictly_below_limit(self):
        for mean in (1000, 1001):
            with self.subTest(mean=mean):
                result = self.check_timing(PASS.replace("999", str(mean)))
                self.assertEqual(result.returncode, 1)
                self.assertIn(f"got {mean} us", result.stderr)

    def test_propagates_cargo_failure_even_with_passing_evidence(self):
        result = self.check_timing(PASS, stderr="fake Cargo failure\n", status=101)
        self.assertEqual(result.returncode, 101)
        self.assertIn(TIMING, result.stdout)
        self.assertEqual(result.stderr, "fake Cargo failure\n")

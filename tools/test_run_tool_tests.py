"""The gate's runner of the tool tests finds both suites and fails when a test of either fails."""

from pathlib import Path
import shutil
import subprocess
import tempfile
import textwrap
import unittest


RUNNER = Path(__file__).resolve().with_name("run_tool_tests.sh")


class RunToolTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.tree = Path(folder.name)
        (self.tree / "tools/speed").mkdir(parents=True)
        shutil.copy(RUNNER, self.tree / "tools")

    def add_test(self, path, passes=True):
        """A test that also imports a module beside it, as the speed tests do."""
        file = self.tree / path
        (file.parent / "beside.py").write_text("")
        file.write_text(textwrap.dedent(f"""\
            import unittest

            import beside


            class Case(unittest.TestCase):
                def test_it(self):
                    self.assertTrue({passes})
            """))

    def run_them(self):
        return subprocess.run(["sh", self.tree / "tools/run_tool_tests.sh"], capture_output=True,
                              text=True, timeout=60)

    def test_runs_the_tool_tests_and_the_speed_tests(self):
        self.add_test("tools/test_tool.py")
        self.add_test("tools/speed/test_speed.py")

        result = self.run_them()

        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("tool tests passed: 2 files", result.stdout)

    def test_a_failing_test_of_either_suite_fails_the_run(self):
        for failing, passing in (("tools/speed/test_speed.py", "tools/test_tool.py"),
                                 ("tools/test_tool.py", "tools/speed/test_speed.py")):
            with self.subTest(failing=failing):
                self.add_test(failing, passes=False)
                self.add_test(passing)

                result = self.run_them()

                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"tool tests failed: {failing}", result.stdout)
                self.assertNotIn(f"tool tests failed: {passing}", result.stdout)


if __name__ == "__main__":
    unittest.main()

"""The golden light measurement against the walk's fake walker: no game runs."""

from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
import unittest

SPEED = Path(__file__).resolve().parent
sys.path.insert(0, str(SPEED.parent))

import test_walk_home_look as look_walk  # noqa: E402


SCRIPT = SPEED / "look.sh"
# The walk's fake game, which ends only once the card was sampled.
WALKER = textwrap.dedent(f"""
    import sys, time
    from pathlib import Path

    sys.path.insert(0, {str(SPEED.parent)!r})
    from test_walk_home_look import fake_walk

    fake_walk(sys.argv[1:])
    card = Path("target/playtest") / f"walk-{{sys.argv[2]}}" / "card.csv"
    deadline = time.monotonic() + 30
    while "-f" in sys.argv and not (card.is_file() and card.read_text()):
        if time.monotonic() > deadline:
            sys.exit("the measurement does not record the graphics card")
        time.sleep(0.02)
""")
FAKE_NVIDIA_SMI = ("#!/bin/sh\necho $$ >>\"$FAKE_CARD_PIDS\"\n"
                   "echo '2026/12/22 10:00:00.000, 2000, 10501, 3000'\nexec sleep 60 2>/dev/null\n")


class LookSpeed(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tree = Path(tmp.name).resolve()
        env = look_walk.make_checkout(self.tree, WALKER)
        smi = self.tree / "bin/nvidia-smi"
        smi.parent.mkdir()
        smi.write_text(FAKE_NVIDIA_SMI)
        smi.chmod(0o700)
        self.env = dict(env, PWQ_GPU_EXCLUSIVE="1", FAKE_CARD_PIDS=str(self.tree / "card-pids"),
                        PATH=f"{smi.parent}:{env['PATH']}")

    def measure(self, case="ok"):
        return subprocess.run(["bash", SCRIPT], cwd=self.tree, env=dict(self.env, CASE=case),
                              capture_output=True, text=True, timeout=200)

    def test_times_the_four_launches_of_the_walk_and_judges_their_pictures(self):
        result = self.measure()

        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.tree / "calls").read_text().splitlines(),
                         [f"{run} traced" for run in look_walk.RUNS])
        for run in look_walk.RUNS:
            self.assertRegex(result.stdout, rf"home-look-speed-{run}: .*gpu ms median 5\.00")
            self.assertIn(f"home-look-speed-{run}: graphics clock MHz lowest/median/highest 2000/2000/2000,"
                          " card memory median 3000 MiB", result.stdout)
        self.assertIn("home-look: judge the pictures by eye", result.stdout)
        for pid in (self.tree / "card-pids").read_text().split():
            self.assertFalse(Path("/proc", pid).exists(), pid)

    def test_a_run_that_is_not_what_it_says_fails(self):
        for case, reason in (("views-on:short-trace", "no frame times"),
                             ("views-on:walker", "Dark Factory walk failed"),
                             ("hours-on:setting-ignored", "did not read the setting on")):
            with self.subTest(case=case):
                result = self.measure(case)

                self.assertNotEqual(result.returncode, 0)
                self.assertIn(reason, result.stderr)


if __name__ == "__main__":
    unittest.main()

"""The TAA measurement against the walk's fake walker: no game runs."""

from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
import unittest

SPEED = Path(__file__).resolve().parent
sys.path.insert(0, str(SPEED.parent))

import test_walk_taa as taa_walk  # noqa: E402


SCRIPT = SPEED / "taa.sh"
# Added to the walk's fake walker: with -f it waits for the card's samples, places the owner's
# scene in the game's time and writes the trace.
TRACE = textwrap.dedent(
    r"""
    if "-f" in walker:
        import time

        card = out / "card.csv"
        deadline = time.monotonic() + 30
        while not (card.exists() and card.read_text().count("\n") >= 5):
            if time.monotonic() > deadline:
                sys.exit("the measurement does not record the graphics card")
            time.sleep(0.02)
        # The game ends now, after 100 s; the owner scene ran from its 40th to its 80th second.
        end = time.time()
        for name, elapsed in (("owner-start", 40), ("owner-end", 80)):
            shot = out / f"{tag}-{name}.png"
            if shot.exists():
                os.utime(shot, (end - 100 + elapsed, end - 100 + elapsed))
        inside = {"smaa-1x": [2, 4, 3], "taa-1x": [9, 30, 6], "taa-15x": [12, 14, 13]}[run]
        if fault == "no-gpu":
            inside = ["", "", ""]
        frames = [(10, 500), *zip((45, 50, 70), inside), (95, 500), (100, 500)]
        rows = "".join(f"{at},{elapsed},0,{gpu}\n" for at, (elapsed, gpu) in enumerate(frames))
        trace = out / "frames.csv"
        trace.write_text("frame_index,elapsed_s,tick,gpu_ms\n" + rows)
        os.utime(trace, (end, end))
    """
)
# Another game before this one, the idle card, two samples of the owner scene and one after it. It
# runs on until it is stopped, and holds no pipe of the test.
FAKE_NVIDIA_SMI = r"""#!/bin/sh
echo $$ >> "$FAKE_CARD_PIDS"
scene=$(date -d '30 seconds ago' '+%Y/%m/%d %H:%M:%S.%3N')
later=$(date -d '5 seconds ago' '+%Y/%m/%d %H:%M:%S.%3N')
echo "2020/01/01 08:00:00.000, 2900, 10501, 11000"
echo "2020/01/01 08:00:01.000, 210, 405, 800"
case "${FAKE_CARD:-}" in
    no-clock) slow='[N/A]' fast='[N/A]' ;;
    *) slow=2400 fast=2600 ;;
esac
echo "$scene, $slow, 10501, 5000"
echo "$scene, $fast, 10501, 4000"
echo "$later, 3000, 10501, 6000"
exec sleep 60 2>/dev/null
"""


class TaaSpeed(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        walker = taa_walk.FAKE_GAME + TRACE + taa_walk.FAKE_EXIT
        self.env = taa_walk.make_checkout(self.root, walker)
        taa_walk.write(self.root / "bin/nvidia-smi", FAKE_NVIDIA_SMI, executable=True)
        self.env.update(PWQ_GPU_EXCLUSIVE="1", FAKE_CARD_PIDS=str(self.root / "card-pids"),
                        PATH=f"{self.root / 'bin'}:{self.env['PATH']}")

    def measure(self, **changes):
        return subprocess.run(["bash", str(SCRIPT)], cwd=self.root / "tree", env={**self.env, **changes},
                              capture_output=True, text=True, timeout=60)

    def assert_fails(self, reason, **changes):
        result = self.measure(**changes)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(reason, result.stderr)

    def test_prints_the_gpu_time_clock_and_memory_of_the_owners_scene_alone(self):
        result = self.measure()

        self.assertEqual(result.returncode, 0, result.stderr)
        for run, median in zip(taa_walk.RUNS, ("3.00", "9.00", "13.00")):
            line = f"speed taa: {run}:"
            self.assertIn(f"{line} median gpu_ms {median} over 3 frames of the owner's scene", result.stdout)
            self.assertIn(f"{line} graphics clock 2400 to 2600 MHz, median 2500, over 2 samples of the"
                          " owner's scene", result.stdout)
            self.assertIn(f"{line} memory of the whole card at most 6000 MiB, 800 before the game",
                          result.stdout)

    def test_plays_the_three_runs_up_to_the_end_of_the_owners_scene_traced_and_unrecorded(self):
        self.assertEqual(self.measure().returncode, 0)
        runs = taa_walk.calls_under(self.root)

        self.assertEqual([run["run"] for run in runs], taa_walk.RUNS)
        for run in runs:
            with self.subTest(run["run"]):
                self.assertIn("-f", run["walker"])
                self.assertNotIn("-V", run["walker"])
                self.assertEqual(run["steps"][-1], "shot:owner-end")
                self.assertEqual(run["game"][:-1], [*taa_walk.MOVING, "--home", "--continue", "--home-save"])

    def test_leaves_no_card_log_running(self):
        for changes in ({}, {"FAKE_STATUS": "1"}, {"FAKE_FAULT": "smaa-1x:no-gpu"}):
            with self.subTest(changes=changes):
                self.measure(**changes)
                for pid in (self.root / "card-pids").read_text().split():
                    self.assertFalse(Path("/proc", pid).exists(), pid)

    def test_a_scene_without_a_clock_sample_fails(self):
        self.assert_fails("no graphics clock in the owner's scene", FAKE_CARD="no-clock")

    def test_a_scene_without_graphics_times_fails(self):
        self.assert_fails("no gpu_ms in the owner's scene", FAKE_FAULT="taa-1x:no-gpu")

    def test_taa_that_was_asked_for_but_never_drew_fails(self):
        self.assert_fails("TAA never drew", FAKE_TAA_PASS="never")


if __name__ == "__main__":
    unittest.main()

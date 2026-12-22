"""The render scale measurement against the walk's fake walker: no game runs."""

from pathlib import Path
import shutil
import sys
import tempfile
import unittest

SPEED = Path(__file__).resolve().parent
sys.path.insert(0, str(SPEED.parent))

import test_walk_render_scale as scale_walk  # noqa: E402


MOVES = ["move-1x", "move-15x", "move-2x"]
# Added to the walk's fake walker: with -f it waits for the card's samples and writes the trace.
TRACE = r'''
if "-f" in walker:
    gpu = "" if fault == "no-gpu" else {"1": "8", "1.5": "12", "2": "20"}[scale]
    trace = out / "frames.csv"
    # An early slow frame, outside the move, must not count.
    rows = ["frame_index,elapsed_s,tick,gpu_ms", "0,1.0,0,500"]
    rows += [f"{n},{40 + n},0,{gpu}" for n in range(1, 4)]
    card_log = out / "card.csv"
    deadline = time.monotonic() + 30
    while not (card_log.exists() and card_log.read_text().count("\n") >= 4):
        if time.monotonic() > deadline:
            sys.exit("the measurement does not record the graphics card")
        time.sleep(0.02)
    if fault == "walker-dies":
        sys.exit(3)
    trace.write_text("\n".join(rows) + "\n")
'''

# Another game while the walker waits for the card, the idle card just before this game starts
# (43 s before the trace ends), then two samples of the move. It runs on until it is stopped, and
# holds no pipe of the test, which would otherwise wait for it to end by itself.
FAKE_NVIDIA_SMI = r'''#!/bin/sh
echo $$ >> "$FAKE_CARD_PIDS"
now=$(date -d '1 second ago' '+%Y/%m/%d %H:%M:%S.%3N')
echo "2020/01/01 08:00:00.000, 2900, 10501, 11000"
echo "2020/01/01 08:00:01.000, 210, 405, 800"
case "${FAKE_CARD:-}" in
    no-clock) slow='[N/A]' fast='[N/A]' ;;
    *) slow=2400 fast=2600 ;;
esac
echo "$now, $slow, 10501, 5000"
echo "$now, $fast, 10501, 4000"
exec sleep 60 2>/dev/null
'''


class RenderScaleSpeed(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tree = Path(temporary.name).resolve()
        scale_walk.make_checkout(self.tree, scale_walk.FAKE_WALK + TRACE)
        (self.tree / "tools/speed").mkdir()
        for name in ("speed.sh", "card.py", "scene_figures.py", "render_scale.sh"):
            shutil.copy(SPEED / name, self.tree / "tools/speed" / name)
        scale_walk.write(self.tree, "bin/nvidia-smi", FAKE_NVIDIA_SMI, mode=0o755)

    def measure(self, fault=":", **environment):
        return scale_walk.launch(
            self.tree, "tools/speed/render_scale.sh", FAKE_FAULT=fault, PWQ_GPU_EXCLUSIVE="1",
            FAKE_CARD_PIDS=str(self.tree / "card-pids"),
            PATH=f"{self.tree / 'bin'}:{scale_walk.os.environ['PATH']}", **environment)

    def assert_fails(self, message, fault=":", **environment):
        result = self.measure(fault, **environment)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(message, result.stderr)

    def test_prints_the_median_gpu_time_clock_and_memory_of_each_scale(self):
        result = self.measure()

        self.assertEqual(result.returncode, 0, result.stderr)
        for name, gpu_ms in zip(MOVES, ("8.00", "12.00", "20.00")):
            run = f"speed render-scale: render-scale-speed-{name}"
            self.assertIn(f"{run}: median gpu_ms {gpu_ms} over 3 frames", result.stdout)
            self.assertIn(f"{run}: graphics clock 2400 to 2600 MHz, median 2500, over 2 samples"
                          " of the move", result.stdout)
            self.assertIn(f"{run}: memory of the whole card at most 5000 MiB, 800 before the game",
                          result.stdout)

    def test_plays_the_walks_three_moves_traced_and_unrecorded(self):
        self.assertEqual(self.measure().returncode, 0)
        timed = scale_walk.receipts_of(self.tree)
        (self.tree / "receipts.jsonl").unlink()
        self.assertEqual(scale_walk.launch(self.tree, "tools/walk_render_scale.sh").returncode, 0)
        walked = scale_walk.receipts_of(self.tree)[-len(MOVES):]

        self.assertEqual([run["name"] for run in timed], MOVES)
        for run, picture_run in zip(timed, walked):
            with self.subTest(run["name"]):
                self.assertIn("-f", run["walker"])
                self.assertNotIn("-V", run["walker"])
                self.assertEqual(run["walker"][run["walker"].index("-i") + 1],
                                 picture_run["walker"][picture_run["walker"].index("-i") + 1])
                self.assertEqual(run["settings"], picture_run["settings"])

    def test_leaves_no_card_log_running(self):
        for fault in (":", "move-1x:no-gpu", "move-1x:walker-dies"):
            with self.subTest(fault=fault):
                self.measure(fault)
                for pid in (self.tree / "card-pids").read_text().split():
                    self.assertFalse(Path("/proc", pid).exists(), pid)

    def test_a_move_without_a_clock_sample_fails(self):
        self.assert_fails("no graphics clock in the move", FAKE_CARD="no-clock")

    def test_a_move_without_graphics_times_fails(self):
        self.assert_fails("no gpu_ms in the move", "move-1x:no-gpu")

    def test_a_scaled_move_without_its_size_line_fails(self):
        self.assert_fails("expected scale line", "move-2x:no-scale-line")


if __name__ == "__main__":
    unittest.main()

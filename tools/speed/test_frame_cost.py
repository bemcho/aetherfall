import csv
import io
import tempfile
import unittest
from pathlib import Path

from frame_cost import joined_frames, read_costs, print_costs, write_csv
from scene_figures import Scene, Trace


def message(frame, update=1):
    return (f"2026-12-30T22:29:00Z DEBUG frame_cost: Frame {frame} ns: "
            f"update={update * 1000000} post=2000000 handoff=10000000 extract=500000 "
            "prepare=1000000 window=3000000 queue=4000000 graph=2000000 submit=1000000 "
            "tail=16000000\n")


class FrameCostTests(unittest.TestCase):
    def test_wait_and_presentation_stay_out_of_main_and_render_work(self):
        cost = read_costs(["unrelated log line", message(7)])[7]
        self.assertEqual(cost["main"], 3)
        self.assertEqual(cost["extract"], 0.5)
        self.assertEqual(cost["render_to_submit"], 11)
        self.assertEqual(cost["tail"], 16)
        self.assertEqual(cost["start_to_submit"], 24.5)

    def test_delayed_render_results_are_matched_to_their_own_frame(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp)
            (folder / "frames.csv").write_text(
                "frame_index,elapsed_s\n11,1.0\n12,1.1\n19,1.8\n20,1.9\n")
            log = folder / "game.log"
            log.write_text(message(19, 3) + message(12, 4))
            scene = Scene("walking", 101.05, 101.85)
            frames = list(joined_frames(folder))
            self.assertEqual([cost["main"] if cost else None for _, _, cost in frames],
                             [None, 6, 5, None])
            csv_out = io.StringIO()
            write_csv(frames, csv_out)
            rows = list(csv.DictReader(io.StringIO(csv_out.getvalue())))
            self.assertEqual([row["frame_index"] for row in rows], ["11", "12", "19", "20"])
            self.assertEqual([row["main_ms"] for row in rows], ["", "6.000000", "5.000000", ""])
            log.write_text(message(19, 3))
            with self.assertRaisesRegex(SystemExit, "frame 12"):
                print_costs("test", joined_frames(folder), Trace(100, 102, []), scene)

    def test_duplicate_render_results_are_rejected(self):
        with self.assertRaisesRegex(ValueError, "duplicate"):
            read_costs([message(9), message(9)])

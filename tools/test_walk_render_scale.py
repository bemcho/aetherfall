"""Offline tests of the render scale walk, with a fake DF walker."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
STILL = ["--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash",
         "--no-sky-flashes", "--no-sound"]
RUNS = ["settings", "small", "pick-1x", "pick-2x", "move-1x", "move-15x", "move-2x"]
SIZES = ["1280x720", "720x400", "1280x720", "1280x720", "2560x1440", "2560x1440", "2560x1440"]
LIVE_HOME_RUNS = RUNS[2:]

# It plays what the game would log and writes what the walker would capture.
# FAKE_FAULT is "run-name:fault" and spoils that one run.
FAKE_WALK = r'''
import json
import os
from pathlib import Path
import sys
import time

from PIL import Image

args = sys.argv[1:]
split = args.index("--")
walker, game = args[:split], args[split + 1:]
tag = walker[walker.index("-t") + 1]
name = tag.removeprefix("render-scale-").split(".")[0]
size = walker[walker.index("-S") + 1]
steps = walker[walker.index("-i") + 1].split()
out = Path.cwd() / "target/playtest" / f"walk-{tag}"
start = (out / ".capture-start").stat().st_mtime_ns
faulty, _, fault = os.environ.get("FAKE_FAULT", ":").partition(":")
fault = fault if faulty == name else ""
settings = out / "data/aetherfall/settings.txt"
saved_at_start = settings.read_text().splitlines()

# What crates/aetherfall/src/args.rs refuses beside --rock-city. The walker's -f is --trace-frames.
NOT_WITH_ROCK_CITY = {"--trace-frames", "--mock-board", "--home", "--new-city", "--new",
                      "--continue", "--home-save", "--home-debug", "--home-record",
                      "--home-replay", "--home-script", "--scenario", "--script", "--replay",
                      "--record", "--data", "--seat", "--seed", "--speed", "--skip-menu",
                      "--fade-rock"}
asked = game + (["--trace-frames"] if "-f" in walker else [])
refused = [flag for flag in asked if flag in NOT_WITH_ROCK_CITY]
if "--rock-city" in asked and refused:
    sys.exit(f"--rock-city cannot be combined with {refused[0]}")

save = Path(game[game.index("--home-save") + 1]) if "--home-save" in game else None
receipt = {"name": name, "size": size, "walker": walker, "game": game,
           "settings": saved_at_start, "save": save and str(save),
           "saved_month": save and save.read_text()}
with Path(os.environ["FAKE_RECEIPTS"]).open("a") as receipts:
    receipts.write(json.dumps(receipt) + "\n")


def newer(path):
    os.utime(path, ns=(start + 1_000_000_000, start + 1_000_000_000))


width, height = (int(side) for side in size.split("x"))
scale = saved_at_start[-1].rsplit(" ", 1)[1]
lines = ["Agent playtest quit shortcut: F12",
         f"Display settings: file={settings} mode=windowed size={size} window={size}"]


def scale_line(factor):
    picture = f"{int(width * float(factor))}x{int(height * float(factor))}"
    return f"Render scale: {factor}x, picture {picture}, window {size}"


if scale != "1" and fault != "no-scale-line":
    lines.append(scale_line(scale))
if "key:Return:0.2" in steps and any(step.startswith("key:Right") for step in steps):
    if fault != "apply-lost":
        lines.append(scale_line("2"))
        settings.write_text(settings.read_text().replace("gfx_scale = 1", "gfx_scale = 2"))
if "drag:1:0:0:0.2" in steps:
    lines.append("Home picked " + ("plot_1" if fault == "other-pick" else "bench_hall_1"))
if fault == "error":
    lines.append("2026-12-22T08:00:00Z ERROR wgpu: something broke")
log = out / "game.log"
log.write_text("".join(f"{line}\n" for line in lines))
newer(log)

for index, step in enumerate(step for step in steps if step.startswith("shot:")):
    path = out / f"{tag}-{step[5:]}.png"
    with Image.new("RGB", (width, height), (40, 60, 90)) as picture:
        if fault != "blank":
            picture.putpixel((1, 1), (200, index, 30))
        picture.save(path)
    newer(path)

if "-V" in walker and fault != "no-video":
    video = out / f"{tag}.mp4"
    video.write_bytes(b"video")
    newer(video)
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
            sys.exit("the walk does not record the graphics card")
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
echo "2020/01/01 08:00:00.000, 2900, 11000"
echo "2020/01/01 08:00:01.000, 210, 800"
case "${FAKE_CARD:-}" in
    no-clock) slow='[N/A]' fast='[N/A]' ;;
    *) slow=2400 fast=2600 ;;
esac
echo "$now, $slow, 5000"
echo "$now, $fast, 4000"
exec sleep 60 2>/dev/null
'''


class WalkRenderScaleTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tree = Path(temporary.name).resolve()
        for name in ("walk_render_scale.sh", "walk_flags.sh"):
            (self.tree / "tools").mkdir(exist_ok=True)
            shutil.copy(TOOLS / name, self.tree / "tools" / name)
        self.write("data/home/saves/board_day8.ron", "save")
        self.write("city/threshold/placement.json", "{}")
        self.write("layout/table_city.ron", "()")
        self.write("target/playtest/aetherfall", "", mode=0o755)
        self.write("factory/integrations/roadside/walk/walk.sh",
                   f"#!{sys.executable}\n{FAKE_WALK}", mode=0o755)
        self.write("bin/nvidia-smi", FAKE_NVIDIA_SMI, mode=0o755)
        (self.tree / "out").mkdir()

    def write(self, name, text, mode=0o644):
        path = self.tree / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        path.chmod(mode)

    def walk(self, fault=":", **overrides):
        env = os.environ | {
            "PWQ_TREE": str(self.tree), "PWQ_OUT": str(self.tree / "out"),
            "PWQ_GPU_TARGET": "90", "DF_FACTORY": str(self.tree / "factory"),
            "AETHERFALL_CITY_WALK_DIR": str(self.tree / "city"),
            "AETHERFALL_CITY_WALK_LAYOUT_DIR": str(self.tree / "layout"),
            "FAKE_FAULT": fault, "FAKE_RECEIPTS": str(self.tree / "receipts.jsonl"),
            "FAKE_CARD_PIDS": str(self.tree / "card-pids"),
            "PATH": f"{self.tree / 'bin'}:{os.environ['PATH']}",
        } | overrides
        return subprocess.run(
            ["bash", str(self.tree / "tools/walk_render_scale.sh")], cwd=self.tree, env=env,
            text=True, capture_output=True, check=False,
        )

    def receipts(self):
        lines = (self.tree / "receipts.jsonl").read_text().splitlines()
        return [json.loads(line) for line in lines]

    def assert_fails(self, fault, message):
        result = self.walk(fault)
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(message, result.stderr)

    def test_a_good_walk_prints_the_median_gpu_time_of_each_scale(self):
        result = self.walk()

        self.assertEqual(result.returncode, 0, result.stderr)
        for name, median in (("move-1x", "8.00"), ("move-15x", "12.00"), ("move-2x", "20.00")):
            self.assertIn(f"render-scale-{name}: median gpu_ms {median} over 3 frames", result.stdout)

    def test_each_move_prints_the_cards_clock_and_peak_memory(self):
        result = self.walk()

        self.assertEqual(result.returncode, 0, result.stderr)
        for name in ("move-1x", "move-15x", "move-2x"):
            self.assertIn(f"render-scale-{name}: graphics clock 2400 to 2600 MHz, median 2500, "
                          "over 2 samples of the move", result.stdout)
            self.assertIn(f"render-scale-{name}: memory of the whole card at most 5000 MiB, "
                          "800 before the game", result.stdout)

    def test_no_card_log_outlives_the_walk(self):
        for fault in (":", "move-1x:no-gpu", "move-1x:walker-dies"):
            with self.subTest(fault=fault):
                self.walk(fault)
                for pid in (self.tree / "card-pids").read_text().split():
                    self.assertFalse(Path("/proc", pid).exists(), pid)

    def test_a_move_without_a_clock_sample_fails(self):
        result = self.walk(FAKE_CARD="no-clock")

        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn("no graphics clock in the last 15 s", result.stderr)

    def test_every_run_has_its_size_flags_and_own_settings(self):
        self.assertEqual(self.walk().returncode, 0)

        receipts = self.receipts()
        self.assertEqual([run["name"] for run in receipts], RUNS)
        self.assertEqual([run["size"] for run in receipts], SIZES)
        for run in receipts:
            self.assertIn(f"display.size = {run['size']}", run["settings"])
            self.assertEqual(run["game"][:len(STILL)], STILL)
            if run["name"] in LIVE_HOME_RUNS:
                self.assertEqual(run["game"][len(STILL):-1], ["--home", "--continue", "--home-save"])
            else:
                self.assertEqual(run["game"][len(STILL):], ["--rock-city"])
            self.assertEqual({"-f", "-V"} <= set(run["walker"]), run["name"].startswith("move-"))
        saved = [run["settings"][-1] for run in receipts if run["name"].startswith("move-")]
        self.assertEqual(saved, ["game.gfx_scale = 1", "game.gfx_scale = 1.5", "game.gfx_scale = 2"])

    def test_every_live_home_run_has_its_own_copy_of_the_save(self):
        self.assertEqual(self.walk().returncode, 0)

        runs = [run for run in self.receipts() if run["name"] in LIVE_HOME_RUNS]
        self.assertEqual({run["saved_month"] for run in runs}, {"save"})
        self.assertEqual(len({run["save"] for run in runs}), len(LIVE_HOME_RUNS))
        for run in runs:
            self.assertIn(f"walk-render-scale-{run['name']}.", run["save"])

    def test_the_moves_zoom_in_on_live_home_with_windows_and_names_hidden(self):
        self.assertEqual(self.walk().returncode, 0)

        moves = [run for run in self.receipts() if run["name"].startswith("move-")]
        for run in moves:
            steps = run["walker"][run["walker"].index("-i") + 1]
            order = [steps.index(part) for part in (
                r"new\scity\sready", "key:F1", r"Home\swindows:\sHidden", "key:L",
                r"City\snames:\sHidden", "scroll:12", "shot:move-0", "drag:3:60:0:4",
                "shot:move-3")]
            self.assertEqual(order, sorted(order), steps)

    def test_the_moves_share_their_steps_after_the_waits(self):
        self.assertEqual(self.walk().returncode, 0)

        moves = [run for run in self.receipts() if run["name"].startswith("move-")]
        steps = [
            [step for step in run["walker"][run["walker"].index("-i") + 1].split()
             if not step.startswith("waitlog:")]
            for run in moves
        ]
        self.assertEqual(steps[0], steps[1])
        self.assertEqual(steps[0], steps[2])

    def test_2x_goes_through_the_battle_and_a_smaller_window(self):
        self.assertEqual(self.walk().returncode, 0)

        run = next(run for run in self.receipts() if run["name"] == "pick-2x")
        steps = run["walker"][run["walker"].index("-i") + 1].split()
        self.assertEqual(steps.count("key:F9:0.2"), 2)
        self.assertEqual([step for step in steps if step.startswith("resize:")],
                         ["resize:roadside:960:540", "resize:roadside:1280:720"])
        self.assertEqual([step for step in steps if step.startswith("shot:")],
                         ["shot:picked", "shot:battle-2x", "shot:home-again-2x", "shot:resized-2x"])

    def test_a_different_building_at_2x_fails(self):
        self.assert_fails("pick-2x:other-pick", "expected only 'Home picked bench_hall_1'")

    def test_an_apply_that_changes_nothing_fails(self):
        self.assert_fails("settings:apply-lost", "expected scale line")

    def test_a_scaled_move_without_its_size_line_fails(self):
        self.assert_fails("move-2x:no-scale-line", "expected scale line")

    def test_a_game_error_fails(self):
        self.assert_fails("small:error", "unexpected ERROR")

    def test_a_blank_picture_fails(self):
        self.assert_fails("settings:blank", "blank picture")

    def test_a_move_without_video_fails(self):
        self.assert_fails("move-15x:no-video", "missing or stale evidence")

    def test_a_move_without_graphics_times_fails(self):
        self.assert_fails("move-1x:no-gpu", "no graphics time")

    def test_a_missing_city_stops_before_any_run(self):
        result = self.walk(AETHERFALL_CITY_WALK_DIR=str(self.tree / "absent"))

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("The new Rock City is not at", result.stderr)
        self.assertFalse((self.tree / "receipts.jsonl").exists())


if __name__ == "__main__":
    unittest.main()

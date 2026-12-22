"""Tests for tools/speed/gardens.sh with the gardens walk's fake game, which here also traces its
frames against a clock, and a fake nvidia-smi that writes the card's clocks.

Run: python3 -B tools/speed/test_gardens.py"""

from datetime import datetime, timezone
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest

TOOLS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(TOOLS))
import test_walk_home_gardens as walk_test  # noqa: E402

SPEED = TOOLS / "speed/gardens.sh"
# The runs before the timed ones, at 1280x720: the references and the loading covers.
UNTIMED_RUNS = ("off", "low", "high", "bare", "off-return", "high-return")
# The timed runs in order, all at 2560x1440: in plain light, then under the golden light.
TIMED_RUNS = ("gpu-off", "gpu-low", "gpu-high", "gpu-off-again")
GOLDEN_RUNS = ("gpu-off-golden", "gpu-high-golden")
# What the queue sets for a job that has the card to itself.
ALONE = {"PWQ_GPU_TARGET": "90", "PWQ_GPU_EXCLUSIVE": "1"}

FAKE_TIMING = r'''from datetime import datetime, timezone
import time

# A timed run is played step by step against a clock: the game logs what the keys do at their
# times, and every frame is traced with the GPU time of what it shows.
timed = run.startswith("gpu-")
TRACE_START = 1_750_000_000.0  # the wall second at which the trace's elapsed_s was 0
FIRST_FRAME_S = 4.0
FRAME_S = 0.060  # what the private display takes for a 2560x1440 frame
BASE_MS = {"opening": {"off": 8.0, "low": 8.6, "high": 9.0},
           "nearer": {"off": 8.5, "low": 9.2, "high": 9.7}}
kind_of_run = next((kind for kind in ("low", "high") if kind in run), "off")
# What the card does in a run unless the test says otherwise: the graphics and memory clock in MHz
# and the memory in use in MiB, a sample every half second. With "ms" a frame's GPU time is that in
# both views; "more_ms" is added to what the run would cost; with "dip_mhz" every eighth sample has
# that graphics clock; with "nearer_mhz" the clock changes to it as the wheel turns; with
# "dies_s" the sampler writes nothing from that many seconds after the wheel.
card = ({"mhz": 1800, "mem": 7001, "every": 0.5, "used": {"off": 2000, "low": 2200, "high": 2500}[kind_of_run]}
        | json.loads(os.environ["CARD"]).get(run, {}))
MOVING_MS, NAMES_SHOWN_MS = 500.0, 300.0
# How many frames in a row of each long view keep one GPU time, as when no new one comes.
HELD_FRAMES = json.loads(os.environ["HELD"]).get(run, 0)


def gpu_ms(view):
    """A frame's GPU time in a view at rest; the golden light costs 2 ms in every run."""
    ms = card.get("ms", BASE_MS[view][kind_of_run] + (2 if golden else 0))
    return round(ms + card.get("more_ms", 0), 2)


def stamp(elapsed):
    at = datetime.fromtimestamp(TRACE_START + elapsed, timezone.utc)
    return at.strftime("%Y-%m-%dT%H:%M:%S.%fZ")


def play_timed():
    """game.log, frames.csv and gpu.csv of a timed run, from its steps."""
    events = [(FIRST_FRAME_S, line) for line in log]
    events.append((FIRST_FRAME_S, "Home view: live Home at tick 1800 hash 43696610d6c33818"))
    frame_s = {f"slow-frames-{run}": 0.13, f"slowest-seen-frames-{run}": 0.1}.get(fault, FRAME_S)
    rows, elapsed, view, names, seen = [], FIRST_FRAME_S, "opening", True, 0
    arrives_at = FIRST_FRAME_S
    turned_at = None

    def frames(seconds):
        nonlocal elapsed
        held = HELD_FRAMES if seconds >= 9 else 0
        for index in range(max(1, round(seconds / frame_s))):
            ms = MOVING_MS if elapsed < arrives_at else NAMES_SHOWN_MS if names else gpu_ms(view)
            # A real card never takes the same time twice in a row for long.
            ms = round(ms + (-0.01, 0.0, 0.01)[len(rows) % 3], 2)
            # With "groups", of each 20 frames one is 3 ms quicker, one 9 ms slower and four,
            # a second group, 2 ms slower.
            if "groups" in card:
                ms = round(ms + {0: -3, 1: 9, 2: 2, 7: 2, 12: 2, 17: 2}.get(len(rows) % 20, 0), 2)
            rows.append((elapsed, 7.77 if 100 <= index < 100 + held else ms))
            elapsed += frame_s

    def press(line):
        events.append((elapsed, line))

    for step in steps:
        kind, _, rest = step.partition(":")
        if kind == "waitlog":
            pattern = rest.rpartition(":")[0]
            found = [index for index, (_, line) in enumerate(events)
                     if index >= seen and re.search(pattern, line)]
            assert found, f"{step} never comes in run {run}"
            seen = found[0] + 1
            continue
        if step.startswith("key:F1:"):
            press("Home windows: Hidden")
        elif step.startswith("key:L:"):
            names = not names
            press(f"City names: {'Shown' if names else 'Hidden'}")
        elif step == "scroll:2":
            arrives_at, turned_at = elapsed + 0.7, elapsed
            view = "opening" if wheel_missed else "nearer"
        elif kind == "sleep":
            frames(float(rest))
        elif kind == "settle":
            # The walker captures until the camera stands, then once more.
            frames(max(arrives_at - elapsed, 0) + 1.0)
        elif kind not in ("at", "shot"):
            raise AssertionError(f"the fake game does not know {step}")
        frames(0.2)
    if fault == f"extra-mark-{run}":
        press("City names: Shown")
    saved_at = rows[-1][0] + (5.0 if (fault, run) == ("clock-jump", "gpu-high") else 0.0)
    if (fault, run) != ("no-save-line", "gpu-high"):
        events.append((saved_at, "Home 1800: saved save.ron hash 43696610d6c33818"))
    (out / "game.log").write_text("".join(f"{stamp(at)}  INFO aetherfall: {line}\n"
                                          for at, line in events))
    (out / "frames.csv").write_text("frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms\n" + "".join(
        f"{index},{at:.4f},1800,,,{ms}\n" for index, (at, ms) in enumerate(rows)))
    write_card_plan(turned_at, elapsed)


def write_card_plan(turned_at, until):
    """What the fake nvidia-smi writes when the walk stops it, the last line cut short."""
    every = card["every"]
    count = int((until - FIRST_FRAME_S) / every) if every else 0
    lines = []
    for index in range(count):
        elapsed = FIRST_FRAME_S + index * every
        if "dies_s" in card and elapsed >= turned_at + card["dies_s"]:
            break
        at = datetime.fromtimestamp(TRACE_START + elapsed)
        mhz = card["dip_mhz"] if "dip_mhz" in card and index % 8 == 0 else card["mhz"]
        if "nearer_mhz" in card and elapsed >= turned_at:
            mhz = card["nearer_mhz"]
        lines.append(f"{at:%Y/%m/%d %H:%M:%S.%f}"[:-3] + f", {mhz}, {card['mem']}, {card['used']}\n")
    (tree / "card-plan").write_text("".join(lines) + "2026/12/22 10:00:")
    # A game takes seconds to start, so the walk's sampler is running before there is a frame.
    ready = tree / "card-ready"
    deadline = time.monotonic() + float(os.environ.get("CARD_WAIT_S", "20"))
    while not ready.exists() and time.monotonic() < deadline:
        time.sleep(0.02)
    ready.unlink(missing_ok=True)


if timed:
    play_timed()

'''

# Records how it was asked and its process, then writes what the fake game planned once it is
# stopped, as the real one writes while it runs.
FAKE_NVIDIA_SMI = r'''#!/usr/bin/env bash
trap 'kill $!; cat "$PWQ_TREE/card-plan"; exit 0' TERM
sleep 60 >/dev/null 2>&1 &
echo "$$ $*" >> "$PWQ_TREE/card-calls"
: > "$PWQ_TREE/card-ready"
wait $!
'''
SAMPLER_QUERY =("-i 0 --query-gpu=timestamp,clocks.gr,clocks.mem,memory.used "
                 "--format=csv,noheader,nounits -lms 500")


class SpeedGardens(walk_test.GardensTree):
    SCRIPT = SPEED
    FAKE_WALKER = walk_test.FAKE_GAME + FAKE_TIMING + walk_test.FAKE_STILLS
    FAKE_NVIDIA_SMI = FAKE_NVIDIA_SMI

    def environment(self, fault, card=None, held=None, claim=ALONE, **options):
        return (super().environment(fault, **options)
                | {"CARD": json.dumps(card or {}), "HELD": json.dumps(held or {}),
                   "PWQ_OUT": str(self.tree)}
                | claim)

    def card_calls(self):
        calls = self.tree / "card-calls"
        return calls.read_text().splitlines() if calls.exists() else []

    def line_of(self, run, kind, view="opening", quality="High", light="plain light"):
        start = f"home-gardens: {kind} 2560x1440 {light} {view} {quality}: "
        found = [line.removeprefix(start) for line in run.stdout.splitlines()
                 if line.startswith(start)]
        self.assertEqual(len(found), 1, run.stdout)
        return found[0]

    def assert_estimate(self, card, reason, **which):
        """An estimate says why and is no failure."""
        line = self.line_of(self.run_through(card=card), "cost", **which)
        self.assertRegex(line, f"; estimate: .*{reason}")
        return line

    def assert_measured(self, card, **which):
        line = self.line_of(self.run_through(card=card), "cost", **which)
        self.assertTrue(line.endswith("; measured"), line)
        return line

    def assert_breaks_the_timing(self, name, fault, message, **options):
        """A broken run gives no cost in its light. A golden one fails after the plain light's
        lines."""
        run = self.assert_fails(fault, message, **options)
        self.assertNotIn("2560x1440 golden light", run.stdout, fault)
        if name in GOLDEN_RUNS:
            self.assertIn("cost 2560x1440 plain light nearer High: ", run.stdout, fault)
        else:
            self.assertNotIn("cost 2560x1440", run.stdout, fault)

    def test_a_working_game_is_measured_and_the_release_is_only_read(self):
        before = self.release_snapshot()
        run = self.run_through()
        same_clock = "Off 1800/1800/1800, {0} 1800/1800/1800; cost at 2572 MHz {1} ms; measured"
        for view, quality, off, off_spread, with_quality, spread, cost, converted in (
            ("opening", "Low", "8.00", "7.99/8.01", "8.60", "8.59/8.61", "0.60", "0.42"),
            ("opening", "High", "8.00", "7.99/8.01", "9.00", "8.99/9.01", "1.00", "0.70"),
            ("nearer", "Low", "8.50", "8.49/8.51", "9.20", "9.19/9.21", "0.70", "0.49"),
            ("nearer", "High", "8.50", "8.49/8.51", "9.70", "9.69/9.71", "1.20", "0.84"),
        ):
            self.assertEqual(
                self.line_of(run, "cost", view, quality),
                f"Off {off} ms (p10/p90 {off_spread} and {off_spread}), "
                f"{quality} {with_quality} ms (p10/p90 {spread}), cost {cost} ms; graphics MHz "
                f"lowest/median/highest: {same_clock.format(quality, converted)}")
        for view in ("opening", "nearer"):
            self.assertIn("cost 1.00 ms" if view == "opening" else "cost 1.20 ms",
                          self.line_of(run, "cost", view, light="golden light"))
        self.assertEqual(self.line_of(run, "memory"),
                         "graphics memory Off 2000 MiB, High 2500 MiB, difference 500 MiB "
                         "(whole card, other programs included)")
        for kind in ("cost", "memory"):
            # Two views: Low and High in plain light, High under the golden light.
            self.assertEqual(run.stdout.count(f"home-gardens: {kind} 2560x1440 "), 6)
        self.assertNotRegex(run.stdout, r"PASS|FAIL|HOLD|budget|BUDGET")
        for name in TIMED_RUNS + GOLDEN_RUNS:
            self.assertEqual(self.stills_of(name), ["nearer", "opening"], name)
        self.assertEqual(self.release_snapshot(), before)
        self.assertFalse((self.tree / "target/playtest/walk-home-gardens-releases").exists())

    def test_the_runs_are_these_and_only_the_timed_ones_are_traced(self):
        self.run_through()
        self.assertEqual(self.runs(), [f"{name} 1280x720 reduced" for name in UNTIMED_RUNS]
                         + [f"{name} 2560x1440 reduced traced"
                            for name in TIMED_RUNS + GOLDEN_RUNS])

    def test_without_the_card_to_itself_it_refuses_before_any_game_starts(self):
        for missing in ALONE:
            with self.subTest(missing=missing):
                claim = {name: value for name, value in ALONE.items() if name != missing}
                self.assert_fails("", "needs the graphics card to itself", claim=claim)
                self.assertFalse((self.tree / "calls").exists())
                self.assertEqual(self.card_calls(), [])

    def test_a_broken_untimed_run_gives_no_figure(self):
        for fault, message in (
            ("unfitted-low", "run low did not log exactly once"),
            ("unfitted-bare", "run bare did not log exactly once"),
            ("touched-off", "the gardens were touched with Gardens Off in run off"),
            ("touched-off-return", "the gardens were touched with Gardens Off in run off-return"),
            ("refused-high-return", "the gardens were refused in run high-return"),
        ):
            with self.subTest(fault=fault):
                run = self.assert_fails(fault, message)
                self.assertNotIn("home-gardens: cost", run.stdout)
                self.assertNotIn("cover at", run.stdout)

    def test_a_small_run_of_a_quality_without_plants_gives_no_figure(self):
        # Its timed run would draw none either, and the two would agree.
        for name in ("low", "high"):
            with self.subTest(run=name):
                run = self.assert_fails(f"no-plants-{name}",
                                        f"no new plant shows in run {name}: {name}-opening and "
                                        "bare-opening")
                self.assertNotIn("home-gardens: cost", run.stdout)
                self.assertNotIn("cover at", run.stdout)

    def test_an_untimed_run_that_breaks_off_stops_before_any_timed_run(self):
        for name in ("bare", "high-return"):
            with self.subTest(run=name):
                (self.tree / "calls").unlink(missing_ok=True)
                self.assert_fails(f"walker-{name}", f"Dark Factory walk {name} failed")
                self.assertFalse([call for call in self.runs() if call.startswith("gpu-")])

    def test_a_timed_run_without_the_gardens_it_should_have_fails(self):
        # Refused gardens cost nothing, which must not be reported as their cost.
        faults = [("gpu-high", "unfitted", "run gpu-high did not log exactly once"),
                  ("gpu-off", "refused", "the gardens were touched with Gardens Off in run gpu-off")]
        for name in TIMED_RUNS:
            if "off" in name:
                faults.append((name, "touched",
                               f"the gardens were touched with Gardens Off in run {name}"))
            else:
                faults.append((name, "refused", f"the gardens were refused in run {name}"))
        for name, kind, message in faults:
            with self.subTest(run=name, fault=kind):
                self.assert_breaks_the_timing(name, f"{kind}-{name}", message)

    def test_a_timed_run_that_is_not_what_it_says_fails(self):
        for name, fault, message in (
            ("gpu-low", "drew-high", "run gpu-low did not fit what run low fitted"),
            ("gpu-high-golden", "no-plants", "the plants of run gpu-high-golden are missing"),
            ("gpu-high", "no-plants", "the opening of run gpu-high is nearer the city"),
            ("gpu-low", "lost-notch", "too much for one camera"),
            ("gpu-high-golden", "lost-notch", "too much for one camera"),
            ("gpu-off", "lost-notch", "the two Off runs did not reach the same nearer view"),
            ("gpu-off-again", "lost-notch", "the two Off runs did not reach the same nearer view"),
            ("gpu-high", "wrong-window", "run gpu-high did not run in a 2560x1440 window"),
            ("gpu-high-golden", "wrong-still", "is 640x360, not 2560x1440"),
            ("gpu-off", "lit", "run gpu-off was not drawn in plain light"),
            ("gpu-high", "lightless", "run gpu-high was not drawn in plain light"),
            ("gpu-high-golden", "dark", "did not draw the golden light"),
            ("gpu-high-golden", "wheel-missed", "the wheel did not reach the Table"),
        ):
            with self.subTest(run=name, fault=fault):
                self.assert_breaks_the_timing(name, f"{fault}-{name}", message)

    def test_off_runs_stills_are_compared_without_a_tolerance_for_crawl(self):
        self.run_through(crawl={"gpu-off-again": 0.0005})
        self.assert_fails("", "the two Off runs did not reach the same nearer view",
                          crawl={"gpu-off-again": 0.004})

    def test_the_golden_light_has_to_be_in_the_timed_picture(self):
        self.assert_breaks_the_timing("gpu-off-golden", "", "the golden light is not in the picture",
                                      tint=0.018)

    def test_an_error_in_a_timed_run_fails(self):
        for name in TIMED_RUNS + GOLDEN_RUNS:
            with self.subTest(run=name):
                self.assert_breaks_the_timing(name, f"error-{name}", "an error or a panic")

    def test_a_timed_run_that_breaks_off_fails(self):
        for name, fault, message in (
            ("gpu-low", "walker-gpu-low", "Dark Factory walk gpu-low failed"),
            ("gpu-off-again", "walker-gpu-off-again", "Dark Factory walk gpu-off-again failed"),
            ("gpu-high-golden", "walker-gpu-high-golden",
             "Dark Factory walk gpu-high-golden failed"),
            ("gpu-high", "extra-mark-gpu-high", "cannot tell its views apart"),
            ("gpu-high", "clock-jump", "cannot tie the trace to the log"),
            ("gpu-high", "no-save-line", "cannot tie the trace to the log"),
        ):
            with self.subTest(fault=fault):
                self.assert_breaks_the_timing(name, fault, message)

    def test_a_still_that_never_settles_is_named_with_its_run(self):
        for name, still in (("gpu-low", "opening"), ("gpu-high", "nearer"),
                            ("gpu-off-golden", "nearer")):
            with self.subTest(run=name, still=still):
                self.assert_breaks_the_timing(
                    name, f"settle-{still}-{name}",
                    f"Dark Factory walk {name} failed before it had its still {still}")

    def test_frames_as_slow_as_kept_runs_drew_are_enough(self):
        # 100 ms a frame: slower than the slowest kept median, 88 ms.
        for name in ("gpu-high", "gpu-off-golden"):
            with self.subTest(run=name):
                self.run_through(f"slowest-seen-frames-{name}")

    def test_a_run_with_too_few_frames_fails(self):
        for name in ("gpu-high", "gpu-off-golden"):
            with self.subTest(run=name):
                self.assert_breaks_the_timing(name, f"slow-frames-{name}", f"run {name} has only")

    def test_a_cost_is_reported_and_never_judged(self):
        for card, words in (
            ({"gpu-high": {"more_ms": 30}}, r"High 39\.00 ms \([^)]*\), cost 31\.00 ms"),
            # Cheaper than Off, as a quality that draws less may be.
            ({"gpu-high": {"ms": 1.0}}, r"High 1\.00 ms \([^)]*\), cost -7\.00 ms"),
        ):
            with self.subTest(card=card):
                self.assertRegex(self.assert_measured(card), words)

    def test_a_second_group_of_frames_shows_beside_the_median(self):
        line = self.assert_measured({"gpu-high": {"groups": True}})
        self.assertIn("High 9.00 ms (p10/p90 8.99/11.01), cost 1.00 ms", line)

    def test_the_same_work_at_different_clocks_is_an_estimate_of_about_nothing(self):
        # 2 ms of work at 2572 MHz takes longer on the lightly loaded Off runs' card.
        slow, fast = ({"mhz": mhz, "ms": 2 * 2572 / mhz} for mhz in (870, 1762))
        line = self.assert_estimate(
            {"gpu-off": slow, "gpu-off-again": slow, "gpu-high": fast},
            "the graphics clocks' medians, 870 to 1762 MHz, are more than 3% apart")
        self.assertIn("Off 870/870/870, High 1762/1762/1762; cost at 2572 MHz 0.00 ms", line)

    def test_clocks_2_percent_apart_are_measured_and_4_percent_apart_are_not(self):
        self.assert_measured({"gpu-high": {"mhz": 1836}})
        self.assert_estimate({"gpu-high": {"mhz": 1872}}, "1800 to 1872 MHz, are more than 3% apart")

    def test_a_memory_clock_of_another_step_is_an_estimate(self):
        self.assert_estimate({"gpu-high": {"mem": 810}},
                             "the memory clocks, 810 and 7001 MHz, differ")

    def test_off_runs_0_3_ms_apart_are_measured_and_further_apart_are_not(self):
        line = self.assert_measured({"gpu-off-again": {"more_ms": 0.3}})
        self.assertIn("Off 8.15 ms (p10/p90 7.99/8.01 and 8.29/8.31), High 9.00 ms", line)
        self.assertIn("cost 0.85 ms", line)
        self.assert_estimate({"gpu-off-again": {"more_ms": 0.31}},
                             "the two Off runs are 0.31 ms apart, more than 0.3 ms")

    def test_a_run_without_clock_samples_is_an_estimate(self):
        # No samples at all, and one every two seconds, as the walker's own log has.
        for every in (0, 2):
            with self.subTest(every=every):
                line = self.assert_estimate({"gpu-high": {"every": every}},
                                            "a run has too few clock samples")
                self.assertIn("High 9.00 ms (p10/p90 8.99/9.01), cost 1.00 ms", line)
                self.assertIn("cost at 2572 MHz not known", line)
        self.assert_measured({"gpu-high": {"every": 1}})

    def test_each_view_is_measured_with_the_clock_of_its_own_seconds(self):
        card = {"gpu-high": {"nearer_mhz": 870}}
        self.assert_measured(card)
        self.assert_estimate(card, "870 to 1800 MHz", view="nearer")

    def test_a_sampler_that_stops_halfway_through_a_view_leaves_its_clock_unknown(self):
        card = {"gpu-high": {"dies_s": 14}}
        self.assert_measured(card)
        self.assert_estimate(card, "a run has too few clock samples", view="nearer")

    def test_a_gpu_time_that_stands_still_fails_the_run(self):
        self.run_through(held={"gpu-high": 60})
        for name, frames in (("gpu-high", 61), ("gpu-off-golden", 1000)):
            with self.subTest(run=name, frames=frames):
                self.assert_breaks_the_timing(name, "", f"run {name} held one gpu_ms for",
                                              held={name: frames})

    def test_the_graphics_clocks_lowest_median_and_highest_are_printed(self):
        line = self.assert_measured({"gpu-high": {"dip_mhz": 1200}})
        self.assertIn("Off 1800/1800/1800, High 1200/1800/1800", line)

    def test_the_graphics_memory_is_the_median_of_both_off_runs_and_of_the_quality(self):
        card = {"gpu-off-again": {"used": 2100}, "gpu-low": {"used": 1900}}
        run = self.run_through(card=card)
        self.assertEqual(self.line_of(run, "memory", quality="Low"),
                         "graphics memory Off 2050 MiB, Low 1900 MiB, difference -150 MiB "
                         "(whole card, other programs included)")
        run = self.run_through(card={"gpu-high": {"every": 0}})
        self.assertEqual(self.line_of(run, "memory"),
                         "graphics memory not known (whole card, other programs included)")

    def test_the_golden_light_is_reported_like_the_plain_one(self):
        golden = {"light": "golden light"}
        line = self.assert_measured({"gpu-high-golden": {"more_ms": 3}}, **golden)
        self.assertIn("Off 10.00 ms (one Off run, p10/p90 9.99/10.01), "
                      "High 14.00 ms (p10/p90 13.99/14.01), cost 4.00 ms", line)
        line = self.assert_estimate({"gpu-high-golden": {"mhz": 870}}, "870 to 1800 MHz", **golden)
        self.assertIn("one Off run", line)

    def test_each_timed_run_has_the_card_sampled_and_the_sampler_stopped(self):
        self.run_through()
        calls = self.card_calls()
        self.assertEqual([call.split(" ", 1)[1] for call in calls],
                         [SAMPLER_QUERY] * len(TIMED_RUNS + GOLDEN_RUNS))
        for call in calls:
            with self.assertRaises(ProcessLookupError, msg=call):
                os.kill(int(call.split()[0]), 0)

    def test_only_the_golden_runs_store_the_golden_light_on_with_taa(self):
        self.run_through()
        for name in UNTIMED_RUNS + TIMED_RUNS + GOLDEN_RUNS:
            light = "on" if name in GOLDEN_RUNS else "off"
            self.assertIn(f"game.gfx_home_look = {light}", self.settings_of(name), name)
            self.assertEqual("game.gfx_aa = taa" in self.settings_of(name), name in GOLDEN_RUNS,
                             name)

    def test_the_cover_times_with_and_without_the_gardens_stand_side_by_side(self):
        run = self.run_through()
        for moment in ("launch", "return from battle"):
            self.assertIn(f"cover at {moment}: Off 100 ms, High 150 ms", run.stdout)


def the_speed_judge():
    shared = walk_test.judging_code(walk_test.WALK)[-2]
    return walk_test.load_judge(SPEED, shared, walk_test.judging_code(SPEED)[-1])


class TheTimedViewsFrames(unittest.TestCase):
    """Which traced frames count for a view, from a log and a trace written by hand."""

    TRACE_START = 1_750_000_000.0
    # The wall-clock second, after the trace's start, of each "City names" line.
    MARKS = ((8, "Hidden"), (10, "Shown"), (11, "Hidden"), (20, "Shown"), (21, "Hidden"),
             (25, "Shown"), (26, "Hidden"), (35, "Shown"), (36, "Hidden"))

    def log(self):
        def line(at, text):
            stamp = datetime.fromtimestamp(self.TRACE_START + at, timezone.utc)
            return f"{stamp:%Y-%m-%dT%H:%M:%S.%fZ}  INFO aetherfall: {text}\n"

        marks = "".join(line(at, f"City names: {names}") for at, names in self.MARKS)
        return (line(4, "Home view: live Home at tick 1800 hash 0") + marks
                + line(40, "Home 1800: saved save.ron hash 0"))

    def test_frames_of_the_camera_moving_and_of_the_other_view_are_never_counted(self):
        # A frame every quarter second: 11 to 20 is the opening, 26 to 35 the nearer view, the
        # wheel turns at 22 and everything else is some other picture.
        def shown(at):
            return 1.0 if 11.5 <= at <= 19.75 else 2.0 if 26.5 <= at <= 34.75 else 900.0

        rows = [(quarter / 4, shown(quarter / 4)) for quarter in range(16, 161)]
        judge, log = the_speed_judge(), self.log()
        frames = judge["view_frames"](judge["view_spans"]("gpu-high", log),
                                      judge["trace_start_s"]("gpu-high", log, rows), rows)
        self.assertEqual(frames, {"opening": [1.0] * 34, "nearer": [2.0] * 34})


class TheCardsClock(unittest.TestCase):
    """The clock rules on samples written by hand."""

    def setUp(self):
        self.judge = the_speed_judge()

    def doubt(self, *clocks):
        card = self.judge["CardClock"]
        return self.judge["clock_doubt"]([card(*clock) for clock in clocks])

    def test_clocks_up_to_3_percent_apart_are_compared(self):
        self.assertIsNone(self.doubt((1000, 7001), (1030, 7001), (1015, 7001)))
        self.assertIsNotNone(self.doubt((1000, 7001), (1031, 7001)))

    def test_the_clock_of_a_span_is_the_median_of_the_samples_inside_it(self):
        sample = self.judge["CardSample"]
        samples = [sample(at / 2, 2000 if at % 4 else 1000, 7001, 900) for at in range(40)]
        outside = [sample(30.0, 9999, 810, 900)]
        self.assertEqual(self.judge["clock_over"](samples + outside, 2.0, 10.0), (2000, 7001))
        self.assertIsNone(self.judge["clock_over"](samples[::4], 2.0, 10.0))

    def clock_without(self, *silent):
        """The clock of the span from 2 to 10 s, sampled twice a second except in the silent
        stretches, each open at both ends."""
        sample = self.judge["CardSample"]
        samples = [sample(at / 2, 1800, 7001, 900) for at in range(40)
                   if not any(start < at / 2 < end for start, end in silent)]
        return self.judge["clock_over"](samples, 2.0, 10.0)

    def test_the_samples_must_cover_the_whole_span_without_a_gap_over_a_second(self):
        for where, second, longer in (
            ("in the middle", (5.0, 6.0), (5.0, 6.5)),
            ("at the start", (1.0, 3.0), (1.0, 3.5)),
            ("at the end", (9.0, 11.0), (8.5, 11.0)),
        ):
            with self.subTest(where=where):
                self.assertEqual(self.clock_without(second), (1800, 7001))
                self.assertIsNone(self.clock_without(longer))

    def test_lines_cut_short_or_without_numbers_are_no_samples(self):
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "card.csv"
            path.write_text("2026/12/22 10:00:00.000, [N/A], 7001, 900\n"
                            "2026/12/22 10:00:00.500, 1800, 7001, 900\n"
                            "2026/12/22 10:00:01.000, 1800, 7001, 9")
            samples = self.judge["card_samples"](path)
        self.assertEqual([sample[1:] for sample in samples], [(1800, 7001, 900)])


load_tests = walk_test.load_tests


if __name__ == "__main__":
    unittest.main()

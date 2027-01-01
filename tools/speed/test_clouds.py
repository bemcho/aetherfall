#!/usr/bin/env python3
"""The clouds' speed measurement, read through the walk test's fake walker: no game runs."""
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import textwrap
import unittest

TOOLS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(TOOLS))

import test_walk_home_weather as walk_test  # noqa: E402

SCRIPT = TOOLS / "speed/clouds.sh"
GOLDEN_RUNS = ["gpu-off-golden", "gpu-high-golden"]
TIMED_RUNS = ["gpu-off", "gpu-low", "gpu-high", "gpu-off-again", *GOLDEN_RUNS]
CLOUDS = {"gpu-off": "off", "gpu-low": "low", "gpu-high": "high", "gpu-off-again": "off",
          "gpu-off-golden": "off", "gpu-high-golden": "high"}
TIMED_VIEWS = walk_test.VIEWS
# The cost lines of a view: their title and the quality's name.
COST_TITLES = (("Low", "Low"), ("High", "High"), ("High, golden light", "High"))
# The fakes' own time: the still of timed view number i (from 0) is dated 10 * (i + 1) s after it,
# the trace begins at it, and each view's frames and card samples that count stand from 5.4 s to
# 8.1 s of its ten. What the fakes give outside those spans is dearer and slower, so a span read
# wrongly shows.
FAKE_EPOCH = 1_800_000_000
# What the queue sets for a walk that has the card to itself.
ALONE = {"PWQ_GPU_TARGET": "90", "PWQ_GPU_EXCLUSIVE": "1"}
stills_of = walk_test.stills_of


# The walk test's fake walker, which for a traced run also writes its frame trace: FAKE_<RUN>_MS, or
# FAKE_<RUN>_<VIEW>_MS, in each view's counted span and 9 ms more outside. FAKE_GAP=run:view leaves
# that view's span all but empty of frames. FAKE_WALKER_FAILS=run ends that run as a failed walker.
# A traced run ends, well or not, only once its card sampler has written all its samples: the sampler starts
# beside the walker, and the script stops it as the walker ends.
FAKE_WALKER = walk_test.FAKE_WALKER + textwrap.dedent(
    r'''
    if "-f" in options:
        import time
        sampled, give_up_s = out / "card-sampled", time.monotonic() + 60
        while not sampled.exists():
            if time.monotonic() > give_up_s:
                sys.exit(f"fake walker: no card samples for {run}")
            time.sleep(0.01)
        sampled.unlink()
    if run == os.environ.get("FAKE_WALKER_FAILS"):
        sys.exit(1)
    epoch = float(os.environ["FAKE_EPOCH"])
    if "-f" in options and run != os.environ.get("FAKE_NO_TRACE"):
        key = "FAKE_" + run.upper().replace("-", "_")
        default = {"gpu-low": "2.4", "gpu-high": "3.1", "gpu-off-golden": "5.0", "gpu-high-golden": "6.5"}
        whole_run = os.environ.get(f"{key}_MS", default.get(run, "2.0"))
        rows = ["frame_index,elapsed_s,tick,gpu_ms"]
        for index in range(1100):
            elapsed = index * 0.05
            view = views[min(int(elapsed // 10), len(views) - 1)]
            counted = 5.4 <= elapsed % 10 <= 8.1
            gpu = float(os.environ.get(f"{key}_{view.upper().replace('-', '_')}_MS", whole_run))
            if counted and os.environ.get("FAKE_GAP") == f"{run}:{view}" and index % 10:
                continue
            rows.append(f"{index},{elapsed:.4f},{2 + index},{gpu if counted else gpu + 9:.2f}")
        (out / "frames.csv").write_text("\n".join(rows) + "\n")
        os.utime(out / "frames.csv", (epoch + elapsed, epoch + elapsed))
    '''
)


# Stands in for nvidia-smi. Its output is the run's card.csv, which names the run. It writes a
# sample every half second about FAKE_EPOCH: in each view's counted span the run's clocks and used
# memory, outside them 300 MHz and 100 MiB. FAKE_<RUN>_MHZ, or FAKE_<RUN>_<VIEW>_MHZ, sets a
# graphics clock, FAKE_<RUN>_MEM_MHZ the memory clock, FAKE_<RUN>_USED_MIB the used memory and
# FAKE_<RUN>_SAMPLE_S the samples' spacing (0: none). With FAKE_SMI_STAYS it then stays, as
# nvidia-smi does, until it is stopped.
FAKE_SMI = textwrap.dedent(
    r'''
    #!/usr/bin/env python3
    import json, os, sys, time
    from datetime import datetime
    from pathlib import Path

    out = Path(os.readlink("/proc/self/fd/1")).parent
    run = out.name.removeprefix("walk-home-weather-")
    key = "FAKE_" + run.upper().replace("-", "_")
    with open(os.environ["FAKE_RECORD"] + ".smi", "a") as record:
        record.write(json.dumps({"run": run, "arguments": sys.argv[1:]}) + "\n")
    whole_run = os.environ.get(f"{key}_MHZ", "1305")
    memory = os.environ.get(f"{key}_MEM_MHZ", "9501")
    used = os.environ.get(f"{key}_USED_MIB", {"gpu-low": "3100", "gpu-high": "3200", "gpu-off-golden": "3500",
                                              "gpu-high-golden": "3800"}.get(run, "3000"))
    spacing = float(os.environ.get(f"{key}_SAMPLE_S", "0.5"))
    epoch = float(os.environ["FAKE_EPOCH"])
    views = ["OPENING", "AT_222M", "AT_40M", "FAR", "LOW"]
    for index in range(int(70 / spacing) if spacing else 0):
        elapsed = index * spacing
        view = views[min(int(elapsed // 10), len(views) - 1)]
        counted = 5.4 <= elapsed % 10 <= 8.1
        graphics = os.environ.get(f"{key}_{view}_MHZ", whole_run) if counted else "300"
        stamp = f"{datetime.fromtimestamp(epoch + elapsed):%Y/%m/%d %H:%M:%S.%f}"
        print(f"{stamp}, {graphics}, {memory}, {used if counted else 100}")
    sys.stdout.flush()
    stays = os.environ.get("FAKE_SMI_STAYS")
    if stays:
        with open(Path(os.environ["FAKE_RECORD"]).parent / "smi-pids", "a") as record:
            record.write(f"{os.getpid()}\n")
    (out / "card-sampled").touch()
    if stays:
        os.dup2(os.open(os.devnull, os.O_WRONLY), 2)
        time.sleep(60)
    '''
).lstrip()


def sourced(function, *arguments):
    result = walk_test.bash(f'. "$1"; shift; {function} "$@"', "bash", str(SCRIPT), *arguments)
    if result.returncode != 0:
        raise AssertionError(result.stderr)
    return result.stdout


def steps_of(run):
    return sourced("clouds_steps", run).split()


WALKS = walk_test.DeclaredWalks(FAKE_EPOCH=str(FAKE_EPOCH), **ALONE)


class Plan(unittest.TestCase):
    def test_the_script_parses(self):
        self.assertEqual(walk_test.bash('bash -n "$1"', "bash", str(SCRIPT)).returncode, 0)

    def test_the_timed_runs_in_launch_order(self):
        self.assertEqual(sourced('printf "%s\\n" "${CLOUDS_RUNS[@]}"').split(), TIMED_RUNS)

    def test_the_timed_runs_take_the_walks_path_of_five_views(self):
        """Only the hold before each still is longer, for the frames that are timed inside it."""
        for run in TIMED_RUNS:
            view_run = "views-off-golden-1440" if run in GOLDEN_RUNS else "views-off-1440"
            with self.subTest(run=run):
                walked = walk_test.sourced("weather_steps", view_run).replace("sleep:1 shot:", "sleep:5 shot:")
                self.assertEqual(steps_of(run), walked.split())

    def test_the_golden_runs_are_held_at_the_golden_noon(self):
        for run in TIMED_RUNS:
            with self.subTest(run=run):
                tick = 120 if run in GOLDEN_RUNS else 60
                self.assertIn(f"waitlog:Home\\s{tick}\\shash\\s:90", steps_of(run))

    def test_each_timed_view_is_held_for_its_window_before_its_still(self):
        script = SCRIPT.read_text()
        window, before_still = (float(re.search(rf"^{name} = ([0-9.]+)$", script, re.M)[1])
                                for name in ("VIEW_WINDOW_S", "VIEW_END_BEFORE_STILL_S"))
        steps = steps_of("gpu-off")
        for view in TIMED_VIEWS:
            with self.subTest(view=view):
                hold = steps[steps.index(f"shot:{view}") - 1]
                self.assertTrue(hold.startswith("sleep:"), hold)
                self.assertGreaterEqual(float(hold.removeprefix("sleep:")), window + before_still)


class Refusal(unittest.TestCase):
    def test_without_the_card_to_itself_no_game_starts(self):
        for missing in ALONE:
            with self.subTest(missing=missing), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                walk_test.install_fakes(root, FAKE_WALKER, FAKE_SMI)
                claim = {name: value for name, value in ALONE.items() if name != missing}
                claim.setdefault("PWQ_GPU_TARGET", "")
                walk = walk_test.run_script(SCRIPT, root, 0, claim)
                self.assertEqual(walk.result.returncode, 1)
                self.assertIn("needs the graphics card to itself", walk.result.stderr)
                self.assertEqual(walk.records, {})
                self.assertFalse((walk.directory / "record.jsonl.smi").exists())


class Launches(unittest.TestCase):
    """The measurement against the fake walker and a fake nvidia-smi."""

    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory()
        root = Path(cls.directory.name)
        walk_test.install_fakes(root, FAKE_WALKER, FAKE_SMI)
        plain = WALKS.declare({})
        made = walk_test.make_stills(root / "stills", CLOUDS, walk_test.faults_of(WALKS.fakes.values()))
        for view, path in made:
            dated = FAKE_EPOCH + 10 * (TIMED_VIEWS.index(view) + 1)
            os.utime(path, (dated, dated))
        cls.walked = WALKS.run(SCRIPT, root)
        cls.result, cls.records, cls.directory_of_plain = cls.walked[plain]

    @classmethod
    def tearDownClass(cls):
        cls.directory.cleanup()

    def assert_passes(self, walk):
        self.assertEqual(walk.result.returncode, 0, walk.result.stderr)

    def assert_fails_for(self, walk, *failures):
        self.assertNotEqual(walk.result.returncode, 0)
        for failure in failures:
            self.assertIn(failure, walk.result.stderr)

    def test_the_measurement_passes_on_plausible_evidence(self):
        self.assert_passes(self)

    def test_every_run_launches_once_in_order(self):
        self.assertEqual(list(self.records), TIMED_RUNS)

    def test_each_run_sets_the_owners_defaults_its_quality_and_light_and_vsync_off(self):
        for run, clouds in CLOUDS.items():
            with self.subTest(run=run):
                antialiasing, light = ("taa", "on") if run in GOLDEN_RUNS else ("smaa", "off")
                self.assertEqual(self.records[run]["settings"].splitlines(), [
                    "game.steam = high", "game.gardens = off", f"game.gfx_aa = {antialiasing}",
                    f"game.gfx_home_look = {light}", f"game.clouds = {clouds}",
                    "display.mode = windowed", "display.size = 2560x1440", "game.tooltips = off",
                    "game.next_step = off",
                    "display.vsync = off"])

    def test_each_run_traces_live_home_in_motion_at_2560x1440(self):
        for run, entry in self.records.items():
            with self.subTest(run=run):
                options, game = entry["options"], entry["game"]
                self.assertEqual(options[options.index("-S") + 1], "2560x1440")
                self.assertIn("-f", options)
                self.assertNotIn("--reduce-motion", game)
                self.assertEqual(game[-6:-1], ["--home", "--new", "--age-seed", "1", "--home-save"])

    def test_each_run_samples_the_cards_four_columns_twice_a_second(self):
        record = self.directory_of_plain / "record.jsonl.smi"
        sampled = [json.loads(line) for line in record.read_text().splitlines()]
        self.assertEqual(sorted(entry["run"] for entry in sampled), sorted(TIMED_RUNS))
        for entry in sampled:
            arguments = entry["arguments"]
            self.assertIn("--query-gpu=timestamp,clocks.gr,clocks.mem,memory.used", arguments)
            self.assertEqual(arguments[arguments.index("-lms") + 1], "500")

    def assert_no_sampler_left(self, walk, runs):
        started = [int(pid) for pid in (walk.directory / "smi-pids").read_text().split()]
        self.assertEqual(len(started), runs)
        for pid in started:
            with self.subTest(pid=pid), self.assertRaises(ProcessLookupError):
                os.kill(pid, 0)

    @WALKS.walking(FAKE_SMI_STAYS="1")
    def test_the_card_sampler_is_stopped_after_its_run(self, walk):
        self.assert_passes(walk)
        self.assert_no_sampler_left(walk, len(TIMED_RUNS))

    @WALKS.walking(FAKE_SMI_STAYS="1", FAKE_WALKER_FAILS="gpu-low")
    def test_a_failed_walker_ends_the_measurement_and_stops_the_sampler(self, walk):
        self.assert_fails_for(walk, "the walker failed for gpu-low")
        self.assertEqual(list(walk.records), ["gpu-off", "gpu-low"])
        self.assert_no_sampler_left(walk, 2)

    def cost_lines(self, walk, title):
        """The cost lines of one quality, by view."""
        pattern = rf"^home-weather: cost ([a-z0-9-]+), {title}: (.+)$"
        return dict(re.findall(pattern, walk.result.stdout, re.M))

    @WALKS.walking()
    def test_each_view_and_quality_has_one_line_with_its_cost_clocks_and_card_memory(self, walk):
        expected = {
            "Low": "Off 2.00 ms, Low 2.40 ms, cost 0.40 ms, measured; graphics clock MHz lowest/median/highest:"
                   " Off 1305/1305/1305, Low 1305/1305/1305; cost at 2572 MHz 0.20 ms; card memory Off 3000 MiB,"
                   " Low 3100 MiB, difference +100 MiB (whole card, other programs included)",
            "High": "Off 2.00 ms, High 3.10 ms, cost 1.10 ms, measured; graphics clock MHz lowest/median/highest:"
                    " Off 1305/1305/1305, High 1305/1305/1305; cost at 2572 MHz 0.56 ms; card memory Off 3000 MiB,"
                    " High 3200 MiB, difference +200 MiB (whole card, other programs included)",
            "High, golden light": "Off 5.00 ms, High 6.50 ms, cost 1.50 ms, measured, one Off run; graphics clock"
                                  " MHz lowest/median/highest: Off 1305/1305/1305, High 1305/1305/1305; cost at 2572"
                                  " MHz 0.76 ms; card memory Off 3500 MiB, High 3800 MiB, difference +300 MiB (whole"
                                  " card, other programs included)",
        }
        for title, line in expected.items():
            with self.subTest(title=title):
                self.assertEqual(self.cost_lines(walk, title), dict.fromkeys(TIMED_VIEWS, line))

    @WALKS.walking(FAKE_LIGHT="gpu-high-golden:Off,gpu-off:On")
    def test_a_timed_run_that_logs_the_other_golden_light_fails_and_its_cost_is_not_printed(self, walk):
        self.assert_fails_for(walk,
                              "gpu-high-golden: no 'Home golden light: On' line",
                              "gpu-high-golden: a 'Home golden light: Off' line",
                              "gpu-off: no 'Home golden light: Off' line",
                              "gpu-off: a 'Home golden light: On' line")
        for title in ("Low", "High", "High, golden light"):
            self.assertEqual(self.cost_lines(walk, title), {})

    @WALKS.walking(FAKE_NO_ANTIALIASING="1")
    def test_a_golden_run_without_its_antialiasing_lines_fails_the_measurement(self, walk):
        self.assert_fails_for(walk, "gpu-off-golden: no 'City look antialiasing: Taa' line",
                              "gpu-high-golden: no 'City look TAA pass drawn' line")

    @WALKS.walking(FAKE_TAA_ALWAYS="1", FAKE_LIGHT="gpu-high:On")
    def test_a_plain_timed_run_that_drew_the_looks_taa_fails_the_measurement(self, walk):
        self.assert_fails_for(walk, "gpu-high: a 'City look TAA pass drawn' line")

    @WALKS.walking(FAKE_STILL=stills_of(("gpu-off-golden", "far", "unlit")))
    def test_off_that_shows_no_golden_light_fails_the_measurement(self, walk):
        self.assert_fails_for(walk, "gpu-off-golden: far shows no golden light")
        self.assertNotIn("gpu-off-golden: opening shows", walk.result.stderr)
        self.assertEqual(self.cost_lines(walk, "High, golden light"), {})
        self.assertEqual(list(self.cost_lines(walk, "High")), TIMED_VIEWS)

    @WALKS.walking(FAKE_STILL=stills_of(("gpu-high-golden", "low", "unlit")))
    def test_high_that_shows_no_golden_light_fails_the_measurement(self, walk):
        self.assert_fails_for(walk, "gpu-high-golden: low shows no golden light")
        self.assertNotIn("gpu-off-golden:", walk.result.stderr)
        self.assertEqual(self.cost_lines(walk, "High, golden light"), {})

    @WALKS.walking()
    def test_one_camera_passes_with_clouds_and_people_elsewhere_and_across_the_two_lights(self, walk):
        self.assert_passes(walk)
        for run, partner in (("gpu-low", "gpu-off"), ("gpu-high", "gpu-off"), ("gpu-off-again", "gpu-off"),
                             ("gpu-off-golden", "gpu-off"), ("gpu-high-golden", "gpu-off-golden")):
            with self.subTest(run=run):
                self.assertRegex(walk.result.stdout,
                                 rf"{run} against {partner}, city detail shared: opening [0-9.]+, at-222m")

    @WALKS.walking(FAKE_STILL=stills_of(("gpu-low", "far", "shaded")))
    def test_a_broad_shade_over_half_the_city_is_not_another_camera(self, walk):
        self.assert_passes(walk)

    @WALKS.walking(FAKE_STILL=stills_of(("gpu-off", "far", "shaded"), ("gpu-low", "far", "shaded-zoom90")))
    def test_a_shade_both_stills_share_does_not_hide_another_camera(self, walk):
        self.assert_fails_for(walk, "gpu-low: far is not from gpu-off's camera")

    # A lost wheel line (zoom90) or notch (zoom81) in one still of one run: the run, the view, the
    # partner it is told by, and the cost lines that go unprinted.
    LOST_WHEEL = {
        "Low, a line": ("gpu-low", "far", "zoom90", "gpu-off", ["Low"]),
        "High, a notch": ("gpu-high", "at-222m", "zoom81", "gpu-off", ["High"]),
        "Off again, a line": ("gpu-off-again", "opening", "zoom90", "gpu-off", ["Low", "High"]),
        "golden Off, a notch": ("gpu-off-golden", "low", "zoom81", "gpu-off", ["High, golden light"]),
        "golden High, a notch": ("gpu-high-golden", "at-40m", "zoom81", "gpu-off-golden", ["High, golden light"]),
        "High, a blank still": ("gpu-high", "far", "blank", "gpu-off", ["High"]),
    }

    @WALKS.walking_each({name: {"FAKE_STILL": stills_of(case[:3])} for name, case in LOST_WHEEL.items()})
    def test_a_still_from_another_camera_fails_the_measurement_and_its_costs_are_not_printed(self, name, walk):
        run, view, _, partner, unprinted = self.LOST_WHEEL[name]
        self.assert_fails_for(walk, f"{run}: {view} is not from {partner}'s camera")
        for title, _ in COST_TITLES:
            self.assertEqual(self.cost_lines(walk, title) == {}, title in unprinted, title)

    @WALKS.walking(FAKE_STILL=stills_of(("gpu-off", "at-222m", "zoom81")))
    def test_a_lost_notch_in_off_itself_fails_the_runs_compared_with_it(self, walk):
        self.assert_fails_for(walk, *(f"{run}: at-222m is not from gpu-off's camera"
                                      for run in ("gpu-low", "gpu-high", "gpu-off-again", "gpu-off-golden")))
        for title, _ in COST_TITLES:
            self.assertEqual(self.cost_lines(walk, title), {})

    @WALKS.walking(FAKE_STILL=stills_of(*((run, "at-222m", "of-opening") for run in TIMED_RUNS)))
    def test_a_wheel_that_did_nothing_in_every_run_fails_the_measurement(self, walk):
        self.assert_fails_for(walk, "gpu-off: the camera did not move from opening to at-222m",
                              "gpu-off-golden: the camera did not move from opening to at-222m")
        for title, _ in COST_TITLES:
            self.assertEqual(self.cost_lines(walk, title), {})

    @WALKS.walking(FAKE_GPU_HIGH_MS="40.0", FAKE_GPU_LOW_MS="1.0")
    def test_no_cost_is_judged_however_dear_or_cheap(self, walk):
        self.assert_passes(walk)
        self.assertIn("cost 38.00 ms, measured", self.cost_lines(walk, "High")["opening"])
        self.assertIn("cost -1.00 ms, measured", self.cost_lines(walk, "Low")["opening"])
        said = walk.result.stdout + walk.result.stderr
        for word in ("PASS", "FAIL", "HOLD", "budget"):
            self.assertNotIn(word, said)

    @WALKS.walking(FAKE_GPU_OFF_AGAIN_MS="2.2", FAKE_GPU_HIGH_FAR_MS="9.0")
    def test_a_view_is_timed_alone_and_counted_from_the_mean_of_its_two_off_runs(self, walk):
        lines = self.cost_lines(walk, "High")
        self.assertIn("Off 2.10 ms, High 9.00 ms, cost 6.90 ms, measured", lines["far"])
        self.assertIn("Off 2.10 ms, High 3.10 ms, cost 1.00 ms, measured", lines["low"])

    @WALKS.walking(FAKE_GPU_OFF_MS="6.0", FAKE_GPU_OFF_AGAIN_MS="6.0", FAKE_GPU_OFF_MHZ="870",
             FAKE_GPU_OFF_AGAIN_MHZ="870", FAKE_GPU_HIGH_MS="4.0")
    def test_the_same_work_at_two_clocks_is_an_estimate_of_no_cost_at_one_clock(self, walk):
        """6.00 ms at 870 MHz and 4.00 ms at 1305 MHz are the same 5220 kilocycles."""
        self.assert_passes(walk)
        line = self.cost_lines(walk, "High")["opening"]
        self.assertIn("estimate (the graphics clocks lie more than 3% apart: gpu-off 870 MHz,"
                      " gpu-off-again 870 MHz, gpu-high 1305 MHz)", line)
        self.assertIn("cost -2.00 ms", line)
        self.assertIn("cost at 2572 MHz 0.00 ms", line)

    @WALKS.walking(FAKE_GPU_HIGH_MHZ="1331", FAKE_GPU_LOW_AT_40M_MHZ="1357")
    def test_each_view_has_its_own_clock_and_3_percent_is_the_limit(self, walk):
        """1331 MHz is 2 % over Off's 1305, 1357 MHz 4 %, and that only at the 40 m view."""
        self.assert_passes(walk)
        for view, line in self.cost_lines(walk, "High").items():
            self.assertIn(", measured;", line, view)
        low = self.cost_lines(walk, "Low")
        self.assertIn("estimate (the graphics clocks lie more than 3% apart", low.pop("at-40m"))
        for view, line in low.items():
            self.assertIn(", measured;", line, view)

    @WALKS.walking(FAKE_GPU_LOW_MEM_MHZ="810")
    def test_another_memory_clock_step_is_an_estimate(self, walk):
        self.assert_passes(walk)
        self.assertIn("estimate (the memory clock changed its step", self.cost_lines(walk, "Low")["far"])
        self.assertIn(", measured;", self.cost_lines(walk, "High")["far"])

    @WALKS.walking_each({spacing: {"FAKE_GPU_HIGH_SAMPLE_S": spacing} for spacing in ("0", "4")})
    def test_too_few_clock_samples_are_an_estimate_with_no_cost_at_one_clock(self, spacing, walk):
        self.assert_passes(walk)
        line = self.cost_lines(walk, "High")["low"]
        self.assertIn("cost 1.10 ms, estimate (fewer than one clock sample a second in gpu-high)", line)
        self.assertIn("no cost at one clock", line)
        self.assertNotIn("cost at 2572 MHz", line)
        self.assertEqual("card memory not sampled" in line, spacing == "0")

    @WALKS.walking_each({"0.3 apart": {"FAKE_GPU_OFF_AGAIN_MS": "2.3"}, "0.5 apart": {"FAKE_GPU_OFF_AGAIN_MS": "2.5"}})
    def test_two_off_runs_more_than_0_3_ms_apart_make_an_estimate(self, name, walk):
        self.assert_passes(walk)
        for title in ("Low", "High"):
            line = self.cost_lines(walk, title)["opening"]
            self.assertEqual("estimate (the two Off runs are 0.50 ms apart, more than 0.3 ms)" in line,
                             name == "0.5 apart", line)
        self.assertIn(", measured, one Off run;", self.cost_lines(walk, "High, golden light")["opening"])

    @WALKS.walking(FAKE_GAP="gpu-high:at-40m")
    def test_a_view_with_too_few_frames_fails_the_measurement_and_its_cost_is_not_printed(self, walk):
        self.assertNotEqual(walk.result.returncode, 0)
        self.assertRegex(walk.result.stderr, r"gpu-high: at-40m has \d+ frames with a GPU time, fewer than 20")
        self.assertIn("cost of High not printed: gpu-high broken", walk.result.stdout)
        self.assertEqual(self.cost_lines(walk, "High"), {})
        self.assertEqual(list(self.cost_lines(walk, "Low")), TIMED_VIEWS)

    @WALKS.walking(FAKE_NO_TRACE="gpu-off-again")
    def test_a_missing_trace_fails_the_measurement_and_spoils_the_costs_counted_from_it(self, walk):
        self.assertNotEqual(walk.result.returncode, 0)
        self.assertIn("gpu-off-again: the frame trace", walk.result.stderr)
        for title in ("Low", "High"):
            self.assertEqual(self.cost_lines(walk, title), {})
        self.assertEqual(list(self.cost_lines(walk, "High, golden light")), TIMED_VIEWS)

    @WALKS.walking(FAKE_NOTHING_DRAWN="1")
    def test_a_run_that_did_not_draw_the_clouds_spoils_their_costs(self, walk):
        self.assert_fails_for(walk, "gpu-high: expected 1 of quality High", "gpu-low: expected 1 of quality Low")
        for title, _ in COST_TITLES:
            self.assertEqual(self.cost_lines(walk, title), {})


if __name__ == "__main__":
    unittest.main()

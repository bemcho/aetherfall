"""The frame of the speed suite: it refuses without the card to itself and runs what it is asked,
and the playtest leaves every timing to it."""

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest


SPEED = Path(__file__).resolve().parent
FRAME = ("speed.sh", "run_all.sh")
MEASUREMENTS = sorted(path for path in SPEED.glob("*.sh") if path.name not in FRAME)
TOOLS = SPEED.parent
REPO = TOOLS.parent
SCRIPT_PATH = re.compile(r"tools/[\w./-]+\.(?:sh|py)")
TIMING = re.compile(r"gpu_ms|sim_ms|elapsed_s|nvidia-smi|frames\.csv|PWQ_GPU_EXCLUSIVE|PWQ_WALK_SLOTS"
                    r"|--trace-frames")
# The walker's option that records a frame trace, anywhere after the walker or a walk's own play_*.
TRACE_OPTION = re.compile(r"(?:\$walk\b|walk\.sh\b|\bplay_\w+).*[\s(]-f(?=[\s)]|$)")
HELPER = re.compile(r"\b[\w-]+\.py\b")
# Walks that read the frame trace for what the game did, not for what it cost.
TRACE_READERS = {
    "walk_firefight.sh",       # the ticks of the frames and what was seen at them
    "walk_home_skeleton.sh",   # the trace switch writes a file
    "walk_vigil.sh",           # keeps the trace with the evidence
}


ALONE = {"PWQ_GPU_TARGET": "90", "PWQ_GPU_EXCLUSIVE": "1"}


def environment(folder, claim):
    env = {name: value for name, value in os.environ.items() if not name.startswith("PWQ_")}
    env.update(PWQ_TREE=str(folder), PWQ_OUT=str(folder))
    return env | claim


def run(script, *names, folder, claim):
    return subprocess.run(["bash", script, *names], env=environment(folder, claim), cwd=folder,
                          capture_output=True, text=True, timeout=30)


def commands_of(script):
    """A script's lines without its comments, each command whole on one line."""
    return [line for line in script.read_text().replace("\\\n", " ").splitlines()
            if not line.lstrip().startswith("#")]


def timing_terms(script):
    """What a script's commands say about timing, the removal of an old trace aside."""
    return {term for command in commands_of(script) if not command.lstrip().startswith("rm ")
            for term in TIMING.findall(command)}


def records_a_trace(script):
    return any(TRACE_OPTION.search(command) for command in commands_of(script))


def verify_commands():
    return json.loads((REPO / "pwq.json").read_text())["phases"]["verify"]["run"]


def verify_scripts():
    """The scripts that the verify phase names, and the Python helpers in tools/ that these name."""
    named = {name for command in verify_commands() for name in SCRIPT_PATH.findall(command)}
    helpers = {f"tools/{helper}" for name in named if name.endswith(".sh")
               for command in commands_of(REPO / name) for helper in HELPER.findall(command)}
    return sorted(named | {helper for helper in helpers if (REPO / helper).is_file()})


class PlaytestTimesNothing(unittest.TestCase):
    def test_no_script_of_the_verify_phase_times_or_watches_the_card(self):
        self.assertTrue(verify_scripts())
        for name in verify_scripts():
            script = Path(name).name
            allowed = {"frames.csv"} if script in TRACE_READERS else set()
            with self.subTest(name):
                self.assertEqual(timing_terms(REPO / name) - allowed, set())

    def test_no_command_of_the_verify_phase_reads_a_time(self):
        for number, command in enumerate(verify_commands()):
            with self.subTest(number):
                self.assertEqual(set(TIMING.findall(command)) - {"frames.csv"}, set())

    def test_only_the_named_walks_record_a_trace(self):
        recording = {Path(name).name for name in verify_scripts() if records_a_trace(REPO / name)}
        self.assertEqual(recording, TRACE_READERS)

    def test_a_trace_is_found_however_the_walk_asks_for_it(self):
        for asked in ("\"$walk\" -t tag -f -r 'Game ready'", "\"$walk\" -r \"$ready\" -i 'sleep:2 shot:a' -f",
                      "walk.sh -t tag \\\n    -f \\\n    -- --home", 'play_visit "${!run}" -f'):
            with self.subTest(asked), tempfile.TemporaryDirectory() as folder:
                script = Path(folder, "walk.sh")
                script.write_text(asked + "\n")
                self.assertTrue(records_a_trace(script))

    def test_every_exception_is_still_needed(self):
        for script in TRACE_READERS:
            with self.subTest(script):
                self.assertIn("frames.csv", timing_terms(TOOLS / script),
                              "reads no trace any more: take it out of TRACE_READERS")


class SpeedPhase(unittest.TestCase):
    def setUp(self):
        self.phases = json.loads((REPO / "pwq.json").read_text())["phases"]

    def test_only_the_speed_phase_runs_the_suite(self):
        starters = [name for name, phase in self.phases.items()
                    if any("tools/speed/run_all.sh" in command for command in phase["run"])]
        self.assertEqual(starters, ["speed"])
        self.assertNotIn("speed", [phase.get("needs") for phase in self.phases.values()])

    def test_its_command_claims_the_card_and_passes_the_names_on(self):
        [command] = self.phases["speed"]["run"]
        with tempfile.TemporaryDirectory() as tree:
            suite = Path(tree) / "tools" / "speed"
            suite.mkdir(parents=True)
            shutil.copy(SPEED / "speed.sh", suite)
            shutil.copy(SPEED / "run_all.sh", suite)
            for name in ("steam", "taa", "look"):
                (suite / f"{name}.sh").write_text("exit 0\n")
            result = subprocess.run(["sh", "-c", command, "pwq", "steam", "taa"], cwd=tree,
                                    env=environment(Path(tree), {}), capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("done: steam taa\n", result.stdout)


class SpeedSuite(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        for name in FRAME:
            shutil.copy(SPEED / name, self.folder)
        self.ran = self.folder / "ran.txt"

    def measurement(self, name, code=0):
        (self.folder / f"{name}.sh").write_text(f"echo {name} >> '{self.ran}'\nexit {code}\n")

    def suite(self, *names, claim=ALONE):
        return run(self.folder / "run_all.sh", *names, folder=self.folder, claim=claim)

    def names_run(self):
        return self.ran.read_text().split() if self.ran.exists() else []

    def test_runs_every_measurement_in_the_folder(self):
        self.measurement("steam")
        self.measurement("clouds")
        result = self.suite()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.names_run(), ["clouds", "steam"])

    def test_runs_only_the_named_measurements(self):
        self.measurement("steam")
        self.measurement("clouds")
        self.assertEqual(self.suite("steam").returncode, 0)
        self.assertEqual(self.names_run(), ["steam"])

    def test_refuses_an_unknown_name_before_it_runs_any(self):
        self.measurement("steam")
        result = self.suite("steam", "stem")
        self.assertEqual(result.returncode, 1)
        self.assertIn("no measurement named stem", result.stderr)
        self.assertEqual(self.names_run(), [])

    def test_a_failure_stops_no_other_and_fails_the_suite(self):
        self.measurement("clouds", code=1)
        self.measurement("steam")
        result = self.suite()
        self.assertEqual(result.returncode, 1)
        self.assertIn("failed: clouds", result.stderr)
        self.assertEqual(self.names_run(), ["clouds", "steam"])

    def test_an_empty_folder_is_no_success(self):
        self.assertEqual(self.suite().returncode, 1)

    def test_refuses_without_the_card_to_itself(self):
        self.measurement("steam")
        for missing in ALONE:
            with self.subTest(missing=missing):
                claim = {name: value for name, value in ALONE.items() if name != missing}
                result = self.suite(claim=claim)
                self.assertEqual(result.returncode, 1)
                self.assertIn("needs the graphics card to itself", result.stderr)
                self.assertEqual(self.names_run(), [])

    def test_every_measurement_refuses_on_its_own_too(self):
        for script in MEASUREMENTS:
            with self.subTest(script.name):
                result = run(script, folder=self.folder, claim={})
                self.assertEqual(result.returncode, 1)
                self.assertIn("needs the graphics card to itself", result.stderr)

    def test_the_card_log_ends_with_its_run(self):
        fake = self.folder / "bin"
        fake.mkdir()
        (fake / "nvidia-smi").write_text("#!/bin/sh\necho sample\nexec sleep 30\n")
        (fake / "nvidia-smi").chmod(0o755)
        script = self.folder / "card.sh"
        script.write_text(
            f"set -eu\n. '{self.folder}/speed.sh'\nPATH='{fake}':$PATH\n"
            "speed_record_card card.csv\npid=$speed_card_log\n"
            "until [ -s card.csv ]; do sleep 0.05; done\n"
            "speed_stop_card_log\nspeed_stop_card_log\n! kill -0 $pid 2>/dev/null\n")
        result = run(script, folder=self.folder, claim=ALONE)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.folder / "card.csv").read_text(), "sample\n")


if __name__ == "__main__":
    unittest.main()

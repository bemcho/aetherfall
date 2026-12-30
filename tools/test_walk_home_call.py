"""Run walk_home_call.sh with a fake walker and a stand-in af-headless. No test starts the game."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
# Writes the planned log and a save where the game would, and keeps the steps it was given.
WALKER = r"""#!/usr/bin/env python3
import json, os, sys
from pathlib import Path

args = sys.argv[1:]
options = dict(zip(args[::2], args[1::2]))
out = Path(options["-c"]) / f"target/playtest/walk-{options['-t']}"
out.mkdir(parents=True, exist_ok=True)
(out / "steps.txt").write_text(options["-i"])
Path(args[args.index("--home-save") + 1]).write_text("a save")
lines = json.loads(os.environ["PLAN"])[options["-t"]]
(out / "game.log").write_text("".join(f"INFO aetherfall: {line}\n" for line in lines))
"""


class WalkStandIn:
    """A scratch checkout in which a walk script runs with no game."""

    def __init__(self, script):
        self.script = TOOLS / script
        self.scratch = tempfile.TemporaryDirectory()
        root = Path(self.scratch.name).resolve()
        self.tree, self.factory = root / "checkout", root / "factory"
        self.tree.mkdir()
        self.write_program(self.factory / "integrations/roadside/walk/walk.sh", WALKER)

    def close(self):
        self.scratch.cleanup()

    def write(self, path, text):
        file = self.tree / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
        return file

    def write_program(self, path, text):
        self.write(path, text).chmod(0o755)

    def run(self, lines_by_tag):
        env = dict(os.environ, PWQ_TREE=str(self.tree), DF_FACTORY=str(self.factory),
                   PLAN=json.dumps(lines_by_tag))
        return subprocess.run(["bash", self.script], env=env, capture_output=True, text=True, timeout=60)

    def steps(self, tag):
        return (self.tree / f"target/playtest/walk-{tag}/steps.txt").read_text()


SAVE = "target/playtest/walk-home-call/home-call.ron"
TRIAL_ASKS = 'Home 960: PromptOpened(Trial { discovery: "PLA-2c" })'
TRIAL_ANSWERED = 'Home 961: TrialChosen { discovery: "PLA-2c", manner: Closed, by_default: false }'
CALL_OPENS = "Home 3360: PromptOpened(Call)"
FIXTURE_RUN = (
    "Home 3600: WeighingRecorded { result: Weighed }",
    "Home 3600: DayBegan { day: 16 }",
    "home-run: weighing recorded at tick 3600: Weighed",
    "home-run: stopped at tick 3601, day 16",
)


def month_to_the_gate(tree):
    """What the game logs from day 1 to the gate, in order."""
    return [
        "Home ready",
        TRIAL_ASKS,
        TRIAL_ANSWERED,
        "Home 2340: PromptOpened(Tender)",
        "Home 2341: TenderFiled { faction: Tidewardens, area: Planet, by_keepers: false }",
        "Home 2400: TenderFiled { faction: Ironcrown, area: People, by_keepers: false }",
        "Home 3360: Called",
        CALL_OPENS,
        "Home 3540: Dusk",
        "Home 3600 hash 0123456789abcdef",
        f"Home 3600: saved {tree / SAVE} hash 0123456789abcdef",
        "Home 3600: PromptOpened(AwaitResult)",
    ]


class CallWalk(unittest.TestCase):
    def setUp(self):
        self.stand_in = WalkStandIn("walk_home_call.sh")
        self.addCleanup(self.stand_in.close)
        self.lines = month_to_the_gate(self.stand_in.tree)
        self.stand_in.write("crates/af_home/tests/fixtures/tender_each_area_planet.log", "a log")
        printed = "".join(f"printf '%s\\n' '{line}'\n" for line in FIXTURE_RUN)
        self.stand_in.write_program("target/playtest/af-headless", f"#!/bin/sh\n{printed}")

    def run_with(self, lines):
        return self.stand_in.run({"home-call": lines})

    def assert_refused(self, done):
        """The walk itself found the fault, not a broken stand-in."""
        self.assertEqual(done.returncode, 1)
        self.assertIn("home-call: ", done.stderr)

    def test_the_month_with_its_trial_answered_passes(self):
        done = self.run_with(self.lines)
        self.assertEqual(done.returncode, 0, done.stderr)

    def test_the_trial_is_answered_before_the_proof_and_the_clock_started_again(self):
        self.run_with(self.lines)
        steps = self.stand_in.steps("home-call")
        wanted = ["PromptOpened", "key:Right", "key:Return", "TrialChosen", "key:equal", "ProjectDone"]
        places = []
        for word in wanted:
            places.append(steps.index(word, places[-1] if places else 0))
        self.assertEqual(places, sorted(places))

    def test_a_lost_trial_answer_or_call_fails(self):
        for line in (TRIAL_ASKS, TRIAL_ANSWERED, CALL_OPENS):
            with self.subTest(line):
                done = self.run_with([kept for kept in self.lines if kept != line])
                self.assert_refused(done)

    def test_a_trial_closed_by_default_or_asked_twice_fails(self):
        by_default = TRIAL_ANSWERED.replace("by_default: false", "by_default: true")
        defaulted = [by_default if line == TRIAL_ANSWERED else line for line in self.lines]
        for lines in (defaulted, [*self.lines, TRIAL_ASKS]):
            self.assert_refused(self.run_with(lines))


if __name__ == "__main__":
    unittest.main()

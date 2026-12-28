#!/usr/bin/env python3
"""Offline Shell Close contract tests with a fixture walker and writable TMPDIR."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest


SCRIPT = Path(__file__).with_name("walk_shell_close.sh").resolve()
SCENARIO = Path("data/scenarios/shell_close.ron")
ARTIFACTS = ("game.log", "frames.csv", "close.log", "close.hashes")
CHECKPOINTS = (
    "start", "hand", "minimum", "turned", "free", "outer-selected", "refollowed",
    "stopped", "panned", "medium", "wide",
)

FIXTURE_WALKER = r"""
    import json
    import os
    from pathlib import Path
    import re
    import sys

    args = sys.argv[1:]
    out = Path(os.environ["ROADSIDE_WALK_OUT"])
    out.mkdir()
    (out / "data").mkdir()
    Path(os.environ["FIXTURE_CALL"]).write_text(json.dumps({
        "args": args, "out": str(out), "cwd": str(Path.cwd()),
        "scale": os.environ["WINIT_X11_SCALE_FACTOR"],
    }))

    log = [
        "Game ready", "Agent playtest quit shortcut: F12",
        "Selected 1 squads", "Following squad 1 at 8.0 m",
        "Box selected 0 squads", "Selected 1 squads",
        "Ordered 1 squads to Stillhold 65,64", "Following squad 1 at 8.0 m",
        "Stopped 1 squads",
    ]
    if skip_line := os.environ.get("FIXTURE_SKIP_LOG"):
        del log[int(skip_line)]
    if extra_log := os.environ.get("FIXTURE_EXTRA_LOG"):
        log.append(extra_log)
    (out / "game.log").write_text("\n".join(log) + "\n")
    if status := os.environ.get("FIXTURE_STATUS"):
        sys.exit(int(status))

    tag = args[args.index("-t") + 1]
    remaining = iter(log)
    for step in args[args.index("-i") + 1].split():
        if step.startswith("waitlog:"):
            pattern, _ = step[len("waitlog:"):].rsplit(":", 1)
            if not any(re.search(pattern, line) for line in remaining):
                sys.exit(f"fixture waitlog missed {pattern}")
        elif step.startswith("shot:"):
            (out / f"{tag}-{step[5:]}.png").write_text("offline screenshot fixture\n")

    record = Path(args[args.index("--record") + 1])
    commands = os.environ.get("FIXTURE_COMMANDS", "\n".join([
        "(tick:140,seat:West,action:Move(squads:[1],to:(island:0,layer:Deck,cell:(col:65,row:64)),attack:false))",
        "(tick:163,seat:West,action:Stop(squads:[1]))",
    ]))
    record.write_text(
        "aetherfall-log 1 data=deadbeefdeadbeef\n"
        '(seed:1,scenario:(start_tick:0,aether:None,squads:[(seat:West,unit:"Bulwark Squad",'
        "at:(island:0,layer:Deck,cell:(col:64,row:64)))]))\n"
        + commands + "\n"
    )
    record.with_suffix(".hashes").write_text("layout 3\n40 0000000000000001\n")
    (out / "frames.csv").write_text("frame_index,elapsed_s,tick\n1,0.05,1\n200,10.00,200\n")
    if missing := os.environ.get("FIXTURE_MISSING"):
        (out / missing).unlink()
    if empty := os.environ.get("FIXTURE_EMPTY"):
        (out / empty).write_text("")
"""


class ShellCloseWalkTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        self.tree = root / "queue snapshot"
        self.out = self.tree / "target/playtest/walk-shell-close"
        self.out.parent.mkdir(parents=True)
        scenario = self.tree / SCENARIO
        scenario.parent.mkdir(parents=True)
        shutil.copyfile(SCRIPT.parent.parent / SCENARIO, scenario)
        factory = root / "fixture factory"
        walker = factory / "integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(f"#!{sys.executable}\n" + textwrap.dedent(FIXTURE_WALKER))
        walker.chmod(0o755)
        self.call = root / "call.json"
        self.other_walk = self.out.with_name("walk-shell-fight")
        self.other_walk.mkdir()
        self.other_evidence = self.other_walk / "game.log"
        self.other_evidence.write_text("prior evidence\n")
        self.env = {
            **os.environ,
            "DF_FACTORY": str(factory),
            "PWQ_TREE": str(self.tree),
            "FIXTURE_CALL": str(self.call),
            "ROADSIDE_WALK_OUT": str(self.other_walk),
            "WINIT_X11_SCALE_FACTOR": "2",
        }

    def run_walk(self, **fixture_controls):
        return subprocess.run(
            [str(SCRIPT), "shots"], env={**self.env, **fixture_controls},
            capture_output=True, text=True, timeout=10,
        )

    def assert_rejected(self, diagnostic, archive, **fixture_controls):
        result = self.run_walk(**fixture_controls)
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn(diagnostic, result.stderr)
        self.assertTrue(self.out.is_dir())
        self.out.rename(self.out.with_name(archive))

    def test_isolated_walk_with_real_input_steps_and_retained_artifacts(self):
        result = self.run_walk()
        self.assertEqual(0, result.returncode, result.stderr)
        call = json.loads(self.call.read_text())
        self.assertEqual(str(self.out), call["out"])
        self.assertEqual(str(self.tree), call["cwd"])
        self.assertEqual("1", call["scale"])
        args = call["args"]
        steps = args[args.index("-i") + 1]
        self.assertEqual([
            "-t", "shell-close", "-c", str(self.tree), "-b", "target/playtest/aetherfall",
            "-S", "1280x720", "-r", "Game ready", "-f", "-i", steps, "--",
            "--no-frame-rate", "--reduce-motion", "--no-edge-pan",
            "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people",
            "--skip-menu", "--seat", "west", "--seed", "1", "--speed", "1",
            "--scenario", str(SCENARIO), "--soldiers", "full", "--record", str(self.out / "close.log"),
        ], args)
        self.assertEqual([
            "resize:roadside:1280:720", "shot:start", "at:640:360", "drag:1:0:0:0.2",
            r"waitlog:Selected\s1\ssquads:15", "key:f:0.1",
            r"waitlog:Following\ssquad\s1\sat\s8\.0\sm:15", "shot:hand",
            "scroll:8", "shot:minimum", "at:640:360", "down:Shift_L", "drag:3:120:0:0.8",
            "up:Shift_L", "shot:turned", "at:1000:500", "drag:1:80:50:0.4",
            r"waitlog:Box\sselected\s0\ssquads:15", "shot:free",
            "at:740:398", "drag:1:0:0:0.2", r"waitlog:Selected\s1\ssquads:15", "shot:outer-selected",
            "at:920:550", "drag:3:0:0:0.2", r"waitlog:Ordered\s1\ssquads\sto\sStillhold\s[0-9]+,[0-9]+:15",
            "key:f:0.1", r"waitlog:Following\ssquad\s1\sat\s8\.0\sm:15", "shot:refollowed",
            "key:s:0.2", r"waitlog:Stopped\s1\ssquads:15", "shot:stopped",
            "key:Right:0.2", "shot:panned", "scroll:-15", "shot:medium", "scroll:-15", "shot:wide",
        ], [step for step in steps.split() if not step.startswith("sleep:")])
        expected = {*ARTIFACTS, "data", *(f"shell-close-{name}.png" for name in CHECKPOINTS)}
        self.assertEqual(expected, {path.name for path in self.out.iterdir()})
        self.assertEqual("prior evidence\n", self.other_evidence.read_text())
        self.assertEqual([self.other_evidence], list(self.other_walk.iterdir()))

    def test_walker_failure_propagates_and_keeps_partial_log(self):
        result = self.run_walk(FIXTURE_STATUS="37")
        self.assertEqual(37, result.returncode, result.stderr)
        self.assertTrue((self.out / "game.log").is_file())

    def test_existing_output_is_retained_and_walker_is_not_called(self):
        self.out.mkdir()
        evidence = self.out / "close.log"
        evidence.write_text("prior close log\n")
        result = self.run_walk()
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("output already exists", result.stderr)
        self.assertEqual("prior close log\n", evidence.read_text())
        self.assertFalse(self.call.exists())

    def test_missing_scenario_is_rejected_before_invoking_walker(self):
        (self.tree / SCENARIO).unlink()
        result = self.run_walk()
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn(str(SCENARIO), result.stderr)
        self.assertFalse(self.call.exists())

    def test_rejects_missing_and_empty_artifacts(self):
        for file in (*ARTIFACTS, "shell-close-free.png", "shell-close-wide.png"):
            for mode in ("MISSING", "EMPTY"):
                with self.subTest(file=file, mode=mode):
                    self.assert_rejected(
                        f"missing or empty {self.out / file}", f"{mode}-{file}",
                        **{f"FIXTURE_{mode}": file},
                    )

    def test_requires_fresh_log_lines_for_selection_and_follow(self):
        for line in (3, 4, 5, 6, 7, 8):
            with self.subTest(line=line):
                self.assert_rejected("fixture waitlog missed", f"log-{line}", FIXTURE_SKIP_LOG=str(line))

    def test_rejects_a_refused_order_or_missing_quit_marker(self):
        self.assert_rejected("refused order", "refused", FIXTURE_EXTRA_LOG="Sim 141: Refused { seat: West }")
        self.assert_rejected("missing F12 quit marker", "quit-marker", FIXTURE_SKIP_LOG="1")

    def test_rejects_extra_missing_or_wrong_recorded_orders(self):
        move = "(tick:140,seat:West,action:Move(squads:[1],to:(island:0,layer:Deck,cell:(col:65,row:64)),attack:false))"
        stop = "(tick:163,seat:West,action:Stop(squads:[1]))"
        for case, orders in {
            "order-during-turn": [move.replace("tick:140", "tick:100"), move, stop],
            "missing-move": [stop],
            "missing-stop": [move],
            "wrong-seat": [move.replace("West", "East"), stop],
            "wrong-hand": [move, stop.replace("[1]", "[2]")],
            "wrong-deck": [move.replace("island:0", "island:1"), stop],
            "spawn-cell": [move.replace("col:65", "col:64"), stop],
            "attack-move": [move.replace("attack:false", "attack:true"), stop],
            "same-tick": [move, stop.replace("tick:163", "tick:140")],
        }.items():
            with self.subTest(case=case):
                self.assert_rejected("expected only West Hand 1 Move", case, FIXTURE_COMMANDS="\n".join(orders))


class ShellCloseUsageTests(unittest.TestCase):
    def test_help_requires_explicit_activation(self):
        for args, status, message in (
            (["--help"], 0, "after the soldier modes land"),
            ([], 2, "Usage:"),
            (["motion"], 2, "Usage:"),
            (["shots", "-t", "other"], 2, "Usage:"),
        ):
            with self.subTest(args=args):
                result = subprocess.run(
                    [str(SCRIPT), *args], env={"PATH": os.defpath},
                    capture_output=True, text=True, timeout=10,
                )
                self.assertEqual(status, result.returncode, result.stderr)
                self.assertIn(message, result.stdout if status == 0 else result.stderr)


if __name__ == "__main__":
    unittest.main()

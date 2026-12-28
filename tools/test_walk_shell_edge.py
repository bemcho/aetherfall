#!/usr/bin/env python3
"""Offline contract tests using a fixture walker. Requires writable TMPDIR."""

import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import textwrap
import unittest


SCRIPT = Path(__file__).with_name("walk_shell_edge.sh").resolve()
CHECKPOINTS = (
    "start", "selected", "approach", "side-on", "rim-volley", "rim-followup",
    "section-view", "lean", "detached", "fall-loss", "descent", "late-descent", "gap",
)
MOVE = (
    "(tick:35,seat:West,action:Move(squads:[1],"
    "to:(island:6,layer:Deck,cell:(col:8,row:35)),attack:false))"
)
ATTACK = "(tick:290,seat:West,action:Attack(squads:[1],target:Squad(3)))"
SETUP = "(seed:1,scenario:(start_tick:0,aether:None,squads:[]))"
COMMANDS = f"aetherfall-log 1 data=deadbeefdeadbeef\n{SETUP}\n{MOVE}\n{ATTACK}\n"
LOG_LINES = (
    "INFO aetherfall: Selected 1 squads",
    "INFO aetherfall: Following squad 1 at 175.0 m",
    "INFO aetherfall: Sim 300: VolleyFired { squad: SquadId(1), target: Squad(SquadId(3)) }",
    "INFO aetherfall: Sim 900: CountdownStarted { section: SectionId(13), by: Some(West) }",
    "INFO aetherfall: Sim 1199: SectionDetached { section: SectionId(13) }",
    "INFO aetherfall: Sim 1200: SquadLost { squad: SquadId(2), seat: West, cause: Fall }",
    "INFO aetherfall: Sim 1377: SectionGone { section: SectionId(13) }",
)
GAME_LOG = "\n".join(LOG_LINES) + "\n"
FRAMES = "frame_index,elapsed_s,tick\n1,0.0500,1\n5030,69.1000,1380\n"
FIXTURE = r"""
    #!/usr/bin/env python3
    import json
    import os
    from pathlib import Path
    import sys

    args = sys.argv[1:]
    tag = args[args.index("-t") + 1]
    walk_out = os.environ["ROADSIDE_WALK_OUT"]
    if os.environ["PWQ_GPU_TARGET"] == "90":
        assert not walk_out, "parallel output override prevents command-walk recording"
        assert Path(os.environ["PWQ_OUT"]).is_dir()
        out = Path(os.environ["PWQ_TREE"]) / "target/playtest" / f"walk-{tag}"
    else:
        out = Path(walk_out)
    out.mkdir()
    (out / "data").mkdir()
    (out / "config").mkdir()
    with Path(os.environ["EDGE_CALLS"]).open("a") as calls:
        calls.write(json.dumps([args, str(out), os.environ["WINIT_X11_SCALE_FACTOR"]]) + "\n")
    files = json.loads(os.environ["EDGE_FIXTURE"])
    (out / "game.log").write_text(files["game.log"] or "")
    if status := os.environ.get("EDGE_STATUS"):
        sys.exit(int(status))

    steps = args[args.index("-i") + 1].split()
    game = args[args.index("--") + 1:]
    record = Path(game[game.index("--record") + 1])
    assert record.parent == out
    for step in steps:
        if step.startswith("shot:"):
            (out / f"{tag}-{step[5:]}.png").write_text("fixture shot\n")
    if "-V" in args:
        (out / f"{tag}.mp4").write_text("fixture video\n")
    for name, content in files.items():
        path = out / name
        if content is None:
            path.unlink(missing_ok=True)
        else:
            path.write_text(content)
"""


class ShellEdgeUsageTests(unittest.TestCase):
    def test_usage_without_snapshot(self):
        for args, status, message in (
            (["--help"], 0, "after the soldier modes land"),
            ([], 2, "Usage:"),
            (["unknown"], 2, "Usage:"),
            (["shots", "extra"], 2, "Usage:"),
            (["motion", "-d"], 2, "Usage:"),
        ):
            with self.subTest(args=args):
                result = subprocess.run(
                    [str(SCRIPT), *args], env={"PATH": os.defpath},
                    text=True, capture_output=True, timeout=10,
                )
                self.assertEqual(status, result.returncode, result.stderr)
                self.assertIn(message, result.stderr if status else result.stdout)


class ShellEdgeWalkTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.tree = self.root / "queue snapshot"
        self.playtest = self.tree / "target/playtest"
        self.playtest.mkdir(parents=True)
        self.scenario = self.tree / "data/scenarios/shell_edge.ron"
        self.scenario.parent.mkdir(parents=True)
        self.scenario.write_text("()\n")
        factory = self.root / "fixture factory"
        walker = factory / "integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(textwrap.dedent(FIXTURE).lstrip())
        walker.chmod(0o755)
        self.calls_path = self.root / "calls.jsonl"
        self.other_take = self.playtest / "walk-tide-fall"
        self.other_take.mkdir()
        (self.other_take / "game.log").write_text("prior evidence\n")
        self.env = {
            **os.environ,
            "PWQ_TREE": str(self.tree),
            "PWQ_GPU_TARGET": "",
            "PWQ_OUT": "",
            "DF_FACTORY": str(factory),
            "EDGE_CALLS": str(self.calls_path),
            "ROADSIDE_WALK_OUT": str(self.other_take),
            "WINIT_X11_SCALE_FACTOR": "2",
        }

    def run_take(self, take, overrides=None, status="", parallel=False):
        files = {
            "edge.log": COMMANDS,
            "edge.hashes": "layout 1\n40 0000000000000028\n",
            "game.log": GAME_LOG,
            "frames.csv": FRAMES,
            **(overrides or {}),
        }
        env = {**self.env, "EDGE_FIXTURE": json.dumps(files), "EDGE_STATUS": status}
        if parallel:
            env.update(PWQ_GPU_TARGET="90", PWQ_OUT=str(self.root))
        return subprocess.run(
            [str(SCRIPT), take],
            env=env,
            text=True, capture_output=True, timeout=10,
        )

    def assert_take(self, call, tag, motion):
        args, out, scale = call
        out = Path(out)
        self.assertEqual(out, self.playtest / f"walk-{tag}")
        self.assertEqual(scale, "1")
        boundary = args.index("--")
        walker, game = args[:boundary], args[boundary + 1:]
        self.assertEqual(
            walker[:11],
            ["-t", tag, "-c", str(self.tree), "-b", "target/playtest/aetherfall",
             "-S", "1280x720", "-r", "Game ready", "-f"],
        )
        self.assertEqual(walker[11], "-i")
        self.assertEqual(walker[13:], ["-V"] if motion else [])
        self.assertEqual(
            game,
            ["--no-frame-rate", *([] if motion else ["--reduce-motion"]), "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people",
             "--skip-menu", "--seat", "west", "--seed", "1", "--speed", "1",
             "--scenario", "data/scenarios/shell_edge.ron", "--soldiers", "full",
             "--record", str(out / "edge.log"), "--script", "0 look -28 201 175"],
        )

        steps = walker[12].split()
        self.assertEqual(steps[0], "resize:roadside:1280:720")
        self.assertEqual(tuple(s[5:] for s in steps if s.startswith("shot:")), CHECKPOINTS)
        inputs = [s for s in steps if s.split(":")[0] in {"at", "drag", "down", "key", "scroll", "up"}]
        self.assertEqual(inputs, [
            "at:640:360", "drag:1:0:0:0.2",
            "at:491:360", "drag:3:0:0:0.2", "key:f:0.2", "scroll:12",
            "at:640:360", "down:Shift_L", "drag:3:390:-120:0.8", "up:Shift_L",
            "at:890:506", "drag:3:0:0:0.2", "scroll:-15",
            "at:640:360", "down:Shift_L", "drag:3:0:-120:0.8", "up:Shift_L",
        ])
        self.assertLess(steps.index("shot:selected"), steps.index("at:491:360"))
        self.assertLess(steps.index("shot:side-on"), steps.index("at:890:506"))
        waits = [(steps[i + 1], step) for i, step in enumerate(steps) if step.startswith("waitlog:")]
        self.assertEqual([shot for shot, _ in waits],
                         ["shot:selected", "sleep:0.5", "shot:rim-volley", "shot:lean",
                          "shot:detached", "shot:fall-loss", "sleep:0.5"])
        for (_, step), target in zip(waits, LOG_LINES, strict=True):
            pattern, timeout = step.removeprefix("waitlog:").rsplit(":", 1)
            self.assertGreater(float(timeout), 0)
            self.assertEqual([line for line in LOG_LINES if re.search(pattern, line)], [target])

        names = {"data", "config", "game.log", "frames.csv", "edge.log", "edge.hashes"}
        names.update(f"{tag}-{checkpoint}.png" for checkpoint in CHECKPOINTS)
        if motion:
            names.add(f"{tag}.mp4")
        self.assertEqual({entry.name for entry in out.iterdir()}, names)
        self.assertEqual((out / "edge.log").read_text(), COMMANDS)

    def assert_rejected(self, label, file, content, diagnostic):
        result = self.run_take("motion", {file: content})
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn(diagnostic, result.stderr)
        out = self.playtest / "walk-shell-edge-motion"
        self.assertTrue((out / "shell-edge-motion-start.png").is_file())
        out.rename(self.root / label)

    def test_isolated_shots_and_motion_take(self):
        for take in ("shots", "motion"):
            result = self.run_take(take)
            self.assertEqual(0, result.returncode, result.stderr)
        calls = [json.loads(line) for line in self.calls_path.read_text().splitlines()]
        self.assertEqual(2, len(calls))
        self.assert_take(calls[0], "shell-edge", motion=False)
        self.assert_take(calls[1], "shell-edge-motion", motion=True)
        self.assertEqual((self.other_take / "game.log").read_text(), "prior evidence\n")

    def test_parallel_queue_uses_command_walk_for_recording(self):
        result = self.run_take("motion", parallel=True)
        self.assertEqual(0, result.returncode, result.stderr)
        self.assert_take(json.loads(self.calls_path.read_text()), "shell-edge-motion", motion=True)
        self.assertEqual((self.other_take / "game.log").read_text(), "prior evidence\n")

    def test_existing_take_is_preserved(self):
        out = self.playtest / "walk-shell-edge"
        out.mkdir()
        evidence = out / "game.log"
        evidence.write_text("old evidence\n")
        result = self.run_take("shots")
        self.assertEqual(1, result.returncode)
        self.assertIn("output already exists", result.stderr)
        self.assertEqual(evidence.read_text(), "old evidence\n")
        self.assertFalse(self.calls_path.exists())

    def test_missing_scenario_stops_before_walker(self):
        self.scenario.unlink()
        result = self.run_take("shots")
        self.assertEqual(1, result.returncode)
        self.assertIn("missing or empty data/scenarios/shell_edge.ron", result.stderr)
        self.assertFalse(self.calls_path.exists())

    def test_walker_failure_retains_partial_evidence_and_exit_status(self):
        result = self.run_take("motion", status="37")
        self.assertEqual(37, result.returncode, result.stderr)
        self.assertEqual((self.playtest / "walk-shell-edge-motion/game.log").read_text(), GAME_LOG)
        self.assertFalse((self.playtest / "walk-shell-edge").exists())

    def test_required_artifacts_must_be_nonempty(self):
        for name in (
            "game.log", "edge.log", "edge.hashes", "frames.csv",
            "shell-edge-motion-detached.png", "shell-edge-motion.mp4",
        ):
            for content in (None, ""):
                with self.subTest(name=name, content=content):
                    self.assert_rejected(f"{name}-{content}", name, content, "missing or empty")

    def test_recorded_orders_must_match_only_the_expected_move_and_attack(self):
        cases = {
            "wrong-cell": COMMANDS.replace("col:8", "col:4"),
            "attack-move": COMMANDS.replace("attack:false", "attack:true"),
            "wrong-squad": COMMANDS.replace("squads:[1]", "squads:[2]"),
            "wrong-target": COMMANDS.replace("Squad(3)", "Squad(2)"),
            "ground-click": COMMANDS.replace(ATTACK, MOVE.replace("tick:35", "tick:290")),
            "same-tick": COMMANDS.replace("tick:290", "tick:35"),
            "missing-attack": COMMANDS.replace(ATTACK + "\n", ""),
            "missing-setup": COMMANDS.replace(SETUP + "\n", ""),
            "unrecognized-order": COMMANDS + "invalid command\n",
            "extra-order": COMMANDS + "(tick:310,seat:West,action:Hold(squads:[1]))\n",
            "scripted-opponent": COMMANDS + "(tick:310,seat:East,action:Hold(squads:[3]))\n",
        }
        for label, commands in cases.items():
            with self.subTest(label=label):
                self.assert_rejected(label, "edge.log", commands, "expected only West Move")

    def test_log_requires_combat_and_distinct_collapse_ticks(self):
        cases = {
            "no-selection": GAME_LOG.replace(LOG_LINES[0], ""),
            "wrong-follow": GAME_LOG.replace("Following squad 1", "Following squad 2"),
            "early-volley": GAME_LOG.replace("Sim 300:", "Sim 280:"),
            "wrong-shooter": GAME_LOG.replace("squad: SquadId(1)", "squad: SquadId(2)"),
            "wrong-section": GAME_LOG.replace("SectionId(13)", "SectionId(15)"),
            "no-countdown": GAME_LOG.replace(LOG_LINES[3], ""),
            "no-detach": GAME_LOG.replace(LOG_LINES[4], ""),
            "out-of-order": GAME_LOG.replace(LOG_LINES[4] + "\n" + LOG_LINES[5],
                                             LOG_LINES[5] + "\n" + LOG_LINES[4]),
            "duplicate-detach": GAME_LOG.replace(LOG_LINES[4], f"{LOG_LINES[4]}\n{LOG_LINES[4]}"),
            "same-step-fall": GAME_LOG.replace("Sim 1200:", "Sim 1199:"),
            "late-fall": GAME_LOG.replace("Sim 1200:", "Sim 1201:"),
            "combat-loss": GAME_LOG.replace("cause: Fall", "cause: Combat"),
            "control-fall": GAME_LOG + "Sim 1200: SquadLost { squad: SquadId(1), seat: West, cause: Fall }\n",
            "no-gap": GAME_LOG.replace(LOG_LINES[6], ""),
            "refused": GAME_LOG + "Sim 290: Refused { seat: West, reason: BadTarget }\n",
        }
        for label, log in cases.items():
            with self.subTest(label=label):
                self.assert_rejected(label, "game.log", log, "West #2 Fall next tick")

    def test_trace_brackets_attack_and_clean_gap_in_elapsed_time(self):
        cases = {
            "unlabeled-time": FRAMES.replace("elapsed_s", "time"),
            "late-start": FRAMES.replace("0.0500,1", "20.0500,401"),
            "early-end": FRAMES.replace(",1380", ",1377"),
            "bad-time": FRAMES.replace("69.1000", "Inf"),
            "reversed-time": FRAMES.replace("69.1000", "0.0100"),
        }
        for label, frames in cases.items():
            with self.subTest(label=label):
                self.assert_rejected(label, "frames.csv", frames, "expected timed frames")


if __name__ == "__main__":
    unittest.main()

#!/usr/bin/env python3
"""Exercise the Shell load walk contract with a fixture walker and no game."""

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest


SCRIPT = Path(__file__).with_name("walk_shell_load.sh").resolve()
SCENARIO = Path("data/scenarios/shell_load.ron")
TAGS = {"cluster": "shell-load", "pressure": "shell-load-pressure", "restart": "shell-load-restart"}
STUB = r"""
    import json
    import os
    from pathlib import Path
    import re
    import sys

    args = sys.argv[1:]
    split = args.index("--")
    walker, game = args[:split], args[split + 1:]
    cwd = Path.cwd()
    tag = walker[walker.index("-t") + 1]
    steps = walker[walker.index("-i") + 1]
    out = cwd / "target/playtest" / f"walk-{tag}"
    assert out.is_dir() and not list(out.iterdir()), out
    assert os.environ["ROADSIDE_WALK_OUT"] == ""
    for kind in ("data", "config"):
        assert Path(os.environ[f"XDG_{kind.upper()}_HOME"]) == out / kind
        (out / kind).mkdir()
    with Path(os.environ["STUB_CALLS"]).open("a") as calls:
        calls.write(json.dumps([walker, game, os.environ["WINIT_X11_SCALE_FACTOR"]]) + "\n")

    variant = os.environ.get("STUB_VARIANT")
    restart = tag.endswith("-restart")
    subject = 29 if tag == "shell-load" else 21
    if variant == "wrong-subject":
        subject = 25
    log = ["Game ready", "Agent playtest quit shortcut: F12"]
    events = [
        f"Sim 300: VolleyFired {{ squad: SquadId(12), target: Squad(SquadId({subject})) }}",
        f"Sim 340: SquadLost {{ squad: SquadId({subject}), seat: East, cause: Combat }}",
    ]
    if not restart:
        log.extend(["Selected 1 squads", "Following squad 12 at 260.0 m"])
        if variant == "wrong-selection":
            log[-1] = "Following squad 11 at 260.0 m"
        if variant == "loss-before-volley":
            events.reverse()
        if variant == "noncombat-loss":
            events[-1] = events[-1].replace("Combat", "Fall")
        log.extend(events)
    if variant == "restart-combat":
        log.extend(events)
    if variant == "no-quit-marker":
        log.remove("Agent playtest quit shortcut: F12")
    (out / "game.log").write_text("\n".join(log) + "\n")
    if status := os.environ.get("STUB_STATUS"):
        sys.exit(int(status))

    record = Path(game[game.index("--record") + 1])
    assert record == out / "load.log"
    commands = []
    for event in game[game.index("--script") + 1].split(";")[1:]:
        tick, action = re.fullmatch(r"\s*(\d+) cmd east (Move\(.*\))\s*", event).groups()
        commands.append(f"(tick:{int(tick) + 1},seat:East,action:{action})")
    if variant == "unexpected-west":
        commands.append("(tick:59,seat:West,action:Stop(squads:[12]))")
    if variant == "missing-wave":
        commands.pop()
    if variant == "wrong-stamp":
        commands[0] = commands[0].replace("tick:241", "tick:240")
    record.write_text("\n".join(["aetherfall-log 1 data=deadbeefdeadbeef", *commands]) + "\n")
    record.with_suffix(".hashes").write_text("layout 1\n40 0000000000000028\n")

    header = "frame_index,elapsed_s,tick,state_hash,sim_ms,gpu_ms,squads,tide_dm,seen"
    if variant == "wrong-trace-column":
        header = header.replace("squads", "units")
    before = 39 if variant == "short-baseline" else 40
    after = 40 if restart or variant == "no-decline" else 39
    if variant == "restart-decline":
        after = 39
    last_tick = 40 if restart else 340 if variant == "trace-ends-at-loss" else 360
    (out / "frames.csv").write_text(
        f"{header}\n1,0.05,1,0000000000000001,0.12,,{before},1200,0\n"
        f"90,18.00,{last_tick},0000000000000168,0.12,,{after},1200,0\n"
    )
    for step in steps.split():
        if step.startswith("shot:"):
            (out / f"{tag}-{step[5:]}.png").write_text("fixture screenshot\n")
    if missing := os.environ.get("STUB_MISSING"):
        (out / missing).unlink()
    if empty := os.environ.get("STUB_EMPTY"):
        (out / empty).write_text("")
"""


class ShellLoadUsageTests(unittest.TestCase):
    def run_script(self, *args):
        env = {key: value for key, value in os.environ.items() if key != "PWQ_TREE"}
        return subprocess.run([SCRIPT, *args], env=env, text=True, capture_output=True, timeout=10)

    def test_help_names_takes_and_restart_limit(self):
        result = self.run_script("--help")
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertIn("cluster|pressure|restart", result.stdout)
        self.assertIn("fresh process", result.stdout)
        self.assertIn("capture-free", result.stdout)

    def test_invalid_invocations_fail_before_using_the_queue(self):
        for args in ((), ("unknown",), ("cluster", "extra"), ("--help", "extra")):
            with self.subTest(args=args):
                result = self.run_script(*args)
                self.assertEqual(2, result.returncode, result.stderr)
                self.assertIn("Usage:", result.stderr)


class ShellLoadWalkTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        self.tree = root / "queue snapshot"
        self.playtest = self.tree / "target/playtest"
        self.scenario = self.tree / SCENARIO
        self.scenario.parent.mkdir(parents=True)
        shutil.copyfile(SCRIPT.parent.parent / SCENARIO, self.scenario)
        factory = root / "fixture factory"
        walker = factory / "integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(f"#!{sys.executable}\n" + textwrap.dedent(STUB))
        walker.chmod(0o755)
        self.calls_path = root / "calls.jsonl"
        self.foreign_out = root / "foreign walk"
        self.foreign_out.mkdir()
        (self.foreign_out / "evidence").write_text("retain me\n")
        job = root / "queue job"
        job.mkdir()
        self.env = {
            **os.environ,
            "PWQ_TREE": str(self.tree),
            "PWQ_OUT": str(job),
            "PWQ_GPU_TARGET": "90",
            "DF_FACTORY": str(factory),
            "STUB_CALLS": str(self.calls_path),
            "ROADSIDE_WALK_OUT": str(self.foreign_out),
            "XDG_DATA_HOME": str(self.foreign_out),
            "XDG_CONFIG_HOME": str(self.foreign_out),
            "WINIT_X11_SCALE_FACTOR": "2",
        }

    def run_take(self, take, **controls):
        return subprocess.run(
            [SCRIPT, take], env={**self.env, **controls}, text=True, capture_output=True, timeout=10
        )

    def out(self, take):
        return self.playtest / f"walk-{TAGS[take]}"

    def assert_rejected_take(self, take, diagnostic, **controls):
        result = self.run_take(take, **controls)
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn(diagnostic, result.stderr)
        self.assertTrue(self.out(take).is_dir())
        self.out(take).rename(self.playtest / f"retained-{len(list(self.playtest.iterdir()))}")

    def test_isolated_takes_and_retained_evidence(self):
        for take in TAGS:
            result = self.run_take(take)
            self.assertEqual(0, result.returncode, result.stderr)
        calls = [json.loads(line) for line in self.calls_path.read_text().splitlines()]
        self.assertEqual(3, len(calls))
        for take, (walker, game, scale) in zip(TAGS, calls, strict=True):
            with self.subTest(take=take):
                expected_walker = [
                    "-t", TAGS[take], "-c", str(self.tree), "-b", "target/playtest/aetherfall",
                    "-S", "1280x720", "-r", "Game ready", "-f",
                ]
                self.assertEqual(expected_walker, walker[: walker.index("-i")])
                self.assertEqual("1", scale)
                self.assertEqual(
                    [
                        "--no-frame-rate", "--reduce-motion", "--no-edge-pan",
                        "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people",
                        "--skip-menu", "--seat", "west", "--seed", "1", "--speed", "1",
                        "--scenario", str(SCENARIO), "--soldiers", "full",
                        "--record", str(self.out(take) / "load.log"),
                    ],
                    game[: game.index("--script")],
                )
                for artifact in ("game.log", "load.log", "load.hashes", "frames.csv"):
                    self.assertGreater((self.out(take) / artifact).stat().st_size, 0)
                for directory in ("config", "data"):
                    self.assertTrue((self.out(take) / directory).is_dir())
                steps = walker[walker.index("-i") + 1].split()
                shots = [step.removeprefix("shot:") for step in steps if step.startswith("shot:")]
                self.assertEqual(
                    ["wide", "baseline"] if take == "restart" else
                    ["wide", "selected", "followed", "foreground", "volley", "loss", "wide-return"],
                    shots,
                )
                for shot in shots:
                    self.assertGreater((self.out(take) / f"{TAGS[take]}-{shot}.png").stat().st_size, 0)
        self.assertEqual(["evidence"], [entry.name for entry in self.foreign_out.iterdir()])
        self.assertEqual("retain me\n", (self.foreign_out / "evidence").read_text())

    def test_staging_and_camera_inputs_are_distinct(self):
        expected = {
            "cluster": [(37, [29])],
            "pressure": [(29 + 4 * i, list(range(21 + 4 * i, 25 + 4 * i))) for i in range(5)],
            "restart": [],
        }
        for take in TAGS:
            result = self.run_take(take)
            self.assertEqual(0, result.returncode, result.stderr)
        calls = [json.loads(line) for line in self.calls_path.read_text().splitlines()]
        for take, (walker, game, _) in zip(TAGS, calls, strict=True):
            with self.subTest(take=take):
                camera, *orders = game[game.index("--script") + 1].split(";")
                self.assertEqual("0 look -291 0 260", camera)
                approach = []
                for order in orders:
                    match = re.fullmatch(
                        r"\s*240 cmd east Move\(squads:\[([\d,]+)\],"
                        r"to:\(island:1,layer:Deck,cell:\(col:24,row:(\d+)\)\),attack:false\)",
                        order,
                    )
                    self.assertIsNotNone(match, order)
                    approach.append((int(match[2]), [int(squad) for squad in match[1].split(",")]))
                self.assertEqual(expected[take], approach)
                steps = walker[walker.index("-i") + 1].split()
                inputs = [step for step in steps if step.startswith(("at:", "drag:", "key:", "scroll:"))]
                if take == "restart":
                    self.assertEqual([], inputs)
                    continue
                self.assertEqual(
                    [
                        "at:540:360", "drag:1:0:0:0.2", "key:f:0.2", "scroll:29",
                        "scroll:-29", "at:640:360", "drag:2:-100:0:0.4",
                    ],
                    inputs,
                )
                waits = [step for step in steps if step.startswith("waitlog:")]
                self.assertEqual(r"waitlog:Selected\s1\ssquads:15", waits[0])
                self.assertEqual(r"waitlog:Following\ssquad\s12\sat\s:15", waits[1])
                subject = r".*SquadId\(29\)" if take == "cluster" else ""
                self.assertEqual(rf"waitlog:Sim\s[0-9]+\x3a\sVolleyFired{subject}:45", waits[2])
                self.assertEqual(rf"waitlog:Sim\s[0-9]+\x3a\sSquadLost{subject}.*cause\x3a\sCombat:90", waits[3])
                for wait, shot in zip(waits, ("selected", "followed", "volley", "loss"), strict=True):
                    self.assertEqual(f"shot:{shot}", steps[steps.index(wait) + 1])

    def test_existing_tag_preserves_evidence(self):
        out = self.out("cluster")
        out.mkdir(parents=True)
        sentinel = out / "load.log"
        sentinel.write_text("earlier walk\n")
        result = self.run_take("cluster")
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("output already exists", result.stderr)
        self.assertEqual("earlier walk\n", sentinel.read_text())
        self.assertFalse(self.calls_path.exists())

    def test_missing_scenario_prevents_a_walk(self):
        self.scenario.unlink()
        result = self.run_take("cluster")
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn(str(SCENARIO), result.stderr)
        self.assertFalse(self.calls_path.exists())
        self.assertFalse(self.out("cluster").exists())

    def test_walk_failure_preserves_status_and_partial_output(self):
        result = self.run_take("pressure", STUB_STATUS="37")
        self.assertEqual(37, result.returncode, result.stderr)
        self.assertTrue((self.out("pressure") / "game.log").is_file())
        self.assertFalse(self.out("cluster").exists())

    def test_incomplete_capture_is_rejected(self):
        for name in ("game.log", "load.log", "load.hashes", "frames.csv", "shell-load-loss.png"):
            with self.subTest(name=name):
                self.assert_rejected_take("cluster", name, STUB_MISSING=name)
        self.assert_rejected_take("restart", "shell-load-restart-baseline.png", STUB_EMPTY="shell-load-restart-baseline.png")

    def test_invalid_battle_log_is_rejected(self):
        for variant, diagnostic in (
            ("wrong-selection", "selection and follow"),
            ("wrong-subject", "volley followed by a combat loss"),
            ("loss-before-volley", "volley followed by a combat loss"),
            ("noncombat-loss", "volley followed by a combat loss"),
            ("no-quit-marker", "readiness and quit markers"),
        ):
            with self.subTest(variant=variant):
                self.assert_rejected_take("cluster", diagnostic, STUB_VARIANT=variant)

    def test_unexpected_recorded_orders_are_rejected(self):
        for take, variant in (
            ("cluster", "unexpected-west"), ("pressure", "missing-wave"),
            ("pressure", "wrong-stamp"), ("restart", "unexpected-west"),
        ):
            with self.subTest(take=take, variant=variant):
                self.assert_rejected_take(take, "staged East moves", STUB_VARIANT=variant)

    def test_inadequate_frame_trace_is_rejected(self):
        for variant in ("short-baseline", "no-decline", "wrong-trace-column", "trace-ends-at-loss"):
            with self.subTest(variant=variant):
                self.assert_rejected_take("pressure", "40-Hand baseline", STUB_VARIANT=variant)

    def test_restart_requires_quiet_logs_and_full_population(self):
        self.assert_rejected_take("restart", "unexpected combat event", STUB_VARIANT="restart-combat")
        self.assert_rejected_take("restart", "40-Hand baseline", STUB_VARIANT="restart-decline")


if __name__ == "__main__":
    unittest.main()

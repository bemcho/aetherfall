"""Offline contract tests. The stub supplies files and never starts a game.

Run all cases with python3 -B tools/test_walk_shell_fight.py -v.
The artifact tests need writable scratch space. Set TMPDIR to a writable
directory if the system temp directory is unavailable. In a fully read-only
review, append ShellFightUsageTests to run just the help and argument checks.
"""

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


SCRIPT = Path(__file__).with_name("walk_shell_fight.sh").resolve()
COMPARATOR = SCRIPT.with_name("check_soldier_replay.py")
MODES = ("full", "animated", "capsule")
STUB = r"""
    import json
    import os
    from pathlib import Path
    import sys

    args = sys.argv[1:]
    out = Path(os.environ["ROADSIDE_WALK_OUT"])
    out.mkdir()
    (out / "data").mkdir()
    tag = args[args.index("-t") + 1]
    steps = args[args.index("-i") + 1]
    game_args = args[args.index("--") + 1:]
    record = Path(game_args[game_args.index("--record") + 1])
    log = (
        "Selected 1 squads\nFollowing squad 2 at 8.0 m\n"
        "Sim 199: VolleyFired { squad: SquadId(4), target: Squad(SquadId(6)) }\n"
        "Sim 400: SquadLost { squad: SquadId(6), seat: East, cause: Combat }\n"
        "Sim 940: SquadLost { squad: SquadId(8), seat: East, cause: Combat }\n"
    )
    (out / "game.log").write_text(log)
    if os.environ.get("STUB_STATUS"):
        sys.exit(int(os.environ["STUB_STATUS"]))

    commands = [
        "(tick:21,seat:West,action:Attack(squads:[2],target:Squad(6)))",
        "(tick:43,seat:West,action:Hold(squads:[2]))",
        "(tick:65,seat:West,action:Attack(squads:[2],target:Squad(6)))",
    ]
    variant = os.environ.get("STUB_VARIANT")
    if variant == "ground-click":
        commands[0] = (
            "(tick:21,seat:West,action:Move(squads:[2],"
            "to:(island:1,layer:Deck,cell:(col:54,row:34)),attack:true))"
        )
    elif variant == "wrong-enemy":
        commands[2] = commands[2].replace("Squad(6)", "Squad(7)")
    elif variant == "wrong-squad":
        commands[1] = commands[1].replace("squads:[2]", "squads:[3]")
    elif variant == "no-resume":
        commands.pop()
    elif variant == "same-tick":
        commands[2] = commands[2].replace("tick:65", "tick:43")
    elif variant == "extra-order":
        commands.append("(tick:70,seat:West,action:Hold(squads:[2]))")
    if variant != "no-second-wave":
        commands.append(
            "(tick:901,seat:East,action:Move(squads:[5,8],"
            "to:(island:1,layer:Deck,cell:(col:40,row:37)),attack:true))"
        )
    record.write_text("aetherfall-log 1 data=deadbeefdeadbeef\n" + "\n".join(commands) + "\n")
    hashes = "layout 1\n" + "".join(f"{tick} {tick:016x}\n" for tick in range(40, 1201, 40))
    record.with_suffix(".hashes").write_text(hashes)
    last_tick = 1199 if variant == "short-trace" else 1200
    (out / "frames.csv").write_text(
        f"frame_index,elapsed_s,tick\n1,0.05,1\n1234,60.00,{last_tick}\n"
    )
    for step in steps.split():
        if step.startswith("shot:"):
            (out / f"{tag}-{step[5:]}.png").write_text("offline screenshot stub\n")
    if "-V" in args:
        (out / f"{tag}.mp4").write_text("offline video stub\n")
    if missing := os.environ.get("STUB_MISSING"):
        (out / missing).unlink()
    with Path(os.environ["STUB_CALLS"]).open("a") as calls:
        calls.write(json.dumps([args, str(out), os.environ["WINIT_X11_SCALE_FACTOR"]]) + "\n")
"""

HEADLESS_STUB = """
    import json
    import os
    from pathlib import Path
    import sys

    Path(os.environ["STUB_HEADLESS_CALL"]).write_text(json.dumps(sys.argv[1:]))
    status = int(os.environ.get("STUB_HEADLESS_STATUS", "0"))
    if status:
        sys.exit(status)
    print("stub headless replay ok")
"""


class ShellFightWalkTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        self.tree = root / "queue snapshot"
        self.playtest = self.tree / "target/playtest"
        self.playtest.mkdir(parents=True)
        self.scenario = self.tree / "data/scenarios/plateau_firefight.ron"
        self.scenario.parent.mkdir(parents=True)
        self.scenario.write_text("()\n")
        factory = root / "fake factory"
        walker = factory / "integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(f"#!{sys.executable}\n" + textwrap.dedent(STUB))
        walker.chmod(0o755)
        self.calls_path = root / "calls.jsonl"
        self.headless_call = root / "headless.json"
        self.foreign_out = root / "other job"
        self.foreign_out.mkdir()
        (self.foreign_out / "evidence").write_text("retain me\n")
        self.env = {
            **os.environ,
            "PWQ_TREE": str(self.tree),
            "DF_FACTORY": str(factory),
            "STUB_CALLS": str(self.calls_path),
            "STUB_HEADLESS_CALL": str(self.headless_call),
            "ROADSIDE_WALK_OUT": str(self.foreign_out),
            "WINIT_X11_SCALE_FACTOR": "2",
        }

    def run_take(self, *args, **stub_controls):
        return subprocess.run(
            ["sh", str(SCRIPT), *args],
            env={**self.env, **stub_controls},
            text=True,
            capture_output=True,
            timeout=10,
        )

    def assert_take(self, call, tag, motion):
        args, out, scale = call
        out = Path(out)
        self.assertEqual(self.playtest / f"walk-{tag}", out)
        self.assertEqual("1", scale)
        walker, game = args[: args.index("--")], args[args.index("--") + 1 :]
        for flag, value in {
            "-t": tag,
            "-c": str(self.tree),
            "-b": "target/playtest/aetherfall",
            "-S": "1280x720",
            "-r": "Game ready",
        }.items():
            self.assertEqual(value, walker[walker.index(flag) + 1])
        self.assertIn("-f", walker)
        self.assertEqual(motion, "-V" in walker)
        self.assertEqual(
            game[:game.index("--skip-menu")],
            ["--no-frame-rate", *([] if motion else ["--reduce-motion"]), "--no-edge-pan",
             "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people"],
        )
        for flag, value in {
            "--seat": "west",
            "--speed": "1",
            "--soldiers": "full",
            "--scenario": "data/scenarios/plateau_firefight.ron",
            "--record": str(out / "fight.log"),
        }.items():
            self.assertEqual(value, game[game.index(flag) + 1])
        staging = [event.strip() for event in game[game.index("--script") + 1].split(";")]
        self.assertRegex(staging[0], r"^0 look ")
        self.assertEqual(3, len(staging))
        for command in staging[1:]:
            self.assertRegex(command, r"^\d+ cmd east Move\(")

        steps = walker[walker.index("-i") + 1].split()
        steps_before_combat = [
            step for step in steps[: steps.index("shot:before") + 1]
            if re.match(r"^(at|drag|key|scroll|waitlog|shot):", step)
        ]
        self.assertEqual(
            [
                "shot:start",
                "at:525:335", "drag:1:0:0:0.2",
                r"waitlog:Selected\s1\ssquads:15", "shot:selected",
                "key:f:0.2", r"waitlog:Following\ssquad\s2\sat\s8\.0\sm:15", "shot:followed",
                "scroll:-31", "shot:targeting",
                "at:922:360", "drag:3:0:0:0.2", "key:h:0.2", "shot:holding",
                "at:911:360", "drag:3:0:0:0.2", "scroll:11", "shot:before",
            ],
            steps_before_combat,
        )
        for artifact in ("data", "game.log", "frames.csv", "fight.log", "fight.hashes"):
            self.assertTrue((out / artifact).exists(), artifact)
        for checkpoint in ("start", "selected", "followed", "targeting", "holding", "before", "volley", "loss", "late"):
            self.assertTrue((out / f"{tag}-{checkpoint}.png").is_file(), checkpoint)
        self.assertEqual(motion, (out / f"{tag}.mp4").is_file())

    def assert_rejected_take(self, diagnostic, **stub_controls):
        result = self.run_take("motion", **stub_controls)
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn(diagnostic, result.stderr)
        self.assertTrue((self.playtest / "walk-shell-fight-motion/game.log").is_file())

    def test_isolated_shots_and_motion_take(self):
        for take in ("shots", "motion"):
            result = self.run_take(take)
            self.assertEqual(0, result.returncode, result.stderr)
        calls = [json.loads(line) for line in self.calls_path.read_text().splitlines()]
        self.assertEqual(2, len(calls))
        self.assert_take(calls[0], "shell-fight", motion=False)
        self.assert_take(calls[1], "shell-fight-motion", motion=True)
        self.assertEqual(["evidence"], [entry.name for entry in self.foreign_out.iterdir()])

    def test_walk_failure_preserves_exit_status_and_partial_output(self):
        result = self.run_take("motion", STUB_STATUS="37")
        self.assertEqual(37, result.returncode, result.stderr)
        self.assertTrue((self.playtest / "walk-shell-fight-motion/game.log").is_file())
        self.assertFalse((self.playtest / "walk-shell-fight").exists())

    def test_existing_take_is_retained_and_fails_before_invoking_walker(self):
        out = self.playtest / "walk-shell-fight"
        out.mkdir()
        evidence = out / "fight.log"
        evidence.write_text("old evidence\n")
        result = self.run_take("shots")
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("output already exists", result.stderr)
        self.assertEqual("old evidence\n", evidence.read_text())
        self.assertFalse(self.calls_path.exists())

    def test_incomplete_artifacts_are_rejected(self):
        for name in (
            "fight.log", "fight.hashes", "frames.csv",
            "shell-fight-motion-loss.png", "shell-fight-motion.mp4",
        ):
            with self.subTest(name=name):
                self.assert_rejected_take(name, STUB_MISSING=name)
                (self.playtest / "walk-shell-fight-motion").rename(self.playtest / name)

    def test_wrong_orders_are_rejected(self):
        for variant in (
            "ground-click", "wrong-enemy", "wrong-squad", "no-resume",
            "same-tick", "extra-order", "no-second-wave",
        ):
            with self.subTest(variant=variant):
                self.assert_rejected_take("expected West Attack", STUB_VARIANT=variant)
                (self.playtest / "walk-shell-fight-motion").rename(self.playtest / variant)

    def test_trace_must_retain_tail_after_last_logged_loss(self):
        self.assert_rejected_take("13 seconds after the last logged combat loss", STUB_VARIANT="short-trace")

    def prepare_replays(self):
        result = self.run_take("shots")
        self.assertEqual(0, result.returncode, result.stderr)
        reference = self.playtest / "walk-shell-fight"
        captures = {}
        for mode in MODES:
            path = self.playtest / f"walk-shell-fight-replay-{mode}/fight.hashes"
            path.parent.mkdir()
            shutil.copyfile(reference / "fight.hashes", path)
            captures[mode] = path

        headless = self.playtest / "af-headless"
        headless.write_text(f"#!{sys.executable}\n" + textwrap.dedent(HEADLESS_STUB))
        headless.chmod(0o755)
        tools = self.tree / "tools"
        tools.mkdir()
        shutil.copyfile(COMPARATOR, tools / COMPARATOR.name)
        return reference, captures

    def test_compare_verifies_retained_shots_and_all_three_replays(self):
        reference, _ = self.prepare_replays()
        result = self.run_take("compare", "1200")
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual(
            ["replay", str(reference / "fight.log"), "--hashes",
             str(reference / "fight.hashes"), "--until", "1200"],
            json.loads(self.headless_call.read_text()),
        )
        self.assertIn("stub headless replay ok", result.stdout)
        self.assertIn("3 captures (30 checkpoints through tick 1200, layout 1)", result.stdout)
        self.assertEqual(1, len(self.calls_path.read_text().splitlines()))

    def test_compare_rejects_reused_reference_and_capture_files(self):
        reference, captures = self.prepare_replays()
        for path, original, link in (
            (captures["full"], reference / "fight.hashes", Path.symlink_to),
            (captures["capsule"], captures["animated"], Path.hardlink_to),
        ):
            with self.subTest(path=path):
                contents = path.read_bytes()
                path.unlink()
                link(path, original)
                self.headless_call.unlink(missing_ok=True)
                result = self.run_take("compare", "1200")
                path.unlink()
                path.write_bytes(contents)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn(f"{path}: reuses the same file as {original}", result.stderr)
                self.assertTrue(self.headless_call.exists())
                self.assertNotIn("Replay hashes match", result.stdout)

    def test_compare_rejects_missing_or_empty_captures_for_each_mode(self):
        _, captures = self.prepare_replays()
        for mode, path in captures.items():
            original = path.read_bytes()
            for empty in (False, True):
                with self.subTest(mode=mode, empty=empty):
                    path.unlink()
                    if empty:
                        path.touch()
                    result = self.run_take("compare", "1200")
                    self.assertEqual(1, result.returncode, result.stderr)
                    self.assertIn(f"missing or empty {path}", result.stderr)
                    self.assertFalse(self.headless_call.exists())
                    self.assertEqual("", result.stdout)
                    path.write_bytes(original)

    def test_compare_rejects_end_tick_before_final_loss(self):
        self.prepare_replays()
        result = self.run_take("compare", "920")
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("must follow the last logged combat loss", result.stderr)
        self.assertFalse(self.headless_call.exists())

    def test_compare_propagates_headless_failure(self):
        self.prepare_replays()
        result = self.run_take("compare", "1200", STUB_HEADLESS_STATUS="37")
        self.assertEqual(37, result.returncode, result.stderr)
        self.assertTrue(self.headless_call.exists())
        self.assertEqual("", result.stdout)

    def test_compare_rejects_a_changed_hash_or_truncated_mode(self):
        _, captures = self.prepare_replays()
        path = captures["capsule"]
        layout, first, second, *rest = path.read_text().splitlines()
        for lines, diagnostic in (
            ([layout, first, second[:-1] + "1", *rest], "hash mismatch at tick 80"),
            ([layout, first, second, *rest[:-1]], "missing hash at tick 1200"),
        ):
            with self.subTest(diagnostic=diagnostic):
                path.write_text("\n".join(lines) + "\n")
                result = self.run_take("compare", "1200")
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn(str(path), result.stderr)
                self.assertIn(diagnostic, result.stderr)
                self.assertNotIn("Replay hashes match", result.stdout)


class ShellFightUsageTests(unittest.TestCase):
    def test_help_requires_explicit_activation(self):
        # Usage must work before a snapshot or walker is configured.
        for args, status, message in (
            (["--help"], 0, "after the soldier modes land"),
            ([], 2, "Usage:"),
            (["unknown"], 2, "Usage:"),
            (["compare"], 2, "Usage:"),
            (["compare", "bad-tick"], 2, "Usage:"),
        ):
            with self.subTest(args=args):
                result = subprocess.run(
                    ["sh", str(SCRIPT), *args],
                    env={"PATH": os.defpath},
                    text=True,
                    capture_output=True,
                    timeout=10,
                )
                self.assertEqual(status, result.returncode, result.stderr)
                self.assertIn(message, result.stdout if status == 0 else result.stderr)


if __name__ == "__main__":
    unittest.main()

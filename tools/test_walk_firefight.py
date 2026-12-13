"""Exercise the queue script offline with temporary capture and replay stand-ins."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
import unittest


SCRIPT = Path(__file__).with_name("walk_firefight.sh").resolve()
SCENARIO = Path("data/scenarios/plateau_firefight.ron")
FIXTURE = Path("crates/af_sim/tests/fixtures/plateau_firefight")
SHOTS = ("start", "selected", "recalled", "attack_mode", "advancing", "contact", "holding", "late")
FIRST_WAVE = "Move(squads:[6,7],to:(island:1,layer:Deck,cell:(col:44,row:37)),attack:true)"
SECOND_WAVE = "Move(squads:[5,8],to:(island:1,layer:Deck,cell:(col:40,row:37)),attack:true)"
COMMANDS = (
    f"(tick:101,seat:East,action:{FIRST_WAVE})",
    "(tick:396,seat:West,action:Move(squads:[1,2,3,4],"
    "to:(island:1,layer:Deck,cell:(col:37,row:37)),attack:true))",
    "(tick:874,seat:West,action:Hold(squads:[1,2,3,4]))",
    f"(tick:901,seat:East,action:{SECOND_WAVE})",
)
MESSAGES = (
    "Agent playtest quit shortcut: F12",
    "Game ready",
    "Sim 99: VolleyFired { squad: SquadId(4), target: Squad(SquadId(7)) }",
    "Box selected 4 squads",
    "Selected 4 squads",
    "Box selected 0 squads",
    "Selected 4 squads",
    "Ping: under attack Squad(SquadId(2))",
    "Sim 455: SquadLost { squad: SquadId(6), seat: East, cause: Combat }",
)
FRAME_TRACE = "frame_index,elapsed_s,tick,seen\n0,0.0,0,0\n1,0.07,2,2\n1923,49.29,1971,0\n"

WALKER = """
    import json
    import os
    from pathlib import Path
    import shutil
    import sys

    args = sys.argv[1:]
    tag = args[args.index("-t") + 1]
    out = Path(os.environ.get("ROADSIDE_WALK_OUT") or Path.cwd() / f"target/playtest/walk-{tag}")
    Path(os.environ["WALK_CALL"]).write_text(json.dumps(args))
    out.mkdir(parents=True, exist_ok=True)
    for path in Path(os.environ["CAPTURE"]).iterdir():
        shutil.copyfile(path, out / path.name)
    sys.exit(int(os.environ.get("WALK_STATUS", "0")))
"""

HEADLESS = """
    import json
    import os
    from pathlib import Path
    import sys

    args = sys.argv[1:]
    with Path(os.environ["REPLAY_CALLS"]).open("a") as calls:
        calls.write(json.dumps(args) + "\\n")
    if Path(args[1]).stem == os.environ.get("FAIL_REPLAY"):
        sys.exit("stub replay mismatch")
    hashes = Path(args[args.index("--hashes") + 1]).read_text().splitlines()[1:]
    if "--until" in args:
        until = args[args.index("--until") + 1]
        if not hashes or hashes[-1].split()[0] != until:
            sys.exit(f"stub replay missing checkpoint at tick {until}")
"""


class FirefightWalkTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name)
        self.tree = root / "queue snapshot"
        self.out = self.tree / "target/playtest/walk-firefight"
        self.capture = root / "capture"
        self.capture.mkdir()
        self.walk_call = root / "walker.json"
        self.replay_calls = root / "replays.jsonl"
        self.foreign_out = root / "other walk"
        factory = root / "fake factory"
        self.write_executable(factory / "integrations/roadside/walk/walk.sh", WALKER)
        self.write_executable(self.out.parent / "af-headless", HEADLESS)
        (self.tree / SCENARIO).parent.mkdir(parents=True)
        (self.tree / SCENARIO).write_text("()\n")
        (self.tree / FIXTURE).parent.mkdir(parents=True)
        (self.tree / FIXTURE.with_suffix(".log")).write_text("offline golden log\n")
        (self.tree / FIXTURE.with_suffix(".hashes")).write_text("layout 1\n3600 0000000000000000\n")

        self.write_messages(MESSAGES)
        self.write_commands(COMMANDS)
        (self.capture / "frames.csv").write_text(FRAME_TRACE)
        (self.capture / "firefight.hashes").write_text(
            "layout 1\n" + "".join(f"{tick} {tick:016x}\n" for tick in range(40, 1961, 40))
        )
        for shot in SHOTS:
            (self.capture / f"firefight-{shot}.png").write_bytes(b"offline capture\n")

        self.env = {
            **os.environ,
            "PWQ_TREE": str(self.tree),
            "DF_FACTORY": str(factory),
            "ROADSIDE_WALK_OUT": str(self.foreign_out),
            "CAPTURE": str(self.capture),
            "WALK_CALL": str(self.walk_call),
            "REPLAY_CALLS": str(self.replay_calls),
            "WALK_STATUS": "0",
            "FAIL_REPLAY": "",
        }

    def write_executable(self, path, source):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(f"#!{sys.executable}\n" + textwrap.dedent(source))
        path.chmod(0o755)

    def write_messages(self, messages):
        # Match the coloured module separator in retained game.log captures.
        prefix = "2026-12-12 INFO aetherfall\x1b[2m:\x1b[0m "
        (self.capture / "game.log").write_text("".join(f"{prefix}{line}\n" for line in messages))

    def write_commands(self, commands):
        (self.capture / "firefight.log").write_text(
            "aetherfall-log 1 data=deadbeefdeadbeef\n(seed:1,scenario:())\n"
            + "\n".join(commands) + "\n"
        )

    def run_walk(self, *args, **controls):
        return subprocess.run(
            ["sh", str(SCRIPT), *args], env={**self.env, **controls},
            capture_output=True, text=True, timeout=10,
        )

    def assert_rejected_before_replay(self, diagnostic):
        result = self.run_walk()
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn(diagnostic, result.stderr)
        self.assertFalse(self.replay_calls.exists())

    def expected_replays(self):
        return [
            ["replay", str(self.out / "firefight.log"), "--hashes",
             str(self.out / "firefight.hashes"), "--until", "1960"],
            ["replay", str(FIXTURE.with_suffix(".log")), "--hashes",
             str(FIXTURE.with_suffix(".hashes")), "--until", "3600"],
        ]

    def read_replays(self):
        return [json.loads(line) for line in self.replay_calls.read_text().splitlines()]

    def test_runs_existing_walk_and_both_replays(self):
        result = self.run_walk("-T", "60")
        self.assertEqual(0, result.returncode, result.stderr)
        args = json.loads(self.walk_call.read_text())
        self.assertEqual(
            ["-t", "firefight", "-c", str(self.tree), "-b", "target/playtest/aetherfall",
             "-S", "1280x720", "-r", "Game ready", "-f", "-i"],
            args[:12],
        )
        self.assertEqual(
            r"""
            resize:roadside:1280:720 sleep:0.5 shot:start
            at:60:80 sleep:0.2 drag:1:1160:600:0.6
            waitlog:Box\sselected\s4\ssquads:15 shot:selected
            down:Control_L sleep:0.1 key:1:0.2 up:Control_L
            at:1030:140 sleep:0.2 drag:1:100:60:0.4
            waitlog:Box\sselected\s0\ssquads:15
            key:1:0.2 waitlog:Selected\s4\ssquads:15 shot:recalled
            at:640:360 sleep:0.2 key:a:0.2 shot:attack_mode
            drag:1:0:0:0.2 sleep:1 shot:advancing
            waitlog:Ping\x3a\sunder\sattack:45 shot:contact
            sleep:8 key:h:0.2 sleep:0.5 shot:holding
            waitlog:Sim\s[0-9]+\x3a\sSquadLost.*cause\x3a\sCombat:90
            sleep:24 shot:late
            """.split(),
            args[12].split(),
        )
        self.assertEqual(
            ["-T", "60", "--", "--skip-menu", "--seat", "west", "--seed", "1", "--speed", "2",
             "--scenario", str(SCENARIO), "--record", str(self.out / "firefight.log"),
             "--script", f"0 look -291 0 260; 100 cmd east {FIRST_WAVE}; 900 cmd east {SECOND_WAVE}"],
            args[13:],
        )
        self.assertFalse(self.foreign_out.exists())
        self.assertEqual(self.expected_replays(), self.read_replays())

    def test_second_wave_can_precede_hold_by_surviving_squads(self):
        first, move, hold, second = COMMANDS
        self.write_commands((first, move, second, hold.replace("874", "950").replace("[1,2,3,4]", "[2,4]")))
        result = self.run_walk()
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual(self.expected_replays(), self.read_replays())

    def test_missing_scenario_or_golden_pair_stops_before_walking(self):
        for path in (SCENARIO, FIXTURE.with_suffix(".log"), FIXTURE.with_suffix(".hashes")):
            with self.subTest(path=path):
                path = self.tree / path
                original = path.read_bytes()
                path.unlink()
                result = self.run_walk()
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn(path.name, result.stderr)
                self.assertFalse(self.walk_call.exists())
                path.write_bytes(original)

    def test_rejects_missing_and_empty_evidence(self):
        for path in sorted(self.capture.iterdir()):
            original = path.read_bytes()
            for empty in (False, True):
                with self.subTest(file=path.name, empty=empty):
                    path.unlink()
                    if empty:
                        path.touch()
                    self.assert_rejected_before_replay(f"missing or empty evidence: {self.out / path.name}")
                    path.write_bytes(original)

    def test_stale_evidence_cannot_cover_a_missing_capture(self):
        self.out.mkdir()
        (self.out / "firefight-late.png").write_bytes(b"old capture\n")
        (self.out / "notes.txt").write_text("keep\n")
        (self.capture / "firefight-late.png").unlink()
        self.assert_rejected_before_replay("firefight-late.png")
        self.assertEqual("keep\n", (self.out / "notes.txt").read_text())

    def test_rejects_missing_game_markers(self):
        for index, name in ((0, "quit shortcut"), (1, "ready"), (2, "volley"),
                            (7, "under-attack ping"), (8, "combat loss")):
            with self.subTest(marker=name):
                self.write_messages(MESSAGES[:index] + MESSAGES[index + 1:])
                self.assert_rejected_before_replay(name)

    def test_rejects_wrong_selection_progression(self):
        for selection in (
            MESSAGES[3:6],  # only the initial four-squad selection
            ("Box selected 0 squads", "Box selected 4 squads", "Selected 4 squads"),
            ("Box selected 4 squads", "Box selected 0 squads", "Selected 3 squads"),
            ("Box selected 4 squads", "Box selected 0 squads", "Box selected 4 squads", "Selected 4 squads"),
        ):
            with self.subTest(selection=selection):
                self.write_messages(MESSAGES[:3] + selection + MESSAGES[7:])
                self.assert_rejected_before_replay("box select 4, clear to 0, then recall 4")

    def test_rejects_wrong_command_progression(self):
        first, move, hold, second = COMMANDS
        for commands in (
            (first, move.replace("attack:true", "attack:false"), hold, second),
            (first, move.replace("col:37", "col:38"), hold, second),
            (first, hold.replace("tick:874", "tick:395"), move, second),
            (first, move, hold.replace("tick:874", "tick:396"), second),
            (first, move, hold.replace("[1,2,3,4]", "[5]"), second),
            (first, move, second),
            (first, move, hold, second, hold.replace("tick:874", "tick:950")),
            (move, hold, second),
            (first.replace("tick:101", "tick:100"), move, hold, second),
            (first, move, hold, second.replace("col:40", "col:41")),
            (first, move, hold),
        ):
            with self.subTest(commands=commands):
                self.write_commands(commands)
                self.assert_rejected_before_replay("West deck-centre attack-move then Hold and both scripted East waves")

    def test_rejects_bad_first_sight_or_truncated_frame_trace(self):
        for trace, diagnostic in (
            (FRAME_TRACE.replace(",seen", ",other"), "2 seen"),
            (FRAME_TRACE.replace(",2,2\n", ",2,3\n"), "2 seen"),
            (FRAME_TRACE.replace(",2,2\n", ",2junk,2\n"), "ordered frame ticks"),
            ("frame_index,tick,seen\n0,0,0\n", "first positive tick"),
            (FRAME_TRACE.replace(",1971,", ",919,"), "covered by the frame trace"),
        ):
            with self.subTest(trace=trace):
                (self.capture / "frames.csv").write_text(trace)
                self.assert_rejected_before_replay(diagnostic)

    def test_capture_replay_cannot_succeed_on_a_shorter_hash_prefix(self):
        hashes = self.capture / "firefight.hashes"
        original = hashes.read_text().splitlines()
        for lines in (original[:1], original[:-1]):
            with self.subTest(rows=len(lines)):
                hashes.write_text("\n".join(lines) + "\n")
                result = self.run_walk()
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("missing checkpoint at tick 1960", result.stderr)
                self.assertEqual(self.expected_replays()[:1], self.read_replays())
                self.replay_calls.unlink()

    def test_replay_errors_from_either_pair_fail_the_walk(self):
        for stem, calls in (("firefight", 1), ("plateau_firefight", 2)):
            with self.subTest(pair=stem):
                result = self.run_walk(FAIL_REPLAY=stem)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("stub replay mismatch", result.stderr)
                self.assertEqual(self.expected_replays()[:calls], self.read_replays())
                self.replay_calls.unlink()

    def test_walk_failure_preserves_status_and_partial_capture(self):
        result = self.run_walk(WALK_STATUS="37")
        self.assertEqual(37, result.returncode, result.stderr)
        self.assertTrue((self.out / "game.log").is_file())
        self.assertFalse(self.replay_calls.exists())


if __name__ == "__main__":
    unittest.main()

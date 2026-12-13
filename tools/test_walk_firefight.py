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
FIRST_INCOMING = "Sim 255: UnderAttack { seat: West, what: Squad(SquadId(2)) }"
ZOOM_CONTACT = "Sim 334: UnderAttack { seat: West, what: Squad(SquadId(3)) }"
ZOOM_VOLLEY = "Sim 334: VolleyFired { squad: SquadId(6), target: Squad(SquadId(3)) }"
FRAME_TRACE = "frame_index,elapsed_s,tick,seen\n0,0.0,0,0\n1,0.07,2,2\n1923,49.29,1971,0\n"

WALKER = """
    import json
    import os
    from pathlib import Path
    import re
    import shutil
    import sys

    args = sys.argv[1:]
    tag = args[args.index("-t") + 1]
    steps = args[args.index("-i") + 1].split()
    out = Path(os.environ.get("ROADSIDE_WALK_OUT") or Path.cwd() / f"target/playtest/walk-{tag}")
    Path(os.environ["WALK_CALL"]).write_text(json.dumps(args))
    capture = Path(os.environ["CAPTURE"])
    if os.environ.get("WALK_CHECK_LOG") == "1":
        # Like waitlog, consume the staged log up through each matching line.
        lines = iter((capture / "game.log").read_text().splitlines())
        for step in steps:
            if step.startswith("waitlog:"):
                pattern = re.compile(step.removeprefix("waitlog:").rsplit(":", 1)[0])
                if not any(pattern.search(line) for line in lines):
                    sys.exit(f"stub waitlog could not match {step}")
    out.mkdir(parents=True, exist_ok=True)
    for path in capture.iterdir():
        name = path.name
        if path.suffix == ".png":
            shot = path.stem.removeprefix("firefight-")
            if f"shot:{shot}" not in steps:
                continue
            name = f"{tag}-{shot}.png"
        shutil.copyfile(path, out / name)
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
        self.ping_out = self.out.parent / "walk-firefight-ping"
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
            "WALK_CHECK_LOG": "0",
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

    def stage_ping_capture(self, move_tick=235):
        first, move, hold, second = COMMANDS
        self.write_commands((first, move.replace("tick:396", f"tick:{move_tick}"), hold, second))
        incoming = FIRST_INCOMING.replace("255", str(move_tick + 20))
        self.write_messages((*MESSAGES[:7], incoming, *MESSAGES[7:]))
        (self.capture / "firefight-ping.png").write_bytes(b"offline ping capture\n")

    def stage_zoom_capture(self, *events):
        first, move, hold, second = COMMANDS
        self.write_commands((first, move.replace("tick:396", "tick:232"), hold, second))
        self.write_messages((*MESSAGES[:7], FIRST_INCOMING, MESSAGES[7],
                             ZOOM_CONTACT.replace("334", "314"), *events, MESSAGES[8]))

    def assert_rejected_before_replay(self, diagnostic, *args):
        result = self.run_walk(*args)
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn(diagnostic, result.stderr)
        self.assertFalse(self.replay_calls.exists())

    def expected_replays(self, out=None):
        out = self.out if out is None else out
        return [
            ["replay", str(out / "firefight.log"), "--hashes",
             str(out / "firefight.hashes"), "--until", "1960"],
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

    def test_contact_zooms_keep_distinct_shots_and_replay_pairs(self):
        result = self.run_walk("-T", "60")
        self.assertEqual(0, result.returncode, result.stderr)
        default_args = json.loads(self.walk_call.read_text())
        expected_replays = self.expected_replays()
        retained = {self.out / "firefight-contact.png": b"offline capture\n"}

        self.stage_zoom_capture(ZOOM_VOLLEY, ZOOM_CONTACT, ZOOM_VOLLEY.replace("334", "374"))
        for zoom in ("200", "1500"):
            with self.subTest(zoom=zoom):
                tag = f"firefight-{zoom}m"
                out = self.out.parent / f"walk-{tag}"
                for name in ("contact", "tracers"):
                    shot = f"offline {zoom} m {name} capture\n".encode()
                    (self.capture / f"firefight-{name}.png").write_bytes(shot)
                    retained[out / f"{tag}-{name}.png"] = shot
                result = self.run_walk("--contact-zoom", zoom, "-T", "60", WALK_CHECK_LOG="1")
                self.assertEqual(0, result.returncode, result.stderr)
                args = json.loads(self.walk_call.read_text())
                self.assertEqual(tag, args[1])
                self.assertEqual(default_args[2:12], args[2:12])
                steps = default_args[12].split()
                contact = steps.index("shot:contact")
                steps[contact:contact + 1] = [
                    r"waitlog:Sim\s3[3-5][0-9]\x3a\sUnderAttack\s\{\sseat\x3a\sWest,:15",
                    "shot:contact",
                    r"waitlog:Sim\s3[7-9][0-9]\x3a\sVolleyFired:15", "shot:tracers",
                ]
                self.assertEqual(steps, args[12].split())
                self.assertEqual(default_args[13:-3], args[13:-3])
                self.assertEqual([str(out / "firefight.log"), "--script",
                                  f"0 look -291 0 260; 100 cmd east {FIRST_WAVE}; "
                                  f"320 look -291 0 {zoom}; 900 cmd east {SECOND_WAVE}"], args[-3:])
                self.assertEqual({f"{tag}-{name}.png" for name in (*SHOTS, "tracers")},
                                 {path.name for path in out.glob("*.png")})
                expected_replays.extend(self.expected_replays(out))

        self.assertEqual(expected_replays, self.read_replays())
        for path, content in retained.items():
            self.assertEqual(content, path.read_bytes())

    def test_contact_zooms_require_post_look_incoming_fire_and_a_later_volley(self):
        (self.capture / "firefight-tracers.png").write_bytes(b"offline tracer capture\n")
        for zoom in ("200", "1500"):
            for events, missing in (
                ((ZOOM_CONTACT.replace("334", "320"), ZOOM_VOLLEY,
                  ZOOM_VOLLEY.replace("334", "374")), "UnderAttack"),
                ((ZOOM_VOLLEY, ZOOM_CONTACT, ZOOM_VOLLEY.replace("334", "354")), "VolleyFired"),
            ):
                with self.subTest(zoom=zoom, missing=missing):
                    self.stage_zoom_capture(*events)
                    result = self.run_walk("--contact-zoom", zoom, WALK_CHECK_LOG="1")
                    self.assertEqual(1, result.returncode, result.stderr)
                    self.assertIn("stub waitlog could not match", result.stderr)
                    self.assertIn(missing, result.stderr)
                    self.assertFalse(self.replay_calls.exists())

    def test_contact_zoom_requires_attack_move_before_the_look(self):
        (self.capture / "firefight-tracers.png").write_bytes(b"offline capture\n")
        result = self.run_walk("--contact-zoom", "200")  # The stand-in orders at tick 396.
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("attack-move must be stamped by the contact look at tick 320", result.stderr)
        self.assertFalse(self.replay_calls.exists())

    def test_contact_zoom_requires_a_fresh_tracer_shot(self):
        out = self.out.parent / "walk-firefight-1500m"
        out.mkdir()
        (out / "firefight-1500m-tracers.png").write_bytes(b"stale capture\n")
        result = self.run_walk("--contact-zoom", "1500")
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("missing or empty evidence: " + str(out / "firefight-1500m-tracers.png"),
                      result.stderr)
        self.assertFalse(self.replay_calls.exists())

    def test_contact_zoom_rejects_missing_or_unsupported_distance(self):
        for value in ((), ("260",)):
            with self.subTest(value=value):
                result = self.run_walk("--contact-zoom", *value)
                self.assertEqual(2, result.returncode, result.stderr)
                self.assertIn("--contact-zoom requires 200 or 1500 metres", result.stderr)
                self.assertFalse(self.walk_call.exists())

    def test_offscreen_ping_captures_after_the_hud_event_and_replays_both_pairs(self):
        result = self.run_walk("-T", "60")
        self.assertEqual(0, result.returncode, result.stderr)
        default_args = json.loads(self.walk_call.read_text())
        self.stage_ping_capture()

        result = self.run_walk("--offscreen-ping", "-T", "60")
        self.assertEqual(0, result.returncode, result.stderr)
        args = json.loads(self.walk_call.read_text())
        self.assertEqual("firefight-ping", args[1])
        self.assertEqual(default_args[2:12], args[2:12])
        steps = default_args[12].split()
        order = steps.index("drag:1:0:0:0.2")
        contact = steps.index("shot:contact")
        steps[order:contact + 1] = [
            r"waitlog:Sim\s199\x3a\sVolleyFired:20", "sleep:1.55", steps[order],
            "shot:advancing",
            r"waitlog:Ping\x3a\sunder\sattack\sSquad\(SquadId\([1-4]\)\)$:45",
            "shot:ping", "sleep:0.2", "shot:contact",
        ]
        steps[steps.index("sleep:8")] = "sleep:16"
        steps[steps.index("sleep:24")] = "sleep:32"
        self.assertEqual(steps, args[12].split())
        args_before_record = default_args[13:-3]
        args_before_record[args_before_record.index("--speed") + 1] = "1"
        self.assertEqual(args_before_record, args[13:-3])
        self.assertEqual(
            [str(self.ping_out / "firefight.log"), "--script",
             f"0 look -291 0 260; 100 cmd east {FIRST_WAVE}; "
             f"245 look -600 0 200; 900 cmd east {SECOND_WAVE}"],
            args[-3:],
        )
        self.assertEqual({f"firefight-ping-{shot}.png" for shot in (*SHOTS, "ping")},
                         {path.name for path in self.ping_out.glob("*.png")})
        self.assertEqual(b"offline ping capture\n", (self.ping_out / "firefight-ping-ping.png").read_bytes())
        self.assertEqual(b"offline capture\n", (self.out / "firefight-contact.png").read_bytes())
        self.assertEqual(self.expected_replays() + self.expected_replays(self.ping_out), self.read_replays())

    def test_offscreen_ping_accepts_hud_log_before_sim_log_in_the_same_frame(self):
        self.stage_ping_capture()
        self.write_messages((*MESSAGES[:8], FIRST_INCOMING, *MESSAGES[8:]))
        result = self.run_walk("--offscreen-ping")
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual(self.expected_replays(self.ping_out), self.read_replays())

    def test_offscreen_ping_accepts_timing_variation_within_the_contact_window(self):
        for move_tick in (230, 235, 240):
            with self.subTest(move_tick=move_tick):
                self.stage_ping_capture(move_tick)
                result = self.run_walk("--offscreen-ping")
                self.assertEqual(0, result.returncode, result.stderr)
                self.assertEqual(self.expected_replays(self.ping_out), self.read_replays())
                self.replay_calls.unlink()

    def test_offscreen_ping_rejects_attack_move_at_or_after_look(self):
        for move_tick in (245, 246):
            with self.subTest(move_tick=move_tick):
                self.stage_ping_capture(move_tick)
                self.assert_rejected_before_replay("attack-move must be stamped before the off-screen look",
                                                   "--offscreen-ping")

    def test_offscreen_ping_requires_a_trace_through_the_second_wave(self):
        self.stage_ping_capture()
        (self.capture / "frames.csv").write_text(FRAME_TRACE.replace(",1971,", ",919,"))
        self.assert_rejected_before_replay("both scripted East waves covered by the frame trace",
                                           "--offscreen-ping")

    def test_offscreen_ping_requires_first_hit_after_look_and_matching_ping(self):
        self.stage_ping_capture()
        for incoming in (
            (),
            (FIRST_INCOMING.replace("seat: West", "seat: East"),),
            (FIRST_INCOMING.replace("SquadId(2)", "SquadId(3)"), FIRST_INCOMING),
            (FIRST_INCOMING.replace("255", "244"), FIRST_INCOMING),
            (FIRST_INCOMING.replace("255", "245"), FIRST_INCOMING),
        ):
            with self.subTest(incoming=incoming):
                self.write_messages((*MESSAGES[:7], *incoming, *MESSAGES[7:]))
                self.assert_rejected_before_replay("expected first incoming fire after the off-screen look",
                                                   "--offscreen-ping")

    def test_offscreen_ping_requires_a_fresh_ping_shot(self):
        self.stage_ping_capture()
        self.ping_out.mkdir()
        shot = self.ping_out / "firefight-ping-ping.png"
        shot.write_bytes(b"stale capture\n")
        (self.capture / "firefight-ping.png").unlink()
        self.assert_rejected_before_replay(f"missing or empty evidence: {shot}", "--offscreen-ping")
        self.assertFalse(shot.exists())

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

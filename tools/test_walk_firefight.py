"""Exercise the queue script offline with temporary capture and replay stand-ins."""

from datetime import datetime
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
import unittest

from PIL import Image, ImageDraw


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
QUIT = "Agent playtest quit shortcut: F12"
READY = "Game ready"
PRESENTED = "Battle frame presented at 1280x720"
SHOWN = "Battle shown after 840 ms"
EXPIRED = "Battle loading cover expired after 3s"
FIRST_VOLLEY = "Sim 99: VolleyFired { squad: SquadId(4), target: Squad(SquadId(7)) }"
PING_VOLLEY = FIRST_VOLLEY.replace("99:", "199:")
STORED = "Control group 1 stored 4 squads"
RECALLED = "Control group 1 recalled 4 squads"
ARMED = "Attack move armed for 4 squads"
BOOT_MESSAGES = (QUIT, READY, FIRST_VOLLEY, PRESENTED, SHOWN)
SELECTION_MESSAGES = (
    "Box selected 4 squads",
    "Selected 4 squads",
    STORED,
    "Box selected 0 squads",
    RECALLED,
    "Selected 4 squads",
)
OPENING_MESSAGES = (*BOOT_MESSAGES, *SELECTION_MESSAGES, ARMED)
PING = "Ping: under attack Squad(SquadId(2))"
LOSS = "Sim 455: SquadLost { squad: SquadId(6), seat: East, cause: Combat }"
MESSAGES = (*OPENING_MESSAGES, PING, LOSS)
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
    import subprocess
    import sys

    args = sys.argv[1:]
    tag = args[args.index("-t") + 1]
    steps = args[args.index("-i") + 1].split()
    out = Path(os.environ.get("ROADSIDE_WALK_OUT") or Path.cwd() / f"target/playtest/walk-{tag}")
    Path(os.environ["WALK_CALL"]).write_text(json.dumps(args))
    capture = Path(os.environ["CAPTURE"])
    out.mkdir(parents=True, exist_ok=True)
    for path in capture.iterdir():
        if path.suffix != ".png":
            shutil.copyfile(path, out / path.name)
    if os.environ.get("VOLLEY_ON_RELEASE"):
        log = out / "game.log"
        head, _, _ = log.read_text().partition("Attack move armed for 4 squads\\n")
        log.write_text(head + "Attack move armed for 4 squads\\n")
    check_log = os.environ.get("WALK_CHECK_LOG") == "1"
    check_x11 = os.environ.get("WALK_CHECK_X11") == "1"
    helpers = Path(os.environ["X11_APP_SCREENSHOT"])
    batch = []

    def flush_input():
        if batch:
            command = [sys.executable]
            if "wait-ping-volley" in batch and sys.version_info >= (3, 11):
                command.append(Path(__file__).with_name("python310_xinput.py"))
            subprocess.run([*command, helpers / "xinput.py", *batch], check=True)
            batch.clear()

    if check_log:
        # Like waitlog, consume the staged log up through each matching line.
        staged = (capture / "game.log").read_bytes().splitlines(keepends=True)
        lines = enumerate(staged, 1)
    for step in steps:
        if step.startswith(("waitlog:", "shot:")):
            flush_input()
        if check_log and step.startswith("waitlog:"):
            pattern = re.compile(step.removeprefix("waitlog:").rsplit(":", 1)[0])
            for consumed, line in lines:
                if pattern.search(line.decode().rstrip("\\r\\n")):
                    break
            else:
                sys.exit(f"stub waitlog could not match {step}")
        elif step.startswith("shot:"):
            shot = step.removeprefix("shot:")
            path = capture / f"firefight-{shot}.png"
            if shot == "start" and check_x11:
                subprocess.run([helpers / "capture.sh", "-id", "0x12", out / f"{tag}-start.png"], check=True)
            elif path.exists():
                shutil.copyfile(path, out / f"{tag}-{shot}.png")
            if check_log and shot == "contact" and "wait-zoom-volley" in steps:
                if expected := os.environ.get("EXPECT_CONTACT_TICK"):
                    assert f"Sim {expected}: UnderAttack" in staged[consumed - 1].decode()
                # Publish only the lines available when the screenshot finishes.
                count = consumed + int(os.environ.get("DURING_CONTACT", "0"))
                (out / "game.log").write_bytes(b"".join(staged[:count]))
        elif check_log and step.startswith("wait-zoom-"):
            batch.append(step)
        elif check_x11 and not step.startswith("waitlog:"):
            batch.append(step)
    flush_input()
    sys.exit(int(os.environ.get("WALK_STATUS", "0")))
"""

X11_CAPTURE = """
    import json
    import os
    from pathlib import Path
    import shutil
    import sys

    assert sys.argv[1:3] == ["-id", "0x12"]
    assert Path(sys.argv[3]).name == os.environ["FIREFIGHT_TAG"] + "-start.png"
    calls = Path(os.environ["X11_CALLS"])
    count = calls.read_text().count("capture ") if calls.exists() else 0
    frames = json.loads(os.environ["START_FRAMES"])
    frame = frames[min(count, len(frames) - 1)]
    with calls.open("a") as trace:
        print("capture", frame, file=trace)
    shutil.copyfile(Path(os.environ["CAPTURE"]) / frame, sys.argv[3])
    print(sys.argv[3], "fake capture")
"""

X11_INPUT = """
    from datetime import datetime, timezone
    import os
    from pathlib import Path
    import sys

    with Path(os.environ["X11_CALLS"]).open("a") as trace:
        for step in sys.argv[1:]:
            print(step, file=trace)
            if step == "up:a" and (volley := os.environ.get("VOLLEY_ON_RELEASE")):
                timestamp = datetime.now(timezone.utc).isoformat()
                staged = (Path(os.environ["CAPTURE"]) / "game.log").read_text()
                _, _, tail = staged.partition("Attack move armed for 4 squads\\n")
                with (Path(os.environ["FIREFIGHT_OUT"]) / "game.log").open("a") as log:
                    print(f"{timestamp} INFO aetherfall::show: {volley}", file=log)
                    log.write(tail)
            if step == "drag:1:0:0:0.2":
                print(datetime.now(timezone.utc).isoformat(), file=trace)
"""

PYTHON_310_XINPUT = """
    import datetime
    import runpy
    import sys

    class Python310Datetime(datetime.datetime):
        @classmethod
        def fromisoformat(cls, value):
            # Reproduce the Xlib venv's rejection of UTC Z on newer Python.
            if value.endswith("Z"):
                raise ValueError(f"Invalid isoformat string: {value!r}")
            return super().fromisoformat(value)

    datetime.datetime = Python310Datetime
    sys.argv.pop(0)
    runpy.run_path(sys.argv[0], run_name="__main__")
"""

WAIT_FOR_LOG = """
    import os
    from pathlib import Path

    def wait_for_log(path, offset, pattern, timeout):
        if "Game ready" in pattern.pattern or "Battle shown" in pattern.pattern:
            assert timeout == 15
        elif "Sim 199:" in pattern.pattern:
            assert timeout == 20
        elif "SquadLost" in pattern.pattern:
            assert 0 < timeout <= 90
        else:
            assert "VolleyFired" in pattern.pattern
            assert 0 < timeout <= 15
            # Deliver the remaining events only once the real helper has armed.
            staged = (Path(os.environ["CAPTURE"]) / "game.log").read_bytes()
            with path.open("ab") as stream:
                stream.write(staged[stream.tell():])
        with path.open("rb") as log:
            log.seek(offset)
            while line := log.readline():
                if line.endswith(b"\\n") and pattern.search(line.decode()):
                    return log.tell()
        raise ValueError(f"waitlog timed out waiting for {pattern.pattern} in {path}")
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
        self.x11_calls = root / "x11-calls.txt"
        self.foreign_out = root / "other walk"
        factory = root / "fake factory"
        walker = factory / "integrations/roadside/walk"
        x11 = root / "fake x11"
        self.write_executable(walker / "walk.sh", WALKER)
        self.write_executable(walker / "python310_xinput.py", PYTHON_310_XINPUT)
        self.write_executable(walker / "x11_tools.py", f"print({str(x11)!r})")
        self.write_executable(walker / "steps.py", WAIT_FOR_LOG)
        self.write_executable(x11 / "capture.sh", X11_CAPTURE)
        self.write_executable(x11 / "xinput.py", X11_INPUT)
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
            "WALK_CHECK_X11": "0",
            "X11_CALLS": str(self.x11_calls),
            "VOLLEY_ON_RELEASE": "",
            "FAIL_REPLAY": "",
        }

    def write_executable(self, path, source):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(f"#!{sys.executable}\n" + textwrap.dedent(source))
        path.chmod(0o755)

    def write_messages(self, messages, *, timestamp="2026-12-12T00:00:00.000000Z"):
        # Match the coloured module separator in retained game.log captures.
        prefix = f"\x1b[2m{timestamp}\x1b[0m INFO aetherfall\x1b[2m:\x1b[0m "
        (self.capture / "game.log").write_text("".join(f"{prefix}{line}\n" for line in messages))

    def write_commands(self, commands):
        (self.capture / "firefight.log").write_text(
            "aetherfall-log 1 data=deadbeefdeadbeef\n(seed:1,scenario:())\n"
            + "\n".join(commands) + "\n"
        )

    def write_start_frame(self, name, size=(1280, 720), *, visible=True):
        frame = Image.new("RGB", size)
        if visible:
            ImageDraw.Draw(frame).rectangle((390, 240, 560, 420), fill=(14, 21, 17))
        frame.save(self.capture / name)

    def run_x11_walk(self, *args, frames=("battle-start.png",), **controls):
        return self.run_walk(
            *args, WALK_CHECK_LOG="1", WALK_CHECK_X11="1", START_FRAMES=json.dumps(frames), **controls,
        )

    def run_walk(self, *args, timeout=10, **controls):
        return subprocess.run(
            ["sh", str(SCRIPT), *args], env={**self.env, **controls},
            capture_output=True, text=True, timeout=timeout,
        )

    def stage_ping_capture(self, move_tick=235):
        first, move, hold, second = COMMANDS
        self.write_commands((first, move.replace("tick:396", f"tick:{move_tick}"), hold, second))
        incoming = FIRST_INCOMING.replace("255", str(move_tick + 20))
        self.write_messages((*OPENING_MESSAGES, PING_VOLLEY, incoming, PING, LOSS))
        (self.capture / "firefight-ping.png").write_bytes(b"offline ping capture\n")

    def stage_zoom_capture(self, *events, move_tick=232, loss=LOSS):
        first, move, hold, second = COMMANDS
        self.write_commands((first, move.replace("tick:396", f"tick:{move_tick}"), hold, second))
        self.write_messages((*OPENING_MESSAGES, FIRST_INCOMING, PING,
                             ZOOM_CONTACT.replace("334", "314"), *events, loss))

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
        result = self.run_walk("-T", "60", WALK_CHECK_LOG="1")
        self.assertEqual(0, result.returncode, result.stderr)
        args = json.loads(self.walk_call.read_text())
        self.assertEqual(
            ["-t", "firefight", "-c", str(self.tree), "-b", "target/playtest/aetherfall",
             "-S", "1280x720", "-r", "Game ready", "-f", "-i"],
            args[:12],
        )
        self.assertEqual(
            r"""
            resize:roadside:1280:720
            waitlog:(^|\x3a\S*\s)Game\sready$:15
            waitlog:(^|\x3a\S*\s)Battle\sframe\spresented\sat\s1280x720$:15 shot:start
            at:60:80 drag:1:1160:600:0.6
            waitlog:(^|\x3a\S*\s)Box\sselected\s4\ssquads$:15 shot:selected
            down:Control_L down:1
            waitlog:(^|\x3a\S*\s)Control\sgroup\s1\sstored\s4\ssquads$:5
            up:1 up:Control_L
            at:1030:140 drag:1:100:60:0.4
            waitlog:(^|\x3a\S*\s)Box\sselected\s0\ssquads$:15
            down:1
            waitlog:(^|\x3a\S*\s)Control\sgroup\s1\srecalled\s4\ssquads$:5 shot:recalled
            up:1 at:640:360 down:a
            waitlog:(^|\x3a\S*\s)Attack\smove\sarmed\sfor\s4\ssquads$:5 shot:attack_mode
            up:a
            drag:1:0:0:0.2 sleep:1 shot:advancing
            waitlog:Ping\x3a\sunder\sattack:45 shot:contact
            sleep:8 key:h:0.2 sleep:0.5 shot:holding
            waitlog:Sim\s[0-9]+\x3a\sSquadLost.*cause\x3a\sCombat:90
            sleep:24 shot:late
            """.split(),
            args[12].split(),
        )
        self.assertEqual(
            ["-T", "60", "--", "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--skip-menu", "--seat", "west", "--seed", "1", "--speed", "2",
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
                    r"waitlog:(^|\x3a\S*\s)Sim\s3[3-9][0-9]\x3a\sUnderAttack\s\{\sseat\x3a\sWest,:15",
                    "shot:contact",
                    "wait-zoom-volley", "shot:tracers",
                ]
                steps[steps.index("shot:holding") + 1] = "wait-zoom-loss"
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

    def test_recorded_zoom_contacts_and_first_wave_losses(self):
        # f030ceb87dea45e68833d29ea0bd9ff5, groups 9 and 10. The 200 m
        # run lost squad 6 before the next settled West hit at tick 388.
        (self.capture / "firefight-tracers.png").write_bytes(b"offline tracer capture\n")
        for zoom, move_tick, expected, sequence in (
            ("200", 108, "388", (
                ZOOM_CONTACT.replace("334", "321"),
                "Sim 323: VolleyFired { squad: SquadId(3), target: Squad(SquadId(6)) }",
                ZOOM_VOLLEY.replace("334", "326"),
                ZOOM_CONTACT.replace("334", "326"),
                "Sim 327: VolleyFired { squad: SquadId(1), target: Squad(SquadId(6)) }",
                "Sim 330: VolleyFired { squad: SquadId(2), target: Squad(SquadId(6)) }",
                "Sim 349: VolleyFired { squad: SquadId(1), target: Squad(SquadId(6)) }",
                LOSS.replace("455", "350"),
                ZOOM_CONTACT.replace("334", "388"),
                "Sim 454: VolleyFired { squad: SquadId(8), target: Squad(SquadId(3)) }",
                ZOOM_CONTACT.replace("334", "454"),
                "Sim 455: SquadLost { squad: SquadId(3), seat: West, cause: Combat }",
            )),
            ("1500", 104, "333", (
                ZOOM_CONTACT.replace("334", "316"),
                "Sim 318: VolleyFired { squad: SquadId(3), target: Squad(SquadId(6)) }",
                "Sim 326: VolleyFired { squad: SquadId(2), target: Squad(SquadId(6)) }",
                "Sim 333: VolleyFired { squad: SquadId(1), target: Squad(SquadId(6)) }",
                ZOOM_VOLLEY.replace("334", "333"),
                ZOOM_CONTACT.replace("334", "333"),
                "Sim 348: VolleyFired { squad: SquadId(2), target: Squad(SquadId(6)) }",
                LOSS.replace("455", "349"),
            )),
        ):
            with self.subTest(zoom=zoom):
                *events, loss = sequence
                self.stage_zoom_capture(*events, move_tick=move_tick, loss=loss)
                result = self.run_walk("--contact-zoom", zoom, WALK_CHECK_LOG="1",
                                       EXPECT_CONTACT_TICK=expected)
                self.assertEqual(0, result.returncode, result.stderr)
                out = self.out.parent / f"walk-firefight-{zoom}m"
                self.assertEqual(self.expected_replays(out), self.read_replays())
                self.replay_calls.unlink()

    def test_contact_zooms_require_post_look_incoming_fire_and_a_later_volley(self):
        (self.capture / "firefight-tracers.png").write_bytes(b"offline tracer capture\n")
        for zoom in ("200", "1500"):
            for events, missing in (
                ((ZOOM_CONTACT.replace("334", "320"), ZOOM_VOLLEY,
                  ZOOM_VOLLEY.replace("334", "374")), "UnderAttack"),
                ((ZOOM_CONTACT.replace("334", "326"), ZOOM_CONTACT.replace("334", "329"),
                  ZOOM_VOLLEY), "UnderAttack"),
                ((ZOOM_CONTACT.replace("West", "East"), ZOOM_VOLLEY.replace("334", "374")),
                 "UnderAttack"),
                ((ZOOM_CONTACT.replace("334", "400"), ZOOM_VOLLEY.replace("334", "454")),
                 "UnderAttack"),
                ((ZOOM_VOLLEY, ZOOM_CONTACT), "VolleyFired"),
                ((ZOOM_CONTACT, ZOOM_VOLLEY.replace("334", "333"), ZOOM_VOLLEY), "VolleyFired"),
            ):
                with self.subTest(zoom=zoom, missing=missing, events=events):
                    self.stage_zoom_capture(*events)
                    result = self.run_walk("--contact-zoom", zoom, WALK_CHECK_LOG="1")
                    self.assertEqual(1, result.returncode, result.stderr)
                    self.assertIn("stub waitlog could not match" if missing == "UnderAttack"
                                  else "waitlog timed out", result.stderr)
                    self.assertIn(missing, result.stderr)
                    self.assertFalse(self.replay_calls.exists())

    def test_zoom_requires_contact_after_ping_and_before_the_second_wave(self):
        (self.capture / "firefight-tracers.png").write_bytes(b"offline tracer capture\n")
        self.stage_zoom_capture()
        self.write_messages((*OPENING_MESSAGES, ZOOM_CONTACT, PING,
                             ZOOM_CONTACT.replace("334", "901"),
                             ZOOM_VOLLEY.replace("334", "910"), LOSS.replace("455", "920")))
        result = self.run_walk("--contact-zoom", "200", WALK_CHECK_LOG="1")
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("stub waitlog could not match", result.stderr)
        self.assertIn("UnderAttack", result.stderr)
        self.assertFalse(self.replay_calls.exists())

    def test_zoom_rejects_stale_or_second_wave_evidence(self):
        (self.capture / "firefight-tracers.png").write_bytes(b"offline tracer capture\n")
        contact = ZOOM_CONTACT.replace("334", "388")
        volley = ZOOM_VOLLEY.replace("334", "454")
        for events, during, loss_tick, missing in (
            ((volley,), 1, 455, "VolleyFired"),
            ((volley, ZOOM_VOLLEY.replace("334", "900")), 1, 901, "VolleyFired"),
            ((ZOOM_VOLLEY.replace("334", "901"),), 0, 902, "VolleyFired"),
            ((volley,), 0, 454, "SquadLost"),
            ((volley,), 0, 900, "SquadLost"),
            ((volley,), 0, 901, "SquadLost"),
        ):
            with self.subTest(during=during, loss_tick=loss_tick, missing=missing):
                self.stage_zoom_capture(contact, *events, loss=LOSS.replace("455", str(loss_tick)))
                result = self.run_walk("--contact-zoom", "200", WALK_CHECK_LOG="1",
                                       DURING_CONTACT=str(during))
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn(missing, result.stderr)
                self.assertFalse(self.replay_calls.exists())

    def test_zoom_volley_wait_tracks_contact_across_both_missed_windows(self):
        (self.capture / "firefight-tracers.png").write_bytes(b"offline tracer capture\n")
        for zoom, early, delayed in (("200", 361, 451), ("1500", 355, 446)):
            tag = f"firefight-{zoom}m"
            out = self.out.parent / f"walk-{tag}"
            contact = ZOOM_CONTACT.replace("334", "337")
            first = ZOOM_VOLLEY.replace("334", str(early))
            later = ZOOM_VOLLEY.replace("334", str(delayed))
            for during, events, success in (
                (0, (first,), True),
                (1, (first, later), True),
                (1, (first,), False),
                (0, (), False),
            ):
                with self.subTest(zoom=zoom, during=during, events=events):
                    self.stage_zoom_capture(contact, *events)
                    result = self.run_walk("--contact-zoom", zoom, WALK_CHECK_LOG="1",
                                           DURING_CONTACT=str(during))
                    self.assertTrue((out / f"{tag}-contact.png").exists())
                    self.assertEqual(success, (out / f"{tag}-tracers.png").exists())
                    if success:
                        self.assertEqual(0, result.returncode, result.stderr)
                        self.assertEqual(self.expected_replays(out), self.read_replays())
                        self.replay_calls.unlink()
                    else:
                        self.assertEqual(1, result.returncode, result.stderr)
                        self.assertIn("waitlog timed out", result.stderr)
                        self.assertFalse(self.replay_calls.exists())

    def test_zoom_loss_must_follow_the_fresh_volley(self):
        self.write_start_frame("battle-start.png")
        (self.capture / "firefight-tracers.png").write_bytes(b"offline tracer capture\n")
        self.stage_zoom_capture()
        self.write_messages((*OPENING_MESSAGES, FIRST_INCOMING, PING, ZOOM_CONTACT,
                             LOSS.replace("455", "355"), ZOOM_VOLLEY.replace("334", "451")))
        result = self.run_x11_walk("--contact-zoom", "200")
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("waitlog timed out", result.stderr)
        self.assertIn("SquadLost", result.stderr)
        self.assertFalse(self.replay_calls.exists())

    def test_contact_zoom_requires_attack_move_before_the_look(self):
        (self.capture / "firefight-tracers.png").write_bytes(b"offline capture\n")
        result = self.run_walk("--contact-zoom", "200")  # The stand-in orders at tick 396.
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("attack-move must be stamped by the contact look at tick 320", result.stderr)
        self.assertFalse(self.replay_calls.exists())

    def test_contact_move_at_tick_320_passes_but_tick_321_fails(self):
        (self.capture / "firefight-tracers.png").write_bytes(b"offline capture\n")
        for zoom in ("200", "1500"):
            with self.subTest(zoom=zoom):
                self.stage_zoom_capture(ZOOM_CONTACT, ZOOM_VOLLEY.replace("334", "374"), move_tick=320)
                result = self.run_walk("--contact-zoom", zoom, WALK_CHECK_LOG="1")
                self.assertEqual(0, result.returncode, result.stderr)
                self.replay_calls.unlink()
                self.stage_zoom_capture(ZOOM_CONTACT, ZOOM_VOLLEY.replace("334", "374"), move_tick=321)
                self.assert_rejected_before_replay("attack-move must be stamped by the contact look at tick 320",
                                                   "--contact-zoom", zoom)

    def test_recalled_squads_attacking_an_enemy_after_the_look_fail(self):
        (self.capture / "firefight-tracers.png").write_bytes(b"offline capture\n")
        self.stage_zoom_capture(ZOOM_CONTACT, ZOOM_VOLLEY.replace("334", "374"))
        first, _, hold, second = COMMANDS
        self.write_commands((first, "(tick:365,seat:West,action:Attack(squads:[1,2,3,4],target:Squad(6)))",
                             hold, second))
        self.assert_rejected_before_replay("expected West deck-centre attack-move then Hold",
                                           "--contact-zoom", "1500")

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

        result = self.run_walk("--offscreen-ping", "-T", "60", WALK_CHECK_LOG="1")
        self.assertEqual(0, result.returncode, result.stderr)
        args = json.loads(self.walk_call.read_text())
        self.assertEqual("firefight-ping", args[1])
        self.assertEqual(default_args[2:12], args[2:12])
        steps = default_args[12].split()
        order = steps.index("drag:1:0:0:0.2")
        contact = steps.index("shot:contact")
        steps[order:contact + 1] = [
            "wait-ping-volley", steps[order],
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

    def test_offscreen_ping_accepts_utc_z_volley_between_recall_and_arm(self):
        self.stage_ping_capture()
        self.write_start_frame("battle-start.png")
        self.write_messages((*BOOT_MESSAGES, *SELECTION_MESSAGES, PING_VOLLEY, ARMED,
                             FIRST_INCOMING, PING, LOSS),
                            timestamp="2026-12-14T07:19:04.449717Z")
        result = self.run_x11_walk("--offscreen-ping")
        self.assertEqual(0, result.returncode, result.stderr)
        trace = self.x11_calls.read_text().splitlines()
        self.assertLess(trace.index("up:a"), trace.index("drag:1:0:0:0.2"))
        self.assertEqual(self.expected_replays(self.ping_out), self.read_replays())

    def test_offscreen_ping_paces_click_from_volley_after_arming(self):
        self.stage_ping_capture()
        self.write_start_frame("battle-start.png")
        self.write_messages((*OPENING_MESSAGES, FIRST_INCOMING, PING, LOSS))
        result = self.run_x11_walk("--offscreen-ping", VOLLEY_ON_RELEASE=PING_VOLLEY)
        self.assertEqual(0, result.returncode, result.stderr)
        trace = self.x11_calls.read_text().splitlines()
        clicked = datetime.fromisoformat(trace[trace.index("drag:1:0:0:0.2") + 1])
        log = (self.ping_out / "game.log").read_text().splitlines()
        fired = datetime.fromisoformat(next(line for line in log if line.endswith(PING_VOLLEY)).split()[0])
        self.assertGreaterEqual((clicked - fired).total_seconds(), 1.55)
        self.assertEqual(self.expected_replays(self.ping_out), self.read_replays())

    def test_offscreen_ping_stops_before_click_without_tick_199_volley(self):
        self.stage_ping_capture()
        self.write_start_frame("battle-start.png")
        self.write_messages((*OPENING_MESSAGES, PING_VOLLEY.replace("199", "198"), FIRST_INCOMING, PING, LOSS))
        result = self.run_x11_walk("--offscreen-ping")
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("tick-199 ping volley", result.stderr)
        trace = self.x11_calls.read_text().splitlines()
        self.assertIn("up:a", trace)
        self.assertNotIn("drag:1:0:0:0.2", trace)
        self.assertFalse((self.ping_out / "firefight-ping-ping.png").exists())
        self.assertFalse(self.replay_calls.exists())

    def test_offscreen_ping_stops_before_click_with_malformed_volley_timestamp(self):
        self.stage_ping_capture()
        self.write_start_frame("battle-start.png")
        self.write_messages((*OPENING_MESSAGES, PING_VOLLEY, FIRST_INCOMING, PING, LOSS),
                            timestamp="2026-12-14Z")
        result = self.run_x11_walk("--offscreen-ping")
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("tick-199 ping volley: Invalid isoformat string", result.stderr)
        trace = self.x11_calls.read_text().splitlines()
        self.assertIn("up:a", trace)
        self.assertNotIn("drag:1:0:0:0.2", trace)
        self.assertFalse(self.replay_calls.exists())

    def test_offscreen_ping_accepts_hud_log_before_sim_log_in_the_same_frame(self):
        self.stage_ping_capture()
        self.write_messages((*OPENING_MESSAGES, PING, FIRST_INCOMING, LOSS))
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
                self.write_messages((*OPENING_MESSAGES, *incoming, PING, LOSS))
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
        for marker, name in ((QUIT, "quit shortcut"), (READY, "ready"), (FIRST_VOLLEY, "volley"),
                             (PING, "under-attack ping"), (LOSS, "combat loss")):
            with self.subTest(marker=name):
                self.write_messages(line for line in MESSAGES if line != marker)
                self.assert_rejected_before_replay(name)

    def test_rejects_wrong_selection_progression(self):
        for selection in (
            SELECTION_MESSAGES[:4],  # only the initial selection, store and clear
            ("Box selected 0 squads", "Box selected 4 squads", "Selected 4 squads"),
            ("Box selected 4 squads", "Box selected 0 squads", "Selected 3 squads"),
            ("Box selected 4 squads", "Box selected 0 squads", "Box selected 4 squads", "Selected 4 squads"),
        ):
            with self.subTest(selection=selection):
                self.write_messages((*BOOT_MESSAGES, *selection, ARMED, PING, LOSS))
                self.assert_rejected_before_replay("box select 4, group 1 store 4, clear to 0, recall 4")

    def test_start_capture_waits_for_a_presented_battle_frame(self):
        # The retained standard failure entered Match long before a useful frame.
        (self.capture / "frames.csv").write_text(FRAME_TRACE.replace("1,0.07,2,2", "1,0.2716,10,2\n2,2.0661,20,2"))
        without_presentation = tuple(line for line in MESSAGES if line != PRESENTED)
        for messages in (
            without_presentation,
            (PRESENTED, *without_presentation),
            (*without_presentation, PRESENTED.replace("1280x720", "720x400")),
        ):
            with self.subTest(messages=messages):
                self.write_messages(messages)
                result = self.run_walk(WALK_CHECK_LOG="1")
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn(r"stub waitlog could not match waitlog:(^|\x3a\S*\s)Battle\sframe", result.stderr)
                self.assertFalse((self.out / "firefight-start.png").exists())
                self.assertFalse((self.out / "firefight-selected.png").exists())
                self.assertFalse(self.replay_calls.exists())
        self.write_messages(MESSAGES)
        result = self.run_walk(WALK_CHECK_LOG="1")
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertTrue((self.out / "firefight-start.png").exists())
        self.assertTrue((self.out / "firefight-selected.png").exists())
        self.assertEqual(self.expected_replays(), self.read_replays())

    def test_start_capture_requires_release_even_if_presented_first(self):
        for marker in ("Battle shown after many ms", EXPIRED):
            with self.subTest(marker=marker):
                self.write_messages(marker if line == SHOWN else line for line in MESSAGES)
                result = self.run_x11_walk()
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("9 frames per second" if marker == EXPIRED else "Battle shown", result.stderr)
                self.assertFalse((self.out / "firefight-start.png").exists())
                self.assertFalse(self.replay_calls.exists())

    def test_release_can_precede_presentation(self):
        self.write_start_frame("battle-start.png")
        swapped = {PRESENTED: SHOWN, SHOWN: PRESENTED}
        self.write_messages(swapped.get(line, line) for line in MESSAGES)
        result = self.run_x11_walk()
        self.assertEqual(0, result.returncode, result.stderr)

    def test_limit_warning_fails_even_with_a_release_marker(self):
        self.write_messages((*MESSAGES, EXPIRED))
        self.assert_rejected_before_replay("9 frames per second")

    def test_limit_warning_preserves_walker_failure(self):
        self.write_messages((*MESSAGES, EXPIRED))
        result = self.run_walk(WALK_STATUS="37")
        self.assertEqual(37, result.returncode, result.stderr)
        self.assertIn("9 frames per second", result.stderr)
        self.assertFalse(self.replay_calls.exists())

    def test_start_capture_and_drag_wait_for_visible_pixels_at_the_target_size(self):
        frames = ("wrong-size.png", "black-start.png", "battle-start.png")
        self.write_start_frame(frames[0], (1279, 720))
        self.write_start_frame(frames[1], visible=False)
        self.write_start_frame(frames[2])
        result = self.run_x11_walk(frames=frames)
        self.assertEqual(0, result.returncode, result.stderr)
        start = (self.out / "firefight-start.png").read_bytes()
        self.assertEqual((self.capture / frames[-1]).read_bytes(), start)
        trace = self.x11_calls.read_text().splitlines()
        drag_at = trace.index("drag:1:1160:600:0.6")
        self.assertEqual([f"capture {frame}" for frame in frames],
                         [step for step in trace[:drag_at] if step.startswith("capture ")])
        self.assertEqual(self.expected_replays(), self.read_replays())

    def test_start_capture_times_out_without_a_visible_frame(self):
        self.write_start_frame("black-start.png", visible=False)
        result = self.run_x11_walk(frames=("black-start.png",), timeout=24)
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("no visible 1280x720 battle frame within 15 s", result.stderr)
        trace = self.x11_calls.read_text().splitlines()
        self.assertIn("capture black-start.png", trace)
        self.assertNotIn("drag:1:1160:600:0.6", trace)
        self.assertFalse((self.out / "firefight-start.png").exists())
        self.assertFalse(self.replay_calls.exists())

    def test_every_variant_requires_fresh_group_storage_and_recall(self):
        (self.capture / "firefight-tracers.png").write_bytes(b"offline capture\n")
        for variant in ((), ("--contact-zoom", "200"), ("--contact-zoom", "1500"), ("--offscreen-ping",)):
            if variant[:1] == ("--contact-zoom",):
                self.stage_zoom_capture(ZOOM_CONTACT, ZOOM_VOLLEY.replace("334", "374"))
            elif variant:
                self.stage_ping_capture()
            else:
                self.write_messages(MESSAGES)
            path = self.capture / "game.log"
            valid = path.read_text().splitlines(keepends=True)
            for marker, action, preceding in ((STORED, "stored", "Box selected 4 squads"),
                                              (RECALLED, "recalled", "Box selected 0 squads")):
                line = next(line for line in valid if line.rstrip().endswith(marker))
                earlier = next(index for index, line in enumerate(valid) if line.rstrip().endswith(preceding))
                for case, messages in (
                    ("missing", [entry for entry in valid if entry != line]),
                    ("stale", valid[:earlier] + [line] + [entry for entry in valid[earlier:] if entry != line]),
                    ("wrong slot", [entry.replace(marker, marker.replace("group 1", "group 2")) for entry in valid]),
                    ("wrong count", [entry.replace(marker, marker.replace("4 squads", "0 squads")) for entry in valid]),
                ):
                    with self.subTest(variant=variant, action=action, case=case):
                        path.write_text("".join(messages))
                        result = self.run_walk(*variant, WALK_CHECK_LOG="1")
                        self.assertEqual(1, result.returncode, result.stderr)
                        self.assertIn("stub waitlog could not match", result.stderr)
                        self.assertIn(rf"Control\sgroup\s1\s{action}\s4\ssquads", result.stderr)
                        self.assertFalse(self.replay_calls.exists())
                with self.subTest(variant=variant, action=action, case="stale and fresh"):
                    path.write_text("".join(valid[:earlier] + [line] + valid[earlier:]))
                    self.assert_rejected_before_replay("box select 4, group 1 store 4, clear to 0, recall 4",
                                                       *variant)

    def test_attack_mode_capture_and_order_require_the_arm_acknowledgement(self):
        self.write_messages(line for line in MESSAGES if line != ARMED)
        result = self.run_walk(WALK_CHECK_LOG="1")
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn(r"Attack\smove\sarmed\sfor\s4\ssquads", result.stderr)
        self.assertTrue((self.out / "firefight-recalled.png").exists())
        self.assertFalse((self.out / "firefight-attack_mode.png").exists())
        self.assertFalse((self.out / "firefight-advancing.png").exists())
        self.assertFalse(self.replay_calls.exists())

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

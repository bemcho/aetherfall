"""Exercise the Rock City shell driver with an offline walker stub."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest

from PIL import Image, ImageDraw

from test_check_rock_preview import write_preview_frames


SCRIPT = Path(__file__).with_name("walk_rock_preview.sh").resolve()
WARMUP_SHOTS = ("home-warmup-early", "home-warmup-later")
STARTUP_SHOTS = (*WARMUP_SHOTS, "home-start", "home-start-later")
PAUSE_SAMPLES = ("home-pause", "home-pause-later", "home-resumed")
INCOMPLETE_SHOTS = (
    ("black", "black frame"),
    ("hud-only", "Table missing"),
    ("buildings-without-deck", "Table missing"),
    ("sky-without-deck", "Table missing"),
)
LIGHT_MESSAGES = ("Home light dawn", "Home light night", "Home light original")
LIGHT_SHOTS = ("home-light-dawn", "home-light-night", "home-light-original")
NIGHT_BEFORE_BATTLE = "home-light-night-before-battle"
BOX_SELECTED = "Box selected 4 squads"
BATTLE_SELECTED = "battle-1-selected"
PREVIEW_MESSAGES = (
    "Home sky disabled",
    "Home sky enabled",
    "Home overview opened",
    "Home overview closed",
    "Science Bench opened",
    "Science Bench advanced",
    "Science Bench closed",
)
FIRST_SHOWN = "Battle shown after 432 ms"
RETURN_SHOWN = "Battle shown after 0 ms"
REWARM = "New Rock City shown: 206 parts"
OVERVIEW_CLOSED = "Home overview closed"
HELD = "Home speed: paused"
RUNNING = "Home speed: 1x"
# The clock's day the walk waits for, and F5's a day later. The printed log sequence lists neither.
CLOCK_DAY = (
    "Home 420: BenchDay { bench: BenchId(0), project: ProjectId(2) }",
    "Home 420: BenchDay { bench: BenchId(1), project: ProjectId(1) }",
)
F5_DAY = tuple(line.replace("420", "660") for line in CLOCK_DAY)
CLOCK_DAY_WAIT = r"waitlog:(?:^|:\s)Home\s[0-9]+\x3a\sBenchDay\s\{\sbench\x3a\sBenchId\(1\),:90"
# A return re-warms the city under a cover and logs Home ready once, when
# the cover clears.
HOME_RETURN_WAITS = [
    r"waitlog:(?:^|:\s)New\sRock\sCity\sshown:\s206\sparts$:30",
    r"waitlog:Home\sready:30",
]
MARKERS = (
    "Agent playtest quit shortcut: F12", REWARM, "Home ready", HELD, RUNNING, HELD, *LIGHT_MESSAGES,
    "Home sky disabled", "Home sky enabled", "Home overview opened", OVERVIEW_CLOSED,
    RUNNING, *CLOCK_DAY, HELD,
    "Science Bench opened", RUNNING, "Science Bench advanced", *F5_DAY, HELD, "Science Bench closed",
    "Home light dawn", "Home light night",
    "Game ready", FIRST_SHOWN, BOX_SELECTED, REWARM, "Home ready",
    RETURN_SHOWN, "Game ready", REWARM, "Home ready",
    "Science Bench opened", "Science Bench closed",
)
SEQUENCE = tuple(line for line in MARKERS if line not in (*CLOCK_DAY, *F5_DAY))
SHOTS = (
    *STARTUP_SHOTS, *PAUSE_SAMPLES, *LIGHT_SHOTS, "sky-off", "sky-on", "home-overview",
    "bench-open", "bench-progress", "home-closed", NIGHT_BEFORE_BATTLE, "battle-1",
    BATTLE_SELECTED, "home-return-1", "battle-2", "home-return-2", "bench-return",
    "vista-start", "vista-wide", "vista-low", "vista-orbit",
)
# Shots the walk takes as a burst: the shot and two captures half a second apart.
BURST_SHOTS = (
    "home-start", "home-start-later", "home-pause", "home-pause-later", "home-resumed",
    "home-light-original", "home-light-night", NIGHT_BEFORE_BATTLE, "sky-off", "sky-on",
    "bench-open", "bench-progress", "home-closed", "home-return-1", "home-return-2",
    "bench-return", "vista-start",
)
SETTLE_SHOTS = tuple(f"{shot}-settle-{number}" for shot in BURST_SHOTS for number in (1, 2))
XSETTINGS_WARNING = (
    "2026-12-13T10:00:00Z  WARN winit::x11::xdisplay: error setting XSETTINGS"
)
HOME_FONTS = (
    'Font audit run entity=1v0 line=0 run=0 face="Space Grotesk" weight=600 index=0',
    'Font audit run entity=2v0 line=0 run=0 face="Inter" weight=400 index=0',
    'Font audit run entity=3v0 line=0 run=0 face="Inter" weight=500 index=0',
    'Font audit run entity=4v0 line=0 run=0 face="IBM Plex Mono" weight=500 index=0',
)
BATTLE_FONT = 'Font audit run entity=5v0 line=0 run=0 face="IBM Plex Mono" weight=500 index=0'

STUB = r"""
    import json
    import os
    from pathlib import Path
    import re
    import shutil
    import sys

    args = sys.argv[1:]
    fixture_path = Path(os.environ["ROCK_PREVIEW_FIXTURE"])
    fixture = json.loads(fixture_path.read_text())
    fixture_path.with_name("args.json").write_text(json.dumps(args))
    tag = args[args.index("-t") + 1]
    tree = Path(args[args.index("-c") + 1])
    out = Path(os.environ["ROADSIDE_WALK_OUT"] or tree / "target/playtest" / f"walk-{tag}")
    out.mkdir(parents=True, exist_ok=True)
    log = fixture["log"]
    (out / "game.log").write_text("\n".join(log) + "\n")
    if os.environ.get("AF_FONT_AUDIT") != "1":
        sys.exit("stub expected AF_FONT_AUDIT=1")
    if (out / "data/aetherfall/settings.txt").read_text() != (
            "game.gfx_aa = smaa\ngame.gardens = off\ngame.clouds = off\ngame.tooltips = off\ngame.next_step = off\n"):
        sys.exit("stub expected SMAA stored")
    if fixture["status"]:
        sys.exit(fixture["status"])

    remaining = iter(log)
    for step in args[args.index("-i") + 1].split():
        if step.startswith("waitlog:"):
            pattern, _ = step[len("waitlog:"):].rsplit(":", 1)
            if not any(re.search(pattern, line) for line in remaining):
                sys.exit(f"stub waitlog missed {pattern}")
        elif step.startswith("shot:"):
            name = step[len("shot:"):]
            path = out / f"{tag}-{name}.png"
            if name != fixture["missing"]:
                if name == fixture["empty"]:
                    path.write_bytes(b"")
                else:
                    # A settle capture shows what its burst's first shot shows.
                    base = re.sub(r"-settle-[0-9]+$", "", name)
                    source = fixture["copies"].get(name, fixture["copies"].get(base, base))
                    shutil.copyfile(Path(fixture["frames"]) / f"{tag}-{source}.png", path)
"""


class RockPreviewWalkTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        scratch = tempfile.TemporaryDirectory()
        cls.addClassCleanup(scratch.cleanup)
        cls.frames = Path(scratch.name) / "frames"
        write_preview_frames(cls.frames)
        shutil.copyfile(cls.frames / "rock-preview-battle-1.png", cls.frames / f"rock-preview-{BATTLE_SELECTED}.png")
        startup_path = cls.frames / "rock-preview-home-start.png"
        with Image.open(startup_path) as startup:
            ImageDraw.Draw(startup).rectangle((182, 586, 1023, 670), fill=(58, 55, 53))
            startup.save(cls.frames / "rock-preview-district-block.png")
        for shot in WARMUP_SHOTS:
            shutil.copyfile(startup_path, cls.frames / f"rock-preview-{shot}.png")
        for settle in SETTLE_SHOTS:
            base = settle.rsplit("-settle-", 1)[0]
            shutil.copyfile(cls.frames / f"rock-preview-{base}.png", cls.frames / f"rock-preview-{settle}.png")
        # Island pixels still moving: shadows and lighting of a Home that has just returned.
        with Image.open(cls.frames / "rock-preview-home-return-2.png") as moving:
            ImageDraw.Draw(moving).rectangle((400, 150, 700, 300), fill=(240, 240, 240))
            moving.save(cls.frames / "rock-preview-return-still-moving.png")
        (cls.frames / "rock-preview-truncated.png").write_bytes(startup_path.read_bytes()[:-32])
        Image.new("RGB", (1280, 719)).save(cls.frames / "rock-preview-wrong-size.png")
        Image.new("RGB", (1280, 720)).save(cls.frames / "rock-preview-wrong-format.png", "JPEG")
        Image.new("RGB", (1280, 720)).save(cls.frames / "rock-preview-black.png")

        hud = Image.new("RGB", (1280, 720), (13, 13, 18))
        draw = ImageDraw.Draw(hud)
        draw.rectangle((16, 16, 398, 42), fill=(39, 48, 59))
        draw.line(((180, 408), (294, 60), (985, 60), (1100, 408), (180, 408)), fill="grey", width=5)
        draw.line(((640, 62), (640, 408)), fill="grey", width=5)
        buildings = ((322, 143), (509, 79), (745, 138), (399, 329), (607, 329))
        for x, y in buildings:
            draw.rectangle((x, y, x + 96, y + 22), fill=(39, 48, 59))
            draw.text((x + 5, y + 3), "Rock City", fill="cyan")
        hud.save(cls.frames / "rock-preview-hud-only.png")
        for x, y in buildings:
            draw.rectangle((x, y + 23, x + 96, y + 65), fill="grey")
        hud.save(cls.frames / "rock-preview-buildings-without-deck.png")
        sky = Image.new("RGB", hud.size, (68, 87, 108))
        ImageDraw.Draw(sky).rectangle((220, 100, 1050, 330), fill=(137, 148, 157))
        sky.save(cls.frames / "rock-preview-sky-without-deck.png")

        with Image.open(startup_path) as startup:
            ImageDraw.Draw(startup).rectangle((390, 240, 560, 420), fill=(94, 88, 82))
            startup.save(cls.frames / "rock-preview-rendered-mismatch.png")

    def run_walk(
        self, markers=MARKERS, *, home_audit=HOME_FONTS, extra_log=(),
        missing=None, empty=None, stale=None, status=0, copies=None,
    ):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            tree = root / "queue snapshot"
            walker = root / "stub factory/integrations/roadside/walk/walk.sh"
            walker.parent.mkdir(parents=True)
            walker.write_text(f"#!{sys.executable}\n" + textwrap.dedent(STUB))
            walker.chmod(0o755)
            fixture = root / "fixture.json"
            marker_lines = []
            for message in markers:
                if message == "Game ready":
                    target = "gt_playtest::plugin"
                elif message == "Home ready":
                    target = "aetherfall::home"
                else:
                    target = "aetherfall::home::preview"
                marker_lines.append(f"2026-12-13T10:00:01Z  INFO {target}: {message}")
            if "Game ready" in markers:
                first_match = markers.index("Game ready")
                marker_lines[first_match:first_match + 1] = [
                    *home_audit, marker_lines[first_match], BATTLE_FONT,
                ]
            fixture.write_text(json.dumps({
                "log": [XSETTINGS_WARNING, *marker_lines, *extra_log],
                "missing": missing, "empty": empty, "status": status,
                "frames": str(self.frames), "copies": copies or {},
            }))
            out = tree / "target/playtest/walk-rock-preview"
            if stale:
                out.mkdir(parents=True)
                old_shot = out / f"rock-preview-{stale}.png"
                shutil.copyfile(self.frames / old_shot.name, old_shot)
                os.utime(old_shot, (1, 1))
            if status:
                out.mkdir(parents=True, exist_ok=True)
                (out / "font-audit.txt").write_text("stale audit")
            env = {
                **os.environ,
                "DF_FACTORY": str(root / "stub factory"),
                "PWQ_TREE": str(tree),
                "AF_FONT_AUDIT": "0",
                "ROCK_PREVIEW_FIXTURE": str(fixture),
                "ROADSIDE_WALK_OUT": str(root / "other walk"),
            }
            result = subprocess.run(
                ["sh", str(SCRIPT)], env=env, capture_output=True, text=True, timeout=10,
            )
            args = json.loads(fixture.with_name("args.json").read_text())
            self.assertEqual(str(tree), args[args.index("-c") + 1])
            evidence = {path.name: path.stat().st_size for path in out.iterdir() if path.is_file()}
            if "font-audit.txt" in evidence:
                self.assertIn((out / "font-audit.txt").read_text(), result.stdout)
            self.assertFalse((root / "other walk").exists())
            return result, args, evidence

    def test_ordinary_startup_retains_settled_shots_and_quits_through_pause(self):
        result, args, evidence = self.run_walk(stale=BATTLE_SELECTED)
        self.assertEqual(0, result.returncode, result.stderr)
        steps = args[args.index("-i") + 1]
        self.assertEqual([
            "-t", "rock-preview", "-c", args[3],
            "-b", "target/playtest/aetherfall", "-S", "1280x720", "-r", "Home ready", "-F", "0", "-i", steps,
            "--", "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--rock-city",
        ], args)

        def light_step(message):
            pattern = message.replace(" ", r"\s")
            return ["key:F4:0.2", rf"waitlog:^\S+\s+INFO\s+\S+:\s{pattern}$:30"]

        def burst(shot):
            return [
                f"shot:{shot}", "sleep:0.5", f"shot:{shot}-settle-1", "sleep:0.5", f"shot:{shot}-settle-2",
            ]

        def take(shot):
            return burst(shot) if shot in BURST_SHOTS else [f"shot:{shot}"]

        hold = ["key:space:0.1", r"waitlog:(?:^|:\s)Home\sspeed:\spaused$:15"]
        resume = ["key:space:0.1", r"waitlog:(?:^|:\s)Home\sspeed:\s1x$:15"]
        expected = [
            r"waitlog:Home\sready:30", *hold, "sleep:1", "shot:home-warmup-early",
            "sleep:2", "shot:home-warmup-later", "sleep:2", *take("home-start"), "sleep:2", *take("home-start-later"),
            *resume, "key:Escape:0.2", "sleep:1", *take("home-pause"), "sleep:2", *take("home-pause-later"),
            "key:Escape:0.2", *hold, "sleep:1", *take("home-resumed"),
        ]
        for message, shot in zip(LIGHT_MESSAGES, LIGHT_SHOTS, strict=True):
            expected += [*light_step(message), "sleep:1", *take(shot)]
        for key, message, shot in zip(
            ("F6", "F6", "F7", "F7", "F8", "F5", "F8"), PREVIEW_MESSAGES,
            ("sky-off", "sky-on", "home-overview", None, "bench-open", "bench-progress", "home-closed"),
            strict=True,
        ):
            pattern = message.replace(" ", r"\s")
            if key == "F5":
                expected += resume
            expected += [f"key:{key}:0.2", rf"waitlog:(?:^|:\s){pattern}$:30"]
            if message == OVERVIEW_CLOSED:
                expected += [*resume, CLOCK_DAY_WAIT, *hold]
            if key == "F5":
                expected += hold
            if shot:
                expected += ["sleep:1", *take(shot)]
        expected += [
            *light_step("Home light dawn"), *light_step("Home light night"),
            "sleep:1", *take(NIGHT_BEFORE_BATTLE),
            "key:F9:0.2", r"waitlog:Game\sready:30", "resize:roadside:1280:720",
            r"waitlog:(?:^|:\s)Battle\sshown\safter\s[0-9]+\sms$:30", "sleep:1", "shot:battle-1",
            "at:60:80", "sleep:0.2", "drag:1:1160:600:0.6",
            r"waitlog:^\S+\s+INFO\s+\S+:\sBox\sselected\s4\ssquads$:15", "sleep:0.5", f"shot:{BATTLE_SELECTED}",
            "key:F9:0.2", *HOME_RETURN_WAITS, "sleep:1", *take("home-return-1"),
            "key:F9:0.2", *([r"waitlog:(?:^|:\s)(Game\sready|Battle\sshown\safter\s0\sms)$:30"] * 2),
            "sleep:1", "shot:battle-2",
            "key:F9:0.2", *HOME_RETURN_WAITS, "sleep:1", *take("home-return-2"),
            "key:F8:0.2", r"waitlog:(?:^|:\s)Science\sBench\sopened$:30", "sleep:1", *take("bench-return"),
            "key:F8:0.2", r"waitlog:(?:^|:\s)Science\sBench\sclosed$:30",
            "at:640:360", "sleep:0.5", *take("vista-start"), "scroll:-56", "sleep:1", "shot:vista-wide",
            "drag:3:0:-225:0.8", "sleep:0.6", "shot:vista-low",
            "at:640:360", "drag:3:280:0:0.8", "sleep:0.6", "shot:vista-orbit",
            "key:Escape:0.2", "sleep:0.5", "key:Up:0.2", "sleep:0.3", "key:Return:0.2", "sleep:0.5", "key:Right:0.2", "sleep:0.3", "key:Return:0.2",
        ]
        self.assertEqual(expected, steps.split())
        self.assertEqual(
            {"game.log", "font-audit.txt", *(f"rock-preview-{name}.png" for name in (*SHOTS, *SETTLE_SHOTS))},
            evidence.keys(),
        )
        self.assertTrue(all(size > 0 for size in evidence.values()))
        self.assertEqual(list(SEQUENCE), result.stdout.splitlines()[-len(SEQUENCE) - 1:-1])
        self.assertIn(
            "Rock City Bench clock: F5 gave every Bench its own day at tick 660, "
            "one day after the clock's at tick 420", result.stdout,
        )
        self.assertIn("Rock City pixels: F6 restores sky", result.stdout)
        self.assertIn("Rock City pixels: F9 restores Home 2", result.stdout)
        self.assertIn("Rock City pixels: F9 Bench 1 retains progress", result.stdout)
        self.assertIn("Rock City pixels: F9 Bench 2 retains progress", result.stdout)
        self.assertIn("Rock City startup font audit coverage=complete fallback=none-observed", result.stdout)
        self.assertIn('OBSERVED body face="Inter" weight=400 index=0 runs=1', result.stdout)
        self.assertIn('OBSERVED mono face="IBM Plex Mono" weight=500 index=0 runs=1', result.stdout)
        self.assertIn("completed two round trips and exited cleanly", result.stdout)

    def test_incomplete_warmup_recovers_and_retains_raw_captures(self):
        for source, status in INCOMPLETE_SHOTS:
            with self.subTest(source=source):
                result, _, evidence = self.run_walk(copies=dict.fromkeys(WARMUP_SHOTS, source))
                self.assertEqual(0, result.returncode, result.stderr)
                raw_size = (self.frames / f"rock-preview-{source}.png").stat().st_size
                for shot in WARMUP_SHOTS:
                    self.assertIn(f"{shot}: {status}", result.stdout)
                    self.assertEqual(raw_size, evidence[f"rock-preview-{shot}.png"])
                for shot in STARTUP_SHOTS[-2:]:
                    self.assertIn(f"{shot}: Table visible", result.stdout)
                self.assertIn("Rock City pixels: F4 reset", result.stdout)

    def test_partial_scene_at_one_second_keeps_complete_three_second_evidence(self):
        result, _, _ = self.run_walk(copies={"home-warmup-early": "sky-without-deck"})
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertIn("home-warmup-early: Table missing", result.stdout)
        for target in ("home-start", "home-light-original"):
            self.assertIn(f"Startup restoration (home-warmup-later -> {target})", result.stdout)

    def test_rejects_the_table_disappearing_during_warmup(self):
        result, _, _ = self.run_walk(copies={"home-warmup-later": "sky-without-deck"})
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("home-warmup-later: Table missing", result.stderr)

    def test_rejects_a_district_block_in_any_startup_frame(self):
        for shot in STARTUP_SHOTS:
            with self.subTest(shot=shot):
                result, _, _ = self.run_walk(copies={shot: "district-block"})
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn(f"{shot}: district block shown; the districts start hidden", result.stderr)
                self.assertNotIn("exited cleanly", result.stdout)

    def test_rejects_incomplete_scene_at_either_required_sample(self):
        for source, status in INCOMPLETE_SHOTS:
            for failed in (STARTUP_SHOTS[2:], STARTUP_SHOTS[-1:]):
                with self.subTest(source=source, failed=failed):
                    copies = dict.fromkeys((*WARMUP_SHOTS, *failed), source)
                    result, _, evidence = self.run_walk(copies=copies)
                    self.assertEqual(1, result.returncode, result.stderr)
                    self.assertIn(f"{failed[0]}: {status}; expected two rendered startup samples", result.stderr)
                    self.assertGreater(evidence[f"rock-preview-{failed[0]}.png"], 0)
                    self.assertNotIn("exited cleanly", result.stdout)

    def test_rendered_warmup_mismatch_is_not_discarded(self):
        for shot in WARMUP_SHOTS:
            with self.subTest(shot=shot):
                result, _, _ = self.run_walk(copies={shot: "rendered-mismatch"})
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn(f"{shot}: Table visible", result.stdout)
                self.assertIn(f"Startup restoration ({shot} -> home-start)", result.stderr)
                self.assertIn("expected 0% to 2%", result.stderr)

    def test_first_complete_frame_after_partial_scene_must_match(self):
        result, _, _ = self.run_walk(copies={
            "home-warmup-early": "sky-without-deck", "home-warmup-later": "rendered-mismatch",
        })
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("Startup restoration (home-warmup-later -> home-start)", result.stderr)
        self.assertIn("expected 0% to 2%", result.stderr)

    def test_rendered_startup_mismatch_still_fails_f4_reset(self):
        copies = dict.fromkeys(WARMUP_SHOTS, "black")
        copies.update(dict.fromkeys(STARTUP_SHOTS[-2:], "rendered-mismatch"))
        result, _, _ = self.run_walk(copies=copies)

        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("F4 reset (home-start -> home-light-original)", result.stderr)
        self.assertIn("expected 0% to 2%", result.stderr)

    def test_rejects_truncated_startup_png(self):
        for shot in STARTUP_SHOTS:
            with self.subTest(shot=shot):
                result, _, _ = self.run_walk(copies={shot: "truncated"})
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn(f"rock-preview-{shot}.png: cannot decode PNG", result.stderr)

    def test_absent_home_font_evidence_fails_after_existing_checks(self):
        result, _, evidence = self.run_walk(home_audit=())

        self.assertEqual(1, result.returncode, result.stderr)
        self.assertGreater(evidence["font-audit.txt"], 0)
        self.assertIn("Rock City pixels: F9 Bench 1 retains progress", result.stdout)
        self.assertIn("Rock City pixels: F9 Bench 2 retains progress", result.stdout)
        self.assertIn("coverage=absent fallback=unassessed", result.stdout)
        self.assertNotIn("exited cleanly", result.stdout)

    def test_missing_home_mono_fails_even_with_battle_mono(self):
        result, _, evidence = self.run_walk(home_audit=HOME_FONTS[:-1])

        self.assertEqual(1, result.returncode, result.stderr)
        self.assertGreater(evidence["font-audit.txt"], 0)
        self.assertIn("coverage=incomplete fallback=none-observed", result.stdout)
        self.assertIn('MISSING mono face="IBM Plex Mono" weight=500 index=0 runs=0', result.stdout)
        self.assertNotIn("exited cleanly", result.stdout)

    def test_fresh_duplicate_pixels_fail_the_walk_after_all_checkpoints(self):
        for shot, source, label in (
            ("sky-on", "sky-off", "F6 sky on"),
            ("bench-progress", "bench-open", "F5 Bench 1 progress"),
            ("bench-return", "bench-open", "F9 Bench 1 retains progress"),
            ("vista-orbit", "vista-low", "RMB changes heading"),
        ):
            with self.subTest(shot=shot):
                result, _, evidence = self.run_walk(copies={shot: source})
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertGreater(evidence["rock-preview-home-return-2.png"], 0)
                self.assertIn(f"Rock City pixels: {label}", result.stderr)
                self.assertNotIn("exited cleanly", result.stdout)

    def test_missing_and_reordered_preview_messages_fail_live_waits(self):
        overview = MARKERS.index("Home overview opened")
        cases = {
            "missing advance": tuple(message for message in MARKERS if message != "Science Bench advanced"),
            "close before open": (
                *MARKERS[:overview], MARKERS[overview + 1], MARKERS[overview], *MARKERS[overview + 2:],
            ),
        }
        for name, markers in cases.items():
            with self.subTest(name=name):
                result, _, evidence = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("stub waitlog missed", result.stderr)
                self.assertNotIn("rock-preview-battle-1.png", evidence)

    def test_bench_shots_wait_for_the_clocks_day_after_the_overview_closes(self):
        first = MARKERS.index(CLOCK_DAY[0])
        before, after = MARKERS[:first], MARKERS[first + 2:]
        cases = {
            "no day": (*before, *after),
            "only Bench 1's line": (*before, CLOCK_DAY[0], *after),
            "a day before the overview closed": (*before[:-2], *CLOCK_DAY, *before[-2:], *after),
        }
        for name, markers in cases.items():
            with self.subTest(name=name):
                result, _, evidence = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("stub waitlog missed", result.stderr)
                self.assertNotIn("rock-preview-battle-1.png", evidence)

    def test_bench_clock_faults_fail_the_walk(self):
        advanced = MARKERS.index("Science Bench advanced")
        last_close = len(MARKERS) - 1
        late_day = tuple(line.replace("420", "900") for line in CLOCK_DAY)
        cases = {
            "too slow": (*MARKERS[:last_close], *late_day, *MARKERS[last_close:]),
            "wrong number of bench days": (*MARKERS[:advanced + 1], *MARKERS[advanced + 3:]),
        }
        for message, markers in cases.items():
            with self.subTest(message=message):
                result, _, _ = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("Rock City Bench clock: ", result.stderr)
                self.assertIn(message, result.stderr)
                self.assertNotIn("exited cleanly", result.stdout)

    def test_a_day_after_the_last_close_passes_the_walk(self):
        late_day = tuple(line.replace("420", "900") for line in CLOCK_DAY)
        result, _, _ = self.run_walk((*MARKERS, *late_day))
        self.assertEqual(0, result.returncode, result.stderr)

    def test_return_can_log_game_ready_before_release(self):
        markers = list(MARKERS)
        index = markers.index(RETURN_SHOWN)
        markers[index:index + 2] = ["Game ready", RETURN_SHOWN]
        result, _, _ = self.run_walk(markers)
        self.assertEqual(0, result.returncode, result.stderr)

    def test_each_return_waits_for_the_ready_after_the_rewarm_before_f8(self):
        _, args, _ = self.run_walk()
        steps = args[args.index("-i") + 1].split()
        for shot in ("home-return-1", "home-return-2"):
            with self.subTest(shot=shot):
                end = steps.index(f"shot:{shot}")
                self.assertEqual(
                    ["key:F9:0.2", *HOME_RETURN_WAITS, "sleep:1"], steps[end - 4:end],
                )
        self.assertLess(steps.index("shot:home-return-2"), steps.index("key:F8:0.2", steps.index("shot:home-return-2")))

    def test_both_variants_of_the_second_entry_are_accepted_with_the_rewarm(self):
        second_entry = MARKERS.index(RETURN_SHOWN)
        variants = {
            "battle shown first": MARKERS,
            "game ready first": (
                *MARKERS[:second_entry], "Game ready", RETURN_SHOWN, *MARKERS[second_entry + 2:],
            ),
        }
        for name, markers in variants.items():
            with self.subTest(name=name):
                result, _, _ = self.run_walk(markers)
                self.assertEqual(0, result.returncode, result.stderr)
                self.assertEqual(
                    2, result.stdout.splitlines().count(REWARM) - 1,
                    "startup shows the city once; each return shows it again",
                )

    def test_a_return_without_the_rewarm_or_its_ready_fails(self):
        rewarms = [i for i, line in enumerate(MARKERS) if line == REWARM]
        startup, first_return, second_return = rewarms
        cases = {
            "ready without rewarm, first return": (first_return,),
            "ready without rewarm, second return": (second_return,),
            "no rewarm on either return": (first_return, second_return),
            "rewarm without ready, first return": (first_return + 1,),
            "rewarm without ready, second return": (second_return + 1,),
        }
        for name, dropped in cases.items():
            with self.subTest(name=name):
                markers = tuple(line for i, line in enumerate(MARKERS) if i not in dropped)
                result, _, _ = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertTrue(
                    "stub waitlog missed" in result.stderr
                    or "Unexpected Rock City preview log sequence" in result.stderr,
                    result.stderr,
                )
                self.assertNotIn("exited cleanly", result.stdout)

    def test_a_missing_startup_rewarm_or_an_extra_ready_fails_the_full_log(self):
        startup, first_return, second_return = [i for i, line in enumerate(MARKERS) if line == REWARM]
        cases = {
            "no startup rewarm": (*MARKERS[:startup], *MARKERS[startup + 1:]),
            "doubled ready after the rewarm, first return": (
                *MARKERS[:first_return + 2], "Home ready", *MARKERS[first_return + 2:],
            ),
            "doubled ready after the rewarm, second return": (
                *MARKERS[:second_return + 2], "Home ready", *MARKERS[second_return + 2:],
            ),
            "ready before the rewarm, first return": (
                *MARKERS[:first_return], "Home ready", *MARKERS[first_return:],
            ),
            "ready before the rewarm, second return": (
                *MARKERS[:second_return], "Home ready", *MARKERS[second_return:],
            ),
            "second rewarm on the second return": (
                *MARKERS[:second_return + 1], REWARM, *MARKERS[second_return + 1:],
            ),
            "rewarm after the last ready": (*MARKERS[:second_return + 2], REWARM, *MARKERS[second_return + 2:]),
        }
        for name, markers in cases.items():
            with self.subTest(name=name):
                result, _, _ = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("Unexpected Rock City preview log sequence", result.stderr)

    def test_battle_shots_wait_for_release(self):
        for marker, replacement, shot in (
            (FIRST_SHOWN, "Battle shown after many ms", "battle-1"),
            (RETURN_SHOWN, "Battle shown after 1 ms", "battle-2"),
            (RETURN_SHOWN, "", "battle-2"),
        ):
            with self.subTest(marker=marker, replacement=replacement):
                # The next F9 cannot happen while the first release wait is blocked.
                log = MARKERS[:MARKERS.index(RETURN_SHOWN)] if marker == FIRST_SHOWN else MARKERS
                markers = tuple(replacement if line == marker else line for line in log)
                result, _, evidence = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("stub waitlog missed", result.stderr)
                self.assertNotIn(f"rock-preview-{shot}.png", evidence)

    def test_duplicate_return_marker_cannot_replace_the_other(self):
        index = MARKERS.index(RETURN_SHOWN)
        for marker in ("Game ready", RETURN_SHOWN):
            with self.subTest(marker=marker):
                markers = (*MARKERS[:index], marker, marker, *MARKERS[index + 2:])
                result, _, _ = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("Unexpected Rock City preview log sequence", result.stderr)

    def test_limit_warning_fails_and_preserves_walker_failure(self):
        for status in (0, 37):
            with self.subTest(status=status):
                result, _, _ = self.run_walk(status=status, extra_log=("Battle loading cover expired after 3s",))
                self.assertEqual(status or 1, result.returncode, result.stderr)
                self.assertIn("9 frames per second", result.stderr)

    def test_selection_wait_requires_four_squads_after_first_battle_entry(self):
        selection = MARKERS.index(BOX_SELECTED)
        before, after = MARKERS[:selection], MARKERS[selection + 1:]
        cases = {
            "missing": (*before, *after),
            "wrong count": (*before, "Box selected 3 squads", *after),
            "lookalike": (*before, "Selected 4 squads", *after),
            "before first entry": (*before[:-1], BOX_SELECTED, before[-1], *after),
        }
        for name, markers in cases.items():
            with self.subTest(name=name):
                result, _, evidence = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn(r"stub waitlog missed ^\S+\s+INFO\s+\S+:\sBox\sselected\s4\ssquads$", result.stderr)
                self.assertIn("rock-preview-battle-1.png", evidence)
                self.assertNotIn(f"rock-preview-{BATTLE_SELECTED}.png", evidence)

    def test_full_log_rejects_extra_box_selections(self):
        second_entry = MARKERS.index("Game ready", MARKERS.index(BOX_SELECTED))
        for extra in (BOX_SELECTED, "Box selected 3 squads"):
            with self.subTest(extra=extra):
                markers = (*MARKERS[:second_entry + 1], extra, *MARKERS[second_entry + 1:])
                result, _, evidence = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("rock-preview-home-return-2.png", evidence)
                self.assertIn("Unexpected Rock City preview log sequence", result.stderr)

    def test_reset_requires_open_then_close_after_second_return(self):
        before_reset = MARKERS[:-2]
        opened, closed = MARKERS[-2:]
        cases = (((closed,), False), ((opened,), True), ((closed, opened), True))
        for reset_markers, captured in cases:
            with self.subTest(reset_markers=reset_markers):
                result, _, evidence = self.run_walk((*before_reset, *reset_markers))
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("stub waitlog missed", result.stderr)
                self.assertIn("rock-preview-home-return-2.png", evidence)
                self.assertEqual(captured, "rock-preview-bench-return.png" in evidence)

    def test_light_waits_require_each_new_exact_info_marker(self):
        # A previous night marker or a lookalike cannot satisfy the wait before battle.
        night_before_battle = MARKERS.index("Game ready") - 1
        warning = "2026-12-13T10:00:02Z  WARN aetherfall::preview: Home light night"
        cases = {
            "missing original": (MARKERS.index("Home light original"), (), (), "home-light-original"),
            "missing second night": (night_before_battle, (), (), NIGHT_BEFORE_BATTLE),
            "extra words": (night_before_battle, ("Home light night again",), (), NIGHT_BEFORE_BATTLE),
            "wrong level": (night_before_battle, (), (warning,), NIGHT_BEFORE_BATTLE),
        }
        for name, (index, replacement, extra_log, shot) in cases.items():
            with self.subTest(name=name):
                markers = (*MARKERS[:index], *replacement, *MARKERS[index + 1:])
                result, _, evidence = self.run_walk(markers, extra_log=extra_log)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("stub waitlog missed", result.stderr)
                self.assertNotIn(f"rock-preview-{shot}.png", evidence)
                self.assertNotIn("rock-preview-battle-1.png", evidence)

    def test_full_log_rejects_duplicate_switches_and_missing_quit_marker(self):
        first_night = MARKERS.index("Home light night")
        for markers in (
            MARKERS[1:],
            (*MARKERS[:first_night], "Home light night", *MARKERS[first_night:]),
            *(MARKERS + (message,) for message in (*LIGHT_MESSAGES, *PREVIEW_MESSAGES)),
        ):
            with self.subTest(markers=markers):
                result, _, _ = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("Unexpected Rock City preview log sequence", result.stderr)

    def test_rejects_render_and_shader_diagnostics_even_with_all_checkpoints(self):
        for line in (
            "2026-12-13T10:00:02Z ERROR bevy_render::render_resource: GPU pipeline invalid",
            "2026-12-13T10:00:02Z  WARN bevy_shader: Error processing shader table_clouds.wgsl",
            "2026-12-13T10:00:02Z  WARN bevy_render: Render pipeline creation failed",
            "wgpu error: Validation Error",
            "Render error: device lost",
        ):
            with self.subTest(line=line):
                result, _, _ = self.run_walk(extra_log=(line,))
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("Rock City preview game errors", result.stderr)
                self.assertIn(line, result.stderr)

    def test_rejects_missing_and_empty_shots(self):
        for shot in (*SHOTS, *SETTLE_SHOTS):
            for mode in ("missing", "empty"):
                with self.subTest(shot=shot, mode=mode):
                    result, _, _ = self.run_walk(**{mode: shot})
                    self.assertEqual(1, result.returncode, result.stderr)
                    self.assertIn("Missing Rock City preview screenshot", result.stderr)
                    self.assertIn(f"rock-preview-{shot}.png", result.stderr)

    def test_rejects_stale_shots_when_current_capture_is_missing(self):
        for shot in (
            *STARTUP_SHOTS, *PAUSE_SAMPLES, *LIGHT_SHOTS, NIGHT_BEFORE_BATTLE, "sky-off", BATTLE_SELECTED, "bench-return",
            "vista-start", "vista-wide", "vista-low", "vista-orbit",
            "home-return-2-settle-1", "home-return-2-settle-2",
        ):
            with self.subTest(shot=shot):
                result, _, evidence = self.run_walk(missing=shot, stale=shot)
                self.assertEqual(1, result.returncode, result.stderr)
                path = f"rock-preview-{shot}.png"
                self.assertGreater(evidence[path], 0)
                self.assertIn("Stale Rock City preview screenshot", result.stderr)
                self.assertIn(path, result.stderr)

    def test_rejects_pause_and_selected_samples_with_wrong_size_or_format(self):
        for shot in (*PAUSE_SAMPLES, BATTLE_SELECTED):
            for source in ("wrong-size", "wrong-format"):
                with self.subTest(shot=shot, source=source):
                    result, _, _ = self.run_walk(copies={shot: source})
                    self.assertEqual(1, result.returncode, result.stderr)
                    self.assertIn("Expected 1280x720 PNG", result.stderr)
                    self.assertIn(f"rock-preview-{shot}.png", result.stderr)

    def test_rejects_startup_samples_with_wrong_size_or_format(self):
        for shot in STARTUP_SHOTS:
            for source, diagnostic in (("wrong-size", "expected 1280x720 PNG"), ("wrong-format", "cannot decode PNG")):
                with self.subTest(shot=shot, source=source):
                    result, _, _ = self.run_walk(copies={shot: source})
                    self.assertEqual(1, result.returncode, result.stderr)
                    self.assertIn(f"rock-preview-{shot}.png: {diagnostic}", result.stderr)

    def test_a_return_that_settles_in_its_burst_passes_on_the_settled_frame(self):
        result, _, _ = self.run_walk(copies={
            "home-return-2": "return-still-moving", "home-return-2-settle-1": "home-return-2",
            "home-return-2-settle-2": "home-return-2",
        })
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertIn("Rock City pixels: F9 restores Home 2 (home-start -> home-return-2)", result.stdout)

    def test_a_return_that_never_settles_fails_naming_the_burst(self):
        result, _, _ = self.run_walk(copies={
            "home-return-2": "return-still-moving", "home-return-2-settle-1": "home-return-2",
            "home-return-2-settle-2": "return-still-moving",
        })
        self.assertEqual(1, result.returncode, result.stderr)
        self.assertIn("home-return-2 never settled: consecutive frames differ by", result.stderr)
        self.assertNotIn("exited cleanly", result.stdout)

    def test_propagates_walker_failure_and_retains_log(self):
        result, _, evidence = self.run_walk(status=37)
        self.assertEqual(37, result.returncode, result.stderr)
        self.assertGreater(evidence["game.log"], 0)
        self.assertNotIn("font-audit.txt", evidence)
        self.assertNotIn("exited cleanly", result.stdout)


if __name__ == "__main__":
    unittest.main()

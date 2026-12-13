"""Exercise the retained font adapter without a game binary or display."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
import unittest


SCRIPT = Path(__file__).with_name("walk_retained_fonts.sh").resolve()
SCENARIOS = (
    ["--scenario", "data/scenarios/skeleton.ron"],
    ["--skip-menu", "--scenario", "data/scenarios/sink_flood_and_fall.ron", "--speed", "8"],
)
READY = "Game ready"
F12 = "Agent playtest quit shortcut: F12"
SETTINGS = "Display settings: file=@settings@ mode=windowed size=1280x720 window=1280x720"
INTER = 'Font audit run entity=531v0 line=0 run=0 face="Inter" weight=400 index=0'
MONO = 'Font audit run entity=674v0 line=0 run=0 face="IBM Plex Mono" weight=500 index=0'
MESSAGES = (F12, "Font audit enabled", READY, SETTINGS, INTER, MONO)

STUB = r"""
    import json
    import os
    from pathlib import Path
    import sys

    args = sys.argv[1:]
    fixture_path = Path(os.environ["RETAINED_WALK_FIXTURE"])
    fixture = json.loads(fixture_path.read_text())
    tag = args[args.index("-t") + 1]
    tree = Path(args[args.index("-c") + 1])
    out = Path(os.environ["ROADSIDE_WALK_OUT"] or tree / "target/playtest" / f"walk-{tag}")
    keys = (
        "AF_FONT_AUDIT", "BEVY_ASSET_ROOT", "ROADSIDE_WALK_OUT", "XDG_DATA_HOME", "XDG_CONFIG_HOME",
    )
    with fixture_path.with_name("calls.jsonl").open("a") as calls:
        calls.write(json.dumps({
            "args": args, "env": {key: os.environ.get(key) for key in keys},
            "out": str(out), "fresh": out.is_dir() and not any(out.iterdir()),
        }) + "\n")

    scenario = Path(args[args.index("--scenario") + 1]).stem
    case = {**fixture["default"], **fixture["overrides"].get(scenario, {})}
    settings = Path(os.environ["XDG_DATA_HOME"]) / "aetherfall/settings.txt"
    settings.parent.mkdir(parents=True, exist_ok=True)
    settings.write_text("walk settings")
    Path(os.environ["XDG_CONFIG_HOME"]).mkdir(parents=True, exist_ok=True)
    if not case.get("log_missing"):
        messages = [message.replace("@settings@", str(settings)) for message in case["messages"]]
        prefix = "2026-12-13T10:00:00Z \x1b[32m INFO\x1b[0m aetherfall: "
        lines = [prefix + message for message in messages] + case.get("diagnostics", [])
        (out / "game.log").write_text("\n".join(lines) + "\n")
    if case.get("status"):
        sys.exit(case["status"])
    if not case.get("shot_missing"):
        for step in args[args.index("-i") + 1].split():
            kind, _, name = step.partition(":")
            if kind == "shot":
                (out / f"{tag}-{name}.png").write_bytes(b"stub screenshot")
"""


class RetainedFontsWalkTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.tree = self.root / "queue checkout"
        self.tree.mkdir()
        factory = self.root / "stub factory"
        walker = factory / "integrations/roadside/walk/walk.sh"
        walker.parent.mkdir(parents=True)
        walker.write_text(f"#!{sys.executable}\n" + textwrap.dedent(STUB))
        walker.chmod(0o755)
        self.fixture = self.root / "fixture.json"
        self.caller_settings = self.root / "desktop data/aetherfall/settings.txt"
        self.caller_settings.parent.mkdir(parents=True)
        self.caller_settings.write_text("desktop settings")
        self.env = {
            **os.environ,
            "DF_FACTORY": str(factory),
            "PWQ_TREE": str(self.tree),
            "RETAINED_WALK_FIXTURE": str(self.fixture),
            "ROADSIDE_WALK_OUT": str(self.root / "some other walk"),
            "BEVY_ASSET_ROOT": str(self.root / "unrelated assets"),
            "AF_FONT_AUDIT": "0",
            "XDG_DATA_HOME": str(self.caller_settings.parent.parent),
            "XDG_CONFIG_HOME": str(self.root / "desktop config"),
        }

    def run_walk(self, **overrides):
        calls_path = self.fixture.with_name("calls.jsonl")
        calls_path.unlink(missing_ok=True)
        fixture = {"default": {"messages": MESSAGES}, "overrides": overrides}
        self.fixture.write_text(json.dumps(fixture))
        result = subprocess.run(
            ["sh", str(SCRIPT)], cwd=self.tree, env=self.env,
            capture_output=True, text=True, timeout=10,
        )
        calls = [json.loads(line) for line in calls_path.read_text().splitlines()]
        return result, calls

    def test_exact_readme_launches_keep_fresh_private_evidence(self):
        retained = set()
        for _ in range(2):
            result, calls = self.run_walk()
            self.assertEqual(0, result.returncode, result.stderr)
            self.assertEqual(2, len(calls))
            for call, scenario in zip(calls, SCENARIOS, strict=True):
                out = Path(call["out"])
                tag = call["args"][1]
                self.assertEqual([
                    "-t", tag, "-c", str(self.tree), "-b", "target/playtest/aetherfall",
                    "-S", "1280x720", "-r", READY, "-i",
                    r"waitlog:Agent\splaytest\squit\sshortcut:\sF12:10 sleep:2 shot:match",
                    "--", *scenario,
                ], call["args"])
                self.assertEqual(self.tree / "target/playtest" / f"walk-{tag}", out)
                self.assertEqual({
                    "AF_FONT_AUDIT": "1", "BEVY_ASSET_ROOT": str(self.tree), "ROADSIDE_WALK_OUT": "",
                    "XDG_DATA_HOME": str(out / "data"), "XDG_CONFIG_HOME": str(out / "config"),
                }, call["env"])
                self.assertTrue(call["fresh"])
                self.assertNotIn(out, retained)
                retained.add(out)
                self.assertIn(INTER, (out / "game.log").read_text())
                self.assertEqual("walk settings", (out / "data/aetherfall/settings.txt").read_text())
                self.assertGreater((out / f"{tag}-match.png").stat().st_size, 0)
                self.assertIn(str(out), result.stdout)
        self.assertEqual(retained, set((self.tree / "target/playtest").iterdir()))
        self.assertEqual("desktop settings", self.caller_settings.read_text())
        self.assertFalse(Path(self.env["ROADSIDE_WALK_OUT"]).exists())
        self.assertFalse(Path(self.env["XDG_CONFIG_HOME"]).exists())

    def test_missing_evidence_in_either_scenario_fails(self):
        for scenario in ("skeleton", "sink_flood_and_fall"):
            for missing, diagnostic in (
                (INTER, "Missing shaped Inter Regular evidence"),
                (MONO, "Missing shaped IBM Plex Mono Medium evidence"),
                (READY, "Missing Game ready or F12 shortcut evidence"),
                (F12, "Missing Game ready or F12 shortcut evidence"),
                (SETTINGS, "Missing private settings evidence"),
            ):
                with self.subTest(scenario=scenario, missing=missing):
                    messages = [message for message in MESSAGES if message != missing]
                    result, _ = self.run_walk(**{scenario: {"messages": messages}})
                    self.assertEqual(1, result.returncode)
                    self.assertIn(diagnostic, result.stderr)

    def test_font_enable_message_and_unshaped_name_do_not_count(self):
        messages = (*MESSAGES[:4], 'Font audit loaded face="Inter" weight=400 index=0', MONO)
        result, _ = self.run_walk(skeleton={"messages": messages})
        self.assertEqual(1, result.returncode)
        self.assertIn("Missing shaped Inter Regular evidence", result.stderr)

    def test_fallback_is_rejected_even_with_both_bundled_faces(self):
        fallback = "Font audit run entity=531v0 line=0 run=1 face=unknown-fallback blob=5 index=0"
        result, calls = self.run_walk(sink_flood_and_fall={"messages": (*MESSAGES, fallback)})
        self.assertEqual(2, len(calls))
        self.assertEqual(1, result.returncode)
        self.assertIn("Fallback font observed", result.stderr)
        self.assertIn(fallback, (Path(calls[-1]["out"]) / "game.log").read_text())

    def test_asset_errors_and_settings_leaks_fail(self):
        for override, diagnostic in (
            ({"diagnostics": ["WARN bevy_asset: Asset path not found: fonts/inter.ttf"]}, "Game or asset error"),
            ({"diagnostics": ["ERROR bevy_asset: missing font"]}, "Game or asset error"),
            ({"messages": (*MESSAGES, SETTINGS.replace("@settings@", str(self.caller_settings)))},
             "Settings outside the walk data directory"),
        ):
            with self.subTest(diagnostic=diagnostic):
                result, _ = self.run_walk(skeleton=override)
                self.assertEqual(1, result.returncode)
                self.assertIn(diagnostic, result.stderr)

    def test_missing_log_or_screenshot_fails(self):
        for missing, filename in (("log", "log"), ("shot", "screenshot")):
            with self.subTest(missing=missing):
                result, _ = self.run_walk(skeleton={f"{missing}_missing": True})
                self.assertEqual(1, result.returncode)
                self.assertIn(f"Missing retained walk {filename}", result.stderr)

    def test_walker_failure_propagates_with_log_retained(self):
        result, calls = self.run_walk(skeleton={"status": 37})
        self.assertEqual(37, result.returncode)
        self.assertTrue((Path(calls[0]["out"]) / "game.log").is_file())
        self.assertNotIn("exited cleanly", result.stdout)


if __name__ == "__main__":
    unittest.main()

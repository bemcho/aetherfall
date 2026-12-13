"""Exercise the Rock City shell driver with an offline walker stub."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import textwrap
import unittest


SCRIPT = Path(__file__).with_name("walk_rock_preview.sh").resolve()
PREVIEW_MESSAGES = (
    "Home sky enabled",
    "Home sky disabled",
    "Home overview opened",
    "Home overview closed",
    "Science Bench opened",
    "Science Bench advanced",
    "Science Bench closed",
)
MARKERS = (
    "Agent playtest quit shortcut: F12", "Home ready", *PREVIEW_MESSAGES,
    "Game ready", "Home ready", "Game ready", "Home ready",
)
SHOTS = (
    "home-start", "sky-on", "home-overview", "bench-open", "bench-progress",
    "home-closed", "battle-1", "home-return-1", "battle-2", "home-return-2",
)
XSETTINGS_WARNING = (
    "2026-12-13T10:00:00Z  WARN winit::x11::xdisplay: error setting XSETTINGS"
)

STUB = r"""
    import json
    import os
    from pathlib import Path
    import re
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
                path.write_bytes(b"" if name == fixture["empty"] else b"stub screenshot")
"""


class RockPreviewWalkTests(unittest.TestCase):
    def run_walk(self, markers=MARKERS, *, extra_log=(), missing=None, empty=None, status=0):
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            tree = root / "queue snapshot"
            walker = root / "stub factory/integrations/roadside/walk/walk.sh"
            walker.parent.mkdir(parents=True)
            walker.write_text(f"#!{sys.executable}\n" + textwrap.dedent(STUB))
            walker.chmod(0o755)
            fixture = root / "fixture.json"
            marker_lines = [
                f"2026-12-13T10:00:01Z  INFO aetherfall::preview: {message}"
                for message in markers
            ]
            fixture.write_text(json.dumps({
                "log": [XSETTINGS_WARNING, *marker_lines, *extra_log],
                "missing": missing, "empty": empty, "status": status,
            }))
            env = {
                **os.environ,
                "DF_FACTORY": str(root / "stub factory"),
                "PWQ_TREE": str(tree),
                "ROCK_PREVIEW_FIXTURE": str(fixture),
                "ROADSIDE_WALK_OUT": str(root / "other walk"),
            }
            result = subprocess.run(
                ["sh", str(SCRIPT)], env=env, capture_output=True, text=True, timeout=10,
            )
            args = json.loads(fixture.with_name("args.json").read_text())
            self.assertEqual(str(tree), args[args.index("-c") + 1])
            out = tree / "target/playtest/walk-rock-preview"
            evidence = {path.name: path.stat().st_size for path in out.iterdir()}
            self.assertFalse((root / "other walk").exists())
            return result, args, evidence

    def test_ordinary_startup_retains_settled_shots_and_quits_through_pause(self):
        result, args, evidence = self.run_walk()
        self.assertEqual(0, result.returncode, result.stderr)
        steps = args[args.index("-i") + 1]
        self.assertEqual([
            "-t", "rock-preview", "-c", args[3],
            "-b", "target/playtest/aetherfall", "-S", "1280x720", "-r", "Home ready", "-i", steps,
        ], args)

        expected = [r"waitlog:Home\sready:30", "sleep:1", "shot:home-start"]
        for key, message, shot in zip(
            ("F6", "F6", "F7", "F7", "F8", "F5", "F8"), PREVIEW_MESSAGES,
            ("sky-on", None, "home-overview", None, "bench-open", "bench-progress", "home-closed"),
            strict=True,
        ):
            pattern = message.replace(" ", r"\s")
            expected += [f"key:{key}:0.2", rf"waitlog:(?:^|:\s){pattern}$:30"]
            if shot:
                expected += ["sleep:1", f"shot:{shot}"]
        for number in (1, 2):
            expected += [
                "key:F9:0.2", r"waitlog:Game\sready:30", "sleep:1", f"shot:battle-{number}",
                "key:F9:0.2", r"waitlog:Home\sready:30", "sleep:1", f"shot:home-return-{number}",
            ]
        expected += [
            "key:Escape:0.2", "sleep:0.5", "key:Down:0.2", "sleep:0.3", "key:Down:0.2",
            "sleep:0.3", "key:Return:0.2", "sleep:0.5", "key:Right:0.2", "sleep:0.3", "key:Return:0.2",
        ]
        self.assertEqual(expected, steps.split())
        self.assertEqual({"game.log", *(f"rock-preview-{name}.png" for name in SHOTS)}, evidence.keys())
        self.assertTrue(all(size > 0 for size in evidence.values()))
        self.assertEqual(list(MARKERS), result.stdout.splitlines()[:-1])
        self.assertIn("completed two round trips and exited cleanly", result.stdout)

    def test_missing_and_reordered_preview_messages_fail_live_waits(self):
        cases = {
            "missing advance": tuple(message for message in MARKERS if message != "Science Bench advanced"),
            "close before open": (*MARKERS[:4], MARKERS[5], MARKERS[4], *MARKERS[6:]),
        }
        for name, markers in cases.items():
            with self.subTest(name=name):
                result, _, evidence = self.run_walk(markers)
                self.assertEqual(1, result.returncode, result.stderr)
                self.assertIn("stub waitlog missed", result.stderr)
                self.assertNotIn("rock-preview-battle-1.png", evidence)

    def test_full_log_rejects_duplicate_switches_and_missing_quit_marker(self):
        for markers in (MARKERS[1:], *(MARKERS + (message,) for message in PREVIEW_MESSAGES)):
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
        for shot in SHOTS:
            for mode in ("missing", "empty"):
                with self.subTest(shot=shot, mode=mode):
                    result, _, _ = self.run_walk(**{mode: shot})
                    self.assertEqual(1, result.returncode, result.stderr)
                    self.assertIn(f"rock-preview-{shot}.png", result.stderr)

    def test_propagates_walker_failure_and_retains_log(self):
        result, _, evidence = self.run_walk(status=37)
        self.assertEqual(37, result.returncode, result.stderr)
        self.assertGreater(evidence["game.log"], 0)
        self.assertNotIn("exited cleanly", result.stdout)


if __name__ == "__main__":
    unittest.main()

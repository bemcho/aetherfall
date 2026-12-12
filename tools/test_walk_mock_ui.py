"""Offline tests for the U003 walk contract."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import walk_mock_ui


PNG = b"synthetic screenshot bytes"
FRAME = {"x": 0, "y": 0, "width": 1600, "height": 900}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value), encoding="utf-8")
    return digest(path.read_bytes())


def compare_options(command):
    return dict(zip(command[3::2], command[4::2], strict=True))


class MockWalkTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.references = self.root / "private references"
        self.references.mkdir()
        self.assets = self.root / "private assets"
        (self.assets / "art").mkdir(parents=True)
        self.painting = self.assets / "art/the-table.webp"
        self.painting.write_bytes(b"synthetic painting")
        self.comparator = self.root / "compare.py"
        self.comparator.write_bytes(b"# synthetic comparator")
        self.walker = self.root / "walk.sh"
        self.walker.touch(mode=0o700)
        binary = self.root / "target/playtest/aetherfall"
        binary.parent.mkdir(parents=True)
        binary.touch(mode=0o700)
        self.manifest = {
            "schema": 1,
            "width": 1600,
            "height": 900,
            "device_scale_factor": 1,
            "color_space": "sRGB",
            "board_order": ["Main", "TreeWall"],
            "assets": {"art/the-table.webp": digest(self.painting.read_bytes())},
            "captures": {},
        }
        self.add_reference(1, "default")
        self.add_reference(2, "day16")
        self.configure_manifest()
        env = patch.dict(os.environ, {"PWQ_TREE": str(self.root)})
        env.start()
        self.addCleanup(env.stop)
        self.commands = []
        self.walk_log = (
            "Mock ready board={board}\nAgent playtest quit shortcut: F12\n"
            "Mock observed board={board} state={state}\n"
        )
        self.write_observation = True
        self.observed_state = None
        self.comparator_output = None
        self.comparator_exit = 0
        self.write_diff = True

    def add_reference(self, board, state):
        stem = f"{board}-{state}"
        (self.references / f"{stem}.png").write_bytes(PNG)
        metadata = {
            "board": board, "state": state, "name": self.manifest["board_order"][board - 1],
            "width": 1600, "height": 900, "box_tolerance_px": 1,
            "channel_delta": 12, "max_changed_fraction": 0.01,
            "regions": [
                {"id": "frame", "rect": FRAME, "original_rect": FRAME, "kind": "frame"},
                {"id": "background", "rect": FRAME, "original_rect": FRAME, "kind": "background"},
                {
                    "id": "counter",
                    "rect": {"x": 12, "y": 7, "width": 24, "height": 10},
                    "original_rect": {"x": 12, "y": 7, "width": 25, "height": 10},
                    "style": {"fontFamily": "IBM Plex Mono"},
                    "text": "483",
                },
            ],
        }
        self.manifest["captures"][stem] = {
            "png_sha256": digest(PNG),
            "json_sha256": write_json(self.references / f"{stem}.json", metadata),
        }

    def configure_manifest(self):
        self.manifest_digest = write_json(self.references / "manifest.json", self.manifest)

    def invoke(self, board=1, *options):
        with patch.object(walk_mock_ui.subprocess, "run", side_effect=self.run_command):
            return walk_mock_ui.main([
                "--board", str(board), "--references", str(self.references),
                "--manifest-sha256", self.manifest_digest, "--assets", str(self.assets),
                "--comparator", str(self.comparator),
                "--comparator-sha256", digest(b"# synthetic comparator"),
                "--walker", str(self.walker), *options,
            ])

    def run_command(self, command, **kwargs):
        self.commands.append(command)
        if command[0] == str(self.walker):
            env = kwargs["env"]
            out = Path(env["ROADSIDE_WALK_OUT"])
            out.mkdir()
            board = command[-1]
            state = command[command.index("-i") + 1].split()[-1].removeprefix("shot:")
            (out / "game.log").write_text(self.walk_log.format(board=board, state=state))
            (out / f"mock-{board}-{state}.png").write_bytes(PNG)
            if self.write_observation:
                write_json(Path(env["AETHERFALL_MOCK_OBSERVED"]), {
                    "board": int(board), "state": self.observed_state or state,
                    "viewport": [1600, 900],
                    "regions": {"counter": {
                        "bounds": [12, 7, 25, 10], "clipped": [12, 7, 24, 10],
                        "semantics": {"style": {"fontFamily": "IBM Plex Mono"}, "text": "484"},
                    }},
                })
            self.env = env
            return subprocess.CompletedProcess(command, 0)
        labels = compare_options(command)
        Path(labels["--report"]).write_bytes(b"synthetic report")
        if self.write_diff:
            Path(labels["--diff"]).write_bytes(b"synthetic diff")
        verdict = self.comparator_output
        if verdict is None:
            verdict = f"UI PASS {labels['--label']}\n"
        return subprocess.CompletedProcess(command, self.comparator_exit, verdict)

    def test_default_walk_uses_fixed_display_and_keeps_independent_evidence(self):
        self.assertEqual(self.invoke(), 0)
        walk, compare = self.commands
        self.assertEqual(walk[-3:], ["--", "--mock-board", "1"])
        self.assertEqual(walk[walk.index("-t") + 1], "mock-1")
        self.assertEqual(walk[walk.index("-S") + 1], "1600x900")
        self.assertEqual(walk[walk.index("-r") + 1], "Mock ready board=1")
        self.assertEqual(walk[walk.index("-i") + 1].split()[0], "at:1599:899")
        self.assertEqual(self.env["WINIT_X11_SCALE_FACTOR"], "1")
        self.assertEqual(self.env["AETHERFALL_MOCK_ASSET_DIR"], str(self.assets))
        paths = compare_options(compare)
        expected = json.loads(Path(paths["--regions"]).read_text())
        actual = json.loads(Path(paths["--observed"]).read_text())
        self.assertEqual(expected["thresholds"], {
            "bounds_px": 1, "channel_delta": 12, "changed_fraction": 0.01,
        })
        counter = expected["regions"]["counter"]
        self.assertEqual(counter["bounds"], [12, 7, 25, 10])
        self.assertEqual(counter["clipped"], [12, 7, 24, 10])
        self.assertEqual(counter["semantics"]["text"], "483")
        self.assertEqual(actual["regions"]["counter"]["semantics"]["text"], "484")
        self.assertEqual(actual["png_sha256"], digest(PNG))
        out = Path(self.env["ROADSIDE_WALK_OUT"])
        self.assertTrue(out.is_relative_to(self.root / "target/playtest/walk-mock-1"))
        self.assertEqual((out / "verdict.txt").read_text(), "UI PASS board=1 state=default\n")
        self.assertEqual((out / "1-default.reference.json").read_bytes(),
                         (self.references / "1-default.json").read_bytes())

    def test_variant_waits_for_observation_after_inputs(self):
        self.assertEqual(self.invoke(2, "--state", "day16", "--inputs", "at:32:45 click:1"), 0)
        args = self.commands[0]
        steps = args[args.index("-i") + 1].split()
        self.assertEqual(steps[:3], ["at:1599:899", "at:32:45", "click:1"])
        self.assertIn("state=day16", steps[-2])
        self.assertEqual(steps[-1], "shot:day16")
        self.assertEqual(self.commands[1][-1], "board=2 state=day16")

    def test_bad_pins_and_changed_assets_stop_before_launch(self):
        for path in (self.references / "manifest.json", self.comparator,
                     self.references / "1-default.png", self.references / "1-default.json",
                     self.painting):
            with self.subTest(path=path):
                original = path.read_bytes()
                path.write_bytes(original + b"\n")
                self.assertEqual(self.invoke(), 1)
                self.assertEqual(self.commands, [])
                path.write_bytes(original)

    def test_unknown_pair_stops_before_launch(self):
        self.assertEqual(self.invoke(1, "--state", "day16", "--inputs", "click:1"), 1)
        self.assertEqual(self.commands, [])

    def test_missing_observation_cannot_reuse_previous_walk(self):
        self.assertEqual(self.invoke(), 0)
        first = self.env["ROADSIDE_WALK_OUT"]
        self.write_observation = False
        self.assertEqual(self.invoke(), 1)
        self.assertNotEqual(first, self.env["ROADSIDE_WALK_OUT"])
        self.assertEqual(len(self.commands), 3)

    def test_wrong_observed_state_stops_before_comparison(self):
        self.observed_state = "hover"
        self.assertEqual(self.invoke(), 1)
        self.assertEqual(len(self.commands), 1)

    def test_wrong_or_missing_markers_stop_before_comparison(self):
        for log in (
            self.walk_log.replace("ready board={board}", "ready board=11"),
            self.walk_log.replace("observed board={board} state={state}", "observed board=1 state=hover"),
            self.walk_log.replace("Agent playtest quit shortcut: F12\n", ""),
            self.walk_log + "Game ready\n",
        ):
            with self.subTest(log=log):
                self.walk_log = log
                self.commands.clear()
                self.assertEqual(self.invoke(), 1)
                self.assertEqual(len(self.commands), 1)

    def test_duplicate_verdict_or_unsuccessful_comparator_fails(self):
        verdict = "UI PASS board=1 state=default\n"
        for stdout, code in ((verdict * 2, 0), (verdict, 1),
                             ("UI PASS board=2 state=default\n", 0)):
            with self.subTest(stdout=stdout, code=code):
                self.comparator_output = stdout
                self.comparator_exit = code
                self.assertEqual(self.invoke(), 1)
                self.assertEqual(
                    (Path(self.env["ROADSIDE_WALK_OUT"]) / "verdict.txt").read_text(), stdout
                )

    def test_pass_without_diff_fails(self):
        self.write_diff = False
        self.assertEqual(self.invoke(), 1)

    def test_loose_reference_budget_stops_before_launch(self):
        path = self.references / "1-default.json"
        data = json.loads(path.read_text())
        data["max_changed_fraction"] = 0.02
        self.manifest["captures"]["1-default"]["json_sha256"] = write_json(path, data)
        self.configure_manifest()
        self.assertEqual(self.invoke(), 1)
        self.assertEqual(self.commands, [])


if __name__ == "__main__":
    unittest.main()

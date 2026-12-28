"""Offline tests for the U003 walk contract."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
from io import StringIO
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import walk_mock_ui


PNG = b"synthetic screenshot bytes"
FRAME = {"x": 0, "y": 0, "width": 1600, "height": 900}
BATCH = (
    "--shot", "2", "default", "",
    "--shot", "1", "default", "",
    "--shot", "2", "day16", "at:32:45 click:1",
)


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
        self.add_reference(2, "default")
        self.add_reference(2, "day16")
        self.configure_manifest()
        env = patch.dict(os.environ, {"PWQ_TREE": str(self.root)})
        env.start()
        self.addCleanup(env.stop)
        self.commands = []
        self.walk_envs = []
        self.walk_log = (
            "Mock ready board={board}\nAgent playtest quit shortcut: F12\n"
            "Mock observed board={board} state={state}\n"
        )
        self.write_observation = True
        self.observed_state = None
        self.comparator_output = None
        self.comparator_exit = 0
        self.comparator_results = {}
        self.write_diff = True
        self.finish_walk = lambda out: None
        self.finish_comparison = lambda out: None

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
        return self.invoke_cli("--board", str(board), *options)

    def invoke_cli(self, *options, omit=()):
        shared = {
            "--references": self.references, "--manifest-sha256": self.manifest_digest,
            "--assets": self.assets, "--comparator": self.comparator,
            "--comparator-sha256": digest(b"# synthetic comparator"), "--walker": self.walker,
        }
        argv = [*options]
        for flag, value in shared.items():
            if flag not in omit:
                argv.extend([flag, str(value)])
        with patch.object(walk_mock_ui.subprocess, "run", side_effect=self.run_command):
            return walk_mock_ui.main(argv)

    def run_command(self, command, **kwargs):
        if command[0] == "bash":
            return subprocess.CompletedProcess(command, 0, "--no-frame-rate --reduce-motion --no-edge-pan --short-splash --no-sky-flashes --no-sound --still-people".replace(" ", "\n"))
        self.commands.append(command)
        if command[0] == str(self.walker):
            env = kwargs["env"]
            self.walk_envs.append(env)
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
            self.finish_walk(out)
            return subprocess.CompletedProcess(command, 0)
        labels = compare_options(command)
        Path(labels["--report"]).write_bytes(b"synthetic report")
        if self.write_diff:
            Path(labels["--diff"]).write_bytes(b"synthetic diff")
        self.finish_comparison(kwargs["cwd"])
        label = labels["--label"]
        code, verdict = self.comparator_results.get(
            label, (self.comparator_exit, self.comparator_output),
        )
        if verdict is None:
            verdict = f"UI PASS {label}\n"
        return subprocess.CompletedProcess(command, code, verdict)

    def test_default_walk_uses_fixed_display_and_keeps_independent_evidence(self):
        self.assertEqual(self.invoke(), 0)
        walk, compare = self.commands
        self.assertEqual(walk[-10:], ["--", "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--mock-board", "1"])
        self.assertEqual(walk[walk.index("-t") + 1], "mock-1")
        self.assertEqual(walk[walk.index("-S") + 1], "1600x900")
        self.assertEqual(walk[walk.index("-r") + 1], "Mock ready board=1")
        self.assertEqual(walk[walk.index("-i") + 1].split()[0], "at:1599:899")
        self.assertEqual(self.env["WINIT_X11_SCALE_FACTOR"], "1")
        self.assertEqual(self.env["AETHERFALL_MOCK_ASSET_DIR"], str(self.assets))
        self.assertEqual(self.env["AETHERFALL_MOCK_REQUESTED_STATE"], "default")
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
        request = "AETHERFALL_MOCK_REQUESTED_STATE"
        with patch.dict(os.environ, {request: "inherited"}):
            self.assertEqual(self.invoke(2, "--state", "day16", "--inputs", "at:32:45 click:1"), 0)
            self.assertEqual(os.environ[request], "inherited")
        args = self.commands[0]
        self.assertEqual(args[-10:], ["--", "--no-frame-rate", "--reduce-motion", "--no-edge-pan", "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people", "--mock-board", "2"])
        self.assertEqual(args[args.index("-r") + 1], "Mock ready board=2")
        self.assertEqual(self.env[request], "day16")
        steps = args[args.index("-i") + 1].split()
        self.assertEqual(steps[:3], ["at:1599:899", "at:32:45", "click:1"])
        wait_pattern, timeout = steps[-2].removeprefix("waitlog:").rsplit(":", 1)
        self.assertEqual(timeout, "30")
        self.assertIsNotNone(re.fullmatch(wait_pattern, "Mock observed board=2 state=day16"))
        for marker in ("Mock observed board=1 state=day16", "Mock observed board=2 state=day160",
                       "Mock observed board=2 state=default"):
            self.assertIsNone(re.fullmatch(wait_pattern, marker))
        self.assertEqual(steps[-1], "shot:day16")
        self.assertEqual(self.commands[1][-1], "board=2 state=day16")

    def test_batch_runs_each_requested_shot_in_order_with_isolated_evidence(self):
        stdout = StringIO()
        with redirect_stdout(stdout):
            self.assertEqual(self.invoke_cli(*BATCH), 0)
        labels = ["board=2 state=default", "board=1 state=default", "board=2 state=day16"]
        self.assertEqual([cmd[-1] for cmd in self.commands[1::2]], labels)
        self.assertEqual([cmd[-1] for cmd in self.commands[::2]], ["2", "1", "2"])
        self.assertEqual(
            [line for line in stdout.getvalue().splitlines() if line.startswith("UI PASS ")],
            [f"UI PASS {label}" for label in labels],
        )
        variant = self.commands[-2]
        self.assertEqual(variant[variant.index("-i") + 1].split()[1:3], ["at:32:45", "click:1"])
        for key in ("ROADSIDE_WALK_OUT", "XDG_DATA_HOME", "AETHERFALL_MOCK_OBSERVED"):
            self.assertEqual(len({env[key] for env in self.walk_envs}), 3)
        self.assertEqual([env["AETHERFALL_MOCK_REQUESTED_STATE"] for env in self.walk_envs],
                         ["default", "default", "day16"])
        for env, label in zip(self.walk_envs, labels, strict=True):
            out = Path(env["ROADSIDE_WALK_OUT"])
            self.assertEqual((out / "verdict.txt").read_text(), f"UI PASS {label}\n")
            self.assertEqual((out / "manifest.json").read_bytes(),
                             (self.references / "manifest.json").read_bytes())
            self.assertEqual((out / "comparator.sha256").read_text().strip(),
                             digest(self.comparator.read_bytes()))

    def test_batch_rejects_empty_conflicting_and_malformed_shots_before_launch(self):
        first = BATCH[:4]
        for options in (
            (), ("--shot",), (*first, "--board", "1"), (*first, "--state", "default"),
            (*first, "--inputs", ""), (*first, "--shot", "02", "default", ""),
            (*first, "--shot", "12", "default", ""),
            (*first, "--shot", "two", "default", ""),
            (*first, "--shot", "2", "../day16", "click:1"),
            (*first, "--shot", "1", "default", "click:1"),
            (*first, "--shot", "2", "day16", " "),
            (*first, "--shot", "2", "day16", "click:1 shot:extra"),
            (*first, "--shot", "2", "day16", "bogus:1"),
            (*first, "--shot", "2", "day16", "at:32:oops"),
            (*first, "--shot", "2", "day16", "click:1:extra"),
            (*first, "--shot", "2", "day16", "sleep:nan"),
            (*first, "--shot", "2", "day16", "waitlog:[:30"),
        ):
            with self.subTest(options=options), redirect_stderr(StringIO()):
                with self.assertRaises(SystemExit) as failure:
                    self.invoke_cli(*options)
                self.assertEqual(failure.exception.code, 2)
                self.assertEqual(self.commands, [])

    def test_batch_rejects_missing_or_changed_pins_before_launch(self):
        for flag in ("--manifest-sha256", "--comparator-sha256"):
            with self.subTest(flag=flag), redirect_stderr(StringIO()):
                with self.assertRaises(SystemExit) as failure:
                    self.invoke_cli(*BATCH, omit=(flag,))
                self.assertEqual(failure.exception.code, 2)
                self.assertEqual(self.commands, [])
        for path in (self.comparator, self.references / "manifest.json",
                     self.references / "2-day16.png", self.references / "2-day16.json"):
            with self.subTest(path=path), redirect_stderr(StringIO()):
                original = path.read_bytes()
                path.write_bytes(original + b"\n")
                self.assertEqual(self.invoke_cli(*BATCH), 1)
                self.assertEqual(self.commands, [])
                path.write_bytes(original)

    def test_batch_rejects_unknown_late_reference_before_launch(self):
        with redirect_stderr(StringIO()) as stderr:
            self.assertEqual(self.invoke_cli(*BATCH, "--shot", "1", "hover", "at:32:45"), 1)
        self.assertIn("no capture for 1-hover", stderr.getvalue())
        self.assertEqual(self.commands, [])

    def test_batch_fails_on_late_failure_or_duplicate_verdict(self):
        label = "board=2 state=day16"
        for code, verdict in ((1, f"UI FAIL {label}\n"), (0, f"UI PASS {label}\n" * 2)):
            with self.subTest(verdict=verdict), redirect_stderr(StringIO()):
                self.commands.clear()
                self.comparator_results[label] = (code, verdict)
                with redirect_stdout(StringIO()) as stdout:
                    self.assertEqual(self.invoke_cli(*BATCH), 1)
                self.assertEqual(len(self.commands), 6)
                self.assertEqual(self.commands[-1][-1], label)
                self.assertNotIn(f"UI PASS {label}", stdout.getvalue())
                self.assertEqual((Path(self.env["ROADSIDE_WALK_OUT"]) / "verdict.txt").read_text(), verdict)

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

    def previous_capture(self):
        with redirect_stdout(StringIO()):
            self.assertEqual(self.invoke(), 0)
        return Path(self.env["ROADSIDE_WALK_OUT"])

    def assert_rejects_stale_capture(self, previous, command_count, diagnostic):
        def contents():
            return {path.name: path.read_bytes() for path in previous.iterdir()}

        original = contents()
        self.commands.clear()
        with redirect_stdout(StringIO()) as stdout, redirect_stderr(StringIO()) as stderr:
            result = self.invoke()
        self.assertEqual(contents(), original)
        self.assertEqual(result, 1)
        self.assertEqual(len(self.commands), command_count)
        self.assertIn(diagnostic, stderr.getvalue())
        self.assertNotIn("UI PASS", stdout.getvalue())
        out = Path(self.env["ROADSIDE_WALK_OUT"])
        if out.resolve() != previous:
            self.assertFalse((out / "verdict.txt").exists())

    def test_rejects_redirected_capture_directory(self):
        previous = self.previous_capture()

        def redirect(out):
            out.rename(out.with_name("discarded"))
            out.symlink_to(previous, target_is_directory=True)

        for stage, command_count in (("finish_walk", 1), ("finish_comparison", 2)):
            with self.subTest(stage=stage), patch.object(self, stage, redirect):
                self.assert_rejects_stale_capture(previous, command_count, "capture")

    def test_rejects_redirected_run_directory(self):
        previous = self.previous_capture()

        def redirect(out):
            run = out.parent
            run.rename(run.with_name(run.name + "-discarded"))
            run.symlink_to(previous.parent, target_is_directory=True)

        self.finish_walk = redirect
        self.assert_rejects_stale_capture(previous, 1, "output directory")

    def test_rejects_linked_walker_evidence(self):
        previous = self.previous_capture()
        for name in ("mock-1-default.png", "1-default.observed.json", "game.log"):
            for link in (Path.symlink_to, Path.hardlink_to):
                with self.subTest(name=name, link=link.__name__):
                    def replace(out):
                        path = out / name
                        path.unlink()
                        link(path, previous / name)

                    self.finish_walk = replace
                    self.assert_rejects_stale_capture(previous, 1, name)

    def test_rejects_linked_normalized_observation_destination(self):
        previous = self.previous_capture()

        def link_observation(out):
            (out / "1-default.actual.json").symlink_to(previous / "1-default.observed.json")

        self.finish_walk = link_observation
        self.assert_rejects_stale_capture(previous, 1, "1-default.actual.json")

    def test_rejects_preexisting_diff_or_report_before_comparison(self):
        previous = self.previous_capture()
        for name in ("diff.png", "report.json"):
            (previous / name).write_bytes(b"previous comparison evidence")
            for kind in ("file", "symlink", "dangling symlink"):
                with self.subTest(name=name, kind=kind):
                    def precreate(out):
                        path = out / name
                        if kind == "file":
                            path.write_bytes(b"stale evidence")
                        else:
                            target = name if kind == "symlink" else "does-not-exist"
                            path.symlink_to(previous / target)

                    self.finish_walk = precreate
                    self.assert_rejects_stale_capture(previous, 1, name)

    def test_rejects_linked_diff_or_report_even_with_comparator_pass(self):
        previous = self.previous_capture()
        for name in ("diff.png", "report.json"):
            with self.subTest(name=name):
                def replace(out):
                    path = out / name
                    path.unlink()
                    path.symlink_to(previous / name)

                self.finish_comparison = replace
                self.assert_rejects_stale_capture(previous, 2, name)

    def test_pinned_inputs_can_use_symlinks(self):
        for path in (self.comparator, self.references / "manifest.json",
                     self.references / "1-default.png", self.references / "1-default.json",
                     self.painting):
            target = path.rename(path.with_name(path.name + ".pinned"))
            path.symlink_to(target)
        self.assertEqual(self.invoke(), 0)

    def test_wrong_observed_state_stops_before_comparison(self):
        self.observed_state = "default"
        self.assertEqual(self.invoke(2, "--state", "day16", "--inputs", "click:1"), 1)
        self.assertEqual(len(self.commands), 1)

    def test_invalidated_observation_stops_before_comparison_even_if_sidecar_remains(self):
        self.walk_log += "Mock observation failed board=1: capture state changed after publication\n"
        with redirect_stderr(StringIO()) as stderr:
            self.assertEqual(self.invoke(), 1)
        self.assertIn("capture state changed after publication", stderr.getvalue())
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

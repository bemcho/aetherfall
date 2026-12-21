"""Runs tools/walk_taa.sh against a fake walker: no game, no display."""

import json
import os
from pathlib import Path
import subprocess
import tempfile
import textwrap
import unittest

WALK = Path(__file__).resolve().with_name("walk_taa.sh")

FAKE_WALKER = textwrap.dedent(
    """\
    #!/usr/bin/env python3
    import json
    import os
    from pathlib import Path
    import sys

    argv = sys.argv[1:]
    value = lambda flag: argv[argv.index(flag) + 1]
    tag, tree, steps = value("-t"), Path(value("-c")), value("-i")
    out = tree / "target/playtest" / f"walk-{tag}"
    settings = out / "data/aetherfall/settings.txt"
    text = settings.read_text()
    city = Path(os.environ["AETHERFALL_CITY_DIR"])
    with open(os.environ["FAKE_CALLS"], "a") as calls:
        print(json.dumps({
            "argv": argv,
            "steps": steps.split(),
            "out": str(out),
            "settings": text.splitlines(),
            "city": str(city),
            "city_entries": sorted(entry.name for entry in city.iterdir()),
            "gardens_found": (city / "gardens/garden-layout.json").is_file(),
        }), file=calls)

    taa = "game.gfx_aa = taa" in text
    drawn = os.environ.get("FAKE_DRAWN") or ("Taa" if taa else "Smaa")
    log = [
        f"Display settings: file={settings} mode=windowed size=2560x1440 window=2560x1440",
        f"Rock City antialiasing: {drawn}",
        "Home weather: first frame drawn quality=High clock=1.00s",
        os.environ.get("FAKE_LOG_LINE", ""),
    ]
    (out / "game.log").write_text("\\n".join(log) + "\\n")
    (out / f"{tag}.mp4").write_bytes(b"video")
    for step in steps.split():
        name = step.removeprefix("shot:")
        if name != step and name != os.environ.get("FAKE_LOST_PICTURE"):
            (out / f"{tag}-{name}.png").write_bytes(b"picture")
    times = ["9.0", "30.0", "6.0"] if taa else ["2.0", "", "4.0", "3.0"]
    rows = "".join(f"{frame},{time}\\n" for frame, time in enumerate(times))
    (out / "frames.csv").write_text("frame,gpu_ms\\n" + rows)
    sys.exit(int(os.environ.get("FAKE_STATUS", "0")))
    """
)


class TaaWalkTest(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        root = Path(scratch.name).resolve()
        self.tree = root / "tree"
        self.release = root / "release"
        self.calls = root / "calls.jsonl"
        self.write(self.tree / "target/playtest/aetherfall", "", executable=True)
        factory = root / "factory"
        self.write(factory / "integrations/roadside/walk/walk.sh", FAKE_WALKER, executable=True)
        self.write(self.release / "city/parts.json", "{}")
        self.write(self.release / "gardens/garden-layout.json", "{}")
        (root / "job").mkdir()
        self.env = dict(
            os.environ,
            PWQ_TREE=str(self.tree),
            PWQ_OUT=str(root / "job"),
            PWQ_GPU_TARGET="90",
            DF_FACTORY=str(factory),
            AETHERFALL_CITY_WALK_DIR=str(self.release / "city"),
            AETHERFALL_CITY_WALK_LAYOUT_DIR=str(self.release / "city"),
            FAKE_CALLS=str(self.calls),
        )

    def write(self, path, text, executable=False):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        if executable:
            path.chmod(0o755)

    def walk(self, **changes):
        return subprocess.run(
            ["bash", str(WALK)],
            cwd=self.tree,
            env={**self.env, **changes},
            capture_output=True,
            text=True,
            timeout=60,
        )

    def runs(self):
        if not self.calls.exists():
            return []
        return [json.loads(line) for line in self.calls.read_text().splitlines()]

    def assert_fails(self, result, reason):
        self.assertNotEqual(result.returncode, 0, result.stdout)
        self.assertIn(reason, result.stderr)

    def assert_the_links_are_gone(self):
        for run in self.runs():
            self.assertFalse(Path(run["city"]).exists(), run["city"])
        self.assertTrue((self.release / "city/parts.json").is_file())
        self.assertTrue((self.release / "gardens/garden-layout.json").is_file())

    def test_smaa_then_taa_take_the_same_input_in_moving_rock_city(self):
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        smaa, taa = self.runs()
        self.assertEqual(smaa["steps"], taa["steps"])
        for run, choice in ((smaa, "smaa"), (taa, "taa")):
            self.assertEqual(
                run["settings"],
                [
                    "display.mode = windowed",
                    "display.size = 2560x1440",
                    f"game.gfx_aa = {choice}",
                    "game.clouds = high",
                    "game.gardens = high",
                ],
            )
            argv = run["argv"]
            self.assertEqual(argv[argv.index("-S") + 1], "2560x1440")
            self.assertIn("-V", argv)
            self.assertIn("-f", argv)
            flags = argv[argv.index("--") + 1 :]
            self.assertEqual(
                flags,
                [
                    "--no-frame-rate",
                    "--no-edge-pan",
                    "--short-splash",
                    "--no-sky-flashes",
                    "--no-sound",
                    "--rock-city",
                ],
            )

    def test_every_scene_has_its_stills(self):
        self.assertEqual(self.walk().returncode, 0)
        pictures = {step.removeprefix("shot:") for step in self.runs()[0]["steps"] if step.startswith("shot:")}
        for scene in ("cloud-sea", "weather-clouds", "water", "garden-wind", "move-near", "move-far"):
            self.assertTrue(any(name.startswith(scene + "-") for name in pictures), scene)

    def test_both_medians_are_printed_and_neither_is_judged(self):
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("walk-taa: median gpu_ms smaa 3.00 over 3 frames", result.stdout)
        self.assertIn("walk-taa: median gpu_ms taa 9.00 over 3 frames", result.stdout)

    def test_the_game_finds_the_gardens_that_lie_beside_the_city(self):
        self.assertEqual(self.walk().returncode, 0)
        for run in self.runs():
            self.assertTrue(run["gardens_found"])
            self.assertEqual(run["city_entries"], ["gardens", "parts.json"])
        self.assert_the_links_are_gone()

    def test_gardens_inside_the_city_are_used_as_they_are(self):
        (self.release / "gardens").rename(self.release / "city/gardens")
        result = self.walk()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.runs()[0]["city_entries"], ["gardens", "parts.json"])

    def test_a_setting_that_did_not_arrive_fails(self):
        self.assert_fails(self.walk(FAKE_DRAWN="Smaa"), "did not draw with Taa")

    def test_a_second_antialiasing_in_one_run_fails(self):
        line = "Rock City antialiasing: Taa"
        self.assert_fails(self.walk(FAKE_LOG_LINE=line), "also drew with another antialiasing")

    def test_a_lost_picture_fails(self):
        self.assert_fails(self.walk(FAKE_LOST_PICTURE="water-2"), "missing picture water-2")

    def test_a_refusal_in_the_log_fails(self):
        line = "WARN Home: gardens unavailable reason=missing: no layout"
        self.assert_fails(self.walk(FAKE_LOG_LINE=line), "a refusal, an error or a panic")

    def test_a_failed_walker_fails_and_leaves_no_links(self):
        self.assert_fails(self.walk(FAKE_STATUS="1"), "the walker failed")
        self.assertEqual(len(self.runs()), 1)
        self.assert_the_links_are_gone()

    def test_nothing_starts_outside_grouped_verify(self):
        self.assert_fails(self.walk(PWQ_GPU_TARGET=""), "expected grouped DF verify")
        self.assertEqual(self.runs(), [])


if __name__ == "__main__":
    unittest.main()

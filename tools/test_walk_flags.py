"""Check the shared picture settings without starting Aetherfall."""

from pathlib import Path
import subprocess
import unittest


TOOLS = Path(__file__).resolve().parent
FLAGS = TOOLS / "walk_flags.sh"
STILL = [
    "--no-frame-rate", "--reduce-motion", "--no-edge-pan",
    "--short-splash", "--no-sky-flashes", "--no-sound",
]


class WalkFlagsTests(unittest.TestCase):
    def test_sourced_city_inputs_ignore_host_paths_and_preserve_scratch_roots(self):
        default = "/home/bemcho/.local/share/aetherfall/city"
        scratch = {"XDG_DATA_HOME": "/scratch/data", "XDG_CONFIG_HOME": "/scratch/config"}
        host = {"AETHERFALL_CITY_DIR": "/host/art", "AETHERFALL_CITY_LAYOUT_DIR": "/host/layout"}
        art = {"AETHERFALL_CITY_WALK_DIR": "/fake city/art"}
        layout = {"AETHERFALL_CITY_WALK_LAYOUT_DIR": "/fake city/layout"}
        for inputs, expected_art, expected_layout in [
            ({}, default, default),
            (host, default, default),
            (host | art, "/fake city/art", default),
            (host | layout, default, "/fake city/layout"),
            (host | art | layout, "/fake city/art", "/fake city/layout"),
            (host | dict.fromkeys(art | layout, ""), default, default),
        ]:
            with self.subTest(inputs=inputs):
                output = subprocess.check_output(
                    ["bash", "-euc", 'source "$1"; printenv AETHERFALL_CITY_DIR '
                     'AETHERFALL_CITY_LAYOUT_DIR XDG_DATA_HOME XDG_CONFIG_HOME', "bash", FLAGS],
                    env=scratch | inputs, text=True,
                )
                self.assertEqual(output.splitlines(), [expected_art, expected_layout, *scratch.values()])

    def test_arrays_and_python_launchers_agree(self):
        for name, expected in (("walk_still_flags", STILL), ("walk_live_home_flags", ["--no-sky"])):
            with self.subTest(name=name):
                output = subprocess.check_output(
                    ["bash", "-ec", 'source "$1"; printf "%s\\n" "${' + name + '[@]}"', "bash", FLAGS],
                    text=True,
                )
                self.assertEqual(output.splitlines(), expected)
        for args, expected in [([], STILL), (["--live-home"], STILL + ["--no-sky"])]:
            output = subprocess.check_output(["bash", FLAGS, *args], text=True)
            self.assertEqual(output.splitlines(), expected)

    def test_only_adapters_switch_to_bash_before_any_other_command(self):
        self.assertNotRegex(FLAGS.read_text(), r"\bexec\b")
        for script in TOOLS.glob("*.sh"):
            source = script.read_text()
            if "walk_flags.sh" not in source:
                continue
            with self.subTest(script=script.name):
                self.assertEqual(source.splitlines()[:2], [
                    "#!/usr/bin/env bash",
                    '[ -n "${BASH_VERSION:-}" ] || exec bash "$0" "$@"',
                ])

    def test_every_walk_uses_shared_flags(self):
        for script in TOOLS.glob("walk_*.sh"):
            if script == FLAGS:
                continue
            with self.subTest(script=script.name):
                source = script.read_text()
                self.assertRegex(source, r'(?m)^\s*\. ".*?/walk_flags\.sh"$')
                self.assertIn('"${walk_still_flags[@]}"', source)
                live = script.name.startswith("walk_home_") and script.name != "walk_home_default.sh"
                self.assertEqual('"${walk_live_home_flags[@]}"' in source,
                                 live or script.name in ("walk_frame_rate.sh", "walk_splash.sh"))

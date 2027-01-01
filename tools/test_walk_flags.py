"""Check the shared picture settings without starting Aetherfall."""

from pathlib import Path
import os
import pwd
import re
import subprocess
import tempfile
import unittest


TOOLS = Path(__file__).resolve().parent
FLAGS = TOOLS / "walk_flags.sh"
STILL = [
    "--no-frame-rate", "--reduce-motion", "--no-edge-pan",
    "--short-splash", "--no-sky-flashes", "--no-sound", "--still-people",
]


class WalkFlagsTests(unittest.TestCase):
    def test_isolated_queue_uses_installed_city_without_moving_writable_roots(self):
        private = "/queue/job/playtest-abcd"
        tree = f"{private}/tree"
        env = {"PWQ_TREE": tree, "BEVY_ASSET_ROOT": tree, "HOME": f"{private}/home",
               "XDG_DATA_HOME": f"{private}/data", "XDG_CONFIG_HOME": f"{private}/config"}
        home = pwd.getpwuid(os.getuid()).pw_dir
        city = f"{home}/.local/share/aetherfall/release-2c4e6706-r27/city"
        for overrides, art, layout in [
            ({}, city, city),
            ({"AETHERFALL_CITY_WALK_DIR": "/other art"}, "/other art", city),
            ({"AETHERFALL_CITY_WALK_LAYOUT_DIR": "/layout"}, city, "/layout"),
            ({"AETHERFALL_CITY_WALK_DIR": "/art", "AETHERFALL_CITY_WALK_LAYOUT_DIR": "/layout"},
             "/art", "/layout"),
        ]:
            with self.subTest(overrides=overrides):
                result = subprocess.check_output(
                    ["bash", "-euc", 'source "$1"; printenv AETHERFALL_CITY_DIR '
                     'AETHERFALL_CITY_LAYOUT_DIR HOME XDG_DATA_HOME XDG_CONFIG_HOME', "bash", FLAGS],
                    env=env | overrides, text=True,
                )
                self.assertEqual(result.splitlines(), [
                    art, layout, env["HOME"], env["XDG_DATA_HOME"], env["XDG_CONFIG_HOME"],
                ])

    def test_sourced_city_inputs_ignore_host_paths_and_preserve_scratch_roots(self):
        # The installed release in the player's own data folder, never the retired city folder
        # and never the walk's scratch XDG root.
        default = "/player home/.local/share/aetherfall/release-2c4e6706-r27/city"
        scratch = {"HOME": "/player home", "XDG_DATA_HOME": "/scratch/data",
                   "XDG_CONFIG_HOME": "/scratch/config"}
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
                     'AETHERFALL_CITY_LAYOUT_DIR HOME XDG_DATA_HOME XDG_CONFIG_HOME', "bash", FLAGS],
                    env=scratch | inputs, text=True,
                )
                self.assertEqual(output.splitlines(), [expected_art, expected_layout, *scratch.values()])

    def test_the_default_folder_is_the_release_the_game_installs(self):
        city = (TOOLS.parent / "crates/aetherfall/src/home/art/city.rs").read_text()
        folder = re.search(r'^\s*folder_in_data: "([^"]+)",', city, re.MULTILINE)
        self.assertIsNotNone(folder, "city.rs INSTALLED names no folder_in_data")
        self.assertIn(f'walk_installed_city="$walk_city_home/.local/share/aetherfall/{folder[1]}"',
                      FLAGS.read_text())

    def test_no_walk_names_a_machine_path_or_the_retired_city_folder(self):
        for script in sorted(TOOLS.glob("*.sh")):
            source = script.read_text()
            with self.subTest(script=script.name):
                self.assertNotIn("/home/bemcho", source)
                self.assertNotRegex(source, r"aetherfall/city\b")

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

    def test_people_walk_only_in_the_walks_that_film_or_time_them(self):
        omitting = {script.name for script in TOOLS.glob("walk_*.sh")
                    if "walk_omit_flag --still-people" in script.read_text().splitlines()}
        self.assertEqual(omitting, {"walk_home_skeleton.sh", "walk_home_frames.sh",
                                    "walk_city_access.sh"})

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
                live = script.name.startswith("walk_home_") and script.name not in (
                    "walk_home_default.sh", "walk_home_look.sh", "walk_home_steam.sh",
                    "walk_home_waterfall.sh", "walk_home_weather.sh")
                self.assertEqual('"${walk_live_home_flags[@]}"' in source,
                                 live or script.name in (
                                     "walk_city_access.sh", "walk_frame_rate.sh",
                                     "walk_month_end.sh", "walk_splash.sh"))

    def test_walk_settings_stores_clouds_shade_tooltips_and_hint_off_unless_the_walk_names_them(self):
        for lines, expected in [
            ([], ["game.clouds = off", "game.tooltips = off", "game.next_step = off"]),
            (["game.gardens = off"],
             ["game.gardens = off", "game.clouds = off", "game.tooltips = off", "game.next_step = off"]),
            (["game.clouds = high", "game.steam = off"],
             ["game.clouds = high", "game.steam = off", "game.tooltips = off", "game.next_step = off"]),
            (["game.tooltips = on"],
             ["game.tooltips = on", "game.clouds = off", "game.next_step = off"]),
            (["game.next_step = on"],
             ["game.next_step = on", "game.clouds = off", "game.tooltips = off"]),
            (["game.tooltips = on", "game.clouds = ultra"],
             ["game.tooltips = on", "game.clouds = ultra", "game.gfx_city_clouds = off",
              "game.next_step = off"]),
            (["game.clouds = ultra", "game.gfx_city_clouds = on"],
             ["game.clouds = ultra", "game.gfx_city_clouds = on", "game.tooltips = off",
              "game.next_step = off"]),
            (["game.gfx_city_clouds = on", "game.clouds = ultra"],
             ["game.gfx_city_clouds = on", "game.clouds = ultra", "game.tooltips = off",
              "game.next_step = off"]),
        ]:
            with self.subTest(lines=lines):
                output = subprocess.check_output(
                    ["bash", "-euc", 'source "$1"; shift; walk_settings "$@"', "bash", FLAGS, *lines],
                    text=True,
                )
                self.assertEqual(output.splitlines(), expected)

    def test_a_walk_without_tooltips_starts_with_them_off(self):
        with tempfile.TemporaryDirectory() as folder:
            subprocess.check_call(
                ["bash", "-euc", 'source "$1"; walk_without_tooltips "$2"', "bash", FLAGS, folder])
            settings = Path(folder, "data/aetherfall/settings.txt").read_text()
        self.assertIn("game.tooltips = off", settings.splitlines())

    def test_every_walk_of_home_or_rock_city_names_its_clouds(self):
        # A new player's clouds follow the GPU preset. A walk that must keep its pictures
        # and times writes its settings file through walk_settings. Battle walks skip the menu, and
        # the plain-start walk is the one that shows what a new player gets.
        writes_settings = re.compile(r'(?<!>)>(?!>)\s*"(?:\$settings|[^"]*/settings\.txt)"')
        through_walk_settings = re.compile(r"\b(?:walk|steam|waterfall)_settings\b.*(?<!>)>(?!>)")
        for script in sorted(TOOLS.glob("walk_*.sh")):
            source = script.read_text()
            if script == FLAGS or "--skip-menu" in source:
                continue
            with self.subTest(script=script.name):
                if script.name == "walk_home_default.sh":
                    self.assertNotIn("walk_settings", source)
                    self.assertRegex(source, r"(?m)^require_the_default_clouds$")
                    self.assertIn("first frame drawn quality=Ultra", source)
                    self.assertIn("first frame drawn quality=High", source)
                    self.assertIn("first frame drawn quality=Low", source)
                    self.assertIn("Clouds starts Off", source)
                    continue
                self.assertRegex(source, r"(?m)^\s*walk_settings\b")
                for line in source.replace("\\\n", " ").splitlines():
                    if writes_settings.search(line):
                        self.assertRegex(line, through_walk_settings)

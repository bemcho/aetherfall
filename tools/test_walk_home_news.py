#!/usr/bin/env python3
"""The Tree wall pick of the two news walks, read from their text: one shared definition, no pixel of their own."""
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest

from test_home_city_projection import write_synthetic_layout

TOOLS = Path(__file__).resolve().parent
PICK = TOOLS / "home_world_pick.sh"
NEWS = TOOLS / "walk_home_news.sh"
EUROPE = TOOLS / "walk_home_news_europe.sh"
STALE_PICKS = ("930:400",)




def installed_folder():
    """The installed release's city folder in the player's data, as city.rs INSTALLED names it."""
    city = (TOOLS.parent / "crates/aetherfall/src/home/art/city.rs").read_text()
    folder = re.search(r'^\s*folder_in_data: "([^"]+)",', city, re.MULTILINE)
    data = Path(os.environ.get("XDG_DATA_HOME", Path.home() / ".local/share"))
    return data / "aetherfall" / (folder[1] if folder else "city.rs names no folder_in_data")


INSTALLED_LAYOUT = Path(os.environ.get("AETHERFALL_CITY_LAYOUT_DIR", installed_folder()))
LAYOUT_MISSING = 3


def bash(script, *arguments, layout=None):
    env = dict(os.environ)
    if layout is not None:
        env["AETHERFALL_CITY_LAYOUT_DIR"] = str(layout)
    return subprocess.run(["bash", "-c", script, "bash", *arguments], capture_output=True, text=True, check=False, env=env)


def query(layout, *arguments):
    return bash('. "$1"; shift; world_city_query "$@"', str(PICK), *arguments, layout=layout)


def point(text):
    x, y = text.strip().split(":")
    return float(x), float(y)


def inside_by(polygon, spot, margin):
    """Whether `spot` lies in the convex `polygon` (corners in order) at least `margin` px from every edge."""
    sign = None
    for (ax, ay), (bx, by) in zip(polygon, polygon[1:] + polygon[:1]):
        side = (bx - ax) * (spot[1] - ay) - (by - ay) * (spot[0] - ax)
        length = ((bx - ax) ** 2 + (by - ay) ** 2) ** 0.5
        if sign is None:
            sign = 1 if side > 0 else -1
        if side * sign / length < margin:
            return False
    return True


class TreeWallPick(unittest.TestCase):
    def test_every_script_parses(self):
        for path in (PICK, NEWS, EUROPE):
            with self.subTest(path=path.name):
                self.assertEqual(bash('bash -n "$1"', str(path)).returncode, 0)

    def test_the_shared_definition_is_sourced_by_the_news_script_and_through_it_by_the_europe_script(self):
        self.assertIn('. "$(dirname "${BASH_SOURCE[0]}")/home_world_pick.sh"', NEWS.read_text())
        self.assertIn('. "$(dirname "$0")/walk_home_news.sh"', EUROPE.read_text())

    def test_neither_script_has_a_tree_wall_pixel_of_its_own(self):
        for path in (NEWS, EUROPE):
            text = path.read_text()
            with self.subTest(path=path.name):
                self.assertNotIn("world_tree_wall=", text)
                for pixel in (*STALE_PICKS, re.search(r"^world_tree_wall=(\S+)", PICK.read_text(), re.M).group(1)):
                    self.assertNotIn(pixel, text)

    def test_the_pick_is_clicked_then_waited_for_before_the_tree_wall_capture(self):
        for path in (NEWS, EUROPE):
            steps = re.findall(r'^steps="\$steps (.*)"$', path.read_text(), re.M)
            with self.subTest(path=path.name):
                pick = [step for step in steps if "tree_wall_pick_steps" in step]
                self.assertEqual(len(pick), 1)
                self.assertTrue(pick[0].endswith("sleep:0.5 shot:tree-wall"), pick[0])

    def test_the_shared_steps_click_the_pick_then_wait_for_the_game_to_log_it(self):
        result = bash('. "$1"; tree_wall_pick_steps', str(PICK))
        self.assertEqual(result.returncode, 0, result.stderr)
        pick = re.search(r"^world_tree_wall=(\S+)", PICK.read_text(), re.M).group(1)
        self.assertEqual(result.stdout, f"at:{pick} drag:1:0:0:0.1 waitlog:Home\\spicked\\stree_wall$:15")

    def test_the_pick_follows_the_digest_dismissal_in_each_walk(self):
        for path in (NEWS, EUROPE):
            text = path.read_text()
            with self.subTest(path=path.name):
                self.assertLess(text.index("key:Escape:0.1 sleep:0.5 shot:"), text.index("$(tree_wall_pick_steps)"))

    def test_the_open_assertion_is_kept_and_names_the_shared_pick(self):
        text = NEWS.read_text()
        for path in (NEWS, EUROPE):
            with self.subTest(path=path.name):
                self.assertIn("\ncheck_tree_wall_shots\n", path.read_text())
        self.assertIn("*-tree-wall.png|home-question-fund-funded.png) expected=open ;;", text)
        self.assertIn("os.environ['HOME_WALK_TREE_WALL_PICK']", text)
        self.assertNotIn("check pick 930:400", text)

    def test_the_europe_walk_reaches_apply_by_keys_whatever_the_number_of_settings_rows(self):
        text = EUROPE.read_text()
        self.assertNotRegex(text, r"(?m)^apply=|at:\$apply\b")
        definitions = "\n".join(
            re.search(pattern, text, re.M | re.S)[0]
            for pattern in (r"^rows_above_sources=\d+", r"^next_source=[^\n]+",
                            r"^apply_from_sources_row\(\) \{.*?^\}", r"^apply_next_set\(\) \{.*?^\}")
        )
        result = bash(f"set -eu\n{definitions}\napply_next_set europe")
        self.assertEqual(result.returncode, 0, result.stderr)
        steps = [step for step in result.stdout.split() if not step.startswith(("sleep:", "shot:"))]
        # Science news sources is the seventh row of the Game tab. Six Ups reach the first row,
        # one more wraps to Back and one more reaches Apply.
        self.assertEqual(steps[:11], ["at:868:407", "drag:1:0:0:0.1", *["key:Up:0.1"] * 8, "key:Return:0.1"])
        self.assertTrue(steps[11].startswith("waitlog:Home\\snews:\\ssource\\sset\\seurope$"), steps[11])

    def test_the_failure_message_is_given_the_shared_value_not_a_literal(self):
        self.assertIn('HOME_WALK_TREE_WALL_PICK="$world_tree_wall"', NEWS.read_text())


class InstalledFolder(unittest.TestCase):
    def test_the_layout_is_the_installed_release_not_the_retired_city_folder(self):
        self.assertIn("release-2c4e6706-r8e1/city", str(installed_folder()))
        self.assertNotIn("/home/bemcho", (TOOLS / "home_world_pick.sh").read_text())

    def test_the_pick_query_defaults_to_the_installed_folder_only(self):
        script = (TOOLS / "home_world_pick.sh").read_text()
        defaults = re.findall(r"\$HOME/\.local/share/aetherfall/([\w./-]+)", script)
        folder = installed_folder().relative_to(installed_folder().parents[1])
        self.assertTrue(defaults)
        self.assertEqual(set(defaults), {folder.as_posix()})


class SyntheticLayout(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory()
        cls.layout = write_synthetic_layout(cls.directory.name)

    @classmethod
    def tearDownClass(cls):
        cls.directory.cleanup()

    def ask(self, *arguments):
        result = query(self.layout, *arguments)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

    def test_the_focus_projects_to_the_middle_of_the_picture(self):
        x, y = point(self.ask("project", "0", "1600", "200"))
        self.assertAlmostEqual(x, 640, delta=0.1)
        self.assertAlmostEqual(y, 360, delta=0.1)

    def test_a_point_east_of_the_focus_moves_right_by_the_focal_scale(self):
        # Depth along the view axis is the 970 m distance; the focal length is 1 / tan(22.5 degrees).
        x, y = point(self.ask("project", "100", "1600", "200"))
        self.assertAlmostEqual(x, 640 + 100 * 2.41421356 * 360 / 970, delta=0.1)
        self.assertAlmostEqual(y, 360, delta=0.1)

    def test_the_library_anchor_is_the_layouts_marker_not_the_flat_tables(self):
        x, y = point(self.ask("library"))
        self.assertAlmostEqual(x, 640, delta=0.1)
        self.assertGreater(360, y)  # 20 m above the focus is higher in the picture

    def test_the_roof_is_four_corners_around_its_centre_and_picks_as_the_place(self):
        roof = [point(corner) for corner in self.ask("roof", "TreeWall").split()]
        self.assertEqual(len(roof), 4)
        centre = point(self.ask("project", "0", "1620", "200"))
        self.assertTrue(inside_by(roof, centre, 5), (roof, centre))
        self.assertEqual(self.ask("owner", f"{centre[0]}:{centre[1]}"), "TreeWall")

    def test_a_point_off_every_roof_picks_none(self):
        self.assertEqual(self.ask("owner", "20:20"), "none")

    def test_each_roof_is_picked_as_its_own_place(self):
        # The Vault's roof (40 x 40 m at 60 E, 200 S, 100 m up) is on the same ray row as the Tree wall's.
        x, y = point(self.ask("project", "60", "1700", "200"))
        self.assertEqual(self.ask("owner", f"{x}:{y}"), "Vault")

    def test_a_missing_layout_exits_three_naming_the_file(self):
        with tempfile.TemporaryDirectory() as empty:
            result = query(Path(empty), "library")
        self.assertEqual(result.returncode, LAYOUT_MISSING)
        self.assertIn(f"city layout missing: {empty}/table_city.ron", result.stderr)


class InstalledLayout(unittest.TestCase):
    """The shared pick against the installed Rock City layout. Skipped, with the reason, where it is not installed."""

    @classmethod
    def setUpClass(cls):
        probe = query(INSTALLED_LAYOUT, "library")
        if probe.returncode == LAYOUT_MISSING:
            raise unittest.SkipTest(probe.stderr.strip())
        assert probe.returncode == 0, probe.stderr
        cls.pick = point(re.search(r"^world_tree_wall=(\S+)", PICK.read_text(), re.M).group(1))

    def test_the_tree_wall_pick_is_inside_the_projected_roof_and_picks_the_tree_wall(self):
        roof = [point(corner) for corner in query(INSTALLED_LAYOUT, "roof", "TreeWall").stdout.split()]
        self.assertEqual(len(roof), 4)
        # The projection is good to about 3 px against the drawn chips, so the pick stays 4 px inside every edge.
        self.assertTrue(inside_by(roof, self.pick, 4), f"{self.pick} is not well inside the roof {roof}")
        owner = query(INSTALLED_LAYOUT, "owner", f"{self.pick[0]}:{self.pick[1]}")
        self.assertEqual(owner.stdout.strip(), "TreeWall")

    def test_a_pick_off_the_roof_is_refused(self):
        roof = [point(corner) for corner in query(INSTALLED_LAYOUT, "roof", "TreeWall").stdout.split()]
        self.assertFalse(inside_by(roof, (930, 400), 4))  # the flat table's footprint, bare ground in the city

    def test_the_library_marker_anchor_projects_over_the_tally_wall(self):
        # table_city.ron's library_marker (-62 E, 141 S, 1716 m), 80 m over the west arcade slab. The chip's line
        # ends on this point; where the chip stands is the label fan's (test_city_label_distribution.py).
        x, y = point(query(INSTALLED_LAYOUT, "library").stdout)
        self.assertAlmostEqual(x, 581.2, delta=1.5)
        self.assertAlmostEqual(y, 266.0, delta=1.5)



if __name__ == "__main__":
    os.environ.setdefault("PYTHONDONTWRITEBYTECODE", "1")
    unittest.main()

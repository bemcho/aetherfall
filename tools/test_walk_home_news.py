#!/usr/bin/env python3
"""The Tree wall pick of the two news walks, read from their text: one shared definition, no pixel of their own."""
import os
from pathlib import Path
import re
import subprocess
import unittest

TOOLS = Path(__file__).resolve().parent
PICK = TOOLS / "home_world_pick.sh"
NEWS = TOOLS / "walk_home_news.sh"
EUROPE = TOOLS / "walk_home_news_europe.sh"
STALE_PICKS = ("930:400",)


def bash(script, *arguments):
    return subprocess.run(["bash", "-c", script, "bash", *arguments], capture_output=True, text=True, check=False)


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

    def test_the_failure_message_is_given_the_shared_value_not_a_literal(self):
        self.assertIn('HOME_WALK_TREE_WALL_PICK="$world_tree_wall"', NEWS.read_text())


if __name__ == "__main__":
    os.environ.setdefault("PYTHONDONTWRITEBYTECODE", "1")
    unittest.main()

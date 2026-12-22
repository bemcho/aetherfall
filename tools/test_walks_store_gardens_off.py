"""Walks that compare or count over the city start with the gardens stored as Off."""

from pathlib import Path
import re
import unittest


TOOLS = Path(__file__).resolve().parent
# The line as `printf` is given it: an argument of its own, or a format with its newline.
STORED_OFF = re.compile(r"'game\.gardens = off(\\n)?'")
# A redirect that replaces a settings file. An append (`>>`) keeps what the file holds.
REPLACES_SETTINGS = re.compile(r'(?<![>\w=-])>(?![>&=])\s*"?[^\s";|&]*settings')
WALKS = (
    "walk_rock_sky.sh",
    "walk_splash.sh",
    "walk_render_scale.sh",
    "walk_home_saves.sh",
    "walk_home_question.sh",
    "walk_home_news.sh",
    "walk_home_news_europe.sh",
    "walk_frame_rate.sh",
    "walk_home_board.sh",
    "walk_rock_banners.sh",
)


def settings_writes(script):
    """The commands that write the settings file anew, each as one line."""
    code = "\n".join(
        line for line in script.splitlines() if not line.lstrip().startswith("#")
    )
    commands = code.replace("\\\n", " ").splitlines()
    return [command for command in commands if REPLACES_SETTINGS.search(command)]


class WalksStoreGardensOffTest(unittest.TestCase):
    def test_every_listed_walk_starts_with_the_gardens_off(self):
        for walk in WALKS:
            with self.subTest(walk=walk):
                path = TOOLS / walk
                self.assertTrue(path.is_file(), f"{walk} is missing")
                writes = settings_writes(path.read_text(encoding="utf-8"))
                self.assertTrue(writes, f"{walk} writes no settings")
                for command in writes:
                    self.assertRegex(command, STORED_OFF, walk)


if __name__ == "__main__":
    unittest.main()

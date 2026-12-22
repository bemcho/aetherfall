"""Walks that compare pictures of live Home store SMAA themselves, so the default does not matter:
under TAA no two captures of a still view are alike. These walks have no fake game of their own, so
each runs here up to its first launch, where the walker fails, and then its settings file is read.
"""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
SMAA = "game.gfx_aa = smaa"
PACK_HASH = "0123456789abcdef"

# A walk, the walker tags it has written settings for by its first launch, and what it needs by then.
WALKS = {
    "walk_frame_rate.sh": (("frame-rate",), ()),
    "walk_home_board.sh": (("home-board",), ("data/home/saves/board_day8.log",)),
    "walk_home_news.sh": (("home-news",), ("target/playtest/af-news",)),
    "walk_home_news_europe.sh": (("home-news-europe",), ("target/playtest/af-news",)),
    "walk_home_question.sh": (("home-question-fund", "home-question-reload"),
                              ("data/home/saves/say_people_win_test_pack.ron",
                               "data/home/saves/say_people_win_test_pack.log",
                               "target/playtest/af-headless")),
    "walk_home_saves.sh": (("home-saves-large",), ("data/home/saves/board_day8.ron",)),
}

# What each needed file holds: the staged save's log names the pack the fake af-headless writes.
CONTENTS = {
    "data/home/saves/say_people_win_test_pack.log": f"header pack={PACK_HASH}\n",
    "target/playtest/af-news": "#!/bin/sh\n",
    "target/playtest/af-headless": f"#!/bin/sh\necho 'test-pack: written pack={PACK_HASH}'\n",
}


def write_executable(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(0o700)


def build_tree(tree, needed):
    walker = tree / "integrations/roadside/walk/walk.sh"
    write_executable(walker, "#!/bin/sh\nexit 1\n")
    walker.with_name("x11_tools.py").write_text("print('helpers')\n")
    for name in needed:
        write_executable(tree / name, CONTENTS.get(name, "staged\n"))


class WalksStoreSmaa(unittest.TestCase):
    def test_each_walk_stores_smaa_before_its_first_launch(self):
        for script, (tags, needed) in WALKS.items():
            with self.subTest(script), tempfile.TemporaryDirectory() as directory:
                tree = Path(directory).resolve()
                build_tree(tree, needed)
                env = dict(os.environ, PWQ_TREE=str(tree), DF_FACTORY=str(tree))
                run = subprocess.run(["bash", TOOLS / script], cwd=tree, env=env, capture_output=True,
                                     text=True, timeout=60)
                self.assertNotEqual(run.returncode, 0, "the walker fails")
                for tag in tags:
                    settings = tree / f"target/playtest/walk-{tag}/data/aetherfall/settings.txt"
                    self.assertTrue(settings.exists(), f"{tag}: no settings file\n{run.stderr}")
                    self.assertIn(SMAA, settings.read_text().splitlines(), tag)


if __name__ == "__main__":
    unittest.main()

"""Tests for tools/check_sun_record.py, on the small made-up city of test_sun_record.py.
Run: python3 -B tools/test_check_sun_record.py
"""

from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path
import hashlib
import io
import json
import shutil
import tempfile
import unittest

import numpy as np

import test_sun_record as city_of_tests
from test_sun_record import CELLS, FORM, SIDE, Piece, glb

import check_sun_record as check
import pack
import record

SOURCES = (check.SUN_SOURCE, check.SHADER, check.WIND_RS, check.LAYOUT_RS)


def level_city():
    """A floor and a beam that runs across the seam: nothing ends on it."""
    return city_of_tests.City({"town": glb(Piece(city_of_tests.FLOOR), Piece(city_of_tests.BEAM))})


class Checked(unittest.TestCase):
    """One packed record of two joined squares; each test spoils a copy of it."""

    @classmethod
    def setUpClass(cls):
        cls.scratch = tempfile.TemporaryDirectory()
        folder = Path(cls.scratch.name)
        cls.release = level_city().write(folder / "release")
        with redirect_stderr(io.StringIO()):
            record.record(cls.release, folder / "record", CELLS, "mean", 4, FORM)
        cls.whole = folder / "packed"
        pack.pack(folder / "record", cls.whole)

    @classmethod
    def tearDownClass(cls):
        cls.scratch.cleanup()

    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.folder = Path(scratch.name)
        self.packed = self.folder / "packed"
        shutil.copytree(self.whole, self.packed)
        self.index = json.loads((self.packed / pack.INDEX).read_text())

    def faults(self, release=None, game=check.GAME):
        return check.faults(self.packed, release or self.release, FORM, game)

    def assert_fault(self, words: str, **where):
        found = self.faults(**where)
        self.assertTrue(any(words in one for one in found), f"no '{words}' in {found}")

    def write_index(self):
        (self.packed / pack.INDEX).write_text(json.dumps(self.index))

    def change_surfaces(self, change):
        """Changes the first surfaces picture and keeps the index's sum true."""
        path = self.packed / pack.SURFACE_PICTURES[0]
        picture = np.memmap(path, "<u2", "r+", shape=(2 * SIDE, 2 * SIDE, 4))
        change(picture)
        picture.flush()
        del picture
        self.index["pictures"][0]["sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
        self.write_index()

    def game_saying(self, source: str, old: str, new: str) -> Path:
        """A copy of the game's sources that the checker reads, with one of them changed."""
        game = self.folder / "game"
        for name in SOURCES:
            target = game / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(check.GAME / name, target)
        text = (game / source).read_text()
        self.assertIn(old, text)
        (game / source).write_text(text.replace(old, new))
        return game


class AGoodRecord(Checked):
    def test_it_has_no_fault_and_the_exit_code_is_nought(self):
        self.assertEqual(self.faults(), [])
        with redirect_stdout(io.StringIO()) as said:
            code = check.main([str(self.packed), str(self.release)], FORM)
        self.assertEqual(code, 0)
        self.assertIn("no fault", said.getvalue())


class Faults(Checked):
    def test_a_fault_gives_a_plain_line_and_an_exit_code(self):
        with redirect_stdout(io.StringIO()) as said:
            code = check.main([str(self.packed), str(self.release)])
        self.assertEqual(code, 1)
        self.assertIn("the grid is", said.getvalue())

    def test_an_index_that_is_missing(self):
        (self.packed / pack.INDEX).unlink()
        self.assert_fault("cannot be read")

    def test_another_format(self):
        self.index["format"] = 2
        self.write_index()
        self.assert_fault("the format is 2")

    def test_a_picture_that_was_changed(self):
        with (self.packed / pack.PLANT_PICTURES[0]).open("r+b") as file:
            file.write(b"\x00")
        self.assert_fault("plants-0.r8 has another sum")

    def test_a_picture_that_was_cut_short(self):
        with (self.packed / pack.SURFACE_PICTURES[1]).open("r+b") as file:
            file.truncate(100)
        self.assert_fault("surfaces-1.rgba16 is not")

    def test_a_city_that_changed_since(self):
        city = level_city()
        city.modules["new"] = glb(Piece(city_of_tests.sheet(29.0, 29.5, 18.5, 19.0, 0.5)))
        self.assert_fault("square 0,0: the city", release=city.write(self.folder / "release"))

    def test_a_game_whose_sun_stands_elsewhere(self):
        game = self.game_saying(check.SUN_SOURCE, "from_xyz(-3.0, 5.0, 2.0).looking_at",
                                "from_xyz(-3.0, 4.0, 2.0).looking_at")
        self.assert_fault("the record's sun is not the game's", game=game)

    def test_a_game_whose_wind_is_another(self):
        game = self.game_saying(check.SHADER, "mix(0.134,", "mix(0.14,")
        self.assert_fault("the wind's low_strength", game=game)

    def test_a_constant_that_can_no_longer_be_found(self):
        game = self.game_saying(check.WIND_RS, "const BREEZE: f32", "const WIND: f32")
        self.assert_fault("breeze cannot be found", game=game)

    def test_codes_that_give_heights_where_nothing_throws(self):
        self.index["squares"][0]["codes"]["first"]["low"] += 100.0
        self.write_index()
        self.assert_fault("square 0,0: the fine codes of first reach")

    def test_a_second_surface_above_the_first(self):
        self.index["squares"][0]["codes"]["second"]["low"] += 10.0
        self.write_index()
        self.assert_fault("second surfaces above the first")

    def test_joined_squares_that_do_not_meet(self):
        def darken(picture):
            column, row = self.index["squares"][1]["corner"]
            picture[row:row + SIDE, column, 3] = 0

        self.change_surfaces(darken)
        self.assert_fault("squares 0,0 and 1,0 do not meet")

    def test_an_empty_place_that_holds_something(self):
        def fill(picture):
            picture[SIDE + 1, 1] = 0

        self.change_surfaces(fill)
        self.assert_fault("the empty place 2")


if __name__ == "__main__":
    unittest.main()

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


def ragged_crown():
    """A plant of many small leaves at all heights from 1 to 2 m, as one model."""
    at_random = np.random.default_rng(7)
    leaves = [city_of_tests.leaf_quad(0.08, 0.0)
              + (at_random.uniform(-0.5, 0.5), at_random.uniform(0.5, 1.0),
                 at_random.uniform(-0.5, 0.5)) for _ in range(60)]
    model = city_of_tests.upright(np.concatenate(leaves))
    return city_of_tests.Species({"close": model, "detail": model}, 0.82, 0.0, 1.0)


def level_city():
    """A floor and a beam that runs across the seam, and a ragged plant over it: nothing ends on
    the seam."""
    crown = city_of_tests.plant(
        "crown", city_of_tests.rooted_under((31.2, 19.3), 1.5), wide=1.5, high=2.0)
    return city_of_tests.City(
        {"town": glb(Piece(city_of_tests.FLOOR), Piece(city_of_tests.BEAM))}, [crown],
        {"crown": ragged_crown()})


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

    def change_picture(self, number, change):
        """Changes one picture and keeps the index's sum true."""
        name = (*pack.SURFACE_PICTURES, *pack.PLANT_PICTURES)[number]
        path = self.packed / name
        surfaces = name in pack.SURFACE_PICTURES
        shape = (2 * SIDE, 2 * SIDE, 4) if surfaces else (2 * SIDE, 2 * SIDE)
        picture = np.memmap(path, "<u2" if surfaces else "u1", "r+", shape=shape)
        change(picture)
        picture.flush()
        del picture
        self.index["pictures"][number]["sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
        self.write_index()

    def test_each_value_that_is_missing_on_one_side_of_the_seam(self):
        def nothing(channel):
            return lambda line: line.__setitem__((slice(None), channel), pack.NOTHING)

        def other_share(mask, shift):
            def change(line):
                share = line[:, 3] >> shift & 255
                line[:, 3] = line[:, 3] & (0xFFFF ^ mask) | (share + 128) % 256 << shift

            return change

        def no_shade(line):
            line[:] = pack.NO_SHADE

        spoilers = {"first": (0, nothing(0)), "second": (0, nothing(1)), "leaf": (0, nothing(2)),
                    "share1": (0, other_share(0xFF00, 8)), "share2": (0, other_share(0x00FF, 0)),
                    "plants": (2, no_shade)}
        column, row = self.index["squares"][1]["corner"]
        for name, (number, spoil) in spoilers.items():
            with self.subTest(name):
                self.setUp()
                self.change_picture(number,
                                    lambda picture: spoil(picture[row:row + SIDE, column]))
                self.assert_fault(f"squares 0,0 and 1,0 do not meet in {name}")

    def test_plants_shifted_on_one_side_of_the_seam(self):
        column, row = self.index["squares"][1]["corner"]

        def shift(picture):
            line = picture[row:row + SIDE, column, 2]
            line[:] = np.roll(line.copy(), 60)

        self.change_picture(0, shift)
        self.assert_fault("squares 0,0 and 1,0 do not meet in leaf")

    def test_a_square_said_to_lie_elsewhere(self):
        self.index["squares"][0]["low_m"][0] += 64.0
        self.write_index()
        self.assert_fault("square 0,0 is said to lie at")

    def test_two_places_swapped(self):
        first, second = self.index["squares"]
        first["place"], second["place"] = second["place"], first["place"]
        self.write_index()
        self.assert_fault("square 0,0 has the place 1, not 0")
        self.assert_fault("square 1,0 has the place 0, not 1")

    def test_a_square_without_codes(self):
        del self.index["squares"][0]["codes"]
        self.write_index()
        self.assert_fault("squares[0].codes")

    def test_a_direction_of_two_numbers(self):
        self.index["sun"]["to_sun"] = [0.0, 1.0]
        self.write_index()
        self.assert_fault("sun.to_sun")

    def test_more_squares_than_the_pictures_hold(self):
        self.index["squares"] *= 4
        self.write_index()
        self.assert_fault("squares")
        with redirect_stdout(io.StringIO()) as said:
            code = check.main([str(self.packed), str(self.release)], FORM)
        self.assertEqual((code, len(said.getvalue().splitlines())), (1, 1))

    def test_a_suns_place_that_cannot_be_found_does_not_skip_the_other_checks(self):
        game = self.game_saying(check.SUN_SOURCE, "preview_light::PreviewSun", "PreviewSun")
        city = level_city()
        city.modules["new"] = glb(Piece(city_of_tests.sheet(29.0, 29.5, 18.5, 19.0, 0.5)))
        release = city.write(self.folder / "release")
        self.assert_fault("the sun's place cannot be found", game=game, release=release)
        self.assert_fault("square 0,0: the city", game=game, release=release)

    def test_an_empty_place_that_holds_something(self):
        def fill(picture):
            picture[SIDE + 1, 1] = 0

        self.change_surfaces(fill)
        self.assert_fault("the empty place 2")


if __name__ == "__main__":
    unittest.main()

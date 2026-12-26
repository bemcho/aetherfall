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


def upright_city():
    """As level_city, for two squares that lie one above the other in the sun plane."""
    crown = city_of_tests.plant(
        "crown", city_of_tests.rooted_under((30.0, 21.2), 1.5), wide=1.5, high=2.0)
    beam = city_of_tests.sheet(29.0, 29.5, 19.0, 23.0, 3.0)
    return city_of_tests.City(
        {"town": glb(Piece(city_of_tests.FLOOR), Piece(beam))}, [crown],
        {"crown": ragged_crown()})


class Checked(unittest.TestCase):
    """One packed record of two joined squares; each test spoils a copy of it."""

    city = staticmethod(level_city)
    cells = CELLS
    finer: dict = {}  # The files of --ground-models; none without the option.

    @classmethod
    def setUpClass(cls):
        cls.scratch = tempfile.TemporaryDirectory()
        folder = Path(cls.scratch.name)
        cls.release = cls.city().write(folder / "release")
        with redirect_stderr(io.StringIO()):
            record.record(cls.release, folder / "record", cls.cells, "mean", 4, FORM,
                          city_of_tests.finer_folder(folder / "finer", cls.finer))
        cls.whole = folder / "packed"
        pack.pack(folder / "record", cls.whole)

    @classmethod
    def tearDownClass(cls):
        cls.scratch.cleanup()

    def setUp(self):
        self.fresh_copy()

    def fresh_copy(self):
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

    def change_picture(self, number, change):
        """Changes one picture and keeps the index's sum true."""
        name = check.PICTURES[number]
        path = self.packed / name
        surfaces = name in pack.SURFACE_PICTURES
        shape = (2 * SIDE, 2 * SIDE, 4) if surfaces else (2 * SIDE, 2 * SIDE)
        picture = np.memmap(path, "<u2" if surfaces else "u1", "r+", shape=shape)
        change(picture)
        picture.flush()
        del picture
        self.index["pictures"][number]["sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
        self.write_index()

    def spoil_seam(self, value, grain="fine", axis=0, share=1.0):
        """Makes one value differ at every point of the far square's side of the seam, on this
        share of it from the seam's start: what is there goes, something comes where nothing is."""
        square = self.index["squares"][1]
        side = SIDE if grain == "fine" else SIDE // 5
        column, row = square["corner" if grain == "fine" else "coarse_corner"]
        count = round(share * side)
        points = ((slice(row, row + count), column) if axis == 0
                  else (row, slice(column, column + count)))
        # The second square lies in the first pictures, the coarse copies in the second.
        number = 0 if grain == "fine" else 1

        def heights(picture):
            channel = pack.HEIGHTS.index(value)
            held = picture[(*points, channel)]
            picture[(*points, channel)] = np.where(held == pack.NOTHING, 0, pack.NOTHING)

        def shares(picture):
            picture[(*points, 3)] ^= 0x8000 if value == "share1" else 0x0080

        def plants(picture):
            picture[points] = picture[points] ^ 0x80

        if value == "plants":
            self.change_picture(len(pack.SURFACE_PICTURES) + number, plants)
        else:
            self.change_picture(number, heights if value in pack.HEIGHTS else shares)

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


class SquaresOneAboveTheOther(Checked):
    city = staticmethod(upright_city)
    cells = ((0, 0), (0, 1))

    def test_a_good_record_has_no_fault(self):
        self.assertEqual(self.faults(), [])

    def test_each_value_that_is_spoilt_on_one_side_of_the_seam(self):
        for grain in ("fine", "coarse"):
            for name in record.VALUE_NAMES:
                with self.subTest(name, grain=grain):
                    self.fresh_copy()
                    self.spoil_seam(name, grain=grain, axis=1)
                    self.assert_fault(f"squares 0,0 and 0,1 do not meet in {name} of the {grain}")


class ShadeFromFinerModels(Checked):
    finer = {"crown.glb": ragged_crown().models["close"]}

    def test_a_good_record_has_no_fault_and_the_finer_files_are_said(self):
        with redirect_stdout(io.StringIO()) as said:
            code = check.main([str(self.packed), str(self.release)], FORM)
        self.assertEqual(code, 0)
        digest = hashlib.sha256(self.finer["crown.glb"]).hexdigest()
        self.assertIn(f"crown.glb, SHA-256 {digest}, which is not checked", said.getvalue())
        self.assertIn("no fault", said.getvalue())

    def test_a_list_that_is_not_the_one_of_the_record(self):
        for name, listed in (("another file", [{"name": "crown.glb", "sha256": "0" * 64}]),
                             ("no file", [])):
            with self.subTest(name):
                self.fresh_copy()
                self.index["ground_models"] = listed
                self.write_index()
                self.assert_fault("square 0,0: the city")

    def test_an_index_without_the_list(self):
        del self.index["ground_models"]
        self.write_index()
        self.assert_fault("ground_models")


class TheCityItWasMadeFor(Checked):
    REGISTER = "another city: the SHA-256 of its part register"
    GARDENS = "another city: the SHA-256 of its gardens' SHA256SUMS"

    def test_another_register(self):
        release = level_city().write(self.folder / "release")
        with (release / "city/release-2c4e6706/parts.json").open("ab") as register:
            register.write(b" ")
        found = self.faults(release=release)
        self.assertTrue(any(self.REGISTER in one for one in found), found)
        self.assertFalse(any(self.GARDENS in one for one in found), found)

    def test_other_gardens_are_the_only_fault(self):
        release = level_city().write(self.folder / "release")
        (release / "gardens/note.txt").write_text("new")
        city_of_tests.seal(release / "gardens")
        found = self.faults(release=release)
        self.assertEqual(len(found), 1, found)
        self.assertIn(self.GARDENS, found[0])

    def test_a_record_without_a_city(self):
        del self.index["city"]
        self.write_index()
        self.assert_fault("city is missing")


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
        self.index["format"] = 3
        self.write_index()
        self.assert_fault("the format is 3, not 2")

    def test_a_record_of_the_first_format_which_names_no_city(self):
        self.index["format"] = 1
        del self.index["city"]
        self.write_index()
        self.assertEqual(self.faults(), ["the format is 1, not 2"])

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

    def test_each_value_that_is_spoilt_on_one_side_of_the_seam(self):
        for grain in ("fine", "coarse"):
            for name in record.VALUE_NAMES:
                with self.subTest(name, grain=grain):
                    self.fresh_copy()
                    self.spoil_seam(name, grain=grain)
                    self.assert_fault(f"squares 0,0 and 1,0 do not meet in {name} of the {grain}")

    def test_a_plant_that_is_missing_on_one_side_of_the_seam(self):
        column, row = self.index["squares"][1]["corner"]

        def no_leaf(picture):
            picture[row:row + SIDE, column, pack.HEIGHTS.index("leaf")] = pack.NOTHING

        def no_shade(picture):
            picture[row:row + SIDE, column] = pack.NO_SHADE

        self.change_picture(0, no_leaf)
        self.change_picture(2, no_shade)
        for name in ("leaf", "plants"):
            self.assert_fault(f"squares 0,0 and 1,0 do not meet in {name}")

    def test_leaves_and_plants_have_a_tighter_limit_than_what_stands(self):
        # A tenth of the edge and three times the inside excuse what stands, not a plant.
        for name in ("leaf", "plants"):
            with self.subTest(name):
                self.fresh_copy()
                self.spoil_seam(name, share=0.15)
                self.assert_fault(f"squares 0,0 and 1,0 do not meet in {name}")
        for name in ("first", "share1"):
            with self.subTest(name):
                self.fresh_copy()
                self.spoil_seam(name, share=0.08)
                self.assertEqual(self.faults(), [])

    def test_a_house_wall_that_is_missing_on_one_side_of_a_coarse_seam(self):
        self.spoil_seam("first", grain="coarse", share=0.08)
        self.assert_fault("squares 0,0 and 1,0 do not meet in first of the coarse")

    def test_a_house_wall_that_is_moved_a_metre_on_one_side_of_a_coarse_seam(self):
        square = self.index["squares"][1]
        column, row = square["coarse_corner"]
        metre = round(1.0 / square["codes"]["first"]["step"])
        channel = pack.HEIGHTS.index("first")

        def move(picture):
            points = picture[row:row + round(0.08 * SIDE / 5), column, channel]
            held = points != pack.NOTHING
            self.assertTrue(held.all())
            points[:] = np.where(points > metre, points - metre, points + metre)

        self.change_picture(1, move)
        self.assert_fault("squares 0,0 and 1,0 do not meet in first of the coarse")

    def test_a_shadows_edge_along_a_coarse_seam_is_no_fault(self):
        for name in ("share1", "share2"):
            with self.subTest(name):
                self.fresh_copy()
                self.spoil_seam(name, grain="coarse", share=0.17)
                self.assertEqual(self.faults(), [])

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

        self.change_picture(0, fill)
        self.assert_fault("the empty place 2")


if __name__ == "__main__":
    unittest.main()

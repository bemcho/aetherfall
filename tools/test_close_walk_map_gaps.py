"""Small made-up ground only. No city file is read."""

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import numpy as np

import close_walk_map_gaps as gaps
import find_city_ways as ways
from test_find_city_ways import TILE, floor, level_land, wall, write_tiles

ALONG = ways.Line(0, 16, 4, 28, ways.Width(2))  # a way east along the row 16, 5 cells wide


def raised(west, north, east, south, up):
    return [tuple((x, y + up, z) for x, y, z in face) for face in floor(west, north, east, south)]


class GapTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.land = level_land(TILE, TILE)

    def gap(self, west, north, east, south):
        self.land.heights_cm[north : south + 1, west : east + 1] = ways.MISSING

    def closed(self, faces, water_runs=()):
        stone = write_tiles(self.folder, {(0, 0): faces}, water_runs)
        return gaps.with_gaps_closed(self.land, stone, [ALONG]).heights_cm

    def assert_refused(self, reason, faces, water_runs=()):
        with self.assertRaisesRegex(gaps.CannotClose, reason):
            self.closed(faces, water_runs)

    def test_a_wide_gap_under_the_way_gets_the_height_of_its_stone(self):
        self.gap(10, 0, 15, TILE - 1)
        rise = floor(0, 0, 12, TILE) + raised(12, 0, TILE, TILE, 0.2)
        self.land.heights_cm[:, 16:] = 20
        closed = self.closed(rise)
        self.assertEqual(closed[16, 9:17].tolist(), [0, 0, 0, 20, 20, 20, 20, 20])

    def test_no_other_cell_changes(self):
        self.gap(10, 0, 12, TILE - 1)
        self.land.heights_cm[16, 20] = 7
        before = self.land.heights_cm.copy()
        closed = self.closed(floor(0, 0, TILE, TILE))
        rows, columns = np.nonzero(closed != before)
        self.assertEqual((set(rows), set(columns)), ({14, 15, 16, 17, 18}, {10, 11, 12}))
        self.assertTrue((self.land.heights_cm == before).all(), "the map given stays as it is")

    def test_a_gap_without_stone_is_refused_by_its_place(self):
        self.gap(10, 16, 10, 16)
        self.assert_refused(r"\(10, 16\)", floor(0, 0, 10, TILE) + floor(11, 0, TILE, TILE))

    def test_stone_more_than_a_step_higher_is_refused(self):
        self.gap(10, 0, 12, TILE - 1)
        high = floor(0, 0, 10, TILE) + raised(10, 0, 13, TILE, 0.5) + floor(13, 0, TILE, TILE)
        self.assert_refused("no free stone", high)

    def test_a_gap_beside_a_wall_is_refused(self):
        self.gap(10, 16, 10, 16)
        self.assert_refused("no free stone", floor(0, 0, TILE, TILE) + wall((10.5, 15), (10.5, 18)))

    def test_a_gap_in_deep_water_is_refused(self):
        self.gap(10, 16, 10, 16)
        self.assert_refused("deep water", floor(0, 0, TILE, TILE), [(16, 10, 1)])

    def test_a_step_between_two_closed_ends_is_refused(self):
        """Each half is level with its own side, but nobody could go from one to the other."""
        self.gap(14, 0, 17, TILE - 1)
        self.land.heights_cm[:, 18:] = 60
        self.assert_refused("a step", floor(0, 0, 16, TILE) + raised(16, 0, TILE, TILE, 0.6))


class CommandTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.city, self.tiles = Path(folder.name, "city"), Path(folder.name, "walk/cells")
        self.city.mkdir()
        self.tiles.mkdir(parents=True)
        self.heights = np.full((400, ways.COLUMNS), ways.MISSING, "<i2")
        west, north = ways.NORTH_WEST
        self.row, self.column = -north, -west
        self.heights[self.row : self.row + TILE, self.column : self.column + TILE] = 0
        self.heights[self.row + 16, self.column + 10] = ways.MISSING
        self.before = self.heights.tobytes()
        (self.city / "heights.bin").write_bytes(self.before)
        write_tiles(self.tiles, {(0, 0): floor(0, 0, TILE, TILE)})

    def run_tool(self, *arguments):
        with redirect_stdout(StringIO()) as out, redirect_stderr(StringIO()) as err:
            code = gaps.main([str(self.city), *arguments])
        return code, out.getvalue() + err.getvalue()

    def test_it_writes_the_closed_map_and_names_each_cell(self):
        new = self.city.parent / "heights.bin"
        code, said = self.run_tool("--way", "4,16,28,16,2", "--write", str(new))
        self.assertEqual((code, said.count("(10, 16)")), (0, 1), said)
        self.heights[self.row + 16, self.column + 10] = 0
        self.assertEqual(new.read_bytes(), self.heights.tobytes())
        self.assertEqual((self.city / "heights.bin").read_bytes(), self.before)

    def test_it_never_writes_over_a_file(self):
        code, said = self.run_tool(
            "--way", "4,16,28,16,2", "--write", str(self.city / "heights.bin"))
        self.assertEqual(code, 2)
        self.assertIn("exists", said)
        self.assertEqual((self.city / "heights.bin").read_bytes(), self.before)

    def test_a_slanting_way_is_refused(self):
        new = self.city.parent / "new.bin"
        with self.assertRaises(SystemExit) as stopped, redirect_stderr(StringIO()) as said:
            gaps.main([str(self.city), "--way", "4,16,28,18,2", "--write", str(new)])
        self.assertEqual(stopped.exception.code, 2)
        self.assertIn("straight", said.getvalue())


if __name__ == "__main__":
    unittest.main()

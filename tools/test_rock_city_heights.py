"""Exercise the Rock City table format with synthetic route grids."""

import struct
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

import numpy as np

from rock_city_heights import encode_heights, write_height_table


def directions(height):
    return np.isfinite(height).astype(np.uint8)


class RockCityHeightsTests(unittest.TestCase):
    def test_row_order_and_little_endian_signed_values(self):
        # Source memory order and byte order must not affect the table layout.
        height = np.array([[1.25, 2.5, 3.75], [-4.25, 5.5, 6.75]], dtype=">f4", order="F")
        table = encode_heights(height, directions(height))
        self.assertEqual(table, struct.pack("<6h", 125, 250, 375, -425, 550, 675))

    def test_missing_cells_are_distinct_from_zero_and_negative_heights(self):
        height = np.array([[np.nan, 0.0], [-0.5, np.nan]])
        table = encode_heights(height, directions(height))
        self.assertEqual(struct.unpack("<4h", table), (-32768, 0, -50, -32768))

    def test_rounding_is_nearest_with_ties_to_even(self):
        height = np.array([[0.124, 0.125, 0.126, 0.375], [-0.124, -0.125, -0.126, -0.375]])
        table = encode_heights(height, directions(height))
        self.assertEqual(struct.unpack("<8h", table), (12, 12, 13, 38, -12, -12, -13, -38))

    def test_rounded_range_excludes_sentinel(self):
        limits = np.array([[-327.67, 327.67]])
        self.assertEqual(
            struct.unpack("<2h", encode_heights(limits, directions(limits))), (-32767, 32767)
        )
        for value in [-327.68, 327.68, np.finfo(np.float64).max]:
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, "must fit"):
                height = np.array([[value]])
                encode_heights(height, directions(height))

    def test_rejects_bad_height_arrays(self):
        for height, message in [
            (np.array([1.0, 2.0]), "two-dimensional"),
            (np.empty((1, 0)), "nonempty"),
            (np.array([[1]]), "floating-point"),
            (np.array([[np.inf, -np.inf]]), "finite values and NaN"),
            (np.array([[np.nan]]), "at least one street cell"),
        ]:
            with self.subTest(height=height), self.assertRaisesRegex(ValueError, message):
                encode_heights(height, directions(height))

    def test_rejects_bad_direction_arrays(self):
        height = np.array([[1.0, np.nan]])
        for direction, message in [
            (np.array([[1], [0]]), "height shape"),
            (np.array([[1.0, 0.0]]), "integer array"),
            (np.array([[0, 0]]), "must match"),
            (np.array([[1, 2]]), "must match"),
        ]:
            with self.subTest(direction=direction), self.assertRaisesRegex(ValueError, message):
                encode_heights(height, direction)

    def test_archive_conversion_is_repeatable_and_keeps_existing_output(self):
        with TemporaryDirectory() as temp:
            directory = Path(temp)
            routes = directory / "routes.npz"
            first = directory / "first.bin"
            second = directory / "second.bin"
            height = np.array([[1.25, np.nan, -0.5]], dtype=np.float32)
            np.savez(routes, height=height, direction=directions(height))

            write_height_table(routes, first)
            write_height_table(routes, second)
            self.assertEqual(first.read_bytes(), struct.pack("<3h", 125, -32768, -50))
            self.assertEqual(first.read_bytes(), second.read_bytes())
            with self.assertRaises(FileExistsError):
                write_height_table(routes, first)
            self.assertEqual(first.read_bytes(), second.read_bytes())

    def test_rejects_incomplete_archive_without_creating_output(self):
        with TemporaryDirectory() as temp:
            directory = Path(temp)
            routes = directory / "routes.npz"
            output = directory / "heights.bin"
            np.savez(routes, height=np.array([[1.0]]))

            with self.assertRaisesRegex(ValueError, "height and direction"):
                write_height_table(routes, output)
            self.assertFalse(output.exists())

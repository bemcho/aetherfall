#!/usr/bin/env python3
"""The Table projection (home_city_projection.py) against a synthetic city layout written to a temp directory.

The layout's answers are known by hand: a flat street at the city root (1600 m) under the opening focus
(0 E, 200 S, 970 m, 60 degrees), so the focus projects to the middle of the 1280x720 picture. No installed file is read.
"""
import io
import os
import re
import struct
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))
import home_city_projection as projection  # noqa: E402

ROOT = TOOLS.parent
FOCAL = 1 / 0.41421356237  # 1 / tan(22.5 degrees)
FLAT_STREET_CM = 0

# A 20 x 20 m TreeWall roof 20 m up, centred on the focus, and a taller 40 x 40 m Vault roof beside it.
SYNTHETIC_TABLE = """(
    camera: (start_focus_m: (0, 200), start_distance_m: 970),
    tally_wall: (library_marker: (0, 200, 1620)),
    roofs: [
        (place: Some(TreeWall), footprint: (min: (-20, 380), max: (20, 420)), foot_alt_m: 1600.0, alt_m: 1620.0), // garden
        (place: Some(Vault), footprint: (min: (100, 380), max: (140, 420)), foot_alt_m: 1600.0, alt_m: 1700.0), // tall
    ],
)
"""


def write_synthetic_layout(directory, table=SYNTHETIC_TABLE, cell_cm=FLAT_STREET_CM):
    """table_city.ron and a heights.bin whose every cell is `cell_cm`; returns the directory as a Path."""
    directory = Path(directory)
    (directory / "table_city.ron").write_text(table)
    (directory / "heights.bin").write_bytes(
        struct.pack("<h", cell_cm) * (projection.HEIGHT_COLUMNS * projection.HEIGHT_ROWS))
    return directory


def write_heights(directory, cells):
    """Overwrite heights.bin: every cell is no-street except the `{(east, south): cm}` cells."""
    grid = [projection.NO_STREET_CM] * (projection.HEIGHT_COLUMNS * projection.HEIGHT_ROWS)
    for (east, south), cm in cells.items():
        col, row = east + projection.HEIGHT_ORIGIN_EAST, south + projection.HEIGHT_ORIGIN_SOUTH
        grid[row * projection.HEIGHT_COLUMNS + col] = cm
    (Path(directory) / "heights.bin").write_bytes(struct.pack(f"<{len(grid)}h", *grid))


class SyntheticLayoutCase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.directory = tempfile.TemporaryDirectory()
        cls.layout_dir = write_synthetic_layout(cls.directory.name)
        cls.layout = projection.read_layout(cls.layout_dir)
        cls.camera = projection.opening_camera(cls.layout, projection.read_pitch_degrees(ROOT))

    @classmethod
    def tearDownClass(cls):
        cls.directory.cleanup()


class Camera(SyntheticLayoutCase):
    def test_the_focus_projects_to_the_middle_of_the_picture(self):
        x, y = projection.project(self.camera, 0, 1600, 200)
        self.assertAlmostEqual(x, 640, delta=0.01)
        self.assertAlmostEqual(y, 360, delta=0.01)

    def test_a_point_east_of_the_focus_moves_right_by_the_focal_scale(self):
        x, y = projection.project(self.camera, 100, 1600, 200)
        self.assertAlmostEqual(x, 640 + 100 * FOCAL * 360 / 970, delta=0.01)
        self.assertAlmostEqual(y, 360, delta=0.01)

    def test_a_point_above_the_focus_moves_up_the_picture(self):
        self.assertLess(projection.project(self.camera, 0, 1620, 200)[1], 360)

    def test_the_ray_through_a_projected_point_hits_the_point(self):
        target = (60.0, 1650.0, 150.0)
        x, y = projection.project(self.camera, *target)
        direction = projection.ray(self.camera, x, y)
        along = [(t - e) / d for t, e, d in zip(target, self.camera.eye, direction)]
        for step in along[1:]:
            self.assertAlmostEqual(step, along[0], delta=1e-6 * abs(along[0]))

    def test_the_focus_altitude_is_the_street_height_under_it(self):
        with tempfile.TemporaryDirectory() as directory:
            raised_layout = projection.read_layout(write_synthetic_layout(directory, cell_cm=760))
            raised = projection.opening_camera(raised_layout, projection.read_pitch_degrees(ROOT))
        self.assertAlmostEqual(raised.eye[1] - self.camera.eye[1], 7.6, places=9)


class RoofBoxes(SyntheticLayoutCase):
    def test_the_boxes_come_in_layout_order_with_half_metre_footprints(self):
        boxes = projection.roofs(self.layout.table)
        self.assertEqual([box.owner for box in boxes], ["TreeWall", "Vault"])
        self.assertEqual(boxes[0].low, (-10.0, 1600.0, 190.0))
        self.assertEqual(boxes[0].high, (10.0, 1620.0, 210.0))

    def test_a_box_without_a_place_is_owned_by_none(self):
        table = "roofs: [\n(place: None, footprint: (min: (0, 0), max: (2, 2)), foot_alt_m: 1.0, alt_m: 2.0)\n]"
        self.assertEqual([box.owner for box in projection.roofs(table)], ["none"])

    def test_a_table_without_roofs_is_refused(self):
        with self.assertRaisesRegex(projection.CityQueryError, "no roofs found"):
            projection.roofs("()")


class RayEntry(SyntheticLayoutCase):
    def box(self, owner):
        return next(box for box in projection.roofs(self.layout.table) if box.owner == owner)

    def centre_ray(self, place, height):
        box = self.box(place)
        x, y = projection.project(self.camera, (box.low[0] + box.high[0]) / 2, height, (box.low[2] + box.high[2]) / 2)
        return projection.ray(self.camera, x, y)

    def test_a_ray_through_a_roof_enters_it(self):
        box = self.box("TreeWall")
        self.assertIsNotNone(projection.entry(self.camera, box.low, box.high, self.centre_ray("TreeWall", 1620)))

    def test_a_ray_beside_a_roof_misses_it(self):
        box = self.box("TreeWall")
        self.assertIsNone(projection.entry(self.camera, box.low, box.high, self.centre_ray("Vault", 1700)))

    def test_a_ray_parallel_to_a_slab_and_outside_it_misses(self):
        box = self.box("TreeWall")
        outside = projection.entry(self.camera, box.low, box.high, (0.0, -1.0, 0.0))
        self.assertIsNone(outside)


class OwnerAt(SyntheticLayoutCase):
    def owner_of_point(self, east, height, south):
        x, y = projection.project(self.camera, east, height, south)
        return projection.owner_at(self.camera, projection.roofs(self.layout.table), x, y)

    def test_each_roof_is_picked_as_its_own_place(self):
        self.assertEqual(self.owner_of_point(0, 1620, 200), "TreeWall")
        self.assertEqual(self.owner_of_point(60, 1700, 200), "Vault")

    def test_a_point_off_every_roof_picks_none(self):
        self.assertEqual(projection.owner_at(self.camera, projection.roofs(self.layout.table), 20, 20), "none")

    def test_boxes_entered_at_the_same_distance_tie_by_list_order(self):
        twins = [projection.Roof("First", (-10.0, 1600.0, 190.0), (10.0, 1620.0, 210.0)),
                 projection.Roof("Second", (-10.0, 1600.0, 190.0), (10.0, 1620.0, 210.0))]
        self.assertEqual(projection.owner_at(self.camera, twins, 640, 360), "First")
        self.assertEqual(projection.owner_at(self.camera, twins[::-1], 640, 360), "Second")

    def test_the_nearer_box_wins_over_an_earlier_one_behind_it(self):
        behind = projection.Roof("Behind", (-10.0, 1600.0, 190.0), (10.0, 1620.0, 210.0))
        front = projection.Roof("Front", (-10.0, 1600.0, 230.0), (10.0, 1700.0, 250.0))  # nearer the eye, tall enough to be on the ray
        self.assertEqual(projection.owner_at(self.camera, [behind, front], 640, 360), "Front")


class RoofCorners(SyntheticLayoutCase):
    def test_a_roof_is_four_corners_at_its_top_in_order(self):
        corners = projection.roof_corners(projection.roofs(self.layout.table), "TreeWall", self.layout.table_file)
        self.assertEqual(corners, [(-10.0, 1620.0, 190.0), (10.0, 1620.0, 190.0), (10.0, 1620.0, 210.0),
                                   (-10.0, 1620.0, 210.0)])

    def test_a_place_without_exactly_one_box_is_refused_naming_the_count_and_file(self):
        with self.assertRaisesRegex(projection.CityQueryError, r"^0 boxes for Nowhere in .*table_city\.ron$"):
            projection.roof_corners(projection.roofs(self.layout.table), "Nowhere", self.layout.table_file)


class StreetHeight(unittest.TestCase):
    def layout_with(self, cells):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        write_synthetic_layout(directory.name)
        write_heights(directory.name, cells)
        return projection.read_layout(directory.name)

    def test_the_nearest_street_cell_gives_the_height_in_metres_over_the_city_root(self):
        layout = self.layout_with({(3, 200): 250, (9, 200): 900})
        self.assertEqual(projection.street_height_m(layout, 0, 200), 1602.5)

    def test_equal_distance_goes_to_the_cell_north_then_west(self):
        north, south = {(0, 199): 100, (0, 201): 200}, {(0, 201): 200}
        self.assertEqual(projection.street_height_m(self.layout_with(north), 0, 200), 1601.0)
        self.assertEqual(projection.street_height_m(self.layout_with(south), 0, 200), 1602.0)
        west_and_east = {(-1, 200): 300, (1, 200): 400}
        self.assertEqual(projection.street_height_m(self.layout_with(west_and_east), 0, 200), 1603.0)

    def test_a_nearer_cell_on_a_later_ring_beats_a_farther_one_on_an_earlier_ring_square(self):
        # (2, 2) is on ring 2 at squared distance 8; (3, 0) is on ring 3 at squared distance 9.
        layout = self.layout_with({(2, 202): 500, (3, 200): 600})
        self.assertEqual(projection.street_height_m(layout, 0, 200), 1605.0)

    def test_a_grid_with_no_street_is_refused_naming_the_point_and_file(self):
        layout = self.layout_with({})
        with self.assertRaisesRegex(projection.CityQueryError, r"^no street near 0, 200 in .*heights\.bin$"):
            projection.street_height_m(layout, 0, 200)


class ReadingTheLayout(unittest.TestCase):
    def test_a_missing_table_raises_the_typed_error_naming_the_file(self):
        with tempfile.TemporaryDirectory() as empty:
            with self.assertRaises(projection.CityLayoutMissing) as raised:
                projection.read_layout(empty)
        self.assertEqual(str(raised.exception), f"city layout missing: {empty}/table_city.ron")

    def test_missing_heights_are_named_too(self):
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / "table_city.ron").write_text(SYNTHETIC_TABLE)
            with self.assertRaisesRegex(projection.CityLayoutMissing, r"heights\.bin$"):
                projection.read_layout(directory)

    def test_the_pitch_is_read_from_the_camera_source(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "crates/aetherfall/src"
            source.mkdir(parents=True)
            (source / "camera.rs").write_text("pub const PITCH_DEG: f32 = 42.5;\n")
            self.assertEqual(projection.read_pitch_degrees(directory), 42.5)


class CommandLine(SyntheticLayoutCase):
    def run_cli(self, *arguments, layout_dir=None):
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = projection.main([str(ROOT), str(layout_dir or self.layout_dir), *arguments])
        return code, out.getvalue(), err.getvalue()

    def test_project_prints_one_decimal_x_colon_y(self):
        self.assertEqual(self.run_cli("project", "0", "1600", "200"), (0, "640.0:360.0\n", ""))

    def test_library_prints_the_markers_anchor(self):
        code, out, _ = self.run_cli("library")
        self.assertEqual(code, 0)
        self.assertRegex(out, r"^640\.0:\d+\.\d\n$")

    def test_owner_prints_the_place_or_none(self):
        self.assertEqual(self.run_cli("owner", "640:360")[1], "TreeWall\n")
        self.assertEqual(self.run_cli("owner", "20:20")[1], "none\n")

    def test_roof_prints_four_space_separated_corners(self):
        code, out, _ = self.run_cli("roof", "TreeWall")
        self.assertEqual(code, 0)
        self.assertRegex(out, r"^(\d+\.\d:\d+\.\d ){3}\d+\.\d:\d+\.\d\n$")

    def test_a_missing_layout_exits_three_naming_the_file(self):
        with tempfile.TemporaryDirectory() as empty:
            code, out, err = self.run_cli("library", layout_dir=empty)
        self.assertEqual((code, out), (3, ""))
        self.assertEqual(err, f"city layout missing: {empty}/table_city.ron\n")

    def test_an_unknown_query_exits_one_with_its_message(self):
        self.assertEqual(self.run_cli("frob"), (1, "", "unknown query frob\n"))

    def test_a_place_without_one_box_exits_one(self):
        code, out, err = self.run_cli("roof", "Nowhere")
        self.assertEqual((code, out), (1, ""))
        self.assertTrue(re.fullmatch(r"0 boxes for Nowhere in .*table_city\.ron\n", err), err)

    def test_missing_arguments_exit_one_instead_of_a_traceback(self):
        code, out, err = self.run_cli("project", "1")
        self.assertEqual((code, out, err), (1, "", "project needs 3 argument(s), got 1\n"))


if __name__ == "__main__":
    os.environ.setdefault("PYTHONDONTWRITEBYTECODE", "1")
    unittest.main()

"""Small made-up ground only. No city, garden or furniture file is read."""

from contextlib import redirect_stderr, redirect_stdout
import hashlib
from io import StringIO
import json
import math
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import numpy as np

from bake_walk_tiles import file_name, packed
import find_city_ways as ways
from walk_water import RUN, WATER_HEADER, WATER_MAGIC

ORIGIN = (-100, -50)


def ground(rows=30, columns=50):
    return ways.Ground(np.zeros((rows, columns), np.int32), ORIGIN)


def area_of(land, people=4):
    rows, columns = land.heights_cm.shape
    west, north = land.north_west
    return ways.Area("the meadow", people, (west, north, west + columns - 1, north + rows - 1))


def runs_on(land, circles=(), people=4):
    return ways.find_ways(land, list(circles), (area_of(land, people),))[0].runs


def cells_beside(run):
    """Every cell of the run and of the people who walk on it, as (column, row) from the corner."""
    (west, north), (east, south) = run
    for x in range(west - ways.WAY_CELLS, east + ways.WAY_CELLS + 1):
        for z in range(north - ways.WAY_CELLS, south + ways.WAY_CELLS + 1):
            yield x - ORIGIN[0], z - ORIGIN[1]


def plant(species="bush", elevation=0.0, scale=(1.0, 1.0)):
    tier = {"detail": elevation}
    return {
        "species": species,
        "east": -60.5,
        "south": -20.5,
        "elevation": tier,
        "scale": {"detail": list(scale)},
    }


def model(height, base=0.0, radius=2.0):
    return {"detail": {"base": base, "height": height, "radius": radius}}


class GamesStepTests(unittest.TestCase):
    def source(self, text):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        path = Path(folder.name, "city.rs")
        path.write_text(text)
        return path

    def test_the_games_source_says_how_high_a_step_may_be(self):
        source = self.source("const COLUMNS: u32 = 985;\nconst MAX_STEP_CM: u32 = 41;\n")
        self.assertEqual(ways.games_max_step_cm(source), 41)

    def test_a_source_without_the_step_is_an_error(self):
        with self.assertRaisesRegex(ways.CannotFindWays, "MAX_STEP_CM"):
            ways.games_max_step_cm(self.source("// const MAX_STEP_CM: u32 = 41;\n"))


class GroundTests(unittest.TestCase):
    def test_runs_are_straight_joined_and_on_whole_ground(self):
        land = ground(rows=45, columns=45)
        land.heights_cm[25:, 25:] = ways.MISSING
        runs = runs_on(land, people=4)
        self.assertGreater(len(runs), 1)
        for run in runs:
            (west, north), (east, south) = run
            self.assertTrue((west == east) != (north == south), run)
            for column, row in cells_beside(run):
                self.assertEqual(land.heights_cm[row, column], 0, run)

    def test_no_run_passes_a_step_that_people_cannot_take(self):
        for rise, is_split in ((ways.MAX_STEP_CM, False), (ways.MAX_STEP_CM + 1, True)):
            with self.subTest(rise=rise):
                land = ground(columns=56)
                land.heights_cm[:, 28:] = rise
                step = ORIGIN[0] + 28
                crosses = any(run[0][0] < step <= run[1][0] for run in runs_on(land))
                self.assertEqual(crosses, not is_split)

    def test_a_step_counts_only_when_both_its_cells_are_beside_the_way(self):
        land = ground(rows=40, columns=40)
        land.heights_cm[:, 20:] = 100
        free = ways.without_steps(land, 5, 5)[20]
        # The step lies between the columns 19 and 20.
        nearest = [bool(free[column]) for column in (14, 15, 24, 25)]
        self.assertEqual(nearest, [True, False, False, True])

    def test_steps_across_a_corner_count(self):
        for corner in ((21, 21), (21, 19)):
            with self.subTest(corner=corner):
                land = ground(rows=40, columns=40)
                land.heights_cm[20, 20] = 30
                land.heights_cm[corner] = -10
                self.assertFalse(ways.without_steps(land, 5, 5)[20, 20])

    def test_a_dead_end_lies_where_a_party_stands_level(self):
        land = ground(columns=70)
        # A slope without a single step that is too high, but too steep to stand on.
        land.heights_cm[:, 45:] = np.arange(25) * 10
        for run in runs_on(land):
            # Level enough up to column 51. A place beside the way may lie ROW before its end.
            self.assertLess(run[1][0], ORIGIN[0] + 51 + ways.ROW - ways.PARTY_REACH + 1)

    def test_an_area_without_room_is_an_error_with_its_name(self):
        with self.assertRaisesRegex(ways.CannotFindWays, "the meadow has no room"):
            runs_on(ground(rows=10))

    def test_a_file_with_a_broken_row_is_refused(self):
        with TemporaryDirectory() as folder:
            path = Path(folder) / "heights.bin"
            path.write_bytes(bytes(2 * ways.COLUMNS + 2))
            with self.assertRaisesRegex(ways.CannotFindWays, "no whole rows"):
                ways.Ground.read(path)


class ThingsInTheWayTests(unittest.TestCase):
    def test_no_run_comes_nearer_to_a_thing_than_a_ways_half_width(self):
        circle = ways.Circle(-60.0, -40.0, 4.0)
        runs = runs_on(ground(), [circle])
        for (west, north), (east, south) in runs:
            nearest = min(max(west, circle.east), east), min(max(north, circle.south), south)
            apart = math.dist(nearest, (circle.east, circle.south))
            self.assertGreaterEqual(apart, circle.radius + ways.WAY_CELLS)

    def test_things_near_a_way_are_written_and_far_ones_are_not(self):
        run = ((-60, 0), (0, 0))
        beside = ways.Circle(-30.0, 14.0, 1.0)
        past_the_end = ways.Circle(12.0, 0.0, 1.0)
        far = ways.Circle(-30.0, 40.0, 1.0)
        self.assertEqual(
            ways.circles_near([beside, far, past_the_end], [run]), [beside, past_the_end]
        )

    def test_a_circle_within_a_larger_one_is_left_out(self):
        large, small = ways.Circle(0.0, 0.0, 3.0), ways.Circle(1.0, 0.0, 1.0)
        beside = ways.Circle(3.0, 0.0, 1.0)
        self.assertEqual(ways.without_covered([small, beside, large]), [large, beside])

    def test_a_written_circle_covers_the_true_one(self):
        for circle in (ways.Circle(1.05, -2.349, 0.7), ways.Circle(-0.449, 7.75, 2.0)):
            self.assertTrue(circle.lies_in(circle.as_written()), circle)

    def test_a_turned_piece_of_furniture_is_covered_in_real_metres(self):
        row = dict(id="bench", east="10", south="20", width_m="2.0", depth_m="0.5")
        for turn in (0.0, math.pi / 2, 0.6):
            circles = ways.furniture_circles([{**row, "yaw_rad": str(turn)}])
            for along in (-3.0, 0.0, 3.0):
                for aside in (-0.75, 0.75):
                    east = 10 + along * math.cos(turn) + aside * math.sin(turn)
                    south = 20 - along * math.sin(turn) + aside * math.cos(turn)
                    self.assertTrue(
                        any(
                            math.dist((east, south), (one.east, one.south)) <= one.radius + 1e-6
                            for one in circles
                        ),
                        (turn, along, aside),
                    )

    def test_furniture_without_a_number_is_refused_by_name(self):
        row = dict(id="01-B1", east="x", south="0", yaw_rad="0", width_m="1", depth_m="1")
        with self.assertRaisesRegex(ways.CannotFindWays, "01-B1"):
            ways.furniture_circles([row])


class PlantTests(unittest.TestCase):
    def test_only_a_body_between_shin_and_head_is_in_the_way(self):
        for name, species, is_in_the_way in (
            ("grass", model(height=ways.SHIN), False),
            ("bush", model(height=ways.SHIN + 0.1), True),
            ("crown over the head", model(height=5.0, base=ways.HEAD), False),
            ("low crown", model(height=5.0, base=ways.HEAD - 0.1), True),
        ):
            with self.subTest(name):
                circle = ways.plant_circle(plant(), species, None, 0.0)
                self.assertEqual(circle is not None, is_in_the_way)

    def test_a_plants_scale_and_the_ground_under_people_count(self):
        species = model(height=1.0)
        self.assertEqual(ways.plant_circle(plant(scale=(1.5, 1.0)), species, None, 0.0).radius, 3.0)
        self.assertIsNone(ways.plant_circle(plant(scale=(1.0, 0.5)), species, None, 0.0))
        # The same plant with its foot below the paving no longer reaches a shin.
        self.assertIsNone(ways.plant_circle(plant(elevation=-0.5), species, None, 0.0))

    def test_a_plant_beside_the_walk_map_counts_from_its_own_foot(self):
        self.assertIsNotNone(ways.plant_circle(plant(elevation=40.0), model(1.0), None, None))

    def test_the_sheets_of_the_beds_are_no_plants(self):
        self.assertEqual(ways.plant_circles([plant("bed-earth-m1p0")], {}, {}, ground()), [])


# A trunk one half wide up to a height of 3, a crown three wide from 4 to 9, and a branch from the
# trunk's top to the crown's edge.
TREE_CORNERS = [(0.5, 0, 0), (0, 0, 0.5), (0.5, 3, 0), (3, 4, 0), (0, 4, 3), (0, 9, 0)]
TREE_FACES = [(0, 1, 2), (2, 3, 4), (3, 4, 5)]
TREE = {"detail": {"base": 0.0, "height": 9.0, "radius": 3.0}}


def glb(corners, faces):
    points = np.array(corners, "<f4").tobytes()
    indices = np.array(faces, "<u4").tobytes()
    document = {
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": len(corners), "type": "VEC3"},
            {"bufferView": 1, "componentType": 5125, "count": 3 * len(faces), "type": "SCALAR"},
        ],
        "bufferViews": [
            {"buffer": 0, "byteLength": len(points)},
            {"buffer": 0, "byteOffset": len(points), "byteLength": len(indices)},
        ],
    }
    text = json.dumps(document).encode()
    text += b" " * (-len(text) % 4)
    data = points + indices
    chunks = struct.pack("<I4s", len(text), b"JSON") + text
    chunks += struct.pack("<I4s", len(data), b"BIN\0") + data
    return struct.pack("<4sII", b"glTF", 2, 12 + len(chunks)) + chunks


class TreeTests(unittest.TestCase):
    def test_a_crown_begins_with_the_lowest_face_that_reaches_past_the_trunk(self):
        crown = ways.Crown.of(np.array(TREE_CORNERS, float), np.array(TREE_FACES))
        self.assertEqual(crown, ways.Crown(begins=3.0, trunk=0.5))

    def test_a_crown_over_the_head_is_walked_under_and_one_that_hangs_lower_is_not(self):
        crown = ways.Crown(begins=3.0, trunk=0.5)
        over_the_head = ways.HEAD / crown.begins
        for name, high, known, radius in (
            ("over the head", over_the_head, crown, 0.5),
            ("lower", over_the_head * 0.99, crown, 3.0),
            ("not known", over_the_head, None, 3.0),
        ):
            with self.subTest(name):
                circle = ways.plant_circle(plant(scale=(2.0, high)), TREE, known, 0.0)
                self.assertAlmostEqual(circle.radius, 2.0 * radius)

    def test_the_foot_of_a_tree_counts_for_the_height_of_its_crown(self):
        crown = ways.Crown(begins=3.0, trunk=0.5)
        tree = plant(elevation=1.0, scale=(1.0, (ways.HEAD - 1.0) / crown.begins))
        self.assertEqual(ways.plant_circle(tree, TREE, crown, 0.0).radius, 0.5)
        self.assertEqual(ways.plant_circle(tree, TREE, crown, 1.0).radius, 3.0)

    def test_the_crown_is_read_from_the_model_and_unknown_without_one(self):
        with TemporaryDirectory() as folder:
            models = Path(folder) / "species" / "detail"
            models.mkdir(parents=True)
            (models / "oak.glb").write_bytes(glb(TREE_CORNERS, TREE_FACES))
            with redirect_stderr(StringIO()) as said:
                crowns = ways.crowns_in(Path(folder), {"species": {"oak": TREE, "elm": TREE}})
        self.assertEqual(crowns, {"oak": ways.Crown(3.0, 0.5), "elm": None})
        self.assertIn("no model of elm", said.getvalue())
        self.assertNotIn("oak", said.getvalue())

    def test_a_tree_among_the_furniture_is_a_plant_of_its_species(self):
        row = dict(id="01-O-1", piece="O", east="4", south="5", elevation="2")
        row |= dict(height_m="6.0", lateral_scale="1.5")
        bench = dict(id="01-B-1", piece="B1")
        (tree,) = ways.trees_among([bench, row], {"holm-oak-wide": TREE})
        self.assertEqual((tree["east"], tree["south"]), (4.0, 5.0))
        self.assertEqual(tree["elevation"], {"detail": 2.0})
        self.assertEqual(tree["scale"], {"detail": [1.5, 6.0 * ways.UNITS_PER_M / 9.0]})

    def test_a_tree_without_a_height_is_refused_by_name(self):
        row = dict(id="01-O-1", piece="O", east="4", south="5", elevation="2", height_m="")
        with self.assertRaisesRegex(ways.CannotFindWays, "01-O-1"):
            ways.trees_among([row], {"holm-oak-wide": TREE})


class NetTests(unittest.TestCase):
    def test_the_places_of_one_way_on_open_ground(self):
        site = ways.Site.of(ground(rows=80, columns=120), [])
        line = ways.Line(0, 0, -70, -30)
        for_parties, for_alone = ways.places_on(site, [line])
        # One past each end and four beside it. Between those there is no room for one more.
        self.assertEqual(for_parties, 2 * 5)
        self.assertGreater(for_alone, 0)

    def test_a_net_with_a_dead_end_without_a_place_has_none_at_all(self):
        # Ground just wide enough for the way itself.
        site = ways.Site.of(ground(rows=2 * ways.WAY_CELLS + 1, columns=120), [])
        line = ways.Line(0, ORIGIN[1] + ways.WAY_CELLS, ORIGIN[0] + 5, ORIGIN[0] + 114)
        self.assertEqual(ways.places_on(site, [line]), (0, 0))

    def test_only_places_that_a_trip_leads_to_are_counted(self):
        def stop(along, lane=0, node=(0, 0)):
            return ways.Stop(ways.Place((along, 0), (along, 9), ways.PARTY_REACH), lane, node)

        first, near, far, far_too = stop(0), stop(10), stop(20), stop(24)
        joined = ways.joined_by_trips([first, near, far, far_too])
        self.assertCountEqual(joined, [first, far, far_too])
        self.assertEqual(ways.joined_by_trips([first, near]), [])

    def test_a_trip_round_a_corner_needs_room_on_both_sides_of_it(self):
        def stop(turn, lane):
            return ways.Stop(ways.Place(turn, turn, ways.PARTY_REACH), lane, (0, 0))

        round_the_corner = stop((0, 10), 1)
        self.assertTrue(stop((10, 0), 0).is_a_trip_to(round_the_corner))
        self.assertFalse(stop((9, 0), 0).is_a_trip_to(round_the_corner))

    def test_nobody_turns_off_a_short_line_before_its_end(self):
        for length, places in ((21, 3), (22, 5)):
            with self.subTest(length=length):
                line = ways.Line(0, 0, 0, length)
                self.assertEqual(len(ways.places_at_end(line, line.end)), places)

    def test_a_thing_is_measured_from_where_people_wait_and_not_from_the_cell(self):
        land = ground(rows=60)
        place = ways.Place((-70, -30), (-70, -20.5), ways.PARTY_REACH)
        keeps = ways.PARTY_REACH + ways.BETWEEN_PARTIES
        for apart, is_carried in ((keeps + 0.01, True), (keeps - 0.1, False)):
            with self.subTest(apart=apart):
                circle = ways.Circle(-70.0, -20.5 + apart + 1.0, 1.0)
                self.assertEqual(ways.Site.of(land, [circle]).carries(place), is_carried)

    def test_runs_side_by_side_leave_room_between_them(self):
        runs = runs_on(ground(rows=50), people=4)
        level = sorted(north for (_, north), (_, south) in runs if north == south)
        self.assertGreater(len(level), 1)
        for one, other in zip(level, level[1:]):
            self.assertGreaterEqual(other - one, ways.LEAST_APART)

    def test_the_same_ground_gives_the_same_ways(self):
        self.assertEqual(runs_on(ground()), runs_on(ground()))


TILE = 32
REGISTER = bytes(range(32))


def quad(a, b, c, d):
    return [(a, b, c), (a, c, d)]


def floor(west, north, east, south):
    """Triangles of level stone that face up."""
    return quad((west, 0, north), (west, 0, south), (east, 0, south), (east, 0, north))


def wall(start, end, height=3.0):
    """Triangles of an upright wall from one point (east, south) to another."""
    (west, north), (east, south) = start, end
    return quad((west, 0, north), (east, 0, south), (east, height, south), (west, height, north))


def write_tiles(folder, faces_of_cells, water_runs=()):
    """A walking tile for each cell (east, south) and deep water on the runs (south, east, points)."""
    cells = []
    for cell, faces in faces_of_cells.items():
        name = file_name(cell)
        raw = packed(np.array(faces, float), REGISTER, cell, name)
        (folder / name).write_bytes(raw)
        cells.append({"east": cell[0], "south": cell[1], "file": name})
    index = {"cell_units": TILE, "register_sha256": REGISTER.hex(), "cells": cells}
    (folder / "cells.json").write_text(json.dumps(index))
    runs = np.array(list(water_runs), RUN)
    points = int(runs["points"].sum())
    header = WATER_HEADER.pack(WATER_MAGIC, REGISTER, REGISTER, 1, 0.0, 128, len(runs), points)
    (folder / "deep.water").write_bytes(header + runs.tobytes())
    return ways.Stone(folder)


def level_land(rows, columns):
    return ways.Ground(np.zeros((rows, columns), np.int32), (0, 0))


class NarrowWayTests(unittest.TestCase):
    def test_a_full_way_has_the_measures_it_always_had(self):
        full = ways.FULL
        self.assertEqual(full.side(ways.PARTY_REACH), 9.5)
        measures = full.clear_of_a_corner, full.least_trip, full.least_trip_to_a_corner
        self.assertEqual(measures, (11, 20, 10))
        self.assertAlmostEqual(full.waits_within, 14.9)

    def test_a_narrow_way_measures_from_its_own_width(self):
        narrow = ways.Width(2)
        self.assertEqual(narrow.side(ways.PARTY_REACH), 9.0)
        self.assertAlmostEqual(narrow.side(ways.ALONE_REACH), 2 + ways.ALONE_REACH)
        measures = narrow.clear_of_a_corner, narrow.least_trip, narrow.least_trip_to_a_corner
        self.assertEqual(measures, (5, 8, 4))

    def test_single_file_keeps_room_for_the_whole_body_off_centre(self):
        land = level_land(40, 40)
        narrow = ways.Width(2)
        for gap, expected in ((2.5, False), (2.52, True)):
            with self.subTest(gap=gap):
                obstacle = ways.Circle(20., 20. + gap + .5, .5)
                site = ways.Site.of(land, [obstacle], narrow)
                self.assertEqual(site.open[20, 20], expected)

    def test_only_a_narrow_area_is_written_with_its_half_width(self):
        def of(name, width):
            area = ways.Area(name, 1, width=width)
            return ways.AreaWays(area, [((0, 0), (20, 0))], [], (2, 0))

        with TemporaryDirectory() as folder:
            source = Path(folder) / "heights.bin"
            source.write_bytes(b"")
            text = ways.streets_ron([of("wide", ways.FULL), of("thin", ways.Width(2))], [source])
        wide, thin = text.split('name: "thin"')
        self.assertNotIn("half_width:", wide.split('name: "wide"')[1])
        self.assertIn("half_width: 2,", thin)

    def test_areas_whose_people_could_meet_are_refused(self):
        def of(name, south):
            return ways.AreaWays(ways.Area(name, 1), [((0, south), (20, south))], [], (2, 0))

        apart = ways.LEAST_BETWEEN_AREAS
        ways.keep_apart([of("one", 0), of("other", apart)])
        with self.assertRaisesRegex(ways.CannotFindWays, "one and other are too near"):
            ways.keep_apart([of("one", 0), of("other", apart - 1)])


class StoneTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def test_a_cell_is_blocked_without_a_floor_at_a_post_and_in_deep_water(self):
        # The floor ends at east 24, a post stands in the cell (10, 10), and three cells of the
        # row 5 lie under water.
        faces = floor(0, 0, 24, TILE) + wall((10.5, 10.0), (10.5, 11.0))
        stone = write_tiles(self.folder, {(0, 0): faces}, [(5, 3, 3)])
        land = level_land(TILE, TILE)
        land.heights_cm[20, 28] = ways.MISSING
        blocked = stone.blocked(land, (0, 0, TILE - 1, TILE - 1))
        for east, south, is_blocked in (
            (10, 10, True),
            (8, 10, False),
            (27, 20, True),
            (28, 20, False),
            (22, 20, False),
            (3, 5, True),
            (5, 5, True),
            (6, 5, False),
        ):
            with self.subTest(cell=(east, south)):
                self.assertEqual(bool(blocked[south, east]), is_blocked)

    def test_only_the_edge_of_blocked_ground_becomes_things(self):
        blocked = np.zeros((5, 5), bool)
        blocked[1:4, 1:4] = True
        circles = ways.stone_circles(blocked, level_land(5, 5))
        self.assertEqual(len(circles), 8)
        self.assertNotIn((2.5, 2.5), [(one.east, one.south) for one in circles])

    def test_ways_on_stone_keep_off_it_and_name_it_as_things(self):
        # A wall across the whole ground that the walk map does not know of.
        cells = [(east, south) for east in (0, 1) for south in (0, 1)]
        faces = {
            (east, south): floor(east * TILE, south * TILE, (east + 1) * TILE, (south + 1) * TILE)
            for east, south in cells
        }
        for east in (0, 1):
            faces[(east, 1)] += wall((east * TILE, 40.5), ((east + 1) * TILE, 40.5))
        stone = write_tiles(self.folder, faces)
        area = ways.Area("the yard", 1, (0, 0, 63, 63), width=ways.Width(2), on_stone=True)
        (found,) = ways.find_ways(level_land(64, 64), [], (area,), stone)
        for (_, north), (_, south) in found.runs:
            self.assertFalse(north - 2 <= 40 <= south + 2, found.runs)
        self.assertGreater(len(found.in_the_way), 0)

    def test_an_area_on_stone_without_walking_tiles_is_an_error(self):
        area = ways.Area("the yard", 1, (0, 0, 39, 39), on_stone=True)
        with self.assertRaisesRegex(ways.CannotFindWays, "the yard"):
            ways.find_ways(level_land(40, 40), [], (area,))


class LinkTests(unittest.TestCase):
    """A meadow of full width in the north of a stone floor, and a narrow way south from it."""

    LINK = ((32, 12), (32, 56))

    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def found(self, *links, posts=()):
        faces = {
            (east, south): floor(east * TILE, south * TILE, (east + 1) * TILE, (south + 1) * TILE)
            for east in (0, 1)
            for south in (0, 1)
        }
        for east, south in posts:
            tile = east // TILE, south // TILE
            faces[tile] += wall((east + 0.5, south), (east + 0.5, south + 1))
        stone = write_tiles(self.folder, faces)
        links = tuple((link, ways.Width(2)) for link in links or (self.LINK,))
        meadow = ways.Area("the meadow", 2, (0, 0, 63, 24), links=links)
        guests = ways.Area("the lane", 1, lives_with="the meadow")
        with patch.object(ways, "net_in", lambda site, area: [ways.Line(0, 12, 12, 52)]):
            return ways.find_ways(level_land(64, 64), [], (meadow, guests), stone)

    def test_a_link_is_written_as_a_narrow_way_of_its_area(self):
        meadow, lane = self.found(posts=[(37, 40)])
        self.assertEqual(meadow.links, [(self.LINK, ways.Width(2))])
        self.assertEqual((lane.runs, lane.links, lane.in_the_way), ([], [], []))
        things = [(one.east, one.south) for one in meadow.in_the_way]
        self.assertTrue(any(abs(e - 37.5) < 1 and abs(s - 40.5) < 1 for e, s in things), things)
        source = self.folder / "heights.bin"
        source.write_bytes(b"")
        meadow_text, lane_text = ways.streets_ron([meadow, lane], [source]).split(
            'name: "the lane"'
        )
        self.assertIn("(run: ((32, 12), (32, 56)), half_width: 2),", meadow_text)
        self.assertIn('lives_with: Some("the meadow"),', lane_text)
        self.assertNotIn("runs: [", lane_text)

    def test_a_link_that_stone_stands_in_is_an_error(self):
        with self.assertRaisesRegex(ways.CannotFindWays, "the meadow: a link is not free at 32, 37"):
            self.found(posts=[(32, 40)])

    def test_a_link_that_ends_where_nobody_can_wait_is_an_error(self):
        with self.assertRaisesRegex(ways.CannotFindWays, "the meadow.*nobody can wait"):
            self.found(posts=[(28, 60), (36, 60), (32, 62), (26, 50), (38, 50), (26, 56), (38, 56)])

    def test_a_link_that_misses_the_areas_ways_by_a_cell_is_an_error(self):
        # The game would find the area in two pieces and leave all of it empty.
        with self.assertRaisesRegex(ways.CannotFindWays, "the meadow: .* not all joined"):
            self.found(((32, 13), (32, 56)))

    def test_a_chain_of_links_that_misses_the_areas_ways_is_an_error(self):
        with self.assertRaisesRegex(ways.CannotFindWays, "the meadow: .* not all joined"):
            self.found(((32, 13), (32, 40)), ((32, 40), (52, 40)))

    def test_stone_in_the_areas_own_ways_is_not_named_for_a_link(self):
        # The game refuses an area with a thing in its way, and those ways are not found on stone.
        meadow, _ = self.found(posts=[(27, 9)])
        for one in meadow.in_the_way:
            self.assertFalse(12 <= one.east <= 52 and abs(one.south - 12) < 5 + one.radius, one)

    def test_a_link_keeps_the_areas_apart_like_any_way(self):
        def of(name, runs, links=()):
            return ways.AreaWays(ways.Area(name, 1), runs, [], (2, 0), list(links))

        link = ((10, 0), (10, 30)), ways.Width(2)
        one = of("one", [((0, 0), (20, 0))], [link])
        with self.assertRaisesRegex(ways.CannotFindWays, "one and other are too near"):
            ways.keep_apart([one, of("other", [((0, 50), (20, 50))])])


class GameSiteTests(unittest.TestCase):
    PLACE = ways.Place((30, 30), (30, 39), ways.PARTY_REACH)

    def carries(self, land, circles=()):
        seen = ways.Site.of(land, list(circles))
        site = ways.GameSite(land, seen.circles, seen.width, seen.open, seen.footings)
        return site.carries(self.PLACE)

    def test_open_level_ground_carries_a_place(self):
        self.assertTrue(self.carries(level_land(60, 60)))

    def test_a_place_must_be_level_to_its_reach(self):
        for rise, is_carried in ((ways.LEVEL_CM, True), (ways.LEVEL_CM + 1, False)):
            with self.subTest(rise=rise):
                land = level_land(60, 60)
                # Two steps that a person can take, both under the waiting party.
                land.heights_cm[39:, :] = rise // 2
                land.heights_cm[42:, :] = rise
                self.assertEqual(self.carries(land), is_carried)

    def test_the_way_in_is_supported_to_the_side_without_a_step(self):
        land = level_land(60, 60)
        land.heights_cm[33, 35] = ways.MAX_STEP_CM + 1
        self.assertFalse(self.carries(land))

    def test_nothing_may_reach_into_the_way_in(self):
        land = level_land(60, 60)
        self.assertFalse(self.carries(land, [ways.Circle(35.0, 33.0, 1.0)]))
        self.assertTrue(self.carries(land, [ways.Circle(36.0, 33.0, 1.0)]))

    def test_a_step_is_also_seen_across_a_corner(self):
        for corner in ((1, 1), (1, 0)):
            with self.subTest(corner=corner):
                heights = np.zeros((2, 2), np.int32)
                heights[0, 1 - corner[1]] = -20
                heights[corner] = 20
                self.assertTrue(ways.has_a_step(heights))
        self.assertFalse(ways.has_a_step(np.full((2, 2), 5, np.int32)))

    def test_only_it_asks_for_places_at_all_dead_ends_at_once(self):
        narrow = ways.Width(2)
        net = [ways.Line(0, 2, 10, 50, narrow)]
        # Ground just as wide as the way: nobody can wait at either end.
        seen = ways.Site.of(level_land(5, 60), [], narrow)
        game = ways.GameSite(seen.ground, seen.circles, narrow, seen.open, seen.footings)
        self.assertTrue(seen.has_room_for_all(net))
        self.assertFalse(game.has_room_for_all(net))


class ProgramTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        (self.root / "city").mkdir()
        (self.root / "gardens").mkdir()
        np.zeros((30, ways.COLUMNS), "<i2").tofile(self.root / "city" / "heights.bin")
        self.layout = self.root / "gardens" / "garden-layout.json"
        self.layout.write_text(json.dumps({"plants": [], "species": {}}))
        self.furniture = self.root / "placements.csv"
        self.furniture.write_text(
            "id,east,south,yaw_rad,width_m,depth_m\nb,-450,-374,0,2,1\n"
        )
        meadow = ways.Area("the meadow", 4, (-492, -380, -443, -351))
        self.enterContext(patch.object(ways, "AREAS", (ways.SQUARE, meadow)))

    def run_tool(self):
        out, err = StringIO(), StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            code = ways.main([str(self.root / "city"), "--furniture", str(self.furniture)])
        return code, out.getvalue(), err.getvalue()

    def test_the_square_is_written_first_and_as_it_was_laid(self):
        code, out, err = self.run_tool()
        self.assertEqual(code, 0, err)
        self.assertLess(out.index('name: "the square"'), out.index('name: "the meadow"'))
        self.assertIn("((3, 50), (3, 295)),", out)
        self.assertIn("in_the_way: [", out)
        self.assertIn("the meadow: 4 people", err)

    def test_the_file_names_what_it_was_made_from(self):
        _, out, _ = self.run_tool()
        for path in (self.root / "city" / "heights.bin", self.layout, self.furniture):
            digest = hashlib.sha256(path.read_bytes()).hexdigest()
            self.assertIn(f"// {path.name} {digest}\n", out)

    def test_missing_files_and_gardens_without_plants_write_nothing(self):
        self.layout.write_text("{}")
        code, out, err = self.run_tool()
        self.assertEqual((code, out), (2, ""))
        self.assertIn("lists no plants", err)
        self.layout.unlink()
        self.assertEqual(self.run_tool()[:2], (2, ""))


if __name__ == "__main__":
    unittest.main()

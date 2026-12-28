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

import find_city_ways as ways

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

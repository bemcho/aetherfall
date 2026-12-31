import unittest

import numpy as np

from find_city_ways import Line, Width
import find_house_visits as visits
from find_house_visits import floor_profile, ron_record, trace


class HouseVisitsTest(unittest.TestCase):
    def setUp(self):
        self.floor = np.array([
            [[0, 0, -2], [4, 0, -2], [4, 0, 2]],
            [[0, 0, -2], [4, 0, 2], [0, 0, 2]],
        ], dtype=float)
        self.feet = trace((0.5, 0, 0), (3.5, 0, 0))

    def test_linked_ways_count_with_their_own_width_and_guests_have_none(self):
        streets = """(
    areas: [
        (
            name: "the meadow",
            people: 4,
            runs: [
                ((0, 0), (40, 0)),
            ],
            narrow_runs: [
                (run: ((20, 0), (20, 30)), half_width: 2),
            ],
            in_the_way: [
                (30.0, 9.0, 1.0),
            ],
        ),
        (
            name: "the lane",
            people: 1,
            lives_with: Some("the meadow"),
        ),
    ],
)
"""
        ((name, width, lines, circles),) = visits.area_plans(streets)
        self.assertEqual((name, width, len(circles)), ("the meadow", Width(), 1))
        self.assertEqual(
            lines,
            [Line(0, 0, 0, 40), Line(1, 20, 0, 30, Width(2))],
        )

    def test_connector_requires_floor_at_every_sample(self):
        np.testing.assert_equal(floor_profile(self.floor, self.feet), self.feet)
        self.assertIsNone(floor_profile(self.floor[:1], self.feet))

    def test_connector_cannot_pass_through_a_wall(self):
        wall = np.array([[[2, 0, -2], [2, 9, -2], [2, 9, 2]]])
        self.assertIsNone(floor_profile(np.concatenate([self.floor, wall]), self.feet))

    def test_export_offsets_altitude_and_keeps_door_waits(self):
        portal = [[3.5, 0, 0], [4, 0.1, 0], [4.5, 0.2, 0], [5, 0.2, 0]]
        record = ron_record(13, 'the field', self.feet, portal, 2, (1.518, 6.9), 1600)
        self.assertIn('outside_wait: 12, inside_wait: 14,', record)
        self.assertIn('body: (1.5180, 6.9000),', record)
        self.assertIn('(4.5000, 1600.2000, 0.0000),', record)
        self.assertEqual(record.count('(3.5000, 1600.0000, 0.0000),'), 1)


if __name__ == '__main__':
    unittest.main()

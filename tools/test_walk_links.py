"""Local path checks for a proposed change to the city's stone."""
import unittest

import numpy as np

import check_walk_tiles as walk
import walk_links


def slab(left, right, y=0.0):
    a, b = [left, y, -1.0], [right, y, -1.0]
    c, d = [right, y, 1.0], [left, y, 1.0]
    return np.array([[a, b, c], [a, c, d]])


FLAT = slab(-1, 2)
LINK = np.array([[0., 0., 0.], [1., 0., 0.]])


class WalkingLinks(unittest.TestCase):
    def test_the_ends_clear_an_obstacle_that_the_middle_hits(self):
        # A narrow corner stands off to one side of the line of travel.
        corner = np.array([[[.46, 1., .8], [.54, 1., .8], [.5, 3., .8]]])
        changed = np.vstack((FLAT, corner))
        ends = walk.Floors(LINK[:, 0] - walk.PROBE, LINK[:, 2] - walk.PROBE,
                           LINK[:, 1], np.zeros(2))
        self.assertTrue(walk.room_for_a_body(changed, ends).all())
        before = walk_links.sample_links(FLAT, [LINK], intervals=2)
        after = walk_links.sample_links(changed, [LINK], intervals=2)
        np.testing.assert_array_equal(before.clear & ~after.clear, [[False, True, False]])
        np.testing.assert_array_equal(after.height, before.height)

    def test_a_hole_has_no_support_even_if_both_ends_do(self):
        broken = np.vstack((slab(-1, .2), slab(.8, 2)))
        result = walk_links.sample_links(broken, [LINK], intervals=4)
        np.testing.assert_array_equal(result.clear, [[True, False, False, False, True]])
        np.testing.assert_array_equal(result.height, [[0, np.nan, np.nan, np.nan, 0]])

    def test_use_the_step_underfoot_when_checking_headroom(self):
        ledge = slab(.3, .7, .8)
        roof = slab(-1, 2, walk.BODY_HEIGHT + .4)
        result = walk_links.sample_links(np.vstack((FLAT, ledge, roof)), [LINK], intervals=2)
        np.testing.assert_allclose(result.height, [[0., .8, 0.]])
        np.testing.assert_array_equal(result.clear, [[True, False, True]])

    def test_adjacent_storeys_do_not_swap_when_links_cross_in_plan(self):
        bridge = slab(-1, 2, 8.)
        links = [LINK, LINK[::-1] + [0., 8., 0.]]
        result = walk_links.sample_links(np.vstack((FLAT, bridge)), links)
        self.assertEqual(result.height.shape, (2, 129))
        np.testing.assert_array_equal(result.height[0], 0.)
        np.testing.assert_array_equal(result.height[1], 8.)
        self.assertTrue(result.clear.all())

    def test_a_plank_above_a_gutter_is_the_floor_even_when_the_gutter_is_nearer(self):
        gutter = slab(.25, .75, -.4)
        plank = slab(.25, .75, .7)
        floor = np.vstack((slab(-1, .25), gutter, plank, slab(.75, 2)))
        wall = np.array([[[.48, 2., .82], [.52, 2., .82], [.5, 3., .82]]])
        before = walk_links.sample_links(floor, [LINK], intervals=4)
        after = walk_links.sample_links(np.vstack((wall, floor[::-1])), [LINK], intervals=4)
        np.testing.assert_allclose(before.height, [[0., .7, .7, .7, 0.]])
        np.testing.assert_allclose(after.height, before.height)
        self.assertTrue(before.clear.all())
        self.assertFalse(after.clear[0, 2])
        self.assertTrue(after.clear[0, [0, -1]].all())

    def test_a_steep_face_and_a_floor_beyond_a_step_are_not_support(self):
        steep = FLAT.copy()
        steep[:, :, 1] = 2 * (steep[:, :, 0] - .5)
        deep = slab(-1, 2, -walk.STEP - .01)
        for faces in (steep, deep, np.empty((0, 3, 3))):
            with self.subTest(faces=faces):
                result = walk_links.sample_links(faces, [LINK])
                self.assertTrue(np.isnan(result.height).all())
                self.assertFalse(result.clear.any())

    def test_one_step_up_and_touching_the_head_do_not_block(self):
        ground = slab(-1, 2, walk.STEP)
        result = walk_links.sample_links(ground, [LINK])
        np.testing.assert_allclose(result.height, walk.STEP)
        self.assertTrue(result.clear.all())
        self.assertTrue(walk_links.sample_links(
            np.vstack((FLAT, slab(-1, 2, walk.BODY_HEIGHT))), [LINK]).clear.all())

    def test_a_covered_tread_cannot_replace_the_top_when_the_top_is_out_of_reach(self):
        tread = slab(-1, 2, .5)
        top = slab(-1, 2, 1.5)
        result = walk_links.sample_links(np.vstack((top, tread)), [LINK])
        self.assertTrue(np.isnan(result.height).all())
        self.assertFalse(result.clear.any())

    def test_a_sloped_floor_matches_individual_grid_queries_at_negative_coordinates(self):
        faces = FLAT.copy()
        faces[:, :, 1] = faces[:, :, 0] / 2
        faces -= [7., 4., 3.]
        link = LINK - [7., 4., 3.]
        result = walk_links.sample_links(faces, [link, link[::-1]], intervals=8)
        for i, point in enumerate(np.linspace(*link, 9)):
            shift = [point[0] - walk.PROBE, 0., point[2] - walk.PROBE]
            floor = walk.surfaces(faces - shift, walk.Square(0, 0, 1, 1), walk.STEEPEST)
            self.assertAlmostEqual(result.height[0, i], floor[2][0])
        np.testing.assert_allclose(result.height[0], result.height[1, ::-1])
        self.assertTrue(result.clear.all())

    def test_no_links_and_no_interior_samples_are_different(self):
        result = walk_links.sample_links(FLAT, np.empty((0, 2, 3)))
        self.assertEqual(result.clear.shape, (0, 129))
        for count in (0, 1, 2.5):
            with self.subTest(count=count), self.assertRaises(ValueError):
                walk_links.sample_links(FLAT, [LINK], intervals=count)

    def test_bad_positions_cannot_silently_disappear_from_the_comparison(self):
        broken = FLAT.copy()
        broken[0, 2, 1] = np.nan
        for faces, links in ((broken, [LINK]), (FLAT, [LINK + np.inf]), (FLAT, LINK)):
            with self.subTest(faces=faces, links=links), self.assertRaises(ValueError):
                walk_links.sample_links(faces, links)

    def test_points_inside_the_bounding_box_can_still_miss_the_triangle(self):
        corner = np.array([[[0., 0., 0.], [1., .5, 0.], [0., 0., 1.]]])
        link = np.array([[.25, 0., .5], [.75, 0., .5]])
        result = walk_links.sample_links(corner, [link], intervals=2)
        np.testing.assert_allclose(result.height, [[.125, .25, np.nan]])
        np.testing.assert_array_equal(result.clear, [[True, True, False]])

    def test_partial_access_is_compared_at_each_position(self):
        # A gap at one end must not hide a second obstruction on the same link.
        original = slab(.2, 1.1)
        changed = slab(.2, .8)
        before = walk_links.sample_links(original, [LINK], intervals=4)
        after = walk_links.sample_links(changed, [LINK], intervals=4)
        np.testing.assert_array_equal(before.clear & ~after.clear,
                                      [[False, False, False, False, True]])

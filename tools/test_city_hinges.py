"""The release checker must see a complete pair on every stone frame."""
import math
import unittest
from collections import Counter

import check_city_full_release as release


def front():
    nodes = []
    meshes = []
    angle = math.pi / 4
    c, s = math.cos(angle), math.sin(angle)
    for level in ("near", "middle", "far"):
        for kind, x, y, z in (("great-door", 0., 0., 0.), ("door-left", -2.23, .79, .16),
                              ("door-right", 2.23, .79, .16)):
            nodes.append(dict(name=f"{kind}-{level}-073", mesh=len(meshes),
                              scale=[.74] * 3, rotation=[0., math.sin(angle / 2), 0., math.cos(angle / 2)],
                              translation=[4. + .74 * (x * c + z * s), 7. + .74 * y,
                                           -10. + .74 * (z * c - x * s)]))
            meshes.append(dict(name="stair-lantern-" + level, primitives=[]))
    return dict(nodes=nodes, meshes=meshes)


def in_an_arch(doc):
    """The city with the doors of both lantern towers too: leaves without a frame of their own."""
    for place, east in (("077", 40.), ("078", 80.)):
        for node in front()["nodes"]:
            if not node["name"].startswith("great-door"):
                node["name"] = node["name"].replace("073", place)
                node["translation"][0] += east
                doc["nodes"].append(node)
    return doc


class Hinges(unittest.TestCase):
    def check(self, doc):
        release.levelled_pieces(doc, release.LEVELLED_KINDS[release.DOOR_PART])

    def test_all_three_levels_share_the_registered_frame(self):
        self.check(front())

    def test_older_solid_door_is_still_supported(self):
        doc = front()
        doc["nodes"] = doc["nodes"][::3]
        self.check(doc)

    def test_a_missing_leaf_or_mismatched_house_is_not_a_pair(self):
        for replacement in (None, "012"):
            doc = front()
            if replacement:
                for node in doc["nodes"][1::3]:
                    node["name"] = node["name"].replace("073", replacement)
            else:
                del doc["nodes"][1::3]
            with self.assertRaisesRegex(ValueError, "paired leaves"):
                self.check(doc)

    def test_moving_a_hinge_off_its_jamb_is_rejected(self):
        doc = front()
        for node in doc["nodes"][2::3]:
            node["translation"][0] += .2
        with self.assertRaisesRegex(ValueError, "hinge"):
            self.check(doc)

    def test_the_towers_doors_hang_in_the_arches_of_the_towers(self):
        self.check(in_an_arch(front()))

    def test_no_other_door_does_without_a_frame(self):
        doc = in_an_arch(front())
        for node in doc["nodes"]:
            node["name"] = node["name"].replace("077", "012")
        with self.assertRaisesRegex(ValueError, "paired leaves"):
            self.check(doc)

    def test_one_tower_alone_has_no_door(self):
        doc = in_an_arch(front())
        doc["nodes"] = [node for node in doc["nodes"] if not node["name"].endswith("078")]
        with self.assertRaisesRegex(ValueError, "paired leaves"):
            self.check(doc)

    def test_the_leaves_in_an_arch_meet_in_its_middle(self):
        for axis in range(3):
            doc = in_an_arch(front())
            for node in doc["nodes"]:
                if node["name"].startswith("door-right") and node["name"].endswith("077"):
                    node["translation"][axis] += .05
            with self.subTest(axis=axis), self.assertRaisesRegex(ValueError, "077: .*meet"):
                self.check(doc)

    def test_uniform_sizes_may_not_change_at_distance(self):
        doc = front()
        doc["nodes"][-1]["scale"] = [.68] * 3
        with self.assertRaisesRegex(ValueError, "size"):
            self.check(doc)

    def test_rails_are_either_the_old_or_the_opened_layout(self):
        rails = release.LEVELLED_KINDS[release.RAIL_PART]
        for posts, bars in ((124, 109), (116, 103)):
            release.require_counts(Counter(post=posts, bars=bars, rail=bars), rails, "stairs")
        for posts, bars in ((124, 103), (116, 109), (115, 103)):
            with self.assertRaises(ValueError):
                release.require_counts(Counter(post=posts, bars=bars, rail=bars), rails, "stairs")


if __name__ == "__main__":
    unittest.main()

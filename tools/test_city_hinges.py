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

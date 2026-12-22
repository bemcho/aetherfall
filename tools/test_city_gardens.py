"""Synthetic garden lists in the two forms the releases carry."""
import json
from pathlib import Path
import tempfile
import unittest

import city_gardens as gardens
import rebuild_city_bank as bank
import rebuild_city_routes as routes

BED = [[15, 272], [16, 272]]
ROOFS = [[-200, -313], [-199, -313]]


def keys(cells):
    return [bank.index(tuple(c)) for c in cells]


def bed_list():
    """The routes rebuild's form: a list of beds on a stated grid."""
    return dict(release="release-test", parent_sums="p"*64, rc11_sums="f"*64,
                grid=[bank.COLUMNS, bank.ROWS], origin=[bank.WEST, bank.NORTH], pitch_m=1,
                beds=[dict(id="east", bounds=[14.8, 16.9, 271.6, 272.4], depth_m=2.3,
                           cells=BED, keys=keys(BED))],
                exclude_keys=keys(BED), retire=[], via=[])


def zone_list(**changes):
    """The later form: each zone's cells, and every key they name."""
    return dict(dict(beds=dict(RC54=ROOFS), exclude_keys=keys(ROOFS)), **changes)


class GardenLists(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tmp = Path(temporary.name)

    def saved(self, name, doc):
        path = self.tmp/name
        path.write_text(json.dumps(doc))
        return path

    def test_cells_of_every_given_list_are_masked_and_each_file_named_by_digest(self):
        paths = [self.saved("beds.json", bed_list()), self.saved("zones.json", zone_list())]
        mask = gardens.garden_mask(paths)
        self.assertEqual(mask.keys, set(keys(BED+ROOFS)))
        self.assertEqual(mask.digests, tuple(sorted(bank.sha(p.read_bytes()) for p in paths)))
        self.assertEqual(gardens.garden_mask(paths[::-1]), mask, "the order of the flags is free")

    def test_no_list_masks_nothing(self):
        self.assertEqual(gardens.garden_mask(()), gardens.GardenMask())

    def test_a_zone_list_whose_keys_are_not_its_cells_on_this_grid_is_refused(self):
        shifted = [k+1 for k in keys(ROOFS)]
        path = self.saved("zones.json", zone_list(exclude_keys=shifted))
        with self.assertRaisesRegex(ValueError, "exclude_keys differ"):
            gardens.garden_mask([path])

    def test_a_bed_list_keeps_every_check_of_the_routes_loader(self):
        path = self.saved("beds.json", dict(bed_list(), pitch_m=2))
        with self.assertRaisesRegex(ValueError, "grid, origin or pitch"):
            gardens.garden_mask([path])

    def test_a_relative_path_is_refused(self):
        with self.assertRaisesRegex(ValueError, "absolute"):
            gardens.garden_mask([Path("zones.json")])

    def test_the_routes_tool_reads_through_the_shared_loader(self):
        self.assertIs(routes.load_gardens, gardens.load_gardens)
        self.assertIs(routes.Gardens, gardens.Gardens)
        path = self.saved("zones.json", zone_list())
        with self.assertRaises(KeyError):
            routes.load_gardens(path)


if __name__ == "__main__":
    unittest.main()

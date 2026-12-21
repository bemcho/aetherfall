"""Synthetic fixtures for the private RC-11 route rebuild. No private payloads or machine paths."""
from dataclasses import replace
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import rebuild_city_routes as r


def cell(x, z):
    return r.bank.index((x, z))


def street(parent, x, z, metres):
    return [parent, x*r.METRE, round(metres*r.METRE), z*r.METRE]


def pair(a, b):
    return (min(a, b), max(a, b))


class World:
    """A short east-running street on the real grid: root at x=0, then x=1, 2, 3."""

    def __init__(self):
        self.root, self.a, self.b, self.c = (cell(x, 0) for x in range(4))
        self.floor = np.full(r.N, r.MISSING, np.int64)
        self.impact = np.zeros(r.N, bool)
        self.support = set()
        self.stairs = set()
        self.covered = {}
        self.old = {self.root: street(None, 0, 0, 1.0), self.a: street(self.root, 1, 0, 1.0),
                    self.b: street(self.a, 2, 0, 1.0), self.c: street(self.b, 3, 0, 1.0)}
        for k in self.old:
            self.floor[k] = 100
        self.support |= {pair(self.root, self.a), pair(self.a, self.b), pair(self.b, self.c)}

    def world(self):
        return r.World(self.floor, self.impact, self.support, self.stairs, self.covered,
                       r.headroom_cells(self.impact, self.floor))

    def rebuild(self, keep=frozenset()):
        return r.rebuild(self.old, self.world(), self.root, keep)


class Rebuild(unittest.TestCase):
    def test_a_link_failing_at_its_old_height_is_rebuilt_from_the_floor(self):
        w = World()
        w.impact[w.a] = True
        w.old[w.a] = street(w.root, 1, 0, 5.0)
        w.floor[w.a] = 120
        result = w.rebuild()
        self.assertEqual(result.streets[w.a], street(w.root, 1, 0, 1.2))
        self.assertIn(w.a, result.rebuilt)
        self.assertNotIn(w.a, result.failures)
        self.assertEqual(r.edge_report(result)["passed"], 3)

    def test_a_link_outside_the_impact_set_is_left_exactly_as_it_was(self):
        w = World()
        w.impact[w.a] = True
        w.old[w.c] = street(w.b, 3, 0, 1.004)
        result = w.rebuild()
        self.assertIn(w.c, result.unchanged)
        self.assertNotIn(w.c, result.rebuilt)
        self.assertEqual(result.streets[w.c], w.old[w.c])
        self.assertIn(w.b, result.rebuilt, "a link to an impact cell is an incident link")

    def test_a_missing_join_gets_a_ramp_and_only_there(self):
        w = World()
        w.impact[[w.a, w.b]] = True
        w.floor[w.b] = w.floor[w.c] = 200
        w.old[w.c] = street(w.b, 3, 0, 2.0)
        result = w.rebuild()
        self.assertEqual([ramp["link"] for ramp in result.ramps], [[w.b, w.a]])
        ramp = result.ramps[0]
        self.assertEqual((ramp["rise_m"], ramp["run_m"]), (1.0, 1))
        self.assertNotIn("length_m", ramp, "no ramp length rule is cited, so none is invented")
        self.assertNotIn("slope", ramp)
        self.assertFalse(ramp["built"])
        self.assertEqual(ramp["rule"], r.RAMP_RULE)
        self.assertEqual(result.failures[w.b], "rise")
        self.assertNotIn(w.c, result.failures)

    def test_a_join_with_a_supported_detour_is_rejoined_not_ramped(self):
        w = World()
        w.impact[[w.a, w.b]] = True
        w.support.discard(pair(w.a, w.b))
        detour = [cell(2, 1), cell(1, 1)]
        for k in detour:
            w.impact[k] = True
            w.floor[k] = 100
        w.support |= {pair(w.b, detour[0]), pair(detour[0], detour[1]), pair(detour[1], w.a)}
        result = w.rebuild()
        self.assertEqual(result.ramps, [])
        self.assertEqual(result.rejoins, [dict(node=w.b, old_parent=w.a, path=[w.b, *detour, w.a])])
        self.assertEqual(result.streets[w.b][0], detour[0])
        self.assertEqual(result.streets[detour[1]], street(w.a, 1, 1, 1.0))
        self.assertEqual(r.edge_report(result)["failed"], {})

    def test_a_diagonal_pair_is_never_used_even_as_the_only_supported_path(self):
        w = World()
        w.impact[[w.a, w.b]] = True
        w.support.discard(pair(w.a, w.b))
        corner = cell(1, 1)
        w.impact[corner] = True
        w.floor[corner] = 100
        w.support |= {pair(w.b, corner), pair(corner, w.a)}
        result = w.rebuild()
        self.assertEqual(result.rejoins, [], "b to (1, 1) is a diagonal step")
        self.assertNotIn(corner, result.streets)
        self.assertEqual(result.failures[w.b], "no geometric support")
        r.cardinal_tree(result.streets)

    def test_every_link_of_the_output_tree_is_cardinal(self):
        w = World()
        w.impact[[w.a, w.b]] = True
        w.support.discard(pair(w.a, w.b))
        detour = [cell(2, 1), cell(1, 1)]
        for k in detour:
            w.impact[k] = True
            w.floor[k] = 100
        w.support |= {pair(w.b, detour[0]), pair(detour[0], detour[1]), pair(detour[1], w.a)}
        r.cardinal_tree(w.rebuild().streets)
        corner = {w.root: street(None, 0, 0, 1.0), cell(1, 1): street(w.root, 1, 1, 1.0)}
        with self.assertRaisesRegex(ValueError, "cardinal"):
            r.cardinal_tree(corner)
        leap = {w.root: street(None, 0, 0, 1.0), cell(2, 0): street(w.root, 2, 0, 1.0)}
        with self.assertRaisesRegex(ValueError, "cardinal"):
            r.cardinal_tree(leap)

    def test_a_stair_cell_is_never_reshaped_or_ramped(self):
        w = World()
        w.impact[[w.a, w.b]] = True
        w.stairs.add(w.b)
        w.floor[w.b] = w.floor[w.c] = 200
        w.old[w.c] = street(w.b, 3, 0, 2.0)
        result = w.rebuild()
        self.assertEqual(result.streets[w.b][2], 200*100, "a stair keeps its measured tread height")
        self.assertEqual(result.ramps, [])
        self.assertEqual(result.failures[w.b], "rise")
        self.assertEqual(result.stair_joins, [[w.b, w.a]])

    def test_an_impact_cell_without_floor_keeps_its_row_and_fails(self):
        w = World()
        w.impact[w.a] = True
        w.floor[w.a] = r.MISSING
        result = w.rebuild()
        self.assertEqual(result.streets[w.a], w.old[w.a])
        self.assertEqual(result.failures[w.a], "no floor")
        self.assertEqual(result.failures[w.b], "no floor")


    def test_an_impact_node_left_without_floor_and_children_is_retired_unless_kept(self):
        w = World()
        w.impact[[w.a, w.b]] = True
        w.floor[w.a] = r.MISSING
        detour = [cell(2, 1), cell(1, 1), cell(0, 1)]
        for k in detour:
            w.impact[k] = True
            w.floor[k] = 100
        w.support |= {pair(w.b, detour[0]), pair(detour[0], detour[1]),
                      pair(detour[1], detour[2]), pair(detour[2], w.root)}
        result = w.rebuild()
        self.assertEqual(result.retired, [w.a])
        self.assertNotIn(w.a, result.streets)
        self.assertEqual(r.edge_report(result)["failed"], {})
        kept = w.rebuild(keep={w.a})
        self.assertEqual((kept.retired, kept.failures[w.a]), ([], "no floor"))


class Checks(unittest.TestCase):
    def test_an_approach_that_does_not_reach_the_hall_fails(self):
        w = World()
        w.impact[[w.a, w.b]] = True
        w.support.discard(pair(w.a, w.b))
        result = w.rebuild()
        report = r.approach_report(result, dict(good=(w.a, w.root), cut=(w.c, w.root)))
        self.assertTrue(report["good"]["passed"])
        self.assertFalse(report["cut"]["passed"])
        self.assertEqual(report["cut"]["failed_links"], [w.b])

    def test_a_walk_whose_endpoint_binding_no_longer_lands_fails(self):
        w = World()
        w.impact[w.a] = True
        w.floor[w.c] = r.MISSING
        result = w.rebuild()
        routes = [dict(id=1, entry=w.b, exit=None, points=[w.old[w.b][1:]]),
                  dict(id=2, entry=w.b, exit=w.c, points=[w.old[w.b][1:], w.old[w.c][1:]])]
        bindings = r.binding_report(result, [w.b, w.b, w.c], w.floor)
        self.assertEqual((bindings["total"], bindings["landed"]), (3, 2))
        self.assertEqual(bindings["failed"], {str(w.c): "no floor"})
        walks = r.walk_report(result, routes, w.floor, w.impact)
        self.assertEqual((walks["total"], walks["passed"]), (2, 1))
        self.assertEqual(walks["checked"], "endpoints and chains")
        self.assertIn("2", walks["failed"])

    def test_headroom_under_a_low_overhead_fails(self):
        w = World()
        w.impact[[w.a, w.b]] = True
        low = np.array([[[1.5, 2.5, -1], [3.5, 2.5, -1], [1.5, 2.5, 1]]], float)
        high = low + [0, 2, 0]
        cells = {w.a, w.b}
        covered = r.headroom([("arch", 0, 0, low), ("roof", 0, 0, high)], cells, w.floor)
        self.assertEqual(sorted(covered), [w.b])
        self.assertEqual([c[2] for c in covered[w.b]], ["arch"])
        w.covered = covered
        result = w.rebuild()
        self.assertEqual(result.failures[w.b], "headroom")
        self.assertEqual(r.headroom_report(result, w.world())["failed_cells"], [w.b])

    def test_a_rebuilt_link_whose_outer_end_is_covered_fails_headroom(self):
        w = World()
        w.impact[w.a] = True
        cells = r.headroom_cells(w.impact, w.floor)
        self.assertEqual(cells, {w.root, w.a, w.b, w.c}, "floored cells two cardinal steps out")
        arch = np.array([[[1.5, 2.5, -1], [3.5, 2.5, -1], [1.5, 2.5, 1]]], float)
        w.covered = r.headroom([("arch", 0, 0, arch)], cells, w.floor)
        self.assertEqual(sorted(w.covered), [w.b], "b lies outside the impact set")
        result = w.rebuild()
        self.assertIn(w.b, result.rebuilt, "b's parent a is an impact cell")
        self.assertEqual(result.failures[w.b], "headroom")
        report = r.headroom_report(result, w.world())
        self.assertEqual((report["cells"], report["failed_cells"]), (3, [w.b]))

    def test_headroom_refuses_a_floored_end_it_never_probed(self):
        w = World()
        w.impact[w.a] = True
        result = w.rebuild()
        with self.assertRaisesRegex(ValueError, "not probed"):
            r.headroom_report(result, replace(w.world(), probed={w.a}))

    def test_the_distance_tier_is_never_read_for_walking(self):
        part = dict(id="p", translation=[0, 0, 0],
                    detail=dict(file="../modules/detail/p.glb", sha256="d", bytes=1, triangles=1),
                    distance=dict(file="../modules/distance/p.glb", sha256="f", bytes=1, triangles=1),
                    bounds=dict(min=[0, 0, 0], max=[1, 1, 1]))
        read = []
        with patch.object(r, "read_model", side_effect=lambda path, entry: read.append(path) or b""), \
                patch.object(r, "triangles", return_value=iter(())):
            list(r.detail_source(Path("/city"), [part], ((-5, -5), (5, 5))))
        self.assertEqual(read, [Path("/city/modules/detail/p.glb")])
        with self.assertRaises(ValueError):
            r.model_path(Path("/city"), part, "distance")

    def test_a_digest_mismatch_on_any_input_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"input.json"
            path.write_bytes(b"{}\n")
            self.assertEqual(r.pinned(path, r.bank.sha(b"{}\n")), b"{}\n")
            with self.assertRaisesRegex(ValueError, "stale hash"):
                r.pinned(path, "0"*64)
            (Path(tmp)/"SHA256SUMS").write_bytes(f"{'0'*64}  input.json\n".encode())
            listing = r.bank.sha((Path(tmp)/"SHA256SUMS").read_bytes())
            with self.assertRaisesRegex(ValueError, "stale hash"):
                r.listed(Path(tmp), listing, "input.json")


PRIVATE = os.environ.get("RC11_PRIVATE_WITNESS")
HEADLINE = dict(approaches=5, approaches_passed=5, edges=8706, edges_passed=8458,
                bindings=72, bindings_landed=10, walks=42, walks_passed=5,
                walks_checked="endpoints and chains", headroom_failures=0, ramps=1, stair_joins=0,
                links_rebuilt=1766, links_unchanged=6188, links_retired=53, nodes_added=752,
                rejoins=154)


@unittest.skipUnless(PRIVATE, "set RC11_PRIVATE_WITNESS=crowns:city to run on the private inputs")
class PrivateWitness(unittest.TestCase):
    """Ignored by default. Runs the preflight on the real pinned inputs and the published output."""

    def test_preflight_matches_the_published_output(self):
        crowns, city = map(Path, PRIVATE.split(":"))
        inputs = r.load(crowns, city)
        files, summary = r.build(inputs)
        report = r.decode(files["report.json"])
        self.assertEqual({k: summary[k] for k in HEADLINE}, HEADLINE)
        self.assertEqual((report["headroom"]["cells"], report["headroom"]["floorless_ends"]),
                         (2513, 8))
        self.assertEqual(report["impact"]["study"], dict(finite_cells=37833, street_nodes=1357,
                                                         incident_links=1367))
        self.assertEqual(report["edges"]["legacy"] + report["edges"]["retired"], 8007)
        self.assertEqual(report["bindings"]["total"], 72)
        self.assertEqual(report["walks"]["total"], 42)
        self.assertEqual(len(report["approaches"]), 5)
        tree = r.decode(files["street-tree.json"])
        r.cardinal_tree({int(k): row for k, row in tree["streets"].items()})
        listing = r.bank.inventory(r.OUTPUT, r.bank.sha(files["SHA256SUMS"]))
        for name, digest in listing.items():
            self.assertEqual(r.pinned(r.OUTPUT/name, digest), files[name])


if __name__ == "__main__":
    unittest.main()

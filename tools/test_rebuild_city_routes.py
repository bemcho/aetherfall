"""Synthetic fixtures for the private RC-11 route rebuild. No private payloads or machine paths."""
from dataclasses import replace
import hashlib
import json
import os
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import rebuild_city_routes as r
import render_city_route_site as render


def cell(x, z):
    return r.bank.index((x, z))


def street(parent, x, z, metres):
    return [parent, x*r.METRE, round(metres*r.METRE), z*r.METRE]


def pair(a, b):
    return (min(a, b), max(a, b))


class World:
    """A short east-running street on the real grid: root at x=0, then x=1, 2, 3 (shifted by
    the origin)."""

    def __init__(self, origin=(0, 0)):
        x0, z0 = origin
        self.root, self.a, self.b, self.c = (cell(x0+x, z0) for x in range(4))
        self.floor = np.full(r.N, r.MISSING, np.int64)
        self.lateral = np.zeros(r.N, bool)
        self.support = set()
        self.stairs = set()
        self.covered = {}
        self.mismatches = {}
        self.old = {self.root: street(None, x0, z0, 1.0),
                    self.a: street(self.root, x0+1, z0, 1.0),
                    self.b: street(self.a, x0+2, z0, 1.0), self.c: street(self.b, x0+3, z0, 1.0)}
        for k in self.old:
            self.floor[k] = 100
        self.support |= {pair(self.root, self.a), pair(self.a, self.b), pair(self.b, self.c)}

    def floored(self, *cells, cm=100):
        for k in cells:
            self.floor[k] = cm

    def world(self):
        world = r.World(self.floor, self.lateral, self.support, self.stairs, self.covered,
                        r.floored_cells(self.floor))
        world.mismatches = self.mismatches
        return world

    def rebuild(self, keep=frozenset(), needs=r.Needs()):
        return r.rebuild(self.old, self.world(), self.root, keep, needs)


class Rebuild(unittest.TestCase):
    def test_a_passing_link_outside_the_old_impact_set_is_kept_and_a_failing_one_rebuilt(self):
        w = World()
        w.old[w.c] = street(w.b, 3, 0, 1.5)
        result = w.rebuild()
        self.assertFalse(w.lateral.any(), "no link lies in the old impact set")
        self.assertEqual(result.kept, {w.a, w.b})
        self.assertEqual(result.streets[w.b], w.old[w.b])
        self.assertEqual(result.rebuilt, {w.c})
        self.assertEqual(result.streets[w.c], street(w.b, 3, 0, 1.0), "taken from the floor")
        self.assertEqual(r.edge_report(result)["failed"], {})
        proof = r.kept_proof(w.old, result)
        self.assertEqual((proof["links"], proof["sha256_before"]), (2, proof["sha256_after"]))

    def test_a_link_failing_at_its_old_height_is_rebuilt_from_the_floor(self):
        w = World()
        w.old[w.a] = street(w.root, 1, 0, 5.0)
        w.floor[w.a] = 120
        result = w.rebuild()
        self.assertEqual(result.streets[w.a], street(w.root, 1, 0, 1.2))
        self.assertIn(w.a, result.rebuilt)
        self.assertNotIn(w.a, result.failures)
        self.assertEqual(r.edge_report(result)["passed"], 3)

    def test_a_join_with_a_supported_detour_is_rejoined_not_ramped(self):
        w = World()
        w.support.discard(pair(w.a, w.b))
        detour = [cell(2, 1), cell(1, 1)]
        w.floored(*detour)
        w.support |= {pair(w.b, detour[0]), pair(detour[0], detour[1]), pair(detour[1], w.a)}
        result = w.rebuild(needs=r.Needs(bindings=[w.c]))
        self.assertEqual(result.ramps, [])
        self.assertEqual(result.rejoins, [dict(node=w.b, old_parent=w.a, path=[w.b, *detour, w.a])])
        self.assertEqual(result.streets[w.b][0], detour[0])
        self.assertEqual(result.streets[detour[1]], street(w.a, 1, 1, 1.0))
        self.assertEqual(result.added, set(detour))
        self.assertEqual(r.edge_report(result)["failed"], {})

    def test_a_diagonal_pair_is_never_used_even_as_the_only_supported_path(self):
        w = World()
        w.support.discard(pair(w.a, w.b))
        corner = cell(1, 1)
        w.floored(corner)
        w.support |= {pair(w.b, corner), pair(corner, w.a)}
        result = w.rebuild()
        self.assertEqual(result.rejoins, [], "b to (1, 1) is a diagonal step")
        self.assertNotIn(corner, result.streets)
        self.assertEqual(result.failures[w.b], "no geometric support")
        r.cardinal_tree(result.streets)

    def test_every_link_of_the_output_tree_is_cardinal(self):
        w = World()
        w.support.discard(pair(w.a, w.b))
        detour = [cell(2, 1), cell(1, 1)]
        w.floored(*detour)
        w.support |= {pair(w.b, detour[0]), pair(detour[0], detour[1]), pair(detour[1], w.a),
                      pair(w.b, detour[1])}
        result = w.rebuild()
        self.assertEqual(result.rejoins[0]["path"], [w.b, *detour, w.a],
                         "the shorter diagonal b to (1, 1) is supported but never taken")
        r.cardinal_tree(result.streets)
        corner = {w.root: street(None, 0, 0, 1.0), cell(1, 1): street(w.root, 1, 1, 1.0)}
        with self.assertRaisesRegex(ValueError, "cardinal"):
            r.cardinal_tree(corner)
        leap = {w.root: street(None, 0, 0, 1.0), cell(2, 0): street(w.root, 2, 0, 1.0)}
        with self.assertRaisesRegex(ValueError, "cardinal"):
            r.cardinal_tree(leap)

    def test_an_impact_cell_without_floor_keeps_its_row_and_fails(self):
        w = World()
        w.floor[w.a] = r.MISSING
        result = w.rebuild(keep={w.a})
        self.assertEqual(result.streets[w.a], w.old[w.a])
        self.assertEqual(result.failures[w.a], "no floor")
        self.assertEqual(result.failures[w.b], "no floor")
        self.assertIn(w.a, result.failing)

    def test_a_node_left_without_floor_and_children_is_retired_unless_kept(self):
        w = World()
        w.floor[w.a] = r.MISSING
        detour = [cell(2, 1), cell(1, 1), cell(0, 1)]
        w.floored(*detour)
        w.support |= {pair(w.b, detour[0]), pair(detour[0], detour[1]),
                      pair(detour[1], detour[2]), pair(detour[2], w.root)}
        result = w.rebuild()
        self.assertEqual(result.retired, [w.a])
        self.assertNotIn(w.a, result.streets)
        self.assertEqual(r.edge_report(result)["failed"], {})
        kept = w.rebuild(keep={w.a})
        self.assertEqual((kept.retired, kept.failures[w.a]), ([], "no floor"))

    def test_a_node_on_a_walkable_surface_above_heights_bin_is_never_moved_under_it(self):
        w = World()
        w.floored(w.b, cm=137)
        for k in (w.root, w.a, w.c):
            w.floored(k, cm=170)
        w.old = {k: [row[0], row[1], 17000, row[3]] for k, row in w.old.items()}
        deck = np.array([[[1.5, 1.7, -1], [3.5, 1.7, -1], [1.5, 1.7, 1]]], float)
        survey = r.probe([("west-stairs/Travertine", 0, 0, deck)], {w.root, w.a, w.b, w.c},
                         w.floor)
        self.assertEqual(survey.covered, {}, "a surface 0.33 m above the floor is no cover")
        self.assertEqual((sorted(survey.surfaces), survey.tops), ([w.b], {w.b: 170}))
        w.floor, w.mismatches = r.floor_patch(w.floor, survey)
        self.assertEqual(w.mismatches[w.b] | dict(surface_m=None), dict(
            key=w.b, east=2, south=0, old_cm=137, new_cm=170, part="west-stairs",
            material="Travertine", surface_m=None, heights_bin_m=1.37))
        result = w.rebuild()
        self.assertEqual(result.streets[w.b], w.old[w.b], "it stays on the walkable surface")
        self.assertEqual((result.regraded, result.failures), (set(), {}))
        self.assertEqual(result.kept, {w.a, w.b, w.c})
        report = r.headroom_report(result, w.world())
        self.assertEqual((report["failed_cells"], report["floor_mismatch_link_ends"]), ([], [w.b]))

    def test_overhead_cover_is_measured_from_the_walkable_surface(self):
        w = World()
        w.floored(w.b, cm=70)
        deck = np.array([[[1.5, 1.0, -1], [3.5, 1.0, -1], [1.5, 1.0, 1]]], float)
        survey = r.probe([("deck/Paving", 0, 0, deck), ("roof/Slate", 0, 0, deck + [0, 2.1, 0])],
                         {w.a, w.b}, w.floor)
        self.assertEqual(survey.tops, {w.b: 100})
        self.assertEqual([h[2] for h in survey.covered[w.b]], ["roof/Slate"],
                         "2.40 m above heights.bin but 2.10 m above the deck")
        w.floor, w.mismatches = r.floor_patch(w.floor, survey)
        w.covered = survey.covered
        result = w.rebuild()
        rows = r.headroom_report(result, w.world())["covers"][str(w.b)]
        self.assertEqual([(c["part"], c["material"], c["low_above_floor_m"]) for c in rows],
                         [("roof", "Slate", 2.1)])

    def test_a_node_is_never_lowered_into_a_sunken_pit(self):
        w = World()
        pit = cell(4, 0)
        w.old[pit] = street(w.c, 4, 0, 1.2)
        w.floored(pit, cm=-50)
        w.support.add(pair(w.c, pit))
        result = w.rebuild(needs=r.Needs(bindings=[pit]))
        self.assertEqual(result.streets[pit], w.old[pit], "the pit row keeps its legacy height")
        self.assertNotIn(pit, result.regraded | result.region)
        self.assertEqual(result.failures[pit], "off floor")
        self.assertEqual(result.ramps, [], "a garden pit is not a missing join")
        self.assertIn(pit, result.failing)
        self.assertEqual(r.regrade_report(result, w.world())["violations"], [])
        result.regraded.add(pit)
        result.streets[pit][2] = -5000
        self.assertEqual(r.regrade_report(result, w.world())["violations"], [pit])


class Ramps(unittest.TestCase):
    def steep(self):
        w = World()
        w.floored(w.b, w.c, cm=200)
        w.old[w.b] = street(w.a, 2, 0, 2.0)
        w.old[w.c] = street(w.b, 3, 0, 2.0)
        w.floored(cell(-1, 0))
        return w

    def test_a_ramp_is_proposed_only_on_a_walking_path_at_a_missing_join_never_at_a_stair(self):
        w = self.steep()
        result = w.rebuild(needs=r.Needs(bindings=[w.c]))
        self.assertEqual([site["link"] for site in result.ramps], [[w.b, w.a]])
        site = result.ramps[0]
        self.assertEqual((site["rise_m"], site["run_m"], site["steps"]), (1.0, 1, 3))
        self.assertFalse(site["built"])
        self.assertEqual(site["rule"], r.RAMP_RULE)
        self.assertEqual(result.failures[w.b], "rise")
        self.assertNotIn(w.c, result.failures, "c passes")
        off_path = w.rebuild(needs=r.Needs(bindings=[w.a]))
        self.assertEqual(off_path.ramps, [], "no binding chain or approach needs b")
        self.assertEqual(off_path.off_path_joins, [[w.b, w.a]])
        approach = w.rebuild(needs=r.Needs(approaches=dict(east=(w.c, w.root))))
        self.assertEqual([site["link"] for site in approach.ramps], [[w.b, w.a]])
        w.stairs.add(w.b)
        stair = w.rebuild(needs=r.Needs(bindings=[w.c]))
        self.assertEqual(stair.streets[w.b][2], 200*100, "a stair keeps its measured tread")
        self.assertEqual((stair.ramps, stair.stair_joins), ([], [[w.b, w.a]]))
        self.assertEqual(stair.failures[w.b], "rise")

    def test_a_ramp_an_owner_decision_withdrew_is_recorded_and_never_published(self):
        w = self.steep()
        record = dict(decision="RC-17", reason="a garden pit is not a missing join")
        with patch.object(r, "WITHDRAWN_RAMPS", {(w.b, w.a): record}):
            result = w.rebuild(needs=r.Needs(bindings=[w.c]))
            rows = r.withdrawn_report(result, w.world(), r.Needs(bindings=[w.c]))
        self.assertEqual((result.ramps, result.withdrawn), ([], [[w.b, w.a]]))
        self.assertEqual(r.ramp_files(result.ramps, w.world()), {})
        self.assertEqual(rows, [dict(record, link=[w.b, w.a], supported=True, failure="rise",
                                     found_by_rule_this_run=True, bindings_waiting=[w.c])])

    def test_a_ramp_site_gets_a_private_glb_and_a_height_patch_in_city_coordinates(self):
        w = self.steep()
        result = w.rebuild(needs=r.Needs(bindings=[w.c]))
        files = r.ramp_files(result.ramps, w.world())
        self.assertEqual(sorted(files), [f"ramp-{w.b}-heights.json", f"ramp-{w.b}.glb"])
        patch = json.loads(files[f"ramp-{w.b}-heights.json"])
        self.assertTrue(patch["private"] and not patch["activation_enabled"])
        self.assertEqual([(c["east"], c["south"], c["new_cm"]) for c in patch["cells"]],
                         [(2, 0, 200), (1, 0, 167), (0, 0, 133), (-1, 0, 100)])
        steps = np.diff([c["new_cm"] for c in patch["cells"]])
        self.assertTrue((abs(steps) <= 36).all(), "each cardinal step passes the step rule")
        glb = files[f"ramp-{w.b}.glb"]
        self.assertEqual(glb[:4], b"glTF")
        size = struct.unpack_from("<I", glb, 12)[0]
        accessor = json.loads(glb[20:20+size])["accessors"][0]
        self.assertEqual([round(v, 3) for v in accessor["max"]], [2.0, 2.0, .5])
        self.assertEqual(round(accessor["min"][0], 3), -1.0)

    def test_a_floorless_binding_cell_lands_in_geometry_fixes_and_is_never_patched(self):
        w = World()
        w.floor[w.c] = r.MISSING
        needs = r.Needs(bindings=[w.c, w.c, w.b], routes=[dict(id=7, entry=w.c, exit=w.b)])
        result = w.rebuild(keep={w.c}, needs=needs)
        boxes = dict(near=([2.5, 0, -1], [4, 3, 1]), far=([40, 0, 40], [50, 3, 50]))
        fixes = r.geometry_fixes(result, w.world(), boxes, needs)
        self.assertEqual(len(fixes["cells"]), 1)
        entry = fixes["cells"][0]
        self.assertEqual((entry["key"], entry["east"], entry["south"], entry["cause"]),
                         (w.c, 3, 0, "no floor"))
        self.assertEqual((entry["distinct_binding_keys"], entry["bindings_with_repeats"]), (1, 2))
        self.assertEqual((entry["walks"], entry["parts_nearby"]), ([7], ["near"]))
        self.assertIn("E3 S0", entry["fix"])
        self.assertEqual(result.streets[w.c], w.old[w.c], "no height is invented")
        self.assertEqual(result.ramps, [])


def reissued(files, report):
    """The published files with a different report and a checksum list that matches it."""
    files = dict(files, **{"report.json": r.bank.dump(report)})
    files[r.SUMS] = r.s.checksums_named(files, sorted(k for k in files if k != r.SUMS))
    return files


def release_folder(tmp, name, files):
    """A folder holding the files and a SHA256SUMS that lists them."""
    folder = Path(tmp)/name
    for path, raw in files.items():
        (folder/path).parent.mkdir(parents=True, exist_ok=True)
        (folder/path).write_bytes(raw)
    sums = "".join(f"{hashlib.sha256(raw).hexdigest()}  {path}\n"
                   for path, raw in sorted(files.items()))
    (folder/r.SUMS).write_text(sums)
    return folder


class Roots(unittest.TestCase):

    def test_a_city_root_is_verified_through_its_own_sha256sums(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = release_folder(tmp, "city", {"heights.bin": b"floor", "a/b.json": b"{}"})
            city = r.release_root(folder)
            self.assertEqual(city.sums, r.bank.sha((folder/r.SUMS).read_bytes()))
            self.assertEqual(city.read("a/b.json"), b"{}")
            (folder/"heights.bin").write_bytes(b"other")
            with self.assertRaisesRegex(ValueError, "stale hash"):
                city.read("heights.bin")
            with self.assertRaisesRegex(ValueError, "not listed"):
                city.read("unlisted.bin")
            with self.assertRaisesRegex(ValueError, "absolute"):
                r.release_root(Path("relative/city"))

    def test_no_release_digest_is_pinned_in_the_tool(self):
        source = Path(r.__file__).read_text()
        for digest in ("2c4e6706d343", "ff129580b7af", "4080c7e7b6ca", "50a1295efed1",
                       "e4aa571493c1", "bad92f2e04dd"):
            self.assertNotIn(digest, source)
        for name in ("s.PLACEMENT", "layers.OUTPUT", "RC_REGISTER", "bank.OUTPUT"):
            self.assertNotIn(name, source)

    def test_a_floor_that_differs_from_the_continuity_floor_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            tree = dict(floor=r.bank.sha(b"floor"), placement=r.bank.sha(b"placement"),
                        main_stair=r.s.ROOT, **r.FLAGS)
            files = {"floor.i16le": b"floor", "placement.json": b"placement",
                     "street-tree.json": r.bank.dump(tree)}
            continuity = r.release_root(release_folder(tmp, "continuity", files))
            self.assertEqual(r.continuity_tree(continuity, b"floor", b"placement"), tree)
            with self.assertRaisesRegex(ValueError, "floor differs"):
                r.continuity_tree(continuity, b"other floor", b"placement")
            with self.assertRaisesRegex(ValueError, "placement differs"):
                r.continuity_tree(continuity, b"floor", b"other placement")


class Checks(unittest.TestCase):
    def test_a_box_is_recomputed_at_the_new_placement(self):
        old = [dict(id="compass", bounds=dict(min=[0, 0, 0], max=[2, 5, 2]))]
        new = [dict(id="compass", bounds=dict(min=[40, 0, 40], max=[42, 5, 42]))]
        before = r.lateral_mask(r.part_boxes(old), ["compass"])
        after = r.lateral_mask(r.part_boxes(new), ["compass"])
        self.assertTrue(before[cell(1, 1)] and not after[cell(1, 1)])
        self.assertTrue(after[cell(41, 41)] and after[cell(41+r.IMPACT_PAD, 41)])
        self.assertFalse(after[cell(42+r.IMPACT_PAD+1, 41)])
        with self.assertRaisesRegex(ValueError, "missing from the placement"):
            r.lateral_mask(r.part_boxes(new), ["compass", "great-stair"])

    def test_an_approach_that_does_not_reach_the_hall_fails(self):
        w = World()
        w.support.discard(pair(w.a, w.b))
        result = w.rebuild()
        report = r.approach_report(result, dict(good=(w.a, w.root), cut=(w.c, w.root)))
        self.assertTrue(report["good"]["passed"])
        self.assertFalse(report["cut"]["passed"])
        self.assertEqual(report["cut"]["failed_links"], [w.b])

    def test_a_walk_whose_endpoint_binding_no_longer_lands_fails(self):
        w = World()
        w.floor[w.c] = r.MISSING
        result = w.rebuild(keep={w.c})
        routes = [dict(id=1, entry=w.b, exit=None, points=[w.old[w.b][1:]]),
                  dict(id=2, entry=w.b, exit=w.c, points=[w.old[w.b][1:], w.old[w.c][1:]])]
        bindings = r.binding_report(result, [w.b, w.b, w.c], w.floor)
        self.assertEqual((bindings["total"], bindings["distinct"], bindings["landed"]), (3, 2, 2))
        self.assertEqual(bindings["failed"], {str(w.c): "no floor"})
        walks = r.walk_report(result, routes, w.floor)
        self.assertEqual((walks["total"], walks["passed"]), (2, 1))
        self.assertEqual(walks["checked"], "endpoints and chains")
        self.assertIn("2", walks["failed"])

    def test_headroom_under_a_low_overhead_fails_even_on_a_kept_link(self):
        w = World()
        low = np.array([[[1.5, 2.5, -1], [3.5, 2.5, -1], [1.5, 2.5, 1]]], float)
        high = low + [0, 2, 0]
        cells = {w.a, w.b}
        covered = r.probe([("arch", 0, 0, low), ("roof", 0, 0, high)], cells, w.floor).covered
        self.assertEqual(sorted(covered), [w.b])
        self.assertEqual([c[2] for c in covered[w.b]], ["arch"])
        w.covered = covered
        result = w.rebuild()
        self.assertEqual(result.failures[w.b], "headroom")
        self.assertEqual(result.failing, {w.b, w.c}, "never regraded, so the rows stay")
        report = r.headroom_report(result, w.world())
        self.assertEqual((report["cells"], report["failed_cells"]), (4, [w.b]))

    def test_headroom_refuses_a_floored_end_it_never_probed(self):
        w = World()
        result = w.rebuild()
        with self.assertRaisesRegex(ValueError, "not probed"):
            r.headroom_report(result, replace(w.world(), probed={w.a}))

    def test_the_distance_tier_is_never_read_for_walking(self):
        part = dict(id="p", translation=[0, 0, 0],
                    detail=dict(file="../modules/detail/p.glb", sha256="d", bytes=1, triangles=1),
                    distance=dict(file="../modules/distance/p.glb", sha256="f", bytes=1,
                                  triangles=1),
                    bounds=dict(min=[0, 0, 0], max=[1, 1, 1]))
        read = []
        with patch.object(r, "read_model", side_effect=lambda city, p: read.append(p) or b""), \
                patch.object(r, "triangles", return_value=iter(())) as faces:
            list(r.detail_source("city", [part], ((-5, -5), (5, 5))))
        self.assertEqual(read, [part])
        self.assertEqual(faces.call_args.args[2], r.DETAIL)
        self.assertEqual(r.model_name(part, r.DETAIL), "modules/detail/p.glb")
        with self.assertRaises(ValueError):
            r.model_name(part, "distance")

    def test_a_digest_mismatch_on_any_input_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"input.json"
            path.write_bytes(b"{}\n")
            self.assertEqual(r.bank.checked(path, r.bank.sha(b"{}\n")), b"{}\n")
            with self.assertRaisesRegex(ValueError, "stale hash"):
                r.bank.checked(path, "0"*64)
            (Path(tmp)/"SHA256SUMS").write_bytes(f"{'0'*64}  input.json\n".encode())
            listing = r.bank.sha((Path(tmp)/"SHA256SUMS").read_bytes())
            with self.assertRaisesRegex(ValueError, "stale hash"):
                r.listed(Path(tmp), listing, "input.json")

    def test_readback_re_derives_the_changed_rows_and_refuses_wrong_report_sets(self):
        w = World(origin=r.bank.position(r.s.ROOT))
        w.old[w.c] = street(w.b, r.bank.position(w.c)[0], r.bank.position(w.c)[1], 1.5)
        inputs = r.Inputs(w.old, r.Needs(), w.world(), {}, [], dict(placement="p", floor="f"))
        files, _ = r.build(inputs)
        r.readback(files, inputs)
        report = json.loads(files["report.json"])
        self.assertEqual((report["rebuilt"], report["added"], report["retired"]), ([w.c], [], []))
        self.assertEqual(report["kept"]["links"], 2)
        for name, wrong in (("rebuilt", [w.a, w.c]), ("retired", [w.b]), ("added", [w.b])):
            with self.subTest(name):
                forged = dict(report, **{name: wrong})
                with self.assertRaisesRegex(ValueError, f"report {name} differs"):
                    r.readback(reissued(files, forged), inputs)
        forged = dict(report, kept=dict(report["kept"], links=3))
        with self.assertRaisesRegex(ValueError, "kept proof"):
            r.readback(reissued(files, forged), inputs)


class RenderSite(unittest.TestCase):
    """The render tool's checks, run without Blender."""

    def city(self, tmp, model="modules/detail/p.glb", write_model=True, raw=b"glTF model"):
        folder = Path(tmp)/"city"
        part = dict(id="p", translation=[1.0, 2.0, 3.0],
                    bounds=dict(min=[-2, 0, -2], max=[2, 4, 2]),
                    detail=dict(file="../"+model, sha256=hashlib.sha256(raw).hexdigest(),
                                bytes=len(raw), triangles=1),
                    distance=dict(file="../modules/distance/p.glb", sha256="0"*64, bytes=1,
                                  triangles=1))
        far = dict(part, id="far", bounds=dict(min=[300, 0, 300], max=[301, 1, 301]))
        files = {"threshold/placement.json": r.bank.dump(dict(parts=[part, far])),
                 "heights.bin": np.full(r.N, 150, "<i2").tobytes(), model: raw}
        root = release_folder(tmp, "city", files)
        if not write_model:
            (folder/model).unlink()
        return root

    def test_the_site_plan_takes_the_touching_detail_parts_with_their_translation(self):
        with tempfile.TemporaryDirectory() as tmp:
            plan = render.plan_site(self.city(tmp), 0, 0, 5)
            self.assertEqual([(p["id"], p["translation"]) for p in plan["parts"]],
                             [("p", [1.0, 2.0, 3.0])])
            self.assertTrue(plan["parts"][0]["file"].endswith("modules/detail/p.glb"))
            self.assertEqual((plan["site"], plan["up"], plan["ramp"]), ([0, 0], 1.5, None))

    def test_the_render_tool_refuses_a_missing_glb(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ValueError, "missing GLB"):
                render.plan_site(self.city(tmp, write_model=False), 0, 0, 5)
            with self.assertRaisesRegex(ValueError, "missing GLB"):
                render.plan_site(self.city(tmp), 0, 0, 5, ramp=Path(tmp)/"none/ramp.glb")

    def test_the_render_tool_refuses_a_distance_tier_path(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ValueError, "detail model path"):
                render.plan_site(self.city(tmp, model="modules/distance/p.glb"), 0, 0, 5)

    def test_the_render_tool_refuses_a_digest_mismatch(self):
        with tempfile.TemporaryDirectory() as tmp:
            city = self.city(tmp)
            (city/"modules/detail/p.glb").write_bytes(b"glTF other")
            with self.assertRaisesRegex(ValueError, "stale hash"):
                render.plan_site(city, 0, 0, 5)

    def test_a_ramp_is_verified_through_the_sha256sums_beside_it(self):
        with tempfile.TemporaryDirectory() as tmp:
            ramp = release_folder(tmp, "out", {"ramp-1.glb": b"glTF ramp"})/"ramp-1.glb"
            plan = render.plan_site(self.city(tmp), 0, 0, 5, ramp=ramp)
            self.assertEqual(plan["ramp"]["sha256"], hashlib.sha256(b"glTF ramp").hexdigest())
            ramp.write_bytes(b"glTF changed")
            with self.assertRaisesRegex(ValueError, "stale hash"):
                render.plan_site(self.city(tmp), 0, 0, 5, ramp=ramp)


PRIVATE = os.environ.get("RC11_PRIVATE_WITNESS")
HEADLINE = dict(approaches=5, approaches_passed=5, edges=9424, edges_passed=9235,
                bindings=72, bindings_landed=45, walks=42, walks_passed=24,
                walks_checked="endpoints and chains", headroom_failures=0, ramps=0,
                off_path_joins=0, stair_joins=0, links_kept=7192, links_rebuilt=556,
                links_retired=70, links_failing_unchanged=189, nodes_added=1487, rejoins=170,
                nodes_regraded=489, regrade_violations=0, floor_mismatches=925,
                floor_mismatch_link_ends=27, withdrawn_ramps=1, geometry_fixes=105)
PIT = [642728+i for i in range(7)]  # Row S272 E16-E22, the RC-17 garden pit.


@unittest.skipUnless(PRIVATE, "set RC11_PRIVATE_WITNESS=crowns:city:continuity:output "
                     "to run on the private inputs")
class PrivateWitness(unittest.TestCase):
    """Ignored by default. Runs the preflight on the real inputs and the published output."""

    def test_preflight_matches_the_published_output(self):
        crowns, city, continuity, output = map(Path, PRIVATE.split(":"))
        inputs = r.load(crowns, city, continuity)
        files, summary = r.build(inputs)
        report = r.decode(files["report.json"])
        self.assertEqual({k: summary[k] for k in HEADLINE}, HEADLINE)
        self.assertEqual(report["edges"]["legacy"] + report["edges"]["retired"], 8007)
        self.assertEqual(report["kept"]["sha256_before"], report["kept"]["sha256_after"])
        self.assertEqual(report["kept"]["links"], 7192+189)
        headroom = report["headroom"]
        self.assertEqual((headroom["cells"], headroom["floorless_ends"], headroom["probed"]),
                         (9318, 107, 225806))
        self.assertEqual((headroom["covered_cells"], headroom["floor_mismatch_cells"],
                          len(headroom["floor_mismatch_link_ends"])), (64, 925, 27))
        self.assertTrue({146071, 146072, 150011, 150012} <= set(
            headroom["floor_mismatch_link_ends"]), "the four nodes stand on the Travertine")
        self.assertEqual(report["ramps"], [])
        withdrawn = report["withdrawn_ramps"]
        self.assertEqual([(w["link"], w["supported"], w["bindings_waiting"]) for w in withdrawn],
                         [([642735, 642734], False, [602460, 665495])])
        self.assertEqual(report["bindings"]["distinct"], 52)
        causes = [c["cause"] for c in r.decode(files["geometry-fixes.json"])["cells"]]
        self.assertEqual([causes.count(k) for k in ("no floor", "no support", "headroom")],
                         [67, 38, 0])
        fixes = {c["key"] for c in r.decode(files["geometry-fixes.json"])["cells"]}
        self.assertTrue({642724, 644664} <= fixes, "round 1's inside spots still need geometry")
        tree = r.decode(files["street-tree.json"])
        self.assertEqual([tree["streets"][str(k)] for k in PIT], [inputs.old[k] for k in PIT],
                         "the garden pit keeps its legacy rows")
        patch_file = r.decode(files["floor-patch.json"])
        self.assertTrue(patch_file["private"] and not patch_file["activation_enabled"])
        self.assertEqual(len(patch_file["cells"]), 925)
        r.cardinal_tree({int(k): row for k, row in tree["streets"].items()})
        self.assertEqual(r.decode(files["release.json"])["inputs"]["city_sums"],
                         r.bank.sha((city/r.SUMS).read_bytes()))
        listing = r.bank.inventory(output, r.bank.sha(files[r.SUMS]))
        self.assertEqual(sorted(listing), sorted(k for k in files if k != r.SUMS))
        for name, digest in listing.items():
            self.assertEqual(r.bank.checked(output/name, digest), files[name])


if __name__ == "__main__":
    unittest.main()

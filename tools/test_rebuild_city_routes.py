"""Synthetic fixtures for the private RC-11 route rebuild. No private payloads or machine paths."""
from dataclasses import replace
import hashlib
import json
import os
from pathlib import Path
import struct
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import MagicMock, patch

import numpy as np

import rebuild_city_routes as r
import render_city_route_site as render


def cell(x, z):
    return r.bank.index((x, z))


def street(parent, x, z, metres):
    return [parent, x*r.METRE, round(metres*r.METRE), z*r.METRE]


def pair(a, b):
    return (min(a, b), max(a, b))


STUDY = r.s.walking_stone({})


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
        self.gardens = frozenset()
        self.rails = np.zeros((0, 3, 3))
        self.railed = frozenset()
        self.stone = {}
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
        for name in ("gardens", "rails", "railed", "stone"):
            setattr(world, name, getattr(self, name))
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
                         w.floor, STUDY)
        self.assertEqual(survey.covered, {}, "a surface 0.33 m above the floor is no cover")
        self.assertEqual((sorted(survey.surfaces), survey.tops), ([w.b], {w.b: 170}))
        w.floor, w.mismatches, _ = r.floor_patch(w.floor, survey)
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
                         {w.a, w.b}, w.floor, STUDY)
        self.assertEqual(survey.tops, {w.b: 100})
        self.assertEqual([h[2] for h in survey.covered[w.b]], ["roof/Slate"],
                         "2.40 m above heights.bin but 2.10 m above the deck")
        w.floor, w.mismatches, _ = r.floor_patch(w.floor, survey)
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
        self.assertEqual((result.ramps, result.withdrawn_links), ([], [[w.b, w.a]]))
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


class SurveyRecord(unittest.TestCase):
    """A release city's continuity is taken only for that city, as these tools survey it."""

    def record(self, **changed):
        record = dict(tool=r.s.tool_digest(), sums="city", placement=r.bank.sha(b"placement"),
                      floor=r.bank.sha(b"floor"), lift_passage_covered=[])
        return dict(city=dict(record, **changed))

    def check(self, release):
        r.require_survey_record(release, "city", b"placement", b"floor")

    def test_the_matching_record_and_the_studys_continuity_are_taken(self):
        self.check(self.record())
        self.check({})

    def test_another_tool_city_placement_or_floor_is_refused_by_name(self):
        for field, message in (("tool", "another version of the street tools"),
                               ("sums", "another release city"),
                               ("placement", "another placement"), ("floor", "another floor")):
            with self.subTest(field), self.assertRaisesRegex(
                    ValueError, "continuity was surveyed (by|from|on) "+message):
                self.check(self.record(**{field: "older"}))

    def test_an_older_release_continuity_is_named_not_a_key_error(self):
        older = dict(city=dict(sums="city"))
        with self.assertRaisesRegex(ValueError, "another version of the street tools"):
            self.check(older)


class Loading(unittest.TestCase):
    """What load hands to the measured world."""

    def load(self, release):
        heights = np.full(r.N, 0, "<i2").tobytes()
        files = {"release.json": r.bank.dump(release)}
        city = SimpleNamespace(sums="city", listing={"register": "digest"},
                               read=lambda name: heights if name == "heights.bin"
                               else r.bank.dump(dict(parts=[])))
        continuity = SimpleNamespace(sums="c", listing={"street-tree.json": "t"},
                                     read=files.__getitem__)
        roots = {Path("/city"): city, Path("/continuity"): continuity}
        world = MagicMock()
        nav = dict(streets={}, bindings={})
        tree = dict(prior_evidence=dict(screened_ids=[]))
        with patch.object(r, "release_root", roots.__getitem__), \
                patch.object(r, "continuity_tree", return_value=tree), \
                patch.object(r, "city_register", return_value=("register", dict(parts=[]))), \
                patch.object(r, "load_lateral", return_value=(
                    {"study.json": {}, "approaches.json": {}}, {"approaches.json": "a"})), \
                patch.object(r, "load_legacy", return_value=(dict(routes={}), nav)), \
                patch.object(r, "lateral_ids"), patch.object(r, "lateral_mask"), \
                patch.object(r, "part_boxes"), patch.object(r, "approach_ends"), \
                patch.object(r, "measured_world", world):
            r.load(Path("/crowns"), Path("/city"), Path("/continuity"))
        return world.call_args.args[-1]

    def test_the_world_is_measured_on_the_continuitys_stone(self):
        record = dict(tool=r.s.tool_digest(), sums="city",
                      placement=r.bank.sha(r.bank.dump(dict(parts=[]))),
                      floor=r.bank.sha(np.full(r.N, 0, "<i2").tobytes()),
                      lift_passage_covered=[5])
        self.assertEqual(self.load(dict(city=record)), r.s.walking_stone(dict(city=record)))
        self.assertEqual(self.load({}), r.s.walking_stone({}))


class MeasuredStone(unittest.TestCase):
    """The probe and the floor-data gaps are told the walking stone."""

    def test_a_covered_passage_neither_raises_the_floor_nor_leaves_a_gap(self):
        w = World()
        w.floor[w.c] = r.MISSING
        passage = [flat(.5, 3.5, 0, 1.2, CoveredPassage.PASSAGE)]
        tree = dict(bindings={}, neighbours=[], streets={}, forbidden=[],
                    prior_evidence=dict(physical=[]))
        old = {w.c: w.old[w.c]}
        for covered, raised, gaps in (((), {w.a, w.b}, [w.c]), ((w.a, w.b, w.c), set(), [])):
            stone = r.s.walking_stone(dict(city=dict(lift_passage_covered=list(covered))))
            with self.subTest(covered), patch.object(
                    r, "detail_source", lambda city, parts, box: iter(passage)):
                world = r.measured_world(None, [], tree, w.floor, old, r.Gardens(), set(), stone)
                self.assertEqual((set(world.mismatches) & {w.a, w.b}, sorted(world.stone)),
                                 (raised, gaps))


class SurveyStone(unittest.TestCase):
    """The support check walks on the stone the continuity was surveyed with."""

    def test_the_lift_paving_supports_a_release_city_continuity_only(self):
        lift = flat(-.5, 1.5, 0, 1.0, "portico-and-approach/Lift | Paving")
        city = dict(city=dict(lift_passage_covered=[]))
        for record, supported in ((city, True), ({}, False)):
            with self.subTest(record), tempfile.TemporaryDirectory() as tmp:
                folder = release_folder(tmp, "continuity",
                                        {"release.json": r.bank.dump(record)})
                stone = r.continuity_stone(r.release_root(folder))
                link = cell(0, 0), cell(1, 0)
                self.assertEqual(link in r.support_spans([lift], {link: (1.0, 1.0)}, stone),
                                 supported)


class CoveredPassage(unittest.TestCase):
    """The routes rebuild reads from the continuity where the lift passage is under the island."""

    PASSAGE = "concourse-and-lower-passage/Lift | Paving"

    def stone(self, *covered):
        record = dict(city=dict(lift_passage_covered=list(covered)))
        with tempfile.TemporaryDirectory() as tmp:
            folder = release_folder(tmp, "continuity", {"release.json": r.bank.dump(record)})
            return r.continuity_stone(r.release_root(folder))

    def test_a_covered_passage_carries_no_half_of_a_link(self):
        passage = flat(-.5, 1.5, 0, 1.0, self.PASSAGE)
        link = cell(0, 0), cell(1, 0)
        for covered, carried in (((), [(0., 1.)]), ((link[1],), [(0., .5)]),
                                 ((link[0],), [(.5, 1.)])):
            with self.subTest(covered):
                spans = r.support_spans([passage], {link: (1.0, 1.0)}, self.stone(*covered))
                rows = sorted((round(a, 6), round(b, 6)) for a, b, *_ in spans[link])
                self.assertEqual((rows[0][0], rows[-1][1]), (carried[0][0], carried[0][1]))

    def test_a_covered_passage_never_raises_the_floor(self):
        w = World()
        passage = flat(.5, 2.5, 0, 1.2, self.PASSAGE)
        survey = r.probe([passage], {w.a, w.b}, w.floor, self.stone(w.b))
        floor, rows, review = r.floor_patch(w.floor, survey)
        self.assertEqual((sorted(rows), int(floor[w.a]), int(floor[w.b])), ([w.a], 120, 100))
        self.assertEqual(sorted(review), [w.b])
        self.assertIsNone(review[w.b]["patched_cm"])

    def test_a_covered_passage_is_no_floor_data_gap(self):
        w = World()
        w.floor[w.c] = r.MISSING
        passage = flat(2.5, 3.5, 0, 1.0, self.PASSAGE)
        self.assertEqual(list(r.floor_data_gaps([passage], w.old, w.floor, self.stone())), [w.c])
        self.assertEqual(r.floor_data_gaps([passage], w.old, w.floor, self.stone(w.c)), {})


class BankMark(unittest.TestCase):
    """The route tool reads a release's "X | bank" faces as stone X."""

    def read(self, *faces):
        """detail_source on a model that holds the given flat() faces."""
        part = dict(id="island", bounds=dict(min=[-5, 0, -5], max=[5, 2, 5]))
        model = [(name, triangles) for name, _, _, triangles in faces]
        with patch.object(r, "read_model", return_value=b""), \
                patch.object(r, "triangles", return_value=model):
            return list(r.detail_source("city", [part], ((-5, -5), (5, 5))))

    def test_the_mark_is_dropped_from_a_name_and_nothing_else(self):
        names = ["island/Warm paving | bank", "island/Sunwarmed rift | bank",
                 "side-stairs/Houses | Paving"]
        source = self.read(*(flat(0, 1, 0, 1.0, name) for name in names))
        self.assertEqual([row[0] for row in source],
                         ["island/Warm paving", "island/Sunwarmed rift", names[2]])

    def test_marked_paving_supports_a_link_and_marked_rock_does_not(self):
        link = cell(0, 0), cell(1, 0)
        for name, supported in (("island/Warm paving | bank", True),
                                ("island/Sunwarmed rift | bank", False)):
            with self.subTest(name):
                source = self.read(flat(-.5, 1.5, 0, 1.0, name))
                self.assertEqual(link in r.support_spans(source, {link: (1.0, 1.0)}, STUDY),
                                 supported)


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
        covered = r.probe([("arch", 0, 0, low), ("roof", 0, 0, high)], cells, w.floor, STUDY).covered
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

    def test_a_route_overlay_is_verified_and_keeps_the_points_in_the_square(self):
        points = [dict(key=1, point=[1.0, 0.5, -2.0], chain=True, garden=False),
                  dict(key=2, point=[9.0, 0.5, 0.0], chain=False, garden=False)]
        raw = r.bank.dump(dict(points=points))
        with tempfile.TemporaryDirectory() as tmp:
            route = release_folder(tmp, "out", {r.ROUTE_FILE: raw})/r.ROUTE_FILE
            plan = render.plan_site(self.city(tmp), 0, 0, 5, route=route)
            self.assertEqual((plan["route"]["points"], plan["route"]["sha256"]),
                             (points[:1], r.bank.sha(raw)))
            route.write_bytes(raw + b" ")
            with self.assertRaisesRegex(ValueError, "stale hash"):
                render.plan_site(self.city(tmp), 0, 0, 5, route=route)
            with self.assertRaisesRegex(ValueError, "missing route"):
                render.plan_site(self.city(tmp), 0, 0, 5, route=Path(tmp)/"none.json")


def flat(x0, x1, z, y, surface="south-flights/Houses | Sunlit limestone"):
    """An upward quad over x0..x1 and one cell across z, at height y."""
    a, b, c, d = [x0, y, z-.5], [x0, y, z+.5], [x1, y, z+.5], [x1, y, z-.5]
    return surface, 0, 0, np.array([[a, b, c], [a, c, d]], float)


def upright(x, z, low, high, surface="south-flights/Houses | Sunlit limestone"):
    """A vertical quad across one cell at x, from low to high."""
    a, b, c, d = [x, low, z-.5], [x, high, z-.5], [x, high, z+.5], [x, low, z+.5]
    return surface, 0, 0, np.array([[a, b, c], [a, c, d]], float)


def rail(z, low=1.0, high=2.2):
    """A railing strip along z from x=-1 to x=5, in the railing's material."""
    a, b, c, d = [-1, low, z], [5, low, z], [5, high, z], [-1, high, z]
    return np.array([[a, b, c], [a, c, d]], float)


LOW, HIGH = 1.4592361450195312, 1.8192367553710938  # float32 treads: 0.36000061 m apart.


def garden_doc(**changes):
    keys = [cell(15, 272), cell(16, 272)]
    doc = dict(release="release-test", parent_sums="p"*64, rc11_sums="f"*64,
               grid=[r.W, r.bank.ROWS], origin=[r.bank.WEST, r.bank.NORTH], pitch_m=1,
               beds=[dict(id="east-north", bounds=[14.8, 16.9, 271.6, 272.4], depth_m=2.3,
                          cells=[[15, 272], [16, 272]], keys=keys)],
               exclude_keys=keys, retire=[[15, 272]], via=[[15, 274], [16, 274]])
    return dict(doc, **changes)


class Gardens(unittest.TestCase):
    def test_a_garden_cell_is_never_used_listed_as_missing_floor_or_patched(self):
        w = World()
        w.gardens = frozenset({w.b})
        cells = r.floored_cells(w.floor, w.gardens)
        self.assertNotIn(w.b, cells)
        survey = r.probe([flat(1.5, 2.5, 0, 1.2, "deck/Paving")], cells | {w.a}, w.floor, STUDY)
        self.assertNotIn(w.b, survey.tops)
        self.assertNotIn(w.b, r.floor_patch(w.floor, survey)[1])
        w.floor[w.b] = r.MISSING
        needs = r.Needs(bindings=[w.c])
        result = w.rebuild(needs=needs)
        self.assertEqual((result.failures[w.b], result.failures[w.c]), ("garden", "garden"))
        self.assertNotIn(w.b, r.walkable_region(w.world(), w.root))
        self.assertEqual(result.regraded, set())
        self.assertEqual(r.geometry_fixes(result, w.world(), {}, needs)["cells"], [],
                         "a garden is never listed as missing floor")
        self.assertEqual(r.binding_report(result, [w.b], w.floor, w.gardens)["failed"],
                         {str(w.b): "garden"})

    def test_a_link_through_a_garden_is_rerouted_cardinally_or_fails_with_cause_garden(self):
        around = [cell(3, 1), cell(2, 1), cell(1, 1)]
        for detour in (True, False):
            with self.subTest(detour=detour):
                w = World()
                w.gardens = frozenset({w.b})
                if detour:
                    w.floored(*around)
                    w.support |= {pair(w.c, around[0]), pair(around[0], around[1]),
                                  pair(around[1], around[2]), pair(around[2], w.a)}
                needs = r.Needs(bindings=[w.c])
                result = w.rebuild(needs=needs)
                r.cardinal_tree(result.streets)
                report = r.garden_report(result, w.world(), w.old, needs, r.Gardens(w.gardens))
                if detour:
                    self.assertEqual(result.rejoins, [dict(node=w.c, old_parent=w.b,
                                                           path=[w.c, *around, w.a])])
                    self.assertEqual((report["rerouted"], report["retired"]), ([w.c], [w.b]))
                    self.assertEqual(report["bindings"]["landed"], [w.c])
                    self.assertNotIn(w.c, result.failures)
                else:
                    self.assertEqual(result.failures[w.c], "garden")
                    self.assertEqual((report["failing"], report["retired"]), ([w.b, w.c], []))
                    self.assertEqual(report["bindings"]["failing"], [w.c])

    def test_a_garden_file_on_another_grid_origin_or_pitch_is_refused(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"garden-cells.json"
            path.write_text(json.dumps(garden_doc()))
            gardens = r.load_gardens(path)
            self.assertEqual(gardens.keys, {cell(15, 272), cell(16, 272)})
            self.assertEqual(gardens.record, dict(
                path=str(path), sha256=r.bank.sha(path.read_bytes()), release="release-test",
                parent_sums="p"*64, rc11_sums="f"*64))
            self.assertEqual((gardens.retire, gardens.via), (((15, 272),), ((15, 274), (16, 274))))
            for name, value, message in (
                    ("grid", [r.bank.ROWS, r.W], "grid, origin or pitch"),
                    ("origin", [-491, -380], "grid, origin or pitch"),
                    ("pitch_m", 2, "grid, origin or pitch"),
                    ("exclude_keys", [cell(15, 272)], "exclude_keys differ")):
                with self.subTest(name):
                    path.write_text(json.dumps(garden_doc(**{name: value})))
                    with self.assertRaisesRegex(ValueError, message):
                        r.load_gardens(path)
            with self.assertRaisesRegex(ValueError, "absolute"):
                r.load_gardens(Path("relative/garden-cells.json"))

    def test_the_reroute_keeps_055_m_from_a_rail_and_fails_honestly_when_too_narrow(self):
        around = [cell(3, 1), cell(2, 1), cell(1, 1)]
        for z, clear in ((1.6, True), (1.45, False)):
            with self.subTest(rail=z):
                w = World()
                w.gardens = frozenset({w.b})
                w.floored(*around)
                w.support |= {pair(w.c, around[0]), pair(around[0], around[1]),
                              pair(around[1], around[2]), pair(around[2], w.a)}
                w.rails = rail(z)
                w.railed = r.railed_cells(w.rails, w.floor)
                clearance = r.rail_clearance(w.rails, around[1], 100)
                self.assertAlmostEqual(clearance, round(z-1, 4))
                result = w.rebuild(needs=r.Needs(bindings=[w.c]))
                if clear:
                    self.assertFalse(set(around) & w.railed)
                    self.assertEqual(result.rejoins[0]["path"], [w.c, *around, w.a])
                else:
                    self.assertTrue(set(around) <= w.railed)
                    self.assertEqual(result.failures[w.c], "garden", "no forced reroute")
                    self.assertIn(f"E2 S1 is {clearance} m from the railing",
                                  r.step_failures(around[0], around[1], w.world()))


class FloorPatchAndRegrade(unittest.TestCase):
    def test_a_non_paving_patch_top_is_flagged_and_not_used(self):
        w = World()
        survey = r.probe([flat(1.5, 2.5, 0, 1.2, "grove-2-1/Canopy | Pine"),
                          flat(2.5, 3.5, 0, 1.1, "street/Warm paving"),
                          flat(2.5, 3.5, 0, 1.3, "great-stair/Houses | Bronze")],
                         {w.b, w.c}, w.floor, STUDY)
        self.assertEqual((survey.tops, survey.covered), ({w.c: 110}, {}))
        floor, rows, review = r.floor_patch(w.floor, survey)
        self.assertEqual((floor[w.b], floor[w.c]), (100, 110), "the canopy is never floor")
        self.assertEqual((rows[w.c]["material"], sorted(review)), ("Warm paving", [w.b, w.c]))
        self.assertEqual({k: (v["material"], v["needs_review"], v["used"], v["patched_cm"])
                          for k, v in review.items()},
                         {w.b: ("Canopy | Pine", True, False, None),
                          w.c: ("Houses | Bronze", True, False, 110)})
        w.floor, w.mismatches = floor, rows
        world = w.world()
        world.review = review
        patch_file = r.floor_patch_file(world, dict(floor="f"))
        self.assertEqual(patch_file["by_material"], {"street/Warm paving": 1})
        self.assertEqual(patch_file["needs_review_by_material"],
                         {"great-stair/Houses | Bronze": 1, "grove-2-1/Canopy | Pine": 1})

    def test_a_covered_link_end_is_not_regraded(self):
        w = World()
        w.old[w.b] = street(w.a, 2, 0, 1.5)
        w.covered = {w.b: [(3.0, 3.0, "arch/Stone", 0, 0)]}
        result = w.rebuild()
        self.assertNotIn(w.b, result.region)
        self.assertEqual(result.streets[w.b], w.old[w.b], "a covered end stays where it was")
        self.assertEqual(result.regraded, set())
        self.assertEqual(result.failures[w.b], "off floor")


class IntegerSteps(unittest.TestCase):
    def test_a_ceiling_220_cm_over_the_walkable_top_is_cover_and_221_cm_is_not(self):
        deck_y, ceiling_y = 57.6, 59.800001  # The weigh-house ceiling as surveyed: 2.200001 m.
        self.assertGreater(ceiling_y-deck_y, r.H, "a float test would drop it")
        for ceiling, covered in ((ceiling_y, True), (59.81, False)):
            with self.subTest(ceiling=ceiling):
                w = World()
                w.floored(w.b, cm=5753)
                deck = np.array([[[1.5, deck_y, -1], [3.5, deck_y, -1], [1.5, deck_y, 1]]], float)
                roof = deck + [0, ceiling-deck_y, 0]
                survey = r.probe([("weigh-house/Meridian | Limestone", 0, 0, deck),
                                  ("weigh-house/Meridian | Limestone", 0, 1, roof)],
                                 {w.b}, w.floor, STUDY)
                self.assertEqual(survey.tops, {w.b: 5760})
                self.assertEqual(w.b in survey.covered, covered)

    def test_a_36_cm_step_read_through_the_float_path_passes_and_37_cm_fails(self):
        self.assertGreater(HIGH-LOW, r.STEP, "the float difference is 0.36000061 m")
        self.assertFalse(r.layers.legal((LOW,), (HIGH,)), "the continuity's float test refuses")
        self.assertTrue(r.step_ok(r.height_units(LOW), r.height_units(HIGH)))
        self.assertTrue(r.at_step_limit((LOW, LOW), (HIGH, HIGH), 146, 182))
        over = HIGH + .01
        self.assertFalse(r.step_ok(r.height_units(LOW), r.height_units(over)))
        self.assertFalse(r.at_step_limit((LOW, LOW), (over, over), 146, 183))
        w = World()
        survey = r.probe([flat(1.5, 2.5, 0, HIGH, "deck/Paving")], {w.b}, np.where(
            np.arange(r.N) == w.b, 146, w.floor), STUDY)
        self.assertEqual(survey.tops, {w.b: 182}, "a 36 cm surface is a floor mismatch")

    def test_a_continuity_no_support_at_the_step_limit_is_overridden_and_others_kept(self):
        rows = dict(clear=0, wall=3, gap=6, over=9, forbidden=12)
        floor = np.full(r.N, r.MISSING, np.int64)
        bindings, faces = {}, []
        for name, z in rows.items():
            top = HIGH + (.01 if name == "over" else 0)
            for x, y in ((0, LOW), (1, top)):
                floor[cell(x, z)] = round(y*100)
                bindings[str(cell(x, z))] = dict(detail=dict(y=y), distance=dict(y=y))
            split = (.3, .7) if name == "gap" else (.5, .5)
            faces += [flat(-.5, split[0], z, LOW), flat(split[1], 1.5, z, top),
                      upright(.5, z, LOW, top)]
            if name == "wall":
                faces.append(upright(.5, z, LOW, 4.0, "wall/Stone"))
        tree = dict(bindings=bindings, neighbours=[], streets={},
                    forbidden=[[cell(0, 12), cell(1, 12)]])
        candidates = r.limit_pairs(tree, floor)
        self.assertEqual(sorted(candidates), [(cell(0, z), cell(1, z)) for z in (0, 3, 6)],
                         "a 37 cm step and a forbidden pair are no candidates")
        overrides = r.support_recheck(lambda: iter(faces), candidates, floor,
                                      r.s.walking_stone({}))
        self.assertEqual(sorted(overrides.supported), [(cell(0, 0), cell(1, 0))])
        row = overrides.supported[(cell(0, 0), cell(1, 0))]
        self.assertIn("0.36000061", row["continuity_reason"])
        self.assertEqual((row["integer_dy_cm"], row["heights_bin_cm"]), (36, [146, 182]))
        self.assertTrue(overrides.refused[(cell(0, 3), cell(1, 3))]["recheck"].startswith(
            "obstruction: wall/Stone"))
        self.assertEqual(overrides.refused[(cell(0, 6), cell(1, 6))]["recheck"],
                         "support gap or grade span on the detail tier")
        w = World(origin=(0, 0))
        w.floor = floor
        w.old = {cell(0, 0): street(None, 0, 0, LOW), cell(1, 0): street(cell(0, 0), 1, 0, 1.82)}
        w.root = cell(0, 0)
        w.support = set(overrides.supported)
        world = w.world()
        world.overrides = overrides
        result = r.rebuild(w.old, world, w.root)
        self.assertEqual(result.failures, {}, "the 36 cm link passes on the integer floor")
        report = r.override_report(world)
        self.assertEqual((report["supported"], report["refused"]), (1, 2))

    def test_a_cell_with_stone_but_no_floor_is_a_floor_data_gap(self):
        w = World()
        w.floor[w.c] = r.MISSING
        stone = flat(2.5, 3.5, 0, 1.0, "street/Warm paving")
        gaps = r.floor_data_gaps([stone], w.old, w.floor, STUDY)
        self.assertEqual(gaps, {w.c: dict(top_m=1.0, top_cm=100, part="street",
                                          material="Warm paving", street_m=1.0)})
        pedestal = flat(2.5, 3.5, 0, 1.6, "lantern/Travertine")
        self.assertEqual(r.floor_data_gaps([stone, pedestal], w.old, w.floor, STUDY), {},
                         "stone under a pedestal is no gap")
        w.stone = gaps
        needs = r.Needs(bindings=[w.c])
        result = w.rebuild(keep={w.c}, needs=needs)
        [entry] = r.geometry_fixes(result, w.world(), {}, needs)["cells"]
        self.assertEqual((entry["key"], entry["cause"], entry["stone"]["top_cm"]),
                         (w.c, "floor-data gap", 100))
        self.assertIn("Add the cell to the floor at 100 cm; no geometry is needed", entry["fix"])
        self.assertEqual(result.failures[w.c], "no floor", "the link still needs the floor data")


class Readback(unittest.TestCase):
    def test_readback_catches_a_wrong_regraded_set(self):
        w = World(origin=r.bank.position(r.s.ROOT))
        w.old[w.c] = street(w.b, r.bank.position(w.c)[0], r.bank.position(w.c)[1], 1.5)
        inputs = r.Inputs(w.old, r.Needs(), w.world(), {}, [], dict(placement="p", floor="f"))
        files, _ = r.build(inputs)
        r.readback(files, inputs)
        report = json.loads(files["report.json"])
        self.assertEqual(report["regraded"], [w.c])
        for wrong in ([], [w.a, w.c]):
            with self.subTest(wrong=wrong):
                with self.assertRaisesRegex(ValueError, "report regraded differs"):
                    r.readback(reissued(files, dict(report, regraded=wrong)), inputs)


PRIVATE = os.environ.get("RC11_PRIVATE_WITNESS")
# The 5-path form (crowns:city:continuity:output:gardens) runs with the RC-17 garden cells; the
# 4-path form runs without them and compares with an output only if it was made without them.
SHARED = dict(approaches=5, approaches_passed=5, bindings=72, bindings_landed=54, walks=42,
              walks_passed=31, walks_checked="endpoints and chains", headroom_failures=0,
              covered_cells=63, ramps=0, off_path_joins=0, stair_joins=0, links_kept=7263,
              links_rebuilt=530, nodes_added=1397, rejoins=173, nodes_regraded=489,
              regrade_violations=0, floor_mismatches=838, floor_mismatch_link_ends=28,
              floor_patch_needs_review=144, withdrawn_ramps=1, support_overrides=832,
              support_override_refusals=53, geometry_fixes=50, geometry_fixes_no_floor=0,
              geometry_fixes_floor_data_gaps=48, geometry_fixes_no_support=2,
              geometry_fixes_headroom=0)
HEADLINE = dict(SHARED, edges=9319, edges_passed=9190, links_retired=85,
                links_failing_unchanged=129, garden_beds=14, garden_cells=470,
                garden_links_touching=9, garden_links_rerouted=1, garden_links_retired=8,
                garden_links_failing=0)
HEADLINE_NO_GARDENS = dict(SHARED, edges=9330, edges_passed=9190, links_retired=74,
                           links_failing_unchanged=140, garden_beds=0, garden_cells=0)
HEADROOM = {True: (9221, 99, 225464), False: (9228, 103, 225806)}
BED_ROW = [642727+i for i in range(8)]  # Row S272 E15-E22, inside bed east-north (RC-17).


@unittest.skipUnless(PRIVATE, "set RC11_PRIVATE_WITNESS=crowns:city:continuity:output[:gardens] "
                     "to run on the private inputs")
class PrivateWitness(unittest.TestCase):
    """Ignored by default. Runs the preflight on the real inputs and the published output."""

    def test_preflight_matches_the_published_output(self):
        crowns, city, continuity, output, *garden_path = map(Path, PRIVATE.split(":"))
        gardens = r.load_gardens(garden_path[0]) if garden_path else r.Gardens()
        inputs = r.load(crowns, city, continuity, gardens)
        files, summary = r.build(inputs)
        report = r.decode(files["report.json"])
        headline = HEADLINE if garden_path else HEADLINE_NO_GARDENS
        self.assertEqual({k: summary[k] for k in headline}, headline)
        self.assertEqual(report["edges"]["legacy"] + report["edges"]["retired"], 8007)
        self.assertEqual(report["kept"]["sha256_before"], report["kept"]["sha256_after"])
        headroom = report["headroom"]
        self.assertEqual((headroom["cells"], headroom["floorless_ends"], headroom["probed"]),
                         HEADROOM[bool(garden_path)])
        covered = {c["key"]: c["covers"][0] for c in headroom["covered"]}
        self.assertEqual((headroom["garden_ends"], len(covered), covered[159122]["part"]),
                         (0, 63, "upper-court"), "a Travertine ceiling 2.20 m up")
        self.assertEqual({(c["part"], c["material"]) for k, c in covered.items() if k != 159122},
                         {("weigh-house", "Meridian | Limestone")}, "62 cells, 220 cm in whole cm")
        self.assertFalse(any(c["link_end"] for c in headroom["covered"]))
        self.assertTrue({146071, 146072, 150011, 150012} <= set(
            headroom["floor_mismatch_link_ends"]), "the four nodes stand on the Travertine")
        overrides = {tuple(o["pair"]): o for o in report["support_overrides"]["support_overrides"]}
        self.assertIn("0.36000061", overrides[(644664, 644665)]["continuity_reason"])
        self.assertEqual(overrides[(644705, 644706)]["integer_dy_cm"], 36)
        self.assertEqual(report["bindings"]["distinct"], 52)
        fixes = {c["key"]: c for c in r.decode(files["geometry-fixes.json"])["cells"]}
        self.assertEqual(sorted(k for k, c in fixes.items() if c["cause"] == "no support"),
                         [458377, 547555])
        self.assertFalse({642724, 644664} & set(fixes), "the pedestal is bypassed, the seam holds")
        for row in report["south_flights"]["bindings"]:
            self.assertEqual((row["failure"], row["uses_pedestal"], len(row["ramp_row_nodes"])),
                             (None, False, 12), row["binding"])
            self.assertTrue(all(n["rail_clear"] for n in row["site_nodes"]))
        self.assertFalse(report["south_flights"]["via"]["accepted"])
        tree = r.decode(files["street-tree.json"])
        if garden_path:
            self.assertFalse(set(BED_ROW) & set(map(int, tree["streets"])), "the bed row retired")
            self.assertEqual(report["gardens"]["bindings"]["landed"], [602460, 665495])
        patch_file = r.decode(files["floor-patch.json"])
        self.assertTrue(patch_file["private"] and not patch_file["activation_enabled"])
        self.assertEqual((len(patch_file["cells"]), len(patch_file["needs_review"])), (838, 144))
        self.assertEqual(patch_file["needs_review_by_material"]["great-stair/Houses | Bronze"], 83)
        r.cardinal_tree({int(k): row for k, row in tree["streets"].items()})
        release = r.decode(files["release.json"])["inputs"]
        self.assertEqual(release["city_sums"], r.bank.sha((city/r.SUMS).read_bytes()))
        self.assertEqual(release["gardens"], gardens.record)
        made = r.decode((output/"release.json").read_bytes())["inputs"].get("gardens")
        if made != gardens.record:
            self.skipTest("the output was made with another garden input")
        listing = r.bank.inventory(output, r.bank.sha(files[r.SUMS]))
        self.assertEqual(sorted(listing), sorted(k for k in files if k != r.SUMS))
        for name, digest in listing.items():
            self.assertEqual(r.bank.checked(output/name, digest), files[name])


if __name__ == "__main__":
    unittest.main()

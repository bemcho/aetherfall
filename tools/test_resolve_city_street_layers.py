"""Small synthetic fixtures for the offline continuity proof."""
from contextlib import redirect_stderr
from io import StringIO
from itertools import permutations
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import resolve_city_street_layers as l
from test_rebuild_city_bank import release_folder

FACES = l.s.STUDY_FACES


class Pairing(unittest.TestCase):
    """A network folder is accepted only for the stages and release it was made from."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tmp = Path(temporary.name).resolve()
        self.approaches = self.root("approaches", {"release.json": b"{}"})
        self.stages = l.s.Stages(None, None, self.approaches)
        self.files = {"placement.json": b"placement", "city": {"sums": "this city"}}

    def root(self, name, files):
        return l.bank.release_root(release_folder(self.tmp, name, files))

    def network(self, name, placement=b"placement", floor=b"floor", **record):
        files = {k: b"{}" for k in l.s.FILES[:-1]}
        files.update({"placement.json": placement, "floor.i16le": floor})
        release = dict(placement=l.sha(placement), floor=l.sha(b"floor"),
                       approaches_inventory=self.approaches.sums,
                       approaches_release=self.approaches.listing["release.json"],
                       city=self.files["city"], street_tree=l.sha(b"{}"), coverage=l.sha(b"{}"),
                       sections=l.sha(b"{}"))
        files["release.json"] = l.dump(dict(release, **record))
        return self.root(name, files)

    def refused(self, network, message):
        with self.assertRaisesRegex(ValueError, message):
            l.network_files(network, self.files, self.stages)

    def test_the_matching_network_is_accepted(self):
        raw = l.network_files(self.network("network"), self.files, self.stages)
        self.assertEqual(sorted(raw), sorted(l.s.FILES))

    def test_mixed_releases_and_parents_are_refused(self):
        self.refused(self.network("placement", b"other"), "another placement")
        self.refused(self.network("floor", floor=b"other"), "placement and floor")
        self.refused(self.network("parent", approaches_inventory="x"), "approaches_inventory")
        self.refused(self.network("city", city={"sums": "other city"}), "another release city")
        self.refused(self.network("tree", street_tree="0"), "street-tree.json")

    def test_a_network_from_another_version_of_the_survey_is_refused(self):
        self.files["city"] = {"sums": "this city", "tool": "current"}
        stale = self.network("tool", city={"sums": "this city", "tool": "older"})
        self.refused(stale, "another version of rebuild_city_streets.py")
        unrecorded = self.network("none", city={"sums": "this city"})
        self.refused(unrecorded, "another version of rebuild_city_streets.py")

    def test_a_release_network_read_without_its_city_names_the_city(self):
        network = self.network("release", city={"sums": "this city", "tool": "current"})
        del self.files["city"]
        self.refused(network, "another release city")

    def test_a_network_made_with_another_garden_list_is_refused(self):
        self.files["gardens"] = l.s.GardenMask(frozenset({1}), ("a", "b"))
        l.network_files(self.network("same", gardens=["a", "b"]), self.files, self.stages)
        self.refused(self.network("fewer", gardens=["a"]), "another garden list")
        self.refused(self.network("without"), "another garden list")
        del self.files["gardens"]
        self.refused(self.network("unasked", gardens=["a"]), "another garden list")

    def test_a_tampered_network_is_refused(self):
        network = self.network("network")
        (network.path/"coverage.json").write_bytes(b"[]")
        self.refused(network, "stale hash .*coverage.json")


class ReleaseFloor(unittest.TestCase):
    def test_a_floor_that_differs_from_the_city_heights_is_refused_with_its_cells(self):
        heights = np.full(l.N, 12, "<i2")
        floor = heights.copy()
        floor[[0, l.W+1]] = -32768, 48
        l.require_release_floor(dict(heights=heights.tobytes()), heights.tobytes())
        l.require_release_floor({}, floor.tobytes())
        with self.assertRaisesRegex(ValueError, "heights.bin in 2 cells.*-32768.*48"):
            l.require_release_floor(dict(heights=heights.tobytes()), floor.tobytes())


class PriorConflicts(unittest.TestCase):
    """Historical arrivals are support numbers on the geometry that recorded them."""

    def test_a_recorded_conflict_is_classified_by_the_rise_between_its_supports(self):
        supports = [(1.0, 1.0), (1.3, 1.3), (2.0, 2.0)]
        self.assertEqual(l.prior_kind(supports, {"0": [], "1": []}), "within_step")
        self.assertEqual(l.prior_kind(supports, {"0": [], "2": []}), "separated")

    def test_an_arrival_this_release_has_no_support_for_is_reported_not_indexed(self):
        self.assertEqual(l.prior_kind([(1.0, 1.0)], {"0": [], "1": []}), "supports_changed")
        self.assertEqual(l.prior_kind([], {"0": []}), "supports_changed")


def stacked(*heights):
    """One dry tier pair per height in metres, as the survey offers them."""
    return [(y, y) for y in heights]


class ReviewedLayers(unittest.TestCase):
    """The two cells whose upper layer the floor review chose."""

    def setUp(self):
        self.cells = [l.bank.index(c.east_south) for c in l.REVIEWED_LAYERS]
        self.options = {self.cells[0]: stacked(.84, 13.34), self.cells[1]: stacked(13.31, .81)}
        self.release = {"city": {}}

    def nodes(self, files=None, buried=(), aliases=()):
        surveyed = set(), {}, self.options, {}
        return l.reviewed_nodes(self.release if files is None else files, surveyed, buried, aliases)

    def test_the_two_cells_of_the_review(self):
        self.assertEqual([(c.east_south, c.height_cm) for c in l.REVIEWED_LAYERS],
                         [((255, 221), 1334), ((255, 222), 1331)])
        self.assertTrue(all(c.reason for c in l.REVIEWED_LAYERS))

    def test_a_release_city_takes_the_layer_at_the_reviewed_height(self):
        self.assertEqual(self.nodes(), {self.cells[0]: 1, self.cells[1]: 0})

    def test_the_study_takes_no_reviewed_layer(self):
        self.assertEqual(self.nodes(files={}), {})

    def test_both_tiers_must_lie_within_a_centimetre(self):
        for pair, chosen in (((13.349, 13.331), True), ((13.34, 13.352), False),
                             ((13.328, 13.34), False)):
            self.options[self.cells[0]] = [pair]
            with self.subTest(pair):
                if chosen:
                    self.assertEqual(self.nodes()[self.cells[0]], 0)
                else:
                    with self.assertRaisesRegex(ValueError, "E255 S221"):
                        self.nodes()

    def test_no_layer_or_two_layers_there_are_refused_with_what_was_found(self):
        k = self.cells[0]
        for options, found in ((stacked(.84, 9.5), r"\[84, 84\].*\[950, 950\]"),
                               (stacked(13.34, 13.345), r"\[1334, 1334\]"),
                               ([], "no dry layer")):
            self.options[k] = options
            with self.subTest(found), self.assertRaisesRegex(
                    ValueError, "E255 S221: expected one layer at 1334 cm.*"+found):
                self.nodes()

    def test_a_buried_or_coincident_support_is_no_layer_of_its_own(self):
        k = self.cells[0]
        self.options[k] = stacked(13.34, 13.345, 13.335)
        nodes = self.nodes(buried={(k, 0): {}}, aliases={(k, 2): 1})
        self.assertEqual(nodes[k], 1)

    def test_a_chosen_layer_settles_its_own_cell_and_no_other_conflict(self):
        # Cells 2 and 6 are each reached on two layers from fixed cells 1 and 4.
        edges = [((1, 0), (2, 0)), ((4, 0), (2, 1)), ((2, 0), (3, 0)), ((2, 1), (5, 0)),
                 ((1, 0), (6, 0)), ((4, 0), (6, 1))]
        for order in (edges, edges[::-1]):
            chosen, conflicts, dependent, links = l.resolve({1, 4}, order, {2: 0})
            self.assertEqual(chosen, {2: 0, 3: 0})
            self.assertEqual((set(conflicts), dependent), ({6}, [5]))
            self.assertEqual(links, [(1, 2), (2, 3)])

    def test_a_chosen_layer_reached_only_through_another_conflict_is_not_taken(self):
        edges = [((1, 0), (6, 0)), ((4, 0), (6, 1)), ((6, 0), (2, 0))]
        chosen, conflicts, dependent, _ = l.resolve({1, 4}, edges, {2: 0})
        self.assertEqual((chosen, set(conflicts), dependent), ({}, {6}, [2]))

    def test_a_chosen_layer_that_does_not_reach_the_main_stair_is_refused(self):
        k = self.cells[0]
        l.require_reviewed_layers({k: 1}, {k: 1}, {k: l.ROOT})
        l.require_reviewed_layers({k: 0}, {}, {k: l.ROOT})
        for chosen, roots in (({}, {}), ({k: 1}, {k: k}), ({k: 0}, {k: l.ROOT})):
            with self.assertRaisesRegex(ValueError, "E255 S221.*does not reach the main stair"):
                l.require_reviewed_layers({k: 1}, chosen, roots)


class StudyLabel(unittest.TestCase):
    def test_sections_name_the_release_city_they_were_surveyed_from(self):
        self.assertEqual(l.surveyed_inventory({"city": {"sums": "city sums"}}), "city sums")
        self.assertEqual(l.surveyed_inventory({}), l.s.INVENTORY)


class CommandLine(unittest.TestCase):
    def refused(self, *argv):
        errors = StringIO()
        with redirect_stderr(errors), self.assertRaises(SystemExit):
            l.main(list(argv))
        return errors.getvalue()

    def test_earlier_stages_are_arguments(self):
        self.assertIn("--network", self.refused("/crowns", "/c", "--bank", "/b",
                                                "--stairs", "/s", "--approaches", "/a"))

    def test_relative_paths_are_refused(self):
        self.assertIn("absolute path required", self.refused("/crowns", "comparison"))
        self.assertIn("absolute path required", self.refused("/crowns", "/c",
                                                             "--garden-cells", "g.json"))

    def test_an_output_beside_a_garden_list_is_accepted(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"gardens.json"
            path.write_text('{"beds": {}, "exclude_keys": []}')
            argv = ["/crowns", "/c", "--bank", "/b", "--stairs", "/s", "--approaches", "/a",
                    "--network", "/n", "--garden-cells", str(path), "--write", tmp+"/output"]
            with patch.object(l, "comparison", side_effect=KeyboardInterrupt), patch.object(
                    l.bank, "release_root"):
                with self.assertRaises(KeyboardInterrupt):
                    l.main(argv)

    def test_a_bad_output_is_refused_before_any_input_is_read(self):
        argv = ["/crowns", "/c", "--bank", "/b", "--stairs", "/s", "--approaches", "/a",
                "--network", "/n", "--write", "/nowhere/deep/out"]
        with patch.object(l, "comparison") as previous:
            with self.assertRaisesRegex(ValueError, "missing parent folder"):
                l.main(argv)
        previous.assert_not_called()


class Layers(unittest.TestCase):
    def test_late_disconnected_crossing_and_orphan(self):
        edges = [((1, 0), (2, 0)), ((2, 0), (3, 0)), ((2, 1), (4, 0)), ((4, 0), (5, 0))]
        for order in permutations(edges):
            chosen, conflicts, orphan, links = l.resolve({1, 5}, order)
            self.assertEqual(chosen, {4: 0})
            self.assertEqual(conflicts, {2: {0: [(1, 0), (3, 0)], 1: [(4, 0)]}})
            self.assertEqual(orphan, [3])
            self.assertEqual(links, [(4, 5)])

    def test_unresolved_arrival_propagates_and_alternate_survives(self):
        edges = [((1, 0), (2, 0)), ((1, 0), (2, 1)), ((2, 0), (3, 1)),
                 ((3, 0), (4, 0)), ((3, 1), (5, 0)), ((4, 0), (5, 0))]
        chosen, conflicts, orphan, links = l.resolve({1, 4}, edges)
        self.assertEqual(set(conflicts), {2, 3})
        self.assertEqual((chosen, orphan, links), ({5: 0}, [], [(4, 5)]))

    def test_no_seed_no_evidence_and_no_highest_preference(self):
        self.assertEqual(l.resolve({1}, [((2, 0), (3, 0))]), ({}, {}, [], []))
        self.assertEqual(l.resolve({1}, [((1, 0), (2, 0))])[0], {2: 0})
        hit = (9., "a", 0, 0)
        self.assertEqual(l.levels([hit, hit, (36., "b", 0, 0)], FACES["detail"]),
                         [hit, (36., "b", 0, 0)])

    def test_both_tiers_raw_rounded_and_exclusions(self):
        self.assertTrue(l.legal((0., 0.), (.36, -.36)))
        self.assertFalse(l.legal((0., 0.), (0., np.nextafter(.36, 1))))
        self.assertLessEqual(abs(-41.035+40.675), .36)
        self.assertFalse(l.legal((0., -41.035), (0., -40.675)))
        opts = {k: [(0., 0.)] for k in (0, 1, l.W-1, l.W, l.W+1)}
        links = [(a, b) for a, b in l.queries(opts, {0}, {(0, 1)}) if a != b]
        self.assertNotIn(((0, 0), (1, 0)), links)
        self.assertNotIn(((l.W-1, 0), (l.W, 0)), links)
        self.assertIn(((0, 0), (l.W+1, 0)), links)

    def test_substation_hole_and_unbacked_inlay(self):
        rows = [("stone", 0., .521, 0., 0.), ("stone", .522, 1., 0., 0.)]
        self.assertIsNone(l.support(rows, 0., 0.))
        rows = [("compass/Cast brass", 0., 1., 36., 36.)]
        self.assertIsNone(l.support(rows, 36., 36.))
        self.assertIsNotNone(l.support(rows+[(l.s.BACKING, 0., 1., 35.8, 35.8)], 36., 36.))

    def test_stacked_turns_water_and_missing_tier(self):
        k = l.bank.index((0, 0))
        def slab(y):
            return np.array([[[-.2, y, -.2], [-.2, y, .2], [.2, y, 0.]]])

        def source(root, files, tier, floors):
            for i, y in enumerate((0., 2., 4.) if tier == "detail" else (0., 2.)):
                yield "island/Warm paving", 0, i, slab(y)

        for sheet in ("West", "East"):
            with patch.object(l.s, "geometry", source), patch.object(
                    l.s, "water_geometry", return_value=[(sheet, 0, 0, slab(1.))]):
                _, _, options, _ = l.survey(None, {"faces": FACES}, {}, {"bindings": {}},
                    {"refused_ids": {"detail ambiguous layers": [k]}})
                self.assertEqual(options, {k: [(2., 2.)]})

    def test_the_lift_passage_carries_only_the_open_half_of_a_link(self):
        k = l.bank.index((0, 0))
        passage = "concourse-and-lower-passage/Lift | Paving"
        slab = np.array([[[-.1, 0, -.2], [-.1, 0, .2], [1.2, 0, 0]]])
        probes = [((k, 0), (k+1, 0))]
        for covered, carried in (([], True), ([k+1], False), ([k], False)):
            with self.subTest(covered):
                stone = l.s.walking_stone(dict(city=dict(lift_passage_covered=covered)))
                grades = l.profiles([(passage, 0, 0, slab)], probes, np.zeros((1, 2)), stone)
                self.assertEqual(bool(np.isfinite(grades).all()), carried)

    def test_a_binding_that_names_another_face_now_is_refused_by_cell_and_face(self):
        k = l.bank.index((0, 0))

        def source(root, files, tier, floors):
            yield "island/Warm paving", 0, 4, np.array([[[-.2, 0, -.2], [-.2, 0, .2], [.2, 0, 0.]]])

        row = {t: dict(y=0., surface="island/Warm paving", primitive=0, triangle=3)
               for t in l.TIERS}
        with patch.object(l.s, "geometry", source), patch.object(
                l.s, "water_geometry", return_value=[]), self.assertRaisesRegex(
                ValueError, "stale binding at E0 S0: detail island/Warm paving primitive 0 "
                "triangle 3 is not the face there"):
            l.survey(None, {"faces": FACES}, {}, {"bindings": {str(k): row}}, {"refused_ids": {}})

    def test_a_covered_passage_is_no_layer_of_an_ambiguous_cell(self):
        k = l.bank.index((0, 0))
        def slab(y):
            return np.array([[[-.2, y, -.2], [-.2, y, .2], [.2, y, 0.]]])

        def source(root, files, tier, floors):
            yield "concourse-and-lower-passage/Lift | Paving", 0, 0, slab(0.)
            yield "island/Warm paving", 0, 1, slab(9.)

        for covered, layers in (([], [(0., 0.), (9., 9.)]), ([k], [(9., 9.)])):
            files = {"faces": FACES, "city": dict(lift_passage_covered=covered)}
            with self.subTest(covered), patch.object(l.s, "geometry", source), patch.object(
                    l.s, "water_geometry", return_value=[]):
                _, _, options, _ = l.survey(None, files, {}, {"bindings": {}},
                                            {"refused_ids": {"detail ambiguous layers": [k]}})
                self.assertEqual(sorted(options[k]), layers)

    def test_swept_tangencies_allowance_and_stacked_slots(self):
        k = l.bank.index((0, 0))
        probes = [((k, i), (k+1, i)) for i in range(2)]
        grades = np.array([[0.]*17, [4.]*17])
        for y, z, clear in ((.36, 0, True), (np.nextafter(.36, 1), 0, False),
                            (2.2, .35, False), (2.21, 0, True), (1, .351, True)):
            tri = np.array([[[.523, y, z], [.524, y, z], [.523, y, z+.01]]])
            live = l.sweep([("wall", 1, 2, tri)], probes, grades, {}, "detail")
            self.assertEqual(live.tolist(), [clear, True])

    def test_point_exposure_apron_bridge_and_boundaries(self):
        k = l.bank.index((0, 0))
        def cover(y, x=0.):
            return np.array([[[x-.1, y, -.1], [x+.1, y, 0.], [x-.1, y, .1]]])
        for y, x, buried in ((.02, 0, False), (np.nextafter(.02, 1), 0, True),
                             (.36, 0, True), (2.2, 0, True),
                             (np.nextafter(2.2, 3), 0, False), (.25, .2, False)):
            def source(root, files, tier, floors):
                self.assertFalse(floors)
                if tier == "distance":
                    yield "nonfloor", 7, 9, cover(y, x)
            with patch.object(l.s, "geometry", source):
                hits = l.exposure(None, {}, {k: [(0., 0.)]}, [k])
                self.assertEqual(bool(hits), buried)
                if buried:
                    self.assertEqual(hits[k, 0], {"distance": [(y, y, "nonfloor", 7, 9)]})

    def test_apron_and_true_crossing_keep_pinned_links(self):
        k = l.bank.index((0, 0))
        edges = [((k-1, 0), (k, 0)), ((k, 1), (k+1, 0))]
        for height in (.30, 3.):
            tri = np.array([[[-1., height, -1.], [1., height, 0.], [-1., height, 1.]]])
            with patch.object(l.s, "geometry", return_value=[("apron", 0, 0, tri)]):
                buried = l.exposure(None, {}, {k: [(0., 0.), (height, height)]}, [k])
            pairs = [[(y, "stone", 0, i)]*2 for i, y in enumerate((0., height))]
            for order in permutations(edges):
                clear, _ = l.exposed_edges(order, buried, {k: {"pairs": pairs}})
                chosen, conflicts, _, _ = l.resolve({k-1, k+1}, clear)
                self.assertEqual(chosen, {k: 1} if height < 1 else {})
                self.assertEqual(set(conflicts), {k} if height == 3 else set())

    def test_coincident_no_link_transfer(self):
        pairs = [[(y, "stone", 0, i)]*2 for i, y in enumerate((0., .02))]
        edges = [((1, 0), (2, 0)), ((2, 1), (3, 0))]
        for order in permutations(edges):
            clear, aliases = l.exposed_edges(order, {}, {2: {"pairs": pairs}})
            self.assertEqual((clear, aliases), ([edges[0]], {(2, 1): 0}))

    def test_slope_step_and_vertical_tangent(self):
        k = l.bank.index((0, 0))
        tri = np.array([[[-1., 0., -1.], [1., .36, 0.], [-1., 0., 1.]],
                        [[0., 0., -1.], [0., .3, 0.], [0., 0., 1.]]])
        lo, hi = l.vertical_ranges(tri, np.array([k, k]))
        np.testing.assert_allclose(lo, [.18, 0.])
        np.testing.assert_allclose(hi, [.18, .3])
        self.assertIsNotNone(l.support([("stone", 0., 1., 0., .36)], 0., .36))
        self.assertIsNotNone(l.support([("stone", 0., .5, 0., 0.),
                                         ("stone", .5, 1., .36, .36)], 0., .36))

    def test_stale_and_exclusive(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)/"floor.i16le"
            path.write_bytes(b"old")
            with self.assertRaises(ValueError):
                l.checked(path, l.sha(b"new"))
            with l.bank.directory(Path(tmp)) as fd, self.assertRaises(ValueError):
                l.s.publish(fd, {})
            self.assertEqual(path.read_bytes(), b"old")

    def test_moving_grade_catches_chord_clear_head_contact(self):
        k = l.bank.index((0, 0))
        probes = [((k, 0), (k+1, 0))]
        grades = np.zeros((1, 17))
        tri = np.array([[[.5, 2.4, 0.], [.51, 2.4, 0.], [.5, 2.4, .01]]])
        source = [("beam", 0, 0, tri)]
        self.assertTrue(l.sweep(source, probes, grades, {}, "detail")[0])
        grades[0, 8] = .25
        self.assertFalse(l.sweep(source, probes, grades, {}, "detail")[0])

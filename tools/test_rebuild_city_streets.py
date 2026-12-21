"""Synthetic regressions for the private citywide paired survey."""
import os
from pathlib import Path
import tempfile
import unittest

import numpy as np

import rebuild_city_streets as s


class Streets(unittest.TestCase):
    def test_submerged_in_either_tier_on_either_sheet(self):
        from unittest.mock import patch
        slab = np.array([[[-.2, 0, -.2], [-.2, 0, .2], [.2, 0, 0]]])
        k = s.bank.index((0, 0))
        for sheet in ("West", "East"):
            for wet in s.TIERS:
                with self.subTest(sheet=sheet, wet=wet):
                    def faces(root, files, tier, floors):
                        yield "island/Warm paving", 0, 0, slab + [0, -.01 if tier == wet else .01, 0]

                    sheets = [(name, 0, 0, slab[:, ::-1] + [0, 0 if name == sheet else -1, 0])
                              for name in ("West", "East")]
                    files = {"street-tree.json": s.dump(dict(bindings={}, physical=[], retired=[]))}
                    with patch.object(s, "geometry", faces), patch.object(
                            s, "water_geometry", return_value=sheets):
                        binding, refused, edges, *_ = s.survey(None, files, {})
                    self.assertNotIn(str(k), binding)
                    self.assertEqual(refused[k], "submerged paving")
                    self.assertFalse(edges)
                    row, = files["submerged"]
                    self.assertEqual((row["tier"], row["sheet"]), (wet, sheet))
                    self.assertAlmostEqual(row["depth"], .01)

    def test_missing_stale_ambiguous_and_coincident(self):
        hit = (-1., "island/Warm paving", 2, 5)
        other = (-.8, *hit[1:])
        self.assertEqual(s.layer([], None), "missing stone")
        self.assertEqual(s.layer([hit], 1.), "prior layer absent")
        self.assertEqual(s.layer([hit, other], None), "ambiguous layers")
        self.assertEqual(s.layer([hit, hit], None), hit)
        self.assertEqual(s.layer([hit, other], -1.), hit)
        self.assertTrue(s.STONE.isdisjoint({"compass/Cast brass", "south-flights/Houses | Brass",
                                           "island/Garden", "rc-70-quays/Canal | Floor"}))

    def test_both_tiers_required(self):
        hit = (0., "island/Warm paving", 0, 0)
        _, reasons, binding = s.paired([{1: [hit], 2: [hit]}, {2: [(.06, *hit[1:])]}], {}, {1, 2})
        self.assertEqual(reasons, {1: "distance missing stone", 2: "tier mismatch"})
        self.assertFalse(binding)

    def test_clipped_intervals_and_winding(self):
        tri = np.array([[[-1., 0, -1], [-1, 0, 1], [2, 0, 0]]])
        k = s.bank.index((0, 0))
        self.assertFalse(len(s.upward(tri[:, ::-1])))
        self.assertIn(k, s.centres([("island/Warm paving", 0, 0, tri)]))
        ok, lo, hi, _, _ = s.intervals(tri, np.array([k]), 1, 0)
        self.assertTrue(ok[0])
        self.assertEqual((lo[0], hi[0]), (0, 1))

    def test_subprobe_gap_layer_conflict_and_rise(self):
        self.assertIsNone(s.grade([], 0, 0))
        self.assertIsNone(s.grade([(0, .51, 0, 0), (.51001, 1, 0, 0)], 0, 0))
        self.assertIsNone(s.grade([(0, 1, 0, 0), (.101, .102, .361, .361)], 0, 0))
        self.assertEqual(s.grade([(0, .5, 0, 0), (.5, 1, .36, .36)], 0, .36)[8], .36)
        self.assertIsNone(s.grade([(0, 1, 0, np.nextafter(.36, 1))], 0, 0))
        self.assertIsNone(s.grade([(0, 1, .005, .36500000000000005)], .005, .365))

    def test_interior_tangencies_and_support_boundary(self):
        k = s.bank.index((0, 0))
        for y, z, expected in ((.36, 0, False), (np.nextafter(.36, 1), 0, True),
                               (2.2, .35, True), (2.21, 0, False), (1, .351, False)):
            tri = np.array([[[.523, y, z], [.524, y, z], [.523, y, z+.01]]])
            self.assertEqual(s.blocked(tri, np.array([k]), np.array([[0., 0.]]), 1, 0)[0], expected)
        wall = np.array([[[.51, -2, .35], [.51, 4, .35], [.51, -2, .4]]])
        self.assertTrue(s.blocked(wall, np.array([k]), np.array([[0., 0.]]), 1, 0)[0])

    def test_forest_does_not_infer_neighbours(self):
        k = s.ROOT
        p, r = s.components({k-1, k, k+1}, [(k-1, k)])
        self.assertEqual(p, {k: None, k-1: k, k+1: None})
        self.assertEqual(r[k+1], k+1)
        with self.assertRaises(ValueError):
            s.app.forest({"1": [2], "2": [1]}, {1})

    def test_exclusive_publication_and_stale_hash(self):
        with tempfile.TemporaryDirectory() as tmp:
            files = {name: b"content" for name in s.FILES}
            files["SHA256SUMS"] = s.checksums(files)
            with s.bank.directory(Path(tmp)) as fd:
                os.symlink("missing", "coverage.json", dir_fd=fd)
                with self.assertRaises(ValueError):
                    s.publish(fd, files)
                os.unlink("coverage.json", dir_fd=fd)
                self.assertEqual(s.publish(fd, files), files)
                with self.assertRaises(ValueError):
                    s.publish(fd, files)
            with self.assertRaises(ValueError):
                s.checked(Path(tmp)/"coverage.json", "0"*64)

    def test_survey_rejects_a_distance_only_midspan_obstacle(self):
        from unittest.mock import patch
        x, z = s.position(s.ROOT)
        slab = np.array([[[-.1, 0, -.2], [-.1, 0, .2], [1.2, 0, 0]]]) + [x, 0, z]
        trim = np.array([[[.5, 1, 0], [.51, 1, 0], [.5, 1, .1]]]) + [x, 0, z]

        def faces(root, files, tier, floors):
            yield "island/Warm paving", 0, 0, slab
            if tier == "distance" and not floors:
                yield "trim", 1, 0, trim

        old = dict(bindings={}, physical=[], retired=[])
        with patch.object(s, "geometry", faces), patch.object(s, "water_geometry", return_value=[]):
            binding, refused, edges, reasons, gaps = s.survey(
                None, {"street-tree.json": s.dump(old)}, {})
        self.assertEqual(len(binding), 2)
        self.assertFalse(refused or edges)
        self.assertEqual(reasons["distance obstruction"], [[s.ROOT, s.ROOT+1]])
        self.assertFalse(gaps)

    def test_historical_pair_needs_paired_clearance_and_distinct_extrema(self):
        from unittest.mock import patch
        a, b = min(s.GAPS)
        x, z = s.position(a)
        slab = np.array([[[-.2, 0, -.1], [0, 0, 1.2], [.2, 0, -.1]]]) + [x, 0, z]
        walls = np.array([[[r, .4, .5], [r, y, .5], [r, .4, .51]]
                          for r, y in ((.3, .5), (.2, .45), (.32, .7))]) + [x, 0, z]

        def faces(root, files, tier, floors):
            yield "island/Warm paving", 0, 0, slab
            if obstructed and tier == "distance" and not floors:
                for i, wall in enumerate(walls):
                    yield "trim", 1, i, wall[None]

        old = dict(bindings={}, physical=[], retired=[])
        for obstructed in (False, True):
            files = {"street-tree.json": s.dump(old)}
            with patch.object(s, "geometry", faces), patch.object(s, "water_geometry", return_value=[]):
                _, _, edges, reasons, forbidden = s.survey(None, files, {})
            self.assertNotIn((a, b), forbidden)
            self.assertEqual((a, b) in edges, not obstructed)
        self.assertEqual(reasons["distance obstruction"], [[a, b]])
        contact = files["diagnostics"]["distance"][a, b]
        self.assertEqual(contact["triangle"], 0)
        self.assertEqual(contact["nearest"]["triangle"], 1)
        self.assertEqual(contact["highest"]["triangle"], 2)
        lo, hi = contact["highest"]["highest_relative_y_bounds_m"]
        self.assertTrue(lo <= .7 <= hi < .700001)

    def test_obstruction_height_clips_to_radius(self):
        tri = np.array([[.3, .4, 0], [.5, 1.4, 0], [.3, .4, .1]])
        hit = s.obstruction(tri, np.zeros(3), np.zeros(3), "chord", "trim", 0, 0)
        self.assertAlmostEqual(hit["highest_relative_y_bounds_m"][0], .65, places=6)

    def test_exact_prisms_match_scalar_including_degenerate_and_clipped(self):
        rng = np.random.default_rng(77)
        tri = rng.uniform(-3, 3, (2048, 3, 3))
        tri[:100, 1] = tri[:100, 0]
        tri[100:200, :, 1] = .36
        tri[200:300, :, 1] = np.nextafter(.36, 1)
        for chord in ([1., -.35, 1.], [-1., .36, 1.], [0., 0., 0.]):
            prism = np.concatenate((tri, tri-chord), axis=1)
            scalar = [s.audit.distance(p, s.audit.ABOVE_STEP) <= s.R+s.EPS for p in prism]
            np.testing.assert_array_equal(s.cylinder(prism), scalar)

    def test_corner_near_miss_and_diagonal_midpoint(self):
        k = s.bank.index((0, 0))
        tri = np.repeat(np.array([[[-.33, 1., -.33]], [[-.5, 1., .5]]]), 3, axis=1)
        self.assertEqual(s.blocked(tri, np.array([k, k]), np.zeros((2, 2)), -1, 1).tolist(),
                         [False, True])
        h = np.zeros((2, 3*s.W))
        self.assertFalse(s.eligible(h, s.W-1)[s.W])
        self.assertFalse(s.eligible(h, s.W+1)[s.W-1])
        self.assertTrue(s.eligible(h, s.W-1)[s.W+1])

    def test_moving_grade_catches_chord_clear_head_contact(self):
        tri = np.full((1, 3, 3), [s.bank.WEST+.5, 2.4, s.bank.NORTH])
        samples = np.zeros((1, 17))
        samples[0, 8] = .25
        self.assertFalse(s.blocked(tri, np.array([0]), np.zeros((1, 2)), 1, 0)[0])
        self.assertTrue(s.blocked(tri, np.array([0]), np.array([[0, .25]]), 1, 0, samples)[0])

    def test_quay_is_limited_to_six_cells_and_two_faces(self):
        face = (2.2008, s.QUAY, 8, 531)
        hits = {k: [face, (2.2008, s.QUAY, 8, 529)] for k in s.LANDING | {575881}}
        s.supports(hits, "detail", {})
        self.assertEqual(len(hits), 6)
        self.assertEqual(hits, {k: [face] for k in s.LANDING})

    def test_raised_and_unbacked_inlays_do_not_bind(self):
        base = (35.88, s.BACKING, 0, 2)
        metal = (36., "compass/Dark bronze.001", 0, 1)
        hits = {0: [(36., "compass/Teal slate.001", 1, 3)], 1: [base, metal],
                2: [base, (36.021, *metal[1:])], 3: [metal]}
        s.supports(hits, "distance", {})
        self.assertEqual(hits[1], [metal])
        self.assertNotIn(2, hits)
        self.assertNotIn(3, hits)

    def test_apron_supersedes_stale_layer_in_both_tiers(self):
        old = {"1": {t: {"y": 9.95} for t in s.TIERS}}
        hits = [{1: [(9.95, "island/Warm paving", 0, 1), (8.386, "island/Warm paving", 0, f)]}
                for f in (736045, 256887)]
        _, _, rows = s.paired(hits, old, {1})
        self.assertEqual([rows["1"][t]["y"] for t in s.TIERS], [8.386, 8.386])

    def test_regression_counts_mirror_and_policy_conflict_even_when_connected(self):
        a, b = min(s.GAPS)
        prior = dict(bank=[a, b], centres=[a, b], footprint=[a, b], downstream=[b],
                     links=dict(screened=[[a, b]], directed=[[a, b], [b, a]]), chain=[a, b])
        files = dict(prior=prior, observed={}, diagnostics={t: {} for t in s.TIERS})
        result = s.regression(files, dict(bindings={}), {a: s.ROOT, b: s.ROOT}, set(), {}, s.GAPS)
        self.assertFalse(result["passed"])
        self.assertFalse(result["screened_walk_passed"])
        self.assertEqual(result["policy_conflicts"], [[a, b]])
        self.assertEqual(result["links"]["directed"]["failed_ordinal_and_ids"],
                         [[0, a, b], [1, b, a]])

    def test_quay_cannot_fill_the_other_half_of_an_incident_link(self):
        k = s.bank.index((152, 200))
        self.assertIn(k+s.W, s.LANDING)
        x, z = s.position(k)
        tri = np.array([[[-1., 0, -.2], [0, 0, 2], [1, 0, -.2]]]) + [x, 2.2008, z]
        active = np.zeros(s.N, bool)
        active[k] = True
        diagnostic = {}
        bounds, _ = s.profiles([(s.QUAY, 8, 530, tri)], np.full(s.N, 2.2008),
                               active, 0, 1, {k}, diagnostic)
        self.assertTrue(np.isnan(bounds[k]).all())
        self.assertEqual(diagnostic[k, k+s.W]["gaps_fraction"], [[0., .5]])

    def test_turn_contact_at_open_foot_and_closed_head(self):
        k = s.bank.index((0, 0))
        triangles = np.repeat(np.array([[[.35, .36, 0]], [[.35, 2.2, 0]]]), 3, axis=1)
        result = s.blocked(triangles, np.array([k, k]), np.zeros((2, 2)), 0, 0)
        self.assertEqual(result.tolist(), [False, True])

    def test_screened_edge_loss_holds_even_with_all_centres_connected(self):
        a, b, c = s.ROOT, s.ROOT+1, s.ROOT+s.W
        prior = dict(bank=[a, b, c], centres=[a, b], footprint=[a, b, c], downstream=[b],
                     links=dict(screened=[[a, b], [a, c], [b, c]]), chain=[a, b])
        contacts = {"detail": {}, "distance": {(b, c): dict(kind="support gap")}}
        files = dict(prior=prior, observed={}, diagnostics=contacts)
        result = s.regression(files, dict(bindings={}), dict.fromkeys([a, b, c], a),
                              {(a, b), (a, c)}, {}, set())
        self.assertTrue(result["chain_passed"])
        self.assertFalse(result["passed"])
        self.assertFalse(result["screened_walk_passed"])
        failure = result["failures"][f"{b}-{c}"]
        self.assertEqual(failure["tiers"]["distance"]["contacts"], [dict(kind="support gap")])


def verify_private_water_delta(previous, result):
    """Explicit private preflight/readback regression, outside synthetic discovery."""
    pin = "8ae555d93ed042d5c922b6acede6702ba418bef172f545bc858ab4f303112048"
    inventory = s.bank.inventory(previous, pin)

    def prior(name):
        return s.checked(previous/name, inventory[name])

    k = 530622
    tree = s.decode(prior("street-tree.json"))
    s.require(tree["streets"].pop(str(k))[0] is None, "previous singleton")
    old = tree["bindings"].pop(str(k))
    tree["floor"] = s.sha(result["floor.i16le"])
    s.require(tree == s.decode(result["street-tree.json"]), "unexpected forest delta")
    floor = np.frombuffer(prior("floor.i16le"), "<i2").copy()
    floor[k] = s.bank.MISSING
    s.require(floor.tobytes() == result["floor.i16le"], "unexpected floor delta")
    sections = s.decode(prior("sections.json"))
    current = s.decode(result["sections.json"])
    sections["method"] = current["method"]
    s.require(sections == current, "changed geometry evidence")
    report = s.decode(result["coverage.json"])
    before = s.decode(prior("coverage.json"))
    for name in ("regression", "stairs", "sites", "inlays", "prior_links", "rise"):
        s.require(report[name] == before[name], "changed "+name)
    s.require(report["refused_ids"]["submerged paving"] == [k], "water refusals")
    wet = report["water"]["submerged"]
    for tier in s.TIERS:
        s.require({r["id"] for r in wet if r["tier"] == tier} == {529637, k, 530623},
                  "submerged support coverage")
    rows = [r for r in wet if r["id"] == k]
    for tier, face in (("detail", 553903), ("distance", 191438)):
        contacts = [r for r in rows if r["tier"] == tier and r["face"] == face]
        s.require({r["triangle"] for r in contacts} == {19918, 20013}, "East contacts")
        for r in contacts:
            s.require(r["ES"] == [200, 158] and r["sheet"] == "East"
                      and r["paving"] == old[tier]["y"] and round(r["paving"], 6) == -2.110466
                      and round(r["water"], 6) == -1.210364, "submerged paving heights")

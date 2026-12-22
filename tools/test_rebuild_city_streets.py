"""Synthetic regressions for the private citywide paired survey."""
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
from io import StringIO
import json
import os
from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import rebuild_city_streets as s
from test_rebuild_city_bank import release_folder

FACES = s.STUDY_FACES
PASSAGE = "concourse-and-lower-passage/Lift | Paving"
RELEASE_CITY = dict(city=dict(lift_passage_covered=[]))


def glb(doc):
    text = json.dumps(doc).encode()
    text += b" "*(-len(text) % 4)
    return (struct.pack("<4sIII4s", b"glTF", 2, 28+len(text), len(text), b"JSON") + text
            + struct.pack("<I4s", 0, b"BIN\0"))


MODEL = glb(dict(nodes=[dict(mesh=0)], images=[dict(uri="../maps/stone.png")],
                 meshes=[dict(primitives=[dict(attributes=dict(POSITION=0), indices=1)])],
                 accessors=[dict(min=[0, 0, 0], max=[1, 1, 1]), dict(count=3)]))


def part(key="wall", translation=(0, 0, 0), model=MODEL):
    entry = dict(sha256=s.sha(model), bytes=len(model), triangles=1)
    return dict(id=key, translation=list(translation),
                bounds=dict(min=list(translation), max=[v+1 for v in translation]),
                **{t: dict(entry, file=f"../modules/{t}/{key}.glb") for t in s.TIERS})


def marked(ordinals):
    """One flat triangle per ordinal, its east coordinate naming it."""
    return np.array([[[i, 0., 50.], [i, 0., 51.], [i+.5, 0., 50.]] for i in ordinals], float)


class Faces(unittest.TestCase):
    def test_the_block_is_found_where_it_moved(self):
        block = marked(range(100, 104))
        moved = np.concatenate((marked(range(3)), block, marked(range(3, 6))))
        self.assertEqual(s.find_block(moved, block, "paving"), 3)

    def test_an_absent_altered_or_repeated_block_is_refused(self):
        block = marked(range(100, 104))
        altered = block.copy()
        altered[2, 1, 1] = .01
        for faces in (marked(range(9)), altered, block[:3], np.concatenate((block, block))):
            with self.assertRaisesRegex(ValueError, "paving: expected the study's 4 faces once"):
                s.find_block(faces, block, "paving")

    def test_a_block_that_lost_a_face_names_the_first_one_out_of_place(self):
        block = marked(range(100, 104))
        repainted = np.concatenate((marked(range(3)), block[:2], block[3:]))
        with self.assertRaisesRegex(ValueError, r"found 0; the study's face 2 of the block, at "
                                    r"E102.17 S50.33 height 0.00, is not in its place"):
            s.find_block(repainted, block, "paving")

    def test_geometry_reads_the_works_and_landing_where_this_release_has_them(self):
        island = marked(range(500))
        quay = np.full((12, 3, 3), 2.2008)
        files = dict(city_path=Path("/city"), faces={"detail": s.Faces(range(20, 120), 0, 2, 7)})
        files["resolver"] = s.dump(dict(modules={"m.glb": "m.glb"}))
        files["placement.json"] = s.dump(dict(parts=[dict(detail=dict(file="../m.glb",
                                                                      sha256=""))]))
        rows = [("island/Warm paving", island), (s.QUAY, quay+1), (s.QUAY, quay)]
        with patch.object(s, "checked", return_value=b""), patch.object(
                s, "triangles", return_value=rows):
            chunks = list(s.geometry(Path("/crowns"), files, "detail", True))
        read = [(surface, first, len(faces)) for surface, _, first, faces in chunks]
        self.assertEqual(read, [("island/Warm paving", 92, 28), ("island/Warm paving", 0, 20),
                                ("island/Warm paving", 120, 380), (s.QUAY, 7, 2)])
        self.assertEqual(chunks[0][3][0, 0, 0], 92)

    def test_landing_and_apron_follow_the_located_ordinals(self):
        faces = s.Faces(range(1000, 1348), 0, 4, 40)
        k = next(iter(s.LANDING))
        hits = {k: [(2.2008, s.QUAY, 4, f) for f in (39, 40, 41, 42)]+[(2.2008, s.QUAY, 8, 530)]}
        s.supports(hits, "detail", {}, faces, s.walking_stone({}))
        self.assertEqual([h[2:] for h in hits[k]], [(4, 40), (4, 41)])
        bed, apron = (9.95, "island/Warm paving", 0, 1), (8.386, "island/Warm paving", 0, 1072)
        rows = s.paired([{1: [bed, apron]}]*2, {}, {1}, dict.fromkeys(s.TIERS, faces))[2]
        self.assertEqual(rows["1"]["detail"]["triangle"], 1072)


class City(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tmp = Path(temporary.name).resolve()

    def city(self, name="city", **changed):
        files = {f"modules/{t}/wall.glb": MODEL for t in s.TIERS}
        files["modules/maps/stone.png"] = b"png"
        files["water/flow.glb"] = b"flow"
        files.update(changed)
        return s.bank.release_root(release_folder(self.tmp, name, files))

    def test_a_moved_added_or_missing_part_is_refused(self):
        approaches = [part("wall"), part("roof")]
        s.require_unmoved([part("roof"), part("wall")], approaches)
        for rows in ([part("wall", (1, 0, 0)), part("roof")], [part("wall")],
                     approaches+[part("new")], [part("wall"), part("wall")]):
            with self.assertRaisesRegex(ValueError, "part moved, added or removed"):
                s.require_unmoved(rows, approaches)

    def test_models_and_their_maps_are_read_through_the_city_sums(self):
        modules, maps = s.city_models(self.city(), [part()])
        self.assertEqual(modules, {f"modules/{t}/wall.glb": f"modules/{t}/wall.glb"
                                   for t in s.TIERS})
        self.assertEqual(maps, {"modules/maps/stone.png": s.sha(b"png")})

    def test_a_tampered_or_mixed_model_is_refused(self):
        city = self.city()
        (city.path/"modules/maps/stone.png").write_bytes(b"edited")
        with self.assertRaisesRegex(ValueError, "stale hash"):
            s.city_models(city, [part()])
        with self.assertRaisesRegex(ValueError, "placement entry wall"):
            s.city_models(self.city("mixed"), [part(model=MODEL+b"newer")])

    def test_registered_bounds_must_be_the_models_own(self):
        row = dict(part(), bounds=dict(min=[0, 0, 0], max=[1, 2, 1]))
        with self.assertRaisesRegex(ValueError, "max bounds"):
            s.city_models(self.city(), [row])

    def test_the_water_stays_the_pinned_canal_flow(self):
        with patch.dict(s.bank.PINS, {s.bank.FLOW: s.sha(b"flow")}):
            self.assertEqual(s.city_water(self.city()), s.sha(b"flow"))
            with self.assertRaisesRegex(ValueError, "water differs"):
                s.city_water(self.city("wet", **{"water/flow.glb": b"new"}))


PAVED, RIFT, EARTH = "island/Warm paving", "island/Sunwarmed rift", "island/Bank earth"


def slab(east, south, y=0.):
    """A 0.2 m triangle, its plan starting at the given metres from the main stair's cell."""
    x, z = s.position(s.ROOT)
    return np.array([[east, y, south], [east, y, south+.2], [east+.2, y, south]]) + [x, 0, z]


class ProtectedWindows(unittest.TestCase):
    """A release city keeps the study's faces where they are; far from floor it may show rock."""

    def setUp(self):
        x, z = s.position(s.ROOT)
        window = [x-20, x+20, z-20, z+20]
        self.study = [(PAVED, slab(5, 5)), (PAVED, slab(8, 5)), (RIFT, slab(5, 8))]
        self.floored = np.zeros(s.N, bool)
        self.floored[s.ROOT] = True
        self.controls = {f"detail/{w}": dict(window=window, triangles=len(self.study))
                         for w in s.WINDOWS}

    def patched(self, city):
        """Each synthetic island model's path names its faces."""
        models = {"city": city, "study": self.study}

        def triangles(raw, part, tier):
            return [(name, face[None]) for name, face in models[raw]]

        return (patch.object(s.stairs, "checked", lambda path, digest: path.name),
                patch.object(s.stairs.prior, "triangles", triangles))

    def check(self, city, require=None):
        part = dict(detail=dict(sha256=""))
        files, faces = self.patched(city)
        with files, faces:
            arguments = (Path("/r"), self.controls, "detail", part, "city", part, "study")
            if require is None:
                return s.require_city_protected(*arguments, self.floored)
            return require(*arguments)

    def repainted(self, *surfaces):
        return [(surfaces[i] if i < len(surfaces) else name, face)
                for i, (name, face) in enumerate(self.study)]

    def refused(self, city, message):
        with self.assertRaisesRegex(ValueError, message):
            self.check(city)

    def test_no_rock_surface_is_walking_stone(self):
        support = {s.BACKING, s.BRASS, s.QUAY} | s.COMPASS
        for record in ({}, RELEASE_CITY):
            stone = s.walking_stone(record).surfaces | support
            for surface in s.ROCK:
                self.assertNotIn(surface, stone)
        self.assertEqual(s.ROCK, (RIFT, EARTH))

    def test_paving_far_from_floor_may_show_rock_and_is_counted(self):
        self.assertEqual(sum(self.check(self.study).values()), 0)
        self.assertEqual(sum(self.check(self.repainted(RIFT, EARTH)).values()), 2)

    def test_the_study_itself_is_still_held_byte_for_byte(self):
        self.check(self.study, s.require_protected)
        with self.assertRaisesRegex(ValueError, "protected bank"):
            self.check(self.repainted(RIFT), s.require_protected)

    def test_a_moved_added_or_missing_face_is_refused(self):
        moved = [(PAVED, slab(5.01, 5)), *self.study[1:]]
        where = r"protected bank detail: the face positions differ from the study's: face at E"
        self.refused(moved, where + r".* height .*, (no face -> island/Warm paving|island/Warm "
                     r"paving -> no face); 1 more")
        self.refused(self.study[1:], where + ".*island/Warm paving -> no face; 0 more")
        self.refused(self.study + [(PAVED, slab(9, 9))], "no face -> island/Warm paving; 0 more")

    def test_only_paving_may_change_and_only_to_rock(self):
        where = "protected bank detail: only island/Warm paving may change, and only to rock: "
        x, z = s.position(s.ROOT)
        face = rf"face at E{x+5+.2/3:.2f} S{z+5+.2/3:.2f} height 0.00, "
        self.refused(self.repainted("island/Garden", "island/Garden"),
                     where + face + "island/Warm paving -> island/Garden; 1 more")
        self.refused(self.repainted(PAVED, PAVED, EARTH),
                     where + ".*island/Sunwarmed rift -> island/Bank earth; 0 more")
        self.refused(self.repainted(PAVED, PAVED, PAVED),
                     "island/Sunwarmed rift -> island/Warm paving")

    def test_paving_within_reach_of_a_floored_cell_may_not_change(self):
        x, z = s.position(s.ROOT)
        where = (f"protected bank detail: repainted paving lies within 0.85 m of the floored cell "
                 f"E{x} S{z}: face at E.*, island/Warm paving -> island/Sunwarmed rift; 0 more")
        for east, south in ((.85, 0), (0, .85), (-.94, -.94), (.84, .84)):
            self.study = [(PAVED, slab(east, south))]
            self.controls = {key: dict(row, triangles=1) for key, row in self.controls.items()}
            with self.subTest(at=(east, south)):
                self.refused(self.repainted(RIFT), where)
        for east, south in ((.86, 0), (0, .86), (-1.06, 0), (-1.05, -1.05)):
            self.study = [(PAVED, slab(east, south))]
            with self.subTest(clear=(east, south)):
                self.assertEqual(sum(self.check(self.repainted(RIFT)).values()), 1)

    def test_the_plan_of_a_face_not_its_box_must_reach_the_cell(self):
        x, z = s.position(s.ROOT)
        long = np.array([[2., 0, 0], [0, 0, 2.], [2.1, 0, 0]]) + [x, 0, z]
        self.assertFalse(s.near_floor(long[None], self.floored))
        self.assertEqual(s.near_floor((long - [.4, 0, .4])[None], self.floored), {0: s.ROOT})


def synthetic_triangles(rows):
    """Stands in for the model reader: each synthetic model's bytes name its surfaces."""
    return lambda raw, part, tier: rows[raw.decode()]


class Located(unittest.TestCase):
    """The study's faces, found again in a synthetic release."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.works, self.landing = marked(range(100, 104)), marked(range(200, 202))
        models = {f"modules/detail/{key}.glb": key.encode() for key in ("island", "rc-70-quays")}
        self.city = s.bank.release_root(release_folder(temporary.name, "city", models))
        self.rows = [part("island"), part("rc-70-quays")]

    def located(self, quay):
        island = np.concatenate((marked(range(3)), self.works))
        rows = {"island": [("island/Warm paving", island)],
                "rc-70-quays": [(s.QUAY, faces) for faces in quay]}
        with patch.object(s, "triangles", synthetic_triangles(rows)):
            return s.locate_faces(self.city, self.rows, "detail", self.works, self.landing)

    def test_the_landing_is_found_once_in_whichever_primitive_holds_it(self):
        faces = self.located([marked(range(9)), np.concatenate((marked(range(5)), self.landing))])
        self.assertEqual(faces, s.Faces(range(3, 7), 0, 1, 5))

    def test_the_apron_lies_in_the_primitive_the_works_were_found_in(self):
        works = marked(range(100, 180))
        paving = "island/Warm paving"
        island = np.concatenate((marked(range(3)), works))
        rows = {"island": [(paving+" | bank", island), (paving, island)],
                "rc-70-quays": [(s.QUAY, self.landing)]}
        with patch.object(s, "triangles", synthetic_triangles(rows)):
            faces = s.locate_faces(self.city, self.rows, "detail", works, self.landing)
        number = faces.apron.start
        hits = [(9.95, paving, 1, 0), (9., paving, 0, number), (8.386, paving, 1, number)]
        _, refused, bindings = s.paired([{1: hits}]*2, {}, {1}, dict.fromkeys(s.TIERS, faces))
        self.assertEqual(refused, {})
        self.assertEqual(bindings["1"]["detail"]["primitive"], 1)

    def test_an_absent_or_repeated_quay_landing_is_refused(self):
        twice = np.concatenate((self.landing, self.landing))
        for quay in ([marked(range(9))], [twice], [self.landing, self.landing]):
            with self.assertRaisesRegex(ValueError, "detail quay: expected the .* landing once"):
                self.located(quay)

    def test_an_absent_landing_names_the_face_it_looked_for(self):
        with self.assertRaisesRegex(ValueError, r"found \[\]; the landing's first face is at "
                                    r"E200.17 S50.33 height 0.00"):
            self.located([marked(range(9))])


class Adoption(unittest.TestCase):
    """A release city put where the study was: the parts around the mesh reading."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tmp = Path(temporary.name).resolve()

    def test_the_studied_blocks_are_read_at_the_studys_ordinals(self):
        paving, floor = marked(range(9)), marked(range(20, 29))
        rows = {"island.glb": [("island/Warm paving", paving)], "quay.glb": [(s.QUAY, floor)]}
        placement = s.dump(dict(parts=[part("island")]))
        listing = {"modules/detail/island.glb": "digest"}
        modules = {"modules/detail/rc-70-quays.glb": "quay.glb"}
        before = {"rc-70-quays": part("rc-70-quays")}
        pinned = {"detail": s.Faces(range(5, 9), 0, 0, 2)}

        def read(path, digest):
            return placement if path.name == "placement.json" else path.name.encode()

        with patch.object(s, "checked", read), patch.object(
                s, "triangles", synthetic_triangles(rows)), patch.dict(s.STUDY_FACES, pinned):
            works, landing = s.studied_blocks(self.tmp, listing, before, modules, "detail")
            np.testing.assert_array_equal(works, paving[5:])
            np.testing.assert_array_equal(landing, floor[2:4])
            rows["island.glb"] = [("island/Warm paving", paving[:8])]
            with self.assertRaisesRegex(ValueError, "study works"):
                s.studied_blocks(self.tmp, listing, before, modules, "detail")

    def test_each_tiers_windows_are_checked_before_its_faces_are_located(self):
        rows, modules = [part("island")], {f"modules/{t}/island.glb": t+".glb" for t in s.TIERS}
        city, floored = s.bank.Root(Path("/city"), "sums", {}), np.zeros(s.N, bool)
        calls = []

        def windows(root, controls, tier, part, path, before, before_path, floor):
            calls.append((tier, path, before_path, floor is floored))
            return {}

        with patch.object(s.bank, "inventory", return_value={"verification.json": "v"}), \
                patch.object(s, "checked", return_value=s.dump(dict(controls={}))), \
                patch.object(s, "require_city_protected", windows), \
                patch.object(s, "studied_blocks", return_value=("works", "landing")), \
                patch.object(s, "locate_faces", lambda city, rows, tier, *blocks: (tier, blocks)), \
                redirect_stdout(StringIO()):
            faces = s.city_faces(self.tmp, city, rows, {"island": part("island")}, modules, floored)
        self.assertEqual(calls, [(t, Path(f"/city/modules/{t}/island.glb"), t+".glb", True)
                                 for t in s.TIERS])
        self.assertEqual(faces, {t: (t, ("works", "landing")) for t in s.TIERS})

    def adopt(self, translation=(0, 0, 0)):
        """adopt_city on a synthetic one-part city, its mesh reading replaced."""
        heights = np.full(s.N, s.bank.MISSING, "<i2")
        heights[s.ROOT] = 7
        placement = s.dump(dict(parts=[part(translation=translation)]))
        models = {f"modules/{t}/wall.glb": MODEL for t in s.TIERS}
        folder = release_folder(self.tmp, f"city{translation[0]}", dict(models, **{
            "modules/maps/stone.png": b"png", "water/flow.glb": b"flow",
            "heights.bin": heights.tobytes(), s.PLACEMENT_FILE: placement,
            "release-x/parts.json": s.dump(dict(placement_sha256=s.sha(placement)))}))
        files = {"placement.json": s.dump(dict(parts=[part()])),
                 "release.json": s.dump(dict(resolver=dict(modules={}, lists={})))}
        seen = []

        def faces(root, city, rows, before, modules, floored):
            seen.append(np.flatnonzero(floored).tolist())
            return FACES

        with patch.dict(s.bank.PINS, {s.bank.FLOW: s.sha(b"flow")}), \
                patch.object(s, "city_faces", faces), \
                patch.object(s, "covered_passage", return_value=[3]):
            s.adopt_city(self.tmp, files, s.bank.release_root(folder))
        return files, seen, heights

    def test_an_adopted_city_brings_its_floor_models_and_record(self):
        files, seen, heights = self.adopt()
        self.assertEqual(seen, [[s.ROOT]], "the windows are judged on the city's floor")
        self.assertEqual(files["heights"], heights.tobytes())
        self.assertEqual(s.decode(files["resolver"])["modules"]["modules/detail/wall.glb"],
                         "modules/detail/wall.glb")
        self.assertEqual(files["city"]["lift_passage_covered"], [3])
        self.assertEqual(files["city"]["floor"], s.sha(heights.tobytes()))

    def test_a_city_with_a_moved_part_is_not_adopted(self):
        with self.assertRaisesRegex(ValueError, "part moved"):
            self.adopt((1, 0, 0))


class ReleaseRecords(unittest.TestCase):
    """What release.json names beyond the reference study."""

    def test_the_reference_study_records_nothing_more(self):
        self.assertEqual(s.release_records(dict(gardens=s.GardenMask())), {})
        self.assertEqual(s.release_records({}), {})

    def test_the_garden_lists_and_the_city_are_recorded(self):
        files = dict(city=dict(sums="c"), gardens=s.GardenMask(frozenset({1}), ("a", "b")))
        self.assertEqual(s.release_records(files), dict(city=dict(sums="c"), gardens=["a", "b"]))

    def test_the_city_record_names_the_tool_that_surveyed_it(self):
        listing = {"heights.bin": "h", "parts.json": "r"}
        city = s.bank.Root(Path("/city"), "sums", listing)
        record = s.city_record(city, "parts.json", b"placement", {}, [5, 9])
        self.assertEqual(record["tool"], s.tool_digest())
        self.assertEqual(record["lift_passage_covered"], [5, 9])

    def test_the_tool_digest_covers_every_tool_module_it_imports(self):
        names = [path.name for path in s.tool_files()]
        for name in ("rebuild_city_streets.py", "rebuild_city_approaches.py", "city_gardens.py",
                     "rebuild_city_bank.py", "rebuild_city_stairs.py"):
            self.assertIn(name, names)
        self.assertEqual(names, sorted(set(names)))
        self.assertFalse([name for name in names if name.startswith(("test_", "resolve_"))])

    def test_a_change_in_any_covered_file_changes_the_digest(self):
        with tempfile.TemporaryDirectory() as tmp:
            entry, imported, other = (Path(tmp)/name for name in ("entry.py", "near.py", "far.py"))
            entry.write_text("import os\nimport near\n")
            imported.write_text("from far import STONE\n")
            other.write_text("STONE = 1\n")
            self.assertEqual(s.tool_files(entry), [entry, other, imported])
            digests = {s.tool_digest(entry)}
            for path in (entry, imported, other):
                path.write_text(path.read_text()+"#\n")
                digests.add(s.tool_digest(entry))
            self.assertEqual(len(digests), 4)


class LiftPaving(unittest.TestCase):
    """The release city's lift deck is walking stone; the study's is not."""

    LIFT = "portico-and-approach/Lift | Paving"

    def test_geometry_keeps_the_lift_paving_for_a_release_city_only(self):
        files = {"faces": FACES, "resolver": s.dump(dict(modules={"m.glb": "m.glb"}))}
        files["placement.json"] = s.dump(dict(parts=[dict(detail=dict(file="../m.glb",
                                                                      sha256=""))]))
        rows = [(self.LIFT, marked(range(2))), (self.LIFT+".001", marked(range(2)))]
        for city, read in ((RELEASE_CITY, [self.LIFT, self.LIFT+".001"]), ({}, [])):
            with patch.object(s, "checked", return_value=b""), patch.object(
                    s, "triangles", return_value=rows):
                chunks = s.geometry(Path("/crowns"), dict(files, **city), "detail", True)
                self.assertEqual([surface for surface, *_ in chunks], read)

    def test_a_release_city_survey_floors_the_lift_paving(self):
        x, z = s.position(s.ROOT)
        slab = np.array([[[-.1, 0, -.2], [-.1, 0, .2], [1.2, 0, 0]]]) + [x, 0, z]

        def faces(root, files, tier, floors):
            yield self.LIFT, 0, 0, slab

        for city, floored in ((RELEASE_CITY, 2), ({}, 0)):
            old = s.dump(dict(bindings={}, physical=[], retired=[]))
            files = dict(city, faces=FACES, **{"street-tree.json": old})
            with patch.object(s, "geometry", faces), patch.object(
                    s, "water_geometry", return_value=[]):
                binding, *_ = s.survey(None, files, {})
            self.assertEqual(len(binding), floored)


class BankMark(unittest.TestCase):
    """A release's "X | bank" marks faces of X for a shader: they are the same stone."""

    PAVED_MARKED = "island/Warm paving | bank"
    ROCK_MARKED = "island/Sunwarmed rift | bank"

    def files(self, faces=FACES):
        entry = dict(file="../m.glb", sha256="")
        placement = s.dump(dict(parts=[dict(detail=entry, distance=entry)]))
        return {"city_path": Path("/city"), "faces": faces, "placement.json": placement,
                "resolver": s.dump(dict(modules={"m.glb": "m.glb"}))}

    def model(self, rows):
        """Every model read holds the named faces of rows."""
        return patch.multiple(s, checked=lambda *read: b"", triangles=lambda *model: rows)

    def read(self, rows, floors, faces=FACES):
        with self.model(rows):
            chunks = s.geometry(Path("/crowns"), self.files(faces), "detail", floors)
            return [(surface, primitive, first, len(part))
                    for surface, primitive, first, part in chunks]

    def test_only_the_exact_ending_is_a_mark(self):
        ordinary = ["side-stairs/Houses | Paving", "rc-70-quays/Canal | Floor",
                    "wall/Stone | banked", "island/Bank earth"]
        names = [self.PAVED_MARKED, self.ROCK_MARKED, *ordinary]
        read = self.read([(name, marked(range(2))) for name in names], False)
        self.assertEqual([surface for surface, *_ in read],
                         ["island/Warm paving", "island/Sunwarmed rift", *ordinary])

    def test_marked_paving_is_floor_and_marked_rock_is_not(self):
        x, z = s.position(s.ROOT)
        slab = np.array([[[-.1, 0, -.2], [-.1, 0, .2], [1.2, 0, 0]]]) + [x, 0, z]
        old = s.dump(dict(bindings={}, physical=[], retired=[]))
        for name, floored in ((self.PAVED_MARKED, ["island/Warm paving"]*2),
                              (self.ROCK_MARKED, [])):
            files = dict(self.files(), **{"street-tree.json": old})
            with self.subTest(name), self.model([(name, slab)]), patch.object(
                    s, "water_geometry", return_value=[]), redirect_stdout(StringIO()):
                binding, *_ = s.survey(None, files, {})
                self.assertEqual([row["detail"]["surface"] for row in binding.values()], floored)

    def test_the_works_are_cut_from_the_unmarked_paving_only(self):
        rows = [(self.PAVED_MARKED, marked(range(500))), ("island/Warm paving", marked(range(500)))]
        faces = {"detail": replace(FACES["detail"], works=range(20, 120))}
        paving = "island/Warm paving"
        self.assertEqual(self.read(rows, True, faces), [
            (paving, 0, 0, 500),
            (paving, 1, 92, 28), (paving, 1, 0, 20), (paving, 1, 120, 380)])

    def test_a_marked_face_with_an_apron_number_is_not_the_apron(self):
        paving = "island/Warm paving"
        bed = (8.386, paving, 0, 1)
        for number in (736045, 256887):
            marked_face = (9.95, paving, 11, number)
            faces = FACES["detail" if number > 700000 else "distance"]
            with self.subTest(number):
                _, refused, _ = s.paired([{1: [bed, marked_face]}]*2, {}, {1},
                                         dict.fromkeys(s.TIERS, faces))
                self.assertEqual(refused, {1: "detail ambiguous layers"})


def over_cell(k, y):
    """A small upward face over one cell centre."""
    x, z = s.position(k)
    return np.array([[[-.1, y, -.1], [-.1, y, .1], [.1, y, 0]]]) + [x, 0, z]


def along_row(k, west, east, y=0.):
    """One upward triangle along the row of cell k, from west to east metres of its centre."""
    x, z = s.position(k)
    return np.array([[[west, y, -.2], [west, y, .2], [east, y, 0]]]) + [x, 0, z]


class LiftPassage(unittest.TestCase):
    """The lift passage floor runs into the hill and under upper streets. It is walking stone
    only where no island face lies above it, in either tier."""

    A, B = s.ROOT, s.ROOT+1

    def survey_named(self, name, *extra):
        with patch(f"{__name__}.PASSAGE", name):
            return self.survey(*extra)

    def survey(self, *extra, passage=None, city=True):
        """The covered cells and the floor heights of a passage along A and B, with extra faces
        given as (tiers, surface, faces)."""
        passage = along_row(self.A, -.1, 1.2) if passage is None else passage

        def faces(root, files, tier, floors):
            rows = [(PASSAGE, passage)] + [(name, tri) for tiers, name, tri in extra
                                          if tier in tiers]
            for i, (name, tri) in enumerate(rows):
                if not floors or name.removesuffix(".001") in s.walking_stone(files).surfaces:
                    yield name, 0, i, tri

        files = {"faces": FACES,
                 "street-tree.json": s.dump(dict(bindings={}, physical=[], retired=[]))}
        with patch.object(s, "geometry", faces), patch.object(s, "water_geometry", return_value=[]):
            if city:
                files["city"] = dict(lift_passage_covered=s.covered_passage(None, files))
            binding, *_ = s.survey(None, files, {})
        covered = files.get("city", {}).get("lift_passage_covered", [])
        return covered, {int(k): row["detail"]["y"] for k, row in binding.items()}

    def test_the_open_passage_mouth_is_floor(self):
        below = (s.TIERS, "island/Rock", over_cell(self.B, -120))
        self.assertEqual(self.survey(below), ([], {self.A: 0, self.B: 0}))
        self.assertEqual(self.survey(below, city=False), ([], {}))

    def test_an_island_face_above_the_cell_takes_it_away_even_in_one_tier(self):
        for tiers in (s.TIERS, ("detail",), ("distance",)):
            with self.subTest(tiers):
                hill = (tiers, "island/Rock.001", over_cell(self.B, 9))
                self.assertEqual(self.survey(hill), ([self.B], {self.A: 0}))

    def test_a_face_of_another_part_above_does_not_matter(self):
        roof = (s.TIERS, "concourse-and-lower-passage/Lift | Travertine", over_cell(self.B, 9))
        self.assertEqual(self.survey(roof), ([], {self.A: 0, self.B: 0}))

    def test_a_cell_under_an_upper_street_keeps_the_upper_height(self):
        street = (s.TIERS, "island/Warm paving", over_cell(self.B, 9))
        self.assertEqual(self.survey(street), ([self.B], {self.A: 0, self.B: 9}))

    def test_a_cell_the_passage_reaches_between_centres_is_judged_at_the_passage_height(self):
        short = along_row(self.A, -.1, .7)  # No passage paving at B's centre.
        for height, covered in ((9, [self.B]), (-120, [])):
            with self.subTest(height):
                rock = (s.TIERS, "island/Rock", over_cell(self.B, height))
                self.assertEqual(self.survey(rock, passage=short)[0], covered)

    def test_a_downward_island_face_covers_too(self):
        underside = (s.TIERS, "island/Rock", over_cell(self.B, 9)[:, ::-1])
        self.assertEqual(self.survey(underside), ([self.B], {self.A: 0}))

    def test_a_numbered_passage_surface_is_the_passage(self):
        hill = (s.TIERS, "island/Rock", over_cell(self.B, 9))
        self.assertEqual(self.survey_named(PASSAGE+".001", hill), ([self.B], {self.A: 0}))

    def test_each_level_of_the_passage_is_judged_at_its_own_height(self):
        deep = (s.TIERS, PASSAGE, along_row(self.B, -.1, .2, y=-50))
        rock = (s.TIERS, "island/Rock", over_cell(self.B, -20))
        short = along_row(self.A, -.1, .2)
        self.assertEqual(self.survey(deep, rock, passage=short)[0], [self.B])

    def test_a_cell_reached_between_centres_is_judged_by_the_paving_that_reaches_it(self):
        deep = along_row(self.A, -.1, .7, y=-50)  # Short of B's centre, far under the other level.
        high = (s.TIERS, PASSAGE, along_row(self.A+20*s.W, -.1, .2))
        rock = (s.TIERS, "island/Rock", over_cell(self.B, -20))
        self.assertEqual(self.survey(high, rock, passage=deep)[0], [self.B])

    def test_the_passage_carries_only_the_open_half_of_a_link(self):
        active = np.zeros(s.N, bool)
        active[self.A] = True
        source = [(PASSAGE, 0, 0, along_row(self.A, -.1, 1.2))]
        for covered, gaps in (([], None), ([self.B], [[.5, 1.]]), ([self.A], [[0., .5]])):
            with self.subTest(covered):
                diagnostics = {}
                stone = s.walking_stone(dict(city=dict(lift_passage_covered=covered)))
                s.profiles(source, np.zeros(s.N), active, 1, 0, {self.A}, diagnostics, stone)
                row = diagnostics.get((self.A, self.B))
                self.assertEqual(row and row["gaps_fraction"], gaps)

    def test_the_rule_is_read_from_a_release_record(self):
        stone = s.walking_stone(dict(city=dict(lift_passage_covered=[self.B])))
        self.assertTrue(stone.at(PASSAGE+".001", self.A))
        self.assertFalse(stone.at(PASSAGE, self.B))
        self.assertTrue(stone.at("island/Warm paving", self.B))
        study = s.walking_stone({})
        self.assertFalse(study.at(PASSAGE, self.A))
        self.assertFalse(study.refuses(PASSAGE, self.B), "the rule is a release city's")


class Gardens(unittest.TestCase):
    """A garden cell is soil and planting: never floor."""

    def test_a_garden_cell_is_refused_even_where_its_layers_are_ambiguous(self):
        x, z = s.position(s.ROOT)
        slab = np.array([[[-.1, 0, -.2], [-.1, 0, .2], [2.2, 0, 0]]]) + [x, 0, z]
        over = np.array([[[-.1, 9, -.1], [-.1, 9, .1], [.1, 9, 0]]]) + [x, 0, z]

        def faces(root, files, tier, floors):
            yield "island/Warm paving", 0, 0, slab
            if floors:
                yield "island/Warm paving", 0, 1, over

        old = s.dump(dict(bindings={}, physical=[], retired=[]))
        files = {"street-tree.json": old, "faces": FACES,
                 "gardens": s.GardenMask(frozenset({s.ROOT, s.ROOT+2*s.W}), ("a",))}
        with patch.object(s, "geometry", faces), patch.object(s, "water_geometry", return_value=[]):
            binding, refused, edges, *_ = s.survey(None, files, {})
        self.assertEqual(sorted(binding), [str(s.ROOT+1), str(s.ROOT+2)])
        self.assertEqual(refused, {s.ROOT: "garden"}, "and only candidates are refused")
        self.assertEqual(edges, [(s.ROOT+1, s.ROOT+2)])


class ApproachesPairing(unittest.TestCase):
    def test_approaches_made_from_other_stairs_are_refused(self):
        with tempfile.TemporaryDirectory() as name:
            tmp = Path(name).resolve()

            def root(folder, files):
                return s.bank.release_root(release_folder(tmp, folder, files))

            stairs = root("stairs", {"release.json": b"{}"})
            files = {k: b"{}" for k in s.stairs.FILES[:-1]}
            files.update({"placement.json": b"p", "floor.i16le": b"f"})
            record = dict(placement=s.sha(b"p"), floor=s.sha(b"f"), stairs_inventory=stairs.sums,
                          stairs_release=stairs.listing["release.json"])
            files["release.json"] = s.dump(record)
            stages = s.Stages(None, stairs, root("approaches", files))
            self.assertEqual(sorted(s.approaches_files(stages)), sorted(s.stairs.FILES))
            files["release.json"] = s.dump(dict(record, stairs_inventory="other stairs"))
            with self.assertRaisesRegex(ValueError, "stairs_inventory does not match"):
                s.approaches_files(s.Stages(None, stairs, root("other", files)))


class CommandLine(unittest.TestCase):
    def refused(self, *argv):
        errors = StringIO()
        with redirect_stderr(errors), self.assertRaises(SystemExit):
            s.main(list(argv))
        return errors.getvalue()

    def test_earlier_stages_are_arguments(self):
        self.assertIn("--approaches", self.refused("/crowns", "--bank", "/b", "--stairs", "/s"))

    def test_relative_paths_are_refused(self):
        stages = ["/crowns", "--bank", "/b", "--stairs", "/s", "--approaches", "/a"]
        self.assertIn("absolute path required", self.refused(*stages, "--city", "city"))
        self.assertIn("absolute path required", self.refused(*stages, "--garden-cells", "g.json"))

    def test_every_garden_list_reaches_the_survey(self):
        with tempfile.TemporaryDirectory() as tmp:
            argv = ["/crowns", "--bank", "/b", "--stairs", "/s", "--approaches", "/a"]
            paths = []
            for n, cell in enumerate(([0, 0], [1, 0])):
                paths.append(Path(tmp)/f"{n}.json")
                paths[-1].write_text(json.dumps(dict(beds=dict(z=[cell]),
                                                     exclude_keys=[s.bank.index(tuple(cell))])))
                argv += ["--garden-cells", str(paths[-1])]
            argv += ["--write", str(Path(tmp)/"output")]  # Beside a list is no input folder.
            with patch.object(s.bank, "release_root"), patch.object(
                    s, "inputs", side_effect=KeyboardInterrupt) as inputs:
                with self.assertRaises(KeyboardInterrupt):
                    s.main(argv)
        self.assertEqual(inputs.call_args.args[3].keys,
                         {s.bank.index((0, 0)), s.bank.index((1, 0))})

    def test_a_bad_output_is_refused_before_any_input_is_read(self):
        with tempfile.TemporaryDirectory() as tmp:
            argv = ["/crowns", "--bank", tmp, "--stairs", "/s", "--approaches", "/a", "--write"]
            (Path(tmp)/"used").write_bytes(b"")
            for output, message in ((tmp+"/inside", "lies in an input folder"),
                                    ("/nowhere/deep/out", "missing parent folder")):
                with patch.object(s.bank, "release_root") as read:
                    with self.assertRaisesRegex(ValueError, message):
                        s.main([*argv, output])
                read.assert_not_called()


class Streets(unittest.TestCase):
    def test_submerged_in_either_tier_on_either_sheet(self):
        slab = np.array([[[-.2, 0, -.2], [-.2, 0, .2], [.2, 0, 0]]])
        k = s.bank.index((0, 0))
        for sheet in ("West", "East"):
            for wet in s.TIERS:
                with self.subTest(sheet=sheet, wet=wet):
                    def faces(root, files, tier, floors):
                        yield "island/Warm paving", 0, 0, slab + [0, -.01 if tier == wet else .01, 0]

                    sheets = [(name, 0, 0, slab[:, ::-1] + [0, 0 if name == sheet else -1, 0])
                              for name in ("West", "East")]
                    files = dict(faces=FACES)
                    files["street-tree.json"] = s.dump(dict(bindings={}, physical=[], retired=[]))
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
        _, reasons, binding = s.paired([{1: [hit], 2: [hit]}, {2: [(.06, *hit[1:])]}], {}, {1, 2},
                                       FACES)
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
                None, {"street-tree.json": s.dump(old), "faces": FACES}, {})
        self.assertEqual(len(binding), 2)
        self.assertFalse(refused or edges)
        self.assertEqual(reasons["distance obstruction"], [[s.ROOT, s.ROOT+1]])
        self.assertFalse(gaps)

    def test_historical_pair_needs_paired_clearance_and_distinct_extrema(self):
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
            files = {"street-tree.json": s.dump(old), "faces": FACES}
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
        s.supports(hits, "detail", {}, FACES["detail"], s.walking_stone({}))
        self.assertEqual(len(hits), 6)
        self.assertEqual(hits, {k: [face] for k in s.LANDING})

    def test_raised_and_unbacked_inlays_do_not_bind(self):
        base = (35.88, s.BACKING, 0, 2)
        metal = (36., "compass/Dark bronze.001", 0, 1)
        hits = {0: [(36., "compass/Teal slate.001", 1, 3)], 1: [base, metal],
                2: [base, (36.021, *metal[1:])], 3: [metal]}
        s.supports(hits, "distance", {}, FACES["distance"], s.walking_stone({}))
        self.assertEqual(hits[1], [metal])
        self.assertNotIn(2, hits)
        self.assertNotIn(3, hits)

    def test_apron_supersedes_stale_layer_in_both_tiers(self):
        old = {"1": {t: {"y": 9.95} for t in s.TIERS}}
        hits = [{1: [(9.95, "island/Warm paving", 0, 1), (8.386, "island/Warm paving", 0, f)]}
                for f in (736045, 256887)]
        _, _, rows = s.paired(hits, old, {1}, FACES)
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
                               active, 0, 1, {k}, diagnostic, s.walking_stone({}))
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

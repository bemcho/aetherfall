"""Tests for tools/check_garden_layout.py. Run: python3 -B tools/test_check_garden_layout.py"""

from pathlib import Path
import hashlib
import json
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_garden_layout  # noqa: E402
from check_garden_layout import GardenReleaseInvalid, check, gardens_digest, read_sums  # noqa: E402

TOOL = Path(__file__).resolve().parent / "check_garden_layout.py"
CITY = "a" * 64
SPECIES = ("cypress", "dandelion")


def pack(document) -> bytes:
    """A GLB with only a JSON chunk."""
    body = json.dumps(document).encode()
    body += b" " * (-len(body) % 4)
    return struct.pack("<4sII", b"glTF", 2, 20 + len(body)) + struct.pack("<I4s", len(body), b"JSON") + body


def glb(attributes=("POSITION", "NORMAL", "TEXCOORD_0", "TEXCOORD_1"), meshes=1):
    """A species' GLB."""
    return pack({
        "asset": {"version": "2.0"},
        "meshes": [{"primitives": [{"attributes": {key: 0 for key in attributes}}]}] * meshes,
        "materials": [{}],
    })


def scene_document(nodes=(), used=(), unused=()):
    """The glTF of a module or a replacement with the names a cover may be kept by: scene 0 shows
    the named nodes and one more node, whose mesh draws the `used` materials."""
    return {
        "asset": {"version": "2.0"},
        "scenes": [{"nodes": list(range(len(nodes) + 1))}],
        "nodes": [{"name": name} for name in nodes] + [{"mesh": 0}],
        "materials": [{"name": name} for name in (*used, *unused)],
        "meshes": [{"primitives": [{"material": index} for index in range(len(used))]}],
    }


def scene_glb(nodes=(), used=(), unused=()):
    return pack(scene_document(nodes, used, unused))


def wrong_shapes():
    """Scene documents broken one way each, with what the checker says of them."""

    def broken(change):
        document = scene_document(used=["Wisteria"])
        change(document)
        return document

    return (
        ([], "GLB JSON: not an object"),
        (broken(lambda value: value.update(nodes=None)), "nodes is not a list of objects"),
        (broken(lambda value: value.update(meshes=["mesh"])), "meshes is not a list of objects"),
        (broken(lambda value: value.update(materials={})), "materials is not a list of objects"),
        (broken(lambda value: value.pop("scenes")), "scene 0 names nothing"),
        (broken(lambda value: value["scenes"][0].update(nodes=0)), "nodes is not a list"),
        (broken(lambda value: value["scenes"][0].update(nodes=[7])), "node 7 names nothing"),
        (broken(lambda value: value["scenes"][0].update(nodes=[[0]])), "node [0] names nothing"),
        (broken(lambda value: value["nodes"][0].update(children=[0])), "node 0 is reached twice"),
        (broken(lambda value: value["nodes"][0].update(mesh=-1)), "mesh -1 names nothing"),
        (broken(lambda value: value["meshes"][0].update(primitives=None)),
         "primitives is not a list of objects"),
        (broken(lambda value: value["meshes"][0]["primitives"][0].update(material=[0])),
         "material [0] names nothing"),
    )


def plant(ident, species, east=1.0):
    return {
        "id": ident,
        "species": species,
        "east": east,
        "south": -2.0,
        "yaw": 0.5,
        "height": 3.0,
        "radius": 1.0,
        "elevation": {"detail": 0.1, "distance": 0.12},
        "scale": {"detail": [1.5, 3.0], "distance": [1.5, 3.0]},
    }


def layout(plants):
    counts = {}
    for record in plants:
        counts[record["species"]] = counts.get(record["species"], 0) + 1
    bounds = {"radius": 0.5, "base": 0.0, "height": 1.0}
    return {
        "format": 1,
        "city": CITY,
        "tiers": ["detail", "distance"],
        "species": {name: {"detail": bounds, "distance": bounds} for name in SPECIES},
        "counts": {"detail": counts, "distance": dict(counts)},
        "plants": plants,
    }


class Release:
    """A synthetic, valid gardens folder in a scratch directory; tests break one thing each."""

    def __init__(self, root: Path):
        self.folder = root / "gardens"
        self.folder.mkdir()
        self.write_json("garden-layout.json", layout([plant("a", "cypress"), plant("b", "dandelion", 5.0)]))
        for tier in ("detail", "distance"):
            for name in SPECIES:
                self.write(f"species/{tier}/{name}.glb", glb())
        self.write("replacements/detail/grove.glb", scene_glb(used=["Wisteria"]))
        self.write("replacements/distance/grove.glb", b"grove distance")
        self.write_json("subtractions.json", {
            tier: [
                {"module": "garden-1", "action": "omit", "original_sha256": "b" * 64},
                {"module": "grove", "action": "replace", "original_sha256": "c" * 64,
                 "replacement": f"replacements/{tier}/grove.glb",
                 "replacement_sha256": self.sha(f"replacements/{tier}/grove.glb")},
            ]
            for tier in ("detail", "distance")
        })
        self.write_json("flowering.json", {"keep": [{"module": "grove", "cover": "Wisteria"}]})
        self.seal()

    def write(self, name, data: bytes):
        path = self.folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)

    def write_json(self, name, value):
        self.write(name, json.dumps(value).encode())

    def sha(self, name):
        return hashlib.sha256((self.folder / name).read_bytes()).hexdigest()

    def seal(self):
        names = sorted(
            path.relative_to(self.folder).as_posix()
            for path in self.folder.rglob("*")
            if path.is_file() and path.name != "SHA256SUMS"
        )
        lines = "".join(f"{self.sha(name)}  ./{name}\n" for name in names)
        (self.folder / "SHA256SUMS").write_text(lines)

    def edit_json(self, name, change):
        value = json.loads((self.folder / name).read_text())
        change(value)
        self.write_json(name, value)
        self.seal()

    def replace_grove_with(self, data: bytes):
        """Gives the grove's detail replacement these bytes, sealed and named by their digest."""
        name = "replacements/detail/grove.glb"
        self.write(name, data)
        self.seal()
        self.edit_json("subtractions.json",
                       lambda value: value["detail"][1].update(replacement_sha256=self.sha(name)))


class CheckGardenLayoutTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.release = Release(Path(self.scratch.name))

    def tearDown(self):
        self.scratch.cleanup()

    def problems(self):
        with self.assertRaises(GardenReleaseInvalid) as raised:
            check(self.release.folder)
        return "\n".join(raised.exception.problems)

    def test_a_valid_release_passes_with_its_summary(self):
        summary = check(self.release.folder)
        self.assertIn("2 plants, 2 species", summary)
        self.assertIn("detail 1 omit 1 replace", summary)
        self.assertIn("1 flowering covers kept", summary)

    def test_a_missing_folder_fails(self):
        with self.assertRaisesRegex(GardenReleaseInvalid, "no gardens folder"):
            check(self.release.folder / "absent")

    def test_a_file_changed_after_sealing_fails_its_checksum(self):
        self.release.write("species/detail/cypress.glb", glb(meshes=1) + b"    ")
        self.assertIn("species/detail/cypress.glb: SHA-256 differs from SHA256SUMS", self.problems())

    def test_a_species_mesh_may_reach_up_to_its_origin_and_not_end_below_it(self):
        def hang(tier, base):
            self.release.edit_json("garden-layout.json", lambda value: value["species"]["cypress"].update(
                {tier: {"radius": 0.5, "base": base, "height": 1.0}}))

        for tier in ("detail", "distance"):
            with self.subTest(tier=tier):
                hang(tier, -1.0)
                check(self.release.folder)

                hang(tier, -1.001)
                self.assertIn(f"species: cypress.{tier} lies wholly below its origin", self.problems())
                hang(tier, -1.0)

    def test_an_unlisted_file_fails(self):
        self.release.write("notes.txt", b"draft")
        self.assertIn("notes.txt: not listed in SHA256SUMS", self.problems())

    def test_a_listed_file_that_is_gone_fails(self):
        (self.release.folder / "replacements/detail/grove.glb").unlink()
        self.assertIn("replacements/detail/grove.glb: listed in SHA256SUMS but missing", self.problems())

    def test_a_sums_path_that_leaves_the_folder_fails(self):
        with (self.release.folder / "SHA256SUMS").open("a") as sums:
            sums.write(f"{'d' * 64}  ../city/parts.json\n")
        self.assertIn("not '<sha256>  <path inside the folder>'", self.problems())

    def test_a_sums_path_the_game_refuses_fails(self):
        sums = self.release.folder / "SHA256SUMS"
        for listed, spelling in (
            ("species/detail/cypress.glb", "species//detail/cypress.glb"),
            ("species/detail/cypress.glb", "species/./detail/cypress.glb"),
            ("flowering.json", "././flowering.json"),
        ):
            with self.subTest(spelling=spelling):
                self.release.seal()
                sums.write_text(sums.read_text().replace(f"./{listed}\n", f"{spelling}\n"))
                self.assertIn("not '<sha256>  <path inside the folder>'", self.problems())

    def test_a_format_that_is_not_the_integer_1_fails(self):
        for value in (1.0, True):
            with self.subTest(value=value):
                self.release.edit_json("garden-layout.json", lambda layout: layout.update(format=value))
                self.assertIn("format is", self.problems())

    def test_a_count_that_is_not_an_integer_fails(self):
        for value in (1.0, True):
            with self.subTest(value=value):
                self.release.edit_json("garden-layout.json",
                                       lambda layout: layout["counts"]["detail"].update(cypress=value))
                self.assertIn("counts.detail is", self.problems())

    def test_a_number_a_32_bit_float_cannot_hold_fails(self):
        for key, value, problem in (
            ("east", 1e39, "east, south and yaw must be numbers"),
            ("yaw", 10**400, "east, south and yaw must be numbers"),
            ("height", 1e-46, "height and radius must be positive"),
            ("scale", {"detail": [1e-46, 1.0], "distance": [1.0, 1.0]}, "detail needs an elevation"),
        ):
            with self.subTest(key=key, value=value):
                record = plant("a", "cypress") | {key: value}
                self.release.write_json("garden-layout.json", layout([record, plant("b", "dandelion")]))
                self.release.seal()
                self.assertIn(problem, self.problems())

    def test_a_json_constant_or_a_repeated_key_fails(self):
        for text in (b'{"keep": [], "note": NaN}', b'{"keep": [], "keep": []}'):
            with self.subTest(text=text):
                self.release.write("flowering.json", text)
                self.release.seal()
                self.assertIn("flowering.json: not JSON", self.problems())

    def test_a_species_that_is_not_a_name_is_reported(self):
        self.release.edit_json("garden-layout.json",
                               lambda value: value["plants"][0].update(species=["cypress"]))
        self.assertIn("species ['cypress'] is not in the species list", self.problems())

    def test_a_plant_naming_a_missing_species_fails(self):
        self.release.edit_json("garden-layout.json", lambda value: value["plants"].append(plant("c", "pine")))
        self.assertIn("species 'pine' is not in the species list", self.problems())

    def test_a_species_without_its_glb_fails(self):
        (self.release.folder / "species/distance/dandelion.glb").unlink()
        self.release.seal()
        self.assertIn("species/distance/dandelion.glb: missing", self.problems())

    def test_a_glb_of_no_species_fails(self):
        self.release.write("species/detail/pine.glb", glb())
        self.release.seal()
        self.assertIn("species/detail/pine.glb: no species of the layout", self.problems())

    def test_a_species_glb_without_the_wind_weights_fails(self):
        self.release.write("species/detail/cypress.glb", glb(("POSITION", "NORMAL", "TEXCOORD_0")))
        self.release.seal()
        self.assertIn("species/detail/cypress.glb: lacks TEXCOORD_1", self.problems())

    def test_counts_that_disagree_with_the_plants_fail(self):
        self.release.edit_json("garden-layout.json", lambda value: value["counts"]["distance"].update(cypress=2))
        self.assertIn("counts.distance is", self.problems())

    def test_a_plant_without_a_tier_fails(self):
        self.release.edit_json("garden-layout.json", lambda value: value["plants"][0]["scale"].pop("distance"))
        self.assertIn("distance needs an elevation and a positive [horizontal, vertical] scale", self.problems())

    def test_a_repeated_plant_id_fails(self):
        self.release.edit_json("garden-layout.json", lambda value: value["plants"][1].update(id="a"))
        self.assertIn("id a repeats", self.problems())

    def test_a_subtraction_without_its_original_hash_fails(self):
        self.release.edit_json("subtractions.json", lambda value: value["detail"][0].pop("original_sha256"))
        self.assertIn("detail[0]: original_sha256 is not set", self.problems())

    def test_a_replacement_hash_that_differs_from_the_sums_fails(self):
        self.release.edit_json("subtractions.json", lambda value: value["distance"][1].update(replacement_sha256="e" * 64))
        self.assertIn("distance[1]: replacement_sha256 differs from SHA256SUMS", self.problems())

    def test_an_unknown_action_fails(self):
        self.release.edit_json("subtractions.json", lambda value: value["detail"][0].update(action="hide"))
        self.assertIn("action 'hide' is not omit or replace", self.problems())

    def test_a_flowering_cover_without_a_module_fails(self):
        self.release.edit_json("flowering.json", lambda value: value["keep"].append({"cover": "Citron"}))
        self.assertIn("keep[1] needs a module and a cover", self.problems())

    def test_a_misspelt_flowering_module_fails(self):
        self.release.edit_json("flowering.json", lambda value: value["keep"][0].update(module="grvoe"))
        self.assertIn("keep[0]: module 'grvoe' is named by no subtraction", self.problems())

    def test_a_detail_replacement_that_is_no_glb_fails(self):
        self.release.replace_grove_with(b"grove detail")
        self.assertIn("replacements/detail/grove.glb: not a GLB", self.problems())

    def test_a_detail_replacement_without_the_cover_it_must_keep_fails(self):
        outside_the_scene = scene_document(nodes=["Wisteria"], used=["Stone"])
        outside_the_scene["scenes"][0]["nodes"] = [1]
        no_node_draws = scene_document(used=["Wisteria"])
        del no_node_draws["nodes"][0]["mesh"]
        for data in (scene_glb(used=["Stone"]),
                     scene_glb(used=["Stone"], unused=["Wisteria"]),
                     pack(outside_the_scene),
                     pack(no_node_draws)):
            with self.subTest(data=data):
                self.release.replace_grove_with(data)
                self.assertIn("detail[1]: replacement replacements/detail/grove.glb shows no cover "
                              "'Wisteria'", self.problems())

    def test_a_cover_may_be_kept_by_a_node_name(self):
        self.release.replace_grove_with(scene_glb(nodes=["Wisteria"]))
        self.assertIn("1 flowering covers kept", check(self.release.folder))

    def test_a_cover_may_be_kept_by_a_child_node(self):
        document = scene_document(nodes=["Wisteria"])
        document["scenes"][0]["nodes"] = [1]
        document["nodes"][1]["children"] = [0]
        self.release.replace_grove_with(pack(document))
        self.assertIn("1 flowering covers kept", check(self.release.folder))

    def test_a_replacement_of_a_wrong_shape_is_reported(self):
        for document, problem in wrong_shapes():
            with self.subTest(problem=problem):
                self.release.replace_grove_with(pack(document))
                self.assertIn(f"replacements/detail/grove.glb: {problem}", self.problems())

    def test_a_species_glb_of_a_wrong_shape_is_reported(self):
        primitive = {"attributes": None}
        for document, problem in (
            ([], "GLB JSON: not an object"),
            ({"meshes": None}, "meshes is not a list of objects"),
            ({"meshes": [{"primitives": [1]}]}, "primitives is not a list of objects"),
            ({"meshes": [{"primitives": [primitive]}], "materials": 1}, "materials is not a list of objects"),
            ({"meshes": [{"primitives": [primitive]}], "materials": [{}]}, "lacks POSITION"),
        ):
            with self.subTest(problem=problem):
                self.release.write("species/detail/cypress.glb", pack(document))
                self.release.seal()
                self.assertIn(problem, self.problems())

    def test_an_omit_of_a_module_with_a_cover_fails(self):
        for tier in ("detail", "distance"):
            with self.subTest(tier=tier):
                self.release.edit_json("flowering.json",
                                       lambda value: value["keep"][0].update(module="garden-1"))
                self.assertIn(f"{tier}[0]: garden-1 has a cover to keep, so it cannot be omitted",
                              self.problems())

    def test_a_lone_surrogate_fails_as_the_game_refuses_it(self):
        self.release.write("flowering.json", rb'{"keep": [{"module": "grove", "cover": "\ud800"}]}')
        self.release.seal()
        self.assertIn("flowering.json: not JSON", self.problems())

    def test_malformed_json_fails(self):
        self.release.write("garden-layout.json", b"{ not json")
        self.release.seal()
        self.assertIn("garden-layout.json: not JSON", self.problems())

    def test_an_inspection_assembly_is_never_part_of_a_release(self):
        self.release.write("gardens-detail.glb", glb())
        self.release.seal()
        self.assertIn("gardens-detail.glb: an all-near inspection assembly", self.problems())

    def test_the_command_line_reports_each_problem_and_fails(self):
        self.release.write("notes.txt", b"draft")
        run = subprocess.run([sys.executable, "-B", str(TOOL), str(self.release.folder)],
                             capture_output=True, text=True, check=False)
        self.assertEqual(run.returncode, 1)
        self.assertIn("check_garden_layout: notes.txt: not listed in SHA256SUMS", run.stderr)

    def test_the_command_line_passes_a_valid_release(self):
        run = subprocess.run([sys.executable, "-B", str(TOOL), str(self.release.folder)],
                             capture_output=True, text=True, check=False)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertTrue(run.stdout.startswith("garden release ok: 2 plants"))


def add_close_tier(release: Release):
    """Gives the cypress, and no other species, a close mesh, and both species a share of light."""
    release.write("species/close/cypress.glb", glb())

    def change(value):
        value["tiers"] = ["close", "detail", "distance"]
        value["species"]["cypress"]["close"] = value["species"]["cypress"]["detail"]
        value["counts"]["close"] = {"cypress": 1}
        value["plants"][0]["elevation"]["close"] = 0.11
        value["plants"][0]["scale"]["close"] = [1.5, 3.0]
        value["diffuse_transmission"] = {"cypress": 0.085, "dandelion": 0}

    release.edit_json("garden-layout.json", change)


def add_middle_form(release: Release):
    """`add_close_tier`, and a middle form of the cypress."""
    add_close_tier(release)
    release.write("species/middle/cypress.glb", glb())
    release.seal()
    form = {"radius": 0.5, "base": 0.0, "height": 1.0, "until_m": 140}
    release.edit_json("garden-layout.json", lambda value: value.update(middle={"cypress": form}))


class TierScaleTests(unittest.TestCase):
    """Whether a plant keeps its size when its form changes."""

    ASKED = {"close": [1.0, 1.0], "detail": [0.8, 0.9], "distance": [0.5, 1 / 1.5]}

    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.release = Release(Path(self.scratch.name))
        add_close_tier(self.release)

    def tearDown(self):
        self.scratch.cleanup()

    def grow(self, *scales, detail=(0.625, 1 / 0.9), distance=(1.0, 1.5)):
        """Cypresses with these scales. The close form measures 0.5 and 1, radius and height."""
        def change(value):
            value["species"]["cypress"].update(
                close={"radius": 0.5, "base": 0.0, "height": 1.0},
                detail={"radius": detail[0], "base": 0.0, "height": detail[1]},
                distance={"radius": distance[0], "base": 0.0, "height": distance[1]})
            value["plants"] = [record for record in value["plants"] if record["species"] != "cypress"]
            for number, scale in enumerate(scales):
                tree = plant(f"tree-{number}", "cypress")
                tree["elevation"]["close"], tree["scale"] = 0.1, scale
                value["plants"].append(tree)
            for tier in value["tiers"]:
                value["counts"][tier].pop("cypress", None)
                value["counts"][tier].update({"cypress": len(scales)} if scales else {})
        self.release.edit_json("garden-layout.json", change)

    @staticmethod
    def sized(scale, wide, high):
        return {tier: [pair[0] * wide, pair[1] * high] for tier, pair in scale.items()}

    def problems(self):
        with self.assertRaises(GardenReleaseInvalid) as raised:
            check(self.release.folder)
        return "\n".join(raised.exception.problems)

    def test_plants_of_any_size_pass_when_their_forms_are_brought_to_one_size(self):
        self.grow(self.sized(self.ASKED, 2, 3),
                  self.sized(self.ASKED, 0.7, 1.1))
        self.assertIn("2 species", check(self.release.folder))

    def test_one_scale_for_all_forms_passes(self):
        self.grow(self.sized(SAME, 2, 3))
        check(self.release.folder)

    def test_two_ratios_in_one_species_fail_and_name_a_plant_of_the_smaller_group(self):
        self.grow(SAME, self.ASKED, self.ASKED)
        self.assertIn("species: cypress: distance: 1 of 3 plants have another scale over the close one than "
                      "the rest, tree-0 first; the rest have (0.5, 0.67), the sizes ask (0.5, 0.67)",
                      self.problems())

    def test_a_ratio_that_is_neither_one_nor_what_the_sizes_ask_fails(self):
        self.grow({**SAME, "distance": [0.9, 1.0]})
        self.assertIn("species: cypress: distance: the scale over the close one is (0.9, 1.0), not 1 or "
                      "(0.5, 0.67)", self.problems())

    def test_a_ratio_within_the_margin_passes(self):
        self.grow(SAME, SAME, {**SAME, "distance": [1.02, 0.98]})
        check(self.release.folder)

    def test_a_ratio_just_over_the_margin_fails(self):
        self.grow({**SAME, "distance": [1.034, 1.0]})
        self.assertIn("cypress: distance: the scale over the close one", self.problems())

    def test_each_form_has_its_own_choice_between_one_and_the_sizes(self):
        self.grow({"close": [10, 10], "detail": [10, 10], "distance": [5, 10 / 1.5]}, detail=(0.45, 0.93))
        check(self.release.folder)

    def test_a_small_ratio_that_the_sizes_ask_passes(self):
        for size in (6.905, 300):
            with self.subTest(size=size):
                self.grow({**SAME, "distance": [1 / size, 1 / size]}, distance=(0.5 * size, size))
                check(self.release.folder)

    def test_a_tiny_wrong_ratio_is_reported(self):
        self.grow({**SAME, "distance": [1 / 300, 1 / 300]})
        self.assertIn("cypress: distance: the scale over the close one", self.problems())

    def test_a_far_form_of_another_size_under_one_scale_is_noted_and_passes(self):
        self.grow(SAME, SAME)
        self.assertIn("1 whose forms differ in size by over 20 % under one scale (cypress)",
                      check(self.release.folder))

    def test_a_far_form_that_measures_less_under_one_scale_is_noted(self):
        self.grow(SAME, SAME, detail=(0.5, 1.0), distance=(0.5, 0.8))
        self.assertIn("under one scale (cypress)", check(self.release.folder))

    def test_a_species_without_plants_passes(self):
        self.grow()
        check(self.release.folder)

    def test_the_scales_are_judged_beside_a_shadow_trace_that_is_out_of_date(self):
        self.grow({**SAME, "distance": [0.9, 1.0]})
        self.release.edit_json("garden-layout.json", lambda value: value["plants"][0].update(shadow_m=4.0))
        found = self.problems()
        self.assertIn("shadow", found)
        self.assertIn("cypress: distance: the scale over the close one", found)

    def test_a_species_of_a_single_plant_is_not_noted(self):
        self.grow(SAME)
        self.assertNotIn("differ in size", check(self.release.folder))

    def test_forms_of_nearly_one_size_are_not_noted(self):
        self.grow(SAME, SAME, detail=(0.55, 1.1), distance=(0.55, 1.1))
        self.assertNotIn("differ in size", check(self.release.folder))


SAME = {tier: [1.0, 1.0] for tier in ("close", "detail", "distance")}
TRACE_AGAIN = "trace the shadows again"


class ShadowLengthTests(unittest.TestCase):
    """`shadows` and the plants' `shadow_m`."""

    def setUp(self):
        self.new_release()

    def new_release(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.release = Release(Path(scratch.name))
        self.traced = {"city": CITY, "gardens": self.digest_of_the_gardens(),
                       "to_sun": [-0.487, 0.811, 0.324]}

    def layout_on_disk(self):
        return json.loads((self.release.folder / "garden-layout.json").read_text())

    def digest_of_the_gardens(self):
        return gardens_digest(self.release.folder, self.layout_on_disk(),
                              read_sums(self.release.folder, []))

    def set_layout(self, shadows, length=None):
        def change(layout):
            if shadows is not None:
                layout["shadows"] = shadows
            if length is not None:
                layout["plants"][0]["shadow_m"] = length

        self.release.edit_json("garden-layout.json", change)

    def assert_problem(self, words):
        with self.assertRaises(GardenReleaseInvalid) as raised:
            check(self.release.folder)
        self.assertTrue(any(words in problem for problem in raised.exception.problems),
                        raised.exception.problems)

    def test_lengths_with_their_trace_pass_and_are_counted(self):
        self.set_layout(self.traced, 4.2)
        self.assertIn("1 shadow lengths", check(self.release.folder))

    def test_a_length_of_nothing_is_a_length(self):
        self.set_layout(self.traced, 0)
        self.assertIn("1 shadow lengths", check(self.release.folder))

    def test_lengths_without_the_trace_fail(self):
        self.set_layout(None, 4.2)
        self.assert_problem("there is no shadows")

    def test_a_trace_without_a_length_passes(self):
        self.set_layout(self.traced)
        self.assertNotIn("shadow lengths", check(self.release.folder))

    def test_a_length_below_nothing_or_no_number_fails(self):
        for length in (-0.1, "4", True, 1e39):
            with self.subTest(length=length):
                self.set_layout(self.traced, length)
                self.assert_problem("shadow_m is not a length")

    def test_a_trace_of_another_city_fails(self):
        self.set_layout({**self.traced, "city": "b" * 64}, 4.2)
        self.assert_problem("traced in another city")

    def test_a_trace_that_is_broken_fails(self):
        cases = (
            ([], "shadows: not an object"),
            ({**self.traced, "city": "town"}, "city is not a lowercase SHA-256"),
            ({"city": CITY}, "to_sun is not a direction"),
            ({**self.traced, "to_sun": [0, 0, 0]}, "to_sun is not a direction"),
            ({**self.traced, "to_sun": [1, 2]}, "to_sun is not a direction"),
        )
        for shadows, words in cases:
            with self.subTest(words=words, shadows=shadows):
                self.set_layout(shadows, 4.2)
                self.assert_problem(words)

    def test_a_trace_that_names_no_gardens_fails(self):
        del self.traced["gardens"]
        self.set_layout(self.traced, 4.2)
        self.assert_problem(TRACE_AGAIN)

    def test_the_layout_counts_whatever_its_form(self):
        self.set_layout(self.traced, 4.2)
        rewritten = dict(reversed(self.layout_on_disk().items()))
        self.release.write("garden-layout.json", json.dumps(rewritten, indent=2).encode())
        self.release.seal()
        check(self.release.folder)

    def test_lengths_do_not_outlive_a_change_to_what_they_were_traced_from(self):
        def edit(name, change):
            return lambda: self.release.edit_json(name, change)

        def add_a_replacement_map():
            self.release.write("replacements/maps/leaf.ktx2", b"leaf")
            self.release.seal()

        def change_a_species_mesh():
            meshes = self.release.folder.glob("species/detail/*.glb")
            sums = self.release.folder / "SHA256SUMS"
            old = check_garden_layout.sha256_of(min(meshes))
            sums.write_text(sums.read_text().replace(old, "e" * 64))

        another_omit = {"module": "garden-2", "action": "omit", "original_sha256": "d" * 64}
        changes = {
            "a plant moved": edit("garden-layout.json",
                                  lambda value: value["plants"][1].update(east=7.0)),
            "a plant rescaled": edit("garden-layout.json", lambda value: value["plants"][1].update(
                scale={"detail": [2.5, 3.0], "distance": [1.6, 3.1]})),
            "other species bounds": edit("garden-layout.json", lambda value: value["species"][
                "cypress"].update(detail={"radius": 0.6, "base": 0.0, "height": 1.0})),
            "a module newly omitted": edit("subtractions.json",
                                           lambda value: value["detail"].append(another_omit)),
            "another file among the replacements": add_a_replacement_map,
            "another mesh of a species": change_a_species_mesh,
        }
        for name, change in changes.items():
            with self.subTest(name):
                self.new_release()
                self.set_layout(self.traced, 4.2)
                check(self.release.folder)
                change()
                self.assert_problem(TRACE_AGAIN)

    def with_turning_parts(self, added: bytes):
        """The game's list of turning parts with a line more, for as long as a test needs it."""
        turning = self.release.folder.parent / "turning.ron"
        turning.write_bytes(check_garden_layout.TURNING.read_bytes() + added)
        return mock.patch.object(check_garden_layout, "TURNING", turning)

    def test_lengths_do_not_outlive_a_change_to_the_turning_parts(self):
        self.set_layout(self.traced, 4.2)
        with self.with_turning_parts(b'node: "one-more-wheel"\n'):
            self.assert_problem(TRACE_AGAIN)

    def test_a_remark_among_the_turning_parts_changes_no_length(self):
        self.set_layout(self.traced, 4.2)
        with self.with_turning_parts(b"// a remark\n"):
            check(self.release.folder)


class CloseTierTests(unittest.TestCase):
    def test_only_a_marked_close_soil_or_moss_sheet_can_omit_wind_weights(self):
        primitive = {"attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2}}
        for tier, name, marked, allowed in (
            ("close", "bed-earth-p0p0", True, True),
            ("close", "bed-moss-p0p0", True, True),
            ("close", "bed-moss-p0p0", False, False),
            ("detail", "bed-earth-p0p0", True, False),
            ("close", "cypress", True, False),
        ):
            file = f"species/{tier}/{name}.glb"
            primitive["extras"] = {"stationaryBed": marked}
            self.release.write(file, pack({"meshes": [{"primitives": [primitive]}], "materials": [{}]}))
            problems = []
            check_garden_layout.check_glb(self.release.folder, file, {}, problems)
            self.assertEqual(problems, [] if allowed else [f"{file}: lacks TEXCOORD_1"])

    def bed_problems(self, species, marked, last, truncate=False):
        file = f"species/close/{species}.glb"
        # Interleaved weights with both offsets and deliberately stale accessor extrema.
        primitive = {"attributes": {"POSITION": 0, "NORMAL": 0, "TEXCOORD_0": 0, "TEXCOORD_1": 1}}
        if marked:
            primitive["extras"] = {"stationaryBed": True}
        binary = struct.pack("<7f", 9, 8, 0, -0., 7, *last)
        data = bytearray(pack({
            "meshes": [{"primitives": [primitive]}], "materials": [{}],
            "buffers": [{"byteLength": len(binary)}],
            "bufferViews": [{"buffer": 0, "byteOffset": 4, "byteLength": 24, "byteStride": 12}],
            "accessors": [{"count": 2}, {"bufferView": 0, "byteOffset": 4, "count": 2,
                           "componentType": 5126, "type": "VEC2", "min": [0, 0], "max": [0, 0]}],
        }))
        data.extend(struct.pack("<I4s", len(binary), b"BIN\0") + binary)
        struct.pack_into("<I", data, 8, len(data))
        self.release.write(file, data[:-1] if truncate else data)
        problems = []
        check_garden_layout.check_glb(self.release.folder, file, {}, problems)
        return problems

    def test_close_bed_wind_must_be_zero_with_or_without_the_marker(self):
        for species in ("bed-earth-p0p0", "bed-moss-p0p0"):
            for marked in (False, True):
                with self.subTest(species=species, marked=marked):
                    self.assertEqual(self.bed_problems(species, marked, (0, 0)), [])
                    for last in ((.01, 0), (0, -.01), (0, float("nan"))):
                        self.assertIn("non-zero TEXCOORD_1", self.bed_problems(species, marked, last)[0])
        self.assertEqual(self.bed_problems("cypress", True, (1, 1)), [])

    def test_truncated_close_bed_weights_are_not_assumed_zero(self):
        self.assertIn("TEXCOORD_1", self.bed_problems("bed-moss-p0p0", True, (0, 0), True)[0])

    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.release = Release(Path(self.scratch.name))
        add_close_tier(self.release)

    def tearDown(self):
        self.scratch.cleanup()

    def problems(self):
        with self.assertRaises(GardenReleaseInvalid) as raised:
            check(self.release.folder)
        return "\n".join(raised.exception.problems)

    def edit(self, change):
        self.release.edit_json("garden-layout.json", change)

    def test_a_release_with_a_close_tier_passes_and_says_how_many_species_have_one(self):
        self.assertIn("2 plants, 2 species, 1 with a close mesh, ", check(self.release.folder))

    def test_a_close_glb_that_no_species_declares_fails(self):
        self.release.write("species/close/pine.glb", glb())
        self.release.seal()
        self.assertIn("species/close/pine.glb: no species of the layout", self.problems())

    def test_close_bounds_without_the_tier_fail(self):
        self.edit(lambda value: value.update(tiers=["detail", "distance"]))
        self.assertIn("cypress has close bounds and tiers lists no close", self.problems())

    def test_a_close_tier_that_no_species_has_fails(self):
        self.edit(lambda value: value["species"]["cypress"].pop("close"))
        self.assertIn("tiers lists close and no species has a close mesh", self.problems())

    def test_tiers_out_of_order_fail(self):
        self.edit(lambda value: value.update(tiers=["detail", "distance", "close"]))
        self.assertIn("tiers are", self.problems())

    def test_a_close_mesh_that_is_named_and_missing_fails(self):
        (self.release.folder / "species/close/cypress.glb").unlink()
        self.release.seal()
        self.assertIn("species/close/cypress.glb: missing", self.problems())

    def test_a_close_mesh_that_differs_from_its_sum_fails(self):
        self.release.write("species/close/cypress.glb", b"changed after sealing")
        self.assertIn("species/close/cypress.glb: SHA-256 differs from SHA256SUMS", self.problems())

    def test_a_close_mesh_left_out_of_the_sums_fails(self):
        sums = self.release.folder / "SHA256SUMS"
        kept = [line for line in sums.read_text().splitlines(keepends=True)
                if "species/close/cypress.glb" not in line]
        sums.write_text("".join(kept))
        self.assertIn("species/close/cypress.glb: not listed in SHA256SUMS", self.problems())

    def test_a_close_glb_of_a_species_without_close_bounds_fails(self):
        self.release.write("species/close/dandelion.glb", glb())
        self.release.seal()
        self.assertIn("species/close/dandelion.glb: no species of the layout", self.problems())

    def test_a_close_glb_without_the_wind_weights_fails(self):
        self.release.write("species/close/cypress.glb", glb(("POSITION", "NORMAL", "TEXCOORD_0")))
        self.release.seal()
        self.assertIn("species/close/cypress.glb: lacks TEXCOORD_1", self.problems())

    def test_a_plant_of_a_close_species_without_its_close_elevation_or_scale_fails(self):
        for key in ("elevation", "scale"):
            with self.subTest(key=key):
                add_close_tier(self.release)
                self.edit(lambda value: value["plants"][0][key].pop("close"))
                self.assertIn("close needs an elevation and a positive", self.problems())

    def test_a_close_scale_on_a_plant_of_a_species_without_a_close_mesh_fails(self):
        self.edit(lambda value: value["plants"][1]["scale"].update(close=[1.0, 1.0]))
        self.assertIn("a close elevation or scale, and dandelion has no close mesh", self.problems())

    def test_close_counts_that_are_missing_or_wrong_fail(self):
        for change in (lambda value: value["counts"].pop("close"),
                       lambda value: value["counts"]["close"].update(dandelion=1)):
            add_close_tier(self.release)
            self.edit(change)
            self.assertIn("counts.close is", self.problems())

    def test_close_counts_without_the_tier_fail(self):
        release = Release(Path(tempfile.mkdtemp(dir=self.scratch.name)))
        release.edit_json("garden-layout.json",
                          lambda value: value["counts"].update(close={"cypress": 1}))
        with self.assertRaisesRegex(GardenReleaseInvalid, "counts.close without a close tier"):
            check(release.folder)

    def test_a_share_outside_0_to_1_fails(self):
        for share in (-0.1, 1.01, "0.5", True, None):
            with self.subTest(share=share):
                self.edit(lambda value: value["diffuse_transmission"].update(cypress=share))
                self.assertIn("'cypress' has a share that is not within 0 to 1", self.problems())

    def test_shares_that_are_no_object_fail(self):
        for shares in (None, [0.5]):
            with self.subTest(shares=shares):
                self.edit(lambda value: value.update(diffuse_transmission=shares))
                self.assertIn("diffuse_transmission: not an object", self.problems())

    def test_a_share_for_an_unknown_species_fails(self):
        self.edit(lambda value: value["diffuse_transmission"].update(pine=0.1))
        self.assertIn("'pine' is not in the species list", self.problems())

    def test_a_release_of_two_tiers_may_give_shares_of_light(self):
        release = Release(Path(tempfile.mkdtemp(dir=self.scratch.name)))
        release.edit_json("garden-layout.json",
                          lambda value: value.update(diffuse_transmission={"cypress": 1}))
        self.assertIn("2 plants, 2 species, detail", check(release.folder))


def mapped_glb(uri, buffer_uri=None):
    """A species' GLB whose image, and whose buffer if asked, stands outside it."""
    document = {
        "asset": {"version": "2.0"},
        "meshes": [{"primitives": [{"attributes": {key: 0 for key in
                                                   ("POSITION", "NORMAL", "TEXCOORD_0", "TEXCOORD_1")}}]}],
        "materials": [{}],
        "images": [{"uri": uri}],
    }
    if buffer_uri is not None:
        document["buffers"] = [{"uri": buffer_uri, "byteLength": 4}]
    return pack(document)


class SharedMapTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.release = Release(Path(self.scratch.name))
        add_close_tier(self.release)

    def tearDown(self):
        self.scratch.cleanup()

    def problems(self):
        with self.assertRaises(GardenReleaseInvalid) as raised:
            check(self.release.folder)
        return "\n".join(raised.exception.problems)

    def name_map(self, tier, uri, **more):
        self.release.write(f"species/{tier}/cypress.glb", mapped_glb(uri, **more))
        self.release.seal()

    def test_a_species_may_name_a_listed_map_beside_it(self):
        for tier in ("close", "detail", "distance"):
            self.release.write(f"species/{tier}/maps/leaf colour.ktx2", b"a leaf")
            self.name_map(tier, "maps/leaf%20colour.ktx2")
        self.assertIn("2 plants, 2 species", check(self.release.folder))

    def test_a_uri_that_is_not_a_file_in_the_maps_beside_the_glb_fails(self):
        self.release.write("species/close/maps/leaf.ktx2", b"a leaf")
        self.release.write("species/detail/maps/leaf.ktx2", b"a leaf")
        self.release.write("species/close/leaf.ktx2", b"a leaf")
        for uri in (
            "leaf.ktx2",
            "../detail/maps/leaf.ktx2",
            "../close/maps/leaf.ktx2",
            "maps/../leaf.ktx2",
            "maps/..",
            "maps/%2e%2e",
            "maps%2F..%2Fleaf.ktx2",
            "maps/sub/leaf.ktx2",
            "maps//leaf.ktx2",
            "/species/close/maps/leaf.ktx2",
            "maps/leaf.ktx2#part",
            "maps/leaf.ktx2?v=2",
            "maps\\leaf.ktx2",
            "https://example.org/maps/leaf.ktx2",
            "data:image/ktx2;base64,AAAA",
            "gardens://species/close/maps/leaf.ktx2",
            7,
        ):
            with self.subTest(uri=uri):
                self.name_map("close", uri)
                self.assertIn(f"species/close/cypress.glb: uri {uri!r} is not a file in species/close/maps/",
                              self.problems())

    def test_a_uri_that_names_a_map_of_another_level_only_fails(self):
        self.release.write("species/detail/maps/leaf.ktx2", b"a leaf")
        self.name_map("close", "maps/leaf.ktx2")
        self.assertIn("species/close/maps/leaf.ktx2 is not listed", self.problems())

    def test_a_named_map_that_is_missing_or_bad_or_unlisted_fails(self):
        path = self.release.folder / "species/close/maps/leaf.ktx2"
        self.release.write("species/close/maps/leaf.ktx2", b"a leaf")
        self.name_map("close", "maps/leaf.ktx2")

        path.write_bytes(b"changed after sealing")
        self.assertIn("species/close/maps/leaf.ktx2: SHA-256 differs from SHA256SUMS", self.problems())

        path.unlink()
        self.assertIn("species/close/maps/leaf.ktx2: listed in SHA256SUMS but missing", self.problems())

        self.release.seal()
        self.assertIn("species/close/maps/leaf.ktx2 is not listed in SHA256SUMS", self.problems())

    def test_a_folder_among_the_maps_fails_empty_or_with_listed_files(self):
        for tier in ("close", "middle", "detail", "distance"):
            with self.subTest(tier=tier):
                fault = f"species/{tier}/maps/sub: not a file"
                (self.release.folder / f"species/{tier}/maps/sub").mkdir(parents=True)
                self.release.seal()
                self.assertIn(fault, self.problems())

                self.release.write(f"species/{tier}/maps/sub/leaf.ktx2", b"a leaf")
                self.release.seal()
                self.assertIn(fault, self.problems())

                shutil.rmtree(self.release.folder / f"species/{tier}/maps")
                self.release.seal()

    def test_a_buffer_named_by_uri_outside_the_maps_fails(self):
        self.release.write("species/detail/maps/leaf.ktx2", b"a leaf")
        self.name_map("detail", "maps/leaf.ktx2", buffer_uri="../cypress.bin")
        self.assertIn("uri '../cypress.bin' is not a file in species/detail/maps/", self.problems())


class MiddleFormTests(unittest.TestCase):
    """The `middle` block and `species/middle/`."""

    FILE = "species/middle/cypress.glb"

    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.release = Release(Path(self.scratch.name))
        add_middle_form(self.release)

    def tearDown(self):
        self.scratch.cleanup()

    def problems(self):
        with self.assertRaises(GardenReleaseInvalid) as raised:
            check(self.release.folder)
        return "\n".join(raised.exception.problems)

    def edit(self, change):
        self.release.edit_json("garden-layout.json", change)

    def test_a_release_with_a_middle_form_passes_and_says_how_many_species_have_one(self):
        self.assertIn("1 with a close mesh, 1 with a middle form, ", check(self.release.folder))

    def test_a_form_of_a_species_that_is_not_listed_fails(self):
        self.edit(lambda value: value["middle"].update(pine=value["middle"]["cypress"]))
        self.assertIn("middle: 'pine' is not in the species list", self.problems())

    def test_a_form_of_a_species_without_a_close_mesh_fails(self):
        self.release.write("species/middle/dandelion.glb", glb())
        self.release.seal()
        self.edit(lambda value: value["middle"].update(dandelion=value["middle"]["cypress"]))
        self.assertIn("middle: dandelion has no close mesh", self.problems())

    def test_a_number_that_is_not_positive_and_finite_fails(self):
        bounds_fault = "middle: cypress needs a positive radius and height and a base"
        distance_fault = "middle: cypress needs a positive until_m"
        cases = (
            ("radius", 0, bounds_fault),
            ("height", -1.0, bounds_fault),
            ("base", "low", bounds_fault),
            ("until_m", 0, distance_fault),
            ("until_m", -140, distance_fault),
            ("until_m", 1e39, distance_fault),
            ("until_m", True, distance_fault),
            ("until_m", None, distance_fault),
        )
        for key, number, fault in cases:
            with self.subTest(key=key, number=number):
                add_middle_form(self.release)
                self.edit(lambda value: value["middle"]["cypress"].update({key: number}))
                self.assertIn(fault, self.problems())

    def test_a_form_that_lies_wholly_below_its_origin_fails(self):
        self.edit(lambda value: value["middle"]["cypress"].update(base=-1.001))
        self.assertIn("middle: cypress lies wholly below its origin", self.problems())

    def test_a_block_or_a_form_that_is_no_object_fails(self):
        for block, fault in (
            ([], "middle: not an object"),
            (None, "middle: not an object"),
            ({"cypress": 140}, "middle: cypress needs a positive until_m"),
        ):
            with self.subTest(block=block):
                self.edit(lambda value: value.update(middle=block))
                self.assertIn(fault, self.problems())

    def test_a_form_whose_file_is_absent_fails(self):
        (self.release.folder / self.FILE).unlink()
        self.assertIn(f"{self.FILE}: listed in SHA256SUMS but missing", self.problems())

        self.release.seal()
        self.assertIn(f"{self.FILE}: missing", self.problems())

    def test_a_form_whose_file_is_not_listed_fails(self):
        sums = self.release.folder / "SHA256SUMS"
        kept = [line for line in sums.read_text().splitlines() if self.FILE not in line]
        sums.write_text("".join(f"{line}\n" for line in kept))
        self.assertIn(f"{self.FILE}: not listed in SHA256SUMS", self.problems())

    def test_a_damaged_form_fails(self):
        self.release.write(self.FILE, b"changed after sealing")
        self.assertIn(f"{self.FILE}: SHA-256 differs from SHA256SUMS", self.problems())

        self.release.seal()
        self.assertIn(f"{self.FILE}: not a GLB", self.problems())

    def test_a_form_without_the_wind_weights_fails(self):
        self.release.write(self.FILE, glb(("POSITION", "NORMAL", "TEXCOORD_0")))
        self.release.seal()
        self.assertIn(f"{self.FILE}: lacks TEXCOORD_1", self.problems())

    def test_a_middle_glb_that_no_form_declares_fails(self):
        self.edit(lambda value: value.pop("middle"))
        self.assertIn(f"{self.FILE}: no species of the layout", self.problems())


class City:
    """A synthetic city beside a gardens release, which is fitted to it; tests break one thing each."""

    MODULES = {
        "garden-1": scene_glb(),
        "grove": scene_glb(used=["Wisteria"]),
        "island": scene_glb(nodes=["Citron"]),
    }

    def __init__(self, root: Path, release: Release):
        self.folder = root / "city"
        self.release = release
        self.rows = []
        for module, data in self.MODULES.items():
            row = {"id": module}
            for tier in ("detail", "distance"):
                file = self.folder / "modules" / tier / f"{module}.glb"
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_bytes(data + tier.encode().ljust(8))
                row[tier] = {"sha256": hashlib.sha256(file.read_bytes()).hexdigest(),
                             "file": f"../modules/{tier}/{module}.glb"}
            self.rows.append(row)
        self.register = self.folder / "release-2c4e6706/parts.json"
        self.register.parent.mkdir()
        self.register.write_text(json.dumps({"parts": self.rows}))
        self.fit()

    def fit(self):
        rows = {row["id"]: row for row in self.rows}

        def originals(subtractions):
            for tier, entries in subtractions.items():
                for entry in entries:
                    entry["original_sha256"] = rows[entry["module"]][tier]["sha256"]

        digest = hashlib.sha256(self.register.read_bytes()).hexdigest()
        self.release.edit_json("garden-layout.json", lambda value: value.update(city=digest))
        self.release.edit_json("subtractions.json", originals)


class CheckAgainstCityTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.root = Path(self.scratch.name)
        self.release = Release(self.root)
        self.city = City(self.root, self.release)

    def tearDown(self):
        self.scratch.cleanup()

    def problems(self):
        with self.assertRaises(GardenReleaseInvalid) as raised:
            check(self.release.folder, self.city.folder)
        return "\n".join(raised.exception.problems)

    def keep(self, module, cover):
        self.release.edit_json("flowering.json",
                               lambda value: value["keep"][0].update(module=module, cover=cover))

    def run_tool(self, *arguments):
        return subprocess.run([sys.executable, "-B", str(TOOL), *map(str, arguments)],
                              capture_output=True, text=True, check=False)

    def test_a_release_fitted_to_the_city_passes_and_says_so(self):
        digest = hashlib.sha256(self.city.register.read_bytes()).hexdigest()
        summary = check(self.release.folder, self.city.folder)
        self.assertTrue(summary.endswith(f"fitted to city {digest[:8]}"), summary)

    def test_a_city_without_its_register_fails(self):
        self.city.register.unlink()
        self.assertIn("no city register release-2c4e6706/parts.json", self.problems())

    def test_a_register_that_is_not_a_parts_list_is_reported(self):
        for text in ("{ not json", "{}", '{"parts": [1]}'):
            with self.subTest(text=text):
                self.city.register.write_text(text)
                self.assertIn("release-2c4e6706/parts.json: not a parts register", self.problems())

    def test_gardens_fitted_to_another_city_are_refused(self):
        self.release.edit_json("garden-layout.json", lambda value: value.update(city="a" * 64))
        self.assertIn("garden-layout.json: city is not the digest of the city's", self.problems())

    def test_an_original_sha256_that_is_not_the_registered_file_of_that_tier_is_refused(self):
        for tier, other in (("detail", "distance"), ("distance", "detail")):
            for index, module in enumerate(("garden-1", "grove")):
                with self.subTest(tier=tier, module=module):
                    self.city.fit()
                    self.release.edit_json("subtractions.json", lambda value: value[tier][index].update(
                        original_sha256=value[other][index]["original_sha256"]))
                    self.assertIn(f"{tier}[{index}]: original_sha256 is not that of the city's "
                                  f"{tier} {module}", self.problems())

    def test_a_subtracted_module_the_city_does_not_have_is_refused(self):
        for tier in ("detail", "distance"):
            with self.subTest(tier=tier):
                self.city.fit()
                self.release.edit_json("subtractions.json",
                                       lambda value: value[tier][0].update(module="gardn-1"))
                self.assertIn(f"{tier}[0]: the city has no module 'gardn-1'", self.problems())
                self.release.edit_json("subtractions.json",
                                       lambda value: value[tier][0].update(module="garden-1"))

    def test_a_flowering_module_the_city_does_not_have_is_refused(self):
        self.keep("grvoe", "Wisteria")
        self.assertIn("keep[0]: module 'grvoe' is named by no subtraction and is no module of the city",
                      self.problems())

    def test_a_flowering_module_only_the_city_knows_passes(self):
        self.keep("island", "Citron")
        self.assertIn("1 flowering covers kept", check(self.release.folder, self.city.folder))

    def test_a_cover_the_module_does_not_show_is_refused(self):
        self.keep("grove", "Wistera")
        self.assertIn("keep[0]: the city's grove shows no cover 'Wistera'", self.problems())

    def test_a_module_file_the_city_lacks_is_reported(self):
        (self.city.folder / "modules/detail/grove.glb").unlink()
        self.assertIn("release-2c4e6706/parts.json: grove has no detail file in the city", self.problems())

    def test_a_module_file_that_is_no_glb_is_reported(self):
        (self.city.folder / "modules/detail/grove.glb").write_bytes(b"grove")
        self.assertIn("grove.glb: not a GLB", self.problems())

    def test_a_module_file_of_a_wrong_shape_is_reported(self):
        for document, problem in wrong_shapes():
            with self.subTest(problem=problem):
                (self.city.folder / "modules/detail/grove.glb").write_bytes(pack(document))
                self.assertIn(f"modules/detail/grove.glb: {problem}", self.problems())

    def test_a_symlink_anywhere_in_the_gardens_is_refused(self):
        for name in ("flowering.json", "species/detail", "species/detail/cypress.glb"):
            with self.subTest(name=name):
                path = self.release.folder / name
                elsewhere = path.rename(self.root / path.name)
                path.symlink_to(elsewhere, target_is_directory=elsewhere.is_dir())
                self.assertIn(f"{name}: a symlink", self.problems())
                path.unlink()
                elsewhere.rename(path)

    def test_a_gardens_folder_that_is_a_symlink_is_refused(self):
        elsewhere = self.release.folder.rename(self.root / "elsewhere")
        self.release.folder.symlink_to(elsewhere, target_is_directory=True)
        self.assertIn(f"{self.release.folder}: a symlink", self.problems())

    def test_the_command_line_takes_the_city_as_its_second_argument(self):
        run = self.run_tool(self.release.folder, self.city.folder)
        self.assertEqual(run.returncode, 0, run.stderr)
        self.assertIn("fitted to city", run.stdout)
        self.release.edit_json("garden-layout.json", lambda value: value.update(city="a" * 64))
        run = self.run_tool(self.release.folder, self.city.folder)
        self.assertEqual(run.returncode, 1)
        self.assertIn("check_garden_layout: garden-layout.json: city is not", run.stderr)

    def test_the_command_line_refuses_a_third_argument(self):
        self.assertEqual(self.run_tool(self.release.folder, self.city.folder, "more").returncode, 2)


def far_glb(change=lambda document: None):
    """A far file with two meshes, each a metre round its middle."""
    document = {
        "asset": {"version": "2.0"},
        "accessors": [{"min": [-1.0, -1.0, -1.0], "max": [1.0, 1.0, 1.0]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 0, "COLOR_0": 0}}]}
                   for _ in range(2)],
    }
    change(document)
    return pack(document)


def far_shape(mesh, east):
    return {"file": "far/20-19.glb", "mesh": mesh, "from_m": 150, "two_sided": False,
            "middle": [east, 0.5, -2.0], "half": [1.0, 1.0, 1.0]}


def add_far_shapes(release: Release):
    def change(value):
        value["far"] = {"leaf_light": 0.2, "shapes": [far_shape(0, 1.0), far_shape(1, 5.0)]}
        value["far"]["shapes"][1]["glow"] = "dandelion"
        for number, record in enumerate(value["plants"]):
            record["far"] = number

    release.write("far/20-19.glb", far_glb())
    release.edit_json("garden-layout.json", change)


class FarShapesTests(unittest.TestCase):
    def setUp(self):
        self.scratch = tempfile.TemporaryDirectory()
        self.release = Release(Path(self.scratch.name))
        add_far_shapes(self.release)
        self.release.seal()

    def tearDown(self):
        self.scratch.cleanup()

    def refused(self, change, expected):
        """The release, its layout changed, is refused for `expected`."""
        self.release.edit_json("garden-layout.json", change)
        self.assert_refused(expected)

    def assert_refused(self, expected):
        self.release.seal()
        with self.assertRaises(GardenReleaseInvalid) as caught:
            check(self.release.folder)
        self.assertIn(expected, "\n".join(caught.exception.problems))

    def refused_shape(self, expected, **fields):
        self.refused(lambda value: value["far"]["shapes"][0].update(fields), expected)

    def test_a_release_with_far_shapes_passes_and_says_how_many(self):
        self.assertIn("2 far shapes", check(self.release.folder))

    def test_a_plant_that_names_no_shape_may_stand(self):
        def change(value):
            value["plants"].append(plant("c", "cypress", 90.0))
            for tier in ("detail", "distance"):
                value["counts"][tier]["cypress"] = 2

        self.release.edit_json("garden-layout.json", change)
        self.release.seal()
        self.assertIn("3 plants", check(self.release.folder))

    def test_a_plant_that_names_a_shape_that_is_not_there_fails(self):
        for number in (2, -1, "0", True):
            with self.subTest(number=number):
                self.refused(lambda value: value["plants"][0].update(far=number), "names no shape")

    def test_a_plant_outside_the_box_of_its_shape_fails(self):
        self.refused(lambda value: value["plants"][0].update(far=1), "stands outside the box")

    def test_a_shape_without_plants_fails(self):
        self.refused(lambda value: value["plants"][0].pop("far"), "shape 0 stands for no plant")

    def test_a_shape_with_a_bad_field_fails(self):
        for expected, fields in (
            ("is not a GLB in far/", {"file": "far/../x.glb"}),
            ("mesh is not a number", {"mesh": -1}),
            ("from_m must be positive", {"from_m": 0}),
            ("still throw shadows", {"from_m": 59.9}),
            ("two_sided is neither", {"two_sided": None}),
            ("needs a middle", {"middle": [1.0, 2.0]}),
            ("needs a middle", {"half": [1.0, 0.0, 1.0]}),
            ("not in the species list", {"glow": "rose"}),
            ("not in the species list", {"glow": ["cypress"]}),
        ):
            with self.subTest(fields=fields):
                self.refused_shape(expected, **fields)

    def test_a_leaf_light_outside_0_to_1_fails(self):
        self.refused(lambda value: value["far"].update(leaf_light=1.2), "leaf_light within 0 to 1")

    def test_a_far_file_that_is_missing_or_that_no_shape_names_fails(self):
        (self.release.folder / "far/20-19.glb").rename(self.release.folder / "far/20-20.glb")
        self.assert_refused("far/20-19.glb: missing")
        self.assert_refused("far/20-20.glb: no far shape")

    def test_a_far_mesh_of_a_wrong_shape_fails(self):
        def primitive(document):
            return document["meshes"][0]["primitives"][0]

        for expected, change in (
            ("reaches out of its box", lambda document: document["accessors"][0].update(
                max=[1.0, 1.1, 1.0])),
            ("reaches out of its box", lambda document: document["accessors"][0].pop("min")),
            ("alone", lambda document: primitive(document)["attributes"].update(TEXCOORD_0=0)),
            ("not one for each", lambda document: document["meshes"].append({"primitives": []})),
            ("holds or names an image", lambda document: document.update(images=[{}])),
        ):
            with self.subTest(expected=expected):
                self.release.write("far/20-19.glb", far_glb(change))
                self.assert_refused(expected)


if __name__ == "__main__":
    unittest.main()

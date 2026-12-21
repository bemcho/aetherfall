"""Tests for tools/check_garden_layout.py. Run: python3 -B tools/test_check_garden_layout.py"""

from pathlib import Path
import hashlib
import json
import struct
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_garden_layout import GardenReleaseInvalid, check  # noqa: E402

TOOL = Path(__file__).resolve().parent / "check_garden_layout.py"
CITY = "a" * 64
SPECIES = ("cypress", "dandelion")


def glb(attributes=("POSITION", "NORMAL", "TEXCOORD_0", "TEXCOORD_1"), meshes=1):
    """A GLB with only a JSON chunk: what the checker reads."""
    gltf = {
        "asset": {"version": "2.0"},
        "meshes": [{"primitives": [{"attributes": {key: 0 for key in attributes}}]}] * meshes,
        "materials": [{}],
    }
    body = json.dumps(gltf).encode()
    body += b" " * (-len(body) % 4)
    return struct.pack("<4sII", b"glTF", 2, 20 + len(body)) + struct.pack("<I4s", len(body), b"JSON") + body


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
        "scale": {"detail": [1.5, 3.0], "distance": [1.6, 3.1]},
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
        self.write("replacements/detail/grove.glb", b"grove detail")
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

    def write_city_placement(self, *modules):
        path = Path(self.scratch.name) / "threshold/placement.json"
        path.parent.mkdir(exist_ok=True)
        path.write_text(json.dumps({"parts": [{"id": module} for module in modules]}))

    def test_a_misspelt_flowering_module_fails(self):
        self.release.edit_json("flowering.json", lambda value: value["keep"][0].update(module="grvoe"))
        unknown = "keep[0]: module 'grvoe' is named by no subtraction and is no module of the city"
        self.assertIn(unknown, self.problems())
        self.write_city_placement("grove", "island")
        self.assertIn(unknown, self.problems())

    def test_a_flowering_module_only_the_city_knows_passes(self):
        self.write_city_placement("grove", "island")
        self.release.edit_json("flowering.json", lambda value: value["keep"][0].update(module="island"))
        self.assertIn("1 flowering covers kept", check(self.release.folder))

    def test_an_unreadable_city_placement_is_reported(self):
        self.write_city_placement("grove")
        (Path(self.scratch.name) / "threshold/placement.json").write_text("{}")
        self.assertIn("threshold/placement.json: needs a parts list", self.problems())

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


if __name__ == "__main__":
    unittest.main()

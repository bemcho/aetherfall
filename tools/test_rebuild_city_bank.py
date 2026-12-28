"""Synthetic cases and one optional reference rebuild from the private bank study."""
import argparse
from contextlib import redirect_stderr
from io import StringIO
import os
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import rebuild_city_bank as bank

# The archive's master-fit crowns folder. Only the reference rebuild needs it.
CROWNS = Path(os.environ.get("AETHERFALL_CROWNS", "/home/bemcho/Projects/agentic/archive/"
                             "Aetherfall/models/studies/rock-city/master-fit/crowns"))
BANK_SUMS = "174aff21ffd57885a19f47ebdbb9ca1cc1c6ece65fb1d34510c5c3d9c18f148e"


def release_folder(parent, name, files):
    """A private folder holding the files and the SHA256SUMS that lists them."""
    folder = Path(parent)/name
    for key, raw in files.items():
        (folder/key).parent.mkdir(parents=True, exist_ok=True)
        (folder/key).write_bytes(raw)
    folder.chmod(0o700)
    (folder/"SHA256SUMS").write_bytes(
        "".join(f"{bank.sha(files[k])}  {k}\n" for k in sorted(files)).encode())
    return folder


def stage(placement=b"placement", floor=b"floor", **recorded):
    release = dict(placement=bank.sha(placement), floor=bank.sha(floor), **recorded)
    return {"placement.json": placement, "floor.i16le": floor, "release.json": bank.dump(release)}


STAGE_NAMES = ("placement.json", "floor.i16le", "release.json", "SHA256SUMS")


class Roots(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tmp = Path(temporary.name).resolve()

    def root(self, name, files):
        return bank.release_root(release_folder(self.tmp, name, files))

    def test_a_folder_is_verified_through_its_own_sha256sums(self):
        folder = release_folder(self.tmp, "city", {"heights.bin": b"floor", "a/b.json": b"{}"})
        city = bank.release_root(folder)
        self.assertEqual(city.sums, bank.sha((folder/"SHA256SUMS").read_bytes()))
        self.assertEqual(city.read("a/b.json"), b"{}")
        (folder/"heights.bin").write_bytes(b"other")
        with self.assertRaisesRegex(ValueError, "stale hash .*city/heights.bin"):
            city.read("heights.bin")
        with self.assertRaisesRegex(ValueError, "not listed"):
            city.read("unlisted.bin")

    def test_a_listed_but_missing_file_is_named_with_its_release_folder(self):
        city = self.root("city", {"heights.bin": b"floor", "a/b.json": b"{}"})
        (city.path/"heights.bin").unlink()
        (city.path/"a/b.json").unlink()
        (city.path/"a").rmdir()
        for name in ("heights.bin", "a/b.json"):
            with self.assertRaisesRegex(FileNotFoundError, f"{city.path}/{name}"):
                city.read(name)

    def test_relative_and_missing_roots_are_refused(self):
        with self.assertRaisesRegex(ValueError, "absolute path required: relative/city"):
            bank.release_root(Path("relative/city"))
        with self.assertRaisesRegex(ValueError, "missing input folder.*nowhere"):
            bank.release_root(self.tmp/"nowhere")
        (self.tmp/"bare").mkdir()
        with self.assertRaisesRegex(ValueError, "missing.*bare/SHA256SUMS"):
            bank.release_root(self.tmp/"bare")

    def test_one_register_must_name_the_city_placement(self):
        register = bank.dump(dict(placement_sha256=bank.sha(b"here")))
        city = self.root("city", {"release-a/parts.json": register})
        self.assertEqual(bank.city_register(city, bank.sha(b"here"))[0], "release-a/parts.json")
        with self.assertRaisesRegex(ValueError, "register placement differs"):
            bank.city_register(city, bank.sha(b"elsewhere"))
        two = self.root("two", {"release-a/parts.json": register,
                                "release-b/parts.json": register})
        with self.assertRaisesRegex(ValueError, "one release register"):
            bank.city_register(two, bank.sha(b"here"))

    def test_stage_files_agree_with_their_release_record(self):
        folder = self.root("stage", stage())
        files = bank.stage_files(folder, STAGE_NAMES)
        self.assertEqual(files["SHA256SUMS"], (folder.path/"SHA256SUMS").read_bytes())
        self.assertEqual(sorted(files), sorted(STAGE_NAMES))
        with self.assertRaisesRegex(ValueError, "other: stage files"):
            bank.stage_files(self.root("other", {"release.json": b"{}"}), STAGE_NAMES)
        for name in ("placement.json", "floor.i16le"):
            mixed = self.root("mixed-"+name, dict(stage(), **{name: b"from another release"}))
            with self.assertRaisesRegex(ValueError, "does not match its placement and floor"):
                bank.stage_files(mixed, STAGE_NAMES)

    def test_a_tampered_stage_file_is_refused(self):
        folder = self.root("stage", stage())
        (folder.path/"floor.i16le").write_bytes(b"edited")
        with self.assertRaisesRegex(ValueError, "stale hash .*floor.i16le"):
            bank.stage_files(folder, STAGE_NAMES)

    def test_a_recorded_parent_must_be_the_given_folder(self):
        files = stage(bank_release="abc")
        bank.require_recorded(files, dict(bank_release="abc"))
        for expected in (dict(bank_release="def"), dict(stairs_inventory="abc")):
            with self.assertRaisesRegex(ValueError, f"{next(iter(expected))} does not match"):
                bank.require_recorded(files, expected)

    def test_a_rebuilt_folder_must_be_byte_equal(self):
        files = {"floor.i16le": b"floor"}
        files["SHA256SUMS"] = f"{bank.sha(b'floor')}  floor.i16le\n".encode()
        bank.require_rebuilt(self.root("same", {"floor.i16le": b"floor"}), files)
        with self.assertRaisesRegex(ValueError, "differs from the rebuilt"):
            bank.require_rebuilt(self.root("mixed", {"floor.i16le": b"other"}), files)
        tampered = self.root("tampered", {"floor.i16le": b"floor"})
        (tampered.path/"floor.i16le").write_bytes(b"other")
        with self.assertRaisesRegex(ValueError, "stale hash"):
            bank.require_rebuilt(tampered, files)


class Outputs(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.tmp = Path(temporary.name).resolve()
        self.inputs = self.tmp/"inputs"
        self.inputs.mkdir()

    def test_a_missing_output_folder_is_created_private(self):
        with bank.output_folder(self.tmp/"new", [self.inputs]):
            pass
        self.assertEqual(stat.S_IMODE((self.tmp/"new").stat().st_mode), 0o700)

    def test_two_publications_give_equal_bytes(self):
        files = {name: name.encode() for name in bank.FILES}
        published = []
        for run in ("first", "second"):
            with bank.output_folder(self.tmp/run, [self.inputs]) as fd:
                published.append(bank.publish(fd, files))
        self.assertEqual(*published)

    def test_output_never_lands_in_an_input_root(self):
        link = self.tmp/"link"
        link.symlink_to(self.inputs)
        for path in (self.inputs, self.inputs/"inside", link/"inside"):
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "input folder"):
                with bank.output_folder(path, [self.inputs]):
                    pass
        self.assertEqual(list(self.inputs.iterdir()), [])
        with self.assertRaisesRegex(ValueError, "absolute path required"):
            with bank.output_folder(Path("relative"), [self.inputs]):
                pass

    def test_a_writable_output_is_accepted_and_nothing_is_created(self):
        bank.require_writable_output(self.tmp/"new", [self.inputs])
        self.assertFalse((self.tmp/"new").exists())
        (self.tmp/"empty").mkdir(mode=0o700)
        bank.require_writable_output(self.tmp/"empty", [self.inputs])

    def test_an_output_that_could_not_be_published_is_refused_at_once(self):
        for name, mode in (("used", 0o700), ("open", 0o755)):
            (self.tmp/name).mkdir(mode=mode)
            (self.tmp/name).chmod(mode)
        (self.tmp/"used/floor.i16le").write_bytes(b"old")
        (self.tmp/"file").write_bytes(b"")
        (self.tmp/"link").symlink_to(self.tmp/"open")
        refusals = (("used", "nonempty destination"), ("open", "private directory"),
                    ("file", "not a folder"), ("link", "not a folder"),
                    ("absent/out", "missing parent folder"), ("inputs/out", "input folder"))
        for name, message in refusals:
            with self.subTest(name), self.assertRaisesRegex(ValueError, message):
                bank.require_writable_output(self.tmp/name, [self.inputs])

    def test_command_line_paths_are_absolute(self):
        self.assertEqual(bank.absolute_path(str(self.tmp)), self.tmp)
        with self.assertRaisesRegex(argparse.ArgumentTypeError, "absolute path required: here"):
            bank.absolute_path("here")
        errors = StringIO()
        with redirect_stderr(errors), self.assertRaises(SystemExit):
            bank.main(["relative-crowns"])
        self.assertIn("absolute path required: relative-crowns", errors.getvalue())


# The default archive can predate the study. A supplied archive is an explicit
# request to check it, and any missing files inside the study must still fail.
@unittest.skipUnless("AETHERFALL_CROWNS" in os.environ or (CROWNS / bank.BANK).exists(),
                     f"archive study absent: {CROWNS / bank.BANK}")
class ReferenceRebuild(unittest.TestCase):
    def test_two_rebuilds_give_the_reference_bank_bytes(self):
        first, second = (bank.build(CROWNS, bank.inputs(CROWNS))[0] for _ in range(2))
        self.assertEqual(first, second)
        self.assertEqual(bank.sha(first["SHA256SUMS"]), BANK_SUMS)


class BankTests(unittest.TestCase):
    def test_coordinate_index_and_diagonal(self):
        rows = np.array([[1., 1., .30], [0., 0., 0], [1., 0., .1], [0., 1., .2]])
        expected = {(0, 0), (0, 8), (8, 0), (8, 8)}
        values = bank.samples(rows, 8, expected)
        self.assertEqual(values, bank.samples(rows[::-1], 8, expected))
        unit = bank.samples(rows, 1, {(x//8, z//8) for x, z in expected})
        self.assertEqual(bank.measure(unit, bank.neighbours(unit)), dict(edges=6, max_m=.3, max_cm=30))

    def test_duplicate_gap_off_grid_and_nonfinite(self):
        for x in (0., .5, np.nan, np.inf):
            with self.subTest(x=x), self.assertRaises(ValueError):
                bank.samples(np.array([[0., 0., 1.], [x, 0., 1.]]), 1, {(0, 0), (1, 0)})
        with self.assertRaises(ValueError):
            bank.samples(np.zeros((1, 3)), 1, {(0, 0), (1, 0)})

    def test_raw_step_rounds_down(self):
        with self.assertRaisesRegex(ValueError, "step"):
            bank.measure({0: 0., 1: .361}, [(0, 1)])

    def test_quantized_step_rounds_up(self):
        # Floating point multiplication at half-centimetre boundaries.
        self.assertLessEqual(41.035 - 40.675, .36)
        with self.assertRaisesRegex(ValueError, "step"):
            bank.measure({0: 40.675, 1: 41.035}, [(0, 1)])

    def test_diagonal_discontinuity(self):
        for a, b in [((0, 0), (1, 1)), ((0, 1), (1, 0))]:
            heights = dict.fromkeys([(0, 0), (1, 0), (0, 1), (1, 1)], .2)
            heights[a], heights[b] = 0., .4
            with self.assertRaises(ValueError):
                bank.measure(heights, bank.neighbours(heights))

    def test_stale_digest_and_unsafe_input(self):
        with tempfile.TemporaryDirectory() as name:
            path = Path(name) / "sample"
            path.write_bytes(b"edited")
            with self.assertRaisesRegex(ValueError, "stale"):
                bank.checked(path, bank.sha(b"original"))
            link = Path(name) / "link"
            link.symlink_to(path)
            with self.assertRaises(OSError):
                bank.checked(link, bank.sha(b"edited"))
            link.unlink()
            link.symlink_to(name)
            with self.assertRaises(OSError):
                bank.checked(link / "sample", bank.sha(b"edited"))

    def test_exclusive_publication(self):
        with tempfile.TemporaryDirectory() as name, bank.directory(Path(name)) as fd:
            files = {k: k.encode() for k in bank.FILES}
            self.assertEqual(bank.publish(fd, files), files)
            with self.assertRaises(ValueError):
                bank.publish(fd, dict.fromkeys(bank.FILES, b"overwrite"))
            self.assertEqual({k: bank.read_at(fd, k) for k in bank.FILES}, files)

    def test_output_symlink_refused_before_writing(self):
        with tempfile.TemporaryDirectory() as name, bank.directory(Path(name)) as fd:
            link = Path(name) / bank.FILES[-1]
            link.symlink_to("missing")
            with self.assertRaises(ValueError):
                bank.publish(fd, dict.fromkeys(bank.FILES, b"payload"))
            self.assertEqual(list(Path(name).iterdir()), [link])

    def test_holes_and_detail_rounding(self):
        points = {(-492, -380): [.125, .15], (-490, -380): [-.125, -.15]}
        floor, streets = bank.encode(points, dict.fromkeys(points))
        self.assertEqual(np.frombuffer(floor, "<i2")[:3].tolist(), [12, -32768, -12])
        self.assertEqual(streets["2"], [None, -4900000, -1200, -3800000])

    def test_route_cycle_and_gap(self):
        root, a, b = (3, 150), (4, 150), (5, 150)
        for old in ({root: None, a: b, b: a}, {root: None, b: root}):
            with self.assertRaises(ValueError):
                bank.parents_for(old, [], set(), old)

    def test_readback_tamper_even_with_rehashed_tree(self):
        route = [(121+i, 74) for i in range(7)]
        route.extend((128+min(i, 21), 74+i) for i in range(131))
        points = dict.fromkeys(route, [1., 1.])
        floor, streets = bank.encode(points, dict(zip(route, [None] + route[:-1])))
        ids = list(map(bank.index, route))
        placement = bank.sha(b"fixture")
        tree = dict(streets=streets, main_stair=ids[0], screened_ids=ids,
                    placement=placement, floor=bank.sha(floor))

        def fixture():
            data = bank.dump(tree)
            release = dict(placement=placement, floor=bank.sha(floor), street_tree=bank.sha(data),
                           grid={}, limitations={}, evidence={t: {"parents": {"max_m": 0}} for t in bank.TIERS})
            files = dict(zip(bank.FILES, [b"fixture", data, floor, bank.dump(release)]))
            files["SHA256SUMS"] = "".join(f"{bank.sha(files[k])}  {k}\n" for k in sorted(files)).encode()
            return files

        with patch.object(bank, "PLACEMENT", placement):
            files = fixture()
            bank.readback(files, points)
            files["floor.i16le"] = b"corrupt"
            with self.assertRaisesRegex(ValueError, "checksums"):
                bank.readback(files, points)
            streets[str(ids[2])][1] += 1
            with self.assertRaisesRegex(ValueError, "street floor"):
                bank.readback(fixture(), points)

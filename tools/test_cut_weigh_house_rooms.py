"""A house of a few triangles: which of them go into the groups that the game can hide."""

import hashlib
import json
from pathlib import Path
import struct
import sys
import tempfile
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import cut_weigh_house_rooms as rooms
from check_city_buildings import glb_triangles
from check_city_full_release import PLACEMENT, RC_REGISTER, glb_chunks

HOUSE_AT = (2.0, 30.0, -16.0)
SQUARE = ((0, 0), (0, 1), (1, 1), (1, 0))
# The twelve triangles of a solid's eight corners: bottom, top, four sides.
FACES = np.array([(0, 1, 2), (0, 2, 3), (4, 6, 5), (4, 7, 6), (0, 4, 1), (1, 4, 5),
                  (1, 5, 2), (2, 5, 6), (2, 6, 3), (3, 6, 7), (3, 7, 0), (0, 7, 4)])


def solid(low, high, outline=SQUARE):
    """The eight corners of an upright solid over `outline`, a share of the box each."""
    low, high = np.array(low, float), np.array(high, float)
    return [(low[0] + e * (high[0] - low[0]), up, low[2] + s * (high[2] - low[2]))
            for up in (low[1], high[1]) for e, s in outline]


def walking_model(**groups):
    """One mesh a group, eight corners a solid, as 3d_assets hands it over."""
    binary, views, accessors, meshes, nodes = b"", [], [], [], []
    for number, (name, solids) in enumerate(groups.items()):
        points = np.array(solids, "<f4").reshape(-1, 3)
        order = np.concatenate([FACES + 8 * index for index in range(len(solids))]).astype("<u4")
        for values, component, kind in ((points, 5126, "VEC3"), (order.reshape(-1, 1), 5125, "SCALAR")):
            views.append(dict(buffer=0, byteOffset=len(binary), byteLength=values.nbytes))
            binary += values.tobytes()
            accessors.append(dict(bufferView=len(views) - 1, componentType=component, type=kind,
                                  count=len(values)))
        meshes.append(dict(primitives=[dict(attributes={"POSITION": 2 * number}, indices=2 * number + 1)]))
        nodes.append(dict(name=name, mesh=number))
    return rooms.glb(dict(scene=0, scenes=[dict(nodes=list(range(len(nodes))))], nodes=nodes,
                          meshes=meshes, accessors=accessors, bufferViews=views,
                          buffers=[dict(byteLength=len(binary))]), binary)


def house_model(materials, node=None):
    """A part with one mesh: `materials` gives each material its triangles in city coordinates."""
    binary, views, accessors, primitives = b"", [], [], []

    def add(values, kind, component):
        nonlocal binary
        views.append(dict(buffer=0, byteOffset=len(binary), byteLength=values.nbytes))
        binary += values.tobytes() + b"\0" * (-values.nbytes % 4)
        accessors.append(dict(bufferView=len(views) - 1, componentType=component, type=kind,
                              count=len(values)))
        if kind == "VEC3":
            accessors[-1].update(min=values.min(0).tolist(), max=values.max(0).tolist())
        return len(accessors) - 1

    for number, triangles in enumerate(materials.values()):
        points = np.array(triangles, "<f4").reshape(-1, 3) - np.array(HOUSE_AT, "<f4")
        shades = np.arange(4 * len(points), dtype="u1").reshape(-1, 4)
        primitives.append(dict(material=number, indices=add(np.arange(len(points), dtype="<u2"), "SCALAR", 5123),
                               attributes=dict(POSITION=add(points, "VEC3", 5126),
                                               COLOR_0=add(shades, "VEC4", 5121))))
        accessors[-1]["normalized"] = True
    return rooms.glb(dict(scene=0, scenes=[dict(nodes=[0])], nodes=[dict(node or {}, mesh=0, name="house")],
                          meshes=[dict(name="house", primitives=primitives)],
                          materials=[dict(name=name) for name in materials],
                          accessors=accessors, bufferViews=views,
                          buffers=[dict(byteLength=len(binary))]), binary)


def upright(east, up, south, size=1.0):
    return [(east, up, south), (east + size, up, south), (east, up + size, south)]


def across(triangles):
    """The areas of `triangles` added up as arrows, east, up and south: a cut or a turn changes nothing."""
    return np.cross(triangles[:, 1] - triangles[:, 0], triangles[:, 2] - triangles[:, 0]).sum(0) / 2


# The hall lies behind the glass at south -9.2; a passage of the upper floor runs askew.
WALKING = walking_model(
    Floor=[solid((-32, 56.5, -39.2), (36, 57, -9.2)),
           solid((0, 97, -80), (10, 97.5, -70), ((0, 0), (0, .2), (1, 1), (1, .8)))],
    Ceiling=[solid((-32, 88, -39.2), (36, 88.4, -9.2)),
             solid((0, 105, -80), (10, 105.4, -70))],
    Wall=[solid((-33, 57, -39.2), (-32, 88, -9.2))])

# The great hall is round, 67.5 high, and walked as two crossed boxes about its middle.
CROSSED = [((-34.4, -123), (37.6, -93)), ((-13.4, -144), (16.6, -72))]
GREAT_HALL = walking_model(
    Floor=[solid((west, 56.5, north), (east, 57, south)) for (west, north), (east, south) in CROSSED],
    Ceiling=[solid((west, 124.5, north), (east, 124.9, south)) for (west, north), (east, south) in CROSSED])


class Rooms(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.city = Path(folder.name) / "city"
        self.walking = Path(folder.name) / "Walking.glb"
        self.walking.write_bytes(WALKING)

    def install(self, raw, part="weigh-house"):
        path = self.city / f"modules/detail/{part}.glb"
        for name in (path, self.city / PLACEMENT, self.city / RC_REGISTER):
            name.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(raw)
        row = dict(id=part, translation=HOUSE_AT, detail=dict(
            file=f"../modules/detail/{part}.glb", triangles=0, bytes=len(raw), sha256=hashlib.sha256(raw).hexdigest()))
        for name in (PLACEMENT, RC_REGISTER):
            (self.city / name).write_text(json.dumps(dict(parts=[row]), indent=2) + "\n")
        files = [PLACEMENT, RC_REGISTER, f"modules/detail/{part}.glb"]
        (self.city / "SHA256SUMS").write_text("".join(
            f"{hashlib.sha256((self.city / name).read_bytes()).hexdigest()}  {name}\n" for name in files))
        return path

    def grouped(self, triangles, material="Weigh House | Weathered rift", **options):
        """The triangles of each node after the tool, in city coordinates."""
        path = self.install(house_model({material: triangles}, **options))
        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        doc, _ = glb_chunks(path.read_bytes(), path.name)
        found = {}
        for number, node in enumerate(doc["nodes"]):
            alone = dict(doc, nodes=[n if i == number else {} for i, n in enumerate(doc["nodes"])])
            binary = glb_chunks(path.read_bytes(), path.name)[1]
            found[node["name"]] = glb_triangles(rooms.glb(alone, bytes(binary)), HOUSE_AT).tolist()
        return found

    def test_stone_in_the_hall_goes_behind_the_gate(self):
        stone, outside = upright(0, 60, -20), upright(0, 60, 5)
        found = self.grouped([stone, outside])
        self.assertEqual(found["house"], [list(map(list, outside))])
        self.assertEqual(found["house | behind the gate"], [list(map(list, stone))])

    def assert_cut_at_the_glass(self, found, faces):
        """Together the two groups hold all of `faces`, each on its side of the glass."""
        beside, beyond = (np.array(found[name]) for name in ("house", "house | behind the gate"))
        self.assertAlmostEqual(beside[:, :, 2].min(), -9.2, 4)
        self.assertAlmostEqual(beyond[:, :, 2].max(), -9.2, 4)
        for whole, *pieces in zip(across(np.array(faces, float)), across(beside), across(beyond)):
            self.assertAlmostEqual(whole, sum(pieces), 3)

    def test_what_runs_through_the_front_is_cut_at_the_glass(self):
        one_corner_in_the_hall = [(0, 60, -12), (0, 60, -5), (0, 61, -5)]
        two_corners_in_the_hall = [(5, 60, -12), (5, 60, -5), (5, 61, -12)]
        for turn in range(3):
            faces = [np.roll(face, turn, 0).tolist() for face in (one_corner_in_the_hall, two_corners_in_the_hall)]
            with self.subTest(turn):
                self.assert_cut_at_the_glass(self.grouped(faces), faces)

    def test_the_feet_of_the_fronts_columns_are_cut_but_not_the_backs_of_its_gates(self):
        foot = [(16, 57, -10.2), (16, 57, -3.8), (16, 60, -3.8)]
        self.assertIn("house | behind the gate", self.grouped([foot], "Weigh House | Front column-middle stone"))
        self.assertEqual(list(self.grouped([foot], "Weigh House | Front side-gate-middle metal")), ["house"])

    def test_what_only_touches_the_glass_is_not_cut(self):
        self.assertEqual(list(self.grouped([[(0, 60, -9.204), (0, 60, -5), (0, 61, -5)]])), ["house"])

    def test_what_crosses_the_glasss_plane_beside_the_hall_is_not_cut(self):
        self.assertEqual(list(self.grouped([[(50, 60, -12), (50, 60, -5), (50, 61, -5)]])), ["house"])

    def test_a_new_corner_has_the_colour_between_its_neighbours(self):
        middle = -9.2 * 2 + 5
        path = self.install(house_model({"Travertine": [[(0, 60, middle), (0, 60, -5), (0, 61, -5)]]}))
        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        doc, binary = glb_chunks(path.read_bytes(), path.name)
        beyond = doc["accessors"][doc["meshes"][1]["primitives"][0]["attributes"]["COLOR_0"]]
        start = doc["bufferViews"][beyond["bufferView"]]["byteOffset"]
        self.assertEqual(list(binary[start:start + 12]), [0, 1, 2, 3, 2, 3, 4, 5, 4, 5, 6, 7])

    def test_a_group_keeps_its_meshs_level_of_detail(self):
        path = self.install(house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]}))
        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        doc, _ = glb_chunks(path.read_bytes(), path.name)
        self.assertEqual([mesh["name"] for mesh in doc["meshes"]], ["house", "house"])

    def test_a_large_face_that_cuts_through_a_room_without_a_corner_in_it_is_found(self):
        slab = [(-200, 70, -300), (-200, 70, -20), (400, 70, -20)]
        self.assertIn("house | behind the gate", self.grouped([slab, upright(0, 60, 5)]))

    def test_the_upper_rooms_have_a_group_of_their_own(self):
        found = self.grouped([upright(5, 100, -75), upright(0, 60, 5)])
        self.assertEqual(sorted(found), ["house", "house | in the rooms"])

    def test_a_disc_that_hangs_high_in_the_great_hall_is_in_its_rooms(self):
        self.walking.write_bytes(GREAT_HALL)
        hanging, beyond_the_circle = upright(10, 105, -108, 4), upright(31, 105, -138, 4)
        found = self.grouped([hanging, beyond_the_circle])
        self.assertEqual(found["house | in the rooms"], [list(map(list, hanging))])
        self.assertEqual(found["house"], [list(map(list, beyond_the_circle))])

    def test_stone_beside_a_passage_that_runs_askew_stays(self):
        self.assertEqual(list(self.grouped([upright(8.5, 100, -79.5), upright(0, 60, 5)])), ["house"])

    def test_stone_in_the_wall_beside_a_room_stays(self):
        self.assertEqual(list(self.grouped([upright(-40, 60, -20), upright(0, 60, 5)])), ["house"])

    def test_the_front_and_its_glass_are_never_taken(self):
        for material in ("Weigh House | Front great-gate middle", "Weigh House | Hall glass",
                         "Meridian | Lit glass"):
            with self.subTest(material):
                self.assertEqual(list(self.grouped([upright(0, 60, -20)], material)), ["house"])

    def test_a_moved_corner_keeps_its_colour(self):
        path = self.install(house_model({"Travertine": [upright(0, 60, 5), upright(0, 60, -20)]}))
        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        doc, binary = glb_chunks(path.read_bytes(), path.name)
        moved = doc["meshes"][1]["primitives"][0]
        shades = doc["accessors"][moved["attributes"]["COLOR_0"]]
        view = doc["bufferViews"][shades["bufferView"]]
        self.assertTrue(shades["normalized"])
        self.assertEqual(list(binary[view["byteOffset"]:view["byteOffset"] + 12]), list(range(12, 24)))

    def test_a_turned_node_hands_its_turn_to_the_group(self):
        half_turn = dict(rotation=[0, 1, 0, 0])
        # Half a turn round the part's own middle: what the file holds at -a stands at a.
        east, up, south = HOUSE_AT
        turned = [(2 * east - e, u, 2 * south - s) for e, u, s in upright(0, 60, -20)]
        self.assertIn("house | behind the gate", self.grouped([turned, upright(300, 60, 5)], node=half_turn))

    def test_a_primitive_that_goes_whole_leaves_no_empty_one(self):
        path = self.install(house_model({"Travertine": [upright(0, 60, -20)], "Slate": [upright(0, 60, 5)]}))
        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        doc, _ = glb_chunks(path.read_bytes(), path.name)
        self.assertEqual([len(mesh["primitives"]) for mesh in doc["meshes"]], [1, 1])

    def test_the_stone_that_stays_is_not_written_twice(self):
        path = self.install(house_model({"Travertine": [upright(0, 60, 5), upright(0, 60, -20)]}))
        before = glb_chunks(path.read_bytes(), path.name)[0]["meshes"][0]["primitives"][0]["attributes"]
        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        after = glb_chunks(path.read_bytes(), path.name)[0]["meshes"][0]["primitives"][0]["attributes"]
        self.assertEqual(after, before)

    def test_the_books_count_the_triangles_of_a_cut(self):
        crossing, outside = [(0, 60, -12), (0, 60, -5), (0, 61, -5)], upright(0, 60, 5)
        self.install(house_model({"Travertine": [crossing, outside]}))
        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        for name in (PLACEMENT, RC_REGISTER):
            detail = json.loads((self.city / name).read_text())["parts"][0]["detail"]
            self.assertEqual(detail["triangles"], 3 + 1)

    def test_the_books_name_the_new_file(self):
        path = self.install(house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]}))
        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        raw = path.read_bytes()
        for name in (PLACEMENT, RC_REGISTER):
            detail = json.loads((self.city / name).read_text())["parts"][0]["detail"]
            self.assertEqual((detail["bytes"], detail["sha256"]), (len(raw), hashlib.sha256(raw).hexdigest()))
        placement = hashlib.sha256((self.city / PLACEMENT).read_bytes()).hexdigest()
        self.assertEqual(json.loads((self.city / RC_REGISTER).read_text())["placement_sha256"], placement)
        for line in (self.city / "SHA256SUMS").read_text().splitlines():
            digest, name = line.split("  ")
            self.assertEqual(digest, hashlib.sha256((self.city / name).read_bytes()).hexdigest(), name)

    def test_the_gardens_own_copy_of_a_part_is_grouped_and_names_the_new_city(self):
        model = house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]})
        self.install(model)
        gardens = self.city.with_name("gardens")
        own = self.plant(gardens, model)

        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])

        doc, _ = glb_chunks(own.read_bytes(), own.name)
        self.assertEqual([node["name"] for node in doc["nodes"]], ["house", "house | behind the gate"])
        new = hashlib.sha256((self.city / RC_REGISTER).read_bytes()).hexdigest()
        layout = json.loads((gardens / "garden-layout.json").read_text())
        self.assertEqual((layout["city"], layout["shadows"]["city"]), (new, new))
        row = json.loads((gardens / "subtractions.json").read_text())["detail"][0]
        grouped = hashlib.sha256(own.read_bytes()).hexdigest()
        self.assertEqual((row["original_sha256"], row["replacement_sha256"]), (grouped, grouped))
        for line in (gardens / "SHA256SUMS").read_text().splitlines():
            digest, name = line.split("  ")
            self.assertEqual(digest, hashlib.sha256((gardens / name).read_bytes()).hexdigest(), name)

    def plant(self, gardens, model):
        """Gardens that belong to the city and draw its house from a file of their own."""
        own = gardens / "replacements/detail/weigh-house.glb"
        own.parent.mkdir(parents=True)
        own.write_bytes(model)
        old = hashlib.sha256((self.city / RC_REGISTER).read_bytes()).hexdigest()
        (gardens / "garden-layout.json").write_text(json.dumps(dict(city=old, shadows=dict(city=old))))
        before = hashlib.sha256(model).hexdigest()
        (gardens / "subtractions.json").write_text(json.dumps(dict(detail=[dict(
            module="weigh-house", original_sha256=before, replacement_sha256=before)])))
        names = ["garden-layout.json", "subtractions.json", "replacements/detail/weigh-house.glb"]
        (gardens / "SHA256SUMS").write_text("".join(f"{'0' * 64}  {name}\n" for name in names))
        return own

    def test_the_greenhouse_names_the_new_city(self):
        self.install(house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]}))
        greenhouse = self.city.with_name("greenhouse")
        greenhouse.mkdir()
        old = hashlib.sha256((self.city / RC_REGISTER).read_bytes()).hexdigest()
        (greenhouse / "house.json").write_text(json.dumps(dict(city=old, model={})))
        (greenhouse / "SHA256SUMS").write_text(f"{'0' * 64}  house.json\n{'1' * 64}  level-1.glb\n")

        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])

        raw = (greenhouse / "house.json").read_bytes()
        self.assertEqual(json.loads(raw)["city"], hashlib.sha256((self.city / RC_REGISTER).read_bytes()).hexdigest())
        self.assertEqual((greenhouse / "SHA256SUMS").read_text(),
                         f"{hashlib.sha256(raw).hexdigest()}  house.json\n{'1' * 64}  level-1.glb\n")

    def test_another_citys_greenhouse_leaves_the_city_as_it_was(self):
        self.install(house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]}))
        greenhouse = self.city.with_name("greenhouse")
        greenhouse.mkdir()
        (greenhouse / "house.json").write_text(json.dumps(dict(city="0" * 64)))
        self.assert_refused_untouched(self.city, greenhouse, reason="another city")

    def test_a_linked_greenhouse_does_not_lead_the_tool_into_an_installed_city(self):
        self.install(house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]}))
        installed = self.city.parent / "aetherfall/release-x/greenhouse"
        installed.mkdir(parents=True)
        register = hashlib.sha256((self.city / RC_REGISTER).read_bytes()).hexdigest()
        (installed / "house.json").write_text(json.dumps(dict(city=register)))
        (installed / "SHA256SUMS").write_text(f"{'0' * 64}  house.json\n")
        self.city.with_name("greenhouse").symlink_to(installed)
        self.assert_refused_untouched(self.city, installed, reason="installed")

    def test_a_greenhouse_without_its_sums_is_refused_by_name(self):
        self.install(house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]}))
        greenhouse = self.city.with_name("greenhouse")
        greenhouse.mkdir()
        register = hashlib.sha256((self.city / RC_REGISTER).read_bytes()).hexdigest()
        (greenhouse / "house.json").write_text(json.dumps(dict(city=register)))
        self.assert_refused_untouched(self.city, greenhouse, reason="greenhouse: no SHA256SUMS")

    def assert_refused_untouched(self, *folders, reason):
        files = [path for folder in folders for path in folder.rglob("*") if path.is_file()]
        before = [path.read_bytes() for path in files]
        with self.assertRaisesRegex((ValueError, OSError), reason):
            rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        self.assertEqual([path.read_bytes() for path in files], before)

    def test_a_missing_garden_book_leaves_the_city_as_it_was(self):
        model = house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]})
        self.install(model)
        gardens = self.city.with_name("gardens")
        self.plant(gardens, model)
        (gardens / "subtractions.json").unlink()
        self.assert_refused_untouched(self.city, gardens, reason="subtractions")

    def test_a_linked_folder_does_not_lead_the_tool_into_an_installed_city(self):
        model = house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]})
        self.install(model)
        installed = self.city.parent / "aetherfall/release-x/gardens"
        self.plant(installed, model)
        self.city.with_name("gardens").symlink_to(installed)
        self.assert_refused_untouched(self.city, installed, reason="installed")

    def test_a_second_run_is_refused_and_changes_nothing(self):
        path = self.install(house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]}))
        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        once = path.read_bytes()
        with self.assertRaisesRegex(ValueError, "already"):
            rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        self.assertEqual(path.read_bytes(), once)

    def test_a_file_shared_with_another_city_is_not_written_through(self):
        path = self.install(house_model({"Travertine": [upright(0, 60, -20), upright(0, 60, 5)]}))
        other = self.city.parent / "sealed.glb"
        other.hardlink_to(path)
        before = other.read_bytes()
        rooms.main([str(self.city), str(self.walking), "--part", "weigh-house"])
        self.assertEqual(other.read_bytes(), before)
        self.assertNotEqual(path.read_bytes(), before)

    def test_an_installed_city_is_refused(self):
        installed = self.city.parent / "aetherfall/release-x/city"
        installed.mkdir(parents=True)
        with self.assertRaisesRegex(ValueError, "installed"):
            rooms.main([str(installed), str(self.walking)])


if __name__ == "__main__":
    unittest.main()

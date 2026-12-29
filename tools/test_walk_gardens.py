"""Small planted cities for the walking tiles."""

import hashlib
import json
from pathlib import Path
import struct
import sys
import tempfile
import unittest

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bake_walk_tiles as baker
from test_walk_water import slab
import walk_gardens
from walk_water import BODY_HEIGHT

# Round a square, in plan.
CORNERS = np.array([(-1, -1), (1, -1), (1, 1), (-1, 1)])
REGISTER = "release-2c4e6706/parts.json"


def tree_model(*pieces):
    """A plant's model of (west, north, wide, bottom, top) blocks."""
    corners = []
    for west, north, wide, bottom, top in pieces:
        for up in (bottom, top):
            corners += slab(west, west + wide, north, north + wide, up).reshape(-1, 3).tolist()
        a, b = (west, bottom, north), (west + wide, top, north + wide)
        corners += [a, (west, top, north), b, b, (west + wide, bottom, north + wide), a]
    points = np.asarray(corners, "<f4")
    order = np.arange(len(points), dtype="<u2")
    raw = points.tobytes() + order.tobytes()
    doc = dict(scene=0, scenes=[dict(nodes=[0])], nodes=[dict(mesh=0)], materials=[dict(name="near")],
               meshes=[dict(primitives=[dict(attributes=dict(POSITION=0), indices=1, material=0)])],
               buffers=[dict(byteLength=len(raw))],
               bufferViews=[dict(buffer=0, byteLength=points.nbytes),
                            dict(buffer=0, byteOffset=points.nbytes, byteLength=order.nbytes)],
               accessors=[dict(bufferView=0, count=len(points), componentType=5126, type="VEC3"),
                          dict(bufferView=1, count=len(order), componentType=5123, type="SCALAR")])
    return glb(doc, raw)


def glb(doc, binary):
    text = json.dumps(doc).encode()
    text += b" " * (-len(text) % 4)
    binary += bytes(-len(binary) % 4)
    return (struct.pack("<4sIII4s", b"glTF", 2, 28 + len(text) + len(binary), len(text), b"JSON") + text
            + struct.pack("<I4s", len(binary), b"BIN\0") + binary)


# A trunk 0.1 wide and a quarter off the root, wider at its foot, that ends at 0.2 of the tree, and leaves
# that hang round it down to the ground.
OLIVE = tree_model((0.2, -0.05, 0.1, 0, 0.2), (-0.1, -0.05, 0.3, 0, 0.03), (-0.5, -0.5, 1, 0.02, 1))


def plant(species="olive", east=10, south=12, yaw=0, height=6, wide=3, elevation=2):
    return dict(id=f"{species}-{east}", species=species, east=east, south=south, yaw=yaw, height=height,
                scale=dict(close=[wide, height]), elevation=dict(close=elevation))


def sign(folder):
    """Writes the sums of the gardens' files, as they are now."""
    files = sorted(path for path in folder.rglob("*") if path.is_file() and path.name != walk_gardens.SUMS)
    (folder / walk_gardens.SUMS).write_text("".join(
        f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.relative_to(folder)}\n" for path in files))


def planted(root, city, *plants, changes=(), register=None, flowering=()):
    """The gardens of `city`, with changes of (part, action, replacement's bytes)."""
    folder = root / "gardens"
    (folder / "species/close").mkdir(parents=True)
    (folder / "species/close/olive.glb").write_bytes(OLIVE)
    raw = (city / REGISTER).read_bytes()
    sums = {part["id"]: part["detail"]["sha256"] for part in json.loads(raw)["parts"]}
    entries = []
    for module, action, model in changes:
        entries.append(dict(module=module, action=action, original_sha256=sums[module]))
        if model is not None:
            (folder / f"{module}.glb").write_bytes(model)
            entries[-1] |= dict(replacement=f"{module}.glb", replacement_sha256=hashlib.sha256(model).hexdigest())
    layout = dict(city=register or hashlib.sha256(raw).hexdigest(), plants=plants)
    (folder / "garden-layout.json").write_text(json.dumps(layout))
    (folder / "subtractions.json").write_text(json.dumps(dict(detail=entries, distance=[])))
    (folder / "flowering.json").write_text(json.dumps(dict(keep=[dict(module=module, cover="") for module in flowering])))
    sign(folder)
    return folder


class WalkGardens(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)

    def city(self, *parts):
        from test_bake_walk_tiles import STONE, build_city
        return build_city(self.root, *((STONE, faces) for faces in (slab(0, 30, 0, 30, 2), *parts)))

    def bake(self, city, gardens):
        """The one cell of `city` and its index."""
        index = baker.bake(city, self.root / "tiles", gardens_folder=gardens)
        raw = (self.root / "tiles/0_0.solid").read_bytes()
        return baker.unpacked(raw, bytes.fromhex(index["register_sha256"]), (0, 0)), index

    def trunk(self, **more):
        return self.trunk_faces(**more).reshape(-1, 3)

    def trunk_faces(self, **more):
        cell, _ = self.bake(city := self.city(), planted(self.root, city, plant(**more)))
        # All but the ground.
        return cell[np.ptp(cell[:, :, 0], axis=1) < 20]

    def test_a_tree_stands_as_a_pillar_as_wide_as_its_trunk(self):
        corners = self.trunk()
        low, high = corners.min(0), corners.max(0)
        middle, half = (low + high) / 2, (high - low) / 2
        # The model's trunk stands at 0.25 east of the root, its corners 0.05 * sqrt(2) from its middle.
        np.testing.assert_allclose(middle[[0, 2]], [10 + 3 * 0.25, 12], atol=0.01)
        round_it = 3 * 0.05 * 2 ** 0.5 / np.cos(np.pi / walk_gardens.SIDES)
        np.testing.assert_allclose(half[[0, 2]], round_it, atol=0.01)
        np.testing.assert_allclose([low[1], high[1]], [2 - walk_gardens.ROOT, 2 + 6], atol=0.01)

    def test_a_tapering_trunk_is_measured_where_a_body_meets_it(self):
        foot, top = 0.15 * CORNERS, 0.05 * CORNERS
        side = [[(*foot[at], 0), (*foot[at - 1], 0), (*top[at], 0.2)] for at in range(4)]
        side += [[(*foot[at - 1], 0), (*top[at - 1], 0.2), (*top[at], 0.2)] for at in range(4)]
        crown = [(-0.5, -0.5, 0.3), (0.5, -0.5, 0.3), (0, 0.5, 1)]
        faces = np.float32(side + [crown])[:, :, [0, 2, 1]]

        outline = walk_gardens.outline_of(faces, "olive")

        # Between 0.05 and 0.1 of the tree it is widest at the lower end.
        half_wide = 0.15 - 0.1 * 0.05 / 0.2
        reach = half_wide * 2 ** 0.5 / np.cos(np.pi / walk_gardens.SIDES)
        np.testing.assert_allclose(np.linalg.norm(outline, axis=1), reach, atol=1e-5)

    def test_a_turned_tree_has_its_trunk_where_the_game_draws_it(self):
        # Bevy turns what lies east of the root to the north by a quarter.
        corners = self.trunk(yaw=np.pi / 2)
        np.testing.assert_allclose((corners.min(0) + corners.max(0))[[0, 2]] / 2, [10, 12 - 3 * 0.25], atol=0.01)

    def test_a_pillar_ends_over_every_body(self):
        self.assertAlmostEqual(self.trunk(height=40)[:, 1].max(), 2 + 2 * BODY_HEIGHT, delta=0.01)

    def test_a_pillar_is_shut_and_shows_its_outside(self):
        corners = self.trunk_faces()
        a, b, c = corners.astype(float).transpose(1, 0, 2)
        outward = np.cross(b - a, c - a)
        middle = (corners.min((0, 1)) + corners.max((0, 1))) / 2
        self.assertTrue(((outward * (corners.mean(1) - middle)).sum(1) > 0).all())
        self.assertEqual((np.ptp(corners[:, :, 1], axis=1) == 0).sum(), walk_gardens.SIDES - 2)

    def test_a_tall_plant_nobody_has_judged_is_refused(self):
        city = self.city()
        with self.assertRaisesRegex(ValueError, "stone-pine in TREES or WALKED_THROUGH"):
            self.bake(city, planted(self.root, city, plant("stone-pine", height=9)))

    def test_a_tree_without_a_close_model_is_refused_by_name(self):
        city = self.city()
        with self.assertRaisesRegex(ValueError, "olive-10: .*close model"):
            self.bake(city, planted(self.root, city, plant() | dict(scale=dict(close=None))))

    def test_other_plants_are_walked_through(self):
        city = self.city()
        cell, index = self.bake(city, planted(self.root, city, plant("dandelion", height=1), plant("pillar-vine-1")))
        self.assertEqual((len(cell), index["gardens"]["trees"]), (2, 0))

    def test_the_gardens_hide_a_part_and_put_another_in_its_place(self):
        from test_bake_walk_tiles import STONE, model
        old, new = slab(4, 6, 4, 6, 5), slab(20, 22, 20, 22, 6)
        city = self.city(old, old + np.float32([0, 1, 0]))
        changes = [("part-1", "omit", None), ("part-2", "replace", model(new, STONE))]
        cell, _ = self.bake(city, planted(self.root, city, changes=changes))
        self.assertEqual(sorted(cell[:, 0, 1].tolist()), [2, 2, 6, 6])

    def test_gardens_of_another_city_or_part_and_a_damaged_replacement_are_refused(self):
        from test_bake_walk_tiles import STONE, model
        city = self.city(slab(4, 6, 4, 6, 5))
        with self.assertRaisesRegex(ValueError, "another city"):
            self.bake(city, planted(self.root / "a", city, register="0" * 64))
        for name, spoil, said in (("b", dict(original_sha256="0" * 64), "another form"),
                                  ("c", dict(replacement_sha256="0" * 64), "another replacement"),
                                  ("d", dict(action="paint"), "unknown change")):
            gardens = planted(self.root / name, city, changes=[("part-1", "replace", model(slab(4, 6, 4, 6, 6), STONE))])
            changes = json.loads((gardens / "subtractions.json").read_text())
            changes["detail"][0] |= spoil
            (gardens / "subtractions.json").write_text(json.dumps(changes))
            sign(gardens)
            with self.assertRaisesRegex(ValueError, f"part-1: .*{said}"):
                self.bake(city, gardens)

    def test_a_file_that_was_changed_or_is_not_listed_is_refused(self):
        city = self.city()
        for name, spoil, said in (("a", lambda path: path.write_bytes(path.read_bytes() + b"\0"), "olive.glb: changed"),
                                  ("b", lambda path: (path.parents[2] / walk_gardens.SUMS).write_text(""), "does not name")):
            gardens = planted(self.root / name, city, plant())
            spoil(gardens / "species/close/olive.glb")
            with self.assertRaisesRegex(ValueError, said):
                self.bake(city, gardens)

    def test_a_change_to_a_part_that_the_city_has_not_is_refused(self):
        city = self.city()
        gardens = planted(self.root, city)
        entry = dict(module="part-9", action="omit", original_sha256="0" * 64)
        (gardens / "subtractions.json").write_text(json.dumps(dict(detail=[entry], distance=[])))
        sign(gardens)
        with self.assertRaisesRegex(ValueError, "the city has no part-9"):
            self.bake(city, gardens)

    def test_a_change_to_water_is_refused(self):
        from test_bake_walk_tiles import WATER, STONE, build_city, model
        pond, bed = (WATER, slab(5, 9, 5, 9, 3)), (STONE, slab(0, 30, 0, 30, 2))
        for name, parts, change in (("a", (bed, pond), ("part-1", "omit", None)),
                                    ("b", (bed, bed), ("part-1", "replace", model(pond[1], WATER)))):
            city = build_city(self.root / name, *parts)
            with self.assertRaisesRegex(ValueError, "the gardens change water"):
                self.bake(city, planted(self.root / name, city, changes=[change]))

    def test_a_part_with_a_flowering_cover_stays(self):
        old = slab(4, 6, 4, 6, 5)
        city = self.city(old)
        cell, _ = self.bake(city, planted(self.root, city, changes=[("part-1", "omit", None)], flowering=["part-1"]))
        self.assertEqual(len(cell), 2 + len(old))

    def test_a_tree_in_a_pond_does_not_end_its_rim(self):
        from test_bake_walk_tiles import WATER, STONE, build_city
        city = build_city(self.root, (STONE, slab(0, 30, 0, 30, 0)), (WATER, slab(5, 25, 5, 25, 3)))
        without = baker.bake(city, self.root / "without")["rim_triangles"]
        # Its lid covers more than one point of the rim's grid.
        gardens = planted(self.root, city, plant(elevation=0, wide=12))
        self.assertEqual(self.bake(city, gardens)[1]["rim_triangles"], without)

    def test_the_rooms_file_knows_the_gardens_too(self):
        from test_bake_walk_tiles import STONE, build_city, house, rooms_file
        hidden = slab(0, 2, -4, -2, 60)
        city = build_city(self.root, *house(), (STONE, hidden))
        gardens = planted(self.root, city, plant(east=-3, south=-2, elevation=57, height=5), changes=[("part-3", "omit", None)])
        index = baker.bake(city, self.root / "tiles", rooms_file(self.root), gardens)
        raw = (self.root / "tiles" / baker.ROOMS).read_bytes()
        rooms = baker.unpacked(raw, bytes.fromhex(index["register_sha256"]), baker.NO_CELL)
        self.assertEqual((rooms[:, :, 1].min(1) == 62).sum(), walk_gardens.SIDES - 2, "the pillar's lid")
        self.assertFalse((rooms[:, :, 1] == 60).all(1).any(), "the hidden part")

    def test_the_index_names_the_gardens(self):
        city = self.city()
        gardens = planted(self.root, city, plant(), plant(east=20))
        entry = self.bake(city, gardens)[1]["gardens"]
        sums = [hashlib.sha256((gardens / name).read_bytes()).hexdigest() for name in ("garden-layout.json", "subtractions.json", "SHA256SUMS")]
        self.assertEqual(entry, dict(layout_sha256=sums[0], subtractions_sha256=sums[1], sums_sha256=sums[2], trees=2))


if __name__ == "__main__":
    unittest.main()

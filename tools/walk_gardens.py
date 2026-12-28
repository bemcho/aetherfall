"""What the planted gardens change for a walking body, for bake_walk_tiles.py.

Where the gardens stand, the game hides some parts of the city and puts others in their place
(subtractions.json), and it plants the plants of garden-layout.json. Of those only the trunks of trees
stop a body: each is an upright pillar as wide as the tree's own trunk. Everything else is walked through.

Coordinates are the city's: east, up, south, 3 to a real metre.
"""

import hashlib
import json

import numpy as np
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

from bake_walk_solid import positions
from check_city_buildings import accessor, read_detail
from check_city_full_release import glb_chunks, require
from walk_water import BODY_HEIGHT, Water

LAYOUT = "garden-layout.json"
SUBTRACTIONS = "subtractions.json"
FLOWERING = "flowering.json"
SUMS = "SHA256SUMS"
TREES = ("cypress", "holm-oak", "holm-oak-wide", "olive", "roof-cypress-tub", "roof-olive")
# Taller than a body, and yet nothing to run into: bushes, and vines that hang on a pillar.
WALKED_THROUGH = ("dogrose", "elder", "pillar-vine-", "shrub-tall", "wormwood")
# Where a trunk is measured, in shares of the tree's height: over the flare of the root, under the boughs.
MEASURED = (0.05, 0.10)
SIDES = 8
# No body gets over a pillar of this height, and it reaches so far into sloping ground.
PILLAR = 2 * BODY_HEIGHT
ROOT = 1.0


class Gardens:
    """The gardens in `folder`, which have to be made for the city whose register has the sum `register`.

    A city that cut_weigh_house_rooms.py has been through has a register of its own: it needs the gardens
    that the same tool wrote beside it.
    """

    def __init__(self, folder, register):
        self.folder = folder
        self.sums = dict(reversed(line.split(maxsplit=1)) for line in (folder / SUMS).read_text().splitlines())
        layout = json.loads(self.read(LAYOUT))
        require(layout["city"] == register.hex(),
                f"{folder}: gardens of another city; take those that were made with this one")
        self.trees = trees_of(layout["plants"])
        self.changes = {change["module"]: change for change in json.loads(self.read(SUBTRACTIONS))["detail"]}
        self.flowering = {cover["module"] for cover in json.loads(self.read(FLOWERING))["keep"]}

    def read(self, name):
        """The file as it was delivered."""
        path = self.folder / name
        require(name in self.sums, f"{path}: {SUMS} does not name it")
        raw = path.read_bytes()
        require(hashlib.sha256(raw).hexdigest() == self.sums[name], f"{path}: changed after {SUMS} was written")
        return raw

    def check_parts(self, parts):
        """The game refuses all changes when one names a part that the city does not have."""
        unknown = sorted(self.changes.keys() - {part["id"] for part in parts})
        require(not unknown, f"{self.folder / SUBTRACTIONS}: the city has no {', '.join(unknown)}")

    def standing(self, city, part):
        """The bytes of what stands in the place of `part`, None for nothing."""
        original = read_detail(city, part)
        change = self.changes.get(part["id"])
        if change is None:
            return original
        require(change["original_sha256"] == part["detail"]["sha256"], "the gardens know another form of it")
        refuse_water(original, part["id"])
        if change["action"] == "omit":
            return original if part["id"] in self.flowering else None
        require(change["action"] == "replace", "unknown change by the gardens")
        replacement = self.read(change["replacement"])
        require(self.sums[change["replacement"]] == change["replacement_sha256"], "another replacement than the listed one")
        refuse_water(replacement, change["replacement"])
        return replacement

    def trunks(self):
        """The triangles of a pillar for every tree."""
        outlines = {species: self.outline(species) for species in sorted({tree["species"] for tree in self.trees})}
        pillars = [pillar(tree, outlines[tree["species"]]) for tree in self.trees]
        return np.concatenate(pillars) if pillars else np.empty((0, 3, 3), "<f4")

    def outline(self, species):
        """The trunk's corners in plan, in the model's own measure."""
        name = f"species/close/{species}.glb"
        doc, data = glb_chunks(self.read(name), name)
        primitives = [primitive for mesh in doc["meshes"] for primitive in mesh["primitives"]]
        faces = np.concatenate([positions(doc, data, primitive["attributes"]["POSITION"])[
            accessor(doc, data, primitive["indices"], False).reshape(-1, 3)] for primitive in primitives])
        return outline_of(faces, species)

    def entry(self):
        """What cells.json says of the gardens. Their sums name every file that was read."""
        return dict(layout_sha256=self.sums[LAYOUT], subtractions_sha256=self.sums[SUBTRACTIONS],
                    sums_sha256=hashlib.sha256((self.folder / SUMS).read_bytes()).hexdigest(), trees=len(self.trees))


def trees_of(plants):
    """The plants with a trunk that stops a body."""
    unnamed = {plant["species"] for plant in plants if plant["height"] > BODY_HEIGHT
               and plant["species"] not in TREES and not plant["species"].startswith(WALKED_THROUGH)}
    require(not unnamed, f"taller than a body: name {', '.join(sorted(unnamed))} in TREES or WALKED_THROUGH")
    trees = [plant for plant in plants if plant["species"] in TREES]
    for tree in trees:
        require(tree["scale"].get("close") and tree["elevation"].get("close") is not None,
                f"{tree['id']}: the {tree['species']} has no place for its close model")
    return trees


def refuse_water(raw, name):
    """walk_water.py reads the city as it is without its gardens."""
    materials = glb_chunks(raw, name)[0].get("materials", [])
    require(not any(map(Water().material, (material.get("name", "") for material in materials))),
            f"{name}: the gardens change water, and walk_water.py would lay its rim round the old water")


def rooted(faces):
    """The one connected piece of a tree that stands on the ground: the trunk, with or without its boughs."""
    corners, index = np.unique(faces.reshape(-1, 3).round(5), axis=0, return_inverse=True)
    a, b, c = index.reshape(-1, 3).T
    links = coo_matrix((np.ones(2 * len(a)), (np.r_[a, b], np.r_[b, c])), 2 * (len(corners),))
    piece = connected_components(links, directed=False)[1]
    return faces[piece[a] == piece[corners[:, 1].argmin()]]


def outline_of(faces, species):
    """Corners round the trunk of a tree of `faces` where it is widest between the two heights of MEASURED."""
    foot, top = faces[:, :, 1].min(), faces[:, :, 1].max()
    plan = between(rooted(faces), *(foot + np.array(MEASURED) * (top - foot)))[:, [0, 2]]
    require(len(plan), f"{species}: no trunk over its root")
    middle = (plan.min(0) + plan.max(0)) / 2
    # So wide that the sides, and not only the corners, lie outside the trunk.
    radius = np.linalg.norm(plan - middle, axis=1).max() / np.cos(np.pi / SIDES)
    turn = np.arange(SIDES) * 2 * np.pi / SIDES
    return middle + radius * np.stack([np.cos(turn), np.sin(turn)], 1)


def between(faces, low, high):
    """The corners of `faces` from height `low` to `high`, and the points where their edges cross either."""
    corners = faces.reshape(-1, 3)
    points = [corners[(corners[:, 1] >= low) & (corners[:, 1] <= high)]]
    start, end = faces.reshape(-1, 3), np.roll(faces, -1, axis=1).reshape(-1, 3)
    for height in (low, high):
        crosses = (start[:, 1] < height) != (end[:, 1] < height)
        a, b = start[crosses], end[crosses]
        points.append(a + (b - a) * ((height - a[:, 1]) / (b[:, 1] - a[:, 1]))[:, None])
    return np.concatenate(points)


def pillar(tree, outline):
    wide = tree["scale"]["close"][0]
    cos, sin = np.cos(tree["yaw"]), np.sin(tree["yaw"])
    # As Bevy turns about the upright axis.
    plan = wide * outline @ np.array([[cos, -sin], [sin, cos]]) + (tree["east"], tree["south"])
    foot = tree["elevation"]["close"]
    ring = lambda up: np.insert(plan, 1, up, axis=1)
    low, high = ring(foot - ROOT), ring(foot + min(tree["height"], PILLAR))
    after_low, after_high = np.roll(low, -1, 0), np.roll(high, -1, 0)
    lid = [high[[0, side + 1, side]] for side in range(1, SIDES - 1)]
    return np.concatenate([np.stack([low, after_high, after_low], 1), np.stack([low, high, after_high], 1), lid]).astype("<f4")

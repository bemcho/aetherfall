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

from bake_walk_solid import BakeError, positions
from check_city_buildings import accessor, read_detail
from check_city_full_release import glb_chunks, require
from walk_water import BODY_HEIGHT

LAYOUT = "garden-layout.json"
SUBTRACTIONS = "subtractions.json"
# A new species of tree has to be named here, or a body walks through it.
TREES = ("cypress", "holm-oak", "holm-oak-wide", "olive", "roof-cypress-tub", "roof-olive")
# Where a trunk is measured, in shares of the tree's height: over the flare of the root, under the boughs.
MEASURED = (0.05, 0.10)
SIDES = 8
# No body gets over a pillar of this height, and it reaches so far into sloping ground.
PILLAR = 2 * BODY_HEIGHT
ROOT = 1.0


class Gardens:
    """The gardens in `folder`, which have to be made for the city whose register has the sum `register`."""

    def __init__(self, folder, register):
        self.folder = folder
        self.sums = {}
        layout = self.read_json(LAYOUT)
        require(layout["city"] == register.hex(), "gardens of another city")
        self.trees = [plant for plant in layout["plants"] if plant["species"] in TREES]
        self.changes = {change["module"]: change for change in self.read_json(SUBTRACTIONS)["detail"]}

    def read_json(self, name):
        raw = (self.folder / name).read_bytes()
        self.sums[name] = hashlib.sha256(raw).hexdigest()
        return json.loads(raw)

    def standing(self, city, part):
        """The bytes of what stands in the place of `part`, None for nothing."""
        original = read_detail(city, part)
        change = self.changes.get(part["id"])
        if change is None:
            return original
        require(change["original_sha256"] == part["detail"]["sha256"], "the gardens know another form of it")
        if change["action"] == "omit":
            return None
        require(change["action"] == "replace", "unknown change by the gardens")
        raw = (self.folder / change["replacement"]).read_bytes()
        require(hashlib.sha256(raw).hexdigest() == change["replacement_sha256"], "damaged replacement")
        return raw

    def trunks(self):
        """The triangles of a pillar for every tree."""
        outlines = {species: self.outline(species) for species in sorted({tree["species"] for tree in self.trees})}
        pillars = [pillar(tree, outlines[tree["species"]]) for tree in self.trees]
        return np.concatenate(pillars) if pillars else np.empty((0, 3, 3), "<f4")

    def outline(self, species):
        """The trunk's corners in plan, in the model's own measure."""
        doc, data = glb_chunks((self.folder / f"species/close/{species}.glb").read_bytes(), species)
        primitives = [primitive for mesh in doc["meshes"] for primitive in mesh["primitives"]]
        faces = np.concatenate([positions(doc, data, primitive["attributes"]["POSITION"])[
            accessor(doc, data, primitive["indices"], False).reshape(-1, 3)] for primitive in primitives])
        return outline_of(rooted(faces), species)

    def entry(self):
        """What cells.json says of the gardens."""
        return dict(layout_sha256=self.sums[LAYOUT], subtractions_sha256=self.sums[SUBTRACTIONS], trees=len(self.trees))


def rooted(faces):
    """The one connected piece of a tree that stands on the ground: the trunk, with or without its boughs."""
    corners, index = np.unique(faces.reshape(-1, 3).round(5), axis=0, return_inverse=True)
    a, b, c = index.reshape(-1, 3).T
    links = coo_matrix((np.ones(2 * len(a)), (np.r_[a, b], np.r_[b, c])), 2 * (len(corners),))
    piece = connected_components(links, directed=False)[1]
    return faces[piece[a] == piece[corners[:, 1].argmin()]]


def outline_of(trunk, species):
    """Corners round the widest that the trunk is between the two heights of MEASURED."""
    up = trunk[:, :, 1]
    low, high = up.min() + np.array(MEASURED) * np.ptp(up)
    plan = trunk[(up.max(1) >= low) & (up.min(1) <= high)].reshape(-1, 3)[:, [0, 2]]
    if not len(plan):
        raise BakeError(f"{species}: no trunk over its root")
    middle = (plan.min(0) + plan.max(0)) / 2
    radius = np.linalg.norm(plan - middle, axis=1).max()
    turn = np.arange(SIDES) * 2 * np.pi / SIDES
    return middle + radius * np.stack([np.cos(turn), np.sin(turn)], 1)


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

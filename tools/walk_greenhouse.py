"""The greenhouse that a player builds on a Plot, as a walking body meets it, for bake_walk_tiles.py.

It belongs to no cell: the game puts it where it is built. Coordinates count from the middle of the
Plot: east, up from its ground, south, 3 to a real metre.
"""

import hashlib
import json

import numpy as np

from bake_walk_solid import Box, solid_faces
from check_city_full_release import glb_chunks, require

LIST = "house.json"
# High over every head, and under the glass of the roof: they would only make the file longer.
OVERHEAD = ("greenhouse-rib-", "greenhouse-end-rib-", "greenhouse-finial-", "greenhouse-lamp-")
# As wide as they look, the posts at the foot of the stair leave 2 real cm too little beside the
# front's middle column, and who comes in by the right opening does not get up.
LANTERN_POSTS = "greenhouse-stair-post-"
POST_WIDTH_SHARE = 0.5


class Panes:
    """Unlike in the city, the glass is solid: it is the house's wall."""

    def node(self, name):
        return not name.startswith((*OVERHEAD, LANTERN_POSTS))

    def material(self, _name):
        return True


class OnePiece(Panes):
    def __init__(self, piece):
        self.piece = piece

    def node(self, name):
        return name == self.piece


def list_sum(folder):
    """By this the game knows whether it is the house that it draws."""
    return hashlib.sha256((folder / LIST).read_bytes()).hexdigest()


def greenhouse_faces(folder, register):
    """The triangles of the greenhouse in `folder`, which has to be made for the city of `register`."""
    house = json.loads((folder / LIST).read_bytes())
    require(house["city"] == register.hex(),
            f"{folder}: greenhouse of another city; take the one that was made with this one")
    model = folder / house["model"]["file"]
    raw = model.read_bytes()
    require(hashlib.sha256(raw).hexdigest() == house["model"]["sha256"], f"{model}: damaged, it changed after {LIST} was written")
    names = [node.get("name", "") for node in glb_chunks(raw, "greenhouse")[0]["nodes"]]
    posts = [faces_of(raw, OnePiece(name)) for name in names if name.startswith(LANTERN_POSTS)]
    return np.concatenate([*faces_of(raw, Panes()), *(slimmed(np.concatenate(post)) for post in posts if post)])


def faces_of(raw, obstacles):
    everywhere = Box(np.full(3, -np.inf), np.full(3, np.inf))
    return list(solid_faces(raw, dict(id="greenhouse", translation=[0, 0, 0]), obstacles, everywhere))


def slimmed(post):
    """The upright `post` round the same middle and as high as before."""
    middle = (post.min((0, 1)) + post.max((0, 1))) / 2
    share = np.array([POST_WIDTH_SHARE, 1, POST_WIDTH_SHARE])
    return (middle + (post - middle) * share).astype(post.dtype)

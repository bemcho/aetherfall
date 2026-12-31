"""Fit the entrance's sill, reveals and indoor surfaces with the building's own stone."""

from collections import defaultdict
from dataclasses import dataclass
import re

import numpy as np

from .geometry import Primitive
from .survey import points_in


STONE = ("travertine", "limestone", "ashlar", "sandstone", "paving", "stone", "lime")
PAVING = ("paving", "floor", "travertine", "limestone", "ashlar", "stone")
TEXTURE_REPEAT_UNITS = 3.0
FITTED_HALF_WIDTH = 2.19


@dataclass(frozen=True)
class Room:
    """A union of rectangles in one indoor frame, with a continuous floor and ceiling."""

    id: str
    world: np.ndarray
    rectangles: tuple
    floor: float
    ceiling: float


def choose_material(model, preferences):
    materials = model.doc["materials"]
    for kind in preferences:
        for index, material in enumerate(materials):
            name = material.get("name", "").lower()
            color = material.get("pbrMetallicRoughness", {}).get("baseColorFactor", [1] * 4)
            if re.search(rf"\b{kind}\b", name) and color[3] == 1 and material.get("alphaMode", "OPAQUE") == "OPAQUE":
                return index
    raise ValueError(f"{model.path}: no existing opaque stone material")


def normalized(vector):
    return vector / np.linalg.norm(vector)


class Faces:
    """Textured quads with a winding that makes each walking or interior face visible."""

    def __init__(self):
        self.quads = defaultdict(list)

    def quad(self, material, corners, transform, reverse=False):
        points = points_in(np.asarray(corners, float), transform)
        if reverse:
            points = points[::-1]
        self.quads[material].append(points)

    def primitives(self, model, translation, openings):
        result = []
        for material, quads in self.quads.items():
            faces = np.array(quads)
            right = faces[:, 1] - faces[:, 0]
            to_end = faces[:, 3] - faces[:, 0]
            normal = np.array([normalized(vec) for vec in np.cross(right, to_end)])
            tangent = np.array([normalized(vec) for vec in right])
            # Use local metric UVs. Halving or clipping a face does not move its seams.
            up = np.cross(normal, tangent)
            uv = np.stack((np.einsum("fvi,fi->fv", faces, tangent),
                           np.einsum("fvi,fi->fv", faces, up)), -1) / TEXTURE_REPEAT_UNITS
            tangents = np.column_stack((tangent, np.ones(len(faces))))
            place = faces.reshape(-1, 3) - translation
            order = (np.arange(len(faces))[:, None, None] * 4 + [[0, 1, 2], [0, 2, 3]]).reshape(-1, 3)
            values = dict(POSITION=place.astype("<f4"), NORMAL=np.repeat(normal, 4, 0).astype("<f4"),
                          TEXCOORD_0=uv.reshape(-1, 2).astype("<f4"),
                          TANGENT=np.repeat(tangents, 4, 0).astype("<f4"))
            attrs = {}
            for name, value in values.items():
                like = {"componentType": 5126, "type": f"VEC{value.shape[1]}"}
                if name == "POSITION":
                    like.update(min=value.min(0).tolist(), max=value.max(0).tolist())
                attrs[name] = model.store(value, like, target=34962)
            source = dict(attributes=attrs, material=material)
            primitive = Primitive(source, order, values)
            for opening in openings:
                coordinates = points_in(primitive.positions.astype(float) + translation, np.linalg.inv(opening.door_world))
                part = primitive.box(order, coordinates, opening.low, opening.high)
                order = part.outside
            if len(order):
                result.append(model.keep(primitive, order))
        return result


def room_faces(room, wall, paving):
    faces = Faces()
    xs = sorted({x for x0, _, x1, _ in room.rectangles for x in (x0, x1)})
    zs = sorted({z for _, z0, _, z1 in room.rectangles for z in (z0, z1)})
    cells = set()
    for i, (x0, x1) in enumerate(zip(xs, xs[1:])):
        for j, (z0, z1) in enumerate(zip(zs, zs[1:])):
            x, z = (x0 + x1) / 2, (z0 + z1) / 2
            if any(a <= x <= b and c <= z <= d for a, c, b, d in room.rectangles):
                cells.add((i, j))
    y, top = room.floor, room.ceiling
    for i, j in sorted(cells):
        a, b = xs[i:i + 2]
        c, d = zs[j:j + 2]
        w = room.world
        faces.quad(paving, ((a, y, c), (a, y, d), (b, y, d), (b, y, c)), w)
        faces.quad(wall, ((a, top, c), (a, top, d), (b, top, d), (b, top, c)), w, reverse=True)
        if (i - 1, j) not in cells:
            faces.quad(wall, ((a, y, c), (a, top, c), (a, top, d), (a, y, d)), w)
        if (i + 1, j) not in cells:
            faces.quad(wall, ((b, y, c), (b, top, c), (b, top, d), (b, y, d)), w, reverse=True)
        if (i, j - 1) not in cells:
            faces.quad(wall, ((a, y, c), (b, y, c), (b, top, c), (a, top, c)), w)
        if (i, j + 1) not in cells:
            faces.quad(wall, ((a, y, d), (b, y, d), (b, top, d), (a, top, d)), w, reverse=True)
    return faces


def threshold_faces(entry, wall, paving):
    """Ramp top and its stone edges, ending flush at the floor inside."""
    faces = Faces()
    half = FITTED_HALF_WIDTH
    real = entry.door.world
    toe, ground = entry.floor_sections[0]
    faces.quad(wall, ((-half, ground - 0.45, toe), (half, ground - 0.45, toe),
                      (half, ground, toe), (-half, ground, toe)), real)
    for (z0, y0), (z1, y1) in zip(entry.floor_sections, entry.floor_sections[1:]):
        bottom = min(y0, y1) - 0.45
        faces.quad(paving, ((-half, y1, z1), (-half, y0, z0), (half, y0, z0), (half, y1, z1)), real)
        faces.quad(wall, ((-half, bottom, z1), (-half, y1, z1), (-half, y0, z0), (-half, bottom, z0)),
                   real, reverse=True)
        faces.quad(wall, ((half, bottom, z1), (half, y1, z1), (half, y0, z0), (half, bottom, z0)), real)
    return faces


def add_mesh(model, name, primitives):
    if not primitives:
        raise ValueError(f"{model.path}: no surfaces in {name}")
    scene = model.doc["scenes"][model.doc.get("scene", 0)]
    scene["nodes"].append(len(model.doc["nodes"]))
    model.doc["nodes"].append(dict(name=name, mesh=len(model.doc["meshes"])))
    model.doc["meshes"].append(dict(name=name, primitives=primitives))

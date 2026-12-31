"""Cut editable wall triangles in the registered door frame."""

from collections import Counter
from dataclasses import dataclass

import numpy as np

from .geometry import Editor
from .survey import box_corners, points_in


@dataclass(frozen=True)
class Volume:
    """A closed cut region in door coordinates."""

    door: str
    door_world: np.ndarray
    low: tuple
    high: tuple

    def __post_init__(self):
        if not np.all(np.asarray(self.low) < self.high):
            raise ValueError(f"{self.door}: empty cut volume")

    def into_mesh(self, mesh_world):
        return np.linalg.inv(self.door_world) @ mesh_world


def cut_primitive(model, source, volumes, mesh_world):
    vertex_box = model.doc["accessors"][source["attributes"]["POSITION"]]
    corners = box_corners(vertex_box["min"], vertex_box["max"])
    primitive = None
    changed = {}
    for volume in volumes:
        to_door = volume.into_mesh(mesh_world)
        p = points_in(corners, to_door)
        if (p.max(0) < volume.low).any() or (p.min(0) > volume.high).any():
            continue
        if primitive is None:
            primitive = model.primitive(source)
            order = primitive.order
        points = points_in(primitive.positions, to_door)
        split = primitive.box(order, points, volume.low, volume.high)
        if len(split.inside):
            changed[volume.door] = len(split.inside)
            order = split.outside
        if not len(order):
            break
    if not changed:
        return source, changed
    return model.keep(primitive, order) if len(order) else None, changed


def carve(model, translation, volumes):
    """Apply the same measured volumes to either LOD, retaining other node instances."""
    doc = model.doc
    copies = Counter(node["mesh"] for node in doc["nodes"] if "mesh" in node)
    removed = Counter()
    for index, node in enumerate(doc["nodes"]):
        if "mesh" not in node:
            continue
        mesh_index = node["mesh"]
        mesh = doc["meshes"][mesh_index]
        world = model.matrices[index].copy()
        world[:3, 3] += translation
        kept = []
        touched = False
        for source in mesh["primitives"]:
            primitive, lost = cut_primitive(model, source, volumes, world)
            touched |= bool(lost)
            removed.update(lost)
            if primitive is not None:
                kept.append(primitive)
        if not touched:
            continue
        if not kept:
            raise ValueError(f"{model.path}: cut would remove the entire {node['name']} mesh")
        if copies[mesh_index] == 1:
            mesh["primitives"] = kept
        else:
            doc["meshes"].append(dict(mesh, primitives=kept))
            node["mesh"] = len(doc["meshes"]) - 1
            copies[mesh_index] -= 1
    return dict(removed)


def carve_part(path, translation, volumes):
    model = Editor(path)
    changes = carve(model, translation, volumes)
    return model, changes

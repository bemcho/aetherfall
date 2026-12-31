"""Fit two independently hinged leaves to each approved great-door level."""

import numpy as np

from .geometry import Editor
from .survey import DOOR_NAME, points_in


# In unscaled door metres. The existing sculpt's slab ends at the chamfer around
# the bottom sill, jambs and lintel. The centre pass leaves the lock and astragal
# on the left leaf, including its little projecting handle.
PANEL_LOW = (-2.25, 0.785, -0.57)
PANEL_HIGH = (2.25, 9.705, 0.66)
MEETING_X = 0.15
HINGES = {"left": (-2.23, 0.79, 0.16), "right": (2.23, 0.79, 0.16)}
OPEN_DEGREES = {"left": 90, "right": -90}
LEAF_COLLISION_DEPTH = (-0.02, 0.49)


def partition(primitive):
    """Keep the original visible skin split over the static frame and two leaves."""
    split = primitive.box(primitive.order, primitive.positions.astype(float), PANEL_LOW, PANEL_HIGH)
    positions = primitive.positions.astype(float)
    leaves, _ = primitive.split(split.inside, positions[:, 0] - MEETING_X, positions)
    return {"frame": split.outside, "left": leaves.inside, "right": leaves.outside}


def neutral_area(positions, order):
    a, b, c = positions[order].astype(float).transpose(1, 0, 2)
    return np.linalg.norm(np.cross(b - a, c - a), axis=1).sum() * 0.5


def split_mesh(model, mesh_index, rear_materials):
    mesh = model.doc["meshes"][mesh_index]
    new_parts = {"frame": [], "left": [], "right": []}
    for source in mesh["primitives"]:
        part = model.primitive(source)
        input_area = neutral_area(part.positions, part.order)
        cuts = partition(part)
        total = sum(neutral_area(part.positions, order) for order in cuts.values())
        if not np.isclose(input_area, total, atol=1e-6, rtol=2e-7):
            raise ValueError(f"{model.path}: cutting {mesh['name']} changed its closed surface area")
        for side, order in cuts.items():
            if not len(order):
                continue
            result = model.keep(part, order, pivot=HINGES.get(side))
            if side != "frame":
                material = source["material"]
                if material not in rear_materials:
                    rear_materials[material] = len(model.doc["materials"])
                    model.doc["materials"].append(dict(model.doc["materials"][material], doubleSided=True))
                result["material"] = rear_materials[material]
            new_parts[side].append(result)
    if not all(new_parts.values()):
        raise ValueError(f"{model.path}: cutting {mesh['name']} made an empty leaf or frame")
    mesh["primitives"] = new_parts["frame"]
    leaves = {}
    for side in HINGES:
        leaves[side] = len(model.doc["meshes"])
        model.doc["meshes"].append(dict(mesh, primitives=new_parts[side]))
    return leaves


def split_doors(path):
    """Produce a GLB with the original closed poses and the new sibling leaf nodes."""
    model = Editor(path)
    doc = model.doc
    root = doc["scenes"][doc.get("scene", 0)]["nodes"]
    made = {}
    rear_materials = {}
    for index in tuple(root):
        frame = doc["nodes"][index]
        match = DOOR_NAME.fullmatch(frame.get("name", ""))
        if not match:
            continue
        level, door = match.groups()
        mesh_index = frame["mesh"]
        if mesh_index not in made:
            made[mesh_index] = split_mesh(model, mesh_index, rear_materials)
        for side, pivot in HINGES.items():
            leaf = dict(frame, name=f"door-{side}-{level}-{door}", mesh=made[mesh_index][side],
                        translation=points_in(np.asarray(pivot), model.matrices[index]).tolist())
            root.append(len(doc["nodes"]))
            doc["nodes"].append(leaf)
    if not made:
        raise ValueError(f"{path}: no great-door frame nodes")
    return model.bytes()


def leaf_collision():
    """Box bounds relative to each hinge, to be multiplied by the frame's scale."""
    spans = {"left": (PANEL_LOW[0], MEETING_X), "right": (MEETING_X, PANEL_HIGH[0])}
    result = {}
    for side, pivot in HINGES.items():
        left, right = spans[side]
        low = np.array((left, PANEL_LOW[1], LEAF_COLLISION_DEPTH[0]))
        high = np.array((right, PANEL_HIGH[1], LEAF_COLLISION_DEPTH[1]))
        result[side] = dict(pivot=list(pivot), degrees=OPEN_DEGREES[side], low=(low - pivot).tolist(),
                            high=(high - pivot).tolist())
    return result

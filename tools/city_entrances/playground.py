"""Move the closed R24 swing-seat fragments from the frame to the east hinge."""

import argparse
from collections import Counter
import json
from pathlib import Path

import numpy as np

from .build import Overlay
from .geometry import Editor, Primitive
from .survey import TIERS

SITES = ("04-P1-1", "11-P1-1", "13-P1-1")
LEVEL_COUNTS = {"near": 64, "middle": 28, "far": 6}
SEAT_LOW = (-1.05, -5.6, -0.7)
SEAT_HIGH = (1.05, -0.05, 0.8)
POSITION_TOLERANCE = 1e-6


def seat_mask(triangles):
    return ((triangles >= SEAT_LOW) & (triangles <= SEAT_HIGH)).all(axis=(1, 2))


def fragment_faces(frame, offset, expected):
    triangles = frame.positions[frame.order].astype(float) + offset
    mask = seat_mask(triangles)
    if mask.sum() != expected or mask.all():
        raise ValueError(f"expected {expected} seat fragments, found {mask.sum()}")
    # Weld the UV and normal seams for the geometry-only topology check.
    corners = np.around(triangles, 6)
    _, ids = np.unique(corners.reshape(-1, 3), axis=0, return_inverse=True)
    faces = ids.reshape(-1, 3)
    if np.intersect1d(faces[mask], faces[~mask]).size:
        raise ValueError("the seat shards share vertices with the retained frame")
    edges = Counter(tuple(sorted((u, v))) for a, b, c in faces[mask]
                    for u, v in ((a, b), (b, c), (c, a)))
    if any(count != 2 for count in edges.values()):
        raise ValueError("the selected seat shards have open edges")
    return mask


def swing_pair(model, level):
    indices = {node["name"]: i for i, node in enumerate(model.doc["nodes"])}
    references = {}
    offsets = []
    for site in SITES:
        frame, east = [indices[f"{site} | Swing | {part} | {level}"] for part in ("frame", "east")]
        offsets.append(np.linalg.inv(model.matrices[east]) @ model.matrices[frame])
        references[frame] = model.doc["nodes"][frame]["mesh"]
        references[east] = model.doc["nodes"][east]["mesh"]
    frame, east = (model.doc["nodes"][indices[f"{SITES[0]} | Swing | {part} | {level}"]]["mesh"]
                   for part in ("frame", "east"))
    actual = {i: node["mesh"] for i, node in enumerate(model.doc["nodes"])
              if node.get("mesh") in (frame, east)}
    if actual != references or list(references.values()) != [frame, east] * len(SITES):
        raise ValueError(f"{level}: unexpected sharing of east-seat and frame meshes")
    if any(not np.allclose(matrix[:3, :3], np.eye(3), atol=1e-10, rtol=0)
           or not np.allclose(matrix, offsets[0], atol=1e-10, rtol=0) for matrix in offsets):
        raise ValueError(f"{level}: the instances have different frame-to-hinge transforms")
    return frame, east, offsets[0][:3, 3]


def transfer(model, frame, east, offset, mask):
    """Move intact faces and retain the original seat primitive and material."""
    if frame.values.keys() != east.values.keys() or frame.source["material"] != east.source["material"]:
        raise ValueError("seat and frame use different vertex channels or materials")
    accessors = model.doc["accessors"]
    for field in frame.values:
        left, right = (accessors[part.source["attributes"][field]] for part in (frame, east))
        if any(left.get(key) != right.get(key) for key in ("componentType", "type", "normalized")):
            raise ValueError(f"incompatible vertex channel {field}")
    used, remapped = np.unique(frame.order[mask], return_inverse=True)
    vertices = {field: values[used] for field, values in frame.values.items()}
    vertices["POSITION"] = (vertices["POSITION"].astype(float) + offset).astype(frame.positions.dtype)
    combined = {field: np.concatenate((values, vertices[field])) for field, values in east.values.items()}
    order = np.concatenate((east.order, remapped.reshape(-1, 3) + len(east.positions)))
    return model.keep(frame, frame.order[~mask]), model.keep(Primitive(east.source, order, combined), order)


def primitives_at(model, frame, east):
    meshes = model.doc["meshes"]
    parts = [meshes[mesh]["primitives"] for mesh in (frame, east)]
    if any(len(part) != 1 for part in parts):
        raise ValueError("expected one primitive per swing part")
    return [model.primitive(part[0]) for part in parts]


def repair(path):
    model = Editor(path)
    for level, count in LEVEL_COUNTS.items():
        frame, east, offset = swing_pair(model, level)
        before_frame, before_east = primitives_at(model, frame, east)
        mask = fragment_faces(before_frame, offset, count)
        replacements = transfer(model, before_frame, before_east, offset, mask)
        for mesh, primitive in zip((frame, east), replacements):
            model.doc["meshes"][mesh]["primitives"] = [primitive]
    return model.bytes()


def compare_part(before, after, before_faces, after_faces, offset=None):
    if before.values.keys() != after.values.keys():
        raise ValueError("vertex channels changed")
    for field in before.values:
        original = before.values[field][before_faces]
        changed = after.values[field][after_faces]
        if field == "POSITION" and offset is not None:
            if not np.allclose(changed, original.astype(float) + offset, rtol=0, atol=POSITION_TOLERANCE):
                raise ValueError("the transferred vertices changed their resting position")
        elif not np.array_equal(original, changed):
            raise ValueError(f"the original {field} corners changed")


def verify(source, output):
    before, after = Editor(source), Editor(output)
    rewritten = {"accessors", "bufferViews", "buffers", "meshes"}
    if ({key: value for key, value in before.doc.items() if key not in rewritten}
            != {key: value for key, value in after.doc.items() if key not in rewritten}):
        raise ValueError("model nodes, materials, lights or scene changed")
    audited = {}
    revised = {}
    for level, count in LEVEL_COUNTS.items():
        frame, east, offset = swing_pair(before, level)
        first_frame, first_east = primitives_at(before, frame, east)
        last_frame, last_east = primitives_at(after, frame, east)
        mask = fragment_faces(first_frame, offset, count)
        if seat_mask(last_frame.positions[last_frame.order].astype(float) + offset).any():
            raise ValueError(f"{level}: a fixed fragment remains under the east hinge")
        original_count = len(first_east.order)
        compare_part(first_frame, last_frame, first_frame.order[~mask], last_frame.order)
        compare_part(first_east, last_east, first_east.order, last_east.order[:original_count])
        moved = last_east.positions[last_east.order[original_count:]]
        compare_part(first_frame, last_east, first_frame.order[mask], last_east.order[original_count:], offset)
        original = first_frame.positions[first_frame.order[mask]].astype(float) + offset
        # Chord length for a 30-degree turn around the swing's local X hinge.
        radius = np.linalg.norm(moved[:, :, 1:], axis=-1).min()
        displacement = 2 * radius * np.sin(np.deg2rad(15))
        if displacement < 2:
            raise ValueError(f"{level}: the shards do not travel with the seat")
        audited[level] = dict(triangles_per_site=count, sites=list(SITES),
                              max_rest_drift=float(np.abs(original - moved).max()),
                              minimum_travel_at_30_degrees=float(displacement))
        revised.update({frame: last_frame, east: last_east})
    for index, (old_mesh, new_mesh) in enumerate(zip(before.doc["meshes"], after.doc["meshes"], strict=True)):
        if dict(old_mesh, primitives=None) != dict(new_mesh, primitives=None):
            raise ValueError(f"mesh metadata changed at {index}")
        for first, last in zip(old_mesh["primitives"], new_mesh["primitives"], strict=True):
            keys = ("attributes", "indices")
            if ({k: v for k, v in first.items() if k not in keys}
                    != {k: v for k, v in last.items() if k not in keys}):
                raise ValueError(f"primitive metadata changed at {index}")
            if index not in revised:
                original, result = before.primitive(first), after.primitive(last)
                compare_part(original, result, original.order, result.order)
    return dict(levels=audited, untouched_meshes=len(before.doc["meshes"]) - len(revised),
                original_nodes=len(before.doc["nodes"]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("city", type=Path, help="installed city directory")
    parser.add_argument("output", type=Path, help="new private overlay directory")
    args = parser.parse_args()
    if args.output.exists() or args.city.resolve() in args.output.resolve().parents:
        parser.error("output must be new and outside the source city")
    output = Overlay(args.city, args.output)
    args.output.mkdir()
    evidence = {}
    for tier in TIERS:
        module = Path("modules") / tier / "people-places.glb"
        source = args.city / module
        output.write(source, repair(source))
        evidence[tier] = verify(source, args.output / "city" / module)
    output.put("changed_models.json", dict(files=output.models, readback=evidence))
    print(json.dumps(evidence, indent=2))


if __name__ == "__main__":
    main()

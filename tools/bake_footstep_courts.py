"""Write the two court footstep grids from an existing city and its walking cells.

    python3 tools/bake_footstep_courts.py ROOT assets/audio/footstep-courts.bin

ROOT contains city/ and walk/cells/. Each grid is 128 southward rows of 128
eastward little-endian i16s. Magnitude is height above the root in 1/128 city
units. Positive means turf, negative earth, zero no cue. Only sample at a
grounded foot whose support height agrees with the bin.
"""

import argparse
from pathlib import Path

import numpy as np

from bake_walk_solid import Obstacles, meshes, positions, registered_parts
from bake_walk_tiles import CELL, STEPS_PER_UNIT
from check_city_buildings import accessor, placed, read_detail
from check_city_full_release import glb_chunks, require
from check_walk_tiles import STEP, STEEPEST, read_index, triangles_of
from walk_clearance import have_room, pairs_near
from walk_links import BODY, POINT

COURTS = ((-3, 5), (2, 5))
SIDE = 128
MATERIALS = {"Court | Earth": -1} | {f"Court | Turf {i}": 1 for i in range(1, 6)}


def keys(faces):
    """Match the ordered corners on the same grid as bake_walk_tiles.packed."""
    return np.rint(faces * STEPS_PER_UNIT).astype("<i4").reshape(-1, 9)


def island_labels(city, part, tiles):
    """Only keep island triangles which really occur in the two solid files."""
    wanted = {row.tobytes() for faces in tiles for row in keys(faces)}
    doc, data = glb_chunks(read_detail(city, part), part["id"])
    solid = Obstacles(with_rooms=True)
    labels = {}
    for mesh, world in meshes(doc, part["translation"], solid):
        for primitive in mesh["primitives"]:
            name = doc["materials"][primitive["material"]].get("name", "") if "material" in primitive else ""
            if not solid.material(name):
                continue
            points = placed(positions(doc, data, primitive["attributes"]["POSITION"]), world).astype("<f4")
            if points[:, 2].max() < COURTS[0][1] * CELL or points[:, 2].min() > (COURTS[0][1] + 1) * CELL:
                continue
            if "indices" in primitive:
                order = accessor(doc, data, primitive["indices"], False).reshape(-1, 3)
                faces = points[order]
            else:
                faces = points.reshape(-1, 3, 3)
            label = MATERIALS.get(name, 0)
            for row in keys(faces):
                key = row.tobytes()
                if key in wanted:
                    labels[key] = label if labels.get(key, label) == label else 0
    return [np.array([labels.get(row.tobytes(), 0) for row in keys(faces)]) for faces in tiles]


def centres(cell):
    south, east = np.indices((SIDE, SIDE)).reshape(2, -1)
    x = cell[0] * CELL + (east + 0.5) * CELL / SIDE
    z = cell[1] * CELL + (south + 0.5) * CELL / SIDE
    return np.column_stack((x, np.zeros_like(x), z))


def hits(faces, labels, points):
    """Cast only at bin centres. Exact edge tests on the binary grid keep shared edges."""
    a, b, c = faces.transpose(1, 0, 2)
    normals = np.cross(b - a, c - a)
    lengths = np.linalg.norm(normals, axis=1)
    support = (lengths > 0) & (np.abs(normals[:, 1]) >= STEEPEST * lengths)
    faces, labels = faces[support], labels[support]
    for face, point in pairs_near(faces, points, POINT):
        a, b, c = faces[face].transpose(1, 0, 2)
        u, v, p = b - a, c - a, points[point] - a
        area = u[:, 0] * v[:, 2] - u[:, 2] * v[:, 0]
        s = p[:, 0] * v[:, 2] - p[:, 2] * v[:, 0]
        t = u[:, 0] * p[:, 2] - u[:, 2] * p[:, 0]
        inside = (s * area >= 0) & (t * area >= 0) & ((area - s - t) * area >= 0)
        up = a[:, 1] + (s * u[:, 1] + t * v[:, 1]) / area
        yield point[inside], up[inside], labels[face[inside]]


def cues(faces, labels, cell):
    points = centres(cell)
    result = np.zeros(len(points), dtype="<i2")
    records = list(hits(faces, labels, points))
    if not records:
        return result
    bins, up, kind = map(np.concatenate, zip(*records))
    order = np.lexsort((up, bins))
    bins, up, kind = bins[order], up[order], kind[order]
    # The upper contact wins within one step. Never break a material tie by face order.
    top = (np.diff(bins, append=-1) != 0) | (np.diff(up, append=np.inf) > STEP)
    level = np.rint(up * STEPS_PER_UNIT)
    # Count completed layers before each hit, so coincident hits share a group.
    group = np.cumsum(top) - top
    tied = (level == level[top][group]) & (kind != kind[top][group])
    ambiguous = np.bincount(group[tied], minlength=top.sum()) > 0
    bins, up, kind, level = (v[top] for v in (bins, up, kind, level))
    eligible = ~ambiguous & (kind != 0) & (level > 0) & (level <= 32767)
    candidates = np.flatnonzero(eligible)
    feet = points[bins[candidates]]
    feet[:, 1] = up[candidates]
    eligible[candidates] = have_room(faces, feet, BODY)
    # One stored height cannot describe two walkable court floors in the same column.
    single = np.bincount(bins[eligible], minlength=len(points)) == 1
    keep = eligible & single[bins]
    result[bins[keep]] = level[keep] * kind[keep]
    return result


def bake(root):
    city, folder = root / "city", root / "walk/cells"
    index, digest = read_index(city, folder)
    register, parts = registered_parts(city)
    require(register == digest and index["cell_units"] == CELL == 32
            and index["steps_per_unit"] == STEPS_PER_UNIT == 128, "unexpected walking grid")
    island, = [part for part in parts if part["id"] == "island"]
    entries = {(r["east"], r["south"]): r for r in index["cells"]}
    tiles = [triangles_of(folder, entries[cell], digest, cell) for cell in COURTS]
    kinds = island_labels(city, island, tiles)
    grids = []
    for cell, faces, labels in zip(COURTS, tiles, kinds):
        grid = cues(faces, labels, cell)
        grass, earth = (grid > 0).sum(), (grid < 0).sum()
        require(grass > 0 and earth > 0, f"{cell}: missing court material")
        print(f"{cell}: grass {grass}, earth {earth}, unknown {len(grid) - grass - earth}")
        grids.append(grid.tobytes())
    return b"".join(grids)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    args.out.write_bytes(bake(args.root))

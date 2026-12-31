"""Triangulate stone courses and cut fitted openings while retaining glTF attributes."""
import numpy as np


def box_faces(lower, upper):
    """Return twelve outward-facing triangles for a closed axis-aligned course."""
    lo, hi = np.asarray(lower, dtype=float), np.asarray(upper, dtype=float)
    if lo.shape != (3,) or hi.shape != (3,) or not np.isfinite([lo, hi]).all() or not (lo < hi).all():
        raise ValueError("A stone course needs finite increasing east, up and south bounds.")

    x0, y0, z0 = lo
    x1, y1, z1 = hi
    corners = np.array([
        [x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1],
        [x0, y1, z0], [x1, y1, z0], [x1, y1, z1], [x0, y1, z1],
    ])
    faces = [
        [0, 1, 2, 3], [4, 7, 6, 5],  # underside and top
        [0, 4, 5, 1], [3, 2, 6, 7],  # north and south
        [0, 3, 7, 4], [1, 5, 6, 2],  # west and east
    ]
    return np.array([corners[q][ids] for q in faces for ids in ([0, 1, 2], [0, 2, 3])])


def _split(polygon, axis, bound, sign):
    inside, outside = [], []
    for a, b in zip(polygon, np.roll(polygon, -1, axis=0), strict=True):
        da, db = sign * (a[axis] - bound), sign * (b[axis] - bound)
        if da >= 0:
            inside.append(a)
        if da <= 0:
            outside.append(a)
        if da*db < 0:
            point = a + (b-a) * (da/(da-db))
            point[axis] = bound
            inside.append(point)
            outside.append(point)
    return np.asarray(inside), np.asarray(outside)


def _outside(triangle, lo, hi):
    inside = triangle
    for axis in range(3):
        for bound, sign in ((lo[axis], 1), (hi[axis], -1)):
            if len(inside) < 3:
                return
            inside, outside = _split(inside, axis, bound, sign)
            for i in range(1, len(outside)-1):
                piece = outside[[0, i, i+1]]
                a, b, c = piece[:, :3]
                if np.linalg.norm(np.cross(b-a,c-a)) > 1e-8:
                    yield piece


def cut_box(attributes, lower, upper):
    """Clip inside a box in POSITION's frame, carrying UV, normals and colours."""
    lo, hi = np.asarray(lower, dtype=float), np.asarray(upper, dtype=float)
    if not (lo < hi).all():
        raise ValueError("The opening box must be nonempty.")
    keys = ["POSITION", *(k for k in attributes if k != "POSITION")]
    widths = np.cumsum([0, *(attributes[k].shape[-1] for k in keys)])
    points = np.concatenate([attributes[k] for k in keys], axis=2).astype(float)
    xyz = points[:, :, :3]
    touches = ((xyz.min(1) < hi) & (xyz.max(1) > lo)).all(1)
    if not touches.any():
        return {key: a.copy() for key, a in attributes.items()}

    def fragments():
        for i, t in enumerate(points):
            if touches[i]:
                yield from _outside(t, lo, hi)
            else:
                yield t

    out = np.asarray(list(fragments())).reshape(-1, 3, widths[-1])
    result = {}
    for i, key in enumerate(keys):
        values = out[:, :, widths[i]:widths[i+1]]
        dtype = attributes[key].dtype
        if key == "NORMAL":
            values = values / np.maximum(np.linalg.norm(values, axis=-1, keepdims=True), 1e-9)
        elif dtype.kind in "iu":
            values = np.rint(values)
        result[key] = values.astype(dtype)
    return result

"""Compare local stone fits between the walking grid's standing positions.

Use the same links in both scenes. Compare the returned heights and inspect
`before.clear & ~after.clear` for newly obstructed samples. A clear sample
checks solid ground and room for the body. Water and city-wide connectivity
are separate checks. Sampling cannot rule out an obstruction between probes.
"""
from typing import NamedTuple

import numpy as np

from check_walk_tiles import BODY_HEIGHT, RADIUS, STEP, STEEPEST, Floors, without_covered
from walk_clearance import Body, have_room, pairs_near
from walk_water import heights_at, supporting_faces

BODY = Body(RADIUS, STEP, BODY_HEIGHT)
POINT = Body(0., 0., 0.)


class Samples(NamedTuple):
    height: np.ndarray
    clear: np.ndarray


def support_heights(faces, points):
    """Find the uncovered floor nearest each probe's reference height within one step."""
    result = np.full(len(points), np.nan)
    slopes = supporting_faces(faces, STEEPEST)
    probes, heights = [], []
    for face, point in pairs_near(slopes, points, POINT):
        inside, up = heights_at(slopes[face], points[point][:, [0, 2]])
        probes.append(point[inside])
        heights.append(up[inside])
    if not probes:
        return result

    # Each probe is a separate column, including on paths that cross in plan.
    index = np.concatenate(probes)
    zeros = np.zeros(len(index))
    floors = without_covered(Floors(index, zeros, np.concatenate(heights), zeros))
    distance = np.abs(floors.up - points[floors.east, 1])
    order = np.lexsort((floors.up, distance, floors.east))
    first = order[np.flatnonzero(np.diff(floors.east[order], prepend=-1))]
    selected = first[distance[first] <= STEP]
    result[floors.east[selected]] = floors.up[selected]
    return result


def sample_links(faces, links, *, intervals=128):
    """Sample straight links given as pairs of (east, up, south) points in city units.

    Include the full solid mesh within a body radius of each path. The endpoint
    heights select the storey. Test the body at the actual floor under each
    sample. Each output row includes both ends. Missing support gives NaN and
    false. A typical one-column diagonal has probes less than 4 mm apart.
    """
    if not isinstance(intervals, (int, np.integer)) or intervals < 2:
        raise ValueError("use at least two intervals per link")
    faces = np.asarray(faces, dtype=float)
    if faces.ndim != 3 or faces.shape[1:] != (3, 3) or not np.isfinite(faces).all():
        raise ValueError("each triangle needs three finite positions")
    links = np.asarray(links, dtype=float)
    if links.ndim != 3 or links.shape[1:] != (2, 3) or not np.isfinite(links).all():
        raise ValueError("each link needs two finite positions")
    shape = (len(links), int(intervals) + 1)
    if not len(links):
        return Samples(np.empty(shape), np.empty(shape, dtype=bool))

    along = np.linspace(0., 1., shape[1])[None, :, None]
    points = ((1 - along) * links[:, :1] + along * links[:, 1:]).reshape(-1, 3)
    height = support_heights(faces, points)
    points[:, 1] = height
    supported = np.isfinite(height)
    clear = np.zeros(len(points), dtype=bool)
    clear[supported] = have_room(faces, points[supported], BODY)
    return Samples(height.reshape(shape), clear.reshape(shape))

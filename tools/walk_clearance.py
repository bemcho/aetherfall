"""Which places leave room for a body, measured to the stone itself, for check_walk_tiles.py.

A body is an upright cylinder over its feet, from the height of a step to its head. A triangle takes its
room when some point of it lies in the cylinder: nearer to the axis than the radius, over the step and
under the head. Stone that only touches the cylinder leaves room. The answer hangs on the stone alone, not
on how it is cut into triangles.

Seen from above, the point of a triangle between two heights that is nearest to the axis is the axis
itself, where it pierces the triangle there, or lies on the outline of that part: a piece of an edge, or
the cut through the triangle at one of the two heights.
"""

from typing import NamedTuple

import numpy as np

PAIRS_AT_ONCE = 200_000
EDGES = ((0, 1), (1, 2), (2, 0))


class Body(NamedTuple):
    radius: float
    # Over the feet: what lies lower is stepped over, what lies higher is over the head.
    step: float
    height: float


def have_room(faces, feet, body):
    """For each of `feet` (east, up, south) whether none of `faces` reaches into the body standing there."""
    free = np.ones(len(feet), bool)
    for face, foot in pairs_near(faces, feet, body):
        low, high = feet[foot, 1] + body.step, feet[foot, 1] + body.height
        heights = faces[face, :, 1]
        between = (heights.max(1) > low) & (heights.min(1) < high) & free[foot]
        face, foot = face[between], foot[between]
        away = distances(faces[face], feet[foot], low[between], high[between])
        free[foot[away < body.radius]] = False
    return free


def pairs_near(faces, feet, body):
    """The numbers of faces and feet whose plans come within a radius of each other's boxes, in portions."""
    order = np.argsort(feet[:, 0], kind="stable")
    east = feet[order, 0]
    low, high = faces.min(1) - body.radius, faces.max(1) + body.radius
    first = np.searchsorted(east, low[:, 0], "left")
    count = np.searchsorted(east, high[:, 0], "right") - first
    ends = np.cumsum(count)
    start = 0
    while start < len(faces):
        done = ends[start - 1] if start else 0
        stop = max(start + 1, int(np.searchsorted(ends, done + PAIRS_AT_ONCE, "right")))
        portion = count[start:stop]
        face = np.repeat(np.arange(start, stop), portion)
        within = np.arange(len(face)) - np.repeat(np.cumsum(portion) - portion, portion)
        foot = order[first[face] + within]
        south = feet[foot, 2]
        near = (south >= low[face, 2]) & (south <= high[face, 2])
        yield face[near], foot[near]
        start = stop


def distances(faces, feet, low, high):
    """Row by row the distance in plan from the foot to the part of the face from `low` to `high`; infinite
    where the face has no such part."""
    plan = faces[:, :, [0, 2]] - feet[:, None, [0, 2]]
    heights = faces[:, :, 1]
    away = np.where(pierced(plan, heights, low, high), 0.0, np.inf)
    for a, b in EDGES:
        away = np.minimum(away, to_edge(plan[:, a], plan[:, b], heights[:, a], heights[:, b], low, high))
    for height in (low, high):
        away = np.minimum(away, to_cut(plan, heights, height))
    return away


def pierced(plan, heights, low, high):
    """Whether the axis goes through the triangle between the two heights. An upright one has no inside."""
    shares = np.stack([cross(plan[:, b], plan[:, c]) for b, c in ((1, 2), (2, 0), (0, 1))], 1)
    area = shares.sum(1)
    level = area != 0
    shares = shares / np.where(level, area, 1)[:, None]
    at = (shares * heights).sum(1)
    return level & (shares >= 0).all(1) & (low <= at) & (at <= high)


def to_edge(start, end, start_height, end_height, low, high):
    """The distance to the part of an edge between the two heights."""
    rise = end_height - start_height
    slants = rise != 0
    slope = np.where(slants, rise, 1)
    at_low, at_high = (low - start_height) / slope, (high - start_height) / slope
    first = np.where(slants, np.clip(np.minimum(at_low, at_high), 0, None), 0)
    last = np.where(slants, np.clip(np.maximum(at_low, at_high), None, 1), 1)
    there = np.where(slants, first <= last, (low <= start_height) & (start_height <= high))
    along = end - start
    return np.where(there, to_segment(start + along * first[:, None], start + along * last[:, None]), np.inf)


def to_cut(plan, heights, height):
    """The distance to the line in which the triangle lies at this height. A level triangle has none: its
    edges tell all."""
    points, there = [], []
    for a, b in EDGES:
        rise = heights[:, b] - heights[:, a]
        lower, upper = np.minimum(heights[:, a], heights[:, b]), np.maximum(heights[:, a], heights[:, b])
        crosses = (rise != 0) & (lower <= height) & (height <= upper)
        share = np.where(crosses, (height - heights[:, a]) / np.where(crosses, rise, 1), 0)
        points.append(plan[:, a] + (plan[:, b] - plan[:, a]) * share[:, None])
        there.append(crosses)
    away = np.full(len(plan), np.inf)
    # A cut through a corner meets three edges: two of its three points are one.
    for a, b in EDGES:
        away = np.minimum(away, np.where(there[a] & there[b], to_segment(points[a], points[b]), np.inf))
    return away


def to_segment(start, end):
    """The distance from the origin of the plan."""
    along = end - start
    length = (along ** 2).sum(1)
    share = np.clip(-(start * along).sum(1) / np.where(length > 0, length, 1), 0, 1)
    return np.linalg.norm(start + along * share[:, None], axis=1)


def cross(a, b):
    return a[:, 0] * b[:, 1] - a[:, 1] * b[:, 0]

"""Fit an ordinary vestibule behind each surveyed great-door frame."""

from collections import defaultdict
from dataclasses import dataclass
import math

import numpy as np

from .carve import Volume
from .leaves import PANEL_HIGH
from .rooms import Room
from .survey import TIERS, Door, points_in


CITY_UNITS_PER_METRE = 3
SILL_TOP = 0.83
OUTER_SILL_NOSE = 1.38
CUT_HALF_WIDTH = 2.225
ROOM_HALF_WIDTH = 3.35
ROOM_CLEARANCE = 0.035
HALL_HALF_WIDTH = 1.7
ROOM_BACK = -7.0
ROOM_CEILING = 9.79
LOW_ROOMS = frozenset({"065", "068", "073", "074"})
ROOM_SILL_JOIN = -1.65
INSIDE_WAIT = -3.1
MIN_LANDING_SLOPE = -0.5
MAX_LANDING_SLOPE = 0.42

# These are fits to the measured architectural pockets. The shallow rotunda
# porch stops before its rear wall. The other short rooms stop before the vault,
# back face or machines that lie farther in.
BACK_DEPTH = {"020": -3.43, "056": -3.85, "057": -3.85, "058": -3.85, "059": -3.8,
              "060": -3.85, "061": -4.25, "062": -8.7, "065": -4.35, "068": -4.35,
              "073": -4.35, "074": -4.35, "075": -8.2, "076": -5.35}
PASSAGE_INNER_END = {"016": -3.22, "025": -4.22, "063": -4.4}
ADJOINING_WALLS = {"016": ("upper-court",)}
NO_EXTERIOR_BUILD = frozenset({"062", "073", "074", "075", "076"})
MEASURED_TOE = {"001": (1.50, 0.805), "022": (3.5, 0.39), "029": (2.5, 0.69),
                "049": (2.5, 0.284), "050": (1.32, 0.58), "054": (2.5, 0.281)}
SILL_LEVEL = {"025": 1.30}


@dataclass(frozen=True)
class Entry:
    door: Door
    front: float
    back: float
    floor: float
    sill: float
    floor_sections: tuple
    approach: tuple | None
    room_id: str
    carve: Volume
    liner_cut: Volume
    surroundings: tuple
    residuals: tuple

    def point(self, x, y, z):
        return points_in(np.array((x, y, z)), self.door.world).round(5).tolist()

    def manifest(self):
        world = self.door.world
        scale = self.door.scale
        rear_clear = self.back + 0.92 / scale
        inside = max(rear_clear, min(INSIDE_WAIT, self.front - 1.8))
        retreat = max(rear_clear, self.back + (inside - self.back) * 0.45)
        return dict(id=self.door.id, building=self.door.house, room=self.room_id,
                    origin=world[:3, 3].tolist(), scale=scale,
                    outward=(world[:3, 2] / scale).tolist(), right=(world[:3, 0] / scale).tolist(),
                    approach=self.point(*self.approach) if self.approach is not None else None,
                    threshold=self.point(0, self.sill, 0), inside=self.point(0, self.floor, inside),
                    rest=self.point(0, self.floor, retreat),
                    floor_path=[self.point(0, y, z) for z, y in self.floor_sections],
                    portal=dict(low=list(self.carve.low), high=list(self.carve.high)),
                    needs_exterior_work=list(self.residuals))


class Reading:
    """Coordinates captured by the same survey in each city tier."""

    def __init__(self, report, door):
        self.report = report
        self.door = door
        self.centre = report["side_probes"].index(0)
        self.heights = report["wall_height_probes"]
        self.profiles = {tier: report["tiers"][tier][door.id]["profiles"] for tier in TIERS}

    def floor_hits(self, tier, x, z, *, own=False):
        row = self.report["side_probes"].index(x)
        depth = self.report["floor_depth_probes"].index(z)
        return [
            h
            for profile in self.profiles[tier]
            if profile["solid"] and (not own or profile["part"] == self.door.house)
            for h in profile["floors"][row][depth]
        ]

    def wall_hits(self, tier, *, height_low=0, height_high=15):
        relevant = [i for i, h in enumerate(self.heights) if height_low <= h <= height_high]
        for profile in self.profiles[tier]:
            if profile["solid"]:
                yield profile["part"], [
                    z for row in profile["walls"][self.centre - 1:self.centre + 2]
                    for i in relevant for z in row[i]
                ]


def inside_floor(reading, back):
    probes = [z for z in (-2.0, -3.0, -4.5, -6.0) if z > back + 0.15]
    ground = (
        y for tier in TIERS for x in (-1.0, 0.0, 1.0)
        for z in probes for y in reading.floor_hits(tier, x, z, own=True) if y <= 1.6
    )
    return max(SILL_TOP, max(ground, default=SILL_TOP) + ROOM_CLEARANCE)


def approach_for(reading):
    """Find a shallow doorstep run supported by both city tiers at its far edge."""
    for z in (3.5, 5.0, 2.5):
        at = [[max((y for y in reading.floor_hits(tier, x, z) if y <= SILL_TOP + 0.65),
                   default=-math.inf) for x in (-2.0, -1.0, 0.0, 1.0, 2.0)]
              for tier in TIERS]
        if not all(math.isfinite(y) for samples in at for y in samples):
            continue
        y = max(at[0][2], at[1][2])
        slope = (SILL_TOP - y) / (z - OUTER_SILL_NOSE)
        spread = max(max(row) for row in at) - min(min(row) for row in at)
        if MIN_LANDING_SLOPE <= slope <= MAX_LANDING_SLOPE and spread <= 0.62:
            return z, y - 0.025
    return None


def outside_obstructors(reading):
    summary = defaultdict(list)
    for tier in TIERS:
        for part, depths in reading.wall_hits(tier, height_low=1.5, height_high=5.0):
            if part != reading.door.house:
                touches = [d for d in depths if 0.04 < d < 4.2]
                if touches:
                    summary[part].extend(touches)
    return sorted(summary)


def fit_entry(reading):
    door = reading.door
    key = door.id
    front = min(-0.38, door.source_wall / door.scale - 0.08)
    back = BACK_DEPTH.get(key, ROOM_BACK)
    sill = SILL_LEVEL.get(key, SILL_TOP)
    floor = max(inside_floor(reading, back), sill)
    inner_cut = max(back + 0.10, min(ROOM_SILL_JOIN, PASSAGE_INNER_END.get(key, ROOM_SILL_JOIN)))
    near_outside = [z for tier in TIERS for part, depths in reading.wall_hits(tier, height_low=1.0, height_high=9.0)
                    for z in depths if part == door.house and 0.04 < z < 3.4]
    front_cut = min(3.65, max(0.65, max(near_outside, default=0.55) + 0.12))
    carve = Volume(key, door.world, (-CUT_HALF_WIDTH, sill - 0.085, inner_cut),
                   (CUT_HALF_WIDTH, PANEL_HIGH[1] + 0.025, front_cut))
    liner_cut = Volume(key, door.world, (-CUT_HALF_WIDTH, sill - 0.085, inner_cut),
                       (CUT_HALF_WIDTH, PANEL_HIGH[1] + 0.025, front_cut))
    approach = MEASURED_TOE.get(key) if key in MEASURED_TOE else approach_for(reading)
    residuals = outside_obstructors(reading)
    if key in NO_EXTERIOR_BUILD or approach is None:
        residuals.append("no-local-exterior-landing")
        approach = None
    # Keep the inner ramp even when the external walk continues in another task.
    outside = approach if approach is not None else (0.25, sill)
    sections = [outside]
    if outside[0] > OUTER_SILL_NOSE:
        sections.append((OUTER_SILL_NOSE, sill))
    sections.extend(((0.11, sill), (inner_cut, floor)))
    surroundings = ADJOINING_WALLS.get(key, ())
    return Entry(door, front, back, floor, sill, tuple(sections),
                 (0.0, approach[1], approach[0]) if approach is not None else None,
                 door.house, carve, liner_cut, surroundings, tuple(residuals))


def rectangle(entry, world):
    points = np.array([(-ROOM_HALF_WIDTH, 0, entry.back), (ROOM_HALF_WIDTH, 0, entry.back),
                       (-ROOM_HALF_WIDTH, 0, entry.front), (ROOM_HALF_WIDTH, 0, entry.front)])
    coords = points_in(points, np.linalg.inv(world) @ entry.door.world)[:, (0, 2)]
    return (*coords.min(0).round(5), *coords.max(0).round(5))


def hall_centres(a, b):
    ax, az = (a[0] + a[2]) / 2, a[1] + 1.8
    bx, bz = (b[0] + b[2]) / 2, b[1] + 1.8
    return (ax, az), (bx, az), (bx, bz)


def hall_between(a, b):
    """Two orthogonal hall legs inside the shell connect different facades."""
    (ax, az), _, (bx, bz) = hall_centres(a, b)
    half = HALL_HALF_WIDTH
    # A corner overlap belongs to the single floor union and produces no seam wall.
    return (min(ax, bx) - half, az - half, max(ax, bx) + half, az + half), (
        bx - half, min(az, bz) - half, bx + half, max(az, bz) + half)


def fit_room(entries):
    first = entries[0]
    world = first.door.world
    rectangles = [rectangle(entry, world) for entry in entries]
    spans = list(rectangles)
    for a, b in zip(rectangles, rectangles[1:]):
        spans.extend(hall_between(a, b))
    top = 7.55 if first.door.id in LOW_ROOMS else ROOM_CEILING
    return Room(first.room_id, world, tuple(spans), max(entry.floor for entry in entries), top)


def enclosed_clearance(room):
    """Old internal pieces crossing the new room liner have to stop at the room walls."""
    for left, back, right, front in room.rectangles:
        yield Volume(room.id, room.world, (left - 0.02, room.floor + 0.009, back - 0.02),
                     (right + 0.02, room.ceiling - 0.015, front + 0.02))

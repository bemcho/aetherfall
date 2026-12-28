#!/usr/bin/env python3
"""Finds straight ways for the city's people in each area and writes them as streets.ron.

Run: python3 -B tools/find_city_ways.py CITY --furniture placements.csv > data/home/streets.ron

CITY is a folder with the city's `heights.bin`. Its gardens are read from `garden-layout.json` in
the folder `gardens` beside it, or in the one that `--gardens` names. The furniture is a table of
pieces with their middle in city units, their turn, and their width and depth in real metres.

AREAS below says which areas there are, how many people each has and the box its ways lie in. The
ways of the square before the Weigh House were laid by hand and are written as they stand.

A way is a straight run over whole map cells, east or south. Every cell of it has ground without a
step for WAY_CELLS to each side and nothing in the way. In the way are furniture, playgrounds and
each plant that reaches between a person's shin and the top of their head. Lower plants are walked
through, and a crown higher up is walked under. A plant counts as a circle as wide as its model, so
a round crown counts at all heights as wide as at its widest. The sheets of earth and moss of the
beds are not looked at: the layout says neither where they lie nor how high.

A run ends on another run or where a party has room to wait. From each longer stretch of open ground
one net of runs is begun and grown, each time by the longest run that joins it. The net that gives
the area's people the most places to wait is taken. The places are counted by the game's own rules
and named on standard error, with a warning where they are too few for the area's people.

What stands near the ways is written as circles, so that the game lets nobody wait there. The game
proves each area again and says what it carries.

Needs NumPy and about a minute. Errors end it with one line and exit code 2, before anything is
written.
"""

from __future__ import annotations

import argparse
import csv
import json
import math
import sys
from collections.abc import Iterable, Iterator
from dataclasses import dataclass, field, replace
from pathlib import Path

import numpy as np

# The city's walk map as crates/aetherfall/src/home/crowd/city.rs has it.
NORTH_WEST = (-492, -380)
COLUMNS = 985
MISSING = -32768
MAX_STEP_CM = 36
# City units for one real metre, as in data/home/city_scale.ron.
UNITS_PER_M = 3.0
# From a way's middle to its side: HALF_WIDTH_M in city.rs.
WAY_CELLS = 5
# `berth` in residents.ron: how far a party reaches that waits, and somebody alone, the room between
# two of them, how far past a way's end a place lies, and by how much the ground under it differs.
PARTY_REACH = 1.5 * UNITS_PER_M
ALONE_REACH = 0.506 * UNITS_PER_M
BETWEEN_PARTIES = 0.3 * UNITS_PER_M
ROW = 3.4 * UNITS_PER_M
LEVEL_CM = 60
# How far from a corner people turn off a way: berths.rs.
CLEAR_OF_A_CORNER = 2 * WAY_CELLS + 1
# The body of a plant is in the way between these heights over the ground.
SHIN = 0.3 * UNITS_PER_M
HEAD = 2.3 * UNITS_PER_M
# The shortest run or piece of one past a crossing, and how near two that lie side by side may be.
LEAST_RUN = 12
LEAST_APART = 20
MOST_RUNS = 5
ROUNDING = 1e-4
# A thing farther from every way than this can touch nobody who waits beside it.
WAITS_WITHIN = WAY_CELLS + 2 * PARTY_REACH + BETWEEN_PARTIES
# A long thing is written as a row of circles, each for no more than this much of its length.
LONGEST_PIECE = 3.0
CIRCLES_IN_A_LINE = 4

Cell = tuple[int, int]
Point = tuple[float, float]
Run = tuple[Cell, Cell]


class CannotFindWays(Exception):
    """The input cannot be used, or an area has no way."""


@dataclass(frozen=True)
class Area:
    name: str
    people: int
    # West, north, east and south sides of the box its ways lie in.
    box: tuple[int, int, int, int] | None = None
    # Runs laid by hand.
    laid: tuple[Run, ...] = ()


# The free square reaches from about east -54 to 60 and south 46 to 126. One run crosses it north to
# south and goes on up the great stair, two more cross it beside that one, and one joins the three
# across its south and ends a little past the eastern one. No run crosses the stair: a landing is too
# short for a party to wait on, though not for somebody alone. The stair's run ends where its foot's
# ramp is not yet under a waiting party.
SQUARE = Area(
    "the square",
    60,
    laid=(
        ((3, 50), (3, 295)),
        ((-32, 50), (-32, 111)),
        ((36, 50), (36, 111)),
        ((-32, 111), (47, 111)),
    ),
)
AREAS = (
    SQUARE,
    Area("the north-west field", 30, (-445, -330, -190, -181)),
    Area("the west field", 15, (-450, 30, -300, 170)),
    Area("the north-east terrace", 15, (226, -336, 405, -251)),
    Area("the court before the Cradle", 10, (137, -42, 345, 60)),
    Area("the terrace behind the Weigh House", 10, (-130, -262, 0, -215)),
    Area("the south-west water side", 10, (-215, 214, -110, 310)),
)


@dataclass(frozen=True)
class Circle:
    """Ground that something stands on, in city units."""

    east: float
    south: float
    radius: float

    def lies_in(self, other: Circle) -> bool:
        apart = math.hypot(other.east - self.east, other.south - self.south)
        return apart + self.radius <= other.radius

    def as_written(self) -> Circle:
        """In tenths, as streets.ron has it, and no smaller for it."""
        moved = math.hypot(0.05, 0.05)
        radius = math.ceil((self.radius + moved) * 10) / 10
        return Circle(round(self.east, 1), round(self.south, 1), radius)


@dataclass(frozen=True)
class Ground:
    """The walk map: one height in centimetres for each city unit east and south."""

    heights_cm: np.ndarray
    north_west: Cell = NORTH_WEST

    @staticmethod
    def read(path: Path) -> Ground:
        cells = np.frombuffer(path.read_bytes(), "<i2")
        if not cells.size or cells.size % COLUMNS:
            raise CannotFindWays(f"{path} has no whole rows of {COLUMNS} cells")
        return Ground(cells.reshape(-1, COLUMNS).astype(np.int32))

    def height_at(self, east: float, south: float) -> float | None:
        column = math.floor(east) - self.north_west[0]
        row = math.floor(south) - self.north_west[1]
        rows, columns = self.heights_cm.shape
        if not (0 <= row < rows and 0 <= column < columns):
            return None
        height = self.heights_cm[row, column]
        return None if height == MISSING else float(height) / 100.0


def furniture_circles(rows: list[dict[str, str]]) -> list[Circle]:
    """The ground under each piece of furniture, also where it is only reserved."""
    circles = []
    for row in rows:
        try:
            middle = float(row["east"]), float(row["south"])
            turn = float(row["yaw_rad"])
            width, depth = (float(row[key]) * UNITS_PER_M for key in ("width_m", "depth_m"))
        except (KeyError, TypeError, ValueError) as error:
            name = row.get("id", "without a name")
            fault = f"the piece of furniture {name} is not readable: {error}"
            raise CannotFindWays(fault) from error
        circles += rectangle_circles(middle, turn, width, depth)
    return circles


def rectangle_circles(
    middle: tuple[float, float], turn: float, width: float, depth: float
) -> list[Circle]:
    """Circles that cover a rectangle turned about its middle."""
    # Its width lies along the first of these when it is not the shorter side.
    along = (math.cos(turn), -math.sin(turn))
    if depth > width:
        width, depth = depth, width
        along = (math.sin(turn), math.cos(turn))
    pieces = max(1, math.ceil(width / max(depth, LONGEST_PIECE)))
    length = width / pieces
    offsets = ((piece + 0.5) * length - width / 2 for piece in range(pieces))
    radius = math.hypot(length, depth) / 2
    return [
        Circle(middle[0] + along[0] * offset, middle[1] + along[1] * offset, radius)
        for offset in offsets
    ]


def plant_circles(layout: dict, ground: Ground) -> list[Circle]:
    """The ground under each plant whose body is in a person's way."""
    circles = []
    for plant in layout["plants"]:
        if plant["species"].startswith("bed-"):
            continue
        height = ground.height_at(plant["east"], plant["south"])
        circle = plant_circle(plant, layout["species"][plant["species"]], height)
        if circle is not None:
            circles.append(circle)
    return circles


def plant_circle(plant: dict, species: dict, ground_height: float | None) -> Circle | None:
    """A plant's circle, or none where people walk through or under it.

    A plant beside the walk map, such as in a raised bed, is judged by its own foot.
    """
    model = species["detail"]
    wide, high = plant["scale"]["detail"]
    foot = plant["elevation"]["detail"]
    stands_on = foot if ground_height is None else ground_height
    lowest = foot + model["base"] * high - stands_on
    highest = lowest + model["height"] * high
    if highest <= SHIN or lowest >= HEAD:
        return None
    return Circle(plant["east"], plant["south"], model["radius"] * wide)


def nothing_within(keeps: float, ground: Ground, circles: list[Circle]) -> np.ndarray:
    """The cells that lie `keeps` or more from every circle."""
    free = np.ones(ground.heights_cm.shape, bool)
    rows, columns = free.shape
    for circle in circles:
        reach = circle.radius + keeps
        east = circle.east - ground.north_west[0]
        south = circle.south - ground.north_west[1]
        first_row = max(0, math.ceil(south - reach))
        last_row = min(rows - 1, math.floor(south + reach))
        first = max(0, math.ceil(east - reach))
        last = min(columns - 1, math.floor(east + reach))
        if first_row > last_row or first > last:
            continue
        down, across = np.ogrid[first_row : last_row + 1, first : last + 1]
        near = (across - east) ** 2 + (down - south) ** 2 < reach**2
        free[first_row : last_row + 1, first : last + 1] &= ~near
    return free


def any_within(faults: np.ndarray, rows: tuple[int, int], columns: tuple[int, int]) -> np.ndarray:
    """For each cell, whether a fault lies from the first to the last of these rows and columns
    counted from it. Beyond the map's edge all is a fault."""
    reach = WAY_CELLS + 1
    edged = np.pad(faults, reach, constant_values=True)
    # The faults north and west of each cell, so that four of these count any rectangle.
    sums = np.pad(edged.astype(np.int32).cumsum(0).cumsum(1), ((1, 0), (1, 0)))

    def corner(row: int, column: int) -> np.ndarray:
        height, width = faults.shape
        return sums[
            reach + row : reach + row + height,
            reach + column : reach + column + width,
        ]

    (north, south), (west, east) = rows, columns
    count = (
        corner(south + 1, east + 1)
        - corner(north, east + 1)
        - corner(south + 1, west)
        + corner(north, west)
    )
    return count > 0


def without_steps(ground: Ground, before: int, after: int) -> np.ndarray:
    """The cells with ground and without a step for `before` cells north and west of them and
    `after` cells south and east."""
    heights = ground.heights_cm
    has_ground = heights != MISSING
    faults = any_within(~has_ground, (-before, after), (-before, after))
    # Two cells that touch, the second one this far south and east of the first.
    for south, east in ((0, 1), (1, -1), (1, 0), (1, 1)):
        rows, columns = heights.shape
        first = np.s_[: rows - south, max(0, -east) : columns - max(0, east)]
        second = np.s_[south:, max(0, east) : columns + min(0, east)]
        steps = np.zeros(heights.shape, bool)
        steps[first] = (
            (np.abs(heights[first] - heights[second]) > MAX_STEP_CM)
            & has_ground[first]
            & has_ground[second]
        )
        faults |= any_within(
            steps, (-before, after - south), (-before - min(0, east), after - max(0, east))
        )
    return ~faults


def level_ground(ground: Ground, reach: int) -> np.ndarray:
    """The cells round whose north-west corner people stand level who reach `reach` cells to each
    side of it."""

    def widest(cells: np.ndarray) -> np.ndarray:
        for axis in (0, 1):
            edge = [(0, 0), (0, 0)]
            edge[axis] = (reach, reach - 1)
            padded = np.pad(cells, edge, mode="edge")
            cells = np.lib.stride_tricks.sliding_window_view(padded, 2 * reach, axis=axis)
            cells = cells.max(axis=-1)
        return cells

    heights = ground.heights_cm
    return widest(heights) + widest(-heights) <= LEVEL_CM


@dataclass(frozen=True)
class Line:
    """A run along one row or column. `along` is 0 where it leads east, 1 where it leads south."""

    along: int
    at: int
    start: int
    end: int

    @property
    def length(self) -> int:
        return self.end - self.start

    @property
    def ends(self) -> tuple[int, int]:
        return self.start, self.end

    def point(self, along: float, aside: float = 0) -> Point:
        """The point `along` its row or column and `aside` of it."""
        return (along, self.at + aside) if self.along == 0 else (self.at + aside, along)

    @property
    def run(self) -> Run:
        return self.point(self.start), self.point(self.end)

    def crosses(self, other: Line) -> bool:
        return (
            self.along != other.along
            and self.start <= other.at <= self.end
            and other.start <= self.at <= other.end
        )

    def distance_to(self, point: Point) -> float:
        along, aside = point if self.along == 0 else (point[1], point[0])
        past = max(self.start - along, 0, along - self.end)
        return math.hypot(past, aside - self.at)

    def pieces(self, net: list[Line]) -> list[Line]:
        """The line cut where the others of the net cross it."""
        cuts = sorted({*self.ends, *(other.at for other in net if other.crosses(self))})
        return [replace(self, start=start, end=end) for start, end in zip(cuts, cuts[1:])]


@dataclass(frozen=True)
class Place:
    """Where somebody waits: they turn off the way at `turn` and go straight to `at`."""

    turn: Point
    at: Point
    reach: float

    def distance_to(self, point: Point) -> float:
        """From the way in to the point. It is straight east or south."""
        off = (
            max(min(turn, at) - other, 0, other - max(turn, at))
            for turn, at, other in zip(self.turn, self.at, point)
        )
        return math.hypot(*off)

    def is_clear_of(self, other: Place) -> bool:
        reaches = self.reach + other.reach
        return (
            math.dist(self.at, other.at) >= reaches + BETWEEN_PARTIES
            and self.distance_to(other.at) >= reaches - ROUNDING
            and other.distance_to(self.at) >= reaches - ROUNDING
        )


def places_beside(line: Line, along: float, reach: float) -> list[Place]:
    """The places on both sides of the line, the northern or western one first."""
    side = WAY_CELLS + reach
    return [
        Place(line.point(along), line.point(along, aside), reach) for aside in (-side, side)
    ]


def places_at_end(line: Line, end: int) -> list[Place]:
    """Where the game tries to let a party wait at a dead end: past it, then beside it and beside
    the line a little before it, on the right hand first."""
    out = 1 if end == line.end else -1
    places = [Place(line.point(end), line.point(end + out * ROW), PARTY_REACH)]
    # Seen from the end the right hand is south of a line that leads east from it.
    right_is_first = (out == 1) == (line.along == 0)
    for back in (0, ROW):
        beside = places_beside(line, end - out * back, PARTY_REACH)
        places += beside if right_is_first else beside[::-1]
    return places


@dataclass(frozen=True)
class Footing:
    """Where people of one reach may be: `open` are the cells their way in may pass over, and
    `level` those round which they stand level."""

    open: np.ndarray
    level: np.ndarray


@dataclass(frozen=True)
class Site:
    """Where in the city ways and places may lie."""

    north_west: Cell
    # By reach: a party has a way's half width to each side of its way in, somebody alone only
    # their own reach.
    footings: dict[float, Footing]
    # The answers of `carried_at_end` so far. A line's length does not change them: no run is
    # shorter than the way back from its end to the farthest place.
    known: dict[tuple[int, int, int, bool], list[Place]] = field(default_factory=dict)

    @staticmethod
    def of(ground: Ground, circles: list[Circle]) -> Site:
        alone = math.ceil(ALONE_REACH)
        party_keeps = max(WAY_CELLS, PARTY_REACH + BETWEEN_PARTIES)
        footings = {
            PARTY_REACH: Footing(
                without_steps(ground, WAY_CELLS, WAY_CELLS)
                & nothing_within(party_keeps, ground, circles),
                level_ground(ground, math.ceil(PARTY_REACH)),
            ),
            ALONE_REACH: Footing(
                without_steps(ground, alone, alone - 1)
                & nothing_within(ALONE_REACH + BETWEEN_PARTIES, ground, circles),
                level_ground(ground, alone),
            ),
        }
        return Site(ground.north_west, footings)

    @property
    def open(self) -> np.ndarray:
        """The cells a way may pass over: it is as wide as a party's way in."""
        return self.footings[PARTY_REACH].open

    def carries(self, place: Place) -> bool:
        """Whether the ground carries people on their way in and level in their place."""
        footing = self.footings[place.reach]
        level = tuple(math.floor(part + 0.5) for part in place.at)
        return self._has(footing.level, level) and all(
            self._has(footing.open, cell) for cell in cells_between(place.turn, place.at)
        )

    def _has(self, cells: np.ndarray, cell: Cell) -> bool:
        column, row = cell[0] - self.north_west[0], cell[1] - self.north_west[1]
        rows, columns = cells.shape
        return 0 <= row < rows and 0 <= column < columns and bool(cells[row, column])

    def carried_at_end(self, line: Line, end: int) -> list[Place]:
        key = (line.along, line.at, end, end == line.end)
        if key not in self.known:
            self.known[key] = [place for place in places_at_end(line, end) if self.carries(place)]
        return self.known[key]

    def has_room_at(self, line: Line, end: int, net: list[Line]) -> bool:
        """Whether a party may wait at this end, off every way of the net."""
        return any(is_off_ways(place, net) for place in self.carried_at_end(line, end))


def cells_between(one: Point, other: Point) -> Iterator[Cell]:
    (west, east), (north, south) = (
        sorted((math.floor(a), math.floor(b))) for a, b in zip(one, other)
    )
    return ((x, z) for x in range(west, east + 1) for z in range(north, south + 1))


def is_off_ways(place: Place, net: list[Line]) -> bool:
    apart = WAY_CELLS + place.reach - ROUNDING
    return all(line.distance_to(place.at) >= apart for line in net)


def places_on(site: Site, net: list[Line]) -> tuple[int, int]:
    """How many places for parties and for people alone the game finds on the net, by its own order
    and rules in berths.rs. None at all when a dead end has no place left."""
    taken: list[Place] = []

    def take(places: list[Place]) -> int:
        before = len(taken)
        for place in places:
            is_free = is_off_ways(place, net) and all(place.is_clear_of(one) for one in taken)
            if is_free and site.carries(place):
                taken.append(place)
        return len(taken) - before

    lanes = [piece for line in in_order(net) for piece in line.pieces(net)]
    nodes = list(dict.fromkeys(cell for lane in lanes for cell in lane.run))
    dead = {node for node in nodes if sum(node in lane.run for lane in lanes) == 1}
    for node in (node for node in nodes if node in dead):
        lane = next(lane for lane in lanes if node in lane.run)
        if not take(site.carried_at_end(lane, lane.ends[lane.run.index(node)])):
            return 0, 0
    counts = []
    for reach in (PARTY_REACH, ALONE_REACH):
        before = len(taken)
        for lane in lanes:
            turns = range(lane.start + CLEAR_OF_A_CORNER, lane.end - CLEAR_OF_A_CORNER + 1)
            # The game goes along a lane from the end that is not a dead one.
            is_reversed = lane.run[0] in dead
            for along in reversed(turns) if is_reversed else turns:
                places = places_beside(lane, along, reach)
                is_left_first = is_reversed == (lane.along == 0)
                take(places[::-1] if is_left_first else places)
        counts.append(len(taken) - before)
        if reach == PARTY_REACH:
            counts[0] = len(taken)
    return counts[0], counts[1]


def in_order(net: list[Line]) -> list[Line]:
    return sorted(net, key=lambda line: line.run)


def stretches_in(site: Site, area: Area) -> list[Line]:
    """Every stretch of open cells in the area's box that is long enough for a run."""
    west, north, east, south = area.box
    column, row = site.north_west
    cells = site.open[north - row : south - row + 1, west - column : east - column + 1]
    ways = ((cells, north, west), (cells.T, west, north))
    return [
        Line(along, first_at + index, first + start, first + end)
        for along, (lines, first_at, first) in enumerate(ways)
        for index, line in enumerate(lines)
        for start, end in open_stretches(line)
        if end - start >= LEAST_RUN
    ]


def open_stretches(line: np.ndarray) -> list[tuple[int, int]]:
    """The first and last index of each unbroken stretch."""
    edges = np.flatnonzero(np.diff(np.concatenate(([False], line, [False])).astype(np.int8)))
    return [(int(start), int(end) - 1) for start, end in zip(edges[::2], edges[1::2])]


def longest_run(site: Site, stretch: Line, net: list[Line]) -> Line | None:
    """The longest run in the stretch that joins the net, or none. Each of its ends lies on a way of
    the net or has room for a party that waits, and it takes no room from the others."""
    crossed = {line.at for line in net if stretch.crosses(line)}
    if net and not crossed:
        return None

    def can_end(end: int, line: Line) -> bool:
        return end in crossed or site.has_room_at(line, end, net)

    first, last, least = stretch.start, stretch.end, LEAST_RUN
    starts = [
        start
        for start in range(first, last - least + 1)
        if can_end(start, Line(stretch.along, stretch.at, start, last))
    ]
    ends = [
        end
        for end in range(first + least, last + 1)
        if can_end(end, Line(stretch.along, stretch.at, first, end))
    ]
    lines = [
        Line(stretch.along, stretch.at, start, end)
        for start in starts
        for end in ends
        if end - start >= least
    ]
    lines.sort(key=lambda line: (-line.length, line.start))
    fitting = (line for line in lines if joins(line, net) and leaves_room(site, [*net, line]))
    return next(fitting, None)


def joins(line: Line, net: list[Line]) -> bool:
    """Whether the line meets the net, and each way it meets at an end of one of the two or well
    away from it, and has a waiting party's room to every way beside it."""
    if net and not any(line.crosses(other) for other in net):
        return False
    return all(
        meets_well(line, other) if line.crosses(other) else is_apart(line, other) for other in net
    )


def meets_well(line: Line, other: Line) -> bool:
    def is_well_within(at: int, ends: tuple[int, int]) -> bool:
        nearest = min(abs(at - end) for end in ends)
        return nearest == 0 or nearest >= LEAST_RUN

    return is_well_within(other.at, line.ends) and is_well_within(line.at, other.ends)


def is_apart(line: Line, other: Line) -> bool:
    if line.along != other.along:
        return min(other.distance_to(end) for end in line.run) >= LEAST_RUN and (
            min(line.distance_to(end) for end in other.run) >= LEAST_RUN
        )
    overlap = min(line.end, other.end) - max(line.start, other.start)
    return overlap < -LEAST_RUN or abs(line.at - other.at) >= LEAST_APART


def leaves_room(site: Site, net: list[Line]) -> bool:
    """Whether a party may wait at every end of the net that lies on no other way."""
    return all(
        site.has_room_at(line, end, net)
        for line in net
        for end in line.ends
        if not any(other.crosses(line) and other.at == end for other in net)
    )


def net_in(site: Site, area: Area) -> list[Line]:
    """The best net of those that begin with the longest run of a stretch at least a third as long
    as the longest one: with two parties' places for every three people, as far as there are so
    many, and then with the most places of both sizes."""
    stretches = sorted(stretches_in(site, area), key=lambda line: -line.length)
    firsts = [line for line in stretches if line.length * 3 >= stretches[0].length]
    nets = [net for first in firsts for net in growing_nets(site, stretches, first)]

    def worth(net: list[Line]) -> tuple[int, int]:
        for_parties, for_alone = places_on(site, net)
        return min(for_parties, area.people * 2 // 3), for_parties + for_alone

    return max(nets, key=worth, default=[])


def growing_nets(site: Site, stretches: list[Line], first: Line) -> Iterator[list[Line]]:
    """The longest run of the first stretch, then that net with the longest one that joins it, and
    so on."""
    run = longest_run(site, first, [])
    net: list[Line] = []
    while run is not None:
        net = [*net, run]
        yield net
        run = None if len(net) == MOST_RUNS else longest_joining(site, stretches, net)


def longest_joining(site: Site, stretches: list[Line], net: list[Line]) -> Line | None:
    """The longest run in the stretches, longest first, that joins the net."""
    best = None
    for stretch in stretches:
        if best is not None and stretch.length <= best.length:
            break
        run = longest_run(site, stretch, net)
        if run is not None and (best is None or run.length > best.length):
            best = run
    return best


def circles_near(circles: list[Circle], runs: list[Run]) -> list[Circle]:
    """The circles that somebody who waits beside or past the end of a run could touch."""
    return [
        circle
        for circle in circles
        if any(distance_to(run, circle) < WAITS_WITHIN + circle.radius for run in runs)
    ]


def distance_to(run: Run, circle: Circle) -> float:
    """From the circle's middle to the run drawn out to where parties wait past its ends."""
    (west, north), (east, south) = run
    along_east = ROW - WAY_CELLS if north == south else 0
    along_south = ROW - WAY_CELLS if west == east else 0
    off_east = max(west - along_east - circle.east, 0, circle.east - east - along_east)
    off_south = max(north - along_south - circle.south, 0, circle.south - south - along_south)
    return math.hypot(off_east, off_south)


def without_covered(circles: list[Circle]) -> list[Circle]:
    """The circles, largest first, that lie in no larger one."""
    kept: list[Circle] = []
    for circle in sorted(circles, key=lambda one: (-one.radius, one.east, one.south)):
        if not any(circle.lies_in(one) for one in kept):
            kept.append(circle)
    return kept


@dataclass(frozen=True)
class AreaWays:
    area: Area
    runs: list[Run]
    in_the_way: list[Circle]
    # For parties and for people alone; not counted for ways laid by hand.
    places: tuple[int, int] | None


def find_ways(ground: Ground, circles: list[Circle], areas: tuple[Area, ...]) -> list[AreaWays]:
    circles = [circle.as_written() for circle in circles]
    site = Site.of(ground, circles)
    found = []
    for area in areas:
        if area.laid:
            found.append(AreaWays(area, list(area.laid), [], None))
            continue
        net = net_in(site, area)
        places = places_on(site, net)
        if places == (0, 0):
            raise CannotFindWays(f"{area.name} has no room for a way")
        runs = [line.run for line in in_order(net)]
        found.append(AreaWays(area, runs, without_covered(circles_near(circles, runs)), places))
    return found


HEADER = """\
// Where the city's people walk: its areas, how many people each has and the ways they walk there.
// Written by tools/find_city_ways.py, which says how it finds them. Change its areas and run it
// again; an edit by hand is lost.
//
// The runs are straight, east or south, over whole cells of the city's walk map, in city units.
// Where two cross, people turn. The people of an area stay in it. `in_the_way` are the circles
// (east, south, radius) of furniture and plants near the ways, where nobody waits.
//
// The game proves each area by itself on the installed city. One that is not carried stays empty,
// and the log names it. The first area is the great stair's, and its people are numbered first:
// what follows it moves none of them.
"""


def streets_ron(found: list[AreaWays]) -> str:
    lines = [HEADER + "(", "    areas: ["]
    for ways in found:
        lines += ["        (", f'            name: "{ways.area.name}",']
        lines += [f"            people: {ways.area.people},", "            runs: ["]
        for (west, north), (east, south) in ways.runs:
            lines.append(f"                (({west}, {north}), ({east}, {south})),")
        lines.append("            ],")
        if ways.in_the_way:
            lines.append("            in_the_way: [")
            circles = [
                f"({circle.east:.1f}, {circle.south:.1f}, {circle.radius:.1f}),"
                for circle in ways.in_the_way
            ]
            for first in range(0, len(circles), CIRCLES_IN_A_LINE):
                in_line = circles[first : first + CIRCLES_IN_A_LINE]
                lines.append("                " + " ".join(in_line))
            lines.append("            ],")
        lines.append("        ),")
    return "\n".join([*lines, "    ],", ")", ""])


def read_layout(path: Path) -> dict:
    with path.open(encoding="utf-8") as file:
        layout = json.load(file)
    if not isinstance(layout, dict) or not {"plants", "species"} <= layout.keys():
        raise CannotFindWays(f"{path} lists no plants")
    return layout


def main(arguments: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("city", type=Path, help="folder with the city's heights.bin")
    parser.add_argument("--furniture", type=Path, required=True, help="placements.csv of the city")
    parser.add_argument("--gardens", type=Path, help="folder with garden-layout.json")
    options = parser.parse_args(arguments)
    gardens = options.gardens or options.city.parent / "gardens"
    try:
        ground = Ground.read(options.city / "heights.bin")
        with options.furniture.open(encoding="utf-8", newline="") as file:
            circles = furniture_circles(list(csv.DictReader(file)))
        circles += plant_circles(read_layout(gardens / "garden-layout.json"), ground)
        found = find_ways(ground, circles, AREAS)
    except (OSError, ValueError, KeyError, CannotFindWays) as error:
        print(f"find_city_ways: {type(error).__name__}: {error}", file=sys.stderr)
        return 2
    for ways in found:
        if ways.places is not None:
            print(places_line(ways), file=sys.stderr)
    sys.stdout.write(streets_ron(found))
    return 0


def places_line(ways: AreaWays) -> str:
    for_parties, for_alone = ways.places
    people = ways.area.people
    line = (
        f"{ways.area.name}: {people} people, {for_parties} places for parties and {for_alone} "
        "for people alone"
    )
    # About three groups walk among ten people, and one place more lets them change places.
    return line if for_parties * 10 >= people * 4 else f"{line}: too few, it may stay empty"


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

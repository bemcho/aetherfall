#!/usr/bin/env python3
"""Join surveyed open doorway paths to existing city resident berths.

Read a JSON list of paths with door, points (city-relative east, up, south),
inside_wait (relative to those points) and body (proved radius and height). The
first point is the outside wait and the last is the room stop. The door survey
is responsible for both sides of the leaf,
its full sweep and the room floor. Use --probe DOOR X Y Z for exterior screening.

The outdoor connector stays off the traffic lanes and other berths, has solid
floor at each sample and room for a resident between samples. A berth estimate
from the street plans is confirmed against the real berth again in StreetLife.
The output adds the city root height to the route's ordinates.
"""

from __future__ import annotations

import argparse
import ast
import json
import math
from pathlib import Path
import re
import sys

import numpy as np

from find_city_ways import (
    ALONE_REACH, MAX_STEP_CM, UNITS_PER_M, Circle, GameSite, Ground, Stone, Width,
    joined_by_trips, line_along, stops_on,
)
from walk_clearance import Body, have_room, pairs_near
from walk_water import heights_at, supporting_faces

SAMPLE = 0.25  # city units
FLOOR_TOLERANCE = MAX_STEP_CM / 100
MOST_CONNECTOR = 40.0  # city units
STEEPEST = 0.75
RESIDENT = Body(ALONE_REACH + SAMPLE * 0.5, 0.15 * UNITS_PER_M, 2.3 * UNITS_PER_M)


def area_plans(streets):
    """Read the records emitted by find_city_ways.py in their canonical order. People who live with
    another area have no ways of their own, so they have no plan here."""
    for match in re.finditer(r'^        \(\n(.*?)^        \),', streets, re.S | re.M):
        block = match[1]
        if 'lives_with: ' in block:
            continue
        name = json.loads(re.search(r'name: (".*"),', block)[1])
        width = re.search(r'^ +half_width: (\d+),', block, re.M)
        width = Width(int(width[1])) if width else Width()
        runs = ast.literal_eval(re.search(r'^ +runs: (\[[^]]+\])', block, re.M)[1])
        narrow = re.findall(r'\(run: (.+), half_width: (\d+)\),', block)
        circles = re.search(r'in_the_way: (\[[^]]+\])', block)
        circles = [Circle(*circle) for circle in ast.literal_eval(circles[1])] if circles else []
        lines = [line_along(run, width) for run in runs]
        lines += [line_along(ast.literal_eval(run), Width(int(side))) for run, side in narrow]
        yield name, width, lines, circles


def candidates(ground, plans, wait):
    """Try the closest reachable berths first. Each must be part of a street trip."""
    found = []
    for name, width, lines, circles in plans:
        if min(line.distance_to((wait[0], wait[2])) for line in lines) > MOST_CONNECTOR:
            continue
        site = GameSite(ground, circles, width, None, {})
        stops = joined_by_trips(stops_on(site, lines))
        for stop in stops:
            x, z = stop.place.at
            length = math.hypot(x - wait[0], z - wait[2])
            if 0 < length <= MOST_CONNECTOR:
                y = ground.height_at(x, z)
                if y is not None:
                    found.append((length, name, (x, y, z), stop, stops, circles))
    return sorted(found, key=lambda one: (one[0], one[1], one[2]))


def trace(start, end):
    length = math.hypot(end[0] - start[0], end[2] - start[2])
    count = math.ceil(length / SAMPLE)
    return np.linspace(start, end, count + 1)


def clear_of_street(feet, plans, own, stops, circles):
    for x, _, z in feet:
        at = (x, z)
        for _, _, lines, _ in plans:
            if any(line.distance_to(at) < line.width.cells + ALONE_REACH - 1e-4 for line in lines):
                return False
        for other in stops:
            if other != own and other.place.distance_to(at) < other.place.reach + RESIDENT.radius:
                return False
        if any(math.hypot(x - circle.east, z - circle.south) < circle.radius + RESIDENT.radius
               for circle in circles):
            return False
    return True


def floor_profile(faces, feet):
    """Find the nearest walkable surface under the expected line, then prove body room."""
    floor = supporting_faces(faces, STEEPEST)
    y = np.full(len(feet), np.inf)
    distance = np.full(len(feet), np.inf)
    for triangle, sample in pairs_near(floor, feet, Body(0, 0, 0)):
        inside, up = heights_at(floor[triangle], feet[sample][:, [0, 2]])
        sample, up = sample[inside], up[inside]
        away = np.abs(up - feet[sample, 1])
        np.minimum.at(distance, sample, away)
        chosen = away == distance[sample]
        y[sample[chosen]] = up[chosen]
    if np.any(distance > FLOOR_TOLERANCE):
        return None
    # The exact berth and doorway heights come from their respective runtime poses.
    route = feet.copy()
    route[1:-1, 1] = y[1:-1]
    steps = np.diff(route, axis=0)
    if np.any(np.abs(steps[:, 1]) > MAX_STEP_CM / 100):
        return None
    if not have_room(faces, route, RESIDENT).all():
        return None
    return route


def corridor(ground, stone, plans, wait):
    for _, area, start, stop, stops, circles in candidates(ground, plans, wait):
        feet = trace(start, wait)
        if not clear_of_street(feet, plans, stop, stops, circles):
            continue
        lower = np.floor(feet[:, [0, 2]].min(0) - RESIDENT.radius).astype(int)
        upper = np.ceil(feet[:, [0, 2]].max(0) + RESIDENT.radius).astype(int)
        box = (*lower, *upper)
        faces = [faces for faces, _ in stone._tiles_in(box)]
        if not faces:
            continue
        profile = floor_profile(np.concatenate(faces), feet)
        if profile is not None:
            return area, profile
    return None


def ron_record(door, area, exterior, portal, inside_wait, body, root_y):
    points = [*exterior, *portal[1:]]
    lines = [f'    (door: {door}, area: {json.dumps(area)},',
             f'     outside_wait: {len(exterior) - 1}, inside_wait: {len(exterior) - 1 + inside_wait},',
             f'     body: ({body[0]:.4f}, {body[1]:.4f}), points: [']
    for x, y, z in points:
        lines.append(f'         ({x:.4f}, {root_y + y:.4f}, {z:.4f}),')
    return '\n'.join([*lines, '     ]),'])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('city', type=Path)
    parser.add_argument('tiles', type=Path)
    parser.add_argument('--streets', type=Path, default=Path('data/home/streets.ron'))
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument('--probe', type=float, nargs=4, metavar=('DOOR', 'X', 'Y', 'Z'))
    modes.add_argument('--portals', type=Path)
    args = parser.parse_args()
    ground = Ground.read(args.city / 'heights.bin')
    stone = Stone(args.tiles)
    root_y = float(re.search(r'top_alt_m: (\d+)', (args.city / 'table_city.ron').read_text())[1])
    plans = list(area_plans(args.streets.read_text()))
    if not plans:
        parser.error('the street file has no area records')
    if args.probe:
        door, *wait = args.probe
        portals = [{'door': int(door), 'points': [wait]}]
    else:
        portals = json.loads(args.portals.read_text())
    records = []
    for portal in portals:
        door = portal['door']
        found = corridor(ground, stone, plans, portal['points'][0])
        if found is None:
            print(f'{door:03}: no certified outdoor connector', file=sys.stderr)
            continue
        area, exterior = found
        print(f'{door:03}: {area}, berth {exterior[0].tolist()}, {len(exterior)} samples', file=sys.stderr)
        if not args.probe:
            records.append(ron_record(door, area, exterior, portal['points'],
                                      portal['inside_wait'], portal['body'], root_y))
    if records:
        print('// Surveyed resident visits. Generated by tools/find_house_visits.py.')
        print('[\n' + '\n'.join(records) + '\n]')
    return 0 if records or args.probe and found else 1


if __name__ == '__main__':
    sys.exit(main())

"""Export the hand-authored Table modules from Blender in metres and glTF Y-up."""

import argparse
import sys
from math import cos, pi, sin, tau
from pathlib import Path
from random import Random

import bpy
from mathutils import Vector

sys.path.insert(0, str(Path(__file__).resolve().parent))

from mesh import TableMesh, east, front, rectangle, xyz


def slab(m):
    outline = [(-36, -28), (36, -28), (42, -22), (42, 22), (36, 28),
               (-36, 28), (-42, 22), (-42, -22)]
    m.plaque(outline, 12, "ashlar", orient=xyz)
    m.box((0, 0, 12), (82, 54, 2), "paving")
    if not m.low:
        for x in (-30, -10, 10, 30):
            m.box((x, -27.6, 1), (12, 1.4, 8), "ashlar")
        for z, width in ((0, 82), (10.4, 83)):
            m.box((0, 0, z), (width, 56, 1.5), "limestone")


def parapet(m):
    m.box((0, 0, 0), (40, 6, 2), "shadow")
    m.box((0, 0, 2), (40, 4, 6), "ashlar")
    m.box((0, 0, 8), (40, 6, 2))
    for x in (-16, 16):
        m.box((x, 0, 0), (6, 6, 12), "ashlar")
        m.box((x, 0, 12), (8, 8, 2))
        if not m.low:
            m.box((x, -3.2, 4), (2, 0.8, 6), "chalk")
    if not m.low:
        for x in (-10, 0, 10):
            m.box((x, -2.1, 4), (5, 0.55, 2.4), "shadow")


def corner(m):
    for z, rx, ry, depth in ((0, 14, 14, 3), (3, 12, 12, 19), (22, 14, 14, 3)):
        m.plaque(rectangle(rx, ry, 4), depth,
                 "ashlar" if z == 3 else "limestone", (0, 0, z),
                 orient=xyz)
    m.box((0, 0, 25), (16, 16, 3), "paving")
    if not m.low:
        for x in (-8, 8):
            m.box((x, -12, 3), (4, 2, 19), "chalk")
        m.box((0, -12, 14), (3.4, 0.8, 2.8), "bronze")
        m.box((0, -12.45, 14.4), (2.6, 0.22, 2), "amber")
        for x in (-7, 7):
            for y in (-7, 7):
                m.box((x, y, 25), (4, 4, 3), "chalk")


def arc_points(radius, start, end, steps):
    return [
        (radius * cos(start + (end - start) * i / steps),
         radius * sin(start + (end - start) * i / steps))
        for i in range(steps + 1)
    ]


def arch_strip(m, at, inner, outer, depth, swatch):
    if m.low:
        outline = arc_points(outer, 0, pi, 6) + arc_points(inner, pi, 0, 6)
        m.plaque(outline, depth, swatch, at)
        return
    for i in range(12):
        start, end = pi * i / 12, pi * (i + 1) / 12
        outline = (
            arc_points(outer + (0.25 if i in (5, 6) else 0), start, end, 2)
            + arc_points(inner, end - 0.004, start + 0.004, 2)
        )
        m.plaque(outline, depth, swatch, at)


def arch(m):
    arch_strip(m, (0, 2, 10), 6, 9.5, 4, "limestone")
    for x in (-8, 8):
        m.box((x, 0, 0), (5, 6, 2), "shadow")
        m.box((x, 0, 2), (4, 4, 8), "ashlar")
        if not m.low:
            m.box((x, 0, 8.6), (5, 5, 1.5), "chalk")


def arcade(m):
    for x in (-10, 10):
        arch_strip(m, (x, 3, 10), 7.6, 9.7, 6, "limestone")
    for x in (-20, 0, 20):
        m.box((x, 0, 0), (4, 6, 10), "ashlar")
        m.box((x, 0, 0), (5, 7, 1.5), "shadow")
        if not m.low:
            m.box((x, 0, 8.8), (5, 7, 1.2), "chalk")
    m.box((0, 0, 19), (44, 8, 3), "limestone")


def stair(m):
    if m.low:
        m.plaque(
            [(-8, 0), (8, 0), (8, 8)], 24, "paving",
            (-12, 0, 0), lambda x, y, z: (z, x, y),
        )
    else:
        for i in range(8):
            start = -8 + 2 * i
            m.box((0, (start + 8) / 2, i), (24, 8 - start, 1), "paving", 0.16)
    for x in (-13, 13):
        m.box((x, 5, 0), (2, 6, 8), "ashlar")
        m.box((x, -5, 0), (2, 6, 3), "ashlar")
        m.box((x, 5, 8), (2, 6, 0.5), "chalk")
        m.box((x, -5, 3), (2, 6, 0.5), "chalk")


def plaza_tile(m):
    m.box((0, 0, 0), (20, 20, 2), "paving")
    if not m.low:
        for x in (-7.5, -2.5, 2.5, 7.5):
            for y in (-7.5, -2.5, 2.5, 7.5):
                m.box((x, y, 1.92), (4.94, 4.94, 0.08), "limestone", 0.05)


def column(m):
    m.box((0, 0, 0), (8, 8, 2), "shadow")
    m.cylinder((0, 0, 2), 3.4, 2, "limestone")
    m.turned((0, 0, 4), [(0, 2.85, 2.85), (14, 2.52, 2.52)], "chalk")
    m.cylinder((0, 0, 18), 3.2, 2, "limestone")
    m.box((0, 0, 20), (8, 8, 2))
    if not m.low:
        for z in (4, 17.4):
            m.cylinder((0, 0, z), 3.03, 0.6, "bronze", sides=24)


def arched_panel(m, at, half_width, spring, depth, swatch):
    steps = 4 if m.low else 12
    outline = [(-half_width, 0), (half_width, 0)] + [
        (x, y + spring) for x, y in arc_points(half_width, 0, pi, steps)
    ]
    m.plaque(outline, depth, swatch, at)


def hall_bay(m):
    m.box((0, 0, 0), (36, 30, 2), "shadow")
    m.box((0, 0, 2), (32, 24, 25), "ashlar")
    m.box((0, 0, 27), (36, 30, 3), "limestone")
    m.box((0, 0, 30), (32, 26, 3), "paving")
    arched_panel(m, (0, -12, 2), 6, 13, 0.7, "soot")
    arched_panel(m, (0, -12.7, 2.6), 4.5, 12.4, 0.28, "oak")
    arched_panel(m, (0, -13, 10), 2.9, 3.3, 0.15, "amber")
    for x in (-13, 13):
        m.box((x, -12.5, 2), (5, 5, 23), "chalk")
        m.box((x, -12.5, 25), (6, 5, 2))
    arch_strip(m, (0, -12.2, 15), 5.2, 7.25, 1.6, "chalk")
    for x in (-5.9, 5.9):
        m.box((x, -12.85, 2), (2.2, 2.1, 13.1), "chalk")
    if not m.low:
        for x in (-1.6, 0, 1.6):
            m.box((x, -13.2, 10), (0.32, 0.35, 5.8), "bronze")
        for z in (5, 9, 13):
            m.box((0, -13.22, z), (5.8, 0.28, 0.24), "brass")
        m.box((0, 0, 26), (35.2, 28, 1), "chalk")


def drum(m):
    m.cylinder((0, 0, 0), 20, 2, "shadow")
    m.cylinder((0, 0, 2), 18, 14, "ashlar")
    m.cylinder((0, 0, 16), 20, 2, "limestone")
    m.cylinder((0, 0, 18), 19, 2, "bronze")
    panels = 8 if m.low else 16
    for i in range(panels):
        angle = tau * i / panels

        def radial(x, y, z):
            return x * sin(angle) + z * cos(angle), -x * cos(angle) + z * sin(angle), -y

        at = (17.7 * cos(angle), 17.7 * sin(angle), 13)
        m.plaque(rectangle(2.2, 4.6, 0.25), 0.65, "glass", at, radial)
        if not m.low:
            m.plaque(rectangle(0.13, 4.4, 0), 0.8, "brass", at, radial)


def dome(m):
    m.cylinder((0, 0, 0), 20, 2, "bronze")
    profile = [(2, 18.5, 18.5), (5, 17.7, 17.7), (10, 14.2, 14.2),
               (14, 8, 8), (15.8, 3.2, 3.2)]
    if m.low:
        profile = profile[::2]
    m.turned((0, 0, 0), profile, "patina", sides=12 if m.low else 48)
    m.cylinder((0, 0, 15.8), 3.2, 2.2, "gold")
    if not m.low:
        for z, radius in ((2, 18.8), (3.8, 18.3), (8.5, 15.8)):
            m.annulus((0, 0, z), [(0, radius), (0.5, radius),
                                  (0.5, radius - 1), (0, radius - 1)], "brass")


def orbit(m, radius, thickness, height, tilt, bearing, swatch):
    u = Vector((cos(bearing), sin(bearing), 0))
    v = Vector((-sin(bearing) * cos(tilt), cos(bearing) * cos(tilt), sin(tilt)))
    faces = 16 if m.low else 48
    frames = []
    for i in range(faces):
        angle = tau * i / faces
        ray = cos(angle) * u + sin(angle) * v
        center = radius * ray + Vector((0, 0, height))
        frames.append((center, ray, v.cross(u)))
    m.sweep(frames, thickness, swatch, closed=True)


def armillary(m):
    m.cylinder((0, 0, 0), 5.6, 2.0, "bronze")
    m.cylinder((0, 0, 2), 1.25, 28, "brass")
    m.turned((0, 0, 14), [(0, 1.25, 1.25), (1.3, 3.4, 3.4),
                           (4.7, 3.4, 3.4), (6, 1.25, 1.25)], "gold")
    for radius, tilt, bearing, swatch in (
        (14, pi / 2, 0, "brass"),
        (13.1, pi / 2, pi / 2, "gold"),
        (12, 0.27, pi / 4, "bronze"),
    ):
        orbit(m, radius, 0.48, 16.8, tilt, bearing, swatch)
    m.cylinder((0, 0, 30), 0.92, 1.5, "gold")
    if not m.low:
        orbit(m, 10.1, 0.27, 16.8, -0.65, pi / 4, "gold")
        for i in range(12):
            angle = tau * i / 12
            m.cylinder((12 * cos(angle), 12 * sin(angle), 16.6),
                       0.31, 0.55, "gold", sides=8)


def compass(m):
    for inner, outer in ((40.5, 44), (25, 27.1), (6, 7.8)):
        m.annulus((0, 0, 0), [(0, outer), (0.19, outer),
                              (0.19, inner), (0, inner)], "brass")
    for i in range(4):
        angle = i * pi / 2
        tip = 39 if i == 0 else 35
        points = [(4.8, -2.2), (tip, 0), (4.8, 2.2), (7.4, 0)]
        if not m.low:
            outline = [(10, -2), (21, -1), (24, 0), (21, 1), (10, 2), (13, 0)]
            m.plaque(
                [(x * cos(angle + pi / 4) - y * sin(angle + pi / 4),
                  x * sin(angle + pi / 4) + y * cos(angle + pi / 4)) for x, y in outline],
                0.15, "bronze", orient=xyz,
            )
        m.plaque(
            [(x * cos(angle) - y * sin(angle), x * sin(angle) + y * cos(angle))
             for x, y in points],
            0.23, "gold", orient=xyz,
        )
    m.cylinder((0, 0, 0), 4.5, 0.25, "gold")


def banner(m):
    points = [(-4, 2), (0, 0), (4, 2), (4, 23), (-4, 23)]
    m.plaque(points, 0.38, "navy")
    m.cylinder((-5, 0, 23), 0.65, 10, "bronze", east)
    for x in (-3.55, 3.55):
        m.box((x, -0.37, 2.2), (0.45, 0.24, 20.8), "thread")
    for x in (-2.15, 2.15):
        m.box((x, 0.1, 21.7), (0.6, 1.65, 2), "leather")
    if not m.low:
        for points, swatch in (
            ([(-2.2, 13), (0, 10), (2.2, 13), (0, 16)], "thread"),
            ([(-1.32, 13), (0, 11.2), (1.32, 13), (0, 14.8)], "indigo"),
        ):
            m.plaque(points, 0.1, swatch, (0, -0.42, 0))


def collar(m, at, bore, rim, height, swatch, orient=xyz):
    profile = [(0, rim), (height, rim), (height, bore), (0, bore)]
    m.annulus(at, profile, swatch, orient)


def pipe(m):
    collar(m, (0, 0, 0), 2.7, 4, 16, "brass")
    for z in (0, 14.5):
        collar(m, (0, 0, z), 2.65, 5, 1.5, "bronze")
    if not m.low:
        collar(m, (0, 0, 7.7), 3.92, 4.38, 0.65, "gold")
        for i in range(8):
            angle = tau * i / 8
            x, y = 4.45 * cos(angle), 4.45 * sin(angle)
            for z in (1.45, 14.1):
                m.cylinder((x, y, z), 0.32, 0.45, "iron", sides=6)


def elbow(m):
    bend = 12
    divisions = 5 if m.low else 20
    sides = 8 if m.low else 20
    stations = []
    for i in range(divisions + 1):
        angle = pi * i / (2 * divisions)
        center = Vector((bend * sin(angle), 0, 5 + bend * (1 - cos(angle))))
        stations.append((center, Vector((sin(angle), 0, -cos(angle)))))
    points = [
        tuple(center + radius * (a * radial + Vector((0, b, 0))))
        for radius in (4, 2.7)
        for center, radial in stations
        for a, b in arc_points(1, 0, tau, sides)[:-1]
    ]
    inner = (divisions + 1) * sides
    faces = []
    for station in range(divisions):
        start = station * sides
        for i in range(sides):
            j = (i + 1) % sides
            outer = (start + i, start + j, start + j + sides, start + i + sides)
            faces.append(outer)
            faces.append(tuple(index + inner for index in reversed(outer)))
    curved = range(len(faces))
    end = divisions * sides
    for i in range(sides):
        j = (i + 1) % sides
        faces.append((j, i, inner + i, inner + j))
        faces.append((end + i, end + j, end + inner + j, end + inner + i))
    m.add(points, faces, "brass", xyz, (0, 0, 0), curved)
    collar(m, (0, 0, 5), 2.65, 5, 1.5, "bronze", east)
    collar(m, (12, 0, 17), 2.65, 5, 1.5, "bronze")


def cistern(m):
    m.cylinder((0, 0, 0), 12, 2, "iron")
    m.cylinder((0, 0, 2), 11, 12, "bronze")
    m.cylinder((0, 0, 13.2), 12, 1, "brass")
    crown = [(14, 11.6, 11.6), (17, 10.8, 10.8), (19, 7.2, 7.2), (20, 2.4, 2.4)]
    m.turned((0, 0, 0), crown[::3] if m.low else crown, "brass")
    m.cylinder((0, 0, 20), 2.4, 2, "bronze")
    if not m.low:
        m.cylinder((0, 0, 4), 11.3, 1.3, "brass")
        for i in range(12):
            angle = tau * i / 12
            x, y = 11 * cos(angle), 11 * sin(angle)
            m.cylinder((x, y, 4), 0.46, 9.2, "gold", sides=8)


def tank(m):
    body = [(2, 2.1, 2.1), (6, 4.4, 4.4), (13, 9.2, 9.2),
            (20, 13, 13), (36, 13, 13), (40, 10.5, 10.5)]
    m.turned((0, 0, 0), body if not m.low else body[:1] + body[3:], "bronze")
    m.cylinder((0, 0, 0), 2.3, 4, "iron")
    m.cylinder((0, 0, 19.5), 14, 2.5, "brass")
    m.cylinder((0, 0, 35), 14, 2, "brass")
    m.cylinder((0, 0, 39.5), 4, 4.5, "iron")
    if not m.low:
        m.cylinder((0, 0, 13), 9.8, 2.3, "iron")
        m.cylinder((0, 0, 30), 13.45, 0.64, "gold")
    sections = 8 if m.low else 16
    for i in range(sections):
        angle = tau * i / sections

        def radial(x, y, z):
            return x * sin(angle) + z * cos(angle), -x * cos(angle) + z * sin(angle), -y

        at = (12.74 * cos(angle), 12.74 * sin(angle), 32.4)
        m.plaque(rectangle(1.48, 1.9, 0.22), 0.49, "glass", at, radial)
        if not m.low:
            m.plaque(rectangle(0.17, 1.9, 0.06), 0.65, "bronze", at, radial)


def pitched_roof(m, span, run, z, swatch, glass=False):
    half_y = span / 2
    section = [(-half_y, 0), (half_y, 0), (half_y, 1),
               (half_y / 2, 3.4), (-half_y / 2, 3.4), (-half_y, 1)]
    m.plaque(section, run, swatch, (-run / 2, 0, z), lambda x, y, z: (z, x, y))
    if not m.low:
        for x in range(-int(run / 2) + 1, int(run / 2), 4 if glass else 8):
            m.plaque(section, 0.38, "brass" if glass else "limestone",
                     (x, 0, z + 0.13), lambda x, y, z: (z, x, y))


def workshop(m):
    m.box((0, 0, 0), (68, 28, 2), "shadow")
    m.box((0, 0, 2), (64, 24, 13), "ashlar")
    m.box((0, 0, 15), (68, 28, 2), "limestone")
    pitched_roof(m, 26, 66, 17, "slate")
    m.box((0, 0, 20.25), (44, 9, 2), "bronze")
    m.box((0, 0, 22.2), (42, 7.8, 0.55), "glass")
    for x in (-25, -13, 0, 13, 25):
        m.box((x, -12, 6), (7.5, 0.75, 6.4), "soot")
        m.box((x, -12.4, 6.6), (6.2, 0.32, 5.1), "amber")
        if not m.low:
            for dx in (-2, 0, 2):
                m.box((x + dx, -12.6, 6.6), (0.35, 0.6, 5.1), "bronze")
            m.box((x, -12.4, 5.6), (8.4, 1.8, 0.65), "chalk")
    for x in (-30, -19, -6.5, 6.5, 19, 30):
        m.box((x, -12, 2), (2.5, 2.8, 13), "limestone")
        if not m.low:
            m.box((x, 12, 2), (2, 2.5, 13), "limestone")
    if not m.low:
        for x in range(-19, 20, 4):
            m.box((x, 0, 22.5), (0.4, 9, 0.44), "brass")


def gear(m):
    teeth = 12 if m.low else 24
    radii = [radius for _ in range(teeth) for radius in (1, 1, 0.85, 0.85)]
    m.annulus((0, 1.5, 9), [(0, 9), (3, 9), (3, 6.5), (0, 6.5)],
              "brass", orient=front, radii=radii)
    m.cylinder((0, 3, 9), 2.8, 6, "iron", orient=front)
    count = 4 if m.low else 8
    for i in range(count):
        angle = tau * i / count
        points = [(2, -0.75), (7.4, -0.9), (7.4, 0.9), (2, 0.75)]
        m.plaque(
            [(x * cos(angle) - y * sin(angle), x * sin(angle) + y * cos(angle))
             for x, y in points],
            1.7, "bronze", (0, 0.85, 9),
        )
    if not m.low:
        collar(m, (0, -1.5, 9), 1.7, 3.7, 1.5, "gold", orient=front)


def flue(m):
    m.cylinder((0, 0, 0), 5, 2, "iron")
    m.turned((0, 0, 2), [(0, 3.8, 3.8), (4, 3.1, 3.1), (14, 2.8, 2.8)], "bronze")
    collar(m, (0, 0, 16), 1.95, 4, 2, "brass")
    if not m.low:
        for z in (5, 11, 14):
            m.cylinder((0, 0, z), 3.35, 0.88, "brass")


def rooflight(m):
    m.box((0, 0, 0), (24, 10, 1.6), "bronze")
    pitched_roof(m, 9, 22, 1.6, "glass", glass=True)
    m.box((0, 0, 5), (24, 0.8, 0.6), "brass")
    if not m.low:
        for y in (-2.15, 2.15):
            m.box((0, y, 4.77), (24, 0.32, 0.46), "brass")
        for y in (-4.55, 4.55):
            m.box((0, y, 2.45), (24, 0.36, 0.43), "gold")


def planter(m):
    m.box((0, 0, 0), (16, 10, 1), "shadow")
    m.box((0, 0, 1), (14.8, 9.2, 2.6), "ashlar")
    m.box((0, 0, 3.45), (13, 7.4, 0.26), "soil")
    for x in (-7.35, 7.35):
        m.box((x, 0, 3.25), (1.3, 10, 0.95), "limestone")
    for y in (-4.35, 4.35):
        m.box((0, y, 3.25), (13.5, 1.3, 0.95), "limestone")
    if not m.low:
        for x in (-4.5, 0, 4.5):
            for y in (-4.7, 4.7):
                m.box((x, y, 1.4), (1.3, 0.45, 1.65), "chalk")


def cypress(m):
    m.cylinder((0, 0, 0), 0.82, 6, "bark")
    cone = [(0, 1.55, 1.4), (3, 3.8, 3.3), (10, 3.45, 3.08),
            (17, 2.4, 2.6), (23, 1.1, 1.16), (27, 0.16, 0.18)]
    m.turned((0, 0, 2.5), cone, "cypress", sides=8 if m.low else 20)
    if not m.low:
        for x, y, z, width, swatch in (
            (-2, -1.15, 4, 1.7, "deep_green"),
            (1.6, -1.3, 6, 1.4, "green"),
            (0.7, 1.8, 8, 1.35, "deep_green"),
            (-0.9, 1.1, 12, 1.23, "green"),
        ):
            m.turned((x, y, z), [(0, width * 0.5, width * 0.5),
                                  (2, width, width), (9, width * 0.32, width * 0.32),
                                  (13, 0.1, 0.1)], swatch, sides=12)


def post(m):
    m.box((0, 0, 0), (6, 6, 1.4), "shadow")
    m.box((0, 0, 1.4), (3.4, 3.4, 7.6), "ashlar")
    m.box((0, 0, 8.6), (4.4, 4.4, 0.9), "bronze")
    m.turned((0, 0, 9.3), [(0, 1.83, 1.83), (2.6, 1.37, 1.37)], "glass")
    m.turned((0, 0, 11.8), [(0, 1.72, 1.72), (1.1, 0.4, 0.4)], "brass")
    if not m.low:
        for x in (-1.25, 1.25):
            for y in (-1.25, 1.25):
                m.box((x, y, 9.25), (0.3, 0.3, 2.8), "bronze")
        m.box((0, -1.7, 5.1), (1.9, 0.22, 1.2), "bronze")


def window(m):
    m.box((0, 0, 0), (8, 2, 1.1), "limestone")
    arched_panel(m, (0, 0.65, 1), 3.6, 4, 1.07, "soot")
    arched_panel(m, (0, -0.43, 1.4), 2.8, 3.8, 0.29, "amber")
    arch_strip(m, (0, -0.4, 5.15), 2.78, 3.6, 0.78, "chalk")
    for x in (-2.95, 2.95):
        m.box((x, -0.68, 1), (0.8, 1, 4.2), "chalk")
    if not m.low:
        m.box((0, -0.8, 1.25), (0.35, 0.35, 6.5), "bronze")
        m.box((0, -0.8, 4.4), (5.55, 0.4, 0.35), "bronze")


def door(m):
    m.box((0, 0, 0), (14, 4, 1.2), "limestone")
    arched_panel(m, (0, 1.3, 1), 6.4, 10.5, 2.6, "shadow")
    arched_panel(m, (0, -1.33, 1.2), 5.1, 10.2, 0.48, "oak")
    for x in (-5.85, 5.85):
        m.box((x, -1.15, 1.2), (1.7, 2.25, 10.8), "chalk")
    m.box((0, -1.9, 6.3), (3, 0.47, 2.1), "brass")
    if not m.low:
        arch_strip(m, (0, -1.05, 11.4), 5.1, 6.6, 1.2, "chalk")
        for x in (-3.8, -1.9, 0, 1.9, 3.8):
            m.box((x, -1.81, 1.3), (0.22, 0.2, 10.9), "shadow")
        for z in (3.4, 9.7):
            m.box((0, -1.8, z), (9.9, 0.46, 0.6), "bronze")


def wall_panel(m):
    m.box((0, 0, 0), (28, 6, 2), "shadow")
    m.box((0, 0, 2), (26, 4, 13), "ashlar")
    m.box((0, 0, 15), (28, 6, 2), "limestone")
    m.box((0, -2.05, 5), (21, 0.8, 8), "limestone")
    if not m.low:
        for x in (-12, 12):
            m.box((x, -2.45, 2), (2, 1.4, 13), "chalk")
        for z in (5.35, 12.55):
            m.box((0, -2.58, z), (20.2, 0.2, 0.28), "bronze")


def fractured_rock(m, at, radius, height, seed, swatch, lip=False):
    rng = Random(seed)
    silhouette = [(x, y, rng.uniform(0.83, 1.19)) for x, y in arc_points(1, 0, tau, 12)[:-1]]
    rings = []
    levels = [(0, 0.19), (0.15, 0.4), (0.38, 0.69),
              (0.61, 0.85), (0.82, 0.96), (1, 1)]
    if m.low:
        levels = levels[::2] + levels[-1:]
        extremes = {
            min(range(12), key=lambda i: sign * silhouette[i][axis] * silhouette[i][2])
            for axis in (0, 1)
            for sign in (-1, 1)
        }
        silhouette = [point for i, point in enumerate(silhouette) if i % 2 == 0 or i in extremes]
    for z, taper in levels:
        rings.append([
            (x * variation * radius[0] * taper + 0.15 * radius[0] * (1 - z),
             y * variation * radius[1] * taper - 0.28 * radius[1] * (1 - z),
             z * height + (3 * x * y if 0 < z < 1 and not lip else 0))
            for x, y, variation in silhouette
        ])
    m.rings(rings, swatch, at)


def cliff(m):
    for x, y, bottom, rx, ry, seed, swatch in (
        (0, 3, 0, 32, 26, 41, "rock"),
        (-29, 1, 28, 15, 24, 19, "rock"),
        (28, 0, 14, 17, 18, 19, "rock"),
        (-15, -20, 36, 12, 13, 6, "dark_rock"),
        (17, -19, 20, 12, 15, 37, "rock"),
    ):
        fractured_rock(m, (x, y, bottom), (rx, ry), 220 - bottom, seed, swatch, lip=True)
    m.box((0, 0, 218), (78, 48, 2), "shadow", 0.9)
    if not m.low:
        for x, y, bottom in ((-31, -15, 112), (-3, -23, 84), (22, -24, 78), (35, -11, 91)):
            fractured_rock(m, (x, y, bottom), (6.5, 7), 213 - bottom,
                           236 + x, "dark_rock")


def rock_spur(m):
    fractured_rock(m, (0, 0, 0), (14, 12), 72, 18, "dark_rock")
    fractured_rock(m, (-10, 0.5, 16), (7, 10), 53, 19, "rock")
    if not m.low:
        for x, y, bottom, height in ((8, -3, 20, 49), (0, -7, 29, 42), (10, 2, 35, 36)):
            fractured_rock(m, (x, y, bottom), (4, 5), height, 71 + x, "rock")


GROUPS = (
    (1200, "masonry", (slab, parapet, corner, arcade, stair, plaza_tile, column, arch)),
    (8000, "masonry", (hall_bay, drum)),
    (8000, "metal", (dome, armillary, compass, banner)),
    (4000, "metal", (pipe, elbow, cistern, tank, gear, flue, rooflight)),
    (4000, "masonry", (workshop,)),
    (1500, "masonry", (planter, post, window, door, wall_panel)),
    (1500, "metal", (cypress,)),
    (3000, "masonry", (cliff, rock_spur)),
)
MODULES = {shape.__name__: (shape, atlas, cap) for cap, atlas, shapes in GROUPS for shape in shapes}


def export(shape, atlas, cap, target):
    origin = None
    medium_triangles = 0
    for tier in ("medium", "low"):
        model = TableMesh(atlas, low=tier == "low")
        shape(model)
        if origin is None:
            x, y, z = zip(*model.vertices)
            origin = ((min(x) + max(x)) / 2, (min(y) + max(y)) / 2, min(z))
        model.vertices = [
            tuple(value - shift for value, shift in zip(point, origin))
            for point in model.vertices
        ]
        triangles = sum(len(face) - 2 for face in model.faces)
        if tier == "medium":
            medium_triangles = triangles
            if triangles > cap:
                raise ValueError(f"{shape.__name__}: {triangles} triangles over {cap}")
        elif triangles * 10 > medium_triangles * 3:
            raise ValueError(
                f"{shape.__name__}: {triangles}/{medium_triangles} triangles above 30%"
            )
        obj = model.object(shape.__name__)
        mesh = obj.data
        path = target / tier / f"{shape.__name__}.glb"
        path.parent.mkdir(parents=True, exist_ok=True)
        bpy.ops.export_scene.gltf(
            filepath=str(path),
            export_format="GLB",
            export_materials="NONE",
            export_tangents=True,
            export_yup=True,
            export_extras=True,
        )
        bpy.data.objects.remove(obj, do_unlink=True)
        bpy.data.meshes.remove(mesh)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=Path(__file__).resolve().parent)
    parser.add_argument("modules", nargs="*", metavar="MODULE")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else [])
    for name in args.modules:
        if name not in MODULES:
            parser.error(f"unknown Table module {name!r}")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.scene.unit_settings.system = "METRIC"
    for name in args.modules or MODULES:
        export(*MODULES[name], args.out.resolve())


if __name__ == "__main__":
    main()

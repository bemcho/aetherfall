"""Small mesh-building operations for the hand-authored Table modules."""

from math import cos, sin, tau

import bpy
from mathutils import Vector

from palette import ATLASES, GUTTER, SIZE, TILE


def circle(sides, radius_x, radius_y):
    return [
        (radius_x * cos(tau * i / sides), radius_y * sin(tau * i / sides))
        for i in range(sides)
    ]


def rectangle(x, y, chamfer):
    if not chamfer:
        return [(-x, -y), (x, -y), (x, y), (-x, y)]
    return [
        (-x + chamfer, -y),
        (x - chamfer, -y),
        (x, -y + chamfer),
        (x, y - chamfer),
        (x - chamfer, y),
        (-x + chamfer, y),
        (-x, y - chamfer),
        (-x, -y + chamfer),
    ]


def xyz(x, y, z):
    return x, y, z


def front(x, y, z):
    return x, -z, y


def east(x, y, z):
    return z, -x, -y


class TableMesh:
    def __init__(self, atlas, low):
        self.atlas = atlas
        self.low = low
        self.cells = {swatch[0]: i for i, swatch in enumerate(ATLASES[atlas])}
        self.vertices = []
        self.faces = []
        self.uvs = []
        self.smooth = []

    def add(self, points, faces, swatch, orient, origin, smooth=()):
        """Append one solid; project UVs in its local frame before orienting it."""
        offset = len(self.vertices)
        lo = tuple(map(min, zip(*points)))
        hi = tuple(map(max, zip(*points)))
        cell = self.cells[swatch]
        self.vertices.extend(
            tuple(a + b for a, b in zip(orient(*point), origin)) for point in points
        )
        for i, face in enumerate(faces):
            local = [points[index] for index in face]
            self.faces.append(tuple(index + offset for index in face))
            self.uvs.extend(self.project(local, lo, hi, cell))
            self.smooth.append(i in smooth)

    @staticmethod
    def project(points, lo, hi, cell):
        # Choose the least foreshortened plane. The cross sum also works on ngons.
        normal = sum(
            (Vector(a).cross(Vector(b)) for a, b in zip(points, points[1:] + points[:1])),
            Vector((0, 0, 0)),
        )
        perpendicular = max(range(3), key=lambda axis: abs(normal[axis]))
        u, v = ((1, 2), (0, 2), (0, 1))[perpendicular]
        # Both UV axes are in the same swatch even at the edge of a bevel.
        span = TILE - 2 * GUTTER - 1
        x = cell % 4 * TILE + GUTTER + 0.5
        y = (3 - cell // 4) * TILE + GUTTER + 0.5
        for point in points:
            s = (point[u] - lo[u]) / (hi[u] - lo[u])
            t = (point[v] - lo[v]) / (hi[v] - lo[v])
            yield (x + span * s) / SIZE, (y + span * t) / SIZE

    def rings(
        self, rings, swatch, origin=(0, 0, 0), orient=xyz, *,
        closed=False, smooth=False,
    ):
        sides = len(rings[0])
        points = [point for ring in rings for point in ring]
        faces = []
        sections = len(rings) if closed else len(rings) - 1
        for section in range(sections):
            a = section * sides
            b = ((section + 1) % len(rings)) * sides
            for i in range(sides):
                j = (i + 1) % sides
                faces.append((a + i, a + j, b + j, b + i))
        curved = range(len(faces)) if smooth else ()
        if not closed:
            faces.append(tuple(reversed(range(sides))))
            faces.append(tuple(range(len(points) - sides, len(points))))
        self.add(points, faces, swatch, orient, origin, curved)

    def box(self, at, size, swatch="limestone", bevel=0.36):
        x, y, z = (dimension / 2 for dimension in size)
        bevel = 0 if self.low else min(bevel, x * 0.4, y * 0.4, z * 0.65)
        if bevel:
            levels = (
                (-z, x - bevel, y - bevel, bevel * 0.25),
                (-z + bevel, x, y, bevel),
                (z - bevel, x, y, bevel),
                (z, x - bevel, y - bevel, bevel * 0.25),
            )
        else:
            levels = ((-z, x, y, 0), (z, x, y, 0))
        rings = [
            [(a, b, level) for a, b in rectangle(rx, ry, cut)]
            for level, rx, ry, cut in levels
        ]
        self.rings(rings, swatch, (at[0], at[1], at[2] + z))

    def turned(self, at, profile, swatch, orient=xyz, sides=None):
        """Counterclockwise sections of a lathed component: altitude, X and Y radii."""
        sides = sides or (8 if self.low else 32)
        rings = [
            [(x, y, altitude) for x, y in circle(sides, rx, ry)]
            for altitude, rx, ry in profile
        ]
        self.rings(rings, swatch, at, orient, smooth=sides >= 8)

    def cylinder(self, at, radius, height, swatch, orient=xyz, sides=None):
        if self.low:
            profile = ((0, radius, radius), (height, radius, radius))
        else:
            cut = min(radius * 0.12, height * 0.16, 0.42)
            profile = (
                (0, radius - cut, radius - cut),
                (cut, radius, radius),
                (height - cut, radius, radius),
                (height, radius - cut, radius - cut),
            )
        self.turned(at, profile, swatch, orient, sides)

    def annulus(self, at, profile, swatch, orient=xyz, radii=None):
        """Ring with an open centre, the profile runs from outer bottom upwards."""
        sides = len(radii) if radii else (16 if self.low else 64)
        rings = []
        for z, radius in profile:
            ring = circle(sides, radius, radius)
            rings.append(
                [
                    (x * radii[i], y * radii[i], z)
                    if radii and radius == profile[0][1]
                    else (x, y, z)
                    for i, (x, y) in enumerate(ring)
                ]
            )
        self.rings(rings, swatch, at, orient, closed=True)

    def sweep(self, frames, radius, swatch, closed=False):
        sides = 4 if self.low and closed else 8 if self.low else 12
        cross_section = circle(sides, radius, radius)
        rings = [
            [tuple(center + a * u + b * v) for a, b in cross_section]
            for center, u, v in frames
        ]
        self.rings(rings, swatch, closed=closed, smooth=True)

    def plaque(self, polygon, depth, swatch, at=(0, 0, 0), orient=front):
        """Extrude a counterclockwise silhouette, in a plane such as a façade."""
        rings = [[(x, y, z) for x, y in polygon] for z in (0, depth)]
        self.rings(rings, swatch, at, orient)

    def object(self, name):
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(self.vertices, [], self.faces)
        if mesh.validate():
            raise ValueError(f"{name}: invalid authored mesh")
        for polygon, smooth in zip(mesh.polygons, self.smooth):
            polygon.use_smooth = smooth
        uv = mesh.uv_layers.new(name="Table atlas")
        uv.uv.foreach_set("vector", [value for pair in self.uvs for value in pair])
        obj = bpy.data.objects.new(name, mesh)
        obj["atlas"] = self.atlas
        bpy.context.collection.objects.link(obj)
        modifier = obj.modifiers.new("Triangulate for MikkTSpace", "TRIANGULATE")
        bpy.context.view_layer.objects.active = obj
        bpy.ops.object.modifier_apply(modifier=modifier.name)
        return obj

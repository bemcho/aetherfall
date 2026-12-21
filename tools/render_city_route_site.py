"""Headless Blender 4.5 renders of one Rock City route site from the detail tier.

    python3 -B tools/render_city_route_site.py CITY --east E --south S --radius R \\
        --name NAME --out DIR [--ramp GLB] [--route JSON] [--azimuth DEG]

CITY is an unpacked release city root, verified through its own SHA256SUMS. The tool imports
every detail-tier GLB whose placement box touches the square of the given radius around cell
(E, S), adds each part's translation once, and renders two fixed views: NAME-oblique.png from
about 40 m (camera azimuth from north, default 225, the south-west; nothing nearer the camera
than the site square is drawn) and NAME-top.png, a north-up top view cut 3 m above the site so
roofs do not hide the ground. A red post marks the site cell. An
optional ramp GLB is already in city coordinates and is verified through the SHA256SUMS beside
it. An optional route overlay (rebuild_city_routes' south-flights-route.json, verified the
same way) draws a thin post at every route node in the square: green on a south-flights
binding's chain, yellow elsewhere, magenta in a garden. A missing GLB or route or a digest
mismatch is refused; the distance tier is never read. The plan the renders came from is kept
as NAME-plan.json.
"""
import argparse
import hashlib
import json
from math import cos, radians, sin
from pathlib import Path
import subprocess
import sys

import numpy as np

# Blender does not put the script's folder on the path; the tools' helpers live there.
sys.path.insert(0, str(Path(__file__).resolve().parent))

import rebuild_city_routes as routes  # noqa: E402
from check_city_full_release import PLACEMENT, decode, require  # noqa: E402

try:
    import bpy
    from mathutils import Vector
except ImportError:  # Plain Python plans the site; Blender renders it.
    bpy = None

DISTANCE = 40  # Metres from the site to the oblique camera.
ELEVATION = 35  # Degrees above the horizon for the oblique camera.
CUT = 3  # Metres above the site where the top view starts.
POST = 2.5  # Metres, height of the red site marker, below the top view's cut.
NODE_POST = (.06, 1.2)  # Metres, radius and height of a route node's post.
NODE_COLOURS = dict(chain=(.1, .85, .2, 1), garden=(.9, .1, .8, 1), other=(.95, .85, .1, 1))
SIZE = (1280, 960)
BLENDER = "blender"


# Plain Python: a verified plan.

def existing(path):
    require(path.is_file(), f"missing GLB {path}")
    return path


def site_height(city, east, south, radius):
    """The site cell's floor in metres, else the median floor within the radius."""
    floor = np.frombuffer(city.read("heights.bin"), "<i2")
    cm = int(floor[routes.bank.index((east, south))])
    if cm != routes.MISSING:
        return cm/100
    near = [int(floor[routes.bank.index((x, z))])
            for x in range(east-radius, east+radius+1) for z in range(south-radius, south+radius+1)]
    near = sorted(v for v in near if v != routes.MISSING)
    require(near, f"no floor within {radius} m of E{east} S{south}")
    return near[len(near)//2]/100


def detail_part(city, part):
    name = routes.model_name(part, routes.DETAIL)
    existing(city.path/name)
    routes.read_model(city, part)
    return dict(id=part["id"], file=str(city.path/name), sha256=part[routes.DETAIL]["sha256"],
                translation=[float(v) for v in part["translation"]])


def ramp_entry(ramp):
    """A ramp GLB beside a SHA256SUMS that lists it."""
    existing(ramp)
    raw = routes.release_root(ramp.parent).read(ramp.name)
    return dict(file=str(ramp), sha256=routes.bank.sha(raw))


def route_entry(route, east, south, radius):
    """A route overlay beside a SHA256SUMS that lists it, with its points in the site square."""
    require(route.is_file(), f"missing route {route}")
    raw = routes.release_root(route.parent).read(route.name)
    points = [p for p in decode(raw)["points"]
              if abs(p["point"][0]-east) <= radius and abs(p["point"][2]-south) <= radius]
    return dict(file=str(route), sha256=routes.bank.sha(raw), points=points)


def plan_site(city_path, east, south, radius, ramp=None, route=None):
    require(radius > 0, "radius must be positive")
    city = routes.release_root(city_path)
    box = (east-radius, south-radius), (east+radius, south+radius)
    parts = [detail_part(city, p) for p in decode(city.read(PLACEMENT))["parts"]
             if routes.touches(p["bounds"], box)]
    return dict(city_sums=city.sums, site=[east, south], radius=radius,
                up=site_height(city, east, south, radius), parts=parts,
                ramp=None if ramp is None else ramp_entry(ramp),
                route=None if route is None else route_entry(route, east, south, radius))


def run_blender(plan_path, out, name, azimuth):
    command = [BLENDER, "-b", "--factory-startup", "--python-exit-code", "1",
               "--python", str(Path(__file__).resolve()), "--",
               str(plan_path), str(out), name, str(azimuth)]
    done = subprocess.run(command, capture_output=True, text=True)
    require(done.returncode == 0, f"blender failed:\n{done.stdout[-3000:]}\n{done.stderr[-3000:]}")
    pictures = [out/f"{name}-{view}.png" for view in ("oblique", "top")]
    require(all(p.is_file() for p in pictures), "blender wrote no pictures")
    return pictures


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("city", type=Path)
    parser.add_argument("--east", type=int, required=True)
    parser.add_argument("--south", type=int, required=True)
    parser.add_argument("--radius", type=int, required=True)
    parser.add_argument("--name", required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--ramp", type=Path)
    parser.add_argument("--route", type=Path, help="a south-flights-route.json overlay")
    parser.add_argument("--azimuth", type=float, default=225)
    args = parser.parse_args()
    require(args.out.is_absolute() and args.out.is_dir(), "absolute existing --out folder")
    plan = plan_site(args.city, args.east, args.south, args.radius, args.ramp, args.route)
    plan_path = args.out/f"{args.name}-plan.json"
    plan_path.write_text(json.dumps(plan, indent=1, sort_keys=True) + "\n")
    for picture in run_blender(plan_path, args.out, args.name, args.azimuth):
        print(picture)


# Blender: import the planned GLBs and render the two views.

def blender_point(east, up, south):
    """City (east, up, south) in Blender's (x, y, z) after the glTF Y-up conversion."""
    return Vector((east, -south, up))


def verified(entry):
    raw = Path(entry["file"]).read_bytes()
    require(hashlib.sha256(raw).hexdigest() == entry["sha256"], f"stale hash {entry['file']}")
    return entry["file"]


def import_glb(entry, translation):
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=verified(entry))
    for obj in set(bpy.data.objects) - before:
        if obj.parent is None:
            obj.location += blender_point(*translation)


def material(name, colour):
    mat = bpy.data.materials.new(name)
    mat.diffuse_color = colour
    return mat


def site_post(plan):
    east, south = plan["site"]
    bpy.ops.mesh.primitive_cylinder_add(radius=.15, depth=POST,
                                        location=blender_point(east, plan["up"]+POST/2, south))
    bpy.context.object.data.materials.append(material("Site post", (.9, .05, .05, 1)))


def route_posts(route):
    """A thin post standing on every route node, coloured by what the node is."""
    verified(route)
    radius, height = NODE_POST
    looks = {kind: material(f"Route {kind}", colour) for kind, colour in NODE_COLOURS.items()}
    for node in route["points"]:
        east, up, south = node["point"]
        kind = "garden" if node["garden"] else "chain" if node["chain"] else "other"
        bpy.ops.mesh.primitive_cylinder_add(radius=radius, depth=height, vertices=12,
                                            location=blender_point(east, up+height/2, south))
        bpy.context.object.data.materials.append(looks[kind])


def scene_look(scene):
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.render.resolution_x, scene.render.resolution_y = SIZE
    scene.render.image_settings.file_format = "PNG"
    shading = scene.display.shading
    shading.light, shading.color_type = "STUDIO", "TEXTURE"
    shading.show_shadows, shading.show_cavity = True, True
    scene.world = bpy.data.worlds.new("Sky")
    scene.world.color = (.62, .7, .8)
    for mat in bpy.data.materials:
        principled = mat.node_tree.nodes.get("Principled BSDF") if mat.node_tree else None
        if principled is not None:
            mat.diffuse_color = principled.inputs["Base Color"].default_value


def camera(scene, location, target, near=.01, orthographic=None):
    data = bpy.data.cameras.new("Camera")
    if orthographic:
        data.type, data.ortho_scale = "ORTHO", orthographic
    data.clip_start, data.clip_end = near, 1000
    obj = bpy.data.objects.new("Camera", data)
    scene.collection.objects.link(obj)
    obj.location = location
    obj.rotation_euler = (target - location).to_track_quat("-Z", "Y").to_euler()
    scene.camera = obj
    return obj


def render(scene, path):
    scene.render.filepath = str(path)
    bpy.ops.render.render(write_still=True)


def render_plan(plan_path, out, name, azimuth):
    plan = json.loads(Path(plan_path).read_text())
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    for part in plan["parts"]:
        import_glb(part, part["translation"])
    if plan["ramp"]:
        import_glb(plan["ramp"], [0, 0, 0])
    site_post(plan)
    if plan["route"]:
        route_posts(plan["route"])
    scene_look(scene)
    east, south = plan["site"]
    target = blender_point(east, plan["up"], south)
    turn, lift = radians(azimuth), radians(ELEVATION)
    offset = Vector((sin(turn)*cos(lift), cos(turn)*cos(lift), sin(lift))) * DISTANCE
    camera(scene, target + offset, target, near=DISTANCE-plan["radius"])
    render(scene, Path(out)/f"{name}-oblique.png")
    top = camera(scene, target + Vector((0, 0, CUT)), target, orthographic=2*plan["radius"])
    top.rotation_euler = (0, 0, 0)
    render(scene, Path(out)/f"{name}-top.png")


def blender_main():
    plan, out, name, azimuth = sys.argv[sys.argv.index("--")+1:]
    render_plan(plan, out, name, float(azimuth))


if __name__ == "__main__":
    if bpy is None:
        main()
    else:
        blender_main()

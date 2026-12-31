#!/usr/bin/env python3
"""Reapply measured interior-only cuts after the exterior parts have been fitted."""

import argparse
from collections import defaultdict
import json
from pathlib import Path

import numpy as np

from .build import Overlay
from .carve import Volume, carve_part
from .fit import CUT_HALF_WIDTH, ROOM_HALF_WIDTH, SILL_TOP
from .survey import TIERS, model_path, register


# Candidate-03 readback locates these actual intrusions behind the door plane.
# Doors with only a forward obstruction belong to the separate approach fit.
INTRUSIONS = {
    "002": ("understory",), "003": ("understory",), "004": ("understory",),
    "007": ("island",), "010": ("rc-29-rotunda-base",),
    "023": ("island",), "025": ("tall-windows",),
    "043": ("understory",), "044": ("island", "island-seams"),
    "046": ("understory",), "052": ("island",),
    "056": ("island",), "057": ("island",), "058": ("island",),
    "059": ("island",), "060": ("island",), "061": ("island",),
    "063": ("north-works",),
    "075": ("island", "street-slopes-and-retaining-edges"),
}


def cuts_from(manifest):
    rooms = {room["id"]: room for room in manifest["rooms"]}
    cuts = defaultdict(list)
    for row in manifest["doors"]:
        targets = INTRUSIONS.get(row["id"])
        if not targets:
            continue
        scale = row["scale"]
        world = np.eye(4)
        world[:3, 0] = np.asarray(row["right"]) * scale
        world[:3, 1] = (0, scale, 0)
        world[:3, 2] = np.asarray(row["outward"]) * scale
        world[:3, 3] = row["origin"]
        room = rooms[row["room"]]
        old_bound = row["portal"]
        room_floor = (row["inside"][1] - row["origin"][1]) / scale
        left, rear, right, front = room["rectangles"][room["doors"].index(row["id"])]
        corners = np.array(((left, 0, rear), (right, 0, rear), (left, 0, front), (right, 0, front)))
        points = corners @ np.array(room["frame"])[:3, :3].T + np.array(room["frame"])[:3, 3]
        depths = (points - world[:3, 3]) @ world[:3, 2] / scale ** 2
        back = depths.min() - 0.025
        z_join = min(-0.55, old_bound["low"][2] + 0.10)
        upper = min(old_bound["high"][1], room["ceiling"])
        floor = min(SILL_TOP, room_floor) - 0.065
        # An overlap keeps floating-point corner slivers from surviving between the two boxes.
        inner = Volume(row["id"], world, (-ROOM_HALF_WIDTH + 0.03, floor, back),
                       (ROOM_HALF_WIDTH - 0.03, upper, z_join + 0.05))
        sill = Volume(row["id"], world, (-CUT_HALF_WIDTH, floor, z_join - 0.05),
                      (CUT_HALF_WIDTH, upper, -0.025))
        for target in targets:
            cuts[target].extend((sill, inner))
    return cuts


def serialize(cuts):
    return {
        part: [dict(door=cut.door, world=cut.door_world.tolist(), low=list(cut.low), high=list(cut.high))
               for cut in volumes] for part, volumes in sorted(cuts.items())
    }


def load_recipe(path):
    data = json.loads(path.read_text())
    if data["version"] != 1 or data.get("tier") not in (*TIERS, None):
        raise ValueError(f"{path}: unsupported interior cut recipe")
    cuts = {
        part: [Volume(row["door"], np.array(row["world"]), tuple(row["low"]), tuple(row["high"]))
               for row in rows] for part, rows in data["volumes"].items()
    }
    if any(volume.high[2] > -0.025 for rows in cuts.values() for volume in rows):
        raise ValueError(f"{path}: a cut extends past the inward boundary")
    return cuts, data.get("tier")


def compose_layout(path, layers):
    base = json.loads(path.read_text())
    keyed = {key: {row["id"]: row for row in base[key]} for key in ("doors", "rooms")}
    for layer in layers:
        layout = layer / "entrances.json"
        if not layout.is_file():
            continue
        data = json.loads(layout.read_text())
        for key, rows in keyed.items():
            rows.update({row["id"]: row for row in data[key]})
    return {key: list(rows.values()) for key, rows in keyed.items()}


def apply(city, other_overlays, output, cuts, only, selected_tier=None):
    parts = register(city)
    active = only or set(cuts)
    if not active <= cuts.keys():
        raise ValueError(f"unknown interior-cut parts {sorted(active - cuts.keys())}")
    output.mkdir()
    overlay = Overlay(city, output)
    tiers = (selected_tier,) if selected_tier else TIERS
    changes = {tier: {} for tier in tiers}
    for tier in tiers:
        for id in sorted(active):
            part = parts[id]
            source = model_path(city, part, tier).resolve()
            name = Path("city") / source.relative_to(city.resolve())
            actual = next((base / name for base in reversed(other_overlays) if (base / name).is_file()), source)
            model, cut = carve_part(actual, part["translation"], cuts[id])
            if cut:
                # The output path belongs to the city part, while the input bytes
                # may already contain the exterior fitting lane's changes.
                overlay.write(source, model.bytes(), fitted_source=actual)
                changes[tier][id] = cut
            print(f"{tier} {id}: {sum(cut.values())} interior fragments cut", flush=True)
    recipe = dict(version=1, volumes=serialize({part: cuts[part] for part in active}))
    if selected_tier:
        recipe["tier"] = selected_tier
    overlay.put("interior_cuts.json", recipe)
    overlay.put("changed_models.json", dict(files=overlay.models, cut_fragments=changes))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("city", type=Path)
    parser.add_argument("entries", type=Path, help="fitted entrances.json")
    parser.add_argument("output", type=Path)
    parser.add_argument("--layer", action="append", type=Path, default=[])
    parser.add_argument("--part", action="append", default=[])
    parser.add_argument("--recipe", type=Path, help="replay an exact inward-only recipe")
    parser.add_argument("--recipe-only", action="store_true")
    args = parser.parse_args()
    if args.output.exists() or args.city.resolve() in args.output.resolve().parents:
        parser.error("output must be new and outside the source city")
    if args.recipe and args.recipe_only:
        parser.error("--recipe and --recipe-only cannot be combined")
    cuts, tier = (load_recipe(args.recipe) if args.recipe else
                  (cuts_from(compose_layout(args.entries, args.layer)), None))
    if args.recipe_only:
        args.output.write_text(json.dumps(dict(version=1, volumes=serialize(cuts)), indent=2) + "\n")
    else:
        apply(args.city, args.layer, args.output, cuts, set(args.part), tier)


if __name__ == "__main__":
    main()

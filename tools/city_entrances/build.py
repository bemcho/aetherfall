#!/usr/bin/env python3
"""Build a private Rock City entrance overlay from a measured city and its survey."""

import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path

import numpy as np

from .carve import carve_part
from .fit import CITY_UNITS_PER_METRE, LOW_ROOMS, Reading, enclosed_clearance, fit_entry, fit_room
from .leaves import leaf_collision, split_doors
from .rooms import PAVING, STONE, add_mesh, choose_material, room_faces, threshold_faces
from .survey import DOOR_MODULE, RC_REGISTER, SOURCE_HOUSES, TIERS, Model, model_doors, model_path, register


MAX_OVERLAY_BYTES = 1_500_000_000
NEEDS_ROOM_CLEARANCE = LOW_ROOMS | {"001", "039", "063"}


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


class Overlay:
    def __init__(self, city, destination):
        self.city = city.resolve()
        self.dest = destination
        self.models = {}
        self.total_bytes = 0

    def write(self, source, data, fitted_source=None):
        relative = source.resolve().relative_to(self.city)
        self.total_bytes += len(data)
        if self.total_bytes > MAX_OVERLAY_BYTES:
            raise ValueError(f"{self.dest}: the entrance overlay exceeded {MAX_OVERLAY_BYTES} bytes")
        target = self.dest / "city" / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open("xb") as file:
            file.write(data)
        self.models[f"city/{relative.as_posix()}"] = dict(
            base_sha256=digest(fitted_source or source), sha256=hashlib.sha256(data).hexdigest(), bytes=len(data))

    def put(self, name, data):
        with (self.dest / name).open("x") as file:
            file.write(json.dumps(data, indent=2, allow_nan=False) + "\n")


def prepare(city, survey, chosen):
    pin = survey.get("base_register_sha256")
    if pin is not None and digest(city / RC_REGISTER) != pin:
        raise ValueError(f"{city}: this survey belongs to another city register")
    parts = register(city)
    doors_part = parts[DOOR_MODULE]
    houses = json.loads(SOURCE_HOUSES.read_text())
    doors = model_doors(Model(model_path(city, doors_part, TIERS[0])), doors_part, houses)
    if chosen:
        if not chosen <= doors.keys():
            raise ValueError(f"unknown doors {sorted(chosen - doors.keys())}")
        buildings = {doors[id].house for id in chosen}
        doors = {id: door for id, door in doors.items() if door.house in buildings}
    out = defaultdict(list)
    for door in doors.values():
        for tier in TIERS:
            old = survey["tiers"][tier][door.id]
            if old["house"] != door.house or not np.array_equal(old["world"], door.world):
                raise ValueError(f"{tier} survey is out of date for door {door.id}")
        out[door.house].append(fit_entry(Reading(survey, door)))
    return parts, out


def put_room(model, placement, room, entries):
    translation = placement["translation"]
    wall = choose_material(model, STONE)
    paving = choose_material(model, PAVING)
    liner = room_faces(room, wall, paving)
    add_mesh(model, f"entrance-room-{room.id}", liner.primitives(
        model, translation, [entry.liner_cut for entry in entries]))
    for entry in entries:
        landing = threshold_faces(entry, wall, paving)
        add_mesh(model, f"entrance-threshold-{entry.door.id}", landing.primitives(model, translation, ()))


def build(city, output, survey, chosen=(), shell_basis=None):
    parts, houses = prepare(city, survey, set(chosen))
    overlay = Overlay(city, output)
    output.mkdir()
    rooms = {id: fit_room(entries) for id, entries in houses.items()}
    cuts = defaultdict(list)
    for id, entries in houses.items():
        for entry in entries:
            cuts[id].append(entry.carve)
            for other in entry.surroundings:
                cuts[other].append(entry.carve)
        if len(entries) > 1 or entries[0].door.id in NEEDS_ROOM_CLEARANCE:
            cuts[id].extend(enclosed_clearance(rooms[id]))
    cut_log = {}
    for tier in TIERS:
        if shell_basis is None:
            source = model_path(city, parts[DOOR_MODULE], tier)
            overlay.write(source, split_doors(source))
        for id, volumes in sorted(cuts.items()):
            part = parts[id]
            source = model_path(city, part, tier)
            model, cut_log[tier, id] = carve_part(source, part["translation"], volumes)
            if id in houses:
                put_room(model, part, rooms[id], houses[id])
            if cut_log[tier, id] or id in houses:
                reference = None
                if shell_basis is not None:
                    prior = shell_basis / "city" / source.resolve().relative_to(city.resolve())
                    if prior.is_file():
                        reference = prior
                overlay.write(source, model.bytes(), fitted_source=reference)
        print(f"{tier}: finished {len(houses)} buildings across {len(cuts)} wall modules", flush=True)
    entries = [entry for group in houses.values() for entry in group]
    missing = [(tier, entry.door.id) for tier in TIERS for entry in entries
               if not cut_log[tier, entry.door.house].get(entry.door.id)]
    if missing:
        raise ValueError(f"these registered walls were not intersected: {missing}")
    overlay.put("entrances.json", dict(version=1, city_units_per_metre=CITY_UNITS_PER_METRE,
                leaf_profiles=leaf_collision(), doors=[entry.manifest() for entry in entries],
                rooms=[dict(id=id, doors=[e.door.id for e in houses[id]], frame=room.world.tolist(),
                            rectangles=room.rectangles, floor=room.floor, ceiling=room.ceiling)
                       for id, room in rooms.items()]))
    overlay.put("changed_models.json", dict(base_register_sha256=digest(city / RC_REGISTER),
                files=overlay.models, cut_fragments={tier: {id: cut_log[tier, id] for id in sorted(cuts)}
                                                     for tier in TIERS}))
    print(f"{len(entries)} framed entrances, {len(rooms)} rooms, {overlay.total_bytes} overlay bytes")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("city", type=Path, help="directory owning modules and the city register")
    parser.add_argument("survey", type=Path, help="JSON written by survey.py for both tiers")
    parser.add_argument("output", type=Path, help="new private overlay directory outside the city")
    parser.add_argument("--door", action="append", metavar="NNN", help="limit room fitting to this door's building")
    parser.add_argument("--shell-basis", type=Path, help="existing fitted overlay whose selected rooms are replaced")
    args = parser.parse_args()
    if args.output.exists() or args.city.resolve() in args.output.resolve().parents:
        parser.error("output must be a new directory outside the source city")
    if args.shell_basis is not None and not args.door:
        parser.error("--shell-basis requires one or more explicitly selected doors")
    build(args.city, args.output, json.loads(args.survey.read_text()), args.door or (), args.shell_basis)


if __name__ == "__main__":
    main()

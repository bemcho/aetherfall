"""Compare pinned Rock City roofs offline. Run with -B BASELINE_CITY CANDIDATE_CITY.

Boxes are [west, north, east, south, foot, top] in half-metres (XZ) and
absolute centimetres (Y). Only explicit baseline sources are in scope.
"""

import argparse
from collections import Counter
import json
import math
from pathlib import Path
import re

import check_city_full_release as release
from check_city_full_release import require
import city_layout_baseline as layout


HOUSE = "weigh-house"
MESH = "modules/detail/weigh-house.glb"


def sources():
    inputs = release.decode((layout.TOOLS / "city_layout_inputs.json").read_bytes())
    ids = inputs["roof_sources"]
    require(len(ids) == len(set(ids)) == 88 and
            layout.digest(("\n".join(ids) + "\n").encode()) == layout.ORDER,
            "unexpected roof source order")
    places = layout.unique_index(inputs["places"], "name")
    owned = [p for p in places.values() if p["source"] is not None]
    owned.extend(dict(source=s, name="WeighHouse") for s in inputs["weigh_house_annexes"])
    owners = {s: p["name"] for s, p in layout.unique_index(owned, "source").items()}
    require(len(owners) == 12 and owners.keys() - set(ids) == {HOUSE}
            and owners[HOUSE] == "WeighHouse", "unexpected roof ownership")
    return ids, owners


def index(document):
    rows = document["parts"]
    require(isinstance(rows, list) and all(
        isinstance(row, dict) and isinstance(row.get("id"), str)
        and re.fullmatch("[a-z0-9_-]+", row["id"]) for row in rows
    ), "invalid parts")
    return layout.unique_index(rows, "id")


def load(city, *, candidate):
    city = city.absolute()
    register = release.REGISTER if candidate else "release-51e4bd78/parts.json"
    for name in (register, release.PLACEMENT, MESH):
        require(".." not in city.parts and not any(p.is_symlink() for p in (city / name).parents),
                "unsafe city path")
    pin = release.PINS[release.PLACEMENT] if candidate else layout.PLACEMENT
    register_pin = release.PINS[register] if candidate else layout.REGISTER
    parts = index(release.decode(release.read(city / release.PLACEMENT, pin)))
    manifest = release.decode(release.read(city / register, register_pin))
    records = index(manifest)
    require(parts.keys() == records.keys() and HOUSE in parts, "inconsistent inventory")
    if candidate:
        require(manifest["placement_sha256"] == pin and records == parts,
                "inconsistent candidate register")
    for row in parts.values():
        release.vector(row["translation"])
        bounds = row["bounds"]
        for side in ("min", "max"):
            release.vector(bounds[side])
        require(all(a <= b for a, b in zip(bounds["min"], bounds["max"])), "inverted bounds")

    detail = records[HOUSE]["detail"]
    digest = detail["sha256"]
    # The candidate register itself is pinned, including its full detail digest.
    require(candidate or digest == layout.DETAIL, "baseline mesh pin mismatch")
    require(detail["file"] == "../" + MESH and all(
        parts[HOUSE]["detail"][key] == detail[key] for key in ("file", "bytes", "triangles")
    ), "inconsistent WeighHouse detail")
    raw = release.read(city / MESH, digest, detail["bytes"])
    triangles = layout.detail_triangles(raw, parts[HOUSE])
    require(len(triangles) == detail["triangles"], "unexpected triangle count")
    tiles = list(layout.tiles(triangles))
    require(tiles and (candidate or len(tiles) == 376), "unexpected WeighHouse coverage")
    return parts, tiles


def box(roof):
    return (*roof.low, *roof.high, 160000 + math.floor(100 * roof.bottom),
            160000 + math.ceil(100 * roof.top))


def compare_boxes(ids, owners, before, after):
    old = layout.unsplit(ids, before, owners)
    new = {r.source: box(r) for r in layout.unsplit([s for s in ids if s in after], after, owners)}
    result = {"owned": [], "unowned": []}
    for roof in old:
        previous = box(roof)
        current = new.get(roof.source)
        if previous != current:
            result["owned" if roof.owner else "unowned"].append(dict(
                id=roof.source, owner=roof.owner, baseline=previous, candidate=current,
                status="unresolved" if current is None else "changed"))
    return result


def compare_tiles(before, after):
    def footprints(rows):
        return release.unique((b[:4], b[4:]) for b in map(box, rows))

    old, new = footprints(before), footprints(after)
    common = sorted(old.keys() & new.keys())

    def distribution(axis):
        counts = Counter(new[k][axis] - old[k][axis] for k in common)
        return dict(sorted(counts.items()))

    return dict(baseline=len(old), candidate=len(new), matched=len(common),
                lost=[k + old[k] for k in sorted(old.keys() - new.keys())],
                added=[k + new[k] for k in sorted(new.keys() - old.keys())],
                foot_delta_cm=distribution(0), top_delta_cm=distribution(1))


def compare(baseline, candidate):
    ids, owners = sources()
    old, old_tiles = load(baseline, candidate=False)
    new, new_tiles = load(candidate, candidate=True)
    return dict(box_order="west north east south (half-metres), foot top (absolute cm)",
                sources=len(ids), boxes=compare_boxes(ids, owners, old, new),
                WeighHouse=compare_tiles(old_tiles, new_tiles))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    print(json.dumps(compare(args.baseline, args.candidate)))

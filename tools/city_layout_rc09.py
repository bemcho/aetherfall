"""Offline RC-09 v2 refit. Read-only unless --publish is given."""
import argparse
import csv
import json
import os
from pathlib import Path

import numpy as np

import city_layout_baseline as base
import city_layout_roof_delta as delta
import check_city_full_release as release
from check_city_full_release import require

REPORTS = Path.home() / "Projects/RustWorld/aetherfall.worktrees/reports"
OUTPUT = REPORTS / "city-rc09-release-refit-2c4e6706"
CROWNS = Path.home() / "Projects/agentic/archive/Aetherfall/models/studies/rock-city/master-fit/crowns"
INVENTORY = REPORTS / "rc09-release-inventory-2c4e6706"
STREETS = REPORTS / "city-streets-layer-continuity-2c4e6706"
STUDY = CROWNS / "rc09-100e2156-v2"


def sources():
    for root, pin in [
        (INVENTORY, "7b690c1bec277d53fcfd5e894c73ebb596fb8a3dc4a66f66a076fd1c636dfc20"),
        (STREETS, "50a1295efed1335abcd08d33cdf4abef0f78fa857197ae7b1c56dbd2a33a9122"),
        (STUDY, "d6dc4d4cc8e4c892f3b087a335a762b1e4d488e3b71730106c18b0dc18f2baa4"),
    ]:
        release.read(root / "SHA256SUMS", pin)
    review = release.decode(release.read(STREETS / "release.json",
        "38fd471826c1027602da4815c8402d65038ad24fa816c8d76a64e281e98c45df"))
    require(review["placement"] == release.RC09[release.PLACEMENT]
            and review["floor"] == release.RC09["heights.bin"]
            and review["activation_enabled"] is review["walkers_enabled"] is False,
            "wrong floor review")
    raw = release.read(INVENTORY / "sources.tsv",
                       "b51ded081ac4df87e3a77fba1bf0e70283dbb8f99a0d10fab12570d317cbe5ef")
    rows = base.unique_index(csv.DictReader(raw.decode().splitlines(), delimiter="\t"), "logical_path")
    require(len(rows) == 425, "source count")
    paths = {name: Path(row["source"]) for name, row in rows.items()}
    for key, path in paths.items():
        require(path.resolve(strict=True) == path and
                (path.is_relative_to(CROWNS) or path == STREETS / "floor.i16le"),
                f"unsafe source {key}")
    return paths


def clipped(triangles, box):
    """Clip crossing faces to the study volume, excluding point and line contacts."""
    low, high = np.array(box)
    hits = ((triangles.max(1) >= low) & (triangles.min(1) <= high)).all(1)
    faces = triangles[hits]
    inside = ((faces >= low) & (faces <= high)).all((1, 2))
    yield from faces[inside]
    for face in faces[~inside]:
        polygon = list(face)
        for side, sign in ((low, 1), (high, -1)):
            for axis, bound in enumerate(side):
                if not polygon:
                    break
                result = []
                prev = polygon[-1]
                for point in polygon:
                    a = sign * (prev[axis] - bound)
                    b = sign * (point[axis] - bound)
                    if a * b < 0:
                        result.append(prev + (point - prev) * (a / (a - b)))
                    if b >= 0:
                        result.append(point)
                    prev = point
                polygon = result
        if len(polygon) >= 3:
            edges = np.array(polygon[1:]) - polygon[0]
            if np.linalg.norm(np.cross(edges[:-1], edges[1:])) > 1e-8:
                yield np.clip(polygon, low, high)


def select(name, triangles, box):
    low, high = np.array(box)
    if name == "west-arcade-slab":
        # South face covers the authored slab, with one extra metre on the west.
        face = triangles[326:328]
        corners = [[-78, 7, 142], [-47, 7, 142], [-47, 36, 142], [-78, 36, 142]]
        require(np.array_equal(face, np.array(corners)[[[0, 1, 2], [0, 2, 3]]]),
                "unresolved west arcade face")
        return face
    if name == "great-stair-annex":
        # Broad upward paving only, bounded by the 36 m and 57 m landings.
        lo, hi = triangles.min(1), triangles.max(1)
        normal = np.cross(triangles[:, 1] - triangles[:, 0], triangles[:, 2] - triangles[:, 0])
        width, rise, depth = (hi - lo).T
        # Half/full treads and landings. Narrow caps on railings at the
        # switchbacks also face up but measure 320, 335, 390 or 430 mm deep.
        paving = np.isin(np.rint(depth * 1000), [305, 594, 609, 4000, 15000])
        return triangles[((lo >= low) & (hi <= high)).all(1) & (normal[:, 1] > 0)
                         & (rise == 0) & (width > 2.5) & paving]
    return list(clipped(triangles, box))


def replacements(specs, meshes):
    bounds, proof = {}, {}
    for old, (name, modules, box) in specs.items():
        evidence = proof[old] = {"replacement": name, "window": box}
        for tier in release.TIERS:
            counts, points = {}, []
            for module in modules:
                faces = select(name, meshes[tier, module], box)
                require(len(faces), f"unresolved {old} {tier} {module}")
                counts[module] = len(faces)
                points.append(np.concatenate(faces))
            vertices = np.concatenate(points)
            extent = [vertices.min(0).tolist(), vertices.max(0).tolist()]
            evidence[tier] = {"faces": counts, "extent": extent}
            if name == "west-arcade-slab":
                extent = box
            if name == "great-stair-annex":
                triangles = vertices.reshape(-1, 3, 3)
                normals = np.cross(triangles[:, 1] - triangles[:, 0],
                                   triangles[:, 2] - triangles[:, 0])
                area = float(normals[:, 1].sum() / 2)
                levels = len(np.unique(vertices[:, 1]))
                require(extent == box and area == 50 * 54 and levels == 129,
                        "unresolved stair landings")
                evidence[tier].update(levels=levels, projected_area_m2=area)
            if tier == "detail":
                bounds[name] = {"bounds": dict(zip(("min", "max"), extent))}
    return bounds, proof


def floor_checks(grid, inputs):
    fields = {"notice_board": (6, 1), "season_board": (13, 2),
              "kite_m": (0, 0), "plaza_m": (10, 10), "cradle_door": (0, 0)}
    points = dict(inputs)
    for place in inputs["places"]:
        if place["source"] is None:
            fields[place["name"]] = tuple((n - 1)//2 for n in place["size_m"])
            points[place["name"]] = place["centre_m"]
    # The centre is row/column zero in play_spots. The gate ends 8 m
    # inside the plaza; the two hall spurs and main stair are farther south.
    require(inputs["plaza_radius_m"] - 8 >= 3 + 2 + 10, "play lane clearance")
    require(np.count_nonzero(grid != -32768) == 225806, "wrong measured floor")
    require(np.all(grid[526:721, 492:499] != -32768), "stair floor hole")
    result = {}
    for key, (w, h) in fields.items():
        x, z = points[key]
        require(abs(x)+w <= 492 and abs(z)+h <= 380, f"outside floor {key}")
        patch = grid[380+z-h:381+z+h, 492+x-w:493+x+w]
        require(patch.min() > -32768, f"floor hole {key}")
        result[key] = dict(centre=[x, z], half_size=[w, h],
                           range_cm=[int(patch.min()), int(patch.max())])
    return result


def generate(paths):
    parts = base.unique_index(release.decode(release.read(
        paths[release.PLACEMENT], release.RC09[release.PLACEMENT]))["parts"], "id")
    grid = np.frombuffer(release.read(paths["heights.bin"], release.RC09["heights.bin"]),
                         "<i2").reshape(761, 985)
    inputs = release.decode(release.read(base.TOOLS / "city_layout_inputs.json",
        "27ec9ced9b1dd7990506c21052700f45544bf14a97c7e312b02a0eed4de21fa4"))
    template = release.read(base.TOOLS.parent / "data/home/table.ron",
        "fb0c140ce05fe85b832150c335f1a6fa62bc63b310697e8df03f28d7e6fca323").decode()
    updates = release.decode((base.TOOLS / "city_layout_rc09_inputs.json").read_bytes())
    specs = updates.pop("replacements")
    prior = release.decode(release.read(CROWNS / "label-ownership-4f018c1a-v2/ownership.json",
        "232d500e6fca4d6b92387d8afaf80de45686072d86f4842bf9793f13cfd38991"))
    host = prior["bindings"]["rc-11"]
    require(all(updates[key] == host[key] for key in ("first_name_m", "name_spacing_m", "plaque"))
            and updates["library_marker"] == host["library_marker"]["point_m"],
            "unresolved west arcade anchors")
    for binding in prior["bindings"].values():
        _, modules, box = specs[binding["legacy"]]
        require(modules == binding["sources"], "unresolved source group")
        if binding["owner"] is None:
            require(all(binding["selection"][tier]["selection_box"] == box
                        for tier in release.TIERS), "unresolved occluder window")
    inputs.update(updates)
    ids = inputs["roof_sources"]
    require(set(ids) - parts.keys() == specs.keys(), "unresolved retired roof")
    meshes = {}
    for module in sorted({m for _, modules, _ in specs.values() for m in modules}):
        part = parts[module]
        for tier in release.TIERS:
            entry = part[tier]
            raw = release.read(paths[entry["file"][3:]], entry["sha256"], entry["bytes"])
            meshes[tier, module] = base.detail_triangles(raw, part)
    fragments, proof = replacements(specs, meshes)
    tiles = list(base.tiles(meshes["detail", "weigh-house"]))
    old, old_tiles = delta.load(Path.home() / ".local/share/aetherfall/city", candidate=False)
    reviewed = release.decode(release.read(INVENTORY / "roof-delta.json",
        "23f5e2bad71f82d7aaf019d6b5625fee7cdb1c86fd9ccbca1ad7ea76b1762a91"))
    measured = dict(boxes=delta.compare_boxes(*delta.sources(), old, parts),
                    WeighHouse=delta.compare_tiles(old_tiles, tiles))
    for key, value in measured.items():
        require(json.loads(json.dumps(value)) == reviewed[key], f"unreviewed {key} delta")
    parts.update(fragments)

    def current(source):
        return specs[source][0] if source in specs else source

    owners = {}
    for place in inputs["places"]:
        if place["source"]:
            place["source"] = current(place["source"])
            owners[place["source"]] = place["name"]
        if place["name"] == "TallyWall":
            slab = host["slab"]
            place.update(centre_m=slab["centre_m"], size_m=slab["size_m"][:2])
    for annex in inputs["weigh_house_annexes"]:
        owners[current(annex)] = "WeighHouse"
    roofs = base.unsplit([current(key) for key in ids], parts, owners)
    require(len(roofs) == 88 and sum(r.owner is None for r in roofs) == 77, "ownership")

    floor = floor_checks(grid, inputs)
    plaque = inputs["plaque"]
    table = "\n".join([
        "// Rock City 2c4e6706, metres east and south from the root.",
        "(",
        f"    table: {base.gameplay(template, inputs, parts, grid)},",
        f"    plaque: (place: {plaque['place']}, centre_m: {tuple(plaque['centre_m'])}, "
        f"size_m: {tuple(plaque['size_m'])}, foot_cm: {plaque['foot_cm']}),",
        "    // Footprint corners in half-metres. Absolute altitudes in metres.",
        "    roofs: [",
        *map(base.roof_line, roofs + tiles),
        "    ],", ")", "",
    ]).encode()
    x, z, altitude = inputs["first_name_m"]
    return table, dict(replacements=proof, floor=floor, districts=inputs["districts"],
                       tile_measurements=reviewed["WeighHouse"], places=inputs["places"],
                       plaque=plaque, library_marker=inputs["library_marker"],
                       names=[[x, z, altitude - inputs["name_spacing_m"] * i]
                              for i in range(9)],
                       roofs=len(roofs), tiles=len(tiles), unresolved=[],
                       placement=release.RC09[release.PLACEMENT], heights=release.RC09["heights.bin"],
                       table=base.digest(table), runtime_verified=False)


def artifacts(stage=None):
    paths = sources()
    rows, pins = release.rc_payloads(paths)
    require(paths.keys() == pins.keys(), "mixed archive")
    # The 2a contract retains exactly the reviewed retirement and exclusion
    # policy. Reproduce the pinned register without importing old navigation.
    control = CROWNS / "navigation-0a1bc7ae5992-v2/city"
    register = release.decode(release.read(control / release.REGISTER, release.PINS[release.REGISTER]))
    register.update(parts=rows, placement_sha256=pins[release.PLACEMENT])
    raw = (json.dumps(register, indent=2) + "\n").encode()
    require(len(raw) == release.RC_REGISTER_SIZE and base.digest(raw) == release.RC_REGISTER_PIN,
            "unresolved register")
    release.rc_register(raw, rows)
    table, report = generate(paths)
    report["register"] = base.digest(raw)
    require(report["table"] == release.RC_TABLE, "unexpected generated table")
    report["stage_verified"] = stage is not None
    if stage is not None:
        final = release.check_rc09(stage, candidate=table)
        partial = release.read(stage / release.SUMS,
            "dd395230bc0fd8815071defb98f8a0cf82f2463a94bea1322270ccef4ffba609")
        # Independent assembly check: insert just the table into the
        # reviewed list, then compare with the full payload reconstruction.
        lines = partial.splitlines(keepends=True)
        lines.append(release.checksum_bytes({release.TABLE: report["table"]}))
        assembled = b"".join(sorted(lines, key=lambda line: line[66:]))
        require(len(lines) == 428 and base.digest(assembled) == final, "assembly drift")
        report.update(stage_sums_sha256=base.digest(partial), assembled_sums_sha256=final)
        require(generate(release.rc_files(stage))[0] == table, "stage refit differs")
    files = {release.TABLE: table,
             "refit.json": (json.dumps(report, sort_keys=True, indent=2) + "\n").encode()}
    files[release.SUMS] = release.checksum_bytes({k: base.digest(v) for k, v in files.items()})
    return files


def publish(files):
    require(OUTPUT.resolve() == OUTPUT, "unsafe output path")
    OUTPUT.mkdir(mode=0o700, exist_ok=True)
    directory = os.open(OUTPUT, os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        info = os.fstat(directory)
        require(info.st_uid == os.getuid() and info.st_mode & 0o777 == 0o700,
                "private output must be owned and mode 0700")
        # Managed workspaces expose empty read-only guard mounts here.
        require(set(os.listdir(directory)) <= {".git", ".agents", ".aws", ".codex"},
                "output is not fresh")
        for key in (release.TABLE, "refit.json", release.SUMS):
            fd = os.open(key, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW,
                         0o600, dir_fd=directory)
            with os.fdopen(fd, "wb") as stream:
                stream.write(files[key])
            release.read(OUTPUT / key, base.digest(files[key]))
    finally:
        os.close(directory)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stage", type=Path, help="verified 2a root for in-memory preflight")
    action = parser.add_mutually_exclusive_group()
    action.add_argument("--publish", action="store_true")
    action.add_argument("--readback", action="store_true")
    args = parser.parse_args()
    files = artifacts(args.stage)
    if args.publish:
        publish(files)
    if args.readback:
        require(OUTPUT.resolve(strict=True) == OUTPUT, "unsafe readback path")
        for key, raw in files.items():
            release.read(OUTPUT / key, base.digest(raw))
    print(files[release.SUMS].decode(), end="")
    print("Stage preflight passed" if args.stage else "Archive only. Stage readback pending.")


if __name__ == "__main__":
    main()

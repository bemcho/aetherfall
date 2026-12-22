"""Private offline stairs study:

    rebuild_city_stairs.py CROWNS --bank BANK [--write OUTPUT]

All paths are absolute. BANK is the bank stage's folder."""
import argparse
import csv
import re
from collections import Counter, defaultdict, deque
from itertools import pairwise
import os
import stat
import struct

import numpy as np

import audit_city_bank_sections as audit
import classify_city_bank as prior
import rebuild_city_bank as bank
from check_city_full_release import TIERS, decode, require
from rebuild_city_bank import checked, dump, index, position, sha

STUDY = "stairs-4f018c1a-v2"
PIN = "81c455e07b7b43e4abec9e37b2197c84acee88145cf9b1f24727f81f9a364bb8"
PLACEMENT = "100e215624b7b05841383c82a83ce65e604a7e6ca8e3c8d11c7d8d158fcb96b1"
ROUTES = "308a95514a8d7403545b5704e5f409c7cac00c6a48e5f3aa7d264bb2f2515f14"
SECTIONS = "d576c3be384837d7dff33e94e84fde8a4ed7988d5b08dd4bc5256c859426e5e6"
SUMS = "6f8531eab963fb608530975d7731f5d2571c8d06777790e08ce25a1eda415683"
CHANGED = {"great-stair", "side-stairs", "island"}
FILES = (*bank.FILES[:3], "sections.json", "release.json", "SHA256SUMS")
FLAGS = dict(private=True, complete=False, walkers_enabled=False, activation_enabled=False)


def rebuilt_bank(root, bank_folder):
    """The bank release rebuilt from the crowns, which the given folder must hold."""
    base, points = bank.build(root, bank.inputs(root))
    bank.readback(base, points)
    require(sha(base["SHA256SUMS"]) == prior.RELEASE, "bank pin")
    bank.require_rebuilt(bank_folder, base)
    return base, points


def inputs(root, bank_folder):
    base, points = rebuilt_bank(root, bank_folder)
    rows, old, modules = audit.load(root)
    require(bank.inventory(audit.OUTPUT, SUMS) == {"sections.json": SECTIONS}, "section pin")
    raw = checked(audit.OUTPUT / "sections.json", SECTIONS)
    audit.readback(raw, rows)
    records = decode(raw)["records"]
    study = root / STUDY
    listing = bank.inventory(study, PIN)
    for name, digest in listing.items():
        checked(study / name, digest)
    manifest = decode(checked(study / "manifest.json", listing["manifest.json"]))
    pins = manifest["base_checksums"]
    v1 = STUDY[:-1]+"1"
    require(pins == {**bank.LISTS, v1: pins[v1]} and manifest["base"] == bank.PLACEMENT
            and manifest["classification"] == listing["classification.json"] == audit.CLASSIFICATION
            and manifest["placement"] == listing["placement.json"] == PLACEMENT
            and manifest["evidence"]["routes.json"] == listing["routes.json"] == ROUTES
            and set(manifest["changed"]) == CHANGED, "study ancestry")
    checked(root / v1 / "SHA256SUMS", pins[v1])
    checked(root / v1 / "placement.json", manifest["prior_study"])
    placement = checked(study / "placement.json", PLACEMENT)
    parts = decode(placement)["parts"]
    resolution = decode(checked(study / "resolution.json", manifest["evidence"]["resolution.json"]))
    resolver = decode(base["release.json"])["resolver"]
    require(resolution["placement"] == PLACEMENT and resolution["water"] == manifest["water"]
            == bank.PINS[bank.FLOW] and len(parts) == 191, "water or placement")
    paths, maps = {}, {}
    for part, before in zip(parts, old, strict=True):
        key = part["id"]
        require(all(part[k] == before[k] for k in ("id", "translation", "bounds")), "part moved")
        for tier in TIERS:
            entry = part[tier]
            rel = f"modules/{tier}/{key}.glb"
            changed = key in CHANGED
            require(entry["file"] == "../"+rel and
                    (entry["sha256"] != before[tier]["sha256"] if changed else entry == before[tier]),
                    "unexpected replacement")
            path = rel if changed else "../"+modules[rel]
            paths[path] = entry["sha256"]
            source = STUDY+"/"+rel if changed else modules[rel]
            modules[rel] = source
            data = checked(root / source, entry["sha256"])
            require(len(data) == entry["bytes"] and data[:4] == b"glTF", "GLB")
            size = struct.unpack_from("<I", data, 12)[0]
            for image in decode(data[20:20+size]).get("images", []):
                if "uri" in image:
                    uri = image["uri"]
                    require(re.fullmatch(r"\.\./maps/[a-z0-9_-]+\.png", uri), "map URI")
                    name = "modules/"+uri[3:]
                    maps[path.split("modules/")[0]+name] = resolver["maps"][bank.NAV+"/city/"+name]
    require(len(paths) == 382 and paths == resolution["resolved_paths"] and
            len(maps) == 103 and maps == resolution["maps"], "resolution")
    resolver["maps"] = {}
    for name, digest in maps.items():
        target = name[3:] if name.startswith("../") else STUDY+"/"+name
        checked(root / target, digest)
        resolver["maps"][target] = digest
    resolver.update(modules=modules, lists={**pins, STUDY: PIN}, manifest=listing["manifest.json"])
    routes = decode(checked(study / "routes.json", ROUTES))
    source = decode(checked(prior.OUTPUT / "classification.json", audit.CLASSIFICATION))
    return placement, parts, resolver, base, points, routes, source["records"], records


def edge(a, b):
    return min(a, b), max(a, b)


def correspondence(route, source):
    old, offsets = route["old_xz"], route["correspondence"]
    require(len(old) == len(offsets) == len(route["old_intervals"])+1
            and offsets == [round(i*len(route["intervals"])/(len(old)-1)) for i in range(len(old))]
            and offsets[0] == 0 and offsets[-1] == len(route["intervals"])
            and all(a < b for a, b in pairwise(offsets)), "station coverage")
    for i, row in enumerate(route["old_intervals"]):
        keys = tuple(row["ids"])
        rec = source[keys]
        j, k = row["old_station_m"]
        a, b = row["new_station_m"]
        require(sorted((j, k)) == [i, i+1] and [a, b] == [offsets[j], offsets[k]]
                and [old[j], old[k]] == [rec["samples"][h]["xz"] for h in (0, -1)]
                and list(map(index, (old[j], old[k]))) == list(keys)
                and row["source_status"] == rec["status"] and row["source_group"] == rec["group"]
                and row["old_status"] == "retire" and row["use_original"] is False, "old mapping")
        for h in range(min(a, b), max(a, b)):
            arc = route["intervals"][h]
            require(arc["station_m"] == [h, h+1] and arc["ids"] == row["ids"]
                    and arc["source_group"] == rec["group"] and arc["section"]
                    and arc["kind"] in ("landing", "run")
                    and arc["directed_step"] == (1 if b > a else -1), "directed mapping")


def network(routes, records):
    source = {tuple(r["ids"]): r for r in records}
    nodes, owners, mapped = defaultdict(set), defaultdict(set), defaultdict(list)
    refs, paths = {}, {}
    for name, route in routes.items():
        require(route["old_length_m"] == len(route["old_xz"])-1 and
                route["new_length_m"] == len(route["points"])-1, "length")
        correspondence(route, source)
        ids = paths[name] = list(map(index, route["points"]))
        require(len(ids) == len(route["intervals"])+1 == len(set(ids)) and
                route["alternate_of"] == ("great-2" if name == "great-mirror" else None), "path")
        for i, key in enumerate(ids):
            nodes[key].add(name)
            ys = tuple(route[t][i] for t in TIERS)
            require(refs.setdefault(key, ys) == ys, "shared height")
        for a, b in pairwise(ids):
            require(sum(abs(x-y) for x, y in zip(position(a), position(b))) == 1, "shortcut")
            owners[edge(a, b)].add(name)
        for row in route["old_intervals"]:
            a, b = row["new_station_m"]
            step = 1 if b > a else -1
            mapped[tuple(row["ids"])].append(dict(route=name, stations=[a, b],
                                                  path=[ids[i] for i in range(a, b+step, step)]))
    arcs = []
    for name, ids in paths.items():
        route = routes[name]
        for key, names in zip(ids, route["station_routes"], strict=True):
            require(sorted(names) == sorted(nodes[key]), "station ownership")
        for (a, b), arc in zip(pairwise(ids), route["intervals"], strict=True):
            require(sorted(arc["shared_with"]) == sorted(owners[edge(a, b)]-{name}), "shared")
            arcs.append(dict(arc, route=name, directed=[a, b][::arc["directed_step"]]))

    def mirror(name):
        return [r["ids"] for r in routes[name]["old_intervals"]]

    require(len(routes) == 11 and len(nodes) == 727 and len(owners) == 721 and len(arcs) == 964
            and sum(bool(a["shared_with"]) for a in arcs) == 420
            and sum(a["route"] != "great-mirror" for a in arcs) == 833
            and sum(a["route"] != "great-mirror" and a["source_group"] == "3d_assets"
                    for a in arcs) == 484
            and len(mapped) == 297 and sum(map(len, mapped.values())) == 336
            and len(mirror("great-2")) == 39 and mirror("great-2") == mirror("great-mirror")
            and Counter(source[k]["group"] for k in mapped) == {"offline": 119, "3d_assets": 178}
            and len({edge(*k) for k in mapped} & owners.keys()) == 87, "coverage")
    return refs, sorted(owners), arcs, mapped


def forest(edges):
    adjacent = defaultdict(set)
    for a, b in edges:
        adjacent[a].add(b)
        adjacent[b].add(a)
    parents, components = {}, []
    for root in sorted(adjacent):
        if root in parents:
            continue
        parents[root] = None
        queue = deque([root])
        count = degree = 0
        while queue:
            a = queue.popleft()
            count += 1
            degree += len(adjacent[a])
            for b in sorted(adjacent[a]):
                if b not in parents:
                    parents[b] = a
                    queue.append(b)
        components.append(dict(root=root, nodes=count, edges=degree//2))
    return parents, components


def nearby(root, parts, modules, tier, boxes):
    """Spatial join. Keep primitive and triangle ordinals local to the newly read GLB."""
    lo, hi = np.array(boxes).transpose(1, 0, 2)
    centres = (lo+hi)/2
    result = [[] for _ in boxes]

    def visit(q, ids):
        mask = ((upper[ids] >= lo[q].min(0)) & (lower[ids] <= hi[q].max(0))).all(1)
        ids = ids[mask]
        if not len(ids):
            return
        if len(q) > 24:
            axis = np.ptp(centres[q], axis=0).argmax()
            order = q[centres[q, axis].argsort()]
            visit(order[:len(q)//2], ids)
            visit(order[len(q)//2:], ids)
            return
        for j in q:
            match = ((upper[ids] >= lo[j]) & (lower[ids] <= hi[j])).all(1)
            for i in ids[match]:
                result[j].append((surface, primitive, int(i), faces[i].copy()))

    for part in parts:
        entry = part[tier]
        raw = checked(root / modules[entry["file"][3:]], entry["sha256"])
        for primitive, (surface, faces) in enumerate(prior.triangles(raw, part, tier)):
            lower, upper = faces.min(1), faces.max(1)
            q = np.flatnonzero(((hi >= lower.min(0)) & (lo <= upper.max(0))).all(1))
            if len(q):
                visit(q, np.arange(len(faces)))
    return result


def box(points, radius):
    lo, hi = np.min(points, 0)-radius-audit.EPS, np.max(points, 0)+radius+audit.EPS
    lo[1] -= 2
    hi[1] += audit.H+2
    return lo, hi


def support(p, y, faces):
    matches = []
    for surface, primitive, i, tri in faces:
        a, b, c = tri
        u, v = b-a, c-a
        det = u[0]*v[2]-u[2]*v[0]
        if det >= -1e-12:
            continue
        dx, dz = p[0]-a[0], p[1]-a[2]
        s, t = (dx*v[2]-dz*v[0])/det, (dz*u[0]-dx*u[2])/det
        if min(s, t, 1-s-t) < -prior.EPS:
            continue
        h = float(a[1]+s*u[1]+t*v[1])
        if abs(h-y) <= .00001:
            matches.append(dict(surface=surface, primitive=primitive, triangle=i, y=h))
    require(matches, f"missing support {p} {y}")
    require(max(m["y"] for m in matches)-min(m["y"] for m in matches) <= 1e-5,
            "ambiguous elevation")
    return dict(y=max(m["y"] for m in matches), faces=matches)


def xyz(k, y):
    x, z = position(k)
    return [x, y, z]


def queries(refs, edges, rows, tier):
    ys = {k: v[TIERS.index(tier)] for k, v in refs.items()}
    boxes = [box([xyz(k, y)], 0) for k, y in ys.items()]
    boxes.extend(box([xyz(k, ys[k]) for k in e], audit.R) for e in edges)
    for row in rows:
        points = np.array([e["xyz_01mm"] for e in row["endpoints"]])/10000
        archive = points.copy()
        archive[:, 1] = [e["archived"][tier]["y"] for e in row["endpoints"]]
        boxes.append(box(np.vstack((points, archive)), audit.R))
    return boxes


def bank_patch(root, part, tier, path, bounds):
    """Compare actual faces intersecting the bank survey envelope, including overhead."""
    entry = part[tier]
    data = checked(root / path, entry["sha256"])
    lo, hi = bounds
    result = Counter()
    for name, faces in prior.triangles(data, part, tier):
        xz = faces[:, :, ::2]
        keep = ((xz.max(1) >= lo) & (xz.min(1) <= hi)).all(1)
        result.update((name, face.tobytes()) for face in faces[keep])
    return result


def verify_bank(root, base, parts, resolver, tree):
    centres = np.array([position(k) for k in tree["screened_ids"]])
    bounds = centres.min(0)-2, centres.max(0)+2
    old = decode(base["placement.json"])["parts"]
    previous = decode(base["release.json"])["resolver"]["modules"]
    for part, before in zip(parts, old, strict=True):
        if part["id"] in CHANGED:
            for tier in TIERS:
                rel = part[tier]["file"][3:]
                require(bank_patch(root, before, tier, previous[rel], bounds) ==
                        bank_patch(root, part, tier, resolver["modules"][rel], bounds),
                        "changed bank survey envelope")


def section(tier, start, end, nearby_faces, mapped, references=None):
    faces, groups = [], defaultdict(list)
    for surface, _, _, tri in nearby_faces:
        a, b, c = tri
        y = np.cross(b-a, c-a)[1]
        side = "vertical" if abs(y) <= 1e-12 else "up" if y > 0 else "down"
        faces.append((surface, side, tri))
        groups[surface].append(tri)
    line = np.linspace(start, end, 17)
    hits = defaultdict(set)
    for surface, tris in groups.items():
        prior.cast(line[:, ::2], np.array(tris), surface, hits)
    samples, profile = [], []
    for x, ref, z in line:
        rays = sorted(hits[x, z])
        obs = prior.observe(rays, ref)
        if mapped:
            # At the apron, buried layers are not competing walking surfaces.
            tops = [a for a, _, _, side in rays if side == "up" and abs(a-ref) <= audit.STEP]
            require(tops, "missing tread")
            y = max(tops)
            obs["exposed_y"] = y
        else:
            y = obs["y"]
        samples.append(dict(xz=[x, z], reference_y=ref, **{tier: obs}))
        if y is not None:
            profile.append(np.array([x, y, z]))
    # Historical heights are a second search reference only, as in the v4 cuts.
    # No archived face, hit or sampled path enters either sweep.
    if references is None:
        references = [start[1], end[1]]
    row = dict(samples=samples, endpoints=[{"archived": {tier: {"y": y}}} for y in references])
    result = audit.section(row, tier, faces)
    result.update(reference_heights=references, samples=samples, chord=audit.sweep(faces, line[0], line[-1]), sampled=None)
    if len(profile) == 17:
        result["sampled"] = [audit.sweep(faces, a, b) for a, b in pairwise(profile)]
    return result


def probe(root, parts, modules, refs, edges, records, mapped):
    tagged = [r for r in records if r["stale"]]
    rows = [r["prior"] for r in tagged]
    require(len(rows) == 123 and len(records) == 139 and
            sum(tuple(r["ids"]) in mapped for r in rows) == 119, "section membership")
    for record in tagged:
        keys = tuple(record["prior"]["ids"])
        record.clear()
        record.update(ids=keys, retired=keys in mapped, replacements=mapped.get(keys, []),
                      old_coordinate_diagnostics={})
    bindings = {str(k): {} for k in refs}
    evidence = [dict(ids=e, tiers={}) for e in edges]
    for j, tier in enumerate(TIERS):
        boxes = queries(refs, edges, rows, tier)
        groups = iter(nearby(root, parts, modules, tier, boxes))
        for k, ys in refs.items():
            binding = support(position(k), ys[j], next(groups))
            require(round(binding["y"]*100) == round(ys[j]*100), "rounded support mismatch")
            bindings[str(k)][tier] = binding
        for item in evidence:
            ends = [xyz(k, bindings[str(k)][tier]["y"]) for k in item["ids"]]
            item["tiers"][tier] = section(tier, *ends, next(groups), True)
        for record, row in zip(tagged, rows, strict=True):
            ends = np.array([e["xyz_01mm"] for e in row["endpoints"]])/10000
            references = [e["archived"][tier]["y"] for e in row["endpoints"]]
            record["old_coordinate_diagnostics"][tier] = section(
                tier, *ends, next(groups), False, references)
        print(tier, "geometry pass finished", flush=True)
    for item in evidence:
        left, right = (item["tiers"][t]["samples"] for t in TIERS)
        delta = max(abs(a["detail"]["exposed_y"]-b["distance"]["exposed_y"])
                    for a, b in zip(left, right, strict=True))
        require(delta <= 1e-5, "tier profile disagreement")
        item["max_tier_delta_m"] = delta
    return bindings, dict(placement=PLACEMENT, routes=ROUTES, prior_sections=SECTIONS,
                          records=records, physical=evidence, radius_m=audit.R, height_m=audit.H,
                          support_allowance_m=audit.STEP, epsilon_m=audit.EPS,
                          method="17 fresh vertical probes and cuts per edge. Chord sweep and "
                          "sampled sweep where all heights resolve. Mapped profiles use upper "
                          "support in step band. Old coordinates diagnostic only. Retained prior "
                          "records unchanged. See prior method for cut and contact definitions.")


def profiles(root, routes, sections):
    # Compare every directed occurrence with the single physical measurement.
    path = root / STUDY
    raw = checked(path / "profiles.csv", bank.inventory(path, PIN)["profiles.csv"])
    samples = {}
    for item in sections["physical"]:
        for tier, result in item["tiers"].items():
            for sample in result["samples"]:
                key = tier, tuple(sample["xz"])
                y = sample[tier]["exposed_y"]
                require(abs(samples.setdefault(key, y)-y) <= 1e-5, "inconsistent junction")
    seen = set()
    for row in csv.DictReader(raw.decode().splitlines()):
        name, tier = row["route"], row["tier"]
        points = routes[name]["points"]
        h = float(row["station_m"])*16
        require(h.is_integer() and 0 <= h <= 16*(len(points)-1), "profile station")
        i, fraction = divmod(int(h), 16)
        p = tuple((a*(16-fraction)+b*fraction)/16
                  for a, b in zip(points[i], points[min(i+1, len(points)-1)]))
        require(p == (float(row["E"]), float(row["S"])) and
                abs(samples[tier, p]-float(row["up_m"])) <= 1e-5, "profile mismatch")
        seen.add((name, tier, h))
    require(len(seen) == 30870, "profile coverage")


def measures(tree, edges):
    links = [(int(k), v[0]) for k, v in tree["streets"].items() if v[0] is not None]
    result = {}
    for tier in TIERS:
        values = {int(k): entry[tier]["y"] for k, entry in tree["bindings"].items()}
        result[tier] = dict(parents=bank.measure(values, links), stairs=bank.measure(values, edges),
                            directed=bank.measure(values, [a["directed"] for a in tree["arcs"]]))
    return result


def checksums(files):
    return "".join(f"{sha(files[k])}  {k}\n" for k in sorted(FILES[:-1])).encode()


def build(root, bank_folder):
    placement, parts, resolver, base, points, routes, source, records = inputs(root, bank_folder)
    tree = decode(base["street-tree.json"])
    verify_bank(root, base, parts, resolver, tree)
    refs, edges, arcs, mapped = network(routes, source)
    parents, components = forest(edges)
    require(len(components) == 7 and set(parents) == set(refs) and
            not refs.keys() & {index(p) for p in points}, "unexpected join")
    retained = [r for r in records if not r["stale"]]
    refs.update({index(p): v for p, v in points.items()})
    bindings, sections = probe(root, parts, resolver["modules"], refs, edges, records, mapped)
    profiles(root, routes, sections)
    for k in parents:
        points[position(k)] = [bindings[str(k)][t]["y"] for t in TIERS]
    all_parents = {position(k): None if a is None else position(a) for k, a in parents.items()}
    for key, (a, *_) in tree["streets"].items():
        require((int(key), a) not in mapped, "retired bank link")
        all_parents[position(int(key))] = None if a is None else position(a)
    floor, streets = bank.encode(points, all_parents)
    tree.update(FLAGS, floor=sha(floor), placement=PLACEMENT, streets=streets, routes=ROUTES,
                bindings=bindings, arcs=arcs, physical=edges, stair_components=components,
                retired=[dict(ids=k, use_original=False, replacements=v) for k, v in sorted(mapped.items())])
    files = {"placement.json": placement, "street-tree.json": dump(tree),
             "floor.i16le": floor, "sections.json": dump(sections)}
    old = decode(base["release.json"])
    grid = dict(old["grid"], cells=len(points), holes=bank.ROWS*bank.COLUMNS-len(points))
    release = dict(FLAGS, placement=PLACEMENT, routes=ROUTES, floor=sha(floor),
                   street_tree=sha(files["street-tree.json"]), sections=sha(files["sections.json"]),
                   resolver=resolver, grid=grid, bank_release=prior.RELEASE, bank_proof=old["evidence"],
                   classification=audit.CLASSIFICATION, classification_inventory=audit.SUMS,
                   prior_sections=SECTIONS, prior_inventory=SUMS, measurements=measures(tree, edges),
                   stair_components=components, connected_to_bank=False, components=8,
                   bank_limitations=old["limitations"], limitations=[
                       "Partial grid. Seven separate stair components and one bank component.",
                       "Parents are a spanning forest only. Directed arcs retain all route choices.",
                       "All former straight pairs retired. Overlap only via fresh route evidence.",
                       "Four tagged records outside routes remain diagnostics. No links inferred.",
                       "Probe and sweep evidence does not certify clearance, runtime or traffic."])
    files["release.json"] = dump(release)
    files["SHA256SUMS"] = checksums(files)
    return files, (base, routes, source, retained)


def readback(files, context):
    base, routes, source, retained = context
    require(set(files) == set(FILES) and files["SHA256SUMS"] == checksums(files), "inventory")
    release = decode(files["release.json"])
    tree = decode(files["street-tree.json"])
    require(all(doc[k] is v for doc in (release, tree) for k, v in FLAGS.items()), "inactive")
    require(release["street_tree"] == sha(files["street-tree.json"])
            and release["sections"] == sha(files["sections.json"])
            and release["floor"] == tree["floor"] == sha(files["floor.i16le"])
            and release["placement"] == tree["placement"] == sha(files["placement.json"]) == PLACEMENT
            and tree["routes"] == release["routes"] == ROUTES, "hash chain")
    refs, edges, arcs, mapped = network(routes, source)
    parents, components = forest(edges)
    require(tree["physical"] == list(map(list, edges)) and tree["arcs"] == arcs and
            tree["stair_components"] == release["stair_components"] == components and
            tree["retired"] == [dict(ids=list(k), use_original=False, replacements=v)
                                for k, v in sorted(mapped.items())], "route evidence")
    old = decode(base["street-tree.json"])
    streets = tree["streets"]
    grid = np.frombuffer(files["floor.i16le"], "<i2").reshape(bank.ROWS, bank.COLUMNS)
    require(tree["main_stair"] == old["main_stair"] and tree["screened_ids"] == old["screened_ids"]
            and all(streets[k] == v for k, v in old["streets"].items())
            and all(grid.flat[k] == bank.MISSING for k in prior.HOLES)
            and len(streets) == release["grid"]["cells"] == np.count_nonzero(grid != bank.MISSING)
            == 4330 and set(tree["bindings"]) == set(streets), "grid or bank")
    for key, (parent, x, y, z) in streets.items():
        k = int(key)
        p = position(k)
        binding = tree["bindings"][key]
        require((x, y, z) == (p[0]*10000, int(grid.flat[k])*100, p[1]*10000)
                and round(binding["detail"]["y"]*100)*100 == y, "cell mismatch")
        if k in refs:
            require(parent == parents[k], "forest mismatch")
            for j, t in enumerate(TIERS):
                require(abs(binding[t]["y"]-refs[k][j]) <= 1e-5, "station mismatch")
    # Independently walk the emitted forest and derive the edge set from arcs.
    roots = {old["main_stair"]} | {c["root"] for c in components}
    done = set()
    for key in streets:
        chain = set()
        node = int(key)
        while node not in done:
            require(node not in chain, "parent cycle")
            chain.add(node)
            parent = streets[str(node)][0]
            if parent is None:
                require(node in roots, "unexpected root")
                break
            node = parent
        done.update(chain)
    require({edge(*a["directed"]) for a in tree["arcs"]} == set(edges), "arc coverage")
    require(release["measurements"] == measures(tree, edges), "step evidence")
    sections = decode(files["sections.json"])
    rows = sections["records"]
    tagged = [r for r in rows if "old_coordinate_diagnostics" in r]
    require(len(rows) == 139 and len(tagged) == 123 and [r for r in rows if "prior" in r] == retained
            and len(retained) == 16 and sum(r["retired"] for r in tagged) == 119
            and all(r["replacements"] == mapped.get(tuple(r["ids"]), []) for r in tagged)
            and [r["ids"] for r in sections["physical"]] == tree["physical"], "sections")
    print("components", components, "measurements", release["measurements"])
    for tier in TIERS:
        for label, results in (
            ("old", [r["old_coordinate_diagnostics"][tier] for r in tagged]),
            ("mapped", [r["tiers"][tier] for r in sections["physical"]]),
        ):
            require(all(len(r["samples"]) == len(r["stations"]) == 17 for r in results), "probes")
            print(tier, label, Counter(r["outcome"] for r in results),
                  "chords", Counter(r["chord"]["outcome"] for r in results),
                  "sampled", Counter(s["outcome"] for r in results for s in r["sampled"] or []))
    print(files["SHA256SUMS"].decode(), sha(files["SHA256SUMS"]), flush=True)


def publish(fd, files):
    info = os.fstat(fd)
    require(info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == 0o700, "private directory")
    for name in os.listdir(fd):
        mode = os.stat(name, dir_fd=fd, follow_symlinks=False).st_mode
        require(name in {".agents", ".aws", ".codex", ".git"} and stat.S_ISDIR(mode)
                and mode & 0o222 == 0, "nonempty destination")
    for name in FILES:
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
        with os.fdopen(os.open(name, flags, 0o600, dir_fd=fd), "wb") as stream:
            require(stream.write(files[name]) == len(files[name]), "short write")
            stream.flush()
            os.fsync(stream.fileno())
    os.fsync(fd)
    return {name: bank.read_at(fd, name) for name in FILES}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("crowns", type=bank.absolute_path)
    parser.add_argument("--bank", type=bank.absolute_path, required=True)
    parser.add_argument("--write", type=bank.absolute_path, metavar="OUTPUT")
    args = parser.parse_args(argv)
    files, context = build(args.crowns, bank.release_root(args.bank))
    readback(files, context)
    if args.write:
        with bank.output_folder(args.write, [args.crowns, args.bank]) as fd:
            actual = publish(fd, files)
        require(files == actual, "disk mismatch")
        readback(actual, context)


if __name__ == "__main__":
    main()

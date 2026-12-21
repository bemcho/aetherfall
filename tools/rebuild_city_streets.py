"""Private offline city survey. Pass crowns, optionally --write once after preflight."""
import argparse
from collections import Counter, defaultdict, deque
from io import BytesIO
import os
from pathlib import Path
import stat

import numpy as np

import rebuild_city_approaches as app
import rebuild_city_bank as bank
import rebuild_city_stairs as stairs
from check_city_full_release import TIERS, decode, require
from classify_city_bank import triangles
from rebuild_city_bank import checked, dump, position, sha
from audit_city_bank_sections import R, H, STEP, EPS

OUTPUT = app.OUTPUT.with_name("city-streets-v2-network-100e2156")
PIN = "645b673e01c081b94f292f5db7d42d7d6c4215a5dc1530dac950e9d03b63396d"
RELEASE = "4bc4bdfe8bbffe3004250ced0d9faca2e0afbf6a4896fc087aaa535e60ed8e58"
JSON = "1519a5404c677a05137ed84eabfe57bc199f00a0f1b58487429e01c5fa702d67"
NPZ = "f0480a4d80c6a9fab424a21a13cb54a623aeb299a45326a699932073a010bd95"
FILES = (*stairs.FILES[:-1], "coverage.json", "SHA256SUMS")
ROOT = 522545
W, N = bank.COLUMNS, bank.COLUMNS * bank.ROWS
STONE = app.FLOORS | {"compass/Limestone", "compass/Teal slate",
                      "side-stairs/Houses | Paving", "island/Meridian | Compass pavement",
                      "street-slopes-and-retaining-edges/Meridian | Compass pavement"}
GAPS = {(447804, 448789), (447805, 448790), (447806, 448791),
        (448790, 449775), (449776, 450761)}


def inputs(root):
    listing = bank.inventory(app.OUTPUT, PIN)
    require(set(listing) == set(stairs.FILES[:-1]) and listing["release.json"] == RELEASE,
            "approach inventory")
    files = {k: checked(app.OUTPUT/k, digest) for k, digest in listing.items()}
    files["SHA256SUMS"] = checked(app.OUTPUT/"SHA256SUMS", PIN)
    app.readback(files, *app.inputs(root))
    path = root/"buildings-2c-portals/candidate/threshold"
    routes = decode(checked(path/"routes.json", JSON))
    with np.load(BytesIO(checked(path/"routes.npz", NPZ)), allow_pickle=False) as data:
        h = data["height"]
        require(h.shape == (bank.ROWS, W) and not np.isinf(h).any()
                and np.array_equal(np.isfinite(h), data["direction"] != 0), "mask")
        mask = set(np.flatnonzero(np.isfinite(h)).tolist())
    nav = decode(checked(root/bank.NAV/"city"/bank.TREE, bank.PINS[bank.TREE]))
    geo = root/bank.GEO
    digest = bank.inventory(geo, bank.LISTS[bank.GEO])["approach-tree.json"]
    approach = decode(checked(geo/"approach-tree.json", digest))
    old = decode(files["street-tree.json"])
    groups = dict(mask=mask, historical=set(map(int, nav["streets"])),
                  threshold=set(map(int, routes["streets"])), approaches=set(map(int, approach["streets"])),
                  existing=set(map(int, old["streets"])))
    require(len(mask) == 171795 and len(groups["historical"]) == 8008 and
            len(groups["existing"]) == 4346 and routes["main_stair"] == ROOT, "denominators")
    return files, groups


def geometry(root, files, tier, floors):
    modules = decode(files["release.json"])["resolver"]["modules"]
    for part in decode(files["placement.json"])["parts"]:
        entry = part[tier]
        raw = checked(root/modules[entry["file"][3:]], entry["sha256"])
        for primitive, (surface, faces) in enumerate(triangles(raw, part, tier)):
            if floors and surface not in STONE:
                continue
            require(np.isfinite(faces).all(), "nonfinite face")
            for start in range(0, len(faces), 50000):
                yield surface, primitive, start, faces[start:start+50000]


def raster(faces, east=0., south=0., margin=0.):
    """Bounded spatial join of triangle boxes against grid-aligned query boxes."""
    xz = faces[:, :, ::2] - [bank.WEST, bank.NORTH]
    low = np.maximum(0, np.ceil(xz.min(1)-[east, south]-margin-EPS).astype(int))
    high = np.minimum([W-1, bank.ROWS-1], np.floor(xz.max(1)+margin+EPS).astype(int))
    size = np.maximum(0, high-low+1)
    ends = np.cumsum(size[:, 0]*size[:, 1])
    for start in range(0, ends[-1], 100000):
        n = np.arange(start, min(start+100000, ends[-1]))
        f = np.searchsorted(ends, n, side="right")
        row, col = np.divmod(ends[f]-1-n, size[f, 0])
        yield (low[f, 1]+row)*W + low[f, 0]+col, f


def weights(tri, ids, dx=0, dz=0):
    a, b, c = tri.transpose(1, 0, 2)
    u, v = b-a, c-a
    det = u[:, 0]*v[:, 2]-u[:, 2]*v[:, 0]
    x = ids % W + bank.WEST + dx - a[:, 0]
    z = ids // W + bank.NORTH + dz - a[:, 2]
    s = (x*v[:, 2]-z*v[:, 0])/det
    t = (z*u[:, 0]-x*u[:, 2])/det
    return np.column_stack((1-s-t, s, t))


def upward(faces):
    normal = np.cross(faces[:, 1]-faces[:, 0], faces[:, 2]-faces[:, 0])
    return np.flatnonzero((normal[:, 1] > 1e-12) &
                          (np.hypot(normal[:, 0], normal[:, 2]) <= normal[:, 1]))


def centres(source):
    hits = defaultdict(list)
    for surface, primitive, start, faces in source:
        keep = upward(faces)
        if not len(keep):
            continue
        for ids, f in raster(faces[keep]):
            tri = faces[keep[f]]
            w = weights(tri, ids)
            ok = w.min(1) >= -1e-10
            y = (w[ok]*tri[ok, :, 1]).sum(1)
            for k, h, i in zip(ids[ok].tolist(), y.tolist(), keep[f[ok]].tolist()):
                hits[k].append((h, surface, primitive, i+start))
    return hits


def layer(hits, anchor):
    if not hits:
        return "missing stone"
    if anchor is not None:
        hits = [v for v in hits if abs(v[0]-anchor) <= 1e-5]
        if not hits:
            return "prior layer absent"
    if max(hits)[0]-min(hits)[0] > 1e-5:
        return "ambiguous layers"
    return min(hits)


def paired(hits, old, candidates):
    heights = np.full((2, N), np.nan)
    refused, bindings = {}, {}
    for k in sorted(candidates):
        row = {}
        for i, t in enumerate(TIERS):
            anchor = old[str(k)][t]["y"] if str(k) in old else None
            value = layer(hits[i].get(k), anchor)
            if isinstance(value, str):
                refused[k] = t+" "+value
                break
            y, name, p, f = value
            row[t] = dict(y=y, surface=name, primitive=p, triangle=f)
        else:
            if abs(row["detail"]["y"]-row["distance"]["y"]) > .05:
                refused[k] = "tier mismatch"
            else:
                heights[:, k] = [row[t]["y"] for t in TIERS]
                bindings[str(k)] = row
    return heights, refused, bindings


def intervals(tri, ids, dx, dz):
    """Clip the entire centre line against each upward triangular footprint."""
    a, b = weights(tri, ids), weights(tri, ids, dx, dz)
    d = b-a
    cross = -a/np.where(d == 0, 1, d)
    lo = np.maximum(0, np.where(d > 0, cross, -np.inf).max(1))
    hi = np.minimum(1, np.where(d < 0, cross, np.inf).min(1))
    ok = ((d != 0) | (a >= -1e-12)).all(1) & (hi > lo)
    y = (a*tri[:, :, 1]).sum(1)
    slope = (d*tri[:, :, 1]).sum(1)
    return ok, lo, hi, y+slope*lo, y+slope*hi


def continuous(spans, a, b):
    end = 0.
    low, high = min(a, b), max(a, b)
    live = []
    for l, r, u, v in sorted(spans):
        live = [s for s in live if s[1] > l+1e-10]
        for x, z, h, k in live:
            for t in (l, min(r, z)):
                if abs((u+(v-u)*(t-l)/(r-l)) - (h+(k-h)*(t-x)/(z-x))) > 1e-5:
                    return None
        live.append((l, r, u, v))
        if l > end+1e-10:
            return None
        end = max(end, r)
        low, high = min(low, u, v), max(high, u, v)
    if end >= 1-1e-10 and high-low <= STEP and round(high*100)-round(low*100) <= 36:
        return low, high


def profiles(source, heights, active, dx, dz):
    step = dx+W*dz
    spans = defaultdict(list)
    for _, _, _, faces in source:
        faces = faces[upward(faces)]
        if not len(faces):
            continue
        for ids, f in raster(faces, dx, dz):
            mask = active[ids]
            ids = ids[mask]
            if not len(ids):
                continue
            valid, lo, hi, u, v = intervals(faces[f[mask]], ids, dx, dz)
            a, b = heights[ids], heights[ids+step]
            valid &= (np.abs(u-(a+(b-a)*lo)) <= STEP) & (np.abs(v-(a+(b-a)*hi)) <= STEP)
            for k, l, r, y, z in zip(*(x[valid].tolist() for x in (ids, lo, hi, u, v))):
                spans[k].append((l, r, y, z))
    bounds = np.full((N, 2), np.nan)
    for k, rows in spans.items():
        result = continuous(rows, heights[k], heights[k+step])
        if result is not None:
            bounds[k] = result
    return bounds


def blocked(tri, ids, bounds, dx, dz):
    """Circumscribed box over every chord and tread height, open only at the foot band.

    Separate on world axes and triangle edges projected in plan. Omitting other
    separating axes can only reject extra links. Keep head and side tangencies.
    """
    x = ids % W + bank.WEST
    z = ids // W + bank.NORTH
    low, high = bounds.T
    ok = ((tri[:, :, 1].max(1)-low > STEP) & (tri[:, :, 1].min(1) <= high+H+EPS)
          & (tri[:, :, 0].max(1) >= x-R-EPS) & (tri[:, :, 0].min(1) <= x+dx+R+EPS)
          & (tri[:, :, 2].max(1) >= z-R-EPS) & (tri[:, :, 2].min(1) <= z+dz+R+EPS))
    i = np.flatnonzero(ok)
    if len(i):
        a = tri[i, :, 0]-(x[i]+dx/2)[:, None]
        b = tri[i, :, 2]-(z[i]+dz/2)[:, None]
        for j in range(3):
            u, v = b[:, j]-b[:, j-1], a[:, j-1]-a[:, j]
            proj = a*u[:, None]+b*v[:, None]
            extent = abs(u)*(R+dx/2+EPS)+abs(v)*(R+dz/2+EPS)
            ok[i] &= (proj.min(1) <= extent) & (proj.max(1) >= -extent)
    return ok


DIRECTIONS = ((0, 0), (1, 0), (0, 1))


def sweep(source, limits):
    collision = np.zeros((3, N), bool)
    live = np.isfinite(limits[:, :, 0])
    for _, _, _, faces in source:
        for ids, f in raster(faces, 1, 1, R):
            use = live[:, ids].any(0)
            if not use.any():
                continue
            ids, f = ids[use], f[use]
            for j, (dx, dz) in enumerate(DIRECTIONS):
                use = live[j, ids] & ~collision[j, ids]
                k = ids[use]
                if len(k):
                    mask = blocked(faces[f[use]], k, limits[j, k], dx, dz)
                    collision[j, k[mask]] = True
    return collision


def eligible(h, step):
    a, b = h[:, :-step], h[:, step:]
    ok = ((abs(a-b) <= STEP) & (abs(np.rint(a*100)-np.rint(b*100)) <= 36)).all(0)
    if step == 1:
        ok[W-1::W] = False
    return np.pad(ok, (0, step))


def survey(root, files, groups):
    original = decode(files["street-tree.json"])
    def source(t, floors=True):
        return geometry(root, files, t, floors)

    hits = [centres(source(t)) for t in TIERS]
    groups["current"] = set(hits[0]) | set(hits[1])
    candidates = set.union(*groups.values())
    h, refused, binding = paired(hits, original["bindings"], candidates)
    del hits
    print("centres", len(binding), Counter(refused.values()), flush=True)
    physical = {tuple(e) for e in original["physical"]}
    forbidden = GAPS | ({stairs.edge(*r["ids"]) for r in original["retired"]} - physical)
    stair_ids = {k for pair in physical for k in pair}
    forbidden.update((a, a+d) for a in stair_ids for d in (1, W)
                     if a+d in stair_ids and (a, a+d) not in physical)
    limits = np.full((2, 3, N, 2), np.nan)
    limits[:, 0] = h[:, :, None]
    reasons = defaultdict(list)
    for j, (dx, dz) in enumerate(DIRECTIONS[1:], 1):
        step = dx+W*dz
        active = eligible(h, step)
        both = np.isfinite(h[0, :-step]) & np.isfinite(h[0, step:])
        if step == 1:
            both[W-1::W] = False
        reasons["rise"].extend([[k, k+step] for k in np.flatnonzero(both & ~active[:-step]).tolist()])
        for a, b in forbidden:
            if b-a == step:
                active[a] = False
        for i, t in enumerate(TIERS):
            limits[i, j] = profiles(source(t), h[i], active, dx, dz)
            missing = active & ~np.isfinite(limits[i, j, :, 0])
            reasons[t+" support gap or span"].extend([[k, k+step] for k in np.flatnonzero(missing).tolist()])
            active[missing] = False
        limits[:, j, ~active] = np.nan
        print("continuous", step, active.sum(), flush=True)
    for i, t in enumerate(TIERS):
        collisions = sweep(source(t, False), limits[i])
        for k in np.flatnonzero(collisions[0]).tolist():
            refused.setdefault(k, t+" obstruction")
            binding.pop(str(k), None)
        for j, step in enumerate((1, W), 1):
            reasons[t+" obstruction"].extend([[k, k+step] for k in np.flatnonzero(collisions[j]).tolist()])
        limits[:, collisions] = np.nan
        print("sweep", t, collisions.sum(1), flush=True)
    cells = set(map(int, binding))
    edges = []
    for j, step in enumerate((1, W), 1):
        for k in np.flatnonzero(np.isfinite(limits[0, j, :, 0])).tolist():
            if k in cells and k+step in cells:
                edges.append((k, k+step))
    for k in sorted(cells):
        for d in (1, W):
            if k+d in cells and (k, k+d) in forbidden:
                reasons["retired, gap or off-route stair pair"].append([k, k+d])
    return binding, refused, sorted(edges), reasons, sorted(forbidden)


def components(cells, edges):
    adj = defaultdict(list)
    for a, b in edges:
        adj[a].append(b)
        adj[b].append(a)
    parents, roots = {}, {}
    for start in sorted(cells, key=lambda k: (k != ROOT, k)):
        if start in parents:
            continue
        parents[start] = None
        queue = deque([start])
        while queue:
            k = queue.popleft()
            roots[k] = start
            for other in sorted(adj[k]):
                if other not in parents:
                    parents[other] = k
                    queue.append(other)
    return parents, roots


def areas(cells):
    adjacent = ((k, k+d) for k in cells for d in (1, W)
                if k+d in cells and (d == W or k%W != W-1))
    _, roots = components(cells, adjacent)
    by_root = defaultdict(list)
    for k, r in roots.items():
        by_root[r].append(position(k))
    result = []
    for key, points in sorted(by_root.items(), key=lambda p: (-len(p[1]), p[0]))[:20]:
        x, z = zip(*points)
        result.append(dict(m2=len(points), E=[min(x), max(x)], S=[min(z), max(z)],
                           example_ES=position(key)))
    return result


def joins(old, roots, parents):
    _, original = components({k for e in old["physical"] for k in e}, old["physical"])
    rows = []
    for comp in old["stair_components"]:
        start = comp["root"]
        members = {k for k, r in original.items() if r == start}
        require(len(members) == comp["nodes"], "stair membership")
        connected = sorted(k for k in members if roots.get(k) == ROOT)
        path = []
        if connected:
            k = connected[0]
            while k is not None:
                path.append(k)
                k = parents[k]
        rows.append(dict(original_root=start, total=len(members), bank_cells=len(connected),
                         supported=len(members & roots.keys()), witness=path,
                         remaining_roots=sorted({roots[k] for k in members & roots.keys()}-{ROOT}),
                         status="full" if len(connected) == len(members) else
                         "partial" if path else "no admitted path"))
    return rows


def coverage(groups, refused, roots):
    bank_cells = {k for k, r in roots.items() if r == ROOT}
    disconnected = roots.keys()-bank_cells
    street = set.union(*(g for name, g in groups.items() if name != "mask"))
    groups = dict(groups, street=street, survey=street | groups["mask"])
    rows = {}
    for name, cells in groups.items():
        rows[name] = dict(total=len(cells), covered=len(cells & roots.keys()),
                          connected=len(cells & bank_cells), disconnected=len(cells & disconnected),
                          uncovered=len(cells-roots.keys()),
                          reasons=Counter(refused[k] for k in cells-roots.keys()))
    locations = defaultdict(list)
    for k in sorted(refused):
        locations[refused[k]].append(k)
    return dict(basis="One square metre per grid centre. Street = current upward allowlist in "
                "either tier or historical, threshold, approach or existing IDs. Mask-only "
                "cells count in survey, not street. Covered includes isolated supported cells. "
                "Areas group cardinally adjacent centres in plan only. Reasons are first failure.",
                denominators=rows, refused_ids=locations, disconnected_ids=sorted(disconnected),
                largest_uncovered=areas(street-roots.keys()), largest_disconnected=areas(disconnected),
                component_sizes=Counter(roots.values()))


def checksums(files):
    return "".join(f"{sha(files[k])}  {k}\n" for k in sorted(FILES[:-1])).encode()


def build(files, groups, measured):
    binding, refused, edges, reasons, forbidden = measured
    old = decode(files["street-tree.json"])
    base = decode(files["release.json"])
    cells = set(map(int, binding))
    parents, roots = components(cells, edges)
    points = {position(k): [binding[str(k)][t]["y"] for t in TIERS] for k in cells}
    floor, streets = bank.encode(points, {position(k): None if v is None else position(v)
                                          for k, v in parents.items()})
    report = coverage(groups, refused, roots)
    report["stairs"] = joins(old, roots, parents)
    accepted = set(edges)
    report["edge_refusals"] = {name: len(rows) for name, rows in reasons.items()}
    report["rise"] = {t: bank.measure({int(k): row[t]["y"] for k, row in binding.items()}, edges)
                      for t in TIERS}
    report["prior_links"] = {}
    for name, pairs in dict(physical=old["physical"], **old["approaches"]).items():
        report["prior_links"][name] = dict(total=len(pairs), admitted=sum(
            stairs.edge(*pair) in accepted for pair in pairs))
    tree = dict(**stairs.FLAGS, placement=stairs.PLACEMENT, main_stair=ROOT, floor=sha(floor),
                streets=streets, bindings=binding, neighbours=edges, forbidden=forbidden,
                prior_evidence={k: v for k, v in old.items() if k not in ("bindings", "streets", "floor")})
    sections = dict(prior_inventory=PIN, prior_sections=sha(files["sections.json"]),
                    prior=decode(files["sections.json"]), rejected_edges=reasons,
                    method="Fresh cardinal neighbours only. Upward allowlist, slope <= 1, "
                    "unique within 10 micrometres (existing layer targeted), tier delta <= 5 cm. "
                    "Exact line footprint union, reject competing overlaps, full profile span "
                    "<=36 cm raw and rounded. All module triangles tested against enclosing "
                    "swept boxes from profile minimum + 0.36 (open) to maximum + 2.20 "
                    "(closed), radius 0.35. Separate flow excluded by water policy.",
                    materials=sorted(STONE))
    result = {"placement.json": files["placement.json"], "floor.i16le": floor,
              "street-tree.json": dump(tree), "sections.json": dump(sections),
              "coverage.json": dump(report)}
    release = dict(**stairs.FLAGS, placement=stairs.PLACEMENT, resolver=base["resolver"],
                   approaches_inventory=PIN, approaches_release=RELEASE,
                   threshold_json=JSON, threshold_npz=NPZ, routes=stairs.ROUTES,
                   bank_proof=base["bank_proof"], bank_release=base["bank_release"],
                   prior_bank_limitations=base["bank_limitations"],
                   grid=dict(base["grid"], cells=len(cells), holes=N-len(cells)),
                   components=len(report["component_sizes"]), neighbours=len(edges),
                   floor=sha(floor), street_tree=sha(result["street-tree.json"]),
                   sections=sha(result["sections.json"]), coverage=sha(result["coverage.json"]),
                   limitations=["Prior evidence is provenance only. Only neighbours authorize links.",
                                "Conservative box and single-layer grid can lose valid paths.",
                                "Centre-line support only. No width, runtime or traffic certification."])
    result["release.json"] = dump(release)
    result["SHA256SUMS"] = checksums(result)
    return result


def readback(result, files, groups, measured):
    require(set(result) == set(FILES) and checksums(result) == result["SHA256SUMS"], "inventory")
    tree = decode(result["street-tree.json"])
    report = decode(result["coverage.json"])
    release = decode(result["release.json"])
    require(result["placement.json"] == files["placement.json"] and
            all(d[k] is v for d in (tree, release) for k, v in stairs.FLAGS.items()), "identity")
    binding, refused, edges, _, forbidden = measured
    require(tree["bindings"] == binding and list(map(tuple, tree["neighbours"])) == edges
            and not set(edges).intersection(forbidden) and GAPS <= set(forbidden), "geometry")
    grid = np.frombuffer(result["floor.i16le"], "<i2")
    streets = tree["streets"]
    keys = set(map(int, streets))
    require(ROOT in keys and grid.size == N and keys == set(np.flatnonzero(grid != bank.MISSING))
            == set(map(int, binding)) == set.union(*groups.values())-refused.keys(), "floor coverage")
    roots = app.forest(streets, set(map(int, report["component_sizes"])))
    require(roots[ROOT] == ROOT and Counter(roots.values()) ==
            {int(k): v for k, v in report["component_sizes"].items()}, "components")
    require({stairs.edge(*e) for e in app.links(streets)} <= set(edges), "parent proof")
    for k in keys:
        _, x, y, z = streets[str(k)]
        require((x/10000, z/10000) == position(k) and
                round(binding[str(k)]["detail"]["y"]*100) == int(grid[k]) == y/100, "cell")
    for a, b in edges:
        require(b-a in (1, W) and (b-a != 1 or a//W == b//W) and roots[a] == roots[b], "edge")
        for t in TIERS:
            u, v = (binding[str(k)][t]["y"] for k in (a, b))
            require(abs(u-v) <= STEP and abs(round(u*100)-round(v*100)) <= 36, "rise")
    for name, ids in groups.items():
        row = report["denominators"][name]
        require(row["total"] == len(ids) and row["covered"] == len(ids & keys)
                and row["uncovered"] == len(ids-keys)
                and row["connected"] == sum(roots.get(k) == ROOT for k in ids), "coverage")
    for row in report["stairs"]:
        path = row["witness"]
        require(bool(path) == bool(row["bank_cells"]) and
                (not path or path[-1] == ROOT and all(streets[str(a)][0] == b
                 for a, b in zip(path, path[1:]))), "join")
    require(result == build(files, groups, measured), "deterministic rebuild")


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("crowns", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    files, groups = inputs(args.crowns)
    measured = survey(args.crowns, files, groups)
    result = build(files, groups, measured)
    readback(result, files, groups, measured)
    print("preflight", sha(result["SHA256SUMS"]), flush=True)
    if args.write:
        with bank.directory(OUTPUT) as fd:
            actual = publish(fd, result)
        require(actual == result, "disk mismatch")
        readback(actual, files, groups, survey(args.crowns, files, groups))
        print("verified", sha(actual["SHA256SUMS"]))


if __name__ == "__main__":
    main()

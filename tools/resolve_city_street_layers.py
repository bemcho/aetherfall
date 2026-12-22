"""Private offline street continuity proof. No runtime inputs are modified.

    resolve_city_street_layers.py CROWNS COMPARISON --bank BANK --stairs STAIRS \\
        --approaches APPROACHES --network NETWORK [--city CITY] [--garden-cells FILE ...] \\
        [--write OUTPUT] [--floor-differences FILE]

All paths are absolute. COMPARISON is the historical pre-exposure output. BANK, STAIRS,
APPROACHES and NETWORK are the earlier stages' folders. CITY is the release city root the
network was made from, or absent for the RC-09 study. Give the same garden cell lists the
network was made with. With CITY the reviewed layer choices apply, and the floor must equal
its heights.bin, which the routes rebuild requires. A refusal counts the cells that differ and
the surfaces now at the lost floor; FILE takes the full list as CSV, only when the floor differs."""
import argparse
from collections import Counter, defaultdict, deque
import csv
from dataclasses import asdict, dataclass
from itertools import pairwise, product
from math import ceil, dist

import numpy as np

import rebuild_city_streets as s
from city_gardens import GardenMask, garden_mask
from rebuild_city_streets import (N, W, ROOT, TIERS, STEP, bank, checked, decode,
                                  dump, position, require, sha)

COMPARISON = "d4493e584002d7e707fe74a91a57a608e40d9d01e36868c3dae099cd1344e57b"
HALF_CM = .005  # Metres: heights.bin holds whole cm.
NAMED_SURFACES = 5  # A refusal names this many surfaces per tier; the CSV list has them all.


@dataclass(frozen=True)
class LayerChoice:
    """A cell where a release city has two reachable layers, and the one a review chose."""
    east_south: tuple
    height_cm: int
    reason: str


REVIEWED_LAYERS = (
    LayerChoice((255, 221), 1334, "Independent floor review, 22/12/2026: the city's upper floor "
                "links to the main stair; the other layer is 12.5 m below."),
    LayerChoice((255, 222), 1331, "Independent floor review, 22/12/2026: the city's upper floor "
                "links to the main stair; the other layer is 12.5 m below."),
)


def comparison(path):
    require(path.is_absolute(), "absolute comparison path required")
    listing = bank.inventory(path, COMPARISON)
    require(set(listing) == set(s.FILES[:-1]), "comparison files")
    raw = {name: checked(path/name, digest) for name, digest in listing.items()}
    return decode(raw["coverage.json"]), decode(raw["street-tree.json"])


def vertical_ranges(tri, ids):
    """Closed ray intersections, including rays lying in a vertical triangle."""
    lo = np.full(len(ids), np.inf)
    hi = -lo
    flat = np.ones(len(ids), bool)
    flat[s.projected(tri)] = False
    if (~flat).any():
        w = s.weights(tri[~flat], ids[~flat])
        hit = w.min(1) >= -1e-10
        y = (w*tri[~flat, :, 1]).sum(1)
        lo[~flat] = np.where(hit, y, np.inf)
        hi[~flat] = np.where(hit, y, -np.inf)
    if flat.any():
        # A vertical section through a coplanar face ends on its edges.
        p = np.column_stack((ids[flat] % W + bank.WEST, ids[flat] // W + bank.NORTH))
        for i in range(3):
            a, b = tri[flat, i], tri[flat, i-1]
            d = b[:, ::2]-a[:, ::2]
            length = (d*d).sum(1)
            t = ((p-a[:, ::2])*d).sum(1)/np.where(length, length, 1)
            t = t.clip(0, 1)
            hit = (abs(a[:, ::2]+t[:, None]*d-p) <= 1e-10).all(1)
            y = a[:, 1]+t*(b[:, 1]-a[:, 1])
            lo[flat] = np.minimum(lo[flat], np.where(hit, y, np.inf))
            hi[flat] = np.maximum(hi[flat], np.where(hit, y, -np.inf))
    return lo, hi


def overhead(source, cells):
    active = np.zeros(N, bool)
    active[sorted(cells)] = True
    hits = defaultdict(list)
    for name, primitive, first, faces in source:
        for ids, f in s.raster(faces):
            use = active[ids]
            if not use.any():
                continue
            ids, f = ids[use], f[use]
            lo, hi = vertical_ranges(faces[f], ids)
            for i in np.flatnonzero(lo <= hi):
                hits[int(ids[i])].append((float(lo[i]), float(hi[i]), name,
                                          primitive, first+int(f[i])))
    return hits


def exposure(root, files, options, cells):
    buried = defaultdict(dict)
    for n, tier in enumerate(TIERS):
        hits = overhead(s.geometry(root, files, tier, False), cells)
        for k in sorted(cells):
            for i, pair in enumerate(options[k]):
                y = pair[n]
                covers = sorted(h for h in hits[k] if h[1] > y+.02 and h[0] <= y+s.H)
                if covers:
                    buried[k, i][tier] = covers
    return dict(buried)


def exposed_edges(edges, buried, evidence):
    """Keep one actual paired support per coincident floor, never splice its links."""
    clear = [(a, b) for a, b in edges if a not in buried and b not in buried]
    degree = Counter(p for edge in clear for p in edge)
    aliases = {}
    for k, row in evidence.items():
        pairs = row["pairs"]
        remaining = {i for i in range(len(pairs)) if (k, i) not in buried}
        while remaining:
            i = min(remaining)
            group = {j for j in remaining if all(abs(x[0]-y[0]) <= .02
                     for x, y in zip(pairs[i], pairs[j]))}
            # Require pairwise coincidence, even across a chain of close heights.
            for n in range(2):
                low = min(pairs[j][n][0] for j in group)
                group = {j for j in group if pairs[j][n][0] <= low+.02}
            def rank(j):
                a, b = pairs[j]
                return -degree[k, j], abs(a[0]-b[0]), a[1:], b[1:], j
            representative = min(group, key=rank)
            for j in group-{representative}:
                aliases[k, j] = representative
            remaining -= group
    return [(a, b) for a, b in clear if a not in aliases and b not in aliases], aliases


def network_files(network, files, stages):
    """The network stage's files, refused unless made from these stages and this release."""
    raw = bank.stage_files(network, s.FILES)
    require(raw["placement.json"] == files["placement.json"],
            "network was made for another placement")
    bank.require_recorded(raw, dict(
        approaches_inventory=stages.approaches.sums,
        approaches_release=stages.approaches.listing["release.json"]))
    release = decode(raw["release.json"])
    wanted = s.release_records(files)
    recorded_city, wanted_city = release.get("city"), wanted.get("city")
    if recorded_city and wanted_city:
        require(recorded_city.get("tool") == wanted_city.get("tool"),
                "network was made by another version of rebuild_city_streets.py or of a tool "
                "it imports")
    require(recorded_city == wanted_city, "network was made from another release city")
    require(release.get("gardens") == wanted.get("gardens"),
            "network was made with another garden list")
    for field, name in (("street_tree", "street-tree.json"), ("coverage", "coverage.json"),
                        ("sections", "sections.json")):
        require(release[field] == sha(raw[name]), f"release.json does not match {name}")
    return raw


def inputs(root, stages, network, city=None, gardens=GardenMask()):
    require(root.is_absolute(), "absolute crowns path required")
    files, groups = s.inputs(root, stages, city, gardens)
    raw = network_files(network, files, stages)
    old = decode(raw["street-tree.json"])
    report = decode(raw["coverage.json"])
    release = decode(raw["release.json"])
    require(old["placement"] == release["placement"] == sha(files["placement.json"]) and
            release["floor"] == old["floor"] == sha(raw["floor.i16le"]) and
            all(d[k] is v for d in (old, release) for k, v in s.stairs.FLAGS.items()),
            "network identity")
    files["network"] = network.sums
    return files, groups, old, report, release


def levels(row, pinned):
    apron = [v for v in row if v[1] == "island/Warm paving" and v[3] in pinned.apron]
    result = []
    for hit in sorted(apron or row):
        if not result or hit[0]-result[-1][0] > 1e-5:
            result.append(hit)
    return result


def survey(root, files, groups, old, report):
    water = s.centres(s.water_geometry(root, files), s.projected)
    hits, stone = [], s.walking_stone(files)
    for t in TIERS:
        rows = s.centres(s.geometry(root, files, t, True))
        s.supports(rows, t, {}, files["faces"][t], stone)
        hits.append(rows)
    groups["current"] = set(hits[0]) | set(hits[1])
    fixed = set(map(int, old["bindings"]))
    refused = {k: reason for reason, ids in report["refused_ids"].items() for k in ids}
    require(fixed.isdisjoint(refused) and fixed | refused.keys() == set.union(*groups.values()),
            "candidate coverage")
    options, evidence = {}, {}
    for k in sorted(fixed | refused.keys()):
        if k in fixed:
            row = old["bindings"][str(k)]
            for t, data in zip(TIERS, hits):
                b = row[t]
                require((b["y"], b["surface"], b["primitive"], b["triangle"]) in data[k],
                        f"stale binding at {cell_name(k)}: {t} {b['surface']} primitive "
                        f"{b['primitive']} triangle {b['triangle']} is not the face there")
            options[k] = [tuple(row[t]["y"] for t in TIERS)]
        elif refused[k].endswith("ambiguous layers"):
            layers = [levels(data.get(k, []), files["faces"][t]) for data, t in zip(hits, TIERS)]
            level = max((v[0] for v in water.get(k, [])), default=-np.inf)
            pairs = [p for p in product(*layers) if abs(p[0][0]-p[1][0]) <= .05
                     and min(v[0] for v in p) >= level]
            evidence[k] = dict(layers=layers, pairs=pairs, water=None if level == -np.inf else level)
            if pairs:
                options[k] = [tuple(v[0] for v in p) for p in pairs]
    print("options", Counter(map(len, options.values())), flush=True)
    return fixed, refused, options, evidence


def legal(a, b):
    return all(abs(u-v) <= STEP and abs(round(u*100)-round(v*100)) <= 36
               for u, v in zip(a, b, strict=True))


def queries(options, fixed, forbidden):
    for k in sorted(options):
        for i, a in enumerate(options[k]):
            for d in s.STEPS:
                j = k+d
                if (j not in options or (k in fixed and j in fixed) or
                        (k, j) in forbidden or abs(k%W-j%W) > 1):
                    continue
                for n, b in enumerate(options[j]):
                    if legal(a, b):
                        yield (k, i), (j, n)


def batches(probes):
    # Each table has at most one probe for any start cell. Split stacked
    # alternatives into separate slots so a lookup cannot alias another grade.
    tables = defaultdict(list)
    for i, ((k, _), (j, _)) in enumerate(probes):
        slots = tables[j-k]
        for table in slots:
            if table[k] < 0:
                break
        else:
            table = np.full(N, -1, np.int32)
            slots.append(table)
        table[k] = i
    for dx, dz in s.DIRECTIONS:
        for table in tables[dx+W*dz]:
            yield dx, dz, table


class Grades:
    def __init__(self, table, profiles):
        self.table = table
        self.profiles = profiles

    def __getitem__(self, ids):
        return self.profiles[self.table[ids]]


def sweep(source, probes, grades, failures, tier):
    slots = list(batches(probes))
    bounds = np.column_stack((grades.min(1), grades.max(1)))
    live = np.isfinite(bounds[:, 0])
    active = np.zeros(N, bool)
    for _, _, table in slots:
        active |= (table >= 0) & live[table]
    for surface, primitive, first, faces in source:
        for ids, f in s.raster(faces, 1, 1, s.R, west=1):
            use = active[ids]
            if not use.any():
                continue
            ids, f = ids[use], f[use]
            for dx, dz, table in slots:
                q = table[ids]
                use = (q >= 0) & live[q]
                if not use.any():
                    continue
                p, cells, face = q[use], ids[use], f[use]
                hit = s.blocked(faces[face], cells, bounds[p], dx, dz,
                                Grades(table, grades) if dx or dz else None)
                for n in np.flatnonzero(hit):
                    i = int(p[n])
                    if live[i]:
                        failures[i] = (tier, surface, primitive, int(first+face[n]))
                        live[i] = False
    return live


def turns(root, files, options, fixed):
    probes = [((k, i), (k, i)) for k in sorted(options.keys()-fixed)
              for i in range(len(options[k]))]
    failures = {}
    for tier, t in enumerate(TIERS):
        grades = np.array([[options[k][i][tier]] for (k, i), _ in probes])
        sweep(s.geometry(root, files, t, False), probes, grades, failures, t)
        print("turns", t, len(failures), flush=True)
    return {probes[i][0]: why for i, why in failures.items()}


def support(rows, a, b):
    """Apply the same backing and local inlay bounds as the pinned profiles."""
    spans = []
    for name, l, r, u, v in rows:
        if name == s.BACKING:
            continue
        if name not in s.COMPASS and name != s.BRASS:
            spans.append((l, r, u, v))
            continue
        if name in s.COMPASS:
            if max(abs(u-36), abs(v-36)) > .02:
                continue
            base, tolerance = s.BACKING, STEP
        else:
            base, tolerance = "south-flights/Houses | Sunlit limestone", .02
        for m, x, z, y, w in rows:
            left, right = max(l, x), min(r, z)
            if (m == base and left < right and min(u, v) >= max(y, w)
                    and max(u, v)-min(y, w) <= tolerance):
                spans.append((left, right, u+(v-u)*(left-l)/(r-l), u+(v-u)*(right-l)/(r-l)))
    return s.grade(spans, a, b)


def profiles(source, probes, endpoints, stone):
    slots = list(batches(probes))
    active = np.zeros(N, bool)
    for _, _, table in slots:
        active |= table >= 0
    rows = defaultdict(list)
    for surface, _, _, faces in source:
        name = surface.removesuffix(".001")
        faces = faces[s.upward(faces)]
        if not len(faces):
            continue
        for ids, f in s.raster(faces, 1, 1, west=1):
            use = active[ids]
            if not use.any():
                continue
            ids, f = ids[use], f[use]
            for dx, dz, table in slots:
                use = table[ids] >= 0
                if not use.any():
                    continue
                cells = ids[use]
                q = table[cells]
                ok, lo, hi, u, v = s.intervals(faces[f[use]], cells, dx, dz)
                a, b = endpoints[q].T
                ok &= (abs(u-(a+(b-a)*lo)) <= STEP) & (abs(v-(a+(b-a)*hi)) <= STEP)
                if name == s.QUAY:
                    lo, hi, left = s.half_links(lambda c: np.isin(c, list(s.LANDING)),
                                                cells, dx+dz*W, lo, hi)
                else:
                    lo, hi, left = stone.carried(name, cells, dx+dz*W, lo, hi)
                ok &= left
                for i, l, r, y, z in zip(*(x[ok].tolist() for x in (q, lo, hi, u, v))):
                    rows[i].append((name, l, r, y, z))
    grades = np.full((len(probes), 17), np.nan)
    for i, spans in rows.items():
        result = support(spans, *endpoints[i].tolist())
        if result is not None:
            grades[i] = result
    return grades


def links(root, files, options, fixed, old, blocked):
    forbidden = set(map(tuple, old["forbidden"]))
    probes = [(a, b) for a, b in queries(options, fixed, forbidden)
              if a not in blocked and b not in blocked]
    print("probes", len(probes), flush=True)
    failures, hashes = {}, {}
    for tier, t in enumerate(TIERS):
        endpoints = np.array([[options[k][i][tier] for k, i in pair] for pair in probes])
        grades = profiles(s.geometry(root, files, t, True), probes, endpoints,
                          s.walking_stone(files))
        hashes[t] = sha(grades.astype("<f8").tobytes())
        for i in np.flatnonzero(~np.isfinite(grades).all(1)).tolist():
            failures.setdefault(i, (t, "support gap or grade span"))
        sweep(s.geometry(root, files, t, False), probes, grades, failures, t)
        print("links", t, len(probes)-len(failures), flush=True)
    return ([e for i, e in enumerate(probes) if i not in failures],
            {probes[i]: value for i, value in failures.items()}, hashes)


def reviewed_nodes(files, survey_data, buried, aliases):
    """Each reviewed cell's chosen support number. Only a release city has reviewed choices.
    A buried or coincident support is no layer of its own."""
    if "city" not in files:
        return {}
    _, refused, options, _ = survey_data
    chosen = {}
    for choice in REVIEWED_LAYERS:
        k = bank.index(choice.east_south)
        layers = {i: pair for i, pair in enumerate(options.get(k, []))
                  if (k, i) not in buried and (k, i) not in aliases}
        matches = [i for i, pair in layers.items()
                   if all(abs(y*100-choice.height_cm) <= 1+1e-6 for y in pair)]
        heights = [[round(y*100) for y in pair] for pair in layers.values()]
        found = (f"(detail, distance cm) {heights}" if heights
                 else f"no dry layer (network: {refused.get(k, 'no refusal recorded')})")
        require(len(matches) == 1, f"reviewed layer at {cell_name(k)}: expected one layer at "
                f"{choice.height_cm} cm in both tiers, found {found}")
        chosen[k] = matches[0]
    return chosen


def cell_name(k):
    east, south = position(k)
    return f"E{east} S{south}"


def require_reviewed_layers(reviewed, chosen, roots):
    """A reviewed layer counts only if it reaches the main stair past no other conflict."""
    for k, layer in reviewed.items():
        arrived = roots.get(k)
        require(chosen.get(k, 0) == layer and arrived == ROOT,
                f"reviewed layer at {cell_name(k)} does not reach the main stair: "
                + ("no conflict-free path arrives at it" if arrived is None
                   else f"its street starts at {cell_name(arrived)}"))


def resolve(fixed, edges, reviewed=None):
    """Flood the full layered graph, then remove conflicts and flood again.

    Unresolved arrivals propagate as possibilities even through a crossing.
    Only paths with a surviving, uniquely determined chain can authorize a cell.
    reviewed gives a cell's chosen support number: that cell is no conflict, and the second
    flood passes through no other support of it. Every other conflict stays one.
    """
    reviewed = reviewed or {}
    adj = defaultdict(set)
    for a, b in edges:
        adj[a].add(b)
        adj[b].add(a)

    def flood(banned, chosen_layers):
        reached = {p for p in adj if p[0] in fixed}
        queue = deque(sorted(reached))
        while queue:
            for other in adj[queue.popleft()]:
                if (other not in reached and other[0] not in banned
                        and chosen_layers.get(other[0], other[1]) == other[1]):
                    reached.add(other)
                    queue.append(other)
        return reached

    possible = flood(set(), {})
    arrivals = defaultdict(dict)
    for p in sorted(possible):
        k, i = p
        if k not in fixed:
            arrivals[k][i] = sorted(adj[p] & possible)
    conflicts = {k: row for k, row in arrivals.items() if len(row) > 1 and k not in reviewed}
    certain = flood(conflicts, reviewed)
    chosen = {k: i for k, i in sorted(certain) if k not in fixed}
    links = sorted((a[0], b[0]) for a, b in edges if a in certain and b in certain)
    return chosen, conflicts, sorted(arrivals.keys()-conflicts.keys()-chosen.keys()), links


WITNESSES = {
    "great": [(2, 42), (2, 55), (1, 55), (1, 56)],
    "cross head": [(-50, 75), (-50, 77), (-43, 77), (-43, 89)],
    "west head": [(-36, 142), (-36, 130), (2, 130)],
    "east head": [(42, 142), (42, 130), (8, 130)],
    "outer cross": [(-114, 71), (-114, 74), (-114, 77), (-119, 77), (-119, 81)],
}
for south in (75, 77):
    WITNESSES[f"cross foot {south}"] = [(-78, south), (-86, south)]
for side, east in (("west", -36), ("east", 42)):
    WITNESSES[side+" foot"] = [(east, 171), (east, 179)]
    WITNESSES[side+" exit"] = [(east, 209), (east, 218)]


def path(points):
    cells = [bank.index(points[0])]
    for a, b in pairwise(points):
        n = int(dist(a, b))
        step = (bank.index(b)-bank.index(a))//n
        cells.extend(bank.index(a)+j*step for j in range(1, n+1))
    return cells


def network(old, fixed, edges, reviewed):
    chosen, conflicts, dependent, extra = resolve(fixed, edges, reviewed)
    accepted = sorted(list(map(tuple, old["neighbours"])) + extra)
    parents, roots = s.components(fixed | chosen.keys(), accepted)
    require_reviewed_layers(reviewed, chosen, roots)
    joins = s.joins(old["prior_evidence"], roots, parents)
    print("added/conflicts/dependent/links", len(chosen), len(conflicts), len(dependent), len(extra))
    print("joins", [(r["original_root"], r["bank_cells"], r["remaining_roots"]) for r in joins])
    return chosen, conflicts, dependent, accepted, parents, roots, joins


def witnesses(options, chosen, roots, accepted, refused):
    result = {}
    for name, points in WITNESSES.items():
        ids = path(points)
        missing = [[a, b] for a, b in pairwise(ids) if s.stairs.edge(a, b) not in accepted]
        row = dict(path=ids, ES=points, missing=missing, end_root=roots.get(ids[-1]),
                   heights=[options[k][chosen.get(k, 0)] if k in roots else None for k in ids],
                   blockers={k: refused[k] for k in ids if k in refused})
        if missing and ids[0] in roots and ids[-1] in roots:
            a, b = missing[0][0], missing[-1][1]
            if a in roots and b in roots:
                u, v = (options[k][chosen.get(k, 0)] for k in (a, b))
                rise = [abs(x-y) for x, y in zip(u, v)]
                row["gap"] = dict(ids=[a, b], ES=[position(a), position(b)], heights=[u, v],
                                  plan_m=dist(position(a), position(b)), difference_m=rise,
                                  min_cardinal_steps=ceil(max(rise)/STEP))
        result[name] = row
    return result


def binding(pair):
    return {t: dict(y=y, surface=name, primitive=p, triangle=f)
            for t, (y, name, p, f) in zip(TIERS, pair, strict=True)}


def prior_kind(supports, arrivals):
    """A historical conflict's arrivals number the supports of the geometry that recorded them."""
    if any(int(i) >= len(supports) for i in arrivals):
        return "supports_changed"
    layers = [supports[int(i)] for i in arrivals]
    return "within_step" if all(max(v)-min(v) <= STEP for v in zip(*layers)) else "separated"


def compare(previous, options, chosen, conflicts, refused, accepted, roots, buried, aliases):
    prior, tree = previous
    groups = defaultdict(lambda: defaultdict(list))
    for key, arrivals in prior["conflicts"].items():
        k = int(key)
        status = "resolved" if k in chosen else refused.get(k, "bound")
        groups[prior_kind(options.get(k, []), arrivals)][status].append(k)
    prior_edges = set(map(tuple, tree["neighbours"]))
    current = set(accepted)
    prior_cells = set(map(int, tree["bindings"]))
    removed = sorted(prior_cells-roots.keys())
    changed = sorted(k for k in chosen if str(k) in prior["choices"]
                     and chosen[k] != prior["choices"][str(k)])
    multi = sorted(k for k, row in conflicts.items()
                   if any(max(v)-min(v) > STEP for v in zip(*(options[k][i] for i in row))))
    return dict(inventory=COMPARISON, prior_conflicts=groups,
                exposed_prior={kind: Counter(sum((k, i) not in buried and (k, i) not in aliases
                    for i in range(len(options.get(k, [])))) for ids in rows.values() for k in ids)
                    for kind, rows in groups.items()},
                separated_crossings=multi, close_ambiguities=sorted(conflicts.keys()-set(multi)),
                lost_cells=removed, changed_pairs=changed, lost_links=sorted(prior_edges-current),
                added_links=len(current-prior_edges), added_cells=len(roots.keys()-prior_cells),
                covered_m2=len(roots)-len(prior_cells),
                root_m2=sum(r == ROOT for r in roots.values())-prior["component_sizes"][str(ROOT)],
                components=len(set(roots.values()))-len(prior["component_sizes"]),
                edges=len(current)-len(prior_edges))


def surveyed_inventory(files):
    """What the sections were measured from: the release city's sums, else the RC-09 study."""
    return files["city"]["sums"] if "city" in files else s.INVENTORY


def build(data, survey_data, measured, net, previous):
    files, groups, old, prior, release = data
    fixed, original, options, evidence = survey_data
    blocked, edges, bad, hashes, buried, aliases, raw_edges = measured
    chosen, conflicts, dependent, accepted, parents, roots, joins = net
    refused = original.copy()
    bindings = old["bindings"].copy()
    for k, row in evidence.items():
        if k in chosen:
            del refused[k]
            bindings[str(k)] = binding(row["pairs"][chosen[k]])
        elif k in conflicts:
            refused[k] = "multiple reachable layers"
        elif not row["pairs"]:
            refused[k] = "no dry tier match"
        elif all((k, i) in buried for i in range(len(options[k]))):
            refused[k] = "all supports buried"
        elif all((k, i) in blocked or (k, i) in buried for i in range(len(options[k]))):
            refused[k] = "no clear turn"
        else:
            refused[k] = "no continuous arrival"
    for k in dependent:
        refused[k] = "depends on conflict"
    points = {position(k): options[k][chosen.get(k, 0)] for k in roots}
    floor, streets = bank.encode(points, {position(k): None if p is None else position(p)
                                          for k, p in parents.items()})
    tree = dict(old, streets=streets, floor=sha(floor), neighbours=accepted, bindings=bindings)
    report = s.coverage(groups, refused, roots)
    seen = set(accepted)
    bank_ids = files["prior"]["centres"]
    chain = files["prior"]["chain"]
    screened = files["prior"]["links"]["screened"]
    missing = [e for e in screened if s.stairs.edge(*e) not in seen]
    require(all(roots[k] == ROOT for k in bank_ids) and
            all(s.stairs.edge(*e) in seen for e in pairwise(chain)) and
            all(s.stairs.edge(*e) in seen for e in pairwise(bank_ids)), "bank regression")
    delta = compare(previous, options, chosen, conflicts, refused, accepted, roots, buried, aliases)
    downstream = files["prior"]["downstream"]
    report.update(comparison=delta, downstream={k: roots.get(k) for k in downstream}, stairs=joins, centreline=bank_ids, bank_chain=chain,
                  screened_total=len(screened), screened_missing=missing,
                  witnesses=witnesses(options, chosen, roots, seen, refused),
                  choices=chosen, conflicts=conflicts, dependent=dependent,
                  delta=dict(covered_m2=len(chosen),
                             root_m2=report["component_sizes"][ROOT]-prior["component_sizes"][str(ROOT)],
                             components=len(report["component_sizes"])-release["components"],
                             edges=len(accepted)-len(old["neighbours"])))
    if "city" in files:
        report["reviewed_layers"] = [asdict(choice) for choice in REVIEWED_LAYERS]
    placement = sha(files["placement.json"])
    sections = dict(network=files["network"], placement=placement,
                    inventory=surveyed_inventory(files),
                    tiers=TIERS, candidates=evidence, profiles_sha256=hashes,
                    blocked_turns=sorted(blocked.items()), failed_links=sorted(bad.items()),
                    compatible=edges, before_exposure=raw_edges,
                    buried=sorted(buried.items()), coincident=sorted(aliases.items()),
                    ES={k: position(k) for k in evidence},
                    exposure="At each candidate centre in each tier, all faces in (Y+.02,Y+2.20]. "
                    "Cover records [low Y, high Y, surface, primitive, triangle]. "
                    "Coincident pairs use greatest clear degree, then tier agreement and provenance. "
                    "Only measured edges of that representative survive.",
                    method="Nodes [cell, zero-based dry pair index], fixed index 0. "
                    "Hits [Y, surface, primitive, triangle]. All fixed components seed reachability. "
                    "Propagate every possibility, remove multi-level cells, then recompute. "
                    "Both tiers, raw and cm rise <=36 cm, continuous support union, "
                    "exact 0.35 m prism sweeps (0.36,2.20] on chord, 16 grade segments and turns. "
                    "Prior exclusions and pinned geometry rules apply. West and East centre water tests. "
                    "Profile hashes cover ordered attempted links, 17 float64 LE per link. "
                    "Gap step counts are rise-only lower bounds at 1 m cardinal spacing.")
    result = {"placement.json": files["placement.json"], "floor.i16le": floor,
              "street-tree.json": dump(tree), "coverage.json": dump(report),
              "sections.json": dump(sections)}
    result["release.json"] = dump(dict(
        release, network=files["network"], components=len(report["component_sizes"]),
        neighbours=len(accepted), grid=dict(release["grid"], cells=len(roots), holes=N-len(roots)),
        floor=sha(floor), street_tree=sha(result["street-tree.json"]),
        coverage=sha(result["coverage.json"]), sections=sha(result["sections.json"]),
        prior_network_retained=True, centreline_passed=True,
        limitations=release["limitations"]+["Only previously ambiguous cells reconsidered. "
            "Historical regression and screened flags retained. No ramp or stair changes."]))
    result["SHA256SUMS"] = s.checksums(result)
    return result


def readback(result, data, survey_data, measured):
    require(set(result) == set(s.FILES) and s.checksums(result) == result["SHA256SUMS"], "inventory")
    tree, report, release = (decode(result[k+".json"]) for k in ("street-tree", "coverage", "release"))
    old = data[2]
    fixed, _, options, evidence = survey_data
    require(all(d[k] is v for d in (tree, release) for k, v in s.stairs.FLAGS.items())
            and release["network"] == data[0]["network"]
            and tree["placement"] == release["placement"] == sha(result["placement.json"])
            == sha(data[0]["placement.json"]), "identity")
    for key, name in (("coverage", "coverage.json"), ("street_tree", "street-tree.json"),
                      ("floor", "floor.i16le"), ("sections", "sections.json")):
        require(release[key] == sha(result[name]), "release hash")
    reviewed = reviewed_nodes(data[0], survey_data, measured[4], measured[5])
    chosen, conflicts, dependent, extra = resolve(fixed, measured[1][::-1], reviewed)
    require(chosen == {int(k): i for k, i in report["choices"].items()}
            and decode(dump(conflicts)) == report["conflicts"] and dependent == report["dependent"],
            "arrival replay")
    edges = set(map(tuple, tree["neighbours"]))
    require(edges == set(map(tuple, old["neighbours"])) | set(extra)
            and len(edges) == len(tree["neighbours"]) == release["neighbours"]
            and not edges.intersection(map(tuple, old["forbidden"])), "link regression")
    streets = tree["streets"]
    grid = np.frombuffer(result["floor.i16le"], "<i2")
    roots = s.app.forest(streets, set(map(int, report["component_sizes"])))
    require(grid.size == N and set(np.flatnonzero(grid != bank.MISSING)) == roots.keys()
            == fixed | chosen.keys() == set(map(int, tree["bindings"]))
            and len(roots) == release["grid"]["cells"] and len(set(roots.values())) == release["components"]
            and Counter(roots.values()) == {int(k): n for k, n in report["component_sizes"].items()},
            "grid and components")
    for k in roots:
        key = str(k)
        row = old["bindings"][key] if k in fixed else binding(evidence[k]["pairs"][chosen[k]])
        p, x, y, z = streets[key]
        require(tree["bindings"][key] == row and (x/10000, z/10000) == position(k)
                and round(row["detail"]["y"]*100) == int(grid[k]) == y/100
                and (p is None or s.stairs.edge(k, p) in edges), "cell geometry")
    for a, b in edges:
        require(b-a in s.STEPS and abs(a%W-b%W) <= 1 and roots[a] == roots[b]
                and legal(options[a][chosen.get(a, 0)], options[b][chosen.get(b, 0)]), "edge geometry")
    require(report["stairs"] == s.joins(old["prior_evidence"], roots,
            {int(k): v[0] for k, v in streets.items()}) and all(roots[k] == ROOT
            for k in report["centreline"]), "route replay")
    prior = data[0]["prior"]
    require(report["centreline"] == prior["centres"] and report["bank_chain"] == prior["chain"]
            and all(s.stairs.edge(a, b) in edges for route in (prior["centres"], prior["chain"])
                    for a, b in pairwise(route)), "bank path")
    for name, ids in data[1].items():
        counts = report["denominators"][name]
        require(counts["total"] == len(ids) and counts["covered"] == len(ids & roots.keys())
                and counts["connected"] == sum(roots.get(k) == ROOT for k in ids), "areas")


def verify_geometry(root, files, old, result):
    """Replay the published additions with the original single-grid implementation."""
    tree = decode(result["street-tree.json"])
    added = set(map(int, tree["bindings"].keys()-old["bindings"].keys()))
    active = np.zeros((len(s.DIRECTIONS), N), bool)
    active[0, sorted(added)] = True
    for a, b in tree["neighbours"]:
        if a in added or b in added:
            active[1+s.STEPS.index(b-a), a] = True
    stone = s.walking_stone(files)
    for t in TIERS:
        h = np.full(N, np.nan)
        for key, row in tree["bindings"].items():
            h[int(key)] = row[t]["y"]
        hits = s.centres(s.geometry(root, files, t, True))
        s.supports(hits, t, {}, files["faces"][t], stone)
        for k in added:
            b = tree["bindings"][str(k)][t]
            require((h[k], b["surface"], b["primitive"], b["triangle"]) in hits[k],
                    "published support absent")
        del hits
        rays = overhead(s.geometry(root, files, t, False), added)
        require(all(hi <= h[k]+.02 or lo > h[k]+s.H for k in added
                    for lo, hi, *_ in rays[k]), "published buried support")
        del rays
        limits = np.full((*active.shape, 2), np.nan)
        limits[0, active[0]] = h[active[0], None]
        samples = [None]
        for j, (dx, dz) in enumerate(s.DIRECTIONS[1:], 1):
            limits[j], grades = s.profiles(s.geometry(root, files, t, True), h, active[j],
                                           dx, dz, set(), {}, stone)
            require(np.isfinite(grades[active[j]]).all(), "published support gap")
            samples.append(grades)
        collisions = s.sweep(s.geometry(root, files, t, False), limits, samples, set(), {})
        require(not collisions.any(), "published obstruction")
        print("geometry", t, active.sum(1), flush=True)


def surfaces_at(source, floors):
    """By cell, the surfaces facing up at its centre within the tiers' tolerance of its floor, given
    in cm by cell."""
    height = np.full(N, np.nan)
    height[list(floors)] = [cm/100 for cm in floors.values()]
    found = {k: set() for k in floors}
    for surface, _, _, faces in source:
        faces = faces[np.cross(faces[:, 1]-faces[:, 0], faces[:, 2]-faces[:, 0])[:, 1] > 1e-12]
        if not len(faces):
            continue
        for ids, f in s.raster(faces):
            use = np.isfinite(height[ids])
            ids, f = ids[use], f[use]
            w = s.weights(faces[f], ids)
            y = (w*faces[f, :, 1]).sum(1)
            near = (w.min(1) >= -1e-10) & (abs(y-height[ids]) <= s.TIER_TOLERANCE+HALF_CM)
            for k in ids[near].tolist():
                found[k].add(surface.removesuffix(".001"))
    return found


@dataclass(frozen=True)
class FloorDifference:
    """A cell whose surveyed floor is not the city's. A height is None where there is no floor.
    surfaces holds, per tier, what lies at the city's floor, or at the surveyed one of a new cell."""
    cell: int
    city_cm: int | None
    surveyed_cm: int | None
    surfaces: tuple


def floor_differences(root, files, surveyed, heights):
    def floored(floor, k):
        return None if floor[k] == bank.MISSING else int(floor[k])

    cells = np.flatnonzero(surveyed != heights).tolist()
    at = {k: int(heights[k] if heights[k] != bank.MISSING else surveyed[k]) for k in cells}
    found = [surfaces_at(s.geometry(root, files, t, False), at) for t in TIERS]
    return [FloorDifference(k, floored(heights, k), floored(surveyed, k),
                            tuple(sorted(rows[k]) for rows in found)) for k in cells]


def surface_counts(lost, n):
    """How many lost cells have each surface in tier n, the most common first."""
    counts = Counter(name for d in lost for name in d.surfaces[n] or ["no surface"])
    ranked = sorted(counts.items(), key=lambda c: (-c[1], c[0]))
    words = [f"{name} {count}" for name, count in ranked[:NAMED_SURFACES]]
    rest = ranked[NAMED_SURFACES:]
    if rest:
        words.append(f"others ({len(rest)} surfaces) {sum(count for _, count in rest)}")
    return ", ".join(words)


def difference_counts(differences):
    lost = [d for d in differences if d.surveyed_cm is None]
    new = sum(d.city_cm is None for d in differences)
    words = f"{len(lost)} lost, {new} new, {len(differences)-len(lost)-new} at another height"
    if not lost:
        return words
    tiers = "; ".join(f"{tier}: {surface_counts(lost, n)}" for n, tier in enumerate(TIERS))
    return f"{words}. At the lost cells' floor height now, {tiers}"


def write_differences(path, differences):
    with path.open("x", newline="") as stream:
        table = csv.writer(stream, lineterminator="\n")
        table.writerow(["east", "south", "expected_cm", "surveyed_cm", *TIERS])
        table.writerows((*position(d.cell), d.city_cm, d.surveyed_cm,
                         *(";".join(names) for names in d.surfaces)) for d in differences)


def require_release_floor(root, files, floor, report=None):
    """A release's routes rebuild refuses a continuity floor that differs from its heights.bin. The
    refusal says what differs; report is a CSV file that takes every differing cell."""
    if "heights" not in files:
        return
    surveyed, heights = (np.frombuffer(raw, "<i2") for raw in (floor, files["heights"]))
    cells = np.flatnonzero(surveyed != heights)
    if not cells.size:
        return
    differences = floor_differences(root, files, surveyed, heights)
    if report:
        write_differences(report, differences)
    first = [(position(int(k)), int(surveyed[k]), int(heights[k])) for k in cells[:8]]
    raise ValueError(f"floor differs from the city heights.bin in {cells.size} cells: "
                     f"{difference_counts(differences)}. First (ES, surveyed cm, city cm): {first}")


def require_new_report(path, inputs):
    """Refuse, before a long computation, a report that would overwrite or enter a folder."""
    bank.require_outside(path, inputs)
    require(path.parent.is_dir(), f"missing parent folder of {path}")
    require(not (path.exists() or path.is_symlink()), f"{path} already exists")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("crowns", type=bank.absolute_path)
    parser.add_argument("comparison", type=bank.absolute_path)
    for stage in ("bank", "stairs", "approaches", "network"):
        parser.add_argument("--"+stage, type=bank.absolute_path, required=True)
    parser.add_argument("--city", type=bank.absolute_path)
    parser.add_argument("--garden-cells", type=bank.absolute_path, metavar="FILE",
                        action="append", default=[])
    parser.add_argument("--write", type=bank.absolute_path, metavar="OUTPUT")
    parser.add_argument("--floor-differences", type=bank.absolute_path, metavar="FILE")
    args = parser.parse_args(argv)
    folders = (args.bank, args.stairs, args.approaches)
    roots = [path for path in (args.crowns, args.comparison, *folders, args.network,
                               args.city) if path]
    if args.write:
        bank.require_writable_output(args.write, roots)
    if args.floor_differences:
        require_new_report(args.floor_differences, [*roots, *filter(None, [args.write])])
    gardens = garden_mask(args.garden_cells)
    city = bank.release_root(args.city) if args.city else None
    previous = comparison(args.comparison)
    stages = s.Stages(*map(bank.release_root, folders))
    data = inputs(args.crowns, stages, bank.release_root(args.network), city, gardens)
    files, groups, old, report, _ = data
    surveyed = survey(args.crowns, files, groups, old, report)
    fixed, _, options, evidence = surveyed
    buried = exposure(args.crowns, files, options, options.keys()-fixed)
    print("buried", len(buried), flush=True)
    blocked = turns(args.crowns, files, options, fixed)
    measured = (blocked, *links(args.crowns, files, options, fixed, old, blocked))
    blocked, raw_edges, bad, hashes = measured
    edges, aliases = exposed_edges(raw_edges, buried, evidence)
    measured = blocked, edges, bad, hashes, buried, aliases, raw_edges
    reviewed = reviewed_nodes(files, surveyed, buried, aliases)
    net = network(old, fixed, edges, reviewed)
    result = build(data, surveyed, measured, net, previous)
    readback(result, data, surveyed, measured)
    require(result == build(data, surveyed, measured, net, previous), "determinism")
    print("preflight", sha(result["SHA256SUMS"]), flush=True)
    coverage = decode(result["coverage.json"])
    delta = coverage["comparison"]
    print("comparison", {k: len(v) if isinstance(v, list) else v for k, v in delta.items()
                         if k != "prior_conflicts"}, flush=True)
    print("prior conflicts", {k: {r: len(ids) for r, ids in rows.items()}
                              for k, rows in delta["prior_conflicts"].items()}, flush=True)
    require(all(j["bank_cells"] == j["total"] for j in net[-1]), "stair regression")
    require_release_floor(args.crowns, files, result["floor.i16le"], args.floor_differences)
    if args.write:
        with bank.output_folder(args.write, roots) as fd:
            actual = s.publish(fd, result)
        require(actual == result, "publication mismatch")
        readback(actual, data, surveyed, measured)
        verify_geometry(args.crowns, files, old, actual)
        print("verified", sha(actual["SHA256SUMS"]))


if __name__ == "__main__":
    main()

"""Private offline RC-11 route rebuild on the RC-09 v2 floor. Pass crowns and city, --write once.

Every legacy street link that touches the lateral impact set takes its heights from the
2c4e6706 detail floor. A link that no longer joins is rejoined by cardinal 1 m steps through
Agent 4's supported neighbours; a ramp is proposed only where no supported join exists, never
on a stair. Links outside the impact set stay byte-equal. The distance tier is never read.
Nothing is activated.
"""
import argparse
from collections import defaultdict, deque
from dataclasses import dataclass, field
from io import BytesIO
from itertools import takewhile
from pathlib import Path

import numpy as np

import rebuild_city_bank as bank
import rebuild_city_streets as s
import resolve_city_street_layers as layers
from audit_city_bank_sections import H, STEP
from check_city_full_release import PINS as CANAL_PINS, RC_REGISTER, RC_REGISTER_PIN, TREE
from check_city_full_release import decode, require, safe_step
from classify_city_bank import triangles
from rock_city_heights import MISSING

METRE = 10_000  # Street coordinates are in tenths of a millimetre.
N, W = s.N, s.W
DETAIL = "detail"
LAND = 2250  # 0.1 mm. The legacy survey's 0.225 m floor tolerance, that failed 475 of 7,754 links.
COVER_MARGIN = .02  # A face covers a cell in (Y+0.02, Y+H], the resolver's exposure rule.
IMPACT_PAD = 3  # The lateral study pads every changed box by 3 m.
# A rebuilt link has an impact end, or is a rejoin hop from a node one step out (its old parent
# is an impact cell) to a resolved neighbour, so every end lies within two cardinal steps.
PROBE_REACH = 2
WALKS_CHECKED = "endpoints and chains"
RAISED = ["weigh-house", "armillary", "meridian-great-doors",
          "site-41-east-belvedere", "site-43-west-belvedere"]
STAIR_PARTS = {"great-stair", "side-stairs", "west-stairs", "south-flights"}
HALL = (2, -6)
RAMP_RULE = "RC-11 owner scope: ramps only at missing joins, stairs v2 never reshaped"
FLAGS = dict(private=True, complete=False, walkers_enabled=False, activation_enabled=False)
FILES = ("release.json", "report.json", "routes.json", "street-tree.json", "SHA256SUMS")

OUTPUT = bank.OUTPUT.with_name("city-routes-rc11-2c4e6706")
CONTINUITY = layers.OUTPUT
CONTINUITY_SUMS = "50a1295efed1335abcd08d33cdf4abef0f78fa857197ae7b1c56dbd2a33a9122"
CONTINUITY_TREE = "e4aa571493c18a7f0549a5fb5d432db29db058f9b2638e318c7870f645835b12"
FLOOR = "ff129580b7af35000ccf443c80b147217485c8c181c2b22d359df86f076b1ff1"
CITY_SUMS = "4080c7e7b6ca7791eb191a2070d05b2212c582f2f450a47e15716e75010f6d7d"
LATERAL = "buildings-2c-lateral"
LATERAL_SUMS = "f9c283f142c25101be272b1de3b34845bc8807acb9e6c97f52f334ab78216cee"
STUDY = "c53fbac5a768c0e57b41826a2da6b9ed679fe337a3caa25b800ea03abf728b52"
BASE = "buildings-2c-portals/candidate/threshold"
BASE_PLACEMENT = "c3a7468fa62ab07c1b564e250eae211aded02b7d2fa038dbe36f5c773c59b63a"


def pair(a, b):
    return (a, b) if a < b else (b, a)


def pinned(path, digest):
    return bank.checked(path, digest)


def listed(root, pin, name):
    listing = bank.inventory(root, pin)
    require(name in listing, f"{name} not listed")
    return pinned(root/name, listing[name])


def cell_of(point):
    x, _, z = point
    return bank.index((round(x/METRE), round(z/METRE)))


def spot(k):
    """Cell k's (east, south) in 0.1 mm."""
    x, z = bank.position(k)
    return x*METRE, z*METRE


def cardinal(a, b):
    """The project's cardinal 1 m street step (check_city_full_release.safe_step), level ground."""
    try:
        safe_step([a[0], 0, a[1]], [b[0], 0, b[1]])
    except ValueError:
        return False
    return True


def cardinal_tree(streets):
    """Refuse any street link that is not a cardinal 1 m step."""
    for k, row in sorted(streets.items()):
        if row[0] is not None:
            parent = streets[row[0]]
            require(cardinal((row[1], row[3]), (parent[1], parent[3])),
                    f"street {k}: expected cardinal metre step to {row[0]}")


# Geometry, detail tier only.

def model_path(city, part, tier):
    require(tier == DETAIL, "walking reads the detail tier only")
    name = part[tier]["file"]
    require(name.startswith("../modules/detail/"), f"detail model path {name}")
    return city/name.removeprefix("../")


def read_model(path, entry):
    raw = pinned(path, entry["sha256"])
    require(len(raw) == entry["bytes"], f"size {path.name}")
    return raw


def detail_source(city, parts, box):
    (west, north), (east, south) = box
    for part in parts:
        (x0, _, z0), (x1, _, z1) = part["bounds"]["min"], part["bounds"]["max"]
        if x1 < west or x0 > east or z1 < north or z0 > south:
            continue
        raw = read_model(model_path(city, part, DETAIL), part[DETAIL])
        for primitive, (surface, faces) in enumerate(triangles(raw, part, DETAIL)):
            for start in range(0, len(faces), 50000):
                yield surface, primitive, start, faces[start:start+50000]


def headroom_cells(impact, floor):
    """Floored cells within PROBE_REACH cardinal steps of the impact set: every rebuilt end."""
    reach = impact.reshape(-1, W)
    for _ in range(PROBE_REACH):
        grown = reach.copy()
        grown[1:] |= reach[:-1]
        grown[:-1] |= reach[1:]
        grown[:, 1:] |= reach[:, :-1]
        grown[:, :-1] |= reach[:, 1:]
        reach = grown
    return set(np.flatnonzero(reach.ravel() & (floor != MISSING)).tolist())


def headroom(source, cells, floor):
    """Cells with any face in (Y+0.02, Y+H] above their floor height Y."""
    hits = layers.overhead(source, cells)
    covered = {}
    for k in sorted(cells):
        y = floor[k]/100
        covers = sorted(h for h in hits.get(k, ()) if h[1] > y+COVER_MARGIN and h[0] <= y+H)
        if covers:
            covered[k] = covers
    return covered


# The impact set.

def impact_boxes(base_parts, study):
    rows = [base_parts[k]["bounds"] for k in study["replace"] + RAISED]
    rows += list(study["parts"][DETAIL].values())
    return [(row["min"], row["max"]) for row in rows]


def impact_mask(boxes):
    z, x = np.mgrid[bank.NORTH:bank.NORTH+bank.ROWS, bank.WEST:bank.WEST+W]
    mask = np.zeros(x.shape, bool)
    for (west, _, north), (east, _, south) in boxes:
        mask |= ((x >= west-IMPACT_PAD) & (x <= east+IMPACT_PAD)
                 & (z >= north-IMPACT_PAD) & (z <= south+IMPACT_PAD))
    return mask.ravel()


def verify_impact(mask, finite, streets, impact):
    """The reconstructed mask must reproduce the study's impact.json exactly."""
    nodes = [int(k) for k in streets if mask[int(k)]]
    links = [int(k) for k, row in streets.items()
             if row[0] is not None and (mask[int(k)] or mask[row[0]])]
    require(impact["base"] == BASE_PLACEMENT
            and int((mask & finite).sum()) == impact["finite_cells"]
            and nodes == impact["nodes"] and len(nodes) == impact["street_nodes"]
            and links == impact["link_origins"] and len(links) == impact["incident_links"],
            "impact set does not reproduce impact.json")


# The rebuild.

@dataclass
class Rebuild:
    root: int
    streets: dict = field(default_factory=dict)
    failures: dict = field(default_factory=dict)
    rebuilt: set = field(default_factory=set)
    unchanged: set = field(default_factory=set)
    added: set = field(default_factory=set)
    resolved: set = field(default_factory=set)
    rejoins: list = field(default_factory=list)
    retired: list = field(default_factory=list)
    ramps: list = field(default_factory=list)
    stair_joins: list = field(default_factory=list)


@dataclass
class World:
    """The measured city a rebuild runs on: floor, impact set, support, stairs and headroom."""
    floor: np.ndarray
    impact: np.ndarray
    support: set
    stairs: set
    covered: dict
    probed: set
    graph: dict = field(init=False)

    def __post_init__(self):
        self.graph = adjacency(self.support)


def breadth_first(old, root):
    children = defaultdict(list)
    for k, row in old.items():
        if row[0] is not None:
            children[row[0]].append(k)
    order, queue = [], deque([root])
    while queue:
        k = queue.popleft()
        order.append(k)
        queue.extend(sorted(children[k]))
    require(len(order) == len(old), "street tree is not one tree")
    return order


def adjacency(support):
    graph = defaultdict(set)
    for a, b in support:
        graph[a].add(b)
        graph[b].add(a)
    return graph


def on_floor(height, cm):
    return cm != MISSING and abs(height - cm*100) <= LAND


def step_ok(ha, hb):
    """The resolver's legal step (STEP, and 36 cm after rounding) in exact 0.1 mm units."""
    return (abs(ha-hb) <= round(STEP*METRE)
            and abs(round(ha/100)-round(hb/100)) <= round(STEP*100))


def joins(a, b, ha, hb, world):
    """A walkable join between cells a and b at heights ha and hb, in 0.1 mm."""
    return (on_floor(ha, world.floor[a]) and on_floor(hb, world.floor[b])
            and step_ok(ha, hb) and pair(a, b) in world.support and cardinal(spot(a), spot(b)))


def link_failure(state, k, world):
    parent = state.streets[k][0]
    a, b = state.streets[k], state.streets[parent]
    if MISSING in (world.floor[k], world.floor[parent]):
        return "no floor"
    if not (on_floor(a[2], world.floor[k]) and on_floor(b[2], world.floor[parent])):
        return "off floor"
    if not step_ok(a[2], b[2]):
        return "rise"
    if pair(k, parent) not in world.support:
        return "no geometric support"
    if k in state.rebuilt and (k in world.covered or parent in world.covered):
        return "headroom"
    return None


def floor_row(row, k, world):
    if world.impact[k] and world.floor[k] != MISSING:
        return [row[0], row[1], int(world.floor[k])*100, row[3]]
    return list(row)


def walkable_cell(state, v, world):
    return (bool(world.impact[v]) and world.floor[v] != MISSING and v not in world.covered
            and v not in state.resolved)


def reachable(state, world):
    """Breadth-first predecessors from every resolved node through walkable impact cells."""
    previous, height, distance = {}, {}, {}
    queue = deque()
    for k in sorted(state.resolved):
        previous[k], height[k], distance[k] = None, state.streets[k][2], 0
        queue.append(k)
    while queue:
        u = queue.popleft()
        for v in sorted(world.graph.get(u, ())):
            if v in previous or not walkable_cell(state, v, world):
                continue
            hv = int(world.floor[v])*100
            if joins(u, v, height[u], hv, world):
                previous[v], height[v], distance[v] = u, hv, distance[u]+1
                queue.append(v)
    return previous, height, distance


def first_hop(state, k, reach, world):
    """k itself when it is reachable, else its nearest reachable supported neighbour."""
    previous, height, distance = reach
    if k in previous:
        return k
    if world.impact[k]:
        return None
    hops = [v for v in world.graph.get(k, ()) if v in previous
            and joins(k, v, state.streets[k][2], height[v], world)
            and (v in state.resolved or v not in world.covered)]
    return min(hops, key=lambda v: (distance[v], v), default=None)


def rejoin_path(state, k, reach, world):
    """The supported path from k back to the nearest node that already reaches main_stair."""
    hop = first_hop(state, k, reach, world)
    if hop is None:
        return None
    path = [k] if hop == k else [k, hop]
    while path[-1] not in state.resolved:
        path.append(reach[0][path[-1]])
    return path


def attach(state, path, world):
    for child, parent in zip(path, path[1:]):
        if child not in state.streets:
            x, z = bank.position(child)
            state.streets[child] = [parent, x*METRE, int(world.floor[child])*100, z*METRE]
            state.added.add(child)
        state.streets[child][0] = parent
        state.rebuilt.add(child)
        state.resolved.add(child)


def ramp(state, k):
    """Where a ramp is missing and its rise over the link's run. No ramp length rule exists."""
    child, parent = state.streets[k], state.streets[state.streets[k][0]]
    low, high = sorted((child, parent), key=lambda row: row[2])
    rise = (high[2]-low[2])/METRE
    run = (abs(child[1]-parent[1]) + abs(child[3]-parent[3]))//METRE
    return dict(link=[k, child[0]], low=low[1:], high=high[1:], rise_m=round(rise, 4), run_m=run,
                built=False, rule=RAMP_RULE)


def status(state, world):
    """Final link failures, and the nodes whose whole chain to main_stair passes."""
    failures, resolved = {}, set()
    for k in breadth_first(state.streets, state.root):
        parent = state.streets[k][0]
        if parent is None:
            if on_floor(state.streets[k][2], world.floor[k]):
                resolved.add(k)
            continue
        reason = link_failure(state, k, world)
        if reason:
            failures[k] = reason
        elif parent in resolved:
            resolved.add(k)
    return failures, resolved


def missing_joins(state, world):
    """A rebuilt link still too steep is a missing join: a ramp, or a stair left as built."""
    for k, reason in sorted(state.failures.items()):
        if reason != "rise" or k not in state.rebuilt:
            continue
        parent = state.streets[k][0]
        if k in world.stairs or parent in world.stairs:
            state.stair_joins.append([k, parent])
        else:
            state.ramps.append(ramp(state, k))


def rejoin(state, old, order, world):
    """Top down, keep each passing link and rejoin each broken rebuilt one if the floor allows."""
    reach = reachable(state, world)
    for k in order[1:]:
        if k in state.resolved:
            continue
        parent = state.streets[k][0]
        if parent in state.resolved and link_failure(state, k, world) is None:
            state.resolved.add(k)
        elif k in state.rebuilt:
            path = rejoin_path(state, k, reach, world)
            if path is not None:
                attach(state, path, world)
                state.rejoins.append(dict(node=k, old_parent=old[k][0], path=path))


def retire(state, world, keep):
    """Drop rebuilt impact nodes left without floor and without children, leaves first."""
    children = defaultdict(int)
    for row in state.streets.values():
        if row[0] is not None:
            children[row[0]] += 1

    def idle(k):
        return (k != state.root and k not in keep and world.impact[k]
                and world.floor[k] == MISSING and children[k] == 0)

    queue = sorted(k for k in state.rebuilt if idle(k))
    while queue:
        k = queue.pop()
        parent = state.streets.pop(k)[0]
        state.rebuilt.discard(k)
        state.retired.append(k)
        children[parent] -= 1
        if idle(parent):
            queue.append(parent)
    state.retired.sort()


def rebuild(old, world, root, keep=frozenset()):
    state = Rebuild(root)
    order = breadth_first(old, root)
    for k in order:
        parent = old[k][0]
        touches = bool(world.impact[k]) or (parent is not None and bool(world.impact[parent]))
        state.streets[k] = floor_row(old[k], k, world) if touches else list(old[k])
        (state.rebuilt if touches else state.unchanged).add(k)
    state.failures, state.resolved = status(state, world)
    rejoin(state, old, order, world)
    retire(state, world, keep)
    state.failures, state.resolved = status(state, world)
    missing_joins(state, world)
    return state


# Checks.

def edge_report(result):
    links = [k for k, row in result.streets.items() if row[0] is not None]
    failed = defaultdict(list)
    for k, reason in sorted(result.failures.items()):
        failed[reason].append(k)
    return dict(total=len(links), legacy=len(links)-len(result.added), retired=len(result.retired),
                passed=len(links)-len(result.failures), failed=dict(failed))


def stair_report(result, world):
    """Stairs v2 are never reshaped: every network node on a stair cell sits on its tread."""
    nodes = sorted(k for k in result.streets if k in world.stairs)
    moved = [k for k in nodes if k in result.rebuilt and result.streets[k][2] != world.floor[k]*100]
    return dict(network_nodes=len(nodes), off_tread=moved, ramps_on_stairs=sum(
        k in world.stairs for ramp in result.ramps for k in ramp["link"]))


def chain(result, k):
    keys, seen = [], set()
    while k is not None:
        require(k not in seen, f"cycle at street {k}")
        seen.add(k)
        keys.append(k)
        k = result.streets[k][0]
    return keys


def path_links(result, start, end):
    a, b = chain(result, start), chain(result, end)
    common = set(a) & set(b)
    return [*takewhile(lambda k: k not in common, a), *takewhile(lambda k: k not in common, b)]


def approach_report(result, approaches):
    report = {}
    for name, (start, end) in approaches.items():
        if start not in result.streets or end not in result.streets:
            report[name] = dict(passed=False, links=0, failed_links=[], missing=True)
            continue
        links = path_links(result, start, end)
        failed = [k for k in links if k in result.failures]
        report[name] = dict(passed=not failed, links=len(links), failed_links=failed)
    return report


def landing_failure(result, k, floor):
    if k not in result.streets:
        return "not a street"
    if floor[k] == MISSING:
        return "no floor"
    if not on_floor(result.streets[k][2], floor[k]):
        return "off floor"
    if k not in result.resolved:
        return "chain to main_stair fails"
    return None


def first_break(result, k):
    """The failing link nearest main_stair on k's chain, or None."""
    return next((c for c in reversed(chain(result, k)) if c in result.failures), None)


def binding_report(result, bindings, floor):
    failed, breaks = {}, {}
    for k in bindings:
        reason = landing_failure(result, k, floor)
        if reason:
            failed[str(k)] = reason
        if reason and k in result.streets:
            c = first_break(result, k)
            if c is not None:
                where = "rebuilt" if c in result.rebuilt else "unchanged"
                breaks[str(k)] = [c, result.failures[c], where]
    landed = sum(str(k) not in failed for k in bindings)
    where = [breaks[str(k)][2] for k in bindings if str(k) in breaks]
    return dict(total=len(bindings), landed=landed, failed=failed, first_breaks=breaks,
                broken_inside_impact=where.count("rebuilt"),
                broken_outside_impact=where.count("unchanged"))


def walk_report(result, routes, floor, impact):
    """Endpoints and chains only: bindings land and reach main_stair. Path points are not cast."""
    failed = {}
    for route in routes:
        reasons = []
        for end in ("entry", "exit"):
            k = route[end]
            reason = None if k is None else landing_failure(result, k, floor)
            if reason:
                reasons.append(f"{end} {k}: {reason}")
        inside = sum(bool(impact[cell_of(p)]) for p in route["points"])
        if inside:
            reasons.append(f"{inside} path points inside the impact set, not resurveyed")
        if reasons:
            failed[str(route["id"])] = reasons
    return dict(checked=WALKS_CHECKED, total=len(routes), passed=len(routes)-len(failed),
                failed=failed)


def headroom_report(result, world):
    """Every floored end of every rebuilt link must have been probed; floorless ends are counted."""
    ends = {c for k in result.rebuilt for c in (k, result.streets[k][0]) if c is not None}
    cells = sorted(c for c in ends if world.floor[c] != MISSING)
    unprobed = [c for c in cells if c not in world.probed]
    require(not unprobed, f"headroom not probed at {unprobed[:5]} ({len(unprobed)} cells)")
    failed = [c for c in cells if c in world.covered]
    covers = {str(c): [[round(lo, 4), round(hi, 4), name, primitive, triangle]
                       for lo, hi, name, primitive, triangle in world.covered[c]] for c in failed}
    return dict(cells=len(cells), floorless_ends=len(ends)-len(cells), probed=len(world.probed),
                failed_cells=failed, covers=covers)


def screened_report(result, screened, world):
    pairs = list(zip(screened, screened[1:]))
    walkable = [joins(a, b, int(world.floor[a])*100, int(world.floor[b])*100, world)
                if MISSING not in (world.floor[a], world.floor[b]) else False for a, b in pairs]
    linked = [(result.streets.get(a, [None])[0] == b or result.streets.get(b, [None])[0] == a)
              for a, b in pairs]
    return dict(pairs=len(pairs), walkable_on_floor=sum(walkable), network_links=sum(linked),
                failed_pairs=[list(p) for p, ok in zip(pairs, walkable) if not ok])


def rebuilt_routes(routes, result, impact):
    """Each route endpoint inside the impact set takes its rebuilt node height."""
    out, changed = [], []
    for route in routes:
        points = [list(p) for p in route["points"]]
        for end, i in (("entry", 0), ("exit", -1)):
            k = route[end]
            if k is None or not impact[k] or k not in result.streets:
                continue
            require(cell_of(points[i]) == k, f"route {route['id']} {end} off its binding")
            if points[i][1] != result.streets[k][2]:
                points[i][1] = result.streets[k][2]
                changed.append([route["id"], end])
        out.append(dict(route, points=points))
    return out, changed


# Inputs.

@dataclass
class Inputs:
    old: dict
    nav: dict
    routes: list
    world: World
    approaches: dict
    screened: list
    digests: dict
    study_impact: dict


def supported_pairs(tree):
    pairs = {pair(*p) for p in tree["neighbours"]}
    pairs |= {pair(int(k), row[0]) for k, row in tree["streets"].items() if row[0] is not None}
    return pairs - {pair(*p) for p in tree["forbidden"]}


def stair_cells(tree):
    cells = {int(k) for k, b in tree["bindings"].items()
             if b[DETAIL]["surface"].split("/")[0] in STAIR_PARTS}
    return cells | {k for p in tree["prior_evidence"]["physical"] for k in p}


def approach_ends(approaches, nav):
    ends = {name: (bank.index(tuple(a["start"])), bank.index(tuple(a["end"])))
            for name, a in approaches.items()}
    hall = bank.index(HALL)
    require([start for start, _ in ends.values()] + [hall] == nav["approaches"]
            and all(end == hall for _, end in ends.values()), "approach ends")
    return ends


def route_bindings(routes):
    return [r[end] for r in routes for end in ("entry", "exit") if r[end] is not None]


def cells_box(cells):
    keys = np.array(sorted(cells))
    x, z = keys % W + bank.WEST, keys // W + bank.NORTH
    return (int(x.min())-1, int(z.min())-1), (int(x.max())+1, int(z.max())+1)


def load_continuity():
    listing = bank.inventory(CONTINUITY, CONTINUITY_SUMS)
    require(listing["street-tree.json"] == CONTINUITY_TREE and listing["floor.i16le"] == FLOOR
            and listing["placement.json"] == s.PLACEMENT, "continuity pins")
    tree = decode(pinned(CONTINUITY/"street-tree.json", CONTINUITY_TREE))
    require(tree["floor"] == FLOOR and tree["placement"] == s.PLACEMENT
            and tree["main_stair"] == s.ROOT
            and all(tree[k] is v for k, v in FLAGS.items() if k in tree), "continuity tree")
    return tree


def load_city(city):
    listing = bank.inventory(city, CITY_SUMS)
    require(listing["heights.bin"] == FLOOR and listing["threshold/placement.json"] == s.PLACEMENT
            and listing[RC_REGISTER] == RC_REGISTER_PIN, "city pins")
    floor = np.frombuffer(pinned(city/"heights.bin", FLOOR), "<i2").astype(np.int64)
    require(floor.size == N, "city floor size")
    pinned(city/RC_REGISTER, RC_REGISTER_PIN)
    placement = decode(pinned(city/"threshold/placement.json", s.PLACEMENT))
    return floor, placement["parts"]


def load_lateral(crowns):
    root = crowns/LATERAL
    listing = bank.inventory(root, LATERAL_SUMS)
    require(listing["study.json"] == STUDY, "lateral study pin")
    return {name: decode(pinned(root/name, listing[name]))
            for name in ("impact.json", "study.json", "approaches.json")}, listing


def load_legacy(crowns):
    base = crowns/BASE
    parts = {p["id"]: p for p in decode(pinned(base/"placement.json", BASE_PLACEMENT))["parts"]}
    threshold = decode(pinned(base/"routes.json", s.JSON))
    with np.load(BytesIO(pinned(base/"routes.npz", s.NPZ)), allow_pickle=False) as data:
        finite = np.isfinite(data["height"]).ravel()
    nav = decode(pinned(crowns/bank.NAV/"city"/TREE, CANAL_PINS[TREE]))
    require(nav["placement"] == BASE_PLACEMENT and nav["study"] == STUDY
            and nav["source_routes"] == s.JSON and nav["main_stair"] == s.ROOT
            and len(nav["streets"]) == 8008 and len(threshold["routes"]) == 42
            and nav["bindings"] == route_bindings(threshold["routes"]), "legacy network")
    return parts, threshold, finite, nav


def load(crowns, city):
    require(crowns.is_absolute() and city.is_absolute(), "absolute paths required")
    tree = load_continuity()
    floor, parts = load_city(city)
    lateral, listing = load_lateral(crowns)
    base_parts, threshold, finite, nav = load_legacy(crowns)
    impact = impact_mask(impact_boxes(base_parts, lateral["study.json"]))
    verify_impact(impact, finite, threshold["streets"], lateral["impact.json"])
    probed = headroom_cells(impact, floor)
    covered = headroom(detail_source(city, parts, cells_box(probed)), probed, floor)
    old = {int(k): row for k, row in nav["streets"].items()}
    digests = dict(continuity_sums=CONTINUITY_SUMS, continuity_tree=CONTINUITY_TREE, floor=FLOOR,
                   city_sums=CITY_SUMS, placement=s.PLACEMENT, register=RC_REGISTER_PIN,
                   lateral_sums=LATERAL_SUMS, impact=listing["impact.json"], study=STUDY,
                   approaches=listing["approaches.json"], base_placement=BASE_PLACEMENT,
                   source_routes=s.JSON, source_network=s.NPZ, source_tree=CANAL_PINS[TREE])
    world = World(floor, impact, supported_pairs(tree), stair_cells(tree), covered, probed)
    return Inputs(old, nav, threshold["routes"], world, approach_ends(lateral["approaches.json"], nav),
                  tree["prior_evidence"]["screened_ids"], digests,
                  study_impact(lateral["impact.json"]))


def study_impact(impact):
    """The study's own impact counts, on the c3a7468f grid, already reproduced by verify_impact."""
    return {k: impact[k] for k in ("finite_cells", "street_nodes", "incident_links")}


# Output.

def keep(inputs):
    """Bindings and approach ends are never retired, so their failures stay visible."""
    return frozenset(inputs.nav["bindings"]) | frozenset(inputs.nav["approaches"])


def unchanged_proof(inputs, result):
    keys = sorted(result.unchanged)
    before = bank.sha(bank.dump({str(k): inputs.old[k] for k in keys}))
    after = bank.sha(bank.dump({str(k): result.streets[k] for k in keys}))
    require(before == after, "a link outside the impact set changed")
    return dict(links=len(keys), sha256_before=before, sha256_after=after)


def checks(inputs, result):
    world = inputs.world
    return dict(edges=edge_report(result),
                approaches=approach_report(result, inputs.approaches),
                bindings=binding_report(result, inputs.nav["bindings"], world.floor),
                walks=walk_report(result, inputs.routes, world.floor, world.impact),
                headroom=headroom_report(result, world),
                screened=screened_report(result, inputs.screened, world),
                stairs=stair_report(result, world))


def constants():
    return dict(step_m=STEP, step_rule="resolve_city_street_layers.legal in 0.1 mm integers: "
                "|dY| <= 0.36 m and |dY| <= 36 cm after rounding (audit_city_bank_sections.STEP); "
                "cardinal 1 m steps only (check_city_full_release.safe_step)",
                land_m=LAND/METRE, land_rule="legacy survey centre tolerance (check-city.py, .225)",
                headroom_m=H, cover_margin_m=COVER_MARGIN,
                headroom_rule="faces in (Y+0.02, Y+2.20] above each cell centre "
                "(audit_city_bank_sections.H, resolver exposure)",
                headroom_probe_reach_cells=PROBE_REACH,
                impact_pad_m=IMPACT_PAD, tier=DETAIL, ramp_rule=RAMP_RULE,
                ramp_record="rise and run only: no ramp length or slope rule is cited",
                walks_checked=WALKS_CHECKED)


def build(inputs):
    result = rebuild(inputs.old, inputs.world, s.ROOT, keep=keep(inputs))
    cardinal_tree(result.streets)
    report = checks(inputs, result)
    routes, changed = rebuilt_routes(inputs.routes, result, inputs.world.impact)
    streets = {str(k): result.streets[k] for k in sorted(result.streets)}
    tree = dict(FLAGS, placement=s.PLACEMENT, floor=FLOOR, source_tree=CANAL_PINS[TREE],
                source_routes=s.JSON, impact=inputs.digests["impact"], main_stair=s.ROOT,
                approaches=inputs.nav["approaches"], bindings=inputs.nav["bindings"],
                streets=streets)
    world = inputs.world
    report.update(constants=constants(), impact=dict(
        study=inputs.study_impact,
        floor_cells=int((world.impact & (world.floor != MISSING)).sum()),
        mask_cells=int(world.impact.sum()), covered_cells=len(world.covered),
        probed_cells=len(world.probed)),
        rebuilt=sorted(result.rebuilt), unchanged=unchanged_proof(inputs, result),
        added=sorted(result.added), retired=result.retired, rejoins=result.rejoins,
        ramps=result.ramps, stair_joins=result.stair_joins, routes_changed=changed)
    files = {"street-tree.json": bank.dump(tree),
             "routes.json": bank.dump(dict(FLAGS, placement=s.PLACEMENT, floor=FLOOR,
                                           source_routes=s.JSON, routes=routes)),
             "report.json": bank.dump(report)}
    summary = summarize(report, result)
    files["release.json"] = bank.dump(dict(FLAGS, inputs=inputs.digests, summary=summary,
                                           files={k: bank.sha(v) for k, v in files.items()}))
    files["SHA256SUMS"] = s.checksums_named(files, FILES[:-1])
    return files, summary


def summarize(report, result):
    return dict(links_rebuilt=len(result.rebuilt - result.added) - (result.root in result.rebuilt),
                links_retired=len(result.retired),
                links_unchanged=report["unchanged"]["links"], nodes_added=len(result.added),
                rejoins=len(result.rejoins), ramps=len(result.ramps),
                stair_joins=len(result.stair_joins),
                approaches_passed=sum(a["passed"] for a in report["approaches"].values()),
                approaches=len(report["approaches"]),
                edges_passed=report["edges"]["passed"], edges=report["edges"]["total"],
                bindings_landed=report["bindings"]["landed"], bindings=report["bindings"]["total"],
                bindings_broken_inside=report["bindings"]["broken_inside_impact"],
                bindings_broken_outside=report["bindings"]["broken_outside_impact"],
                walks_checked=report["walks"]["checked"],
                walks_passed=report["walks"]["passed"], walks=report["walks"]["total"],
                headroom_failures=len(report["headroom"]["failed_cells"]))


def readback(files, inputs):
    """Re-derive every link status from the published tree and compare with the report."""
    require(s.checksums_named(files, FILES[:-1]) == files["SHA256SUMS"], "checksums")
    tree, report = decode(files["street-tree.json"]), decode(files["report.json"])
    require(all(tree[k] is v for k, v in FLAGS.items()), "flags")
    published = Rebuild(s.ROOT, streets={int(k): row for k, row in tree["streets"].items()},
                        rebuilt=set(report["rebuilt"]))
    cardinal_tree(published.streets)
    for k in sorted(set(published.streets) - published.rebuilt):
        require(published.streets[k] == inputs.old[k], f"unchanged link {k} differs")
    published.failures, published.resolved = status(published, inputs.world)
    published.added, published.retired = set(report["added"]), report["retired"]
    require(edge_report(published) == report["edges"], "edge readback")
    require(binding_report(published, tree["bindings"], inputs.world.floor) == report["bindings"]
            and approach_report(published, inputs.approaches) == report["approaches"],
            "binding and approach readback")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("crowns", type=Path)
    parser.add_argument("city", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    inputs = load(args.crowns, args.city)
    files, summary = build(inputs)
    require(files == build(inputs)[0], "nondeterministic rebuild")
    readback(files, inputs)
    print(bank.dump(summary).decode(), end="")
    print("preflight", bank.sha(files["SHA256SUMS"]), flush=True)
    if args.write:
        with bank.directory(OUTPUT) as fd:
            actual = s.publish_named(fd, files, FILES)
        require(actual == files, "publication mismatch")
        readback(actual, inputs)
        print("verified", bank.sha(actual["SHA256SUMS"]))


if __name__ == "__main__":
    main()

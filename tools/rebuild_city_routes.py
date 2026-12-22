"""Private offline RC-11 citywide route rebuild on a release floor. Preflight, then --write once.

Rerun on any release with one command (absolute paths):

    python3 -B tools/rebuild_city_routes.py CROWNS CITY CONTINUITY \\
        [--garden-cells GARDENS] --write OUTPUT

CROWNS is the archive's master-fit crowns folder (the threshold routes, the canal navigation
tree and the lateral study, pinned by history). CITY is an unpacked release city root and
CONTINUITY the layer-continuity output made on the same floor; each is verified through its
own SHA256SUMS and every digest is recorded in release.json. A city floor or placement that
differs from the continuity's is refused, as is a release city's continuity whose record names
another city or another version of the street tools. GARDENS is a garden cell list (owner task RC-17)
on the same grid, origin and pitch (refused otherwise); its path, digest, release and parent
are recorded. A new garden file is one rerun of the same command.

Garden cells are not walkable: no node, link, rejoin, regrade or ramp uses them, they are
never patched and never listed as missing floor. A link touching a garden is rerouted
cardinally around it or retired, else left failing with the cause "garden".

Every floored cell is probed against the detail faces above it. A paving face no higher than
a safe step above heights.bin is a walkable surface the sampled floor misses (a floor
mismatch): the private floor-patch.json raises the cell to it, and every check runs on the
patched floor. A non-paving top there (canopy, planting, Bronze, Brass) is flagged for review
and never used as floor. Only a face above the walkable top and under the clearance is
overhead cover (headroom).

Steps and headroom are compared in whole cm (heights.bin), never in float: the continuity
survey's float32 heights put a 36 cm step at 0.36000061 m and refused it, and a ceiling 220 cm
over a patched floor reads 2.200001 m. Such a pair is re-derived on the
detail tier (stone support and an obstruction sweep in whole cm) and, if clear,
supported as an override listed in report.json. No other support refusal is weakened.

Every link of the 8,007-link tree is checked against the patched floor: cardinal 1 m steps,
landing tolerance, step, support and headroom. A passing link is kept byte-equal, proven by
rows derived from the input and published trees. A failing link is regraded onto the floor
only when both its ends lie in main_stair's walkable region (never down into a sunken pit),
or rejoined by cardinal 1 m steps over floored, supported, uncovered cells at least 0.55 m off
the south-flights railing; stairs v2 are never reshaped. A ramp is proposed only at a missing
join that a binding
chain or an approach needs, unless an owner decision withdrew it (WITHDRAWN_RAMPS); its GLB
and height patch go to the private output only. Cells a
binding or approach needs that have no floor, no support or no headroom are listed in
geometry-fixes.json, in words only; a floorless cell with stone at street height is a
floor-data gap (add it to the floor), not missing geometry.
With a release city's continuity, the lift passage paving is neither paving nor support at the
cells its survey records as lying under the island.
The distance tier is never read. Nothing is activated.
"""
import argparse
from collections import defaultdict, deque
from dataclasses import dataclass, field
from itertools import takewhile
import json
from math import ceil
from pathlib import Path
import struct

import numpy as np

import rebuild_city_bank as bank
import rebuild_city_streets as s
import resolve_city_street_layers as layers
from city_gardens import Gardens, load_gardens
from audit_city_bank_sections import H, STEP
from check_city_full_release import PINS as CANAL_PINS, PLACEMENT, TIERS, TREE
from check_city_full_release import decode, require, safe_step
from classify_city_bank import triangles
from rock_city_heights import MISSING

METRE = 10_000  # Street coordinates are in tenths of a millimetre.
N, W = s.N, s.W
DETAIL = "detail"
LAND = 2250  # 0.1 mm. The legacy survey's 0.225 m floor tolerance, that failed 475 of 7,754 links.
COVER_MARGIN = .02  # A face covers a cell in (Y+0.02, Y+H], the resolver's exposure rule.
IMPACT_PAD = 3  # The lateral study pads every changed box by 3 m.
NEARBY = 3  # Metres: a release part is near a cell when its plan box is this close.
REGRADED = {"off floor", "rise"}  # Failures a move onto the floor can mend.
WALKS_CHECKED = "endpoints and chains"
RAISED = ["weigh-house", "armillary", "meridian-great-doors",
          "site-41-east-belvedere", "site-43-west-belvedere"]
LATERAL_CENTRE = ["west-stairs", "rc-50-west-stair-lantern", "rc-58-east-stair-lantern"]
STAIR_PARTS = {"great-stair", "side-stairs", "west-stairs", "south-flights"}
HALL = (2, -6)
RAMP_RULE = ("RC-11 owner scope: a ramp only at a missing join that a binding chain or an "
             "approach needs, with no cardinal rejoin and no stair at either end")
RAMP_WIDTH = 1.0  # Metres, one street cell.
# Owner decisions that withdrew a ramp proposal (history): never published, the link keeps failing.
WITHDRAWN_RAMPS = {(642735, 642734): dict(
    site="E23 S272, a 2.31 m drop to the sunken plaza strip E16-E22 S270-S272 west of it",
    decision="RC-17 (owner, 21/12/2026): the sunken empty pits become mini gardens, soil and "
             "planting, not navigable. The marked picture is ramp-642735-before-oblique.png.",
    reason="A garden pit is not a missing join, so no ramp is built there.",
    review="NIT 1 (review of b054625): round 2 attempt 1's regrade flattened row S272 E16-E22 "
           "onto the plaza (the RC-17 garden pit) and so made the 2.31 m drop; the legacy row "
           "climbed from 0.20 m to 1.82 m over the -0.49 m plaza. Its ramp nearly re-created "
           "that gradient.",
    proposed_in="round 2 attempt 1 (b054625), ramp-642735.glb and ramp-642735-heights.json, "
                "kept only in the attempt 1 output",
    evidence=["renders/ramp-642735-before-oblique.png", "renders/ramp-642735-before-top.png",
              "renders/ramp-642735-after-oblique.png", "renders/ramp-642735-after-top.png"],
    pending="The RC-17 garden cells are an input (--garden-cells): row S272 E15-E22 lies in "
            "bed east-north, so its links are rerouted along the railed ramp (S274) or fail "
            "with the cause garden; south_flights in report.json gives the result.")}
# Paving words (case-insensitive): a near-floor top of another material (canopy, planting, Bronze,
# Brass, Lime, quay copings) is flagged for review and never used as floor.
PAVING = ("paving", "travertine", "limestone", "sandstone", "canal | floor", "compass pavement",
          "teal slate", "grout")
HALF_CM = .005  # Metres. Rises round to whole cm: the re-derived sweep sees faces this much lower.
# The south-flights incline railing (3d_assets, RC-17): reroutes keep 0.55 m off it laterally.
RAILINGS = ("south-flights/Houses | Bronze",)
RAIL_CLEARANCE = .55
RAIL_REACH = 3  # Metres: railing faces this close to a cell are measured.
# The RC-17 east site: bindings 602460 and 665495 (walks 38, 41) cross the south-flights ramp.
SOUTH_FLIGHTS = dict(bindings=[602460, 665495], walks=[38, 41], pedestal=642724,
                     east=[-4, 44], south=[259, 287], ramp_row=274, ramp_east=[12, 29])
FLAGS = dict(private=True, complete=False, walkers_enabled=False, activation_enabled=False)
SUMS = "SHA256SUMS"
ROUTE_FILE = "south-flights-route.json"  # The RC-17 site's nodes, for the render overlay.
REGISTER = "parts.json"  # The one release-*/parts.json listed; its placement digest must match.

# History pins: archive files fixed by earlier studies, the same for every release.
LATERAL = "buildings-2c-lateral"
LATERAL_SUMS = "f9c283f142c25101be272b1de3b34845bc8807acb9e6c97f52f334ab78216cee"
STUDY = "c53fbac5a768c0e57b41826a2da6b9ed679fe337a3caa25b800ea03abf728b52"
BASE = "buildings-2c-portals/candidate/threshold"
BASE_PLACEMENT = "c3a7468fa62ab07c1b564e250eae211aded02b7d2fa038dbe36f5c773c59b63a"


def pair(a, b):
    return (a, b) if a < b else (b, a)


def listed(root, pin, name):
    listing = bank.inventory(root, pin)
    require(name in listing, f"{name} not listed")
    return bank.checked(root/name, listing[name])


def cell_of(point):
    x, _, z = point
    return bank.index((round(x/METRE), round(z/METRE)))


def cell_point(k):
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


# Release roots, each verified through its own SHA256SUMS.

@dataclass(frozen=True)
class Root:
    """A release folder and the listing its own SHA256SUMS gives."""
    path: Path
    sums: str
    listing: dict

    def read(self, name):
        require(name in self.listing, f"{name} not listed in {self.path/SUMS}")
        return bank.checked(self.path/name, self.listing[name])


def release_root(path):
    require(path.is_absolute(), f"absolute path required: {path}")
    with bank.directory(path) as fd:
        sums = bank.sha(bank.read_at(fd, SUMS))
    return Root(path, sums, bank.inventory(path, sums))


def city_register(city, placement):
    """The one release register listed in the city whose placement digest matches."""
    names = [k for k in city.listing if k.startswith("release-") and k.endswith("/"+REGISTER)]
    require(len(names) == 1, f"expected one release register, found {names}")
    register = decode(city.read(names[0]))
    require(register["placement_sha256"] == placement, "register placement differs")
    return names[0], register


def continuity_tree(continuity, heights, placement):
    """The continuity street tree, refused unless it was made on this city's floor and placement."""
    floor, where = bank.sha(heights), bank.sha(placement)
    require(continuity.listing.get("floor.i16le") == floor
            and continuity.read("floor.i16le") == heights,
            "city floor differs from the continuity floor")
    tree = decode(continuity.read("street-tree.json"))
    require(tree["floor"] == floor, "city floor differs from the continuity floor")
    require(tree["placement"] == where and continuity.listing.get("placement.json") == where,
            "city placement differs from the continuity placement")
    require(tree["main_stair"] == s.ROOT
            and all(tree[k] is v for k, v in FLAGS.items() if k in tree), "continuity tree")
    return tree


def require_survey_record(release, city_sums, placement, heights):
    """A release city's continuity records the survey that made it: by these street tools, from
    this city, on this placement and floor. The study's continuity records no city."""
    record = release.get("city")
    if record is None:
        return
    for field, value, cause in (
            ("tool", s.tool_digest(), "by another version of the street tools"),
            ("sums", city_sums, "from another release city"),
            ("placement", bank.sha(placement), "on another placement"),
            ("floor", bank.sha(heights), "on another floor")):
        require(record.get(field) == value, f"continuity was surveyed {cause}")


# Geometry, detail tier only.

def model_name(part, tier):
    require(tier == DETAIL, "walking reads the detail tier only")
    name = part[tier]["file"]
    require(name.startswith("../modules/detail/"), f"detail model path {name}")
    return name.removeprefix("../")


def read_model(city, part):
    entry = part[DETAIL]
    raw = city.read(model_name(part, DETAIL))
    require(bank.sha(raw) == entry["sha256"] and len(raw) == entry["bytes"],
            f"placement entry {part['id']}")
    return raw


def touches(bounds, box):
    (west, north), (east, south) = box
    (x0, _, z0), (x1, _, z1) = bounds["min"], bounds["max"]
    return not (x1 < west or x0 > east or z1 < north or z0 > south)


def detail_source(city, parts, box):
    for part in parts:
        if not touches(part["bounds"], box):
            continue
        raw = read_model(city, part)
        for primitive, (named, faces) in enumerate(triangles(raw, part, DETAIL)):
            surface = s.without_bank_mark(named)
            for start in range(0, len(faces), 50000):
                yield surface, primitive, start, faces[start:start+50000]


def floored_cells(floor, gardens=frozenset()):
    """Every floored cell outside the gardens: headroom is probed citywide, so every link end
    is covered, and a garden cell is never probed or patched."""
    return set(np.flatnonzero(floor != MISSING).tolist()) - gardens


def paving(surface):
    return any(word in part_and_material(surface)[1].lower() for word in PAVING)


def within_safe_step(floor_m, top_m):
    """A top no higher above the floor than check_city_full_release.safe_step allows a step."""
    try:
        safe_step([0, round(floor_m*METRE), 0], [METRE, round(top_m*METRE), 0])
    except ValueError:
        return False
    return True


@dataclass(frozen=True)
class Survey:
    """The probe hits of each cell, split by the safe step: near-floor surfaces, the highest
    paving face of each floor mismatch, the non-paving tops left for review, and overhead covers."""
    surfaces: dict
    paved: dict
    review: dict
    covered: dict

    @property
    def tops(self):
        """Each floor mismatch's paving top, in whole cm."""
        return {k: centimetres(hit[1]) for k, hit in self.paved.items()}


def walking_paving(hit, cell, stone):
    """A paving face, unless the continuity's walking stone refuses it at this cell."""
    return paving(hit[2]) and not stone.refuses(hit[2], cell)


def probe(source, cells, floor, stone):
    """Split every face above a cell's floor Y. A face whose top lies within a safe step of Y is
    a near-floor surface: the highest paving one raises the floor to it, and a non-paving one
    (a paving the walking stone refuses counts as one) above that is left for review; neither is
    ever cover. A face in (top+0.02, top+H] above the walkable top is overhead cover. Heights
    compare in whole cm, like heights.bin."""
    hits = layers.overhead(source, cells)
    surfaces, raising, review, covered = {}, {}, {}, {}
    for k in sorted(cells):
        above = sorted(h for h in hits.get(k, ()) if over_margin(floor[k], h))
        near = [h for h in above if within_safe_step(floor[k]/100, h[1])]
        paved = [h for h in near if walking_paving(h, k, stone)]
        top = floor[k]
        if near:
            surfaces[k] = near
        if paved:
            raising[k] = highest(paved)
            top = centimetres(raising[k][1])
        unpaved = [h for h in near if h not in paved and over_margin(top, h)]
        if unpaved:
            review[k] = unpaved
        covers = [h for h in above if h not in near and over_margin(top, h)
                  and under_clearance(top, h)]
        if covers:
            covered[k] = covers
    return Survey(surfaces, raising, review, covered)


def centimetres(metres):
    return round(metres*100)


def over_margin(top_cm, hit):
    """A face whose top is more than the cover margin above a walkable top, in whole cm."""
    return centimetres(hit[1]) > top_cm+centimetres(COVER_MARGIN)


def under_clearance(top_cm, hit):
    """A face whose bottom is no higher than H above a walkable top, in whole cm."""
    return centimetres(hit[0]) <= top_cm+centimetres(H)


def part_and_material(name):
    part, _, material = name.partition("/")
    return part, material


def highest(hits):
    return max(hits, key=lambda h: (h[1], h))


def floor_patch(floor, survey):
    """heights.bin with every floor mismatch raised to its paving top, one row per patched cell,
    and one row per non-paving top left for review (never used as floor)."""
    patched, rows, review, tops = floor.copy(), {}, {}, survey.tops
    for k, cm in sorted(tops.items()):
        patched[k] = cm
        rows[k] = dict(patch_row(k, floor, survey.paved[k]), new_cm=cm)
    for k, hits in sorted(survey.review.items()):
        review[k] = dict(patch_row(k, floor, highest(hits)), top_cm=round(highest(hits)[1]*100),
                         patched_cm=tops.get(k), needs_review=True, used=False)
    return patched, rows, review


def patch_row(k, floor, top):
    part, material = part_and_material(top[2])
    east, south = bank.position(k)
    return dict(key=k, east=east, south=south, old_cm=int(floor[k]), part=part,
                material=material, surface_m=round(top[1], 4), heights_bin_m=int(floor[k])/100)


def floor_data_gaps(source, old, floor, stone):
    """Floorless tree cells with an uncovered paving top within a step of the street height:
    the stone is there and heights.bin misses it (a floor-data gap), with its top, part and
    material. Stone under an object (a pedestal on the paving) is no gap."""
    cells = {k for k in old if floor[k] == MISSING}
    hits = layers.overhead(source, cells) if cells else {}
    gaps = {}
    for k in sorted(cells):
        street, here = old[k][2], hits.get(k, ())
        tops = [h for h in here if walking_paving(h, k, stone) and h[1]-h[0] < 1e-6
                and step_ok(street, height_units(h[1])) and not covering(here, h)]
        if tops:
            top = min(tops, key=lambda h: (abs(height_units(h[1])-street), h))
            part, material = part_and_material(top[2])
            gaps[k] = dict(top_m=round(top[1], 4), top_cm=round(top[1]*100), part=part,
                           material=material, street_m=street/METRE)
    return gaps


def covering(hits, top):
    """The hits that cover a top face: above the near-floor band, bottom under the clearance."""
    top_cm = centimetres(top[1])
    return [h for h in hits if not within_safe_step(top[1], h[1]) and over_margin(top_cm, h)
            and under_clearance(top_cm, h)]


# Steps at the continuity's float limit, re-derived in whole 0.1 mm units on the detail tier.

def height_units(metres):
    """A surveyed height rounded to whole cm, in 0.1 mm units (heights.bin's precision)."""
    return centimetres(metres)*100


def tier_heights(tree, k):
    row = tree["bindings"].get(str(k))
    return None if row is None else tuple(row[t]["y"] for t in TIERS)


def at_step_limit(a, b, cm_a, cm_b):
    """The continuity's float step test (resolve_city_street_layers.legal) refuses the pair,
    but every tier's step and the heights.bin step pass in whole cm."""
    return (not layers.legal(a, b) and step_ok(cm_a*100, cm_b*100)
            and all(step_ok(height_units(u), height_units(v)) for u, v in zip(a, b, strict=True)))


def limit_pairs(tree, floor):
    """Cardinal pairs of surveyed cells the continuity left unsupported on its float step test
    alone, with each tier's heights: never surveyed for support, so re-derived here."""
    known = supported_pairs(tree) | {pair(*p) for p in tree["forbidden"]}
    found = {}
    for k in sorted(map(int, tree["bindings"])):
        a = tier_heights(tree, k)
        for j in (k+1, k+W):
            b = tier_heights(tree, j) if j < N else None
            if (b is None or (k, j) in known or not cardinal(cell_point(k), cell_point(j))
                    or not at_step_limit(a, b, int(floor[k]), int(floor[j]))):
                continue
            found[(k, j)] = (a, b)
    return found


def near_line(a, b, t, y):
    """A face height within a step of the link's straight line at parameter t, in whole cm."""
    return abs(height_units(y) - height_units(a+(b-a)*t)) <= round(STEP*METRE)


def continuity_stone(continuity):
    """The walking stone the continuity was surveyed with."""
    return s.walking_stone(decode(continuity.read("release.json")))


def support_spans(source, endpoints, stone):
    """The centre-line spans (rebuild_city_streets.intervals) of upward detail stone faces along
    each probed link, each within a step of the line between the link's ends."""
    starts = {1: {}, W: {}}
    for k, j in endpoints:
        starts[j-k][k] = (k, j)
    active = {d: np.isin(np.arange(N), list(links)) for d, links in starts.items()}
    spans = defaultdict(list)
    for surface, _, _, faces in source:
        if surface.removesuffix(".001") not in stone.surfaces:
            continue
        faces = faces[s.upward(faces)]
        for d, (dx, dz) in ((1, (1, 0)), (W, (0, 1))):
            if not len(faces) or not starts[d]:
                continue
            for ids, f in s.raster(faces, dx, dz):
                use = active[d][ids]
                if not use.any():
                    continue
                ok, lo, hi, u, v = s.intervals(faces[f[use]], ids[use], dx, dz)
                lo, hi, left = stone.carried(surface, ids[use], d, lo, hi)
                ok &= left
                for k, l, r, y, z in zip(*(x[ok].tolist() for x in (ids[use], lo, hi, u, v))):
                    a, b = endpoints[starts[d][k]]
                    if near_line(a, b, l, y) and near_line(a, b, r, z):
                        spans[starts[d][k]].append((l, r, y, z))
    return spans


def integer_grade(rows, a, b):
    """rebuild_city_streets.grade in whole cm: every parameter of the link is covered by
    measured stone within one legal rise band. The 17 samples in metres, or None."""
    spans = [(l, r, height_units(u), height_units(v)) for l, r, u, v in rows]
    ends = height_units(a), height_units(b)
    high = max([*ends] + [max(u, v) for _, _, u, v in spans])
    if not all(step_ok(high, y) for y in ends):
        return None
    end, samples = 0., [a] + [-np.inf]*15 + [b]
    for l, r, u, v in sorted(spans):
        if not step_ok(high, min(u, v)):
            continue
        if l > end+1e-10:
            return None
        end = max(end, r)
        for j in range(max(1, ceil(l*16-1e-10)), min(16, int(r*16+1e-10)+1)):
            samples[j] = max(samples[j], (u+(v-u)*(j/16-l)/(r-l))/METRE)
    return samples if end >= 1-1e-10 else None


def lowered(source):
    """The faces half a cm lower, so a rise counts above the step only in whole cm."""
    for surface, primitive, start, faces in source:
        yield surface, primitive, start, faces - [0, HALF_CM, 0]


@dataclass(frozen=True)
class Overrides:
    """Step-limit pairs: those the detail tier supports (now supported) and those it refuses."""
    supported: dict = field(default_factory=dict)
    refused: dict = field(default_factory=dict)


def support_recheck(sources, candidates, floor, stone):
    """Each step-limit pair re-derived on the detail tier in whole cm: stone support along the
    link in one legal rise band, then the continuity's obstruction sweep
    (resolve_city_street_layers.sweep) on faces half a cm lower. sources() gives a fresh
    detail source each call. Cover is not judged here: link_failure keeps the headroom rule."""
    probes = sorted(candidates)
    endpoints = {p: (candidates[p][0][0], candidates[p][1][0]) for p in probes}
    spans = support_spans(sources(), endpoints, stone) if probes else {}
    grades = np.full((len(probes), 17), np.nan)
    for i, p in enumerate(probes):
        samples = integer_grade(spans.get(p, []), *endpoints[p])
        if samples is not None:
            grades[i] = samples
    blocked = {}
    if probes:
        layers.sweep(lowered(sources()), [((k, 0), (j, 0)) for k, j in probes], grades, blocked,
                     DETAIL)
    supported, refused = {}, {}
    for i, p in enumerate(probes):
        row = override_row(p, candidates[p], floor)
        if not np.isfinite(grades[i]).all():
            refused[p] = dict(row, recheck="support gap or grade span on the detail tier")
        elif i in blocked:
            _, surface, primitive, triangle = blocked[i]
            refused[p] = dict(row, recheck=f"obstruction: {surface} primitive {primitive} "
                              f"triangle {triangle}")
        else:
            supported[p] = dict(row, recheck="detail stone support in one legal rise band and "
                                "a clear obstruction sweep, in whole cm")
    return Overrides(supported, refused)


def override_row(p, heights, floor):
    (k, j), (a, b) = p, heights
    reasons = [f"{t} |dY| {abs(u-v):.8f} m" for t, u, v in zip(TIERS, a, b)
               if not layers.legal((u,), (v,))]
    return dict(pair=list(p), cells=[list(bank.position(k)), list(bank.position(j))],
                continuity_reason="step refused in float by resolve_city_street_layers.legal "
                f"(|dY| <= {STEP} m): {'; '.join(reasons)}; never surveyed for support",
                tier_y_m=[list(a), list(b)], heights_bin_cm=[int(floor[k]), int(floor[j])],
                integer_dy_cm=abs(int(floor[k])-int(floor[j])),
                detail_dy_cm=abs(height_units(a[0])-height_units(b[0]))//100)


# The south-flights railing.

def railing_faces(source):
    chunks = [faces for surface, _, _, faces in source if surface in RAILINGS]
    return np.concatenate(chunks) if chunks else np.zeros((0, 3, 3))


def plan_distances(tri, point):
    """Horizontal distance from a point to each triangle's plan, zero inside it."""
    p, xz = np.asarray(point, float), tri[:, :, ::2]
    nearest = np.full(len(tri), np.inf)
    sides = []
    for i in range(3):
        a, edge = xz[:, i], xz[:, i-1]-xz[:, i]
        length = (edge*edge).sum(1)
        t = (((p-a)*edge).sum(1)/np.where(length > 0, length, 1)).clip(0, 1)
        nearest = np.minimum(nearest, np.hypot(*(p-a-t[:, None]*edge).T))
        sides.append(edge[:, 0]*(p-a)[:, 1]-edge[:, 1]*(p-a)[:, 0])
    sides = np.array(sides)
    inside = ((sides >= 0).all(0) | (sides <= 0).all(0)) & (abs(sides).sum(0) > 0)
    return np.where(inside, 0., nearest)


def rail_clearance(rails, k, floor_cm):
    """The horizontal distance from cell k's centre to the nearest railing face in its body band
    (top more than a step above the floor, bottom under the clearance), None if none is near."""
    y, (x, z) = floor_cm/100, bank.position(k)
    near = rails[(rails[:, :, 1].max(1)-y > STEP) & (rails[:, :, 1].min(1) <= y+H)
                 & (abs(rails[:, :, 0].mean(1)-x) <= RAIL_REACH)
                 & (abs(rails[:, :, 2].mean(1)-z) <= RAIL_REACH)]
    return round(float(plan_distances(near, (x, z)).min()), 4) if len(near) else None


def railed_cells(rails, floor):
    """Floored cells whose centre lies closer than RAIL_CLEARANCE to the railing."""
    if not len(rails):
        return frozenset()
    (x0, z0), (x1, z1) = rails[:, :, ::2].min((0, 1)), rails[:, :, ::2].max((0, 1))
    cells = [bank.index((x, z)) for x in range(int(np.floor(x0))-1, int(np.ceil(x1))+2)
             for z in range(int(np.floor(z0))-1, int(np.ceil(z1))+2)]
    return frozenset(k for k in cells if floor[k] != MISSING and (
        clearance := rail_clearance(rails, k, int(floor[k]))) is not None
        and clearance < RAIL_CLEARANCE)


# Part boxes at the given placement.

def part_boxes(parts):
    return {p["id"]: (p["bounds"]["min"], p["bounds"]["max"]) for p in parts}


def lateral_ids(study):
    return sorted(set(study["parts"][DETAIL]) | set(RAISED) | set(LATERAL_CENTRE))


def lateral_mask(boxes, ids):
    """The lateral parts' boxes at the given placement, padded like the study's."""
    missing = [k for k in ids if k not in boxes]
    require(not missing, f"lateral parts missing from the placement: {missing}")
    z, x = np.mgrid[bank.NORTH:bank.NORTH+bank.ROWS, bank.WEST:bank.WEST+W]
    mask = np.zeros(x.shape, bool)
    for k in ids:
        (west, _, north), (east, _, south) = boxes[k]
        mask |= ((x >= west-IMPACT_PAD) & (x <= east+IMPACT_PAD)
                 & (z >= north-IMPACT_PAD) & (z <= south+IMPACT_PAD))
    return mask.ravel()


def parts_near(boxes, k):
    x, z = bank.position(k)
    return sorted(name for name, ((x0, _, z0), (x1, _, z1)) in boxes.items()
                  if x0-NEARBY <= x <= x1+NEARBY and z0-NEARBY <= z <= z1+NEARBY)


# The rebuild.

@dataclass
class Rebuild:
    root: int
    streets: dict = field(default_factory=dict)
    failures: dict = field(default_factory=dict)
    resolved: set = field(default_factory=set)
    region: set = field(default_factory=set)
    regraded: set = field(default_factory=set)
    added: set = field(default_factory=set)
    rebuilt: set = field(default_factory=set)
    kept: set = field(default_factory=set)
    failing: set = field(default_factory=set)
    rejoins: list = field(default_factory=list)
    retired: list = field(default_factory=list)
    ramps: list = field(default_factory=list)
    off_path_joins: list = field(default_factory=list)
    stair_joins: list = field(default_factory=list)
    withdrawn_links: list = field(default_factory=list)


@dataclass(frozen=True)
class Joins:
    """Links still too steep, sorted by what they are."""
    ramps: list
    stair_joins: list
    off_path_joins: list
    withdrawn_links: list


@dataclass(frozen=True)
class Needs:
    """What the walking path needs: the bindings (with repeats), the approach ends and the walks."""
    bindings: list = ()
    approaches: dict = field(default_factory=dict)
    routes: list = ()


@dataclass
class World:
    """The measured city a rebuild runs on: the patched floor, lateral set, support (with the
    step-limit overrides), stairs, overhead cover, the floor mismatches the patch reconciled
    and the tops left for review, the garden cells, the railing and the cells too close to it,
    and the floorless cells with stone (floor-data gaps)."""
    floor: np.ndarray
    lateral: np.ndarray
    support: set
    stairs: set
    covered: dict
    probed: set
    mismatches: dict = field(default_factory=dict)
    review: dict = field(default_factory=dict)
    gardens: frozenset = frozenset()
    rails: np.ndarray = field(default_factory=lambda: np.zeros((0, 3, 3)))
    railed: frozenset = frozenset()
    stone: dict = field(default_factory=dict)
    overrides: Overrides = field(default_factory=Overrides)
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
    """A walkable join between cells a and b at heights ha and hb, in 0.1 mm; never a garden."""
    return (a not in world.gardens and b not in world.gardens
            and on_floor(ha, world.floor[a]) and on_floor(hb, world.floor[b])
            and step_ok(ha, hb) and pair(a, b) in world.support
            and cardinal(cell_point(a), cell_point(b)))


def link_failure(state, k, world):
    parent = state.streets[k][0]
    a, b = state.streets[k], state.streets[parent]
    if k in world.gardens or parent in world.gardens:
        return "garden"
    if MISSING in (world.floor[k], world.floor[parent]):
        return "no floor"
    if not (on_floor(a[2], world.floor[k]) and on_floor(b[2], world.floor[parent])):
        return "off floor"
    if not step_ok(a[2], b[2]):
        return "rise"
    if pair(k, parent) not in world.support:
        return "no geometric support"
    if k in world.covered or parent in world.covered:
        return "headroom"
    return None


def floor_height(world, k):
    return int(world.floor[k])*100


def walkable_region(world, root):
    """Cells main_stair reaches by cardinal safe steps over floored, supported, uncovered cells
    of the patched floor. A sunken pit, like a garden strip below a wall, lies outside it."""
    if world.floor[root] == MISSING or root in world.covered:
        return set()
    region, queue = {root}, deque([root])
    while queue:
        u = queue.popleft()
        for v in sorted(world.graph.get(u, ())):
            if (v not in region and world.floor[v] != MISSING and v not in world.covered
                    and joins(u, v, floor_height(world, u), floor_height(world, v), world)):
                region.add(v)
                queue.append(v)
    return region


def regrade(state, order, world):
    """Move both ends of a link failing off floor or by rise onto the patched floor, until none
    moves, but only when both ends lie in the walkable region."""
    moved = True
    while moved:
        moved = False
        for k in order[1:]:
            ends = (k, state.streets[k][0])
            if link_failure(state, k, world) not in REGRADED or not set(ends) <= state.region:
                continue
            for end in ends:
                if state.streets[end][2] != floor_height(world, end):
                    state.streets[end][2] = floor_height(world, end)
                    state.regraded.add(end)
                    moved = True


def walkable_cell(state, v, world):
    """A cell a rejoin may cross: floored, uncovered, not a garden, clear of the railing."""
    return (world.floor[v] != MISSING and v not in world.covered and v not in world.gardens
            and v not in world.railed and v not in state.resolved)


def reachable(state, world):
    """Breadth-first predecessors from every resolved node through walkable cells, citywide."""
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
            hv = floor_height(world, v)
            if joins(u, v, height[u], hv, world):
                previous[v], height[v], distance[v] = u, hv, distance[u]+1
                queue.append(v)
    return previous, height, distance


def first_hop(state, k, reach, world):
    """k itself when it is reachable, else its nearest reachable supported neighbour."""
    previous, height, distance = reach
    if k in previous:
        return k
    if world.floor[k] == MISSING or k in world.covered or k in world.gardens:
        return None
    hops = [v for v in world.graph.get(k, ()) if v in previous
            and joins(k, v, state.streets[k][2], height[v], world)]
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


def attach(state, path, reach, world):
    """Hang the path's nodes on each other; every reached cell sits on its floor."""
    for child, parent in zip(path, path[1:]):
        if child not in state.streets:
            x, z = bank.position(child)
            state.streets[child] = [parent, x*METRE, floor_height(world, child), z*METRE]
            state.added.add(child)
        state.streets[child][0] = parent
        if child in reach[1]:
            state.streets[child][2] = reach[1][child]
        state.resolved.add(child)


def rejoin(state, old, order, world):
    """Top down, keep each passing link and rejoin each failing one if the floor allows."""
    reach = reachable(state, world)
    for k in order[1:]:
        if k in state.resolved:
            continue
        if link_failure(state, k, world) is None:
            if state.streets[k][0] in state.resolved:
                state.resolved.add(k)
            continue
        path = rejoin_path(state, k, reach, world)
        if path is not None:
            attach(state, path, reach, world)
            state.rejoins.append(dict(node=k, old_parent=old[k][0], path=path))


def retire(state, world, keep):
    """Drop nodes left without floor, or in a garden, and without children, leaves first,
    never a kept key."""
    children = defaultdict(int)
    for row in state.streets.values():
        if row[0] is not None:
            children[row[0]] += 1

    def idle(k):
        return (k != state.root and k not in keep and k not in state.added
                and (world.floor[k] == MISSING or k in world.gardens) and children[k] == 0)

    queue = sorted(k for k in state.streets if idle(k))
    while queue:
        k = queue.pop()
        parent = state.streets.pop(k)[0]
        state.retired.append(k)
        children[parent] -= 1
        if idle(parent):
            queue.append(parent)
    state.retired.sort()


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


def street_chain(streets, k):
    """k and its parents up to the root."""
    keys, seen = [], set()
    while k is not None:
        require(k not in seen, f"cycle at street {k}")
        seen.add(k)
        keys.append(k)
        k = streets[k][0]
    return keys


def chain(result, k):
    return street_chain(result.streets, k)


def path_links(result, start, end):
    a, b = chain(result, start), chain(result, end)
    common = set(a) & set(b)
    return [*takewhile(lambda k: k not in common, a), *takewhile(lambda k: k not in common, b)]


def walking_links(result, needs):
    """Child keys of every link a binding chain or an approach needs."""
    links = {c for k in needs.bindings if k in result.streets for c in chain(result, k)[:-1]}
    for start, end in needs.approaches.values():
        if start in result.streets and end in result.streets:
            links.update(path_links(result, start, end))
    return links


def sorted_joins(state, world, walking):
    """Each link still too steep: a stair join, a ramp at a missing join on the walking path,
    a ramp an owner decision withdrew, or an off-path record."""
    found = Joins([], [], [], [])
    for k, reason in sorted(state.failures.items()):
        if reason != "rise":
            continue
        parent = state.streets[k][0]
        if k in world.stairs or parent in world.stairs:
            found.stair_joins.append([k, parent])
        elif (k, parent) in WITHDRAWN_RAMPS:
            found.withdrawn_links.append([k, parent])
        elif k in walking:
            found.ramps.append(ramp(state, k))
        else:
            found.off_path_joins.append([k, parent])
    return found


def apply_joins(state, world, needs):
    """Sort the links still too steep (sorted_joins) into the rebuild's lists."""
    found = sorted_joins(state, world, walking_links(state, needs))
    state.ramps, state.stair_joins = found.ramps, found.stair_joins
    state.off_path_joins, state.withdrawn_links = found.off_path_joins, found.withdrawn_links


def classify(state, old):
    """Legacy rows kept byte-equal and passing, rebuilt, or left failing as they were."""
    for k in old:
        if k == state.root or k not in state.streets:
            continue
        if state.streets[k] != old[k]:
            state.rebuilt.add(k)
        elif k in state.failures:
            state.failing.add(k)
        else:
            state.kept.add(k)


def rebuild(old, world, root, keep=frozenset(), needs=Needs()):
    """Re-derive the street tree on the floor; needs tells which missing joins are ramp sites."""
    state = Rebuild(root, streets={k: list(row) for k, row in old.items()},
                    region=walkable_region(world, root))
    order = breadth_first(old, root)
    regrade(state, order, world)
    state.failures, state.resolved = status(state, world)
    rejoin(state, old, order, world)
    retire(state, world, keep)
    state.failures, state.resolved = status(state, world)
    apply_joins(state, world, needs)
    classify(state, old)
    return state


# Ramps: private proposals, never written into a release.

def ramp(state, k):
    """The missing join, its rise, and the cardinal run the step rule needs to climb it."""
    child, parent = state.streets[k], state.streets[state.streets[k][0]]
    low, high = sorted((child, parent), key=lambda row: row[2])
    rise = high[2]-low[2]
    return dict(link=[k, child[0]], low=low[1:], high=high[1:], rise_m=round(rise/METRE, 4),
                run_m=1, steps=ceil(rise/round(STEP*METRE)), built=False, rule=RAMP_RULE)


def ramp_cells(site, world):
    """Cells of a straight ramp from the high cell down past the low cell, one per legal step."""
    (lx, _, lz), (hx, _, hz) = site["low"], site["high"]
    dx, dz = (lx-hx)//METRE, (lz-hz)//METRE
    x, z = hx//METRE, hz//METRE
    top = site["high"][1]
    cells = []
    for i in range(site["steps"]+1):
        k = bank.index((x+i*dx, z+i*dz))
        cells.append((k, top - (top-site["low"][1])*i//site["steps"]))
    require(all(world.floor[k] != MISSING for k, _ in cells[1:]),
            f"ramp {site['link']} runs over floorless cells")
    require(not any(k in world.gardens for k, _ in cells), f"ramp {site['link']} enters a garden")
    return cells


def height_patch(site, world):
    cells = ramp_cells(site, world)
    return dict(FLAGS, link=site["link"], rule=RAMP_RULE, units="cm, heights.bin cells",
                cells=[dict(key=k, east=bank.position(k)[0], south=bank.position(k)[1],
                            old_cm=int(world.floor[k]), new_cm=round(y/100)) for k, y in cells])


def ramp_glb(site, world):
    """A simple wedge in city coordinates (east, up, south), one cell wide, on the patch heights."""
    cells = ramp_cells(site, world)
    (x0, z0), (x1, z1) = bank.position(cells[0][0]), bank.position(cells[-1][0])
    across = np.array([abs(np.sign(z1-z0)), 0, abs(np.sign(x1-x0))]) * RAMP_WIDTH/2
    start = np.array([x0, cells[0][1]/METRE, z0])
    end = np.array([x1, cells[-1][1]/METRE, z1])
    base = min(world.floor[k] for k, _ in cells)/100 - .3
    top = [start-across, start+across, end+across, end-across]
    bottom = [[p[0], base, p[2]] for p in top]
    return wedge_glb(np.array(top + bottom, "<f4"))


WEDGE_FACES = [0, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6, 0, 4, 5, 0, 5, 1,
               1, 5, 6, 1, 6, 2, 2, 6, 7, 2, 7, 3, 3, 7, 4, 3, 4, 0]


def wedge_glb(vertices):
    indices = np.array(WEDGE_FACES, "<u2")
    blob = vertices.tobytes() + indices.tobytes()
    doc = dict(
        asset=dict(version="2.0", generator="rebuild_city_routes ramp proposal"),
        scene=0, scenes=[dict(nodes=[0])], nodes=[dict(name="ramp-proposal", mesh=0)],
        meshes=[dict(primitives=[dict(attributes=dict(POSITION=0), indices=1, material=0)])],
        materials=[dict(name="Ramp proposal", pbrMetallicRoughness=dict(
            baseColorFactor=[1.0, 0.45, 0.05, 1.0], metallicFactor=0.0))],
        buffers=[dict(byteLength=len(blob))],
        bufferViews=[dict(buffer=0, byteOffset=0, byteLength=vertices.nbytes),
                     dict(buffer=0, byteOffset=vertices.nbytes, byteLength=indices.nbytes)],
        accessors=[dict(bufferView=0, componentType=5126, count=len(vertices), type="VEC3",
                        min=vertices.min(0).tolist(), max=vertices.max(0).tolist()),
                   dict(bufferView=1, componentType=5123, count=len(indices), type="SCALAR")])
    text = json.dumps(doc, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    blob += b"\0" * (-len(blob) % 4)
    chunks = (struct.pack("<II", len(text), 0x4E4F534A) + text
              + struct.pack("<II", len(blob), 0x004E4942) + blob)
    return struct.pack("<III", 0x46546C67, 2, 12+len(chunks)) + chunks


def ramp_files(ramps, world):
    files = {}
    for site in ramps:
        name = f"ramp-{site['link'][0]}"
        files[f"{name}.glb"] = ramp_glb(site, world)
        files[f"{name}-heights.json"] = bank.dump(height_patch(site, world))
    return files


# Checks.

def edge_report(result):
    links = [k for k, row in result.streets.items() if row[0] is not None]
    failed = defaultdict(list)
    for k, reason in sorted(result.failures.items()):
        failed[reason].append(k)
    return dict(total=len(links), legacy=len(links)-len(result.added), retired=len(result.retired),
                passed=len(links)-len(result.failures), failed=dict(failed))


def stair_report(result, world):
    """Stairs v2 are never reshaped: every moved or added node on a stair cell sits on its tread."""
    nodes = sorted(k for k in result.streets if k in world.stairs)
    moved = [k for k in nodes if (k in result.rebuilt or k in result.added)
             and result.streets[k][2] != floor_height(world, k)]
    return dict(network_nodes=len(nodes), off_tread=moved, ramps_on_stairs=sum(
        k in world.stairs for site in result.ramps for k in site["link"]))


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


def landing_failure(result, k, floor, gardens=frozenset()):
    if k not in result.streets:
        return "not a street"
    if k in gardens:
        return "garden"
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


def binding_report(result, bindings, floor, gardens=frozenset()):
    failed, breaks = {}, {}
    for k in bindings:
        reason = landing_failure(result, k, floor, gardens)
        if reason:
            failed[str(k)] = reason
        if reason and k in result.streets:
            c = first_break(result, k)
            if c is not None:
                where = "rebuilt" if c in result.rebuilt or c in result.added else "legacy"
                breaks[str(k)] = [c, result.failures[c], where]
    landed = sum(str(k) not in failed for k in bindings)
    where = [breaks[str(k)][2] for k in bindings if str(k) in breaks]
    return dict(total=len(bindings), distinct=len(set(bindings)), landed=landed,
                landed_distinct=len({k for k in bindings if str(k) not in failed}),
                failed=failed, first_breaks=breaks,
                broken_on_rebuilt=where.count("rebuilt"), broken_on_legacy=where.count("legacy"))


def walk_report(result, routes, floor, gardens=frozenset()):
    """Endpoints and chains only: bindings land and reach main_stair. Path points are not cast."""
    failed = {}
    for route in routes:
        reasons = []
        for end in ("entry", "exit"):
            k = route[end]
            reason = None if k is None else landing_failure(result, k, floor, gardens)
            if reason:
                reasons.append(f"{end} {k}: {reason}")
        if reasons:
            failed[str(route["id"])] = reasons
    return dict(checked=WALKS_CHECKED, total=len(routes), passed=len(routes)-len(failed),
                failed=failed)


def link_ends(result):
    return {c for k, row in result.streets.items() if row[0] is not None for c in (k, row[0])}


def headroom_report(result, world):
    """Every floored end of every link outside the gardens must have been probed; floorless and
    garden ends are counted. Every covered cell is listed with its covers and the surface it
    stands on."""
    ends = link_ends(result)
    garden_ends = ends & world.gardens
    cells = sorted(c for c in ends - garden_ends if world.floor[c] != MISSING)
    unprobed = [c for c in cells if c not in world.probed]
    require(not unprobed, f"headroom not probed at {unprobed[:5]} ({len(unprobed)} cells)")
    failed = [c for c in cells if c in world.covered]
    covers = {str(c): cover_rows(world, c) for c in failed}
    mismatched = [c for c in cells if c in world.mismatches]
    return dict(cells=len(cells), floorless_ends=len(ends)-len(garden_ends)-len(cells),
                garden_ends=len(garden_ends), probed=len(world.probed),
                covered_cells=len(world.covered), covered=covered_rows(world, ends),
                failed_cells=failed, covers=covers,
                floor_mismatch_cells=len(world.mismatches), floor_mismatch_link_ends=mismatched,
                rule="overhead cover only: a near-floor face (within a safe step above "
                "heights.bin) is a floor mismatch or a top left for review, never cover")


def covered_rows(world, ends):
    """Each covered cell: where it is, the surface it stands on (the patch row, or heights.bin)
    and its covers with their heights above that floor."""
    return [dict(key=k, east=bank.position(k)[0], south=bank.position(k)[1],
                 floor_m=int(world.floor[k])/100, link_end=k in ends,
                 stands_on=world.mismatches.get(k, "heights.bin"), covers=cover_rows(world, k))
            for k in sorted(world.covered)]


def cover_rows(world, k):
    """Each cover of cell k with its low and top heights above the cell's walkable floor."""
    y = int(world.floor[k])/100
    return [dict(low_m=round(lo, 4), top_m=round(hi, 4), part=part_and_material(name)[0],
                 material=part_and_material(name)[1], primitive=primitive, triangle=triangle,
                 low_above_floor_m=round(lo-y, 4), top_above_floor_m=round(hi-y, 4))
            for lo, hi, name, primitive, triangle in world.covered[k]]


def by_material(rows):
    counts = defaultdict(int)
    for row in rows:
        counts[f"{row['part']}/{row['material']}"] += 1
    return dict(sorted(counts.items()))


def floor_mismatch_report(result, world):
    """The paving surfaces heights.bin does not match, reconciled by the floor patch, and the
    non-paving tops left for review."""
    ends = link_ends(result)
    rows = [dict(row, link_end=k in ends) for k, row in sorted(world.mismatches.items())]
    review = [dict(row, link_end=k in ends) for k, row in sorted(world.review.items())]
    parts = defaultdict(int)
    for row in rows:
        parts[row["part"]] += 1
    return dict(cells=len(rows), link_ends=sum(row["link_end"] for row in rows),
                by_part=dict(sorted(parts.items())), by_material=by_material(rows), rows=rows,
                needs_review=len(review), needs_review_link_ends=sum(r["link_end"] for r in review),
                needs_review_by_material=by_material(review), review_rows=review,
                reconciled_by="floor-patch.json (private): the paving surface wins over the "
                "sampled floor; never written into the release, no geometry is removed")


def regrade_report(result, world):
    """Every regraded node lies in the walkable region on its patched floor: never under a
    walkable surface it stood on, never under cover and never down in a sunken pit."""
    region = walkable_region(world, result.root)
    violations = sorted(k for k in result.regraded if k not in region
                        or result.streets[k][2] != floor_height(world, k))
    return dict(nodes=len(result.regraded), region_cells=len(region), violations=violations)


def withdrawn_report(result, world, needs):
    """Ramp proposals an owner decision withdrew, with the bindings still waiting on them."""
    rows = []
    for link, record in sorted(WITHDRAWN_RAMPS.items()):
        cells = set(link)
        waiting = sorted({b for b in needs.bindings if b in result.streets
                          and cells & set(chain(result, b))})
        rows.append(dict(record, link=list(link), supported=pair(*link) in world.support,
                         failure=result.failures.get(link[0]),
                         found_by_rule_this_run=list(link) in result.withdrawn_links,
                         bindings_waiting=waiting))
    return rows


def override_report(world):
    """The pairs the continuity refused on its float step test alone, re-derived here."""
    rows = [world.overrides.supported[p] for p in sorted(world.overrides.supported)]
    refused = [world.overrides.refused[p] for p in sorted(world.overrides.refused)]
    return dict(supported=len(rows), refused=len(refused), support_overrides=rows,
                refused_rows=refused,
                rule="a pair the continuity's float step test refused (|dY| just over 0.36 m in "
                "float32) whose steps pass in whole cm on both tiers and on heights.bin is "
                "supported only if the detail tier shows stone support in one "
                "legal rise band and a clear obstruction sweep; no other refusal is overridden")


def garden_report(result, world, old, needs, gardens):
    """What the gardens changed: the beds, each legacy link that touched a garden (rerouted,
    retired or left failing), and the bindings and walks whose legacy chain crossed one."""
    touching = sorted(k for k, row in old.items()
                      if row[0] is not None and {k, row[0]} & world.gardens)
    retired = [k for k in touching if k not in result.streets]
    failing = [k for k in touching if result.failures.get(k) == "garden"]
    rerouted = [k for k in touching if k in result.streets and k not in failing]
    affected = sorted({b for b in needs.bindings
                       if b in old and set(street_chain(old, b)) & world.gardens})
    landed = [b for b in affected if landing_failure(result, b, world.floor, world.gardens) is None]
    walks = [r for r in needs.routes if {r["entry"], r["exit"]} & set(affected)]
    return dict(file=gardens.record, beds=list(gardens.beds), cells=len(world.gardens),
                legacy_nodes=sum(k in world.gardens for k in old), links_touching=len(touching),
                rerouted=rerouted, retired=retired, failing=failing,
                nodes_left_in_gardens=sorted(k for k in result.streets if k in world.gardens),
                bindings=dict(distinct=affected, landed=landed,
                              failing=[b for b in affected if b not in landed]),
                walks=dict(ids=[r["id"] for r in walks], passed=[
                    r["id"] for r in walks if all(r[end] is None or r[end] in landed
                                                  for end in ("entry", "exit"))]))


def site_cell(k):
    (x0, x1), (z0, z1), (x, z) = SOUTH_FLIGHTS["east"], SOUTH_FLIGHTS["south"], bank.position(k)
    return x0 <= x <= x1 and z0 <= z <= z1


def node_row(result, world, k):
    x, z = bank.position(k)
    clearance = (None if world.floor[k] == MISSING
                 else rail_clearance(world.rails, k, int(world.floor[k])))
    return dict(key=k, east=x, south=z, height_m=result.streets[k][2]/METRE,
                floor_m=None if world.floor[k] == MISSING else int(world.floor[k])/100,
                rail_clearance_m=clearance,
                rail_clear=clearance is None or clearance >= RAIL_CLEARANCE,
                failure=result.failures.get(k))


def south_flights_report(result, world, gardens):
    """The chains of the south-flights bindings through the RC-17 site: each node with its rail
    clearance, whether the chain lands, uses the ramp row or the pedestal; and the 3d_assets
    via and retire proposals checked against the rules."""
    site, rows = SOUTH_FLIGHTS, []
    for b in site["bindings"]:
        nodes = [k for k in chain(result, b) if site_cell(k)] if b in result.streets else []
        brk = first_break(result, b) if b in result.streets else None
        x0, x1 = site["ramp_east"]
        rows.append(dict(
            binding=b, failure=landing_failure(result, b, world.floor, world.gardens),
            first_break=None if brk is None else [brk, result.failures[brk]],
            uses_pedestal=site["pedestal"] in nodes,
            ramp_row_nodes=[k for k in nodes if bank.position(k)[1] == site["ramp_row"]
                            and x0 <= bank.position(k)[0] <= x1],
            garden_nodes=[k for k in nodes if k in world.gardens],
            site_nodes=[node_row(result, world, k) for k in nodes]))
    return dict(site=dict(site), rail_surfaces=list(RAILINGS), rail_clearance_m=RAIL_CLEARANCE,
                railed_cells=len(world.railed), bindings=rows,
                via=via_report(gardens.via, world), retire=retire_report(gardens.retire, result))


def step_failures(a, b, world):
    """Why one proposed cardinal step breaks the rules, empty when it passes."""
    why = [] if cardinal(cell_point(a), cell_point(b)) else ["not a cardinal 1 m step"]
    for c in (a, b):
        x, z = bank.position(c)
        if c in world.gardens:
            why.append(f"E{x} S{z} is a garden cell")
        if world.floor[c] == MISSING:
            why.append(f"E{x} S{z} has no floor")
            continue
        if c in world.covered:
            why.append(f"E{x} S{z} is under overhead cover")
        clearance = rail_clearance(world.rails, c, int(world.floor[c]))
        if clearance is not None and clearance < RAIL_CLEARANCE:
            why.append(f"E{x} S{z} is {clearance} m from the railing")
    if MISSING not in (world.floor[a], world.floor[b]):
        if pair(a, b) not in world.support:
            refused = world.overrides.refused.get(pair(a, b))
            why.append("no support" + (f" ({refused['recheck']})" if refused else ""))
        if not step_ok(floor_height(world, a), floor_height(world, b)):
            why.append(f"rise {abs(int(world.floor[a])-int(world.floor[b]))} cm")
    return why


def via_report(via, world):
    """The proposal's via cells as a candidate: accepted only if every step passes our rules."""
    steps = []
    for start, end in zip(via, via[1:]):
        failures = step_failures(bank.index(start), bank.index(end), world)
        steps.append(dict(step=[list(start), list(end)], passes=not failures, failures=failures))
    return dict(cells=[list(c) for c in via], accepted=bool(steps) and all(
        step["passes"] for step in steps), steps=steps,
        first_failing=next((step for step in steps if not step["passes"]), None))


def retire_report(retire, result):
    """The proposal's retire cells against this run: retired here, or still in the tree."""
    rows = []
    for cell in retire:
        k = bank.index(cell)
        rows.append(dict(cell=list(cell), key=k, retired_here=k in result.retired,
                         in_tree=k in result.streets))
    return rows


def screened_report(result, screened, world):
    pairs = list(zip(screened, screened[1:]))
    walkable = [joins(a, b, floor_height(world, a), floor_height(world, b), world)
                if MISSING not in (world.floor[a], world.floor[b]) else False for a, b in pairs]
    linked = [(result.streets.get(a, [None])[0] == b or result.streets.get(b, [None])[0] == a)
              for a, b in pairs]
    return dict(pairs=len(pairs), walkable_on_floor=sum(walkable), network_links=sum(linked),
                failed_pairs=[list(p) for p, ok in zip(pairs, walkable) if not ok])


def rebuilt_routes(routes, result, old):
    """Each route endpoint whose node was regraded takes its rebuilt height."""
    out, changed = [], []
    for route in routes:
        points = [list(p) for p in route["points"]]
        for end, i in (("entry", 0), ("exit", -1)):
            k = route[end]
            if k is None or k not in result.streets or result.streets[k][2] == old[k][2]:
                continue
            require(cell_of(points[i]) == k, f"route {route['id']} {end} off its binding")
            points[i][1] = result.streets[k][2]
            changed.append([route["id"], end])
        out.append(dict(route, points=points))
    return out, changed


# Geometry fixes: cells the walking path needs, described for 3d_assets. No geometry is made.

def blocking_cells(result, world, k):
    """The cells a failing link needs fixed, each with its cause. A garden link needs none: it
    is rerouted or left failing, never built."""
    parent = result.streets[k][0]
    reason = result.failures[k]
    if reason == "no floor":
        return [(c, floorless_cause(world, c)) for c in (k, parent) if world.floor[c] == MISSING]
    if reason == "no geometric support":
        return [(k, dict(cause="no support", pair=[k, parent],
                         continuity_cause=continuity_cause(world, pair(k, parent))))]
    if reason == "headroom":
        return [(c, dict(cause="headroom")) for c in (k, parent) if c in world.covered]
    return []


def floorless_cause(world, cell):
    """A floor-data gap when stone lies at the street height, else no floor."""
    if cell in world.stone:
        return dict(cause="floor-data gap", stone=world.stone[cell])
    return dict(cause="no floor")


def continuity_cause(world, link):
    refused = world.overrides.refused.get(link)
    if refused:
        return f"{refused['continuity_reason']}; re-derived here: {refused['recheck']}"
    return ("refused by the continuity survey after a legal step (support gap, obstruction, "
            "tier mismatch or an excluded pair); not re-derived here")


def needed_links(result, needs):
    """Failing links on each binding chain and approach path, with who needs them."""
    links = defaultdict(lambda: dict(bindings=[], walks=set(), approaches=set()))
    walks = defaultdict(set)
    for route in needs.routes:
        for end in ("entry", "exit"):
            if route[end] is not None:
                walks[route[end]].add(route["id"])
    for b in needs.bindings:
        if b in result.streets:
            for k in chain(result, b)[:-1]:
                if k in result.failures:
                    links[k]["bindings"].append(b)
                    links[k]["walks"] |= walks[b]
    for name, (start, end) in needs.approaches.items():
        if start in result.streets and end in result.streets:
            for k in path_links(result, start, end):
                if k in result.failures:
                    links[k]["approaches"].add(name)
    return links


def fix_words(cell, cause, world, result):
    x, z = bank.position(cell)
    sides = dict(north=(0, -1), east=(1, 0), south=(0, 1), west=(-1, 0))
    around = {d: int(world.floor[bank.index((x+dx, z+dz))]) for d, (dx, dz) in sides.items()}
    floored = {d: f"{cm/100:.2f} m" for d, cm in around.items() if cm != MISSING}
    street = result.streets.get(cell)
    at = f" at about {street[2]/METRE:.2f} m (the legacy street height)" if street else ""
    if cause["cause"] == "floor-data gap":
        stone = cause["stone"]
        return (f"Cell E{x} S{z} has stone ({stone['part']}/{stone['material']}) with its top "
                f"at {stone['top_m']:.2f} m but no heights.bin floor. Add the cell to the floor "
                f"at {stone['top_cm']} cm; no geometry is needed.")
    if cause["cause"] == "no floor":
        return (f"Cell E{x} S{z} has no detail-tier floor in heights.bin. Floored neighbours: "
                f"{floored or 'none'}. Give the cell a walkable top surface{at}, within 0.36 m of "
                "the floored neighbour it joins and 0.225 m of the street height, on the "
                "nearby part that should carry this street; or confirm the street must move.")
    if cause["cause"] == "no support":
        a, b = cause["pair"]
        (ax, az), (bx, bz) = bank.position(a), bank.position(b)
        return (f"Cells E{ax} S{az} and E{bx} S{bz} both have floor "
                f"({world.floor[a]/100:.2f} m, {world.floor[b]/100:.2f} m) but the continuity "
                "survey found no surface spanning the pair. Make one walkable surface continuous "
                "across the seam (no gap, wall, rail or lip between the two cell centres), or "
                "remove the obstruction there.")
    low = min(world.covered[cell], key=lambda h: h[0])
    return (f"Cell E{x} S{z} has overhead cover ({low[2]}) {low[0]-world.floor[cell]/100:.2f} m "
            f"above its walkable floor ({world.floor[cell]/100:.2f} m), under the {H:.2f} m "
            "clearance. Raise or remove that overhead geometry, or confirm the street must move.")


def geometry_fixes(result, world, boxes, needs):
    cells = {}
    for k, need in sorted(needed_links(result, needs).items()):
        for cell, cause in blocking_cells(result, world, k):
            x, z = bank.position(cell)
            entry = cells.setdefault(cell, dict(
                key=cell, east=x, south=z, **cause, links=[], binding_keys=set(),
                bindings_with_repeats=0, walks=set(), approaches=set(),
                parts_nearby=parts_near(boxes, cell),
                fix=fix_words(cell, cause, world, result)))
            entry["links"].append([k, result.streets[k][0]])
            entry["binding_keys"] |= set(need["bindings"])
            entry["bindings_with_repeats"] += len(need["bindings"])
            entry["walks"] |= need["walks"]
            entry["approaches"] |= need["approaches"]
    rows = []
    for cell in sorted(cells):
        entry = cells[cell]
        rows.append(dict(entry, binding_keys=sorted(entry["binding_keys"]),
                         distinct_binding_keys=len(entry["binding_keys"]),
                         walks=sorted(entry["walks"]), approaches=sorted(entry["approaches"])))
    return dict(FLAGS, rule="cells a binding chain or approach needs that have no floor, no "
                "support or no headroom on the detail tier; a floorless cell with stone at the "
                "street height is a floor-data gap (add it to the floor); garden cells are never "
                "listed; words only, no geometry is made",
                cells=rows)


# Inputs.

@dataclass
class Inputs:
    old: dict
    needs: Needs
    world: World
    boxes: dict
    screened: list
    digests: dict
    gardens: Gardens = Gardens()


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


def load_lateral(crowns):
    root = crowns/LATERAL
    listing = bank.inventory(root, LATERAL_SUMS)
    require(listing["study.json"] == STUDY, "lateral study pin")
    return {name: decode(bank.checked(root/name, listing[name]))
            for name in ("study.json", "approaches.json")}, listing


def load_legacy(crowns):
    threshold = decode(bank.checked(crowns/BASE/"routes.json", s.JSON))
    nav = decode(bank.checked(crowns/bank.NAV/"city"/TREE, CANAL_PINS[TREE]))
    require(nav["placement"] == BASE_PLACEMENT and nav["study"] == STUDY
            and nav["source_routes"] == s.JSON and nav["main_stair"] == s.ROOT
            and len(nav["streets"]) == 8008 and len(threshold["routes"]) == 42
            and nav["bindings"] == route_bindings(threshold["routes"]), "legacy network")
    return threshold, nav


def measured_world(city, parts, tree, sampled, old, gardens, lateral, walking):
    """The world on the detail tier: the probe and floor patch, the step-limit overrides, the
    railing, and the floor-data gaps."""
    probed = floored_cells(sampled, gardens.keys)
    box = cells_box(probed)

    def sources():
        return detail_source(city, parts, box)

    survey = probe(sources(), probed, sampled, walking)
    floor, mismatches, review = floor_patch(sampled, survey)
    overrides = support_recheck(sources, limit_pairs(tree, sampled), sampled, walking)
    rails = railing_faces(sources())
    railed = railed_cells(rails, floor) - gardens.keys
    return World(floor, lateral, supported_pairs(tree) | set(overrides.supported),
                 stair_cells(tree), survey.covered, probed, mismatches, review=review,
                 gardens=gardens.keys, rails=rails, railed=railed,
                 stone=floor_data_gaps(sources(), old, sampled, walking), overrides=overrides)


def load(crowns, city_path, continuity_path, gardens=Gardens()):
    require(crowns.is_absolute(), "absolute paths required")
    city, continuity = release_root(city_path), release_root(continuity_path)
    heights, placement = city.read("heights.bin"), city.read(PLACEMENT)
    tree = continuity_tree(continuity, heights, placement)
    require_survey_record(decode(continuity.read("release.json")), city.sums, placement, heights)
    register_name, register = city_register(city, bank.sha(placement))
    sampled = np.frombuffer(heights, "<i2").astype(np.int64)
    require(sampled.size == N, "city floor size")
    parts = decode(placement)["parts"]
    lateral, listing = load_lateral(crowns)
    threshold, nav = load_legacy(crowns)
    old = {int(k): row for k, row in nav["streets"].items()}
    mask = lateral_mask(part_boxes(parts), lateral_ids(lateral["study.json"]))
    world = measured_world(city, parts, tree, sampled, old, gardens, mask,
                           continuity_stone(continuity))
    digests = dict(city_sums=city.sums, continuity_sums=continuity.sums,
                   continuity_tree=continuity.listing["street-tree.json"],
                   floor=bank.sha(heights), placement=bank.sha(placement),
                   register=city.listing[register_name], register_name=register_name,
                   lateral_sums=LATERAL_SUMS, study=STUDY, approaches=listing["approaches.json"],
                   base_placement=BASE_PLACEMENT, source_routes=s.JSON,
                   source_tree=CANAL_PINS[TREE], gardens=gardens.record)
    needs = Needs(nav["bindings"], approach_ends(lateral["approaches.json"], nav),
                  threshold["routes"])
    return Inputs(old, needs, world, part_boxes(register["parts"]),
                  tree["prior_evidence"]["screened_ids"], digests, gardens)


# Output.

def keep(inputs):
    """Bindings and approach ends are never retired, so their failures stay visible."""
    return frozenset(inputs.needs.bindings) | frozenset(
        k for ends in inputs.needs.approaches.values() for k in ends)


def row_changes(old, streets, root):
    """The rows a rebuild changed, derived from the input tree and the published one alone."""
    common = (set(old) & set(streets)) - {root}
    return dict(rebuilt=sorted(k for k in common if streets[k] != old[k]),
                added=sorted(set(streets) - set(old)), retired=sorted(set(old) - set(streets)))


def kept_proof(old, result):
    """Digest of every legacy row the trees show unchanged, in the input and in the output."""
    changes = row_changes(old, result.streets, result.root)
    keys = sorted((set(old) & set(result.streets)) - {result.root} - set(changes["rebuilt"]))
    before = bank.sha(bank.dump({str(k): old[k] for k in keys}))
    after = bank.sha(bank.dump({str(k): result.streets[k] for k in keys}))
    require(before == after, "an unchanged row differs")
    return dict(links=len(keys), passing=len(result.kept),
                failing_unchanged=len(result.failing), sha256_before=before,
                sha256_after=after, derived_from="the input tree and the published tree")


def require_changes(old, result, sets):
    """The report's rebuilt, added and retired sets must be the rows the trees show changed."""
    for name, derived in row_changes(old, result.streets, result.root).items():
        require(sorted(sets[name]) == derived,
                f"report {name} differs from the rows the trees show changed")


def floor_patch_file(world, digests):
    rows = [world.mismatches[k] for k in sorted(world.mismatches)]
    review = [world.review[k] for k in sorted(world.review)]
    return dict(FLAGS, floor=digests["floor"], units="cm, heights.bin cells",
                rule="a paving top surface within a safe step above heights.bin wins over the "
                "sampled floor; a non-paving top (canopy, planting, Bronze, Brass and similar) "
                "is listed under needs_review and never used as floor; garden cells are never "
                "patched; an input to 3d_assets and the owner, never an install",
                by_material=by_material(rows), cells=rows,
                needs_review_by_material=by_material(review), needs_review=review)


def site_route_file(result, world):
    """Every published node in the RC-17 site as a point (east, up, south) in metres, marked
    when it is on a south-flights binding's chain or in a garden: the site render's overlay."""
    chains = {k for b in SOUTH_FLIGHTS["bindings"] if b in result.streets
              for k in chain(result, b)}
    points = [dict(key=k, point=[row[1]/METRE, row[2]/METRE, row[3]/METRE], chain=k in chains,
                   garden=k in world.gardens)
              for k, row in sorted(result.streets.items()) if site_cell(k)]
    return dict(FLAGS, units="metres, city (east, up, south)", site=dict(SOUTH_FLIGHTS),
                points=points)


def regraded_nodes(old, world, root):
    """The nodes the regrade moves, re-derived from the input tree and the floor alone."""
    state = Rebuild(root, streets={k: list(row) for k, row in old.items()},
                    region=walkable_region(world, root))
    regrade(state, breadth_first(old, root), world)
    return state.regraded


def require_moves_on_floor(old, result, world):
    """Every legacy row whose height changed sits on its patched floor."""
    off = sorted(k for k in set(old) & set(result.streets)
                 if result.streets[k][2] != old[k][2]
                 and result.streets[k][2] != floor_height(world, k))
    require(not off, f"moved rows off their floor {off[:5]}")


def main_stair(old, result):
    """The root is no link: its row is reported on its own, before and after."""
    return dict(key=result.root, before=old[result.root], after=result.streets[result.root])


def checks(inputs, result):
    world, needs = inputs.world, inputs.needs
    return dict(edges=edge_report(result),
                approaches=approach_report(result, needs.approaches),
                bindings=binding_report(result, needs.bindings, world.floor, world.gardens),
                walks=walk_report(result, needs.routes, world.floor, world.gardens),
                headroom=headroom_report(result, world),
                floor_mismatches=floor_mismatch_report(result, world),
                regrades=regrade_report(result, world),
                withdrawn_ramps=withdrawn_report(result, world, needs),
                support_overrides=override_report(world),
                gardens=garden_report(result, world, inputs.old, needs, inputs.gardens),
                south_flights=south_flights_report(result, world, inputs.gardens),
                screened=screened_report(result, inputs.screened, world),
                stairs=stair_report(result, world))


def constants():
    return dict(step_m=STEP, step_rule="resolve_city_street_layers.legal in 0.1 mm integers: "
                "|dY| <= 0.36 m and |dY| <= 36 cm after rounding (audit_city_bank_sections.STEP); "
                "cardinal 1 m steps only (check_city_full_release.safe_step)",
                land_m=LAND/METRE, land_rule="legacy survey centre tolerance (check-city.py, .225)",
                headroom_m=H, cover_margin_m=COVER_MARGIN,
                floor_mismatch_rule="a face whose top lies in (Y+0.02 m, Y + the safe step] above "
                "a cell's heights.bin floor Y (check_city_full_release.safe_step's limit) is a "
                "walkable surface heights.bin does not match; floor-patch.json raises Y to it",
                headroom_rule="overhead cover only: faces in (T+0.02, T+2.20] above each floored "
                "cell centre's walkable top T (the patched floor), citywide on the detail tier "
                "(audit_city_bank_sections.H, resolver exposure)",
                regrade_rule="a link is regraded only when both ends lie in main_stair's walkable "
                "region (cardinal safe steps over floored, supported, uncovered cells of the "
                "patched floor, never a garden); a sunken pit outside it keeps its legacy rows "
                "and fails",
                garden_rule="garden cells (--garden-cells, RC-17) are not walkable: no node, "
                "link, rejoin, regrade or ramp uses them; a link touching one is rerouted, "
                "retired or fails with the cause garden; never listed as missing floor, never "
                "patched",
                rail_rule=f"a rejoin crosses no cell whose centre lies under {RAIL_CLEARANCE} m "
                f"horizontally from a {', '.join(RAILINGS)} face in its body band (top more "
                "than a step above the floor, bottom under the clearance)",
                integer_step_rule="steps compare in whole cm (heights.bin) and 0.1 mm derived "
                "from them; a pair the "
                "continuity refused on its float step test alone is re-derived on the detail "
                f"tier (rises rounded to whole cm by sweeping faces {HALF_CM} m lower)",
                paving_words=list(PAVING),
                lateral_pad_m=IMPACT_PAD, nearby_m=NEARBY, tier=DETAIL, ramp_rule=RAMP_RULE,
                ramp_record="rise, run 1 m, and steps = ceil(rise / STEP): the cardinal cells a "
                "patch needs so that each 1 m step passes the step rule",
                walks_checked=WALKS_CHECKED)


def lateral_report(result, world):
    rebuilt = result.rebuilt | result.added
    return dict(mask_cells=int(world.lateral.sum()),
                floor_cells=int((world.lateral & (world.floor != MISSING)).sum()),
                rebuilt_inside=sum(bool(world.lateral[k]) for k in rebuilt),
                rebuilt_outside=sum(not world.lateral[k] for k in rebuilt))


def build(inputs):
    world = inputs.world
    result = rebuild(inputs.old, world, s.ROOT, keep=keep(inputs), needs=inputs.needs)
    cardinal_tree(result.streets)
    require_changes(inputs.old, result, dict(rebuilt=result.rebuilt, added=result.added,
                                             retired=result.retired))
    require(result.regraded == regraded_nodes(inputs.old, world, s.ROOT), "regraded set")
    require_moves_on_floor(inputs.old, result, world)
    report = checks(inputs, result)
    require(not report["regrades"]["violations"],
            f"regrade off the walkable region {report['regrades']['violations'][:5]}")
    routes, changed = rebuilt_routes(inputs.needs.routes, result, inputs.old)
    streets = {str(k): result.streets[k] for k in sorted(result.streets)}
    digests = inputs.digests
    tree = dict(FLAGS, placement=digests["placement"], floor=digests["floor"],
                source_tree=CANAL_PINS[TREE], source_routes=s.JSON, main_stair=s.ROOT,
                approaches=[start for start, _ in inputs.needs.approaches.values()]
                + [bank.index(HALL)], bindings=inputs.needs.bindings,
                streets=streets)
    report.update(constants=constants(), lateral=lateral_report(result, world),
                  rebuilt=sorted(result.rebuilt),
                  regraded=sorted(result.regraded), kept=kept_proof(inputs.old, result),
                  failing_unchanged=sorted(result.failing), added=sorted(result.added),
                  retired=result.retired, main_stair=main_stair(inputs.old, result),
                  rejoins=result.rejoins, ramps=result.ramps,
                  off_path_joins=result.off_path_joins, stair_joins=result.stair_joins,
                  withdrawn_links_found=result.withdrawn_links, routes_changed=changed)
    fixes = geometry_fixes(result, world, inputs.boxes, inputs.needs)
    files = {"street-tree.json": bank.dump(tree),
             "routes.json": bank.dump(dict(FLAGS, placement=digests["placement"],
                                           floor=digests["floor"], source_routes=s.JSON,
                                           routes=routes)),
             "report.json": bank.dump(report),
             "geometry-fixes.json": bank.dump(fixes),
             "floor-patch.json": bank.dump(floor_patch_file(world, digests)),
             ROUTE_FILE: bank.dump(site_route_file(result, world)),
             **ramp_files(result.ramps, world)}
    summary = summarize(report, result, fixes)
    files["release.json"] = bank.dump(dict(FLAGS, inputs=digests, summary=summary,
                                           files={k: bank.sha(v) for k, v in files.items()}))
    files[SUMS] = s.checksums_named(files, sorted(files))
    return files, summary


def summarize(report, result, fixes):
    gardens, overrides = report["gardens"], report["support_overrides"]
    causes = [c["cause"] for c in fixes["cells"]]
    return dict(links_kept=len(result.kept), links_rebuilt=len(result.rebuilt),
                links_retired=len(result.retired), links_failing_unchanged=len(result.failing),
                nodes_added=len(result.added), nodes_regraded=len(result.regraded),
                rejoins=len(result.rejoins), ramps=len(result.ramps),
                off_path_joins=len(result.off_path_joins), stair_joins=len(result.stair_joins),
                approaches_passed=sum(a["passed"] for a in report["approaches"].values()),
                approaches=len(report["approaches"]),
                edges_passed=report["edges"]["passed"], edges=report["edges"]["total"],
                bindings_landed=report["bindings"]["landed"], bindings=report["bindings"]["total"],
                bindings_broken_on_rebuilt=report["bindings"]["broken_on_rebuilt"],
                bindings_broken_on_legacy=report["bindings"]["broken_on_legacy"],
                walks_checked=report["walks"]["checked"],
                walks_passed=report["walks"]["passed"], walks=report["walks"]["total"],
                headroom_failures=len(report["headroom"]["failed_cells"]),
                covered_cells=report["headroom"]["covered_cells"],
                floor_mismatches=report["floor_mismatches"]["cells"],
                floor_mismatch_link_ends=report["floor_mismatches"]["link_ends"],
                floor_patch_needs_review=report["floor_mismatches"]["needs_review"],
                regrade_violations=len(report["regrades"]["violations"]),
                withdrawn_ramps=len(report["withdrawn_ramps"]),
                support_overrides=overrides["supported"],
                support_override_refusals=overrides["refused"],
                garden_beds=len(gardens["beds"]), garden_cells=gardens["cells"],
                garden_links_touching=gardens["links_touching"],
                garden_links_rerouted=len(gardens["rerouted"]),
                garden_links_retired=len(gardens["retired"]),
                garden_links_failing=len(gardens["failing"]),
                geometry_fixes=len(fixes["cells"]),
                geometry_fixes_no_floor=causes.count("no floor"),
                geometry_fixes_floor_data_gaps=causes.count("floor-data gap"),
                geometry_fixes_no_support=causes.count("no support"),
                geometry_fixes_headroom=causes.count("headroom"))


def published(files, inputs):
    """The published tree as a Rebuild whose sets are all re-derived: the row changes from the
    trees, the failures from the floor, and the regraded nodes from the input tree."""
    tree, report = decode(files["street-tree.json"]), decode(files["report.json"])
    require(all(tree[k] is v for k, v in FLAGS.items()), "flags")
    result = Rebuild(s.ROOT, streets={int(k): row for k, row in tree["streets"].items()},
                     regraded=regraded_nodes(inputs.old, inputs.world, s.ROOT))
    changes = row_changes(inputs.old, result.streets, result.root)
    result.rebuilt, result.added = set(changes["rebuilt"]), set(changes["added"])
    result.retired = changes["retired"]
    result.failures, result.resolved = status(result, inputs.world)
    apply_joins(result, inputs.world, inputs.needs)
    classify(result, inputs.old)
    return result, report


def readback(files, inputs):
    """Re-derive every set and check from the published files and compare it with the report."""
    names = sorted(k for k in files if k != SUMS)
    require(s.checksums_named(files, names) == files[SUMS], "checksums")
    result, report = published(files, inputs)
    cardinal_tree(result.streets)
    require_changes(inputs.old, result, report)
    require(report["regraded"] == sorted(result.regraded),
            "report regraded differs from the nodes the regrade moves")
    require_moves_on_floor(inputs.old, result, inputs.world)
    require(report["kept"] == kept_proof(inputs.old, result), "kept proof readback")
    require(report["main_stair"] == main_stair(inputs.old, result), "main_stair readback")
    derived = checks(inputs, result)
    require(derived == {k: report[k] for k in derived}, "check readback")
    require(dict(ramps=result.ramps, withdrawn_links_found=result.withdrawn_links,
                 failing_unchanged=sorted(result.failing))
            == {k: report[k] for k in ("ramps", "withdrawn_links_found", "failing_unchanged")},
            "join readback")
    require(ramp_files(result.ramps, inputs.world).items() <= files.items(), "ramp readback")
    require(decode(files["floor-patch.json"]) == decode(bank.dump(
        floor_patch_file(inputs.world, inputs.digests))), "floor patch readback")
    require(decode(files[ROUTE_FILE]) == decode(bank.dump(
        site_route_file(result, inputs.world))), "site route readback")


def output_folder(path):
    """The private 0700 output folder, made if it is missing."""
    require(path.is_absolute(), "absolute output path required")
    path.mkdir(mode=0o700, exist_ok=True)
    return path


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("crowns", type=Path)
    parser.add_argument("city", type=Path)
    parser.add_argument("continuity", type=Path)
    parser.add_argument("--garden-cells", type=Path, metavar="GARDENS",
                        help="the RC-17 garden cell file (same grid, origin and pitch)")
    parser.add_argument("--write", type=Path, metavar="OUTPUT",
                        help="publish once into this empty private folder (made 0700 if missing)")
    args = parser.parse_args()
    gardens = Gardens() if args.garden_cells is None else load_gardens(args.garden_cells)
    inputs = load(args.crowns, args.city, args.continuity, gardens)
    files, summary = build(inputs)
    require(files == build(inputs)[0], "nondeterministic rebuild")
    readback(files, inputs)
    print(bank.dump(summary).decode(), end="")
    print("preflight", bank.sha(files[SUMS]), flush=True)
    if args.write:
        with bank.directory(output_folder(args.write)) as fd:
            actual = s.publish_named(fd, files, [*sorted(k for k in files if k != SUMS), SUMS])
        require(actual == files, "publication mismatch")
        readback(actual, inputs)
        print("verified", bank.sha(actual[SUMS]))


if __name__ == "__main__":
    main()

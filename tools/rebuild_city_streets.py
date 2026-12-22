"""Private offline city survey:

    rebuild_city_streets.py CROWNS --bank BANK --stairs STAIRS --approaches APPROACHES \\
        [--city CITY] [--garden-cells FILE ...] [--write OUTPUT]

All paths are absolute. BANK, STAIRS and APPROACHES are the earlier stages' folders. Without
--city the survey reads the RC-09 study in the crowns. CITY is an unpacked release city root:
its models replace the study's. In the protected windows it keeps every face where the study
has it, and may repaint paving as rock away from its floor. Its lift paving is
walking stone (the lift passage's only where no island face lies above it), and its digests
are recorded in release.json. FILE is a garden cell list (city_gardens): no cell in any
given list is floor."""
import argparse
import ast
from collections import Counter, defaultdict, deque
from dataclasses import dataclass
from io import BytesIO
import os
from itertools import pairwise, zip_longest
from math import ceil
from pathlib import Path
import struct

import numpy as np

import audit_city_bank_sections as audit
import rebuild_city_approaches as app
import rebuild_city_bank as bank
import rebuild_city_stairs as stairs
from check_city_full_release import PLACEMENT as PLACEMENT_FILE, TIERS, decode, require
from check_city_full_release import geometry as require_model
from check_city_buildings import accessor
from city_gardens import GardenMask, garden_mask
from classify_city_bank import triangles
from rebuild_city_bank import checked, dump, position, sha
from audit_city_bank_sections import R, H, STEP, EPS

JSON = "1519a5404c677a05137ed84eabfe57bc199f00a0f1b58487429e01c5fa702d67"
NPZ = "f0480a4d80c6a9fab424a21a13cb54a623aeb299a45326a699932073a010bd95"
FILES = (*stairs.FILES[:-1], "coverage.json", "SHA256SUMS")
ROOT = 522545
W, N = bank.COLUMNS, bank.COLUMNS * bank.ROWS
STONE = app.FLOORS | {"compass/Limestone", "compass/Teal slate",
                      "side-stairs/Houses | Paving", "island/Meridian | Compass pavement",
                      "street-slopes-and-retaining-edges/Meridian | Compass pavement"}
# A release city's lift deck (independent floor review, 22/12/2026); the study's is not stone.
LIFT_PAVING = "portico-and-approach/Lift | Paving"
# A release city's lift passage floor (lead decision, 22/12/2026) runs on into the hill and
# under upper streets. It is walking stone only where it is the top walking level.
PASSAGE_PAVING = "concourse-and-lower-passage/Lift | Paving"
# The study measured these windows of the island.
WINDOWS = ("bank", "side-stairs", "great-stair", "south-flights")
# In them a release city may repaint paving as rock (city-protected-windows-r6, 22/12/2026).
# No rock surface is walking stone.
PAVED = "island/Warm paving"
ROCK = ("island/Sunwarmed rift", "island/Bank earth")
CLEARANCE = .85  # Metres per axis: half a floor cell and the walker's 0.35 m radius.
NO_FACE = "no face"
TIER_TOLERANCE = .05  # Metres the two tiers' floor may differ.
GAPS = {(447804, 448789), (447805, 448790), (447806, 448791),
        (448790, 449775), (449776, 450761)}


STUDY = "rc09-100e2156-v2"
INVENTORY = "d6dc4d4cc8e4c892f3b087a335a762b1e4d488e3b71730106c18b0dc18f2baa4"
PLACEMENT = "2c4e6706d343469df3bad4ab0c9d7a13975ff149dc685dc1b8c2d437c17ea769"
CHANGED = {"island", "north-works", "grove-5-2", "grove-2-4"}
QUAY = "rc-70-quays/Canal | Floor"
LANDING = {bank.index(p) for p in [(152, 201), (150, 202), (151, 202),
                                  (152, 202), (151, 203), (152, 203)]}
COMPASS = {"compass/"+m for m in ("Cast brass", "Dark bronze", "Light brass")}
BRASS = "south-flights/Houses | Brass"
BACKING = "arcades/Houses | Travertine"
PAVING = {"compass/Teal slate", "compass/Limestone"}
# The study appended plinth courses and then an apron to the island paving, from these ordinals.
ISLAND_BASE = {"detail": 735888, "distance": 256730}
WORKS_FACES, PLINTH_FACES = 348, 72
QUAY_HASHES = {
    "detail": "c6c3512cabe62dde593d359a5e938c821b4c9ed9e16ace20189eba8c0277398f",
    "distance": "2a50a8aada2005468f9ca420b3e779ce2238d8f7ffca0cdad026d204a4a4359b",
}


@dataclass(frozen=True)
class Faces:
    """Where one tier's meshes hold the faces the rules name by ordinal."""
    works: range  # The plinth courses and apron appended to the island paving.
    paving_primitive: int  # The island's unmarked paving, which holds the works.
    quay_primitive: int
    quay_first: int  # The first of the quay floor's two landing faces.

    @property
    def apron(self):
        return range(self.works.start+PLINTH_FACES, self.works.stop)

    @property
    def landing(self):
        return tuple((self.quay_primitive, self.quay_first+i) for i in range(2))

    def on_apron(self, hit):
        """Whether a (height, surface, primitive, triangle) hit lies on the fitted apron. Marked
        paving has the same surface name and counts its own triangles from 0."""
        _, surface, primitive, triangle = hit
        return surface == PAVED and primitive == self.paving_primitive and triangle in self.apron


STUDY_FACES = {t: Faces(range(base, base+WORKS_FACES), 0, 8, 530)
               for t, base in ISLAND_BASE.items()}


@dataclass(frozen=True)
class Stages:
    """The earlier stages' folders."""
    bank: bank.Root
    stairs: bank.Root
    approaches: bank.Root


def half_links(counts, ids, step, lo, hi):
    """A surface that counts at some cells only carries a link's half at each of those. The
    links run from ids to ids+step; returns their trimmed spans and whether any span is left."""
    lo = np.maximum(lo, np.where(counts(ids), 0., .5))
    hi = np.minimum(hi, np.where(counts(ids+step), 1., .5))
    return lo, hi, hi > lo


@dataclass(frozen=True)
class WalkingStone:
    """The surfaces a survey walks on. covered holds the cells where an island face lies above
    the lift passage: its paving is no stone there."""
    surfaces: frozenset
    covered: frozenset = frozenset()

    def refuses(self, surface, cell):
        return surface.removesuffix(".001") == PASSAGE_PAVING and cell in self.covered

    def at(self, surface, cell):
        return surface.removesuffix(".001") in self.surfaces and not self.refuses(surface, cell)

    def carried(self, surface, ids, step, lo, hi):
        """half_links of a surface along the links from ids."""
        if surface.removesuffix(".001") != PASSAGE_PAVING:
            return lo, hi, np.ones(len(ids), bool)
        closed = list(self.covered)
        return half_links(lambda cells: ~np.isin(cells, closed), ids, step, lo, hi)


def walking_stone(record):
    """The stone a survey walks on. record holds "city" for a release city: a survey's files,
    or a stage's release.json."""
    if "city" not in record:
        return WalkingStone(frozenset(STONE))
    return WalkingStone(frozenset(STONE | {LIFT_PAVING, PASSAGE_PAVING}),
                        frozenset(record["city"]["lift_passage_covered"]))


def protected_patches(root, controls, tier, part, path, before, before_path):
    """Each protected window's name, its faces on the given island and those the study had."""
    for label in WINDOWS:
        row = controls[tier+"/"+label]
        x, u, z, v = row["window"]
        box = ([x, z], [u, v])
        study = stairs.bank_patch(root, before, tier, before_path, box)
        require(study.total() == row["triangles"], "protected "+label)
        yield label, stairs.bank_patch(root, part, tier, path, box), study


def require_protected(root, controls, tier, part, path, before, before_path):
    """The island keeps every face of the four protected windows the study measured."""
    for label, patch, study in protected_patches(root, controls, tier, part, path, before,
                                                 before_path):
        require(patch == study, "protected "+label)


@dataclass(frozen=True)
class Change:
    """A face position of a protected window where the island's surface is not the study's."""
    face: bytes  # The three corners as nine float64 world coordinates.
    old: str
    new: str

    @property
    def corners(self):
        return np.frombuffer(self.face).reshape(3, 3)


def changed_faces(patch, study):
    """A window's differences from the study's faces, paired by position."""
    surfaces = defaultdict(lambda: ([], []))
    for side, faces in enumerate((study-patch, patch-study)):
        for surface, face in sorted(faces.elements()):
            surfaces[face][side].append(surface)
    return [Change(face, old, new) for face, (gone, come) in sorted(surfaces.items())
            for old, new in zip_longest(gone, come, fillvalue=NO_FACE)]


def place(corners):
    east, height, south = corners.mean(0)
    return f"E{east:.2f} S{south:.2f} height {height:.2f}"


def refuse_window(label, tier, why, broken):
    """Refuses a protected window that has a change breaking a rule, naming the first."""
    if broken:
        first = broken[0]
        raise ValueError(f"protected {label} {tier}: {why}: face at {place(first.corners)}, "
                         f"{first.old} -> {first.new}; {len(broken)-1} more")


def require_clear_of_floor(label, tier, changes, floored):
    near = near_floor(np.array([change.corners for change in changes]), floored)
    if near:
        east, south = position(near[min(near)])
        refuse_window(label, tier, f"repainted paving lies within {CLEARANCE} m of the floored "
                      f"cell E{east} S{south}", [changes[i] for i in sorted(near)])


def require_city_protected(root, controls, tier, part, path, before, before_path, floored):
    """A release city keeps every face position of the protected windows. Its paving may change
    to rock where no floored cell is within reach. Returns the repainted faces, counted once."""
    repainted = Counter()
    for label, patch, study in protected_patches(root, controls, tier, part, path, before,
                                                 before_path):
        changes = changed_faces(patch, study)
        refuse_window(label, tier, "the face positions differ from the study's",
                      [c for c in changes if NO_FACE in (c.old, c.new)])
        refuse_window(label, tier, f"only {PAVED} may change, and only to rock",
                      [c for c in changes if c.old != PAVED or c.new not in ROCK])
        if changes:
            require_clear_of_floor(label, tier, changes, floored)
        repainted |= Counter((c.face, c.new) for c in changes)  # Windows overlap.
    return repainted


def repin(root, files):
    study = root/STUDY
    listing = bank.inventory(study, INVENTORY)
    for name, digest in listing.items():
        checked(study/name, digest)
    manifest = decode(checked(study/"manifest.json", listing["manifest.json"]))
    placement = checked(study/"placement.json", PLACEMENT)
    resolution = decode(checked(study/"resolution.json", listing["resolution.json"]))
    require(manifest["base_checksums"] == stairs.PIN and manifest["base"] == stairs.PLACEMENT
            and manifest["placement"] == resolution["placement"] == PLACEMENT
            and manifest["water"] == resolution["water"] == bank.PINS[bank.FLOW], "RC ancestry")
    release = decode(files["release.json"])
    resolver = release["resolver"]
    modules = resolver["modules"]
    paths, maps = {}, {}
    controls = decode(checked(study/"verification.json", listing["verification.json"]))["controls"]
    old = decode(files["placement.json"])["parts"]
    for part, before in zip(decode(placement)["parts"], old, strict=True):
        key = part["id"]
        require(all(part[k] == before[k] for k in ("id", "translation", "bounds")), "part moved")
        for t in TIERS:
            entry = part[t]
            rel = f"modules/{t}/{key}.glb"
            changed = key in CHANGED
            require(entry["file"] == "../"+rel and
                    (entry["sha256"] != before[t]["sha256"] if changed else entry == before[t]),
                    "replacement set")
            if key == "rc-70-quays":
                require(entry["sha256"] == QUAY_HASHES[t], "quay hash")
            path = rel if changed else "../"+modules[rel]
            paths[path] = entry["sha256"]
            source = STUDY+"/"+rel if changed else modules[rel]
            data = checked(root/source, entry["sha256"])
            require(len(data) == entry["bytes"] and data[:4] == b"glTF", "GLB")
            size = struct.unpack_from("<I", data, 12)[0]
            for image in decode(data[20:20+size]).get("images", []):
                if "uri" in image:
                    name = "modules/"+image["uri"].removeprefix("../")
                    target = path.split("modules/")[0]+name
                    maps[target] = resolution["maps"][target]
            if key == "island":
                require_protected(root, controls, t, part, source, before, modules[rel])
            modules[rel] = source
    require(len(paths) == 382 and paths == resolution["resolved_paths"] and
            len(maps) == 122 and maps == resolution["maps"], "resolution")
    resolver["maps"] = {}
    for path, digest in maps.items():
        target = path[3:] if path.startswith("../") else STUDY+"/"+path
        checked(root/target, digest)
        resolver["maps"][target] = digest
    resolver["lists"][STUDY] = INVENTORY
    resolver["manifest"] = listing["manifest.json"]
    files["placement.json"] = placement
    files["resolver"] = dump(resolver)
    files["faces"] = STUDY_FACES


# A release city in place of the study.

def require_unmoved(rows, before):
    def placed(parts):
        return sorted((p["id"], p["translation"]) for p in parts)

    require(placed(rows) == placed(before), "part moved, added or removed")


def city_models(city, rows):
    """Every part's two models and their maps, as the placement and the city sums name them."""
    modules, maps = {}, {}
    for part in rows:
        for t in TIERS:
            entry = part[t]
            name = f"modules/{t}/{part['id']}.glb"
            require(entry["file"] == "../"+name, "model path "+name)
            raw = city.read(name)
            require(sha(raw) == entry["sha256"] and len(raw) == entry["bytes"]
                    and raw[:4] == b"glTF", f"placement entry {part['id']}")
            doc = decode(raw[20:20+struct.unpack_from("<I", raw, 12)[0]])
            if t == "detail":  # Only the detail model's bounds are registered.
                require_model(doc, dict(entry, bounds=part["bounds"],
                                        translation=part["translation"]))
            for image in doc.get("images", []):
                if "uri" in image:
                    target = "modules/"+image["uri"].removeprefix("../")
                    if target not in maps:
                        city.read(target)
                        maps[target] = city.listing[target]
            modules[name] = name
    return modules, maps


def city_water(city):
    require(city.listing.get(bank.FLOW) == bank.PINS[bank.FLOW],
            "city water differs from the pinned canal flow")
    city.read(bank.FLOW)
    return city.listing[bank.FLOW]


def block_starts(faces, block):
    """Where the block's faces appear together and in order, exactly."""
    heads = np.flatnonzero((faces[:len(faces)-len(block)+1] == block[0]).all((1, 2)))
    return [int(i) for i in heads if np.array_equal(faces[i:i+len(block)], block)]


def out_of_place(faces, block):
    """Names the first of the block's faces that does not follow its longest run in faces."""
    run = 0
    for head in np.flatnonzero((faces == block[0]).all((1, 2))):
        same = (faces[head:head+len(block)] == block[:len(faces)-head]).all((1, 2))
        run = max(run, len(same) if same.all() else int(same.argmin()))
    return f"; the study's face {run} of the block, at {place(block[run])}, is not in its place"


def find_block(faces, block, name):
    starts = block_starts(faces, block) if len(faces) >= len(block) else []
    require(len(starts) == 1,
            f"{name}: expected the study's {len(block)} faces once, found {len(starts)}"
            + ("" if starts else out_of_place(faces, block)))
    return starts[0]


def surface_faces(raw, part, tier, surface):
    return [(i, faces) for i, (name, faces) in enumerate(triangles(raw, part, tier))
            if name == surface]


def locate_faces(city, rows, tier, works, landing):
    """The study's appended paving and quay landing, wherever this release's meshes hold them."""
    parts = {p["id"]: p for p in rows}

    def primitives(key, surface):
        return surface_faces(city.read(f"modules/{tier}/{key}.glb"), parts[key], tier, surface)

    (paving_primitive, paving), = primitives("island", "island/Warm paving")
    start = find_block(paving, works, tier+" island paving")
    found = [(i, at) for i, faces in primitives("rc-70-quays", QUAY)
             for at in block_starts(faces, landing)]
    require(len(found) == 1, f"{tier} quay: expected the study's landing once, found {found}"
            + ("" if found else f"; the landing's first face is at {place(landing[0])}"))
    return Faces(range(start, start+len(works)), paving_primitive, *found[0])


def studied_blocks(root, listing, before, modules, tier):
    """The faces the study's pinned ordinals name, read from its own history."""
    study, pinned = root/STUDY, STUDY_FACES[tier]
    parts = {p["id"]: p for p in decode(checked(study/"placement.json", PLACEMENT))["parts"]}
    rel = f"modules/{tier}/island.glb"
    (_, paving), = surface_faces(checked(study/rel, listing[rel]), parts["island"], tier,
                                 "island/Warm paving")
    works = paving[pinned.works.start:]
    require(len(works) == len(pinned.works), "study works")
    quay = root/modules[f"modules/{tier}/rc-70-quays.glb"]
    floor = dict(surface_faces(checked(quay, QUAY_HASHES[tier]), before["rc-70-quays"], tier, QUAY))
    landing = floor[pinned.quay_primitive][pinned.quay_first:pinned.quay_first+len(pinned.landing)]
    return works, landing


def city_faces(root, city, rows, before, modules, floored):
    """Where each tier of the release holds the named faces, its protected windows accepted."""
    study = root/STUDY
    listing = bank.inventory(study, INVENTORY)
    controls = decode(checked(study/"verification.json", listing["verification.json"]))["controls"]
    island = next(p for p in rows if p["id"] == "island")
    faces = {}
    for t in TIERS:
        rel = f"modules/{t}/island.glb"
        repainted = require_city_protected(root, controls, t, island, city.path/rel,
                                           before["island"], modules[rel], floored)
        print(f"protected windows {t}: {sum(repainted.values())} paving faces repainted as rock",
              flush=True)
        faces[t] = locate_faces(city, rows, t, *studied_blocks(root, listing, before, modules, t))
    return faces


def tool_files(entry=Path(__file__)):
    """entry and every module of its folder that it imports, directly or through another."""
    found, pending = set(), [entry]
    while pending:
        path = pending.pop()
        if path in found:
            continue
        found.add(path)
        for node in ast.walk(ast.parse(path.read_bytes())):
            imported = ([alias.name for alias in node.names] if isinstance(node, ast.Import) else
                        [node.module] if isinstance(node, ast.ImportFrom) else [])
            pending += [local for name in imported
                        if (local := path.with_name(f"{name}.py")).is_file()]
    return sorted(found)


def tool_digest(entry=Path(__file__)):
    """One digest over the survey's tool files: a change in any of them outdates a survey."""
    return sha("".join(f"{sha(path.read_bytes())}  {path.name}\n"
                       for path in tool_files(entry)).encode())


def city_record(city, register, placement, faces, covered):
    return dict(tool=tool_digest(), lift_passage_covered=covered,
                sums=city.sums, placement=sha(placement), floor=city.listing["heights.bin"],
                register_name=register, register=city.listing[register],
                faces={t: dict(works=[f.works.start, f.works.stop],
                               landing=[f.quay_primitive, f.quay_first])
                       for t, f in faces.items()})


def floored_in(heights):
    floor = np.frombuffer(heights, "<i2")
    require(floor.size == N, "city floor size")
    return floor != bank.MISSING


def adopt_city(root, files, city):
    """Put a release city's placement, models, maps and water where the RC study's were."""
    placement = city.read(PLACEMENT_FILE)
    register, _ = bank.city_register(city, sha(placement))
    rows = decode(placement)["parts"]
    before = {p["id"]: p for p in decode(files["placement.json"])["parts"]}
    require_unmoved(rows, before.values())
    modules, maps = city_models(city, rows)
    water = city_water(city)
    resolver = decode(files["release.json"])["resolver"]
    heights = city.read("heights.bin")
    faces = city_faces(root, city, rows, before, resolver["modules"], floored_in(heights))
    resolver.update(modules=modules, maps=maps, water={bank.FLOW: water}, manifest=city.sums)
    resolver["lists"][STUDY] = INVENTORY
    files.update({"placement.json": placement, "resolver": dump(resolver), "faces": faces,
                  "city_path": city.path, "heights": heights})
    files["city"] = city_record(city, register, placement, faces, covered_passage(root, files))


def model_base(root, files):
    """The folder the resolver's paths are relative to: a release city, else the crowns."""
    return files.get("city_path", root)


def obligations(root, old, bank_folder):
    require(bank_folder.sums == stairs.prior.RELEASE, "bank pin")
    prior = decode(bank_folder.read("street-tree.json"))
    listing = bank.inventory(root/bank.BANK, bank.LISTS[bank.BANK])
    route, edges, points = bank.screened(*[
        decode(checked(root/bank.BANK/name, listing[name]))
        for name in ("walk-screened.json", "segments.json")])
    centres = list(map(bank.index, route))
    parents = prior["streets"]
    require(len(parents) == 3603 and len(app.links(parents)) == 3602
            and centres == old["screened_ids"] == prior["screened_ids"]
            and {bank.index(p) for p in points} <= set(map(int, parents))
            and len(old["arcs"]) == 964 and len(app.links(old["streets"])) == 4338,
            "prior obligations")
    downstream = []
    for key in parents:
        k = int(key)
        while k is not None and k not in LANDING:
            k = parents[str(k)][0]
        if k is not None and int(key) not in LANDING:
            downstream.append(int(key))
    chain = [575881]
    while chain[-1] != ROOT:
        chain.append(parents[str(chain[-1])][0])
    require(len(downstream) == 11 and 573913 in chain and chain[:138] == centres[::-1], "bank chain")
    return dict(bank=sorted(map(int, parents)), centres=centres, chain=chain[::-1],
                downstream=sorted(downstream), footprint=sorted(map(bank.index, points)),
                links=dict(bank=sorted(app.links(parents)), parents=sorted(app.links(old["streets"])),
                           screened=sorted(stairs.edge(bank.index(a), bank.index(b)) for a, b in edges),
                           centre=list(pairwise(centres)), directed=[a["directed"] for a in old["arcs"]],
                           physical=old["physical"], **old["approaches"]))


def approaches_files(stages):
    """The approaches stage's files, refused unless made from the given stairs folder."""
    files = bank.stage_files(stages.approaches, stairs.FILES)
    bank.require_recorded(files, dict(stairs_inventory=stages.stairs.sums,
                                      stairs_release=stages.stairs.listing["release.json"]))
    return files


def inputs(root, stages, city=None, gardens=GardenMask()):
    files = approaches_files(stages)
    app.readback(files, *app.inputs(root, stages.bank, stages.stairs))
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
    files["prior"] = obligations(root, old, stages.bank)
    files["gardens"] = gardens
    if city is None:
        repin(root, files)
    else:
        adopt_city(root, files, city)
    return files, groups


def chunks(surface, primitive, first, faces):
    require(np.isfinite(faces).all(), "nonfinite face")
    for start in range(0, len(faces), 50000):
        yield surface, primitive, first+start, faces[start:start+50000]


def without_bank_mark(surface):
    """A release names "X | bank" to mark faces of X for a shader: the stone is the same."""
    return surface.removesuffix(" | bank")


def geometry(root, files, tier, floors):
    modules = decode(files["resolver"])["modules"]
    base = model_base(root, files)
    pinned = files["faces"][tier]
    floor_surfaces = walking_stone(files).surfaces | COMPASS | {BRASS, BACKING, QUAY}
    for part in decode(files["placement.json"])["parts"]:
        entry = part[tier]
        raw = checked(base/modules[entry["file"][3:]], entry["sha256"])
        for primitive, (named, faces) in enumerate(triangles(raw, part, tier)):
            surface = without_bank_mark(named)
            if floors and surface.removesuffix(".001") not in floor_surfaces:
                continue
            if floors and surface == QUAY:
                if primitive != pinned.quay_primitive:
                    continue
                first = pinned.quay_first
                landing = faces[first:first+2]
                require(np.allclose(landing[:, :, 1], 2.2008, atol=1e-6, rtol=0), "landing")
                yield surface, primitive, first, landing
                continue
            # The works' ordinals belong to the unmarked primitive alone.
            if floors and named == "island/Warm paving":
                # Skip the appended south works plinth courses, retain original ordinals.
                works, apron = pinned.works, pinned.apron
                require(faces[works.start:apron.start, :, 2].min() > 45, "plinth extent")
                yield surface, primitive, apron.start, faces[apron.start:apron.stop]
                yield from chunks(surface, primitive, 0, faces[:works.start])
                yield from chunks(surface, primitive, works.stop, faces[works.stop:])
                continue
            yield from chunks(surface, primitive, 0, faces)


def raster(faces, east=0., south=0., margin=0., west=0.):
    """Bounded spatial join of triangle boxes against grid-aligned query boxes."""
    xz = faces[:, :, ::2] - [bank.WEST, bank.NORTH]
    low = np.maximum(0, np.ceil(xz.min(1)-[max(east, 0), south]-margin-EPS).astype(int))
    high = np.minimum([W-1, bank.ROWS-1], np.floor(xz.max(1)-[min(east, -west), 0]+margin+EPS).astype(int))
    size = np.maximum(0, high-low+1)
    ends = np.cumsum(size[:, 0]*size[:, 1])
    for start in range(0, ends[-1], 100000):
        n = np.arange(start, min(start+100000, ends[-1]))
        f = np.searchsorted(ends, n, side="right")
        row, col = np.divmod(ends[f]-1-n, size[f, 0])
        yield (low[f, 1]+row)*W + low[f, 0]+col, f


def near_floor(faces, floored):
    """The faces whose plan comes within CLEARANCE, per axis, of a floored cell's centre, each
    with the first such cell. Heights do not count."""
    near = {}
    for ids, f in raster(faces, margin=CLEARANCE):
        ids, f = ids[floored[ids]], f[floored[ids]]
        centre = np.column_stack((ids % W + bank.WEST, ids // W + bank.NORTH))
        plan = faces[f][:, :, ::2]-centre[:, None]
        # The boxes overlap already: only an edge of the triangle can still separate the two.
        normals = (np.roll(plan, -1, axis=1)-plan)[:, :, ::-1]*[1, -1]
        along = np.einsum("nec,nvc->nev", normals, plan)
        reach = CLEARANCE*np.abs(normals).sum(2)+EPS
        touching = ((along.min(2) <= reach) & (along.max(2) >= -reach)).all(1)
        for face, cell in zip(f[touching].tolist(), ids[touching].tolist()):
            near.setdefault(face, cell)
    return near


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


def water_geometry(root, files):
    (path, digest), = decode(files["resolver"])["water"].items()
    require(digest == bank.PINS[bank.FLOW], "water resolution")
    raw = checked(model_base(root, files)/path, digest)
    end = 20 + struct.unpack_from("<I", raw, 12)[0]
    doc = decode(raw[20:end])
    data = memoryview(raw)[end+8:]
    for i, (sheet, node, mesh) in enumerate(zip(("West", "East"), doc["nodes"],
                                                doc["meshes"], strict=True)):
        require(node == {"mesh": i, "name": "RC22 | "+sheet}, "water at origin")
        primitive, = mesh["primitives"]
        vertices = accessor(doc, data, primitive["attributes"]["POSITION"], True)
        indices = accessor(doc, data, primitive["indices"], False)
        yield sheet, 0, 0, vertices[indices.reshape(-1, 3)].astype(float)


def projected(faces):
    # Water has no walkable slope or winding constraint.
    a, b, c = faces.transpose(1, 0, 2)
    return np.flatnonzero(np.cross(b-a, c-a)[:, 1] != 0)


def centres(source, select=upward):
    hits = defaultdict(list)
    for surface, primitive, start, faces in source:
        keep = select(faces)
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


def raise_to(heights, faces):
    """Raise each cell centre's height to the faces over it."""
    if not len(faces):
        return
    for ids, f in raster(faces):
        w = weights(faces[f], ids)
        ok = w.min(1) >= -1e-10
        np.maximum.at(heights, ids[ok], (w[ok]*faces[f[ok], :, 1]).sum(1))


def covered_passage(root, files):
    """The cells by the lift passage where an island face lies above its floor, in either tier.
    The floor is the passage paving's top at the cell's centre, or, where the paving reaches
    the cell only between centres, the highest point of the paving faces that reach it."""
    paving, island = np.full(N, -np.inf), np.full(N, -np.inf)
    # The highest paving within a metre: the cells a link along it can start or end at.
    reaching = np.full(N, -np.inf)
    for tier in TIERS:
        for surface, _, _, faces in geometry(root, files, tier, False):
            name = surface.removesuffix(".001")
            if name == PASSAGE_PAVING:
                flat = faces[upward(faces)]
                if len(flat):
                    for ids, f in raster(flat, margin=1):
                        np.maximum.at(reaching, ids, flat[f, :, 1].max(1))
                    raise_to(paving, flat)
            elif name.startswith("island/"):
                raise_to(island, faces[projected(faces)])
    floor = np.where(np.isfinite(paving), paving, reaching)
    return np.flatnonzero(np.isfinite(reaching) & (island > floor+1e-5)).tolist()


def material(hit):
    return hit[1].removesuffix(".001")


def supports(hits, tier, evidence, pinned, stone):
    # Compass seams need both a stone substrate and surrounding paving.
    slate = {k: [v[0] for v in row if material(v) in PAVING]
             for k, row in hits.items() if any(material(v) in PAVING for v in row)}
    for k in list(hits):
        row = hits[k]
        found = [v for v in row if stone.at(v[1], k) or
                 (k in LANDING and v[1] == QUAY and v[2:] in pinned.landing)]
        for hit in row:
            m = material(hit)
            if m not in COMPASS and m != BRASS:
                continue
            y = hit[0]
            if m in COMPASS:
                datum = [h for j in range(-3, 4) for i in range(-3, 4)
                         for h in slate.get(k+j*W+i, [])]
                below = [v[0] for v in row if v[1] == BACKING]
            else:
                datum = below = [v[0] for v in row if v[1] == "south-flights/Houses | Sunlit limestone"]
            ref = min(datum, key=lambda a: abs(a-y), default=None)
            base = max((a for a in below if a <= y+1e-6), default=None)
            flush = ref is not None and abs(ref-y) <= .02 and base is not None and y-base <= STEP
            evidence.setdefault(k, {}).setdefault(tier, []).append(
                dict(face=hit, paving=ref, backing=base, flush=flush))
            if flush:
                found.append(hit)
        if found:
            hits[k] = found
        else:
            del hits[k]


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


def paired(hits, old, candidates, pinned):
    heights = np.full((2, N), np.nan)
    refused, bindings = {}, {}
    for k in sorted(candidates):
        row = {}
        for i, t in enumerate(TIERS):
            anchor = old[str(k)][t]["y"] if str(k) in old else None
            row_hits = hits[i].get(k, [])
            # New fitted paving courses supersede the buried island bed.
            apron = [v for v in row_hits if pinned[t].on_apron(v)]
            if apron:
                row_hits, anchor = apron, None
            value = layer(row_hits, anchor)
            if isinstance(value, str):
                refused[k] = t+" "+value
                break
            y, name, p, f = value
            row[t] = dict(y=y, surface=name, primitive=p, triangle=f)
        else:
            if abs(row["detail"]["y"]-row["distance"]["y"]) > TIER_TOLERANCE:
                refused[k] = "tier mismatch"
            else:
                heights[:, k] = [row[t]["y"] for t in TIERS]
                bindings[str(k)] = row
    return heights, refused, bindings


def intervals(tri, ids, dx, dz):
    """Clip the entire centre line against each upward triangular footprint."""
    a, b = weights(tri, ids), weights(tri, ids, dx, dz)
    # Round-off in a collinear barycentric coordinate must not cut a shared edge.
    a[abs(a) < 1e-12] = 0
    b[abs(b) < 1e-12] = 0
    d = b-a
    cross = -a/np.where(d == 0, 1, d)
    lo = np.maximum(0, np.where(d > 0, cross, -np.inf).max(1))
    hi = np.minimum(1, np.where(d < 0, cross, np.inf).min(1))
    ok = ((d != 0) | (a >= -1e-12)).all(1) & (hi > lo)
    y = (a*tri[:, :, 1]).sum(1)
    slope = (d*tri[:, :, 1]).sum(1)
    return ok, lo, hi, y+slope*lo, y+slope*hi


def grade(rows, a, b):
    """Cover every parameter by measured stone within a single legal rise band."""
    high = max(a, b, max((max(u, v) for _, _, u, v in rows), default=a))
    high_cm = round(high*100)

    def within(y):
        return high-y <= STEP and high_cm-round(y*100) <= 36

    if not within(a) or not within(b):
        return None
    end = 0.
    samples = [a]+[-np.inf]*15+[b]
    for l, r, u, v in sorted(rows):
        if not within(min(u, v)):
            continue
        if l > end+1e-10:
            return None
        end = max(end, r)
        for j in range(max(1, ceil(l*16-1e-10)), min(16, int(r*16+1e-10)+1)):
            samples[j] = max(samples[j], u+(v-u)*(j/16-l)/(r-l))
    if end >= 1-1e-10:
        return samples


def profiles(source, heights, active, dx, dz, watched, diagnostics, stone):
    step = dx+W*dz
    spans = defaultdict(list)
    backing, metal = defaultdict(list), defaultdict(list)
    limestone, brass = defaultdict(list), defaultdict(list)
    for surface, primitive, start, faces in source:
        name = surface.removesuffix(".001")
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
            # The landing exception and the covered passage end at the cell boundary.
            if name == QUAY:
                lo, hi, left = half_links(lambda c: np.isin(c, list(LANDING)), ids, step, lo, hi)
            else:
                lo, hi, left = stone.carried(name, ids, step, lo, hi)
            valid &= left
            for k, l, r, y, z in zip(*(x[valid].tolist() for x in (ids, lo, hi, u, v))):
                if name == BACKING:
                    backing[k].append((l, r, y, z))
                elif name in COMPASS:
                    if abs(y-36) <= .02 and abs(z-36) <= .02:
                        metal[k].append((l, r, y, z))
                elif name == BRASS:
                    brass[k].append((l, r, y, z))
                else:
                    spans[k].append((l, r, y, z))
                    if name == "south-flights/Houses | Sunlit limestone":
                        limestone[k].append((l, r, y, z))
    for k, rows in brass.items():
        for l, r, u, v in rows:
            for a, b, y, z in limestone[k]:
                left, right = max(l, a), min(r, b)
                if left < right and min(u, v) >= max(y, z) and max(u, v)-min(y, z) <= .02:
                    spans[k].append((left, right, u+(v-u)*(left-l)/(r-l), u+(v-u)*(right-l)/(r-l)))
    for k, rows in metal.items():
        for l, r, u, v in rows:
            for a, b, y, z in backing[k]:
                left, right = max(l, a), min(r, b)
                if left < right and min(u, v) >= max(y, z) and max(u, v)-min(y, z) <= STEP:
                    spans[k].append((left, right, u+(v-u)*(left-l)/(r-l), u+(v-u)*(right-l)/(r-l)))
    samples = np.full((N, 17), np.nan)
    for k in np.flatnonzero(active).tolist():
        rows = spans.get(k, [])
        result = grade(rows, float(heights[k]), float(heights[k+step]))
        if result is not None:
            samples[k] = result
        elif k in watched:
            end, gaps = 0., []
            for l, r, _, _ in sorted(rows):
                if l > end+1e-10:
                    gaps.append([end, l])
                end = max(end, r)
            if end < 1-1e-10:
                gaps.append([end, 1.])
            diagnostics[k, k+step] = dict(kind="support gap" if gaps else "grade span",
                                          gaps_fraction=gaps, intervals=sorted(rows),
                                          endpoints=[heights[k], heights[k+step]])
    return np.column_stack((samples.min(1), samples.max(1))), samples


def cylinder(prism):
    """Clip the relative triangular prism at both heights, then test its convex projection.

    A disk misses exactly when a line strictly separates it from all projected
    vertices. Intersect the open angular intervals of separating normals,
    unwrapped around the first vertex. No hull sorting or polygon padding.
    """
    x, y, z = prism.transpose(2, 0, 1)
    bottom = np.nextafter(STEP, np.inf)
    top = H+EPS
    a = [0, 1, 2, 3, 4, 5, 0, 1, 2]
    b = [1, 2, 0, 4, 5, 3, 3, 4, 5]
    inside = (y >= bottom) & (y <= top)
    xs, zs, masks = [x], [z], [inside]
    for plane in (bottom, top):
        d = y[:, b]-y[:, a]
        f = (plane-y[:, a])/np.where(d == 0, 1, d)
        masks.append((d != 0) & (f > 0) & (f < 1))
        xs.append(x[:, a]+f*(x[:, b]-x[:, a]))
        zs.append(z[:, a]+f*(z[:, b]-z[:, a]))
    valid = np.hstack(masks)
    x, z = np.hstack(xs), np.hstack(zs)
    r = np.hypot(x, z)
    theta = np.arctan2(z, x)
    theta -= theta[np.arange(len(theta)), valid.argmax(1)][:, None]
    theta = (theta+np.pi) % (2*np.pi)-np.pi
    half = np.arccos((R+EPS)/np.maximum(r, R+EPS))
    lo = np.where(valid, theta-half, -np.inf).max(1)
    hi = np.where(valid, theta+half, np.inf).min(1)
    return lo >= hi


def exact(tri, start, end):
    result = np.zeros(len(tri), bool)
    for offset in range(0, len(tri), 4096):
        sl = slice(offset, offset+4096)
        result[sl] = cylinder(np.concatenate((tri[sl]-start[sl, None],
                                              tri[sl]-end[sl, None]), axis=1))
    return result


def blocked(tri, ids, bounds, dx, dz, samples=None, record=None, exhaustive=None):
    """Check the chord and all sixteen moving-grade segments after box pruning."""
    x = ids % W + bank.WEST
    z = ids // W + bank.NORTH
    low, high = bounds.T
    ok = ((tri[:, :, 1].max(1)-low > STEP) & (tri[:, :, 1].min(1) <= high+H+EPS)
          & (tri[:, :, 0].max(1) >= x+min(dx, 0)-R-EPS)
          & (tri[:, :, 0].min(1) <= x+max(dx, 0)+R+EPS)
          & (tri[:, :, 2].max(1) >= z-R-EPS) & (tri[:, :, 2].min(1) <= z+dz+R+EPS))
    idx = np.flatnonzero(ok)
    if not len(idx):
        return ok
    grades = bounds[idx] if samples is None else samples[ids[idx]]
    start = np.column_stack((x[idx], grades[:, 0], z[idx]))
    end = np.column_stack((x[idx]+dx, grades[:, -1], z[idx]+dz))
    ok[idx] = exact(tri[idx], start, end)
    if record:
        record(idx, ok[idx], start, end, "chord")
    if grades.shape[1] == 17:
        pending = ~ok[idx]
        if exhaustive is not None:
            pending |= exhaustive[idx]
        moving = np.flatnonzero(pending & (np.ptp(grades, axis=1) > 0))
        for offset in range(0, len(moving), 2048):
            m = moving[offset:offset+2048]
            line = np.linspace(start[m], end[m], 17, axis=1)
            line[:, :, 1] = grades[m]
            f = tri[idx[m]]
            use = ((f[:, None, :, 1].max(2)-np.minimum(grades[m, :-1], grades[m, 1:]) > STEP)
                   & (f[:, None, :, 1].min(2) <= np.maximum(grades[m, :-1], grades[m, 1:])+H+EPS))
            row, col = np.nonzero(use)
            a, b = line[row, col], line[row, col+1]
            hit = exact(f[row], a, b)
            ok[idx[m[row[hit]]]] = True
            if record:
                record(idx[m[row]], hit, a, b, "moving")
    return ok


DIRECTIONS = ((0, 0), (1, 0), (0, 1), (-1, 1), (1, 1))
STEPS = tuple(x+W*z for x, z in DIRECTIONS[1:])


def obstruction(tri, start, end, kind, surface, primitive, triangle):
    prism = np.vstack((tri-start, tri-end))
    radial = audit.distance(prism, audit.ABOVE_STEP)
    require(radial <= R+EPS, "scalar obstruction mismatch")
    lo, hi = audit.ABOVE_STEP, H+EPS
    # Raising the bottom of the clipped slab can only remove contacts.
    for _ in range(24):
        mid = (lo+hi)/2
        if audit.distance(prism, mid) <= R+EPS:
            lo = mid
        else:
            hi = mid
    return dict(kind=kind, surface=surface, primitive=primitive, triangle=triangle,
                obstruction_radial_m=radial, highest_relative_y_bounds_m=[lo, hi],
                xyz=tri.tolist(), start=start.tolist(), end=end.tolist())


def sweep(source, limits, samples, watched, diagnostics, screened=()):
    exhaustive = np.zeros(limits.shape[:2], bool)
    for a, b in screened:
        exhaustive[0, [a, b]] = True
        exhaustive[1+STEPS.index(b-a), a] = True
    extrema = {}
    collision = np.zeros((len(DIRECTIONS), N), bool)
    live = np.isfinite(limits[:, :, 0])
    for surface, primitive, first, faces in source:
        for ids, f in raster(faces, 1, 1, R, west=1):
            use = live[:, ids].any(0)
            if not use.any():
                continue
            ids, f = ids[use], f[use]
            for j, (dx, dz) in enumerate(DIRECTIONS):
                use = live[j, ids] & (~collision[j, ids] | exhaustive[j, ids])
                k, face = ids[use], f[use]
                if not len(k):
                    continue

                def record(indices, hits, a, b, kind):
                    for n in np.flatnonzero(hits):
                        q = indices[n]
                        key = int(k[q])
                        if key in watched:
                            pair = (key, key+dx+W*dz)
                            if pair in diagnostics and not exhaustive[j, key]:
                                continue
                            hit = obstruction(faces[face[q]], a[n], b[n], kind, surface,
                                              primitive, int(first+face[q]))
                            diagnostics.setdefault(pair, hit)
                            if exhaustive[j, key]:
                                nearest, highest = extrema.get(pair, (hit, hit))
                                extrema[pair] = (
                                    min(nearest, hit, key=lambda h: h["obstruction_radial_m"]),
                                    max(highest, hit, key=lambda h: h["highest_relative_y_bounds_m"]))

                mask = blocked(faces[face], k, limits[j, k], dx, dz, samples[j], record,
                               exhaustive[j, k])
                collision[j, k[mask]] = True
    for pair, (nearest, highest) in extrema.items():
        diagnostics[pair] = dict(diagnostics[pair], nearest=nearest, highest=highest)
    return collision


def eligible(h, step):
    a, b = h[:, :-step], h[:, step:]
    ok = ((abs(a-b) <= STEP) & (abs(np.rint(a*100)-np.rint(b*100)) <= 36)).all(0)
    if step != W:
        ok[0 if step == W-1 else W-1::W] = False
    return np.pad(ok, (0, step))


def survey(root, files, groups):
    original = decode(files["street-tree.json"])
    def source(t, floors=True):
        return geometry(root, files, t, floors)

    hits = [centres(source(t)) for t in TIERS]
    evidence, stone = {}, walking_stone(files)
    for tier, rows in zip(TIERS, hits):
        supports(rows, tier, evidence, files["faces"][tier], stone)
    files["inlays"] = evidence
    groups["current"] = set(hits[0]) | set(hits[1])
    candidates = set.union(*groups.values())
    h, refused, binding = paired(hits, original["bindings"], candidates, files["faces"])
    # Check every support, keeping ambiguous layers refused even if one is wet.
    water = centres(water_geometry(root, files), projected)
    submerged = files["submerged"] = []
    wet = set()
    for tier, rows in zip(TIERS, hits):
        for k in sorted(water.keys() & rows.keys()):
            for y, surface, primitive, face in rows[k]:
                for level, sheet, _, triangle in water[k]:
                    if y >= level:
                        continue
                    submerged.append(dict(id=k, ES=position(k), tier=tier, surface=surface,
                                          primitive=primitive, face=face, paving=y, sheet=sheet,
                                          triangle=triangle, water=level, depth=level-y))
                    if str(k) in binding and binding[str(k)][tier]["y"] < level:
                        wet.add(k)
    files["sites"] = {}
    for site, point in dict(rotunda=(77, -304), works=(284, -10), loggia=(-82, 315),
                            exchange=(368, 32)).items():
        k = bank.index(point)
        files["sites"][site] = dict(id=k, ES=point, hits={t: rows.get(k, []) for t, rows in zip(TIERS, hits)},
                                    paired=binding.get(str(k)))
    del hits, rows
    print("centres", len(binding), Counter(refused.values()), flush=True)
    physical = {tuple(e) for e in original["physical"]}
    forbidden = {stairs.edge(*r["ids"]) for r in original["retired"]} - physical
    stair_ids = {k for pair in physical for k in pair}
    forbidden.update((a, a+d) for a in stair_ids for d in STEPS
                     if a+d in stair_ids and (a, a+d) not in physical)
    watched = set(map(int, original["bindings"]))
    watched.update(k for pair in GAPS for k in pair)
    screened = set(map(tuple, files.get("prior", {}).get("links", {}).get("screened", [])))
    diagnostics = {t: {} for t in TIERS}
    files["profiles"] = {t: {} for t in TIERS}
    files["diagnostics"] = diagnostics
    files["observed"] = {k: v for k, v in binding.items() if int(k) in watched}
    limits = np.full((2, len(DIRECTIONS), N, 2), np.nan)
    samples = [[None] for t in TIERS]
    limits[:, 0] = h[:, :, None]
    reasons = defaultdict(list)
    for j, (dx, dz) in enumerate(DIRECTIONS[1:], 1):
        step = dx+W*dz
        active = eligible(h, step)
        both = np.isfinite(h[0, :-step]) & np.isfinite(h[0, step:])
        if step != W:
            both[0 if step == W-1 else W-1::W] = False
        reasons["rise"].extend([[k, k+step] for k in np.flatnonzero(both & ~active[:-step]).tolist()])
        for a, b in forbidden:
            if b-a == step:
                active[a] = False
        for i, t in enumerate(TIERS):
            limits[i, j], grade_rows = profiles(source(t), h[i], active, dx, dz, watched,
                                                diagnostics[t], stone)
            samples[i].append(grade_rows)
            for a, b in sorted(GAPS):
                if b-a == step and np.isfinite(grade_rows[a]).all():
                    files["profiles"][t][a, b] = grade_rows[a].tolist()
            missing = active & ~np.isfinite(limits[i, j, :, 0])
            reasons[t+" support gap or span"].extend([[k, k+step] for k in np.flatnonzero(missing).tolist()])
        active &= np.isfinite(limits[:, j, :, 0]).all(0)
        print("continuous", step, active.sum(), flush=True)
    for i, t in enumerate(TIERS):
        collisions = sweep(source(t, False), limits[i], samples[i], watched, diagnostics[t], screened | GAPS)
        for k in np.flatnonzero(collisions[0]).tolist():
            refused.setdefault(k, t+" obstruction")
            binding.pop(str(k), None)
        for j, step in enumerate(STEPS, 1):
            reasons[t+" obstruction"].extend([[k, k+step] for k in np.flatnonzero(collisions[j]).tolist()])
        limits[i, collisions] = np.nan
        samples[i].clear()
        print("sweep", t, collisions.sum(1), flush=True)
    # Preserve independent obstruction and link measurements for wet candidates.
    for k in sorted(wet):
        refused.setdefault(k, "submerged paving")
        binding.pop(str(k), None)
    # The garden reason replaces any other: the layer resolver must never reconsider the cell.
    for k in sorted(files.get("gardens", GardenMask()).keys & candidates):
        refused[k] = "garden"
        binding.pop(str(k), None)
    cells = set(map(int, binding))
    edges = []
    for j, step in enumerate(STEPS, 1):
        for k in np.flatnonzero(np.isfinite(limits[:, j, :, 0]).all(0)).tolist():
            if k in cells and k+step in cells:
                edges.append((k, k+step))
    for k in sorted(cells):
        for d in STEPS:
            if k+d in cells and (k, k+d) in forbidden:
                reasons["retired or off-route stair pair"].append([k, k+d])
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


def regression(files, old, roots, accepted, refused, forbidden):
    prior = files["prior"]
    measurements = files["observed"]
    diagnostics = files["diagnostics"]
    def evidence(a, b):
        row = dict(ids=[a, b], ES=[position(a), position(b)], tiers={},
                   root_connected=[roots.get(k) == ROOT for k in (a, b)])
        for t in TIERS:
            ends = [measurements.get(str(k), {}).get(t) for k in (a, b)]
            contacts = [diagnostics[t][e] for e in ((a, a), (b, b), (a, b)) if e in diagnostics[t]]
            detail = dict(endpoints=ends, contacts=contacts)
            if all(ends):
                u, v = [end["y"] for end in ends]
                detail.update(raw_m=abs(u-v), rounded_cm=abs(round(u*100)-round(v*100)))
            hits = [c for c in contacts if "nearest" in c]
            if hits:
                detail["nearest"] = min((c["nearest"] for c in hits),
                                        key=lambda h: h["obstruction_radial_m"])
                detail["highest"] = max((c["highest"] for c in hits),
                                        key=lambda h: h["highest_relative_y_bounds_m"])
                detail["classification"] = ("lateral narrowing" if
                    detail["nearest"]["obstruction_radial_m"] > EPS else "centre obstruction")
            if (a, b) in GAPS:
                detail["continuous_grade_m"] = files.get("profiles", {}).get(t, {}).get((a, b))
            row["tiers"][t] = detail
        return row

    screened = {stairs.edge(*pair) for pair in prior["links"]["screened"]}
    historical = [dict(evidence(*pair), admitted=pair in accepted, screened=pair in screened)
                  for pair in sorted(GAPS)]
    failures = {}
    groups = {}
    conflicts = []
    for name, pairs in prior["links"].items():
        missing = []
        for ordinal, pair in enumerate(pairs):
            a, b = stairs.edge(*pair)
            if (a, b) in accepted:
                continue
            missing.append([ordinal, *pair])
            key = f"{a}-{b}"
            if key in failures:
                continue
            row = evidence(a, b)
            if (a, b) in forbidden:
                conflicts.append([a, b])
                row["policy"] = "retired or off-route"
            failures[key] = row
        groups[name] = dict(total=len(pairs), admitted=len(pairs)-len(missing),
                            failed_ordinal_and_ids=missing)
    cells = {}
    for name in ("bank", "centres", "downstream", "footprint"):
        ids = prior[name]
        cells[name] = dict(total=len(ids), missing=[k for k in ids if k not in roots],
                           disconnected=[k for k in ids if k in roots and roots[k] != ROOT])
    chain = prior["chain"]
    route = all(stairs.edge(a, b) in accepted for a, b in pairwise(chain))
    walk = route and not groups["screened"]["failed_ordinal_and_ids"] and all(
        roots.get(k) == ROOT for k in prior["footprint"])
    unavailable = {k: refused[int(k)] for k in old["bindings"] if int(k) not in roots}
    return dict(passed=not failures and not unavailable and walk, links=groups, cells=cells,
                missing_existing=unavailable, failures=failures, policy_conflicts=conflicts,
                historical_pairs=historical, gaps=sorted(GAPS-accepted),
                root_575881=roots.get(575881), centreline_passed=all(
                    roots.get(k) == ROOT for k in prior["centres"]) and
                    not any(stairs.edge(*e) not in accepted for e in pairwise(prior["centres"])),
                landing=sorted(LANDING), chain=chain, chain_passed=route,
                screened_walk_passed=walk, downstream={k: roots.get(k) for k in prior["downstream"]})


def inlay_report(old, files, roots):
    result = {}
    for name, metals, count in (("Compass", COMPASS, 195), ("south", {BRASS}, 152)):
        ids = [int(k) for k, row in old["bindings"].items()
               if any(f["surface"] in metals for f in row["detail"]["faces"])]
        require(len(ids) == count, "inlay count")
        rows = {}
        for k in ids:
            probes = files["inlays"].get(k, {})
            matches = {}
            for t in TIERS:
                h = old["bindings"][str(k)][t]["y"]
                matches[t] = [v for v in probes.get(t, []) if abs(v["face"][0]-h) <= 1e-5]
            flush = all(any(p["flush"] for p in matches[t])
                        for t in (TIERS if name == "Compass" else ("detail",)))
            rows[k] = dict(flush=flush, retained=k in roots, probes=matches,
                           measured=files["observed"].get(str(k)))
        result[name] = dict(total=count, flush=sum(r["flush"] for r in rows.values()),
                            retained=sum(r["retained"] for r in rows.values()), rows=rows)
    return result


def release_records(files):
    """The inputs release.json names beyond the reference study's."""
    records = {}
    if "city" in files:
        records["city"] = files["city"]
    digests = files.get("gardens", GardenMask()).digests
    if digests:
        records["gardens"] = list(digests)
    return records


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
    report["regression"] = regression(files, old, roots, accepted, refused, set(forbidden))
    report["inlays"] = inlay_report(old, files, roots)
    report["sites"] = files["sites"]
    report["water"] = dict(sha256=bank.PINS[bank.FLOW], translation=[0, 0, 0],
                           sheets=["West", "East"], submerged=files["submerged"])
    require(all(abs(report["sites"]["rotunda"]["paired"][t]["y"]-8.386) < .001 for t in TIERS),
            "rotunda binding")
    for row in report["sites"].values():
        row["status"] = refused.get(row["id"], "supported")
    report["edge_refusals"] = {name: len(rows) for name, rows in reasons.items()}
    report["rise"] = {t: bank.measure({int(k): row[t]["y"] for k, row in binding.items()}, edges)
                      for t in TIERS}
    report["prior_links"] = {}
    for name, pairs in dict(physical=old["physical"], **old["approaches"]).items():
        report["prior_links"][name] = dict(total=len(pairs), admitted=sum(
            stairs.edge(*pair) in accepted for pair in pairs))
    placement, approaches = sha(files["placement.json"]), sha(files["SHA256SUMS"])
    quay = files["faces"]["detail"]
    tree = dict(**stairs.FLAGS, placement=placement, main_stair=ROOT, floor=sha(floor),
                streets=streets, bindings=binding, neighbours=edges, forbidden=forbidden,
                prior_evidence={k: v for k, v in old.items() if k not in ("bindings", "streets", "floor")})
    sections = dict(prior_inventory=approaches, prior_sections=sha(files["sections.json"]),
                    prior=decode(files["sections.json"]), rejected_edges=reasons,
                    method="Eight neighbours. Continuous upward paving footprint union plus "
                    "17 stations on the exposed grade. Exact relative prism clipped to "
                    "(0.36, 2.20] m for each chord, moving segment and turn, radius 0.35 m. "
                    "All module triangles included. Both flow sheets exclude submerged paving at grid centres.",
                    materials=sorted(walking_stone(files).surfaces), exceptions=dict(
                        compass="Within 2 cm of local slate/limestone and backed by arcades travertine. "
                                "Line inlays within 2 cm of the 36 m paving over measured travertine.",
                        south="Within 2 cm of underlying Sunlit limestone.",
                        landing=dict(ids=sorted(LANDING), surface=QUAY, primitive=quay.quay_primitive,
                                     triangles=[face for _, face in quay.landing],
                                     extent="Half-cell boundary on incident links only.")))
    result = {"placement.json": files["placement.json"], "floor.i16le": floor,
              "street-tree.json": dump(tree), "sections.json": dump(sections),
              "coverage.json": dump(report)}
    release = dict(**stairs.FLAGS, placement=placement, resolver=decode(files["resolver"]),
                   approaches_inventory=approaches, approaches_release=sha(files["release.json"]),
                   threshold_json=JSON, threshold_npz=NPZ, routes=stairs.ROUTES,
                   bank_proof=base["bank_proof"], bank_release=base["bank_release"],
                   prior_bank_limitations=base["bank_limitations"],
                   grid=dict(base["grid"], cells=len(cells), holes=N-len(cells)),
                   regression_passed=report["regression"]["passed"],
                   screened_walk_passed=report["regression"]["screened_walk_passed"],
                   components=len(report["component_sizes"]), neighbours=len(edges),
                   floor=sha(floor), street_tree=sha(result["street-tree.json"]),
                   sections=sha(result["sections.json"]), coverage=sha(result["coverage.json"]),
                   limitations=["Prior evidence is provenance only. Only neighbours authorize links.",
                                "Single-layer grid and five-centimetre tier tolerance can lose paths.",
                                "Centre-line support only. No width, runtime or traffic certification."])
    release.update(release_records(files))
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
            and not set(edges).intersection(forbidden) and GAPS.isdisjoint(forbidden), "geometry")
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
        require(b-a in STEPS and abs(a%W-b%W) <= 1 and roots[a] == roots[b], "edge")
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
    require(release["placement"] == tree["placement"] == sha(result["placement.json"])
            == sha(files["placement.json"]), "placement readback")
    gate = report["regression"]
    require({tuple(r["ids"]) for r in gate["historical_pairs"] if r["admitted"]}
            == GAPS.intersection(edges) and set(map(tuple, gate["gaps"])) == GAPS.difference(edges),
            "historical decisions")
    require(release["regression_passed"] == gate["passed"] and
            release["screened_walk_passed"] == gate["screened_walk_passed"], "gate flags")
    require({k for k in keys if any(binding[str(k)][t]["surface"] == QUAY for t in TIERS)}
            <= LANDING, "quay scope")
    seen = set(edges)
    for name, pairs in files["prior"]["links"].items():
        failed = [[i, *e] for i, e in enumerate(pairs) if stairs.edge(*e) not in seen]
        require(gate["links"][name]["failed_ordinal_and_ids"] == failed, "regression readback")
    require(result == build(files, groups, measured), "deterministic rebuild")


def publish(fd, files):
    bank.require_empty_private(fd)
    for name in FILES:
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
        with os.fdopen(os.open(name, flags, 0o600, dir_fd=fd), "wb") as stream:
            require(stream.write(files[name]) == len(files[name]), "short write")
            stream.flush()
            os.fsync(stream.fileno())
    os.fsync(fd)
    return {name: bank.read_at(fd, name) for name in FILES}


def checksums_named(files, names):
    """SHA256SUMS bytes for the named files, in byte order."""
    return "".join(f"{sha(files[k])}  {k}\n" for k in sorted(names)).encode()


def publish_named(fd, files, names):
    """Write the named files once into an empty private directory, the last name last."""
    bank.require_empty_private(fd)
    require(not os.listdir(fd), "nonempty destination")
    for name in names:
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
        with os.fdopen(os.open(name, flags, 0o600, dir_fd=fd), "wb") as stream:
            require(stream.write(files[name]) == len(files[name]), "short write")
            stream.flush()
            os.fsync(stream.fileno())
    os.fsync(fd)
    return {name: bank.read_at(fd, name) for name in names}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("crowns", type=bank.absolute_path)
    for stage in ("bank", "stairs", "approaches"):
        parser.add_argument("--"+stage, type=bank.absolute_path, required=True)
    parser.add_argument("--city", type=bank.absolute_path)
    parser.add_argument("--garden-cells", type=bank.absolute_path, metavar="FILE",
                        action="append", default=[])
    parser.add_argument("--write", type=bank.absolute_path, metavar="OUTPUT")
    args = parser.parse_args(argv)
    folders = (args.bank, args.stairs, args.approaches)
    roots = [path for path in (args.crowns, *folders, args.city) if path]
    if args.write:
        bank.require_writable_output(args.write, roots)
    gardens = garden_mask(args.garden_cells)
    city = bank.release_root(args.city) if args.city else None
    stages = Stages(*map(bank.release_root, folders))
    files, groups = inputs(args.crowns, stages, city, gardens)
    measured = survey(args.crowns, files, groups)
    result = build(files, groups, measured)
    readback(result, files, groups, measured)
    report = decode(result["coverage.json"])
    gate = report["regression"]
    print("regression", gate["passed"], {k: v["admitted"] for k, v in gate["links"].items()})
    print("chain", gate["chain_passed"], "downstream", gate["downstream"])
    print("preflight", sha(result["SHA256SUMS"]), flush=True)
    if args.write:
        del measured
        with bank.output_folder(args.write, roots) as fd:
            actual = publish(fd, result)
        require(actual == result, "disk mismatch")
        readback(actual, files, groups, survey(args.crowns, files, groups))
        print("verified", sha(actual["SHA256SUMS"]))


if __name__ == "__main__":
    main()

"""Private offline bank study, and the folder rules every stage of the street chain shares.
Run with python3 -B:

    rebuild_city_bank.py CROWNS [--write OUTPUT]

All paths are absolute. OUTPUT is a new or empty private folder outside every input folder.
No archive code, installation, or runtime assets are used.
"""
import argparse
from collections import Counter, deque
from contextlib import contextmanager
import csv
from dataclasses import dataclass
import hashlib
from io import BytesIO, StringIO
import json
import os
from pathlib import Path
import re
import stat
import struct

import numpy as np

from check_city_full_release import FLOW, PINS, TREE, TIERS, UNITS, decode, require
from check_city_walk_grid import COLUMNS, NORTH, ROWS, WEST
from rock_city_heights import MISSING, encode_heights

BANK = "bank-regrade-4f018c1a-v4"
GEO = "geometry-f09a4544-v2"
NAV = "navigation-0a1bc7ae5992-v2"
STAIRS = "west-stairs-f09a4544-v1"
# Where the classification and section studies read this stage's product. This tool writes
# only where --write says.
OUTPUT = Path(__file__).resolve().parents[2] / "reports/city-bank-v4-rebuild-a21ec0bb"
LISTS = {
    BANK: "7684040edb0c14c6ff9f3f42850e370f0ea33287322aeca6717785b984781df2",
    GEO: "19c5399151a1271b27accb6eb50dc7306ea6eb051af522baf06bcb691a550a12",
    NAV: "91473f47240fd42195a4edd48e76d61541ba55ecd303aceea386dea7f0151008",
    STAIRS: "87077c6f5bd73832d95d9ec76f22712fcda985328ffd14538321f6a2ccf4893b",
}
PLACEMENT = "a21ec0bb756d7793a88f449663207cba6c7a61938819c7900b85a21052d5ea67"
MANIFEST = "24a08fdb492ec2a96a91a9fea86d8a8e6592bbbcd938b00abbbc39ff508f0e88"
CHANGED = {"island", "street-slopes-and-retaining-edges", "infill"}
DIRECTIONS = ((1, 0), (0, 1), (1, 1), (-1, 1))
SUMS = "SHA256SUMS"
REGISTER = "parts.json"  # The one release-*/parts.json a city lists.
FILES = ("placement.json", "street-tree.json", "floor.i16le", "release.json", SUMS)


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def dump(data):
    return (json.dumps(data, sort_keys=True, allow_nan=False, separators=(",", ":")) + "\n").encode()


@contextmanager
def directory(path):
    """Anchor every component, including the report directory, without symlinks."""
    fd = os.open("/", os.O_DIRECTORY)
    try:
        for name in path.absolute().parts[1:]:
            require(name != "..", "unsafe path")
            child = os.open(name, os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=fd)
            os.close(fd)
            fd = child
        yield fd
    finally:
        os.close(fd)


def read_at(fd, name):
    with os.fdopen(os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd), "rb") as f:
        require(stat.S_ISREG(os.fstat(f.fileno()).st_mode), "non-file input")
        return f.read()


def checked(path, digest):
    try:
        with directory(path.parent) as fd:
            raw = read_at(fd, path.name)
    except FileNotFoundError as error:  # The read names only the last component.
        raise FileNotFoundError(error.errno, error.strerror, str(path)) from error
    require(sha(raw) == digest, f"stale hash {path}")
    return raw


def inventory(root, pin):
    entries = {}
    for line in checked(root / "SHA256SUMS", pin).decode().splitlines():
        digest, name = line.split("  ", 1)
        name = name.removeprefix("./")
        require(not name.startswith("/") and ".." not in name.split("/") and name not in entries,
                "unsafe or duplicate inventory entry")
        entries[name] = digest
    return entries


# Input folders, each verified through its own SHA256SUMS.

@dataclass(frozen=True)
class Root:
    """A release or stage folder and the listing its own SHA256SUMS gives."""
    path: Path
    sums: str
    listing: dict

    def read(self, name):
        require(name in self.listing, f"{name} not listed in {self.path/SUMS}")
        return checked(self.path/name, self.listing[name])


def release_root(path):
    require(path.is_absolute(), f"absolute path required: {path}")
    require(path.is_dir(), f"missing input folder: {path}")
    require((path/SUMS).is_file(), f"missing {path/SUMS}")
    with directory(path) as fd:
        sums = sha(read_at(fd, SUMS))
    return Root(path, sums, inventory(path, sums))


def city_register(city, placement):
    """The one release register listed in the city whose placement digest matches."""
    names = [k for k in city.listing if k.startswith("release-") and k.endswith("/"+REGISTER)]
    require(len(names) == 1, f"expected one release register, found {names}")
    register = decode(city.read(names[0]))
    require(register["placement_sha256"] == placement, "register placement differs")
    return names[0], register


def stage_files(folder, names):
    """A stage folder's files, its release.json agreeing with its placement and floor."""
    require(set(folder.listing) == set(names)-{SUMS}, f"{folder.path}: stage files")
    files = {name: folder.read(name) for name in folder.listing}
    files[SUMS] = checked(folder.path/SUMS, folder.sums)
    release = decode(files["release.json"])
    require(release["placement"] == sha(files["placement.json"])
            and release["floor"] == sha(files["floor.i16le"]),
            f"{folder.path}: release.json does not match its placement and floor")
    return files


def require_recorded(files, parents):
    """Refuse a stage whose recorded parent digests are not those of the given folders."""
    release = decode(files["release.json"])
    for field, digest in parents.items():
        require(release.get(field) == digest, f"{field} does not match the given folder")


def require_rebuilt(folder, files):
    """The folder holds exactly the files a rebuild gives, byte for byte."""
    require(folder.sums == sha(files[SUMS]), f"{folder.path} differs from the rebuilt release")
    for name in folder.listing:
        folder.read(name)


# Command line and output folders.

def absolute_path(text):
    if not Path(text).is_absolute():
        raise argparse.ArgumentTypeError(f"absolute path required: {text}")
    return Path(text)


def require_outside(path, inputs):
    require(path.is_absolute(), f"absolute path required: {path}")
    require(not any(path.resolve().is_relative_to(root.resolve()) for root in inputs),
            f"output {path} lies in an input folder")


def require_empty_private(fd):
    info = os.fstat(fd)
    require(info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == 0o700, "private directory")
    # Sandbox mount guards can appear as empty read-only directories.
    for name in os.listdir(fd):
        mode = os.stat(name, dir_fd=fd, follow_symlinks=False).st_mode
        require(name in {".agents", ".aws", ".codex", ".git"} and stat.S_ISDIR(mode)
                and mode & 0o222 == 0, "nonempty destination")


def require_writable_output(path, inputs):
    """Refuse, before a long computation, an output it could not publish to. Creates nothing."""
    require_outside(path, inputs)
    if not (path.exists() or path.is_symlink()):
        require(path.parent.is_dir(), f"missing parent folder of output {path}")
        return
    require(path.is_dir() and not path.is_symlink(), f"output {path} is not a folder")
    with directory(path) as fd:
        require_empty_private(fd)


@contextmanager
def output_folder(path, inputs):
    """Open the output folder, creating it private. It never lies in an input folder."""
    require_outside(path, inputs)
    path.mkdir(mode=0o700, exist_ok=True)
    with directory(path) as fd:
        yield fd


def inputs(root):
    lists = {k: inventory(root / k, pin) for k, pin in LISTS.items()}
    require(len(lists[BANK]) == 220, "bank inventory")
    for study in (BANK, GEO):
        for name, digest in lists[study].items():
            checked(root / study / name, digest)
    bank = decode(checked(root / BANK / "manifest.json", MANIFEST))
    for i, digest in enumerate(bank["previous_checksums"], 1):
        checked(root / f"bank-regrade-4f018c1a-v{i}/SHA256SUMS", digest)
    geo = decode(checked(root / GEO / "manifest.json", bank["base_manifest"]))
    west = decode(checked(root / STAIRS / "study.json", geo["west"]))
    for name, digest in west["base_sha256"].items():
        checked(root / NAV / name, digest)
    require(geo["base"] == west["base_sha256"]["city/threshold/placement.json"]
            and geo["placement"] == bank["base"] and bank["placement"] == PLACEMENT
            and set(bank["changed"]) == CHANGED and bank["water"] == PINS[FLOW], "ancestry")
    checked(root / NAV / "city" / FLOW, bank["water"])
    placement = checked(root / BANK / "placement.json", PLACEMENT)
    old = decode(checked(root / GEO / "placement.json", bank["base"]))["parts"]
    rows = decode(placement)["parts"]
    require(len(rows) == len(old) == len({p["id"] for p in rows}) == 191, "placement count")
    paths = geo["resolved_paths"]
    for name, digest in paths.items():
        require(name.startswith((f"../{NAV}/city/modules/", "modules/")), "resolver")
        checked(root / (name[3:] if name.startswith("../") else f"{GEO}/{name}"), digest)

    modules, maps = {}, {}
    for before, part in zip(old, rows):
        key = part["id"]
        require(all(part[k] == before[k] for k in ("id", "bounds", "translation")), "moved part")
        for tier in TIERS:
            rel = f"modules/{tier}/{key}.glb"
            source = GEO if key in geo["replaced"] else NAV + "/city"
            original = rel if source == GEO else f"../{source}/{rel}"
            require(paths[original] == before[tier]["sha256"], "ancestor payload")
            entry = part[tier]
            require(entry["file"] == "../" + rel, "virtual path")
            if key in CHANGED:
                change = bank["changed"][key][tier]
                require((change["before"], change["after"], change["file"]) ==
                        (paths[original], entry["sha256"], rel), "override")
                source = BANK
            else:
                require(entry == before[tier], "unexpected override")
            path = f"{source}/{rel}"
            raw = checked(root / path, entry["sha256"])
            require(len(raw) == entry["bytes"] and raw[:4] == b"glTF", "payload")
            modules[rel] = path
            size = struct.unpack_from("<I", raw, 12)[0]
            for image in decode(raw[20:20 + size]).get("images", []):
                if "uri" not in image:
                    continue
                uri = image["uri"]
                require(re.fullmatch(r"\.\./maps/[a-z0-9_-]+\.png", uri), "map URI")
                name = "modules/" + uri[3:]
                digest = paths[f"../{NAV}/city/{name}"]
                if source == GEO:
                    require(west["maps"][Path(name).name] == digest, "stair map")
                if source == BANK:
                    require(bank["external_maps"][name] == digest, "bank map")
                maps[f"{source}/{name}"] = digest
    require(len(modules) == 382 and len(maps) == 84, "resolver coverage")
    for path, digest in maps.items():
        checked(root / path, digest)
    return placement, dict(modules=modules, maps=maps, units=UNITS, lists=LISTS,
                           manifest=MANIFEST, water={f"{NAV}/city/{FLOW}": bank["water"]}), lists


def neighbours(points):
    for x, z in points:
        for dx, dz in DIRECTIONS:
            other = x + dx, z + dz
            if other in points:
                yield (x, z), other


def measure(values, edges):
    raw = cm = count = 0
    for a, b in edges:
        u, v = values[a], values[b]
        raw = max(raw, abs(u - v))
        cm = max(cm, abs(round(u * 100) - round(v * 100)))
        count += 1
    require(count and raw <= .36 and cm <= 36, "missing or excessive step")
    return dict(edges=count, max_m=raw, max_cm=cm)


def samples(rows, q, expected):
    require(rows.shape == (len(expected), 3) and np.isfinite(rows).all(), "missing or invalid samples")
    result = {}
    for x, z, y in rows.tolist():
        p = x * q, z * q
        require(p in expected and p not in result, "unexpected or duplicate sample")
        result[p] = y
    return result


def squares(route, q):
    offsets = range(-q, q + 1)
    for x, z in route:
        yield {(x*q+i, z*q+j) for i in offsets for j in offsets}


def screened(walk, segments):
    route = [(x, z) for x, z, *_ in walk]
    require(len(set(route)) == len(route) == 138 and route[0] == (121, 74)
            and route[-1] == (149, 204), "ordered route")
    require(segments["centre"] == [[a[:4], b[:4]] for a, b in zip(walk, walk[1:])], "centre gap")
    edges = {tuple(sorted(pair)) for square in squares(route, 1) for pair in neighbours(square)}
    require(len(edges) == 1478 and all(tuple(sorted(pair)) in edges for pair in zip(route, route[1:])),
            "disconnected route")
    points = {}
    pending = edges.copy()
    for pair in segments["footprint"]:
        edge = tuple(sorted((x, z) for x, z, *_ in pair))
        require(edge in pending, "duplicate or unexpected edge")
        pending.remove(edge)
        for x, z, *ys in pair:
            require(points.setdefault((x, z), ys) == ys, "conflicting support")
    require(not pending and len(points) == 510 and all(points[x, z] == row[:2] for x, z, *row in walk),
            "footprint gap")
    return route, edges, points


def survey(get):
    route, edges, points = screened(decode(get("walk-screened.json")), decode(get("segments.json")))
    stats = {}
    fine = {}
    for q, suffix, report, count, comparisons in (
        (8, "fine", "finer.json", 22161, 84266), (16, "dense", "dense.json", 85665, 333818)
    ):
        expected = set().union(*squares(route, q))
        evidence = decode(get(report))
        require(len(expected) == count, "sample coverage")
        levels = {}
        stats[suffix] = {}
        for i, tier in enumerate(TIERS):
            rows = np.load(BytesIO(get(f"{tier}-{suffix}.npy")), allow_pickle=False)
            values = levels[tier] = samples(rows, q, expected)
            require(all(values[x*q, z*q] == ys[i] for (x, z), ys in points.items()), "integer mismatch")
            if q == 8:
                fine[tier] = values
            else:
                require(all(values[x*2, z*2] == y for (x, z), y in fine[tier].items()), "density mismatch")
            result = measure(values, neighbours(values))
            ref = evidence[tier]
            require(result["edges"] == comparisons == ref["step_comparisons"]
                    and count == ref["count"] == ref["clear"] and not ref["failed"]
                    and not ref["over_limit"] and result["max_m"] == ref["largest_steps"][0][0],
                    "survey mismatch")
            stats[suffix][tier] = dict(samples=count, **result)
        delta = max(abs(levels["detail"][p] - levels["distance"][p]) for p in expected)
        require(delta == evidence["worst_delta"][0] and delta <= .12, "tier mismatch")
        stats[suffix]["max_delta_m"] = delta
    return route, edges, points, stats


def index(p):
    x, z = p
    require(0 <= x-WEST < COLUMNS and 0 <= z-NORTH < ROWS, "outside grid")
    return (z-NORTH)*COLUMNS + x-WEST


def position(key):
    return key % COLUMNS + WEST, key // COLUMNS + NORTH


def approach(get, points):
    tree = decode(get("approach-tree.json"))
    require(tree["placement"] == sha(get("placement.json"))
            and tree["floor"] == sha(get("partial-floor.i16le")), "approach pins")
    old = {}
    for key, (parent, x, _, z) in tree["streets"].items():
        p = position(int(key))
        require((x, z) == (p[0]*10000, p[1]*10000), "approach coordinates")
        old[p] = None if parent is None else position(parent)
    require(len(old) == 3116, "approach count")
    grids = []
    for tier in TIERS:
        with np.load(BytesIO(get(tier + ".npz")), allow_pickle=False) as data:
            grids.append((data["height"], data["ids"], data["names"]))
    # The sparse legacy bank overlay isn't a street mask. Keep only the measured
    # approach on unchanged parts, with screened v4 support taking precedence.
    for p in old.keys() - points.keys():
        heights = []
        for grid, ids, names in grids:
            k = index(p)
            if names[ids.flat[k]].split("/")[0] in CHANGED:
                break
            heights.append(float(grid.flat[k]))
        if len(heights) == 2:
            require(abs(heights[0]-heights[1]) <= .03, "approach disagreement")
            points[p] = heights
    return old


def parents_for(old, route, edges, points):
    root = (3, 150)
    parents = {p: a for p, a in old.items() if p in points and (a in points or p == root)}
    # Keep the approach to the start, then the exact screened centre chain.
    parents.update(zip(route[1:], route))
    graph = {p: set() for p in points}
    for a, b in edges:
        graph[a].add(b)
        graph[b].add(a)
    for a, b in neighbours(old.keys() & points.keys()):
        graph[a].add(b)
        graph[b].add(a)
    for p, a in parents.items():
        require(a in graph[p] or (p == root and a is None), "unsupported parent")
    # Grow through retained branches first. Attach orphans only on checked edges.
    children = {p: [] for p in points}
    for p, a in parents.items():
        if a is not None:
            children[a].append(p)
    queue = deque([root])
    seen = {root}
    while queue:
        p = queue.popleft()
        for b in children[p] + sorted(graph[p]):
            if b not in seen and parents.get(b, p) == p:
                seen.add(b)
                parents[b] = p
                queue.append(b)
    require(seen == points.keys(), "disconnected or cyclic street tree")
    return parents


def encode(points, parents):
    grid = np.full((ROWS, COLUMNS), np.nan)
    streets = {}
    for p, ys in points.items():
        x, z = p
        grid.flat[index(p)] = ys[0]
        a = parents[p]
        streets[str(index(p))] = [None if a is None else index(a), x*10000, round(ys[0]*100)*100, z*10000]
    floor = encode_heights(grid, np.isfinite(grid).astype(np.uint8))
    return floor, streets


def build(root, verified):
    placement, resolver, lists = verified

    def get(study, name):
        return checked(root / study / name, lists[study][name])

    route, edges, points, stats = survey(lambda name: get(BANK, name))
    footprint = set(points)
    old = approach(lambda name: get(GEO, name), points)
    parents = parents_for(old, route, edges, points)
    links = {(p, a) for p, a in parents.items() if a is not None}
    for i, tier in enumerate(TIERS):
        heights = {p: ys[i] for p, ys in points.items()}
        stats[tier] = dict(footprint=measure(heights, edges), parents=measure(heights, links),
                           centre=measure(heights, zip(route, route[1:])))
    floor, streets = encode(points, parents)
    legacy = decode(checked(root / NAV / "city" / TREE, PINS[TREE]))["streets"]
    prior = {(position(int(k)), position(v[0])) for k, v in legacy.items() if v[0] is not None}
    steep = list(csv.DictReader(StringIO(get(GEO, "links.csv").decode())))
    counts = Counter(row["status"] for row in steep)
    excluded = [row for row in steep if row["status"] != "in approach"]
    require(len(steep) == 465 and len(excluded) == 310 and all(
        (position(int(r["child"])), position(int(r["parent"]))) not in links for r in excluded),
        "unsupported wider-city link")
    inherited = {(p, a) for p, a in old.items() if a is not None}
    limitations = dict(approach_links_retained=len(inherited & links),
                       approach_links_absent=len(inherited - links),
                       unverified_approach_ids=sorted(map(index, old.keys()-points.keys())),
                       legacy_nodes=len(legacy), legacy_links=len(prior),
                       legacy_links_absent=len(prior-links), legacy_links_retained=len(prior & links),
                       geometry_steep_review=counts, unsupported_outside=len(excluded),
                       unsupported_approach_cells=len(old.keys()-points.keys()),
                       excluded_footprint_neighbours=sum(1 for _ in neighbours(footprint))-len(edges),
                       unsupported_widths_m=[4, 6], swept_clearance_verified=False)
    tree = dict(placement=sha(placement), floor=sha(floor), streets=streets, main_stair=index((3, 150)),
                complete=False, walkers_enabled=False, screened_ids=list(map(index, route)))
    files = {"placement.json": placement, "street-tree.json": dump(tree), "floor.i16le": floor}
    release = dict(complete=False, activation_enabled=False, walkers_enabled=False, private=True,
                   placement=sha(placement), street_tree=sha(files["street-tree.json"]), floor=sha(floor),
                   resolver=resolver, grid=dict(
                       rows=ROWS, columns=COLUMNS, origin=[WEST, NORTH], step_m=1,
                       missing=MISSING, encoding="x-fast i16le cm detail", cells=len(points),
                       holes=ROWS*COLUMNS-len(points)),
                   walk_width_m=2, centres=len(route),
                   footprint_cells=len(footprint), evidence=stats, limitations=limitations)
    files["release.json"] = dump(release)
    files["SHA256SUMS"] = "".join(f"{sha(files[k])}  {k}\n" for k in sorted(files)).encode()
    return files, points


def readback(files, points):
    require(files["SHA256SUMS"] == "".join(
        f"{sha(files[k])}  {k}\n" for k in sorted(FILES[:-1])).encode(), "checksums")
    tree = decode(files["street-tree.json"])
    release = decode(files["release.json"])
    require(release["street_tree"] == sha(files["street-tree.json"])
            and release["floor"] == tree["floor"] == sha(files["floor.i16le"])
            and release["placement"] == tree["placement"] == sha(files["placement.json"]) == PLACEMENT,
            "hash chain")
    grid = np.frombuffer(files["floor.i16le"], "<i2").reshape(ROWS, COLUMNS)
    streets = tree["streets"]
    require(np.count_nonzero(grid != MISSING) == len(streets) == len(points), "floor mask")
    complete = {tree["main_stair"]}
    require(streets[str(tree["main_stair"])][0] is None, "root")
    maxima = [0, 0]
    for key, (parent, x, y, z) in streets.items():
        k = int(key)
        p = position(k)
        cm = int(grid.flat[k])
        require(cm == round(points[p][0]*100) and (x, y, z) == (p[0]*10000, cm*100, p[1]*10000),
                "street floor")
        if parent is not None:
            a = position(parent)
            require(max(abs(p[0]-a[0]), abs(p[1]-a[1])) == 1, "parent gap")
            for i in range(2):
                u, v = points[p][i], points[a][i]
                maxima[i] = max(maxima[i], abs(u-v))
                require(abs(u-v) <= .36 and abs(round(u*100)-round(v*100)) <= 36, "parent step")
        chain = set()
        while k not in complete:
            require(k not in chain, "cycle")
            chain.add(k)
            k = streets[str(k)][0]
        complete.update(chain)
    route = tree["screened_ids"]
    require(len(route) == 138 and position(route[0]) == (121, 74) and position(route[-1]) == (149, 204)
            and all(streets[str(b)][0] == a for a, b in zip(route, route[1:])), "route chain")
    require(maxima == [release["evidence"][t]["parents"]["max_m"] for t in TIERS], "parent maxima")
    return {k: release[k] for k in ("grid", "evidence", "limitations")}


def publish(fd, files):
    require_empty_private(fd)
    # Write the checksum list last. A short bundle must never be reused.
    for name in FILES:
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
        with os.fdopen(os.open(name, flags, 0o600, dir_fd=fd), "wb") as stream:
            require(stream.write(files[name]) == len(files[name]), "partial publication")
            stream.flush()
            os.fsync(stream.fileno())
    os.fsync(fd)
    return {name: read_at(fd, name) for name in FILES}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("crowns", type=absolute_path)
    parser.add_argument("--write", type=absolute_path, metavar="OUTPUT")
    args = parser.parse_args(argv)
    verified = inputs(args.crowns)
    files, points = build(args.crowns, verified)
    require(files == build(args.crowns, verified)[0], "nondeterministic rebuild")
    summary = readback(files, points)
    if args.write:
        try:
            with output_folder(args.write, [args.crowns]) as fd:
                actual = publish(fd, files)
        except (OSError, ValueError) as error:
            raise RuntimeError("Publication failed. Output may be partial. Do not retry.") from error
        require(actual == files, "disk mismatch")
        summary = readback(actual, points)
    print(json.dumps(summary, indent=2))
    print(files["SHA256SUMS"].decode(), sha(files["SHA256SUMS"]), " SHA256SUMS")


if __name__ == "__main__":
    main()

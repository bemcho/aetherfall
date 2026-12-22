"""Offline approach evidence:

    rebuild_city_approaches.py CROWNS --bank BANK --stairs STAIRS [--write OUTPUT]

All paths are absolute. BANK and STAIRS are the earlier stages' folders."""
import argparse
from collections import Counter, defaultdict
from itertools import pairwise

import numpy as np

import audit_city_bank_sections as audit
import classify_city_bank as prior
import rebuild_city_bank as bank
import rebuild_city_stairs as stairs
from check_city_full_release import TIERS, decode, require
from rebuild_city_bank import checked, dump, index, position, sha

FOLD = ([index((100, z)) for z in range(77, 102)]
        + [index((x, 101)) for x in range(99, 88, -1)]
        + [index((89, z)) for z in range(100, 76, -1)])
STRAIGHT = list(pairwise(range(index((97, 77)), index((92, 77))-1, -1)))
SOUTH = [index((-1, z)) for z in range(142, 151)]
JOIN = [index((x, 150)) for x in range(7)]
ISLAND = {
    444850: (7.970350, 7.977706), 444851: (7.986810, 7.996521),
    445835: (7.954631,)*2, 445836: (7.966416,)*2, 449775: (7.952477,)*2,
    450760: (7.968193,)*2, 450761: (7.958715,)*2,
}
FLOORS = prior.FLOORS | {"compass/Grout", "compass/Grout.001"}


def links(streets):
    return {(int(k), v[0]) for k, v in streets.items() if v[0] is not None}


def plan(tree, legacy, approach):
    parents = links(tree["streets"])
    undirected = {stairs.edge(*p) for p in parents}
    require(len(set(FOLD)) == len(FOLD) == 60 and
            sum(stairs.edge(*e) in undirected for e in pairwise(FOLD)) == 48, "fold coverage")
    require(tree["main_stair"] == JOIN[3] == 522545 and tree["streets"][str(JOIN[3])][0] is None
            and set(pairwise(JOIN[:4])) | set(pairwise(JOIN[:2:-1])) <= parents & approach,
            "root connection")
    require(set(STRAIGHT) | set(pairwise(SOUTH+JOIN[:1])) <= legacy, "legacy membership")
    island = sorted(e for e in approach if e[0] in ISLAND)
    require(len(island) == 7 and {a for a, _ in island} == set(ISLAND), "island parents")
    routes = dict(folded=list(pairwise(FOLD)), south=list(pairwise(SOUTH+JOIN)), island=island)
    keys = {k for edges in routes.values() for e in edges for k in e}
    refs = dict(ISLAND)
    for k, y in zip(SOUTH+JOIN, [36, 35.85, 35.55, 35.25, 34.95, 34.65, 34.35, 34.05, 33.75]
                    + [33.75]*7, strict=True):
        refs[k] = (y, y)
    require(keys - set(map(int, tree["streets"])) == set(SOUTH) | set(ISLAND), "membership")
    for k in sorted(keys - refs.keys()):
        refs[k] = tuple(tree["bindings"][str(k)][t]["y"] for t in TIERS)
    return refs, routes


def bind(p, y, faces):
    result = stairs.support(p, y, [f for f in faces if f[0] in FLOORS])
    require(round(result["y"]*100) == round(y*100), "rounded mismatch")
    return result


def sweep(start, end, group):
    # Trim cannot supply a floor but remains in the swept obstacle set.
    faces, hits = [], defaultdict(set)
    line = np.linspace(start, end, 17)
    for surface, _, _, tri in group:
        a, b, c = tri
        normal = np.cross(b-a, c-a)[1]
        side = "vertical" if abs(normal) <= 1e-12 else "up" if normal > 0 else "down"
        faces.append((surface, side, tri))
        if side == "up" and surface in FLOORS:
            prior.cast(line[:, ::2], np.array([tri]), surface, hits)
    profile = []
    for i, (x, y, z) in enumerate(line):
        tops = [h for h, _, _, _ in hits[x, z] if abs(h-y) <= audit.STEP]
        require(tops, f"missing profile {x,z}")
        # Keep the measured endpoints even on a shared riser boundary.
        profile.append(np.array([x, y if i in (0, 16) else max(tops), z]))
    return dict(chord=audit.sweep(faces, line[0], line[-1]),
                sampled=[audit.sweep(faces, a, b) for a, b in pairwise(profile)])


def probe(root, parts, modules, refs, routes, crossing):
    bindings = {str(k): {} for k in refs}
    evidence = [dict(route=name, ids=list(e), tiers={})
                for name, edges in routes.items() for e in edges]
    diagnostic = {}
    for j, tier in enumerate(TIERS):
        boxes = stairs.queries(refs, [r["ids"] for r in evidence], [crossing], tier)
        groups = iter(stairs.nearby(root, parts, modules, tier, boxes))
        for k, ys in refs.items():
            binding = bind(position(k), ys[j], next(groups))
            if k in ISLAND:
                require(all(f["surface"] == "island/Warm paving" for f in binding["faces"]),
                        "island material")
            bindings[str(k)][tier] = binding
        for row in evidence:
            ends = [stairs.xyz(k, bindings[str(k)][tier]["y"]) for k in row["ids"]]
            row["tiers"][tier] = sweep(*ends, next(groups))
        ends = crossing["endpoints"]
        points = np.array([e["xyz_01mm"] for e in ends])/10000
        diagnostic[tier] = stairs.section(tier, *points, next(groups), False,
                                         [e["archived"][tier]["y"] for e in ends])
    return bindings, evidence, diagnostic


def stairs_files(stairs_folder, bank_folder):
    """The stairs stage's files, refused unless made from the given bank folder."""
    files = bank.stage_files(stairs_folder, stairs.FILES)
    bank.require_recorded(files, dict(bank_release=bank_folder.sums))
    return files


def inputs(root, bank_folder, stairs_folder):
    files = stairs_files(stairs_folder, bank_folder)
    placement, parts, resolver, base, _, routes, source, records = stairs.inputs(root, bank_folder)
    require(placement == files["placement.json"] and resolver == decode(files["release.json"])["resolver"],
            "resolver ancestry")
    stairs.verify_bank(root, base, parts, resolver, decode(base["street-tree.json"]))
    stairs.readback(files, (base, routes, source, [r for r in records if not r["stale"]]))
    legacy = checked(root/bank.NAV/"city"/bank.TREE, bank.PINS[bank.TREE])
    geo = root/bank.GEO
    digest = bank.inventory(geo, bank.LISTS[bank.GEO])["approach-tree.json"]
    approach = checked(geo/"approach-tree.json", digest)
    return files, links(decode(legacy)["streets"]), links(decode(approach)["streets"])


def validate_sweeps(evidence, bindings, routes):
    expected = [(name, list(e)) for name, edges in routes.items() for e in edges]
    require([(r["route"], r["ids"]) for r in evidence] == expected, "interval coverage")
    for row in evidence:
        for tier in TIERS:
            cut = row["tiers"][tier]
            start, end = [stairs.xyz(k, bindings[str(k)][tier]["y"]) for k in row["ids"]]
            chord, samples = cut["chord"], cut["sampled"]
            require(chord["start"] == start and chord["end"] == end and len(samples) == 16
                    and samples[0]["start"] == start and samples[-1]["end"] == end
                    and all(a["end"] == b["start"] for a, b in pairwise(samples)), "sweep gap")
            bank.measure([start[1]] + [s["end"][1] for s in samples], pairwise(range(17)))
            for part in [chord, *samples]:
                summary = audit.summary(part["contacts"])
                require(summary["obstruction_contacts"] == 0 and summary["has_support_candidate"]
                        and all(part[k] == v for k, v in summary.items()), "blocked or missing support")


def measurements(tree, routes):
    stats = stairs.measures(tree, tree["physical"])
    for tier in TIERS:
        values = {int(k): v[tier]["y"] for k, v in tree["bindings"].items()}
        for name, edges in routes.items():
            stats[tier][name] = bank.measure(values, edges)
    return stats


def resolve(records, diagnostic):
    retained = set()
    tagged = set()
    for row in records:
        if row.get("retired"):
            continue
        ids = tuple(row.get("prior", row)["ids"])
        if "prior" in row:
            retained.add(ids)
        else:
            tagged.add(ids)
        if ids in STRAIGHT:
            old = row.get("old_coordinate_diagnostics", diagnostic)
            row.clear()
            row.update(ids=ids, retired=True, use_original=False, replacements=[dict(route="folded")],
                       old_coordinate_diagnostics=old)
        else:
            row.clear()
            row.update(ids=ids, retired=False, route="south" if len(ids) == 2 else "island",
                       rebound=True)
    require(retained == {(450732, 450731), *pairwise(SOUTH), *((k,) for k in ISLAND)}
            and tagged == set(STRAIGHT)-retained, "record membership")


def limits(old, tree, legacy, approach):
    parents = links(tree["streets"])
    missing = sorted({a for a, _ in approach} - set(map(int, tree["streets"])))
    outside = {tuple(r["ids"]) for r in tree["retired"]} | set(pairwise(SOUTH))
    require(len(outside) == 310, "original outside pairs")
    return dict(old, unsupported_outside=len(outside-parents),
                outside_count_basis="Original directed pairs absent from parents, including reroutes. "
                                    "geometry_steep_review is the historical classification.",
                unverified_approach_ids=missing, unsupported_approach_cells=len(missing),
                approach_links_retained=len(approach & parents), approach_links_absent=len(approach-parents),
                absent_approach_pairs=sorted(map(list, approach-parents)),
                legacy_links_retained=len(legacy & parents), legacy_links_absent=len(legacy-parents))


def build(root, original, legacy, approach):
    tree = decode(original["street-tree.json"])
    release = decode(original["release.json"])
    sections = decode(original["sections.json"])
    refs, routes = plan(tree, legacy, approach)
    crossing = next(r["prior"] for r in sections["records"]
                    if r.get("prior", {}).get("ids") == [450732, 450731])
    bindings, evidence, diagnostic = probe(root, decode(original["placement.json"])["parts"],
                                          release["resolver"]["modules"], refs, routes, crossing)
    validate_sweeps(evidence, bindings, routes)
    resolve(sections["records"], diagnostic)
    sections.update(approaches=evidence, method=sections["method"].replace(
        "Retained prior records unchanged.", "Approaches use 17 probes on stone or paving, "
        "including Compass grout. Trim remains in both sweeps but cannot supply support."))
    # Preserve the source of each new parent separately from route order.
    stairs_sums = sha(original["SHA256SUMS"])
    tree["approach_sources"] = dict(south=bank.PINS[bank.TREE], island=bank.LISTS[bank.GEO],
                                    join=stairs_sums, folded=stairs_sums)
    tree["bindings"].update(bindings)
    parents = {position(int(k)): None if v[0] is None else position(v[0])
               for k, v in tree["streets"].items()}
    for a, b in routes["south"][:len(SOUTH)] + routes["island"]:
        parents[position(a)] = position(b)
    points = {position(int(k)): [v[t]["y"] for t in TIERS] for k, v in tree["bindings"].items()}
    floor, streets = bank.encode(points, parents)
    tree.update(streets=streets, floor=sha(floor), folded_route=FOLD, approaches=routes)
    tree["retired"].extend(dict(ids=e, use_original=False, replacements=[dict(route="folded")])
                           for e in STRAIGHT)
    files = {"placement.json": original["placement.json"], "floor.i16le": floor,
             "street-tree.json": dump(tree), "sections.json": dump(sections)}
    release["grid"].update(cells=len(points), holes=bank.COLUMNS*bank.ROWS-len(points))
    release.update(stairs_inventory=stairs_sums, stairs_release=sha(original["release.json"]),
                   floor=tree["floor"],
                   street_tree=sha(files["street-tree.json"]), sections=sha(files["sections.json"]),
                   measurements=measurements(tree, routes), south_connected_to_root=JOIN[3],
                   bank_limitations=limits(release["bank_limitations"], tree, legacy, approach))
    release["limitations"][3] = ("Five straight pairs retired. Folded order is separate from parents. "
                                 "No connection inferred across the north end of the south approach "
                                 "or between the seven v2 stair components and the bank.")
    files["release.json"] = dump(release)
    files["SHA256SUMS"] = stairs.checksums(files)
    return files


def forest(streets, roots):
    done = {}
    for key in streets:
        chain = set()
        k = int(key)
        while k not in done:
            require(k not in chain and str(k) in streets, "cycle or dangling parent")
            chain.add(k)
            parent = streets[str(k)][0]
            if parent is None:
                require(k in roots, "unexpected root")
                done[k] = k
                break
            k = parent
        done.update(dict.fromkeys(chain, done[k]))
    require(set(done.values()) == roots, "missing root")
    return done


def readback(files, original, legacy, approach):
    require(set(files) == set(stairs.FILES) and files["SHA256SUMS"] == stairs.checksums(files),
            "inventory")
    release = decode(files["release.json"])
    tree = decode(files["street-tree.json"])
    old = decode(original["street-tree.json"])
    base = decode(original["release.json"])
    require(release["street_tree"] == sha(files["street-tree.json"])
            and release["sections"] == sha(files["sections.json"])
            and release["floor"] == tree["floor"] == sha(files["floor.i16le"])
            and files["placement.json"] == original["placement.json"]
            and release["stairs_inventory"] == sha(original["SHA256SUMS"])
            and release["stairs_release"] == sha(original["release.json"]),
            "hash chain")
    for doc, before, changed in (
        (tree, old, {"bindings", "streets", "floor", "retired"}),
        (release, base, {"floor", "street_tree", "sections", "measurements", "limitations",
                         "bank_limitations", "grid"}),
    ):
        require(all(doc[k] == before[k] for k in before.keys()-changed)
                and all(doc[k] is v for k, v in stairs.FLAGS.items()), "inherited evidence")
    refs, routes = plan(old, legacy, approach)
    streets = tree["streets"]
    parents = links(streets)
    require(tree["folded_route"] == FOLD and tree["approaches"] == decode(dump(routes))
            and parents == links(old["streets"]) | set(pairwise(SOUTH+JOIN[:1])) | set(routes["island"])
            and not {stairs.edge(*e) for e in STRAIGHT} & {stairs.edge(*e) for e in parents}
            and tree["retired"][:-5] == old["retired"]
            and [r["ids"] for r in tree["retired"][-5:] if r["use_original"] is False]
            == list(map(list, STRAIGHT)), "route or parent mismatch")
    roots = {int(k) for k, v in old["streets"].items() if v[0] is None}
    ends = forest(streets, roots)
    require(len(roots) == release["components"] == 8
            and all(ends[k] == 522545 for k in refs), "bank connection")
    grid = np.frombuffer(files["floor.i16le"], "<i2")
    require(grid.size == bank.COLUMNS*bank.ROWS and len(streets) == release["grid"]["cells"] == 4346
            and release["grid"]["holes"] == grid.size-len(streets)
            and set(np.flatnonzero(grid != bank.MISSING)) == set(ends)
            and set(tree["bindings"]) == set(streets), "floor coverage")
    for key, (_, x, y, z) in streets.items():
        k = int(key)
        binding = tree["bindings"][key]
        require(position(k) == (x/10000, z/10000)
                and y == int(grid[k])*100 == round(binding["detail"]["y"]*100)*100, "grid cell")
        if key in old["streets"]:
            require(streets[key] == old["streets"][key] and binding == old["bindings"][key],
                    "changed inherited cell")
        if k in refs:
            for tier, expected in zip(TIERS, refs[k], strict=True):
                entry = binding[tier]
                require(abs(entry["y"]-expected) <= 1e-5 and entry["faces"]
                        and all(f["surface"] in FLOORS and abs(f["y"]-expected) <= 1e-5
                                for f in entry["faces"]), "face evidence")
    require(release["south_connected_to_root"] == 522545
            and release["measurements"] == measurements(tree, routes)
            and release["bank_limitations"] == limits(base["bank_limitations"], tree, legacy, approach),
            "measurements")
    sections = decode(files["sections.json"])
    validate_sweeps(sections["approaches"], tree["bindings"], routes)
    rows = sections["records"]
    require(len(rows) == 139 and sum(r["retired"] for r in rows) == 124
            and {tuple(r["ids"]) for r in rows if r.get("rebound")}
            == set(pairwise(SOUTH)) | {(k,) for k in ISLAND}
            and {tuple(r["ids"]) for r in rows if r.get("use_original") is False} == set(STRAIGHT)
            and [r["ids"] for r in sections["physical"]] == tree["physical"], "sections")
    for tier in TIERS:
        print(tier, release["measurements"][tier], "retired chords",
              Counter(r["old_coordinate_diagnostics"][tier]["chord"]["outcome"]
                      for r in rows if r["retired"]))
    print(release["bank_limitations"], files["SHA256SUMS"].decode(), sha(files["SHA256SUMS"]))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("crowns", type=bank.absolute_path)
    parser.add_argument("--bank", type=bank.absolute_path, required=True)
    parser.add_argument("--stairs", type=bank.absolute_path, required=True)
    parser.add_argument("--write", type=bank.absolute_path, metavar="OUTPUT")
    args = parser.parse_args(argv)
    context = inputs(args.crowns, bank.release_root(args.bank), bank.release_root(args.stairs))
    files = build(args.crowns, *context)
    readback(files, *context)
    if args.write:
        with bank.output_folder(args.write, [args.crowns, args.bank, args.stairs]) as fd:
            actual = stairs.publish(fd, files)
        require(files == actual, "disk mismatch")
        readback(actual, *context)


if __name__ == "__main__":
    main()

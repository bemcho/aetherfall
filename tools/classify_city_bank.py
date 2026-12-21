"""Private, read-only paired geometry audit. Pass crowns and optionally --write."""
import argparse
from collections import Counter, defaultdict
import csv
from io import BytesIO, StringIO
import os
from pathlib import Path
import stat
import struct

import numpy as np

import rebuild_city_bank as bank
from check_city_full_release import TIERS, decode, geometry, require

RELEASE = "174aff21ffd57885a19f47ebdbb9ca1cc1c6ece65fb1d34510c5c3d9c18f148e"
OUTPUT = bank.OUTPUT.with_name("city-bank-v4-classify-a21ec0bb")
HOLES = [444850, 444851, 445835, 445836, 449775, 450760, 450761]
IN = "in approach"
STEEP = "outside, still steep"
REVIEW = "outside, requires support review"
COUNTS = {IN: 155, STEEP: 211, REVIEW: 99}
EPS = 1e-8
FLOORS = {"island/Warm paving", "street-slopes-and-retaining-edges/Warm paving"} | {
    f"{module}/Houses | {stone}"
    for module in ("great-stair", "side-stairs", "south-flights")
    for stone in ("Travertine", "Sunlit limestone")
}


def rise(a, b):
    raw = abs(b - a)
    cm = abs(round(b * 100) - round(a * 100))
    return dict(raw_m=raw, rounded_cm=cm, raw_over=raw > .36, rounded_over=cm > 36)


def membership(source, approach, rows, released, holes):
    expected = {(int(k), v[0]) for k, v in source.items() if v[0] is not None
                and abs(round(v[2]/100) - round(source[str(v[0])][2]/100)) > 36}
    result = []
    for row in rows:
        a, b = int(row["child"]), int(row["parent"])
        require((a, b) in expected, "duplicate or unexpected directed edge")
        expected.remove((a, b))
        for key, prefix in ((a, ""), (b, "parent_")):
            xyz = [int(row[prefix + axis + "_01mm"]) for axis in ("east", "up", "south")]
            require(source[str(key)][1:] == xyz and xyz[::2] ==
                    [v*10000 for v in bank.position(key)], "street coordinates")
        require(int(row["delta_cm"]) == abs(round(source[str(a)][2]/100)
                                           - round(source[str(b)][2]/100)), "source rise")
        status = STEEP if max(int(row[t+"_new_cm"]) for t in TIERS) > 36 else REVIEW
        if str(a) in approach and str(b) in approach:
            status = IN
        require(status == row["status"], "status")
        if status != IN:
            require(str(a) not in released or released[str(a)][0] != b, "released edge")
            result.append((status, [a, b], source))
    require(not expected and Counter(r["status"] for r in rows) == COUNTS, "coverage")
    require(holes == HOLES == sorted(map(int, approach.keys()-released.keys())), "hole IDs")
    return result + [("hole", [key], approach) for key in holes]


def sources(root):
    verified = bank.inputs(root)
    files, points = bank.build(root, verified)
    bank.readback(files, points)
    require(bank.sha(files["SHA256SUMS"]) == RELEASE, "release pin")
    for name, raw in files.items():
        require(bank.checked(bank.OUTPUT / name, bank.sha(raw)) == raw, "release mismatch")
    placement, resolver, lists = verified

    def get(study, name):
        return bank.checked(root / study / name, lists[study][name])

    source = decode(get(bank.NAV, "city/" + bank.TREE))["streets"]
    approach = decode(get(bank.GEO, "approach-tree.json"))["streets"]
    rows = list(csv.DictReader(StringIO(get(bank.GEO, "links.csv").decode())))
    limits = decode(files["release.json"])["limitations"]
    require(limits["geometry_steep_review"] == COUNTS, "release counts")
    jobs = membership(source, approach, rows, decode(files["street-tree.json"])["streets"],
                      limits["unverified_approach_ids"])
    archive = defaultdict(dict)
    for tier in TIERS:
        with np.load(BytesIO(get(bank.GEO, tier+".npz")), allow_pickle=False) as data:
            heights, names, ids = data["height"], data["names"], data["ids"]
            for row in rows:
                a, b = int(row["child"]), int(row["parent"])
                require(rise(float(heights.flat[a]), float(heights.flat[b]))["rounded_cm"]
                        == int(row[tier+"_new_cm"]), "stale archived rise")
            for _, keys, _ in jobs:
                for key in keys:
                    archive[key][tier] = dict(y=float(heights.flat[key]),
                                              surface=str(names[ids.flat[key]]))
    return jobs, archive, decode(placement)["parts"], resolver["modules"]


def triangles(raw, part, tier):
    size = struct.unpack_from("<I", raw, 12)[0]
    doc = decode(raw[20:20+size])
    geometry(doc, part[tier])
    require(sorted(n["mesh"] for n in doc["nodes"]) == list(range(len(doc["meshes"]))),
            "mesh instances")

    def array(i, kind):
        a = doc["accessors"][i]
        v = doc["bufferViews"][a["bufferView"]]
        dtype = {5126: "<f4"} if kind == "VEC3" else {5121: "u1", 5123: "<u2", 5125: "<u4"}
        require(a["type"] == kind and "sparse" not in a and "byteStride" not in v
                and v["buffer"] == 0, "accessor layout")
        offset = 28 + size + v.get("byteOffset", 0) + a.get("byteOffset", 0)
        return np.frombuffer(raw, dtype[a["componentType"]],
                             a["count"] * (3 if kind == "VEC3" else 1), offset)

    for mesh in doc["meshes"]:
        for p in mesh["primitives"]:
            require(p.get("mode", 4) == 4, "non-triangle")
            vertices = array(p["attributes"]["POSITION"], "VEC3").reshape(-1, 3)
            faces = array(p["indices"], "SCALAR").reshape(-1, 3)
            surface = part["id"] + "/" + doc["materials"][p["material"]]["name"]
            yield surface, vertices[faces] + np.asarray(part["translation"], dtype=float)


def vertical(tri, x, z):
    """Slice the three edges of a plan-degenerate triangle at the probe."""
    ys = []
    for i, (u, y, v) in enumerate(tri):
        dx, dy, dz = tri[i-1] - tri[i]
        length = dx*dx + dz*dz
        t = ((x-u)*dx + (z-v)*dz)/length if length else 0
        if -EPS <= t <= 1+EPS and max(abs(u+t*dx-x), abs(v+t*dz-z)) <= EPS:
            ys.append(float(y+t*dy))
    if ys:
        return min(ys), max(ys)


def cast(points, tri, surface, hits):
    """Partition probes by plan coordinate and prune only disjoint face bounds."""
    low = tri.min(axis=1) - EPS
    high = tri.max(axis=1) + EPS

    def visit(ps, ids):
        for axis in (0, 1):
            col = axis*2
            ids = ids[(low[ids, col] <= ps[:, axis].max()) &
                      (high[ids, col] >= ps[:, axis].min())]
            if not len(ids):
                return
        if len(ps) > 1:
            axis = np.ptp(ps, axis=0).argmax()
            mid = (ps[:, axis].min()+ps[:, axis].max())/2
            mask = ps[:, axis] <= mid
            visit(ps[mask], ids)
            visit(ps[~mask], ids)
            return
        x, z = ps[0]
        faces = tri[ids]
        a = faces[:, 0]
        u, v = faces[:, 1]-a, faces[:, 2]-a
        normal = np.cross(u, v)
        det = -normal[:, 1]
        for face in faces[abs(det) <= 1e-12]:
            span = vertical(face, x, z)
            if span:
                hits[x, z].add((*span, surface, "vertical"))
        valid = abs(det) > 1e-12
        dx, dz = x-a[:, 0], z-a[:, 2]
        divisor = np.where(valid, det, 1)
        s = (dx*v[:, 2]-dz*v[:, 0])/divisor
        t = (dz*u[:, 0]-dx*u[:, 2])/divisor
        for i in np.flatnonzero(valid & (s >= -EPS) & (t >= -EPS) & (s+t <= 1+EPS)):
            y = float(a[i, 1]+s[i]*u[i, 1]+t[i]*v[i, 1])
            side = "up" if det[i] < 0 else "down"
            hits[x, z].add((y, y, surface, side))

    visit(points, np.arange(len(tri)))


def probes(keys, streets):
    ends = [streets[str(k)][1:] for k in keys]
    for i in range(17 if len(keys) == 2 else 1):
        x, y, z = [(a*(16-i)+b*i)/160000 for a, b in zip(ends[0], ends[-1])]
        yield (x, z), y


def measure(root, points, parts, modules):
    hits = {}
    for tier in TIERS:
        rays = defaultdict(set)
        for part in parts:
            entry = part[tier]
            raw = bank.checked(root / modules[entry["file"][3:]], entry["sha256"])
            for surface, tri in triangles(raw, part, tier):
                cast(points, tri, surface, rays)
        for p in map(tuple, points):
            hits[tier, p] = sorted(rays[p])
    return hits


def candidate(hits, ref, y, surface):
    roof = min((a-y for a, _, _, side in hits if side != "vertical" and a > y+EPS),
               default=None)
    walls = [(a, b, m) for a, b, m, side in hits
             if side == "vertical" and b >= y-EPS and a < y+2.2]
    issue = None
    if walls:
        issue = "vertical contact"
    elif roof is not None and roof < 2.2:
        issue = "low overhead"
    return dict(y=y, surface=surface, residual_m=y-ref, overhead_m=roof,
                walls=walls, issue=issue)


def observe(hits, ref):
    options = [candidate(hits, ref, a, m) for a, _, m, side in hits
               if side == "up" and m in FLOORS and abs(a-ref) <= .30]
    result = dict(hits=hits, candidates=options, y=None, overhead_m=None)
    if not options:
        return dict(result, issue="unmatched layer" if hits else "no data")
    best = min(options, key=lambda o: abs(o["residual_m"]))
    if any(abs(o["y"]-best["y"]) > EPS or o["surface"] != best["surface"] for o in options):
        return dict(result, issue="ambiguous layer")
    return dict(result, **best)


def profile(samples, tier):
    ys = [s[tier]["y"] for s in samples]
    ends = None
    if len(ys) > 1 and None not in (ys[0], ys[-1]):
        ends = rise(ys[0], ys[-1])
    steps = [rise(a, b) for a, b in zip(ys, ys[1:]) if None not in (a, b)]
    alternatives = []
    if len(ys) > 1 and ends is None:
        alternatives = [dict(child_y=a["y"], parent_y=b["y"], **rise(a["y"], b["y"]))
                        for a in samples[0][tier]["candidates"]
                        for b in samples[-1][tier]["candidates"]]
    return dict(endpoints=ends, alternatives=alternatives, measured_intervals=len(steps),
                max_raw_m=max((s["raw_m"] for s in steps), default=None),
                max_rounded_cm=max((s["rounded_cm"] for s in steps), default=None))


def decision(samples, profiles):
    issues = sorted({s[t]["issue"] for s in samples for t in TIERS if s[t]["issue"]})
    for sample in samples:
        a, b = (sample[t] for t in TIERS)
        if None not in (a["y"], b["y"]):
            if sample["tier_delta_m"] > .12 or a["surface"] != b["surface"]:
                issues.append("tier disagreement")
                break
    steep = [t for t, p in profiles.items() if p["endpoints"] and
             (p["endpoints"]["raw_over"] or p["endpoints"]["rounded_over"])]
    if len(steep) == 2 and all(samples[i]["tier_delta_m"] <= .12 and
                              samples[i]["detail"]["surface"] == samples[i]["distance"]["surface"]
                              for i in (0, -1)):
        return "3d_assets", "endpoint rise", "Lengthen or reroute the flight and resurvey.", issues
    if steep:
        issues.append("unconfirmed endpoint rise")
    if any((p["max_raw_m"] or 0) > .36 or (p["max_rounded_cm"] or 0) > 36
           for p in profiles.values()):
        issues.append("interior rise")
    if issues:
        actions = {
            "no data": "Check mesh coverage and repeat the missing rays.",
            "unmatched layer": "Trace the archived route against the nearest stone cross-section.",
            "ambiguous layer": "Resolve overlapping tread heights from adjacent cross-sections.",
            "vertical contact": "Inspect riser or wall contact with offset rays.",
            "low overhead": "Separate trim from overhead obstructions in a cross-section.",
            "tier disagreement": "Reconcile material and height differences across tiers.",
            "unconfirmed endpoint rise": "Resolve both endpoints before assigning a stair repair.",
            "interior rise": "Resample the excessive interior step at finer spacing.",
        }
        return "offline", "unresolved", " ".join(actions[i] for i in issues), issues
    return ("offline", "supported on recheck",
            "Review sampled support for a separate floor and swept-clearance audit.", [])


def classify(job, archive, hits):
    status, keys, streets = job
    samples = []
    modules = set()
    for p, ref in probes(keys, streets):
        sample = dict(xz=p, reference_y=ref, tier_delta_m=None)
        for tier in TIERS:
            obs = sample[tier] = observe(hits[tier, p], ref)
            modules.update(m.split("/")[0] for a, b, m, _ in obs["hits"]
                           if b >= ref-.30 and a <= ref+2.5)
        a, b = (sample[t]["y"] for t in TIERS)
        if None not in (a, b):
            sample["tier_delta_m"] = abs(a-b)
        samples.append(sample)
    profiles = {t: profile(samples, t) for t in TIERS}
    group, reason, action, issues = decision(samples, profiles)
    endpoints = []
    for key, sample in zip(keys, (samples[0], samples[-1])):
        old = {}
        for tier in TIERS:
            current = sample[tier]
            prior = archive[key][tier]
            modules.add(prior["surface"].split("/")[0])
            old[tier] = dict(prior, selected_minus_archive_m=None if current["y"] is None
                             else current["y"]-prior["y"],
                             same_material=current.get("surface") == prior["surface"])
        endpoints.append(dict(id=key, xyz_01mm=streets[str(key)][1:], archived=old))
    archived_rises = {t: rise(*(archive[k][t]["y"] for k in keys))
                      for t in TIERS} if len(keys) == 2 else {}
    return dict(ids=keys, status=status, endpoints=endpoints, modules=sorted(modules),
                archived_rises=archived_rises,
                group=group, reason=reason, issues=issues, action=action,
                profiles=profiles, samples=samples)


def summary(records):
    groups = defaultdict(Counter)
    for r in records:
        counts = groups[r["group"] + " / " + r["reason"]]
        counts["total"] += 1
        counts[r["status"]] += 1
        counts.update("issue "+i for i in r["issues"])
        counts.update("module "+m for m in r["modules"])
    return groups


def audit(root):
    jobs, archive, parts, modules = sources(root)
    points = np.array(sorted({p for _, keys, s in jobs for p, _ in probes(keys, s)}))
    hits = measure(root, points, parts, modules)
    records = [classify(job, archive, hits) for job in jobs]
    report = dict(release=RELEASE, placement=bank.PLACEMENT, pins=bank.LISTS,
                  records=records, summary=summary(records), candidate_surfaces=sorted(FLOORS),
                  method="Directed child to parent, or single approach ID. Metres east/up/south. "
                  "Reference interpolates source street or approach height. Archived tier tops "
                  "are context only. Hits are [low Y, high Y, module/material, orientation]. "
                  "Unique upward stone or paving within 0.30 m, tier agreement within 0.12 m, "
                  "2.2 m headroom, vertical contact flagged. Null overhead means no higher "
                  "nonvertical hit on selected layer or no selection. Compare raw 0.36 m and "
                  "36 cm after rounding each height separately. Paired excessive endpoint rise "
                  "takes priority over secondary issues. Module and issue counts overlap. "
                  "Point probes every 1/16 m only. No swept clearance, runtime safety, floor "
                  "or connectivity inference. No changes.")
    return bank.dump(report), jobs


def readback(raw, jobs):
    data = decode(raw)
    records = data["records"]
    require(len(records) == len(jobs) == 317 and data["summary"] == summary(records), "totals")
    for record, (status, keys, streets) in zip(records, jobs):
        require(record["ids"] == keys and record["status"] == status, "identity")
        samples = record["samples"]
        require(len(samples) == (17 if len(keys) == 2 else 1), "sample count")
        for sample, (p, ref) in zip(samples, probes(keys, streets)):
            require(tuple(sample["xz"]) == p and sample["reference_y"] == ref, "sample location")
            for tier in TIERS:
                require(bank.dump(observe(sample[tier]["hits"], ref)) == bank.dump(sample[tier]),
                        "sample evidence")
            a, b = (sample[t]["y"] for t in TIERS)
            delta = None if None in (a, b) else abs(a-b)
            require(sample["tier_delta_m"] == delta, "tier delta")
        profiles = {t: profile(samples, t) for t in TIERS}
        require(profiles == record["profiles"] and decision(samples, profiles) ==
                tuple(record[k] for k in ("group", "reason", "action", "issues")), "classification")
    return data["summary"]


def publish(path, raw):
    checksum = (bank.sha(raw)+"  classification.json\n").encode()
    with bank.directory(path) as fd:
        info = os.fstat(fd)
        require(info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == 0o700, "private directory")
        for name in os.listdir(fd):
            mode = os.stat(name, dir_fd=fd, follow_symlinks=False).st_mode
            require(name in {".agents", ".aws", ".codex", ".git"} and stat.S_ISDIR(mode)
                    and not mode & 0o222, "nonempty destination")
        for name, payload in (("classification.json", raw), ("SHA256SUMS", checksum)):
            flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
            with os.fdopen(os.open(name, flags, 0o600, dir_fd=fd), "wb") as stream:
                require(stream.write(payload) == len(payload), "partial publication")
                stream.flush()
                os.fsync(stream.fileno())
        os.fsync(fd)
        actual = bank.read_at(fd, "classification.json")
        require(actual == raw and bank.read_at(fd, "SHA256SUMS") == checksum, "disk mismatch")
        return actual


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("crowns", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    raw, jobs = audit(args.crowns)
    totals = readback(raw, jobs)
    if args.write:
        totals = readback(publish(OUTPUT, raw), jobs)
    print(bank.dump(totals).decode(), bank.sha(raw))


if __name__ == "__main__":
    main()

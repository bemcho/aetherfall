"""Private offline sections and continuous contacts. Pass crowns, optionally --write."""
import argparse
from collections import Counter
from itertools import combinations
import os
from pathlib import Path
import stat

import numpy as np

import classify_city_bank as prior
import rebuild_city_bank as bank
from check_city_full_release import TIERS, decode, require

OUTPUT = prior.OUTPUT.with_name("city-bank-v4-sections-a21ec0bb")
CLASSIFICATION = "a2f9b6ca6f666734479b3e861220ac7ee21f1b333bdaf9ff63b868b67dab835a"
SUMS = "0778038dcd90f47fcca1e47535f4b1d44dc652f345af285fdbdf65d990f95466"
STALE = "stale once stairs-4f018c1a-v1 is accepted"
R, H, STEP, EPS = .35, 2.20, .36, 1e-8
ABOVE_STEP = float(np.nextafter(STEP, np.inf))


def stale(modules):
    return STALE if {"great-stair", "side-stairs"}.intersection(modules) else None


def load(root):
    require(bank.inventory(prior.OUTPUT, SUMS) == {"classification.json": CLASSIFICATION},
            "classification inventory")
    raw = bank.checked(prior.OUTPUT / "classification.json", CLASSIFICATION)
    jobs, archive, parts, modules = prior.sources(root)
    prior.readback(raw, jobs)
    data = decode(raw)
    require(data["pins"] == bank.LISTS and data["release"] == prior.RELEASE and
            data["placement"] == bank.PLACEMENT, "source pins")
    rows = []
    for row, job in zip(data["records"], jobs):
        for end, key in zip(row["endpoints"], job[1], strict=True):
            require(end["id"] == key and end["xyz_01mm"] == job[2][str(key)][1:], "endpoint")
            for t in TIERS:
                require(all(end["archived"][t][k] == v for k, v in archive[key][t].items()),
                        "archive")
        if row["group"] == "offline":
            rows.append(row)
    require(len(rows) == len({tuple(r["ids"]) for r in rows}) == 139, "offline membership")
    require(Counter((r["reason"], len(r["ids"])) for r in rows) ==
            {("unresolved", 2): 112, ("supported on recheck", 2): 20,
             ("supported on recheck", 1): 7}, "groups")
    require(Counter(i for r in rows for i in r["issues"]) ==
            {"ambiguous layer": 72, "unmatched layer": 11, "low overhead": 47,
             "vertical contact": 10}, "overlaps")
    return rows, parts, modules


def nearby(root, parts, modules, tier, rows):
    """Prune by expanded bounds only. Include archived tops even far above the street."""
    boxes = []
    for row in rows:
        points = np.array([e["xyz_01mm"] for e in row["endpoints"]])/10000
        ys = [e["archived"][tier]["y"] for e in row["endpoints"]]
        lo, hi = points.min(0)-R-EPS, points.max(0)+R+EPS
        lo[1] = min(lo[1], *ys)-1
        hi[1] = max(hi[1], *ys)+H+1
        boxes.append((lo, hi))
    result = [[] for _ in rows]
    for part in parts:
        entry = part[tier]
        raw = bank.checked(root / modules[entry["file"][3:]], entry["sha256"])
        for surface, faces in prior.triangles(raw, part, tier):
            low, high = faces.min(1), faces.max(1)
            lower, upper = low.min(0), high.max(0)
            for out, (lo, hi) in zip(result, boxes):
                if (upper < lo).any() or (lower > hi).any():
                    continue
                ids = np.flatnonzero(((high >= lo) & (low <= hi)).all(1))
                for i in ids:
                    a, b, c = faces[i]
                    y = np.cross(b-a, c-a)[1]
                    side = "vertical" if abs(y) <= 1e-12 else "up" if y > 0 else "down"
                    out.append((surface, side, faces[i]))
    return result


def radial_distance(points):
    """Distance to convex projection in XZ, including line and point degeneracies."""
    points = sorted(set((float(p[0]), float(p[2])) for p in points))
    if len(points) == 1:
        return float(np.hypot(*points[0]))

    def chain(seq):
        hull = []
        for x, z in seq:
            while len(hull) >= 2:
                (a, b), (c, d) = hull[-2:]
                if (c-a)*(z-b) > (d-b)*(x-a):
                    break
                hull.pop()
            hull.append((x, z))
        return hull[:-1]

    hull = chain(points) + chain(reversed(points))
    inside = len(hull) >= 3
    best = float("inf")
    for (x, z), (a, b) in zip(hull, hull[1:]+hull[:1]):
        inside &= x*b-z*a >= 0
        dx, dz = a-x, b-z
        t = min(1, max(0, -(x*dx+z*dz)/(dx*dx+dz*dz)))
        best = min(best, float(np.hypot(x+t*dx, z+t*dz)))
    return 0. if inside else best


def distance(vertices, bottom):
    # The relative prism is conv(triangle-start, triangle-end). Clip to
    # the height slab before projection. All vertex pairs include every edge.
    points = [p for p in vertices if bottom <= p[1] <= H+EPS]
    for a, b in combinations(vertices, 2):
        for y in (bottom, H+EPS):
            if min(a[1], b[1]) < y < max(a[1], b[1]):
                points.append(a+(b-a)*((y-a[1])/(b[1]-a[1])))
    return radial_distance(points) if points else float("inf")


def summary(contacts):
    counts = Counter(c["kind"] for c in contacts)
    floor = any(c["kind"] == "support" and c["side"] == "up"
                and c["surface"] in prior.FLOORS for c in contacts)
    outcome = ("obstruction" if counts["obstruction"] else
               "support band only" if contacts else "no contact")
    return dict(outcome=outcome, support_contacts=counts["support"],
                obstruction_contacts=counts["obstruction"], has_support_candidate=floor)


def sweep(faces, start, end):
    contacts = []
    for surface, side, tri in faces:
        prism = np.vstack((tri-start, tri-end))
        d = distance(prism, -EPS)
        if d > R+EPS:
            continue
        # Test the open lower boundary directly, before any height rounding.
        above = distance(prism, ABOVE_STEP)
        blocked = above <= R+EPS
        # Bracket the highest in-radius point within its classified band.
        lo, hi = (ABOVE_STEP, H+EPS) if blocked else (-EPS, STEP)
        for _ in range(16):
            mid = (lo+hi)/2
            if distance(prism, mid) <= R+EPS:
                lo = mid
            else:
                hi = mid
        contacts.append(dict(surface=surface, side=side, triangle=tri.tolist(),
                             kind="obstruction" if blocked else "support",
                             highest_relative_y_bounds_m=[lo, hi], radial_m=d,
                             obstruction_radial_m=above if blocked else None))
    return dict(start=start.tolist(), end=end.tolist(), contacts=contacts, **summary(contacts))


def cuts(faces, axis, station, left, right):
    """Exact triangle-plane sections in route coordinates, including coplanar faces."""
    result = []
    for surface, side, tri in faces:
        delta = tri[:, axis]-station
        if delta.min() > EPS or delta.max() < -EPS:
            continue
        points = [p for p, d in zip(tri, delta) if abs(d) <= EPS]
        for i, j in combinations(range(3), 2):
            if delta[i]*delta[j] < 0:
                points.append(tri[i]+(tri[j]-tri[i])*(delta[i]/(delta[i]-delta[j])))
        # Keep the full chord (or coplanar triangle) for measuring extent.
        xy = sorted(set((float(p[2-axis]), float(p[1])) for p in points))
        if xy and xy[0][0] <= right+EPS and xy[-1][0] >= left-EPS:
            result.append(dict(surface=surface, side=side, points=xy))
    return result


def spans(section, surface, y, x):
    # Merge touching horizontal chords at the candidate height, never bridge gaps.
    ranges = sorted((s["points"][0][0], s["points"][-1][0]) for s in section
                    if s["surface"] == surface and s["side"] == "up"
                    and all(abs(h-y) <= 1e-5 for _, h in s["points"]))
    merged = []
    for a, b in ranges:
        if merged and a <= merged[-1][1]+EPS:
            merged[-1][1] = max(b, merged[-1][1])
        else:
            merged.append([a, b])
    return next(([x-a, b-x] for a, b in merged if a-EPS <= x <= b+EPS), None)


def layers(sample, tier, along, across, x, archive_y):
    hits = sample[tier]["hits"]
    options = []
    for a, _, material, side in hits:
        if side != "up" or material not in prior.FLOORS:
            continue
        if abs(a-sample["reference_y"]) > .30 and abs(a-archive_y) > .30:
            continue
        width = spans(across, material, a, 0)
        length = spans(along, material, a, x)
        obstacles = []
        for low, high, name, orientation in hits:
            if high < a-EPS or low > a+H+EPS:
                continue
            if orientation != "vertical" and high <= a+EPS:
                continue
            kind = "wall or riser" if orientation == "vertical" else "possible obstruction"
            top = next((h for h, _, m, d in hits if m == name and d == "up" and h > low), None)
            bottom = max((h for h, _, m, d in hits if m == name and d == "down" and h < low),
                         default=None)
            thickness = None
            if orientation == "down" and top is not None:
                thickness = top-low
            elif orientation == "up" and bottom is not None:
                thickness = low-bottom
            if (thickness is not None and thickness <= .08
                    and name.endswith((" | Bronze", " | Brass", " | Lime"))):
                kind = "thin trim candidate, retained"
            obstacles.append(dict(surface=name, side=orientation, kind=kind,
                                  relative_y=[low-a, high-a],
                                  paired_thickness_m=thickness))
        options.append(dict(y=a, surface=material, street_delta=a-sample["reference_y"],
                            archive_delta=a-archive_y, across=width, along=length,
                            obstacles=obstacles))
    return options


def continuity(stations, step):
    """Retain every candidate on an end-to-end sequence, in both directions."""
    valid = []
    for i, options in enumerate(stations):
        valid.append({j for j, o in enumerate(options)
                      if o["across"] and min(o["across"]) >= R-EPS and o["along"]
                      and abs(o["street_delta"]) <= .30
                      and (i not in (0, len(stations)-1) or abs(o["archive_delta"]) <= .12)})
    for direction in (1, -1):
        for i in (range(1, len(valid)) if direction == 1 else range(len(valid)-2, -1, -1)):
            prev = i-direction
            for j in valid[i].copy():
                o = stations[i][j]
                if not any(abs(o["y"]-p["y"]) <= .36+EPS and
                           o["along"][direction < 0]+p["along"][direction > 0] >= step-EPS
                           for p in (stations[prev][k] for k in valid[prev])):
                    valid[i].remove(j)
    return [sorted(v) for v in valid]


def section(row, tier, faces):
    samples = row["samples"]
    origin, finish = (np.array(s["xz"]) for s in (samples[0], samples[-1]))
    length = float(np.linalg.norm(finish-origin))
    u, v = (finish-origin)/length
    local = []
    for m, side, tri in faces:
        x, z = (tri[:, ::2]-origin).T
        local.append((m, side, np.column_stack((u*x+v*z, tri[:, 1], u*z-v*x))))
    along = cuts(local, 2, 0, 0, length)
    start, end = [e["archived"][tier]["y"] for e in row["endpoints"]]
    stations = []
    for i, sample in enumerate(samples):
        x = i*length/16
        across = cuts(local, 0, x, -R, R)
        options = layers(sample, tier, along, across, x, start+(end-start)*i/16)
        stations.append(dict(x=x, transverse=across, layers=options))
    viable = continuity([s["layers"] for s in stations], length/16)
    reasons = set()
    for station, indices in zip(stations, viable):
        station["continuous"] = indices
        if not station["layers"]:
            reasons.add("missing stone near both references")
        if len(indices) > 1:
            reasons.add("competing continuous layers")
        for o in station["layers"]:
            if abs(o["street_delta"]) > .30:
                reasons.add("archive layer outside street tolerance")
            for contact in o["obstacles"]:
                reasons.add(contact["kind"])
    if not all(viable):
        outcome = "no continuous match"
        reasons.add("width, height, chord or endpoint test failed")
    elif any(len(v) > 1 for v in viable):
        outcome = "ambiguous"
    else:
        outcome = "unique sampled profile"
    if outcome == "unique sampled profile":
        selected = [s["layers"][s["continuous"][0]] for s in stations]
        peak = max(abs(a["y"]-b["y"]) for a, b in zip(selected, selected[1:]))
        rise = prior.rise(selected[0]["y"], selected[-1]["y"])
        if rise["raw_over"] or rise["rounded_over"]:
            reasons.add("excessive endpoint rise")
    else:
        peak = rise = None
    return dict(outcome=outcome, endpoint_rise=rise, max_step_m=peak, reasons=sorted(reasons), longitudinal=along, stations=stations)


def inspect(row, tier, faces):
    if row["reason"] == "unresolved":
        return section(row, tier, faces)
    paths = {}
    for key in ("street", "sampled"):
        points = [np.array([s["xz"][0], s["reference_y"] if key == "street" else s[tier]["y"],
                            s["xz"][1]]) for s in row["samples"]]
        segments = list(zip(points, points[1:])) or [(points[0], points[0])]
        paths[key] = [sweep(faces, a, b) for a, b in segments]
    return dict(paths=paths, outcome={k: dict(Counter(s["outcome"] for s in segments))
                                     for k, segments in paths.items()})


def surfaces(result):
    if "paths" in result:
        return {c["surface"] for segments in result["paths"].values()
                for s in segments for c in s["contacts"]}
    return {c["surface"] for cuts_at in [result["longitudinal"]]+[
        s["transverse"] for s in result["stations"]] for c in cuts_at}


METHOD = """Offline geometry only. No links, floor changes, connectivity or runtime safety inference.
Metres east/up/south. Prior evidence retained. Longitudinal distance starts at child,
transverse positive toward (-south,east) of unit direction. Full intersecting chords
(position, world Y), including verticals and coplanar polygons, in a local height window
covering street and archive plus 1 m below and 3.2 m above. 17 transverse cuts.
Layer spans give negative/positive reach of contiguous flat stone within 0.01 mm.
Continuous lists index layers spanning +/-0.35 across, within 0.30 of street,
anchored within 0.12 of archived tier heights at ends, touching longitudinal
coverage and <=0.36 rise between samples. Interior archive delta uses linear grade.
A unique profile does not dismiss any contacts. Thin trim is a plausible same-material
metal/lime down-up pair <=0.08 thick, not proof of object identity or free space.
All other intrusions retained. Sections cannot certify between-cut width or solids.
Sweeps use closed upright cylinders along both street and prior sampled linear pieces,
stationary at single IDs. Relative triangle prism clipped to base/head then projected
to XZ gives minimum radial distance. EPS expands radius, base and head only.
Each triangle per segment counts once by highest contact relative to moving feet.
Support band extends through 0.36 m inclusive. Any contact above it through 2.20 m
is an obstruction, including trim, slopes and tangencies. Obstruction radial distance
uses only that upper slab. Highest relative Y is bracketed by 16 bisections within
the classified band (under 0.029 mm). Support counts describe height only. Only
upward known floor faces confined to that band are support candidates. Low walls,
trim and other non-floor contacts remain evidence. Neither a candidate nor absence
of obstruction establishes continuous support or walkability.
Surface tests cannot rule out containment, missing support or tier differences."""


def audit(root):
    rows, parts, modules = load(root)
    records = [dict(prior=r, tiers={}) for r in rows]
    for tier in TIERS:
        for record, faces in zip(records, nearby(root, parts, modules, tier, rows), strict=True):
            record["tiers"][tier] = inspect(record["prior"], tier, faces)
    for record in records:
        names = set(record["prior"]["modules"])
        for result in record["tiers"].values():
            names.update(m.split("/")[0] for m in surfaces(result))
        if record["prior"]["reason"] == "unresolved":
            differences = []
            for a, b in zip(*(record["tiers"][t]["stations"] for t in TIERS)):
                if len(a["continuous"]) != 1 or len(b["continuous"]) != 1:
                    differences.append("uncertain layer")
                    continue
                x, y = (s["layers"][s["continuous"][0]] for s in (a, b))
                differences.append(dict(delta_m=abs(x["y"]-y["y"]),
                                        same_surface=x["surface"] == y["surface"]))
            record["tier_comparison"] = differences
        record.update(modules=sorted(names), stale=stale(names))
    return bank.dump(dict(classification=CLASSIFICATION, checksums=SUMS, release=prior.RELEASE,
                          pins=bank.LISTS, placement=bank.PLACEMENT, method=METHOD,
                          radius_m=R, height_m=H, support_allowance_m=STEP, epsilon_m=EPS, records=records)), rows


def readback(raw, rows):
    data = decode(raw)
    require((data["radius_m"], data["height_m"], data["support_allowance_m"],
             data["epsilon_m"], data["method"]) == (R, H, STEP, EPS, METHOD), "sweep method")
    records = data["records"]
    require([r["prior"] for r in records] == rows, "record identity")
    totals = Counter()
    for record in records:
        row = record["prior"]
        names = set(row["modules"])
        for tier in TIERS:
            result = record["tiers"][tier]
            names.update(s.split("/")[0] for s in surfaces(result))
            if row["reason"] == "unresolved":
                require(len(result["stations"]) == 17, "sections")
                totals[tier+" "+result["outcome"]] += 1
            else:
                for key in ("street", "sampled"):
                    segments = result["paths"][key]
                    require(len(segments) == (16 if len(row["ids"]) == 2 else 1), "path")
                    for i, seg in enumerate(segments):
                        for label, s in (("start", row["samples"][i]), ("end", row["samples"][
                                min(i+1, len(row["samples"])-1)])):
                            y = s["reference_y"] if key == "street" else s[tier]["y"]
                            require(seg[label] == [s["xz"][0], y, s["xz"][1]], "sweep grade")
                        for c in seg["contacts"]:
                            lo, hi = c["highest_relative_y_bounds_m"]
                            require(-EPS <= lo <= hi <= H+EPS and hi-lo < .000029
                                    and 0 <= c["radial_m"] <= R+EPS, "contact bounds")
                            radial = c["obstruction_radial_m"]
                            if c["kind"] == "support":
                                require(hi <= STEP and radial is None, "support band")
                            else:
                                require(c["kind"] == "obstruction" and lo > STEP
                                        and 0 <= radial <= R+EPS, "obstruction band")
                        require(summary(seg["contacts"]).items() <= seg.items(), "contact split")
                    require(result["outcome"][key] == Counter(s["outcome"] for s in segments),
                            "path outcomes")
                    prefix = f"{tier} {key} {row['status']} "
                    for kind in ("support", "obstruction"):
                        totals[prefix+kind+" contacts"] += sum(s[kind+"_contacts"] for s in segments)
                    totals[prefix+"records with obstruction"] += int(
                        any(s["obstruction_contacts"] for s in segments))
                    totals[prefix+"segments without support candidate"] += sum(
                        not s["has_support_candidate"] for s in segments)
        require(record["modules"] == sorted(names) and record["stale"] == stale(names), "stale")
        totals["stale"] += int(bool(record["stale"]))
    return totals


def publish(path, raw):
    checksum = (bank.sha(raw)+"  sections.json\n").encode()
    with bank.directory(path) as fd:
        info = os.fstat(fd)
        require(info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == 0o700, "private directory")
        for name in os.listdir(fd):
            mode = os.stat(name, dir_fd=fd, follow_symlinks=False).st_mode
            require(name in {".agents", ".aws", ".codex", ".git"} and stat.S_ISDIR(mode)
                    and not mode & 0o222, "nonempty destination")
        for name, payload in (("sections.json", raw), ("SHA256SUMS", checksum)):
            flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW
            with os.fdopen(os.open(name, flags, 0o600, dir_fd=fd), "wb") as stream:
                require(stream.write(payload) == len(payload), "short write")
                stream.flush()
                os.fsync(stream.fileno())
        os.fsync(fd)
        actual = bank.read_at(fd, "sections.json")
        require(actual == raw and bank.read_at(fd, "SHA256SUMS") == checksum, "disk mismatch")
        return actual


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("crowns", type=Path)
    parser.add_argument("--write", action="store_true")
    args = parser.parse_args()
    payload, source = audit(args.crowns)
    counts = readback(payload, source)
    print(len(payload), bank.sha(payload), counts, flush=True)
    if args.write:
        require(readback(publish(OUTPUT, payload), source) == counts, "readback")

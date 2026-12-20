"""Read-only canal substitution check. Run with CITY_DIR ASSEMBLY_JSON.

Contract for a release-relative proposal (not a runtime manifest):
parent_sha256 identifies the exact parts.json, whose core pins placement.json.
replace lists the three old IDs once each. detail and distance are full ID maps
minus those three, plus island and rc-70-quays. Detail water is a separate
top-level water row, distance water lives in distance under "water".
Every row has file, sha256 and translation in placement coordinates. Inherited
rows repeat the frozen placement-relative file, digest and translation, using
the installed bytes. Replacements use distinct assembly-local GLB basenames
at the origin. Detail bytes must match the study reviewed for this check.
Distance bytes require their own declared digests. No replacement may reuse
any frozen or other replacement bytes. Row annotations are ignored.

Exit 0 means these identities and files agree. Exit 1 blocks release. This
doesn't inspect mesh topology, validate new bounds or certify distance art.
"""

import argparse
import hashlib
import json
from pathlib import Path
import re

# home/art/city/files.rs at ca566bd6
REGISTER = "release-51e4bd78/parts.json"
PLACEMENT = "threshold/placement.json"
REGISTER_SHA = "a7517b233db4577be3f9af35bc6bebd793f792250412a98428e8e8643d600e68"
PLACEMENT_SHA = "51e4bd7815ca056a58159a32fd597850a29e6a9fdc678ca3416ee07ce239ff32"
RESERVOIR_SHA = "dcdf680e5ff93c4d3ad6765ce2acb910428c2b85a8897f683199e55a7435606f"
# water from home/art/surface/water.rs at 08a22767, companions from canal-flow.
DETAIL = {
    "water": "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58",
    "island": "3510c124d2fd30a9a29d6c68ee76db95682033e0e3e2bb6485bf8e40077b7f8b",
    "rc-70-quays": "4965ce0fbf73bbece7584d148dfa7882f57504160cd5992154824bb9eaad3fc1",
}
OLD = {"rc-22-canal-and-falls", "rc-70-bridge-section", "island"}


def unique(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key}")
        result[key] = value
    return result


def invalid_number(value):
    raise ValueError(f"invalid JSON number {value}")


def read(path, pin=None):
    raw = path.read_bytes()
    if pin:
        actual = hashlib.sha256(raw).hexdigest()
        print(f"{path.name} sha256={actual}")
        if actual != pin:
            raise ValueError(f"{path.name} pin mismatch, expected {pin}")
    return json.loads(raw, object_pairs_hook=unique, parse_constant=invalid_number)


def index(document):
    rows = document["parts"]
    parts = unique((row["id"], row) for row in rows)
    if not OLD <= parts.keys():
        raise ValueError("incomplete frozen replacement set")
    return parts


def digest(path):
    if path.is_symlink() or not path.is_file() or not path.stat().st_size:
        raise ValueError(f"missing, empty or unsafe file {path}")
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def frozen(city):
    register = read(city / REGISTER, REGISTER_SHA)
    placement = read(city / PLACEMENT, PLACEMENT_SHA)
    if register["core"][PLACEMENT] != PLACEMENT_SHA:
        raise ValueError("register does not bind placement")
    parts, placed = index(register), index(placement)
    if parts.keys() != placed.keys():
        raise ValueError("register and placement IDs differ")
    hashes = {}
    for name, part in parts.items():
        for tier in ("detail", "distance"):
            entry = part[tier]
            location = placed[name][tier]
            # Only follow paths from the byte-pinned register.
            path = city / "threshold" / entry["file"]
            if (
                entry["file"] != location["file"]
                or entry["bytes"] != location["bytes"]
                or not path.resolve().is_relative_to(city.resolve())
                or digest(path) != entry["sha256"]
                or path.stat().st_size != entry["bytes"]
            ):
                raise ValueError(f"frozen {tier} {name} file or placement mismatch")
            hashes[entry["sha256"]] = f"{tier} {name}"
    return parts, placed, hashes


def matches_position(row, expected):
    xyz = row["translation"]
    return xyz == expected and all(type(n) in (float, int) for n in xyz)


def replacement(folder, tier, name, row, hashes, errors):
    label = f"{tier} {name}"
    file = row["file"]
    if not re.fullmatch(r"[A-Za-z0-9_-]+\.glb", file):
        raise ValueError(f"unsafe replacement file for {label}")
    actual = digest(folder / file)
    print(f"{label} {file} actual sha256={actual}")
    if actual != row["sha256"]:
        errors.append(f"{label} declared digest mismatch")
    if tier == "detail" and actual != DETAIL[name]:
        errors.append(f"{label} expected {DETAIL[name]}")
    if not matches_position(row, [0, 0, 0]):
        errors.append(f"{label} must be at origin")
    if actual in hashes:
        errors.append(f"duplicate geometry: {label} repeats {hashes[actual]}")
    else:
        print(f"{label} bytes distinct from frozen and prior geometry")
    hashes[actual] = label


def check(city, assembly):
    parts, placed, hashes = frozen(city)
    print(f"verified {len(parts)} frozen parts in detail and distance")
    proposal = read(assembly)
    errors = []
    parent = proposal.get("parent_sha256")
    origin = " (west reservoir)" if parent == RESERVOIR_SHA else ""
    print(f"parent_sha256={parent}{origin}")
    if parent != REGISTER_SHA:
        errors.append(f"parent must be pinned register {REGISTER_SHA}")
    replace = proposal.get("replace")
    print(f"replace={replace}")
    if not isinstance(replace, list) or len(replace) != len(OLD) or set(replace) != OLD:
        errors.append(f"replace must list exactly {sorted(OLD)}")
    if proposal.keys() - {"parent_sha256", "replace", "detail", "distance", "water"}:
        errors.append("unexpected assembly fields")
    inherited = parts.keys() - OLD
    for tier in ("detail", "distance"):
        rows = proposal.get(tier)
        if not isinstance(rows, dict):
            errors.append(f"missing or invalid {tier} tier")
            rows = {}
        else:
            expected = inherited | DETAIL.keys()
            if tier == "detail":
                expected.remove("water")
            if expected - rows.keys():
                errors.append(f"{tier} missing {sorted(expected - rows.keys())}")
            extra = rows.keys() - expected
            if extra:
                errors.append(f"{tier} unexpected or duplicate geometry {sorted(extra)}")
            changed = []
            reauthored = 0
            moved = []
            for name in sorted(inherited & rows.keys()):
                row = rows[name]
                original = parts[name][tier]
                reauthored += row["sha256"] != original["sha256"]
                if any(row[key] != original[key] for key in ("file", "sha256")):
                    changed.append(name)
                if not matches_position(row, placed[name]["translation"]):
                    moved.append(name)
            if changed:
                errors.append(
                    f"{tier} changed {len(changed)} inherited files or paths, "
                    f"{reauthored} digests differ, first changed ID {changed[0]}"
                )
            if moved:
                errors.append(f"{tier} moved {moved}")
        for name in DETAIL:
            source = proposal if tier == "detail" and name == "water" else rows
            if name not in source:
                errors.append(f"missing {tier} {name}")
                continue
            replacement(assembly.parent, tier, name, source[name], hashes, errors)
    return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("city", type=Path)
    parser.add_argument("assembly", type=Path)
    args = parser.parse_args()
    try:
        errors = check(args.city, args.assembly)
    except (OSError, ValueError, KeyError, TypeError, AttributeError, RecursionError) as exc:
        errors = [f"invalid input: {exc}"]
    for error in errors:
        print(f"BLOCK: {error}")
    print("INCOMPATIBLE" if errors else "COMPATIBLE")
    return int(bool(errors))


if __name__ == "__main__":
    raise SystemExit(main())

"""Offline f09a4544 walk-grid audit. All paths are explicit, with no legacy fallback.

The release checker documents the crossing links but not the complete source
schema. The following are required declarations for this audit, exercised by
synthetic fixtures only. Missing declarations block verification.

* crossing.grid and routes declare rows, columns, origin [east, south] in
  metres and step_m (origin_east_south on the crossing grid). The routes
  geometry schema remains unverified. Both joins must match retained records.
* The tree declares streets and source_routes (SHA256 of routes JSON).
  routes.hashes.network is the SHA256 of the NPZ. Network provenance alone does
  not certify floor coverage. No independent full-floor pin is published
  in the repository, so only synthetic tests can currently pass.
* The candidate is a raw i16le centimetre table. Bank samples are additional
  constraints, never a replacement for absent source cells.
"""

import argparse
import hashlib
from io import BytesIO
from pathlib import Path
from zipfile import BadZipFile

import numpy as np

import check_city_full_release as release
from check_city_full_release import require
from rock_city_heights import MISSING, encode_heights


ROWS, COLUMNS = 761, 985
WEST, NORTH = -492, -380
BANK_COUNT = 1275
FULL_FLOOR_SHA256 = None


def field(obj, label, key):
    require(isinstance(obj, dict), f"{label} must be an object")
    require(key in obj, f"missing {label}.{key}")
    return obj[key]


def geometry(meta, label, origin):
    for key, expected in (("rows", ROWS), ("columns", COLUMNS),
                          (origin, [WEST, NORTH]), ("step_m", 1)):
        value = field(meta, label, key)
        require(value == expected and type(value) is type(expected)
                and (key != origin or all(type(v) is int for v in value)),
                f"{label}.{key} expected {expected}")


def cells(raw, label):
    require(len(raw) == ROWS * COLUMNS * 2, f"{label} wrong byte count")
    return np.frombuffer(raw, dtype="<i2").reshape(ROWS, COLUMNS)


def compare(label, actual, expected, required):
    missing = required & (actual == MISSING)
    extra = ~required & (actual != MISSING)
    wrong = required & ~missing & (actual != expected)
    for reason, mask in (("missing floor", missing), ("extra mask cells", extra),
                         ("cm mismatch", wrong)):
        if mask.any():
            row, col = divmod(int(mask.argmax()), COLUMNS)
            yield (f"{label} {reason}: {mask.sum()}, first at ({WEST + col}, "
                   f"{NORTH + row}) expected {expected[row, col]}, got {actual[row, col]}")


def valid_parent(value):
    return value is None or type(value) is int


def retained_joins(crossing, streets):
    joins = field(crossing, "crossing", "joins")
    require(isinstance(joins, list) and len(joins) == 2,
            "crossing.joins needs both distinct retained joins")
    keys = set()
    for index, join in enumerate(joins):
        label = f"crossing.joins[{index}]"
        street = field(join, label, "street")
        require(type(street) is int and str(street) in streets,
                f"{label}.street must be a retained integer ID")
        key = str(street)
        require(key not in keys, f"{label}.street duplicate ID {key}")
        keys.add(key)
        record = streets[key]
        require(isinstance(record, list) and len(record) == 4,
                f"tree.streets[{key}] expected parent and three coordinates")
        parent = field(join, label, "existing_parent")
        xyz = field(join, label, "existing_xyz_01mm")
        require(valid_parent(parent) and parent == record[0],
                f"{label}.existing_parent invalid or stale for street {key}")
        require(isinstance(xyz, list) and all(type(v) is int for v in xyz)
                and xyz == record[1:],
                f"{label}.existing_xyz_01mm invalid or stale for street {key}")
    return keys


def landmarks(tree, crossing, floor, bank):
    streets = field(tree, "tree", "streets")
    require(isinstance(streets, dict), "tree.streets must be an object")
    joins = retained_joins(crossing, streets)
    for key, record in streets.items():
        require(key.isascii() and key.isdecimal() and len(key) <= len(str(ROWS * COLUMNS)),
                f"tree.streets invalid cell ID {key}")
        require(isinstance(record, list) and len(record) == 4 and valid_parent(record[0]),
                f"tree.streets[{key}] expected integer or null parent and three coordinates")
        _, east, up, south = record
        row, col = divmod(int(key), COLUMNS)
        require(str(int(key)) == key and 0 <= row < ROWS
                and all(type(v) is int for v in (east, up, south))
                and (east, south) == ((WEST + col) * 10000, (NORTH + row) * 10000),
                f"retained cell {key} index/coordinate mismatch")
        label = "join" if key in joins else "retained"
        cm = round(up / 100)
        require(MISSING < cm <= 32767, f"{label} {key} invalid elevation")
        samples = [("floor", floor[row, col])]
        if key in joins:
            samples.append(("bank", bank[row, col]))
        for source, value in samples:
            if value == MISSING:
                yield f"{label} {key} missing {source} coverage"
            elif value != cm:
                yield f"{label} {key} {source} cm mismatch: expected {cm}, got {value}"

    # RawStreets::validate includes both edges of the six-metre stair.
    holes = floor[146-NORTH:341-NORTH, -WEST:7-WEST] == MISSING
    if holes.any():
        yield f"stair missing floor coverage: {holes.sum()} cells"
    for south, cm in ((146, 894), (340, 47)):
        if floor[south - NORTH, 3 - WEST] != cm:
            yield f"stair cm mismatch at (3, {south}), expected {cm}"


def audit(city, routes, network, candidate):
    def pinned(name):
        return release.read(city / name, release.PINS[name])

    crossing = release.decode(pinned(release.CROSSING))
    tree = release.decode(pinned(release.TREE))
    raw = pinned(release.GRID)
    grid = field(crossing, "crossing", "grid")
    geometry(grid, "crossing.grid", "origin_east_south")
    for key in ("placement_sha256", "street_tree"):
        field(crossing, "crossing", key)
    for key in ("file", "sha256"):
        field(grid, "crossing.grid", key)
    release.navigation({release.CROSSING: crossing, release.GRID: raw})
    bank = cells(raw, "bank")
    measured = bank != MISSING
    require(measured.sum() == BANK_COUNT, f"sparse bank overlay expected {BANK_COUNT} cells")

    metadata = release.decode(release.read(routes, field(tree, "tree", "source_routes")))
    geometry(metadata, "routes", "origin")
    hashes = field(metadata, "routes", "hashes")
    expected = field(hashes, "routes.hashes", "network")
    data = network.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    require(digest == expected, "routes.hashes.network SHA256 mismatch")
    if FULL_FLOOR_SHA256 != digest:
        yield "missing or stale floor pin: network is not a verified full floor source"
    with np.load(BytesIO(data), allow_pickle=False) as archive:
        for key in ("height", "direction"):
            require(key in archive.files, f"missing network.{key}")
        height = archive["height"]
        require(height.shape == bank.shape, "network dimensions mismatch")
        floor = cells(encode_heights(height, archive["direction"]), "network")
    actual = cells(candidate.read_bytes(), "candidate")
    yield from compare("candidate", actual, floor, floor != MISSING)
    yield from compare("bank", np.where(measured, floor, MISSING), bank, measured)
    yield from landmarks(tree, crossing, floor, bank)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("city", "routes", "network", "candidate"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    print(f"f09a4544 requires a sparse bank overlay ({BANK_COUNT} cells) and separate floor proof")
    print("Grid geometry schema unverified. Checking declared dimensions, origin and step only.")
    problems = []
    try:
        problems.extend(audit(**vars(args)))
    except (OSError, EOFError, ValueError, TypeError, KeyError, AttributeError,
            OverflowError, BadZipFile) as exc:
        problems.append(f"Missing or invalid walk-grid evidence: {exc}")
    if problems:
        parser.exit(1, "\n".join(problems) + f"\n{len(problems)} findings\n")
    print("Candidate, retained nodes, joins and stair match the declared inputs")


if __name__ == "__main__":
    main()

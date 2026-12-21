"""Offline f09a4544 walk-grid audit. All paths are explicit, with no legacy fallback.

The release checker documents the crossing links but not the complete source
schema. The following are required declarations for this audit, exercised by
synthetic fixtures only. Missing declarations block verification.

* crossing.grid and routes declare rows, columns, origin [east, south] in
  metres and step_m. crossing.joins lists two distinct retained cell IDs.
* The tree declares streets and source_routes (SHA256 of routes JSON).
  routes.network is the SHA256 of the NPZ. Network provenance alone does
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


def geometry(meta, label):
    for key, expected in (("rows", ROWS), ("columns", COLUMNS),
                          ("origin", [WEST, NORTH]), ("step_m", 1)):
        value = meta.get(key)
        require(value == expected and not isinstance(value, bool),
                f"{label} missing or wrong {key} (expected {expected})")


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


def landmarks(tree, crossing, floor, bank):
    streets = tree["streets"]
    joins = crossing["joins"]
    require(isinstance(streets, dict) and isinstance(joins, list)
            and len(joins) == 2 and joins[0] != joins[1]
            and all(key in streets for key in joins), "need both distinct retained joins")
    for key, (_, east, up, south) in streets.items():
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
    release.navigation({release.CROSSING: crossing, release.GRID: raw})
    geometry(crossing["grid"], "bank grid")
    bank = cells(raw, "bank")
    measured = bank != MISSING
    require(measured.sum() == BANK_COUNT, f"sparse bank overlay expected {BANK_COUNT} cells")

    metadata = release.decode(release.read(routes, tree["source_routes"]))
    geometry(metadata, "routes")
    data = network.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    require(digest == metadata["network"], "network SHA256 mismatch")
    with np.load(BytesIO(data), allow_pickle=False) as archive:
        height = archive["height"]
        require(height.shape == bank.shape, "network dimensions mismatch")
        floor = cells(encode_heights(height, archive["direction"]), "network")
    actual = cells(candidate.read_bytes(), "candidate")
    if FULL_FLOOR_SHA256 != digest:
        yield "missing or stale floor pin: network is not a verified full floor source"
    yield from compare("candidate", actual, floor, floor != MISSING)
    yield from compare("bank", np.where(measured, floor, MISSING), bank, measured)
    yield from landmarks(tree, crossing, floor, bank)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("city", "routes", "network", "candidate"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    print(f"f09a4544 requires a sparse bank overlay ({BANK_COUNT} cells) and separate floor proof")
    try:
        problems = list(audit(**vars(args)))
    except (OSError, EOFError, ValueError, TypeError, KeyError, AttributeError,
            OverflowError, BadZipFile) as exc:
        parser.exit(1, f"Missing or invalid walk-grid evidence: {exc}\n")
    if problems:
        parser.exit(1, "\n".join(problems[:20]) + f"\n{len(problems)} findings\n")
    print("Floor source, candidate mask and cm, retained nodes, both joins and stair verified")


if __name__ == "__main__":
    main()

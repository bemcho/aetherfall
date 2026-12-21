#!/usr/bin/env python3
"""Check a Home gardens release folder before the game reads it (veg-01).

Run: python3 -B tools/check_garden_layout.py <city dir>/gardens

This tool lets 3d_assets prove a release before it ships: it prints one summary line and exits 0,
or prints every problem it found and exits 1. The game reads the folder again
(crates/aetherfall/src/home/art/gardens/layout.rs). The tool is stricter on purpose: it also
refuses what the game never looks at, such as an unlisted file, the inside of a species GLB, a GLB
of no species, an inspection assembly, an omit that names a replacement, an extra tier or a
flowering module that nothing names.

SCHEMA
------
The folder is `<city dir>/gardens/`, beside the city release the plants were fitted to. Metres,
Y up, X east, Z south, relative to the city deck; the game applies the city altitude once, at the
city root. Tiers are `detail` and `distance`.

`SHA256SUMS`
    One `<64 lowercase hex>  <relative path>` line (sha256sum format; `*` before the path and a
    leading `./` are accepted) for every other file in the folder. Every listed file must exist
    and match; no file may be left out. Paths stay inside the folder.

`garden-layout.json`
    {
      "format": 1,
      "city": "<sha256 of the city release's register the plants were fitted to>",
      "tiers": ["detail", "distance"],
      "species": {"<species>": {"<tier>": {"radius": r, "base": b, "height": h}}},
      "counts": {"<tier>": {"<species>": n}},
      "plants": [{
        "id": "sky-0", "species": "cypress",
        "east": -105.5, "south": 282.5, "yaw": 5.27661,
        "height": 15.694, "radius": 2.308,
        "elevation": {"detail": 3.29, "distance": 3.28},
        "scale": {"detail": [16.41, 15.87], "distance": [18.07, 16.50]}
      }]
    }
    - `species`: every species of the release, with the bounds of its mesh in each tier as the
      study's assemblies.json gives them: `radius` the largest horizontal distance from the
      mesh's Y axis, `base` its lowest Y and `height` its Y extent, all in mesh units.
    - `counts`: per tier, how many plants use each species. Every plant carries both tiers, so
      the counts of the tiers are equal; the check catches a truncated or mixed file.
    - Per plant: `id` unique; `species` a key of `species`; `east` and `south` the root's place;
      `yaw` radians about +Y (glTF rotation [0, sin(yaw/2), 0, cos(yaw/2)]); `height` and
      `radius` the drawn plant in metres, which set its projected size; `elevation` per tier the
      Y of the mesh origin (the support height less the base and the sink, as fitted);
      `scale` per tier [horizontal, vertical], applied to the tier's mesh as (h, v, h).

`species/<tier>/<species>.glb`
    One file per species and tier: one mesh with one primitive and one material, and the
    attributes POSITION, NORMAL, TEXCOORD_0 and TEXCOORD_1 (the wind weights: x the bend share,
    y the leaf flutter, as the study's garden-motion.wgsl reads them). No other GLB may stand in
    `species/`.

`subtractions.json`
    {"<tier>": [
      {"module": "garden-09-cypress", "action": "omit", "original_sha256": "<sha256>"},
      {"module": "grove-0-0", "action": "replace", "original_sha256": "<sha256>",
       "replacement": "replacements/detail/grove-0-0.glb", "replacement_sha256": "<sha256>"}
    ]}
    Per tier, the city modules the gardens supersede. `original_sha256` is the city file the
    action was fitted to; the game refuses the plan when the installed module differs.
    A replacement is a file of this folder, listed in SHA256SUMS with the same hash.

`flowering.json`
    {"keep": [{"module": "infill", "cover": "east gallery hanging flowers"}]}
    Covers that must stay. A module with a listed cover is never omitted; when the release
    replaces it, the replacement must keep the cover. Each `module` is one that
    `subtractions.json` names, or one of the city the folder lies in
    (`<city dir>/threshold/placement.json`): a misspelt name would protect nothing.

The study's all-near inspection assemblies (`gardens-detail.glb`, `gardens-distance.glb`) are
never part of a release.
"""

from __future__ import annotations

import hashlib
import json
import math
import os
import re
import struct
import sys
from pathlib import Path, PurePosixPath

TIERS = ("detail", "distance")
SUMS = "SHA256SUMS"
LAYOUT = "garden-layout.json"
SUBTRACTIONS = "subtractions.json"
FLOWERING = "flowering.json"
CITY_PLACEMENT = "threshold/placement.json"
FORMAT = 1
FORBIDDEN = ("gardens-detail.glb", "gardens-distance.glb")
GLB_ATTRIBUTES = ("POSITION", "NORMAL", "TEXCOORD_0", "TEXCOORD_1")
SHA256 = re.compile(r"[0-9a-f]{64}")
SPECIES_NAME = re.compile(r"[a-z0-9][a-z0-9_-]*")
SUM_LINE = re.compile(r"([0-9a-f]{64}) [ *](.+)")


class GardenReleaseInvalid(Exception):
    """The release breaks the schema; `problems` names every break found."""

    def __init__(self, problems: list[str]):
        super().__init__("\n".join(problems))
        self.problems = problems


def check(folder: Path) -> str:
    """The summary line of a valid release, or GardenReleaseInvalid with every problem."""
    problems: list[str] = []
    if not folder.is_dir():
        raise GardenReleaseInvalid([f"{folder}: no gardens folder"])
    sums = read_sums(folder, problems)
    check_listed_files(folder, sums, problems)
    layout = read_json(folder, LAYOUT, problems)
    subtractions = read_json(folder, SUBTRACTIONS, problems)
    flowering = read_json(folder, FLOWERING, problems)
    summary = ""
    if layout is not None:
        summary = check_layout(folder, layout, problems)
    if subtractions is not None:
        summary += check_subtractions(subtractions, sums, problems)
    if flowering is not None:
        known = subtracted_modules(subtractions) | city_modules(folder, problems)
        summary += check_flowering(flowering, known, problems)
    if problems:
        raise GardenReleaseInvalid(problems)
    return f"garden release ok: {summary}"


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def inside(name: str) -> str | None:
    """`name` as a plain relative path inside the folder, as the game takes it: one leading `./`
    is dropped and no part may be empty, `.` or `..`. None for any other name."""
    name = name.removeprefix("./")
    if any(part in ("", ".", "..") for part in name.split("/")):
        return None
    return name


def read_sums(folder: Path, problems: list[str]) -> dict[str, str]:
    path = folder / SUMS
    if not path.is_file():
        problems.append(f"{SUMS}: missing")
        return {}
    sums: dict[str, str] = {}
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line.strip():
            continue
        match = SUM_LINE.fullmatch(line)
        name = inside(match.group(2)) if match else None
        if name is None:
            problems.append(f"{SUMS}:{number}: not '<sha256>  <path inside the folder>': {line!r}")
        elif name in sums:
            problems.append(f"{SUMS}:{number}: {name} listed twice")
        else:
            sums[name] = match.group(1)
    return sums


def check_listed_files(folder: Path, sums: dict[str, str], problems: list[str]) -> None:
    present = {
        path.relative_to(folder).as_posix()
        for path in folder.rglob("*")
        if path.is_file() and path.relative_to(folder).as_posix() != SUMS
    }
    for name in sorted(present):
        if PurePosixPath(name).name in FORBIDDEN:
            problems.append(f"{name}: an all-near inspection assembly is never part of a release")
        if name not in sums:
            problems.append(f"{name}: not listed in {SUMS}")
    for name, expected in sorted(sums.items()):
        if name not in present:
            problems.append(f"{name}: listed in {SUMS} but missing")
        elif sha256_of(folder / name) != expected:
            problems.append(f"{name}: SHA-256 differs from {SUMS}")
    for required in (LAYOUT, SUBTRACTIONS, FLOWERING):
        if required not in present:
            problems.append(f"{required}: missing")


def read_json(folder: Path, name: str, problems: list[str]):
    path = folder / name
    if not path.is_file():
        return None
    try:
        return strict_json(path.read_text(encoding="utf-8"))
    except ValueError as error:
        problems.append(f"{name}: not JSON: {error}")
        return None


def strict_json(text: str):
    """`text` as the game's JSON reader takes it: no `NaN` or `Infinity` and no key twice."""

    def refuse_constant(constant: str):
        raise ValueError(f"{constant} is not JSON")

    def unique_keys(pairs: list) -> dict:
        value = dict(pairs)
        if len(value) != len(pairs):
            raise ValueError("a key repeats")
        return value

    return json.loads(text, parse_constant=refuse_constant, object_pairs_hook=unique_keys)


def whole(value) -> bool:
    """A JSON integer, as the game takes the format and the counts: neither `true` nor `1.0`."""
    return type(value) is int


def as_f32(value) -> float:
    """`value` as the game reads it, a 32-bit float: infinite when it overflows."""
    try:
        return struct.unpack("<f", struct.pack("<f", float(value)))[0]
    except OverflowError:
        return math.inf


def finite(value) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(as_f32(value))


def positive(value) -> bool:
    return finite(value) and as_f32(value) > 0


def check_layout(folder: Path, layout, problems: list[str]) -> str:
    where = LAYOUT
    if not isinstance(layout, dict):
        problems.append(f"{where}: not an object")
        return ""
    if not (whole(layout.get("format")) and layout["format"] == FORMAT):
        problems.append(f"{where}: format is {layout.get('format')!r}, not {FORMAT}")
    if not (isinstance(layout.get("city"), str) and SHA256.fullmatch(layout["city"])):
        problems.append(f"{where}: city is not a lowercase SHA-256")
    if layout.get("tiers") != list(TIERS):
        problems.append(f"{where}: tiers are {layout.get('tiers')!r}, not {list(TIERS)}")
    species = check_species(folder, layout.get("species"), problems)
    tally = check_plants(layout.get("plants"), species, problems)
    check_counts(layout.get("counts"), tally, problems)
    plants = sum(tally[TIERS[0]].values()) if tally else 0
    return f"{plants} plants, {len(species)} species, "


def check_species(folder: Path, species, problems: list[str]) -> set[str]:
    where = f"{LAYOUT}: species"
    if not isinstance(species, dict) or not species:
        problems.append(f"{where}: not a non-empty object")
        return set()
    names = set()
    for name, tiers in species.items():
        if not SPECIES_NAME.fullmatch(name) or name.startswith("gardens-"):
            problems.append(f"{where}: {name!r} is not a species name")
            continue
        names.add(name)
        for tier in TIERS:
            bounds = tiers.get(tier) if isinstance(tiers, dict) else None
            if not isinstance(bounds, dict) or not (
                positive(bounds.get("radius"))
                and finite(bounds.get("base"))
                and positive(bounds.get("height"))
            ):
                problems.append(f"{where}: {name}.{tier} needs a positive radius and height and a base")
            check_glb(folder, f"species/{tier}/{name}.glb", problems)
    for path in (folder / "species").rglob("*.glb") if (folder / "species").is_dir() else ():
        relative = path.relative_to(folder / "species")
        if len(relative.parts) != 2 or relative.parts[0] not in TIERS or relative.stem not in names:
            problems.append(f"species/{relative.as_posix()}: no species of the layout")
    return names


def check_glb(folder: Path, name: str, problems: list[str]) -> None:
    path = folder / name
    if not path.is_file():
        problems.append(f"{name}: missing")
        return
    try:
        gltf = glb_json(path.read_bytes())
    except ValueError as error:
        problems.append(f"{name}: {error}")
        return
    meshes = gltf.get("meshes", [])
    primitives = meshes[0].get("primitives", []) if len(meshes) == 1 else []
    if len(meshes) != 1 or len(primitives) != 1 or len(gltf.get("materials", [])) != 1:
        problems.append(f"{name}: needs exactly one mesh, one primitive and one material")
        return
    missing = [key for key in GLB_ATTRIBUTES if key not in primitives[0].get("attributes", {})]
    if missing:
        problems.append(f"{name}: lacks {', '.join(missing)}")


def glb_json(data: bytes) -> dict:
    if len(data) < 20 or data[:4] != b"glTF":
        raise ValueError("not a GLB")
    length, kind = struct.unpack_from("<I4s", data, 12)
    if kind != b"JSON" or 20 + length > len(data):
        raise ValueError("GLB without a JSON chunk")
    try:
        return json.loads(data[20 : 20 + length])
    except json.JSONDecodeError as error:
        raise ValueError(f"GLB JSON: {error}") from error


def check_plants(plants, species: set[str], problems: list[str]) -> dict[str, dict[str, int]]:
    where = f"{LAYOUT}: plants"
    if not isinstance(plants, list) or not plants:
        problems.append(f"{where}: not a non-empty list")
        return {}
    tally: dict[str, dict[str, int]] = {tier: {} for tier in TIERS}
    seen: set[str] = set()
    for index, plant in enumerate(plants):
        label = f"{where}[{index}]"
        if not isinstance(plant, dict):
            problems.append(f"{label}: not an object")
            continue
        ident = plant.get("id")
        if not isinstance(ident, str) or not ident:
            problems.append(f"{label}: no id")
        elif ident in seen:
            problems.append(f"{label}: id {ident} repeats")
        else:
            seen.add(ident)
        name = plant.get("species")
        if not isinstance(name, str) or name not in species:
            problems.append(f"{label}: species {name!r} is not in the species list")
            continue
        if not all(finite(plant.get(key)) for key in ("east", "south", "yaw")):
            problems.append(f"{label}: east, south and yaw must be numbers")
        if not (positive(plant.get("height")) and positive(plant.get("radius"))):
            problems.append(f"{label}: height and radius must be positive")
        if check_plant_tiers(plant, label, problems):
            for tier in TIERS:
                tally[tier][name] = tally[tier].get(name, 0) + 1
    return tally


def check_plant_tiers(plant: dict, label: str, problems: list[str]) -> bool:
    elevation, scale = plant.get("elevation"), plant.get("scale")
    valid = isinstance(elevation, dict) and isinstance(scale, dict)
    for tier in TIERS:
        pair = scale.get(tier) if isinstance(scale, dict) else None
        if not (
            valid
            and finite(elevation.get(tier))
            and isinstance(pair, list)
            and len(pair) == 2
            and all(positive(value) for value in pair)
        ):
            problems.append(f"{label}: {tier} needs an elevation and a positive [horizontal, vertical] scale")
            valid = False
    return valid


def check_counts(counts, tally: dict[str, dict[str, int]], problems: list[str]) -> None:
    if not tally:
        return
    if not isinstance(counts, dict):
        problems.append(f"{LAYOUT}: counts is not an object")
        return
    for tier in TIERS:
        given = counts.get(tier)
        if given != tally[tier] or not all(map(whole, given.values())):
            problems.append(f"{LAYOUT}: counts.{tier} is {counts.get(tier)!r}, the plants give {tally[tier]}")


def check_subtractions(subtractions, sums: dict[str, str], problems: list[str]) -> str:
    where = SUBTRACTIONS
    if not isinstance(subtractions, dict) or sorted(subtractions) != sorted(TIERS):
        problems.append(f"{where}: needs exactly the tiers {list(TIERS)}")
        return ""
    parts = []
    for tier in TIERS:
        entries = subtractions[tier]
        if not isinstance(entries, list):
            problems.append(f"{where}: {tier} is not a list")
            continue
        modules: set[str] = set()
        for index, entry in enumerate(entries):
            check_subtraction(entry, f"{where}: {tier}[{index}]", modules, sums, problems)
        omitted = sum(1 for entry in entries if isinstance(entry, dict) and entry.get("action") == "omit")
        parts.append(f"{tier} {omitted} omit {len(entries) - omitted} replace")
    return ", ".join(parts) + ", "


def check_subtraction(entry, label: str, modules: set[str], sums: dict[str, str], problems: list[str]) -> None:
    if not isinstance(entry, dict):
        problems.append(f"{label}: not an object")
        return
    module = entry.get("module")
    if not isinstance(module, str) or not module:
        problems.append(f"{label}: no module")
    elif module in modules:
        problems.append(f"{label}: module {module} repeats")
    else:
        modules.add(module)
    if not (isinstance(entry.get("original_sha256"), str) and SHA256.fullmatch(entry["original_sha256"])):
        problems.append(f"{label}: original_sha256 is not set to a lowercase SHA-256")
    action = entry.get("action")
    if action == "omit":
        if "replacement" in entry or "replacement_sha256" in entry:
            problems.append(f"{label}: an omit names no replacement")
    elif action == "replace":
        replacement = entry.get("replacement")
        name = inside(replacement) if isinstance(replacement, str) else None
        if name is None:
            problems.append(f"{label}: replacement is not a path inside the folder")
        elif sums.get(name) is None:
            problems.append(f"{label}: replacement {name} is not listed in {SUMS}")
        elif entry.get("replacement_sha256") != sums[name]:
            problems.append(f"{label}: replacement_sha256 differs from {SUMS}")
    else:
        problems.append(f"{label}: action {action!r} is not omit or replace")


def subtracted_modules(subtractions) -> set[str]:
    """The modules `subtractions.json` names, as far as it can be read."""
    if not isinstance(subtractions, dict):
        return set()
    return {
        entry["module"]
        for entries in subtractions.values()
        if isinstance(entries, list)
        for entry in entries
        if isinstance(entry, dict) and isinstance(entry.get("module"), str)
    }


def city_modules(folder: Path, problems: list[str]) -> set[str]:
    """The modules of the city release the gardens folder lies in; none when it lies in no city."""
    city = Path(os.path.abspath(folder)).parent
    if not (city / CITY_PLACEMENT).is_file():
        return set()
    placement = read_json(city, CITY_PLACEMENT, problems)
    if placement is None:
        return set()
    parts = placement.get("parts") if isinstance(placement, dict) else None
    if not isinstance(parts, list):
        problems.append(f"{CITY_PLACEMENT}: needs a parts list")
        return set()
    return {part["id"] for part in parts if isinstance(part, dict) and isinstance(part.get("id"), str)}


def check_flowering(flowering, known_modules: set[str], problems: list[str]) -> str:
    keep = flowering.get("keep") if isinstance(flowering, dict) else None
    if not isinstance(keep, list):
        problems.append(f"{FLOWERING}: needs a keep list")
        return ""
    for index, cover in enumerate(keep):
        if not (
            isinstance(cover, dict)
            and isinstance(cover.get("module"), str)
            and cover["module"]
            and isinstance(cover.get("cover"), str)
            and cover["cover"]
        ):
            problems.append(f"{FLOWERING}: keep[{index}] needs a module and a cover")
        elif cover["module"] not in known_modules:
            problems.append(
                f"{FLOWERING}: keep[{index}]: module {cover['module']!r} is named by no subtraction "
                "and is no module of the city"
            )
    return f"{len(keep)} flowering covers kept"


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: check_garden_layout.py <city dir>/gardens", file=sys.stderr)
        return 2
    try:
        print(check(Path(argv[1])))
    except GardenReleaseInvalid as invalid:
        for problem in invalid.problems:
            print(f"check_garden_layout: {problem}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

#!/usr/bin/env python3
"""Check a Home gardens release folder before the game reads it (veg-01).

Run: python3 -B tools/check_garden_layout.py <gardens folder> [<city folder>]

This tool lets 3d_assets prove a release before it ships: it prints one summary line and exits 0,
or prints every problem it found and exits 1. The game reads the folder again
(crates/aetherfall/src/home/art/gardens/layout.rs). The tool is stricter on purpose: it also
refuses what the game never looks at, such as an unlisted file, the inside of a species GLB, a GLB
of no species, an inspection assembly, an omit that names a replacement, an extra tier or a
flowering module that nothing names.

With the city folder the release is also held against that city, and then refused when its
`city` is not the digest of the city's `release-2c4e6706/parts.json`, when a subtraction names a
module the city does not have or an `original_sha256` that is not the registered file's of that
tier, when a flowering module or cover is not in the city (a cover is a node or material name
that scene 0 of the module's detail file shows, the file the game draws), and when any symlink
stands in the folder.
Without the city folder none of this is known: run it with both before a release ships.

SCHEMA
------
The folder is `gardens/`, beside the city folder of the release the plants were fitted to
(`<city folder>/../gardens`). Metres,
Y up, X east, Z south, relative to the city deck; the game applies the city altitude once, at the
city root. Every species and plant has the tiers `detail` and `distance`. A release may also have
the tier `close`, for the species that have a close mesh: then `tiers` lists all three, at least
one species has `close` bounds, each plant of such a species has its `close` elevation and scale,
no other plant has them, and `counts.close` counts those species alone. A release without it has
none of the four.

A release with a close tier may have a `middle` block: a species that has a close mesh may have
one more form there, which the game draws at Ultra from where its close mesh gives way to
`until_m` metres, and its detail mesh from there. The form has no plant rows and no counts of its
own: it is placed as the detail mesh is.

`SHA256SUMS`
    One `<64 lowercase hex>  <relative path>` line (sha256sum format; `*` before the path and a
    leading `./` are accepted) for every other file in the folder. Every listed file must exist
    and match; no file may be left out. Paths stay inside the folder.
    The game refuses the release for a file that fails this, but for those of `species/close/`
    and `species/middle/`. It reads a close mesh's file when Ultra is chosen, and a bad one costs
    its species the close mesh alone; a bad middle form's file costs its species that form alone;
    a file in those folders that no species declares it ignores. This tool refuses each like any
    other file, and a GLB of no species.

`garden-layout.json`
    {
      "format": 1,
      "city": "<sha256 of the city release's register the plants were fitted to>",
      "tiers": ["detail", "distance"],      or ["close", "detail", "distance"]
      "species": {"<species>": {"<tier>": {"radius": r, "base": b, "height": h}}},
      "middle": {"<species>": {"radius": r, "base": b, "height": h, "until_m": 140}},
      "counts": {"<tier>": {"<species>": n}},
      "plants": [{
        "id": "sky-0", "species": "cypress",
        "east": -105.5, "south": 282.5, "yaw": 5.27661,
        "height": 15.694, "radius": 2.308,
        "elevation": {"detail": 3.29, "distance": 3.28},
        "scale": {"detail": [16.41, 15.87], "distance": [18.07, 16.50]},
        "shadow_m": 4.2
      }],
      "shadows": {"city": "<the same sha256 as `city`>", "gardens": "<sha256>",
                  "to_sun": [-0.487, 0.811, 0.324]},
      "diffuse_transmission": {"<species>": share},
      "far": {"leaf_light": share, "shapes": [{
        "file": "far/20-19.glb", "mesh": 0, "from_m": 150, "two_sided": false,
        "middle": [-112.2, 14.1, 270.9], "half": [15.9, 6.2, 16.3], "glow": "<species>"
      }]}
    }
    - `species`: every species of the release, with the bounds of its mesh in each tier as the
      study's assemblies.json gives them: `radius` the largest horizontal distance from the
      mesh's Y axis, `base` its lowest Y and `height` its Y extent, all in mesh units.
    - `middle` (optional): the species with a middle form, each with the bounds of that mesh and
      `until_m`, a positive number of metres. Each key is a species with `close` bounds.
    - `counts`: per tier, how many plants use each species. Every plant carries detail and
      distance, so those counts are equal; the check catches a truncated or mixed file.
    - Per plant: `id` unique; `species` a key of `species`; `east` and `south` the root's place;
      `yaw` radians about +Y (glTF rotation [0, sin(yaw/2), 0, cos(yaw/2)]); `height` and
      `radius` the drawn plant in metres, which set its projected size; `elevation` per tier the
      Y of the mesh origin (the support height less the base and the sink, as fitted);
      `scale` per tier [horizontal, vertical], applied to the tier's mesh as (h, v, h).
      A plant must not change its size when its form changes. So in a species with a close mesh
      the plants share, for each other tier, one ratio of its scale to the close one, and that
      ratio is either 1, for forms made in one frame, or what the bounds ask: close size over the
      tier's size, radius and height apart. Up to 3 % apart is the same ratio. A thinned form in
      one frame may measure less, because it lost its longest tips. So a species with a form over
      20 % off the close one under one scale is only named in the summary: look at it. A species
      of a single plant, as a bed's sheet, is fitted to its place and not named.
    - `diffuse_transmission` (optional): species to the share of light, 0 to 1, that passes
      through its leaves. Each key is a species of `species`. The game uses the shares only in
      a release with a close tier.
    - `far` (optional): meshes that each stand from afar for a group of plants. `from_m` metres from
      its `middle` a shape takes over; `middle` and `half` give its box in the plants' metres;
      `glow` (optional) is the species whose glow it has, and `leaf_light` the light that passes
      through all of them at Ultra. A plant names its shape as `"far": <number in shapes>`; one
      without never gives way. Each shape has plants, and each of them stands, in every tier, no
      farther from the middle than the box's corners: the game counts on that when it takes the
      plants away.
    - `shadows` and `shadow_m` (optional; `shadow_m` needs `shadows`): how far each plant's
      shadow goes, as tools/plant_shadows/trace.py finds it. A plant's `shadow_m` is the distance
      along the sun's ray, from the middle of its box, to the farthest place its shadow was traced,
      on lines 2.5 cm apart; a plant without one is followed down to the island's keel.
      `shadows.city` is the register the lengths were traced in and `to_sun` the direction to the
      sun then. The game uses the lengths only in that city and under that sun.
      `shadows.gardens` is the digest of everything else they were traced from: this file without
      `shadows` and every `shadow_m`, `subtractions.json`, the `SHA256SUMS` lines of the files
      under `replacements/` and of the plants' meshes, and the names of the turning parts in the
      game's `data/home/turning.ron` (`gardens_digest`). This tool refuses
      lengths of another city than `city`, and `shadows` whose `gardens` is missing or differs:
      after any change to these, trace the shadows again.

`species/<tier>/<species>.glb`
    One file per species and tier: one mesh with one primitive and one material, and the
    attributes POSITION, NORMAL, TEXCOORD_0 and TEXCOORD_1 (the wind weights: x the bend share,
    y the leaf flutter, as the study's garden-motion.wgsl reads them). Only close bed-earth-*
    and bed-moss-* sheets marked with extras.stationaryBed = true on their primitive may omit
    TEXCOORD_1. The game holds all close earth and moss sheets still, so any weights
    they supply must be zero, even without the marker. No other GLB may stand in
    `species/`.
    The bounds tell the game which way the wind bends a species: one with more than a fifth of its
    height below its origin hangs from there, and is built with the rock behind it, at -Z. No mesh
    lies wholly below its origin with a gap (`base` under `-height`): the game's bounds of a
    swaying plant would not hold it.
    A GLB may hold its images or name them by `uri`, as `maps/<file>`: a listed file of the folder
    `maps/` beside it, `species/<tier>/maps/`, which the species of that tier share. No other `uri`
    is taken, and no folder stands in `maps/`. The game reads the maps of `species/close/` only at
    Ultra, all of them before any close mesh, and a bad, missing or unlisted one costs every species
    its close mesh.

`species/middle/<species>.glb`
    The middle form of each species of `middle`, made as the other species files are. Its maps,
    if it names any, are in `species/middle/maps/`. No other GLB may stand there.

`far/<name>.glb`
    The meshes of the far shapes, any number to a file, each one primitive with POSITION from the
    shape's middle, NORMAL and COLOR_0 and nothing else: one kind of point for all. No image and no
    second file. No mesh and no GLB there is without a shape.

`subtractions.json`
    {"<tier>": [
      {"module": "garden-09-cypress", "action": "omit", "original_sha256": "<sha256>"},
      {"module": "grove-0-0", "action": "replace", "original_sha256": "<sha256>",
       "replacement": "replacements/detail/grove-0-0.glb", "replacement_sha256": "<sha256>"}
    ]}
    Per tier, the city modules the gardens supersede. `original_sha256` is the city file the
    action was fitted to; the game refuses the plan when the installed module differs.
    A replacement is a file of this folder, listed in SHA256SUMS with the same hash. The game
    draws the detail tier only, so each detail replacement must be a GLB.

`flowering.json`
    {"keep": [{"module": "infill", "cover": "east gallery hanging flowers"}]}
    Covers that must stay. A module with a listed cover is never omitted; when the release
    replaces it, the detail replacement must keep the cover, as the name of a node that its
    scene 0 reaches or of a material that such a node's mesh draws. Each `module` is one that
    `subtractions.json` names, or one of the city's register when the city folder is given: a
    misspelt name would protect nothing.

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
from collections import Counter
from pathlib import Path, PurePosixPath
from typing import NamedTuple
from urllib.parse import unquote

TIERS = ("detail", "distance")  # Every species and plant has these; the city has no others.
CLOSE = "close"
MIDDLE = "middle"  # A species' form between its close mesh and its detail mesh.
SUMS = "SHA256SUMS"
LAYOUT = "garden-layout.json"
SUBTRACTIONS = "subtractions.json"
FLOWERING = "flowering.json"
REGISTER = "release-2c4e6706/parts.json"
DRAWN_TIER = "detail"
REPLACEMENTS = "replacements/"
SPECIES_MESH = re.compile(r"species/.*\.glb")
# The game's list of the city's turning parts, which stop no shadow.
TURNING = Path(__file__).resolve().parents[1] / "data" / "home" / "turning.ron"
FORMAT = 1
FORBIDDEN = ("gardens-detail.glb", "gardens-distance.glb")
GLB_ATTRIBUTES = ("POSITION", "NORMAL", "TEXCOORD_0", "TEXCOORD_1")
FAR = "far"
FAR_ATTRIBUTES = {"POSITION", "NORMAL", "COLOR_0"}
FAR_FILE = re.compile(r"far/[a-z0-9][a-z0-9_-]*\.glb")
SHADOWS_END_M = 60  # The game's plants throw shadows up to here (`casting.rs`).
ROUNDING_M = 0.01  # The places in the layout are rounded to millimetres.
SCALE_MARGIN = 0.03  # Two scale ratios no farther apart than this are one.
NOTED_SIZE_GAP = 1.2  # Forms farther apart than this under one scale are named in the summary.
Ratio = tuple[float, float]  # A form's scale over the close form's: horizontal and vertical.
SHA256 = re.compile(r"[0-9a-f]{64}")
SPECIES_NAME = re.compile(r"[a-z0-9][a-z0-9_-]*")
SUM_LINE = re.compile(r"([0-9a-f]{64}) [ *](.+)")
# A file directly inside `maps/`: none of these characters lets an address, a label or another
# folder into the path the game makes of it.
MAP_URI = re.compile(r"maps/(?!\.\.?$)[^/\\:#?]+")


class GardenReleaseInvalid(Exception):
    """The release breaks the schema; `problems` names every break found."""

    def __init__(self, problems: list[str]):
        super().__init__("\n".join(problems))
        self.problems = problems


class CityRegister(NamedTuple):
    """The city a release is held against: its folder, its register's digest and its modules."""

    folder: Path
    sha256: str
    modules: dict[str, dict]


def check(folder: Path, city: Path | None = None) -> str:
    """The summary line of a valid release, or GardenReleaseInvalid with every problem. Given the
    city folder, the release is held against that city too."""
    problems: list[str] = []
    if not folder.is_dir():
        raise GardenReleaseInvalid([f"{folder}: no gardens folder"])
    register = None
    if city is not None:
        refuse_symlinks(folder, problems)
        register = read_register(Path(os.path.abspath(city)), problems)
    sums = read_sums(folder, problems)
    check_listed_files(folder, sums, problems)
    check_map_folders(folder, problems)
    layout = read_json(folder, LAYOUT, problems)
    subtractions = read_json(folder, SUBTRACTIONS, problems)
    flowering = read_json(folder, FLOWERING, problems)
    summary = ""
    if layout is not None:
        summary = check_layout(folder, layout, sums, problems)
    if subtractions is not None:
        summary += check_subtractions(subtractions, sums, problems)
    if flowering is not None:
        summary += check_flowering(flowering, subtracted_modules(subtractions), register, problems)
    check_superseded(folder, subtractions, flowering, problems)
    if register is not None:
        check_against_city(register, layout, subtractions, flowering, problems)
        summary += f", fitted to city {register.sha256[:8]}"
    if problems:
        raise GardenReleaseInvalid(problems)
    return f"garden release ok: {summary}"


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def gardens_digest(folder: Path, layout: dict, sums: dict[str, str]) -> str:
    """What `shadows.gardens` names: all that shadow lengths are traced from, the city aside."""
    traced_from = {
        "layout": without_trace(layout),
        "subtractions": sha256_of(folder / SUBTRACTIONS),
        "files": {name: sha256 for name, sha256 in sums.items()
                  if name.startswith(REPLACEMENTS) or SPECIES_MESH.fullmatch(name)},
        "turning": sorted(turning_nodes()),
    }
    fixed_form = json.dumps(traced_from, sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(fixed_form.encode("ascii")).hexdigest()


def turning_nodes() -> set[str]:
    """The names of the city's turning parts, from the game's own list of them."""
    return set(re.findall(r'node:\s*"([^"]+)"', TURNING.read_text(encoding="utf-8")))


def without_trace(layout: dict) -> dict:
    """The layout as it is before a trace: without `shadows` and every `shadow_m`."""
    untraced = {key: value for key, value in layout.items() if key != "shadows"}
    if isinstance(untraced.get("plants"), list):
        untraced["plants"] = [without_length(plant) for plant in untraced["plants"]]
    return untraced


def without_length(plant):
    if not isinstance(plant, dict):
        return plant
    return {key: value for key, value in plant.items() if key != "shadow_m"}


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


def check_map_folders(folder: Path, problems: list[str]) -> None:
    """A `maps/` beside species holds files only: the game takes every entry of the close
    meshes' one for a map, so even an empty folder there costs them. `check_listed_files` refuses
    a file without a line."""
    for tier in (CLOSE, MIDDLE, *TIERS):
        maps = folder / "species" / tier / "maps"
        for entry in sorted(maps.iterdir()) if maps.is_dir() else ():
            if not entry.is_file():
                problems.append(f"{entry.relative_to(folder).as_posix()}: not a file, "
                                f"and maps/ holds listed files only")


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
    """`text` as the game's JSON reader takes it: no `NaN` or `Infinity`, no key twice and no
    lone surrogate escape."""

    def refuse_constant(constant: str):
        raise ValueError(f"{constant} is not JSON")

    def unique_keys(pairs: list) -> dict:
        value = dict(pairs)
        if len(value) != len(pairs):
            raise ValueError("a key repeats")
        return value

    value = json.loads(text, parse_constant=refuse_constant, object_pairs_hook=unique_keys)
    json.dumps(value, ensure_ascii=False).encode("utf-8")  # A lone surrogate does not encode.
    return value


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


def check_layout(folder: Path, layout, sums: dict[str, str], problems: list[str]) -> str:
    where = LAYOUT
    if not isinstance(layout, dict):
        problems.append(f"{where}: not an object")
        return ""
    if not (whole(layout.get("format")) and layout["format"] == FORMAT):
        problems.append(f"{where}: format is {layout.get('format')!r}, not {FORMAT}")
    if not (isinstance(layout.get("city"), str) and SHA256.fullmatch(layout["city"])):
        problems.append(f"{where}: city is not a lowercase SHA-256")
    close_tier = layout.get("tiers") == [CLOSE, *TIERS]
    if not close_tier and layout.get("tiers") != list(TIERS):
        problems.append(f"{where}: tiers are {layout.get('tiers')!r}, "
                        f"not {list(TIERS)} or {[CLOSE, *TIERS]}")
    known = len(problems)
    species, with_close = check_species(folder, layout.get("species"), close_tier, sums, problems)
    with_middle = check_middle(folder, layout.get(MIDDLE, {}), species, with_close, sums, problems)
    if species:
        meshes = ({(tier, name) for tier in TIERS for name in species}
                  | {(CLOSE, name) for name in with_close}
                  | {(MIDDLE, name) for name in with_middle})
        check_no_other_mesh(folder, meshes, problems)
    tally = check_plants(layout.get("plants"), species, with_close, problems)
    sound = close_tier and len(problems) == known
    uneven = check_tier_scales(layout, with_close, problems) if sound else []
    lengths = check_shadows(folder, layout, sums, problems)
    check_counts(layout.get("counts"), tally, close_tier, problems)
    if "diffuse_transmission" in layout:
        check_leaf_light(layout["diffuse_transmission"], species, problems)
    shapes = check_far(folder, layout, species, problems)
    plants = sum(tally[TIERS[0]].values()) if tally else 0
    close = f"{len(with_close)} with a close mesh, " if close_tier else ""
    middle = f"{len(with_middle)} with a middle form, " if with_middle else ""
    far = f"{shapes} far shapes, " if shapes else ""
    shadows = f"{lengths} shadow lengths, " if lengths else ""
    noted = (f"{len(uneven)} whose forms differ in size by over 20 % under one scale "
             f"({', '.join(uneven)}), " if uneven else "")
    return f"{plants} plants, {len(species)} species, {close}{middle}{far}{shadows}{noted}"


def check_shadows(folder: Path, layout: dict, sums: dict[str, str], problems: list[str]) -> int:
    """Checks the trace and the plants' shadow lengths, which need a trace; how many plants have
    a length."""
    shadows, plants = layout.get("shadows"), layout.get("plants")
    measured = 0
    for index, plant in enumerate(plants if isinstance(plants, list) else ()):
        length = plant.get("shadow_m") if isinstance(plant, dict) else None
        if length is None:
            continue
        measured += 1
        if not (finite(length) and as_f32(length) >= 0):
            problems.append(f"{LAYOUT}: plants[{index}]: shadow_m is not a length of 0 or more")
    if shadows is not None:
        check_trace(shadows, layout.get("city"), problems)
        check_traced_gardens(folder, layout, sums, problems)
    elif measured:
        problems.append(f"{LAYOUT}: plants have shadow_m and there is no shadows")
    return measured


def check_traced_gardens(folder: Path, layout: dict, sums: dict[str, str],
                         problems: list[str]) -> None:
    """Lengths hold only for the gardens they were traced from."""
    shadows = layout["shadows"]
    if not isinstance(shadows, dict) or not (folder / SUBTRACTIONS).is_file():
        return  # Reported as no object, or as a missing file.
    if shadows.get("gardens") != gardens_digest(folder, layout, sums):
        problems.append(f"{LAYOUT}: shadows: gardens is missing or not the digest of what these "
                        f"gardens are now: trace the shadows again with "
                        f"tools/plant_shadows/trace.py")


def check_trace(shadows, city, problems: list[str]) -> None:
    where = f"{LAYOUT}: shadows"
    if not isinstance(shadows, dict):
        problems.append(f"{where}: not an object")
        return
    if not (isinstance(shadows.get("city"), str) and SHA256.fullmatch(shadows["city"])):
        problems.append(f"{where}: city is not a lowercase SHA-256")
    elif shadows["city"] != city:
        problems.append(f"{where}: traced in another city than the plants were fitted to")
    to_sun = shadows.get("to_sun")
    if not is_place(to_sun, finite) or not any(as_f32(part) for part in to_sun):
        problems.append(f"{where}: to_sun is not a direction of three numbers")


def check_species(folder: Path, species, close_tier: bool, sums: dict[str, str],
                  problems: list[str]) -> tuple[set[str], set[str]]:
    """The species names, and those of them that have a close mesh."""
    where = f"{LAYOUT}: species"
    if not isinstance(species, dict) or not species:
        problems.append(f"{where}: not a non-empty object")
        return set(), set()
    names, with_close = set(), set()
    for name, tiers in species.items():
        if not SPECIES_NAME.fullmatch(name) or name.startswith("gardens-"):
            problems.append(f"{where}: {name!r} is not a species name")
            continue
        names.add(name)
        if isinstance(tiers, dict) and tiers.get(CLOSE) is not None:
            with_close.add(name)
            if not close_tier:
                problems.append(f"{where}: {name} has close bounds and tiers lists no close")
        for tier in (CLOSE, *TIERS) if name in with_close else TIERS:
            check_species_tier(folder, name, tier, tiers, sums, problems)
    if close_tier and not with_close:
        problems.append(f"{LAYOUT}: tiers lists close and no species has a close mesh")
    return names, with_close


def check_middle(folder: Path, forms, species: set[str], with_close: set[str],
                 sums: dict[str, str], problems: list[str]) -> set[str]:
    """The species that have a middle form: each is one with a close mesh."""
    where = f"{LAYOUT}: {MIDDLE}"
    if not isinstance(forms, dict):
        problems.append(f"{where}: not an object")
        return set()
    names = set()
    for name, form in forms.items():
        if name not in species:
            problems.append(f"{where}: {name!r} is not in the species list")
            continue
        names.add(name)
        if name not in with_close:
            problems.append(f"{where}: {name} has no close mesh")
        check_bounds(form, f"{MIDDLE}: {name}", problems)
        if not (isinstance(form, dict) and positive(form.get("until_m"))):
            problems.append(f"{where}: {name} needs a positive until_m")
        check_glb(folder, f"species/{MIDDLE}/{name}.glb", sums, problems)
    return names


def check_no_other_mesh(folder: Path, meshes: set[tuple[str, str]], problems: list[str]) -> None:
    """`species/` holds the GLBs of `meshes`, each (folder, species), and no other."""
    for path in (folder / "species").rglob("*.glb") if (folder / "species").is_dir() else ():
        relative = path.relative_to(folder / "species")
        if len(relative.parts) != 2 or (relative.parts[0], relative.stem) not in meshes:
            problems.append(f"species/{relative.as_posix()}: no species of the layout")


def check_species_tier(folder: Path, name: str, tier: str, tiers, sums: dict[str, str],
                       problems: list[str]) -> None:
    bounds = tiers.get(tier) if isinstance(tiers, dict) else None
    check_bounds(bounds, f"species: {name}.{tier}", problems)
    check_glb(folder, f"species/{tier}/{name}.glb", sums, problems)


def check_bounds(bounds, label: str, problems: list[str]) -> None:
    """The bounds of one mesh, as the layout gives them at `label`."""
    if not isinstance(bounds, dict) or not (
        positive(bounds.get("radius"))
        and finite(bounds.get("base"))
        and positive(bounds.get("height"))
    ):
        problems.append(f"{LAYOUT}: {label} needs a positive radius and height and a base")
    elif as_f32(bounds["base"]) < -as_f32(bounds["height"]):
        problems.append(f"{LAYOUT}: {label} lies wholly below its origin with a gap: "
                        f"base {bounds['base']} is under -height {bounds['height']}")


def check_leaf_light(shares, species: set[str], problems: list[str]) -> None:
    where = f"{LAYOUT}: diffuse_transmission"
    if not isinstance(shares, dict):
        problems.append(f"{where}: not an object")
        return
    for name, share in shares.items():
        if name not in species:
            problems.append(f"{where}: {name!r} is not in the species list")
        if not (finite(share) and 0 <= as_f32(share) <= 1):
            problems.append(f"{where}: {name!r} has a share that is not within 0 to 1")


def check_far(folder: Path, layout: dict, species: set[str], problems: list[str]) -> int:
    """Checks the far shapes, their files and the plants that name them; how many there are."""
    where = f"{LAYOUT}: {FAR}"
    far = layout.get(FAR, {"leaf_light": 0, "shapes": []})
    shapes = far.get("shapes") if isinstance(far, dict) else None
    if not isinstance(shapes, list) or not (finite(far.get("leaf_light"))
                                            and 0 <= far["leaf_light"] <= 1):
        problems.append(f"{where}: needs a leaf_light within 0 to 1 and a list of shapes")
        return 0
    boxes = {number: shape for number, shape in enumerate(shapes)
             if check_far_shape(shape, f"{where}: shape {number}", species, problems)}
    check_far_plants(layout.get("plants"), boxes, len(shapes), problems)
    check_far_files(folder, boxes, problems)
    return len(shapes)


def check_far_shape(shape, label: str, species: set[str], problems: list[str]) -> bool:
    if not isinstance(shape, dict):
        problems.append(f"{label}: not an object")
        return False
    before = len(problems)
    if not (isinstance(shape.get("file"), str) and FAR_FILE.fullmatch(shape["file"])):
        problems.append(f"{label}: file {shape.get('file')!r} is not a GLB in {FAR}/")
    if not (whole(shape.get("mesh")) and shape["mesh"] >= 0):
        problems.append(f"{label}: mesh is not a number of a mesh")
    if not positive(shape.get("from_m")):
        problems.append(f"{label}: from_m must be positive")
    elif shape["from_m"] < SHADOWS_END_M:
        problems.append(f"{label}: takes over where its plants still throw shadows")
    if not isinstance(shape.get("two_sided"), bool):
        problems.append(f"{label}: two_sided is neither true nor false")
    if not is_place(shape.get("middle"), finite) or not is_place(shape.get("half"), positive):
        problems.append(f"{label}: needs a middle and a positive half of three numbers each")
    glow = shape.get("glow")
    if glow is not None and not (isinstance(glow, str) and glow in species):
        problems.append(f"{label}: glow {glow!r} is not in the species list")
    return len(problems) == before


def is_place(value, number) -> bool:
    return isinstance(value, list) and len(value) == 3 and all(number(part) for part in value)


def check_far_plants(plants, boxes: dict[int, dict], count: int, problems: list[str]) -> None:
    stood_for = set()
    for index, plant in enumerate(plants if isinstance(plants, list) else ()):
        number = plant.get(FAR) if isinstance(plant, dict) else None
        if number is None:
            continue
        label = f"{LAYOUT}: plants[{index}]"
        if not (whole(number) and 0 <= number < count):
            problems.append(f"{label}: far {number!r} names no shape")
            continue
        stood_for.add(number)
        if number in boxes and not stands_within(plant, boxes[number]):
            problems.append(f"{label}: stands outside the box of its far shape {number}")
    for number in sorted(set(range(count)) - stood_for):
        problems.append(f"{LAYOUT}: {FAR}: shape {number} stands for no plant")


def stands_within(plant: dict, shape: dict) -> bool:
    """Whether every tier of the plant stands as near the middle as the box's corners."""
    elevations = plant.get("elevation")
    ground = plant.get("east"), plant.get("south")
    if not isinstance(elevations, dict) or not all(finite(value) for value in ground):
        return True  # `check_plants` reports it.
    radius = math.hypot(*shape["half"])
    return all(math.dist((ground[0], up, ground[1]), shape["middle"]) <= radius
               for up in elevations.values() if finite(up))


def check_far_files(folder: Path, boxes: dict[int, dict], problems: list[str]) -> None:
    """Each shape's mesh is in its file and in its box, and no mesh and no file is left over."""
    by_file: dict[str, list[tuple[int, dict]]] = {}
    for number, shape in boxes.items():
        by_file.setdefault(shape["file"], []).append((number, shape))
    for path in (folder / FAR).rglob("*") if (folder / FAR).is_dir() else ():
        name = path.relative_to(folder).as_posix()
        if path.is_file() and name not in by_file:
            problems.append(f"{name}: no far shape of the layout")
    for name, shapes in sorted(by_file.items()):
        if not (folder / name).is_file():
            problems.append(f"{name}: missing")
            continue
        try:
            check_far_glb(glb_json((folder / name).read_bytes()), name, shapes, problems)
        except ValueError as error:
            problems.append(f"{name}: {error}")


def check_far_glb(gltf: dict, name: str, shapes: list[tuple[int, dict]],
                  problems: list[str]) -> None:
    meshes, accessors = objects(gltf, "meshes"), objects(gltf, "accessors")
    if named_uris(gltf) or objects(gltf, "images"):
        problems.append(f"{name}: holds or names an image or a second file")
    if sorted(shape["mesh"] for _, shape in shapes) != list(range(len(meshes))):
        problems.append(f"{name}: its {len(meshes)} meshes are not one for each of its shapes")
    for number, shape in shapes:
        primitives = objects(named_by(meshes, shape["mesh"], "mesh"), "primitives")
        attributes = primitives[0].get("attributes") if len(primitives) == 1 else None
        if not isinstance(attributes, dict) or set(attributes) != FAR_ATTRIBUTES:
            problems.append(f"{name}: shape {number} needs one primitive with "
                            f"{', '.join(sorted(FAR_ATTRIBUTES))} alone")
            continue
        points = named_by(accessors, attributes["POSITION"], "accessor")
        corners = [points.get("min"), points.get("max")]
        if not all(is_place(corner, finite) for corner in corners) or any(
            abs(value) > half + ROUNDING_M
            for corner in corners for value, half in zip(corner, shape["half"])
        ):
            problems.append(f"{name}: shape {number} reaches out of its box")


def check_glb(folder: Path, name: str, sums: dict[str, str], problems: list[str]) -> None:
    path = folder / name
    if not path.is_file():
        problems.append(f"{name}: missing")
        return
    try:
        data = path.read_bytes()
        gltf = glb_json(data)
        meshes = objects(gltf, "meshes")
        primitives = objects(meshes[0], "primitives") if len(meshes) == 1 else []
        materials = objects(gltf, "materials")
        uris = named_uris(gltf)
    except ValueError as error:
        problems.append(f"{name}: {error}")
        return
    check_uris(name, uris, sums, problems)
    if len(meshes) != 1 or len(primitives) != 1 or len(materials) != 1:
        problems.append(f"{name}: needs exactly one mesh, one primitive and one material")
        return
    attributes = primitives[0].get("attributes")
    extras = primitives[0].get("extras")
    close_bed = name.startswith(("species/close/bed-earth-", "species/close/bed-moss-"))
    stationary = close_bed and isinstance(extras, dict) and extras.get("stationaryBed") is True
    missing = [key for key in GLB_ATTRIBUTES
               if not (stationary and key == "TEXCOORD_1")
               if not isinstance(attributes, dict) or key not in attributes]
    if missing:
        problems.append(f"{name}: lacks {', '.join(missing)}")
    elif close_bed and "TEXCOORD_1" in attributes:
        try:
            check_bed_weights(data, gltf, attributes)
        except ValueError as error:
            problems.append(f"{name}: {error}")


def check_bed_weights(data: bytes, gltf: dict, attributes: dict) -> None:
    """Check the actual dense UV1 stream. Accessor min/max may be absent or stale."""
    accessors = objects(gltf, "accessors")
    weights = named_by(accessors, attributes["TEXCOORD_1"], "TEXCOORD_1 accessor")
    positions = named_by(accessors, attributes["POSITION"], "POSITION accessor")
    view = named_by(objects(gltf, "bufferViews"), weights.get("bufferView"), "TEXCOORD_1 view")
    buffer = named_by(objects(gltf, "buffers"), 0, "TEXCOORD_1 buffer")
    chunk = 20 + struct.unpack_from("<I", data, 12)[0]
    if chunk + 8 > len(data) or data[chunk + 4:chunk + 8] != b"BIN\0":
        raise ValueError("missing TEXCOORD_1 binary chunk")
    size = struct.unpack_from("<I", data, chunk)[0]
    count = weights.get("count")
    start, length = view.get("byteOffset", 0), view.get("byteLength")
    offset = weights.get("byteOffset", 0)
    component = weights.get("componentType")
    if not whole(component) or component not in (5121, 5123, 5126):
        raise ValueError("unsupported TEXCOORD_1 component")
    pair = struct.Struct({5121: "<2B", 5123: "<2H", 5126: "<2f"}[component])
    stride = view.get("byteStride", pair.size)
    limit = buffer.get("byteLength")
    if not (weights.get("type") == "VEC2" and "sparse" not in weights
            and weights.get("normalized", False) is (component != 5126)
            and view.get("buffer") == 0 and "uri" not in buffer
            and all(whole(v) and v >= 0 for v in (count, start, length, offset, stride, limit))
            and count == positions.get("count") and count > 0 and stride >= pair.size
            and offset + (count - 1) * stride + pair.size <= length
            and start + length <= limit <= size <= len(data) - chunk - 8):
        raise ValueError("invalid or unsupported TEXCOORD_1 stream")
    first = chunk + 8 + start + offset
    if any(pair.unpack_from(data, first + i * stride) != (0, 0) for i in range(count)):
        raise ValueError("non-zero TEXCOORD_1 on a stationary close bed")


def named_uris(gltf: dict) -> list:
    """The `uri` of every image and buffer of a GLB that names one."""
    return [item["uri"] for key in ("images", "buffers") for item in objects(gltf, key) if "uri" in item]


def check_uris(name: str, uris: list, sums: dict[str, str], problems: list[str]) -> None:
    """Each `uri` of the species GLB `name` names a listed file in the `maps/` beside it. The
    game decodes percent escapes before it makes a path of one."""
    beside = name.rsplit("/", 1)[0]
    for uri in uris:
        decoded = unquote(uri) if isinstance(uri, str) else ""
        if not MAP_URI.fullmatch(decoded):
            problems.append(f"{name}: uri {uri!r} is not a file in {beside}/maps/")
        elif f"{beside}/{decoded}" not in sums:
            problems.append(f"{name}: uri {uri!r}: {beside}/{decoded} is not listed in {SUMS}")


def glb_json(data: bytes) -> dict:
    if len(data) < 20 or data[:4] != b"glTF":
        raise ValueError("not a GLB")
    length, kind = struct.unpack_from("<I4s", data, 12)
    if kind != b"JSON" or 20 + length > len(data):
        raise ValueError("GLB without a JSON chunk")
    try:
        document = json.loads(data[20 : 20 + length])
    except ValueError as error:
        raise ValueError(f"GLB JSON: {error}") from error
    if not isinstance(document, dict):
        raise ValueError("GLB JSON: not an object")
    return document


def listed(owner: dict, key: str) -> list:
    """The list at `key` of a glTF object; empty when the key is absent."""
    items = owner.get(key, [])
    if not isinstance(items, list):
        raise ValueError(f"{key} is not a list")
    return items


def objects(owner: dict, key: str) -> list[dict]:
    """The list of objects at `key` of a glTF object; empty when the key is absent."""
    items = owner.get(key, [])
    if not isinstance(items, list) or not all(isinstance(item, dict) for item in items):
        raise ValueError(f"{key} is not a list of objects")
    return items


def named_by(items: list[dict], index, what: str) -> dict:
    """The item of `items` that a glTF index names."""
    if not (whole(index) and 0 <= index < len(items)):
        raise ValueError(f"{what} {index!r} names nothing")
    return items[index]


def scene_names(gltf: dict) -> set[str]:
    """The names of the nodes scene 0 reaches and of the materials their meshes draw: what the
    game spawns of the GLB. A GLB of a wrong shape raises ValueError."""
    nodes, meshes, materials = (objects(gltf, key) for key in ("nodes", "meshes", "materials"))
    pending = list(listed(named_by(objects(gltf, "scenes"), 0, "scene"), "nodes"))
    reached: set[int] = set()
    shown: list[dict] = []
    while pending:
        index = pending.pop()
        node = named_by(nodes, index, "node")
        if index in reached:
            raise ValueError(f"node {index} is reached twice")
        reached.add(index)
        shown.append(node)
        pending += listed(node, "children")
        if "mesh" in node:
            primitives = objects(named_by(meshes, node["mesh"], "mesh"), "primitives")
            shown += [named_by(materials, primitive["material"], "material")
                      for primitive in primitives if "material" in primitive]
    return names_of(shown)


def check_plants(plants, species: set[str], with_close: set[str],
                 problems: list[str]) -> dict[str, dict[str, int]]:
    where = f"{LAYOUT}: plants"
    if not isinstance(plants, list) or not plants:
        problems.append(f"{where}: not a non-empty list")
        return {}
    tally: dict[str, dict[str, int]] = {tier: {} for tier in (CLOSE, *TIERS)}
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
        tiers = (CLOSE, *TIERS) if name in with_close else TIERS
        if name not in with_close and has_close_entry(plant):
            problems.append(f"{label}: a close elevation or scale, and {name} has no close mesh")
        if check_plant_tiers(plant, tiers, label, problems):
            for tier in tiers:
                tally[tier][name] = tally[tier].get(name, 0) + 1
    return tally


def has_close_entry(plant: dict) -> bool:
    return any(isinstance(plant.get(key), dict) and plant[key].get(CLOSE) is not None
               for key in ("elevation", "scale"))


def check_plant_tiers(plant: dict, tiers: tuple[str, ...], label: str, problems: list[str]) -> bool:
    elevation, scale = plant.get("elevation"), plant.get("scale")
    valid = isinstance(elevation, dict) and isinstance(scale, dict)
    for tier in tiers:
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


def check_tier_scales(layout: dict, with_close: set[str], problems: list[str]) -> list[str]:
    """Refuses plants that change their size with their form, in a layout with sound species and plants;
    the species of several plants with a form that `is_uneven`."""
    scales: dict[str, list[tuple[str, dict]]] = {name: [] for name in with_close}
    for plant in layout["plants"]:
        if plant["species"] in with_close:
            scales[plant["species"]].append((plant["id"], plant["scale"]))
    uneven = []
    for name, plants in sorted(scales.items()):
        for tier in TIERS if plants else ():
            ratios = {ident: (scale[tier][0] / scale[CLOSE][0], scale[tier][1] / scale[CLOSE][1])
                      for ident, scale in plants}
            asked = asked_ratio(layout["species"][name], tier)
            usual = usual_ratio(ratios)
            check_ratios(f"{LAYOUT}: species: {name}: {tier}", ratios, usual, asked, problems)
            if len(plants) > 1 and name not in uneven and is_uneven(usual, asked):
                uneven.append(name)
    return uneven


def check_ratios(where: str, ratios: dict[str, Ratio], usual: Ratio, asked: Ratio, problems: list[str]) -> None:
    """The ratios of one form of a species, by plant: all `usual`, and that 1 or `asked`."""
    others = [ident for ident, ratio in ratios.items() if not same_ratio(ratio, usual)]
    if others:
        problems.append(f"{where}: {len(others)} of {len(ratios)} plants have another scale over the close one "
                        f"than the rest, {others[0]} first; the rest have {rounded(usual)}, "
                        f"the sizes ask {rounded(asked)}")
    if not (same_ratio(usual, (1.0, 1.0)) or same_ratio(usual, asked)):
        problems.append(f"{where}: the scale over the close one is {rounded(usual)}, not 1 or {rounded(asked)}")


def asked_ratio(bounds: dict, tier: str) -> Ratio:
    """The scale over the close one that brings the tier's form to the size of the close form."""
    return tuple(bounds[CLOSE][size] / bounds[tier][size] for size in ("radius", "height"))


def usual_ratio(ratios: dict[str, Ratio]) -> Ratio:
    """A ratio of the largest group: rounding only finds the group."""
    group = Counter(map(rounded, ratios.values())).most_common(1)[0][0]
    return next(ratio for ratio in ratios.values() if rounded(ratio) == group)


def is_uneven(usual: Ratio, asked: Ratio) -> bool:
    """Whether a form has the close one's scale and yet measures far more or less."""
    return (same_ratio(usual, (1.0, 1.0))
            and any(max(part, 1 / part) > NOTED_SIZE_GAP for part in asked))


def rounded(ratio: Ratio) -> Ratio:
    return tuple(round(part, 2) for part in ratio)


def same_ratio(one: Ratio, other: Ratio) -> bool:
    return all(abs(a / b - 1) <= SCALE_MARGIN for a, b in zip(one, other))


def check_counts(counts, tally: dict[str, dict[str, int]], close_tier: bool,
                 problems: list[str]) -> None:
    if not tally:
        return
    if not isinstance(counts, dict):
        problems.append(f"{LAYOUT}: counts is not an object")
        return
    if not close_tier and counts.get(CLOSE) is not None:
        problems.append(f"{LAYOUT}: counts.{CLOSE} without a close tier")
    for tier in (CLOSE, *TIERS) if close_tier else TIERS:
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


def subtraction_entries(subtractions):
    """Each entry of `subtractions.json` with its tier and place, as far as it can be read."""
    if not isinstance(subtractions, dict):
        return
    for tier in TIERS:
        entries = subtractions.get(tier)
        for index, entry in enumerate(entries if isinstance(entries, list) else ()):
            if isinstance(entry, dict):
                yield tier, index, entry


def subtracted_modules(subtractions) -> set[str]:
    """The modules `subtractions.json` names."""
    return {
        entry["module"]
        for _, _, entry in subtraction_entries(subtractions)
        if isinstance(entry.get("module"), str)
    }


def flowering_covers(flowering):
    """Each well-formed cover of `flowering.json` with its place."""
    keep = flowering.get("keep") if isinstance(flowering, dict) else None
    for index, cover in enumerate(keep if isinstance(keep, list) else ()):
        if (
            isinstance(cover, dict)
            and isinstance(cover.get("module"), str)
            and cover["module"]
            and isinstance(cover.get("cover"), str)
            and cover["cover"]
        ):
            yield index, cover["module"], cover["cover"]


def check_flowering(flowering, subtracted: set[str], register: CityRegister | None, problems: list[str]) -> str:
    keep = flowering.get("keep") if isinstance(flowering, dict) else None
    if not isinstance(keep, list):
        problems.append(f"{FLOWERING}: needs a keep list")
        return ""
    known = subtracted | set(register.modules if register else ())
    unknown = "is named by no subtraction" + (" and is no module of the city" if register else "")
    well_formed = {index: module for index, module, _ in flowering_covers(flowering)}
    for index in range(len(keep)):
        if index not in well_formed:
            problems.append(f"{FLOWERING}: keep[{index}] needs a module and a cover")
        elif well_formed[index] not in known:
            problems.append(f"{FLOWERING}: keep[{index}]: module {well_formed[index]!r} {unknown}")
    return f"{len(keep)} flowering covers kept"


def check_superseded(folder: Path, subtractions, flowering, problems: list[str]) -> None:
    """What the game would refuse, or keep standing whole beside the plants: an omit of a module
    with a cover, and a drawn replacement that is no GLB or lacks a cover."""
    covers: dict[str, list[str]] = {}
    for _, module, cover in flowering_covers(flowering):
        covers.setdefault(module, []).append(cover)
    for tier, index, entry in subtraction_entries(subtractions):
        label = f"{SUBTRACTIONS}: {tier}[{index}]"
        module = entry.get("module")
        kept = covers.get(module, []) if isinstance(module, str) else []
        if entry.get("action") == "omit" and kept:
            problems.append(f"{label}: {module} has a cover to keep, so it cannot be omitted")
        elif entry.get("action") == "replace" and tier == DRAWN_TIER:
            check_replacement(folder, entry.get("replacement"), kept, label, problems)


def check_replacement(folder: Path, replacement, covers: list[str], label: str, problems: list[str]) -> None:
    name = inside(replacement) if isinstance(replacement, str) else None
    if name is None or not (folder / name).is_file():
        return  # Reported where the replacement is named.
    try:
        shown = scene_names(glb_json((folder / name).read_bytes()))
    except ValueError as error:
        problems.append(f"{name}: {error}")
        return
    for cover in covers:
        if cover not in shown:
            problems.append(f"{label}: replacement {name} shows no cover {cover!r}")


def names_of(items: list[dict]) -> set[str]:
    return {item["name"] for item in items if isinstance(item.get("name"), str)}


def refuse_symlinks(folder: Path, problems: list[str]) -> None:
    """The folder and everything in it are real files and folders."""
    if folder.is_symlink():
        problems.append(f"{folder}: a symlink")
    for root, folders, files in os.walk(folder):
        for name in folders + files:
            path = Path(root, name)
            if path.is_symlink():
                problems.append(f"{path.relative_to(folder).as_posix()}: a symlink")


def read_register(city: Path, problems: list[str]) -> CityRegister | None:
    path = city / REGISTER
    if not path.is_file():
        problems.append(f"{city}: no city register {REGISTER}")
        return None
    data = path.read_bytes()
    try:
        modules = {row["id"]: row for row in strict_json(data.decode("utf-8"))["parts"]}
    except (ValueError, KeyError, TypeError) as error:
        problems.append(f"{REGISTER}: not a parts register: {error!r}")
        return None
    return CityRegister(city, hashlib.sha256(data).hexdigest(), modules)


def registered(row: dict, tier: str, key: str):
    """What the register says of a module's file of `tier`; None when it says nothing."""
    file = row.get(tier)
    return file.get(key) if isinstance(file, dict) else None


def check_against_city(register: CityRegister, layout, subtractions, flowering, problems: list[str]) -> None:
    """What only the city can tell: whether it is the city the plants were fitted to, with these
    module files and these covers."""
    if isinstance(layout, dict) and layout.get("city") != register.sha256:
        problems.append(f"{LAYOUT}: city is not the digest of the city's {REGISTER}")
    check_originals(register, subtractions, problems)
    check_covers(register, flowering, problems)


def check_originals(register: CityRegister, subtractions, problems: list[str]) -> None:
    for tier, index, entry in subtraction_entries(subtractions):
        module = entry.get("module")
        if not isinstance(module, str) or not module:
            continue
        label = f"{SUBTRACTIONS}: {tier}[{index}]"
        if module not in register.modules:
            problems.append(f"{label}: the city has no module {module!r}")
        elif entry.get("original_sha256") != registered(register.modules[module], tier, "sha256"):
            problems.append(f"{label}: original_sha256 is not that of the city's {tier} {module}")


def check_covers(register: CityRegister, flowering, problems: list[str]) -> None:
    """Every cover of a city module is there to be kept. A module the city does not have is
    reported where it is named."""
    shown: dict[str, set[str] | None] = {}
    for index, module, cover in flowering_covers(flowering):
        if module not in register.modules:
            continue
        if module not in shown:
            shown[module] = drawn_names(register, module, problems)
        if shown[module] is not None and cover not in shown[module]:
            problems.append(f"{FLOWERING}: keep[{index}]: the city's {module} shows no cover {cover!r}")


def drawn_names(register: CityRegister, module: str, problems: list[str]) -> set[str] | None:
    """The names that the module's file the game draws shows; None when that file cannot be
    read."""
    file = registered(register.modules[module], DRAWN_TIER, "file")
    path = None
    if isinstance(file, str):
        path = Path(os.path.normpath((register.folder / REGISTER).parent / file))
    if path is None or not path.is_relative_to(register.folder) or not path.is_file():
        problems.append(f"{REGISTER}: {module} has no {DRAWN_TIER} file in the city")
        return None
    try:
        return scene_names(glb_json(path.read_bytes()))
    except ValueError as error:
        problems.append(f"{path.relative_to(register.folder).as_posix()}: {error}")
        return None


def main(argv: list[str]) -> int:
    if len(argv) not in (2, 3):
        print("usage: check_garden_layout.py <gardens folder> [<city folder>]", file=sys.stderr)
        return 2
    city = Path(argv[2]) if len(argv) == 3 else None
    try:
        print(check(Path(argv[1]), city))
    except GardenReleaseInvalid as invalid:
        for problem in invalid.problems:
            print(f"check_garden_layout: {problem}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

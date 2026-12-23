"""Does the floor people walk on lie on something a person can stand on?

    python3 -B tools/check_city_walking_floor.py CITY [--heights FILE]

CITY is a city release, installed or a draft; `--heights` judges another heights.bin against the
same models. Every measured cell of heights.bin must have ground in the detail models at most
GAP_M under it, at the cell's own point. One cell without it fails the check, and the worst are
named. A release whose ground was lowered under an old floor fails here: people would walk in the
air. Read-only, about 5 seconds.

What it does not see:
- A floor in the air that hangs level with a roof, a rail, a ledge or an arch. Any surface of a
  ground material holds a cell, whatever part it belongs to and whichever way it faces, so single
  cells can pass by chance. A whole lowered place does not. Exactly upright faces and the parts in
  NOT_WALKED hold nobody.
- A floor sunk in the ground by up to GAP_M, or deeper as long as other ground lies at most GAP_M
  under it. Without that it fails like one in the air. The report counts the cells
  with ground between GAP_M and PERSON_M over them, without a limit, because steps and low edges
  beside a path are such cells too. Ground higher than PERSON_M over a cell is not even counted:
  it may be an arch.
- Between the cells' points, which stand 1 m apart.
- The gardens release, whose own models replace some of the city's at the higher settings.
- Whether a path leads over a cell, and how people look on it. That needs a walk.
"""
import argparse
from pathlib import Path
import re
import struct
import sys
from typing import NamedTuple

import numpy as np

from check_city_buildings import accessor, item, node_placed, read_detail
from check_city_full_release import PLACEMENT, decode, glb_chunks, load, require
from check_city_walk_grid import COLUMNS, NORTH, ROWS, WEST, cells
from rock_city_heights import MISSING

HEIGHTS = "heights.bin"
GAP_M = 0.3
PERSON_M = 1.8
# Models are stored in single precision: where two surfaces meet, a cell on the seam belongs to both.
SEAM_M = 0.001
WORST_SHOWN = 10
# What a person can stand on, by the words of the material's name. A leaf, a lamp or a pane holds
# nobody, and neither does a material this list does not know: its cells fail and get looked at.
GROUND = re.compile(
    r"\b(?:ashlar\d*|basalt\d*|brass|bronze|chalk|coping|crown|earth|floor|garden|grout|iron|lime"
    r"|limestone|paving|pavement|rift|sandstone|slate|step|stone|sunstone|travertine)\b",
    re.IGNORECASE)
# Parts that stand on the ground and are none, though their materials' names say so.
NOT_WALKED = frozenset({"stair-lanterns", "rc-37-west-cypresses", "rc-62-cliff-greenery",
                        "rc-63-east-cypresses"})


class Report(NamedTuple):
    measured: int
    floating: list   # (metres over the ground, or None without any; east; south), worst first
    sunk: int        # cells with ground less than PERSON_M over them


class Neighbours(NamedTuple):
    """For each cell the height of the nearest ground at or under its floor, and of the nearest
    over it. The floor reaches GAP_M up: ground that close is the floor's own."""
    under: np.ndarray
    over: np.ndarray


def ground_triangles(raw, name, translation):
    """The triangles of a model's ground materials, one array a primitive, in city metres."""
    doc, data = glb_chunks(raw, name)
    for node in doc["nodes"]:
        require(set(node) <= {"mesh", "name", "translation", "rotation", "scale"},
                f"unexpected node transform {name}")
        if "mesh" not in node:
            continue
        for primitive in item(doc["meshes"], node["mesh"])["primitives"]:
            require(primitive.get("mode", 4) == 4, f"non-triangle mode {name}")
            if not GROUND.search(item(doc["materials"], primitive["material"])["name"]):
                continue
            points = accessor(doc, data, primitive["attributes"]["POSITION"], True).astype(float)
            corners = accessor(doc, data, primitive["indices"], False).reshape(-1)
            yield (node_placed(points[corners], node) + translation).reshape(-1, 3, 3)


def cells_in_boxes(east, south):
    """Each pair (triangle, cell) whose cell lies in the triangle's box, as (triangle, row, column)."""
    first_column, first_row = (np.ceil(side.min(1) - SEAM_M).clip(0) for side in (east, south))
    last_column = np.floor(east.max(1) + SEAM_M).clip(None, COLUMNS - 1)
    last_row = np.floor(south.max(1) + SEAM_M).clip(None, ROWS - 1)
    wide, tall = last_column - first_column + 1, last_row - first_row + 1
    some = np.flatnonzero((wide > 0) & (tall > 0))
    wide, counts = wide[some].astype(int), (wide[some] * tall[some]).astype(int)
    triangle = np.repeat(some, counts)
    step = np.arange(counts.sum()) - np.repeat(np.cumsum(counts) - counts, counts)
    wide = np.repeat(wide, counts)
    return (triangle, first_row[triangle].astype(int) + step // wide,
            first_column[triangle].astype(int) + step % wide)


def nearest_on_edges(triangles, east, south):
    """For each triangle and its point the way across to its nearest edge, and the height there."""
    ways, heights = [], []
    for start, end in ((0, 1), (1, 2), (2, 0)):
        begin, run = triangles[:, start], triangles[:, end] - triangles[:, start]
        length = np.maximum(run[:, 0] ** 2 + run[:, 2] ** 2, 1e-12)
        along = ((east - begin[:, 0]) * run[:, 0] + (south - begin[:, 2]) * run[:, 2]) / length
        met = begin + run * along.clip(0, 1)[:, None]
        ways.append(np.hypot(met[:, 0] - east, met[:, 2] - south))
        heights.append(met[:, 1])
    nearest = np.argmin(ways, axis=0)[None]
    return (np.take_along_axis(np.array(ways), nearest, 0)[0],
            np.take_along_axis(np.array(heights), nearest, 0)[0])


def heights_at_cells(triangles):
    """Where each triangle passes over or under a cell's point, as (row, column, height)."""
    east, south = triangles[..., 0] - WEST, triangles[..., 2] - NORTH
    triangle, row, column = cells_in_boxes(east, south)
    (ax, bx, cx), (az, bz, cz) = east[triangle].T, south[triangle].T
    area = (bx - ax) * (cz - az) - (cx - ax) * (bz - az)
    upright = np.abs(area) < 1e-12
    area = np.where(upright, 1, area)
    a = ((bx - column) * (cz - row) - (cx - column) * (bz - row)) / area
    b = ((cx - column) * (az - row) - (ax - column) * (cz - row)) / area
    shares = np.stack([a, b, 1 - a - b], -1)
    inside = ~upright & (shares >= 0).all(-1)
    height = (shares * triangles[triangle, :, 1]).sum(-1)
    outside = np.flatnonzero(~upright & ~inside)
    way, height[outside] = nearest_on_edges(triangles[triangle[outside]],
                                            column[outside] + WEST, row[outside] + NORTH)
    inside[outside] = way <= SEAM_M
    return row[inside], column[inside], height[inside]


def neighbours(city, floor):
    """`floor` in metres, NaN where nothing is measured."""
    found = Neighbours(np.full(floor.shape, -np.inf), np.full(floor.shape, np.inf))
    for part in decode(load(city / PLACEMENT))["parts"]:
        if part["id"] in NOT_WALKED:
            continue
        for triangles in ground_triangles(read_detail(city, part), part["id"], part["translation"]):
            row, column, height = heights_at_cells(triangles)
            own = height <= floor[row, column] + GAP_M
            np.maximum.at(found.under, (row[own], column[own]), height[own])
            higher = height > floor[row, column] + GAP_M
            np.minimum.at(found.over, (row[higher], column[higher]), height[higher])
    return found


def audit(city, heights=None):
    """The floor of `city`, or the one in the file `heights`, against the city's own ground."""
    centimetres = cells(load(heights or city / HEIGHTS), HEIGHTS)
    measured = centimetres != MISSING
    require(measured.any(), "no measured floor")
    floor = np.where(measured, centimetres / 100, np.nan)
    ground = neighbours(city, floor)
    gap = np.where(measured, floor - ground.under, 0).round(3)  # The floor is stored in centimetres.
    floating = [(float(gap[row, column]) if np.isfinite(gap[row, column]) else None,
                 int(column) + WEST, int(row) + NORTH) for row, column in np.argwhere(gap > GAP_M)]
    floating.sort(key=lambda cell: (cell[0] is not None, -(cell[0] or 0), cell[1:]))
    sunk = np.count_nonzero(measured & (ground.over < floor + PERSON_M))
    return Report(int(np.count_nonzero(measured)), floating, int(sunk))


def described(cell):
    metres, east, south = cell
    return f"({east}, {south}) " + ("no ground" if metres is None else f"{metres:.2f} m")


def main():
    parser = argparse.ArgumentParser(description=__doc__,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("city", type=Path)
    parser.add_argument("--heights", type=Path, help="judge this heights.bin instead of the city's")
    args = parser.parse_args()
    try:
        report = audit(args.city.resolve(strict=True), args.heights)
    except (OSError, ValueError, LookupError, TypeError, struct.error) as error:
        print(f"Walking floor not judged: {error}", file=sys.stderr)
        return 1
    print(f"{report.measured} cells measured. {report.sunk} "
          f"({report.sunk / report.measured:.2%}) have ground less than {PERSON_M} m over them: "
          "counted, not judged.")
    if report.floating:
        worst = ", ".join(map(described, report.floating[:WORST_SHOWN]))
        print(f"Walking floor failed: {len(report.floating)} cells "
              f"({len(report.floating) / report.measured:.2%}) have no ground within {GAP_M} m under "
              f"them. Worst, as (east, south) and height over the ground: {worst}. If a surface is "
              "there, its material's name may be new to GROUND.", file=sys.stderr)
        return 1
    print(f"Walking floor OK: every cell has ground within {GAP_M} m under it. "
          "Offline only: how people walk there needs a walk.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

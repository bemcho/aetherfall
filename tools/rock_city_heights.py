"""Convert Rock City's routes.npz into a private StreetGrid height table.

Run with Python and NumPy, passing routes.npz and a new output file in a
private directory outside the checkout. The headerless table contains one
little-endian signed 16-bit value per cell. Rows run north to south and columns
run west to east, with the same northwest sample and dimensions as the source.
Consumers need the column count and northwest coordinate from the source
shape and matching route metadata.

Heights are metres relative to the city root. Convert to centimetres in
float64 and round to the nearest integer, with ties to even. Decode -32768
as a missing cell (None for StreetGrid) and divide other values by 100.
"""

import argparse
import os
from pathlib import Path
from tempfile import NamedTemporaryFile
from zipfile import BadZipFile

import numpy as np


CENTIMETRES_PER_METRE = 100
MISSING = -32768
MAX_HEIGHT_CM = 32767


def encode_heights(height, direction):
    """Validate the source grid and encode its cells in row order."""
    if height.ndim != 2 or not height.size or height.dtype.kind != "f":
        raise ValueError("height must be a nonempty two-dimensional floating-point array")
    if direction.shape != height.shape or direction.dtype.kind not in "iu":
        raise ValueError("direction must be an integer array with the height shape")
    if np.isinf(height).any():
        raise ValueError("height must contain only finite values and NaN")

    present = np.isfinite(height)
    if not np.array_equal(present, direction != 0):
        raise ValueError("finite height cells must match nonzero direction cells")
    if not present.any():
        raise ValueError("height must contain at least one street cell")

    with np.errstate(over="ignore"):
        rounded = np.rint(height[present].astype(np.float64) * CENTIMETRES_PER_METRE)
    if (rounded <= MISSING).any() or (rounded > MAX_HEIGHT_CM).any():
        raise ValueError("rounded height must fit in -32767 to 32767 centimetres")

    table = np.full(height.shape, MISSING, dtype="<i2")
    table[present] = rounded
    return table.tobytes(order="C")


def write_height_table(routes_path, output_path):
    """Convert a routes archive and publish a complete file at a new path."""
    archive = np.load(routes_path, allow_pickle=False)
    if isinstance(archive, np.ndarray):
        raise ValueError("input must be a routes .npz archive")
    with archive:
        if not {"height", "direction"}.issubset(archive.files):
            raise ValueError("routes archive must contain height and direction arrays")
        table = encode_heights(archive["height"], archive["direction"])

    # The temporary file is private and the link never replaces an existing path.
    with NamedTemporaryFile(dir=output_path.parent) as output:
        output.write(table)
        output.flush()
        os.link(output.name, output_path)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("routes", type=Path, help="input routes.npz archive")
    parser.add_argument("output", type=Path, help="new height table in a private directory")
    args = parser.parse_args()
    try:
        write_height_table(args.routes, args.output)
    except (OSError, EOFError, ValueError, BadZipFile) as exc:
        parser.exit(1, f"{parser.prog}: {exc}\n")


if __name__ == "__main__":
    main()

"""Bake the Table's original relief swatches and encode six mipmapped KTX2 maps."""

import argparse
import os
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image

from palette import ATLASES, GUTTER, SIZE, TILE

INNER = TILE - 2 * GUTTER
Y, X = np.mgrid[:INNER, :INNER].astype(np.float32) / INNER


def noise(rng, width, height):
    lattice = rng.uniform(-1, 1, (height, width)).astype(np.float32)
    return np.asarray(
        Image.fromarray(lattice).resize((INNER, INNER), Image.Resampling.BICUBIC)
    )


def masonry_joints(style, wear):
    rows, columns = {"wall": (4, 3), "paving": (4, 4), "roof": (7, 3)}[style]
    row = np.floor(Y * rows)
    u = (X * columns + row * 0.5 + wear * 0.012) % 1
    v = (Y * rows + wear * 0.017) % 1
    distance = np.minimum(
        np.minimum(u, 1 - u) / columns, np.minimum(v, 1 - v) / rows
    )
    bevel = np.clip((distance - 0.002) * 112, 0, 1)
    relief = bevel * bevel * (3 - 2 * bevel)
    block = np.sin(
        row * 53.76 + np.floor(X * columns + row * 0.5) * 87.12
    )
    return relief, block, distance


def bake_swatch(swatch, rng):
    _, color, roughness, metallic, style = swatch
    broad = noise(rng, 9, 10)
    grain = noise(rng, 70, 67)
    fine = rng.uniform(-1, 1, X.shape).astype(np.float32)
    wear = 0.55 * broad + 0.29 * grain + 0.16 * fine
    taper = 1 - 0.28 * Y
    light = 1 + wear * 0.16
    relief = grain * 0.21 + fine * 0.032
    cavity = np.maximum(0, -wear) * 0.12

    if style in {"wall", "paving", "roof"}:
        bevel, block, distance = masonry_joints(style, grain)
        light *= 0.77 + 0.23 * bevel + 0.085 * block
        relief += bevel * (1.45 if style == "roof" else 1.1)
        cavity += 0.31 * np.exp(-distance * 133)
    elif style == "rock":
        strata = np.sin(27 * X - 11 * Y + broad * 1.6)
        seams = np.clip((np.abs(strata) - 0.94) * 14, 0, 1)
        light *= (1 - 0.17 * seams + 0.08 * strata) * taper
        relief += strata * 0.45 - seams * 0.16
        cavity += seams * 0.18
    elif style in {"brass", "iron", "glass", "timber"}:
        streaks = noise(rng, 88, 5)
        light *= 1 + streaks * (0.18 if style == "timber" else 0.065)
        relief += streaks * 0.17
        if style == "glass":
            light *= 0.75 + 0.36 * (1 - Y) + 0.17 * np.sin(np.pi * X)
            relief *= 0.27
        elif style == "brass":
            tarnish = np.clip((-wear - 0.1) * 1.55, 0, 0.55)
            light *= 1 - 0.38 * tarnish
            roughness += 0.2 * tarnish
    elif style == "cloth":
        weave = np.sin(615 * X) * np.sin(615 * Y)
        light *= 1 + 0.052 * weave
        relief += 0.086 * weave
    elif style == "leaves":
        sprays = noise(rng, 116, 46)
        light *= 1 + 0.25 * sprays
        relief += 0.34 * sprays
        cavity += np.clip(-sprays, 0, 1) * 0.19

    dy, dx = np.gradient(relief)
    length = np.sqrt(1 + dx * dx + dy * dy)
    # OpenGL normal convention: +Y points up the atlas, opposite image rows.
    normal = np.stack((-dx / length, dy / length, 1 / length), axis=-1)
    orm = np.stack(
        (1 - cavity, roughness + wear * 0.065, np.full_like(X, metallic)),
        axis=-1,
    )
    return {
        "base": light[:, :, None] * np.asarray(color) / 255,
        "normal": normal * 0.5 + 0.5,
        "orm": orm,
    }


def bake_atlas(swatches, seed):
    rng = np.random.default_rng(seed)
    sheets = {
        channel: np.empty((SIZE, SIZE, 3), dtype=np.uint8)
        for channel in ("base", "normal", "orm")
    }
    for index, swatch in enumerate(swatches):
        x, y = index % 4 * TILE, index // 4 * TILE
        for channel, values in bake_swatch(swatch, rng).items():
            pixels = np.rint(np.clip(values, 0, 1) * 255).astype(np.uint8)
            sheets[channel][y : y + TILE, x : x + TILE] = np.pad(
                pixels, ((GUTTER, GUTTER), (GUTTER, GUTTER), (0, 0)), mode="edge"
            )
    return sheets


def encode(source, target, channel):
    fmt = "bc5" if channel == "normal" else "bc7e_bc7"
    color_space = "srgb" if channel == "base" else "linear"
    command = [
        os.environ.get("CTT", "ctt"),
        str(source),
        "-o",
        str(target),
        "-f",
        fmt,
        "--ic",
        color_space,
        "--input-alpha",
        "opaque",
        "--mipmap",
        "--quality",
        "basic",
        "--threads",
        "1",
        "--zstd=19",
    ]
    if channel != "normal":
        command.extend(["--mipmap-filter", "lanczos3"])
    if channel == "orm":
        command.extend(["--bc7e-opts", "perceptual=false"])
    subprocess.run(command, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=Path(__file__).resolve().parent)
    parser.add_argument("--preview-pngs", type=Path)
    args = parser.parse_args()
    target = args.out / "textures"
    target.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="table-atlases-") as scratch:
        sources = args.preview_pngs or Path(scratch)
        sources.mkdir(parents=True, exist_ok=True)
        for seed, (atlas, swatches) in enumerate(ATLASES.items(), start=140):
            for channel, pixels in bake_atlas(swatches, seed).items():
                source = sources / f"{atlas}_{channel}.png"
                Image.fromarray(pixels).save(source)
                encode(source, target / f"{source.stem}.ktx2", channel)


if __name__ == "__main__":
    main()

"""Bake the maps of the Ultra cloud sea into assets/art/home/cloud_sea/, as KTX2 files with their mips.

    python3 -B tools/bake_cloud_sea.py                     the clouds: random numbers with fixed seeds, nothing else
    python3 -B tools/bake_cloud_sea.py --city CITY_FOLDER  the island's outline, from an installed city release

Lengths are metres from the city root, x east and z south. home_cloud_sea.wesl reads the maps:

heads      128 cubed, RGBA8, seamless. Round heads at 5, 12 and 27 cells a side, and a fractal for torn edges.
cloud_map  1024 squared, half floats, seamless over FIELD_TILE_M: where the sea's clouds stand.
           r height of the top over the sea's base, or minus the way to the nearest cloud in a gap
           g cosine of the slope   b how torn the cloud is   a its size: 0 a small puff, 1 a tower
tops       1024 squared, half floats, over [-RING_HALF_M, RING_HALF_M]: the ring's towers, as cloud_map's r.
deck       The same square: how closed the upper cloud is. 0 its edge, 1 closed, up to 1.6 over a tower.
           RGBA of these two are one ring at four storm values (STORM_KEYS).
extra      The same square, RGBA8: r cosine of the towers' slope, g rain, b which parts of the sea stand higher,
           a a slow noise.
outline    1024 squared, half floats, over [-OUTLINE_HALF_M, OUTLINE_HALF_M]: metres to the island's outline at
           the four heights OUTLINE_PLANES_M, negative inside.
"""
import argparse
from dataclasses import dataclass, replace
import hashlib
import json
from multiprocessing import get_context
from pathlib import Path
import struct

import numpy as np
from scipy.ndimage import distance_transform_edt, gaussian_filter, grey_opening, maximum_filter
from scipy.spatial import cKDTree

FOLDER = Path(__file__).resolve().parents[1] / "assets/art/home/cloud_sea"
PROCESSES = 4

FIELD_SEED = 2212
HEADS_SIDE = 128
FIELD_SIDE = 1024
FIELD_TILE_M = 6144.0
FIELD_TEXEL_M = FIELD_TILE_M / FIELD_SIDE
FIELD_STEEPEST = 2.6  # metres up per metre: the shader's hops toward the sea rely on it

RING_SEED = 5512
RING_SIDE = 1024
RING_HALF_M = 12288.0
RING_TEXEL_M = 2 * RING_HALF_M / RING_SIDE
STORM_KEYS = (0.0, 1 / 3, 2 / 3, 1.0)
CLEAR_M = 2900.0            # nothing of a tower or of the upper cloud stands nearer to the island's middle
VAULT_FOOT_M = 4100.0       # from here inward the storm's upper cloud climbs over the cameras
TOWER_STEEPEST = 5.5        # metres up per metre: the hops toward the towers rely on it
DECK_STEEPEST = 1 / 420     # cover per metre: the hops toward the upper cloud rely on it
SEA_BASE_M = -300.0
DECK_MID_M, DECK_SINKS_M, DECK_WAVES_M, DECK_THICK_M = 850.0, 110.0, 330.0, 105.0  # as slab_at in the shader

OUTLINE_SIDE = 1024
OUTLINE_HALF_M = 2048.0
OUTLINE_PLANES_M = (-105.0, -55.0, 2.0, 60.0)
# The parts of the city that are its rock.
ROCK = ("island", "cliff", "street-slopes-and-retaining-edges", "understory", "rc-18-front-cliff-seam")
REGISTER = "release-2c4e6706/parts.json"
FLOOR = "heights.bin"


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def lerp(a, b, t):
    return a + (b - a) * t


def fractal(rng, side, dims, slope, lowest=2.0):
    """Seamless noise, 0 to 1 with a mean of a half."""
    freq = np.sqrt(sum(f ** 2 for f in np.meshgrid(*[np.fft.fftfreq(side) * side] * dims)))
    shape = np.where(freq >= lowest, np.maximum(freq, 1.0) ** -slope, 0.0)
    field = np.fft.ifftn(np.fft.fftn(rng.standard_normal((side,) * dims)) * shape).real
    return np.clip(0.5 + 0.2 * field / field.std(), 0, 1).astype(np.float32)


def limit_slope(field, step, settled):
    """Lowers whatever stands more than `step` a texel over its neighbours. The map wraps."""
    while True:
        lower = field
        for axis in (0, 1):
            for way in (-1, 1):
                lower = np.minimum(lower, np.roll(field, way, axis) + step)
                for side in (-1, 1):
                    lower = np.minimum(lower, np.roll(np.roll(field, way, 0), side, 1) + step * np.sqrt(2))
        if np.abs(lower - field).max() < settled:
            return lower
        field = lower


# ---- The round heads ------------------------------------------------------------------------------------


def round_heads(cells, rng):
    """1 at the middle of the largest heads, 0 in the deepest folds between them."""
    grid = np.stack(np.meshgrid(*[np.arange(cells)] * 3, indexing="ij"), -1).reshape(-1, 3)
    centres = (grid + rng.random((len(grid), 3))) / cells
    radius = rng.uniform(0.62, 1.12, len(grid)) / cells
    at = (np.arange(HEADS_SIDE) + 0.5) / HEADS_SIDE
    points = np.stack(np.meshgrid(at, at, at, indexing="ij"), -1).reshape(-1, 3)
    gap, index = cKDTree(centres, boxsize=1.0).query(points, k=10, workers=PROCESSES)
    dome = np.sqrt(np.maximum(radius[index] ** 2 - gap ** 2, 0.0)).max(axis=1)
    return (dome / (1.12 / cells)).reshape((HEADS_SIDE,) * 3).astype(np.float32)


def heads(rng):
    return np.stack([round_heads(cells, rng) for cells in (5, 12, 27)] + [fractal(rng, HEADS_SIDE, 3, 2.4)], -1)


# ---- Where the sea's clouds stand -----------------------------------------------------------------------


def paint_lobe(tops, size, centre, radius, height, own_size):
    """One round lobe, kept where it stands higher than what is there."""
    reach = int(radius / FIELD_TEXEL_M) + 2
    column, row = (int(v / FIELD_TEXEL_M) for v in centre)
    x = np.arange(column - reach, column + reach + 1)
    z = np.arange(row - reach, row + reach + 1)
    away = np.hypot((x + 0.5) * FIELD_TEXEL_M - centre[0],
                    ((z + 0.5) * FIELD_TEXEL_M - centre[1])[:, None]) / radius
    dome = height * np.sqrt(np.maximum(1.0 - away ** 2, 0.0))
    pick = np.ix_(z % FIELD_SIDE, x % FIELD_SIDE)
    higher = dome > tops[pick]
    tops[pick] = np.where(higher, dome, tops[pick])
    size[pick] = np.where(higher, own_size, size[pick])


def paint_cloud(tops, size, rng, centre, radius, height, own_size, lobes):
    """A cloud is a heap of lobes, highest near its middle, longer than wide."""
    turn, longer = rng.uniform(0, np.pi), rng.uniform(1.0, 1.7)
    along = np.array((np.cos(turn), np.sin(turn)))
    across = np.array((-along[1], along[0]))
    for _ in range(lobes):
        off = np.sqrt(rng.random()) * 0.85
        angle = rng.uniform(0, 2 * np.pi)
        at = centre + radius * off * (along * np.cos(angle) * longer + across * np.sin(angle) / longer)
        paint_lobe(tops, size, at, radius * rng.uniform(0.34, 0.62),
                   height * (1.0 - 0.72 * off) * rng.uniform(0.7, 1.05), own_size)


def crowded_places(rng, crowd, count):
    """`count` places, likelier where `crowd` is high."""
    found = []
    while len(found) < count:
        at = rng.random((count * 60, 2)) * FIELD_TILE_M
        texel = (at / FIELD_TEXEL_M).astype(int) % FIELD_SIDE
        kept = rng.random(len(at)) < crowd[texel[:, 1], texel[:, 0]]
        found.extend(at[kept][:count - len(found)])
    return np.array(found)


def heap_clouds(rng):
    """Few large clouds, more middling ones and many puffs: their tops and the size each texel belongs to."""
    tops = np.zeros((FIELD_SIDE, FIELD_SIDE))
    size = np.zeros_like(tops)
    # Streets and calm places: the crowd noise says where many clouds stand together.
    crowd = np.clip((fractal(rng, FIELD_SIDE, 2, 2.2, 3.0) - 0.36) * 2.6, 0.02, 1.0)
    for at in crowded_places(rng, crowd ** 1.6, 58):
        radius = rng.uniform(150, 260)
        paint_cloud(tops, size, rng, at, radius, radius * rng.uniform(1.35, 1.95), 1.0, rng.integers(14, 24))
    for at in crowded_places(rng, crowd, 430):
        radius = rng.uniform(65, 135)
        paint_cloud(tops, size, rng, at, radius, radius * rng.uniform(0.8, 1.5), 0.5, rng.integers(7, 13))
    near = np.clip(gaussian_filter((tops > 0).astype(float), 14, mode="wrap") * 2.2, 0.10, 0.85)
    for at in crowded_places(rng, near * np.clip(crowd + 0.25, 0, 1), 4200):
        radius = min(20.0 * rng.random() ** -0.40, 62.0)
        paint_cloud(tops, size, rng, at, radius, 18.0 + radius * rng.uniform(0.9, 1.9), 0.0, rng.integers(3, 7))
    return limit_slope(tops, FIELD_STEEPEST * FIELD_TEXEL_M, 0.05), size


def surface_of(tops, blur):
    """The tops, and in the gaps minus the way to the nearest cloud."""
    inside = tops > 1.0
    away = distance_transform_edt(~np.pad(inside, 128, mode="wrap"))[128:-128, 128:-128] * FIELD_TEXEL_M
    return np.where(inside, gaussian_filter(np.where(inside, tops, 0.0) if blur > 0.5 else tops, blur, mode="wrap"),
                    -np.minimum(away, 400.0))


def slopes(surface):
    """Metres up per metre, south and east."""
    wide = np.pad(surface, 2, mode="wrap")
    return (np.gradient(wide, FIELD_TEXEL_M, axis=axis)[2:-2, 2:-2] for axis in (0, 1))


def cosine_of(surface):
    south, east = slopes(surface)
    slope = np.sqrt(gaussian_filter(east * east + south * south, 1.5, mode="wrap"))
    return 1.0 / np.sqrt(1.0 + slope ** 2)


def torn_of(surface, size, rng):
    """Some puffs as a whole, and every cloud on its lee side: the wind blows to +x, -z."""
    south, east = slopes(gaussian_filter(np.maximum(surface, 0.0), 5, mode="wrap"))
    lee = np.clip(-(east * 0.94 - south * 0.35) * 0.9 - 0.25, 0, 1)
    old = np.clip((fractal(rng, FIELD_SIDE, 2, 1.4, 12.0) - 0.40) * 4.0, 0, 1)
    torn = np.clip(np.maximum(lee * 0.75, old * (1.0 - 0.75 * size)), 0, 1)
    return gaussian_filter(torn, 2.5, mode="wrap")


def cone_clouds(rng):
    tops, size = heap_clouds(rng)
    inside = tops > 1.0
    surface = surface_of(tops, 0.8)
    torn = torn_of(surface, size, rng)
    size = gaussian_filter(size * inside, 2.5, mode="wrap") / np.maximum(
        gaussian_filter(inside.astype(float), 2.5, mode="wrap"), 0.05)
    return np.stack([surface, cosine_of(surface), torn, np.clip(size, 0, 1)], -1).astype(np.float32)


TALL_M = 170.0  # a top higher than this is a small tower, and the slope limit has cut it to a cone
TIP_M = 60.0    # whatever is narrower than twice this at its top goes


def raise_turret(tops, x, z, radius, crest):
    reach = int(radius / FIELD_TEXEL_M) + 1
    columns = np.arange(int(x / FIELD_TEXEL_M) - reach, int(x / FIELD_TEXEL_M) + reach + 1)
    rows = np.arange(int(z / FIELD_TEXEL_M) - reach, int(z / FIELD_TEXEL_M) + reach + 1)
    away = np.hypot((columns + 0.5) * FIELD_TEXEL_M - x, ((rows + 0.5) * FIELD_TEXEL_M - z)[:, None])
    pick = np.ix_(rows % FIELD_SIDE, columns % FIELD_SIDE)
    dome = crest - radius + np.sqrt(np.maximum(radius ** 2 - away ** 2, 0.0))
    tops[pick] = np.maximum(tops[pick], np.where(away < radius, dome, 0.0))


def with_turrets(cones, rng):
    """The same clouds, their tall tops built anew: one high round turret and three or four lower ones beside it,
    instead of the bare cones the slope limit left. The limit still holds."""
    tops = np.maximum(cones[..., 0], 0.0).astype(np.float64)
    peaks = np.argwhere((tops == maximum_filter(tops, 25, mode="wrap")) & (tops > TALL_M))
    span = np.arange(-int(TIP_M / FIELD_TEXEL_M), int(TIP_M / FIELD_TEXEL_M) + 1) * FIELD_TEXEL_M
    blunt = grey_opening(tops, footprint=np.hypot(span, span[:, None]) <= TIP_M, mode="wrap")
    new = np.maximum(blunt, np.minimum(tops, TALL_M))
    for row, column in peaks:
        x, z, high = (column + 0.5) * FIELD_TEXEL_M, (row + 0.5) * FIELD_TEXEL_M, tops[row, column]
        raise_turret(new, x, z, high * rng.uniform(0.23, 0.30), high * rng.uniform(0.92, 0.98))
        lean, side, level = rng.uniform(0, 2 * np.pi), rng.choice((-1, 1)), 1.0
        for k in range(rng.integers(3, 5)):
            level -= rng.uniform(0.10, 0.20)
            angle, off = lean + side * 1.35 * k + rng.normal(0, 0.3), high * rng.uniform(0.32, 0.50)
            raise_turret(new, x + off * np.cos(angle), z + off * np.sin(angle), high * rng.uniform(0.17, 0.25),
                         high * level)
    surface = surface_of(limit_slope(new, FIELD_STEEPEST * FIELD_TEXEL_M, 0.05), 0.5)
    changed = gaussian_filter((np.abs(surface - cones[..., 0]) > 0.5).astype(float), 2, mode="wrap") > 0.01
    cosine = np.where(changed, cosine_of(surface), cones[..., 1])
    return np.stack([surface, cosine, cones[..., 2], cones[..., 3]], -1).astype(np.float32)


# ---- The ring of towers and the upper cloud -------------------------------------------------------------

GIRTH = 0.72                # a great tower's core: its radius over its height, at least
CROWN = 0.42                # a turret's outline: 0.5 an ellipse, less a flatter crown over steeper walls
SLIM_GREAT, SLIM = 2.4, 1.5  # a turret's height over its radius, at most
NECK, NECK_WIDE = 0.55, 0.62  # the cover the upper cloud gains over a tower, and that neck's width against the body
NECK_STORM = 0.67           # under the storm's closed ceiling it hangs down wider
SHEET_M = 1350.0            # an anvil is a wide sheet or none: no small cap on a stalk
HOLDS_M = (220.0, 480.0)    # a body this wide under the upper cloud carries none of its anvil, all of it


@dataclass
class Tower:
    x: float
    z: float
    radius: float
    height: float  # over the sea's base
    rank: float    # the storm number at which it stands half grown; below 0: in fair weather too
    anvil: float   # metres its top spreads, 0 for one that never reaches the upper cloud
    turn: float    # the way the anvil is drawn out


@dataclass(frozen=True)
class Band:
    inner: float
    outer: float
    towers: int
    fair: int      # of those, how many stand in fair weather
    lowest: float
    highest: float


GREAT = (Band(4450, 5300, 11, 3, 1080, 1230), Band(5700, 7700, 16, 5, 1090, 1330), Band(8100, 11100, 24, 8, 1130, 1420))
MIDDLE = (Band(3300, 4600, 20, 7, 380, 760), Band(4600, 7600, 42, 15, 420, 900), Band(7600, 11300, 60, 22, 450, 980))


def ring_places(rng, band, taken, apart):
    """Places in a band, evenly round the circle with a loose hand, none too near another."""
    found = []
    for k in range(band.towers):
        for tries in range(400):
            loose = 0.55 + tries / 200
            angle = 2 * np.pi * (k + 0.5 + rng.uniform(-loose, loose)) / band.towers
            r = np.sqrt(rng.uniform(band.inner ** 2, band.outer ** 2))
            at = np.array((r * np.sin(angle), -r * np.cos(angle)))
            if all(np.hypot(*(at - other)) > apart for other in taken + found):
                break
        found.append(at)
    return found


def ranks(rng, band):
    """Which stand in fair weather (every few round the circle) and when the others come."""
    rank = rng.permutation(np.linspace(0.12, 0.92, band.towers))
    rank[(np.arange(band.fair) * band.towers / band.fair + rng.uniform(0, 1)).astype(int) % band.towers] = -1.0
    return rank


def place_towers(rng):
    found, great = [], []
    for band in GREAT:
        places = ring_places(rng, band, great, 0.16 * (band.inner + band.outer))
        great += places
        for at, rank in zip(places, ranks(rng, band)):
            size = rng.uniform(0.8, 1.25)
            tangent = np.arctan2(at[0], -at[1]) + np.pi / 2
            found.append(Tower(*at, 470 * size, rng.uniform(band.lowest, band.highest), rank,
                               rng.uniform(1000, 1650) * size, tangent + rng.uniform(-0.5, 0.5)))
    for band in MIDDLE:
        places = ring_places(rng, band, great, 520)
        for at, rank in zip(places, ranks(rng, band)):
            tall = band.lowest + (band.highest - band.lowest) * rng.random() ** 1.7
            found.append(Tower(*at, tall * rng.uniform(0.55, 0.85), tall, rank, 0.0, 0.0))
    for tower in found:  # the storm's own low towers stay low near the island: they must not hide the great ones
        if tower.rank > 0 and tower.anvil == 0 and np.hypot(tower.x, tower.z) < 5000:
            tower.height *= 0.62
            tower.radius *= 0.80
    return found


def grown(tower, storm):
    """0 not there, 1 full grown."""
    return float(smooth(tower.rank - 0.24, tower.rank + 0.24, storm))


def turrets(rng, tower):
    """A tower is a heap of turrets: the core, shoulders about it, and low puffs at its foot.
    Each is (dx, dz, radius, share of the height)."""
    out = [(0.0, 0.0, 0.90, 1.0)]

    def add(angle, off, radius, share):
        out.append((off * np.cos(angle), off * np.sin(angle), radius, share))

    lean = rng.uniform(0, 2 * np.pi)
    for k in range(3 if tower.anvil else 1):  # the trunk: no tower is one lonely turret
        add(lean + 2.1 * k + rng.normal(0, 0.4), rng.uniform(0.35, 0.65), rng.uniform(0.62, 0.85), rng.uniform(0.80, 0.98))
    for _ in range(rng.integers(3, 6)):       # shoulders close to the top, mostly on one side
        add(lean + rng.normal(0, 0.9), rng.uniform(0.45, 1.05), rng.uniform(0.45, 0.75), rng.uniform(0.60, 0.95))
    for _ in range(rng.integers(9, 15)):
        add(rng.uniform(0, 2 * np.pi), rng.uniform(0.7, 1.5), rng.uniform(0.35, 0.62), rng.uniform(0.30, 0.72))
    for _ in range(rng.integers(8, 15)):
        add(rng.uniform(0, 2 * np.pi), rng.uniform(1.1, 1.9), rng.uniform(0.25, 0.6), rng.uniform(0.12, 0.34))
    return out


def stepped(rng, heap):
    """The same heap with a few stout turrets side by side at its top, each clearly lower than the last. Shoulders
    that fall away evenly made a smooth cone."""
    core, *others = heap
    low = [part for part in others if part[3] < 0.60]
    lean = np.arctan2(sum(part[1] for part in others), sum(part[0] for part in others))
    out = [(*core[:2], 0.80, 1.0)]
    level, side = 1.0, rng.choice((-1, 1))
    for k in range(rng.integers(3, 5)):
        level -= rng.uniform(0.09, 0.19)
        angle, off = lean + side * (0.5 + 1.25 * k) + rng.normal(0, 0.25), rng.uniform(0.62, 0.95)
        out.append((off * np.cos(angle), off * np.sin(angle), rng.uniform(0.48, 0.70), level))
    return out + low


def ring_radius():
    """Metres of every texel from the island's middle."""
    span = (np.arange(RING_SIDE) + 0.5) * RING_TEXEL_M - RING_HALF_M
    return np.hypot(span, span[:, None])


def window(x, z, reach):
    """The texels within `reach` of a place that lie on the map, and how far off they are."""
    column, row = ((v + RING_HALF_M) / RING_TEXEL_M for v in (x, z))
    n = int(reach / RING_TEXEL_M) + 2
    columns = np.arange(max(int(column) - n, 0), min(int(column) + n + 1, RING_SIDE))
    rows = np.arange(max(int(row) - n, 0), min(int(row) + n + 1, RING_SIDE))
    return (np.ix_(rows, columns), (columns + 0.5 - column) * RING_TEXEL_M,
            ((rows + 0.5 - row) * RING_TEXEL_M)[:, None])


def tops_at(storm, found, heaps):
    tops = np.zeros((RING_SIDE, RING_SIDE))
    for tower, heap in zip(found, heaps):
        share = grown(tower, storm)
        if share <= 0.02:
            continue
        wide = tower.radius * (0.55 + 0.45 * share)
        for dx, dz, radius, tall in heap:
            r = max(radius * wide, 1.6 * RING_TEXEL_M)
            x, z = tower.x + dx * wide, tower.z + dz * wide
            if np.hypot(x, z) - r < CLEAR_M + 2 * RING_TEXEL_M:
                continue
            pick, east, south = window(x, z, r)
            slim = SLIM_GREAT if tall > 0.55 and tower.anvil else SLIM
            dome = min(tower.height * tall * share, slim * r + 40) * np.maximum(
                1 - (east * east + south * south) / (r * r), 0) ** CROWN
            tops[pick] = np.maximum(tops[pick], dome)
    # No spikes: whatever is narrower than some 270 m at the top is rounded off.
    disc = np.hypot(*np.mgrid[-5:6, -5:6]) <= 5.6
    step = TOWER_STEEPEST * RING_TEXEL_M
    tops = limit_slope(gaussian_filter(grey_opening(tops, footprint=disc), 0.8), step, step * 1e-3)
    inside = tops > 1.0
    away = distance_transform_edt(~inside) * RING_TEXEL_M
    return np.where(inside, gaussian_filter(tops, 0.6), -np.minimum(away, 1500.0)).astype(np.float32)


@dataclass(frozen=True)
class Noise:
    torn: np.ndarray
    streets: np.ndarray
    slow: np.ndarray


def underside(storm, slow):
    """Metres over the sea's base at which a closed sheet of the upper cloud begins."""
    middle = DECK_MID_M - DECK_SINKS_M * smooth(0.1, 1.0, storm) + DECK_WAVES_M * (slow - 0.5)
    return middle - 0.95 * DECK_THICK_M - SEA_BASE_M


def body_width(tower, tops, level):
    """How wide the tower's own body is at `level`: metres across a circle of the same area."""
    pick, x, z = window(tower.x, tower.z, 1.3 * tower.radius)
    inside = (tops[pick] > level[pick]) & (np.hypot(x, z) < 1.3 * tower.radius)
    return 2 * np.sqrt(inside.sum() * RING_TEXEL_M ** 2 / np.pi)


def deck_rim(storm, noise):
    """Metres from the city's middle to the upper cloud's torn rim: over the city it is clear."""
    reach = 1900 - 1450 * smooth(0.5, 1.0, storm)
    return CLEAR_M + 60 + reach * smooth(0.30, 0.75, 0.75 * noise.streets + 0.25 * noise.torn)


def add_anvil(cover, tower, share, body, closed, torn):
    """The sheet a tower opens into: long downwind, short upwind, ragged at the rim."""
    reach = lerp(max(tower.anvil, SHEET_M), tower.anvil, closed) * (0.45 + 0.55 * share) * 1.12
    pick, x, z = window(tower.x, tower.z, 2.1 * reach)
    c, d = np.sin(tower.turn), -np.cos(tower.turn)
    along, across = x * c + z * d, -x * d + z * c
    e = np.hypot(np.where(along > 0, along / 1.45, along / 0.72), across / 0.80) / reach
    e = e + 0.55 * (torn[pick] - 0.5) * smooth(0.1, 0.7, e)
    neck = lerp(NECK * np.exp(-(np.hypot(x, z) / (NECK_WIDE * max(body, RING_TEXEL_M))) ** 2),
                NECK_STORM * np.exp(-(e / 0.33) ** 1.7), closed)
    anvil = (neck + 0.95 * (1 - smooth(0.30, 1.15, e))) * share - 0.25 * smooth(1.0, 1.25, e)
    anvil = np.where(e < 1.25, np.minimum(anvil, 1.6), -9.0)
    here = cover[pick]
    h = np.clip(0.5 + 0.5 * (here - anvil) / 0.25, 0, 1)
    cover[pick] = anvil + (here - anvil) * h + 0.25 * h * (1 - h)


def deck_at(storm, found, noise, tops):
    """The cover of the upper cloud: the anvils of the towers that stand, and between them thin patches in fair
    weather, a nearly closed ceiling in the storm. Only a tower whose body reaches it opens into it."""
    closed = smooth(0.05, 1.0, storm)
    cover = (0.30 + 0.75 * closed) * smooth(0.60 - 0.62 * closed, 0.98 - 0.50 * closed,
                                            noise.streets + 0.35 * (noise.torn - 0.5))
    cover -= 0.35 * (1 - smooth(0.02, 0.25, cover))
    for tower in found:
        share = grown(tower, storm)
        if tower.anvil == 0 or share <= 0.02:
            continue
        body = body_width(tower, tops, underside(storm, noise.slow) - 40)
        share *= lerp(smooth(*HOLDS_M, body), 1.0, closed)
        if share > 0.02:
            add_anvil(cover, tower, share, body, closed, noise.torn)
    cover = np.maximum(under_open_sky(cover, storm, noise), storm_vault(storm, noise))
    return gaussian_filter(limit_slope(np.maximum(cover, -1.2), DECK_STEEPEST * RING_TEXEL_M,
                                       DECK_STEEPEST * RING_TEXEL_M * 1e-3), 1.0).astype(np.float32)


def under_open_sky(cover, storm, noise):
    """The cover, cut away inside its torn rim."""
    rim = deck_rim(storm, noise)
    return np.minimum(cover, 1.6) - 3.0 * (1 - smooth(rim, rim + 520, ring_radius()))


def storm_vault(storm, noise):
    """The storm's ceiling does not end at the rim: it goes on over the city, above every camera."""
    cover = 1.20 * smooth(0.45, 1.0, storm) * (0.75 + 0.7 * (noise.torn - 0.3)) - 0.7 * (1 - smooth(0.45, 0.8, storm))
    foot = VAULT_FOOT_M + 900 * smooth(0.5, 1.0, storm)
    away = smooth(foot, foot + 500, ring_radius())
    return cover * (1 - away) - 3.0 * away


def rain_of(found, torn):
    """Where rain falls in the full storm: under the lee of the great towers."""
    rain = np.zeros((RING_SIDE, RING_SIDE))
    for tower in found:
        if tower.anvil == 0:
            continue
        for shift, wide in ((0.9, 1.5), (2.4, 1.2)):
            pick, x, z = window(tower.x + np.sin(tower.turn) * tower.radius * shift,
                                tower.z - np.cos(tower.turn) * tower.radius * shift, 2.6 * wide * tower.radius)
            rain[pick] = np.maximum(rain[pick], np.exp(-(x * x + z * z) / (wide * tower.radius) ** 2))
    return np.clip(rain * smooth(0.38, 0.60, torn), 0, 1)


def stout(tower, storm, noise):
    """A tower that comes up under the upper cloud gets the girth its height needs, so that it does reach it. The
    storm's ceiling comes down to it instead: there it keeps its own girth, and the pale gaps stay open."""
    if tower.anvil == 0 or tower.rank > 0:
        return tower
    pick, _, _ = window(tower.x, tower.z, RING_TEXEL_M)
    if np.hypot(tower.x, tower.z) <= deck_rim(0.0, noise)[pick].mean() + 400:
        return tower
    fair = max(tower.radius, tower.height * GIRTH)
    return replace(tower, radius=lerp(fair, tower.radius, smooth(0.05, 1.0, storm)))


def ring_at(job):
    storm, found, heaps, noise = job
    found = [stout(tower, storm, noise) for tower in found]
    tops = tops_at(storm, found, heaps)
    return tops, deck_at(storm, found, noise, tops)


def ring(rng, steps_rng):
    """The maps `tops`, `deck` and `extra`. `steps_rng` is its own stream: it came later, and everything drawn
    from the first stays as it was."""
    found = place_towers(rng)
    heaps = [turrets(rng, tower) for tower in found]
    torn, streets = fractal(rng, RING_SIDE, 2, 2.0, 9.0), fractal(rng, RING_SIDE, 2, 2.6, 6.0)
    higher = smooth(0.42, 0.80, fractal(rng, RING_SIDE, 2, 3.0, 12.0))
    noise = Noise(torn, streets, fractal(rng, RING_SIDE, 2, 2.4, 7.0))
    heaps = [stepped(steps_rng, heap) for heap in heaps]
    with get_context("fork").Pool(PROCESSES) as pool:
        made = pool.map(ring_at, [(storm, found, heaps, noise) for storm in STORM_KEYS])
    tops, deck = (np.stack(maps, -1) for maps in zip(*made))
    south, east = np.gradient(np.maximum(tops[..., 3], 0), RING_TEXEL_M)
    cosine = 1 / np.sqrt(1 + gaussian_filter(east * east + south * south, 1.2))
    return tops, deck, np.stack([cosine, rain_of(found, torn), higher, noise.slow], -1).astype(np.float32)


# ---- The island's outline -------------------------------------------------------------------------------

GLTF_TYPES = {5121: np.uint8, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
GLTF_PARTS = {"SCALAR": 1, "VEC3": 3}


class Glb:
    """The triangles of one GLB file."""

    def __init__(self, path):
        data = path.read_bytes()
        length = struct.unpack("<I", data[12:16])[0]
        self.document = json.loads(data[20:20 + length])
        self.binary = data[20 + length + 8:]

    def accessor(self, index):
        item = self.document["accessors"][index]
        view = self.document["bufferViews"][item["bufferView"]]
        kind, parts = np.dtype(GLTF_TYPES[item["componentType"]]), GLTF_PARTS[item["type"]]
        return np.ndarray((item["count"], parts), kind, self.binary, view.get("byteOffset", 0) + item.get("byteOffset", 0),
                          (view.get("byteStride", kind.itemsize * parts), kind.itemsize))

    def triangles(self):
        document = self.document
        roots = document["scenes"][document.get("scene", 0)]["nodes"]
        waiting = [(root, np.eye(4)) for root in roots]
        while waiting:
            index, parent = waiting.pop()
            node = document["nodes"][index]
            matrix = parent @ node_matrix(node)
            waiting += [(child, matrix) for child in node.get("children", [])]
            for primitive in document["meshes"][node["mesh"]]["primitives"] if "mesh" in node else []:
                corners = self.accessor(primitive["attributes"]["POSITION"]).astype(np.float64)
                order = self.accessor(primitive["indices"]).ravel().astype(np.int64)
                yield (corners @ matrix[:3, :3].T + matrix[:3, 3])[order].reshape(-1, 3, 3)


def node_matrix(node):
    if "matrix" in node:
        return np.array(node["matrix"], np.float64).reshape(4, 4).T
    x, y, z, w = node.get("rotation", (0, 0, 0, 1))
    rotation = np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]])
    matrix = np.eye(4)
    matrix[:3, :3] = rotation * np.array(node.get("scale", (1, 1, 1)))
    matrix[:3, 3] = node.get("translation", (0, 0, 0))
    return matrix


def city_triangles(city):
    """Every triangle of the city's distance meshes in the city's own metres. The canal's water is not among them."""
    parts = json.loads((city / REGISTER).read_text())["parts"]
    return np.concatenate([triangles + np.array(part["translation"]) for part in parts
                           for triangles in Glb(city / "modules/distance" / f"{part['id']}.glb").triangles()])


def highest_corner(triangles):
    """For every texel the highest corner of any triangle over its middle, seen from above; -inf for none."""
    texel = 2 * OUTLINE_HALF_M / OUTLINE_SIDE
    flat = (triangles[:, :, (0, 2)] + OUTLINE_HALF_M) / texel - 0.5
    first = np.clip(np.ceil(flat.min(axis=1)), 0, OUTLINE_SIDE).astype(np.int64)
    last = np.clip(np.floor(flat.max(axis=1)), -1, OUTLINE_SIDE - 1).astype(np.int64)
    wide, high = np.maximum(last - first + 1, 0).T
    out = np.full(OUTLINE_SIDE * OUTLINE_SIDE, -np.inf)
    # Most triangles are smaller than a texel and lie over no middle at all.
    owner = np.repeat(np.arange(len(flat)), wide * high)
    nth = np.arange(len(owner)) - np.repeat(np.cumsum(wide * high) - wide * high, wide * high)
    column, row = first[owner, 0] + nth % wide[owner], first[owner, 1] + nth // wide[owner]
    at = np.stack([column, row], -1)
    turns = []
    for k in range(3):
        a, b = flat[owner, k], flat[owner, (k + 1) % 3]
        turns.append((b[:, 0] - a[:, 0]) * (at[:, 1] - a[:, 1]) - (b[:, 1] - a[:, 1]) * (at[:, 0] - a[:, 0]))
    turns = np.stack(turns, -1)
    covers = ((turns >= 0).all(axis=1) | (turns <= 0).all(axis=1)) & (np.abs(turns.sum(axis=1)) > 1e-9)
    np.maximum.at(out, (row * OUTLINE_SIDE + column)[covers], triangles[:, :, 1].max(axis=1)[owner[covers]])
    return out.reshape(OUTLINE_SIDE, OUTLINE_SIDE)


def outline(city):
    texel = 2 * OUTLINE_HALF_M / OUTLINE_SIDE
    highest = highest_corner(city_triangles(city))

    def metres_to(inside):
        return (distance_transform_edt(~inside) - distance_transform_edt(inside)) * texel

    return np.stack([metres_to(highest >= plane) for plane in OUTLINE_PLANES_M], -1)


def floor_pin(city):
    """The checksum of the release's measured floor, which the game pins as `heights_pin`: OUTLINE_CITY_PIN in
    crates/aetherfall/src/home/art/weather/sea.rs must name it, or the game draws without this outline."""
    return hashlib.sha256((city / FLOOR).read_bytes()).hexdigest()


# ---- KTX2 -----------------------------------------------------------------------------------------------


@dataclass(frozen=True)
class TexelFormat:
    vulkan: int
    channel_bytes: int
    channel_flags: int  # of the data format descriptor: float and signed, or none
    lowest: int
    highest: int

    def encode(self, values):
        if self.channel_bytes == 1:
            return np.round(np.clip(values, 0, 1) * 255).astype(np.uint8).tobytes()
        return values.astype("<f2").tobytes()


RGBA8 = TexelFormat(37, 1, 0x00, 0, 255)
RGBA16_FLOAT = TexelFormat(97, 2, 0xC0, 0xBF800000, 0x3F800000)


def mips(values):
    """The map and its halvings down to one texel, each the mean of its texels."""
    levels = [values.astype(np.float64)]
    while levels[-1].shape[0] > 1:
        level = levels[-1]
        for axis in range(level.ndim - 1):
            level = 0.5 * (np.take(level, range(0, level.shape[axis], 2), axis)
                           + np.take(level, range(1, level.shape[axis], 2), axis))
        levels.append(level)
    return levels


def format_descriptor(form):
    channels = b"".join(
        struct.pack("<HBB4BII", 8 * k * form.channel_bytes, 8 * form.channel_bytes - 1, channel | form.channel_flags,
                    0, 0, 0, 0, form.lowest, form.highest)
        for k, channel in enumerate((0, 1, 2, 15)))
    block = struct.pack("<IHHBBBB4B8B", 0, 2, 24 + len(channels), 1, 1, 1, 0, 0, 0, 0, 0, 4 * form.channel_bytes, *[0] * 7)
    return struct.pack("<I", 4 + len(block) + len(channels)) + block + channels


def ktx2(form, levels):
    """An uncompressed KTX2 file. `levels` are arrays of rows (or slices of rows) of RGBA."""
    shape = levels[0].shape
    depth = shape[0] if len(shape) == 4 else 0
    descriptor = format_descriptor(form)
    index_at = 80
    descriptor_at = index_at + 24 * len(levels)
    header = b"\xabKTX 20\xbb\r\n\x1a\n" + struct.pack(
        "<9I4I2Q", form.vulkan, form.channel_bytes, shape[-2], shape[-3], depth, 0, 1, len(levels), 0,
        descriptor_at, len(descriptor), 0, 0, 0, 0)
    body, places = b"", []
    texel_bytes = 4 * form.channel_bytes
    data_at = descriptor_at + len(descriptor)
    for level in reversed(levels):  # the format stores the smallest first
        body += bytes(-(data_at + len(body)) % texel_bytes)
        data = form.encode(level)
        places.append(struct.pack("<3Q", data_at + len(body), len(data), len(data)))
        body += data
    return header + b"".join(reversed(places)) + descriptor + body


# ---- The files ------------------------------------------------------------------------------------------


def bake_clouds():
    """The bytes of every map made from random numbers, by file name."""
    rng = np.random.default_rng(FIELD_SEED)
    volume = heads(rng)
    field = with_turrets(cone_clouds(rng), np.random.default_rng(FIELD_SEED + 1))
    tops, deck, extra = ring(np.random.default_rng(RING_SEED), np.random.default_rng(RING_SEED + 1))
    return {
        "heads.ktx2": ktx2(RGBA8, mips(volume)),
        "cloud_map.ktx2": ktx2(RGBA16_FLOAT, mips(field)),
        "tops.ktx2": ktx2(RGBA16_FLOAT, mips(tops)),
        "deck.ktx2": ktx2(RGBA16_FLOAT, mips(deck)),
        "extra.ktx2": ktx2(RGBA8, mips(extra)),
    }


def lower_edge(city):
    """The height of the rock's lower edge every 15 degrees from the north by the west, for FOG_LINE_M in
    home_cloud_sea.wesl: under the outermost 70 metres, where only the lowest twentieth of the corners lies."""
    parts = json.loads((city / REGISTER).read_text())["parts"]
    corners = np.concatenate([(triangles + np.array(part["translation"])).reshape(-1, 3)
                              for part in parts if part["id"] in ROCK
                              for triangles in Glb(city / "modules/distance" / f"{part['id']}.glb").triangles()])
    bearing, out = np.degrees(np.arctan2(corners[:, 0], corners[:, 2])), np.hypot(corners[:, 0], corners[:, 2])
    heights = []
    for middle in range(-180, 180, 15):
        near = np.abs((bearing - middle + 180) % 360 - 180) < 7.5
        heights.append(np.percentile(corners[near & (out > out[near].max() - 70), 1], 5))
    return np.array(heights)


def bake_outline(city):
    return {"outline.ktx2": ktx2(RGBA16_FLOAT, [outline(city)])}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--city", type=Path, help="bake only the island's outline, from this release's city folder")
    city = parser.parse_args().city
    files = bake_clouds() if city is None else bake_outline(city)
    FOLDER.mkdir(parents=True, exist_ok=True)
    for name, data in files.items():
        (FOLDER / name).write_bytes(data)
        print(f"{hashlib.sha256(data).hexdigest()}  {name}")
    if city is not None:
        print(f"OUTLINE_CITY_PIN: {floor_pin(city)}")
        print("The rock's lower edge, for FOG_LINE_M:", *np.round(lower_edge(city)).astype(int))


if __name__ == "__main__":
    main()

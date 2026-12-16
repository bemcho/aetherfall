"""Audit the hydrated M9A Table kit offline, without Blender or the game."""

import argparse
import json
import struct
import subprocess
from dataclasses import dataclass
from itertools import product
from pathlib import Path

import numpy as np

from palette import GUTTER, SIZE, TILE

MIB = 1024**2
GROUPS = (
    (1200, "masonry", "slab parapet corner arcade stair plaza_tile column arch"),
    (8000, "masonry", "hall_bay drum"),
    (8000, "metal", "dome armillary compass banner"),
    (4000, "metal", "pipe elbow cistern tank gear flue rooflight"),
    (4000, "masonry", "workshop"),
    (1500, "masonry", "planter post window door wall_panel"),
    (1500, "metal", "cypress"),
    (3000, "masonry", "cliff rock_spur"),
)
MODULES = {
    name: (cap, atlas) for cap, atlas, group in GROUPS for name in group.split()
}
CHANNELS = {
    "base": (146, 134, 2),  # VK_FORMAT_BC7_SRGB_BLOCK, BC7 model, sRGB transfer
    "normal": (141, 132, 1),  # VK_FORMAT_BC5_UNORM_BLOCK, BC5 model, linear
    "orm": (145, 134, 1),  # VK_FORMAT_BC7_UNORM_BLOCK, BC7 model, linear
}
ATTRIBUTES = {"POSITION": 3, "NORMAL": 3, "TEXCOORD_0": 2, "TANGENT": 4}
# Pilot catalogue bounds from data/home/table_art.ron, in Bevy XYZ order.
PILOT_BOUNDS = {
    "hall_bay": ((-18, 0, -15), (18, 33, 15)),
    "tank": ((-14, 0, -14), (14, 44, 14)),
}
PILOT_DIAMETERS = (39, 40, 41, 51, 52, 53)
SAMPLES_PER_PIXEL = 8


class AuditError(ValueError):
    """The kit does not satisfy its on-disk contract."""


def require(condition, message):
    if not condition:
        raise AuditError(message)


def read_asset(path, magic, cap):
    data = path.read_bytes()
    require(data.startswith(magic), f"{path}: missing hydrated {path.suffix} magic")
    require(len(data) <= cap * MIB, f"{path}: exceeds {cap} MiB")
    return data


def accessor(doc, payload, index, width, scalar_type, dtype):
    entry = doc["accessors"][index]
    view = doc["bufferViews"][entry["bufferView"]]
    require(entry["type"] == scalar_type and "sparse" not in entry, "accessor type")
    require(view["buffer"] == 0 and not entry.get("normalized"), "accessor storage")
    dtype = np.dtype(dtype)
    length = dtype.itemsize * width
    count = entry["count"]
    stride = view.get("byteStride", length)
    start = view.get("byteOffset", 0)
    offset = entry.get("byteOffset", 0)
    end = offset + stride * (count - 1) + length
    require(
        offset >= 0 and stride >= length and count > 0
        and end <= view["byteLength"] and 0 <= start <= start + end <= len(payload),
        "accessor range",
    )
    return np.ndarray(
        (count, width), dtype, payload, offset=start + offset,
        strides=(stride, dtype.itemsize),
    )


@dataclass
class MeshAudit:
    positions: np.ndarray
    faces: np.ndarray
    bounds: np.ndarray
    cells: set
    size: int

    @property
    def triangles(self):
        return len(self.faces)


def inspect_mesh(path, name, atlas):
    data = read_asset(path, b"glTF", 4)
    version, total, json_size, tag = struct.unpack_from("<III4s", data, 4)
    require((version, total, tag) == (2, len(data), b"JSON"), "glTF header")
    json_end = 20 + json_size
    binary_size, tag = struct.unpack_from("<I4s", data, json_end)
    payload = memoryview(data)[json_end + 8 :]
    require(
        tag == b"BIN\x00" and binary_size == len(payload) and binary_size % 4 == 0,
        "glTF binary chunk",
    )
    doc = json.loads(data[20:json_end])
    forbidden = {"materials", "images", "textures", "samplers", "skins", "extensionsUsed"}
    require(not forbidden.intersection(doc), "unexpected material, skin or extension")
    require(doc["asset"]["version"] == "2.0", "glTF asset version")
    require(doc["scene"] == 0 and len(doc["scenes"]) == 1, "expected one scene")
    require(doc["scenes"][0]["nodes"] == [0] and len(doc["nodes"]) == 1, "scene nodes")
    node = doc["nodes"][0]
    require(
        node == {"name": name, "mesh": 0, "extras": {"atlas": atlas}},
        "node must have an identity transform and the expected atlas",
    )
    buffer, = doc["buffers"]
    require(
        "uri" not in buffer and 0 <= binary_size - buffer["byteLength"] <= 3,
        "expected the GLB's embedded geometry buffer",
    )
    mesh, = doc["meshes"]
    primitive, = mesh["primitives"]
    require(
        primitive.get("mode", 4) == 4 and "material" not in primitive
        and set(primitive["attributes"]) == ATTRIBUTES.keys(),
        "expected one indexed, untextured triangle primitive with UVs and tangents",
    )

    attributes = {}
    for semantic, width in ATTRIBUTES.items():
        index = primitive["attributes"][semantic]
        require(doc["accessors"][index]["componentType"] == 5126, f"{semantic} type")
        value = accessor(doc, payload, index, width, f"VEC{width}", "<f4")
        require(np.isfinite(value).all(), f"nonfinite {semantic}")
        attributes[semantic] = value
    positions, normals, uv, tangent = (attributes[semantic] for semantic in ATTRIBUTES)
    require(len(positions) == len(normals) == len(uv) == len(tangent), "vertex counts")
    tangent_xyz = tangent[:, :3]
    for vectors in (normals, tangent_xyz):
        require(np.allclose(np.linalg.norm(vectors, axis=1), 1, atol=1e-4), "unit vectors")
    # Blender's glTF exporter writes tangent components to four decimal places.
    # Permit the quantization error while still rejecting visibly skewed frames.
    tangent_error = np.max(np.abs(np.sum(normals * tangent_xyz, axis=1)))
    require(tangent_error < 5e-4, "tangent frame")
    require(np.all(np.abs(tangent[:, 3]) == 1), "tangent handedness")

    index = primitive["indices"]
    component = doc["accessors"][index]["componentType"]
    dtype = {5123: "<u2", 5125: "<u4"}[component]
    faces = accessor(doc, payload, index, 1, "SCALAR", dtype).reshape(-1, 3)
    require(faces.max() < len(positions), "index outside vertex range")
    a, b, c = positions[faces].transpose(1, 0, 2)
    cross = np.cross(b - a, c - a)
    require((np.linalg.norm(cross, axis=1) > 1e-7).all(), "degenerate mesh triangle")
    require(np.all(np.sum(cross * normals[faces].sum(axis=1), axis=1) > 0), "face winding")
    require(np.sum(a * np.cross(b, c), dtype=np.float64) > 0, "positive mesh volume")

    pixels = uv * SIZE
    cells = np.floor(pixels / TILE).astype(int)
    local = pixels - cells * TILE
    require(np.all((cells >= 0) & (cells < SIZE // TILE)), "UVs outside atlas")
    require(np.all((local >= GUTTER) & (local <= TILE - GUTTER)), "UV gutter")
    require(np.all(cells[faces] == cells[faces[:, :1]]), "triangle crosses an atlas cell")
    a, b, c = uv[faces].transpose(1, 0, 2)
    u, v = (b - a).T
    s, t = (c - a).T
    require((np.abs(u * t - s * v) > 1e-10).all(), "degenerate UV triangle")
    bounds = np.stack((positions.min(axis=0), positions.max(axis=0)))
    position_accessor = doc["accessors"][primitive["attributes"]["POSITION"]]
    require(
        np.allclose(bounds, [position_accessor["min"], position_accessor["max"]]),
        "glTF bounds do not match vertices",
    )
    return MeshAudit(positions, faces, bounds, {tuple(cell) for cell in cells}, len(data))


def inspect_texture(path, boundary):
    data = read_asset(path, b"\xabKTX 20\xbb\r\n\x1a\n", 6)
    fmt, model, transfer = boundary
    header = struct.unpack_from("<13I2Q", data, 12)
    levels = SIZE.bit_length()
    require(header[:9] == (fmt, 1, SIZE, SIZE, 0, 0, 1, levels, 2), "KTX2 header")
    dfd, dfd_size, metadata, metadata_size, global_data, global_size = header[9:]
    require(
        80 + 24 * levels <= dfd < dfd + dfd_size <= metadata
        and metadata + metadata_size <= len(data) and global_data == global_size == 0,
        "KTX2 descriptors",
    )
    require(dfd_size >= 24 and data[dfd + 12] == model, "KTX2 color model")
    require(data[dfd + 14] == transfer and data[dfd + 16 : dfd + 21] == bytes((3, 3, 0, 0, 16)),
            "KTX2 transfer or block dimensions")
    limit = len(data)
    for level in range(levels):
        start, length, restored = struct.unpack_from("<3Q", data, 80 + level * 24)
        blocks = ((SIZE >> level) + 3) // 4
        require(restored == blocks**2 * 16, f"mip {level} block count")
        require(metadata + metadata_size <= start < start + length <= limit, f"mip {level} range")
        result = subprocess.run(
            ["zstd", "-q", "-d", "-c"],
            input=data[start : start + length], capture_output=True, check=True,
        )
        require(len(result.stdout) == restored, f"mip {level} restored byte length")
        limit = start
    return len(data)


def checked(path, inspect, *args):
    try:
        return inspect(path, *args)
    except (ValueError, KeyError, OSError, struct.error, subprocess.CalledProcessError) as error:
        raise AuditError(f"{path}: {error}") from error


def triangle_coverage(triangles, size):
    """Union of filled triangles sampled at the centres of the raster cells."""
    width, height = size
    mask = np.zeros((height, width), dtype=bool)
    for triangle in triangles:
        a, b, c = triangle
        ab, ac = b - a, c - a
        area = ab[0] * ac[1] - ab[1] * ac[0]
        if area == 0:
            continue
        left, top = np.floor(triangle.min(axis=0)).astype(int)
        right, bottom = np.ceil(triangle.max(axis=0)).astype(int)
        y, x = np.ogrid[top:bottom, left:right]
        inside = np.ones((bottom - top, right - left), dtype=bool)
        for start, end in ((a, b), (b, c), (c, a)):
            dx, dy = end - start
            edge = dx * (y + 0.5 - start[1]) - dy * (x + 0.5 - start[0])
            inside &= edge * np.sign(area) >= 0
        mask[top:bottom, left:right] |= inside
    return mask


def pilot_silhouettes(medium, low, bounds, diameter):
    # Home yaw 0, pitch 60° (camera.rs). Screen Y increases down.
    pitch = np.deg2rad(60)
    screen = np.array(((1, 0, 0), (0, -np.cos(pitch), np.sin(pitch)))).T
    corners = np.array(list(product(*np.asarray(bounds).T))) @ screen
    # pilot.rs takes the maximum of the two screen spans of all eight corners.
    scale = diameter * SAMPLES_PER_PIXEL / np.ptp(corners, axis=0).max()
    triangles = [mesh.positions[mesh.faces] @ screen * scale for mesh in (medium, low)]
    # Use their shared GLB origin. Pad the joint image to show protrusions from either tier.
    lower = np.min([tri.min(axis=(0, 1)) for tri in triangles], axis=0)
    upper = np.max([tri.max(axis=(0, 1)) for tri in triangles], axis=0)
    origin = (np.floor(lower / SAMPLES_PER_PIXEL) - 1) * SAMPLES_PER_PIXEL
    end = (np.ceil(upper / SAMPLES_PER_PIXEL) + 1) * SAMPLES_PER_PIXEL
    size = (end - origin).astype(int)
    return tuple(triangle_coverage(tri - origin, size) for tri in triangles)


def compare_pilots(root, output):
    from PIL import Image

    output.mkdir(parents=True, exist_ok=True)
    print("Pilot     Diameter  Medium only  Low only   XOR / union")
    for name, bounds in PILOT_BOUNDS.items():
        _, atlas = MODULES[name]
        medium, low = (
            checked(root / tier / f"{name}.glb", inspect_mesh, name, atlas)
            for tier in ("medium", "low")
        )
        for diameter in PILOT_DIAMETERS:
            near, far = pilot_silhouettes(medium, low, bounds, diameter)
            near_only = (near & ~far).sum()
            far_only = (far & ~near).sum()
            union = (near | far).sum()
            require(union > 0, f"{name}: empty silhouette at {diameter} px")
            samples = SAMPLES_PER_PIXEL**2
            print(f"{name:9} {diameter:5} px {near_only / samples:9.2f} px²"
                  f" {far_only / samples:6.2f} px² {(near_only + far_only) / union:11.2%}")

            # Left to right: medium, low, overlay. Shared pixels use grey.
            medium_panel = near.astype(np.uint8)
            low_panel = far.astype(np.uint8) * 2
            image = Image.fromarray(np.hstack((medium_panel, low_panel, medium_panel + low_panel)))
            image.putpalette([24, 28, 33, 230, 159, 0, 86, 180, 233, 204, 204, 204])
            image.save(output / f"{name}-{diameter}px.png")
    print(f"\nPaired silhouette PNGs: {output.resolve()}")


def audit(root):
    textures = {
        f"{atlas}_{channel}.ktx2": boundary
        for atlas in ("masonry", "metal")
        for channel, boundary in CHANNELS.items()
    }
    models = {f"{name}.glb" for name in MODULES}
    for tier, names in (("medium", models), ("low", models), ("textures", textures.keys())):
        found = {path.name for path in (root / tier).glob("*")}
        require(found == set(names),
                f"{tier} inventory: missing {sorted(names - found)}, extra {sorted(found - names)}")

    totals = {"medium": 0, "low": 0, "textures": 0}
    print("Module         Atlas      Medium      Low     Low %   Medium bounds (m, XYZ)")
    for name, (cap, atlas) in MODULES.items():
        near, far = (
            checked(root / tier / f"{name}.glb", inspect_mesh, name, atlas)
            for tier in ("medium", "low")
        )
        require(near.triangles <= cap, f"{name}: exceeds {cap} medium triangles")
        require(far.triangles * 10 <= near.triangles * 3, f"{name}: low exceeds 30%")
        require(far.cells <= near.cells, f"{name}: low introduces atlas swatches")
        require(
            abs(near.bounds[0, 1]) < 1e-4
            and np.allclose(near.bounds[:, (0, 2)].sum(axis=0), 0, atol=1e-4),
            f"{name}: medium pivot is not at base centre",
        )
        extent = near.bounds[1] - near.bounds[0]
        require(abs(far.bounds[0, 1]) < 1e-4, f"{name}: low base differs from medium")
        require(
            np.all(np.abs(far.bounds - near.bounds) <= 0.3 + 0.035 * extent),
            f"{name}: low bounds {far.bounds.tolist()} drift from {near.bounds.tolist()}",
        )
        if name == "cliff":
            require(np.isclose(near.bounds[1, 1], 220), "cliff depth")
        if name == "compass":
            require(np.allclose(extent[(0, 2),], 88), "compass diameter")
        bounds = " × ".join(f"{side:.2f}" for side in extent)
        ratio = far.triangles / near.triangles
        print(f"{name:14} {atlas:8} {near.triangles:8} {far.triangles:8} {ratio:8.1%}   {bounds}")
        totals["medium"] += near.size
        totals["low"] += far.size

    print("\nTextures (2048², 12 mip levels, Zstd)")
    for name, boundary in textures.items():
        size = checked(root / "textures" / name, inspect_texture, boundary)
        totals["textures"] += size
        print(f"{name:22} {size:9,} bytes")
    totals["hydrated kit"] = sum(totals.values())
    print()
    for (name, size), cap in zip(totals.items(), (16, 6, 42, 64)):
        require(size <= cap * MIB, f"{name}: exceeds {cap} MiB")
        print(f"{name:12} {size:10,} bytes  {size / MIB:5.2f} / {cap} MiB")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent)
    parser.add_argument("--pilot-lod", type=Path, metavar="OUT_DIR",
                        help="compare the hydrated pilot pairs and save PNGs to OUT_DIR")
    args = parser.parse_args()
    try:
        if args.pilot_lod is None:
            audit(args.root)
        else:
            compare_pilots(args.root, args.pilot_lod)
    except (AuditError, OSError) as error:
        parser.exit(1, f"Table kit audit failed: {error}\n")


if __name__ == "__main__":
    main()

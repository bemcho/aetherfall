"""Audit the hydrated M9A Table kit offline, without Blender or the game."""

import argparse
import json
import struct
import subprocess
from dataclasses import dataclass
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
    triangles: int
    bounds: np.ndarray
    cells: set
    size: int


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
    return MeshAudit(len(faces), bounds, {tuple(cell) for cell in cells}, len(data))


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
    args = parser.parse_args()
    try:
        audit(args.root)
    except AuditError as error:
        parser.exit(1, f"Table kit audit failed: {error}\n")


if __name__ == "__main__":
    main()

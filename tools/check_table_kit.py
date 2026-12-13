"""Check the local M9A Table kit inventory, GLB references and triangle budgets offline."""

import argparse
import json
import os
from pathlib import Path
import re
import struct
import sys


KIT_ROOT = Path(__file__).resolve().parents[1] / "assets/models/table"
TIERS = ("medium", "low")
# The fixed M9A Task 3 inventory keeps a module missing from both tiers detectable.
ATLAS_MODULES = {
    "masonry": (
        "slab parapet corner arcade stair plaza_tile column arch hall_bay drum "
        "workshop planter post window door wall_panel cliff rock_spur"
    ).split(),
    "metal": "dome armillary compass banner pipe elbow cistern tank gear flue rooflight cypress".split(),
}
# M9A Table art plan, "Kit, rights and cost": medium triangles per instance.
MEDIUM_TRIANGLE_CEILINGS = {
    module: ceiling
    for ceiling, modules in (
        (1200, "slab parapet corner arcade stair plaza_tile column arch"),
        (8000, "hall_bay drum dome armillary compass banner"),
        (4000, "pipe elbow cistern tank workshop gear flue rooflight"),
        (1500, "planter cypress post window door wall_panel"),
        (3000, "cliff rock_spur"),
    )
    for module in modules.split()
}
LOW_TRIANGLE_PERCENT = 30
INDEX_COMPONENT_FORMATS = {5121: "<B", 5123: "<H", 5125: "<I"}
CHANNELS = ("base", "normal", "orm")
KTX2_MAGIC = b"\xabKTX 20\xbb\r\n\x1a\n"
KTX2_HEADER_SIZE = 80
LFS_POINTER_LIMIT = 1024
LFS_POINTER = re.compile(
    rb"version https://git-lfs\.github\.com/spec/v1\r?\n"
    rb"(?:ext-[0-9]+-[^\s]+ sha256:[0-9a-f]{64}\r?\n)*"
    rb"oid sha256:[0-9a-f]{64}\r?\nsize [0-9]+\r?\n?"
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_glb(stream):
    header = stream.read(20)
    require(len(header) == 20, "truncated GLB header")
    magic, version, length, json_size, chunk_type = struct.unpack("<4sIII4s", header)
    require(magic == b"glTF" and version == 2, "expected a GLB v2 file")
    require(length == os.fstat(stream.fileno()).st_size, "GLB length does not match file")
    require(
        chunk_type == b"JSON" and 0 < json_size <= length - 28 and json_size % 4 == 0,
        "invalid GLB JSON chunk",
    )
    try:
        document = json.loads(stream.read(json_size).decode("utf-8"))
    except (ValueError, RecursionError) as error:
        raise ValueError(f"invalid GLB JSON ({error})") from error
    binary_header = stream.read(8)
    require(len(binary_header) == 8, "truncated GLB BIN header")
    binary_size, chunk_type = struct.unpack("<I4s", binary_header)
    require(
        chunk_type == b"BIN\x00" and binary_size == length - 28 - json_size
        and binary_size % 4 == 0,
        "invalid GLB BIN chunk",
    )
    require(isinstance(document, dict), "GLB JSON must be an object")
    asset = document.get("asset")
    require(isinstance(asset, dict) and asset.get("version") == "2.0", "expected glTF asset version 2.0")
    return document, binary_size


def objects(parent, field):
    entries = parent.get(field)
    require(
        isinstance(entries, list) and all(isinstance(entry, dict) for entry in entries),
        f"{field} must be an array of objects",
    )
    return entries


def reference(entries, index, field):
    require(type(index) is int and 0 <= index < len(entries), f"invalid {field} reference {index!r}")
    return entries[index]


def geometry_span(accessor, views, field):
    component = accessor.get("componentType")
    is_position = field == "POSITION"
    if is_position:
        require(
            accessor.get("type") == "VEC3" and type(component) is int and component == 5126,
            "POSITION accessor must be a FLOAT VEC3",
        )
        component_size, element_size = 4, 12
    else:
        require(
            accessor.get("type") == "SCALAR" and type(component) is int
            and component in INDEX_COMPONENT_FORMATS,
            "indices accessor must be an unsigned integer SCALAR",
        )
        component_size = element_size = struct.calcsize(INDEX_COMPONENT_FORMATS[component])
    require(accessor.get("normalized", False) is False, f"{field} accessor must be unnormalized")

    count = accessor.get("count")
    require(type(count) is int and count > 0, f"{field} accessor count must be a positive integer")
    view = views[accessor["bufferView"]]
    view_offset = view.get("byteOffset", 0)
    offset = accessor.get("byteOffset", 0)
    require(
        type(offset) is int and offset >= 0 and offset % component_size == 0
        and (view_offset + offset) % component_size == 0,
        f"invalid {field} accessor byteOffset or alignment",
    )
    stride = view.get("byteStride", element_size)
    require(
        "byteStride" not in view or (
            is_position and type(stride) is int and element_size <= stride <= 252 and stride % 4 == 0
        ),
        f"invalid {field} bufferView byteStride",
    )
    require(
        offset + (count - 1) * stride + element_size <= view["byteLength"],
        f"{field} accessor extends outside its bufferView",
    )
    return count, view_offset + offset


def check_glb(stream, module, atlas):
    document, binary_size = read_glb(stream)
    # Table materials are bound to shared maps by the app. Geometry is embedded.
    unsupported = (
        "images", "textures", "materials", "skins", "cameras", "animations",
        "extensionsUsed", "extensionsRequired",
    )
    for field in unsupported:
        require(field not in document, f"unexpected glTF {field} in geometry-only module")

    scenes = objects(document, "scenes")
    nodes = objects(document, "nodes")
    meshes = objects(document, "meshes")
    require(len(scenes) == len(nodes) == len(meshes) == 1, "expected one scene, node and mesh")
    scene = reference(scenes, document.get("scene"), "scene")
    roots = scene.get("nodes")
    require(isinstance(roots, list) and len(roots) == 1, "expected one scene root")
    node = reference(nodes, roots[0], "scene node")
    require(node.get("name") == module, f"expected node name {module!r}")
    require(node.get("extras") == {"atlas": atlas}, f"expected node atlas {atlas!r}")
    require("children" not in node, "unexpected child nodes in Table module")
    require("skin" not in node and "camera" not in node, "unexpected node skin or camera reference")

    mesh = reference(meshes, node.get("mesh"), "node mesh")
    primitives = objects(mesh, "primitives")
    require(len(primitives) == 1, "expected one mesh primitive")
    primitive = primitives[0]
    require("material" not in primitive, "unexpected primitive material reference")
    mode = primitive.get("mode", 4)  # glTF defaults to TRIANGLES.
    require(type(mode) is int and mode == 4, "expected TRIANGLES primitive mode")
    attributes = primitive.get("attributes")
    require(isinstance(attributes, dict) and "POSITION" in attributes, "missing POSITION attribute")
    accessors = objects(document, "accessors")
    for name, index in attributes.items():
        reference(accessors, index, f"{name} accessor")

    buffers = objects(document, "buffers")
    require(len(buffers) == 1, "expected one embedded GLB buffer")
    buffer = buffers[0]
    require("uri" not in buffer, "unexpected buffer URI in GLB")
    buffer_size = buffer.get("byteLength")
    require(
        type(buffer_size) is int and buffer_size > 0 and 0 <= binary_size - buffer_size <= 3,
        "buffer byteLength does not match GLB BIN chunk",
    )
    views = objects(document, "bufferViews")
    for index, accessor in enumerate(accessors):
        require("sparse" not in accessor, f"unexpected sparse accessor {index}")
        reference(views, accessor.get("bufferView"), f"accessor {index} bufferView")
    for index, view in enumerate(views):
        reference(buffers, view.get("buffer"), f"bufferView {index} buffer")
        start, size = view.get("byteOffset", 0), view.get("byteLength")
        require(
            type(start) is int and type(size) is int and start >= 0
            and size > 0 and start + size <= buffer_size,
            f"bufferView {index} extends outside the embedded buffer",
        )

    vertex_count, _ = geometry_span(accessors[attributes["POSITION"]], views, "POSITION")
    elements = vertex_count
    # Indexed primitives can reuse vertices, so only their index count sets the budget.
    if "indices" in primitive:
        indices = reference(accessors, primitive["indices"], "primitive indices accessor")
        elements, index_offset = geometry_span(indices, views, "indices")
        index_format = INDEX_COMPONENT_FORMATS[indices["componentType"]]
        index_bytes = elements * struct.calcsize(index_format)
        # read_glb leaves the stream at the start of the BIN payload.
        stream.seek(index_offset, os.SEEK_CUR)
        payload = stream.read(index_bytes)
        require(len(payload) == index_bytes, "truncated indices accessor data")
        for (index,) in struct.iter_unpack(index_format, payload):
            if index >= vertex_count:
                raise ValueError(f"index value {index} is out of range for {vertex_count} POSITION vertices")
    require(elements % 3 == 0, "TRIANGLES element count must be divisible by 3")
    return elements // 3


def check_asset(path, inspect, *args):
    try:
        with path.open("rb") as stream:
            prefix = stream.read(LFS_POINTER_LIMIT)
            if len(prefix) < LFS_POINTER_LIMIT and LFS_POINTER.fullmatch(prefix):
                return None, f"{path}: unhydrated Git LFS pointer"
            stream.seek(0)
            return inspect(stream, *args), None
    except FileNotFoundError:
        return None, f"{path}: missing required asset"
    except (OSError, ValueError) as error:
        return None, f"{path}: {error}"


def check_ktx2(stream):
    header = stream.read(KTX2_HEADER_SIZE)
    require(
        len(header) == KTX2_HEADER_SIZE and header.startswith(KTX2_MAGIC),
        "expected a KTX2 header",
    )


def check_kit(root):
    problems = []
    for atlas, modules in ATLAS_MODULES.items():
        for module in modules:
            filename = f"{module}.glb"
            counts = {}
            for tier in TIERS:
                path = root / tier / filename
                count, problem = check_asset(path, check_glb, module, atlas)
                if problem:
                    problems.append(problem)
                else:
                    counts[tier] = count

            medium, low = counts.get("medium"), counts.get("low")
            ceiling = MEDIUM_TRIANGLE_CEILINGS[module]
            if medium is not None and medium > ceiling:
                problems.append(
                    f"{root / 'medium' / filename}: {medium} triangles exceed "
                    f"the medium ceiling of {ceiling}"
                )
            if medium is not None and low is not None and low * 100 > medium * LOW_TRIANGLE_PERCENT:
                problems.append(
                    f"{root / 'low' / filename}: {low} triangles exceed "
                    f"{LOW_TRIANGLE_PERCENT}% of medium ({medium} triangles)"
                )
        for channel in CHANNELS:
            _, problem = check_asset(root / "textures" / f"{atlas}_{channel}.ktx2", check_ktx2)
            if problem:
                problems.append(problem)
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=KIT_ROOT, help="Table kit directory")
    args = parser.parse_args()
    problems = check_kit(args.root)
    if problems:
        for problem in problems:
            print(problem, file=sys.stderr)
        return 1
    modules = sum(map(len, ATLAS_MODULES.values()))
    maps = len(ATLAS_MODULES) * len(CHANNELS)
    print(f"Table kit OK: {modules} modules in both LODs, {maps} shared KTX2 maps")
    return 0


if __name__ == "__main__":
    sys.exit(main())

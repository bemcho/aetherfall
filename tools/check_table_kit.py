"""Check Table kit inventory, GLB geometry, pilot catalogue, budgets and KTX2 atlas metadata offline."""

import argparse
import json
import math
import os
from pathlib import Path
import re
import struct
import sys


REPO_ROOT = Path(__file__).resolve().parents[1]
KIT_ROOT = REPO_ROOT / "assets/models/table"
TABLE_ART = REPO_ROOT / "data/home/table_art.ron"
PILOT_MODULES = ("hall_bay", "tank")
# Both shipped tiers match the authored extrema exactly. Allow just over one
# float32 step (3.8 micrometres) at the largest measured coordinate, 44 m.
PILOT_TOLERANCE_M = 5e-6
POSITION = struct.Struct("<3f")
IDENTITY_TRS = {
    "translation": (0, 0, 0),
    "rotation": (0, 0, 0, 1),
    "scale": (1, 1, 1),
}
IDENTITY_MATRIX = (1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)

# Only the pilot rows in the authored module catalogue are needed here.
RON_NUMBER = r"([-+]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][-+]?[0-9]+)?)"
RON_VEC3 = rf"\(\s*{RON_NUMBER}\s*,\s*{RON_NUMBER}\s*,\s*{RON_NUMBER}\s*,?\s*\)"
PILOT_ROW = re.compile(
    rf"\(\s*id\s*:\s*(\w+)\s*,\s*atlas\s*:\s*(\w+)\s*,"
    rf"\s*bounds_m\s*:\s*\(\s*{RON_VEC3}\s*,\s*{RON_VEC3}\s*,?\s*\)\s*,"
    rf"\s*pivot_m\s*:\s*{RON_VEC3}\s*,?\s*\)"
)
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
# M9A Task 3 specifies full mip chains for two 2048-square Zstd atlases.
ATLAS_SIZE = 2048
ATLAS_MIP_COUNT = ATLAS_SIZE.bit_length()
# Channel: (Vulkan format, DFD color model, DFD transfer function, label).
CHANNELS = {
    "base": (146, 134, 2, "BC7 sRGB"),
    "normal": (141, 132, 1, "BC5 linear"),
    "orm": (145, 134, 1, "BC7 linear"),
}
KTX2_MAGIC = b"\xabKTX 20\xbb\r\n\x1a\n"
# KTX2 §2 and §3.9 define the fixed header and the three u64 fields per mip.
KTX2_HEADER = struct.Struct("<12s13I2Q")
KTX2_LEVEL = struct.Struct("<3Q")
# Total size and the fixed fields of the basic Data Format Descriptor, before samples.
KTX2_DFD_PREFIX = struct.Struct("<IIHHBxBx4s8s")
KTX2_DFD_SAMPLE_SIZE = 16
KTX2_ZSTD = 2
LFS_POINTER_LIMIT = 1024
LFS_POINTER = re.compile(
    rb"version https://git-lfs\.github\.com/spec/v1\r?\n"
    rb"(?:ext-[0-9]+-[^\s]+ sha256:[0-9a-f]{64}\r?\n)*"
    rb"oid sha256:[0-9a-f]{64}\r?\nsize [0-9]+\r?\n?"
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def read_pilot_bounds(path):
    try:
        source = re.sub(r"//[^\n]*|/\*.*?\*/", " ", path.read_text(encoding="utf-8"), flags=re.S)
        catalogue = re.search(r"\bmodules\s*:\s*\[([^]]*)\]", source)
        require(catalogue is not None, "missing Table art module catalogue")
    except (OSError, ValueError) as error:
        return {}, [f"{path}: {error}"]

    rows = catalogue[1]
    matches = {match[1]: match.groups()[1:] for match in PILOT_ROW.finditer(rows)}
    bounds = {}
    problems = []
    for module in PILOT_MODULES:
        try:
            ids = re.findall(rf"\bid\s*:\s*{module}\b", rows)
            require(len(ids) == 1 and module in matches, "expected one pilot row with bounds_m and pivot_m")
            actual_atlas, *coordinates = matches[module]
            expected_atlas = next(
                atlas.capitalize() for atlas, modules in ATLAS_MODULES.items() if module in modules
            )
            if actual_atlas != expected_atlas:
                problems.append(f"{path}: {module}: expected atlas {expected_atlas}, got {actual_atlas}")
            values = tuple(map(float, coordinates))
            lower, upper, pivot = values[:3], values[3:6], values[6:]
            require(
                all(map(math.isfinite, lower + upper)) and all(a < b for a, b in zip(lower, upper)),
                f"bounds_m must be finite and ordered (got {(lower, upper)})",
            )
            bounds[module] = lower, upper
            require(pivot == (0, 0, 0), f"pivot_m must be (0, 0, 0) for the pilot (got {pivot})")
        except ValueError as error:
            problems.append(f"{path}: {module}: {error}")
    return bounds, problems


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
        component_size, element_size = 4, POSITION.size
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
    return count, view_offset + offset, stride


def vertex_bounds(vertices):
    axes = tuple(zip(*vertices))
    return tuple(map(min, axes)), tuple(map(max, axes))


def points_close(left, right):
    return all(math.isclose(a, b, rel_tol=0, abs_tol=PILOT_TOLERANCE_M) for a, b in zip(left, right))


def check_pilot_transform(node):
    require(
        "matrix" not in node or not IDENTITY_TRS.keys() & node.keys(),
        "pilot node matrix and TRS cannot be combined",
    )
    for field, identity in (*IDENTITY_TRS.items(), ("matrix", IDENTITY_MATRIX)):
        if field not in node:
            continue
        value = node[field]
        require(
            isinstance(value, list) and all(type(component) in (int, float) for component in value)
            and (tuple(value) == identity or (field == "rotation" and tuple(value) == (0, 0, 0, -1))),
            f"pilot node {field} must be identity (got {value!r})",
        )


def check_pilot_positions(stream, position, count, stride, used_vertices, authored_bounds):
    size = (count - 1) * stride + POSITION.size
    payload = stream.read(size)
    require(len(payload) == size, "truncated POSITION accessor data")
    vertices = [POSITION.unpack_from(payload, offset) for offset in range(0, size, stride)]
    for index, vertex in enumerate(vertices):
        require(all(map(math.isfinite, vertex)), f"nonfinite POSITION vertex {index}: {vertex}")
    measured = vertex_bounds(vertices)
    for field, corner in zip(("min", "max"), measured):
        declared = position.get(field)
        message = f"POSITION {field} must contain three finite FLOAT values (got {declared!r})"
        require(
            isinstance(declared, list) and len(declared) == 3
            and all(type(value) in (int, float) for value in declared),
            message,
        )
        try:
            rounded = POSITION.unpack(POSITION.pack(*declared))
        except (OverflowError, struct.error) as error:
            raise ValueError(message) from error
        require(all(map(math.isfinite, rounded)), message)
        require(
            rounded == corner,
            f"POSITION {field} {declared} disagrees with measured glTF XYZ {corner}",
        )

    # Match the app's home/art/layout.rs: glTF and Bevy XYZ are east, up, south.
    bounds = tuple((east, south, up) for east, up, south in measured)
    if authored_bounds is not None:
        require(
            all(points_close(a, b) for a, b in zip(bounds, authored_bounds)),
            f"measured bounds_m {bounds} disagree with authored {authored_bounds} "
            f"(east, south, up metres, tolerance {PILOT_TOLERANCE_M:g} m)",
        )
    if used_vertices is not None and len(used_vertices) != count:
        rendered = vertex_bounds(vertices[index] for index in used_vertices)
        require(
            all(points_close(a, b) for a, b in zip(rendered, measured)),
            f"indexed mesh bounds {rendered} disagree with POSITION bounds {measured} (glTF XYZ metres)",
        )
    lower, upper = bounds
    base_centre = ((lower[0] + upper[0]) / 2, (lower[1] + upper[1]) / 2, lower[2])
    require(
        points_close(base_centre, (0, 0, 0)),
        f"pilot pivot is shifted: measured base centre {base_centre} (east, south, up metres)",
    )


def check_glb(stream, module, atlas, authored_bounds=None):
    document, binary_size = read_glb(stream)
    binary_start = stream.tell()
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

    position = accessors[attributes["POSITION"]]
    vertex_count, position_offset, position_stride = geometry_span(position, views, "POSITION")
    elements = vertex_count
    is_pilot = module in PILOT_MODULES
    used_vertices = None
    # Indexed primitives can reuse vertices, so only their index count sets the budget.
    if "indices" in primitive:
        indices = reference(accessors, primitive["indices"], "primitive indices accessor")
        elements, index_offset, _ = geometry_span(indices, views, "indices")
        index_format = INDEX_COMPONENT_FORMATS[indices["componentType"]]
        index_bytes = elements * struct.calcsize(index_format)
        stream.seek(binary_start + index_offset)
        payload = stream.read(index_bytes)
        require(len(payload) == index_bytes, "truncated indices accessor data")
        used_vertices = set() if is_pilot else None
        for (index,) in struct.iter_unpack(index_format, payload):
            if index >= vertex_count:
                raise ValueError(f"index value {index} is out of range for {vertex_count} POSITION vertices")
            if used_vertices is not None:
                used_vertices.add(index)
    require(elements % 3 == 0, "TRIANGLES element count must be divisible by 3")
    if is_pilot:
        check_pilot_transform(node)
        require("targets" not in primitive, "unexpected pilot morph targets")
        stream.seek(binary_start + position_offset)
        check_pilot_positions(stream, position, vertex_count, position_stride, used_vertices, authored_bounds)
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


def check_ktx2(stream, channel):
    header = stream.read(KTX2_HEADER.size)
    require(
        len(header) == KTX2_HEADER.size and header.startswith(KTX2_MAGIC),
        "expected a KTX2 header",
    )
    (
        _, vk_format, type_size, width, height, depth, layers, faces, mip_count, scheme,
        dfd_offset, dfd_size, kvd_offset, kvd_size, sgd_offset, sgd_size,
    ) = KTX2_HEADER.unpack(header)
    expected_format, expected_model, expected_transfer, label = CHANNELS[channel]
    require(
        vk_format == expected_format,
        f"expected {label} for {channel} (vkFormat {expected_format}), got {vk_format}",
    )
    require(
        (width, height) == (ATLAS_SIZE, ATLAS_SIZE),
        f"expected KTX2 dimensions {ATLAS_SIZE}x{ATLAS_SIZE}, got {width}x{height}",
    )
    require((depth, layers, faces) == (0, 0, 1), "expected a single 2D KTX2 image")
    require(type_size == 1, "expected KTX2 typeSize 1 for block compression")
    require(
        mip_count == ATLAS_MIP_COUNT,
        f"expected {ATLAS_MIP_COUNT} KTX2 mip levels, got {mip_count}",
    )
    require(scheme == KTX2_ZSTD, "expected KTX2 Zstd supercompression")
    require(sgd_offset == sgd_size == 0, "unexpected KTX2 supercompression global data")

    index_size = mip_count * KTX2_LEVEL.size
    index = stream.read(index_size)
    require(len(index) == index_size, "truncated KTX2 level index")
    file_size = os.fstat(stream.fileno()).st_size
    dfd_end = dfd_offset + dfd_size
    require(
        dfd_offset == KTX2_HEADER.size + index_size
        and dfd_size >= KTX2_DFD_PREFIX.size and dfd_end <= file_size,
        "invalid KTX2 data format descriptor range",
    )
    dfd = stream.read(KTX2_DFD_PREFIX.size)
    require(len(dfd) == KTX2_DFD_PREFIX.size, "truncated KTX2 data format descriptor")
    total_size, vendor_and_type, version, block_size, model, transfer, dimensions, planes = (
        KTX2_DFD_PREFIX.unpack(dfd)
    )
    basic_header_size = KTX2_DFD_PREFIX.size - 4  # Exclude the total size field.
    require(
        total_size == dfd_size and vendor_and_type == 0 and version == 2
        and basic_header_size <= block_size <= dfd_size - 4,
        "invalid KTX2 basic data format descriptor",
    )
    require(
        (block_size - basic_header_size) % KTX2_DFD_SAMPLE_SIZE == 0,
        "KTX2 basic data format descriptor has a partial sample record",
    )
    require(
        (model, transfer) == (expected_model, expected_transfer),
        f"expected {label} color model and transfer function in KTX2 descriptor for {channel}",
    )
    require(
        dimensions == bytes((3, 3, 0, 0)) and planes == bytes((16,)) + bytes(7),
        "expected 4x4 KTX2 blocks of 16 bytes",
    )

    require(
        (kvd_offset == kvd_size == 0)
        or (kvd_size > 0 and kvd_offset == dfd_end and kvd_offset + kvd_size <= file_size),
        "invalid KTX2 key/value data range",
    )
    payload_start = dfd_end + kvd_size
    previous_offset = file_size
    # The index starts at the largest mip, while the payload starts at the smallest.
    for level, (offset, length, uncompressed_size) in enumerate(KTX2_LEVEL.iter_unpack(index)):
        end = offset + length
        require(
            payload_start <= offset < end <= file_size,
            f"KTX2 mip {level} has an empty or out-of-bounds byte range",
        )
        require(end <= previous_offset, f"KTX2 mip {level} overlaps or is out of order")
        blocks_per_side = ((ATLAS_SIZE >> level) + 3) // 4
        require(
            uncompressed_size == blocks_per_side**2 * 16,
            f"KTX2 mip {level} has an invalid uncompressed byte length",
        )
        previous_offset = offset


def check_kit(root, table_art=TABLE_ART):
    pilot_bounds, problems = read_pilot_bounds(table_art)
    for atlas, modules in ATLAS_MODULES.items():
        for module in modules:
            filename = f"{module}.glb"
            counts = {}
            for tier in TIERS:
                path = root / tier / filename
                count, problem = check_asset(path, check_glb, module, atlas, pilot_bounds.get(module))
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
            path = root / "textures" / f"{atlas}_{channel}.ktx2"
            _, problem = check_asset(path, check_ktx2, channel)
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

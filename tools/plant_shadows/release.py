"""The reading of a city release (city/ and gardens/) that the shadow tools share, and the rule of
what of it the game casts.

The rule, "what the game casts":
- A module is drawn as its own file, or as the gardens' replacement; one they omit is not drawn.
- A node that the game hides (the steam's card wisps) and a turning node (data/home/turning.ron)
  are left out with all that hangs on them.
- Of parts that come in levels only the finest mesh is taken.
- A one-sided surface casts only where its front is to the sun. A mirrored node, whose other side
  the game culls, is not read; no more is a sparse or a normalized accessor.
- A material casts whole where it is opaque, glass and amber glass too, as Bevy draws them into
  the sun's maps. A cut-out or see-through one casts only where its picture's alpha times the
  base colour's reaches the cut; the corners' colours do not count.
- The ponds' still water casts nothing: the game gives it no shadow (art/pond_water.rs).

tools/plant_shadows/trace.py shares all of it but the materials: it lets every see-through and
every glass surface through, which only makes its lengths longer.

The gardens' plants are those of one city: its register's digest stands in their layout.

Every fault is a ReleaseError; nothing is skipped without one.
"""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import math
import posixpath
import struct
import sys
from collections.abc import Iterator
from pathlib import Path
from typing import NamedTuple

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from check_garden_layout import (REGISTER, SUBTRACTIONS, SUMS, glb_json, inside,  # noqa: E402
                                 read_sums, sha256_of)

# The sun Home spawns (crates/aetherfall/src/home/mod.rs). Under another sun the game does not use
# what is traced or recorded with this one.
TO_SUN = np.array([-3.0, 5.0, 2.0]) / math.sqrt(38.0)
# What a node is named that the game always hides, and a mesh that it draws only from afar.
HIDDEN_NODE = "wisp"
FAR_MESHES = ("-middle", "-far")
# The material of the ponds' water (`STILL_WATER` of art/pond_water.rs).
STILL_WATER = "Pond | Still water"
# Bevy's cut for a see-through surface in the sun's maps (`PREMULTIPLIED_ALPHA_CUTOFF`).
BLEND_CUTOFF = 0.05
MASK_CUTOFF = 0.5  # glTF's default.
INDEX_AND_FLOAT_KINDS = {5121: "u1", 5123: "<u2", 5125: "<u4", 5126: "<f4"}
WIDTHS = {"SCALAR": 1, "VEC2": 2, "VEC3": 3}
TRIANGLES_MODE = 4
# The city's and the replacements' tier: the game draws no other.
TIER = "detail"
# glTF sampler wrap modes; repeat is the default.
CLAMP_TO_EDGE, MIRRORED_REPEAT, REPEAT = 33071, 33648, 10497
KTX2_MAGIC = b"\xabKTX 20\xbb\r\n\x1a\n"
BC7_FORMATS = (145, 146)  # VK_FORMAT_BC7_UNORM_BLOCK and _SRGB_BLOCK.
KTX2_PLAIN, KTX2_ZSTD = 0, 2


class ReleaseError(Exception):
    """A release that cannot be read as the game reads it."""


class CutOutError(ReleaseError):
    """A cut-out surface whose picture cannot say where it is cut."""


@contextlib.contextmanager
def naming(path: Path):
    """Puts the file's name before a fault found while it is read."""
    try:
        yield
    except ReleaseError as error:
        raise type(error)(f"{path}: {error}") from error


def read_json(path: Path):
    return json.loads(path.read_text(encoding="utf-8"))


def read_verified(path: Path, sha256: str, named_in: str) -> bytes:
    """The bytes of a file, if they are those whose digest `named_in` gives."""
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != sha256:
        raise ReleaseError(f"{path} is not the file that {named_in} names")
    return data


def read_pins(folder: Path) -> dict[str, str]:
    """The folder's SHA256SUMS."""
    problems: list[str] = []
    sums = read_sums(folder, problems)
    if problems:
        raise ReleaseError("; ".join(problems))
    return sums


def fitted_city(release: Path, layout: dict) -> str:
    """The digest of the city's register, which the gardens' `layout` must be fitted to: the game
    refuses others (`check_city` of gardens/layout.rs)."""
    city = sha256_of(release / "city" / REGISTER)
    if layout["city"] != city:
        raise ReleaseError(f"the gardens fit the city with register {layout['city']}, not {city}")
    return city


def split_glb(data: bytes) -> tuple[dict, bytes]:
    """The document and the binary chunk of a GLB."""
    document = glb_json(data)
    (json_length,) = struct.unpack_from("<I", data, 12)
    return document, data[28 + json_length:]


def glb_document(path: Path) -> dict:
    """The document of a GLB, without its binary chunk being read."""
    with path.open("rb") as file:
        head = file.read(20)
        length = struct.unpack_from("<I", head, 12)[0] if len(head) == 20 else 0
        return glb_json(head + file.read(length))


def accessor(document: dict, binary: bytes, index: int) -> np.ndarray:
    info = document["accessors"][index]
    for unread in ("sparse", "normalized"):
        if info.get(unread):
            raise ReleaseError(f"a {unread} accessor is not read")
    view = document["bufferViews"][info["bufferView"]]
    kind = np.dtype(INDEX_AND_FLOAT_KINDS[info["componentType"]])
    width, count = WIDTHS[info["type"]], info["count"]
    element = kind.itemsize * width
    stride = view.get("byteStride", element)
    start = view.get("byteOffset", 0) + info.get("byteOffset", 0)
    raw = np.frombuffer(binary, "u1", stride * (count - 1) + element, start)
    rows = np.lib.stride_tricks.as_strided(raw, (count, element), (stride, 1))
    return np.frombuffer(rows.tobytes(), kind).reshape(count, width)


def node_matrix(node: dict) -> np.ndarray:
    if "matrix" in node:
        return np.array(node["matrix"], float).reshape(4, 4).T
    x, y, z, w = node.get("rotation", (0.0, 0.0, 0.0, 1.0))
    turn = np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
        [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
        [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
    ])
    matrix = np.eye(4)
    matrix[:3, :3] = turn * np.array(node.get("scale", (1.0, 1.0, 1.0)))
    matrix[:3, 3] = node.get("translation", (0.0, 0.0, 0.0))
    return matrix


def material_of(document: dict, primitive: dict) -> dict:
    return document["materials"][primitive["material"]] if "material" in primitive else {}


def scene_nodes(document: dict, place: np.ndarray) -> list[tuple[int, np.ndarray]]:
    """The roots of the model's scene, each with the matrix of what holds it."""
    scene = document["scenes"][document.get("scene", 0)]
    return [(index, place) for index in scene["nodes"]]


def drawn_primitives(document: dict, place: np.ndarray,
                     turning: set[str]) -> Iterator[tuple[dict, dict, np.ndarray]]:
    """Each primitive of the still picture of a model, finest level only, as (mesh, primitive,
    world matrix)."""
    pending = scene_nodes(document, place)
    while pending:
        index, parent = pending.pop()
        node = document["nodes"][index]
        name = node.get("name", "")
        if HIDDEN_NODE in name.lower() or name in turning:
            continue
        world = parent @ node_matrix(node)
        pending += [(child, world) for child in node.get("children", ())]
        if "mesh" not in node:
            continue
        mesh = document["meshes"][node["mesh"]]
        if any(mark in mesh.get("name", "") for mark in FAR_MESHES):
            continue
        if np.linalg.det(world[:3, :3]) < 0:
            raise ReleaseError(f"the node {name} is mirrored, and the game culls its other side")
        for primitive in mesh["primitives"]:
            yield mesh, primitive, world


def primitive_triangles(document: dict, binary: bytes, primitive: dict, world: np.ndarray,
                        attribute: str = "POSITION") -> np.ndarray:
    """The corners of each triangle: their places in the world, or the attribute as it is."""
    if primitive.get("mode", TRIANGLES_MODE) != TRIANGLES_MODE:
        raise ReleaseError("a primitive is not a list of triangles")
    values = accessor(document, binary, primitive["attributes"][attribute]).astype(float)
    if attribute == "POSITION":
        values = values @ world[:3, :3].T + world[:3, 3]
    if "indices" in primitive:
        values = values[accessor(document, binary, primitive["indices"]).reshape(-1).astype(int)]
    return values.reshape(-1, 3, values.shape[-1]).astype("f4")


def faces_the_sun(triangles: np.ndarray) -> np.ndarray:
    """For each triangle, whether the sun shines on its front."""
    first, second = triangles[:, 1] - triangles[:, 0], triangles[:, 2] - triangles[:, 0]
    return np.cross(first, second) @ TO_SUN > 0


def facing_the_sun(triangles: np.ndarray) -> np.ndarray:
    """Those whose front the sun shines on. The game draws a one-sided surface from its front
    only, into the sun's maps too, so one that has its back to the sun lets the light through."""
    return triangles[faces_the_sun(triangles)]


class DrawnModel(NamedTuple):
    """A file the game draws for a module of the city, and where."""

    module: str
    path: Path
    sha256: str
    named_in: str
    place: np.ndarray

    def read(self) -> bytes:
        return read_verified(self.path, self.sha256, self.named_in)


def drawn_model(release: Path, part: dict, change: dict, sums: dict[str, str]) -> DrawnModel:
    """The model the game draws for a module of the city: its own, or the gardens' replacement."""
    place = np.eye(4)
    place[:3, 3] = part["translation"]
    if change.get("action") != "replace":
        register = release / "city" / REGISTER
        return DrawnModel(part["id"], register.parent / part[TIER]["file"], part[TIER]["sha256"],
                          "the city's register", place)
    name = inside(change["replacement"])
    if name not in sums:
        raise ReleaseError(f"the replacement {change['replacement']} is not listed in {SUMS}")
    return DrawnModel(part["id"], release / "gardens" / name, sums[name], SUMS, place)


def drawn_models(release: Path, sums: dict[str, str]) -> Iterator[DrawnModel]:
    """Every module the game draws with the gardens on. `sums` are the gardens'."""
    plan = {entry["module"]: entry
            for entry in read_json(release / "gardens" / SUBTRACTIONS)[TIER]}
    for part in read_json(release / "city" / REGISTER)["parts"]:
        change = plan.get(part["id"], {})
        if change.get("action") != "omit":
            yield drawn_model(release, part, change, sums)


class Surface(NamedTuple):
    """How a material casts: not at all, whole, or where its picture holds."""

    casts: bool
    two_sided: bool
    cut: Cut | None = None


class Cut(NamedTuple):
    """What a cut-out or see-through surface keeps: alpha times `factor` reaching `cutoff`."""

    factor: float
    cutoff: float
    image: int | None
    attribute: str
    wrap: tuple[int, int]


def surface_of(document: dict, primitive: dict) -> Surface:
    """The rule of what the game casts, for a material."""
    material = material_of(document, primitive)
    two_sided = material.get("doubleSided", False)
    if material.get("name") == STILL_WATER:
        return Surface(False, two_sided)
    mode = material.get("alphaMode", "OPAQUE")
    if mode == "OPAQUE":
        return Surface(True, two_sided)
    cutoff = material.get("alphaCutoff", MASK_CUTOFF) if mode == "MASK" else BLEND_CUTOFF
    return Surface(True, two_sided, cut_of(document, material, cutoff))


def cut_of(document: dict, material: dict, cutoff: float) -> Cut:
    colour = material.get("pbrMetallicRoughness", {})
    factor = colour.get("baseColorFactor", (1.0, 1.0, 1.0, 1.0))[3]
    texture_of = colour.get("baseColorTexture")
    if texture_of is None:
        return Cut(factor, cutoff, None, "TEXCOORD_0", (REPEAT, REPEAT))
    if "extensions" in texture_of:
        raise CutOutError(f"{material.get('name')}: a moved or turned picture is not read")
    texture = document["textures"][texture_of["index"]]
    compressed = texture.get("extensions", {}).get("KHR_texture_basisu", {})
    image = texture.get("source", compressed.get("source"))
    if image is None:
        raise CutOutError(f"{material.get('name')}: its texture names no picture")
    sampler = document.get("samplers", [{}])[texture["sampler"]] if "sampler" in texture else {}
    wrap = (sampler.get("wrapS", REPEAT), sampler.get("wrapT", REPEAT))
    return Cut(factor, cutoff, image, f"TEXCOORD_{texture_of.get('texCoord', 0)}", wrap)


def pinned_name(release: Path, model: Path, uri: str) -> tuple[Path, str, str]:
    """Where the picture `uri` of `model` lies: (release's part, its name there, the path)."""
    folder = model.parent.relative_to(release).as_posix()
    name = posixpath.normpath(posixpath.join(folder, uri))
    part, _, rest = name.partition("/")
    if part not in ("city", "gardens") or inside(rest) is None:
        raise CutOutError(f"{model}: the picture {uri} lies outside the release")
    return release / part, rest, name


def picture_digest(release: Path, model: Path, document: dict, image: int) -> str | None:
    """The pinned digest of a model's picture; None for one that lies in the model's file."""
    uri = document["images"][image].get("uri")
    if uri is None:
        return None
    folder, name, path = pinned_name(release, model, uri)
    sums = read_pins(folder)
    if name not in sums:
        raise CutOutError(f"the picture {path} is not listed in {SUMS}")
    return sums[name]


def picture_bytes(release: Path, model: Path, document: dict, binary: bytes,
                  image: int) -> bytes:
    info = document["images"][image]
    if "uri" not in info:
        view = document["bufferViews"][info["bufferView"]]
        start = view.get("byteOffset", 0)
        return binary[start:start + view["byteLength"]]
    digest = picture_digest(release, model, document, image)
    path = model.parent / info["uri"]
    if not path.is_file():
        raise CutOutError(f"the picture {path} of a cut-out is missing")
    return read_verified(path, digest, SUMS)


def alpha_of(picture: bytes) -> np.ndarray:
    """The alpha of a picture's finest level, rows from the top."""
    if picture.startswith(KTX2_MAGIC):
        return ktx2_alpha(picture)
    from PIL import Image

    try:
        with Image.open(io.BytesIO(picture)) as image:
            return np.asarray(image.convert("RGBA"))[..., 3]
    except OSError as error:
        raise CutOutError(f"a cut-out's picture cannot be read: {error}") from error


def ktx2_alpha(picture: bytes) -> np.ndarray:
    from compression import zstd

    try:
        return bc7_alpha(picture, zstd.decompress)
    except (struct.error, zstd.ZstdError, ValueError) as error:
        raise CutOutError(f"a cut-out's KTX2 is broken: {error}") from error


def bc7_alpha(picture: bytes, unpack) -> np.ndarray:
    from PIL import Image

    form, _, width, height, _, _, _, _, packing = struct.unpack_from("<9I", picture, 12)
    start, length, _ = struct.unpack_from("<3Q", picture, 80)
    if form not in BC7_FORMATS or packing not in (KTX2_PLAIN, KTX2_ZSTD):
        raise CutOutError(f"a cut-out's KTX2 is of format {form} and packing {packing}, "
                          f"not BC7, plain or zstd")
    level = picture[start:start + length]
    if packing == KTX2_ZSTD:
        level = unpack(level)
    blocks = (width + 3) // 4, (height + 3) // 4
    whole = Image.frombytes("RGBA", (blocks[0] * 4, blocks[1] * 4), level, "bcn", 7)
    return np.asarray(whole)[:height, :width, 3]


def held_points(alpha: np.ndarray, cut: Cut) -> np.ndarray:
    """Which points of the picture cast."""
    return (alpha * cut.factor >= cut.cutoff * 255).astype("u1")


def cut_picture(release: Path, model: Path, document: dict, binary: bytes,
                cut: Cut) -> np.ndarray:
    """The held points of a cut surface; one point where it has no picture."""
    if cut.image is None:
        return held_points(np.full((1, 1), 255.0), cut)
    return held_points(alpha_of(picture_bytes(release, model, document, binary, cut.image)), cut)

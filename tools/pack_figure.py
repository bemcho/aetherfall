"""Pack the walker's three embedded maps using the city encoder (ctt) and Pillow."""

import argparse
from io import BytesIO
import json
from pathlib import Path
import struct
import subprocess
import tempfile

from PIL import Image

from check_city_full_release import (
    BC7_SRGB, BC7_UNORM, block_sizes, glb_chunks, ktx2_format, ktx2_header, require,
)


def map_roles(doc):
    roles = {}
    for material in doc["materials"]:
        pbr = material["pbrMetallicRoughness"]
        for role, slot in (("colour", pbr["baseColorTexture"]),
                           ("roughness", pbr["metallicRoughnessTexture"]),
                           ("normal", material["normalTexture"])):
            index = doc["textures"][slot["index"]]["source"]
            view = doc["images"][index]["bufferView"]
            require(roles.setdefault(view, role) == role, "one map has conflicting roles")
    require(len(roles) == len(doc["images"]), "unbound or shared image view")
    return roles


def encode(data, role, folder):
    colour = role == "colour"
    limit = 4096 if colour else 2048
    with Image.open(BytesIO(data)) as image:
        require(image.width == image.height, f"{role} must be square")
        side = min(image.width, limit)
        source = folder / f"{role}.png"
        if image.width > limit:
            image.resize((side, side), Image.Resampling.LANCZOS).save(source)
        else:
            image.save(source)

    target = source.with_suffix(".ktx2")
    options = ["--ic", "srgb"] if colour else ["--ic", "linear", "--bc7e-opts", "perceptual=false"]
    subprocess.run(["ctt", source, "-o", target, "-f", "bc7", "--threads", "1",
                    "--quality", "basic", "--zstd=3", "--mipmap", "--mipmap-filter", "lanczos3",
                    *options], check=True)
    raw = target.read_bytes()
    header = ktx2_header(raw, role)
    require((header.width, header.height) == (side, side), f"wrong {role} dimensions")
    require(ktx2_format(raw, role) == (BC7_SRGB if colour else BC7_UNORM), f"wrong {role} format")
    size = sum(block_sizes(header, 16))
    print(f"{role} {side} × {side}, {header.levels} levels, {size:,} texture bytes")
    return raw, size


def pack(doc, binary, folder):
    require(len(doc["buffers"]) == 1 and "uri" not in doc["buffers"][0],
            "expected one embedded buffer")
    roles = map_roles(doc)
    packed = bytearray()
    texture_bytes = 0
    for index, view in enumerate(doc["bufferViews"]):
        start = view.get("byteOffset", 0)
        end = start + view["byteLength"]
        require(view["buffer"] == 0 and 0 <= start < end <= len(binary), "invalid buffer view")
        data = binary[start:end]
        if index in roles:
            data, size = encode(data, roles[index], folder)
            texture_bytes += size
        view.update(byteOffset=len(packed), byteLength=len(data))
        packed.extend(data)
        packed.extend(b"\0" * (-len(packed) % 4))
    for image in doc["images"]:
        image["mimeType"] = "image/ktx2"
    doc["buffers"][0]["byteLength"] = len(packed)
    print(f"BC7 maps with mips {texture_bytes:,} bytes ({texture_bytes / 2**20:.2f} MiB)")
    return packed


def write_glb(path, doc, binary):
    text = json.dumps(doc, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    size = 28 + len(text) + len(binary)
    with path.open("wb") as stream:
        stream.write(struct.pack("<4sIII4s", b"glTF", 2, size, len(text), b"JSON"))
        stream.write(text)
        stream.write(struct.pack("<I4s", len(binary), b"BIN\0"))
        stream.write(binary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        if args.output.exists() and args.output.samefile(args.source):
            parser.error("keep the source figure separate")
        doc, binary = glb_chunks(args.source.read_bytes(), str(args.source))
        args.output.parent.mkdir(exist_ok=True, parents=True)
        with tempfile.TemporaryDirectory(dir=args.output.parent) as temp:
            folder = Path(temp)
            packed = pack(doc, binary, folder)
            result = folder / "figure.glb"
            write_glb(result, doc, packed)
            result.replace(args.output)
    except (OSError, ValueError, KeyError, TypeError, IndexError, struct.error,
            subprocess.CalledProcessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()

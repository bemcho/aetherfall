"""Verify hydrated M9A Task 3 Table assets against the source Git index offline."""

import argparse
from hashlib import sha256
from pathlib import Path
import re
import subprocess
import sys

# Keep normal CLI invocation read-only, including the shared audit import.
sys.dont_write_bytecode = True

from check_table_kit import (
    ATLAS_MODULES, CHANNELS, KIT_ROOT, KTX2_MAGIC, LFS_POINTER, LFS_POINTER_LIMIT, TIERS,
)


SOURCE_ROOT = Path(__file__).resolve().parents[1]
ATTRIBUTES = {"filter": "lfs", "diff": "lfs", "merge": "lfs", "text": "unset"}
CANONICAL_POINTER = re.compile(
    rb"version https://git-lfs\.github\.com/spec/v1\n"
    rb"oid sha256:([0-9a-f]{64})\n"
    rb"size (0|[1-9][0-9]{0,18})\n"
)


def inventory():
    for atlas, modules in ATLAS_MODULES.items():
        for module in modules:
            for tier in TIERS:
                yield Path(tier, f"{module}.glb")
        for channel in CHANNELS:
            yield Path("textures", f"{atlas}_{channel}.ktx2")


def git(*args):
    try:
        result = subprocess.run(
            ["git", "--no-lazy-fetch", *args], cwd=SOURCE_ROOT, capture_output=True, check=True,
        )
    except subprocess.CalledProcessError as error:
        raise ValueError(error.stderr.decode(errors="replace").strip()) from error
    return result.stdout


def attribute_problems(paths):
    for location, options in (("checkout", ()), ("indexed", ("--cached",))):
        fields = git("check-attr", *options, "-z", *ATTRIBUTES, "--", *paths)
        fields = fields.decode("utf-8").split("\0")[:-1]
        rows = zip(fields[::3], fields[1::3], fields[2::3], strict=True)
        values = {(path, attr): value for path, attr, value in rows}
        for path in paths:
            for attr, expected in ATTRIBUTES.items():
                actual = values.get((path, attr))
                if actual != expected:
                    yield (
                        f"{SOURCE_ROOT / path}: {location} attribute {attr} is {actual!r}, "
                        f"expected {expected!r}"
                    )


def indexed_identity(path):
    try:
        blob = git("cat-file", "blob", f":{path}")
    except ValueError as error:
        raise ValueError(f"cannot read indexed LFS pointer ({error})") from error
    # Task 3 uses plain, unextended LFS pointers with exact LF line endings.
    match = CANONICAL_POINTER.fullmatch(blob)
    if match is None or int(match[2]) > 2**63 - 1:
        raise ValueError("expected a canonical three-line Git LFS pointer in the index")
    return int(match[2]), match[1].decode("ascii")


def asset_problem(path, identity):
    kind, magic = ("GLB", b"glTF") if path.suffix == ".glb" else ("KTX2", KTX2_MAGIC)
    try:
        with path.open("rb") as stream:
            prefix = stream.read(LFS_POINTER_LIMIT)
            if len(prefix) < LFS_POINTER_LIMIT and LFS_POINTER.fullmatch(prefix):
                return "unhydrated Git LFS pointer"
            if not prefix.startswith(magic):
                return f"expected {kind} magic bytes"
            if identity is None:
                return None

            size, digest = len(prefix), sha256(prefix)
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                size += len(chunk)
                digest.update(chunk)
    except FileNotFoundError:
        return "missing required asset"
    except OSError as error:
        return f"cannot read asset ({error.strerror})"

    expected_size, expected_oid = identity
    if size != expected_size:
        return f"byte length mismatch (expected {expected_size}, found {size})"
    oid = digest.hexdigest()
    if oid != expected_oid:
        return f"SHA-256 mismatch (expected {expected_oid}, found {oid})"
    return None


def main(argv=None):
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog=(
            "The checkout containing this script supplies the LFS attributes and canonical "
            "three-line indexed pointers via Git. "
            "The selected kit supplies the bytes for magic, length and SHA-256 checks."
        ),
    )
    parser.add_argument(
        "--root", type=Path, default=KIT_ROOT,
        help="hydrated Table kit directory containing medium, low and textures "
        "(defaults to assets/models/table in the source checkout). "
        "May point to a queue snapshot or extracted kit with no Git metadata. "
        "Use the source index that matches that kit's revision.",
    )
    root = parser.parse_args(argv).root.resolve()

    kit_path = KIT_ROOT.relative_to(SOURCE_ROOT)
    paths = {path: (kit_path / path).as_posix() for path in inventory()}
    try:
        problems = list(attribute_problems(paths.values()))
    except (OSError, ValueError) as error:
        print(f"{SOURCE_ROOT}: cannot read Git attributes ({error})", file=sys.stderr)
        return 1

    for path, index_path in paths.items():
        identity = None
        try:
            identity = indexed_identity(index_path)
        except ValueError as error:
            problems.append(f"{SOURCE_ROOT / index_path}: {error}")
        problem = asset_problem(root / path, identity)
        if problem:
            problems.append(f"{root / path}: {problem}")

    if problems:
        for problem in problems:
            print(problem, file=sys.stderr)
        return 1

    glbs = sum(path.suffix == ".glb" for path in paths)
    print(f"Table LFS OK: {glbs} GLBs, {len(paths) - glbs} KTX2 maps verified in {root}")
    return 0


if __name__ == "__main__":
    sys.exit(main())

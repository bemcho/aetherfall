"""Build a verified, reproducible city update and print its tools/city_updates.txt row.

Run on the release machine with two complete, sealed city directories. Players
use the normal installers. They do not need Python or the original ZIP.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import tempfile
import zipfile


PARTS = ("city", "gardens", "greenhouse", "walk")
CONTROL = {"SEAL.json", *(f"{part}/SHA256SUMS" for part in PARTS)}
RELEASE = re.compile(r"release-[A-Za-z0-9._-]+-(r[A-Za-z0-9]+)")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verified_files(root):
    """Return all release files. A bad or unlisted input must never become public."""
    files = set()
    if not RELEASE.fullmatch(root.name) or root.is_symlink():
        raise ValueError(f"Bad release directory: {root}")
    for path in root.rglob("*"):
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            raise ValueError(f"Expected a regular file or directory: {path}")
        if path.is_file():
            files.add(path.relative_to(root).as_posix())
    if not CONTROL <= files:
        raise ValueError(f"Missing seal or checksum list in {root}")
    seal = json.loads((root / "SEAL.json").read_bytes())
    if seal.get("release") != root.name:
        raise ValueError(f"Seal belongs to another release: {root}")
    expected = {"SEAL.json": digest(root / "SEAL.json")}
    for part in PARTS:
        sums = f"{part}/SHA256SUMS"
        expected[sums] = seal.get(part + "_sums")
        for line in (root / sums).read_text(encoding="utf-8").splitlines():
            sha, _, name = line.partition("  ")
            key = f"{part}/{name}"
            if (not re.fullmatch("[0-9a-f]{64}", sha) or key in expected or
                    not re.fullmatch(r"[A-Za-z0-9._/ -]+", name) or
                    any(piece in ("", ".", "..") for piece in name.split("/"))):
                raise ValueError(f"Invalid or duplicate entry in {sums}: {line}")
            expected[key] = sha
    if files != set(expected) or len({name.casefold() for name in files}) != len(files):
        raise ValueError(f"Unlisted, missing or conflicting paths in {root}")
    for name, sha in expected.items():
        if digest(root / name) != sha:
            raise ValueError(f"Bad checksum: {root / name}")
    return expected


def make(old, new, output):
    """Write a new ZIP only after checking both inputs and every compressed member."""
    if old.name == new.name:
        raise ValueError("An update needs two different releases")
    before, after = verified_files(old), verified_files(new)
    src, dest = (RELEASE.fullmatch(path.name)[1] for path in (old, new))
    changed = CONTROL | {path for path, sha in after.items() if before.get(path) != sha}
    output.mkdir(parents=True, exist_ok=True)
    result = output / f"aetherfall-city-{src}-to-{dest}.zip"
    with tempfile.TemporaryDirectory(dir=output) as temp:
        patch = Path(temp) / result.name
        with zipfile.ZipFile(patch, "x") as archive:
            for name in sorted(changed):
                entry = zipfile.ZipInfo(f"{new.name}/{name}")
                entry.create_system = 3
                entry.external_attr = 0o100644 << 16
                entry.compress_type = zipfile.ZIP_DEFLATED
                entry.file_size = (new / name).stat().st_size
                with (new / name).open("rb") as source, archive.open(entry, "w") as target:
                    shutil.copyfileobj(source, target, 1 << 20)
        with zipfile.ZipFile(patch) as archive:
            for name in changed:
                with archive.open(f"{new.name}/{name}") as member:
                    if hashlib.file_digest(member, "sha256").hexdigest() != after[name]:
                        raise ValueError(f"Archive differs from target: {name}")
        if patch.stat().st_size >= 2_000_000_000:
            raise ValueError("Update exceeds the single-file limit. Publish a full city instead.")
        # Publish in one step and never overwrite an existing pack.
        os.link(patch, result)
    return f"{old.name} {new.name} {result.name} {result.stat().st_size} {digest(result)}"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old", type=Path)
    parser.add_argument("new", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(make(args.old, args.new, args.output))

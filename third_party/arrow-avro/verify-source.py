#!/usr/bin/env python3
"""Verify the checked Arrow Avro snapshot against its immutable crates.io archive.

Pass --archive PATH or populate the normal Cargo registry cache first. No network,
archive extraction, build, or modification is performed by this verifier.
"""
import argparse
import difflib
import hashlib
import json
from pathlib import Path
import tarfile

PACKAGE = "arrow-avro-59.3.0"
ARCHIVE_SHA256 = "9145b685d586482102e4fe3d40349fe00086c0b219d51cae9daaead4698849ea"
PATCHED = {
    "src/codec.rs", "src/compression.rs", "src/reader/block.rs",
    "src/reader/cursor.rs", "src/reader/header.rs", "src/reader/mod.rs",
    "src/reader/record.rs",
}
EXTRA = {"README.prisena.md", "source-inventory.json", "checked-reader.patch", "verify-source.py"}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def verify(archive, root):
    if digest(archive.read_bytes()) != ARCHIVE_SHA256:
        raise ValueError("upstream archive SHA-256 mismatch")
    with tarfile.open(archive, "r:gz") as tar:
        upstream = {}
        for entry in tar.getmembers():
            if not entry.isfile():
                continue
            path = Path(entry.name)
            if path.parts[0] != PACKAGE or ".." in path.parts:
                raise ValueError("unexpected archive path")
            upstream[path.relative_to(PACKAGE).as_posix()] = tar.extractfile(entry).read()
    inventory = json.loads((root / "source-inventory.json").read_text())
    if set(inventory) != set(upstream):
        raise ValueError("source inventory paths differ from published archive")
    changed, patch = set(), []
    for name, original in sorted(upstream.items()):
        current = (root / name).read_bytes()
        if inventory[name] != {"upstream": digest(original), "checked": digest(current)}:
            raise ValueError(f"source inventory checksum mismatch: {name}")
        if current != original:
            changed.add(name)
            patch.extend(difflib.unified_diff(
                original.decode().splitlines(keepends=True),
                current.decode().splitlines(keepends=True),
                fromfile=f"a/{name}", tofile=f"b/{name}",
            ))
    if changed != PATCHED:
        raise ValueError(f"unexpected source patch surface: {sorted(changed)}")
    if "".join(patch) != (root / "checked-reader.patch").read_text():
        raise ValueError("checked-reader.patch does not match the exact source delta")
    actual = {
        p.relative_to(root).as_posix() for p in root.rglob("*")
        if p.is_file() and p.relative_to(root).parts[0] != "checks"
    }
    if actual != set(upstream) | EXTRA:
        raise ValueError(f"unexpected snapshot files: {sorted(actual ^ (set(upstream) | EXTRA))}")
    print(f"Verified {PACKAGE}: {len(upstream)} published files, {len(changed)} patched source files")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path)
    args = parser.parse_args()
    archive = args.archive
    if archive is None:
        candidates = sorted((Path.home() / ".cargo/registry/cache").glob(f"*/{PACKAGE}.crate"))
        if not candidates:
            parser.error("provide --archive PATH to the published .crate archive")
        archive = candidates[0]
    try:
        verify(archive, Path(__file__).resolve().parent)
    except (ValueError, OSError, tarfile.TarError) as error:
        parser.exit(1, f"source verification failed: {error}\n")


if __name__ == "__main__":
    main()

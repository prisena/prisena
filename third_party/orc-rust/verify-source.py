#!/usr/bin/env python3
"""Verify the maintained ORC reader against its immutable published archive.

Reads only. Pass --archive PATH or populate Cargo's normal registry cache.
No network, extraction, building or source modification occurs here.
"""
import argparse
import difflib
import hashlib
import json
from pathlib import Path
import tarfile

PACKAGE = "orc-rust-0.9.0"
ARCHIVE_SHA256 = "e54c163f843c4f0fcfca65b9b73ca6f93c37c8e86736d5a1e578c6e843eed0a0"
PATCHED = {
    "Cargo.toml", "Cargo.toml.orig",
    "src/array_decoder/decimal.rs", "src/array_decoder/list.rs",
    "src/array_decoder/map.rs", "src/array_decoder/mod.rs",
    "src/array_decoder/string.rs", "src/array_decoder/struct_decoder.rs", "src/array_decoder/timestamp.rs",
    "src/array_decoder/union.rs", "src/compression.rs",
    "src/encoding/integer/mod.rs", "src/encoding/integer/rle_v2/delta.rs",
    "src/encoding/integer/rle_v2/patched_base.rs", "src/encoding/integer/util.rs",
    "src/encoding/timestamp.rs", "src/lib.rs", "src/stripe.rs",
}
ADDED_SOURCE = {
    "src/bounded/mod.rs", "src/bounded/metadata.rs",
    "src/bounded/resources.rs", "src/bounded/compression.rs",
}
EXTRA = {"LICENSE", "NOTICE", "README.prisena.md", "source-inventory.json",
         "checked-reader.patch", "verify-source.py"}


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
    if set(inventory) != set(upstream) | ADDED_SOURCE | {"LICENSE", "NOTICE"}:
        raise ValueError("source inventory paths differ from adopted archive/additions")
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
                fromfile=f"a/{name}", tofile=f"b/{name}"))
    if changed != PATCHED:
        raise ValueError(f"unexpected source patch surface: {sorted(changed)}")
    for name in sorted(ADDED_SOURCE):
        current = (root / name).read_bytes()
        if inventory[name] != {"upstream": None, "checked": digest(current)}:
            raise ValueError(f"added source checksum mismatch: {name}")
        patch.extend(difflib.unified_diff([], current.decode().splitlines(keepends=True),
                                         fromfile="/dev/null", tofile=f"b/{name}"))
    for name in ["LICENSE", "NOTICE"]:
        if inventory[name] != {"upstream": None, "checked": digest((root / name).read_bytes())}:
            raise ValueError(f"attribution checksum mismatch: {name}")
    if "".join(patch) != (root / "checked-reader.patch").read_text():
        raise ValueError("checked-reader.patch differs from the exact maintained delta")
    actual = {p.relative_to(root).as_posix() for p in root.rglob("*")
              if p.is_file() and p.relative_to(root).parts[0] != "checks"}
    if actual != set(upstream) | ADDED_SOURCE | EXTRA:
        raise ValueError(f"unexpected snapshot files: {sorted(actual ^ (set(upstream) | ADDED_SOURCE | EXTRA))}")
    print(f"Verified {PACKAGE}: {len(upstream)} published files, {len(changed)} patches, {len(ADDED_SOURCE)} added source files")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path)
    args = parser.parse_args()
    archive = args.archive
    if archive is None:
        candidates = sorted((Path.home()/".cargo/registry/cache").glob(f"*/{PACKAGE}.crate"))
        if not candidates:
            parser.error("provide --archive PATH to the immutable published .crate")
        archive = candidates[0]
    try:
        verify(archive, Path(__file__).resolve().parent)
    except (ValueError, OSError, tarfile.TarError) as error:
        parser.exit(1, f"source verification failed: {error}\n")


if __name__ == "__main__":
    main()
